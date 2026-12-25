//! The bodies of web and MCP tools, the messages of extensions, and what they open in the browser.

use gpui_kit::base::TextSelection;
use gpui_kit::{MouseButton, Pixels, Point, ScrollDelta, ScrollEvent, TouchPhase, point};

use super::*;

fn details(mut result: Value, details: Value) -> Value {
    result["details"] = details;
    result
}

impl Live<'_> {
    /// A call in the turn that runs, after a text, so that it stays out of a group.
    fn add_call(&mut self, id: &str, name: &str, args: Value) {
        let timestamp = 5000 + self.entries as u32;
        self.commit(answer(timestamp, json!([text("Next."), call(id, name, args)])));
    }

    fn row_id(&mut self, name: &str) -> String {
        let ix = self.place_of(name);
        self.conversation(|conversation| conversation.row(ix).unwrap().key.to_string())
    }

    fn click_id(&mut self, id: String) {
        self.cx.update(|window, cx| window.click(gpui_kit::SharedString::from(id), cx));
        self.settle();
    }

    fn has(&mut self, id: String) -> bool {
        self.cx.update(|window, _| window.try_find(gpui_kit::SharedString::from(id)).is_some())
    }

    fn height_of(&mut self, name: &str) -> f32 {
        let ix = self.place_of(name);
        self.list().bounds_for_item(ix).expect("the row is in sight").size.height.into()
    }

    /// The text of the open body of the row, as it is selected from its start to its end.
    fn body_text(&mut self, name: &str) -> String {
        let ix = self.place_of(name);
        self.read_from(ix, 0.);
        let row = self.list().bounds_for_item(ix).expect("the row is in sight");
        let gap = self.conversation(|conversation| conversation.row(ix).unwrap().gap);
        let bottom = row.bottom().min(self.list().viewport_bounds().bottom());
        let start = point(row.center().x - px(343.), row.top() + gap + px(38.));
        let end = point(row.center().x + px(343.), bottom - px(10.));
        self.text_between(start, end)
    }

    /// What is selected by dragging the pointer down over the texts, without the empty lines.
    fn text_between(&mut self, start: Point<Pixels>, end: Point<Pixels>) -> String {
        self.cx.simulate_mouse_down(start, MouseButton::Left, Default::default());
        let steps = ((end.y - start.y) / px(8.)) as usize;
        let over_text = (0..steps).map(|step| start + point(px(20.), px(8.) * step));
        for position in over_text.chain([end]) {
            self.cx.simulate_mouse_move(position, MouseButton::Left, Default::default());
        }
        self.cx.simulate_mouse_up(end, MouseButton::Left, Default::default());
        let text = self.cx.update(|window, cx| {
            window.render_frame(cx);
            TextSelection::selected_text(window, cx)
        });
        text.lines().filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// The body of a call with this result.
    fn body_of(&mut self, id: &str, name: &str, args: Value, result: Value) -> String {
        self.add_call(id, name, args);
        self.commit(result);
        self.click(id);
        self.body_text(id)
    }
}

const REVIEW: &str = "Review in curator";

fn reviews(live: &mut Live) -> usize {
    live.cx.update(|window, _| window.find_all_by_label(REVIEW).len())
}

#[gpui::test]
fn a_search_that_waits_for_its_curator_leads_to_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/web-tools.jsonl"]);
    let id = harness.conversations[0].id().to_owned();
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, &id);
    send_prompt(&store, cx, &id);
    let curator = |store: &Store| store.session().unwrap().live.curator.values().next().cloned();
    run_until(&store, cx, |store| curator(store).is_some());
    let url = store.read_with(cx, |store, _| curator(store)).unwrap();
    // The server's proxy, not the port the extension listens on.
    assert!(url.contains("session=harbour-session-1") && !url.contains("49152"), "{url}");

    let mut live = Live { store, cx, entries: 0, _harness: harness };
    live.settle();
    let button = |live: &mut Live| {
        assert_eq!(reviews(live), 1);
        live.cx.update(|window, _| window.find_by_label(REVIEW).bounds().center())
    };
    // Under the closed group, under the row in it, and in the row's body.
    let search = store_key(&mut live);
    let names = ["group".to_owned(), search.clone()];
    for name in names.iter().map(Some).chain([None]) {
        live.cx.update(|_, cx| cx.open_url(""));
        let at = button(&mut live);
        live.cx.simulate_click(at, Default::default());
        assert_eq!(live.cx.opened_url().as_deref(), Some(&*url));
        if let Some(name) = name {
            live.click(name);
            let ix = live.place_of(name);
            live.read_from(ix, 0.);
        }
    }

    let steered = live.store.read_with(live.cx, |store, _| {
        store.api.prompt(&id, "Enough", &[], Some(pi_code_client::api::StreamingBehavior::Steer))
    });
    drop(steered);
    let store = live.store.clone();
    run_until(&store, live.cx, |store| !is_running(store));
    live.settle();
    assert_eq!(reviews(&mut live), 0);
}

