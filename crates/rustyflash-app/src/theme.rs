use crate::model::ThemeMode;
use std::path::PathBuf;

/// Precision hardware-instrument color tokens for RustyFlash.
/// RGB fields are `0xRRGGBB`; RGBA fields (`accent_tint`, `card_top_highlight`) are `0xRRGGBBAA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeTokens {
    pub window_bg: u32,
    pub surface_card: u32,
    pub card_top_highlight: u32,
    pub surface_elevated: u32,
    pub border_hairline: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub accent_tint: u32,
    pub verified: u32,
    pub danger: u32,
}

impl ThemeTokens {
    /// Obsidian Copper (Dark Default)
    pub fn obsidian_copper() -> Self {
        Self {
            window_bg: 0x0C0C0E,
            surface_card: 0x141418,
            card_top_highlight: 0xFFFF_FF0F, // rgba(255, 255, 255, 0.06)
            surface_elevated: 0x1C1C22,
            border_hairline: 0x24242C,
            text_primary: 0xF4F4F6,
            text_secondary: 0x9696A4,
            accent: 0xF97316,
            accent_hover: 0xFB923C,
            accent_tint: 0xF973_1624,
            verified: 0x22C55E,
            danger: 0xEF4444,
        }
    }

    /// Alabaster Copper (Light)
    pub fn alabaster_copper() -> Self {
        Self {
            window_bg: 0xF5F5F7,
            surface_card: 0xFFFFFF,
            card_top_highlight: 0x0000_0000,
            surface_elevated: 0xECECF0,
            border_hairline: 0xE2E2E8,
            text_primary: 0x111114,
            text_secondary: 0x5C5C68,
            accent: 0xEA580C,
            accent_hover: 0xF97316,
            accent_tint: 0xEA58_0C18,
            verified: 0x16A34A,
            danger: 0xDC2626,
        }
    }

    fn apply_key(&mut self, key: &str, raw_val: &str) {
        match key {
            "window_bg" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.window_bg = c;
                }
            }
            "surface_card" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.surface_card = c;
                }
            }
            "surface_elevated" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.surface_elevated = c;
                }
            }
            "border_hairline" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.border_hairline = c;
                }
            }
            "text_primary" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.text_primary = c;
                }
            }
            "text_secondary" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.text_secondary = c;
                }
            }
            "accent" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.accent = c;
                }
            }
            "accent_hover" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.accent_hover = c;
                }
            }
            "accent_tint" => {
                if let Some(c) = parse_rgba_hex(raw_val) {
                    self.accent_tint = c;
                }
            }
            "card_top_highlight" => {
                if let Some(c) = parse_rgba_hex(raw_val) {
                    self.card_top_highlight = c;
                }
            }
            "verified" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.verified = c;
                }
            }
            "danger" => {
                if let Some(c) = parse_rgb_hex(raw_val) {
                    self.danger = c;
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeConfig {
    pub dark: ThemeTokens,
    pub light: ThemeTokens,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            dark: ThemeTokens::obsidian_copper(),
            light: ThemeTokens::alabaster_copper(),
        }
    }
}

impl ThemeConfig {
    pub fn for_mode(&self, mode: ThemeMode) -> ThemeTokens {
        match mode {
            ThemeMode::Dark => self.dark,
            ThemeMode::Light => self.light,
        }
    }

    /// Default user override path: `~/.config/rustyflash/theme.toml`
    pub fn default_config_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)?;
        Some(home.join(".config").join("rustyflash").join("theme.toml"))
    }

    /// Load user overrides from `~/.config/rustyflash/theme.toml`, falling back gracefully.
    pub fn load_or_default() -> Self {
        let Some(path) = Self::default_config_path() else {
            return Self::default();
        };
        let Ok(contents) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        Self::from_toml_str(&contents)
    }

    /// Parse `[dark]` and `[light]` sections with hex color strings, ignoring invalid entries.
    pub fn from_toml_str(input: &str) -> Self {
        let mut cfg = Self::default();
        let mut section: Option<ThemeMode> = None;

        for raw_line in input.lines() {
            let line = strip_inline_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let name = line[1..line.len() - 1].trim().to_ascii_lowercase();
                section = match name.as_str() {
                    "dark" => Some(ThemeMode::Dark),
                    "light" => Some(ThemeMode::Light),
                    _ => None,
                };
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            match section {
                Some(ThemeMode::Dark) => cfg.dark.apply_key(key, val),
                Some(ThemeMode::Light) => cfg.light.apply_key(key, val),
                None => {}
            }
        }
        cfg
    }
}

fn strip_inline_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut quote_char = '\0';
    for (idx, ch) in line.char_indices() {
        if in_quotes {
            if ch == quote_char {
                in_quotes = false;
            }
        } else if ch == '"' || ch == '\'' {
            in_quotes = true;
            quote_char = ch;
        } else if ch == '#' {
            return &line[..idx];
        }
    }
    line
}

fn parse_rgb_hex(s: &str) -> Option<u32> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn parse_rgba_hex(s: &str) -> Option<u32> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    match hex.len() {
        8 => u32::from_str_radix(hex, 16).ok(),
        6 => u32::from_str_radix(hex, 16)
            .ok()
            .map(|rgb| (rgb << 8) | 0xFF),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_tokens_match_obsidian_and_alabaster_copper() {
        let cfg = ThemeConfig::default();
        assert_eq!(cfg.dark.window_bg, 0x0C0C0E);
        assert_eq!(cfg.dark.surface_card, 0x141418);
        assert_eq!(cfg.dark.accent, 0xF97316);
        assert_eq!(cfg.dark.accent_tint, 0xF973_1624);
        assert_eq!(cfg.dark.verified, 0x22C55E);

        assert_eq!(cfg.light.window_bg, 0xF5F5F7);
        assert_eq!(cfg.light.surface_card, 0xFFFFFF);
        assert_eq!(cfg.light.accent, 0xEA580C);
        assert_eq!(cfg.light.accent_tint, 0xEA58_0C18);
        assert_eq!(cfg.light.verified, 0x16A34A);
    }

    #[test]
    fn toml_overrides_parse_and_fallback_gracefully() {
        let src = r##"
            # User override file
            [dark]
            accent = "#FF6B00" # custom warm copper
            accent_tint = "#FF6B0030"
            window_bg = "not-a-color"

            [light]
            accent = "#C2410C"
            unknown_key = "#123456"
        "##;
        let cfg = ThemeConfig::from_toml_str(src);
        assert_eq!(cfg.dark.accent, 0xFF6B00);
        assert_eq!(cfg.dark.accent_tint, 0xFF6B_0030);
        // Invalid value falls back to Obsidian Copper default
        assert_eq!(cfg.dark.window_bg, 0x0C0C0E);
        assert_eq!(cfg.light.accent, 0xC2410C);
        assert_eq!(cfg.light.window_bg, 0xF5F5F7);
    }
}
