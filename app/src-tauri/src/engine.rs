//! The hold–tap–release state machine. It knows nothing about any platform:
//! input backends feed it key events and the app carries out the actions.

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mod {
    Ctrl,
    Super, // Windows/Meta key on Linux, Command on macOS
    Shift,
    Alt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Mod(Mod),
    /// The shortcut's main key (V by default)
    Trigger,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Esc,
    Enter,
    /// S or / : switch to search
    Search,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub key: Key,
    /// true on press and on auto-repeat, false on release
    pub down: bool,
}

impl Event {
    pub fn down(key: Key) -> Self {
        Event { key, down: true }
    }
    pub fn up(key: Key) -> Self {
        Event { key, down: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Show the popup on `index`
    Open { index: usize },
    /// The selection moved by `delta` rows (for the rolling animation)
    Move { index: usize, delta: i32 },
    /// Put history[index] on the clipboard, and paste it if `paste`
    Commit { index: usize, paste: bool },
    /// Hide the popup without doing anything
    Cancel,
    /// Hand the keyboard to the popup for typing
    EnterSearch,
}

/// What the engine needs to know about the outside world for one event
#[derive(Debug, Clone, Copy)]
pub struct Ctx {
    pub len: usize,
    /// Where to start when opening (remembered position, already validated)
    pub start: usize,
    pub wrap: bool,
    pub paste_on_release: bool,
}

#[derive(Debug, Default)]
pub struct Engine {
    shortcut_mods: Vec<Mod>,
    held: HashSet<Mod>,
    open: bool,
    searching: bool,
    index: usize,
}

/// Result of feeding one event: actions to run, and whether the key should be
/// kept away from the focused app (only backends that can swallow keys use it)
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub actions: Vec<Action>,
    pub consume: bool,
}

impl Engine {
    pub fn new(shortcut_mods: Vec<Mod>) -> Self {
        Engine { shortcut_mods, ..Default::default() }
    }

