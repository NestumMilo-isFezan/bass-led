# bass-led

Make an ESP8266's built-in LED pulse to the bass of whatever your Mac is playing:
Apple Music, Spotify, a browser tab, anything.

![bass-led flow: music app → host on the Mac (capture, bass band, hit detect, delay) → UDP over Wi-Fi → ESP8266 firmware (receive, LED PWM)](docs/diagrams/flow.svg)

- **host/**: a Swift command-line tool. It captures system audio with ScreenCaptureKit,
  measures the bass energy (40–150 Hz by default), and sends a packet about every 10 ms.
- **firmware/**: MicroPython on the board. It receives packets and drives the LED with PWM.
- **scripts/**: back up, flash and deploy helpers. They run `esptool` and `mpremote`
  through `uvx`, so nothing is installed globally.

## Requirements

- An ESP8266 board (NodeMCU / Wemos D1 mini) and a USB **data** cable
- macOS 13+, Swift toolchain (`swift --version`), [`uv`](https://docs.astral.sh/uv/)
- The Mac and the board on the same Wi-Fi network

## Setup

### 1. Back up the board (once)

```bash
scripts/backup.sh
```

Saves the board's whole flash to `backups/` (gitignored), so you can restore the old program later.

### 2. Install MicroPython (once)

Download the latest `ESP8266_GENERIC` `.bin` from
<https://micropython.org/download/ESP8266_GENERIC/>, then:

```bash
scripts/flash-micropython.sh ~/Downloads/ESP8266_GENERIC-xxxx.bin
```

This erases the board. The script asks before it does.

### 3. Deploy the firmware

```bash
cp firmware/config.example.py firmware/config.py   # then add your Wi-Fi name/password
scripts/deploy.sh
```

The LED blinks twice when the board is ready. To see its IP address:

```bash
uvx mpremote repl
```

Then press the board's RST button. Press `Ctrl-]` to leave.

### 4. Run the host

```bash
cd host
swift run -c release bass-led --host <board-ip>
```

Without `--host` it broadcasts to the whole network. That works, but packets are
slower and less reliable over Wi-Fi, so use the IP when you can.

The first run asks for **Screen & System Audio Recording** permission for your terminal
app. Allow it in System Settings → Privacy & Security, then run again.

## Tuning

Change these while music plays:

| Key | Setting | Default | What it does |
|---|---|---|---|
| ↑ / ↓ | sensitivity | 1.4 | A hit is bass above this × the last second's average. Lower means more pulses. |
| ← / → | delay | 200 ms | Holds the LED back to match Bluetooth headphones. Use 0 for wired or speakers. |
| [ / ] | fade | 150 ms | How long each flash takes to fade out. |
| - / = | bass high cutoff | 150 Hz | Lower means only deep kicks; higher includes the bassline. |
| m | mode | both | `pulse` (flash on hits), `level` (glow follows bass), `both` |
| q | quit | | |

The same settings work as options. Run `swift run bass-led --help` for the list.

Tips:

- **Electronic, pop, anime songs**: the defaults work well.
- **Acoustic, jazz**: lower the sensitivity, or use `--mode level`.
- **Heavy sub-bass**: `--low 30 --high 80`.
- **Bluetooth earbuds**: set the delay by eye until the flash lands on the kick you hear.

## Protocol

One UDP datagram per frame to port 4210, as ASCII text:

```
<level>,<pulse>,<fade_ms>      e.g.  "96,1,150"
```

| Field | Range | Meaning |
|---|---|---|
| level | 0–255 | Bass amount now, relative to the recent peak (soft glow) |
| pulse | 0 / 1 | 1 = bass hit, flash to full brightness |
| fade_ms | ms | Flash fade-out time |

The board turns the LED off after 2 s without packets.

## Restore the original program

```bash
uvx esptool --port /dev/cu.usbserial-XXXX write-flash 0 backups/flash-YYYYMMDD-HHMMSS.bin
```
