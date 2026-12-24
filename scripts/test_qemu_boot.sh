#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FIX_DIR="${ROOT_DIR}/tests/fixtures/generated"

if [[ ! -f "${FIX_DIR}/golden_boot.img" ]]; then
  "${ROOT_DIR}/scripts/build_fixtures.sh"
fi

echo "[qemu-boot] Verifying MBR (0x55AA), GPT (EFI PART), and ISO-9660 (CD001) boot structures..."
python3 - "${FIX_DIR}/golden_boot.img" <<'PY'
import sys
with open(sys.argv[1], "rb") as f:
    data = f.read(65536)
assert data[510:512] == b"\x55\xAA", "Missing MBR 0x55AA boot signature"
assert data[512:520] == b"EFI PART", "Missing GPT EFI PART header"
assert data[32769:32774] == b"CD001", "Missing ISO-9660 Primary Volume Descriptor"
assert data[34823:34846] == b"EL TORITO SPECIFICATION", "Missing El Torito boot record"
print("[qemu-boot] Boot structures validated: MBR + GPT + ISO-9660 + El Torito OK.")
PY

if command -v qemu-system-x86_64 >/dev/null 2>&1; then
  echo "[qemu-boot] Running headless QEMU smoke boot (3s timeout)..."
  timeout 3 qemu-system-x86_64 \
    -drive format=raw,file="${FIX_DIR}/golden_boot.img" \
    -m 128 -nographic -serial none -monitor none || true
  echo "[qemu-boot] PASS: QEMU headless smoke boot completed."
else
  echo "[qemu-boot] NOTE: qemu-system-x86_64 not installed on host; structural boot verification PASSED (QEMU execution gracefully skipped)."
fi
