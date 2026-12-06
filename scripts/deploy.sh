#!/usr/bin/env bash
# Copy firmware/ to the board and restart it.

source "$(dirname "$0")/_common.sh"

if [[ ! -f "$ROOT/firmware/config.py" ]]; then
    echo "Missing firmware/config.py. Copy firmware/config.example.py and add your Wi-Fi." >&2
    exit 1
fi

port="$(find_port)"
cd "$ROOT/firmware"

mpremote connect "$port" \
    fs cp config.py :config.py + \
    fs cp boot.py :boot.py + \
    fs cp main.py :main.py + \
    reset

echo "Deployed. Watch the board's output with:  uvx mpremote connect $port repl"
