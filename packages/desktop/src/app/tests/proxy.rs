//! The harness's server behind a proxy that keeps the pi commands and the dialog answers it passes
//! on.

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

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
    let mut server_side = TcpStream::connect(server).unwrap();
    server_side.write_all(head.replace(address, server).as_bytes()).unwrap();
    server_side.write_all(&body).unwrap();
    // Ends with either side.
    let _ = io::copy(&mut server_side, &mut client);
    let _ = client.shutdown(Shutdown::Both);
}
