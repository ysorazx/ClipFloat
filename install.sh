#!/usr/bin/env bash
# ClipFloat v4.0.0 — Pure-Rust, zero-sudo, cross-distro user-space installer for Linux.
#
# Installs ClipFloat cleanly inside hidden ~/.ClipFloat/ (with symlinks in ~/.local/bin/).
# Automatically detects any older/existing ClipFloat installation (including legacy Python
# v1.x/v2.x/v3.x or earlier Rust v4.x installs in ~/.local/share/clipfloat or ~/.ClipFloat),
# kills all running ClipFloat daemons/processes, wipes the old installation, and installs fresh.
#
# Usage:
#   ./install.sh             Build in /tmp (protects $HOME quota), wipe any older install, install fresh
#   ./install.sh --keep-data Preserve/migrate history.db, blobs, and config.json into ~/.ClipFloat
#   ./install.sh --no-start  Install without launching the background daemon
#   ./install.sh --offline   Build using locally cached Cargo crates only
set -euo pipefail

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CONFIG_HOME="${XDG_CONFIG_HOME:-${HOME}/.config}"
CF_HOME="${CLIPFLOAT_HOME:-${HOME}/.ClipFloat}"
INSTALL_BIN_DIR="${CF_HOME}/bin"
LEGACY_DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/clipfloat"
LOCAL_BIN_DIR="${HOME}/.local/bin"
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
            sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "Unknown option: $arg (use --help)" >&2
            exit 1
            ;;
    esac
done

LOGIN_HOME="$(getent passwd "${UID_NUM}" 2>/dev/null | cut -d: -f6 || true)"
SCOPED_HOME=""
if [ -n "${LOGIN_HOME}" ] && [ "${HOME%/}" != "${LOGIN_HOME%/}" ]; then
    SCOPED_HOME="${HOME%/}"
