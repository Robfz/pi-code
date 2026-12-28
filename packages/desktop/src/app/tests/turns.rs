//! The transcript's turns as they run and once they are over: what folds, what opens, and what stays
//! in place meanwhile.

use gpui_kit::{ListOffset, ListState, px};
use pi_code_client::protocol::ServerEvent;
use serde_json::{Value, json};

use super::recording::Recording;
use super::transcript::{draw, scroll};
use super::*;
use crate::views::renders::{ROWS, TICKS};

mod web_tools;

/// A conversation whose events the test makes up.
pub struct Live<'a> {
    store: Entity<Store>,
    pub cx: &'a mut VisualTestContext,
    entries: usize,
    _harness: Harness,
}

const LINES: &str = "A line of the answer.\n\n";

pub fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

pub fn call(id: &str, name: &str, args: Value) -> Value {
    json!({ "type": "toolCall", "id": id, "name": name, "arguments": args })
}

fn read(id: &str) -> Value {
    call(id, "read", json!({ "path": format!("src/{id}.ts") }))
}

pub fn user(content: impl Into<Value>) -> Value {
    json!({ "role": "user", "content": content.into(), "timestamp": 1000 })
}

pub fn answer(timestamp: u32, content: Value) -> Value {
    json!({ "role": "assistant", "content": content, "stopReason": "stop", "timestamp": timestamp })
}

fn result(id: &str, name: &str, text: &str) -> Value {
    json!({ "role": "toolResult", "toolCallId": id, "toolName": name, "content": [{ "type": "text", "text": text }] })
}

impl<'a> Live<'a> {
    pub fn start(messages: &[Value], cx: &'a mut TestAppContext) -> Self {
        let recording = Recording::messages(messages);
        let harness = Harness::start(&[recording.path()]);
        let (store, cx) = open_window(&harness, cx);
        select(&store, cx, harness.conversations[0].id());
        let mut live = Self { store, cx, entries: messages.len(), _harness: harness };
        live.settle();
        live
    }

    /// Draws until nothing changes any more.
    pub fn settle(&mut self) {
        for _ in 0..3 {
            draw(self.cx);
            self.cx.run_until_parked();
        }
    }

    pub fn event(&mut self, event: Value) {
        self.apply(event);
        self.settle();
    }

    /// Takes in an event without drawing it.
    fn apply(&mut self, event: Value) {
        let event: ServerEvent = serde_json::from_value(event).unwrap();
        self.store.update(self.cx, |store, cx| {
            let conversation = store.conversation.as_mut().unwrap();
            let session = conversation.session.as_mut().unwrap();
            let applied = session.apply(session.seq + 1, event);
            conversation.sync(applied.transcript, cx);
            cx.notify();
        });
    }

    pub fn pi(&mut self, event: Value) {
        self.event(json!({ "type": "pi", "event": event, "receivedAt": 2000 }));
    }

    pub fn commit(&mut self, message: Value) {
        let parent = self.entries.checked_sub(1).map(|ix| format!("m{ix}"));
        let id = format!("m{}", self.entries);
        self.entries += 1;
        let entry = json!({ "type": "message", "id": id, "parentId": parent, "message": message });
        self.event(json!({ "type": "entries_appended", "entries": [entry], "leafId": id }));
    }

    fn run_tool(&mut self, id: &str, name: &str) {
        self.pi(json!({ "type": "tool_execution_start", "toolCallId": id, "toolName": name, "args": {} }));
    }

    pub fn conversation<T>(&mut self, read: impl FnOnce(&Conversation) -> T) -> T {
        self.store.read_with(self.cx, |store, _| read(store.conversation.as_ref().unwrap()))
    }

    pub fn list(&mut self) -> ListState {
        self.conversation(|conversation| conversation.list.clone())
    }

