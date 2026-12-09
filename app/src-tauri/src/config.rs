//! Settings, stored as JSON in the user's config folder
//! (~/.config/clipwind/config.json, ~/Library/Application Support/clipwind/config.json).

use crate::engine::Mod;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// e.g. "Ctrl+Super+V". On macOS, Super is the Command key.
    pub shortcut: String,
    pub history_size: usize,
    pub save_history: bool,
    pub remove_duplicates: bool,
    pub skip_whitespace: bool,
    pub paste_on_release: bool,
    pub remember_position: bool,
    pub wrap_around: bool,
    pub move_to_top: bool,
    pub paste_delay_ms: u64,
    /// X11 window classes that get Ctrl+Shift+V
    pub terminal_apps: Vec<String>,
    /// Wayland can't tell which app is focused: keys used to paste there
    pub wayland_paste_keys: String,
    pub animation: bool,
    pub show_hints: bool,
    pub popup_position: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            shortcut: "Ctrl+Super+V".into(),
            history_size: 200,
            save_history: true,
            remove_duplicates: true,
            skip_whitespace: true,
            paste_on_release: true,
            remember_position: true,
            wrap_around: true,
            move_to_top: false,
            paste_delay_ms: 150,
            terminal_apps: [
                "gnome-terminal", "kgx", "ptyxis", "konsole", "xfce4-terminal", "mate-terminal",
                "tilix", "terminator", "kitty", "alacritty", "wezterm", "foot", "xterm", "urxvt",
                "st", "lxterminal", "qterminal", "guake", "tilda", "blackbox",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            wayland_paste_keys: "Ctrl+V".into(),
            animation: true,
            show_hints: true,
            popup_position: "top".into(),
        }
    }
}

/// A parsed shortcut: modifiers plus one letter or digit key
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: Vec<Mod>,
    /// Physical key, as a Linux evdev code (layout independent)
    pub evdev: u16,
    /// The key as a lowercase character (macOS maps it to its own key code)
    pub key: char,
    pub label: String,
}

pub fn parse_mod(s: &str) -> Option<Mod> {
    match s.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some(Mod::Ctrl),
        "super" | "meta" | "win" | "cmd" | "command" => Some(Mod::Super),
        "shift" => Some(Mod::Shift),
        "alt" | "option" | "opt" => Some(Mod::Alt),
        _ => None,
    }
}

/// Evdev codes of the letter and digit keys (US positions)
pub fn evdev_for(key: &str) -> Option<u16> {
    const LETTERS: &[(char, u16)] = &[
        ('q', 16), ('w', 17), ('e', 18), ('r', 19), ('t', 20), ('y', 21), ('u', 22), ('i', 23),
        ('o', 24), ('p', 25), ('a', 30), ('s', 31), ('d', 32), ('f', 33), ('g', 34), ('h', 35),
        ('j', 36), ('k', 37), ('l', 38), ('z', 44), ('x', 45), ('c', 46), ('v', 47), ('b', 48),
        ('n', 49), ('m', 50), ('1', 2), ('2', 3), ('3', 4), ('4', 5), ('5', 6), ('6', 7),
        ('7', 8), ('8', 9), ('9', 10), ('0', 11),
    ];
    let mut chars = key.chars();
    let c = chars.next()?.to_ascii_lowercase();
    if chars.next().is_some() {
        return None;
    }
    LETTERS.iter().find(|(k, _)| *k == c).map(|(_, code)| *code)
}

pub fn parse_shortcut(s: &str) -> Result<Shortcut, String> {
    let parts: Vec<&str> = s.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    let (key, mods) = parts.split_last().ok_or("empty shortcut")?;
    let mut parsed = Vec::new();
    for m in mods {
        let m = parse_mod(m).ok_or(format!("unknown modifier '{m}'"))?;
        if m == Mod::Shift {
            return Err("Shift is used to step backwards and can't be part of the shortcut".into());
        }
        if !parsed.contains(&m) {
            parsed.push(m);
        }
    }
    if parsed.is_empty() {
        return Err("the shortcut needs at least one modifier".into());
    }
    let evdev = evdev_for(key).ok_or(format!("'{key}' must be a single letter or digit"))?;
    Ok(Shortcut { mods: parsed, evdev, key: key.chars().next().unwrap().to_ascii_lowercase(), label: s.to_string() })
}

impl Config {
    pub fn path() -> PathBuf {
        config_dir().join("config.json")
    }

    /// Load the config, writing the defaults on first run so it is easy to edit
    pub fn load() -> Config {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                log::warn!("{}: {e}; using defaults", path.display());
                Config::default()
            }),
            Err(_) => {
                let c = Config::default();
                c.save();
                c
            }
        }
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            if let Err(e) = std::fs::write(&path, text) {
                log::warn!("could not write {}: {e}", path.display());
            }
        }
    }

    pub fn shortcut(&self) -> Shortcut {
        parse_shortcut(&self.shortcut).unwrap_or_else(|e| {
            log::warn!("shortcut '{}': {e}; using Ctrl+Super+V", self.shortcut);
            parse_shortcut("Ctrl+Super+V").unwrap()
        })
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CLIPWIND_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    base_dir(true).join("clipwind")
}

pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CLIPWIND_DATA_DIR") {
        return PathBuf::from(dir);
    }
    // Not "clipwind": that folder belongs to the GNOME extension's history
    base_dir(false).join("clipwind-app")
}

fn base_dir(config: bool) -> PathBuf {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    if cfg!(target_os = "macos") {
        return home.join("Library/Application Support");
    }
    let (var, fallback) = if config { ("XDG_CONFIG_HOME", ".config") } else { ("XDG_DATA_HOME", ".local/share") };
    std::env::var(var).map(PathBuf::from).unwrap_or_else(|_| home.join(fallback))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        let s = parse_shortcut("Ctrl+Super+V").unwrap();
        assert_eq!(s.mods, vec![Mod::Ctrl, Mod::Super]);
        assert_eq!(s.evdev, 47);
        assert_eq!(parse_shortcut("cmd + ctrl + b").unwrap().evdev, 48);
        assert!(parse_shortcut("V").is_err());
        assert!(parse_shortcut("Ctrl+Shift+V").is_err());
        assert!(parse_shortcut("Ctrl+F5").is_err());
    }

    #[test]
    fn partial_config_keeps_defaults() {
        let c: Config = serde_json::from_str(r#"{"history_size": 50}"#).unwrap();
        assert_eq!(c.history_size, 50);
        assert!(c.paste_on_release);
        assert_eq!(c.shortcut, "Ctrl+Super+V");
    }
}
