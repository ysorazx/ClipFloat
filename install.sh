#!/usr/bin/env bash
# ClipFloat v4.0.0 — Pure-Rust, zero-sudo, cross-distro user-space installer for Linux.
#
# Usage:
#   ./install.sh            Build release binaries in /tmp (protects $HOME quota) & install
#   ./install.sh --no-start Install without launching the background daemon
#   ./install.sh --offline  Build using locally cached Cargo crates only
set -euo pipefail

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/clipfloat"
BIN_DIR="${HOME}/.local/bin"
AUTOSTART_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/autostart"
BUILD_DIR="${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/clipfloat-build-${UID:-$(id -u)}}"

START_DAEMON=1
OFFLINE_FLAG=""

for arg in "$@"; do
    case "$arg" in
        --no-start) START_DAEMON=0 ;;
        --offline)  OFFLINE_FLAG="--offline" ;;
        -h|--help)
            sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "Unknown option: $arg (use --help)" >&2
            exit 1
            ;;
    esac
done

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

mkdir -p "${BIN_DIR}" "${AUTOSTART_DIR}" "${DATA_DIR}"

# ── 2. Build optimized pure-Rust release binaries in /tmp (zero $HOME bloat) ─
echo "[1/5] Building optimized Rust binaries (clipfloat + clipfloat-trigger)..."
CARGO_TARGET_DIR="${BUILD_DIR}" cargo build --release --locked --bins ${OFFLINE_FLAG} --manifest-path "${PROJECT_DIR}/Cargo.toml"

MAIN_BIN="${BUILD_DIR}/release/clipfloat"
TRIG_BIN="${BUILD_DIR}/release/clipfloat-trigger"
if [ ! -x "${MAIN_BIN}" ] || [ ! -x "${TRIG_BIN}" ]; then
    echo "Error: Expected release binaries were not produced in ${BUILD_DIR}/release/" >&2
    exit 1
fi

# ── 3. Stop any running daemon before atomic binary swap ─────────────────────
echo "[2/5] Stopping any running ClipFloat daemon & installing binaries into ${BIN_DIR}..."
if [ -x "${BIN_DIR}/clipfloat" ]; then
    "${BIN_DIR}/clipfloat" --stop >/dev/null 2>&1 || true
    sleep 0.25
fi

# Atomic swap (avoids ETXTBSY if a previous binary was still finishing exit)
install -m 755 "${MAIN_BIN}" "${BIN_DIR}/clipfloat.new"
mv -f "${BIN_DIR}/clipfloat.new" "${BIN_DIR}/clipfloat"

install -m 755 "${TRIG_BIN}" "${BIN_DIR}/clipfloat-trigger.new"
mv -f "${BIN_DIR}/clipfloat-trigger.new" "${BIN_DIR}/clipfloat-trigger"

# Remove legacy Python runtime leftovers if upgrading from v3.x
rm -rf "${DATA_DIR}/app" "${DATA_DIR}/venv"

# Migrate existing config.json to current defaults (auto-updates ON, reboot unpinned wipe ON)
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

# ── 4. Login autostart + Multi-DE Global Hotkeys ─────────────────────────────
echo "[3/5] Writing login autostart entry at ${AUTOSTART_DIR}/clipfloat.desktop..."
"${BIN_DIR}/clipfloat" --setup-autostart

echo "[4/5] Registering global hotkeys (Win+V popup & Win+Alt+V instant dump)..."
"${BIN_DIR}/clipfloat" --setup-hotkey || true
"${BIN_DIR}/clipfloat" --setup-dump-hotkey || true

# ── 5. Launch background daemon immediately ──────────────────────────────────
if [ "${START_DAEMON}" -eq 1 ] && { [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; }; then
    echo "[5/5] Starting ClipFloat pure-Rust background daemon..."
    "${BIN_DIR}/clipfloat" --start || echo "  Note: Run 'clipfloat --start' from your desktop session."
else
    echo "[5/5] Skipping daemon start (--no-start or no active display)."
fi

echo ""
echo "ClipFloat v${APP_VER} (Rust) installed successfully!"
echo "  Binaries             : ${BIN_DIR}/clipfloat + ${BIN_DIR}/clipfloat-trigger"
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
