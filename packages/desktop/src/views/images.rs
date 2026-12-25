//! The images of messages and tool results. Their pixels exist only while a row in sight shows them,
//! at the size it does: they are decoded in the background when it comes into sight, and dropped once
//! it is out of it (`Body::keep`).

use std::sync::Arc;

use gpui_kit::component::h_flex;
use gpui_kit::*;
use image::imageops::FilterType;
use pi_code_client::protocol::Content;
use pi_code_client::tool_result::ImageData;

use super::look::Look;
use crate::attachments::{decode, image_size, render_image};
use crate::tools::Body;

struct Picture {
    size: Size<Pixels>,
    /// None until they are decoded, and when they can't be.
    pixels: Option<Arc<RenderImage>>,
}

impl Picture {
    /// None when it isn't an image that can be read. Its size is known from the start, so the row
    /// keeps its height when the pixels come.
    fn new(image: &ImageData, max: Size<Pixels>, scale_factor: f32, cx: &mut App) -> Option<Entity<Self>> {
        let bytes = image.bytes.clone();
        let (width, height) = image_size(&bytes)?;
        let shown = 1f32.min(max.width / px(width as f32)).min(max.height / px(height as f32));
        let size = size(px(width as f32 * shown), px(height as f32 * shown));
        let [width, height] = [size.width, size.height].map(|edge| (f32::from(edge) * scale_factor) as u32);
        let decoded = cx.background_executor().spawn(async move {
            let image = decode(&bytes).ok()?;
            let is_larger = image.width() > width.max(1) && image.height() > height.max(1);
            Some(render_image(if is_larger {
                image.resize(width, height, FilterType::Triangle)
            } else {
                image
            }))
        });
        Some(cx.new(|cx| {
            cx.spawn(async move |this, cx| {
                let pixels = decoded.await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    #[cfg(test)]
                    super::renders::IMAGES.set(super::renders::IMAGES.get() + usize::from(pixels.is_some()));
                    this.pixels = pixels;
                    cx.notify();
                });
            })
            .detach();
            cx.on_release(|this, cx| {
                if let Some(pixels) = this.pixels.take() {
                    #[cfg(test)]
                    super::renders::IMAGES.set(super::renders::IMAGES.get() - 1);
                    cx.drop_image(pixels, None);
                }
            })
            .detach();
            Self { size, pixels: None }
        }))
    }
}

impl Render for Picture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let radius = px(12.);
        div()
            .id("image")
            .role(Role::Image)
            .aria_label("Image")
            .test_support()
            .w(self.size.width)
            .max_w_full()
            .aspect_ratio(self.size.width / self.size.height)
            .rounded(radius)
            .bg(Look::of(cx).fill)
            .children(self.pixels.clone().map(|pixels| img(pixels).size_full().rounded(radius)))
    }
}

/// The images in `content`, side by side, each at most `max` large. None without any.
pub fn images(
    body: &Body,
    content: &Content,
    max: Size<Pixels>,
    window: &Window,
    cx: &mut App,
) -> Option<Div> {
    let scale_factor = window.scale_factor();
    let mut pictures = Vec::new();
    for (ix, image) in content.images().enumerate() {
        let name = format!("image-{ix}");
        let picture = body.keep(&name, cx, |cx| Picture::new(image, max, scale_factor, cx));
        pictures.push(match &*picture {
            Some(picture) => picture.clone().into_any_element(),
            None => {
                div().text_color(Look::of(cx).muted).child("An image that can't be shown").into_any_element()
            }
        });
    }
    (!pictures.is_empty()).then(|| h_flex().flex_wrap().items_start().gap_2().children(pictures))
}
