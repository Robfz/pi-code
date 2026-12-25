//! What the user said: a bubble on the column's right edge, with what was attached above the text.

use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::base::SelectableText;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::paths::split_path;
use pi_code_client::protocol::Content;
use pi_code_client::refs::find_refs;
use pi_code_client::user_message::{UserMessage, pieces};

use super::RowContext;
use crate::rows::{MESSAGE_PIECE, message_text_key};
use crate::tools::parts::output_block;
use crate::tools::{Body, NamedText};
use crate::views::images::thumbnails;
use crate::views::look::{BODY, BODY_LINE, LABEL_COLUMN, Look, META, STEP_LINE};
use crate::views::{StepLine, selectable};

const MAX_WIDTH: Pixels = px(560.);
/// The highest that what is attached is; more scrolls.
const MAX_BODY: Pixels = px(256.);
/// A longer skill, in bytes, is higher than that whatever is in it.
const LONG_SKILL: usize = 8 * 1024;
/// Longest line of a file shown, in bytes.
const MAX_LINE: usize = 4_000;

/// What came with the text, and its place among those of its kind.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Attached {
    Skill,
    File(usize),
    PullRequest(usize),
}

impl Attached {
    /// The name of its section in the row.
    fn name(self) -> String {
        match self {
            Self::Skill => "skill".into(),
            Self::File(ix) => format!("file-{ix}"),
            Self::PullRequest(ix) => format!("pr-{ix}"),
        }
    }
}

/// A message as it is shown, made once while it is in sight.
struct Parts {
    skill: Option<SharedString>,
    files: Vec<SharedString>,
    /// The number, title and state of pull requests.
    prs: Vec<[SharedString; 3]>,
    /// Without what is too long.
    text: Text,
    /// The length of the whole text, when that is longer.
    whole: Option<usize>,
}

/// A text with its references.
struct Text {
    text: SharedString,
    refs: Vec<Range<usize>>,
}

impl Text {
    fn new(text: &str) -> Self {
        let refs = find_refs(text).into_iter().map(|(range, _)| range).collect();
        Self { text: text.to_owned().into(), refs }
    }

    fn render(&self, id: SharedString, look: &Look) -> Div {
        let refs = self.refs.iter().map(|range| (range.clone(), look.link.into()));
        div()
            .cursor_text()
            .child(SelectableText::new(id, self.text.clone()).in_paint_order().highlights(refs))
    }
}

impl Parts {
    fn new(content: &Content) -> Self {
        let text = content.text();
        let message = UserMessage::split(&text);
        let prs = message.prs.iter().map(|pr| {
            let state = if pr.update { format!("updated · {}", pr.state) } else { pr.state.to_owned() };
            [format!("#{}", pr.number).into(), pr.title.clone().into(), state.into()]
        });
        let shown = pieces(message.body, MESSAGE_PIECE)[0];
        Self {
            skill: message.skill.map(|skill| skill.name.to_owned().into()),
            files: message.files.iter().map(|file| file.name.clone().into()).collect(),
            prs: prs.collect(),
            text: Text::new(shown),
            whole: (shown.len() < message.body.len()).then_some(message.body.len()),
        }
    }
}

/// The lines of an attached file: only those in sight are laid out.
struct Lines {
    lines: Vec<SharedString>,
    longest: usize,
    scroll: UniformListScrollHandle,
}

impl Lines {
    fn new(text: &str) -> Self {
        let line = |line: &str| match line.len() > MAX_LINE {
            true => format!("{}…", &line[..line.floor_char_boundary(MAX_LINE)]).into(),
            false => line.to_owned().into(),
        };
        let lines: Vec<SharedString> = text.lines().map(line).collect();
        let longest = (0..lines.len()).max_by_key(|ix| lines[*ix].len()).unwrap_or_default();
        Self { lines, longest, scroll: UniformListScrollHandle::new() }
    }
}

/// The Markdown the message shows, as `ToolRenderer::markdown` names it.
pub fn markdown(content: &Content, body: &Body, cx: &App) -> Vec<NamedText> {
    let name = Attached::Skill.name();
    if !body.is_open(&name, false, cx) {
        return Vec::new();
    }
    let text = content.text();
    let skill = UserMessage::split(&text).skill;
    skill.map(|skill| (name.into(), skill.content.to_owned().into())).into_iter().collect()
}

