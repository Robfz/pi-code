//! Which keys run the commands: ⌘K, the leader, and then a key, or a few directly. A port of the web's
//! `keyboard/{keymap,keyboard-provider}` as it is in its own window on macOS (`docs/design/10-keyboard.md`,
//! "Leader", "Matching" and "When shortcuts are off"), as a state machine without UI: `Leader::press` takes
//! every key the window gets, before anything else does, and says what becomes of it.
//!
//! gpui's `Keystroke` has the character that a key types, not the key. For letters that is what is wanted: it
//! gives the Latin one of a layout that has others, as Russian or Greek. The digits and brackets are meant by
//! their place, as AZERTY types `&` with the 1 and German `ü` with the `[`, and a Shift that made another
//! character is left out of its modifiers. So `Press::physical` has what macOS says of the key
//! (`macos::pressed_key`). Without it, a digit or a bracket goes by the character.

use gpui_kit::{Keystroke, SharedString};

use crate::commands::{Command, LEADER};
use crate::visible::visible;

/// The key itself, whatever it types.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Physical {
    /// macOS's virtual key code: a place on the keyboard.
    pub code: u16,
    pub shift: bool,
}

pub struct Press<'a> {
    pub keystroke: &'a Keystroke,
    pub physical: Option<Physical>,
    /// It repeats, as the key is held down.
    pub is_held: bool,
    /// An input method is composing, and the key is its own.
    pub is_composing: bool,
}

/// What is open over the window: a dialog, a popover or a menu. What an extension asks in the dock isn't, nor
/// are the completions of the composer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Overlay {
    None,
    /// The palette, with nothing over it.
    Palette,
    Other,
}

/// What becomes of a key. All but `Pass` and `Dropped` keep it from the rest of the window.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reaction {
    /// It isn't for the shortcuts.
    Pass,
    /// It isn't for them, and ends the leader: its sign goes.
    Dropped,
    /// Nothing more comes of it.
    Swallow,
    /// The leader was pressed: a sign says so until the next key.
    Pending,
    /// The leader was given up, and its sign goes. An open palette, with nothing over it, closes.
    Cancelled { closes_palette: bool },
    /// The sign of the leader goes, if there is one, and the command runs.
    Run(Command),
    /// The sign of the leader gives way to a notice for a moment.
    Notice(Notice),
}

impl Reaction {
    pub fn is_swallowed(&self) -> bool {
        !matches!(self, Self::Pass | Self::Dropped)
    }
}

/// Why the key after the leader did nothing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Notice {
    /// The key as it is shown.
    pub key: SharedString,
    pub reason: Reason,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reason {
    NotACommand,
    /// Something is open over the window.
    Off,
}

impl Notice {
    /// What follows the keys: `⌘K X: not a command`.
    pub fn text(&self) -> &'static str {
        match self.reason {
            Reason::NotACommand => ": not a command",
            Reason::Off => " is off while a dialog is open",
        }
    }

    pub fn label(&self) -> String {
        format!("{LEADER} {}{}", self.key, self.text())
    }
}

/// Which key it is, to know its repeats.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Identity {
    Code(u16),
    Key(String),
}

#[derive(Default)]
pub struct Leader {
    is_pending: bool,
    /// The last key after the leader, whose repeats are swallowed too: a held ⌘K [ doesn't type.
    taken: Option<Identity>,
}

impl Leader {
    #[cfg(test)]
    pub fn is_pending(&self) -> bool {
        self.is_pending
    }

    /// The window isn't active any more.
    pub fn blur(&mut self) -> Reaction {
        self.taken = None;
        if std::mem::take(&mut self.is_pending) { Reaction::Dropped } else { Reaction::Pass }
    }

    pub fn press(&mut self, press: &Press, overlay: Overlay) -> Reaction {
        if press.is_composing {
            return self.blur();
        }
        if press.is_modifier() {
            return Reaction::Pass;
        }
        let identity = press.identity();
        if self.taken.take().is_some_and(|taken| press.is_held && taken == identity) {
            self.taken = Some(identity);
            return Reaction::Swallow;
        }
        if self.is_pending { self.follow(press, identity, overlay) } else { self.begin(press, overlay) }
    }

    /// Takes a key that doesn't follow the leader.
    fn begin(&mut self, press: &Press, overlay: Overlay) -> Reaction {
        if press.is_leader() {
            self.is_pending = true;
            return Reaction::Pending;
        }
        let command = press.key().filter(|_| press.has_command_only()).and_then(direct);
        let Some(command) = command else { return Reaction::Pass };
        let is_off = match overlay {
            Overlay::None => false,
            // Its own key closes it.
            Overlay::Palette => command != Command::SearchOrJump,
            Overlay::Other => true,
        };
        match (is_off, press.is_held) {
            (true, _) => Reaction::Pass,
            // Held, it acts once.
            (false, true) => Reaction::Swallow,
            (false, false) => Reaction::Run(command),
        }
    }

