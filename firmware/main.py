# Receives bass data from the host over UDP and drives the LED.
#
# Packet format (ASCII, one per datagram):  "<level>,<pulse>,<fade_ms>"
#   level    0-255  bass amount right now (soft glow)
#   pulse    0 or 1 1 = bass hit detected, flash to full brightness
#   fade_ms  int    how long a flash takes to fade out
# Example: "96,1,150"

import socket
import time

import machine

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


def run():
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.bind(("0.0.0.0", PORT))
    sock.setblocking(False)
    print("main: listening on UDP port", PORT)
    startup_blink()

    glow = 0.0
    fade_ms = 150
    last_pulse = None
    last_packet = None
    packets = hits = 0
    peak = 0.0
    stats_at = time.ticks_ms()

    while True:
        now = time.ticks_ms()

        # Drain every packet that arrived since the last frame.
        while True:
            try:
                data = sock.recv(32)
            except OSError:
                break
            try:
                parts = data.decode().split(",")
                glow = int(parts[0]) / 255 * GLOW_MAX
                if len(parts) > 2:
                    fade_ms = max(1, int(parts[2]))
                if len(parts) > 1 and parts[1].strip() == "1":
                    last_pulse = now
                    hits += 1
                last_packet = now
                packets += 1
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
