#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "Usage: $0 <input_recording.mov|mp4> [output_prefix]"
  exit 1
fi

INPUT="$1"
PREFIX="${2:-demo_workspace/rustyflash_demo}"
OUT_MP4="${PREFIX}.mp4"
OUT_GIF="${PREFIX}.gif"
PALETTE="$(mktemp /tmp/rustyflash_palette_XXXXXX.png)"
trap 'rm -f "${PALETTE}"' EXIT

if ! command -v ffmpeg >/dev/null 2>&1; then
  echo "ERROR: ffmpeg is required (install via: brew install ffmpeg)"
  exit 1
fi

echo "[encode] Encoding 1080p/60fps H.264 MP4 -> ${OUT_MP4}..."
ffmpeg -y -i "${INPUT}" \
  -c:v libx264 -preset slow -crf 20 -pix_fmt yuv420p \
  -movflags +faststart -an \
  "${OUT_MP4}"

echo "[encode] Generating two-pass palette for crisp < 9.5 MB README GIF -> ${OUT_GIF}..."
ffmpeg -y -i "${INPUT}" \
  -vf "fps=15,scale=920:-1:flags=lanczos,palettegen=stats_mode=diff" \
  "${PALETTE}"

ffmpeg -y -i "${INPUT}" -i "${PALETTE}" \
  -lavfi "fps=15,scale=920:-1:flags=lanczos [x]; [x][1:v] paletteuse=dither=bayer:bayer_scale=3" \
  "${OUT_GIF}"

GIF_BYTES="$(wc -c < "${OUT_GIF}")"
GIF_MB="$(python3 -c "print(f'{${GIF_BYTES}/(1024*1024):.2f}')")"
echo "[encode] Done: ${OUT_MP4} and ${OUT_GIF} (${GIF_MB} MiB)"
if (( GIF_BYTES > 9961472 )); then
  echo "[encode] WARNING: GIF exceeds 9.5 MiB; trim to <= 25s or lower fps=12."
fi
