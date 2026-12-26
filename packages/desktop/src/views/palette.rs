//! The palette, "Search or jump": finds conversations, folders and commands (`search`), and opens or runs one.
//!
//! What is picked is a conversation, a folder or a command, never a place in the list: the conversations can
//! change while it is open. The highlight stays on its item, and is gone with it, so that Enter doesn't open
//! what came in its place.

mod search;

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, IndexPath, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::overview::{FolderKind, Listed};

use self::search::{Index, Place};
use super::clock::now_ms;
use super::conversation_row::{meta_line, status_mark};
use super::keyboard::OnlyDialog;
use super::shortcuts_help::keys;
use crate::commands::{self, Listing};
use crate::format::relative_time;
use crate::store::{OverviewChanged, Store};
use crate::visible::visible;

const TITLE: &str = "Search or jump";
const WIDTH: Pixels = px(576.);
/// The most that the list takes, also of the window's height.
const MAX_HEIGHT: Pixels = px(416.);
const MAX_SHARE: f32 = 0.6;

pub struct Palette {
    store: Entity<Store>,
    command: Entity<CommandState>,
    index: Index,
    /// What the query finds.
    items: Rc<Items>,
    /// What the kit has, whose highlight is a place in it.
    shown: Rc<Items>,
    /// The highlight goes to the first item, as for another query.
    from_top: bool,
}

/// Groups of items under their titles.
#[derive(Default)]
struct Items(Vec<(&'static str, Vec<Item>)>);

struct Item {
    what: What,
    enabled: bool,
}

#[derive(Clone)]
enum What {
    Conversation(Listed),
    Folder(Place),
    Command(&'static Listing),
}

impl What {
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Conversation(Listed { row, .. }), Self::Conversation(Listed { row: other, .. })) => {
                // One that is closed or opened goes by another key.
                row.key == other.key || row.session_file.is_some() && row.session_file == other.session_file
            }
            (Self::Folder(place), Self::Folder(other)) => place.cwd == other.cwd,
            (Self::Command(listing), Self::Command(other)) => listing.command == other.command,
            _ => false,
        }
    }
}

impl Items {
    fn at(&self, ix: IndexPath) -> Option<&Item> {
        self.0.get(ix.section)?.1.get(ix.row)
    }

    fn position(&self, is_it: impl Fn(&Item) -> bool) -> Option<IndexPath> {
        self.0.iter().enumerate().find_map(|(section, (_, items))| {
            Some(IndexPath::new(items.iter().position(&is_it)?).section(section))
        })
    }

    fn first(&self) -> Option<IndexPath> {
        self.position(|item| item.enabled)
    }
}

/// Opens the palette, or closes it.
pub fn toggle(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let focus = Cell::new(true);
    OnlyDialog::toggle(
        window,
        cx,
        |window, cx| cx.new(|cx| Palette::new(store.clone(), window, cx)),
        move |dialog, palette, window, cx| {
            if focus.replace(false) {
                palette.read(cx).command.focus_handle(cx).focus(window, cx);
            }
            // The list scrolls to its edge.
            dialog.title(TITLE).w(WIDTH).pb_0().child(palette.clone())
        },
    );
}

/// Closes the palette, then does what the item is for.
fn pick(what: &What, store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    OnlyDialog::<Palette>::close(window, cx);
    match what {
        What::Conversation(listed) => store.update(cx, |store, cx| store.open_row(&listed.row, cx)),
        What::Folder(place) => store.update(cx, |store, cx| store.open_folder(&place.cwd, cx)),
        What::Command(listing) => commands::run(listing.command, window, cx),
    }
}

