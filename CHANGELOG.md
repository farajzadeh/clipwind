# Changelog

## Unreleased

- **Images:** screenshots and copied pictures join the history and are previewed in the popup, then pasted back in their original format. They are saved under their content hash in `~/.local/share/clipwind/images`, readable only by you, and deleted once they leave the history. *History → Keep images* turns this off.
- History is loaded and saved in the background, so GNOME Shell never waits on the disk. Saves are batched and written one at a time.
- The popup releases all of its references when it closes, and the extension does the same when it is turned off.

## 1.2

- Copying something new resets the position: the next Ctrl+Super+V starts at the top, on your new copy. Pasting from Clipwind still remembers where you were.
- Copying text that is already in the history (even the item you just pasted) now counts as a new copy and moves it to the top.

## 1.1.1

- Fix: holding the shortcut (key repeat) made the rolling wheel fall behind until the popup looked empty. The wheel now stays at most one row behind and speeds up to match key repeat.

## 1.1

- **Rolling wheel:** items roll past like a turning wheel as you step through them (Appearance → Rolling animation, on by default). It shows one line per item; turn it off for the multi-line preview.
- **Type to search:** an option that keeps the popup open after you release the keys. Typing searches straight away and `Enter` pastes. *Paste on release* is off while this is on.
- `Enter` pastes the selected item once the shortcut keys are released, in every mode.

## 1.0 — first release

Alt+Tab for your clipboard on GNOME Shell 46.

- Hold **Ctrl+Super**, tap **V** to step back through your clipboard history, release to paste
- **← / →** (and ↑ / ↓) to move both ways, **Shift+V** goes back, **Home / End** jump, **Esc** cancels
- **Search:** press **S** in the popup (or use *Search history…* in the top bar menu), type to filter, **Enter** to paste
- Remembers the last pasted position
- Pastes with Ctrl+Shift+V in terminals, works with any keyboard layout
- Skips passwords marked by password managers, and can ignore chosen apps
- History saved across logins (optional), duplicates merged, empty copies skipped
- Optional top bar menu with recent items
- Settings window for the shortcut, behaviour, history, privacy and appearance
