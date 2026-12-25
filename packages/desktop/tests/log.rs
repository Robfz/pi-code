//! What ends up in the log, and what doesn't. On its own, as a process has one log.

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::{fs, thread};

use futures_lite::future::block_on;
use pi_code_client::api::Api;
use pi_code_client::log;

/// Answers every request with `body`.
fn serve(body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for mut client in listener.incoming().map_while(Result::ok) {
            let _ = client.read(&mut [0; 4096]);
            let _ = write!(client, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
    });
    url
}

#[inline(never)]
fn read(text: &str) {
    panic!("can't read {text}");
}

#[test]
fn failures_are_logged_without_what_they_were_about() {
    let folder = std::env::temp_dir().join(format!("pi-code-logged-{}", std::process::id()));
    log::init(folder.clone());

    let api = Api::new(&serve(r#"{"files":"secret answer"}"#));
    let error = block_on(api.search_files("agent1", "secret query")).unwrap_err();
    assert!(error.to_string().contains("secret answer"), "the user is told: {error}");
    let _ = block_on(Api::new("http://127.0.0.1:1").steer("agent1", "secret message", &[]));
    let _ = thread::spawn(|| read("secret file")).join();
    let _ = thread::spawn(|| panic!("a fixed message")).join();

    let logged = fs::read_to_string(folder.join("desktop.log")).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    assert!(!logged.contains("secret"), "{logged}");
    let entries: Vec<&str> = logged.lines().filter(|line| line.starts_with("20")).collect();
    let time = |entry: &str| entry[..29].parse::<jiff::Timestamp>().is_ok();
    assert!(entries.iter().all(|entry| time(entry)), "{logged}");
    let entries: Vec<&str> = entries.iter().map(|entry| &entry[30..]).collect();
    assert_eq!(entries.len(), 4, "{logged}");
    assert_eq!(entries[0], "GET /api/agents/agent1/files: Data error at line 1 column 24");
    assert_eq!(entries[1], "POST /api/agents/agent1/rpc: Connection Failed: connection refused");
    assert!(entries[2].starts_with("panic at tests/log.rs:"), "{logged}");
    assert!(entries[3].ends_with(": a fixed message"), "{logged}");
    // The backtrace has the names of functions.
    assert!(logged.contains("log::read"), "{logged}");
}
