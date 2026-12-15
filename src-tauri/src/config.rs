//! Persistent configuration in `~/.config/soplos-terminal/config` (no extension,
//! `key = value` format like Ghostty) and custom color schemes in
//! `~/.config/soplos-terminal/themes/`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub theme: String,
    pub color_scheme: String,
    pub font_family: String,
    pub font_size: f64,
    pub opacity: f64,
    pub padding: u32,
    pub cursor: String,
    pub cursor_blink: bool,
    pub copy_on_select: bool,
    pub confirm_close_running: bool,
    pub scrollback: u32,
    pub renderer: String,
    pub shell: String,
    pub columns: u16,
    pub rows: u16,
    pub language: String,
    pub keybinds: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            color_scheme: "soplos".into(),
            font_family: "\"JetBrains Mono\", \"Inconsolata for Powerline\", \"Hack\", \"DejaVu Sans Mono\", \"Liberation Mono\", \"Symbols Nerd Font Mono\", monospace".into(),
            font_size: 11.0,
            opacity: 0.95,
            padding: 6,
            cursor: "block".into(),
            cursor_blink: true,
            copy_on_select: false,
            confirm_close_running: true,
            scrollback: 10_000,
            renderer: "auto".into(),
            shell: String::new(),
            columns: 110,
            rows: 34,
            language: "system".into(),
            keybinds: Vec::new(),
        }
    }
}

impl Config {
    pub fn clamped(mut self) -> Self {
        if !matches!(self.theme.as_str(), "dark" | "light" | "system") {
            self.theme = "dark".into();
        }
        if self.color_scheme.trim().is_empty() {
            self.color_scheme = "soplos".into();
        }
        self.font_size = self.font_size.clamp(6.0, 40.0);
        self.opacity = self.opacity.clamp(0.3, 1.0);
        self.padding = self.padding.min(40);
        if !matches!(self.cursor.as_str(), "block" | "bar" | "underline") {
            self.cursor = "block".into();
        }
        self.scrollback = self.scrollback.clamp(500, 100_000);
        if !matches!(self.renderer.as_str(), "auto" | "gpu" | "compatible") {
            self.renderer = "auto".into();
        }
        self.shell = self.shell.trim().to_string();
        self.columns = self.columns.clamp(40, 300);
        self.rows = self.rows.clamp(12, 120);
        if !matches!(self.language.as_str(), "system" | "en" | "es" | "fr" | "de" | "pt" | "it" | "ro" | "ru") {
            self.language = "system".into();
        }
        self
    }

