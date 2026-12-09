//! Clipwind app: clipboard history you flick through like Alt+Tab.
//!
//! Threads: input backend → `on_key` → engine → popup/clipboard/paste.
//! Rule: code that holds the `Core` lock only *dispatches* UI work
//! (`run_on_main_thread`), it never waits on the main thread, so main-thread
//! handlers (tray, commands) can always take the lock.

pub mod clipboard;
pub mod config;
pub mod engine;
pub mod history;
pub mod input;
pub mod paste;
mod popup;
mod tray;

use config::Config;
use engine::{Action, Ctx, Engine, Event, Key};
use history::History;
use input::Feedback;
use paste::{Keys, Paster};
use serde::Serialize;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    X11,
    /// Wayland with /dev/input access: full hold-to-paste
    WaylandEvdev,
    /// Wayland without it: `clipwind --search` + Enter
    WaylandBasic,
    MacOs,
}

pub struct Core {
    engine: Engine,
    history: History,
    config: Config,
    /// Remembered position: the item pasted last, until something new is copied
    last_selected: Option<String>,
    clip: Sender<clipboard::Request>,
    paster: Arc<Mutex<Box<dyn Paster>>>,
    app: AppHandle,
    platform: Platform,
    /// A search was used for this pick: focus has to go back before pasting
    searched: bool,
}

pub type Shared = Arc<Mutex<Core>>;

impl Core {
    fn ctx(&self) -> Ctx {
        let start = if self.config.remember_position {
            self.last_selected
                .as_ref()
                .and_then(|t| self.history.items.iter().position(|h| h == t))
                .unwrap_or(0)
        } else {
            0
        };
        Ctx {
            len: self.history.items.len(),
            start,
            wrap: self.config.wrap_around,
            paste_on_release: self.config.paste_on_release,
        }
    }

    fn feedback(&self, consume: bool) -> Feedback {
        Feedback { consume, grab: self.engine.is_open() && !self.engine.is_searching() }
    }

    fn run(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Open { index } => {
                    self.searched = false;
                    self.paster.lock().unwrap().remember_focus();
                    popup::show(&self.app, self.render(index, 0), self.platform);
                }
                Action::Move { index, delta } => popup::render(&self.app, self.render(index, delta)),
                Action::Commit { index, paste } => self.commit(index, paste),
                Action::Cancel => popup::hide(&self.app, self.platform),
                Action::EnterSearch => {
                    self.searched = true;
                    popup::enter_search(&self.app, self.platform);
                }
            }
        }
    }

    fn render(&self, index: usize, delta: i32) -> popup::View {
        let items = &self.history.items;
        let rows = (-3i32..=3)
            .map(|offset| {
                let i = index as i64 + offset as i64;
                let text = if self.config.wrap_around && !items.is_empty() {
                    let i = i.rem_euclid(items.len() as i64) as usize;
                    // Don't show the same item twice in a short history
                    if (offset.unsigned_abs() as usize) < items.len().div_ceil(2) || offset == 0 {
                        Some(popup::one_line(&items[i]))
                    } else {
                        None
                    }
                } else if i >= 0 && (i as usize) < items.len() {
                    Some(popup::one_line(&items[i as usize]))
                } else {
                    None
                };
                popup::Row { offset, text }
            })
            .collect();
        popup::View {
            index,
            total: items.len(),
            delta,
            rows,
            meta: items.get(index).map(|t| popup::describe(t)).unwrap_or_default(),
            animation: self.config.animation,
            show_hints: self.config.show_hints,
            release_pastes: self.config.paste_on_release
                && matches!(self.platform, Platform::X11 | Platform::WaylandEvdev | Platform::MacOs),
            platform: self.platform,
        }
    }

    fn commit(&mut self, index: usize, paste: bool) {
        let Some(text) = self.history.items.get(index).cloned() else {
            popup::hide(&self.app, self.platform);
            return;
        };
        self.last_selected = Some(text.clone());
        let _ = self.clip.send(clipboard::Request::Set(text));
        if self.config.move_to_top && index != 0 {
            self.history.move_to_top(index);
            self.history.persist(self.config.save_history);
            tray::refresh(&self.app, &self.history.items);
        }
        popup::hide(&self.app, self.platform);
        if !paste {
            return;
        }

        // Paste once the clipboard is set and focus is back on the app
        let mut delay = self.config.paste_delay_ms;
        if self.searched {
            delay = delay.max(300);
        }
        let paster = self.paster.clone();
        let terminals = self.config.terminal_apps.clone();
        let wayland_keys = self.config.wayland_paste_keys.to_lowercase().replace(' ', "");
        let platform = self.platform;
        let searched = self.searched;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(delay));
            let mut p = paster.lock().unwrap();
            if searched {
                p.restore_focus();
                drop(p);
                std::thread::sleep(Duration::from_millis(80));
                p = paster.lock().unwrap();
            }
            let keys = match platform {
                Platform::X11 => {
                    let class = p.focused_class().unwrap_or_default();
                    if terminals.iter().any(|t| !t.is_empty() && class.contains(&t.to_lowercase())) {
                        Keys::CtrlShiftV
                    } else {
                        Keys::CtrlV
                    }
                }
                Platform::WaylandEvdev | Platform::WaylandBasic if wayland_keys == "ctrl+shift+v" => Keys::CtrlShiftV,
                _ => Keys::CtrlV,
            };
            if let Err(e) = p.paste(keys) {
                log::warn!("paste ({}): {e}", p.name());
            }
        });
    }

    fn on_copy(&mut self, text: String) {
        if self.config.skip_whitespace && text.trim().is_empty() {
            return;
        }
        self.history.add(text, self.config.remove_duplicates, self.config.history_size.max(1));
        self.history.persist(self.config.save_history);
        // A fresh copy is what you most likely want next: start from the top
        self.last_selected = None;
        tray::refresh(&self.app, &self.history.items);
    }

    pub fn open_search(&mut self) {
        self.config = Config::load();
        let ctx = self.ctx();
        let actions = self.engine.open_detached(&ctx, true);
        self.run(actions);
    }

    pub fn clear_history(&mut self) {
        self.engine.close();
        popup::hide(&self.app, self.platform);
        self.history.clear();
        self.last_selected = None;
        self.history.persist(false);
        tray::refresh(&self.app, &self.history.items);
    }

    pub fn copy_item(&mut self, index: usize) {
        if let Some(text) = self.history.items.get(index).cloned() {
            self.last_selected = Some(text.clone());
            let _ = self.clip.send(clipboard::Request::Set(text));
        }
    }
}

