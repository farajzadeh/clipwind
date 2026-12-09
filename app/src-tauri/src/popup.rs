//! The popup window. Every function here only dispatches work to the main
//! thread, so it is safe to call while holding the `Core` lock.

use crate::Platform;
use serde::Serialize;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "popup";
const WIDTH: f64 = 560.0;

#[derive(Serialize, Clone)]
pub struct Row {
    pub offset: i32,
    pub text: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub index: usize,
    pub total: usize,
    pub delta: i32,
    pub rows: Vec<Row>,
    pub meta: String,
    pub animation: bool,
    pub show_hints: bool,
    pub release_pastes: bool,
    pub platform: Platform,
}

pub fn one_line(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate(&flat, 140)
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max - 1).collect();
        t.push('…');
        t
    }
}

/// "42 chars · 3 lines"
pub fn describe(text: &str) -> String {
    let chars = text.chars().count();
    let lines = text.lines().count().max(1);
    let c = if chars == 1 { "1 char".to_string() } else { format!("{chars} chars") };
    if lines > 1 {
        format!("{c} · {lines} lines")
    } else {
        c
    }
}

/// One line of `text`, scrolled so the first match of `query` is visible
pub fn snippet(text: &str, query: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let first = query.split_whitespace().next().map(str::to_lowercase);
    let lower = flat.to_lowercase();
    let start = match first.and_then(|w| lower.find(&w)) {
        // Byte offsets of the lowercase copy may differ; count chars instead
        Some(byte) => lower[..byte].chars().count().saturating_sub(24),
        None => 0,
    };
    let tail: String = flat.chars().skip(start).collect();
    let prefix = if start > 0 { "…" } else { "" };
    format!("{prefix}{}", truncate(&tail, 100))
}

pub fn create(app: &AppHandle, platform: Platform) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Clipwind")
        .inner_size(WIDTH, 300.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(true)
        .focused(false)
        .visible(false)
        .build()?;
    let _ = platform;

    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::*;
        let gtk_window = window.gtk_window()?;
        gtk_window.set_accept_focus(false);
        gtk_window.set_focus_on_map(false);
        gtk_window.set_type_hint(gtk::gdk::WindowTypeHint::Utility);
        if matches!(platform, Platform::WaylandEvdev | Platform::WaylandBasic) && gtk_layer_shell::is_supported() {
            // An overlay that never takes focus: the app underneath keeps the
            // keyboard, so the paste lands there
            use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
            if gtk_window.is_realized() {
                gtk_window.unrealize();
            }
            gtk_window.init_layer_shell();
            gtk_window.set_namespace("clipwind");
            gtk_window.set_layer(Layer::Overlay);
            gtk_window.set_anchor(Edge::Top, true);
            gtk_window.set_layer_shell_margin(Edge::Top, 80);
            gtk_window.set_keyboard_mode(KeyboardMode::None);
            log::info!("popup: layer-shell overlay");
        }
    }
    let _ = window;
    Ok(())
}

#[cfg(target_os = "linux")]
fn uses_layer_shell(window: &tauri::WebviewWindow) -> bool {
    window.gtk_window().is_ok_and(|w| gtk_layer_shell::LayerShell::is_layer_window(&w))
}

/// Centre the popup near the top of the monitor under the mouse
fn place(app: &AppHandle, window: &tauri::WebviewWindow) {
    #[cfg(target_os = "linux")]
    if uses_layer_shell(window) {
        return; // the compositor places layer surfaces
    }
    let Ok(cursor) = app.cursor_position() else { return };
    let monitor = app
        .monitor_from_point(cursor.x, cursor.y)
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(m) = monitor else { return };
    let scale = m.scale_factor();
    let width = (WIDTH * scale) as i32;
    let x = m.position().x + (m.size().width as i32 - width) / 2;
    let top = if crate::config::Config::load().popup_position == "center" {
        m.size().height as i32 / 3
    } else {
        (80.0 * scale) as i32
    };
    let _ = window.set_position(tauri::PhysicalPosition::new(x, m.position().y + top));
}

pub fn show(app: &AppHandle, view: View, _platform: Platform) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = app2.get_webview_window(LABEL) else { return };
        let _ = window.emit("render", &view);
        if !window.is_visible().unwrap_or(false) {
            place(&app2, &window);
            let _ = window.show();
        }
    });
}

pub fn render(app: &AppHandle, view: View) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app2.get_webview_window(LABEL) {
            let _ = window.emit("render", &view);
        }
    });
}

pub fn enter_search(app: &AppHandle, _platform: Platform) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = app2.get_webview_window(LABEL) else { return };
        #[cfg(target_os = "linux")]
        if let Ok(gtk_window) = window.gtk_window() {
            use gtk::prelude::*;
            use gtk_layer_shell::LayerShell;
            if gtk_window.is_layer_window() {
                gtk_window.set_keyboard_mode(gtk_layer_shell::KeyboardMode::Exclusive);
            } else {
                gtk_window.set_accept_focus(true);
            }
        }
        if !window.is_visible().unwrap_or(false) {
            place(&app2, &window);
            let _ = window.show();
        }
        let _ = window.emit("search", ());
        let _ = window.set_focus();
    });
}

pub fn hide(app: &AppHandle, _platform: Platform) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = app2.get_webview_window(LABEL) else { return };
        let _ = window.emit("hide", ());
        let _ = window.hide();
        #[cfg(target_os = "linux")]
        if let Ok(gtk_window) = window.gtk_window() {
            use gtk::prelude::*;
            use gtk_layer_shell::LayerShell;
            if gtk_window.is_layer_window() {
                gtk_window.set_keyboard_mode(gtk_layer_shell::KeyboardMode::None);
            } else {
                gtk_window.set_accept_focus(false);
            }
        }
        // Give focus back to the app the user was in
        #[cfg(target_os = "macos")]
        let _ = app2.hide();
    });
}

pub fn resize(app: &AppHandle, height: f64) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app2.get_webview_window(LABEL) {
            let _ = window.set_size(LogicalSize::new(WIDTH, height.clamp(60.0, 640.0)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_helpers() {
        assert_eq!(one_line("  a\n\tb  c "), "a b c");
        assert_eq!(describe("x"), "1 char");
        assert_eq!(describe("ab\ncd"), "5 chars · 2 lines");
        let long = format!("{}needle and more", "x".repeat(200));
        let s = snippet(&long, "NEEDLE");
        assert!(s.starts_with('…') && s.contains("needle"));
        assert_eq!(snippet("short text", "zzz"), "short text");
        // Non-ASCII before the match must not split a character
        assert!(snippet(&format!("{}سلام دنیا", "é".repeat(80)), "دنیا").contains("دنیا"));
    }
}
