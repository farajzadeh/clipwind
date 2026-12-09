//! Tray icon with recent items and the app's commands

use crate::{Platform, Shared};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_opener::OpenerExt as _;

const TRAY_ID: &str = "clipwind";
const RECENT: usize = 10;
const SETUP_URL: &str = "https://github.com/farajzadeh/clipwind/tree/main/app#wayland-hold-to-paste-setup";

struct TrayInfo {
    platform: Platform,
    input_error: Option<String>,
}

pub fn create(app: &AppHandle, platform: Platform, input_error: Option<String>) -> tauri::Result<()> {
    app.manage(TrayInfo { platform, input_error });
    let menu = build(app, &[])?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("Clipwind")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| handle(app, event.id().as_ref()))
        .build(app)?;
    Ok(())
}

fn label(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 48 {
        format!("{}…", flat.chars().take(47).collect::<String>())
    } else {
        flat
    }
}

fn build(app: &AppHandle, items: &[String]) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    let info = app.state::<TrayInfo>();
    if let Some(err) = &info.input_error {
        menu.append(&MenuItem::with_id(app, "noop", format!("⚠ {}", label(err)), false, None::<&str>)?)?;
        if info.platform == Platform::WaylandBasic {
            menu.append(&MenuItem::with_id(app, "setup", "Set up hold-to-paste…", true, None::<&str>)?)?;
        }
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    if items.is_empty() {
        menu.append(&MenuItem::with_id(app, "noop", "History is empty", false, None::<&str>)?)?;
    }
    for (i, text) in items.iter().take(RECENT).enumerate() {
        menu.append(&MenuItem::with_id(app, format!("item:{i}"), label(text), true, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "search", "Search history…", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "clear", "Clear history", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "settings", "Edit settings…", true, None::<&str>)?)?;
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    menu.append(&CheckMenuItem::with_id(app, "autostart", "Start at login", true, autostart, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quit Clipwind", true, None::<&str>)?)?;
    Ok(menu)
}

/// Rebuild the menu with the newest items (safe to call from any thread)
pub fn refresh(app: &AppHandle, items: &[String]) {
    let items: Vec<String> = items.iter().take(RECENT).cloned().collect();
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let (Some(tray), Ok(menu)) = (app2.tray_by_id(TRAY_ID), build(&app2, &items)) {
            let _ = tray.set_menu(Some(menu));
        }
    });
}

fn handle(app: &AppHandle, id: &str) {
    let shared = app.state::<Shared>();
    match id {
        "search" => {
            // Let the menu close and release its grab first
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(200));
                app.state::<Shared>().lock().unwrap().open_search();
            });
        }
        "clear" => shared.lock().unwrap().clear_history(),
        "settings" => {
            let path = crate::config::Config::path();
            if let Err(e) = app.opener().open_path(path.to_string_lossy(), None::<&str>) {
                log::warn!("could not open {}: {e}", path.display());
            }
        }
        "setup" => {
            let _ = app.opener().open_url(SETUP_URL, None::<&str>);
        }
        "autostart" => {
            let auto = app.autolaunch();
            let r = if auto.is_enabled().unwrap_or(false) { auto.disable() } else { auto.enable() };
            if let Err(e) = r {
                log::warn!("start at login: {e}");
            }
            let items = shared.lock().unwrap().history.items.clone();
            refresh(app, &items);
        }
        "quit" => app.exit(0),
        _ => {
            if let Some(i) = id.strip_prefix("item:").and_then(|i| i.parse().ok()) {
                shared.lock().unwrap().copy_item(i);
            }
        }
    }
}
