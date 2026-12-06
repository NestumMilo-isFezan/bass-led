# Runs once on every reset, before main.py.
# Connects to Wi-Fi and prints the board's IP address.

import gc
import time

import network

try:
    import config
except ImportError:
    config = None


def connect_wifi(timeout_ms=15000):
    if config is None:
        print("boot: no config.py, skipping Wi-Fi (copy config.example.py)")
        return None

    # Turn off the board's own hotspot, we only join your network.
    network.WLAN(network.AP_IF).active(False)

    sta = network.WLAN(network.STA_IF)
    sta.active(True)
    if not sta.isconnected():
        print("boot: connecting to", config.WIFI_SSID)
        sta.connect(config.WIFI_SSID, config.WIFI_PASSWORD)
        start = time.ticks_ms()
        while not sta.isconnected():
            if time.ticks_diff(time.ticks_ms(), start) > timeout_ms:
                print("boot: Wi-Fi timeout, check SSID/password")
                return None
            time.sleep_ms(200)

    ip = sta.ifconfig()[0]
    print("boot: connected, IP", ip)
    return ip


connect_wifi()
gc.collect()
