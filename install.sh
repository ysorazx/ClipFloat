#!/usr/bin/env bash
# ClipFloat — Zero-sudo, clone-anywhere user-space installer for Linux X11.
#
# Usage:
#   ./install.sh            Standalone install into ~/.local/share/clipfloat/app
#                           (safe to delete the cloned repo afterward!)
#   ./install.sh --dev      Editable install pointing directly to this repo's src/
#   ./install.sh --no-start Install without launching the background daemon
#   ./install.sh --no-cache Skip pre-caching Twemoji & starter GIFs
set -euo pipefail

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/clipfloat"
APP_DIR="${DATA_DIR}/app"
BIN_DIR="${HOME}/.local/bin"
AUTOSTART_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/autostart"

DEV_MODE=0
START_DAEMON=1
WARM_CACHE=1

for arg in "$@"; do
    case "$arg" in
        --dev)      DEV_MODE=1 ;;
        --no-start) START_DAEMON=0 ;;
        --no-cache) WARM_CACHE=0 ;;
        -h|--help)
            sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "Unknown option: $arg (use --help)" >&2
            exit 1
            ;;
    esac
done

# ── 1. Locate a Python 3 interpreter that has PyQt5 installed ────────────────
find_python() {
    local cand
    for cand in /usr/bin/python3 "$(command -v python3 2>/dev/null || true)" /usr/local/bin/python3; do
        [ -n "${cand}" ] && [ -x "${cand}" ] || continue
        if "${cand}" -c 'import PyQt5.QtWidgets, PyQt5.QtSvg, PyQt5.QtNetwork, sqlite3' >/dev/null 2>&1; then
            echo "${cand}"
            return 0
        fi
    done
    return 1
}

if ! PYTHON_BIN="$(find_python)"; then
    echo "Error: Python 3 with PyQt5 (QtWidgets, QtSvg, QtNetwork) is required." >&2
    echo "Install it on Debian/Ubuntu:  sudo apt install python3-pyqt5 python3-pyqt5.qtsvg" >&2
    echo "Install it on Fedora:         sudo dnf install python3-qt5" >&2
    echo "Install it on Arch:           sudo pacman -S python-pyqt5" >&2
    echo "Or in user space via pip:     pip3 install --user PyQt5" >&2
    exit 1
fi

CC_BIN=""
for cand in gcc clang cc; do
    if command -v "${cand}" >/dev/null 2>&1; then
        CC_BIN="${cand}"
        break
    fi
done

mkdir -p "${BIN_DIR}" "${AUTOSTART_DIR}" "${DATA_DIR}"

# ── 2. Stop any running daemon before upgrading ──────────────────────────────
if [ -x "${BIN_DIR}/clipfloat" ]; then
    "${BIN_DIR}/clipfloat" --stop >/dev/null 2>&1 || true
    sleep 0.2
fi

# ── 3. Install Python package into user space (standalone or --dev) ──────────
if [ "${DEV_MODE}" -eq 1 ]; then
    SRC_ROOT="${PROJECT_DIR}/src"
    echo "[1/6] Using editable source tree: ${SRC_ROOT}"
else
    echo "[1/6] Installing ClipFloat app files into ${APP_DIR}..."
    rm -rf "${APP_DIR}/clipfloat"
    mkdir -p "${APP_DIR}"
    cp -r "${PROJECT_DIR}/src/clipfloat" "${APP_DIR}/clipfloat"
    find "${APP_DIR}/clipfloat" -name "__pycache__" -type d -exec rm -rf {} + 2>/dev/null || true
    SRC_ROOT="${APP_DIR}"
fi

# ── 4. Compile ultra-fast (<1 ms) C socket trigger (or Python fallback) ──────
if [ -n "${CC_BIN}" ]; then
    echo "[2/6] Compiling instant C hotkey trigger (${CC_BIN})..."
    "${CC_BIN}" -O2 -Wall -Wextra "${PROJECT_DIR}/src/trigger/clipfloat_trigger.c" -o "${BIN_DIR}/clipfloat-trigger"
    chmod +x "${BIN_DIR}/clipfloat-trigger"
else
    echo "[2/6] No C compiler found; installing lightweight Python trigger fallback..."
    cat > "${BIN_DIR}/clipfloat-trigger" <<EOF
#!/usr/bin/env bash
exec "${BIN_DIR}/clipfloat" "--\${1:-toggle}"
EOF
    chmod +x "${BIN_DIR}/clipfloat-trigger"
fi

# ── 5. Install ~/.local/bin/clipfloat launcher ───────────────────────────────
echo "[3/6] Installing launcher at ${BIN_DIR}/clipfloat..."
cat > "${BIN_DIR}/clipfloat" <<EOF
#!/usr/bin/env bash
export PYTHONPATH="${SRC_ROOT}\${PYTHONPATH:+:\$PYTHONPATH}"
exec "${PYTHON_BIN}" -m clipfloat.main "\$@"
EOF
chmod +x "${BIN_DIR}/clipfloat"

# ── 6. Autostart + Global Hotkeys ────────────────────────────────────────────
echo "[4/6] Writing login autostart entry at ${AUTOSTART_DIR}/clipfloat.desktop..."
"${BIN_DIR}/clipfloat" --setup-autostart

echo "[5/6] Registering global hotkeys (Win+V popup & Win+Alt+V instant dump)..."
if command -v gsettings >/dev/null 2>&1; then
    "${BIN_DIR}/clipfloat" --setup-hotkey || echo "  Note: Could not bind popup hotkey via gsettings."
    "${BIN_DIR}/clipfloat" --setup-dump-hotkey || echo "  Note: Could not bind dump hotkey via gsettings."
else
    echo "  Non-GNOME desktop detected — bind these shortcuts in your WM/DE settings:"
    echo "    Popup at mouse : ${BIN_DIR}/clipfloat-trigger toggle"
    echo "    Instant dump   : ${BIN_DIR}/clipfloat-trigger quick-dump"
fi

# ── 7. Pre-warm Twemoji & starter GIF cache (best-effort, non-fatal offline) ─
if [ "${WARM_CACHE}" -eq 1 ] && [ -f "${PROJECT_DIR}/scripts/warm_cache.py" ]; then
    echo "[6/6] Pre-caching full-color Twemoji icons & starter GIFs..."
    PYTHONPATH="${SRC_ROOT}" "${PYTHON_BIN}" "${PROJECT_DIR}/scripts/warm_cache.py" || \
        echo "  Offline or skipped — icons will cache automatically on first open."
else
    echo "[6/6] Skipping media pre-cache."
fi

# ── 8. Launch background daemon immediately ──────────────────────────────────
if [ "${START_DAEMON}" -eq 1 ] && [ -n "${DISPLAY:-}" ]; then
    echo "Starting ClipFloat background daemon..."
    "${BIN_DIR}/clipfloat" --start || echo "  Note: Run 'clipfloat --start' from your desktop session."
fi

echo ""
echo "ClipFloat installed successfully!"
echo "  Open at mouse cursor : Super + V  (Win + V)"
echo "  Instant Dump Anywhere: Super + Alt + V  (Win + Alt + V)"
echo "  Autostart            : ${AUTOSTART_DIR}/clipfloat.desktop"
echo "  CLI                  : ${BIN_DIR}/clipfloat --status"

case ":${PATH}:" in
    *":${BIN_DIR}:"*) ;;
    *)
        echo ""
        echo "Tip: Add ${BIN_DIR} to your PATH to run 'clipfloat' from any terminal:"
        echo "  echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.bashrc"
        ;;
esac
