use super::*;
use crate::commands::COMMANDS;

const DEAD: Overlay = Overlay::Other;

/// A press as a window without macOS has it, as `cmd-k`.
fn react(leader: &mut Leader, keys: &'static str, overlay: Overlay) -> Reaction {
    press(leader, keys, None, false, overlay)
}

fn press(
    leader: &mut Leader,
    keys: &'static str,
    physical: Option<(u16, bool)>,
    is_held: bool,
    overlay: Overlay,
) -> Reaction {
    let keystroke = Keystroke::parse(keys).unwrap();
    let physical = physical.map(|(code, shift)| Physical { code, shift });
    leader.press(&Press { keystroke: &keystroke, physical, is_held, is_composing: false }, overlay)
}

/// What the keys do after the leader.
fn after_leader(keys: &'static str, physical: Option<(u16, bool)>, overlay: Overlay) -> Reaction {
    let mut leader = Leader::default();
    assert_eq!(react(&mut leader, "cmd-k", overlay), Reaction::Pending);
    let reaction = press(&mut leader, keys, physical, false, overlay);
    assert!(!leader.is_pending());
    reaction
}

fn notice(key: &str, reason: Reason) -> Reaction {
    Reaction::Notice(Notice { key: key.to_owned().into(), reason })
}

const SECOND: [(&str, Command); 10] = [
    ("p", Command::SearchOrJump),
    ("c", Command::NewConversation),
    ("[", Command::PreviousConversation),
    ("]", Command::NextConversation),
    ("1", Command::GoToConversation(1)),
    ("9", Command::GoToConversation(9)),
    ("r", Command::ToggleReview),
    ("b", Command::ToggleSidebar),
    ("s", Command::Settings),
    ("h", Command::KeyboardShortcuts),
];

#[test]
fn the_key_after_the_leader_counts_with_or_without_command() {
    for (key, command) in SECOND {
        assert_eq!(after_leader(key, None, Overlay::None), Reaction::Run(command), "{key}");
        assert_eq!(
            after_leader(format!("cmd-{key}").leak(), None, Overlay::None),
            Reaction::Run(command),
            "{key}"
        );
    }
}

#[test]
fn some_keys_run_directly_with_command_alone() {
    let mut leader = Leader::default();
    let mut direct = |keys: &'static str| react(&mut leader, keys, Overlay::None);
    assert_eq!(direct("cmd-p"), Reaction::Run(Command::SearchOrJump));
    assert_eq!(direct("cmd-r"), Reaction::Run(Command::ToggleReview));
    assert_eq!(direct("cmd-b"), Reaction::Run(Command::ToggleSidebar));
    assert_eq!(direct("cmd-3"), Reaction::Run(Command::GoToConversation(3)));
    for keys in ["p", "b", "3", "cmd-0", "cmd-c", "cmd-h", "cmd-[", "cmd-]", "cmd-shift-p", "cmd-alt-b"] {
        assert_eq!(direct(keys), Reaction::Pass, "{keys}");
    }
    assert_eq!(direct("ctrl-k"), Reaction::Pass);
    for keys in ["cmd-shift-k", "cmd-alt-k", "ctrl-cmd-k", "k"] {
        assert_eq!(direct(keys), Reaction::Pass, "{keys}");
    }
}

#[test]
fn the_listed_shortcuts_run_what_they_are_listed_for() {
    for listing in &COMMANDS {
        // ⌘, is the menu's.
        for shortcut in listing.shortcuts().into_iter().filter(|shortcut| *shortcut != ["⌘,"]) {
            let mut leader = Leader::default();
            let mut reaction = Reaction::Pass;
            for key in &shortcut {
                // Of a range, the first.
                let key = key.chars().take_while(|c| *c != '–').collect::<String>();
                let keys = key.to_lowercase().replace('⌘', "cmd-").leak();
                reaction = react(&mut leader, keys, Overlay::None);
            }
            assert_eq!(reaction, Reaction::Run(listing.command), "{shortcut:?}");
        }
        assert_eq!(listing.shortcuts().last().cloned().unwrap_or_default(), listing.shortcut());
    }
}

