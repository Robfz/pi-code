//! How each tool's calls look in the transcript: a renderer per tool, each family in its own file.
//!
//! To add a tool, implement `ToolRenderer` and name it in `renderer`. `label` is all a renderer needs.
//! `body` draws what the open row shows, usually in a `body_card`; `generic::body` stands in for it.
//! What a renderer reads of a result's `details` has to be listed in `tool_result.rs`.
//!
//! A body is drawn anew at every frame, from what the call has. What outlives a frame is the row's,
//! reached through `Body`: what the reader opened inside it, its Markdown, and what is costly to make
//! (`Body::keep`).

pub mod builtin;
pub mod custom_messages;
pub mod file_edits;
pub mod generic;
pub mod mcp;
pub mod parts;
pub mod subagent;
pub mod web_access;

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use pi_code_client::paths::{arg_path, split_path};
use pi_code_client::tool_result::{MCP_PREFIX, ToolPayload};
use pi_code_client::turns::{CallStatus, Step, StepKind};
use serde_json::Value;

use crate::ansi::strip_ansi;
use crate::rows::Row;
use crate::store::Store;
use crate::views::markdown::{Markdown, markdown};
use crate::visible::visible;

/// A call as its renderer sees it.
#[derive(Clone)]
pub struct ToolCall {
    pub name: Arc<str>,
    /// Null until they are complete.
    pub args: Arc<Value>,
    /// The raw arguments, while the assistant streams them.
    pub args_text: Option<Arc<str>>,
    pub status: CallStatus,
    /// None as well for a call that was never executed.
    pub result: Option<Arc<ToolPayload>>,
    /// The latest of a running call.
    pub partial: Option<Arc<ToolPayload>>,
    pub duration_ms: Option<f64>,
    /// When its execution started, on the server's clock.
    pub started_at: Option<f64>,
    /// Where the user picks the sources of a search.
    pub curator_url: Option<SharedString>,
    /// The conversation's folder.
    pub cwd: SharedString,
}

impl ToolCall {
    pub fn arg(&self, key: &str) -> Option<&str> {
        self.args.get(key)?.as_str()
    }

    pub fn path(&self) -> Option<&str> {
        arg_path(&self.args)
    }

    pub fn has_failed(&self) -> bool {
        self.status == CallStatus::Failed
    }

    /// The text of a result that isn't an error.
    fn output(&self) -> Option<Arc<str>> {
        self.result.as_ref().filter(|_| !self.has_failed()).map(|result| result.text())
    }

    /// The details of the result, or of the latest partial one.
    fn details(&self) -> Option<&Value> {
        self.result.as_ref().and_then(|result| result.details()).or_else(|| self.partial.as_ref()?.details())
    }

    /// The first line of a failed call's error. None when it is only the exit code, which the line of a
    /// command has.
    pub fn error(&self) -> Option<SharedString> {
        let text = self.result.as_ref().filter(|_| self.has_failed())?.content.text();
        let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
        // The line shows no more of it.
        (!line.starts_with("Command exited with code ")).then(|| strip_ansi(&truncate(line, 500)).into())
    }

    /// Whether there is anything to open the row for.
    pub fn has_body(&self) -> bool {
        self.status.is_active() || self.result.is_some() || self.partial.is_some()
    }

    /// The one of three verbs that fits the call's status.
    fn verb(&self, running: &'static str, done: &'static str, failed: &'static str) -> SharedString {
        match self.status {
            CallStatus::Streaming | CallStatus::Running => running,
            CallStatus::Done => done,
            CallStatus::Failed => failed,
        }
        .into()
    }
}

/// What a call's line says: `icon` verb target meta.
pub struct ToolLabel {
    /// Gives way to the working dots while the call runs, and to a warning once it failed.
    pub icon: IconName,
    pub verb: SharedString,
    pub target: Option<Target>,
    pub meta: Option<SharedString>,
    pub tone: Tone,
}

impl ToolLabel {
    pub fn new(icon: IconName, verb: impl Into<SharedString>) -> Self {
        Self { icon, verb: verb.into(), target: None, meta: None, tone: Tone::Plain }
    }

    pub fn target(mut self, target: Option<Target>) -> Self {
        self.target = target;
        self
    }

    pub fn meta(mut self, meta: Option<impl Into<SharedString>>) -> Self {
        self.meta = meta.map(Into::into);
        self
    }
}

/// What the call works on.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Shown as its name, then its directory, relative to the conversation's folder.
    Path(String),
    /// A command or pattern, and the folder a command runs in, shown before it unless it is the
    /// conversation's.
    Code {
        text: String,
        dir: Option<String>,
    },
    Text(String),
}

