# Clipwind app (Linux and macOS)

The same Alt+Tab-style clipboard history as the [GNOME Shell extension](../README.md), as a standalone app for **other Linux desktops** (KDE Plasma, XFCE, Cinnamon, MATE, Sway, Hyprland, …) and **macOS**.

Hold **Ctrl + Super** (**Ctrl + Cmd** on macOS), tap **V** to step back through what you copied, and let go to paste.

> **On GNOME, use the extension.** It is built into GNOME Shell and works better there.

> **Status: preview (0.1).** The X11 version is tested end to end. Wayland outside GNOME and macOS are built by CI but haven't been tried on real machines yet. Please [open an issue](https://github.com/farajzadeh/clipwind/issues) if something doesn't work.

## What works where

| Desktop | Hold, tap, release | Keys stay out of the app underneath | Setup |
| --- | --- | --- | --- |
| **Linux, X11** (XFCE, Cinnamon, MATE, KDE on X11, …) | ✅ | ✅ | none |
| **Linux, Wayland** (KDE Plasma 6, Sway, Hyprland, …) | ✅ with [one-time setup](#wayland-hold-to-paste-setup) | ❌ see [limits](#limits) | one `sudo` command |
| **Linux, Wayland** without the setup | `clipwind --search`, then `Enter` | ✅ | bind a shortcut |
| **macOS 11+** | ✅ | ✅ | Accessibility permission |

## Install

Download from the [releases page](https://github.com/farajzadeh/clipwind/releases) (the `app-v…` releases):

- **Debian, Ubuntu, Mint:** `sudo apt install ./Clipwind_*_amd64.deb`
- **Fedora, openSUSE:** `sudo dnf install ./Clipwind-*.x86_64.rpm`
- **Any distro:** `chmod +x Clipwind_*.AppImage` and run it
- **macOS:** open the `.dmg` and drag Clipwind to Applications

Clipwind lives in the tray (menu bar on macOS). Turn on **Start at login** in its menu.

### macOS: first launch

The app isn't notarized by Apple yet, so macOS blocks it the first time:

1. Open **Applications**, right-click **Clipwind** → **Open** → **Open**.
   (If macOS says the app is "damaged", run `xattr -cr /Applications/Clipwind.app` once.)
2. Clipwind opens **System Settings → Privacy & Security → Accessibility**. Turn **Clipwind** on.
3. Quit Clipwind from the menu bar and open it again.

The Accessibility permission lets Clipwind see the shortcut, keep the arrow keys away from the app underneath, and press `Cmd+V` for you.

### Wayland: hold-to-paste setup

Wayland doesn't let apps see keys pressed in other windows, or press keys for you. Clipwind works around that by reading the keyboard directly from the Linux kernel (`/dev/input`) and pressing `Ctrl+V` through a virtual keyboard (`/dev/uinput`). That needs one-time permission:

```bash
sudo cp /usr/share/clipwind/70-clipwind.rules /etc/udev/rules.d/   # installed by the .deb/.rpm
sudo udevadm control --reload && sudo udevadm trigger
```

Then log out and back in. (AppImage users: copy [`linux/70-clipwind.rules`](linux/70-clipwind.rules) from this repository instead.)

> **Privacy:** this gives every program *you* run (not other users) the ability to read your keystrokes, the same as being in the `input` group. Clipwind only looks at the shortcut keys and never stores or sends keystrokes, but the permission itself isn't limited to Clipwind. Skip it if that isn't acceptable to you.

**Without the setup:** bind `clipwind --search` to a shortcut in your desktop's keyboard settings. It opens the popup ready to search; pick with the arrows and press `Enter`. To paste on Sway or Hyprland without the setup, install `wtype`; otherwise the item is put on the clipboard and you press `Ctrl+V` yourself.

## Usage

| Keys | What happens |
| --- | --- |
| `Ctrl` + `Super` + `V` | Open on the newest item (or the last one you pasted, if you haven't copied anything since) |
| keep holding, tap `V` again (or `→` / `↓`) | Next (older) item |
| `Shift` + `V` (or `←` / `↑`) | Previous (newer) item |
| `Home` / `End` | Newest / oldest |
| release the modifiers | Paste the selected item |
| `S` (or `/`) | Search |
| `Esc` | Close without pasting |

In search: type to filter (every word must match), `↑` / `↓` to select, `Enter` to paste, `Esc` to clear and then close.

The tray menu lists recent items (click one to copy it), plus *Search history…*, *Clear history*, *Edit settings…* and *Start at login*.

## Settings

*Edit settings…* opens `config.json`. Changes apply the next time the popup opens, except `shortcut`, which needs a restart.

| Setting | Default | |
| --- | --- | --- |
| `shortcut` | `"Ctrl+Super+V"` | Modifiers (`Ctrl`, `Super`/`Cmd`, `Alt`) plus a letter or digit. Not `Shift`: it steps backwards. |
| `history_size` | `200` | |
| `save_history` | `true` | Keep history after quitting |
| `remove_duplicates` | `true` | |
| `skip_whitespace` | `true` | Ignore copies that are only spaces |
| `paste_on_release` | `true` | `false`: releasing only copies |
| `remember_position` | `true` | |
| `wrap_around` | `true` | |
| `move_to_top` | `false` | Move the pasted item to the top |
| `paste_delay_ms` | `150` | Raise it if a slow app misses the paste |
| `terminal_apps` | common terminals | X11: these get `Ctrl+Shift+V` |
| `wayland_paste_keys` | `"Ctrl+V"` | Wayland can't tell which app is focused; set `"Ctrl+Shift+V"` if you mostly paste into terminals |
| `animation` | `true` | Rolling wheel |
| `show_hints` | `true` | |
| `popup_position` | `"top"` | or `"center"` |

Files:

| | Linux | macOS |
| --- | --- | --- |
| Settings | `~/.config/clipwind/config.json` | `~/Library/Application Support/clipwind/config.json` |
| History | `~/.local/share/clipwind-app/history.json` | `~/Library/Application Support/clipwind-app/history.json` |

## Limits

- **Wayland:** keys can't be kept from the focused app. While you hold `Ctrl+Super`, the arrow keys also reach your desktop, which may have `Ctrl+Super+Arrow` shortcuts of its own. `V` is the safe key to step with.
- **Wayland:** Clipwind can't see which app is focused, so terminals don't automatically get `Ctrl+Shift+V` (see `wayland_paste_keys`).
- **Clipboard on Wayland** needs a compositor with the data-control protocol (KDE Plasma, Sway, Hyprland, and most others).
- Copying the exact same text twice in a row counts once (the GNOME extension tells them apart; the app can't on every platform).
- No settings window yet; settings are a JSON file.

## Build from source

Needs Rust and Node.js, and on Linux:

```bash
sudo apt install build-essential libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev \
  libayatana-appindicator3-dev librsvg2-dev libgtk-layer-shell-dev libssl-dev libxdo-dev
```

```bash
cd app
npm install
npm run build          # installers end up in src-tauri/target/release/bundle/
cd src-tauri && cargo test
```

Releases are built by GitHub Actions when an `app-v*` tag is pushed.

## How it works

- **Keyboard:** on X11 a passive grab on the shortcut, then a full keyboard grab while cycling; on Wayland `/dev/input` via evdev; on macOS a Quartz event tap that drops keys while cycling. The hold/tap/release logic is a platform-free state machine (`src-tauri/src/engine.rs`) with unit tests.
- **Paste:** XTest on X11, a `/dev/uinput` virtual keyboard (or `wtype`) on Wayland, Quartz events on macOS. Keys are sent as physical key codes, so any keyboard layout works.
- **Popup:** on Wayland it's a layer-shell overlay that never takes keyboard focus while cycling, so the paste lands in your window.