pub fn render(
    row: &RowContext,
    content: &Content,
    pending: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = Look::of(cx);
    let body = &row.body;
    let parts = body.keep("message", cx, |_| Parts::new(content));
    let is_whole = parts.whole.is_some() && body.is_open("text", false, cx);

    let words =
        |text: &SharedString, color: Hsla| div().min_w_0().truncate().text_color(color).child(text.clone());
    let line = |attached: Attached, title: &SharedString, icon: IconName| {
        StepLine::new(body.id(&attached.name()), title.clone()).icon(icon)
    };
    let mut lines = Vec::new();
    if let Some(name) = &parts.skill {
        let command = SharedString::from(format!("/skill:{name}"));
        let line = line(Attached::Skill, &command, IconName::Sparkles);
        // As the calls that it leads to.
        let is_ultraspawn = &**name == "ultraspawn";
        let line = if is_ultraspawn { line.colored_icon(IconName::Bot, look.ultraspawn) } else { line };
        let color = if is_ultraspawn { look.ultraspawn } else { look.foreground };
        lines.push((Attached::Skill, line.child(words(&command, color))));
    }
    for (ix, path) in parts.files.iter().enumerate() {
        let attached = Attached::File(ix);
        let label = words(&split_path(path).0.to_owned().into(), look.foreground);
        lines.push((attached, line(attached, path, IconName::FileText).child(label)));
    }
    for (ix, pr) in parts.prs.iter().enumerate() {
        let attached = Attached::PullRequest(ix);
        let [number, title, state] = pr;
        let line = line(attached, &pr.join(" ").into(), IconName::GitPullRequest)
            .child(look.mono(div()).flex_none().text_color(look.link).child(number.clone()))
            .child(words(title, look.foreground))
            .child(div().flex_none().text_size(META).child(state.clone()));
        lines.push((attached, line));
    }
    // One that shows what it holds is as wide as it can be.
    let mut is_wide = is_whole;
    let mut attached = Vec::new();
    for (what, line) in lines {
        let name = what.name();
        let is_open = body.is_open(&name, false, cx);
        is_wide |= is_open;
        let line = line.nested().toggle(is_open, body.set_open(&name, !is_open));
        let opened = is_open.then(|| div().pb_1().child(opened(body, what, content, cx)));
        attached.push(v_flex().w_full().child(line).children(opened));
    }

    let images = thumbnails(body, content, window, cx);
    let more = parts.whole.filter(|_| !is_whole).map(|length| {
        let label = format!("Show all · {} KB", length.div_ceil(1024));
        toggle(body.id("show-all"), label, body.set_open("text", true))
    });
    let bubble = bubble(&look, pending)
        .gap_2()
        .pt_3()
        .rounded_t(px(24.))
        .rounded_tr(px(8.))
        .when(!is_whole, |bubble| bubble.pb_3().rounded_b(px(24.)))
        .when(is_wide, |bubble| bubble.w_full())
        .children(images)
        .children(attached)
        .when(!parts.text.text.is_empty(), |bubble| bubble.child(parts.text.render(row.key.clone(), &look)))
        .children(more);
    aside(bubble)
}

/// More of the text of a message that is open.
pub fn more(
    row: &RowContext,
    message: &SharedString,
    text: &SharedString,
    is_last: bool,
    pending: bool,
    cx: &mut App,
) -> AnyElement {
    let look = Look::of(cx);
    let text = row.body.keep("text", cx, |_| Text::new(text));
    let less = is_last.then(|| {
        let (store, message) = (row.store.clone(), message.clone());
        toggle(row.body.id("show-less"), "Show less".into(), move |_, _, cx| {
            let key = message_text_key(&message);
            store.update(cx, |store, cx| store.set_open(&message, key, false, cx));
        })
    });
    let bubble =
        bubble(&look, pending).w_full().gap_2().child(text.render(row.key.clone(), &look)).children(less);
    aside(if is_last { bubble.pb_3().rounded_b(px(24.)) } else { bubble })
}

fn bubble(look: &Look, pending: bool) -> Div {
    v_flex()
        .max_w(MAX_WIDTH)
        .min_w_0()
        .bg(look.user_message)
        .px_4()
        .text_size(BODY)
        .line_height(BODY_LINE)
        .when(pending, |bubble| bubble.opacity(0.7))
}

fn aside(bubble: Div) -> AnyElement {
    div().flex().justify_end().pl(LABEL_COLUMN).child(bubble).into_any_element()
}

fn toggle(
    id: SharedString,
    label: String,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    // Its label is on the text's edge.
    div().flex().ml(px(-8.)).child(Button::new(id).ghost().small().label(label).on_click(on_click))
}

/// What is under the open line of something attached.
fn opened(body: &Body, what: Attached, content: &Content, cx: &mut App) -> AnyElement {
    let look = Look::of(cx);
    let card = div().w_full().rounded(px(12.)).bg(look.card).overflow_hidden();
    let name = what.name();
    // The text can be long, so what is shown of it is found once.
    let kept = format!("{name}-opened");
    let id = body.id(&kept);
    match what {
        Attached::Skill => {
            let text = body.keep(&kept, cx, |_| {
                let text = content.text();
                SharedString::from(
                    UserMessage::split(&text).skill.map_or("", |skill| skill.content).to_owned(),
                )
            });
            let is_long = text.len() > LONG_SKILL;
            let text = body.markdown(&name, (*text).clone(), cx).scrollable(is_long);
            let area = div().id(id).px_3().py_2().child(text);
            card.child(if is_long { area.h(MAX_BODY) } else { area.max_h(MAX_BODY).overflow_y_scroll() })
                .into_any_element()
        }
        Attached::PullRequest(ix) => {
            let text = body.keep(&kept, cx, |_| {
                UserMessage::split(&content.text()).prs.get(ix).map_or("", |pr| pr.text).to_owned()
            });
            card.px_3().py_2().child(output_block(id, &text, false, cx)).into_any_element()
        }
        Attached::File(ix) => {
            let file = body.keep(&kept, cx, |_| {
                Lines::new(UserMessage::split(&content.text()).files.get(ix).map_or("", |file| file.text))
            });
            let height = (STEP_LINE * file.lines.len() as f32).min(MAX_BODY - px(16.));
            let (longest, scroll) = (file.longest, file.scroll.clone());
            let lines = uniform_list(id.clone(), file.lines.len(), move |range, _, _| {
                let line = |ix: usize| {
                    let id = SharedString::from(format!("{id}:{ix}"));
                    div().h(STEP_LINE).px_3().child(selectable(&id, &file.lines[ix]))
                };
                range.map(line).collect()
            });
            let lines = lines
                .track_scroll(&scroll)
                .with_width_from_item(Some(longest))
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .h(height);
            look.mono(card).py_2().whitespace_nowrap().child(lines).into_any_element()
        }
    }
}
