# Copy this file to config.py and fill in your Wi-Fi details.
# config.py is gitignored, so your password stays out of the repo.

WIFI_SSID = "your-wifi-name"
WIFI_PASSWORD = "your-wifi-password"

# UDP port the board listens on. Must match the host's --port.
UDP_PORT = 4210

# Built-in LED. GPIO2 is the blue LED on the ESP-12 module
# (NodeMCU and Wemos D1 mini). It lights when the pin is LOW.
LED_PIN = 2
LED_ACTIVE_LOW = True

# Turn the LED off if no packet arrives for this long (ms).
IDLE_TIMEOUT_MS = 2000
