#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FIX_DIR="${ROOT_DIR}/tests/fixtures/generated"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT

if [[ ! -f "${FIX_DIR}/golden_boot.img" ]]; then
  "${ROOT_DIR}/scripts/build_fixtures.sh"
fi

echo "[virtual-flash] Building rustyflash CLI..."
cargo build -p rustyflash-cli --quiet
CLI="${ROOT_DIR}/target/debug/rustyflash"

echo "[virtual-flash] 1. Inspecting golden_boot.img.zst (--json)..."
"${CLI}" inspect --json "${FIX_DIR}/golden_boot.img.zst" | head -n 15

echo "[virtual-flash] 2. Multi-target virtual flash (.zst -> 2 virtual disks) with cold SHA-256 verify..."
"${CLI}" flash --json \
  --image "${FIX_DIR}/golden_boot.img.zst" \
  --target "${TMP_DIR}/vdisk1.img" \
  --target "${TMP_DIR}/vdisk2.img" \
  --virtual-target \
  --virtual-size-mib 8 \
  --eject

echo "[virtual-flash] 3. Byte-for-byte comparison against golden_boot.img..."
head -c 4194304 "${TMP_DIR}/vdisk1.img" | cmp - "${FIX_DIR}/golden_boot.img"
head -c 4194304 "${TMP_DIR}/vdisk2.img" | cmp - "${FIX_DIR}/golden_boot.img"
echo "[virtual-flash] PASS: Both virtual targets match golden_boot.img byte-for-byte."
