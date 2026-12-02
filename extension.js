// Clipboard Cycler — Alt+Tab-style clipboard history for GNOME Shell.
// SPDX-License-Identifier: MIT

import GObject from 'gi://GObject';
import St from 'gi://St';
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

const HISTORY_FILE = GLib.build_filenamev([
    GLib.get_user_data_dir(), 'clipboard-cycler', 'history.json',
]);

// Mime types password managers set on secrets (KeePassXC, KDE, …)
const SECRET_MIME_TYPES = ['x-kde-passwordManagerHint'];

const HELD_MODIFIERS =
    Clutter.ModifierType.CONTROL_MASK |
    Clutter.ModifierType.SHIFT_MASK |
    Clutter.ModifierType.MOD1_MASK |
    Clutter.ModifierType.MOD4_MASK |
    Clutter.ModifierType.SUPER_MASK;

// ClutterVirtualInputDevice.notify_key() takes *evdev keycodes*
// (linux/input-event-codes.h), not keysyms. Passing Clutter.KEY_v (118) is
// evdev KEY_KPPLUSMINUS, which typed '±'. Physical keycodes are also
// independent of the active keyboard layout.
const EVDEV_LEFTCTRL = 29;
const EVDEV_LEFTSHIFT = 42;
const EVDEV_V = 47;
const X11_KEYCODE_OFFSET = 8;

const PREVIEW_COLUMNS = 64;

// ── Text helpers ──────────────────────────────────────────────────────────────

function truncate(line, max) {
    return line.length > max ? `${line.slice(0, max - 1)}…` : line;
}

function oneLine(text, max) {
    return truncate(text.replace(/\s+/g, ' ').trim(), max);
}

function preview(text, maxLines) {
    const lines = text.replace(/\t/g, '    ').replace(/\s+$/, '').split('\n');
    const shown = lines.slice(0, maxLines).map(l => truncate(l, PREVIEW_COLUMNS));
    if (lines.length > maxLines)
        shown.push(`⋯ ${lines.length - maxLines} more line${lines.length - maxLines === 1 ? '' : 's'}`);
    return shown.join('\n');
}

function describe(text) {
    const lines = text.split('\n').length;
    const chars = [...text].length;
    return `${chars} char${chars === 1 ? '' : 's'}` +
        (lines > 1 ? ` · ${lines} lines` : '');
}

// ── Popup ─────────────────────────────────────────────────────────────────────

