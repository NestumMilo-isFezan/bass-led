# bass-led

Make an ESP8266's built-in LED pulse to the bass of whatever your Mac is playing:
Apple Music, Spotify, a browser tab, anything.

![bass-led flow: music app → host on the Mac (capture, bass band, hit detect, delay) → UDP over Wi-Fi → ESP8266 firmware (receive, LED PWM)](docs/diagrams/flow.svg)

- **host/**: `bass-led`, a Rust tool with a terminal UI (ratatui). It captures system
  audio with ScreenCaptureKit, finds bass hits (40–150 Hz by default), and sends a small
  UDP packet about every 10 ms. It also checks the board's health over Wi-Fi and manages
  the board over USB.
- **firmware/**: MicroPython on the board. It receives packets, drives the LED with PWM,
  and answers health checks.
- **scripts/**: backup and MicroPython flashing helpers (`esptool` through `uvx`). They
  will move into `bass-led` too; see [Roadmap](#roadmap).

## Requirements

- An ESP8266 board (NodeMCU / Wemos D1 mini) and a USB **data** cable
- macOS 13+, Rust (`cargo --version`), Xcode Command Line Tools
- [`uv`](https://docs.astral.sh/uv/), only for the backup and flashing scripts
- The Mac and the board on the same **2.4 GHz** Wi-Fi network (the ESP8266 can't use 5 GHz)

## Setup

### 1. Build and install `bass-led`

```bash
cargo install --path host
```

This puts `bass-led` in `~/.cargo/bin`. From inside `host/` you can also use
`cargo run --release -- <args>`.

### 2. Back up the board (once)

```bash
scripts/backup.sh
```

Saves the board's whole flash to `backups/` (gitignored), so you can restore the old program later.

### 3. Install MicroPython (once)

Download the latest `ESP8266_GENERIC` `.bin` from
<https://micropython.org/download/ESP8266_GENERIC/>, then:

```bash
scripts/flash-micropython.sh ~/Downloads/ESP8266_GENERIC-xxxx.bin
```

This erases the board. The script asks before it does.

### 4. Install the app

Put your Wi-Fi details in `.env` (gitignored):

```bash
cp .env.example .env        # then fill in WIFI_SSID and WIFI_PASSWORD
```

Plug the board in with USB, then:

```bash
bass-led board install app
```

It shows what it will write and asks first. It copies `boot.py` and `main.py` (built into
`bass-led`), writes `config.py` with your Wi-Fi details, restarts the board, and checks
that the board answers on Wi-Fi. The password is never printed. Environment variables
`WIFI_SSID` / `WIFI_PASSWORD` win over `.env`.

### 5. Run it

```bash
bass-led
```

It finds the board on the network by itself. To skip the search, give the IP:
`bass-led --host 192.168.1.42`.

The first run asks for two permissions for your terminal app. Allow both, then quit and
reopen the terminal app and run again:

- **Screen & System Audio Recording**, to hear what the Mac plays
- **Local Network**, to reach the board

macOS Terminal asks for both. Terminals built into other apps may not ask, so use
Terminal if the LED stays dark.

## The terminal UI

A sidebar picks one of four screens. It always shows the board's status.

```
┌ bass-led ────────────┐┌ Bass ─────────────────────────────────────────────────┐
│▸ 1 Dashboard         ││██████████████████████        level  52%               │
│  2 ● Listening       ││ ██ HIT    total 212   tempo ~124 bpm                  │
│  3 Capture           ││▂▃█▅▂▁▂▇█▃▂▁▁▂█▆▃▂▁▂▃█▅▂▁▂▃█▅▂▁▂▇█▃▂▁▁▂█▆▃▂▁▂▃█▅▂▁▂▃▅  │
│  4 Board             │└───────────────────────────────────────────────────────┘
│                      │┌ Spectrum bass band 40–150 Hz highlighted ─────────────┐
│ board                ││ ▆▆▆▆ ████ ████ ████ ▇▇▇▇ ▅▅▅▅ ▃▃▃▃ ▂▂▂▂ ▁▁▁▁           │
│ ● online  fw 0.3.0   ││  25   35   45   55   65   80  100  120  150  180 ...  │
│ 192.168.1.42         ││                                                       │
│ ▂▄▆█ -54 dBm         ││                                                       │
│ delivered 99.6%      ││                                                       │
└──────────────────────┘└───────────────────────────────────────────────────────┘
 ↑↓ menu  space listen  1-4 jump  q quit
```

| Screen | What it shows |
|---|---|
| **Dashboard** | Bass level, hits, a rough tempo, the last few seconds, and a 25–270 Hz spectrum |
| **Listening** | Start or stop capture. Stopping turns the LED off |
| **Capture** | How hits are found: sensitivity, bass range, cooldown |
| **Board** | Health (firmware, signal, uptime, restarts, packets, memory), where packets go, and how the LED reacts |

| Key | Action |
|---|---|
| `1`–`4`, `↑` `↓` | Pick a screen |
| `Tab` | Edit the settings on Capture or Board; `Esc` goes back |
| `←` `→` | Change the selected setting |
| `Enter` | Type a Board IP or port; run **Find boards** |
| `r` | Reset this screen's settings to how they started |
| `Space` | Start or stop listening, from any screen |
| `q` | Quit. The terminal is left exactly as it was, and the LED turns off |

When the output is piped, `bass-led` prints one plain status line per second instead.

### Settings

Changes apply immediately. The same settings work as options; run `bass-led --help`.

| Setting | Screen | Default | What it does |
|---|---|---|---|
| Sensitivity | Capture | 1.40× | A hit is bass above this × the last second's average. Lower means more pulses. |
| Bass from / to | Capture | 40–150 Hz | Which frequencies count as bass. Lower "to" means only deep kicks. |
| Cooldown | Capture | 120 ms | Minimum time between two hits. |
| Board IP / UDP port | Board | auto / 4210 | Where packets go. `auto` searches the network. |
| LED mode | Board | both | `pulse` (flash on hits), `level` (glow follows bass), `both`. |
| Fade | Board | 150 ms | How long each flash takes to fade out. |
| Delay | Board | 200 ms | Holds the LED back to match Bluetooth headphones. Use 0 for wired or speakers. |

Tips:

- **Electronic, pop, anime songs**: the defaults work well.
- **Acoustic, jazz**: lower the sensitivity, or use `--mode level`.
- **Heavy sub-bass**: `--low 30 --high 80`.
- **Bluetooth earbuds**: set the delay by eye until the flash lands on the kick you hear.

## Commands

| Command | What it does |
|---|---|
| `bass-led` | The terminal UI (same as `bass-led run`) |
| `bass-led health [--host IP] [--json]` | Asks a board how it is doing. Exits with 1 if it doesn't answer |
| `bass-led discover [--json]` | Lists the bass-led boards on the local network |
| `bass-led board detect` | Over USB: chip, flash, MicroPython and app version, storage, memory |
| `bass-led board files` | Over USB: the files on the board |
| `bass-led board repl` | Over USB: a live Python prompt. `Ctrl-]` exits |
| `bass-led board install app [--yes]` | Over USB: installs the app and Wi-Fi details (see Setup) |
| `bass-led board wipe --app [--yes]` | Over USB: deletes the app files. MicroPython stays |

The `board` commands find the USB port by themselves (CH340, CP2102, CH9102 and FTDI
chips); `--serial /dev/cu.xxx` picks one. They briefly stop the app on the board and
start it again when they finish. `install` and `wipe` show what they change and ask
first; `--yes` skips the question.

```
$ bass-led discover
IP               FIRMWARE           SIGNAL               UPTIME    MAC
192.168.1.42     bass-led 0.3.0     -42 dBm ▂▄▆█ strong  5m 42s    40:f5:20:xx:xx:xx
```

## Protocol

UDP port 4210. LED packets are ASCII text, one per datagram:

```
<level>,<pulse>,<fade_ms>      e.g.  "96,1,150"
```

| Field | Range | Meaning |
|---|---|---|
| level | 0–255 | Bass amount now, relative to the recent peak (soft glow) |
| pulse | 0 / 1 | 1 = bass hit, flash to full brightness |
| fade_ms | ms | Flash fade-out time |

The board turns the LED off after 2 s without packets.

Sending `?health` gets one JSON line back, for example:

```json
{"app": "bass-led", "fw": "0.3.0", "mpy": "1.29.0", "ip": "192.168.1.42",
 "mac": "40:f5:20:xx:xx:xx", "rssi": -54, "uptime_s": 760, "free_mem": 30688,
 "packets": 48628, "hits": 754, "idle_ms": 5, "reset": "soft"}
```

`reset` says why the board last restarted: `power_on`, `hard`, `soft`, `wdt`, `exception`,
`soft_wdt` or `deep_sleep`. The board answers at most 10 health requests a second.

Try it without the host:

```bash
echo -n '?health' | nc -u -w1 192.168.1.42 4210
```

## Troubleshooting

- **The sidebar says `● offline`.** The board doesn't answer. Check that it has power and
  is on 2.4 GHz Wi-Fi. `bass-led board detect` over USB shows whether the app is installed.
- **"delivered" is low, or 0%.** Packets leave the Mac but don't reach the board. Restart
  `bass-led`, and check the Local Network permission below.
- **A red `No route to host` message.** macOS blocks local network access for your
  terminal app. Allow it in System Settings → Privacy & Security → Local Network, then
  quit and reopen the app. (`ping` still works in that case, because it is exempt.)
- **The search finds no board.** Many routers throttle or drop broadcast traffic. The
  search also asks every address on your subnet directly, so give it a second try with
  Board → Find boards, or use `--host`.
- **"restarts seen" keeps going up.** The Health panel shows the reason. `power_on` means
  power was cut (cable or USB port); `wdt` or `exception` means the firmware crashed.
- **The board doesn't join Wi-Fi.** The ESP8266 supports only 2.4 GHz networks with WPA2.
  `bass-led board install app` reports a Wi-Fi timeout when this happens.
- **`board` commands can't open the port.** Another program (a serial monitor,
  `mpremote`) is using it. Close it and try again.

## Restore the original program

```bash
uvx esptool --port /dev/cu.usbserial-XXXX write-flash 0 backups/flash-YYYYMMDD-HHMMSS.bin
```

## Roadmap

- [x] Rust host with a live dashboard
- [x] Firmware version and `?health` reply
- [x] Terminal UI menu: Dashboard, Listening, Capture, Board; clean exit
- [x] Board health in the UI, `health`, `discover`, finding the board automatically
- [x] USB tools: `board detect`, `files`, `repl`, `install app`, `wipe --app`
- [ ] Flash tools through esptool: `board backup`, `board restore`, `board install micropython`, `board wipe --all`
- [ ] Remove `scripts/` once `bass-led` covers backup and flashing
