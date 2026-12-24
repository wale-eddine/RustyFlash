# RustyFlash Design System (`DESIGN.md`)

## Brand Identity — "The Ignited Drive"

RustyFlash uses a precision hardware-instrument aesthetic: machined dark anodized surfaces, hairline borders, tabular numerals, and a restrained warm Rust-copper thermal accent (`#F97316`) that transitions to signal green (`#22C55E`) during cryptographic SHA-256 verification.

### Master Vector & Platform Icons
- `assets/logo.svg` — 512×512 clean-room vector master ("The Ignited Drive")
- `assets/icon-512.png` — 512×512 rasterized app icon (used in `README.md` hero)
- `assets/icon.icns` — macOS multi-resolution iconset (`16..1024px`)
- `assets/icon.ico` — Windows multi-size icon (`16`, `32`, `48`, `256px`)

---

## Color Tokens

### Dark Theme — **Obsidian Copper** (Default)

| Token | Hex / Value | Usage |
| :--- | :--- | :--- |
| `window_bg` | `#0C0C0E` | Root window canvas |
| `surface_card` | `#141418` | Primary pipeline cards & top bar (with `rgba(255,255,255,0.06)` 1px top highlight) |
| `surface_elevated` | `#1C1C22` | Controls, interactive tiles, sparkline well, drawer chips |
| `border_hairline` | `#24242C` | 1px precision dividers & card outlines |
| `text_primary` | `#F4F4F6` | Primary headings, labels, telemetry figures |
| `text_secondary` | `#9696A4` | Metadata, section codes (`01 //`), secondary hints |
| `accent` | `#F97316` | Active flashing progress, selected drive ring, sparkline bars, ignited LED core |
| `accent_hover` | `#FB923C` | Hover state for primary CTA & active accents |
| `accent_tint` | `#F9731624` | Selected drive surface tint & active pill wash |
| `verified` | `#22C55E` | Cold SHA-256 verification progress, sparkline shift during verify, MCP healthy dot |
| `danger` | `#EF4444` | Cancel active flash, physical erase confirmation sheet, hard errors |

### Light Theme — **Alabaster Copper**

| Token | Hex / Value | Usage |
| :--- | :--- | :--- |
| `window_bg` | `#F5F5F7` | Root window canvas |
| `surface_card` | `#FFFFFF` | Primary pipeline cards & top bar |
| `surface_elevated` | `#ECECF0` | Controls, interactive tiles, sparkline well |
| `border_hairline` | `#E2E2E8` | 1px precision dividers & card outlines |
| `text_primary` | `#111114` | Primary headings, labels, telemetry figures |
| `text_secondary` | `#5C5C68` | Metadata, section codes, secondary hints |
| `accent` | `#EA580C` | Active flashing progress, selected drive ring, sparkline bars |
| `accent_hover` | `#F97316` | Hover state for primary CTA |
| `accent_tint` | `#EA580C18` | Selected drive surface tint |
| `verified` | `#16A34A` | Cold SHA-256 verification progress & verified state |
| `danger` | `#DC2626` | Cancel active flash, physical erase confirmation sheet, hard errors |

---

## User Theme Overrides (`~/.config/rustyflash/theme.toml`)

Users can optionally override any dark or light token without recompiling:

```toml
[dark]
accent = "#F97316"
window_bg = "#0C0C0E"

[light]
accent = "#EA580C"
```

Invalid or missing keys gracefully fall back to the built-in **Obsidian Copper** / **Alabaster Copper** defaults.
