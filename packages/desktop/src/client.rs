//! Live updates: snapshots and the `/api/stream` SSE stream, each on its own thread, decoded there
//! and handed to the UI through one channel. One-off requests are in `api.rs`.

use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use async_channel::Sender;
use serde::Deserialize;

use crate::api::{Api, ApiError};
use crate::protocol::{Snapshot, StreamFrame};
use crate::{json, log};

const RETRY_SECONDS: [u64; 4] = [1, 2, 5, 10];
/// The server pings every 15 s: a stream silent for this long is dead.
const STALE_AFTER: Duration = Duration::from_secs(35);

pub enum Update {
    Frame {
        generation: u64,
        /// When its stream was asked for. The baseline has what the server answered before that.
        asked_at: Instant,
        frame: Box<StreamFrame>,
    },
    /// The stream was lost and is being retried.
    Lost {
        generation: u64,
    },
    Snapshot {
        request: u64,
        snapshot: Box<Snapshot>,
    },
    /// The agent no longer exists.
    Gone {
        request: u64,
    },
    /// The snapshot arrived, but this client can't read it. It isn't asked for again.
    Unreadable {
        request: u64,
        error: ApiError,
    },
}

pub struct Client {
    api: Api,
    updates: Sender<Update>,
    /// The current stream; a thread of an older one ends at its next line.
    stream: Arc<AtomicU64>,
    /// The current snapshot request; an older one stops retrying.
    request: Arc<AtomicU64>,
}

fn retry_delay(failures: usize) -> Duration {
    Duration::from_secs(RETRY_SECONDS[failures.min(RETRY_SECONDS.len() - 1)])
}

impl Client {
    pub fn new(api: Api, updates: Sender<Update>) -> Self {
        Self { api, updates, stream: Arc::default(), request: Arc::default() }
    }

    pub fn is_current_stream(&self, generation: u64) -> bool {
        self.stream.load(Ordering::Relaxed) == generation
    }

    pub fn is_current_request(&self, request: u64) -> bool {
        self.request.load(Ordering::Relaxed) == request
    }

    /// Fetches the agent's snapshot, retrying until the server answers or another is asked for.
    pub fn fetch_snapshot(&self, agent_id: &str) {
        let request = self.request.fetch_add(1, Ordering::Relaxed) + 1;
        let current = self.request.clone();
        let updates = self.updates.clone();
        let api = self.api.clone();
        let agent_id = agent_id.to_owned();
        thread::spawn(move || {
            let mut failures = 0;
            while current.load(Ordering::Relaxed) == request {
                let update = match api.snapshot(&agent_id) {
                    Ok(snapshot) => Update::Snapshot { request, snapshot },
                    Err(error) if error.code() == Some("agent_not_found") => Update::Gone { request },
                    Err(error @ ApiError::Decode { .. }) => Update::Unreadable { request, error },
                    Err(_) => {
                        thread::sleep(retry_delay(failures));
                        failures += 1;
                        continue;
                    }
                };
                let _ = updates.send_blocking(update);
                return;
            }
        });
    }

    /// Gives up the snapshot asked for, if it is still to come.
    pub fn cancel_snapshot(&self) {
        self.request.fetch_add(1, Ordering::Relaxed);
    }

    /// Replaces the stream with one that also carries `open`'s events after its seq. The thread
    /// reconnects by itself, resuming from the last `id:` it read.
    pub fn connect(&self, open: Option<(&str, u64)>) {
        let generation = self.stream.fetch_add(1, Ordering::Relaxed) + 1;
        let current = self.stream.clone();
        let updates = self.updates.clone();
        let url = self.api.stream_url(open);
        thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(5))
                .timeout_read(STALE_AFTER)
                .build();
            let mut last_id = String::new();
            let mut failures = 0;
            let is_current = || current.load(Ordering::Relaxed) == generation && !updates.is_closed();
            while is_current() {
                let mut request = agent.get(&url);
                if !last_id.is_empty() {
                    request = request.set("Last-Event-ID", &last_id);
                }
                let asked_at = Instant::now();
                match request.call() {
                    Ok(response) => {
                        failures = 0;
                        let reader = BufReader::new(response.into_reader());
                        read_events(reader, &mut last_id, is_current, |data| {
                            if let Some(frame) = decode_frame(data) {
                                let frame = Box::new(frame);
                                let _ = updates.send_blocking(Update::Frame { generation, asked_at, frame });
                            }
                        });
                    }
                    Err(error) => {
                        log::error(format_args!("GET /api/stream: {}", ApiError::from(error).kind()));
                    }
                }
                if !is_current() || updates.send_blocking(Update::Lost { generation }).is_err() {
                    return;
                }
                thread::sleep(retry_delay(failures));
                failures += 1;
            }
        });
    }
}