class CyclerPopup {
    constructor(settings) {
        this._settings = settings;

        this.actor = new St.BoxLayout({
            style_class: 'cc-popup',
            vertical: true,
            reactive: true,
            can_focus: true,
            opacity: 0,
        });

        const header = new St.BoxLayout({style_class: 'cc-header'});
        this._counter = new St.Label({
            style_class: 'cc-counter',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._meta = new St.Label({
            style_class: 'cc-meta',
            x_expand: true,
            x_align: Clutter.ActorAlign.END,
            y_align: Clutter.ActorAlign.CENTER,
        });
        header.add_child(this._counter);
        header.add_child(this._meta);

        this._prev = new St.Label({style_class: 'cc-neighbor'});
        this._item = new St.Label({style_class: 'cc-item'});
        this._next = new St.Label({style_class: 'cc-neighbor'});
        this._hint = new St.Label({
            style_class: 'cc-hint',
            text: '←  →  browse      release  paste      esc  cancel',
        });

        this.actor.add_child(header);
        this.actor.add_child(this._prev);
        this.actor.add_child(this._item);
        this.actor.add_child(this._next);
        this.actor.add_child(this._hint);

        Main.layoutManager.uiGroup.add_child(this.actor);
    }

    update(history, index, wrap) {
        const n = history.length;
        const text = history[index] ?? '';
        const lines = this._settings.get_int('preview-lines');

        this._counter.text = `${index + 1} / ${n}`;
        this._meta.text = describe(text);
        this._item.text = preview(text, lines) || ' ';

        const neighbors = this._settings.get_boolean('show-neighbors') && n > 1;
        const at = i => (wrap ? history[(i + n) % n] : history[i]);
        const prev = neighbors && (index > 0 || (wrap && n > 2)) ? at(index - 1) : null;
        const next = neighbors && (index < n - 1 || (wrap && n > 2)) ? at(index + 1) : null;
        this._setNeighbor(this._prev, prev, neighbors);
        this._setNeighbor(this._next, next, neighbors);

        this._hint.visible = this._settings.get_boolean('show-hints');
        this._place();
    }

    _setNeighbor(label, text, enabled) {
        label.visible = enabled;
        // Keep an empty line so the selected item does not jump around
        label.text = text !== null ? oneLine(text, PREVIEW_COLUMNS + 8) : ' ';
    }

    _place() {
        const monitor = Main.layoutManager.currentMonitor ?? Main.layoutManager.primaryMonitor;
        const [, natW] = this.actor.get_preferred_width(-1);
        const [, natH] = this.actor.get_preferred_height(natW);
        const x = monitor.x + Math.floor((monitor.width - natW) / 2);
        const y = this._settings.get_string('popup-position') === 'center'
            ? monitor.y + Math.floor((monitor.height - natH) / 2)
            : monitor.y + Math.floor(monitor.height * 0.12);
        this.actor.set_position(x, y);
    }

    show() {
        this.actor.ease({
            opacity: 255,
            duration: 90,
            mode: Clutter.AnimationMode.EASE_OUT_QUAD,
        });
    }

    destroy() {
        this.actor.destroy();
    }
}

// ── Top bar indicator ─────────────────────────────────────────────────────────

const Indicator = GObject.registerClass(
class ClipboardCyclerIndicator extends PanelMenu.Button {
    _init(ext) {
        super._init(0.0, 'Clipboard Cycler');
        this._ext = ext;

        this.add_child(new St.Icon({
            icon_name: 'edit-paste-symbolic',
            style_class: 'system-status-icon',
        }));

        this.menu.connect('open-state-changed', (_menu, open) => {
            if (open)
                this._rebuild();
        });
        this._rebuild();
    }

    _rebuild() {
        this.menu.removeAll();
        const count = this._ext.settings.get_int('indicator-items');
        const items = this._ext.history.slice(0, count);

        if (items.length === 0) {
            this.menu.addMenuItem(new PopupMenu.PopupMenuItem('History is empty', {reactive: false}));
        } else {
            for (const text of items) {
                const item = new PopupMenu.PopupMenuItem(oneLine(text, 48));
                item.connect('activate', () => this._ext.copyItem(text));
                this.menu.addMenuItem(item);
            }
        }

        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this.menu.addAction('Clear history', () => this._ext.clearHistory());
        this.menu.addAction('Settings', () => this._ext.openPreferences());
    }
});

// ── Extension ─────────────────────────────────────────────────────────────────

export default class ClipboardCycler extends Extension {
    enable() {
        this.settings = this.getSettings();
        this.history = [];

        this._lastText = null;           // last text seen on / put on the clipboard
        this._lastSelectedText = null;   // remembered position for the next open
        this._index = 0;
        this._cycling = false;
        this._popup = null;
        this._grab = null;
        this._modPollId = 0;
        this._pasteTimeoutId = 0;
        this._lastStepTime = -1;
        this._indicator = null;

        this._vkb = Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);

        if (this.settings.get_boolean('save-history'))
            this._loadHistory();

        // React to clipboard changes instead of polling
        this._selection = global.display.get_selection();
        this._ownerChangedId = this._selection.connect('owner-changed', (_sel, type) => {
            if (type === Meta.SelectionType.SELECTION_CLIPBOARD)
                this._readClipboard();
        });

        this._settingsIds = [
            this.settings.connect('changed::show-indicator', () => this._syncIndicator()),
            this.settings.connect('changed::history-size', () => {
                this._trim();
                this._saveHistory();
            }),
            this.settings.connect('changed::save-history', () => {
                if (this.settings.get_boolean('save-history'))
                    this._saveHistory();
                else
                    this._deleteHistoryFile();
            }),
            this.settings.connect('changed::clear-history-request', () => this.clearHistory()),
        ];

        this._syncIndicator();

        this._action = Main.wm.addKeybinding(
            'clipboard-cycle',
            this.settings,
            Meta.KeyBindingFlags.NONE,
            Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW,
            (_display, _window, event) => this._onShortcut(event)
        );
    }

    disable() {
        Main.wm.removeKeybinding('clipboard-cycle');
        this._cancel();

        if (this._pasteTimeoutId) {
            GLib.source_remove(this._pasteTimeoutId);
            this._pasteTimeoutId = 0;
        }
        if (this._ownerChangedId) {
            this._selection.disconnect(this._ownerChangedId);
            this._ownerChangedId = 0;
        }
        this._settingsIds.forEach(id => this.settings.disconnect(id));
        this._settingsIds = [];

        this._indicator?.destroy();
        this._indicator = null;

        this._selection = null;
        this._vkb = null;
        this.history = null;
        this.settings = null;
    }

    // ── Public (used by the indicator) ────────────────────────────────────────

    copyItem(text) {
        this._lastSelectedText = text;
        this._setClipboard(text);
        if (this.settings.get_boolean('move-to-top'))
            this._moveToTop(text);
    }

    clearHistory() {
        this._cancel();
        this.history = [];
        this._lastSelectedText = null;
        this._deleteHistoryFile();
    }

    // ── Clipboard monitoring ──────────────────────────────────────────────────

    _readClipboard() {
        const clipboard = St.Clipboard.get_default();

        if (this.settings.get_boolean('ignore-secrets')) {
            const mimes = clipboard.get_mimetypes(St.ClipboardType.CLIPBOARD) ?? [];
            if (mimes.some(m => SECRET_MIME_TYPES.includes(m)))
                return;
        }

        const wmClass = global.display.focus_window?.get_wm_class()?.toLowerCase() ?? '';
        const ignored = this.settings.get_strv('ignored-apps')
            .some(a => a && wmClass.includes(a.toLowerCase()));
        if (ignored)
            return;

        clipboard.get_text(St.ClipboardType.CLIPBOARD, (_cb, text) => {
            if (!this.history || !text || text === this._lastText)
                return;
            if (this.settings.get_boolean('skip-whitespace') && !text.trim())
                return;
            this._lastText = text;
            this._add(text);
        });
    }

    _add(text) {
        if (this.settings.get_boolean('remove-duplicates'))
            this.history = this.history.filter(h => h !== text);
        this.history.unshift(text);
        this._trim();
        this._saveHistory();
    }

    _moveToTop(text) {
        this.history = [text, ...this.history.filter(h => h !== text)];
        this._saveHistory();
    }

    _trim() {
        const max = this.settings.get_int('history-size');
        if (this.history.length > max)
            this.history.length = max;
    }

    _setClipboard(text) {
        this._lastText = text;
        St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);
    }

