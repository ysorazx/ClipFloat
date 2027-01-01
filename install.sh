#!/usr/bin/env bash
# ClipFloat v4.0.0 — Pure-Rust, zero-sudo, cross-distro user-space installer for Linux.
#
# Automatically detects any older/existing ClipFloat installation (including legacy Python
# v1.x/v2.x/v3.x or earlier Rust v4.x installs), kills all running ClipFloat daemons/processes,
# completely wipes the old installation out of existence, and installs fresh from this repo.
#
# Usage:
#   ./install.sh             Build in /tmp (protects $HOME quota), wipe any older install, install fresh
#   ./install.sh --keep-data Preserve history.db, blobs, and config.json (still wipes old bins/legacy app/venv)
#   ./install.sh --no-start  Install without launching the background daemon
#   ./install.sh --offline   Build using locally cached Cargo crates only
set -euo pipefail

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CONFIG_HOME="${XDG_CONFIG_HOME:-${HOME}/.config}"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/clipfloat"
BIN_DIR="${HOME}/.local/bin"
CARGO_BIN_DIR="${HOME}/.cargo/bin"
AUTOSTART_DIR="${CONFIG_HOME}/autostart"
AUTOSTART_FILE="${AUTOSTART_DIR}/clipfloat.desktop"
UID_NUM="${UID:-$(id -u)}"
BUILD_DIR="${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/clipfloat-build-${UID_NUM}}"

SOCK_RUNTIME=""
if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -d "${XDG_RUNTIME_DIR}" ]; then
    SOCK_RUNTIME="${XDG_RUNTIME_DIR}/clipfloat.sock"
fi
SOCK_TMP="/tmp/clipfloat-${UID_NUM}.sock"

START_DAEMON=1
OFFLINE_FLAG=""
KEEP_DATA=0

for arg in "$@"; do
    case "$arg" in
        --no-start)  START_DAEMON=0 ;;
        --offline)   OFFLINE_FLAG="--offline" ;;
        --keep-data) KEEP_DATA=1 ;;
        -h|--help)
            sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "Unknown option: $arg (use --help)" >&2
            exit 1
            ;;
    esac
done

# Determine whether HOME is the user's real login home or an isolated custom HOME (e.g. test sandbox).
LOGIN_HOME="$(getent passwd "${UID_NUM}" 2>/dev/null | cut -d: -f6 || true)"
SCOPED_HOME=""
if [ -n "${LOGIN_HOME}" ] && [ "${HOME%/}" != "${LOGIN_HOME%/}" ]; then
    SCOPED_HOME="${HOME%/}"
fi

# Collect this installer's ancestor PIDs so process cleanup never touches ourselves or our parent shell.
build_protected_pids() {
    local cur="$$"
    local list=" "
    local i=0
    while [ "${cur}" -gt 1 ] && [ "${i}" -lt 64 ]; do
        list="${list}${cur} "
        local ppid=""
        ppid="$(sed -nE 's/.*\) [^ ]+ ([0-9]+) .*/\1/p' "/proc/${cur}/stat" 2>/dev/null || true)"
        [ -n "${ppid}" ] && [ "${ppid}" -gt 1 ] 2>/dev/null || break
        cur="${ppid}"
        i=$((i + 1))
    done
    echo "${list}"
}

