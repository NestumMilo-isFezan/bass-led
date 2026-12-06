# Receives bass data from the host over UDP and drives the LED.
#
# Packet format (ASCII, one per datagram):  "<level>,<pulse>,<fade_ms>"
#   level    0-255  bass amount right now (soft glow)
#   pulse    0 or 1 1 = bass hit detected, flash to full brightness
#   fade_ms  int    how long a flash takes to fade out
# Example: "96,1,150"
#
# Health request: send "?health" and the board replies to the sender with
# one JSON line (version, Wi-Fi signal, uptime, packet counts). It never
# changes the LED. Try it with:
#   echo -n '?health' | nc -u -w1 <board-ip> 4210

import gc
import json
import socket
import sys
import time

import machine
import network

FW_VERSION = "0.3.0"

try:
    import config
except ImportError:
    config = None

PORT = getattr(config, "UDP_PORT", 4210)
LED_PIN = getattr(config, "LED_PIN", 2)
ACTIVE_LOW = getattr(config, "LED_ACTIVE_LOW", True)
IDLE_TIMEOUT_MS = getattr(config, "IDLE_TIMEOUT_MS", 2000)
# Print packet/hit counts every 2 s (see them with: uvx mpremote run firmware/main.py)
DEBUG = getattr(config, "DEBUG", True)

# Soft glow from bass level is capped so flashes still stand out.
GLOW_MAX = 0.35
FRAME_MS = 5

pwm = machine.PWM(machine.Pin(LED_PIN), freq=1000)


def set_brightness(b):
    """b: 0.0-1.0. Gamma-corrected so fades look smooth to the eye."""
    if b < 0:
        b = 0
    elif b > 1:
        b = 1
    duty = int(b * b * 65535)
    if ACTIVE_LOW:
        duty = 65535 - duty
    if hasattr(pwm, "duty_u16"):
        pwm.duty_u16(duty)
    else:  # older ESP8266 firmware: duty() is 0-1023
        pwm.duty(duty >> 6)


def startup_blink():
    for _ in range(2):
        set_brightness(1)
        time.sleep_ms(80)
        set_brightness(0)
        time.sleep_ms(80)


START_MS = time.ticks_ms()

# Why the board last restarted, as a word the host can show.
RESET_NAMES = {}
for _name, _word in (
    ("PWRON_RESET", "power_on"),
    ("HARD_RESET", "hard"),
    ("WDT_RESET", "wdt"),
    ("DEEPSLEEP_RESET", "deep_sleep"),
    ("SOFT_RESET", "soft"),
):
    if hasattr(machine, _name):
        RESET_NAMES[getattr(machine, _name)] = _word
if sys.platform == "esp8266":
    # ESP8266 also reports these (from the SDK's rst_info reasons).
    RESET_NAMES.setdefault(2, "exception")
    RESET_NAMES.setdefault(3, "soft_wdt")
_cause = machine.reset_cause()
RESET_CAUSE = RESET_NAMES.get(_cause, "code %d" % _cause)

# At most this many health replies per second, so the board can't be used
# to bounce floods of traffic at someone.
HEALTH_MAX_PER_S = 10
MPY_VERSION = "%d.%d.%d" % sys.implementation.version[:3]


def health(total_packets, total_hits, last_packet):
    """One JSON line describing the board, for the host's health check."""
    sta = network.WLAN(network.STA_IF)
    now = time.ticks_ms()
    try:
        rssi = sta.status("rssi")
    except Exception:
        rssi = None
    mac = ":".join("%02x" % b for b in sta.config("mac"))
    gc.collect()
    return json.dumps({
        "app": "bass-led",
        "fw": FW_VERSION,
        "mpy": MPY_VERSION,
        "ip": sta.ifconfig()[0],
        "mac": mac,
        "rssi": rssi,
        "uptime_s": time.ticks_diff(now, START_MS) // 1000,
        "free_mem": gc.mem_free(),
        "packets": total_packets,
        "hits": total_hits,
        "idle_ms": None if last_packet is None else time.ticks_diff(now, last_packet),
        "reset": RESET_CAUSE,
    })


def run():
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.bind(("0.0.0.0", PORT))
    sock.setblocking(False)
    print("main: bass-led", FW_VERSION, "listening on UDP port", PORT)
    startup_blink()

    glow = 0.0
    fade_ms = 150
    last_pulse = None
    last_packet = None
    packets = hits = 0  # last 2 s, for DEBUG
    total_packets = total_hits = 0  # since start, for ?health
    replies = 0  # health replies in the current second
    replies_at = time.ticks_ms()
    peak = 0.0
    stats_at = time.ticks_ms()

    while True:
        now = time.ticks_ms()

        # Drain every packet that arrived since the last frame.
        while True:
            try:
                data, addr = sock.recvfrom(32)
            except OSError:
                break
            if data.startswith(b"?"):
                if time.ticks_diff(now, replies_at) >= 1000:
                    replies, replies_at = 0, now
                if data.strip() == b"?health" and replies < HEALTH_MAX_PER_S:
                    replies += 1
                    try:
                        reply = health(total_packets, total_hits, last_packet)
                        sock.sendto(reply.encode(), addr)
                    except OSError:
                        pass  # the reply is best effort; keep the LED running
                continue
            try:
                parts = data.decode().split(",")
                glow = int(parts[0]) / 255 * GLOW_MAX
                if len(parts) > 2:
                    fade_ms = max(1, int(parts[2]))
                if len(parts) > 1 and parts[1].strip() == "1":
                    last_pulse = now
                    hits += 1
                    total_hits += 1
                last_packet = now
                packets += 1
                total_packets += 1
            except (ValueError, UnicodeError):
                pass

        if last_packet is None or time.ticks_diff(now, last_packet) > IDLE_TIMEOUT_MS:
            set_brightness(0)
        else:
            flash = 0.0
            if last_pulse is not None:
                t = time.ticks_diff(now, last_pulse)
                if t < fade_ms:
                    flash = 1.0 - t / fade_ms
            b = max(glow, flash)
            peak = max(peak, b)
            set_brightness(b)

        if DEBUG and time.ticks_diff(now, stats_at) >= 2000:
            print("main: 2s packets=%d hits=%d max_brightness=%.2f" % (packets, hits, peak))
            packets = hits = 0
            peak = 0.0
            stats_at = now

        time.sleep_ms(FRAME_MS)


try:
    run()
except KeyboardInterrupt:
    set_brightness(0)
    print("main: stopped")