    pub fn set_shortcut_mods(&mut self, mods: Vec<Mod>) {
        self.shortcut_mods = mods;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn is_searching(&self) -> bool {
        self.searching
    }

    pub fn index(&self) -> usize {
        self.index
    }

    /// Backends that only learn modifier state late (e.g. an X11 grab that
    /// starts on the trigger press) can seed it here
    pub fn set_held(&mut self, m: Mod, down: bool) {
        if down {
            self.held.insert(m);
        } else {
            self.held.remove(&m);
        }
    }

    fn chord_held(&self) -> bool {
        !self.shortcut_mods.is_empty() && self.shortcut_mods.iter().all(|m| self.held.contains(m))
    }

    /// Open the popup without the keyboard (tray menu, `clipwind --show`):
    /// there is nothing to release, so it waits for Enter
    pub fn open_detached(&mut self, ctx: &Ctx, search: bool) -> Vec<Action> {
        if ctx.len == 0 {
            return vec![];
        }
        self.open = true;
        self.searching = search;
        self.index = ctx.start.min(ctx.len - 1);
        let mut actions = vec![Action::Open { index: self.index }];
        if search {
            actions.push(Action::EnterSearch);
        }
        actions
    }

    /// The popup finished a search pick or was closed from the UI
    pub fn close(&mut self) {
        self.open = false;
        self.searching = false;
    }

    fn step(&mut self, delta: i32, ctx: &Ctx) -> Option<Action> {
        if ctx.len == 0 {
            return None;
        }
        let len = ctx.len as i64;
        let mut next = self.index as i64 + delta as i64;
        if ctx.wrap {
            next = next.rem_euclid(len);
        } else {
            next = next.clamp(0, len - 1);
        }
        let next = next as usize;
        if next == self.index {
            return None;
        }
        // Report the real distance travelled so the drum rolls the right way on wrap
        let moved = delta.signum();
        self.index = next;
        Some(Action::Move { index: next, delta: moved })
    }

    fn jump(&mut self, to: usize) -> Option<Action> {
        if to == self.index {
            return None;
        }
        let delta = if to > self.index { 1 } else { -1 };
        self.index = to;
        Some(Action::Move { index: to, delta })
    }

    pub fn handle(&mut self, ev: Event, ctx: &Ctx) -> Outcome {
        let mut out = Outcome::default();

        if let Key::Mod(m) = ev.key {
            self.set_held(m, ev.down);
            // Releasing any shortcut modifier ends a cycle
            if !ev.down && self.open && !self.searching && self.shortcut_mods.contains(&m) {
                self.open = false;
                if self.index < ctx.len {
                    out.actions.push(Action::Commit { index: self.index, paste: ctx.paste_on_release });
                } else {
                    out.actions.push(Action::Cancel);
                }
            }
            return out; // modifiers always reach the system
        }

        // While searching, the popup owns the keyboard; backends stay out of it
        if self.searching {
            return out;
        }

        if !self.open {
            if ev.down && ev.key == Key::Trigger && self.chord_held() {
                out.consume = true;
                if ctx.len == 0 {
                    return out;
                }
                self.open = true;
                self.index = ctx.start.min(ctx.len - 1);
                out.actions.push(Action::Open { index: self.index });
            }
            return out;
        }

        // Open and cycling: every non-modifier key belongs to the popup
        out.consume = true;
        if !ev.down {
            return out;
        }
        let back = self.held.contains(&Mod::Shift);
        let action = match ev.key {
            Key::Trigger => self.step(if back { -1 } else { 1 }, ctx),
            Key::Right | Key::Down => self.step(1, ctx),
            Key::Left | Key::Up => self.step(-1, ctx),
            Key::Home => self.jump(0),
            Key::End => self.jump(ctx.len.saturating_sub(1)),
            Key::Esc => {
                self.open = false;
                Some(Action::Cancel)
            }
            Key::Enter => {
                self.open = false;
                Some(Action::Commit { index: self.index, paste: true })
            }
            Key::Search => {
                self.searching = true;
                Some(Action::EnterSearch)
            }
            Key::Mod(_) | Key::Other => None,
        };
        out.actions.extend(action);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(len: usize) -> Ctx {
        Ctx { len, start: 0, wrap: true, paste_on_release: true }
    }

    fn engine() -> Engine {
        Engine::new(vec![Mod::Ctrl, Mod::Super])
    }

    fn hold(e: &mut Engine, c: &Ctx) {
        e.handle(Event::down(Key::Mod(Mod::Ctrl)), c);
        e.handle(Event::down(Key::Mod(Mod::Super)), c);
    }

    fn acts(e: &mut Engine, ev: Event, c: &Ctx) -> Vec<Action> {
        e.handle(ev, c).actions
    }

    #[test]
    fn trigger_needs_the_whole_chord() {
        let c = ctx(5);
        let mut e = engine();
        e.handle(Event::down(Key::Mod(Mod::Ctrl)), &c);
        let o = e.handle(Event::down(Key::Trigger), &c);
        assert!(o.actions.is_empty());
        assert!(!o.consume, "plain Ctrl+V must reach the app");
        assert!(!e.is_open());
    }

    #[test]
    fn hold_tap_release_pastes() {
        let c = ctx(5);
        let mut e = engine();
        hold(&mut e, &c);
        assert_eq!(acts(&mut e, Event::down(Key::Trigger), &c), vec![Action::Open { index: 0 }]);
        acts(&mut e, Event::up(Key::Trigger), &c);
        assert_eq!(acts(&mut e, Event::down(Key::Trigger), &c), vec![Action::Move { index: 1, delta: 1 }]);
        assert_eq!(acts(&mut e, Event::down(Key::Trigger), &c), vec![Action::Move { index: 2, delta: 1 }]);
        assert_eq!(
            acts(&mut e, Event::up(Key::Mod(Mod::Super)), &c),
            vec![Action::Commit { index: 2, paste: true }]
        );
        assert!(!e.is_open());
        // Releasing the other modifier afterwards does nothing more
        assert!(acts(&mut e, Event::up(Key::Mod(Mod::Ctrl)), &c).is_empty());
    }

    #[test]
    fn opens_on_remembered_position() {
        let c = Ctx { start: 3, ..ctx(5) };
        let mut e = engine();
        hold(&mut e, &c);
        assert_eq!(acts(&mut e, Event::down(Key::Trigger), &c), vec![Action::Open { index: 3 }]);
        let c = Ctx { start: 9, ..ctx(5) };
        let mut e = engine();
        hold(&mut e, &c);
        assert_eq!(acts(&mut e, Event::down(Key::Trigger), &c), vec![Action::Open { index: 4 }]);
    }

    #[test]
    fn arrows_shift_home_end() {
        let c = ctx(5);
        let mut e = engine();
        hold(&mut e, &c);
        acts(&mut e, Event::down(Key::Trigger), &c);
        assert_eq!(acts(&mut e, Event::down(Key::Right), &c), vec![Action::Move { index: 1, delta: 1 }]);
        assert_eq!(acts(&mut e, Event::down(Key::Left), &c), vec![Action::Move { index: 0, delta: -1 }]);
        e.handle(Event::down(Key::Mod(Mod::Shift)), &c);
        assert_eq!(acts(&mut e, Event::down(Key::Trigger), &c), vec![Action::Move { index: 4, delta: -1 }]);
        e.handle(Event::up(Key::Mod(Mod::Shift)), &c);
        assert!(e.is_open(), "shift is not part of the shortcut");
        assert_eq!(acts(&mut e, Event::down(Key::Home), &c), vec![Action::Move { index: 0, delta: -1 }]);
        assert_eq!(acts(&mut e, Event::down(Key::End), &c), vec![Action::Move { index: 4, delta: 1 }]);
        assert!(acts(&mut e, Event::down(Key::End), &c).is_empty());
    }

    #[test]
    fn no_wrap_clamps() {
        let c = Ctx { wrap: false, ..ctx(3) };
        let mut e = engine();
        hold(&mut e, &c);
        acts(&mut e, Event::down(Key::Trigger), &c);
        assert!(acts(&mut e, Event::down(Key::Left), &c).is_empty());
        acts(&mut e, Event::down(Key::End), &c);
        assert!(acts(&mut e, Event::down(Key::Trigger), &c).is_empty());
    }

    #[test]
    fn escape_cancels_and_release_then_does_nothing() {
        let c = ctx(5);
        let mut e = engine();
        hold(&mut e, &c);
        acts(&mut e, Event::down(Key::Trigger), &c);
        assert_eq!(acts(&mut e, Event::down(Key::Esc), &c), vec![Action::Cancel]);
        assert!(acts(&mut e, Event::up(Key::Mod(Mod::Ctrl)), &c).is_empty());
    }

    #[test]
    fn keys_are_consumed_only_while_open() {
        let c = ctx(5);
        let mut e = engine();
        assert!(!e.handle(Event::down(Key::Left), &c).consume);
        hold(&mut e, &c);
        assert!(e.handle(Event::down(Key::Trigger), &c).consume);
        assert!(e.handle(Event::down(Key::Left), &c).consume);
        assert!(e.handle(Event::up(Key::Left), &c).consume);
        assert!(!e.handle(Event::down(Key::Mod(Mod::Shift)), &c).consume, "modifiers pass through");
    }

    #[test]
    fn search_hands_over_the_keyboard() {
        let c = ctx(5);
        let mut e = engine();
        hold(&mut e, &c);
        acts(&mut e, Event::down(Key::Trigger), &c);
        assert_eq!(acts(&mut e, Event::down(Key::Search), &c), vec![Action::EnterSearch]);
        // Releasing the modifiers no longer pastes, typing is ignored by the engine
        assert!(acts(&mut e, Event::up(Key::Mod(Mod::Super)), &c).is_empty());
        let o = e.handle(Event::down(Key::Other), &c);
        assert!(o.actions.is_empty() && !o.consume);
        assert!(e.is_open() && e.is_searching());
        e.close();
        assert!(!e.is_open() && !e.is_searching());
    }

    #[test]
    fn empty_history_opens_nothing() {
        let c = ctx(0);
        let mut e = engine();
        hold(&mut e, &c);
        let o = e.handle(Event::down(Key::Trigger), &c);
        assert!(o.actions.is_empty() && o.consume);
        assert!(!e.is_open());
        assert!(e.open_detached(&c, false).is_empty());
    }

    #[test]
    fn paste_on_release_off_only_copies() {
        let c = Ctx { paste_on_release: false, ..ctx(3) };
        let mut e = engine();
        hold(&mut e, &c);
        acts(&mut e, Event::down(Key::Trigger), &c);
        assert_eq!(
            acts(&mut e, Event::up(Key::Mod(Mod::Ctrl)), &c),
            vec![Action::Commit { index: 0, paste: false }]
        );
    }

    #[test]
    fn detached_open_waits_for_enter() {
        let c = ctx(4);
        let mut e = engine();
        assert_eq!(e.open_detached(&c, false), vec![Action::Open { index: 0 }]);
        assert_eq!(acts(&mut e, Event::down(Key::Down), &c), vec![Action::Move { index: 1, delta: 1 }]);
        assert_eq!(acts(&mut e, Event::down(Key::Enter), &c), vec![Action::Commit { index: 1, paste: true }]);
        let mut e = engine();
        assert_eq!(e.open_detached(&c, true), vec![Action::Open { index: 0 }, Action::EnterSearch]);
    }
}
