# bass-led

Make an ESP8266's built-in LED pulse to the bass of whatever your Mac is playing:
Apple Music, Spotify, a browser tab, anything.

![bass-led flow: music app → host on the Mac (capture, bass band, hit detect, delay) → UDP over Wi-Fi → ESP8266 firmware (receive, LED PWM)](docs/diagrams/flow.svg)

- **host/**: a Rust command-line tool with a terminal dashboard (ratatui). It captures
  system audio with ScreenCaptureKit, measures the bass energy (40–150 Hz by default),
  and sends a packet about every 10 ms.
- **firmware/**: MicroPython on the board. It receives packets and drives the LED with PWM.
- **scripts/**: back up, flash and deploy helpers. They run `esptool` and `mpremote`
  through `uvx`, so nothing is installed globally.

## Requirements

- An ESP8266 board (NodeMCU / Wemos D1 mini) and a USB **data** cable
- macOS 13+, Rust (`cargo --version`), Xcode Command Line Tools, [`uv`](https://docs.astral.sh/uv/)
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

Give the board your Wi-Fi details in one of two ways:

```bash
cp .env.example .env                               # then add your Wi-Fi name/password
scripts/deploy.sh
```

or set them for one run:

```bash
WIFI_SSID="my-wifi" WIFI_PASSWORD="..." scripts/deploy.sh
```

With env vars, `deploy.sh` generates `config.py`, uploads it, and deletes the local copy.
If you prefer a file in the firmware folder, copy `firmware/config.example.py` to
`firmware/config.py`. When that file exists, it wins over env vars. Both `.env` and
`config.py` are gitignored.

The LED blinks twice when the board is ready. To see its IP address:

```bash
uvx mpremote repl
```

Then press the board's RST button. Press `Ctrl-]` to leave.

### 4. Run the host

```bash
cd host
cargo run --release -- --host <board-ip>
```

Without `--host` it broadcasts to the whole network. That works, but packets are
slower and less reliable over Wi-Fi, so use the IP when you can.

The first run asks for two permissions for your terminal app. Allow both, then quit and
reopen the terminal app and run again:

- **Screen & System Audio Recording**, to hear what the Mac plays
- **Local Network**, to reach the board. Without it the header turns red with
  `● No route to host`.

macOS Terminal asks for both. Terminals built into other apps may not ask, so use
Terminal if the LED stays dark.

## The dashboard

In a terminal, the host shows a full-screen dashboard. When the output is piped, it
prints one plain status line per second instead.

```
 bass-led  → 10.211.43.179:4210                                ● sending  4210 packets
┌ Bass ────────────────────────────────────────────────────────────────────────────┐
│█████████████████████████████████ level  56% ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░│
│ ██ HIT    total 55   tempo ~137 bpm                                              │
│▄▄▆▄▄▃▃▃▆▃▂▁▃█▂▂▂▃█▄▃▄▄█▄▃▂▃▄▁▁▄▁▇▄▃▅▂▅▂▃▄▅█▃▂▃▂▂▁▁ ▁█▇▃▃▃▂▄▄▅▅▅▄▃▂▃▄▅▆▇█▅▃▂▁▂▃▄▅▆│
└──────────────────────────────────────────────────────────────────────────────────┘
┌ Spectrum bass band 40–150 Hz highlighted ────────────────────────────────────────┐
│ ▆▆▆▆   ████   ████   ████   ████   ████   ▆▆▆▆   ▄▄▄▄   ▂▂▂▂   ▂▂▂▂             │
│  25     35     45     55     65     80    100    120    150    180    220    270 │
└──────────────────────────────────────────────────────────────────────────────────┘
┌ Settings ────────────────────────────────────────────────────────────────────────┐
│ ▸ Sensitivity   1.40×       hit when bass > this × recent average                │
│   Bass from     40 Hz                                                            │
│   ...                                                                            │
└──────────────────────────────────────────────────────────────────────────────────┘
 ↑↓ select  ←→ adjust  m mode  r reset  q quit
```

- **Level**: bass amount right now. **Hit** flashes yellow on each detected kick.
- **Recent**: the last ~3 seconds; yellow marks are hits.
- **Tempo**: a rough BPM guess from the gaps between hits.
- **Spectrum**: 25–270 Hz. The bars inside the bass band are highlighted.

## Tuning

Pick a setting with ↑ / ↓ (or k / j) and change it with ← / → (or h / l, - / =).
Changes apply immediately.

| Setting | Default | What it does |
|---|---|---|
| Sensitivity | 1.40× | A hit is bass above this × the last second's average. Lower means more pulses. |
| Bass from / to | 40–150 Hz | Which frequencies count as bass. Lower "to" means only deep kicks. |
| Cooldown | 120 ms | Minimum time between two hits. |
| Fade | 150 ms | How long each flash takes to fade out. |
| Delay | 200 ms | Holds the LED back to match Bluetooth headphones. Use 0 for wired or speakers. |
| Mode | both | `pulse` (flash on hits), `level` (glow follows bass), `both`. `m` cycles it. |

`r` resets everything to the values you started with, and `q` quits.

The same settings work as options. Run `cargo run --release -- --help` for the list.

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

## Troubleshooting

- **LED stays dark, but the host counts hits.** Check the dashboard header.
  A red `● No route to host` means macOS blocks local network access for your terminal app.
  Allow it in System Settings → Privacy & Security → Local Network, then quit and reopen
  the app. (`ping` still works in that case, because it is exempt.)
- **What does the board receive?** Run `uvx mpremote run firmware/main.py`. It prints
  packet and hit counts every 2 s.
- **Board doesn't join Wi-Fi.** The ESP8266 supports only 2.4 GHz networks with WPA2.

## Restore the original program

```bash
uvx esptool --port /dev/cu.usbserial-XXXX write-flash 0 backups/flash-YYYYMMDD-HHMMSS.bin
```
