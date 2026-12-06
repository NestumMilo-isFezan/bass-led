# Shared helpers for the scripts. Source it, don't run it.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# Serial port: $PORT, or the first USB serial device found.
find_port() {
    if [[ -n "${PORT:-}" ]]; then
        echo "$PORT"
        return
    fi
    local p
    p="$(ls /dev/cu.usbserial-* /dev/cu.wchusbserial* /dev/cu.usbmodem* 2>/dev/null | head -n1 || true)"
    if [[ -z "$p" ]]; then
        echo "No board found. Plug it in with a data cable, or set PORT=/dev/cu.xxx" >&2
        exit 1
    fi
    echo "$p"
}

# Run esptool / mpremote via uvx, so nothing is installed globally.
esptool() { uvx esptool "$@"; }
mpremote() { uvx mpremote "$@"; }