    /// Takes the key after the leader.
    fn follow(&mut self, press: &Press, identity: Identity, overlay: Overlay) -> Reaction {
        if press.is_held && press.is_leader() {
            return Reaction::Swallow;
        }
        self.is_pending = false;
        self.taken = Some(identity);
        if press.keystroke.key == "escape" {
            return Reaction::Cancelled { closes_palette: overlay == Overlay::Palette };
        }
        let command = press.key().filter(|_| press.is_plain() || press.has_command_only()).and_then(second);
        let is_live = match command {
            Some(Command::KeyboardShortcuts) => true,
            Some(Command::SearchOrJump) => overlay != Overlay::Other,
            _ => overlay == Overlay::None,
        };
        let reason = match command {
            Some(command) if is_live => return Reaction::Run(command),
            Some(_) => Reason::Off,
            None => Reason::NotACommand,
        };
        Reaction::Notice(Notice { key: press.label(), reason })
    }
}

fn position(key: char) -> Option<Command> {
    let digit = key.to_digit(10).filter(|digit| *digit > 0)?;
    Some(Command::GoToConversation(digit as u8))
}

/// What a key runs after the leader.
fn second(key: char) -> Option<Command> {
    Some(match key {
        'p' => Command::SearchOrJump,
        'c' => Command::NewConversation,
        '[' => Command::PreviousConversation,
        ']' => Command::NextConversation,
        'r' => Command::ToggleReview,
        'b' => Command::ToggleSidebar,
        's' => Command::Settings,
        'h' => Command::KeyboardShortcuts,
        _ => return position(key),
    })
}

/// What a key runs with ⌘ alone. ⌘, is the menu's.
fn direct(key: char) -> Option<Command> {
    match key {
        'p' => Some(Command::SearchOrJump),
        'r' => Some(Command::ToggleReview),
        'b' => Some(Command::ToggleSidebar),
        _ => position(key),
    }
}

/// What a US keyboard types with the keys of the letters, digits and brackets, by macOS's key codes.
fn on_us_keyboard(code: u16) -> Option<char> {
    const KEYS: &[u8] = b"asdfhgzxcv bqweryt123465 97 8 ]ou[ip lj k    nm";
    KEYS.get(usize::from(code)).map(|key| char::from(*key)).filter(|key| *key != ' ')
}

impl Press<'_> {
    fn identity(&self) -> Identity {
        match self.physical {
            Some(Physical { code, .. }) => Identity::Code(code),
            None => Identity::Key(self.keystroke.key.clone()),
        }
    }

    fn shift(&self) -> bool {
        self.keystroke.modifiers.shift || self.physical.is_some_and(|physical| physical.shift)
    }

    /// ⌘ and no other modifier.
    fn has_command_only(&self) -> bool {
        let modifiers = &self.keystroke.modifiers;
        modifiers.platform && !modifiers.control && !modifiers.alt && !self.shift()
    }

    fn is_plain(&self) -> bool {
        let modifiers = &self.keystroke.modifiers;
        !modifiers.platform && !modifiers.control && !modifiers.alt && !self.shift()
    }

    fn is_leader(&self) -> bool {
        self.has_command_only() && self.key() == Some('k')
    }

    /// gpui has a modifier pressed and let go on its own as a key.
    fn is_modifier(&self) -> bool {
        matches!(&*self.keystroke.key, "shift" | "control" | "alt" | "platform" | "function")
    }

    /// The key as the commands name it: a digit or a bracket by its place, and a letter by what it types, else,
    /// when that isn't Latin, by its place.
    fn key(&self) -> Option<char> {
        let mut chars = self.keystroke.key.chars();
        let typed = chars.next().filter(|_| chars.next().is_none());
        let typed_letter = typed.map(|c| c.to_ascii_lowercase()).filter(char::is_ascii_lowercase);
        let Some(Physical { code, .. }) = self.physical else {
            return typed_letter.or(typed.filter(|c| matches!(c, '1'..='9' | '[' | ']')));
        };
        let place = on_us_keyboard(code);
        let is_letter = typed.is_some_and(char::is_alphabetic);
        place
            .filter(char::is_ascii_digit)
            .or(typed_letter)
            .or(place.filter(|c| is_letter || !c.is_ascii_lowercase()))
    }

    /// The key as a notice names it, with the modifiers that keep it from being the command's: `⇧C`.
    fn label(&self) -> SharedString {
        let modifiers = &self.keystroke.modifiers;
        let Some(key) = self.key() else {
            let name = &self.keystroke.key;
            let mut chars = name.chars();
            let first = chars.next().filter(|_| name.len() > 1 && name.is_ascii());
            // The names of keys: `space`, `f1`.
            let name = first.map(|first| first.to_ascii_uppercase().to_string() + chars.as_str());
            return visible(name.unwrap_or_else(|| self.keystroke.key.clone()));
        };
        let mut label = String::new();
        if !self.is_plain() && !self.has_command_only() {
            let held = [
                (modifiers.control, '⌃'),
                (modifiers.alt, '⌥'),
                (self.shift(), '⇧'),
                (modifiers.platform, '⌘'),
            ];
            label.extend(held.iter().filter(|(is_held, _)| *is_held).map(|(_, sign)| sign));
        }
        label.push(key.to_ascii_uppercase());
        label.into()
    }
}

#[cfg(test)]
mod tests;