    pub fn parse(text: &str) -> Self {
        let mut cfg = Self::default();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = strip_quotes(v.trim());
            match key {
                "theme" => cfg.theme = val.to_lowercase(),
                "color-scheme" | "color_scheme" => cfg.color_scheme = val.to_string(),
                "font-family" | "font_family" => {
                    if !val.is_empty() {
                        cfg.font_family = val.to_string();
                    }
                }
                "font-size" | "font_size" => {
                    if let Ok(n) = val.parse::<f64>() {
                        cfg.font_size = n;
                    }
                }
                "opacity" | "background-opacity" => {
                    if let Ok(n) = val.parse::<f64>() {
                        cfg.opacity = n;
                    }
                }
                "padding" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.padding = n;
                    }
                }
                "cursor" | "cursor-style" => cfg.cursor = val.to_lowercase(),
                "cursor-blink" | "cursor_blink" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.cursor_blink = b;
                    }
                }
                "copy-on-select" | "copy_on_select" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.copy_on_select = b;
                    }
                }
                "confirm-close-running" | "confirm_close_running" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.confirm_close_running = b;
                    }
                }
                "scrollback" | "scrollback-lines" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.scrollback = n;
                    }
                }
                "renderer" => cfg.renderer = val.to_lowercase(),
                "shell" | "command" => cfg.shell = val.to_string(),
                "columns" | "window-width" => {
                    if let Ok(n) = val.parse::<u16>() {
                        cfg.columns = n;
                    }
                }
                "rows" | "window-height" => {
                    if let Ok(n) = val.parse::<u16>() {
                        cfg.rows = n;
                    }
                }
                "language" | "lang" => cfg.language = val.to_lowercase(),
                "keybind" => {
                    if !val.is_empty() {
                        cfg.keybinds.push(val.to_string());
                    }
                }
                _ => {}
            }
        }
        cfg.clamped()
    }

    pub fn serialize(&self) -> String {
        let c = self.clone().clamped();
        let mut out = format!(
            "# Soplos Terminal configuration\n\
             # Changes made in the Settings panel are saved here automatically.\n\n\
             theme = {}\n\
             color-scheme = {}\n\
             font-family = {}\n\
             font-size = {}\n\
             opacity = {:.2}\n\
             padding = {}\n\
             cursor = {}\n\
             cursor-blink = {}\n\
             copy-on-select = {}\n\
             confirm-close-running = {}\n\
             scrollback = {}\n\
             renderer = {}\n\
             shell = {}\n\
             columns = {}\n\
             rows = {}\n\
             language = {}\n",
            c.theme,
            c.color_scheme,
            c.font_family,
            c.font_size,
            c.opacity,
            c.padding,
            c.cursor,
            c.cursor_blink,
            c.copy_on_select,
            c.confirm_close_running,
            c.scrollback,
            c.renderer,
            c.shell,
            c.columns,
            c.rows,
            c.language,
        );
        for kb in &c.keybinds {
            out.push_str(&format!("keybind = {kb}\n"));
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorScheme {
    pub id: String,
    pub label: String,
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub cursor_accent: String,
    pub selection_background: String,
    pub selection_foreground: Option<String>,
    pub black: String,
    pub red: String,
    pub green: String,
    pub yellow: String,
    pub blue: String,
    pub magenta: String,
    pub cyan: String,
    pub white: String,
    pub bright_black: String,
    pub bright_red: String,
    pub bright_green: String,
    pub bright_yellow: String,
    pub bright_blue: String,
    pub bright_magenta: String,
    pub bright_cyan: String,
    pub bright_white: String,
}

impl ColorScheme {
    /// Parse a Ghostty-style theme file (`background = #...`, `palette = 0=#...`).
    pub fn parse_ghostty(id: &str, text: &str) -> Option<Self> {
        let mut label = id.to_string();
        let mut bg = String::from("#1a1a1a");
        let mut fg = String::from("#e0e0e0");
        let mut cursor = String::from("#ef5a33");
        let mut cursor_accent = String::from("#1a1a1a");
        let mut sel_bg = String::from("#4a2000");
        let mut sel_fg: Option<String> = None;
        let mut palette: HashMap<u8, String> = HashMap::new();

        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = strip_quotes(v.trim());
            match key {
                "name" => {
                    if !val.is_empty() {
                        label = val.to_string();
                    }
                }
                "background" => bg = val.to_string(),
                "foreground" => fg = val.to_string(),
                "cursor-color" | "cursor" => cursor = val.to_string(),
                "cursor-text" | "cursor-accent" => cursor_accent = val.to_string(),
                "selection-background" => sel_bg = val.to_string(),
                "selection-foreground" => sel_fg = Some(val.to_string()),
                "palette" => {
                    if let Some((idx, color)) = val.split_once('=') {
                        if let Ok(n) = idx.trim().parse::<u8>() {
                            if n < 16 {
                                palette.insert(n, color.trim().to_string());
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if palette.is_empty() && bg == "#1a1a1a" && fg == "#e0e0e0" {
            return None;
        }
        let p = |i: u8, fallback: &str| palette.get(&i).cloned().unwrap_or_else(|| fallback.to_string());
        Some(Self {
            id: id.to_string(),
            label,
            background: bg,
            foreground: fg,
            cursor,
            cursor_accent,
            selection_background: sel_bg,
            selection_foreground: sel_fg,
            black: p(0, "#111111"),
            red: p(1, "#ee5a6f"),
            green: p(2, "#4caf50"),
            yellow: p(3, "#fec431"),
            blue: p(4, "#ef5a33"),
            magenta: p(5, "#ff6b6b"),
            cyan: p(6, "#f08a3a"),
            white: p(7, "#c0c0c0"),
            bright_black: p(8, "#303032"),
            bright_red: p(9, "#ff6060"),
            bright_green: p(10, "#5cb85c"),
            bright_yellow: p(11, "#ff7d2e"),
            bright_blue: p(12, "#f08a3a"),
            bright_magenta: p(13, "#ff6b6b"),
            bright_cyan: p(14, "#fec431"),
            bright_white: p(15, "#ffffff"),
        })
    }
}

fn strip_quotes(s: &str) -> &str {
    if s.len() >= 2 && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\''))) {
        // Keep CSS font lists like `"JetBrains Mono", monospace` intact: only strip
        // if the entire value is a single quoted string with no inner quote.
        let inner = &s[1..s.len() - 1];
        if !inner.contains(s.chars().next().unwrap()) {
            return inner;
        }
    }
    s
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.to_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

pub fn config_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("soplos-terminal");
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("soplos-terminal")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config")
}

pub fn themes_dir() -> PathBuf {
    config_dir().join("themes")
}

pub fn load_from(path: &Path) -> (Config, bool) {
    match fs::read_to_string(path) {
        Ok(text) => (Config::parse(&text), true),
        Err(_) => (Config::default(), false),
    }
}

pub fn save_to(path: &Path, cfg: &Config) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, cfg.serialize()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn list_themes_in(dir: &Path) -> Vec<ColorScheme> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Ok(text) = fs::read_to_string(&path) {
            if let Some(scheme) = ColorScheme::parse_ghostty(stem, &text) {
                out.push(scheme);
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Detect the desktop's light/dark preference on Linux.
pub fn system_theme() -> String {
    if let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).to_lowercase();
            if s.contains("prefer-light") {
                return "light".into();
            }
            if s.contains("prefer-dark") {
                return "dark".into();
            }
        }
    }
    if let Ok(gtk_theme) = std::env::var("GTK_THEME") {
        if gtk_theme.to_lowercase().contains("light") {
            return "light".into();
        }
    }
    "dark".into()
}

/// Detect the system's UI language among the 8 Soplos languages, defaulting to `"en"`.
pub fn system_locale() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let code = val.split(['.', '_', '-']).next().unwrap_or("").to_lowercase();
            if matches!(code.as_str(), "en" | "es" | "fr" | "de" | "pt" | "it" | "ro" | "ru") {
                return code;
            }
        }
    }
    "en".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_values() {
        let mut cfg = Config::default();
        cfg.theme = "system".into();
        cfg.color_scheme = "soplos".into();
        cfg.font_size = 12.5;
        cfg.opacity = 0.85;
        cfg.padding = 10;
        cfg.copy_on_select = true;
        cfg.shell = "zsh".into();

        let parsed = Config::parse(&cfg.serialize());
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn partial_config_keeps_defaults_and_clamps() {
        let parsed = Config::parse(
            "# comment\n\
             background-opacity = 0.1\n\
             scrollback = 50\n\
             cursor-style = bar\n",
        );
        assert_eq!(parsed.opacity, 0.3);
        assert_eq!(parsed.scrollback, 500);
        assert_eq!(parsed.cursor, "bar");
        assert_eq!(parsed.color_scheme, "soplos");
    }

    #[test]
    fn parses_ghostty_palette_file() {
        let ghostty = "\
            background = #1a1a1a\n\
            foreground = #e0e0e0\n\
            cursor-color = #ef5a33\n\
            selection-background = #4a2000\n\
            selection-foreground = #e0e0e0\n\
            palette = 0=#111111\n\
            palette = 4=#ef5a33\n\
            palette = 15=#ffffff\n";
        let scheme = ColorScheme::parse_ghostty("soplos", ghostty).unwrap();
        assert_eq!(scheme.background, "#1a1a1a");
        assert_eq!(scheme.cursor, "#ef5a33");
        assert_eq!(scheme.blue, "#ef5a33");
        assert_eq!(scheme.bright_white, "#ffffff");
        assert_eq!(scheme.selection_foreground.as_deref(), Some("#e0e0e0"));
    }
}