    /// The rows in short, those of a group indented.
    pub fn shown(&mut self) -> Vec<String> {
        self.conversation(|conversation| {
            let name = |row: &Row| {
                let name = match &row.kind {
                    RowKind::User { pending: true, .. } => "pending",
                    RowKind::User { .. } | RowKind::MoreOfUser { .. } => "user",
                    RowKind::Worked { .. } => "worked",
                    RowKind::Group(_) => "group",
                    RowKind::Part { .. } => &*row.key,
                    RowKind::Files(_) => "files",
                    RowKind::Footer { .. } => "footer",
                    RowKind::Bash { .. } => "bash",
                    RowKind::LiveStatus => "status",
                    RowKind::RunError(_) => "error",
                    RowKind::Step(step) => match &step.kind {
                        StepKind::Text { .. } => "text",
                        StepKind::Thinking(_) => "thinking",
                        StepKind::Tool(_) => &*step.key,
                        StepKind::Stop(_) => "stop",
                        StepKind::Entry(_) => "entry",
                    },
                };
                format!("{}{name}", if row.indented { "  " } else { "" })
            };
            rows(conversation).map(name).collect()
        })
    }

    pub fn place_of(&mut self, name: &str) -> usize {
        self.shown().iter().position(|shown| shown.trim() == name).expect("the row is shown")
    }

    fn shown_key(&mut self, name: &str) -> gpui_kit::SharedString {
        let ix = self.place_of(name);
        self.conversation(|conversation| conversation.row(ix).unwrap().key.clone())
    }

    /// Where the row's top is in the window.
    pub fn top_of(&mut self, name: &str) -> f32 {
        let ix = self.place_of(name);
        let bounds = self.list().bounds_for_item(ix).expect("the row is in sight");
        bounds.top().into()
    }

    /// Clicks the line of a row.
    pub fn click(&mut self, name: &str) {
        let ix = self.place_of(name);
        let row = self.list().bounds_for_item(ix).expect("the row is in sight");
        let gap = self.conversation(|conversation| conversation.row(ix).unwrap().gap);
        let line = gpui_kit::point(row.center().x, row.top() + gap + px(18.));
        self.cx.simulate_click(line, Default::default());
        self.settle();
    }

    /// Scrolls so that the row at `ix` begins `offset` above the top.
    pub fn read_from(&mut self, ix: usize, offset: f32) {
        self.list().scroll_to(ListOffset { item_ix: ix, offset_in_item: px(offset) });
        self.store.update(self.cx, |_, cx| cx.notify());
        self.settle();
    }
}

#[gpui::test]
fn the_work_of_a_turn_folds_when_its_run_ends(cx: &mut TestAppContext) {
    let mut live = Live::start(&[], cx);
    live.pi(json!({ "type": "agent_start" }));
    live.pi(json!({ "type": "message_start", "message": user("Go") }));
    assert_eq!(live.shown(), ["pending", "status"]);
    live.commit(user("Go"));
    live.commit(answer(
        3000,
        json!([{ "type": "thinking", "thinking": "Hm" }, text("Looking."), read("r1")]),
    ));
    assert_eq!(live.shown(), ["user", "thinking", "text", "r1"], "the running call says it all");
    live.commit(result("r1", "read", "x"));
    assert_eq!(live.shown(), ["user", "thinking", "text", "r1", "status"]);
    live.commit(answer(4000, json!([read("r2"), read("r3")])));
    live.commit(result("r2", "read", "x"));
    live.commit(result("r3", "read", "x"));
    assert_eq!(live.shown(), ["user", "thinking", "text", "group", "status"]);
    live.commit(answer(
        5000,
        json!([call("w1", "write", json!({ "path": "a", "content": "1" })), read("r4")]),
    ));
    live.commit(result("w1", "write", "ok"));
    live.commit(json!({ "role": "toolResult", "toolCallId": "r4", "toolName": "read", "isError": true }));
    live.commit(answer(9000, json!([text("Done.")])));
    assert_eq!(live.shown(), ["user", "thinking", "text", "group", "w1", "r4", "text", "status"]);

    live.pi(json!({ "type": "agent_settled" }));
    assert_eq!(live.shown(), ["user", "worked", "text", "files", "footer"]);
    assert!(shows(live.cx, "Worked for 8s"));
    live.click("worked");
    let open = ["user", "worked", "thinking", "text", "group", "w1", "r4", "text", "files", "footer"];
    assert_eq!(live.shown(), open);
    live.click("group");
    assert_eq!(live.shown()[4..8], ["group", "  r1", "  r2", "  r3"]);
    live.click("group");
    assert_eq!(live.shown(), open);

    // The next message leaves it as it was, and folds nothing else.
    live.pi(json!({ "type": "agent_start" }));
    live.pi(json!({ "type": "message_start", "message": user("More") }));
    assert_eq!(live.shown(), [&open[..], &["pending", "status"]].concat());
    live.click("worked");
    assert_eq!(live.shown(), ["user", "worked", "text", "files", "footer", "pending", "status"]);
}