/// A frame of the stream. An event this client can't read counts as missed, so the conversation's
/// snapshot is fetched again; other frames are left out.
fn decode_frame(data: &mut [u8]) -> Option<StreamFrame> {
    #[derive(Deserialize)]
    #[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
    enum Unread {
        Event { agent_id: String },
    }
    let log = |error: &_| log::error(format_args!("stream frame: {}", json::describe(error)));
    json::decode(data).inspect_err(log).ok().or_else(|| {
        json::decode(data).ok().map(|Unread::Event { agent_id }| StreamFrame::Resync { agent_id })
    })
}

/// Reads server-sent events until the stream ends or, checked at every line, `is_wanted` says to
/// stop. Named events (`ping`) are skipped. An event counts from the blank line that ends it: only
/// then `last_id` is its id.
pub fn read_events(
    mut reader: impl BufRead,
    last_id: &mut String,
    is_wanted: impl Fn() -> bool,
    mut on_message: impl FnMut(&mut [u8]),
) {
    let mut line = Vec::new();
    let mut data = Vec::new();
    let mut id = None;
    let mut named = false;
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) if !is_wanted() => return,
            Ok(_) => {}
        }
        // The stream ended within a line.
        let Some(field) = line.strip_suffix(b"\n") else { return };
        let field = field.strip_suffix(b"\r").unwrap_or(field);
        if field.is_empty() {
            if let Some(id) = id.take() {
                *last_id = id;
            }
            if !data.is_empty() && !named {
                on_message(&mut data);
            }
            data.clear();
            named = false;
            continue;
        }
        let colon = field.iter().position(|byte| *byte == b':').unwrap_or(field.len());
        let (name, value) = (&field[..colon], field.get(colon + 1..).unwrap_or_default());
        let value = value.strip_prefix(b" ").unwrap_or(value);
        match name {
            b"data" => {
                if !data.is_empty() {
                    data.push(b'\n');
                }
                data.extend_from_slice(value);
            }
            b"event" => named = value != b"message",
            b"id" => id = Some(String::from_utf8_lossy(value).into_owned()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// The messages in `stream` and the last id, stopping after `lines` lines.
    fn read(stream: &str, lines: usize) -> (Vec<String>, String) {
        let (left, mut last_id, mut messages) = (Cell::new(lines), String::from("0"), Vec::new());
        let is_wanted = || left.replace(left.get().saturating_sub(1)) > 0;
        read_events(stream.as_bytes(), &mut last_id, is_wanted, |data| {
            messages.push(String::from_utf8(data.to_vec()).unwrap());
        });
        (messages, last_id)
    }

    #[test]
    fn events_are_read() {
        let stream = "id: 1\ndata: {\ndata: }\n\nevent: ping\ndata: x\n\n: note\r\nid:2\r\ndata:é\r\n\r\n";
        assert_eq!(read(stream, 99), (vec!["{\n}".into(), "é".into()], "2".into()));
    }

    #[test]
    fn an_event_cut_short_is_asked_for_again() {
        for stream in
            ["id: 1\ndata: a\n\nid: 2\n", "id: 1\ndata: a\n\nid: 2\ndata: b\n", "id: 1\ndata: a\n\nid: 2"]
        {
            assert_eq!(read(stream, 99), (vec!["a".into()], "1".into()), "{stream}");
        }
    }

    #[test]
    fn an_unwanted_stream_ends_at_any_line() {
        let stream = "event: ping\ndata: x\n\ndata: a\n\n";
        for lines in 0..5 {
            assert!(read(stream, lines).0.is_empty());
        }
        assert_eq!(read(stream, 5).0, ["a"]);
    }

    #[test]
    fn an_event_that_cannot_be_read_counts_as_missed() {
        let frame = |json: &str| decode_frame(&mut json.as_bytes().to_vec());
        let event = r#"{"type":"event","agentId":"a","seq":1,"event":{"type":"bash_output","id":"b","delta":"\ud83d"}}"#;
        assert!(matches!(frame(event), Some(StreamFrame::Event { seq: 1, .. })));
        let odd = event.replace("\"seq\":1", "\"seq\":\"one\"");
        assert!(matches!(frame(&odd), Some(StreamFrame::Resync { agent_id }) if agent_id == "a"));
        assert!(frame(r#"{"type":"agent","agent":1}"#).is_none());
        assert!(frame("nonsense").is_none());
    }
}