fi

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
        local puid=""
        puid="$(stat -c %u "${p}" 2>/dev/null || true)"
        [ "${puid}" = "${UID_NUM}" ] || continue
        [ -r "${p}/cmdline" ] || continue

        cmdline="$(tr '\0' '\n' < "${p}/cmdline" 2>/dev/null || true)"
        [ -n "${cmdline}" ] || continue
        argv0="$(printf '%s\n' "${cmdline}" | head -n 1)"
        base="$(basename "${argv0}" 2>/dev/null || true)"
        base="${base,,}"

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
    if [ -n "${main_bin}" ] && [ -x "${main_bin}" ]; then
        "${main_bin}" --stop >/dev/null 2>&1 || true
    elif [ -x "${INSTALL_BIN_DIR}/clipfloat" ]; then
        "${INSTALL_BIN_DIR}/clipfloat" --stop >/dev/null 2>&1 || true
    elif [ -x "${LOCAL_BIN_DIR}/clipfloat" ]; then
        "${LOCAL_BIN_DIR}/clipfloat" --stop >/dev/null 2>&1 || true
    fi

    local waited=0
    local pids
    while [ "${waited}" -lt 8 ]; do
        pids="$(find_running_clipfloat_pids)"
        [ -z "${pids}" ] && break
        sleep 0.1
        waited=$((waited + 1))
    done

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

    pids="$(find_running_clipfloat_pids)"
    if [ -n "${pids}" ]; then
        echo "  Force-killing stubborn ClipFloat process(es): ${pids//$'\n'/ }..."
        # shellcheck disable=SC2086
        kill -KILL ${pids} 2>/dev/null || true
        sleep 0.2
    fi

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

    if [ -e "${INSTALL_BIN_DIR}/clipfloat" ] || [ -L "${INSTALL_BIN_DIR}/clipfloat" ]; then
        reasons+=("existing binary (${INSTALL_BIN_DIR}/clipfloat)")
    fi
    if [ -e "${LOCAL_BIN_DIR}/clipfloat" ] || [ -L "${LOCAL_BIN_DIR}/clipfloat" ]; then
        if [ -f "${LOCAL_BIN_DIR}/clipfloat" ] && [ ! -L "${LOCAL_BIN_DIR}/clipfloat" ] && head -c 2 "${LOCAL_BIN_DIR}/clipfloat" 2>/dev/null | grep -q '^#!'; then
            reasons+=("legacy Python launcher (${LOCAL_BIN_DIR}/clipfloat)")
        else
            reasons+=("existing CLI link/binary (${LOCAL_BIN_DIR}/clipfloat)")
        fi
    fi
    if [ -e "${LOCAL_BIN_DIR}/clipfloat-trigger" ] || [ -L "${LOCAL_BIN_DIR}/clipfloat-trigger" ]; then
        reasons+=("existing trigger (${LOCAL_BIN_DIR}/clipfloat-trigger)")
    fi
    if [ -e "${CARGO_BIN_DIR}/clipfloat" ]; then reasons+=("stale cargo binary (${CARGO_BIN_DIR}/clipfloat)"); fi
    if [ -e "${CARGO_BIN_DIR}/clipfloat-trigger" ]; then reasons+=("stale cargo trigger (${CARGO_BIN_DIR}/clipfloat-trigger)"); fi
    if [ -d "${LEGACY_DATA_DIR}/app" ]; then reasons+=("legacy Python app dir (${LEGACY_DATA_DIR}/app)"); fi
    if [ -d "${LEGACY_DATA_DIR}/venv" ]; then reasons+=("legacy Python venv (${LEGACY_DATA_DIR}/venv)"); fi
    if [ -d "${LEGACY_DATA_DIR}" ] && [ ! -d "${LEGACY_DATA_DIR}/app" ] && [ ! -d "${LEGACY_DATA_DIR}/venv" ]; then
        reasons+=("legacy data dir (${LEGACY_DATA_DIR})")
    fi
    if [ -d "${CF_HOME}" ]; then reasons+=("existing hidden dir (${CF_HOME})"); fi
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
    if [ -f "${CF_HOME}/.version.json" ]; then
        old_ver="$(awk -F'"' '/"version"/{print $4; exit}' "${CF_HOME}/.version.json" 2>/dev/null || true)"
    elif [ -f "${LEGACY_DATA_DIR}/.version.json" ]; then
        old_ver="$(awk -F'"' '/"version"/{print $4; exit}' "${LEGACY_DATA_DIR}/.version.json" 2>/dev/null || true)"
    elif [ -f "${LEGACY_DATA_DIR}/app/.version.json" ]; then
        old_ver="$(awk -F'"' '/"version"/{print $4; exit}' "${LEGACY_DATA_DIR}/app/.version.json" 2>/dev/null || true)"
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
    kill_all_running_clipfloat "${main_bin}"

    if [ "${KEEP_DATA}" -eq 1 ]; then
        echo "  --keep-data set: preserving history/blobs/config into ${CF_HOME} while wiping old installs..."
        local bak_dir="/tmp/clipfloat-keepdata-$$"
        rm -rf "${bak_dir}"
        local src_data=""
        if [ -f "${CF_HOME}/history.db" ] || [ -f "${CF_HOME}/config.json" ]; then
            src_data="${CF_HOME}"
        elif [ -f "${LEGACY_DATA_DIR}/history.db" ] || [ -f "${LEGACY_DATA_DIR}/config.json" ]; then
            src_data="${LEGACY_DATA_DIR}"
        fi
        if [ -n "${src_data}" ]; then
            mkdir -p "${bak_dir}"
            for f in history.db history.db-wal history.db-shm config.json; do
                if [ -f "${src_data}/${f}" ]; then
                    cp -a "${src_data}/${f}" "${bak_dir}/${f}"
                fi
            done
            if [ -d "${src_data}/blobs" ]; then
                cp -a "${src_data}/blobs" "${bak_dir}/blobs"
            fi
        fi

        if [ -d "${CF_HOME}" ]; then chmod -R u+w "${CF_HOME}" 2>/dev/null || true; fi
        if [ -d "${LEGACY_DATA_DIR}" ]; then chmod -R u+w "${LEGACY_DATA_DIR}" 2>/dev/null || true; fi
        rm -rf "${CF_HOME}" "${LEGACY_DATA_DIR}"
        rm -f "${LOCAL_BIN_DIR}/clipfloat" "${LOCAL_BIN_DIR}/clipfloat-trigger" \
              "${LOCAL_BIN_DIR}"/clipfloat*.new "${LOCAL_BIN_DIR}"/.clipfloat*.new \
              "${CARGO_BIN_DIR}/clipfloat" "${CARGO_BIN_DIR}/clipfloat-trigger" \
              "${AUTOSTART_FILE}"
        if [ -n "${SOCK_RUNTIME}" ]; then rm -f "${SOCK_RUNTIME}"; fi
        if [ -z "${SCOPED_HOME}" ]; then rm -f "${SOCK_TMP}"; fi

        if [ -d "${bak_dir}" ]; then
            mkdir -p "${CF_HOME}"
            cp -a "${bak_dir}/." "${CF_HOME}/"
            rm -rf "${bak_dir}"
        fi
        return 0
    fi

    echo "  Wiping previous ClipFloat installation completely before fresh install..."
    if [ -z "${SCOPED_HOME}" ]; then
        "${main_bin}" --uninstall >/dev/null 2>&1 || true
    else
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

    if [ -d "${CF_HOME}" ]; then chmod -R u+w "${CF_HOME}" 2>/dev/null || true; fi
    if [ -d "${LEGACY_DATA_DIR}" ]; then chmod -R u+w "${LEGACY_DATA_DIR}" 2>/dev/null || true; fi
    rm -rf "${CF_HOME}" "${LEGACY_DATA_DIR}"
    rm -f "${LOCAL_BIN_DIR}/clipfloat" "${LOCAL_BIN_DIR}/clipfloat-trigger" \
          "${LOCAL_BIN_DIR}"/clipfloat*.new "${LOCAL_BIN_DIR}"/.clipfloat*.new \
          "${CARGO_BIN_DIR}/clipfloat" "${CARGO_BIN_DIR}/clipfloat-trigger" \
          "${AUTOSTART_FILE}"
    if [ -n "${SOCK_RUNTIME}" ]; then rm -f "${SOCK_RUNTIME}"; fi
    if [ -z "${SCOPED_HOME}" ]; then rm -f "${SOCK_TMP}"; fi
}

