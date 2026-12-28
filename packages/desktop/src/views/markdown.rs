//! Markdown as the transcript shows it: answers, and what is inside bodies and cards. The typography is
//! that of the web client's `.markdown` (`packages/web/src/index.css`), relative to the text around it.
//!
//! `TextView` parses, lays out and selects. `source.rs` has what it is given for a text, `inline.rs` what
//! it draws between words, `code.rs` its code blocks.

mod blocks;
mod code;
mod inline;
mod nesting;
mod source;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::TextViewStyle;
use gpui_kit::base::text::TextView;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::text::TextViewState;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;

use self::code::{Colorer, Highlighter};
use self::source::{Change, Source};
use super::look::{INSET, Look};
use crate::store::Store;
use crate::visible::is_invisible;
use crate::web_url::WebUrl;

/// Whether the references in a text are chips.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub enum References {
    #[default]
    Plain,
    /// They open in the review pane of `store`. `repo` is the conversation's on GitHub, whose pull requests can
    /// be opened there too.
    Chips { store: WeakEntity<Store>, repo: Option<SharedString> },
}

impl References {
    /// Those of what the assistant says in the open conversation.
    pub fn of_answers(store: &Entity<Store>, cx: &App) -> Self {
        let status = store.read(cx).session().and_then(|session| session.git_status.status());
        let repo = status.and_then(|status| status.repo.clone()).map(Into::into);
        Self::Chips { store: store.downgrade(), repo }
    }
}

/// A text parsed, held for as long as it is shown or about to be.
pub struct MarkdownView {
    drawn: Drawn,
    source: Source,
    colorer: Colorer,
    /// Whether it was parsed in pieces.
    in_pieces: bool,
}

/// What it takes to draw a text.
#[derive(Clone)]
struct Drawn {
    state: Entity<TextViewState>,
    references: References,
    highlighter: Rc<RefCell<Arc<Highlighter>>>,
    /// How often the text was parsed again as a whole.
    parse: u64,
}

impl MarkdownView {
    pub fn new(
        text: &SharedString,
        streams: bool,
        references: References,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let state = cx.new(|cx| TextViewState::markdown("", cx));
        let colorer = Colorer::new(&state, cx);
        let mut this = Self {
            source: Source::new(references != References::Plain),
            drawn: Drawn { state, references, highlighter: colorer.highlighter(), parse: 0 },
            colorer,
            in_pieces: false,
        };
        // The view gets its extensions as it is laid out. After the text, that would parse it twice.
        let mut view = this.drawn.layout(window, cx).into_any_element();
        view.layout_as_root(AvailableSpace::min_size(), window, cx);
        this.update(text, streams, cx);
        this
    }

    /// Brings it up to the text, which more follows if it `streams`. Of one that grew, only the last block
    /// is parsed again.
    pub fn update(&mut self, text: &SharedString, streams: bool, cx: &mut App) {
        match self.source.update(text, streams) {
            Change::None => {}
            Change::Append(more) => {
                self.in_pieces = true;
                self.drawn.state.update(cx, |state, cx| state.push_str(&more, cx));
            }
            Change::Replace(markdown) => {
                self.in_pieces = false;
                self.drawn.state.update(cx, |state, cx| state.set_text(&markdown, cx));
            }
        }
        if !streams && self.in_pieces && self.source.has_definitions() {
            self.in_pieces = false;
            self.drawn.parse += 1;
        }

        if !self.colorer.is_current(cx) {
            self.colorer = Colorer::new(&self.drawn.state, cx);
            self.drawn.highlighter = self.colorer.highlighter();
        }
        self.colorer.set_open(self.source.open_code().filter(|_| streams));
    }

    /// For another repository than before, the text is parsed again.
    pub fn set_references(&mut self, references: References) {
        self.drawn.references = references;
    }

    pub fn state(&self) -> &Entity<TextViewState> {
        &self.drawn.state
    }

    /// The text drawn, in the size of the text around it. For whoever holds the view: `markdown` finds those
    /// of the conversation.
    pub fn view(&self) -> Markdown {
        Markdown {
            key: SharedString::default(),
            text: SharedString::default(),
            held: Some(self.drawn.clone()),
            references: self.drawn.references.clone(),
            scrolls: false,
        }
    }
}

