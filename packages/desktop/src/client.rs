//! Transport: snapshots and the `/api/stream` SSE stream, each on its own thread, decoded there and
//! handed to the UI through one channel. It only ever sends GET requests.

use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use async_channel::Sender;

use crate::protocol::{Snapshot, StreamFrame};

const RETRY_SECONDS: [u64; 4] = [1, 2, 5, 10];
/// The server pings every 15 s: a stream silent for this long is dead.
const STALE_AFTER: Duration = Duration::from_secs(35);

pub enum Update {
    Frame {
        generation: u64,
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
}

pub struct Client {
    base: String,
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
    pub fn new(base: &str, updates: Sender<Update>) -> Self {
        Self {
            base: base.trim_end_matches('/').to_owned(),
            updates,
            stream: Arc::default(),
            request: Arc::default(),
        }
    }

    pub fn is_current_stream(&self, generation: u64) -> bool {
        self.stream.load(Ordering::Relaxed) == generation
    }

    pub fn is_current_request(&self, request: u64) -> bool {
        self.request.load(Ordering::Relaxed) == request
    }

    /// Fetches the agent's snapshot, retrying until it lands, the agent is gone or another is asked for.
    pub fn fetch_snapshot(&self, agent_id: &str) {
        let request = self.request.fetch_add(1, Ordering::Relaxed) + 1;
        let current = self.request.clone();
        let updates = self.updates.clone();
        let url = format!("{}/api/agents/{agent_id}/snapshot", self.base);
        thread::spawn(move || {
            let mut failures = 0;
            while current.load(Ordering::Relaxed) == request {
                let error = match ureq::get(&url).timeout(Duration::from_secs(30)).call() {
                    Ok(response) => match serde_json::from_reader(BufReader::new(response.into_reader())) {
                        Ok(snapshot) => {
                            let _ = updates.send_blocking(Update::Snapshot { request, snapshot });
                            return;
                        }
                        Err(error) => error.to_string(),
                    },
                    Err(ureq::Error::Status(404, _)) => {
                        let _ = updates.send_blocking(Update::Gone { request });
                        return;
                    }
                    Err(error) => error.to_string(),
                };
                eprintln!("snapshot: {error}");
                thread::sleep(retry_delay(failures));
                failures += 1;
            }
        });
    }

    /// Replaces the stream with one that also carries `open`'s events after its seq. The thread
    /// reconnects by itself, resuming from the last `id:` it read.
    pub fn connect(&self, open: Option<(&str, u64)>) {
        let generation = self.stream.fetch_add(1, Ordering::Relaxed) + 1;
        let current = self.stream.clone();
        let updates = self.updates.clone();
        let cursor = open.map(|(id, seq)| format!("{id}:{seq}")).unwrap_or_default();
        let url = format!("{}/api/stream?open={cursor}", self.base);
        thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(5))
                .timeout_read(STALE_AFTER)
                .build();
            let mut last_id = String::new();
            let mut failures = 0;
            let is_current = || current.load(Ordering::Relaxed) == generation;
            while is_current() {
                let mut request = agent.get(&url);
                if !last_id.is_empty() {
                    request = request.set("Last-Event-ID", &last_id);
                }
                match request.call() {
                    Ok(response) => {
                        failures = 0;
                        read_events(BufReader::new(response.into_reader()), &mut last_id, |data| {
                            if !is_current() {
                                return false;
                            }
                            match serde_json::from_str(data) {
                                Ok(frame) => {
                                    updates.send_blocking(Update::Frame { generation, frame }).is_ok()
                                }
                                Err(error) => {
                                    eprintln!("stream frame: {error}");
                                    true
                                }
                            }
                        });
                    }
                    Err(error) => eprintln!("stream: {error}"),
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

/// Reads server-sent events until the stream ends or `on_message` returns false. Named events
/// (`ping`) are skipped.
pub fn read_events(mut reader: impl BufRead, last_id: &mut String, mut on_message: impl FnMut(&str) -> bool) {
    let mut line = String::new();
    let mut data = String::new();
    let mut named = false;
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let field = line.trim_end_matches(['\r', '\n']);
        if field.is_empty() {
            if !data.is_empty() && !named && !on_message(&data) {
                return;
            }
            data.clear();
            named = false;
            continue;
        }
        let (name, value) = field.split_once(':').unwrap_or((field, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match name {
            "data" => {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(value);
            }
            "event" => named = value != "message",
            "id" => {
                last_id.clear();
                last_id.push_str(value);
            }
            _ => {}
        }
    }
}
