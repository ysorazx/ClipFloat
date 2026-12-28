#!/usr/bin/env bash
# ClipFloat — Clean user-space uninstaller.
# Pass --purge to also delete saved clipboard history, blobs, and config.
set -euo pipefail

BIN_DIR="${HOME}/.local/bin"
AUTOSTART_FILE="${XDG_CONFIG_HOME:-${HOME}/.config}/autostart/clipfloat.desktop"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/clipfloat"
APP_DIR="${DATA_DIR}/app"
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [ -x "${BIN_DIR}/clipfloat" ]; then
    "${BIN_DIR}/clipfloat" --stop >/dev/null 2>&1 || true
fi

# Remove GNOME custom shortcuts if gsettings is available
SRC_CAND="${APP_DIR}"
[ -d "${SRC_CAND}/clipfloat" ] || SRC_CAND="${PROJECT_DIR}/src"
if [ -d "${SRC_CAND}/clipfloat" ] && command -v python3 >/dev/null 2>&1; then
    PYTHONPATH="${SRC_CAND}" python3 -c '
from clipfloat.hotkey_manager import unregister_gnome_hotkey
unregister_gnome_hotkey()
' >/dev/null 2>&1 || true
fi

rm -rf "${APP_DIR}" "${DATA_DIR}/venv"
rm -f "${BIN_DIR}/clipfloat" "${BIN_DIR}/clipfloat-trigger" "${AUTOSTART_FILE}"
echo "Removed ClipFloat binaries, app files, hotkeys, and autostart entry."

if [ "${1:-}" = "--purge" ]; then
    rm -rf "${DATA_DIR}"
    echo "Purged all history, caches, and config at ${DATA_DIR}."
else
    echo "Clipboard history & config preserved at ${DATA_DIR} (run './uninstall.sh --purge' to wipe)."
fi
