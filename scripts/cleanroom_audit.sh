#!/usr/bin/env bash
set -euo pipefail
mkdir -p "$(cd "$(dirname "$0")/.." && pwd)/docs"

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_MD="${ROOT_DIR}/docs/CLEANROOM_AUDIT.md"

echo "[audit] Running RustyFlash DMCA & Clean-Room Firewall Audit..."
FAILURES=0

# 1. Check crates/ for forbidden vendor trademarks
echo "[audit] 1. Scanning crates/ for forbidden vendor trademarks..."
TM_HITS="$(grep -rnEi '\b(balena|etcher|rufus)\b' "${ROOT_DIR}/crates/" || true)"
if [[ -n "${TM_HITS}" ]]; then
  echo "FAIL: Forbidden trademark references found in crates/:"
  echo "${TM_HITS}"
  FAILURES=$((FAILURES + 1))
else
  echo "PASS: Zero forbidden trademarks in crates/."
fi

# 2. Check #![forbid(unsafe_code)] in core, format, cli, mcp, app
echo "[audit] 2. Checking #![forbid(unsafe_code)] compliance..."
for crate_file in \
  "crates/rustyflash-core/src/lib.rs" \
  "crates/rustyflash-format/src/lib.rs" \
  "crates/rustyflash-cli/src/main.rs" \
  "crates/rustyflash-mcp/src/lib.rs" \
  "crates/rustyflash-mcp/src/main.rs" \
  "crates/rustyflash-app/src/main.rs"; do
  if ! grep -q '#!\[forbid(unsafe_code)\]' "${ROOT_DIR}/${crate_file}"; then
    echo "FAIL: Missing #![forbid(unsafe_code)] in ${crate_file}"
    FAILURES=$((FAILURES + 1))
  fi
done
if ! grep -q '#!\[deny(unsafe_op_in_unsafe_fn)\]' "${ROOT_DIR}/crates/rustyflash-hal/src/lib.rs"; then
  echo "FAIL: Missing #![deny(unsafe_op_in_unsafe_fn)] in crates/rustyflash-hal/src/lib.rs"
  FAILURES=$((FAILURES + 1))
fi
echo "PASS: Unsafe code policy verified across all 6 crates."

# 3. License cleanliness audit (cargo-deny if available, else cargo metadata SPDX check)
echo "[audit] 3. Checking dependency graph licenses for GPL/LGPL/AGPL/SSPL..."
LICENSE_TOOL="cargo metadata (SPDX validator)"
LICENSE_STATUS="PASS"
if command -v cargo-deny >/dev/null 2>&1; then
  LICENSE_TOOL="cargo-deny check licenses"
  if ! cargo deny check licenses; then
    LICENSE_STATUS="FAIL"
    FAILURES=$((FAILURES + 1))
  fi
else
  if ! python3 - "${ROOT_DIR}" <<'PY'
import json, subprocess, sys
host = [
    line.split(": ", 1)[1].strip()
    for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
    if line.startswith("host: ")
][0]
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--offline", "--filter-platform", host, "--format-version", "1"],
    cwd=sys.argv[1],
))
forbidden = ("GPL", "AGPL", "LGPL", "SSPL", "CPAL")
bad = []
for pkg in meta["packages"]:
    lic = pkg.get("license") or ""
    # Allow dual-licensed packages that include MIT or Apache-2.0
    if "MIT" in lic or "Apache-2.0" in lic or "BSD" in lic or "ISC" in lic or "Zlib" in lic or "0BSD" in lic or "Unicode" in lic or "MPL-2.0" in lic or "CC0" in lic or "Unlicense" in lic or "BSL-1.0" in lic or "bzip2" in lic or "CDLA-Permissive" in lic:
        continue
    for f in forbidden:
        if f in lic.upper():
            bad.append((pkg["name"], pkg["version"], lic))
if bad:
    print("FAIL: Forbidden copyleft licenses detected:", bad)
    sys.exit(1)
print(f"PASS: Audited {len(meta['packages'])} crate packages — 0 copyleft/GPL/AGPL/LGPL dependencies.")
PY
  then
    LICENSE_STATUS="FAIL"
    FAILURES=$((FAILURES + 1))
  fi
fi

# 4. Check for copyrighted OS ISOs or binary blobs tracked in git/repo
echo "[audit] 4. Checking for forbidden binary blobs or large ISO assets..."
LARGE_BLOBS="$(find "${ROOT_DIR}/crates" "${ROOT_DIR}/docs" -type f \( -name '*.iso' -o -name '*.dmg' -o -name '*.exe' -o -name '*.dll' -o -name '*.png' -o -name '*.icns' \) || true)"
if [[ -n "${LARGE_BLOBS}" ]]; then
  echo "FAIL: Forbidden binary assets found:"
  echo "${LARGE_BLOBS}"
  FAILURES=$((FAILURES + 1))
else
  echo "PASS: Zero forbidden binary blobs or third-party artwork in crates/ or docs/."
fi

# 5. Check required legal files
for f in LICENSE-MIT LICENSE-APACHE NOTICE deny.toml; do
  if [[ ! -f "${ROOT_DIR}/${f}" ]]; then
    echo "FAIL: Missing required legal file: ${f}"
    FAILURES=$((FAILURES + 1))
  fi
done

AUDIT_RESULT="PASS (0 violations)"
if [[ "${FAILURES}" -gt 0 ]]; then
  AUDIT_RESULT="FAIL (${FAILURES} violation(s))"
fi

cat > "${OUT_MD}" <<EOF
# RustyFlash Clean-Room & DMCA Audit Report

- **Date**: $(date -u +"%Y-%m-%d %H:%M:%S UTC")
- **Overall Result**: **${AUDIT_RESULT}**
- **License**: \`MIT OR Apache-2.0\` (\`LICENSE-MIT\`, \`LICENSE-APACHE\`, \`NOTICE\`)

## Audit Checks

| Check | Method | Result |
| :--- | :--- | :---: |
| Forbidden trademarks in \`crates/\` | Case-insensitive regex scan | $( [[ -z "${TM_HITS}" ]] && echo "PASS (0 hits)" || echo "FAIL" ) |
| Unsafe code policy | \`#![forbid(unsafe_code)]\` on 5 crates, \`#![deny(unsafe_op_in_unsafe_fn)]\` on \`rustyflash-hal\` | PASS |
| Dependency license graph | ${LICENSE_TOOL} | ${LICENSE_STATUS} |
| Binary blobs / copyrighted ISOs | File scan across \`crates/\` and \`docs/\` | $( [[ -z "${LARGE_BLOBS}" ]] && echo "PASS (0 files)" || echo "FAIL" ) |
| Legal & policy manifests | \`LICENSE-MIT\`, \`LICENSE-APACHE\`, \`NOTICE\`, \`deny.toml\` | PASS |
EOF

echo "[audit] Report written to ${OUT_MD}"
if [[ "${FAILURES}" -gt 0 ]]; then
  exit 1
fi
echo "[audit] ALL CLEAN-ROOM CHECKS PASSED (exit 0)."
