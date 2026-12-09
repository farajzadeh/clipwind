//! macOS: a Quartz event tap. While the popup is cycling it drops every key so
//! the app underneath never sees arrows or Esc. Needs the Accessibility
//! permission (System Settings → Privacy & Security → Accessibility).

use super::Sink;
use crate::engine::{Event, Key, Mod};
use core_foundation::base::TCFType;
use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
use core_graphics::event::{
    CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult, EventField,
};
use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

extern "C" {
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
}

/// The tap's mach port, so the callback can switch the tap back on: macOS
/// disables a tap whose callback is too slow, and would otherwise leave the
/// shortcut dead until the app restarts
static TAP_PORT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// macOS virtual key code (kVK_ANSI_*) for a letter or digit
pub fn keycode_for(c: char) -> Option<i64> {
    const KEYS: &[(char, i64)] = &[
        ('a', 0), ('s', 1), ('d', 2), ('f', 3), ('h', 4), ('g', 5), ('z', 6), ('x', 7), ('c', 8),
        ('v', 9), ('b', 11), ('q', 12), ('w', 13), ('e', 14), ('r', 15), ('y', 16), ('t', 17),
        ('1', 18), ('2', 19), ('3', 20), ('4', 21), ('6', 22), ('5', 23), ('9', 25), ('7', 26),
        ('8', 28), ('0', 29), ('o', 31), ('u', 32), ('i', 34), ('p', 35), ('l', 37), ('j', 38),
        ('k', 40), ('n', 45), ('m', 46),
    ];
    KEYS.iter().find(|(k, _)| *k == c.to_ascii_lowercase()).map(|(_, v)| *v)
}

fn key_for(code: i64, trigger: i64) -> Key {
    if code == trigger {
        return Key::Trigger;
    }
    match code {
        123 => Key::Left,
        124 => Key::Right,
        125 => Key::Down,
        126 => Key::Up,
        115 => Key::Home,
        119 => Key::End,
        53 => Key::Esc,
        36 | 76 => Key::Enter,
        1 | 44 => Key::Search, // S, /
        _ => Key::Other,
    }
}

const MODS: [(Mod, CGEventFlags); 4] = [
    (Mod::Ctrl, CGEventFlags::CGEventFlagControl),
    (Mod::Super, CGEventFlags::CGEventFlagCommand),
    (Mod::Shift, CGEventFlags::CGEventFlagShift),
    (Mod::Alt, CGEventFlags::CGEventFlagAlternate),
];

/// Starts the tap on its own thread. Errors if Accessibility isn't granted.
pub fn start(trigger_char: char, sink: Sink) -> Result<(), String> {
    let trigger = keycode_for(trigger_char).ok_or("unsupported shortcut key")?;
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("event-tap".into())
        .spawn(move || {
            // Modifier state from the last FlagsChanged event
            let flags_cell = Cell::new(CGEventFlags::empty());
            let tap = CGEventTap::new(
                CGEventTapLocation::Session,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::Default,
                vec![CGEventType::KeyDown, CGEventType::KeyUp, CGEventType::FlagsChanged],
                move |_proxy, etype, event| match etype {
                    CGEventType::FlagsChanged => {
                        let now = event.get_flags();
                        let before = flags_cell.get();
                        for (m, f) in MODS {
                            if now.contains(f) != before.contains(f) {
                                sink(Event { key: Key::Mod(m), down: now.contains(f) });
                            }
                        }
                        flags_cell.set(now);
                        CallbackResult::Keep
                    }
                    CGEventType::KeyDown | CGEventType::KeyUp => {
                        let code = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
                        let fb = sink(Event { key: key_for(code, trigger), down: matches!(etype, CGEventType::KeyDown) });
                        if fb.consume {
                            CallbackResult::Drop
                        } else {
                            CallbackResult::Keep
                        }
                    }
                    CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
                        log::warn!("macOS paused the event tap; turning it back on");
                        let port = TAP_PORT.load(Ordering::SeqCst);
                        if !port.is_null() {
                            unsafe { CGEventTapEnable(port, true) };
                        }
                        CallbackResult::Keep
                    }
                    _ => CallbackResult::Keep,
                },
            );
            let Ok(tap) = tap else {
                let _ = tx.send(Err(
                    "Clipwind needs the Accessibility permission (System Settings → Privacy & Security → Accessibility)"
                        .into(),
                ));
                return;
            };
            TAP_PORT.store(tap.mach_port().as_concrete_TypeRef() as *mut c_void, Ordering::SeqCst);
            let Ok(source) = tap.mach_port().create_runloop_source(0) else {
                let _ = tx.send(Err("could not attach the event tap".into()));
                return;
            };
            CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopCommonModes });
            tap.enable();
            let _ = tx.send(Ok(()));
            CFRunLoop::run_current();
        })
        .map_err(|e| e.to_string())?;
    rx.recv().unwrap_or(Err("event tap thread ended".into()))
}