    // ── Persistence ───────────────────────────────────────────────────────────

    _loadHistory() {
        try {
            const [ok, contents] = GLib.file_get_contents(HISTORY_FILE);
            if (ok) {
                const parsed = JSON.parse(new TextDecoder().decode(contents));
                if (Array.isArray(parsed))
                    this.history = parsed.filter(t => typeof t === 'string');
                this._trim();
            }
        } catch (_e) {
            this.history = [];
        }
    }

    _saveHistory() {
        if (!this.settings.get_boolean('save-history'))
            return;
        try {
            GLib.mkdir_with_parents(GLib.path_get_dirname(HISTORY_FILE), 0o700);
            GLib.file_set_contents(HISTORY_FILE, JSON.stringify(this.history));
        } catch (e) {
            logError(e, 'ClipboardCycler: could not save history');
        }
    }

    _deleteHistoryFile() {
        GLib.unlink(HISTORY_FILE);
    }

    // ── Cycling ───────────────────────────────────────────────────────────────

    _onShortcut(event) {
        if (this.history.length === 0) {
            Main.notify('Clipboard Cycler', 'Clipboard history is empty — copy something first');
            return;
        }

        if (this._cycling) {
            this._step(1, event?.get_time?.());
            return;
        }

        this._focusedWmClass = global.display.focus_window?.get_wm_class()?.toLowerCase() ?? '';

        const last = this.settings.get_boolean('remember-position') && this._lastSelectedText !== null
            ? this.history.indexOf(this._lastSelectedText) : -1;
        this._index = Math.max(last, 0);
        this._lastStepTime = event?.get_time?.() ?? -1;
        this._cycling = true;
        this._open();
    }

    // `time` dedupes one key press arriving through both the keybinding and the modal handler
    _step(delta, time) {
        if (!this._cycling)
            return;
        if (time !== undefined && time !== -1) {
            if (time === this._lastStepTime)
                return;
            this._lastStepTime = time;
        }

        const n = this.history.length;
        if (this.settings.get_boolean('wrap-around'))
            this._index = ((this._index + delta) % n + n) % n;
        else
            this._index = Math.min(Math.max(this._index + delta, 0), n - 1);
        this._render();
    }

    _render() {
        this._popup?.update(this.history, this._index, this.settings.get_boolean('wrap-around'));
    }

