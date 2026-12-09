//! Pressing Ctrl+V (Cmd+V on macOS) in the focused app

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    CtrlV,
    CtrlShiftV,
}

pub trait Paster: Send {
    fn paste(&mut self, keys: Keys) -> Result<(), String>;
    /// Window class of the focused app, if the platform can tell
    fn focused_class(&mut self) -> Option<String> {
        None
    }
    fn name(&self) -> &'static str;
    /// Note which window has focus when the popup opens
    fn remember_focus(&mut self) {}
    /// Give focus back to that window (after a search took it)
    fn restore_focus(&mut self) {}
}

/// No way to press keys: the item is only put on the clipboard
pub struct CopyOnly;
impl Paster for CopyOnly {
    fn paste(&mut self, _: Keys) -> Result<(), String> {
        Err("pasting is not available here; the item is on the clipboard".into())
    }
    fn name(&self) -> &'static str {
        "copy only"
    }
}

#[cfg(target_os = "linux")]
pub mod x11 {
    use super::{Keys, Paster};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
    use x11rb::protocol::xtest::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;

    // X11 keycodes (evdev + 8): physical keys, so any layout works
    const CTRL: u8 = 37;
    const SHIFT: u8 = 50;
    const V: u8 = 55;

    pub struct X11Paster {
        conn: RustConnection,
        root: Window,
        previous: Option<Window>,
    }

    impl X11Paster {
        pub fn new() -> Result<Self, String> {
            let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
            let root = conn.setup().roots[screen].root;
            Ok(X11Paster { conn, root, previous: None })
        }

        fn key(&self, code: u8, down: bool) -> Result<(), String> {
            let kind = if down { 2 } else { 3 }; // KeyPress / KeyRelease
            self.conn
                .xtest_fake_input(kind, code, x11rb::CURRENT_TIME, self.root, 0, 0, 0)
                .map_err(|e| e.to_string())?;
            Ok(())
        }

        fn atom(&self, name: &str) -> Option<u32> {
            Some(self.conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom)
        }

        pub fn active_window(&self) -> Option<Window> {
            let atom = self.atom("_NET_ACTIVE_WINDOW")?;
            let reply = self.conn.get_property(false, self.root, atom, AtomEnum::WINDOW, 0, 1).ok()?.reply().ok()?;
            let win = reply.value32()?.next().filter(|w| *w != 0);
            win
        }
    }

    impl Paster for X11Paster {
        fn paste(&mut self, keys: Keys) -> Result<(), String> {
            let shift = keys == Keys::CtrlShiftV;
            self.key(CTRL, true)?;
            if shift {
                self.key(SHIFT, true)?;
            }
            self.key(V, true)?;
            self.key(V, false)?;
            if shift {
                self.key(SHIFT, false)?;
            }
            self.key(CTRL, false)?;
            self.conn.flush().map_err(|e| e.to_string())
        }

        fn focused_class(&mut self) -> Option<String> {
            let win = self.active_window()?;
            let reply = self.conn.get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256).ok()?.reply().ok()?;
            // WM_CLASS is "instance\0class\0"; the class is the useful part
            let parts: Vec<String> = reply
                .value
                .split(|b| *b == 0)
                .filter(|p| !p.is_empty())
                .map(|p| String::from_utf8_lossy(p).to_lowercase())
                .collect();
            Some(parts.join(" "))
        }

        fn name(&self) -> &'static str {
            "X11 (XTest)"
        }

        fn remember_focus(&mut self) {
            self.previous = self.active_window().or_else(|| {
                let focus = self.conn.get_input_focus().ok()?.reply().ok()?.focus;
                (focus > 1).then_some(focus) // 0 = None, 1 = PointerRoot
            });
        }

        fn restore_focus(&mut self) {
            use x11rb::protocol::xproto::{ClientMessageEvent, EventMask, InputFocus};
            let Some(win) = self.previous else { return };
            // Ask the window manager first, then set it directly in case there is none
            if let Some(atom) = self.atom("_NET_ACTIVE_WINDOW") {
                let ev = ClientMessageEvent::new(32, win, atom, [2u32, 0, 0, 0, 0]);
                let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
                let _ = self.conn.send_event(false, self.root, mask, ev);
            }
            let _ = self.conn.set_input_focus(InputFocus::PARENT, win, x11rb::CURRENT_TIME);
            let _ = self.conn.flush();
        }
    }
}

