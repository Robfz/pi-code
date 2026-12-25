//! The images of messages, tool results and Markdown. Their pixels exist only while something in sight
//! shows them, at the size it does: they are decoded in the background when it comes into sight, and
//! dropped once it is out of it.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex, spinner::Spinner};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use image::imageops::FilterType;
use pi_code_client::protocol::Content;

use super::look::{Look, META, SMALL_ICON};
use super::step_line::hoverable;
use crate::attachments::{decode, image_size, render_image};
use crate::macos;
use crate::tools::Body;

/// The edge of an image in a message.
const THUMBNAIL: Pixels = px(80.);
/// The largest an image in Markdown is.
const MAX_IN_TEXT: Size<Pixels> = size(px(656.), px(384.));
/// Around an image opened over the window.
const MARGIN: Pixels = px(48.);
/// A larger download isn't shown, in bytes.
const MAX_DOWNLOAD: usize = 20 << 20;

const RADIUS: Pixels = px(12.);

/// How an image fits in its place.
#[derive(Clone, Copy)]
enum Fit {
    /// Whole, no larger than this.
    Within(Size<Pixels>),
    /// The middle of it, as large as this.
    Cover(Size<Pixels>),
}

struct Picture {
    /// The file's.
    bytes: Arc<[u8]>,
    size: Size<Pixels>,
    /// None until they are decoded, and when they can't be.
    pixels: Option<Arc<RenderImage>>,
}

impl Picture {
    /// None when it isn't an image that can be read. Its size is known from the start, so the row
    /// keeps its height when the pixels come.
    fn new(bytes: &Arc<[u8]>, fit: Fit, window: &Window, cx: &mut App) -> Option<Entity<Self>> {
        let bytes = bytes.clone();
        let (width, height) = image_size(&bytes)?;
        let size = match fit {
            Fit::Within(max) => {
                let shown = 1f32.min(max.width / px(width as f32)).min(max.height / px(height as f32));
                size(px(width as f32 * shown), px(height as f32 * shown))
            }
            Fit::Cover(size) => size,
        };
        let file = bytes.clone();
        let scale_factor = window.scale_factor();
        let [width, height] = [size.width, size.height].map(|edge| (f32::from(edge) * scale_factor) as u32);
        let (width, height) = (width.max(1), height.max(1));
        let decoded = cx.background_executor().spawn(async move {
            let image = decode(&file).ok()?;
            let is_larger = image.width() > width && image.height() > height;
            Some(render_image(match fit {
                Fit::Cover(_) => image.resize_to_fill(width, height, FilterType::Triangle),
                Fit::Within(_) if is_larger => image.resize(width, height, FilterType::Triangle),
                Fit::Within(_) => image,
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
            Self { bytes, size, pixels: None }
        }))
    }
}

impl Render for Picture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(self.size.width)
            .max_w_full()
            .aspect_ratio(self.size.width / self.size.height)
            .rounded(RADIUS)
            .bg(Look::of(cx).fill)
            .children(self.pixels.clone().map(|pixels| img(pixels).size_full().rounded(RADIUS)))
    }
}

/// A picture that opens larger on a click.
fn opening(name: SharedString, picture: &Entity<Picture>) -> AnyElement {
    let shown = picture.clone();
    div()
        .id(name.clone())
        .role(Role::Button)
        .aria_label(name)
        .test_support()
        .max_w_full()
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let bytes = shown.read(cx).bytes.clone();
            open(&bytes, window, cx);
        })
        .child(picture.clone())
        .into_any_element()
}

/// Shows an image over the window, until a click or Escape.
fn open(bytes: &Arc<[u8]>, window: &mut Window, cx: &mut App) {
    let room = window.viewport_size() - size(MARGIN * 2., MARGIN * 2.);
    let Some(picture) = Picture::new(bytes, Fit::Within(room), window, cx) else { return };
    let width = picture.read(cx).size.width;
    window.open_dialog(cx, move |dialog, _, _| {
        let close = |_: &ClickEvent, window: &mut Window, cx: &mut App| window.close_dialog(cx);
        let image = div()
            .id("opened-image")
            .role(Role::Image)
            .aria_label("Image")
            .test_support()
            .on_click(close)
            .child(picture.clone());
        dialog.centered().close_button(false).w(width).p_0().border_0().bg(transparent_black()).child(image)
    });
}

fn unreadable(cx: &App) -> AnyElement {
    div().text_color(Look::of(cx).muted).child("An image that can't be shown").into_any_element()
}

