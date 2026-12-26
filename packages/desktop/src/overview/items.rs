//! The sidebar as a flat list, for one that draws only what is in sight. An item has a key, which stays its own
//! whatever the list becomes, and is equal to another when it looks the same: comparing two lists says which
//! items came, went or have to be drawn again.

use std::sync::Arc;

use super::{Folder, FolderKind, Group, GroupKind, Listed, Overview, Row, Status};

/// The sections before the groups, whose conversations are in their groups too.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Section {
    NeedsYou,
    Active,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Active => "Active",
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Key {
    Heading(Section),
    Group(GroupKind, Arc<str>),
    /// By its repository and its folder.
    Checkout(Arc<str>, Arc<str>),
    /// By where it is listed, in a section or in its group, and the key of its row.
    Row(Option<Section>, Arc<str>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Heading(Section),
    Group(GroupItem),
    Checkout(CheckoutItem),
    Row(RowItem),
}

/// A folder to start a conversation in.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub cwd: Arc<str>,
    pub label: Arc<str>,
}

/// The label over a group.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupItem {
    pub kind: GroupKind,
    /// What pins and collapses it, and where a repository's worktrees are made.
    pub path: Arc<str>,
    pub label: Arc<str>,
    pub pinned: bool,
    pub collapsed: bool,
    pub can_collapse: bool,
    pub missing: bool,
    /// Of the folder right under the label.
    pub branch: Option<Arc<str>>,
    /// While it is collapsed, what its conversations say.
    pub marks: Vec<Status>,
    /// It is collapsed and has the open conversation.
    pub is_current: bool,
    /// Where its "+" starts a conversation. None where the checkouts have their own, or none can start.
    pub start_in: Option<Place>,
    /// A conversation is being opened or started right under it.
    pub is_opening: bool,
}

/// A checkout of a repository, over its conversations.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckoutItem {
    /// `Group::path` of its repository.
    pub repo: Arc<str>,
    pub cwd: Arc<str>,
    pub name: Arc<str>,
    /// `repository/checkout`.
    pub label: Arc<str>,
    /// Main or a worktree. Only a worktree can be removed.
    pub kind: FolderKind,
    pub missing: bool,
    pub branch: Option<Arc<str>>,
    pub can_start_in: bool,
    pub is_opening: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowItem {
    pub row: Arc<Row>,
    /// The section it is listed in; None in its group.
    pub section: Option<Section>,
    /// The label of its folder, or in a section of its group.
    pub folder: Arc<str>,
    /// How far it is indented: 0 in a section, 1 under a group, 2 under a checkout.
    pub depth: u8,
    /// It is the open conversation.
    pub is_current: bool,
}

impl RowItem {
    /// The line under its title, which says where it is if it isn't in its group.
    pub fn meta(&self) -> super::Meta {
        self.row.meta(self.section.is_some().then_some(&*self.folder))
    }
}

impl Item {
    pub fn key(&self) -> Key {
        match self {
            Self::Heading(section) => Key::Heading(*section),
            Self::Group(group) => Key::Group(group.kind, group.path.clone()),
            Self::Checkout(checkout) => Key::Checkout(checkout.repo.clone(), checkout.cwd.clone()),
            Self::Row(item) => Key::Row(item.section, item.row.key.clone()),
        }
    }
}

impl Overview {
    /// The sidebar's rows, with the conversation of the agent `current` open.
    pub fn items(&self, current: Option<&str>) -> Vec<Item> {
        let is_current = |row: &Row| row.agent.as_ref().is_some_and(|agent| Some(&*agent.id) == current);
        let row = |row: &Arc<Row>, section, folder: &Arc<str>, depth| {
            let is_current = is_current(row);
            Item::Row(RowItem { row: row.clone(), section, folder: folder.clone(), depth, is_current })
        };
        let mut items = Vec::new();
        for (section, rows) in [(Section::NeedsYou, &self.needs_you), (Section::Active, &self.active)] {
            if !rows.is_empty() {
                items.push(Item::Heading(section));
                items.extend(rows.iter().map(|Listed { row: r, folder }| row(r, Some(section), folder, 0)));
            }
        }
        for group in &self.groups {
            let is_nested = group.nests_checkouts();
            let holds_current = group.collapsed && group.rows().any(|row| is_current(row));
            items.push(Item::Group(group_item(group, is_nested, holds_current)));
            if group.collapsed {
                continue;
            }
            for folder in &group.folders {
                let is_checkout = matches!(folder.kind, FolderKind::Main | FolderKind::Worktree);
                let has_label = is_nested && is_checkout;
                if has_label {
                    items.push(Item::Checkout(checkout_item(group, folder)));
                }
                let (label, depth) = if has_label { (&folder.label, 2) } else { (&group.label, 1) };
                items.extend(folder.rows.iter().map(|r| row(r, None, label, depth)));
            }
        }
        items
    }
}

fn group_item(group: &Group, is_nested: bool, is_current: bool) -> GroupItem {
    // The folder whose conversations are right under the label.
    let folder = match group.kind {
        GroupKind::Folder => group.folders.first(),
        GroupKind::Repository => group.main().filter(|_| !is_nested),
    };
    let missing = group.kind == GroupKind::Folder && folder.is_some_and(|folder| folder.missing);
    let start_in = folder.filter(|folder| folder.can_start_in());
    GroupItem {
        kind: group.kind,
        path: group.path.clone(),
        label: group.label.clone(),
        pinned: group.pinned,
        collapsed: group.collapsed,
        can_collapse: group.can_collapse(),
        missing,
        branch: folder.and_then(|folder| folder.branch.clone()),
        marks: if group.collapsed { group.hidden_marks() } else { Vec::new() },
        is_current,
        start_in: start_in.map(|folder| Place { cwd: folder.cwd.clone(), label: folder.label.clone() }),
        is_opening: folder.is_some_and(|folder| folder.is_opening),
    }
}

fn checkout_item(group: &Group, folder: &Folder) -> CheckoutItem {
    CheckoutItem {
        repo: group.path.clone(),
        cwd: folder.cwd.clone(),
        name: folder.name.clone(),
        label: folder.label.clone(),
        kind: folder.kind,
        missing: folder.missing,
        branch: folder.branch.clone(),
        can_start_in: folder.can_start_in(),
        is_opening: folder.is_opening,
    }
}
