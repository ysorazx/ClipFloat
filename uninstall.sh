#!/usr/bin/env bash
# ClipFloat — Clean user-space uninstaller.
# Pass --purge to also delete saved clipboard history, blobs, and config.
set -euo pipefail

BIN_DIR="${HOME}/.local/bin"
AUTOSTART_FILE="${XDG_CONFIG_HOME:-${HOME}/.config}/autostart/clipfloat.desktop"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/clipfloat"

if [ -x "${BIN_DIR}/clipfloat" ]; then
    "${BIN_DIR}/clipfloat" --stop >/dev/null 2>&1 || true
fi

# Remove GNOME custom shortcuts cleanly if gsettings is available
if command -v gsettings >/dev/null 2>&1; then
    CUR="$(gsettings get org.gnome.settings-daemon.plugins.media-keys custom-keybindings 2>/dev/null || true)"
    if [[ "${CUR}" == *"/clipfloat"* ]]; then
        FILTERED="$(echo "${CUR}" \
            | sed -E "s|'/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat/'(, )?||g; s|'/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat-dump/'(, )?||g; s|, *\]|]|g")"
        [ "${FILTERED}" = "[]" ] && FILTERED="@as []"
        gsettings set org.gnome.settings-daemon.plugins.media-keys custom-keybindings "${FILTERED}" >/dev/null 2>&1 || true
    fi
fi

rm -rf "${DATA_DIR}/app" "${DATA_DIR}/venv"
rm -f "${BIN_DIR}/clipfloat" "${BIN_DIR}/clipfloat-trigger" "${AUTOSTART_FILE}"
echo "Removed ClipFloat binaries, hotkeys, and autostart entry."

if [ "${1:-}" = "--purge" ]; then
    rm -rf "${DATA_DIR}"
    echo "Purged all history, caches, and config at ${DATA_DIR}."
else
    echo "Clipboard history & config preserved at ${DATA_DIR} (run './uninstall.sh --purge' to wipe)."
fi
