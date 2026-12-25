//! Runs `dev/harness.ts`: an isolated server with fake pi.
#![allow(dead_code, reason = "each test binary uses a part")]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use pi_code_client::api::Api;
use pi_code_client::client::{Client, Update};
use pi_code_client::protocol::Snapshot;
use serde::Deserialize;

/// Only to not hang: the machines of CI are several times slower than a developer's.
const TIMEOUT: Duration = Duration::from_secs(120);

pub struct Harness {
    pub api: Api,
    pub conversations: Vec<Conversation>,
    process: Child,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: Option<String>,
    pub cwd: String,
    pub session_file: String,
    pub prompt: Option<String>,
}

impl Conversation {
    pub fn id(&self) -> &str {
        self.id.as_deref().expect("the conversation is open")
    }

    pub fn prompt(&self) -> &str {
        self.prompt.as_deref().expect("the fixture has a prompt")
    }
}

impl Harness {
    /// Starts a server with a conversation per fixture (see `dev/harness.ts`).
    pub fn start(fixtures: &[&str]) -> Self {
        #[derive(Deserialize)]
        struct Started {
            url: String,
            conversations: Vec<Conversation>,
        }
        let mut process = Command::new("node")
            .arg("dev/harness.ts")
            .args(fixtures)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            // Its stdin ends with this process, however that ends.
            .env("HARNESS_OF_PARENT", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("node runs");
        let mut line = String::new();
        BufReader::new(process.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let Started { url, conversations } =
            serde_json::from_str(&line).expect("the harness prints its conversations");
        Self { api: Api::new(&url), conversations, process }
    }

    /// Stops the server. SIGTERM, not `Child::kill`: the script has to stop its own children.
    pub fn stop(&mut self) {
        if let Ok(None) = self.process.try_wait() {
            let _ = Command::new("kill").arg(self.process.id().to_string()).status();
            let _ = self.process.wait();
        }
    }

    pub fn snapshot(&self, agent: &str) -> Snapshot {
        let (sender, updates) = async_channel::unbounded();
        Client::new(self.api.clone(), sender).fetch_snapshot(agent);
        match updates.recv_blocking() {
            Ok(Update::Snapshot { snapshot, .. }) => *snapshot,
            _ => panic!("no snapshot of agent {agent}"),
        }
    }

    /// Polls the agent's snapshot until it is as `expected`.
    pub fn wait_for(&self, agent: &str, expected: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let start = Instant::now();
        loop {
            let snapshot = self.snapshot(agent);
            if expected(&snapshot) {
                return snapshot;
            }
            assert!(start.elapsed() < TIMEOUT, "still {:?} {:?}", snapshot.agent, snapshot.live);
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.stop();
    }
}
