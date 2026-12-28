//! What the shortcuts, the palette, the menus and the buttons run: the commands with their titles and keys, and
//! `run`. `keymap.rs` says which keys run them. A port of the web's `keyboard/{commands,shell-commands}`.

use gpui_kit::{App, Entity, Global, WeakEntity, Window};
use pi_code_client::overview::Row;

use crate::store::Store;
use crate::views::{ProjectPicker, has_overlay, palette, settings, shortcuts_help};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    SearchOrJump,
    NewConversation,
    PreviousConversation,
    NextConversation,
    /// To the running conversation at this position of `Overview::running`, from 1 to 9.
    GoToConversation(u8),
    /// To the search of the Files tab, in the open conversation.
    OpenFile,
    ToggleReview,
    ToggleSidebar,
    Settings,
    KeyboardShortcuts,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Section {
    Conversations,
    View,
    Help,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Conversations => "Conversations",
            Self::View => "View",
            Self::Help => "Help",
        }
    }
}

/// A command as the help and the palette list it. The one that goes to a conversation stands for its nine
/// positions, so only the help has it.
pub struct Listing {
    pub command: Command,
    pub title: &'static str,
    pub section: Section,
    /// What is pressed after the leader. A command without it has no shortcut: the palette runs it.
    after_leader: Option<&'static str>,
    /// What does the same at once.
    direct: Option<&'static str>,
}

/// The leader as it is shown.
pub const LEADER: &str = "⌘K";

impl Listing {
    /// Its shortcuts, each as the keys to press in turn: `[["⌘K", "P"], ["⌘P"]]`.
    pub fn shortcuts(&self) -> Vec<Vec<&'static str>> {
        let after_leader = self.after_leader.map(|key| vec![LEADER, key]);
        after_leader.into_iter().chain(self.direct.map(|key| vec![key])).collect()
    }

    /// The shortest of them, for where there is room for one. Empty if there is none.
    pub fn shortcut(&self) -> Vec<&'static str> {
        self.shortcuts().pop().unwrap_or_default()
    }
}

const fn listing(
    command: Command,
    title: &'static str,
    section: Section,
    after_leader: Option<&'static str>,
    direct: Option<&'static str>,
) -> Listing {
    Listing { command, title, section, after_leader, direct }
}

pub static COMMANDS: [Listing; 10] = {
    use Command::*;
    use Section::*;
    [
        listing(SearchOrJump, "Search or jump", Conversations, Some("P"), Some("⌘P")),
        listing(NewConversation, "New conversation", Conversations, Some("C"), None),
        listing(PreviousConversation, "Previous conversation", Conversations, Some("["), None),
        listing(NextConversation, "Next conversation", Conversations, Some("]"), None),
        listing(GoToConversation(1), "Go to conversation 1–9", Conversations, Some("1–9"), Some("⌘1–9")),
        listing(OpenFile, "Open file", View, None, None),
        listing(ToggleSidebar, "Toggle sidebar", View, Some("B"), Some("⌘B")),
        listing(ToggleReview, "Toggle review", View, Some("R"), Some("⌘R")),
        listing(Settings, "Settings", View, Some("S"), Some("⌘,")),
        listing(KeyboardShortcuts, "Keyboard shortcuts", Help, Some("H"), None),
    ]
};

/// The store that the commands are about.
struct Target(WeakEntity<Store>);

impl Global for Target {}

/// Has the commands act on this store.
pub fn init(store: &Entity<Store>, cx: &mut App) {
    cx.set_global(Target(store.downgrade()));
}

fn store(cx: &App) -> Option<Entity<Store>> {
    cx.try_global::<Target>()?.0.upgrade()
}

/// Whether the command would do something. One that wouldn't can be run all the same.
pub fn is_available(command: Command, cx: &App) -> bool {
    store(cx).is_some_and(|store| {
        let store = store.read(cx);
        match command {
            Command::PreviousConversation => neighbour(store, false).is_some(),
            Command::NextConversation => neighbour(store, true).is_some(),
            Command::GoToConversation(position) => at_position(store, position).is_some(),
            Command::OpenFile | Command::ToggleReview => store.session().is_some(),
            Command::SearchOrJump
            | Command::NewConversation
            | Command::ToggleSidebar
            | Command::Settings
            | Command::KeyboardShortcuts => true,
        }
    })
}

pub fn run(command: Command, window: &mut Window, cx: &mut App) {
    let Some(store) = store(cx) else { return };
    let conversation = match command {
        Command::SearchOrJump => return palette::toggle(&store, window, cx),
        Command::NewConversation => return ProjectPicker::open(store, window, cx),
        Command::OpenFile => return store.update(cx, |store, cx| store.search_files(cx)),
        Command::ToggleReview => return store.update(cx, |store, cx| store.toggle_review(cx)),
        Command::ToggleSidebar => return store.update(cx, |store, cx| store.toggle_sidebar(cx)),
        Command::Settings => return settings::toggle(&store, window, cx),
        Command::KeyboardShortcuts => return shortcuts_help::toggle(window, cx),
        Command::PreviousConversation => neighbour(store.read(cx), false),
        Command::NextConversation => neighbour(store.read(cx), true),
        Command::GoToConversation(position) => at_position(store.read(cx), position),
    };
    if let Some(agent) = conversation {
        store.update(cx, |store, cx| store.select(agent, cx));
    }
}

/// Runs it from the menu of the app, unless something is open over the window.
pub fn run_from_menu(command: Command, cx: &mut App) {
    // The window is busy while it handles the menu's key.
    cx.defer(move |cx| {
        let Some(window) = cx.windows().into_iter().next() else { return };
        let _ = window.update(cx, |_, window, cx| {
            if !has_overlay(window, cx) {
                run(command, window, cx);
            }
        });
    });
}

/// The row's agent, if it runs and isn't on its way out.
fn agent<'a>(store: &Store, row: &'a Row) -> Option<&'a str> {
    let agent = row.agent.as_ref().filter(|agent| agent.live && !store.is_leaving(row));
    agent.map(|agent| &*agent.id)
}

/// The running conversation before or after the open one in its folder, in the order of the sidebar and around
/// its ends. From one that doesn't run it is the last or the first.
fn neighbour(store: &Store, forward: bool) -> Option<String> {
    let open = store.open_agent()?;
    let overview = store.overview();
    let running: Vec<&str> =
        overview.folder(&open.cwd)?.rows.iter().filter_map(|row| agent(store, row)).collect();
    let last = running.len().checked_sub(1)?;
    let next = match running.iter().position(|id| *id == open.id) {
        Some(at) if forward => {
            if at == last {
                0
            } else {
                at + 1
            }
        }
        Some(at) => at.checked_sub(1).unwrap_or(last),
        None if forward => 0,
        None => last,
    };
    Some(running[next]).filter(|id| *id != open.id).map(str::to_owned)
}

fn at_position(store: &Store, position: u8) -> Option<String> {
    let overview = store.overview();
    let row = &overview.running.get(usize::from(position).checked_sub(1)?)?.row;
    agent(store, row).map(str::to_owned)
}