/// Messages of a turn that ran commands, up to its answer. The turn before has room to scroll.
fn commands(count: usize) -> Vec<Value> {
    let mut messages = vec![user("Before"), answer(1500, json!([text(&LINES.repeat(30))])), user("Go")];
    for ix in 0..count {
        let id = format!("c{ix}");
        messages.push(answer(2000 + ix as u32, json!([call(&id, "bash", json!({ "command": "ls" }))])));
        messages.push(result(&id, "bash", "a\nb"));
    }
    messages
}

/// A conversation whose last turn runs, with commands and `lines` lines of answer.
fn running<'a>(count: usize, lines: usize, cx: &'a mut TestAppContext) -> Live<'a> {
    let mut messages = commands(count);
    messages.push(answer(9000, json!([text(&LINES.repeat(lines))])));
    let mut live = Live::start(&messages, cx);
    live.pi(json!({ "type": "agent_start" }));
    live
}

#[gpui::test]
fn what_is_read_stays_in_place_when_the_turn_folds(cx: &mut TestAppContext) {
    // Within the answer, under the work.
    let mut live = running(40, 60, cx);
    let answer = live.place_of("status") - 1;
    live.read_from(answer, 100.);
    let top = live.list().bounds_for_item(answer).unwrap().top();
    live.pi(json!({ "type": "agent_settled" }));
    let folded = live.shown();
    assert_eq!(folded[folded.len() - 4..], ["user", "worked", "text", "footer"]);
    let place = live.list().bounds_for_item(folded.len() - 2).unwrap().top();
    assert_eq!(place, top);
}

#[gpui::test]
fn the_answer_stays_in_place_when_the_work_above_it_folds(cx: &mut TestAppContext) {
    let mut live = running(40, 60, cx);
    let answer = live.place_of("status") - 1;
    // The last commands are at the top, the answer under them.
    live.read_from(answer - 5, 10.);
    let top = live.list().bounds_for_item(answer).unwrap().top();
    assert!(top > px(200.), "{top}");
    live.pi(json!({ "type": "agent_settled" }));
    let folded = live.shown();
    let place = live.list().bounds_for_item(folded.len() - 2).unwrap().top();
    assert_eq!(place, top);
    assert!(!live.list().is_following_tail());
}

#[gpui::test]
fn work_that_folds_while_it_is_read_leaves_its_line(cx: &mut TestAppContext) {
    let mut live = running(80, 60, cx);
    let first = live.place_of("c0");
    live.read_from(first + 10, 5.);
    live.pi(json!({ "type": "agent_settled" }));
    let worked = live.place_of("worked");
    assert_eq!(live.list().logical_scroll_top().item_ix, worked);
}

#[gpui::test]
fn a_reader_at_the_end_stays_there_when_the_turn_folds(cx: &mut TestAppContext) {
    let mut live = running(40, 3, cx);
    assert!(live.list().is_following_tail());
    live.pi(json!({ "type": "agent_settled" }));
    assert!(live.list().is_following_tail());
    let list = live.list();
    let last = list.bounds_for_item(list.item_count() - 1).unwrap();
    assert_eq!(last.bottom(), list.viewport_bounds().bottom());
}