#[test]
fn escape_and_a_key_without_a_command_give_up_the_leader() {
    let cancelled = |closes_palette| Reaction::Cancelled { closes_palette };
    assert_eq!(after_leader("escape", None, Overlay::None), cancelled(false));
    assert_eq!(after_leader("escape", None, Overlay::Palette), cancelled(true));
    assert_eq!(after_leader("escape", None, DEAD), cancelled(false));
    let not_a_command = |keys: &'static str, key: &str| {
        let reaction = after_leader(keys, None, Overlay::None);
        assert_eq!(reaction, notice(key, Reason::NotACommand), "{keys}");
        assert!(reaction.is_swallowed());
    };
    not_a_command("x", "X");
    not_a_command("0", "0");
    not_a_command("space", "Space");
    not_a_command("f1", "F1");
    not_a_command("é", "é");
    // Those that a second key can't have are shown.
    not_a_command("shift-c", "⇧C");
    not_a_command("ctrl-alt-shift-cmd-c", "⌃⌥⇧⌘C");
    not_a_command("alt-1", "⌥1");
}

#[test]
fn a_notice_says_what_was_pressed() {
    let label = |keys, overlay| match after_leader(keys, None, overlay) {
        Reaction::Notice(notice) => notice.label(),
        other => panic!("{other:?}"),
    };
    assert_eq!(label("x", Overlay::None), "⌘K X: not a command");
    assert_eq!(label("c", DEAD), "⌘K C is off while a dialog is open");
}

#[test]
fn nothing_but_the_help_runs_under_a_dialog() {
    for (key, command) in SECOND {
        let expected = match command {
            Command::KeyboardShortcuts => Reaction::Run(command),
            _ => notice(&key.to_uppercase(), Reason::Off),
        };
        assert_eq!(after_leader(key, None, DEAD), expected);
        // The palette's own keys close it.
        let expected = match command {
            Command::SearchOrJump => Reaction::Run(command),
            _ => expected,
        };
        assert_eq!(after_leader(key, None, Overlay::Palette), expected);
    }
    assert_eq!(after_leader("x", None, DEAD), notice("X", Reason::NotACommand));

    let mut leader = Leader::default();
    for keys in ["cmd-p", "cmd-b", "cmd-1"] {
        assert_eq!(react(&mut leader, keys, DEAD), Reaction::Pass, "{keys}");
    }
    assert_eq!(react(&mut leader, "cmd-b", Overlay::Palette), Reaction::Pass);
    assert_eq!(react(&mut leader, "cmd-p", Overlay::Palette), Reaction::Run(Command::SearchOrJump));
}

#[test]
fn a_held_key_acts_once() {
    let mut leader = Leader::default();
    let held = |leader: &mut Leader, keys: &'static str| press(leader, keys, None, true, Overlay::None);
    // The leader, and the key after it.
    react(&mut leader, "cmd-k", Overlay::None);
    assert_eq!(held(&mut leader, "cmd-k"), Reaction::Swallow);
    assert!(leader.is_pending());
    assert_eq!(react(&mut leader, "[", Overlay::None), Reaction::Run(Command::PreviousConversation));
    assert_eq!(held(&mut leader, "["), Reaction::Swallow);
    // A modifier let go in between, as ⌘, is no key.
    assert_eq!(react(&mut leader, "shift", Overlay::None), Reaction::Pass);
    assert_eq!(held(&mut leader, "["), Reaction::Swallow);
    // Another key is typed, also held.
    assert_eq!(held(&mut leader, "a"), Reaction::Pass);
    assert_eq!(held(&mut leader, "["), Reaction::Pass);
    // One that gave it up doesn't close a dialog when it repeats.
    react(&mut leader, "cmd-k", Overlay::None);
    react(&mut leader, "escape", Overlay::None);
    assert_eq!(held(&mut leader, "escape"), Reaction::Swallow);
    assert_eq!(react(&mut leader, "escape", Overlay::None), Reaction::Pass);
    // A direct one.
    assert_eq!(react(&mut leader, "cmd-p", Overlay::None), Reaction::Run(Command::SearchOrJump));
    assert_eq!(held(&mut leader, "cmd-p"), Reaction::Swallow);
    assert_eq!(press(&mut leader, "cmd-p", None, true, Overlay::Palette), Reaction::Swallow);
}

