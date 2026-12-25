//! The log of what failed: on stderr, and in a file for the app, which has no terminal.
//!
//! It names kinds of errors, routes, statuses and agent ids, never what was written, sent or read:
//! the messages of serde and of panics can quote that.

use std::any::Any;
use std::backtrace::Backtrace;
use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// The file starts over at this many bytes, and the one before it is kept.
const MAX_SIZE: u64 = 1024 * 1024;

/// Where the file goes, once there is one. Locked while it is written.
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Keeps the log in `folder` from here on, with every panic. On stderr a panic stays as Rust prints
/// it, with its message.
pub fn init(folder: PathBuf) {
    *FOLDER.lock().unwrap_or_else(PoisonError::into_inner) = Some(folder);
    let print = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        print(info);
        let place = info.location().map(ToString::to_string).unwrap_or_default();
        let message = fixed_message(info.payload());
        record(&format!("panic at {place}: {message}\n{}", Backtrace::force_capture()));
    }));
}

/// Logs that something failed.
pub fn error(message: impl Display) {
    eprintln!("{message}");
    record(&message.to_string());
}

/// A panic's message if it is one from the code. One made for the occasion can quote a text.
fn fixed_message(payload: &dyn Any) -> &'static str {
    payload.downcast_ref::<&'static str>().copied().unwrap_or("(its message can quote data)")
}

/// Adds `entry` to the file. There is nowhere to tell of a failure.
fn record(entry: &str) {
    let time = jiff::ZonedDateTime::now().strftime("%Y-%m-%dT%H:%M:%S%.3f%:z");
    let entry = format!("{time} {}\n", entry.trim_end());
    let folder = FOLDER.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(folder) = folder.as_deref() {
        let _ = append(folder, &entry, MAX_SIZE);
    }
}

fn append(folder: &Path, entry: &str, max_size: u64) -> io::Result<()> {
    let file = folder.join("desktop.log");
    fs::create_dir_all(folder)?;
    if fs::metadata(&file).is_ok_and(|file| file.len() + entry.len() as u64 > max_size) {
        fs::rename(&file, folder.join("desktop.old.log"))?;
    }
    OpenOptions::new().create(true).append(true).open(&file)?.write_all(entry.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_starts_over_when_it_is_full_and_one_more_is_kept() {
        let folder = std::env::temp_dir().join(format!("pi-code-log-{}", std::process::id()));
        let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap_or_default();
        for (entry, log, old) in [
            ("one\n", "one\n", ""),
            ("two\n", "one\ntwo\n", ""),
            ("three\n", "three\n", "one\ntwo\n"),
            ("longer than all\n", "longer than all\n", "three\n"),
            ("four\n", "four\n", "longer than all\n"),
        ] {
            append(&folder, entry, 10).unwrap();
            assert_eq!((read("desktop.log").as_str(), read("desktop.old.log").as_str()), (log, old));
        }
        fs::remove_dir_all(&folder).unwrap();
    }
}
