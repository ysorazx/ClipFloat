#!/usr/bin/env bash
# ClipFloat — Clean user-space uninstaller.
# Pass --purge to also delete saved clipboard history, blobs, and config inside ~/.ClipFloat.
set -euo pipefail

BIN_DIR="${HOME}/.local/bin"
CONFIG_HOME="${XDG_CONFIG_HOME:-${HOME}/.config}"
AUTOSTART_FILE="${CONFIG_HOME}/autostart/clipfloat.desktop"
CF_HOME="${CLIPFLOAT_HOME:-${HOME}/.ClipFloat}"
LEGACY_DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/clipfloat"
UID_NUM="${UID:-$(id -u)}"
SOCK_RUNTIME=""
if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -d "${XDG_RUNTIME_DIR}" ]; then
    SOCK_RUNTIME="${XDG_RUNTIME_DIR}/clipfloat.sock"
fi
SOCK_TMP="/tmp/clipfloat-${UID_NUM}.sock"

PURGE=0
for arg in "$@"; do
    case "$arg" in
        --purge) PURGE=1 ;;
        -h|--help)
            sed -n '2,3p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            exit 1
            ;;
    esac
done

CF_BIN=""
if [ -x "${CF_HOME}/bin/clipfloat" ]; then
    CF_BIN="${CF_HOME}/bin/clipfloat"
elif [ -x "${BIN_DIR}/clipfloat" ]; then
    CF_BIN="${BIN_DIR}/clipfloat"
fi

if [ "${PURGE}" -eq 1 ] && [ -n "${CF_BIN}" ]; then
    "${CF_BIN}" --uninstall || true
fi

if [ -n "${CF_BIN}" ]; then
    "${CF_BIN}" --stop >/dev/null 2>&1 || true
    sleep 0.25
fi

# Terminate any remaining legacy Python (clipfloat.main) or stubborn Rust ClipFloat daemons
for p in /proc/[0-9]*; do
    [ -d "${p}" ] || continue
    pid="${p#/proc/}"
    [ "${pid}" = "$$" ] || [ "${pid}" = "${PPID}" ] && continue
    [ "$(stat -c %u "${p}" 2>/dev/null || true)" = "${UID_NUM}" ] || continue
    cmd="$(tr '\0' '\n' < "${p}/cmdline" 2>/dev/null || true)"
    [ -n "${cmd}" ] || continue
    b="$(basename "$(printf '%s\n' "${cmd}" | head -n 1)" 2>/dev/null || true)"
    b="${b,,}"
    if { [ "${b}" = "clipfloat" ] && printf '%s\n' "${cmd}" | grep -qxE -- '--daemon|--toggle|--show|--dump|--quick-dump'; } || \
       [ "${b}" = "clipfloat-trigger" ] || \
       { [[ "${b}" == python* ]] && printf '%s\n' "${cmd}" | grep -qE '(^clipfloat\.main$|clipfloat/main\.py$)'; }; then
        kill -TERM "${pid}" 2>/dev/null || true
    fi
done
sleep 0.3

