//! X11: a passive grab on the shortcut, then an active keyboard grab while the
//! popup cycles, so arrows, Esc and the modifier releases all come to us and
//! never reach the focused app (the same behaviour as the GNOME extension).

use super::{key_for_evdev, Feedback, Sink};
use crate::config::Shortcut;
use crate::engine::{Event, Mod};
use x11rb::connection::Connection;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, GrabStatus, ModMask};
use x11rb::protocol::Event as XEvent;
use x11rb::CURRENT_TIME;

/// X11 keycodes are evdev codes + 8
const OFFSET: u16 = 8;

fn mod_mask(m: Mod) -> ModMask {
    match m {
        Mod::Ctrl => ModMask::CONTROL,
        Mod::Super => ModMask::M4,
        Mod::Alt => ModMask::M1,
        Mod::Shift => ModMask::SHIFT,
    }
}

pub fn start(shortcut: &Shortcut, sink: Sink) -> Result<(), String> {
    let (conn, screen) = x11rb::connect(None).map_err(|e| format!("X11: {e}"))?;
    let root = conn.setup().roots[screen].root;
    let keycode = (shortcut.evdev + OFFSET) as u8;

    // Report held keys as press-only repeats instead of release+press pairs
    if conn.xkb_use_extension(1, 0).ok().and_then(|c| c.reply().ok()).is_some_and(|r| r.supported) {
        let flag = xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT;
        let _ = conn
            .xkb_per_client_flags(xkb::ID::USE_CORE_KBD.into(), flag, flag, 0u32.into(), 0u32.into(), 0u32.into())
            .map(|c| c.reply());
    }

    // Grab the shortcut with and without Caps Lock / Num Lock
    let base = shortcut.mods.iter().fold(ModMask::from(0u16), |m, &x| m | mod_mask(x));
    for extra in [0u16, ModMask::LOCK.into(), ModMask::M2.into(), u16::from(ModMask::LOCK) | u16::from(ModMask::M2)] {
        let mods = base | ModMask::from(extra);
        conn.grab_key(true, root, mods, keycode, GrabMode::ASYNC, GrabMode::ASYNC)
            .map_err(|e| format!("X11 grab: {e}"))?
            .check()
            .map_err(|e| format!("Ctrl+Super+V is already taken by another program ({e:?})"))?;
    }
    conn.flush().map_err(|e| e.to_string())?;

    let trigger = shortcut.evdev;
    let shortcut_mods = shortcut.mods.clone();
    std::thread::Builder::new()
        .name("x11-keys".into())
        .spawn(move || {
            let mut grabbed = false;
            loop {
                let event = match conn.wait_for_event() {
                    Ok(e) => e,
                    Err(e) => {
                        log::error!("X11 connection lost: {e}");
                        return;
                    }
                };
                let (detail, state, down) = match event {
                    XEvent::KeyPress(e) => (e.detail, e.state, true),
                    XEvent::KeyRelease(e) => (e.detail, e.state, false),
                    _ => continue,
                };
                let code = (detail as u16).saturating_sub(OFFSET);

                // The passive grab fires before we have seen any modifier
                // presses: tell the engine what is already held
                if !grabbed && down && code == trigger {
                    for &m in &shortcut_mods {
                        if u16::from(state) & u16::from(mod_mask(m)) != 0 {
                            sink(Event::down(crate::engine::Key::Mod(m)));
                        }
                    }
                    let shift = u16::from(state) & u16::from(ModMask::SHIFT) != 0;
                    sink(Event { key: crate::engine::Key::Mod(Mod::Shift), down: shift });
                }

                let fb: Feedback = sink(Event { key: key_for_evdev(code, trigger), down });

                if fb.grab && !grabbed {
                    let ok = conn
                        .grab_keyboard(false, root, CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC)
                        .ok()
                        .and_then(|c| c.reply().ok())
                        .is_some_and(|r| r.status == GrabStatus::SUCCESS);
                    grabbed = ok;
                    if !ok {
                        log::warn!("could not grab the keyboard");
                    }
                } else if !fb.grab && grabbed {
                    let _ = conn.ungrab_keyboard(CURRENT_TIME);
                    grabbed = false;
                }
                let _ = conn.flush();
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}
