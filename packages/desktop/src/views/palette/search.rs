//! What the palette lists for a query, without UI: a port of the web's `palette/palette-model.ts`. Every term
//! of the query has to be somewhere in one of an item's texts, whatever its case. Transcripts and paths aren't
//! searched.

use std::cmp::Reverse;
use std::sync::Arc;

use pi_code_client::overview::{Folder, FolderKind, Listed, Overview};

use crate::commands::{COMMANDS, Command, Listing};

/// The conversations shown without a query.
pub const RECENT: usize = 8;
pub const MAX_CONVERSATIONS: usize = 50;
pub const MAX_FOLDERS: usize = 20;

/// The conversations and folders of an overview with their texts in lower case, so that a key doesn't have to
/// make them.
#[derive(Default)]
pub struct Index {
    /// The latest first.
    conversations: Vec<Conversation>,
    /// In the order of the sidebar.
    folders: Vec<(Place, Arc<str>)>,
}

struct Conversation {
    /// With the label of its folder, not of its group.
    listed: Listed,
    title: String,
    folder: Arc<str>,
}

/// A folder to go to.
#[derive(Clone, Debug)]
pub struct Place {
    pub cwd: Arc<str>,
    pub label: Arc<str>,
    pub kind: FolderKind,
    pub missing: bool,
    /// Whether there is a conversation to open or to start in it.
    pub is_openable: bool,
}

impl Place {
    fn new(folder: &Folder) -> Self {
        let latest = folder.rows.first();
        Self {
            cwd: folder.cwd.clone(),
            label: folder.label.clone(),
            kind: folder.kind,
            missing: folder.missing,
            is_openable: latest.map_or(folder.can_start_in(), |row| row.is_openable()),
        }
    }
}

#[derive(Default)]
pub struct Found<'a> {
    pub conversations: Vec<&'a Listed>,
    pub folders: Vec<&'a Place>,
}

impl Index {
    pub fn new(overview: &Overview) -> Self {
        let mut index = Self::default();
        for folder in overview.folders() {
            let lower: Arc<str> = folder.label.to_lowercase().into();
            index.conversations.extend(folder.rows.iter().map(|row| Conversation {
                title: row.title.to_lowercase(),
                folder: lower.clone(),
                listed: Listed { row: row.clone(), folder: folder.label.clone() },
            }));
            // Nothing runs in the folder that holds a repository's checkouts.
            if folder.kind != FolderKind::Container {
                index.folders.push((Place::new(folder), lower));
            }
        }
        index.conversations.sort_by_key(|conversation| Reverse(conversation.listed.row.recency.at));
        index
    }

    /// The conversations that have the query in their title, then those that need their folder's label for it,
    /// each the latest first, and the folders that have it in their label. Without a query, the latest
    /// conversations and no folders.
    pub fn search(&self, query: &str) -> Found<'_> {
        let terms = terms(query);
        let mut found = Found::default();
        if terms.is_empty() {
            let recent = self.conversations.iter().take(RECENT);
            found.conversations.extend(recent.map(|conversation| &conversation.listed));
            return found;
        }
        let mut by_folder = Vec::new();
        for Conversation { listed, title, folder } in &self.conversations {
            if found.conversations.len() == MAX_CONVERSATIONS {
                break;
            }
            if has_all(&terms, &[title]) {
                found.conversations.push(listed);
            } else if by_folder.len() < MAX_CONVERSATIONS && has_all(&terms, &[title, folder]) {
                by_folder.push(listed);
            }
        }
        found.conversations.extend(by_folder);
        found.conversations.truncate(MAX_CONVERSATIONS);
        let folders = self.folders.iter().filter(|(_, label)| has_all(&terms, &[label]));
        found.folders.extend(folders.take(MAX_FOLDERS).map(|(place, _)| place));
        found
    }
}

/// The commands that have the query in their title: all but the palette's own, and the one whose position is the
/// key pressed.
pub fn commands(query: &str) -> impl Iterator<Item = &'static Listing> {
    let terms = terms(query);
    COMMANDS.iter().filter(move |listing| {
        !matches!(listing.command, Command::SearchOrJump | Command::GoToConversation(_))
            && has_all(&terms, &[&listing.title.to_lowercase()])
    })
}

fn terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn has_all(terms: &[String], texts: &[&str]) -> bool {
    terms.iter().all(|term| texts.iter().any(|text| text.contains(term.as_str())))
}

#[cfg(test)]
mod tests;
