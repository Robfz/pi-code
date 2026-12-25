//! The Files tab.

use gpui_kit::assets::IconName;
use gpui_kit::*;

use super::TabView;
use super::states::EmptyState;
use crate::store::Store;

pub struct Files {}

impl Files {
    pub fn new(_store: Entity<Store>, _agent: String, _cx: &mut Context<Self>) -> Self {
        Self {}
    }
}

impl TabView for Files {
    fn reload(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn is_busy(&self) -> bool {
        false
    }
}

impl Render for Files {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(EmptyState::new(IconName::FileSearch, "Files can't be searched yet."))
    }
}