# Multi-DE hotkey cleanup
if command -v gsettings >/dev/null 2>&1; then
    CUR="$(gsettings get org.gnome.settings-daemon.plugins.media-keys custom-keybindings 2>/dev/null || true)"
    if [[ "${CUR}" == *"/clipfloat"* ]]; then
        FILTERED="$(echo "${CUR}" \
            | sed -E "s|'/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat/'(, )?||g; s|'/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat-dump/'(, )?||g; s|, *\]|]|g")"
        [ "${FILTERED}" = "[]" ] && FILTERED="@as []"
        gsettings set org.gnome.settings-daemon.plugins.media-keys custom-keybindings "${FILTERED}" >/dev/null 2>&1 || true
    fi
    for p in \
        "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat/" \
        "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat-dump/"; do
        for k in name command binding; do
            gsettings reset "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:${p}" "${k}" >/dev/null 2>&1 || true
        done
    done

    CUR_CIN="$(gsettings get org.cinnamon.desktop.keybindings custom-list 2>/dev/null || true)"
    if [[ "${CUR_CIN}" == *"clipfloat"* ]]; then
        FILT_CIN="$(echo "${CUR_CIN}" \
            | sed -E "s|'clipfloat-toggle'(, )?||g; s|'clipfloat-dump'(, )?||g; s|, *\]|]|g")"
        [ "${FILT_CIN}" = "[]" ] && FILT_CIN="@as []"
        gsettings set org.cinnamon.desktop.keybindings custom-list "${FILT_CIN}" >/dev/null 2>&1 || true
    fi
    for slot in clipfloat-toggle clipfloat-dump; do
        for k in name command binding; do
            gsettings reset "org.cinnamon.desktop.keybindings.custom-keybinding:/org/cinnamon/desktop/keybindings/custom-keybindings/${slot}/" "${k}" >/dev/null 2>&1 || true
        done
    done

    for slot in $(seq 1 12); do
        CMD_VAL="$(gsettings get org.mate.Marco.keybinding-commands "command-${slot}" 2>/dev/null || true)"
        if [[ "${CMD_VAL,,}" == *"clipfloat"* ]]; then
            gsettings reset org.mate.Marco.keybinding-commands "command-${slot}" >/dev/null 2>&1 || true
            gsettings reset org.mate.Marco.global-keybindings "run-command-${slot}" >/dev/null 2>&1 || true
        fi
    done
fi

if command -v xfconf-query >/dev/null 2>&1; then
    while IFS= read -r line; do
        prop="${line%%[[:space:]]*}"
        if [ -n "${prop}" ] && [[ "${prop}" == /commands/custom/* ]] && [[ "${line,,}" == *"clipfloat"* ]]; then
            xfconf-query -c xfce4-keyboard-shortcuts -p "${prop}" -r >/dev/null 2>&1 || true
        fi
    done < <(xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom -l -v 2>/dev/null || true)
fi

for wm_cfg in \
    "${CONFIG_HOME}/hypr/hyprland.conf" \
    "${CONFIG_HOME}/sway/config" \
    "${CONFIG_HOME}/i3/config"; do
    if [ -f "${wm_cfg}" ] && grep -qi "clipfloat" "${wm_cfg}" 2>/dev/null; then
        grep -vi "clipfloat" "${wm_cfg}" > "${wm_cfg}.cf_tmp" || true
        mv -f "${wm_cfg}.cf_tmp" "${wm_cfg}"
    fi
done

if [ -n "${SOCK_RUNTIME}" ]; then
    rm -f "${SOCK_RUNTIME}"
fi
rm -f "${SOCK_TMP}"

rm -rf "${CF_HOME}/bin" "${LEGACY_DATA_DIR}/app" "${LEGACY_DATA_DIR}/venv"
rm -f "${BIN_DIR}/clipfloat" "${BIN_DIR}/clipfloat-trigger" \
    "${BIN_DIR}"/clipfloat*.new "${BIN_DIR}"/.clipfloat*.new \
    "${HOME}/.cargo/bin/clipfloat" "${HOME}/.cargo/bin/clipfloat-trigger" \
    "${AUTOSTART_FILE}"
echo "Removed ClipFloat binaries, symlinks, hotkeys, IPC socket, and autostart entry."

if [ "${PURGE}" -eq 1 ]; then
    if [ -d "${CF_HOME}" ]; then chmod -R u+w "${CF_HOME}" 2>/dev/null || true; fi
    if [ -d "${LEGACY_DATA_DIR}" ]; then chmod -R u+w "${LEGACY_DATA_DIR}" 2>/dev/null || true; fi
    rm -rf "${CF_HOME}" "${LEGACY_DATA_DIR}"
    echo "Purged all history, caches, and config at ${CF_HOME}."
else
    echo "Clipboard history & config preserved at ${CF_HOME} (run './uninstall.sh --purge' to wipe)."
fi
