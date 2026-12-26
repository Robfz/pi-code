//! The images of messages, tool results and Markdown. Their pixels exist only while something in sight
//! shows them, at the size it does: they are decoded in the background when it comes into sight, and
//! dropped once it is out of it.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use async_channel::{Receiver, Sender};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex, spinner::Spinner};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use image::imageops::FilterType;
use pi_code_client::protocol::Content;

use super::OwnDialog;
use super::look::{Look, META, SMALL_ICON};
use super::step_line::hoverable;
use crate::attachments::{cover, decode, image_size, one_at_a_time, render_image};
use crate::macos;
use crate::tools::Body;
use crate::visible::visible;

/// The edge of an image in a message.
const THUMBNAIL: Pixels = px(80.);
/// The largest an image in Markdown is.
const MAX_IN_TEXT: Size<Pixels> = size(px(656.), px(384.));
/// Around an image opened over the window.
const MARGIN: Pixels = px(48.);
/// A larger download isn't shown, in bytes.
const MAX_DOWNLOAD: usize = 20 << 20;

/// The most that is held of what was fetched, in bytes. Loading what is dropped takes another click.
const MAX_FETCHED: usize = 64 << 20;

const RADIUS: Pixels = px(12.);

const UNREADABLE: &str = "An image that can't be shown";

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
    decoded: Decoded,
    /// Gone with it, so what isn't shown any more isn't decoded.
    _decoding: Task<()>,
}

enum Decoded {
    NotYet,
    Pixels(Arc<RenderImage>),
    /// The file's start is an image's, but not the rest.
    Failed,
}

/// Decodes the images asked for, one after the other.
struct Decoder(Sender<Box<dyn FnOnce() + Send>>);

impl Global for Decoder {}

/// What `decode` returns in its turn, unless nobody waits for it by then.
fn in_turn<T: Send + 'static>(decode: impl FnOnce() -> T + Send + 'static, cx: &mut App) -> Receiver<T> {
    if !cx.has_global::<Decoder>() {
        let (sender, asked) = async_channel::unbounded::<Box<dyn FnOnce() + Send>>();
        let decode_all = async move {
            while let Ok(decode) = asked.recv().await {
                decode();
            }
        };
        cx.background_executor().spawn(decode_all).detach();
        cx.set_global(Decoder(sender));
    }
    let (sender, decoded) = async_channel::bounded(1);
    let job = move || {
        if !sender.is_closed() {
            let _ = sender.try_send(decode());
        }
    };
    let _ = cx.global::<Decoder>().0.try_send(Box::new(job));
    decoded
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
                // A very thin one is a line.
                size(px((width as f32 * shown).max(1.)), px((height as f32 * shown).max(1.)))
            }
            Fit::Cover(size) => size,
        };
        let file = bytes.clone();
        let scale_factor = window.scale_factor();
        let [width, height] = [size.width, size.height].map(|edge| (f32::from(edge) * scale_factor) as u32);
        let (width, height) = (width.max(1), height.max(1));
        let decode = move || {
            let _alone = one_at_a_time();
            let image = decode(&file).ok()?;
            let is_larger = image.width() > width || image.height() > height;
            Some(render_image(match fit {
                Fit::Cover(_) => cover(&image, width, height),
                Fit::Within(_) if is_larger => image.resize(width, height, FilterType::Triangle),
                Fit::Within(_) => image,
            }))
        };
        let decoded = in_turn(decode, cx);
        Some(cx.new(|cx| {
            let decoding = cx.spawn(async move |this, cx| {
                let pixels = decoded.recv().await.ok().flatten();
                let _ = this.update(cx, |this: &mut Self, cx| {
                    #[cfg(test)]
                    super::renders::IMAGES.set(super::renders::IMAGES.get() + usize::from(pixels.is_some()));
                    this.decoded = pixels.map_or(Decoded::Failed, Decoded::Pixels);
                    cx.notify();
                });
            });
            cx.on_release(|this, cx| {
                if let Decoded::Pixels(pixels) = std::mem::replace(&mut this.decoded, Decoded::NotYet) {
                    #[cfg(test)]
                    super::renders::IMAGES.set(super::renders::IMAGES.get() - 1);
                    cx.drop_image(pixels, None);
                }
            })
            .detach();
            Self { bytes, size, decoded: Decoded::NotYet, _decoding: decoding }
        }))
    }
}