# Scan /proc for any running ClipFloat process (native Rust daemon/trigger OR legacy Python v1/v2/v3).
find_running_clipfloat_pids() {
    local protected
    protected="$(build_protected_pids)"
    local p pid cmdline argv0 base matched
    for p in /proc/[0-9]*; do
        [ -d "${p}" ] || continue
        pid="${p#/proc/}"
        case "${protected}" in
            *" ${pid} "*) continue ;;
        esac
        # Owned by current user only
        local puid=""
        puid="$(stat -c %u "${p}" 2>/dev/null || true)"
        [ "${puid}" = "${UID_NUM}" ] || continue
        [ -r "${p}/cmdline" ] || continue

        cmdline="$(tr '\0' '\n' < "${p}/cmdline" 2>/dev/null || true)"
        [ -n "${cmdline}" ] || continue
        argv0="$(printf '%s\n' "${cmdline}" | head -n 1)"
        base="$(basename "${argv0}" 2>/dev/null || true)"
        base="${base,,}"

        # Skip shells, build tools, editors, test harnesses, and --uninstall/--stop helpers
        case "${base}" in
            sh|bash|dash|zsh|fish|cargo|rustc|git|grep|rg) continue ;;
            *integration_and_stress*|*ui_interactive_test*) continue ;;
        esac
        if printf '%s\n' "${cmdline}" | grep -qxE -- '--uninstall|--stop'; then
            continue
        fi

        matched=0
        if [ "${base}" = "clipfloat-trigger" ]; then
            matched=1
        elif [ "${base}" = "clipfloat" ]; then
            local arg_count
            arg_count="$(printf '%s\n' "${cmdline}" | wc -l)"
            if [ "${arg_count}" -le 1 ] || printf '%s\n' "${cmdline}" | grep -qxE -- '--daemon|--toggle|--show|--dump|--quick-dump|--show-dump'; then
                matched=1
            fi
        elif [[ "${base}" == python* ]]; then
            if printf '%s\n' "${cmdline}" | grep -qE '(^clipfloat\.main$|clipfloat/main\.py$)'; then
                matched=1
            fi
        fi

        [ "${matched}" -eq 1 ] || continue

        # If running inside an isolated custom HOME (tests), only match processes for that HOME
        if [ -n "${SCOPED_HOME}" ]; then
            if ! printf '%s\n' "${cmdline}" | grep -qF "${SCOPED_HOME}" && \
               ! tr '\0' '\n' < "${p}/environ" 2>/dev/null | grep -qxF "HOME=${SCOPED_HOME}"; then
                continue
            fi
        fi

        echo "${pid}"
    done
    return 0
}

kill_all_running_clipfloat() {
    local main_bin="${1:-}"
    # 1. Try graceful IPC stop using the freshly built Rust binary (never trust a broken old launcher!)
    if [ -n "${main_bin}" ] && [ -x "${main_bin}" ]; then
        "${main_bin}" --stop >/dev/null 2>&1 || true
    elif [ -x "${BIN_DIR}/clipfloat" ]; then
        "${BIN_DIR}/clipfloat" --stop >/dev/null 2>&1 || true
    fi

    # Wait briefly for graceful IPC exit
    local waited=0
    local pids
    while [ "${waited}" -lt 8 ]; do
        pids="$(find_running_clipfloat_pids)"
        [ -z "${pids}" ] && break
        sleep 0.1
        waited=$((waited + 1))
    done

    # 2. Send SIGTERM to any remaining ClipFloat processes (including broken legacy Python daemons)
    pids="$(find_running_clipfloat_pids)"
    if [ -n "${pids}" ]; then
        echo "  Terminating running ClipFloat process(es): ${pids//$'\n'/ }..."
        # shellcheck disable=SC2086
        kill -TERM ${pids} 2>/dev/null || true
        waited=0
        while [ "${waited}" -lt 15 ]; do
            pids="$(find_running_clipfloat_pids)"
            [ -z "${pids}" ] && break
            sleep 0.1
            waited=$((waited + 1))
        done
    fi

    # 3. Escalate to SIGKILL for stubborn / frozen daemons
    pids="$(find_running_clipfloat_pids)"
    if [ -n "${pids}" ]; then
        echo "  Force-killing stubborn ClipFloat process(es): ${pids//$'\n'/ }..."
        # shellcheck disable=SC2086
        kill -KILL ${pids} 2>/dev/null || true
        sleep 0.2
    fi

    # 4. Remove stale IPC sockets so the fresh daemon always binds cleanly
    if [ -n "${SOCK_RUNTIME}" ]; then
        rm -f "${SOCK_RUNTIME}"
    fi
    if [ -z "${SCOPED_HOME}" ]; then
        rm -f "${SOCK_TMP}"
    fi
}

has_desktop_hotkeys() {
    if [ -z "${SCOPED_HOME}" ] && command -v gsettings >/dev/null 2>&1; then
        local cur
        cur="$(gsettings get org.gnome.settings-daemon.plugins.media-keys custom-keybindings 2>/dev/null || true)"
        [[ "${cur}" == *"/clipfloat"* ]] && return 0
        cur="$(gsettings get org.cinnamon.desktop.keybindings custom-list 2>/dev/null || true)"
        [[ "${cur}" == *"clipfloat"* ]] && return 0
    fi
    for cfg in \
        "${CONFIG_HOME}/kglobalshortcutsrc" \
        "${CONFIG_HOME}/khotkeysrc" \
        "${CONFIG_HOME}/hypr/hyprland.conf" \
        "${CONFIG_HOME}/sway/config" \
        "${CONFIG_HOME}/i3/config" \
        "${HOME}/.xbindkeysrc"; do
        if [ -f "${cfg}" ] && grep -qi "clipfloat" "${cfg}" 2>/dev/null; then
            return 0
        fi
    done
    return 1
}

