// Clipwind — preferences
// SPDX-License-Identifier: MIT

import Adw from 'gi://Adw';
import Gdk from 'gi://Gdk';
import Gio from 'gi://Gio';
import Gtk from 'gi://Gtk';

import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

const SHORTCUT_KEY = 'clipboard-cycle';
const DEFAULT_SHORTCUT = '<Control><Super>v';

export default class ClipwindPrefs extends ExtensionPreferences {
    fillPreferencesWindow(window) {
        const settings = this.getSettings();
        window._settings = settings; // keep alive with the window
        window.set_default_size(620, 720);

        window.add(this._generalPage(settings, window));
        window.add(this._historyPage(settings));
        window.add(this._appearancePage(settings));
    }

    // ── Pages ─────────────────────────────────────────────────────────────────

    _generalPage(settings, window) {
        const page = new Adw.PreferencesPage({
            title: 'General',
            icon_name: 'preferences-system-symbolic',
        });

        const shortcut = new Adw.PreferencesGroup({
            title: 'Shortcut',
            description: 'Hold the modifiers and tap the key to step through history. ' +
                'Use ← → to move, S to search, Esc to cancel. Release to paste.',
        });
        shortcut.add(this._shortcutRow(settings, window));
        page.add(shortcut);

        const behaviour = new Adw.PreferencesGroup({title: 'Behaviour'});
        const typeToSearch = switchRow(settings, 'type-to-search', 'Type to search',
            'The popup stays open after release: just start typing, Enter pastes');
        behaviour.add(typeToSearch);
        behaviour.add(this._pasteOnReleaseRow(settings));
        behaviour.add(switchRow(settings, 'remember-position', 'Remember position',
            'Re-open on the item you pasted last, until you copy something new'));
        behaviour.add(switchRow(settings, 'wrap-around', 'Wrap around',
            'Going past the oldest item jumps back to the newest'));
        behaviour.add(switchRow(settings, 'move-to-top', 'Move pasted item to top',
            'A pasted item becomes the newest entry'));
        behaviour.add(spinRow(settings, 'paste-delay', 'Paste delay',
            'Milliseconds to wait before sending the paste keystroke', 0, 2000, 10));
        page.add(behaviour);

        const terminals = new Adw.PreferencesGroup({
            title: 'Terminals',
            description: 'These apps receive Ctrl+Shift+V instead of Ctrl+V (window class, comma separated)',
        });
        terminals.add(listRow(settings, 'terminal-apps', 'Terminal apps'));
        page.add(terminals);

        return page;
    }

    _historyPage(settings) {
        const page = new Adw.PreferencesPage({
            title: 'History',
            icon_name: 'document-open-recent-symbolic',
        });

        const storage = new Adw.PreferencesGroup({title: 'Storage'});
        storage.add(spinRow(settings, 'history-size', 'History size',
            'Number of items to remember', 5, 1000, 5));
        storage.add(switchRow(settings, 'save-history', 'Keep history after logout',
            'Saved to ~/.local/share/clipwind/history.json'));
        storage.add(switchRow(settings, 'save-images', 'Keep images',
            'Screenshots and copied pictures, saved in ~/.local/share/clipwind/images'));
        storage.add(switchRow(settings, 'remove-duplicates', 'Remove duplicates',
            'Copying an existing item moves it to the top'));
        storage.add(switchRow(settings, 'skip-whitespace', 'Skip empty copies',
            'Ignore copies that contain only whitespace'));

        const clearRow = new Adw.ActionRow({
            title: 'Clear history',
            subtitle: 'Remove every saved item',
        });
        const clearButton = new Gtk.Button({
            label: 'Clear',
            valign: Gtk.Align.CENTER,
            css_classes: ['destructive-action'],
        });
        clearButton.connect('clicked', () => {
            settings.set_int('clear-history-request',
                settings.get_int('clear-history-request') + 1);
            clearButton.label = 'Cleared';
            clearButton.sensitive = false;
        });
        clearRow.add_suffix(clearButton);
        storage.add(clearRow);
        page.add(storage);

        const privacy = new Adw.PreferencesGroup({
            title: 'Privacy',
            description: 'Copies made while these apps are focused are never recorded (window class, comma separated)',
        });
        privacy.add(switchRow(settings, 'ignore-secrets', 'Ignore passwords',
            'Skip copies that password managers mark as secret'));
        privacy.add(listRow(settings, 'ignored-apps', 'Ignored apps'));
        page.add(privacy);

        return page;
    }

    _appearancePage(settings) {
        const page = new Adw.PreferencesPage({
            title: 'Appearance',
            icon_name: 'applications-graphics-symbolic',
        });

        const popup = new Adw.PreferencesGroup({title: 'Popup'});

        const positions = ['top', 'center'];
        const position = new Adw.ComboRow({
            title: 'Position',
            model: Gtk.StringList.new(['Top', 'Center']),
        });
        const syncPosition = () => {
            position.selected = Math.max(positions.indexOf(settings.get_string('popup-position')), 0);
        };
        syncPosition();
        position.connect('notify::selected', () =>
            settings.set_string('popup-position', positions[position.selected]));
        settings.connect('changed::popup-position', syncPosition);
        popup.add(position);

        popup.add(switchRow(settings, 'animation', 'Rolling animation',
            'Items roll like a wheel as you move through them'));
        const lines = spinRow(settings, 'preview-lines', 'Preview lines', null, 1, 12, 1);
        const syncLines = () => {
            const animated = settings.get_boolean('animation');
            lines.sensitive = !animated;
            lines.subtitle = animated
                ? 'Always 1 while the rolling animation is on'
                : 'Lines of the selected item to show';
        };
        syncLines();
        settings.connect('changed::animation', syncLines);
        popup.add(lines);
        popup.add(switchRow(settings, 'show-neighbors', 'Show neighbours',
            'Show the previous and next items dimmed around the selection'));
        popup.add(switchRow(settings, 'show-hints', 'Show key hints', null));
        page.add(popup);

        const panel = new Adw.PreferencesGroup({title: 'Top bar'});
        panel.add(switchRow(settings, 'show-indicator', 'Show icon',
            'A menu with recent items, Clear history and Settings'));
        const items = spinRow(settings, 'indicator-items', 'Items in menu', null, 1, 50, 1);
        settings.bind('show-indicator', items, 'sensitive', Gio.SettingsBindFlags.GET);
        panel.add(items);
        page.add(panel);

        return page;
    }

