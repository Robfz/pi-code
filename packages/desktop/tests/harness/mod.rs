//! Runs `dev/harness.ts`: an isolated server with fake pi.
#![allow(dead_code, reason = "each test binary uses a part")]

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use pi_code_client::api::Api;
use pi_code_client::client::{Client, Update};
use pi_code_client::protocol::Snapshot;
use serde::Deserialize;
use serde_json::Value;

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
    /// Of a `review` fixture: the file with what GitHub says of its pull requests.
    prs: Option<String>,
    /// An empty folder, where git finds nothing of the developer's.
    home: String,
}

impl Conversation {
    pub fn id(&self) -> &str {
        self.id.as_deref().expect("the conversation is open")
    }

    pub fn prompt(&self) -> &str {
        self.prompt.as_deref().expect("the fixture has a prompt")
    }

    /// Runs git in the conversation's folder, without the developer's settings, and returns what it prints.
    pub fn git(&self, args: &[&str]) -> String {
        let mut git = Command::new("git");
        for (name, _) in std::env::vars().filter(|(name, _)| name.starts_with("GIT_")) {
            git.env_remove(name);
        }
        git.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
        git.env("HOME", &self.home).env("XDG_CONFIG_HOME", &self.home);
        git.args(["-c", "user.name=dev", "-c", "user.email=dev@example.com"]).args(args);
        printed(git.current_dir(&self.cwd))
    }

    /// Writes a file in the conversation's folder. In a worktree, that makes it dirty.
    pub fn write(&self, path: &str, text: &str) {
        fs::write(Path::new(&self.cwd).join(path), text).unwrap();
    }

    /// Whether the session's file is on disk. Those that fake pi reports never are.
    pub fn has_file(&self) -> bool {
        Path::new(&self.session_file).exists()
    }

    /// Pushes a commit to a pull request of a `review` fixture, and returns its id.
    pub fn push_to_pr(&self, number: u32) -> String {
        let mut push = Command::new("node");
        push.args(["dev/push-to-pr.ts", &self.cwd, &number.to_string()]);
        printed(push.current_dir(env!("CARGO_MANIFEST_DIR")))
    }

    /// Changes what GitHub says of a pull request of a `review` fixture: a `field` of `Pr` in
    /// `dev/review-repo.ts`, as `title`, `body` or `state` (`OPEN`, `CLOSED`, `MERGED`).
    pub fn edit_pr(&self, number: u32, field: &str, value: &str) {
        let file = self.prs.as_ref().expect("the fixture is a review");
        let mut prs: Vec<Value> = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        let pr = prs.iter_mut().find(|pr| pr["number"] == number).expect("the pull request exists");
        pr[field] = value.into();
        fs::write(file, serde_json::to_vec(&prs).unwrap()).unwrap();
    }
}

/// What the command prints, without the last line break.
fn printed(command: &mut Command) -> String {
    let output = command.output().expect("the command runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().trim_end().to_owned()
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

    /// The first conversation that starts with this message, which is its title. `dev/harness.ts` says what
    /// those of `layout`, `dot-worktrees`, `tree` and `chat` are called.
    pub fn titled(&self, prompt: &str) -> &Conversation {
        let mut conversations = self.conversations.iter();
        conversations.find(|conversation| conversation.prompt.as_deref() == Some(prompt)).expect(prompt)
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
