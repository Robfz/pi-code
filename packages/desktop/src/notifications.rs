//! Which change of the agents notifies, what the notification says, and the Dock badge's count.
//! The wording is the server's (`packages/server/src/push/push-service.ts`).

use std::collections::HashMap;

use pi_code_client::overview::base_name;
use pi_code_client::protocol::{AgentInfo, AssistantMessage, Block, EntryBody, Message};
use pi_code_client::session::Session;

use crate::visible::visible;

const TITLE_MAX_CHARS: usize = 80;
const BODY_MAX_CHARS: usize = 140;

/// Each agent's attention as last reported.
#[derive(Default)]
pub struct AttentionLog {
    /// None until the server's first list, whose attention is old news.
    known: Option<HashMap<String, String>>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    /// The agents to notify about.
    pub raised: Vec<String>,
    /// The agents whose notification is outdated: attended to, or on screen.
    pub cleared: Vec<String>,
    /// How many agents need attention.
    pub badge: usize,
}

impl AttentionLog {
    /// `seen` is the conversation the user is looking at: it is being acked, so it neither notifies
    /// nor counts.
    pub fn update(&mut self, agents: &HashMap<String, AgentInfo>, seen: Option<&str>) -> Changes {
        let current: HashMap<String, String> = agents
            .values()
            .filter(|agent| !matches!(agent.attention.as_str(), "" | "none"))
            .map(|agent| (agent.id.clone(), agent.attention.clone()))
            .collect();
        let unseen = |id: &&String| Some(id.as_str()) != seen;
        let mut changes = Changes { badge: current.keys().filter(unseen).count(), ..Changes::default() };
        if let Some(known) = &self.known {
            let raised = current.iter().filter(|(id, kind)| known.get(*id) != Some(kind));
            changes.raised = raised.map(|(id, _)| id).filter(unseen).cloned().collect();
            // An open dialog keeps its agent's attention while the user looks at it.
            let outdated = |id: &&String| !current.contains_key(*id) || !unseen(id);
            changes.cleared = known.keys().filter(outdated).cloned().collect();
        }
        self.known = Some(current);
        changes
    }

    pub fn needs_attention(&self, id: &str) -> bool {
        self.known.as_ref().is_some_and(|known| known.contains_key(id))
    }
}

#[derive(Debug, PartialEq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// What an agent's session says about why it needs attention: the question, the error or the answer.
pub fn detail(agent: &AgentInfo, session: &Session) -> Option<String> {
    match agent.attention.as_str() {
        "input" => question(session),
        "failed" => error(session),
        _ => answer(session),
    }
}

/// What to say about an agent that needs attention. Without a detail, only the kind.
pub fn notice(agent: &AgentInfo, detail: Option<String>) -> Notice {
    let name = agent.session_name.as_deref().filter(|name| !name.is_empty());
    // Neither the root nor an unknown folder has a name.
    let folder = Some(base_name(&agent.cwd)).filter(|name| *name != "/").unwrap_or_default();
    let title = truncate(name.unwrap_or(folder), TITLE_MAX_CHARS);
    let trust = || format!("Trust project {folder}?");
    let detail = detail.or_else(|| (agent.status == "awaiting_trust").then(trust));
    let fallback = match agent.attention.as_str() {
        "input" => "Input needed",
        "failed" => "Run failed",
        _ => "Run finished",
    };
    let body = truncate(&detail.unwrap_or_default(), BODY_MAX_CHARS);
    Notice {
        title: if title.is_empty() { "Pi Code".into() } else { title },
        body: if body.is_empty() { fallback.into() } else { body },
    }
}

/// The dialog asked last.
fn question(session: &Session) -> Option<String> {
    session.live.dialogs.last()?.request.get("title")?.as_str().map(str::to_owned)
}

