//! The harness's server behind a proxy that keeps the pi commands and the dialog answers it passes on,
//! and can hold up the event stream.

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pi_code_client::api::Api;
use serde_json::Value;

use super::harness::Harness;

#[derive(Default)]
struct Log {
    commands: Mutex<Vec<Value>>,
    answers: Mutex<Vec<Value>>,
    refuses_answers: AtomicBool,
    garbles_snapshots: AtomicBool,
    snapshots: AtomicUsize,
    stalls_after: Mutex<Option<&'static str>>,
    is_stalled: AtomicBool,
    let_through: AtomicUsize,
    holds_streams: AtomicBool,
    refuses_streams: AtomicBool,
    requests: Mutex<Vec<String>>,
    holds: Mutex<Option<&'static str>>,
    holds_answers: Mutex<Option<&'static str>>,
    fails: Mutex<Option<&'static str>>,
    unchanged: AtomicUsize,
}

pub struct Proxy {
    pub api: Api,
    log: Arc<Log>,
}

impl Proxy {
    pub fn new(harness: &Harness) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = harness.api.base().trim_start_matches("http://").to_owned();
        let proxy = Self { api: Api::new(&format!("http://{address}")), log: Arc::default() };
        let log = proxy.log.clone();
        thread::spawn(move || {
            for client in listener.incoming().map_while(Result::ok) {
                let (address, server, log) = (address.clone(), server.clone(), log.clone());
                thread::spawn(move || pass_on(client, &address, &server, &log));
            }
        });
        proxy
    }

    /// The commands sent so far, in order, without queries.
    pub fn commands(&self) -> Vec<Value> {
        self.log.commands.lock().unwrap().clone()
    }

    /// The dialog answers sent so far, in order, without the ids.
    pub fn answers(&self) -> Vec<Value> {
        self.log.answers.lock().unwrap().clone()
    }

    /// Whether to hang up on dialog answers instead of passing them on.
    pub fn refuse_answers(&self, refuse: bool) {
        self.log.refuses_answers.store(refuse, Ordering::Relaxed);
    }

    /// Whether to answer requests for snapshots with something else.
    pub fn garble_snapshots(&self, garble: bool) {
        self.log.garbles_snapshots.store(garble, Ordering::Relaxed);
    }

    /// Holds up the event stream after each event with this text, for as long as it is the one set.
    pub fn stall_after(&self, text: Option<&'static str>) {
        *self.log.stalls_after.lock().unwrap() = text;
    }

    /// Lets one more of those events through.
    pub fn let_through(&self) {
        self.log.let_through.fetch_add(1, Ordering::Relaxed);
    }

    /// Whether to keep the streams asked for from now on waiting.
    pub fn hold_streams(&self, hold: bool) {
        self.log.holds_streams.store(hold, Ordering::Relaxed);
    }

    /// Whether to hang up on the streams, on the one there is at its next line.
    pub fn refuse_streams(&self, refuse: bool) {
        self.log.refuses_streams.store(refuse, Ordering::Relaxed);
    }

    /// The requests so far with this text in them, in order, each as `POST /api/agents/<id>/prs {"number":7}`.
    pub fn requests(&self, text: &str) -> Vec<String> {
        let requests = self.log.requests.lock().unwrap();
        requests.iter().filter(|request| request.contains(text)).cloned().collect()
    }

    /// Keeps the requests with this text in them, as `requests` has them, waiting for as long as it is the
    /// one set.
    pub fn hold(&self, text: Option<&'static str>) {
        *self.log.holds.lock().unwrap() = text;
    }

    /// Lets the server have the requests with this text in them, as `requests` has them, and keeps its answers
    /// for as long as it is the one set.
    pub fn hold_answers(&self, text: Option<&'static str>) {
        *self.log.holds_answers.lock().unwrap() = text;
    }

    /// Answers the requests with this text in them, as `requests` has them, that git failed, for as long as it
    /// is the one set.
    pub fn fail(&self, text: Option<&'static str>) {
        *self.log.fails.lock().unwrap() = text;
    }

    /// How many answers were that what the client has is still the same.
    pub fn unchanged(&self) -> usize {
        self.log.unchanged.load(Ordering::Relaxed)
    }

    /// Whether the event stream is held up, after the text it was last set to if that was let through before.
    pub fn is_stalled(&self) -> bool {
        self.log.is_stalled.load(Ordering::Relaxed)
    }

    /// How many snapshots were asked for.
    pub fn snapshots(&self) -> usize {
        self.log.snapshots.load(Ordering::Relaxed)
    }
}

