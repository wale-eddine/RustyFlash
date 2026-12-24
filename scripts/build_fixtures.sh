#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/tests/fixtures/generated"
mkdir -p "${OUT_DIR}/mock_win_tree/sources" "${OUT_DIR}/mock_win_tree/efi/boot"

echo "[fixtures] Generating deterministic 4 MiB synthetic bootable image..."
python3 - "${OUT_DIR}/golden_boot.img" <<'PY'
import hashlib, struct, sys

out_path = sys.argv[1]
size = 4 * 1024 * 1024  # 4 MiB
buf = bytearray(size)

# Deterministic PRNG fill (xorshift64*) starting from fixed seed
state = 0x5255535459464C41  # "RUSTYFLA"
chunk = bytearray(4096)
for offset in range(0, size, 4096):
    for i in range(0, 4096, 8):
        state ^= (state >> 12) & 0xFFFFFFFFFFFFFFFF
        state ^= (state << 25) & 0xFFFFFFFFFFFFFFFF
        state ^= (state >> 27) & 0xFFFFFFFFFFFFFFFF
        val = (state * 0x2545F4914F6CDD1D) & 0xFFFFFFFFFFFFFFFF
        struct.pack_into("<Q", chunk, i, val)
    buf[offset:offset+4096] = chunk

# Sector 0: MBR with 1 bootable hybrid partition (type 0x0C FAT32 LBA) + 0x55AA signature
buf[0:446] = b"\xFA\x31\xC0\x8E\xD8\xEB\xFE" + b"\x00" * (446 - 7)
# Partition 1: bootable=0x80, type=0x0C, start_lba=2048, sector_count=6144
struct.pack_into("<B3sB3sII", buf, 446, 0x80, b"\x00\x02\x00", 0x0C, b"\x00\x00\x00", 2048, 6144)
buf[462:510] = b"\x00" * 48
buf[510] = 0x55
buf[511] = 0xAA

# Sector 1 (offset 512): GPT header ("EFI PART")
buf[512:1024] = b"\x00" * 512
buf[512:520] = b"EFI PART"
struct.pack_into("<I", buf, 520, 0x00010000)  # Revision 1.0
struct.pack_into("<I", buf, 524, 92)          # Header size
struct.pack_into("<Q", buf, 536, 1)           # Current LBA
struct.pack_into("<Q", buf, 544, 8191)        # Backup LBA
struct.pack_into("<Q", buf, 552, 34)          # First usable LBA
struct.pack_into("<Q", buf, 560, 8158)        # Last usable LBA
struct.pack_into("<Q", buf, 584, 2)           # Partition entries LBA
struct.pack_into("<I", buf, 592, 128)         # Number of partition entries
struct.pack_into("<I", buf, 596, 128)         # Size of each partition entry

# Sector 16 (offset 32768): ISO-9660 Primary Volume Descriptor
pvd = 32768
buf[pvd:pvd+2048] = b"\x00" * 2048
buf[pvd] = 0x01
buf[pvd+1:pvd+6] = b"CD001"
buf[pvd+6] = 0x01
vol_id = b"RUSTYFLASH_SYNTH_OS".ljust(32, b" ")
buf[pvd+40:pvd+72] = vol_id

# Sector 17 (offset 34816): El Torito Boot Record Volume Descriptor
el = 34816
buf[el:el+2048] = b"\x00" * 2048
buf[el] = 0x00
buf[el+1:el+6] = b"CD001"
buf[el+6] = 0x01
buf[el+7:el+30] = b"EL TORITO SPECIFICATION"

with open(out_path, "wb") as f:
    f.write(buf)

digest = hashlib.sha256(buf).hexdigest()
print(f"[fixtures] golden_boot.img ({size} bytes) sha256={digest}")
PY

echo "[fixtures] Compressing golden_boot.img into .gz, .xz, .zst, .bz2, .zip..."
gzip -kf -c "${OUT_DIR}/golden_boot.img" > "${OUT_DIR}/golden_boot.img.gz"
xz -kf -1 -c "${OUT_DIR}/golden_boot.img" > "${OUT_DIR}/golden_boot.img.xz"
zstd -q -f -1 "${OUT_DIR}/golden_boot.img" -o "${OUT_DIR}/golden_boot.img.zst"
bzip2 -kf -c "${OUT_DIR}/golden_boot.img" > "${OUT_DIR}/golden_boot.img.bz2"
rm -f "${OUT_DIR}/golden_boot.img.zip"
(cd "${OUT_DIR}" && zip -q -1 golden_boot.img.zip golden_boot.img)

echo "[fixtures] Generating SHA256SUMS..."
(cd "${OUT_DIR}" && shasum -a 256 golden_boot.img golden_boot.img.gz golden_boot.img.xz golden_boot.img.zst golden_boot.img.bz2 golden_boot.img.zip > SHA256SUMS)

echo "[fixtures] Creating synthetic mock Windows media tree..."
printf "SYNTHETIC_WIM_STUB_HEADER\n" > "${OUT_DIR}/mock_win_tree/sources/install.wim"
printf "SYNTHETIC_EFI_STUB\n" > "${OUT_DIR}/mock_win_tree/efi/boot/bootx64.efi"

cat > "${OUT_DIR}/golden_autounattend.xml" <<'XML'
<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend">
  <settings pass="windowsPE">
    <component name="Microsoft-Windows-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
          <Order>1</Order>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassTPMCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
          <Order>2</Order>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassSecureBootCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
          <Order>3</Order>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassRAMCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
      </RunSynchronous>
    </component>
  </settings>
  <settings pass="specialize">
    <component name="Microsoft-Windows-Deployment" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
          <Order>1</Order>
          <Path>reg add HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE /v BypassNRO /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
      </RunSynchronous>
    </component>
  </settings>
  <settings pass="oobeSystem">
    <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <OOBE>
        <HideEULAPage>true</HideEULAPage>
        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>
        <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>
        <ProtectYourPC>3</ProtectYourPC>
      </OOBE>
      <UserAccounts>
        <LocalAccounts>
          <LocalAccount wcm:action="add" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
            <Name>rusty</Name>
            <DisplayName>rusty</DisplayName>
            <Group>Administrators</Group>
            <Password>
              <Value></Value>
              <PlainText>true</PlainText>
            </Password>
          </LocalAccount>
        </LocalAccounts>
      </UserAccounts>
    </component>
  </settings>
</unattend>
XML

echo "[fixtures] Done. Generated files:"
ls -lh "${OUT_DIR}"
