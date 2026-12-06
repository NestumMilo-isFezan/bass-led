#!/usr/bin/env bash
# Erase the board and install MicroPython.
#
# Usage: scripts/flash-micropython.sh path/to/ESP8266_GENERIC-xxxx.bin
# Get the .bin from https://micropython.org/download/ESP8266_GENERIC/
#
# This ERASES everything on the board. Run scripts/backup.sh first.

source "$(dirname "$0")/_common.sh"

fw="${1:-}"
if [[ -z "$fw" || ! -f "$fw" ]]; then
    echo "Usage: $0 path/to/ESP8266_GENERIC-xxxx.bin" >&2
    exit 1
fi

port="$(find_port)"

if ! ls "$ROOT"/backups/*.bin >/dev/null 2>&1; then
    echo "No backup in backups/. Run scripts/backup.sh first, or press Enter to flash anyway."
    read -r
fi

read -r -p "Erase $port and flash $(basename "$fw")? [y/N] " ok
[[ "$ok" == "y" || "$ok" == "Y" ]] || { echo "Cancelled."; exit 1; }

esptool --port "$port" erase-flash
# NodeMCU boards with odd flash chips may need: --flash-mode dout
esptool --port "$port" --baud 460800 write-flash --flash-size detect 0 "$fw"
echo "Done. Next: scripts/deploy.sh"
