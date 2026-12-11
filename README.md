# Clipwind

Alt+Tab-style clipboard history for GNOME Shell.

Hold **Ctrl + Super**, tap **V** to step back through what you copied, and let go to paste. No window to click through: it works like Alt+Tab. Press `S` to search your whole history.

<p align="center">
  <img src="docs/cycle.gif" alt="Holding Ctrl+Super and tapping V steps through clipboard history; releasing pastes the selected item" width="880">
</p>

Inspired by [Flycut](https://github.com/TermiT/Flycut) on macOS.

> **Not on GNOME?** The [Clipwind app](app/README.md) brings the same thing to KDE Plasma, XFCE, Cinnamon, MATE, Sway, Hyprland and macOS.

## Features

- **Hold, tap, release.** Each tap of the shortcut goes one item further back. Releasing the modifiers pastes the selected item into the focused app.
- **Rolling wheel.** Items roll past like a turning wheel as you step through them, with the selection held in the middle. You can turn it off in *Appearance* to get a multi-line preview instead.
- **Arrow keys.** While holding the modifiers, use `←` / `→` (or `↑` / `↓`) to move both ways. `Home` / `End` jump to the newest or oldest item, and `Shift` + shortcut goes backwards.
- **Search.** Press `S` while the popup is open (or pick *Search history…* in the top bar menu) and type to filter your whole history. Matches are highlighted. Several words must all match, in any order, and Persian text works too.
- **Type to search** (optional). With this on, the popup stays open after you let go: just start typing to search, and press `Enter` to paste.
- **Remembers where you were.** The next time you open it, it starts on the item you pasted last. Copy something new and it starts from the top again, on your new copy.
- **Pastes into terminals.** Terminals get `Ctrl+Shift+V` and every other app gets `Ctrl+V`. The list of terminal apps can be changed.
- **Works with any keyboard layout.** The paste is sent as the physical keys, so it works with any layout (for example `us` and `ir`).
- **Images too.** Screenshots and copied pictures (PNG, JPEG, WebP, GIF, BMP, TIFF) join the history. The selected one is previewed in the popup and pasted back in its original format. A copy that also carries text, like a spreadsheet range, is kept as text. The [Clipwind app](app/README.md) for other desktops does not keep images yet.
- **Privacy.** Skips secrets that password managers mark as such (KeePassXC and others), and never records copies made in apps you choose to ignore.
- **Saved history.** History is kept after you log out, unless you turn that off. Duplicates are merged and empty copies are skipped.
- **Top bar menu** (optional) with recent items, *Clear history* and *Settings*.
- **Everything is configurable** in a standard GNOME settings window.

<p align="center">
  <img src="docs/images.gif" alt="Tapping V steps through history mixing text and images, each image previewed in the popup; releasing pastes the selected image into the document" width="880">
</p>

## Requirements

- **GNOME Shell 46** (Ubuntu 24.04, Fedora 40, Debian 13, …)
- Works on Wayland and X11, with both native Wayland and XWayland apps

## Install

### Option 1: GNOME Extensions website

*Coming soon: Clipwind has been submitted to [extensions.gnome.org](https://extensions.gnome.org) and is waiting for review.*

Once it's approved, you can install it with one click from the website, or from the **Extension Manager** app (`sudo apt install gnome-shell-extension-manager`): search for **Clipwind**, then click **Install**.

### Option 2: Release zip

1. Download `clipwind@farajzadeh.shell-extension.zip` from the [latest release](https://github.com/farajzadeh/clipwind/releases/latest).
2. Install it:
   ```bash
   gnome-extensions install --force clipwind@farajzadeh.shell-extension.zip
   ```
3. **Log out and back in.** On Wayland, GNOME Shell only picks up new extensions when it starts.
4. Enable it:
   ```bash
   gnome-extensions enable clipwind@farajzadeh
   ```

### Option 3: From source

```bash
git clone https://github.com/farajzadeh/clipwind.git
cd clipwind
make install        # copies the files and compiles the settings schema
# log out and back in, then:
make enable
```

`make pack` builds the zip from option 2 into `dist/`.

### Check that it is running

```bash
gnome-extensions info clipwind@farajzadeh    # State: ACTIVE
```

A paste icon appears in the top bar, and **Ctrl + Super + V** opens the popup.

### Updating

Install the new version the same way, then log out and back in.

## Usage

| Keys | What happens |
| --- | --- |
| `Ctrl` + `Super` + `V` | Open the popup on the newest item (or on the last item you pasted, if you haven't copied anything since) |
| keep holding, tap `V` again | Next (older) item |
| `→` / `↓` | Next (older) item |
| `←` / `↑` | Previous (newer) item |
| `Shift` + `V` | Previous (newer) item |
| `Home` / `End` | Newest / oldest item |
| release `Ctrl` + `Super` | Paste the selected item |
| `S` (or `/`) | Switch to search mode |
| `Enter` (after releasing the keys) | Paste the selected item |
| `Esc` | Close without pasting |

<p align="center">
  <img src="docs/search.gif" alt="Pressing S in the popup opens search; typing filters the history and Enter pastes the selected result" width="880">
</p>

**Search mode:** once in search mode, releasing the modifiers no longer pastes, so take your time.

| Keys | What happens |
| --- | --- |
| type | Filter history (every word must match, case-insensitive) |
| `↑` / `↓` (or `Tab`) | Select a result |
| `Page Up` / `Page Down` | Jump 7 results |
| `Enter` | Paste the selected result |
| `Esc` | Clear the search; press again to close |

### Type to search

Turn on **Type to search** in *Settings → General* to skip pressing `S`. The popup then stays open when you release `Ctrl` + `Super`. Start typing and it searches straight away, or press `Enter` to paste the selected item. *Paste on release* is off while this is on.

<p align="center">
  <img src="docs/type.gif" alt="With Type to search on, the popup stays open after release; typing 'kub' finds kubectl and Enter pastes it" width="880">
</p>

The selected item also replaces your clipboard, so a normal `Ctrl+V` afterwards pastes it again.

The top bar icon lists your recent items. Clicking one copies it to the clipboard. *Search history…* opens the popup straight in search mode.

## Settings

Open the settings from the top bar menu, from the **Extensions** app, or with `make prefs`.

<p align="center">
  <img src="docs/settings.png" alt="Clipwind settings window" width="520">
</p>

| Section | Setting | Default |
| --- | --- | --- |
| **General** | Shortcut | `Ctrl+Super+V` |
| | Type to search (popup stays open, typing searches, `Enter` pastes) | off |
| | Paste on release (off = only copy to clipboard; off while *Type to search* is on) | on |
| | Remember position | on |
| | Wrap around | on |
| | Move pasted item to top | off |
| | Paste delay | 150 ms |
| | Terminal apps (get `Ctrl+Shift+V`) | gnome-terminal, ptyxis, kitty, alacritty, … |
| **History** | History size | 200 |
| | Keep history after logout | on |
| | Remove duplicates | on |
| | Skip empty copies | on |
| | Ignore passwords | on |
| | Ignored apps | keepassxc, 1password, bitwarden |
| | Clear history | – |
| **Appearance** | Popup position (top / center) | top |
| | Rolling animation | on |
| | Preview lines (1 while the rolling animation is on) | 4 |
| | Show neighbours | on |
| | Show key hints | on |
| | Top bar icon | on |
| | Items in top bar menu | 10 |

All settings are also available with `gsettings`:

```bash
gsettings --schemadir ~/.local/share/gnome-shell/extensions/clipwind@farajzadeh/schemas \
  list-recursively org.gnome.shell.extensions.clipwind
```

History is stored in `~/.local/share/clipwind/history.json`.

## How it works

- Listens for clipboard owner changes from Mutter, so it doesn't poll.
- While the popup is open it grabs the keyboard, so arrow keys and `Esc` don't reach the app underneath.
- When the modifiers are released it puts the item on the clipboard and sends `Ctrl+V` through a Clutter virtual keyboard. The keys are sent as **evdev keycodes**, so the paste doesn't depend on the keyboard layout.

## Troubleshooting

**Nothing changed after updating.** Log out and back in. On Wayland, GNOME Shell only loads extension code at login.

**It typed `±` instead of pasting.** This was a bug in early versions, which passed keysyms to a function that expects evdev keycodes. Update and log in again.

**It pastes into the wrong app, or doesn't paste in a slow app.** Increase *Paste delay* in the settings.

**A terminal gets `^V` or nothing.** Add its window class to *Terminal apps*. To find the class, run this while the terminal is focused:

```bash
gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
  --method org.gnome.Shell.Eval 'global.display.focus_window.get_wm_class()'
```

(`Eval` only works with unsafe mode on. If it doesn't, use Looking Glass: `Alt+F2` → `lg`.)

**Logs:**

```bash
make log
```

## Uninstall

```bash
make uninstall
rm -rf ~/.local/share/clipwind   # saved history
```

## License

[MIT](LICENSE)
