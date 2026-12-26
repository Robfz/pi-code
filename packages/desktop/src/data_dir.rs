//! The files the app keeps: JSON, one per server and purpose, or one for all servers.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Global};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The folder the app keeps its files in. While it isn't set, as in tests, nothing is written.
pub struct DataDir(pub PathBuf);

impl Global for DataDir {}

/// The file for `purpose` about the server at `origin`.
pub fn file(purpose: &str, origin: &str, cx: &App) -> Option<PathBuf> {
    let name = format!("{}.json", utf8_percent_encode(origin, NON_ALPHANUMERIC));
    cx.try_global::<DataDir>().map(|dir| dir.0.join(purpose).join(name))
}

/// The file `name` for what is the same with every server.
pub fn app_file(name: &str, cx: &App) -> Option<PathBuf> {
    cx.try_global::<DataDir>().map(|dir| dir.0.join(format!("{name}.json")))
}

/// What `file` holds, or the default if it is missing or damaged.
pub fn read<T: DeserializeOwned + Default>(file: &Path) -> T {
    fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

pub fn write(file: &Path, content: &impl Serialize) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    // Renamed into place, so a crash can't leave half a file. Another instance has its own.
    let partial = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&partial, serde_json::to_vec(content)?)?;
    fs::rename(partial, file)
}

/// A folder for the files of a test, removed at its end.
#[cfg(test)]
pub struct TestDir(pub PathBuf);

#[cfg(test)]
impl TestDir {
    /// Makes the app in `cx` keep its files in it.
    pub fn new(name: &str, cx: &mut gpui_kit::TestAppContext) -> Self {
        let path = std::env::temp_dir().join(format!("pi-code-{name}-{}", std::process::id()));
        cx.update(|cx| cx.set_global(DataDir(path.clone())));
        Self(path)
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