    // Shown off and locked while type to search is on (the stored value is kept)
    _pasteOnReleaseRow(settings) {
        const row = new Adw.SwitchRow({title: 'Paste on release'});
        const sync = () => {
            Gio.Settings.unbind(row, 'active');
            if (settings.get_boolean('type-to-search')) {
                row.active = false;
                row.sensitive = false;
                row.subtitle = 'Off while Type to search is on: press Enter to paste';
            } else {
                settings.bind('paste-on-release', row, 'active', Gio.SettingsBindFlags.DEFAULT);
                row.sensitive = true;
                row.subtitle = 'Off: the selected item is only placed on the clipboard';
            }
        };
        sync();
        settings.connect('changed::type-to-search', sync);
        return row;
    }

    // ── Shortcut editor ───────────────────────────────────────────────────────

    _shortcutRow(settings, window) {
        const row = new Adw.ActionRow({
            title: 'Cycle clipboard history',
            activatable: true,
        });

        const label = new Gtk.ShortcutLabel({
            disabled_text: 'Disabled',
            valign: Gtk.Align.CENTER,
        });
        const sync = () => {
            label.accelerator = settings.get_strv(SHORTCUT_KEY)[0] ?? '';
        };
        sync();
        settings.connect(`changed::${SHORTCUT_KEY}`, sync);

        const reset = new Gtk.Button({
            icon_name: 'edit-undo-symbolic',
            tooltip_text: 'Reset to Ctrl+Super+V',
            valign: Gtk.Align.CENTER,
            css_classes: ['flat'],
        });
        reset.connect('clicked', () => settings.set_strv(SHORTCUT_KEY, [DEFAULT_SHORTCUT]));

        row.add_suffix(label);
        row.add_suffix(reset);
        row.connect('activated', () => this._captureShortcut(settings, window));
        return row;
    }

    _captureShortcut(settings, parent) {
        const dialog = new Adw.Window({
            modal: true,
            transient_for: parent,
            default_width: 380,
            default_height: 200,
            resizable: false,
        });

        const box = new Gtk.Box({
            orientation: Gtk.Orientation.VERTICAL,
            spacing: 12,
            valign: Gtk.Align.CENTER,
            margin_top: 24,
            margin_bottom: 24,
            margin_start: 24,
            margin_end: 24,
        });
        box.append(new Gtk.Label({
            label: 'Press the new shortcut',
            css_classes: ['title-3'],
        }));
        box.append(new Gtk.Label({
            label: 'Use at least one modifier (Ctrl, Super, Alt).\nEsc to cancel · Backspace to disable',
            justify: Gtk.Justification.CENTER,
            css_classes: ['dim-label'],
        }));
        dialog.set_content(box);

        const controller = new Gtk.EventControllerKey();
        controller.connect('key-pressed', (_c, keyval, keycode, state) => {
            const mask = state & Gtk.accelerator_get_default_mod_mask() & ~Gdk.ModifierType.LOCK_MASK;
            keyval = Gdk.keyval_to_lower(keyval);

            if (mask === 0 && keyval === Gdk.KEY_Escape) {
                dialog.close();
                return Gdk.EVENT_STOP;
            }
            if (mask === 0 && keyval === Gdk.KEY_BackSpace) {
                settings.set_strv(SHORTCUT_KEY, []);
                dialog.close();
                return Gdk.EVENT_STOP;
            }
            // Wait for a real key while only modifiers are held
            if (mask === 0 || !Gtk.accelerator_valid(keyval, mask))
                return Gdk.EVENT_STOP;

            settings.set_strv(SHORTCUT_KEY, [Gtk.accelerator_name(keyval, mask)]);
            dialog.close();
            return Gdk.EVENT_STOP;
        });
        dialog.add_controller(controller);
        dialog.present();
    }
}

// ── Row helpers ───────────────────────────────────────────────────────────────

function switchRow(settings, key, title, subtitle) {
    const row = new Adw.SwitchRow({title});
    if (subtitle)
        row.subtitle = subtitle;
    settings.bind(key, row, 'active', Gio.SettingsBindFlags.DEFAULT);
    return row;
}

function spinRow(settings, key, title, subtitle, min, max, step) {
    const row = Adw.SpinRow.new_with_range(min, max, step);
    row.title = title;
    if (subtitle)
        row.subtitle = subtitle;
    settings.bind(key, row, 'value', Gio.SettingsBindFlags.DEFAULT);
    return row;
}

function listRow(settings, key, title) {
    const row = new Adw.EntryRow({title, show_apply_button: true});
    const sync = () => {
        row.text = settings.get_strv(key).join(', ');
    };
    sync();
    row.connect('apply', () => {
        settings.set_strv(key, row.text.split(',').map(s => s.trim()).filter(Boolean));
    });
    settings.connect(`changed::${key}`, sync);
    return row;
}