# ── 1. Verify Rust toolchain & GTK3 dev pkg-config ───────────────────────────
if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
    echo "Error: Rust toolchain (cargo + rustc 1.75+) is required to build from source." >&2
    echo "Tip: Or download the prebuilt single-file ClipFloat-linux-x86_64 from GitHub Releases!" >&2
    echo "Zero-sudo Rust install: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
    exit 1
fi

if ! command -v pkg-config >/dev/null 2>&1 || ! pkg-config --exists gtk+-3.0 sqlite3 openssl; then
    echo "Warning: pkg-config could not verify one of: gtk+-3.0, sqlite3, openssl." >&2
    echo "  Debian / Ubuntu : sudo apt install libgtk-3-dev libsqlite3-dev libssl-dev pkg-config" >&2
    echo "  Fedora          : sudo dnf install gtk3-devel sqlite-devel openssl-devel pkgconf" >&2
    echo "  Arch / Manjaro  : sudo pacman -S gtk3 sqlite openssl pkgconf" >&2
fi

GIT_SHA=""
if [ -d "${PROJECT_DIR}/.git" ] && command -v git >/dev/null 2>&1; then
    GIT_SHA="$(git -C "${PROJECT_DIR}" rev-parse HEAD 2>/dev/null || true)"
fi

# ── 2. Build optimized pure-Rust release binaries FIRST in /tmp ──────────────
echo "[1/6] Building optimized Rust binaries (clipfloat-trigger + single-file clipfloat)..."
CARGO_TARGET_DIR="${BUILD_DIR}" cargo build --release --locked --bin clipfloat-trigger ${OFFLINE_FLAG} --manifest-path "${PROJECT_DIR}/Cargo.toml"

TRIG_BIN="${BUILD_DIR}/release/clipfloat-trigger"
CARGO_TARGET_DIR="${BUILD_DIR}" \
    CLIPFLOAT_GIT_SHA="${GIT_SHA}" \
    CLIPFLOAT_EMBED_TRIGGER="${TRIG_BIN}" \
    cargo build --release --locked --bin clipfloat ${OFFLINE_FLAG} --manifest-path "${PROJECT_DIR}/Cargo.toml"

MAIN_BIN="${BUILD_DIR}/release/clipfloat"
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

# ── 4. Install fresh binaries into hidden ~/.ClipFloat/bin/ + ~/.local/bin links ─
echo "[3/6] Installing fresh Rust binaries into hidden ${INSTALL_BIN_DIR}..."
mkdir -p "${INSTALL_BIN_DIR}" "${LOCAL_BIN_DIR}" "${AUTOSTART_DIR}"

install -m 755 "${MAIN_BIN}" "${INSTALL_BIN_DIR}/clipfloat.new"
mv -f "${INSTALL_BIN_DIR}/clipfloat.new" "${INSTALL_BIN_DIR}/clipfloat"