fn pictures(body: &Body, content: &Content, fit: Fit, window: &Window, cx: &mut App) -> Option<Div> {
    let mut pictures = Vec::new();
    for (ix, image) in content.images().enumerate() {
        let picture = body.keep(&format!("image-{ix}"), cx, |cx| Picture::new(&image.bytes, fit, window, cx));
        pictures.push(match &*picture {
            Some(picture) => opening(format!("Image {}", ix + 1).into(), picture),
            None => unreadable(cx),
        });
    }
    (!pictures.is_empty()).then(|| h_flex().flex_wrap().items_start().gap_2().children(pictures))
}

/// The images in `content`, side by side, each at most `max` large. None without any.
pub fn images(
    body: &Body,
    content: &Content,
    max: Size<Pixels>,
    window: &Window,
    cx: &mut App,
) -> Option<Div> {
    pictures(body, content, Fit::Within(max), window, cx)
}

/// The images in `content` as squares, side by side. None without any.
pub fn thumbnails(body: &Body, content: &Content, window: &Window, cx: &mut App) -> Option<Div> {
    pictures(body, content, Fit::Cover(size(THUMBNAIL, THUMBNAIL)), window, cx)
}

/// Where the image of a Markdown text comes from. The text can be anyone's: fetching what it names tells
/// its host who reads it and when, so that takes a click, and never happens for anything but `https:`.
#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    /// It is in the text.
    Data(Arc<[u8]>),
    Remote {
        url: SharedString,
        host: SharedString,
    },
    Blocked,
}

/// The images fetched since the app started, by URL. Each took a click.
#[derive(Default)]
struct Fetched(HashMap<SharedString, Fetch>);

#[derive(Clone)]
enum Fetch {
    Loading,
    Failed,
    Loaded(Arc<[u8]>),
}

impl Global for Fetched {}

/// Fetches the image and draws the windows again, now and when it is there.
fn fetch(url: SharedString, cx: &mut App) {
    cx.default_global::<Fetched>().0.insert(url.clone(), Fetch::Loading);
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let bytes = macos::download(&url, MAX_DOWNLOAD).await;
        cx.update(|cx| {
            let fetched = bytes.map_or(Fetch::Failed, |bytes| Fetch::Loaded(bytes.into()));
            cx.default_global::<Fetched>().0.insert(url, fetched);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// An image in Markdown, or what stands for one that isn't loaded.
pub fn image_in_text(alt: &SharedString, origin: &Origin, window: &mut Window, cx: &mut App) -> AnyElement {
    let name: SharedString = if alt.trim().is_empty() { "Image".into() } else { alt.clone() };
    let fetched = |url| cx.try_global::<Fetched>().and_then(|fetched| fetched.0.get(url)).cloned();
    let bytes = match origin {
        Origin::Data(bytes) => Some(bytes.clone()),
        Origin::Blocked => return stand_in(&name, IconName::ImageOff, None, cx).into_any_element(),
        Origin::Remote { url, host } => match fetched(url) {
            None => {
                let line = stand_in(&name, IconName::Image, Some(format!("{host} · click to load")), cx);
                let url = url.clone();
                return hoverable(line, cx)
                    .test_support()
                    .role(Role::Button)
                    .aria_label(format!("Load image “{name}” from {host}"))
                    .on_click(move |_, _, cx| {
                        // In a link, the image is loaded rather than the link followed.
                        cx.stop_propagation();
                        fetch(url.clone(), cx);
                    })
                    .into_any_element();
            }
            Some(Fetch::Loading) => {
                let line = stand_in(&name, IconName::Image, Some("loading…".into()), cx);
                return line.child(Spinner::new().xsmall()).into_any_element();
            }
            Some(Fetch::Failed) => None,
            Some(Fetch::Loaded(bytes)) => Some(bytes),
        },
    };
    let picture = bytes.and_then(|bytes| {
        let fit = Fit::Within(size(MAX_IN_TEXT.width.min(super::column_width(window)), MAX_IN_TEXT.height));
        let picture =
            window.use_keyed_state("picture", cx, |window, cx| Picture::new(&bytes, fit, window, cx));
        picture.read(cx).clone()
    });
    match picture {
        Some(picture) => opening(name, &picture),
        None => stand_in(&name, IconName::ImageOff, Some("couldn't be loaded".into()), cx).into_any_element(),
    }
}

/// The line in the place of an image.
fn stand_in(name: &SharedString, icon: IconName, note: Option<String>, cx: &App) -> Stateful<Div> {
    let look = Look::of(cx);
    h_flex()
        .id("image")
        .gap_1p5()
        .px_2()
        .py_1()
        .rounded(px(8.))
        .border_1()
        .border_dashed()
        .border_color(look.hairline)
        .text_size(META)
        .line_height(px(16.))
        .text_color(look.muted)
        .child(Icon::new(icon).size(SMALL_ICON))
        .child(div().max_w(px(320.)).truncate().child(name.clone()))
        .when_some(note, |line, note| line.child(div().text_color(look.faint).child(format!("· {note}"))))
}
