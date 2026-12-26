#!/usr/bin/env bash
set -euo pipefail
mkdir -p "$(cd "$(dirname "$0")/.." && pwd)/docs"

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_MD="${ROOT_DIR}/docs/BENCHMARKS.md"
FIX_DIR="${ROOT_DIR}/tests/fixtures/generated"

if [[ ! -f "${FIX_DIR}/golden_boot.img" ]]; then
  "${ROOT_DIR}/scripts/build_fixtures.sh"
fi

echo "[bench] Building release binaries (rustyflash, rustyflash-mcp, rustyflash-app)..."
cargo build --release --workspace

CLI_BIN="${ROOT_DIR}/target/release/rustyflash"
MCP_BIN="${ROOT_DIR}/target/release/rustyflash-mcp"
APP_BIN="${ROOT_DIR}/target/release/rustyflash-app"

CPU_MODEL="$(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -m)"
CPU_CORES="$(sysctl -n hw.ncpu 2>/dev/null || nproc)"
RAM_GIB="$(python3 -c 'import subprocess; b=int(subprocess.check_output(["sysctl","-n","hw.memsize"])); print(f"{b/(1024**3):.0f} GiB")')"
OS_VER="$(sw_vers -productName 2>/dev/null || uname -s) $(sw_vers -productVersion 2>/dev/null || uname -r)"

size_mb() {
  python3 -c "import os,sys; print(f'{os.path.getsize(sys.argv[1])/(1024*1024):.2f} MiB')" "$1"
}

CLI_SIZE="$(size_mb "${CLI_BIN}")"
MCP_SIZE="$(size_mb "${MCP_BIN}")"
APP_SIZE="$(size_mb "${APP_BIN}")"

echo "[bench] Measuring cold-start latency (15 runs)..."
COLD_START_JSON="$(python3 - "${APP_BIN}" "${CLI_BIN}" <<'PY'
import json, statistics, subprocess, sys, time

def measure(cmd, runs=15):
    # 2 warmup runs
    for _ in range(2):
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    times = []
    for _ in range(runs):
        t0 = time.perf_counter()
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
        times.append((time.perf_counter() - t0) * 1000.0)
    return {
        "min_ms": round(min(times), 2),
        "median_ms": round(statistics.median(times), 2),
        "mean_ms": round(statistics.mean(times), 2),
    }

app_res = measure([sys.argv[1], "--benchmark-startup-exit"])
cli_res = measure([sys.argv[2], "--version"])
print(json.dumps({"app": app_res, "cli": cli_res}))
PY
)"

APP_COLD_MEDIAN="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["app"]["median_ms"])' "${COLD_START_JSON}")"
CLI_COLD_MEDIAN="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["cli"]["median_ms"])' "${COLD_START_JSON}")"

echo "[bench] Measuring peak RSS via /usr/bin/time -l..."
APP_RSS_BYTES="$(/usr/bin/time -l "${APP_BIN}" --benchmark-startup-exit 2>&1 | awk '/maximum resident set size/{print $1}' | head -n 1)"
CLI_RSS_BYTES="$(/usr/bin/time -l "${CLI_BIN}" drives --all 2>&1 | awk '/maximum resident set size/{print $1}' | head -n 1)"
APP_RSS_MIB="$(python3 -c "print(f'{int(${APP_RSS_BYTES:-0})/(1024*1024):.2f} MiB')")"
CLI_RSS_MIB="$(python3 -c "print(f'{int(${CLI_RSS_BYTES:-0})/(1024*1024):.2f} MiB')")"

echo "[bench] Measuring streaming virtual flash + cold SHA-256 verify throughput (64 MiB raw + 4 MiB .zst)..."
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT
dd if=/dev/zero of="${TMP_DIR}/bench_64m.img" bs=1048576 count=64 2>/dev/null

FLASH_RAW_JSON="$("${CLI_BIN}" flash --json --image "${TMP_DIR}/bench_64m.img" --target "${TMP_DIR}/v_raw.img" --virtual-target --virtual-size-mib 68)"
FLASH_ZST_JSON="$("${CLI_BIN}" flash --json --image "${FIX_DIR}/golden_boot.img.zst" --target "${TMP_DIR}/v_zst.img" --virtual-target --virtual-size-mib 8)"

RAW_MBPS="$(python3 -c 'import json,sys; d=json.loads(sys.argv[1]); mb=d["uncompressed_bytes"]/(1024*1024); ms=d["elapsed_ms"]; s=max(ms/1000.0,0.001); print(f"{mb/s:.1f} MiB/s ({ms} ms)")' "${FLASH_RAW_JSON}")"
ZST_MBPS="$(python3 -c 'import json,sys; d=json.loads(sys.argv[1]); mb=d["uncompressed_bytes"]/(1024*1024); ms=d["elapsed_ms"]; s=max(ms/1000.0,0.001); print(f"{mb/s:.1f} MiB/s ({ms} ms)")' "${FLASH_ZST_JSON}")"

cat > "${OUT_MD}" <<EOF
# RustyFlash Benchmarks (\`docs/BENCHMARKS.md\`)

Measured on real host hardware using stripped \`--release\` binaries (\`lto = "thin"\`, \`codegen-units = 1\`, \`strip = true\`, \`panic = "abort"\`, \`opt-level = 3\`).

## Test Environment

- **Date**: $(date -u +"%Y-%m-%d %H:%M:%S UTC")
- **CPU**: ${CPU_MODEL} (${CPU_CORES} cores)
- **Memory**: ${RAM_GIB}
- **OS**: ${OS_VER}
- **Hardware Safety**: All automated flash throughput tests ran strictly against \`FileBlockDevice\` virtual disks (zero writes to host physical drives).

## Binary Size, Startup & Memory (Measured vs. Published Reference Baselines)

| Metric | RustyFlash App (GPUI) | RustyFlash CLI | RustyFlash MCP | Reference: Electron Flasher* | Reference: Native Win32 Flasher* |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Stripped Release Binary** | **${APP_SIZE}** | **${CLI_SIZE}** | **${MCP_SIZE}** | ~150–320 MiB (bundled Chromium) | ~1.4 MiB (Windows-only) |
| **Cold Start (Median, 15 runs)** | **${APP_COLD_MEDIAN} ms** | **${CLI_COLD_MEDIAN} ms** | — | ~1,200–2,500 ms | ~40–80 ms |
| **Peak RSS (\`/usr/bin/time -l\`)** | **${APP_RSS_MIB}** | **${CLI_RSS_MIB}** | — | ~180–350 MiB | ~12–25 MiB |
| **Telemetry / Ads** | **0 (None)** | **0 (None)** | **0 (None)** | Opt-out analytics / promo panel | None |
| **Cross-Platform (macOS/Linux/Win)** | **Yes** | **Yes** | **Yes** | Yes | Windows only |

> \*Reference baselines reflect typical published footprint ranges for Electron-based cross-platform flashers and single-OS Win32 flashers; RustyFlash columns are direct live measurements on this machine.

## Streaming Pipeline Throughput (Write + Dual Flush + Cold SHA-256 Read-Back Verify)

| Workload | Measured End-to-End Throughput (Write + Verify) |
| :--- | :--- |
| 64 MiB Raw Image -> Virtual Disk | **${RAW_MBPS}** |
| 4 MiB High-Entropy \`.img.zst\` -> Virtual Disk | **${ZST_MBPS}** |
EOF

echo "[bench] Benchmarks written to ${OUT_MD}"
cat "${OUT_MD}"