/// The key of the call that waits for its curator.
fn store_key(live: &mut Live) -> String {
    live.conversation(|conversation| {
        conversation.session.as_ref().unwrap().live.curator.keys().next().unwrap().clone()
    })
}

#[gpui::test]
fn an_open_search_grows_when_its_curator_comes(cx: &mut TestAppContext) {
    let mut live = Live::start(&commands(1), cx);
    live.pi(json!({ "type": "agent_start" }));
    live.add_call("s", "web_search", json!({ "query": "tides" }));
    live.pi(json!({ "type": "tool_execution_start", "toolCallId": "s", "toolName": "web_search",
        "args": { "query": "tides" } }));
    live.click("s");
    let version = |live: &mut Live| {
        let ix = live.place_of("s");
        live.conversation(|conversation| conversation.row(ix).unwrap().version)
    };
    let (before, version_before) = (live.height_of("s"), version(&mut live));
    let event = |url: &str| json!({ "type": "curator", "toolCallId": "s", "url": url });
    live.event(event("https://host.example:8443/?session=a"));
    assert!(live.height_of("s") > before + 20., "{} {before}", live.height_of("s"));
    // Out of sight, the list would keep the height it had.
    assert_ne!(version(&mut live), version_before);
    assert_eq!(reviews(&mut live), 1);
    // Nothing else than a web page can be opened.
    live.event(event("file:///Applications"));
    assert_eq!(reviews(&mut live), 0);
    assert_eq!(live.body_text("s"), "Curator: file:///Applications");
}

#[gpui::test]
fn a_search_shows_what_each_query_found(cx: &mut TestAppContext) {
    let mut live = Live::start(&commands(1), cx);
    live.pi(json!({ "type": "agent_start" }));
    let source = |title: &str, url: &str| json!({ "title": title, "url": url });
    let mut curated = json!({ "curatedQueries": [
        { "query": "a", "answer": "It is **so**.", "error": null, "sources": [
            source("Doc", "https://d.example/x"), source("Local", "file:///etc/hosts") ] },
        { "query": "b", "answer": "unused", "sources": [], "error": "rate limited" },
    ] });
    let args = json!({ "queries": ["a", "b"] });
    let found = |id: &str, curated: &Value| details(result(id, "web_search", "raw"), curated.clone());
    let shown = live.body_of("s1", "web_search", args.clone(), found("s1", &curated));
    assert_eq!(shown, "\"a\"\n\"b\"\n\"a\"\nIt is so.\nLocal\n\"b\"\nrate limited");
    let key = live.row_id("s1");
    live.click_id(format!("{key}:source-0-0"));
    assert_eq!(live.cx.opened_url().as_deref(), Some("https://d.example/x"));
    let titles = |live: &mut Live| {
        let links = live.cx.update(|window, _| window.find_all_by_role(gpui_kit::Role::Link));
        links.len()
    };
    assert_eq!(titles(&mut live), 1, "a file isn't a link");

    // A summary stands for the answers.
    curated["summary"] = json!({ "text": "In *short*." });
    let shown = live.body_of("s2", "web_search", args, found("s2", &curated));
    assert_eq!(shown, "\"a\"\n\"b\"\nIn short.\n\"a\"\nLocal\n\"b\"\nrate limited");

    // Without either, the sources are in the text, which opens.
    let raw = "Tides\nSource: Guide (https://t.example/guide)";
    let shown = live.body_of("s3", "web_search", json!({ "query": "c" }), result("s3", "web_search", raw));
    assert_eq!(shown, "");
    let key = live.row_id("s3");
    live.click_id(format!("{key}:all-results"));
    assert!(live.body_text("s3").contains("Source: Guide (https://t.example/guide)"));
    live.click_id(format!("{key}:source-0"));
    assert_eq!(live.cx.opened_url().as_deref(), Some("https://t.example/guide"));

    let cancelled = details(result("s4", "web_search", "Cancelled"), json!({ "error": "Cancelled" }));
    assert_eq!(live.body_of("s4", "web_search", json!({ "query": "d" }), cancelled), "Cancelled");
}