impl Drawn {
    /// The view, in the size and the colour of the text around it.
    fn layout(&self, window: &Window, cx: &App) -> TextView {
        let text = window.text_style();
        let size = text.font_size.to_pixels(window.rem_size());
        TextView::new(&self.state)
            .style(style(size, text.color, cx))
            .markdown_extensions(inline::extensions(&self.references, self.parse))
            .shared_code_block_highlighter(self.highlighter.borrow().clone())
            .code_block_actions(|block, _, _| code::Header::new(block))
            // The room below a table: with a margin there, the kit covers its corners too low. It puts 4px
            // above the actions.
            .table_actions(move |_, _, _| div().h((room(size) - px(4.)).max(px(0.))))
            // `inline.rs` draws images. One that it doesn't get isn't fetched.
            .image_source(|_| {
                ImageSource::from(|_: &mut Window, _: &mut App| {
                    Some(Err(ImageCacheError::Asset("not fetched".into())))
                })
            })
            .link(|link, _| is_safe(&link.url).then(|| link.clone()))
            // A footnote's that leads nowhere in the text comes here too.
            .on_link_click(|url, event, _, cx| {
                if let Some(url) = opened(url).filter(|_| !event.is_right_click()) {
                    cx.open_url(&url);
                }
            })
            .link_tooltip(|url, window, cx| {
                Tooltip::new(opened(url).unwrap_or_else(|| url.clone())).build(window, cx)
            })
    }
}

/// What the system may be asked to open for a link, which its tooltip shows. The text can be anyone's: a
/// page, a tool, an extension.
fn opened(url: &str) -> Option<SharedString> {
    let is_mail = url.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("mailto:"));
    let is_mail = is_mail && !url.contains(|c: char| c.is_whitespace() || is_invisible(c));
    is_mail.then(|| url.to_owned().into()).or_else(|| Some(WebUrl::parse(url)?.url))
}

/// Whether it stays a link. Those within the text are its footnotes'.
fn is_safe(url: &str) -> bool {
    opened(url).is_some() || url.starts_with("#fn")
}

/// The Markdown `text`, in the size of the text around it. A long or streaming one has a view that the
/// conversation holds under `key` (`Conversation::hold_view`).
pub fn markdown(key: SharedString, text: SharedString, store: &Entity<Store>, cx: &App) -> Markdown {
    let conversation = store.read(cx).conversation.as_ref();
    let held = conversation.and_then(|conversation| conversation.view(&key)).map(|view| view.drawn.clone());
    Markdown { key, text, held, references: References::Plain, scrolls: false }
}

#[derive(IntoElement)]
pub struct Markdown {
    key: SharedString,
    text: SharedString,
    held: Option<Drawn>,
    references: References,
    scrolls: bool,
}

impl Markdown {
    /// With its references as chips.
    pub fn references(mut self, references: References) -> Self {
        self.references = references;
        self
    }

    /// What scrolls a `scrollable` one. None unless the conversation holds its view, as it does of a long
    /// text.
    pub fn list(&self, cx: &App) -> Option<ListState> {
        Some(self.held.as_ref()?.state.read(cx).list_state().clone())
    }

    /// Whether it fills what it is in and scrolls there. Only what is in sight of it is laid out then.
    pub fn scrollable(mut self, scrolls: bool) -> Self {
        self.scrolls = scrolls;
        self
    }
}

impl RenderOnce for Markdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { key, text, held, references, scrolls } = self;
        let drawn = held.unwrap_or_else(|| {
            let view = window.use_keyed_state(key, cx, |window, cx| {
                MarkdownView::new(&text, false, references.clone(), window, cx)
            });
            view.update(cx, |view, cx| {
                view.set_references(references);
                view.update(&text, false, cx);
                view.drawn.clone()
            })
        });
        drawn.layout(window, cx).scrollable(scrolls)
    }
}

/// What a style is made from: the size and the colour of the text, and colours that differ between themes.
type StyleKey = (Pixels, [Hsla; 4]);

/// The typography, for text of this size and colour.
fn style(size: Pixels, color: Hsla, cx: &App) -> TextViewStyle {
    thread_local! {
        /// The last ones used.
        static LAST: RefCell<Vec<(StyleKey, TextViewStyle)>> = const { RefCell::new(Vec::new()) };
    }
    let look = Look::of(cx);
    let key = (size, [color, look.card, look.link, look.hairline]);
    LAST.with_borrow_mut(|last| {
        if let Some((_, style)) = last.iter().find(|(of, _)| *of == key) {
            return style.clone();
        }
        let style = make_style(size, color, &look, cx);
        last.insert(0, (key, style.clone()));
        last.truncate(4);
        style
    })
}

