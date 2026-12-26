<p align="center">
  <img src="assets/icon-512.png" alt="RustyFlash — The Ignited Drive" width="128" height="128" />
</p>

![RustyFlash demo](assets/rustyflash-demo.gif)

# RustyFlash

A fast, native OS image flasher for macOS and Windows built with hardware safety first.

## Download

Get the latest installer from the **[Releases](https://github.com/wale-eddine/RustyFlash/releases/latest)** page:

- **macOS (Apple Silicon & Intel, macOS 13+):** Download `RustyFlash-macos-universal.dmg`, open it, and drag **RustyFlash** into **Applications**.
  - *First launch:* Because this release is not yet Apple-notarized, right-click **RustyFlash** and choose **Open** (or allow it in **System Settings → Privacy & Security → Open Anyway**).
- **Windows (x64 — Beta):** Download `RustyFlash-windows-x64.exe` and launch it directly.

## Features

- **System Drive Protection:** Hardware safety guardrails prevent accidental writes to your internal OS drive.
- **Native Elevation:** Uses Touch ID / macOS authorization on Mac and UAC on Windows when writing to physical media.
- **Direct Archive Flashing:** Flash `.iso`, `.img`, `.zst`, `.gz`, `.bz2`, `.xz`, and `.zip` images directly without extracting first.
- **Automatic Verification:** Verifies written blocks after flashing so you know the drive is ready before unplugging.
- **Windows 11 Unattended Setup:** Preview and customize `autounattend.xml` options before flashing.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