#[gpui::test]
fn a_line_stays_under_the_pointer_when_it_opens(cx: &mut TestAppContext) {
    let mut live = Live::start(&commands(40), cx);
    // At the end, which the list follows.
    assert!(live.list().is_following_tail());
    let top = live.top_of("worked");
    live.click("worked");
    assert_eq!(live.top_of("worked"), top);
    assert!(live.shown().len() > 40 && shows(live.cx, "Jump to latest"));
    live.click("worked");
    assert_eq!(live.top_of("worked"), top);
    assert!(live.list().is_following_tail(), "at the end again");

    // Something arrives while one above is open.
    live.click("worked");
    live.commit(user("More"));
    assert_eq!(live.top_of("worked"), top);
}

/// Opens the finished command at the end while text streams, with an update before the next frame.
fn open_while_text_streams(messages: &[Value], scrolls: bool, cx: &mut TestAppContext) {
    let mut live = Live::start(messages, cx);
    live.pi(json!({ "type": "agent_start" }));
    live.commit(answer(6000, json!([call("b", "bash", json!({ "command": "seq" }))])));
    live.commit(result("b", "bash", &"line\n".repeat(12)));
    live.pi(json!({ "type": "message_start", "message": { "role": "assistant", "timestamp": 7000 } }));
    let delta = |text: &str| {
        let event = json!({ "type": "text_delta", "contentIndex": 0, "delta": text });
        json!({ "type": "message_update", "assistantMessageEvent": event })
    };
    live.pi(delta("One.\n\n"));
    if scrolls {
        // Back to where the end is followed from.
        live.cx.update(|window, cx| {
            scroll(window, cx, 100.);
            scroll(window, cx, -30.);
            window.render_frame(cx);
        });
    }
    let top = live.top_of("b");
    let key = live.shown_key("b");
    let event = json!({ "type": "pi", "receivedAt": 2000, "event": delta("Two.\n\n") });
    live.store.update(live.cx, |store, cx| {
        store.set_open(&key, key.clone(), true, cx);
        let conversation = store.conversation.as_mut().unwrap();
        let session = conversation.session.as_mut().unwrap();
        session.apply(session.seq + 1, serde_json::from_value(event).unwrap());
        conversation.sync(false, cx);
    });
    live.settle();
    assert_eq!(live.top_of("b"), top, "before the frame");
    for _ in 0..3 {
        live.pi(delta("More.\n\n"));
    }
    assert_eq!(live.top_of("b"), top);
}

#[gpui::test]
fn what_opens_while_text_streams_stays_in_place_in_a_short_conversation(cx: &mut TestAppContext) {
    let short = [user("Go"), answer(1500, json!([text(&LINES.repeat(15))])), user("Go")];
    for scrolls in [false, true] {
        open_while_text_streams(&short, scrolls, cx);
    }
}

#[gpui::test]
fn what_opens_while_text_streams_stays_in_place_in_a_long_one(cx: &mut TestAppContext) {
    open_while_text_streams(&commands(40), true, cx);
}

#[gpui::test]
fn what_opens_at_the_end_that_is_followed_stays_in_place(cx: &mut TestAppContext) {
    open_while_text_streams(&commands(40), false, cx);
}

#[gpui::test]
fn a_group_grows_as_the_reader_left_it(cx: &mut TestAppContext) {
    let mut live = Live::start(&commands(2), cx);
    live.pi(json!({ "type": "agent_start" }));
    live.commit(answer(5000, json!([read("r1")])));
    live.run_tool("r1", "read");
    assert_eq!(live.shown().last().unwrap(), "r1");
    live.commit(result("r1", "read", "x"));

    // Another while it streams, before it is committed.
    let update = |event: Value| json!({ "type": "message_update", "assistantMessageEvent": event });
    live.pi(json!({ "type": "message_start", "message": { "role": "assistant", "timestamp": 6000 } }));
    let start = json!({ "type": "toolcall_start", "contentIndex": 0, "id": "r2", "toolName": "read" });
    live.pi(update(start));
    assert_eq!(live.shown().last().unwrap(), "group");
    live.click("group");
    let top = live.top_of("group");
    let shown = live.shown();
    assert_eq!(shown[shown.len() - 3..], ["group", "  r1", "  r2"]);
    live.commit(answer(6000, json!([read("r2")])));
    live.pi(json!({ "type": "message_end", "message": { "role": "assistant", "timestamp": 6000 } }));
    live.commit(result("r2", "read", "x"));
    live.commit(answer(7000, json!([read("r3")])));
    let shown = live.shown();
    assert_eq!(shown[shown.len() - 4..], ["group", "  r1", "  r2", "  r3"]);
    assert_eq!(live.top_of("group"), top);
    assert!(shows(live.cx, "Exploring · Reading r3.ts"));

    // A failed call goes its own way, and the calls after it group anew.
    live.commit(json!({ "role": "toolResult", "toolCallId": "r3", "toolName": "read", "isError": true }));
    let shown = live.shown();
    assert_eq!(shown[shown.len() - 5..], ["group", "  r1", "  r2", "r3", "status"]);
}