/// Above and below a block with a frame, beside the gap between blocks: in a list, the kit leaves none.
fn room(size: Pixels) -> Pixels {
    size * 0.4
}

fn make_style(size: Pixels, color: Hsla, look: &Look, cx: &App) -> TextViewStyle {
    let refine = StyleRefinement::default;
    let room = room(size);
    let mut code_block = look
        .mono(refine().my(room))
        .rounded(px(12.))
        .border_0()
        .bg(look.card)
        .pt(code::HEADER + px(12.))
        .pb_3()
        .px(INSET)
        .whitespace_nowrap();
    code_block.overflow.x = Some(Overflow::Scroll);
    let mut table = refine().mt(room).rounded(px(8.)).bg(transparent_black()).text_size(size);
    table.overflow.x = Some(Overflow::Scroll);
    TextViewStyle::default()
        .with_foreground(color)
        .with_muted_foreground(look.muted)
        .with_link(look.link)
        .with_selection(cx.theme().selection)
        .with_code_background(look.card)
        .with_border(look.hairline)
        .with_dark(cx.theme().is_dark())
        .with_paragraph_gap(rems(size * 0.8 / px(16.)))
        .with_heading(move |level| {
            let (scale, line) = match level {
                1 => (20. / 15., 1.35),
                2 => (17. / 15., 1.4),
                _ => (1., 1.5),
            };
            refine().text_size(size * scale).line_height(relative(line)).text_color(color)
        })
        .with_inline_code(HighlightStyle { background_color: Some(look.chip), ..Default::default() })
        .with_inline_code_style(refine().rounded(px(8.)).px(size * 0.25).py(size * 0.08))
        .with_list_style(refine().text_color(look.faint))
        .with_blockquote_style(
            refine()
                .my(room)
                .border_l_4()
                .border_color(look.muted.opacity(0.3))
                .pl_4()
                .italic()
                .text_color(look.muted),
        )
        .with_code_block(code_block)
        .with_table(table)
        .with_table_head(refine().bg(look.fill).font_weight(FontWeight::SEMIBOLD))
        .with_table_cell(refine().px_4().py_2())
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Context, Entity, IntoElement, Render, SharedString, TestAppContext, VisualTestContext, WeakEntity,
        Window,
    };

    use gpui_kit::base::text::CodeBlock;

    use super::{MarkdownView, References};
    use crate::views::renders::{HIGHLIGHTED, PARSED};

    const TEXT: &str = "# Title\n\nSee @src/a.ts:3\nand [the docs][1].\n\n- one\n- #12\n\n```ts\nconst a = 1;\n```\n\n\
        | a | b |\n|---|---|\n| 1 | @b.ts:4 |\n\nAt the end @c.ts:7\n\n[1]: https://a.example";

    type Make = Box<dyn FnOnce(&mut Window, &mut gpui_kit::App) -> MarkdownView>;

    /// The view is made in the first frame, as it is laid out.
    struct Shown(Option<MarkdownView>, Option<Make>);

    impl Shown {
        fn view(&mut self) -> &mut MarkdownView {
            self.0.as_mut().unwrap()
        }
    }

    impl Render for Shown {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            if let Some(make) = self.1.take() {
                self.0 = Some(make(window, cx));
            }
            self.view().drawn.layout(window, cx)
        }
    }

    fn show<'a>(
        text: &str,
        streams: bool,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Shown>, &'a mut VisualTestContext) {
        let text = text.to_owned().into();
        let references = References::Chips { store: WeakEntity::new_invalid(), repo: None };
        let make: Make =
            Box::new(move |window, cx| MarkdownView::new(&text, streams, references, window, cx));
        cx.add_window_view(|_, _| Shown(None, Some(make)))
    }

    /// What is shown of it, once drawn.
    fn rendered(shown: &Entity<Shown>, cx: &mut VisualTestContext) -> String {
        for _ in 0..2 {
            shown.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
        let state = shown.read_with(cx, |shown, _| shown.0.as_ref().unwrap().state().clone());
        state.read_with(cx, |state, _| state.rendered_text().as_str().to_owned())
    }

    fn update(shown: &Entity<Shown>, text: &str, streams: bool, cx: &mut VisualTestContext) {
        let text = SharedString::from(text.to_owned());
        shown.update(cx, |shown, cx| shown.view().update(&text, streams, cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_text_that_streamed_ends_as_one_that_came_whole(cx: &mut TestAppContext) {
        cx.update(crate::app::init);
        let (whole, window) = show(TEXT, false, cx);
        let whole = rendered(&whole, window);
        assert!(whole.contains("and the docs."), "{whole}");

        let (shown, cx) = show("", true, cx);
        for end in (0..TEXT.len()).step_by(7).chain([TEXT.len()]) {
            update(&shown, &TEXT[..end], true, cx);
        }
        // What a link refers to is known once the text is complete.
        assert!(rendered(&shown, cx).contains("and [the docs][1]."));
        update(&shown, TEXT, false, cx);
        assert_eq!(rendered(&shown, cx), whole);
    }

    #[gpui::test]
    fn a_word_that_streams_in_parses_the_last_block_alone(cx: &mut TestAppContext) {
        cx.update(crate::app::init);
        let mut text = "A paragraph with @src/a.ts:3 and `code`.\n\n".repeat(200);
        text.push_str("The last");
        let (shown, cx) = show(&text, true, cx);
        rendered(&shown, cx);
        PARSED.set(0);
        text.push_str(" one");
        update(&shown, &text, true, cx);
        assert!(rendered(&shown, cx).trim_end().ends_with("\nThe last one"));
        update(&shown, &text, false, cx);
        rendered(&shown, cx);
        assert_eq!(PARSED.get(), 1);
    }

    #[gpui::test]
    fn code_is_plain_until_its_colours_are_found(cx: &mut TestAppContext) {
        cx.update(crate::app::init);
        HIGHLIGHTED.set(0);
        let (shown, cx) = show("", false, cx);
        let colors = |cx: &mut VisualTestContext| {
            shown.read_with(cx, |shown, _| {
                let block = CodeBlock::from_code("const a = 1;", Some("ts"));
                shown.0.as_ref().unwrap().drawn.highlighter.borrow()(&block).len()
            })
        };
        // What the first frame asks for isn't found on the thread that draws.
        cx.update(|window, cx| {
            let text = "```ts\nconst a = 1;\n```".into();
            shown.update(cx, |shown, cx| shown.view().update(&text, false, cx));
            window.refresh();
            drop(window.draw(cx));
        });
        assert_eq!((HIGHLIGHTED.get(), colors(cx)), (0, 0));
        cx.run_until_parked();
        rendered(&shown, cx);
        assert!(HIGHLIGHTED.get() == 1 && colors(cx) > 0, "{}", HIGHLIGHTED.get());
        // Once for all frames.
        rendered(&shown, cx);
        assert_eq!(HIGHLIGHTED.get(), 1);
    }

    #[gpui::test]
    fn code_is_coloured_once_it_is_complete(cx: &mut TestAppContext) {
        cx.update(crate::app::init);
        let (shown, cx) = show("Here:\n\n```ts\nconst a", true, cx);
        let mut colored = |text: &str, streams| {
            HIGHLIGHTED.set(0);
            update(&shown, text, streams, cx);
            rendered(&shown, cx);
            HIGHLIGHTED.get()
        };
        assert_eq!(colored("Here:\n\n```ts\nconst a = 1;\nconst", true), 0);
        assert_eq!(colored("Here:\n\n```ts\nconst a = 1;\n```\n", true), 1);
        colored("Here:\n\n```ts\nconst a = 1;\n```\n\nMore", true);
        assert_eq!(colored("Here:\n\n```ts\nconst a = 1;\n```\n\nMore text\n\n```sh\nls", true), 0);
        // One that is never closed.
        assert!(colored("Here:\n\n```ts\nconst a = 1;\n```\n\nMore text\n\n```sh\nls", false) > 0);
    }

    #[gpui::test]
    fn what_is_nested_too_deep_shows_as_it_is_written(cx: &mut TestAppContext) {
        cx.update(crate::app::init);
        let tags = "<b>".repeat(100) + "a" + &"</b>".repeat(100);
        let quotes = "> ".repeat(100) + "deep **in**";
        let (shown, cx) = show(&format!("Before\n\nx {tags}\n\n{quotes}\n\n**After**"), false, cx);
        let text = rendered(&shown, cx);
        assert!(text.contains(&format!("x {tags}")), "{text}");
        assert!(text.starts_with("Before\n") && text.trim_end().ends_with("\nAfter"), "{text}");
        assert!(text.contains(&("> ".repeat(80) + "deep in")), "{text}");
    }
}
