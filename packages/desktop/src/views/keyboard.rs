//! The keyboard shortcuts of the window: `keymap::Leader` gets every key before anything else does, and a pill
//! shows that the leader was pressed, or why the key after it did nothing.

use gpui_kit::*;

use crate::store::Store;

pub struct Keyboard {}

impl Keyboard {
    pub fn new(_store: Entity<Store>, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {}
    }
}

impl Render for Keyboard {
    /// Over the window, in a place of its own.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