detect_existing_installation() {
    local reasons=()
    local running_pids
    running_pids="$(find_running_clipfloat_pids)"
    if [ -n "${running_pids}" ]; then
        reasons+=("running daemon/process(es): ${running_pids//$'\n'/, }")
    fi

    if [ -e "${BIN_DIR}/clipfloat" ]; then
        if [ -f "${BIN_DIR}/clipfloat" ] && head -c 2 "${BIN_DIR}/clipfloat" 2>/dev/null | grep -q '^#!'; then
            reasons+=("legacy Python launcher (${BIN_DIR}/clipfloat)")
        else
            reasons+=("existing binary (${BIN_DIR}/clipfloat)")
        fi
    fi
    if [ -e "${BIN_DIR}/clipfloat-trigger" ]; then reasons+=("existing trigger (${BIN_DIR}/clipfloat-trigger)"); fi
    if [ -e "${CARGO_BIN_DIR}/clipfloat" ]; then reasons+=("stale cargo binary (${CARGO_BIN_DIR}/clipfloat)"); fi
    if [ -e "${CARGO_BIN_DIR}/clipfloat-trigger" ]; then reasons+=("stale cargo trigger (${CARGO_BIN_DIR}/clipfloat-trigger)"); fi
    if [ -d "${DATA_DIR}/app" ]; then reasons+=("legacy Python app dir (${DATA_DIR}/app)"); fi
    if [ -d "${DATA_DIR}/venv" ]; then reasons+=("legacy Python venv (${DATA_DIR}/venv)"); fi
    if [ -d "${DATA_DIR}" ] && [ ! -d "${DATA_DIR}/app" ] && [ ! -d "${DATA_DIR}/venv" ]; then reasons+=("existing data dir (${DATA_DIR})"); fi
    if [ -e "${AUTOSTART_FILE}" ]; then reasons+=("existing autostart (${AUTOSTART_FILE})"); fi
    if [ -n "${SOCK_RUNTIME}" ] && [ -e "${SOCK_RUNTIME}" ]; then reasons+=("existing IPC socket (${SOCK_RUNTIME})"); fi
    if [ -z "${SCOPED_HOME}" ] && [ -e "${SOCK_TMP}" ]; then
        reasons+=("existing IPC socket (${SOCK_TMP})")
    fi
    if has_desktop_hotkeys; then
        reasons+=("existing desktop hotkey bindings")
    fi

    if [ "${#reasons[@]}" -eq 0 ]; then
        return 1
    fi
    local old_ver=""
    if [ -f "${DATA_DIR}/.version.json" ]; then
        old_ver="$(awk -F'"' '/"version"/{print $4; exit}' "${DATA_DIR}/.version.json" 2>/dev/null || true)"
    elif [ -f "${DATA_DIR}/app/.version.json" ]; then
        old_ver="$(awk -F'"' '/"version"/{print $4; exit}' "${DATA_DIR}/app/.version.json" 2>/dev/null || true)"
    fi
    if [ -n "${old_ver}" ]; then
        echo "  Detected previous ClipFloat v${old_ver}:"
    else
        echo "  Detected previous ClipFloat installation:"
    fi
    local r
    for r in "${reasons[@]}"; do
        echo "    - ${r}"
    done
    return 0
}