impl Render for Picture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let content = match &self.decoded {
            Decoded::NotYet => None,
            Decoded::Pixels(pixels) => {
                Some(img(pixels.clone()).size_full().rounded(RADIUS).into_any_element())
            }
            Decoded::Failed => {
                let icon = Icon::new(IconName::ImageOff).size(SMALL_ICON).flex_none();
                // A small one has no room for words.
                let words = (self.size.width > px(240.)).then(|| div().text_size(META).child(UNREADABLE));
                let line = h_flex().size_full().justify_center().gap_1p5().overflow_hidden();
                let line = line.text_color(look.muted).child(icon).children(words);
                Some(
                    line.id("failed")
                        .role(Role::Label)
                        .aria_label(UNREADABLE)
                        .test_support()
                        .into_any_element(),
                )
            }
        };
        div()
            .w(self.size.width)
            .max_w_full()
            .aspect_ratio(self.size.width / self.size.height)
            .rounded(RADIUS)
            .bg(look.fill)
            .children(content)
    }
}

/// A picture that opens larger on a click.
fn opening(id: SharedString, name: SharedString, picture: &Entity<Picture>) -> AnyElement {
    let shown = picture.clone();
    div()
        .id(id)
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
    let own = OwnDialog::default();
    let opened = own.clone();
    let id = window.open_dialog(cx, move |dialog, _, _| {
        let opened = opened.clone();
        let image = div()
            .id("opened-image")
            .role(Role::Image)
            .aria_label("Image")
            .test_support()
            .on_click(move |_, window, cx| opened.close(window, cx))
            .child(picture.clone());
        dialog.centered().close_button(false).w(width).p_0().border_0().bg(transparent_black()).child(image)
    });
    own.is(id);
}

fn unreadable(cx: &App) -> AnyElement {
    div().text_color(Look::of(cx).muted).child(UNREADABLE).into_any_element()
}