    _open() {
        this._close();
        this._popup = new CyclerPopup(this.settings);
        this._popup.actor.connect('key-press-event', this._onKeyPress.bind(this));

        // Grab the keyboard so arrows/Esc/V reach us instead of the focused app
        try {
            this._grab = Main.pushModal(this._popup.actor, {actionMode: Shell.ActionMode.POPUP});
            this._popup.actor.grab_key_focus();
        } catch (e) {
            this._grab = null;
            logError(e, 'ClipboardCycler: pushModal failed');
        }

        this._render();
        this._popup.show();

        // Paste once every modifier is released. Key-release events are not
        // reliable here on Wayland, so poll the modifier state.
        this._modPollId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 30, () => {
            if (!this._cycling) {
                this._modPollId = 0;
                return GLib.SOURCE_REMOVE;
            }
            const [,, mods] = global.get_pointer();
            if ((mods & HELD_MODIFIERS) === 0) {
                this._modPollId = 0;
                this._commit();
                return GLib.SOURCE_REMOVE;
            }
            return GLib.SOURCE_CONTINUE;
        });
    }

    _onKeyPress(_actor, event) {
        const time = event.get_time();
        const shift = (event.get_state() & Clutter.ModifierType.SHIFT_MASK) !== 0;

        switch (event.get_key_symbol()) {
        case Clutter.KEY_Right:
        case Clutter.KEY_Down:
            this._step(1, time);
            return Clutter.EVENT_STOP;
        case Clutter.KEY_Left:
        case Clutter.KEY_Up:
            this._step(-1, time);
            return Clutter.EVENT_STOP;
        case Clutter.KEY_Home:
            this._index = 0;
            this._render();
            return Clutter.EVENT_STOP;
        case Clutter.KEY_End:
            this._index = this.history.length - 1;
            this._render();
            return Clutter.EVENT_STOP;
        case Clutter.KEY_Escape:
            this._cancel();
            return Clutter.EVENT_STOP;
        }

        // The shortcut key itself (Shift reverses, like Alt+Shift+Tab)
        const action = global.display.get_keybinding_action(event.get_key_code(), event.get_state());
        const isShortcut = this._action
            ? action === this._action
            : event.get_key_code() === EVDEV_V + X11_KEYCODE_OFFSET;
        if (isShortcut)
            this._step(shift ? -1 : 1, time);

        // Swallow everything else so stray keys never reach the app
        return Clutter.EVENT_STOP;
    }

    _close() {
        if (this._modPollId) {
            GLib.source_remove(this._modPollId);
            this._modPollId = 0;
        }
        if (this._grab) {
            Main.popModal(this._grab);
            this._grab = null;
        }
        this._popup?.destroy();
        this._popup = null;
    }

    _cancel() {
        this._cycling = false;
        this._close();
    }

    // ── Paste ─────────────────────────────────────────────────────────────────

    _commit() {
        if (!this._cycling)
            return;
        const text = this.history[this._index];
        const wmClass = this._focusedWmClass;
        this._cancel();
        if (!text)
            return;

        this.copyItem(text);

        if (!this.settings.get_boolean('paste-on-release'))
            return;

        const isTerminal = this.settings.get_strv('terminal-apps')
            .some(t => t && wmClass.includes(t.toLowerCase()));

        // Give focus time to return to the app and the real modifiers time to clear
        if (this._pasteTimeoutId)
            GLib.source_remove(this._pasteTimeoutId);
        this._pasteTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT,
            Math.max(this.settings.get_int('paste-delay'), 1), () => {
                this._pasteTimeoutId = 0;
                this._sendPaste(isTerminal);
                return GLib.SOURCE_REMOVE;
            });
    }

    // Works for native Wayland and XWayland windows alike
    _sendPaste(isTerminal) {
        if (!this._vkb)
            return;
        let t = GLib.get_monotonic_time();  // microseconds
        const press = code => this._vkb.notify_key(t++, code, Clutter.KeyState.PRESSED);
        const release = code => this._vkb.notify_key(t++, code, Clutter.KeyState.RELEASED);

        press(EVDEV_LEFTCTRL);
        if (isTerminal)
            press(EVDEV_LEFTSHIFT);
        press(EVDEV_V);
        release(EVDEV_V);
        if (isTerminal)
            release(EVDEV_LEFTSHIFT);
        release(EVDEV_LEFTCTRL);
    }

    _syncIndicator() {
        const want = this.settings.get_boolean('show-indicator');
        if (want && !this._indicator) {
            this._indicator = new Indicator(this);
            Main.panel.addToStatusArea(this.uuid, this._indicator);
        } else if (!want && this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }
    }
}