install -m 755 "${TRIG_BIN}" "${INSTALL_BIN_DIR}/clipfloat-trigger.new"
mv -f "${INSTALL_BIN_DIR}/clipfloat-trigger.new" "${INSTALL_BIN_DIR}/clipfloat-trigger"

ln -sfn "${INSTALL_BIN_DIR}/clipfloat" "${LOCAL_BIN_DIR}/clipfloat"
ln -sfn "${INSTALL_BIN_DIR}/clipfloat-trigger" "${LOCAL_BIN_DIR}/clipfloat-trigger"

"${INSTALL_BIN_DIR}/clipfloat" --migrate-config >/dev/null 2>&1 || true

APP_VER="$(awk -F'"' '/^version =/{print $2; exit}' "${PROJECT_DIR}/Cargo.toml" || echo "4.0.0")"
cat > "${CF_HOME}/.version.json" <<EOF
{
  "version": "${APP_VER}",
  "commit": "${GIT_SHA}",
  "updated_at": $(date +%s)
}
EOF

# ── 5. Login autostart + Multi-DE Global Hotkeys ─────────────────────────────
echo "[4/6] Writing login autostart entry at ${AUTOSTART_FILE}..."
"${INSTALL_BIN_DIR}/clipfloat" --setup-autostart

echo "[5/6] Registering global hotkeys (Win+V popup & Win+Alt+V instant dump)..."
if [ -z "${SCOPED_HOME}" ]; then
    "${INSTALL_BIN_DIR}/clipfloat" --setup-hotkey || true
    "${INSTALL_BIN_DIR}/clipfloat" --setup-dump-hotkey || true
else
    echo "  Skipping desktop gsettings registration inside isolated test HOME."
fi

# ── 6. Launch fresh background daemon & verify running binary ────────────────
if [ "${START_DAEMON}" -eq 1 ] && { [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; }; then
    echo "[6/6] Starting ClipFloat pure-Rust background daemon..."
    STATUS_OUT="$("${INSTALL_BIN_DIR}/clipfloat" --start || true)"
    if [ -n "${STATUS_OUT}" ]; then
        echo "${STATUS_OUT}"
        NEW_PID="$(printf '%s\n' "${STATUS_OUT}" | sed -nE 's/.*pid=([0-9]+).*/\1/p' | head -n 1)"
        if [ -n "${NEW_PID}" ] && [ -L "/proc/${NEW_PID}/exe" ]; then
            RUNNING_EXE="$(readlink -f "/proc/${NEW_PID}/exe" 2>/dev/null || true)"
            EXPECTED_EXE="$(readlink -f "${INSTALL_BIN_DIR}/clipfloat" 2>/dev/null || true)"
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
echo "  Hidden home dir      : ${CF_HOME}"
echo "  Binaries             : ${INSTALL_BIN_DIR}/clipfloat + clipfloat-trigger"
echo "  PATH symlinks        : ${LOCAL_BIN_DIR}/clipfloat + clipfloat-trigger"
echo "  Open at mouse cursor : Super + V  (Win + V)"
echo "  Instant Dump Anywhere: Super + Alt + V  (Win + Alt + V)"
echo "  Autostart            : ${AUTOSTART_FILE}"
echo "  Check for updates    : Settings -> App Updates  or  clipfloat --update"
echo "  CLI                  : clipfloat --status"

RESOLVED_CF="$(command -v clipfloat 2>/dev/null || true)"
if [ -n "${RESOLVED_CF}" ] && [ "$(readlink -f "${RESOLVED_CF}" 2>/dev/null || true)" != "$(readlink -f "${INSTALL_BIN_DIR}/clipfloat" 2>/dev/null || true)" ]; then
    echo ""
    echo "Warning: Another 'clipfloat' earlier in PATH (${RESOLVED_CF}) shadows ${INSTALL_BIN_DIR}/clipfloat!"
    echo "  Remove ${RESOLVED_CF} or place ${LOCAL_BIN_DIR} earlier in your PATH."
fi

case ":${PATH}:" in
    *":${LOCAL_BIN_DIR}:"*) ;;
    *)
        echo ""
        echo "Tip: Add ${LOCAL_BIN_DIR} to your PATH to run 'clipfloat' from any terminal:"
        echo "  echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.bashrc"
        ;;
esac