fn on_key(shared: &Shared, ev: Event) -> Feedback {
    let mut core = shared.lock().unwrap();
    // Pick up edits to config.json each time the popup opens
    if ev.down && ev.key == Key::Trigger && !core.engine.is_open() {
        core.config = Config::load();
    }
    let ctx = core.ctx();
    let out = core.engine.handle(ev, &ctx);
    core.run(out.actions);
    core.feedback(out.consume)
}

// ── Commands called by the popup ──────────────────────────────────────────────

#[derive(Serialize)]
struct Hit {
    index: usize,
    text: String,
}

#[tauri::command]
fn search(state: tauri::State<Shared>, query: String) -> Vec<Hit> {
    let core = state.lock().unwrap();
    core.history
        .search(&query)
        .into_iter()
        .take(50)
        .map(|index| Hit { index, text: popup::snippet(&core.history.items[index], &query) })
        .collect()
}

#[tauri::command]
fn pick(state: tauri::State<Shared>, index: usize) {
    let mut core = state.lock().unwrap();
    core.engine.close();
    core.commit(index, true);
}

#[tauri::command]
fn cancel(state: tauri::State<Shared>) {
    let mut core = state.lock().unwrap();
    core.engine.close();
    popup::hide(&core.app, core.platform);
}

#[tauri::command]
fn resize(app: AppHandle, height: f64) {
    popup::resize(&app, height);
}

// ── Startup ───────────────────────────────────────────────────────────────────

fn detect_platform() -> Platform {
    if cfg!(target_os = "macos") {
        return Platform::MacOs;
    }
    // Override for testing and troubleshooting: x11, evdev or basic
    match std::env::var("CLIPWIND_BACKEND").as_deref() {
        Ok("x11") => return Platform::X11,
        Ok("evdev") => return Platform::WaylandEvdev,
        Ok("basic") => return Platform::WaylandBasic,
        _ => {}
    }
    let wayland = std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
        || (std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var_os("DISPLAY").is_none());
    if !wayland {
        return Platform::X11;
    }
    #[cfg(target_os = "linux")]
    if input::evdev_input::available() {
        return Platform::WaylandEvdev;
    }
    Platform::WaylandBasic
}