/// Passes one request to the server, as `Api` makes them, under the server's own address: it refuses
/// others.
fn pass_on(mut client: TcpStream, address: &str, server: &str, log: &Log) {
    let mut reader = BufReader::new(client.try_clone().unwrap());
    let (mut head, mut length) = (String::new(), 0);
    while !head.ends_with("\r\n\r\n") {
        let start = head.len();
        if reader.read_line(&mut head).unwrap_or(0) == 0 {
            return;
        }
        if let Some(value) = head[start..].to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let request = head.lines().next().unwrap();
    if request.contains("/rpc ") {
        let command: Value = serde_json::from_slice(&body).unwrap();
        if !command["type"].as_str().unwrap().starts_with("get_") {
            log.commands.lock().unwrap().push(command);
        }
    } else if request.contains("/ui-responses ") {
        if log.refuses_answers.load(Ordering::Relaxed) {
            return;
        }
        let mut answer: Value = serde_json::from_slice(&body).unwrap();
        answer.as_object_mut().unwrap().remove("id");
        log.answers.lock().unwrap().push(answer);
    } else if request.contains("/snapshot ") {
        log.snapshots.fetch_add(1, Ordering::Relaxed);
        if log.garbles_snapshots.load(Ordering::Relaxed) {
            let _ = client.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
            return;
        }
    }
    let line = request.trim_end_matches(" HTTP/1.1");
    let whole = format!("{line} {}", String::from_utf8_lossy(&body)).trim_end().to_owned();
    log.requests.lock().unwrap().push(whole.clone());
    while log.holds.lock().unwrap().is_some_and(|text| whole.contains(text)) {
        thread::sleep(Duration::from_millis(1));
    }
    if log.fails.lock().unwrap().is_some_and(|text| whole.contains(text)) {
        let body = r#"{"error":{"code":"git_failed","message":"git failed:\nno luck"}}"#;
        let head = format!("HTTP/1.1 502 Bad Gateway\r\nContent-Length: {}\r\n\r\n", body.len());
        let _ = client.write_all((head + body).as_bytes());
        return;
    }
    let is_stream = request.contains("/api/stream");
    while is_stream && log.holds_streams.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(1));
    }
    if is_stream && log.refuses_streams.load(Ordering::Relaxed) {
        return;
    }
    let mut server_side = TcpStream::connect(server).unwrap();
    server_side.write_all(head.replace(address, server).as_bytes()).unwrap();
    server_side.write_all(&body).unwrap();
    // Ends with either side.
    if is_stream {
        let _ = pass_on_events(server_side, &client, log);
    } else {
        let mut answer = BufReader::new(server_side);
        let is_unchanged = |start: &[u8]| start.starts_with(b"HTTP/1.1 304");
        log.unchanged.fetch_add(answer.fill_buf().is_ok_and(is_unchanged).into(), Ordering::Relaxed);
        while log.holds_answers.lock().unwrap().is_some_and(|text| whole.contains(text)) {
            thread::sleep(Duration::from_millis(1));
        }
        let _ = io::copy(&mut answer, &mut client);
    }
    let _ = client.shutdown(Shutdown::Both);
}

fn pass_on_events(server: TcpStream, mut client: &TcpStream, log: &Log) -> io::Result<()> {
    let mut found = None;
    let mut ended = false;
    for line in BufReader::new(server).split(b'\n') {
        let mut line = line?;
        if log.refuses_streams.load(Ordering::Relaxed) {
            break;
        }
        // An event ends with an empty line. One that ends a chunk of the response is read with the end of
        // the chunk.
        let is_chunks_end = line == b"\r";
        if ended && !is_chunks_end {
            stall(found.take(), log);
        }
        let stalls_after = *log.stalls_after.lock().unwrap();
        let has = |text: &&str| line.starts_with(b"data") && String::from_utf8_lossy(&line).contains(*text);
        found = stalls_after.filter(has).or(found);
        ended = line.is_empty();
        line.push(b'\n');
        client.write_all(&line)?;
        if is_chunks_end {
            stall(found.take(), log);
        }
    }
    Ok(())
}

/// Waits for as long as the stream is to be held up after `found`.
fn stall(found: Option<&'static str>, log: &Log) {
    let one_less = |count: usize| count.checked_sub(1);
    let goes_on = || {
        found != *log.stalls_after.lock().unwrap()
            || log.let_through.try_update(Ordering::Relaxed, Ordering::Relaxed, one_less).is_ok()
    };
    if found.is_none() {
        return;
    }
    while !goes_on() {
        log.is_stalled.store(true, Ordering::Relaxed);
        thread::sleep(Duration::from_millis(1));
    }
    log.is_stalled.store(false, Ordering::Relaxed);
}
