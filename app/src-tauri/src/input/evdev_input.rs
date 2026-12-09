//! Wayland (outside GNOME): read the keyboards directly from /dev/input.
//! This sees key releases no matter which window has focus. It can't keep
//! keys away from the focused app, so the popup never takes focus while cycling.
//!
//! Needs read access to /dev/input/event* (the `input` group, or Clipwind's
//! udev rule).

use super::{key_for_evdev, Sink};
use crate::engine::Event;
use evdev::{Device, InputEventKind, Key};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Name of our own virtual keyboard (see paste.rs): never read it back
pub const VIRTUAL_NAME: &str = "Clipwind virtual keyboard";

fn is_keyboard(d: &Device) -> bool {
    d.name() != Some(VIRTUAL_NAME)
        && d.supported_keys().is_some_and(|k| k.contains(Key::KEY_V) && k.contains(Key::KEY_LEFTCTRL))
}

/// Keyboards we can open right now
pub fn readable_keyboards() -> Vec<(PathBuf, Device)> {
    evdev::enumerate().filter(|(_, d)| is_keyboard(d)).collect()
}

pub fn available() -> bool {
    !readable_keyboards().is_empty()
}

pub fn start(trigger: u16, sink: Sink) -> Result<(), String> {
    if !available() {
        return Err("no readable keyboard in /dev/input".into());
    }
    let watching: Arc<Mutex<HashSet<PathBuf>>> = Arc::default();
    std::thread::Builder::new()
        .name("evdev-scan".into())
        .spawn(move || loop {
            // Pick up keyboards plugged in later, too
            for (path, mut dev) in readable_keyboards() {
                if !watching.lock().unwrap().insert(path.clone()) {
                    continue;
                }
                log::info!("reading keys from {} ({})", path.display(), dev.name().unwrap_or("?"));
                let sink = sink.clone();
                let watching = watching.clone();
                std::thread::spawn(move || {
                    loop {
                        let events = match dev.fetch_events() {
                            Ok(ev) => ev,
                            Err(_) => break, // unplugged
                        };
                        for ev in events {
                            if let InputEventKind::Key(key) = ev.kind() {
                                // value: 0 release, 1 press, 2 auto-repeat
                                let down = ev.value() != 0;
                                sink(Event { key: key_for_evdev(key.code(), trigger), down });
                            }
                        }
                    }
                    watching.lock().unwrap().remove(&path);
                });
            }
            std::thread::sleep(Duration::from_secs(3));
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}
