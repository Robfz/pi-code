//! The area under the transcript: a stack of panels, each in its own module, over the status line.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::context_meter::ContextMeter;
use super::model_picker::ModelPicker;
use super::status::StatusLine;
use crate::store::Store;

pub struct Dock {
    context_meter: Entity<ContextMeter>,
    model_picker: Entity<ModelPicker>,
    status: Entity<StatusLine>,
}

impl Dock {
    pub fn new(store: &Entity<Store>, cx: &mut Context<Self>) -> Self {
        Self {
            context_meter: cx.new(|cx| ContextMeter::new(store.clone(), cx)),
            model_picker: cx.new(|cx| ModelPicker::new(store.clone(), cx)),
            status: cx.new(|cx| StatusLine::new(store.clone(), cx)),
        }
    }
}

impl Render for Dock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let controls = h_flex()
            .w_full()
            .max_w(px(820.))
            .min_w_0()
            .justify_between()
            .child(div().flex_none().child(self.context_meter.clone()))
            .child(div().min_w_0().child(self.model_picker.clone()));
        v_flex()
            .flex_none()
            .child(h_flex().w_full().px_6().pb_2().justify_center().child(controls))
            .child(self.status.clone())
    }
}
