//! The Tree tab: the branches of the conversation's session, to go to an entry or to fork from it.

use gpui_kit::assets::IconName;
use gpui_kit::*;

use super::TabView;
use super::states::EmptyState;
use crate::store::Store;

pub struct Tree {}

impl Tree {
    pub fn new(_store: Entity<Store>, _agent: String, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {}
    }
}

impl TabView for Tree {
    /// What it shows is in the store: `TranscriptChanged` says when that is another tree.
    fn reload(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn is_busy(&self) -> bool {
        false
    }
}

impl Render for Tree {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        EmptyState::new(IconName::ListTree, "The session's tree isn't shown here yet")
    }
}