#[cfg(target_os = "linux")]
pub mod uinput {
    use super::{Keys, Paster};
    use crate::input::evdev_input::VIRTUAL_NAME;
    use evdev::uinput::{VirtualDevice, VirtualDeviceBuilder};
    use evdev::{AttributeSet, EventType, InputEvent, Key};
    use std::time::Duration;

    pub struct UinputPaster {
        dev: VirtualDevice,
    }

    impl UinputPaster {
        /// Create the virtual keyboard once at startup: compositors take a
        /// moment to notice a new device
        pub fn new() -> Result<Self, String> {
            let mut keys = AttributeSet::<Key>::new();
            for k in [Key::KEY_LEFTCTRL, Key::KEY_LEFTSHIFT, Key::KEY_V] {
                keys.insert(k);
            }
            let dev = VirtualDeviceBuilder::new()
                .map_err(|e| format!("/dev/uinput: {e}"))?
                .name(VIRTUAL_NAME)
                .with_keys(&keys)
                .map_err(|e| e.to_string())?
                .build()
                .map_err(|e| e.to_string())?;
            Ok(UinputPaster { dev })
        }

        fn emit(&mut self, key: Key, down: bool) -> Result<(), String> {
            let ev = InputEvent::new(EventType::KEY, key.code(), down as i32);
            self.dev.emit(&[ev]).map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_millis(8));
            Ok(())
        }
    }

    impl Paster for UinputPaster {
        fn paste(&mut self, keys: Keys) -> Result<(), String> {
            let shift = keys == Keys::CtrlShiftV;
            self.emit(Key::KEY_LEFTCTRL, true)?;
            if shift {
                self.emit(Key::KEY_LEFTSHIFT, true)?;
            }
            self.emit(Key::KEY_V, true)?;
            self.emit(Key::KEY_V, false)?;
            if shift {
                self.emit(Key::KEY_LEFTSHIFT, false)?;
            }
            self.emit(Key::KEY_LEFTCTRL, false)
        }

        fn name(&self) -> &'static str {
            "uinput"
        }
    }

    /// `wtype` works on wlroots compositors (Sway, Hyprland) without any setup
    pub struct WtypePaster;
    impl WtypePaster {
        pub fn available() -> bool {
            std::process::Command::new("wtype").arg("-h").output().is_ok()
        }
    }
    impl Paster for WtypePaster {
        fn paste(&mut self, keys: Keys) -> Result<(), String> {
            let mut cmd = std::process::Command::new("wtype");
            cmd.args(["-M", "ctrl"]);
            if keys == Keys::CtrlShiftV {
                cmd.args(["-M", "shift"]);
            }
            cmd.args(["-k", "v", "-m", "ctrl"]);
            if keys == Keys::CtrlShiftV {
                cmd.args(["-m", "shift"]);
            }
            let status = cmd.status().map_err(|e| e.to_string())?;
            status.success().then_some(()).ok_or_else(|| format!("wtype failed: {status}"))
        }
        fn name(&self) -> &'static str {
            "wtype"
        }
    }
}

#[cfg(target_os = "macos")]
pub mod macos {
    use super::{Keys, Paster};
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    const V: u16 = 9; // kVK_ANSI_V

    pub struct MacPaster;
    impl Paster for MacPaster {
        fn paste(&mut self, _keys: Keys) -> Result<(), String> {
            // Terminals on macOS also paste with Cmd+V
            let src = CGEventSource::new(CGEventSourceStateID::HIDSystemState).map_err(|_| "event source")?;
            for down in [true, false] {
                let ev = CGEvent::new_keyboard_event(src.clone(), V, down).map_err(|_| "keyboard event")?;
                ev.set_flags(CGEventFlags::CGEventFlagCommand);
                ev.post(CGEventTapLocation::HID);
            }
            Ok(())
        }
        fn name(&self) -> &'static str {
            "Quartz"
        }
    }
}