#[gpui::test]
fn pages_and_checks_show_what_they_hold(cx: &mut TestAppContext) {
    let mut live = Live::start(&commands(1), cx);
    live.pi(json!({ "type": "agent_start" }));
    let page = result("f1", "fetch_content", "# Hello\n\nSome **content**.");
    let args = json!({ "url": "https://p.example/post" });
    assert_eq!(live.body_of("f1", "fetch_content", args, page), "Hello\nSome content.");
    let key = live.row_id("f1");
    live.click_id(format!("{key}:url-0"));
    assert_eq!(live.cx.opened_url().as_deref(), Some("https://p.example/post"));

    let mut failed = result("f2", "fetch_content", "All failed");
    failed["isError"] = json!(true);
    let args = json!({ "urls": ["https://a.example", "javascript:alert(1)"] });
    let shown = live.body_of("f2", "fetch_content", args, failed);
    assert_eq!(shown, "javascript:alert(1)\nAll failed");

    let stored = json!({ "url": "https://p.example/doc", "title": "Doc" });
    let stored = details(result("g", "get_search_content", "Stored"), stored);
    assert_eq!(live.body_of("g", "get_search_content", json!({ "urlIndex": 0 }), stored), "Stored");
    let key = live.row_id("g");
    live.click_id(format!("{key}:url-0"));
    assert_eq!(live.cx.opened_url().as_deref(), Some("https://p.example/doc"));

    let artifact = json!({ "summary": "Right.", "sources": [{ "url": "https://n.example" }] });
    let checked = json!({ "sourceCount": 1, "passageCount": 2, "artifact": artifact });
    let checked = details(result("c", "source_check", "All of it"), checked);
    assert_eq!(live.body_of("c", "source_check", json!({ "claim": "x" }), checked), "Right.");
    let key = live.row_id("c");
    live.click_id(format!("{key}:all-results"));
    assert_eq!(live.body_text("c"), "Right.\nAll of it");
    assert!(live.has(format!("{key}:source-0")));
}

#[gpui::test]
fn a_long_page_scrolls_in_a_body_of_one_height(cx: &mut TestAppContext) {
    let mut live = Live::start(&commands(1), cx);
    live.pi(json!({ "type": "agent_start" }));
    live.add_call("f", "fetch_content", json!({ "url": "https://p.example" }));
    let page: String = (0..10_000).map(|ix| format!("Paragraph {ix} of the page.\n\n")).collect();
    live.commit(result("f", "fetch_content", &page));
    live.click("f");
    let ix = live.place_of("f");
    live.read_from(ix, 0.);
    let height = live.height_of("f");
    assert!((560.0..620.0).contains(&height), "{height}");
    assert!(live.body_text("f").starts_with("Paragraph 0 of the page.\nParagraph 1 "));
    // The wheel moves the page, and not the transcript.
    let top = live.top_of("f");
    let body = live.list().bounds_for_item(ix).unwrap().center();
    let before = live.text_between(body - point(px(320.), px(0.)), body + point(px(0.), px(60.)));
    live.cx.simulate_event(ScrollEvent {
        position: body,
        delta: ScrollDelta::Pixels(point(px(0.), px(-300.))),
        ..Default::default()
    });
    live.settle();
    assert_eq!(live.top_of("f"), top);
    let shown = live.text_between(body - point(px(320.), px(0.)), body + point(px(0.), px(60.)));
    assert_ne!(shown, before);
    assert!(shown.starts_with("Paragraph "), "{shown}");

    // A turn that began in the transcript goes on there when the page comes under the pointer.
    let page: gpui_kit::SharedString = format!("{}:content", live.row_id("f")).into();
    let mut turn = |position, touch_phase| {
        let delta = ScrollDelta::Pixels(point(px(0.), px(40.)));
        live.cx.simulate_event(ScrollEvent { position, delta, touch_phase, ..Default::default() });
        live.settle();
        let page = live.store.read_with(live.cx, |store, cx| {
            let view = store.conversation.as_ref().unwrap().view(&page).unwrap().state().read(cx);
            view.list_state().scroll_px_offset_for_scrollbar().y
        });
        (live.top_of("f"), f32::from(page))
    };
    let below = point(body.x, body.y + px(330.));
    let (row, page) = turn(below, TouchPhase::Started);
    assert_eq!((row, page), (top + 40., -300.));
    assert_eq!(turn(body, TouchPhase::Moved), (row + 40., page));
    assert_eq!(turn(body, TouchPhase::Started), (row + 40., page + 40.));
}