impl Target {
    fn code(text: impl Into<String>) -> Self {
        Self::Code { text: text.into(), dir: None }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tone {
    Plain,
    /// The line takes ultraspawn's colour, and keeps its icon while the call runs.
    Ultraspawn,
}

pub trait ToolRenderer: Sync {
    fn label(&self, call: &ToolCall) -> ToolLabel;

    /// What the open row shows under its line. For a card (`is_card`), the whole row.
    fn body(&self, call: &ToolCall, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement {
        generic::body(call, body, window, cx)
    }

    /// Whether the open row's body is `parts`, instead of `body` in the row itself.
    fn has_parts(&self) -> bool {
        false
    }

    /// The body as rows of its own, for one that can be many screens long and grows while it is read:
    /// only what is in sight of it is drawn, and that stays in place. `is_open` says whether a part is,
    /// by its name; closed unless the reader opened it (`Body::set_row_open`).
    fn parts(&self, _call: &ToolCall, _is_open: &dyn Fn(&str) -> bool) -> Vec<Part> {
        Vec::new()
    }

    /// The Markdown that `body` shows with `Body::markdown`, each text under the same name. Long ones
    /// are parsed ahead, so that the row has its height when it comes into sight.
    fn markdown(&self, _call: &ToolCall, _body: &Body, _cx: &App) -> Vec<NamedText> {
        Vec::new()
    }

    /// Whether the row is open while the call runs, until the reader closes it.
    fn opens_while_running(&self) -> bool {
        false
    }

    /// Whether the call shows as a card of its own, such as a finished edit's diff, instead of a line
    /// over a body.
    fn is_card(&self, _call: &ToolCall) -> bool {
        false
    }
}

/// A part of a call's body that is a row of its own, in the card that all of them share.
#[derive(Clone)]
pub struct Part {
    /// Unique in the body. The part stays the same row for as long as it has it.
    pub name: String,
    /// Changes whenever the part may have another height.
    pub version: u64,
    pub view: Rc<dyn PartView>,
}

/// What a part shows. The `Body` it is drawn with is the part's own.
pub trait PartView {
    fn render(&self, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement;

    /// As `ToolRenderer::markdown`.
    fn markdown(&self) -> Option<NamedText> {
        None
    }

    /// Whether it shows something going on, and has to be drawn every second.
    fn ticks(&self) -> bool {
        false
    }
}

/// A text, and its name in the body that shows it.
pub type NamedText = (SharedString, SharedString);

/// The renderer of a tool's calls.
pub fn renderer(tool: &str) -> &'static dyn ToolRenderer {
    match tool {
        "read" => &builtin::Read,
        "bash" => &builtin::Bash,
        "grep" | "find" => &builtin::Search,
        "ls" => &builtin::List,
        "edit" => &file_edits::Edit,
        "write" => &file_edits::Write,
        "spawn" => &subagent::Spawn,
        "web_search" => &web_access::WebSearch,
        "source_check" => &web_access::SourceCheck,
        "fetch_content" => &web_access::FetchContent,
        "get_search_content" => &web_access::GetSearchContent,
        "mcp" => &mcp::Mcp,
        _ if tool.len() > MCP_PREFIX.len() && tool.starts_with(MCP_PREFIX) => &mcp::Mcp,
        _ => &generic::Generic,
    }
}

/// The row a body is in, and what is kept for it.
#[derive(Clone)]
pub struct Body {
    /// The row's, and the prefix of what is kept for its body.
    row: SharedString,
    version: u64,
    store: Entity<Store>,
}

impl Body {
    pub fn new(row: &Row, store: Entity<Store>) -> Self {
        Self { row: row.key.clone(), version: row.version, store }
    }

    /// An id or key for a part of the body, unique in the transcript.
    pub fn id(&self, name: &str) -> SharedString {
        format!("{}:{name}", self.row).into()
    }

    /// Whether the section is open: as the reader left it, else as `default` says.
    pub fn is_open(&self, section: &str, default: bool, cx: &App) -> bool {
        let conversation = self.store.read(cx).conversation.as_ref();
        conversation.is_some_and(|conversation| conversation.is_open(&self.id(section), default))
    }

    /// Opens or closes the section, on a click.
    pub fn set_open(&self, section: &str, open: bool) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        self.set_key_open(self.id(section), open)
    }

    /// Opens or closes the row itself, on a click.
    pub fn set_row_open(&self, open: bool) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        self.set_key_open(self.row.clone(), open)
    }

    fn set_key_open(
        &self,
        key: SharedString,
        open: bool,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let this = self.clone();
        move |_, _, cx| {
            this.store.update(cx, |store, cx| store.set_open(&this.row, key.clone(), open, cx));
        }
    }

    /// A Markdown text of the body, which `ToolRenderer::markdown` names as well.
    pub fn markdown(&self, name: &str, text: SharedString, cx: &App) -> Markdown {
        markdown(self.id(name), text, &self.store, cx)
    }

    /// Scrolls the transcript by a turn of the wheel (`ScrollBox::of_list`).
    pub fn scroll_transcript(&self) -> impl Fn(Pixels, &mut App) + use<> {
        let store = self.store.clone();
        move |delta, cx| {
            store.update(cx, |store, cx| {
                if let Some(conversation) = &mut store.conversation {
                    conversation.scroll_by(delta);
                    cx.notify();
                }
            });
        }
    }

    /// What `make` returns for this part of the body, made once: again only when the row changed, or
    /// comes back into sight. For what is costly to make at every frame, and for entities.
    pub fn keep<T: 'static>(&self, name: &str, cx: &mut App, make: impl FnOnce(&mut App) -> T) -> Rc<T> {
        self.keep_grown(name, cx, |_, cx| make(cx))
    }