wipe_existing_installation() {
    local main_bin="$1"
    # 1. Kill every running ClipFloat process first
    kill_all_running_clipfloat "${main_bin}"

    if [ "${KEEP_DATA}" -eq 1 ]; then
        echo "  --keep-data set: wiping old binaries, legacy Python app/venv, autostart & sockets (preserving history/config)..."
        rm -rf "${DATA_DIR}/app" "${DATA_DIR}/venv" \
               "${DATA_DIR}/.version.json" "${DATA_DIR}/clipfloat-tray.png"
        rm -f "${BIN_DIR}/clipfloat" "${BIN_DIR}/clipfloat-trigger" \
              "${BIN_DIR}"/clipfloat*.new "${BIN_DIR}"/.clipfloat*.new \
              "${CARGO_BIN_DIR}/clipfloat" "${CARGO_BIN_DIR}/clipfloat-trigger" \
              "${AUTOSTART_FILE}"
        if [ -n "${SOCK_RUNTIME}" ]; then rm -f "${SOCK_RUNTIME}"; fi
        if [ -z "${SCOPED_HOME}" ]; then rm -f "${SOCK_TMP}"; fi
        return 0
    fi

    echo "  Wiping previous ClipFloat installation completely before fresh install..."
    # Run fresh binary's --uninstall for thorough multi-DE hotkey + file cleanup
    if [ -z "${SCOPED_HOME}" ]; then
        "${main_bin}" --uninstall >/dev/null 2>&1 || true
    else
        # Inside isolated test HOME, run uninstall.sh or scoped manual wipe so host gsettings/daemons stay untouched
        for wm_cfg in \
            "${CONFIG_HOME}/hypr/hyprland.conf" \
            "${CONFIG_HOME}/sway/config" \
            "${CONFIG_HOME}/i3/config"; do
            if [ -f "${wm_cfg}" ] && grep -qi "clipfloat" "${wm_cfg}" 2>/dev/null; then
                grep -vi "clipfloat" "${wm_cfg}" > "${wm_cfg}.cf_tmp" || true
                mv -f "${wm_cfg}.cf_tmp" "${wm_cfg}"
            fi
        done
    fi

    # Belt-and-suspenders filesystem wipe so zero remnants of v1/v2/v3/v4 can ever survive
    if [ -d "${DATA_DIR}" ]; then
        chmod -R u+w "${DATA_DIR}" 2>/dev/null || true
    fi
    rm -rf "${DATA_DIR}"
    rm -f "${BIN_DIR}/clipfloat" "${BIN_DIR}/clipfloat-trigger" \
          "${BIN_DIR}"/clipfloat*.new "${BIN_DIR}"/.clipfloat*.new \
          "${CARGO_BIN_DIR}/clipfloat" "${CARGO_BIN_DIR}/clipfloat-trigger" \
          "${AUTOSTART_FILE}"
    if [ -n "${SOCK_RUNTIME}" ]; then rm -f "${SOCK_RUNTIME}"; fi
    if [ -z "${SCOPED_HOME}" ]; then rm -f "${SOCK_TMP}"; fi
}

# ── 1. Verify Rust toolchain & GTK3 dev pkg-config ───────────────────────────
if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
    echo "Error: Rust toolchain (cargo + rustc 1.75+) is required to build ClipFloat." >&2
    echo "Zero-sudo install : curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
    exit 1
fi

if ! command -v pkg-config >/dev/null 2>&1 || ! pkg-config --exists gtk+-3.0 sqlite3 openssl; then
    echo "Warning: pkg-config could not verify one of: gtk+-3.0, sqlite3, openssl." >&2
    echo "  Debian / Ubuntu : sudo apt install libgtk-3-dev libsqlite3-dev libssl-dev pkg-config" >&2
    echo "  Fedora          : sudo dnf install gtk3-devel sqlite-devel openssl-devel pkgconf" >&2
    echo "  Arch / Manjaro  : sudo pacman -S gtk3 sqlite openssl pkgconf" >&2
fi

# ── 2. Build optimized pure-Rust release binaries FIRST in /tmp ──────────────
# (Building before wiping ensures a failed build never leaves the user without an install.)
echo "[1/6] Building optimized Rust binaries (clipfloat + clipfloat-trigger)..."
CARGO_TARGET_DIR="${BUILD_DIR}" cargo build --release --locked --bins ${OFFLINE_FLAG} --manifest-path "${PROJECT_DIR}/Cargo.toml"

MAIN_BIN="${BUILD_DIR}/release/clipfloat"
TRIG_BIN="${BUILD_DIR}/release/clipfloat-trigger"
if [ ! -x "${MAIN_BIN}" ] || [ ! -x "${TRIG_BIN}" ]; then
    echo "Error: Expected release binaries were not produced in ${BUILD_DIR}/release/" >&2
    exit 1
fi

# ── 3. Detect & completely wipe any older ClipFloat installation + processes ─
echo "[2/6] Checking for older/existing ClipFloat installations..."
if detect_existing_installation; then
    wipe_existing_installation "${MAIN_BIN}"
    echo "  Previous ClipFloat installation wiped cleanly."
else
    echo "  No prior ClipFloat installation found — proceeding with fresh install."
fi

# ── 4. Install fresh binaries & metadata into clean user-space dirs ──────────
echo "[3/6] Installing fresh Rust binaries into ${BIN_DIR}..."
mkdir -p "${BIN_DIR}" "${AUTOSTART_DIR}" "${DATA_DIR}"

install -m 755 "${MAIN_BIN}" "${BIN_DIR}/clipfloat.new"
mv -f "${BIN_DIR}/clipfloat.new" "${BIN_DIR}/clipfloat"

install -m 755 "${TRIG_BIN}" "${BIN_DIR}/clipfloat-trigger.new"
mv -f "${BIN_DIR}/clipfloat-trigger.new" "${BIN_DIR}/clipfloat-trigger"

