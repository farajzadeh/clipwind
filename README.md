# Clipwind

Alt+Tab-style clipboard history for GNOME Shell.

Hold **Ctrl + Super**, tap **V** to step back through what you copied, and let go to paste. No windows to click or search boxes to type in: it works like Alt+Tab.

```
 ╭──────────────────────────────────────────────────────╮
 │  3 / 42                               118 chars      │
 │  git log --oneline -20                               │  ← previous (dimmed)
 │ ┌──────────────────────────────────────────────────┐ │
 │ │ docker compose -f docker-compose.dev.yml up -d   │ │  ← selected
 │ └──────────────────────────────────────────────────┘ │
 │  https://github.com/farajzadeh/clipwind      │  ← next (dimmed)
 │  ←  →  browse   s  search   release  paste   esc  cancel │
 ╰──────────────────────────────────────────────────────╯
```

Inspired by [Flycut](https://github.com/TermiT/Flycut) on macOS.

## Features

- **Hold, tap, release.** Each tap of the shortcut goes one item further back. Releasing the modifiers pastes the selected item into the focused app.
- **Arrow keys.** While holding the modifiers, use `←` / `→` (or `↑` / `↓`) to move both ways. `Home` / `End` jump to the newest or oldest item, and `Shift` + shortcut goes backwards.
- **Search.** Press `S` while the popup is open (or pick *Search history…* in the top bar menu) and type to filter your whole history. Matches are highlighted. Several words must all match, in any order, and Persian text works too.
- **Remembers where you were.** The next time you open it, it starts on the item you pasted last.
- **Pastes into terminals.** Terminals get `Ctrl+Shift+V` and every other app gets `Ctrl+V`. The list of terminal apps can be changed.
- **Works with any keyboard layout.** The paste is sent as the physical keys, so it works with any layout (for example `us` and `ir`).
- **Privacy.** Skips secrets that password managers mark as such (KeePassXC and others), and never records copies made in apps you choose to ignore.
- **Saved history.** History is kept after you log out, unless you turn that off. Duplicates are merged and empty copies are skipped.
- **Top bar menu** (optional) with recent items, *Clear history* and *Settings*.
- **Everything is configurable** in a standard GNOME settings window.

## Requirements

- GNOME Shell 45 – 48 (developed and tested on GNOME 46, Ubuntu 24.04, Wayland)
- Works on Wayland and X11 sessions, with both native Wayland and XWayland apps

## Install

```bash
git clone https://github.com/farajzadeh/clipwind.git
cd clipwind
make install
```

Then **log out and back in**. On Wayland, GNOME Shell only loads extension code when it starts. After logging back in, run:

```bash
make enable
```

<details>
<summary>Install without make</summary>

```bash
UUID=clipwind@farajzadeh
DIR=~/.local/share/gnome-shell/extensions/$UUID
mkdir -p $DIR/schemas
cp metadata.json extension.js prefs.js stylesheet.css $DIR/
cp schemas/*.gschema.xml $DIR/schemas/
glib-compile-schemas $DIR/schemas/
# log out / log in, then:
gnome-extensions enable $UUID
```
</details>

To build a zip you can install with `gnome-extensions install`, run `make pack`.

## Usage

| Keys | What happens |
| --- | --- |
| `Ctrl` + `Super` + `V` | Open the popup on the newest item (or on the last item you pasted) |
| keep holding, tap `V` again | Next (older) item |
| `→` / `↓` | Next (older) item |
| `←` / `↑` | Previous (newer) item |
| `Shift` + `V` | Previous (newer) item |
| `Home` / `End` | Newest / oldest item |
| release `Ctrl` + `Super` | Paste the selected item |
| `S` (or `/`) | Switch to search mode |
| `Esc` | Close without pasting |

**Search mode:** once in search mode, releasing the modifiers no longer pastes, so take your time.

| Keys | What happens |
| --- | --- |
| type | Filter history (every word must match, case-insensitive) |
| `↑` / `↓` (or `Tab`) | Select a result |
| `Page Up` / `Page Down` | Jump 7 results |
| `Enter` | Paste the selected result |
| `Esc` | Clear the search; press again to close |

The selected item also replaces your clipboard, so a normal `Ctrl+V` afterwards pastes it again.

The top bar icon lists your recent items. Clicking one copies it to the clipboard. *Search history…* opens the popup straight in search mode.

## Settings

Open the settings from the top bar menu, from the **Extensions** app, or with `make prefs`.

| Section | Setting | Default |
| --- | --- | --- |
| **General** | Shortcut | `Ctrl+Super+V` |
| | Paste on release (off = only copy to clipboard) | on |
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
| | Preview lines | 4 |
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