    /// `keep`, for what `make` can make from the one before when the row changed.
    pub fn keep_grown<T: 'static>(
        &self,
        name: &str,
        cx: &mut App,
        make: impl FnOnce(Option<&T>, &mut App) -> T,
    ) -> Rc<T> {
        let key = self.id(name);
        let conversation = self.store.read(cx).conversation.as_ref();
        let kept = conversation.and_then(|conversation| conversation.kept(&key));
        let kept = kept.and_then(|(version, value)| Some((version, value.downcast::<T>().ok()?)));
        if let Some((_, value)) = kept.as_ref().filter(|(version, _)| *version == self.version) {
            return value.clone();
        }
        let value = Rc::new(make(kept.as_ref().map(|(_, value)| &**value), cx));
        if let Some(conversation) = &self.store.read(cx).conversation {
            conversation.keep(key, self.version, value.clone());
        }
        value
    }

    /// A text that `make` copies out of something longer, kept as by `keep`.
    pub fn keep_text(&self, name: &str, cx: &App, make: impl FnOnce() -> SharedString) -> SharedString {
        let key = self.id(name);
        let Some(conversation) = &self.store.read(cx).conversation else { return make() };
        let kept = conversation.kept(&key).filter(|(version, _)| *version == self.version);
        if let Some(text) = kept.and_then(|(_, text)| text.downcast::<SharedString>().ok()) {
            return (*text).clone();
        }
        let text = make();
        conversation.keep(key, self.version, Rc::new(text.clone()));
        text
    }

    /// When the run started, which the working dots of every row go by (`StepLine::working`).
    pub fn working_since(&self, cx: &App) -> f64 {
        self.store.read(cx).session().and_then(|session| session.live.run.started_at).unwrap_or(0.)
    }
}

/// "Reading foo.ts": what a running call does, in short.
pub fn running_phrase(step: &Step) -> SharedString {
    let StepKind::Tool(call) = &step.kind else { return SharedString::default() };
    let streaming = call.args_text.is_some();
    let ToolLabel { verb, target, .. } = renderer(&call.name).label(&ToolCall {
        name: call.name.clone(),
        args: call.args.clone(),
        args_text: call.args_text.clone(),
        status: if streaming { CallStatus::Streaming } else { CallStatus::Running },
        result: None,
        partial: None,
        duration_ms: None,
        started_at: None,
        curator_url: None,
        cwd: SharedString::default(),
    });
    let target = target.map(|target| match target {
        Target::Path(path) => split_path(&path).0.to_owned(),
        Target::Code { text, .. } | Target::Text(text) => text,
    });
    match target.filter(|target| !target.is_empty()) {
        Some(target) => visible(format!("{verb} {target}")),
        None => verb,
    }
}

/// The first line of `text`, cut to `max` characters. An ellipsis says that there is more, of it or after it.
fn truncate(text: &str, max: usize) -> String {
    let (line, rest) = text.split_once('\n').unwrap_or((text, ""));
    let line = line.trim_end_matches('\r');
    let is_cut = line.char_indices().nth(max).is_some();
    let has_more = rest.contains(|c: char| !c.is_whitespace());
    match is_cut || has_more {
        true => line.chars().take(if is_cut { max - 1 } else { max }).chain(['…']).collect(),
        false => line.to_owned(),
    }
}

/// "1 match", "3 matches".
pub fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The strings in the list `key` of a tool's arguments.
fn strings<'a>(args: &'a Value, key: &str) -> Vec<&'a str> {
    args.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

#[cfg(test)]
mod testing;
