//! The area under the transcript: a stack of panels, each in its own module, over the status line.

use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::status::StatusLine;
use crate::store::Store;

pub struct Dock {
    status: Entity<StatusLine>,
}

impl Dock {
    pub fn new(store: &Entity<Store>, cx: &mut Context<Self>) -> Self {
        Self { status: cx.new(|cx| StatusLine::new(store.clone(), cx)) }
    }
}

impl Render for Dock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex().flex_none().child(self.status.clone())
    }
}
