#!/usr/bin/env bash
# Build the standalone single-file self-installing ClipFloat binary for Linux x86_64:
#   dist/ClipFloat-linux-x86_64
#   dist/ClipFloat-linux-x86_64.sha256
#   dist/release-meta.json
#
# Embeds the compiled <1 ms `clipfloat-trigger` binary + current git SHA directly inside
# `ClipFloat-linux-x86_64`. Target users simply download and run it — no Cargo, Rust, Git,
# Python, scripts, or sudo required!
set -euo pipefail

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${1:-${PROJECT_DIR}/dist}"
UID_NUM="${UID:-$(id -u)}"
BUILD_DIR="${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/clipfloat-release-${UID_NUM}}"
OFFLINE_FLAG=""

for arg in "$@"; do
    case "$arg" in
        --offline) OFFLINE_FLAG="--offline" ;;
    esac
done
if [ "${OUT_DIR}" = "--offline" ]; then
    OUT_DIR="${PROJECT_DIR}/dist"
fi

ARCH="$(uname -m)"
ASSET_NAME="ClipFloat-linux-${ARCH}"

GIT_SHA="${CLIPFLOAT_GIT_SHA:-}"
if [ -z "${GIT_SHA}" ] && [ -d "${PROJECT_DIR}/.git" ] && command -v git >/dev/null 2>&1; then
    GIT_SHA="$(git -C "${PROJECT_DIR}" rev-parse HEAD 2>/dev/null || true)"
fi
APP_VER="$(awk -F'"' '/^version =/{print $2; exit}' "${PROJECT_DIR}/Cargo.toml" || echo "4.0.0")"

echo "[1/3] Building native <1ms clipfloat-trigger..."
CARGO_TARGET_DIR="${BUILD_DIR}" cargo build --release --locked --bin clipfloat-trigger ${OFFLINE_FLAG} \
    --manifest-path "${PROJECT_DIR}/Cargo.toml"

TRIG_BIN="${BUILD_DIR}/release/clipfloat-trigger"
if [ ! -x "${TRIG_BIN}" ]; then
    echo "Error: clipfloat-trigger was not produced at ${TRIG_BIN}" >&2
    exit 1
fi

echo "[2/3] Building single-file ${ASSET_NAME} (embedding clipfloat-trigger + commit ${GIT_SHA:0:7})..."
CARGO_TARGET_DIR="${BUILD_DIR}" \
    CLIPFLOAT_GIT_SHA="${GIT_SHA}" \
    CLIPFLOAT_EMBED_TRIGGER="${TRIG_BIN}" \
    cargo build --release --locked --bin clipfloat ${OFFLINE_FLAG} \
    --manifest-path "${PROJECT_DIR}/Cargo.toml"

MAIN_BIN="${BUILD_DIR}/release/clipfloat"
if [ ! -x "${MAIN_BIN}" ]; then
    echo "Error: clipfloat binary was not produced at ${MAIN_BIN}" >&2
    exit 1
fi

echo "[3/3] Packaging standalone release artifacts in ${OUT_DIR}..."
mkdir -p "${OUT_DIR}"
install -m 755 "${MAIN_BIN}" "${OUT_DIR}/${ASSET_NAME}"

(
    cd "${OUT_DIR}"
    sha256sum "${ASSET_NAME}" > "${ASSET_NAME}.sha256"
)

cat > "${OUT_DIR}/release-meta.json" <<EOF
{
  "version": "${APP_VER}",
  "commit": "${GIT_SHA}",
  "asset": "${ASSET_NAME}",
  "built_at": $(date +%s)
}
EOF

SIZE_HUMAN="$(du -h "${OUT_DIR}/${ASSET_NAME}" | awk '{print $1}')"
echo ""
echo "Standalone single-file build ready!"
echo "  Binary   : ${OUT_DIR}/${ASSET_NAME} (${SIZE_HUMAN})"
echo "  Checksum : ${OUT_DIR}/${ASSET_NAME}.sha256"
echo "  Metadata : ${OUT_DIR}/release-meta.json"
echo ""
echo "Verify embedded trigger extraction:"
TMP_TRIG="${TMPDIR:-/tmp}/cf-trig-verify-$$"
"${OUT_DIR}/${ASSET_NAME}" --extract-trigger "${TMP_TRIG}"
file "${TMP_TRIG}" 2>/dev/null || ls -lh "${TMP_TRIG}"
rm -f "${TMP_TRIG}"