#[gpui::test]
fn a_command_is_a_line_until_it_is_opened(cx: &mut TestAppContext) {
    let mut live = Live::start(&commands(1), cx);
    let is_open = |live: &mut Live, name: &str| {
        let ix = live.place_of(name);
        live.conversation(|conversation| conversation.row(ix).unwrap().open)
    };
    live.pi(json!({ "type": "agent_start" }));
    live.commit(answer(5000, json!([call("b1", "bash", json!({ "command": "make" }))])));
    live.run_tool("b1", "bash");
    let height = |live: &mut Live| {
        let ix = live.place_of("b1");
        f32::from(live.list().bounds_for_item(ix).unwrap().size.height)
    };
    assert_eq!((is_open(&mut live, "b1"), height(&mut live)), (Some(false), 36.), "also while it runs");
    live.click("b1");
    let empty = height(&mut live);
    live.pi(json!({ "type": "tool_execution_update", "toolCallId": "b1", "toolName": "bash",
        "partialResult": { "content": [text("one\ntwo\nthree\nfour")] } }));
    assert_eq!(height(&mut live), empty + 3. * 20., "its output shows as it comes, instead of a word");
    // It stays as the reader left it.
    live.commit(result("b1", "bash", "one\ntwo"));
    assert_eq!(is_open(&mut live, "b1"), Some(true));
}

#[gpui::test]
fn output_that_comes_faster_than_it_is_drawn_is_the_latest(cx: &mut TestAppContext) {
    let mut live = Live::start(&commands(1), cx);
    live.pi(json!({ "type": "agent_start" }));
    live.commit(answer(5000, json!([call("b1", "bash", json!({ "command": "make" }))])));
    live.run_tool("b1", "bash");
    live.click("b1");
    let mut versions = std::collections::HashSet::new();
    for ix in 0..50 {
        live.apply(json!({ "type": "pi", "receivedAt": 2000, "event": { "type": "tool_execution_update",
            "toolCallId": "b1", "toolName": "bash", "partialResult": { "content": [text(&ix.to_string())] } } }));
        let row = live.place_of("b1");
        versions.insert(live.conversation(|conversation| conversation.row(row).unwrap().version));
    }
    assert_eq!(versions.len(), 50, "what was made for one isn't taken for another's");
}

