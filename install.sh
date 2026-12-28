#!/usr/bin/env bash
# ClipFloat — Zero-sudo, cross-distro user-space installer for Linux (X11 & Wayland).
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
VENV_DIR="${DATA_DIR}/venv"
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

# ── 1. Locate a Python 3 interpreter with PyQt5 (or bootstrap zero-sudo venv) ─
find_python_with_pyqt5() {
    local cand
    for cand in \
        /usr/bin/python3 \
        "${VENV_DIR}/bin/python3" \
        "$(command -v python3 2>/dev/null || true)" \
        /usr/local/bin/python3; do
        [ -n "${cand}" ] && [ -x "${cand}" ] || continue
        if "${cand}" -c 'import PyQt5.QtWidgets, PyQt5.QtSvg, PyQt5.QtNetwork, sqlite3' >/dev/null 2>&1; then
            echo "${cand}"
            return 0
        fi
    done
    return 1
}

if ! PYTHON_BIN="$(find_python_with_pyqt5)"; then
    BASE_PY="$(command -v python3 2>/dev/null || true)"
    if [ -n "${BASE_PY}" ] && "${BASE_PY}" -m venv "${VENV_DIR}" >/dev/null 2>&1; then
        echo "[0/6] System PyQt5 not found — installing PyQt5 into user-space venv (${VENV_DIR}, no sudo)..."
        if "${VENV_DIR}/bin/pip" install --quiet --upgrade pip && \
           "${VENV_DIR}/bin/pip" install --quiet PyQt5; then
            PYTHON_BIN="${VENV_DIR}/bin/python3"
        fi
    fi
fi

if [ -z "${PYTHON_BIN:-}" ] || ! "${PYTHON_BIN}" -c 'import PyQt5.QtWidgets, PyQt5.QtSvg, PyQt5.QtNetwork, sqlite3' >/dev/null 2>&1; then
    echo "Error: Python 3 with PyQt5 (QtWidgets, QtSvg, QtNetwork) is required." >&2
    echo "Zero-sudo pip option : pip3 install --user PyQt5" >&2
    echo "Debian / Ubuntu      : sudo apt install python3-pyqt5 python3-pyqt5.qtsvg" >&2
    echo "Fedora               : sudo dnf install python3-qt5" >&2
    echo "Arch / Manjaro       : sudo pacman -S python-pyqt5" >&2
    echo "openSUSE             : sudo zypper install python3-qt5" >&2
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

# Record installed version + git commit SHA for HTTPS self-updater
GIT_SHA=""
if [ -d "${PROJECT_DIR}/.git" ] && command -v git >/dev/null 2>&1; then
    GIT_SHA="$(git -C "${PROJECT_DIR}" rev-parse HEAD 2>/dev/null || true)"
fi
PYTHONPATH="${SRC_ROOT}" "${PYTHON_BIN}" -c '
from clipfloat import __version__
from clipfloat.updater import write_local_version_info
import sys
write_local_version_info(__version__, sys.argv[1])
' "${GIT_SHA}" >/dev/null 2>&1 || true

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

# ── 6. Autostart + Multi-DE Global Hotkeys ───────────────────────────────────
echo "[4/6] Writing login autostart entry at ${AUTOSTART_DIR}/clipfloat.desktop..."
"${BIN_DIR}/clipfloat" --setup-autostart

echo "[5/6] Registering global hotkeys (Win+V popup & Win+Alt+V instant dump)..."
"${BIN_DIR}/clipfloat" --setup-hotkey || true
"${BIN_DIR}/clipfloat" --setup-dump-hotkey || true

# ── 7. Pre-warm Twemoji & starter GIF cache (best-effort, non-fatal offline) ─
if [ "${WARM_CACHE}" -eq 1 ] && [ -f "${PROJECT_DIR}/scripts/warm_cache.py" ]; then
    echo "[6/6] Pre-caching full-color Twemoji icons & starter GIFs..."
    PYTHONPATH="${SRC_ROOT}" "${PYTHON_BIN}" "${PROJECT_DIR}/scripts/warm_cache.py" || \
        echo "  Offline or skipped — icons will cache automatically on first open."
else
    echo "[6/6] Skipping media pre-cache."
fi

# ── 8. Launch background daemon immediately ──────────────────────────────────
if [ "${START_DAEMON}" -eq 1 ] && { [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; }; then
    echo "Starting ClipFloat background daemon..."
    "${BIN_DIR}/clipfloat" --start || echo "  Note: Run 'clipfloat --start' from your desktop session."
fi

echo ""
echo "ClipFloat installed successfully!"
echo "  Open at mouse cursor : Super + V  (Win + V)"
echo "  Instant Dump Anywhere: Super + Alt + V  (Win + Alt + V)"
echo "  Autostart            : ${AUTOSTART_DIR}/clipfloat.desktop"
echo "  Check for updates    : Settings -> App Updates  or  clipfloat --update"
echo "  CLI                  : ${BIN_DIR}/clipfloat --status"

case ":${PATH}:" in
    *":${BIN_DIR}:"*) ;;
    *)
        echo ""
        echo "Tip: Add ${BIN_DIR} to your PATH to run 'clipfloat' from any terminal:"
        echo "  echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.bashrc"
        ;;
esac