#[test]
fn a_modifier_alone_leaves_the_leader_as_it_is() {
    let mut leader = Leader::default();
    react(&mut leader, "cmd-k", Overlay::None);
    for key in ["shift", "control", "alt", "platform", "function"] {
        let keystroke = Keystroke { key: key.into(), ..Default::default() };
        let alone = Press { keystroke: &keystroke, physical: None, is_held: false, is_composing: false };
        assert_eq!(leader.press(&alone, Overlay::None), Reaction::Pass);
        assert!(leader.is_pending());
    }
}

#[test]
fn an_input_method_keeps_its_keys() {
    let mut leader = Leader::default();
    let keystroke = Keystroke::parse("cmd-k").unwrap();
    let composing = Press { keystroke: &keystroke, physical: None, is_held: false, is_composing: true };
    assert_eq!(leader.press(&composing, Overlay::None), Reaction::Pass);
    react(&mut leader, "cmd-k", Overlay::None);
    let ended = leader.press(&composing, Overlay::None);
    assert_eq!(ended, Reaction::Dropped);
    assert!(!ended.is_swallowed() && !leader.is_pending());
}

#[test]
fn a_window_that_isnt_active_any_more_gives_up_the_leader() {
    let mut leader = Leader::default();
    assert_eq!(leader.blur(), Reaction::Pass);
    react(&mut leader, "cmd-k", Overlay::None);
    assert_eq!(leader.blur(), Reaction::Dropped);
    assert_eq!(react(&mut leader, "c", Overlay::None), Reaction::Pass);
}

#[test]
fn digits_and_brackets_go_by_their_place() {
    let run = |keys: &'static str, code, shift| after_leader(keys, Some((code, shift)), Overlay::None);
    let go_to = |position| Reaction::Run(Command::GoToConversation(position));
    let (previous, next) =
        (Reaction::Run(Command::PreviousConversation), Reaction::Run(Command::NextConversation));
    // AZERTY types these with the digits.
    assert_eq!((run("&", 18, false), run("ç", 25, false)), (go_to(1), go_to(9)));
    // With Shift, the digits themselves, and gpui says nothing of the Shift.
    assert_eq!(run("1", 18, true), notice("⇧1", Reason::NotACommand));
    // German has ü and + where the brackets are, and Dvorak / and =.
    assert_eq!((run("ü", 33, false), run("+", 30, false)), (previous.clone(), next.clone()));
    assert_eq!((run("/", 33, false), run("=", 30, false)), (previous, next));
    assert_eq!(run("{", 33, true), notice("⇧[", Reason::NotACommand));
    let direct = press(&mut Leader::default(), "cmd-é", Some((19, false)), false, Overlay::None);
    assert_eq!(direct, go_to(2));
    // The digits of the number pad are other keys.
    assert_eq!(run("1", 83, false), notice("1", Reason::NotACommand));
}

#[test]
fn letters_follow_the_layout() {
    let run = |keys: &'static str, code| after_leader(keys, Some((code, false)), Overlay::None);
    // Dvorak has its C on the I.
    assert_eq!(run("c", 34), Reaction::Run(Command::NewConversation));
    assert_eq!(run("j", 8), notice("J", Reason::NotACommand));
    // A letter that isn't Latin goes by its place. gpui gives the Latin one of most layouts by itself.
    assert_eq!(run("с", 8), Reaction::Run(Command::NewConversation));
    assert_eq!(run("ψ", 8), Reaction::Run(Command::NewConversation));
    let leader = press(&mut Leader::default(), "cmd-л", Some((40, false)), false, Overlay::None);
    assert_eq!(leader, Reaction::Pending);
    // Not a mark in the place of a letter: AZERTY has a comma on the M.
    assert_eq!(run(",", 46), notice(",", Reason::NotACommand));
    // Without its place it is no key of ours.
    assert_eq!(after_leader("с", None, Overlay::None), notice("с", Reason::NotACommand));
}

#[test]
fn the_places_are_those_of_a_us_keyboard() {
    // `kVK_ANSI_1` and so on, of Carbon's `Events.h`.
    let digits = [18, 19, 20, 21, 23, 22, 26, 28, 25];
    let letters =
        [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
    let places = digits.into_iter().zip('1'..='9').chain(letters.into_iter().zip('a'..='z'));
    for (code, key) in places.chain([(33, '['), (30, ']')]) {
        assert_eq!(on_us_keyboard(code), Some(key));
    }
    assert_eq!((0..=u16::MAX).filter_map(on_us_keyboard).count(), 9 + 26 + 2);
}