#[gpui::test]
fn a_long_history_opens_with_few_rows(cx: &mut TestAppContext) {
    let mut messages = Vec::new();
    for turn in 0..100 {
        messages.push(user("Go"));
        for step in 0..if turn == 50 { 500 } else { 5 } {
            let id = format!("t{turn}-{step}");
            messages.push(answer(2000 + messages.len() as u32, json!([text("Next."), read(&id)])));
            messages.push(result(&id, "read", &"x".repeat(1000)));
        }
        messages.push(answer(2000 + messages.len() as u32, json!([text("Done.")])));
    }
    ROWS.set(0);
    let mut live = Live::start(&messages, cx);
    assert_eq!(live.list().item_count(), 100 * 4, "message, work, text and footer");
    assert!(ROWS.get() < 200, "{} rows drawn", ROWS.get());

    // The one with 500 steps, which open and close around what is read.
    live.read_from(50 * 4, 0.);
    let worked = |live: &mut Live| f32::from(live.list().bounds_for_item(50 * 4 + 1).unwrap().top());
    let top = worked(&mut live);
    let line = gpui_kit::point(live.list().viewport_bounds().center().x, px(top + 24. + 18.));
    live.cx.simulate_click(line, Default::default());
    live.settle();
    assert_eq!(live.list().item_count(), 100 * 4 + 1000);
    assert_eq!(worked(&mut live), top);
    ROWS.set(0);
    draw(live.cx);
    assert!(ROWS.get() < 60, "{} rows drawn", ROWS.get());
    live.cx.simulate_click(line, Default::default());
    live.settle();
    assert_eq!((live.list().item_count(), worked(&mut live)), (100 * 4, top));
}

#[gpui::test]
fn time_passes_only_for_what_is_in_sight(cx: &mut TestAppContext) {
    let mut live = running(40, 60, cx);
    let ticks = |live: &mut Live| {
        let before = TICKS.get();
        for _ in 0..5 {
            live.cx.executor().advance_clock(Duration::from_secs(1));
            live.cx.run_until_parked();
        }
        TICKS.get() - before
    };
    assert!(shows(live.cx, "Working"));
    // The test's clock isn't the one the seconds are read from.
    assert!(ticks(&mut live) >= 5, "every second");

    live.cx.update(|window, cx| scroll(window, cx, 900.));
    live.settle();
    // The last second it waited for passes.
    ticks(&mut live);
    assert_eq!(ticks(&mut live), 0, "the status is out of sight");

    live.pi(json!({ "type": "agent_settled" }));
    live.list().scroll_to_end();
    live.settle();
    assert_eq!(ticks(&mut live), 0, "nothing runs");
}

#[gpui::test]
fn what_the_agent_does_changes_in_place(cx: &mut TestAppContext) {
    /// Where the line that says it is, and the last message or step above.
    fn places(live: &mut Live) -> (f32, f32) {
        live.settle();
        let last = live.list().item_count() - 1;
        let gap = live.conversation(|conversation| conversation.row(last).unwrap().gap);
        let mut place = |ix: usize| live.list().bounds_for_item(ix).expect("the row is in sight");
        let (above, line) = (place(last - 1), place(last));
        assert_eq!(line.size.height - gap, px(36.), "a single line");
        (f32::from(line.top() + gap), f32::from(above.bottom()))
    }
    let update = |event: Value| json!({ "type": "message_update", "assistantMessageEvent": event });
    let mut live = Live::start(&[user("Go")], cx);
    live.pi(json!({ "type": "agent_start" }));
    for (timestamp, id) in [(6000, "a"), (7000, "b")] {
        assert_eq!(live.shown().last().unwrap(), "status");
        let working = places(&mut live);

        let message = json!({ "role": "assistant", "timestamp": timestamp });
        live.pi(json!({ "type": "message_start", "message": message }));
        live.pi(update(json!({ "type": "thinking_start", "contentIndex": 0 })));
        assert_eq!(live.shown().last().unwrap(), "thinking");
        assert_eq!(places(&mut live), working, "Thinking");
        live.pi(update(json!({ "type": "thinking_delta", "contentIndex": 0, "delta": "Hm.\nSo" })));
        assert_eq!(places(&mut live), working, "Thinking, with a thought");

        live.pi(json!({ "type": "message_end", "message": message }));
        let thought = json!({ "type": "thinking", "thinking": "Hm.\nSo" });
        live.commit(answer(timestamp, json!([thought])));
        assert_eq!(live.shown().last().unwrap(), "status");
        let working = places(&mut live);
        live.commit(answer(timestamp + 1, json!([call(id, "bash", json!({ "command": "ls" }))])));
        live.run_tool(id, "bash");
        assert_eq!(live.shown().last().unwrap(), id);
        assert_eq!(places(&mut live), working, "Running");
        live.commit(result(id, "bash", "ok"));
    }
}