fn make_paster(platform: Platform) -> Box<dyn Paster> {
    #[cfg(target_os = "linux")]
    {
        use paste::uinput::{UinputPaster, WtypePaster};
        // Override for testing and troubleshooting: x11, uinput, wtype or copy
        match std::env::var("CLIPWIND_PASTE").as_deref() {
            Ok("copy") => return Box::new(paste::CopyOnly),
            Ok("wtype") => return Box::new(WtypePaster),
            Ok("x11") => {
                if let Ok(p) = paste::x11::X11Paster::new() {
                    return Box::new(p);
                }
            }
            Ok("uinput") => {
                if let Ok(p) = UinputPaster::new() {
                    return Box::new(p);
                }
            }
            _ => {}
        }
        match platform {
            Platform::X11 => match paste::x11::X11Paster::new() {
                Ok(p) => return Box::new(p),
                Err(e) => log::warn!("XTest unavailable: {e}"),
            },
            _ => {
                match UinputPaster::new() {
                    Ok(p) => return Box::new(p),
                    Err(e) => log::info!("uinput unavailable: {e}"),
                }
                if WtypePaster::available() {
                    return Box::new(WtypePaster);
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = platform;
        return Box::new(paste::macos::MacPaster);
    }
    #[allow(unreachable_code)]
    Box::new(paste::CopyOnly)
}

fn start_input(shared: &Shared, platform: Platform, config: &Config) -> Result<(), String> {
    let s = shared.clone();
    let sink: input::Sink = Arc::new(move |ev| on_key(&s, ev));
    let shortcut = config.shortcut();
    match platform {
        #[cfg(target_os = "linux")]
        Platform::X11 => input::x11::start(&shortcut, sink),
        #[cfg(target_os = "linux")]
        Platform::WaylandEvdev => input::evdev_input::start(shortcut.evdev, sink),
        #[cfg(target_os = "macos")]
        Platform::MacOs => input::macos::start(shortcut.key, sink),
        _ => {
            let _ = (sink, shortcut);
            Err("no global keyboard access: bind `clipwind --search` to a shortcut in your desktop settings".into())
        }
    }
}

pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut builder = tauri::Builder::default();
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            // `clipwind --search` while it's running opens the search popup
            if argv.iter().any(|a| a == "--search" || a == "--show") {
                if let Some(state) = app.try_state::<Shared>() {
                    state.lock().unwrap().open_search();
                }
            }
        }));
    }
    builder
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![search, pick, cancel, resize])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let platform = detect_platform();
            log::info!("platform: {platform:?}");
            if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("GNOME")) {
                log::warn!("on GNOME, the Clipwind GNOME Shell extension works better than this app");
            }

            let config = Config::load();
            let history = History::load(config.save_history);
            let paster = make_paster(platform);
            log::info!("paste: {}", paster.name());

            popup::create(app.handle(), platform)?;

            let handle = app.handle().clone();
            let shared: Shared = Arc::new_cyclic(|weak: &std::sync::Weak<Mutex<Core>>| {
                let weak = weak.clone();
                let clip = clipboard::spawn(move |text| {
                    if let Some(s) = weak.upgrade() {
                        s.lock().unwrap().on_copy(text);
                    }
                });
                Mutex::new(Core {
                    engine: Engine::new(config.shortcut().mods),
                    history,
                    config: config.clone(),
                    last_selected: None,
                    clip,
                    paster: Arc::new(Mutex::new(paster)),
                    app: handle,
                    platform,
                    searched: false,
                })
            });
            app.manage(shared.clone());

            let input_error = start_input(&shared, platform, &config).err();
            if let Some(e) = &input_error {
                log::warn!("{e}");
                // Take the user straight to the switch they need to turn on
                #[cfg(target_os = "macos")]
                {
                    use tauri_plugin_opener::OpenerExt;
                    let _ = app.opener().open_url(
                        "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
                        None::<&str>,
                    );
                }
            }
            tray::create(app.handle(), platform, input_error)?;
            tray::refresh(app.handle(), &shared.lock().unwrap().history.items);

            if std::env::args().any(|a| a == "--search") {
                shared.lock().unwrap().open_search();
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Clipwind")
        .run(|_app, event| {
            // Keep running in the tray when the popup closes
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