fn pictures(body: &Body, content: &Content, fit: Fit, window: &Window, cx: &mut App) -> Option<Div> {
    let mut pictures = Vec::new();
    for (ix, image) in content.images().enumerate() {
        let picture = body.keep(&format!("image-{ix}"), cx, |cx| Picture::new(&image.bytes, fit, window, cx));
        pictures.push(match &*picture {
            Some(picture) => {
                let name = SharedString::from(format!("Image {}", ix + 1));
                opening(name.clone(), name, picture)
            }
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

/// The images fetched last. Each took a click.
#[derive(Default)]
struct Fetched {
    by_url: HashMap<SharedString, Fetch>,
    /// Those that are held, in the order they came.
    held: VecDeque<SharedString>,
}

#[derive(Clone)]
enum Fetch {
    Loading,
    Failed,
    Loaded(Arc<[u8]>),
}

impl Global for Fetched {}

impl Fetched {
    fn insert(&mut self, url: SharedString, fetch: Fetch) {
        if let Fetch::Loaded(_) = fetch {
            self.held.push_back(url.clone());
        }
        self.by_url.insert(url, fetch);
        let size = |url: &SharedString| match self.by_url.get(url) {
            Some(Fetch::Loaded(bytes)) => bytes.len(),
            _ => 0,
        };
        let mut total: usize = self.held.iter().map(size).sum();
        while total > MAX_FETCHED
            && let Some(oldest) = self.held.pop_front()
        {
            if let Some(Fetch::Loaded(bytes)) = self.by_url.remove(&oldest) {
                total -= bytes.len();
            }
        }
    }
}

/// Runs `then` whenever an image of a text begins to be fetched, came or failed to: it has another height then.
pub fn observe_fetched<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    then: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global_in::<Fetched>(window, then)
}

/// Fetches the image and draws the windows again, now and when it is there.
fn fetch(url: SharedString, cx: &mut App) {
    cx.default_global::<Fetched>().insert(url.clone(), Fetch::Loading);
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let bytes = macos::download(&url, MAX_DOWNLOAD).await;
        cx.update(|cx| {
            let fetched = bytes.map_or(Fetch::Failed, |bytes| Fetch::Loaded(bytes.into()));
            cx.default_global::<Fetched>().insert(url, fetched);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// An image in Markdown, or what stands for one that isn't loaded.
pub fn image_in_text(alt: &SharedString, origin: &Origin, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = if alt.trim().is_empty() { "Image".into() } else { visible(alt.clone()) };
    let fetched = |url| cx.try_global::<Fetched>().and_then(|fetched| fetched.by_url.get(url)).cloned();
    // The kit gives the images of a text no ids of their own: they go by what they are.
    let id: SharedString = match origin {
        Origin::Data(bytes) => format!("image:{:p}", bytes.as_ptr()).into(),
        Origin::Remote { url, .. } => format!("image:{url}").into(),
        Origin::Blocked => "image".into(),
    };
    let stand_in = |icon, note, cx: &App| stand_in(id.clone(), &name, icon, note, cx);
    let bytes = match origin {
        Origin::Data(bytes) => bytes.clone(),
        Origin::Blocked => return stand_in(IconName::ImageOff, None, cx).into_any_element(),
        Origin::Remote { url, host } => match fetched(url) {
            Some(Fetch::Loaded(bytes)) => bytes,
            Some(Fetch::Loading) => {
                let line = stand_in(IconName::Image, Some("loading…".into()), cx);
                return line.child(Spinner::new().xsmall()).into_any_element();
            }
            before => {
                let (icon, note, verb) = match before {
                    None => (IconName::Image, format!("{host} · click to load"), "Load"),
                    Some(_) => {
                        (IconName::ImageOff, "couldn't be loaded · click to try again".into(), "Reload")
                    }
                };
                let url = url.clone();
                return hoverable(stand_in(icon, Some(note), cx), cx)
                    .test_support()
                    .role(Role::Button)
                    .aria_label(format!("{verb} image “{name}” from {host}"))
                    .on_click(move |_, _, cx| {
                        // In a link, the image is loaded rather than the link followed.
                        cx.stop_propagation();
                        fetch(url.clone(), cx);
                    })
                    .into_any_element();
            }
        },
    };
    let fit = Fit::Within(size(MAX_IN_TEXT.width.min(super::column_width(window, cx)), MAX_IN_TEXT.height));
    // The bytes are held with it, so their address stays theirs.
    let picture = window
        .use_keyed_state(id.clone(), cx, |window, cx| (bytes.clone(), Picture::new(&bytes, fit, window, cx)));
    match picture.read(cx).1.clone() {
        Some(picture) => opening(id, name, &picture),
        None => stand_in(IconName::ImageOff, Some("can't be shown".into()), cx).into_any_element(),
    }
}

/// The line in the place of an image.
fn stand_in(
    id: SharedString,
    name: &SharedString,
    icon: IconName,
    note: Option<String>,
    cx: &App,
) -> Stateful<Div> {
    let look = Look::of(cx);
    h_flex()
        .id(id)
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gpui_kit::TestAppContext;

    use super::{Fetch, Fetched, MAX_FETCHED, in_turn};

    #[gpui::test]
    fn what_nobody_waits_for_is_not_decoded(cx: &mut TestAppContext) {
        let decoded = Arc::new(AtomicUsize::new(0));
        let decode = |number: usize| {
            let decoded = decoded.clone();
            move || decoded.fetch_add(number, Ordering::Relaxed)
        };
        let [first, second, _third] = [1, 10, 100].map(|number| cx.update(|cx| in_turn(decode(number), cx)));
        drop(second);
        cx.run_until_parked();
        assert_eq!((decoded.load(Ordering::Relaxed), first.try_recv()), (101, Ok(0)));
    }

    #[test]
    fn the_oldest_of_what_was_fetched_is_dropped() {
        let mut fetched = Fetched::default();
        for name in ["a", "b", "c"] {
            fetched.insert(name.into(), Fetch::Loading);
            fetched.insert(name.into(), Fetch::Loaded(vec![0; MAX_FETCHED / 2].into()));
        }
        fetched.insert("d".into(), Fetch::Failed);
        let is_held = |name: &str| fetched.by_url.contains_key(name);
        assert_eq!(["a", "b", "c", "d"].map(is_held), [false, true, true, true]);
    }
}
