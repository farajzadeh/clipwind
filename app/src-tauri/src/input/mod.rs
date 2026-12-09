//! Keyboard backends. Each one turns platform key events into engine events.
//!
//! - X11: grabs the shortcut, then the whole keyboard while the popup is open
//! - Wayland: reads /dev/input (evdev); can't keep keys from the focused app
//! - macOS: a Quartz event tap that drops keys while the popup is open

use crate::engine::{Event, Key, Mod};
use std::sync::Arc;

#[cfg(target_os = "linux")]
pub mod evdev_input;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "linux")]
pub mod x11;

/// What the app wants the backend to do after an event
#[derive(Debug, Default, Clone, Copy)]
pub struct Feedback {
    /// Keep this key away from the focused app
    pub consume: bool,
    /// The popup is cycling and wants every key
    pub grab: bool,
}

pub type Sink = Arc<dyn Fn(Event) -> Feedback + Send + Sync>;

/// Map a Linux evdev key code to an engine key
pub fn key_for_evdev(code: u16, trigger: u16) -> Key {
    if code == trigger {
        return Key::Trigger;
    }
    match code {
        29 | 97 => Key::Mod(Mod::Ctrl),
        125 | 126 => Key::Mod(Mod::Super),
        42 | 54 => Key::Mod(Mod::Shift),
        56 | 100 => Key::Mod(Mod::Alt),
        105 => Key::Left,
        106 => Key::Right,
        103 => Key::Up,
        108 => Key::Down,
        102 => Key::Home,
        107 => Key::End,
        1 => Key::Esc,
        28 | 96 => Key::Enter,
        31 | 53 => Key::Search, // S, /
        _ => Key::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evdev_mapping() {
        assert_eq!(key_for_evdev(47, 47), Key::Trigger);
        assert_eq!(key_for_evdev(125, 47), Key::Mod(Mod::Super));
        assert_eq!(key_for_evdev(31, 47), Key::Search);
        // A shortcut on S wins over search
        assert_eq!(key_for_evdev(31, 31), Key::Trigger);
        assert_eq!(key_for_evdev(30, 47), Key::Other);
    }
}
