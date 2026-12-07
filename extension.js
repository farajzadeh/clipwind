// Clipwind — Alt+Tab-style clipboard history for GNOME Shell.
// SPDX-License-Identifier: MIT

import GObject from 'gi://GObject';
import St from 'gi://St';
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

const HISTORY_FILE = GLib.build_filenamev([
    GLib.get_user_data_dir(), 'clipwind', 'history.json',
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
const SEARCH_ROWS = 7;

// Rolling drum
const DRUM_ROW = 30;                  // logical px per row
const DRUM_TILT = Math.PI / 7;        // rotation between rows, gives the cylinder look
const DRUM_DURATION = 190;            // ms per step
const POPUP_CONTENT_WIDTH = 520 - 2 * 14;  // .cw-popup width minus padding
const EVDEV_S = 31;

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

const esc = s => GLib.markup_escape_text(s, -1);

// Every whitespace-separated term must appear (case-insensitive)
function searchTerms(query) {
    return query.toLowerCase().split(/\s+/).filter(Boolean);
}

function matches(text, terms) {
    const lower = text.toLowerCase();
    return terms.every(t => lower.includes(t));
}

// One-line Pango markup of `text` with the first term in bold, scrolled so the
// match is visible even when it is far into the text
function highlight(text, terms, max) {
    let line = text.replace(/\s+/g, ' ').trim();
    const term = terms[0];
    let at = term ? line.toLowerCase().indexOf(term) : -1;
    if (at > max / 2) {
        const cut = at - Math.floor(max / 4);
        line = `…${line.slice(cut)}`;
        at -= cut - 1;
    }
    line = truncate(line, max);
    if (at < 0 || at + term.length > line.length)
        return esc(line);
    return esc(line.slice(0, at)) +
        `<b>${esc(line.slice(at, at + term.length))}</b>` +
        esc(line.slice(at + term.length));
}

function describe(text) {
    const lines = text.split('\n').length;
    const chars = [...text].length;
    return `${chars} char${chars === 1 ? '' : 's'}` +
        (lines > 1 ? ` · ${lines} lines` : '');
}

// ── Popup ─────────────────────────────────────────────────────────────────────

class ClipwindPopup {
    constructor(settings) {
        this._settings = settings;

        this.actor = new St.BoxLayout({
            style_class: 'cw-popup',
            vertical: true,
            reactive: true,
            can_focus: true,
            opacity: 0,
        });

        const header = new St.BoxLayout({style_class: 'cw-header'});
        this._counter = new St.Label({
            style_class: 'cw-counter',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._meta = new St.Label({
            style_class: 'cw-meta',
            x_expand: true,
            x_align: Clutter.ActorAlign.END,
            y_align: Clutter.ActorAlign.CENTER,
        });
        header.add_child(this._counter);
        header.add_child(this._meta);

        this._prev = new St.Label({style_class: 'cw-neighbor'});
        this._item = new St.Label({style_class: 'cw-item'});
        this._next = new St.Label({style_class: 'cw-neighbor'});
        this._hint = new St.Label({style_class: 'cw-hint'});

        // Rolling drum: one-line rows on a cylinder, the selection band stays put
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        this._rowH = DRUM_ROW * scale;
        this._drumW = POPUP_CONTENT_WIDTH * scale;
        this._drum = new St.Widget({
            style_class: 'cw-drum',
            layout_manager: new Clutter.FixedLayout(),
            clip_to_allocation: true,
            x_expand: true,
            visible: false,
        });
        this._band = new St.Widget({style_class: 'cw-drum-band'});
        this._drum.add_child(this._band);
        this._rows = [];
        for (let offset = -3; offset <= 3; offset++) {
            const label = new St.Label({style_class: 'cw-drum-row'});
            label.set_pivot_point(0.5, 0.5);
            this._drum.add_child(label);
            this._rows.push({label, offset});
        }

        // Search mode
        this.entry = new St.Entry({
            style_class: 'cw-entry',
            hint_text: 'Search clipboard…',
            can_focus: true,
            x_expand: true,
            visible: false,
        });
        this.entry.set_primary_icon(new St.Icon({
            icon_name: 'edit-find-symbolic',
            style_class: 'cw-entry-icon',
        }));
        this._results = new St.BoxLayout({
            style_class: 'cw-results',
            vertical: true,
            visible: false,
        });

        this.actor.add_child(header);
        this.actor.add_child(this.entry);
        this.actor.add_child(this._results);
        this.actor.add_child(this._prev);
        this.actor.add_child(this._item);
        this.actor.add_child(this._next);
        this.actor.add_child(this._drum);
        this.actor.add_child(this._hint);

        Main.layoutManager.uiGroup.add_child(this.actor);
    }

    // `delta` is how far the selection just moved; the drum rolls by that much
    update(history, index, wrap, delta = 0) {
        const n = history.length;
        const text = history[index] ?? '';

        this._counter.text = `${index + 1} / ${n}`;
        this._meta.text = describe(text);
        this._hint.text = this._cycleHint();
        this._hint.visible = this._settings.get_boolean('show-hints');

        const animated = this._settings.get_boolean('animation');
        this._drum.visible = animated;
        this._prev.visible = this._item.visible = this._next.visible = !animated;
        if (animated) {
            this._updateDrum(history, index, wrap, delta);
            this._place();
            return;
        }

        const lines = this._settings.get_int('preview-lines');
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

    _cycleHint() {
        if (this._settings.get_boolean('type-to-search'))
            return '←  →  browse      type  search      enter  paste      esc  cancel';
        const release = this._settings.get_boolean('paste-on-release') ? 'paste' : 'copy';
        return `←  →  browse      s  search      release  ${release}      esc  cancel`;
    }

    _updateDrum(history, index, wrap, delta) {
        const n = history.length;
        const span = this._settings.get_boolean('show-neighbors') ? 2 : 0;
        const R = this._rowH;
        const centerTop = span * R;

        // While a key is held, steps come faster than a full roll: shorten each
        // roll to the repeat interval so the wheel keeps up instead of lagging
        let duration = DRUM_DURATION;
        if (delta !== 0) {
            const now = GLib.get_monotonic_time();
            const since = (now - (this._lastRoll ?? 0)) / 1000;
            this._lastRoll = now;
            if (since < DRUM_DURATION)
                duration = Math.max(since, 50);
        }

        this._drum.height = (2 * span + 1) * R;
        this._band.set_position(0, centerTop);
        this._band.set_size(this._drumW, R);

        for (const {label, offset} of this._rows) {
            if (Math.abs(offset) > span + 1) {
                label.visible = false;
                continue;
            }
            label.visible = true;

            const i = index + offset;
            let item = null;
            if (wrap && Math.abs(offset) < n)
                item = history[((i % n) + n) % n];
            else if (!wrap && i >= 0 && i < n)
                item = history[i];
            label.text = item !== null ? oneLine(item, PREVIEW_COLUMNS + 4) : '';

            const [, h] = label.get_preferred_height(-1);
            label.set_size(this._drumW, h);
            label.set_position(0, centerTop + offset * R + Math.floor((R - h) / 2));

            // Start from where this item is on screen right now (also mid-roll),
            // then roll into place
            // Never more than one row behind, or rows drift out of view
            const start = Math.max(-R, Math.min(R, label.translation_y + delta * R));
            label.remove_all_transitions();
            const target = this._depth(offset, span);
            if (delta === 0 || !this.actor.opacity) {
                label.translation_y = 0;
                label.set({...target});
                continue;
            }
            label.translation_y = start;
            label.set({...this._depth(offset + start / R, span)});
            label.ease({
                translation_y: 0,
                ...target,
                duration,
                mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
            });
        }
    }

    // How a row looks `pos` rows away from the centre: squashed and faded like
    // the far side of a turning wheel
    _depth(pos, span) {
        const d = Math.abs(pos);
        const fade = d > span + 0.5 ? 0 : Math.max(1 - d * 0.36, 0);
        return {
            scale_y: Math.max(Math.cos(Math.min(d * DRUM_TILT, Math.PI / 2)), 0.15),
            scale_x: Math.max(1 - d * 0.04, 0.8),
            opacity: Math.round(255 * fade),
        };
    }

    enterSearch() {
        this._drum.visible = false;
        this._prev.visible = this._item.visible = this._next.visible = false;
        this.entry.visible = this._results.visible = true;
        this._hint.text = '↑  ↓  select      enter  paste      esc  cancel';
        this.entry.clutter_text.grab_key_focus();
    }

    // `found` holds history indices; `sel` is the selected position within it
    updateSearch(history, found, sel, query) {
        const terms = searchTerms(query);
        this._counter.text = found.length === 0 ? 'No matches'
            : `${found.length} match${found.length === 1 ? '' : 'es'}`;
        this._meta.text = `${history.length} items`;

        this._results.destroy_all_children();
        if (found.length === 0) {
            this._results.add_child(new St.Label({
                style_class: 'cw-empty',
                text: query ? 'Nothing in your history matches' : 'History is empty',
            }));
        } else {
            const rows = SEARCH_ROWS;
            const start = Math.min(Math.max(sel - Math.floor(rows / 2), 0),
                Math.max(found.length - rows, 0));
            for (let i = start; i < Math.min(start + rows, found.length); i++) {
                const label = new St.Label({
                    style_class: i === sel ? 'cw-result cw-result-selected' : 'cw-result',
                });
                label.clutter_text.set_markup(highlight(history[found[i]], terms, PREVIEW_COLUMNS + 4));
                this._results.add_child(label);
            }
        }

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
        // Destroying the box destroys every child; drop our references to them too
        this.actor.destroy();
        this.actor = null;
        this.entry = null;
        this._counter = null;
        this._meta = null;
        this._prev = null;
        this._item = null;
        this._next = null;
        this._hint = null;
        this._drum = null;
        this._band = null;
        this._rows = [];
        this._results = null;
        this._settings = null;
    }
}

// ── Top bar indicator ─────────────────────────────────────────────────────────

const Indicator = GObject.registerClass(
class ClipwindIndicator extends PanelMenu.Button {
    _init(ext) {
        super._init(0.0, 'Clipwind');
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
        this.menu.addAction('Search history…', () => this._openSearchSoon());
        this.menu.addAction('Clear history', () => this._ext.clearHistory());
        this.menu.addAction('Settings', () => {
            try {
                this._ext.openPreferences()?.catch?.(e => logError(e, 'Clipwind: cannot open settings'));
            } catch (e) {
                logError(e, 'Clipwind: cannot open settings');
            }
        });
    }

    // Open after the menu has closed and released its own grab
    _openSearchSoon() {
        if (this._searchTimeoutId)
            GLib.source_remove(this._searchTimeoutId);
        this._searchTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 150, () => {
            this._searchTimeoutId = 0;
            this._ext.openSearch();
            return GLib.SOURCE_REMOVE;
        });
    }

    destroy() {
        if (this._searchTimeoutId) {
            GLib.source_remove(this._searchTimeoutId);
            this._searchTimeoutId = 0;
        }
        super.destroy();
    }
});

// ── Extension ─────────────────────────────────────────────────────────────────

export default class Clipwind extends Extension {
    enable() {
        this.settings = this.getSettings();
        this.history = [];

        this._settingClipboard = false;  // true while Clipwind itself sets the clipboard
        this._lastSelectedText = null;   // remembered position for the next open
        this._index = 0;
        this._cycling = false;
        this._searching = false;
        this._query = '';
        this._found = [];                // history indices matching the search
        this._sel = 0;                   // selected position within _found
        this._popup = null;
        this._grab = null;
        this._modPollId = 0;
        this._pasteTimeoutId = 0;
        this._lastStepTime = -1;
        this._indicator = null;

        // History file IO is asynchronous so the shell never waits on the disk
        this._historyFile = Gio.File.new_for_path(HISTORY_FILE);
        this._ioCancellable = new Gio.Cancellable();
        this._historyLoaded = false;
        this._saving = false;      // a write is in flight
        this._saveQueued = false;  // history changed while it was in flight
        this._saveTimeoutId = 0;
        this._deleteAfterSave = false;

        this._vkb = Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);

        if (this.settings.get_boolean('save-history'))
            this._loadHistory();
        else
            this._historyLoaded = true;

        // React to clipboard changes instead of polling
        this._selection = global.display.get_selection();
        this._ownerChangedId = this._selection.connect('owner-changed', (_sel, type) => {
            // Skip the change Clipwind just made itself; anything else is a real copy,
            // even if it is the same text again
            if (type === Meta.SelectionType.SELECTION_CLIPBOARD && !this._settingClipboard)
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

        // Flush a pending save (it finishes in the background), stop any load
        const unsaved = this._saveTimeoutId || this._saveQueued;
        if (this._saveTimeoutId) {
            GLib.source_remove(this._saveTimeoutId);
            this._saveTimeoutId = 0;
        }
        if (unsaved && this._historyLoaded && this.settings.get_boolean('save-history'))
            this._writeHistory(this._historyFile, JSON.stringify(this.history));
        this._ioCancellable.cancel();
        this._ioCancellable = null;
        this._historyFile = null;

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
        if (!this._historyLoaded) {
            // Stop the load so it doesn't bring the old items back
            this._ioCancellable.cancel();
            this._ioCancellable = new Gio.Cancellable();
            this._historyLoaded = true;
        }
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
            if (!this.history || !text)
                return;
            if (this.settings.get_boolean('skip-whitespace') && !text.trim())
                return;
            this._add(text);
        });
    }

    _add(text) {
        if (this.settings.get_boolean('remove-duplicates'))
            this.history = this.history.filter(h => h !== text);
        this.history.unshift(text);
        this._trim();
        this._saveHistory();
        // A fresh copy is what you most likely want next: start from the top again
        this._lastSelectedText = null;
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
        // owner-changed is emitted synchronously from set_text, so the flag covers it
        this._settingClipboard = true;
        try {
            St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);
        } finally {
            this._settingClipboard = false;
        }
    }

    // ── Persistence ───────────────────────────────────────────────────────────

    _loadHistory() {
        this._historyFile.load_contents_async(this._ioCancellable, (file, res) => {
            let loaded = [];
            try {
                const [, contents] = file.load_contents_finish(res);
                const parsed = JSON.parse(new TextDecoder().decode(contents));
                if (Array.isArray(parsed))
                    loaded = parsed.filter(t => typeof t === 'string');
            } catch (e) {
                if (e.matches?.(Gio.IOErrorEnum, Gio.IOErrorEnum.CANCELLED))
                    return;
                // Missing or unreadable file: start empty
            }
            // Keep anything copied while the file was loading, newest first
            const seen = new Set(this.history);
            this.history = [...this.history, ...loaded.filter(t => !seen.has(t))];
            this._trim();
            this._historyLoaded = true;
            if (this._saveQueued) {
                this._saveQueued = false;
                this._saveHistory();
            }
        });
    }

    // Saves are batched and written one at a time, never blocking the shell
    _saveHistory() {
        if (!this.settings.get_boolean('save-history'))
            return;
        this._deleteAfterSave = false;
        if (!this._historyLoaded) {
            // Don't overwrite the file before it has been read
            this._saveQueued = true;
            return;
        }
        if (this._saveTimeoutId)
            return;
        this._saveTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 500, () => {
            this._saveTimeoutId = 0;
            this._flushHistory();
            return GLib.SOURCE_REMOVE;
        });
    }

    _flushHistory() {
        if (this._saving) {
            this._saveQueued = true;
            return;
        }
        this._saving = true;
        this._writeHistory(this._historyFile, JSON.stringify(this.history), () => {
            this._saving = false;
            if (!this._historyFile)  // disabled meanwhile; disable() wrote the rest
                return;
            if (this._deleteAfterSave) {
                this._deleteAfterSave = false;
                this._deleteHistoryFile();
            } else if (this._saveQueued) {
                this._saveQueued = false;
                this._flushHistory();
            }
        });
    }

    // Static-style helper: uses no extension state, so it can finish after disable()
    _writeHistory(file, json, done = null) {
        const write = () => file.replace_contents_bytes_async(
            new GLib.Bytes(new TextEncoder().encode(json)),
            null, false, Gio.FileCreateFlags.PRIVATE, null,
            (f, res) => {
                try {
                    f.replace_contents_finish(res);
                } catch (e) {
                    logError(e, 'Clipwind: could not save history');
                }
                done?.();
            });
        file.get_parent().make_directory_async(GLib.PRIORITY_DEFAULT, null, (dir, res) => {
            try {
                dir.make_directory_finish(res);
            } catch (_e) {
                // Already exists (or will fail in the write, which logs it)
            }
            write();
        });
    }

    _deleteHistoryFile() {
        if (this._saveTimeoutId) {
            GLib.source_remove(this._saveTimeoutId);
            this._saveTimeoutId = 0;
        }
        this._saveQueued = false;
        if (this._saving) {
            // Delete once the write in flight has finished, or it would recreate the file
            this._deleteAfterSave = true;
            return;
        }
        this._historyFile.delete_async(GLib.PRIORITY_DEFAULT, null, (file, res) => {
            try {
                file.delete_finish(res);
            } catch (_e) {
                // Nothing to delete
            }
        });
    }

    // ── Cycling ───────────────────────────────────────────────────────────────

    _onShortcut(event) {
        if (this.history.length === 0) {
            Main.notify('Clipwind', 'Clipboard history is empty — copy something first');
            return;
        }

        if (this._cycling) {
            if (this._searching)
                this._moveSelection(1);
            else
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
        const before = this._index;
        if (this.settings.get_boolean('wrap-around'))
            this._index = ((this._index + delta) % n + n) % n;
        else
            this._index = Math.min(Math.max(this._index + delta, 0), n - 1);
        this._render(this._index === before ? 0 : delta);
    }

    _render(delta = 0) {
        if (this._searching)
            this._popup?.updateSearch(this.history, this._found, this._sel, this._query);
        else
            this._popup?.update(this.history, this._index, this.settings.get_boolean('wrap-around'), delta);
    }

    _typeToSearch() {
        return this.settings.get_boolean('type-to-search');
    }

    // Type to search keeps the popup open after release, so it never pastes on release
    _pasteOnRelease() {
        return this.settings.get_boolean('paste-on-release') && !this._typeToSearch();
    }

    _isShortcut(event) {
        const action = global.display.get_keybinding_action(event.get_key_code(), event.get_state());
        return this._action
            ? action === this._action
            : event.get_key_code() === EVDEV_V + X11_KEYCODE_OFFSET;
    }

    // ── Search ────────────────────────────────────────────────────────────────

    // Open the popup straight into search mode (top bar menu)
    openSearch() {
        if (!this.settings || this._cycling)
            return;
        this._focusedWmClass = global.display.focus_window?.get_wm_class()?.toLowerCase() ?? '';
        this._index = 0;
        this._cycling = true;
        this._open();
        this._enterSearch();
    }

    _enterSearch(initialText = '') {
        if (!this._popup || this._searching)
            return;
        this._searching = true;

        // From now on releasing the modifiers must not paste
        if (this._modPollId) {
            GLib.source_remove(this._modPollId);
            this._modPollId = 0;
        }

        this._query = '';
        this._found = this.history.map((_t, i) => i);
        this._sel = Math.min(this._index, Math.max(this._found.length - 1, 0));

        this._popup.enterSearch();
        const text = this._popup.entry.clutter_text;
        text.connect('text-changed', () => {
            this._query = text.get_text();
            this._filter();
        });
        text.connect('key-press-event', this._onSearchKeyPress.bind(this));
        this._render();

        if (initialText) {
            text.set_text(initialText);       // fires text-changed → filters
            text.set_cursor_position(-1);
        }
    }

    _filter() {
        const terms = searchTerms(this._query);
        this._found = [];
        this.history.forEach((t, i) => {
            if (matches(t, terms))
                this._found.push(i);
        });
        this._sel = 0;
        this._render();
    }

    _moveSelection(delta) {
        if (this._found.length === 0)
            return;
        this._sel = Math.min(Math.max(this._sel + delta, 0), this._found.length - 1);
        this._render();
    }

    _pickSearchResult() {
        if (this._found.length === 0)
            return;
        this._index = this._found[this._sel];
        this._commit(true);
    }

    _onSearchKeyPress(_actor, event) {
        switch (event.get_key_symbol()) {
        case Clutter.KEY_Up:
            this._moveSelection(-1);
            return Clutter.EVENT_STOP;
        case Clutter.KEY_Down:
        case Clutter.KEY_Tab:
            this._moveSelection(1);
            return Clutter.EVENT_STOP;
        case Clutter.KEY_Page_Up:
            this._moveSelection(-SEARCH_ROWS);
            return Clutter.EVENT_STOP;
        case Clutter.KEY_Page_Down:
            this._moveSelection(SEARCH_ROWS);
            return Clutter.EVENT_STOP;
        case Clutter.KEY_Return:
        case Clutter.KEY_KP_Enter:
        case Clutter.KEY_ISO_Enter:
            this._pickSearchResult();
            return Clutter.EVENT_STOP;
        case Clutter.KEY_Escape:
            // First Esc clears the query, second one closes
            if (this._query)
                this._popup.entry.set_text('');
            else
                this._cancel();
            return Clutter.EVENT_STOP;
        }

        if (this._isShortcut(event)) {
            this._moveSelection(1);
            return Clutter.EVENT_STOP;
        }
        return Clutter.EVENT_PROPAGATE;  // let the entry handle typing
    }

    _open() {
        this._close();
        this._popup = new ClipwindPopup(this.settings);
        this._popup.actor.connect('key-press-event', this._onKeyPress.bind(this));

        // Grab the keyboard so arrows/Esc/V reach us instead of the focused app
        try {
            this._grab = Main.pushModal(this._popup.actor, {actionMode: Shell.ActionMode.POPUP});
            this._popup.actor.grab_key_focus();
        } catch (e) {
            this._grab = null;
            logError(e, 'Clipwind: pushModal failed');
        }

        this._render();
        this._popup.show();

        // With type to search the popup stays open after release: Enter pastes
        if (this._typeToSearch())
            return;

        // Paste once every modifier is released. Key-release events are not
        // reliable here on Wayland, so poll the modifier state.
        this._modPollId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 30, () => {
            if (!this._cycling || this._searching) {
                this._modPollId = 0;
                return GLib.SOURCE_REMOVE;
            }
            const [,, mods] = global.get_pointer();
            if ((mods & HELD_MODIFIERS) === 0) {
                this._modPollId = 0;
                this._commit(this._pasteOnRelease());
                return GLib.SOURCE_REMOVE;
            }
            return GLib.SOURCE_CONTINUE;
        });
    }

    _onKeyPress(_actor, event) {
        // In search mode the entry handles keys itself (see _onSearchKeyPress)
        if (this._searching)
            return Clutter.EVENT_STOP;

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
        case Clutter.KEY_Return:
        case Clutter.KEY_KP_Enter:
        case Clutter.KEY_ISO_Enter:
            // Only once the modifiers are up, so they cannot leak into the paste
            if ((global.get_pointer()[2] & HELD_MODIFIERS) === 0)
                this._commit(true);
            return Clutter.EVENT_STOP;
        }

        const commandMods = Clutter.ModifierType.CONTROL_MASK | Clutter.ModifierType.MOD1_MASK |
            Clutter.ModifierType.MOD4_MASK | Clutter.ModifierType.SUPER_MASK;
        const plain = (event.get_state() & commandMods) === 0;

        if (this._typeToSearch()) {
            // Any printable key starts the search with that character
            const unicode = event.get_key_unicode();
            const ch = typeof unicode === 'number'
                ? (unicode ? String.fromCodePoint(unicode) : '') : (unicode ?? '');
            if (plain && ch && !/[\u0000-\u001f\u007f]/.test(ch)) {
                this._enterSearch(ch);
                return Clutter.EVENT_STOP;
            }
        } else if (event.get_key_symbol() === Clutter.KEY_slash ||
                   event.get_key_code() === EVDEV_S + X11_KEYCODE_OFFSET) {
            // S (physical key, so it works in any layout) or / switches to search
            this._enterSearch();
            return Clutter.EVENT_STOP;
        }

        // The shortcut key itself (Shift reverses, like Alt+Shift+Tab)
        if (this._isShortcut(event))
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
        this._searching = false;
        this._close();
    }

    // ── Paste ─────────────────────────────────────────────────────────────────

    _commit(paste) {
        if (!this._cycling)
            return;
        const text = this.history[this._index];
        const wmClass = this._focusedWmClass;
        this._cancel();
        if (!text)
            return;

        this.copyItem(text);

        if (!paste)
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
