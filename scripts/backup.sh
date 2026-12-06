#!/usr/bin/env bash
# Save the board's whole flash to backups/, before flashing anything new.
# Restore later with:  uvx esptool --port <port> write-flash 0 backups/<file>.bin

source "$(dirname "$0")/_common.sh"

port="$(find_port)"
mkdir -p "$ROOT/backups"
out="$ROOT/backups/flash-$(date +%Y%m%d-%H%M%S).bin"

echo "Reading flash from $port to $out (about a minute for 4 MB)..."
esptool --port "$port" --baud 460800 read-flash 0 ALL "$out"
echo "Saved: $out"