# Ensure config.json exists with current defaults (auto-updates ON, reboot unpinned wipe ON)
"${BIN_DIR}/clipfloat" --migrate-config >/dev/null 2>&1 || true

# Record installed version + git commit SHA for HTTPS self-updater
GIT_SHA=""
if [ -d "${PROJECT_DIR}/.git" ] && command -v git >/dev/null 2>&1; then
    GIT_SHA="$(git -C "${PROJECT_DIR}" rev-parse HEAD 2>/dev/null || true)"
fi
APP_VER="$(awk -F'"' '/^version =/{print $2; exit}' "${PROJECT_DIR}/Cargo.toml" || echo "4.0.0")"
cat > "${DATA_DIR}/.version.json" <<EOF
{
  "version": "${APP_VER}",
  "commit": "${GIT_SHA}",
  "updated_at": $(date +%s)
}
EOF

# ── 5. Login autostart + Multi-DE Global Hotkeys ─────────────────────────────
echo "[4/6] Writing login autostart entry at ${AUTOSTART_FILE}..."
"${BIN_DIR}/clipfloat" --setup-autostart

echo "[5/6] Registering global hotkeys (Win+V popup & Win+Alt+V instant dump)..."
if [ -z "${SCOPED_HOME}" ]; then
    "${BIN_DIR}/clipfloat" --setup-hotkey || true
    "${BIN_DIR}/clipfloat" --setup-dump-hotkey || true
else
    echo "  Skipping desktop gsettings registration inside isolated test HOME."
fi

# ── 6. Launch fresh background daemon & verify running binary ────────────────
if [ "${START_DAEMON}" -eq 1 ] && { [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; }; then
    echo "[6/6] Starting ClipFloat pure-Rust background daemon..."
    STATUS_OUT="$("${BIN_DIR}/clipfloat" --start || true)"
    if [ -n "${STATUS_OUT}" ]; then
        echo "${STATUS_OUT}"
        NEW_PID="$(printf '%s\n' "${STATUS_OUT}" | sed -nE 's/.*pid=([0-9]+).*/\1/p' | head -n 1)"
        if [ -n "${NEW_PID}" ] && [ -L "/proc/${NEW_PID}/exe" ]; then
            RUNNING_EXE="$(readlink -f "/proc/${NEW_PID}/exe" 2>/dev/null || true)"
            EXPECTED_EXE="$(readlink -f "${BIN_DIR}/clipfloat" 2>/dev/null || true)"
            if [ -n "${RUNNING_EXE}" ] && [ -n "${EXPECTED_EXE}" ] && [ "${RUNNING_EXE}" != "${EXPECTED_EXE}" ]; then
                echo "Warning: Running daemon PID ${NEW_PID} exe (${RUNNING_EXE}) does not match ${EXPECTED_EXE}!" >&2
            fi
        fi
    else
        echo "  Note: Run 'clipfloat --start' from your desktop session."
    fi
else
    echo "[6/6] Skipping daemon start (--no-start or no active display)."
fi

echo ""
echo "ClipFloat v${APP_VER} (Rust) installed successfully!"
echo "  Binaries             : ${BIN_DIR}/clipfloat + ${BIN_DIR}/clipfloat-trigger"
echo "  Open at mouse cursor : Super + V  (Win + V)"
echo "  Instant Dump Anywhere: Super + Alt + V  (Win + Alt + V)"
echo "  Autostart            : ${AUTOSTART_FILE}"
echo "  Check for updates    : Settings -> App Updates  or  clipfloat --update"
echo "  CLI                  : ${BIN_DIR}/clipfloat --status"

# Warn if another clipfloat earlier in PATH shadows ~/.local/bin/clipfloat
RESOLVED_CF="$(command -v clipfloat 2>/dev/null || true)"
if [ -n "${RESOLVED_CF}" ] && [ "$(readlink -f "${RESOLVED_CF}" 2>/dev/null || true)" != "$(readlink -f "${BIN_DIR}/clipfloat" 2>/dev/null || true)" ]; then
    echo ""
    echo "Warning: Another 'clipfloat' earlier in PATH (${RESOLVED_CF}) shadows ${BIN_DIR}/clipfloat!"
    echo "  Remove ${RESOLVED_CF} or place ${BIN_DIR} earlier in your PATH."
fi

case ":${PATH}:" in
    *":${BIN_DIR}:"*) ;;
    *)
        echo ""
        echo "Tip: Add ${BIN_DIR} to your PATH to run 'clipfloat' from any terminal:"
        echo "  echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.bashrc"
        ;;
esac