fn last_assistant(session: &Session) -> Option<&AssistantMessage> {
    session.active_branch().into_iter().rev().find_map(|entry| match &entry.body {
        EntryBody::Message { message: Message::Assistant(message) } => Some(message),
        _ => None,
    })
}

fn error(session: &Session) -> Option<String> {
    last_assistant(session)?.error_message.clone()
}

fn answer(session: &Session) -> Option<String> {
    let blocks = &last_assistant(session)?.content.0;
    let texts = blocks.iter().filter_map(|block| match block {
        Block::Text { text } => Some(&**text),
        _ => None,
    });
    Some(texts.collect::<Vec<_>>().join(" "))
}

/// On one line, as `visible` has it, cut to `max` characters with an ellipsis.
fn truncate(text: &str, max: usize) -> String {
    let flat = visible(text.split_whitespace().collect::<Vec<_>>().join(" "));
    if flat.chars().count() <= max {
        return flat.into();
    }
    let cut: String = flat.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use pi_code_client::protocol::Snapshot;
    use serde_json::{Value, json};

    use super::*;

    fn agents(attention: &[(&str, &str)]) -> HashMap<String, AgentInfo> {
        let agent = |(id, attention): &(&str, &str)| {
            let agent =
                AgentInfo { id: (*id).into(), attention: (*attention).into(), ..AgentInfo::default() };
            (agent.id.clone(), agent)
        };
        attention.iter().map(agent).collect()
    }

    fn changes(raised: &[&str], cleared: &[&str], badge: usize) -> Changes {
        let owned = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
        Changes { raised: owned(raised), cleared: owned(cleared), badge }
    }

    #[test]
    fn each_kind_notifies_once() {
        let mut log = AttentionLog::default();
        assert_eq!(log.update(&agents(&[("a", "none")]), None), changes(&[], &[], 0));
        for kind in ["finished", "failed", "input"] {
            assert_eq!(log.update(&agents(&[("a", kind)]), None), changes(&["a"], &[], 1));
            assert_eq!(log.update(&agents(&[("a", kind)]), None), changes(&[], &[], 1));
        }
        assert_eq!(log.update(&agents(&[("a", "none")]), None), changes(&[], &["a"], 0));
    }

    #[test]
    fn attention_present_at_startup_only_counts() {
        let mut log = AttentionLog::default();
        let present = agents(&[("a", "finished"), ("b", "input"), ("c", "none")]);
        assert_eq!(log.update(&present, None), changes(&[], &[], 2));
    }

    #[test]
    fn after_a_reconnect_only_new_attention_notifies() {
        let mut log = AttentionLog::default();
        log.update(&agents(&[("a", "finished"), ("b", "none")]), None);
        let baseline = agents(&[("a", "finished"), ("b", "failed")]);
        assert_eq!(log.update(&baseline, None), changes(&["b"], &[], 2));
    }

    #[test]
    fn the_conversation_being_looked_at_is_silent() {
        let mut log = AttentionLog::default();
        log.update(&agents(&[("a", "none"), ("b", "none")]), Some("a"));
        let raised = agents(&[("a", "finished"), ("b", "finished")]);
        assert_eq!(log.update(&raised, Some("a")), changes(&["b"], &[], 1));
        // Leaving it before the ack lands doesn't notify late.
        assert_eq!(log.update(&raised, None), changes(&[], &[], 2));
        // Coming back withdraws what was notified, also while it still needs the user.
        assert_eq!(log.update(&raised, Some("b")), changes(&[], &["b"], 1));
    }

    #[test]
    fn a_closed_agent_is_cleared() {
        let mut log = AttentionLog::default();
        log.update(&agents(&[("a", "input")]), None);
        assert!(log.needs_attention("a"));
        assert_eq!(log.update(&agents(&[]), None), changes(&[], &["a"], 0));
        assert!(!log.needs_attention("a"));
    }

    fn body(agent: &Value, messages: &[Value], dialogs: Value) -> String {
        let mut parent = Value::Null;
        let mut entries = Vec::new();
        for (ix, message) in messages.iter().enumerate() {
            let id = ix.to_string();
            entries.push(json!({ "type": "message", "id": id, "parentId": parent, "message": message }));
            parent = json!(id);
        }
        let snapshot: Snapshot = serde_json::from_value(json!({
            "agent": agent, "state": null, "seq": 0, "live": { "dialogs": dialogs },
            "transcript": { "entries": entries, "leafId": parent },
        }))
        .unwrap();
        let session = Session::from(snapshot);
        notice(&session.agent, detail(&session.agent, &session)).body
    }

    #[test]
    fn titles() {
        let title = |agent: Value| notice(&serde_json::from_value(agent).unwrap(), None).title;
        assert_eq!(title(json!({ "cwd": "/code/app", "sessionName": "Fix the parser" })), "Fix the parser");
        assert_eq!(title(json!({ "cwd": "/code/app" })), "app");
        assert_eq!(title(json!({ "cwd": "/" })), "Pi Code");
        assert_eq!(
            title(json!({ "cwd": "/a", "sessionName": "a\u{202e}b\u{200b}\n c" })),
            "a\\u{202e}b\\u{200b} c"
        );
        assert_eq!(title(json!({ "cwd": "/code/a\u{202e}b" })), "a\\u{202e}b");
        let long = title(json!({ "cwd": "/a", "sessionName": "x".repeat(100) }));
        assert_eq!(long, format!("{}…", "x".repeat(79)));
    }

    #[test]
    fn a_finished_run_quotes_the_answer() {
        let agent = json!({ "cwd": "/a", "attention": "finished" });
        let answer = json!({ "role": "assistant", "content": [
            { "type": "thinking", "thinking": "hm" },
            { "type": "text", "text": "Done:\n\n  all " },
            { "type": "text", "text": "tests pass." },
        ] });
        let user = json!({ "role": "user", "content": "Go" });
        assert_eq!(body(&agent, &[user.clone(), answer], json!([])), "Done: all tests pass.");
        let silent = json!({ "role": "assistant", "content": [] });
        assert_eq!(body(&agent, &[user, silent], json!([])), "Run finished");
        let long = json!({ "role": "assistant", "content": "é".repeat(200) });
        assert_eq!(body(&agent, &[long], json!([])), format!("{}…", "é".repeat(139)));
    }

    #[test]
    fn a_failed_run_quotes_the_error() {
        let agent = json!({ "cwd": "/a", "attention": "failed" });
        let failure = json!({ "role": "assistant", "content": [], "errorMessage": "overloaded" });
        assert_eq!(body(&agent, &[failure], json!([])), "overloaded");
        assert_eq!(body(&agent, &[], json!([])), "Run failed");
        let posing = json!({ "role": "assistant", "content": [], "errorMessage": "safe\u{202e}gnp.exe" });
        assert_eq!(body(&agent, &[posing], json!([])), "safe\\u{202e}gnp.exe");
    }

    #[test]
    fn input_quotes_the_question() {
        let agent = json!({ "cwd": "/a", "status": "ready", "attention": "input" });
        let dialogs = json!([{ "request": { "id": "1", "title": "Pick a fruit" }, "receivedAt": 0 }]);
        assert_eq!(body(&agent, &[], dialogs), "Pick a fruit");
        assert_eq!(body(&agent, &[], json!([])), "Input needed");
        let trust = json!({ "cwd": "/code/app", "status": "awaiting_trust", "attention": "input" });
        assert_eq!(body(&trust, &[], json!([])), "Trust project app?");
    }

    #[test]
    fn without_a_session() {
        let body = |attention: &str| {
            notice(&AgentInfo { attention: attention.into(), ..AgentInfo::default() }, None).body
        };
        assert_eq!(
            [body("finished"), body("failed"), body("input")],
            ["Run finished", "Run failed", "Input needed"]
        );
    }
}