#[gpui::test]
fn the_arguments_of_an_mcp_call_close_with_its_result(cx: &mut TestAppContext) {
    let mut live = Live::start(&commands(1), cx);
    live.pi(json!({ "type": "agent_start" }));
    let args = json!({ "tool": "list", "args": "{\"team\":\"north\"}" });
    live.add_call("m", "mcp__docs", args.clone());
    live.pi(json!({ "type": "tool_execution_start", "toolCallId": "m", "toolName": "mcp__docs",
        "args": args }));
    live.click("m");
    let arguments = "{\n  \"team\": \"north\"\n}";
    assert_eq!(live.body_text("m"), arguments);
    live.pi(json!({ "type": "tool_execution_update", "toolCallId": "m", "toolName": "mcp__docs",
        "partialResult": { "content": [text("{\"so\":")] } }));
    assert_eq!(live.body_text("m"), format!("{arguments}\n{{\"so\":"));
    live.commit(result("m", "mcp__docs", "{\"found\":[]}"));
    assert_eq!(live.body_text("m"), "{\n  \"found\": []\n}");
    let key = live.row_id("m");
    live.click_id(format!("{key}:arguments"));
    assert_eq!(live.body_text("m"), format!("{arguments}\n{{\n  \"found\": []\n}}"));
}

fn custom(custom_type: &str, content: &str, details: Value) -> Value {
    json!({ "role": "custom", "customType": custom_type, "content": content, "details": details, "display": true })
}

#[gpui::test]
fn extension_messages_show_by_their_type(cx: &mut TestAppContext) {
    let mut hidden = custom("note", "hidden", Value::Null);
    hidden["display"] = json!(false);
    let messages = [
        custom("web-search-results", "\n**Found** it\n", json!({ "queries": ["tides"] })),
        custom("mcp-ui-prompt", "text", json!({ "server": "maps", "prompt": "Make it\nblue" })),
        custom("mcp-ui-context", "two nodes", json!({ "server": "maps" })),
        hidden,
        custom("note", "[file](file:///etc/hosts)", Value::Null),
        custom("note", "[page](https://p.example)", Value::Null),
    ];
    let mut live = Live::start(&messages, cx);
    assert_eq!(live.shown(), ["entry"; 5]);
    let all = |live: &mut Live| {
        let list = live.list();
        let (first, last) = (list.bounds_for_item(0).unwrap(), list.bounds_for_item(4).unwrap());
        let start = point(first.center().x - px(343.), first.top() + px(1.));
        let end = point(last.center().x + px(343.), last.bottom() - px(4.));
        live.text_between(start, end)
    };
    let title = "Search results for \"tides\"";
    assert_eq!(all(&mut live), format!("{title}\nMake it\nblue\nfile\npage"));
    let keys = [0, 2].map(|ix| live.conversation(|conversation| conversation.row(ix).unwrap().key.clone()));
    live.click_id(format!("{}:all-results", keys[0]));
    live.click_id(format!("{}:context", keys[1]));
    assert_eq!(all(&mut live), format!("{title}\nFound it\nMake it\nblue\ntwo nodes\nfile\npage"));

    // The start of the text, under the type.
    for (ix, opened) in [(3, None), (4, Some("https://p.example/"))] {
        let row = live.list().bounds_for_item(ix).unwrap();
        let link = point(row.center().x - px(320.), row.bottom() - px(24.));
        live.cx.simulate_click(link, Default::default());
        assert_eq!(live.cx.opened_url().as_deref(), opened);
    }
}
