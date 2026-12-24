#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEMO_DIR="${ROOT_DIR}/demo_workspace"

echo "[demo] Preparing clean demo workspace at ${DEMO_DIR}..."
mkdir -p "${DEMO_DIR}"

if [[ ! -f "${ROOT_DIR}/tests/fixtures/generated/golden_boot.img.zst" ]]; then
  "${ROOT_DIR}/scripts/build_fixtures.sh"
fi

cp "${ROOT_DIR}/tests/fixtures/generated/golden_boot.img.zst" "${DEMO_DIR}/synthetic_linux_live.img.zst"
cp "${ROOT_DIR}/tests/fixtures/generated/SHA256SUMS" "${DEMO_DIR}/SHA256SUMS"

if [[ ! -x "${ROOT_DIR}/target/release/rustyflash-app" ]]; then
  echo "[demo] Building release rustyflash-app..."
  cargo build --release -p rustyflash-app
fi

echo "[demo] Ready! Launch the app for recording with:"
echo "  ${ROOT_DIR}/target/release/rustyflash-app"
echo "[demo] After recording raw screen capture (e.g. demo_raw.mov), encode with:"
echo "  ./scripts/encode_demo.sh demo_raw.mov"