impl Palette {
    fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&store, |this, _, _: &OverviewChanged, cx| {
            this.index = Index::new(&this.store.read(cx).overview());
            this.find(cx);
        })
        .detach();
        let mut palette = Self {
            index: Index::new(&store.read(cx).overview()),
            store,
            command: cx.new(|cx| CommandState::new(window, cx)),
            items: Rc::default(),
            shown: Rc::default(),
            from_top: true,
        };
        palette.find(cx);
        palette
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        let query = self.command.read(cx).query(cx);
        let store = self.store.read(cx);
        // One thing is opened at a time.
        let can_open = store.opening().is_none();
        let found = self.index.search(&query);
        let conversations = found.conversations.into_iter().map(|listed| Item {
            enabled: can_open && listed.row.is_openable() && !store.is_leaving(&listed.row),
            what: What::Conversation(listed.clone()),
        });
        let folders = found.folders.into_iter().map(|place| Item {
            enabled: can_open && place.is_openable && !store.is_latest_leaving(&place.cwd),
            what: What::Folder(place.clone()),
        });
        let commands = search::commands(&query).map(|listing| Item {
            enabled: commands::is_available(listing.command, cx),
            what: What::Command(listing),
        });
        let groups = [
            ("Conversations", conversations.collect::<Vec<_>>()),
            ("Folders", folders.collect()),
            ("Commands", commands.collect()),
        ];
        self.items = Rc::new(Items(groups.into_iter().filter(|(_, items)| !items.is_empty()).collect()));
        cx.notify();
    }

    /// Where the highlight is to be in `items`, which take the place of `shown`.
    fn highlight(&self, cx: &App) -> Option<IndexPath> {
        // Where nothing could be highlighted, nothing was left behind.
        if self.from_top || self.shown.first().is_none() {
            return self.items.first();
        }
        let highlighted = self.shown.at(self.command.read(cx).selected_index()?)?;
        self.items.position(|item| item.enabled && item.what.is_same(&highlighted.what))
    }
}

/// How an item looks, and its name.
fn draw(what: &What) -> CommandItem {
    match what {
        What::Conversation(Listed { row, folder }) => {
            let (row, title) = (row.clone(), visible(row.title.clone()));
            let meta = row.meta(Some(folder));
            let label = format!("{title}, {}, {}", visible(meta.rest.clone()), row.status.label());
            CommandItem::new().label(label).child(move |_, cx| {
                let muted = cx.theme().muted_foreground;
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(status_mark(row.status, cx))
                    .child(div().flex_1().min_w_0().truncate().child(title.clone()))
                    .child(
                        meta_line(meta.clone(), row.status, cx)
                            .max_w(relative(0.45))
                            .flex_none()
                            .text_xs()
                            .text_color(muted),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(muted)
                            .child(relative_time(row.recency.at, now_ms())),
                    )
            })
        }
        What::Folder(place) => {
            let (label, missing) = (visible(place.label.clone()), place.missing);
            let icon = if place.kind == FolderKind::Plain { IconName::Folder } else { IconName::GitFork };
            let name = if missing { format!("{label}, missing").into() } else { label.clone() };
            CommandItem::new().label(name).child(move |_, cx| {
                let muted = cx.theme().muted_foreground;
                let icon = Icon::new(icon).small().text_color(muted);
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(h_flex().size_4().flex_none().justify_center().child(icon))
                    .child(div().min_w_0().truncate().child(label.clone()))
                    .when(missing, |row| {
                        row.child(div().flex_none().text_xs().italic().text_color(muted).child("missing"))
                    })
            })
        }
        What::Command(listing) => {
            let listing: &'static Listing = listing;
            CommandItem::new().label(listing.title).child(move |_, _| {
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().flex_1().min_w_0().truncate().child(listing.title))
                    .child(keys(&listing.shortcut()))
            })
        }
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_other = self.from_top || !Rc::ptr_eq(&self.items, &self.shown);
        let highlight = self.highlight(cx);
        self.shown = self.items.clone();
        self.from_top = false;

        let palette = cx.weak_entity();
        let groups = self.items.0.iter().map(|(title, items)| {
            let items = items.iter().map(|item| draw(&item.what).disabled(!item.enabled));
            CommandGroup::new().label(*title).items(items)
        });
        let (items, store) = (self.items.clone(), self.store.clone());
        let mut command = Command::new(&self.command)
            .filterable(false)
            .bordered(false)
            .max_h(MAX_HEIGHT.min(window.viewport_size().height * MAX_SHARE))
            .placeholder("Conversations, folders and commands")
            .aria_label(TITLE)
            .empty(|_, _, cx| {
                div()
                    .py_6()
                    .text_center()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("No matches.")
            })
            .on_query(move |_, _, cx| {
                let _ = palette.update(cx, |palette, cx| {
                    palette.from_top = true;
                    palette.find(cx);
                });
            })
            .on_confirm(move |ix, window, cx| {
                if let Some(item) = items.at(ix) {
                    pick(&item.what, &store, window, cx);
                }
            });
        for group in groups {
            command = command.group(group);
        }
        // Gives the kit the items, of which it keeps the place of the highlight, and not what was there.
        let command = RenderOnce::render(command, window, cx).into_any_element();
        if is_other {
            self.command.update(cx, |command, cx| command.set_selected_index(highlight, window, cx));
        }
        // The kit's own first clears a query.
        div()
            .capture_action(|_: &Cancel, window, cx| {
                OnlyDialog::<Palette>::close(window, cx);
                cx.stop_propagation();
            })
            .child(command)
    }
}
