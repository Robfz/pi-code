//! What gpui doesn't offer: the Dock badge, permission to show it, the key behind a keystroke, and downloads.

use std::sync::{Mutex, MutexGuard};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, ProtocolObject};
use objc2::{AnyThread as _, DefinedClass as _, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSEventType};
use objc2_foundation::{
    NSBundle, NSData, NSError, NSHTTPURLResponse, NSObjectProtocol, NSString, NSURL, NSURLRequest,
    NSURLSession, NSURLSessionConfiguration, NSURLSessionDataDelegate, NSURLSessionDataTask,
    NSURLSessionDelegate, NSURLSessionTask, NSURLSessionTaskDelegate,
};
use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

use crate::keymap::Physical;

/// Shows `count` on the app's Dock icon, or nothing for 0.
pub fn set_dock_badge(count: usize) {
    // Tests run off the main thread, without a Dock icon.
    let Some(main_thread) = MainThreadMarker::new() else { return };
    let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
    NSApplication::sharedApplication(main_thread).dockTile().setBadgeLabel(label.as_deref());
}

/// The key of the press that the app is handling, and whether it repeats as it is held down: gpui handles one
/// within the event of macOS. None for anything else.
pub fn pressed_key() -> Option<(Physical, bool)> {
    #[cfg(test)]
    if let Some(pressed) = PRESSED.get() {
        return Some(pressed);
    }
    let event = NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent()?;
    // The others have no key, and AppKit raises an exception when asked for it.
    (event.r#type() == NSEventType::KeyDown).then(|| {
        let shift = event.modifierFlags().contains(NSEventModifierFlags::Shift);
        (Physical { code: event.keyCode(), shift }, event.isARepeat())
    })
}

#[cfg(test)]
thread_local! {
    /// The key that is pressed in this test, as macOS would have it.
    pub static PRESSED: std::cell::Cell<Option<(Physical, bool)>> = const { std::cell::Cell::new(None) };
}

/// Whether macOS takes notifications from this process: only from one in a bundle.
pub fn can_notify() -> bool {
    // Tests have gpui's test platform instead.
    cfg!(test) || NSBundle::mainBundle().bundleIdentifier().is_some()
}

/// Resolves once the user has allowed or refused notifications; macOS asks only the first time.
/// gpui asks too, but not for the badge, which macOS then hides.
/// Needs `can_notify`: the notification center aborts a process that isn't in a bundle.
pub async fn authorize_notifications() {
    if cfg!(test) {
        return;
    }
    let (sender, answered) = async_channel::bounded(1);
    // The call can wait for the notification service.
    std::thread::spawn(move || {
        let completion = RcBlock::new(move |_: Bool, _: *mut NSError| {
            let _ = sender.try_send(());
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge,
                &completion,
            );
    });
    let _ = answered.recv().await;
}

/// How long a download may take in all, in seconds.
const DOWNLOAD_TIME: f64 = 60.;

/// Fetches a file over HTTPS, without cookies and leaving nothing on disk. None when that fails, takes too
/// long or leads elsewhere, or when it has more than `max` bytes.
pub async fn download(url: &str, max: usize) -> Option<Vec<u8>> {
    #[cfg(test)]
    if let Some(file) = crate::views::renders::download(url) {
        return file;
    }
    fetch(url, max, DOWNLOAD_TIME, |scheme| scheme == "https").await
}

/// Fetches a file from a URL with a scheme that is `allowed`, as are those it leads to.
async fn fetch(url: &str, max: usize, seconds: f64, allowed: fn(&str) -> bool) -> Option<Vec<u8>> {
    let (done, fetched) = async_channel::bounded(1);
    {
        let url = NSURL::URLWithString(&NSString::from_str(url)).filter(|url| has_scheme(url, allowed))?;
        let delegate = Download::new(max, allowed, done);
        let configuration = NSURLSessionConfiguration::ephemeralSessionConfiguration();
        configuration.setTimeoutIntervalForResource(seconds);
        // SAFETY: without a queue, the session makes one that calls the delegate a call at a time.
        let session = unsafe {
            NSURLSession::sessionWithConfiguration_delegate_delegateQueue(
                &configuration,
                Some(ProtocolObject::from_ref(&*delegate)),
                None,
            )
        };
        session.dataTaskWithURL(&url).resume();
        // It holds the delegate until then.
        session.finishTasksAndInvalidate();
    }
    fetched.recv().await.ok()?
}

fn has_scheme(url: &NSURL, allowed: fn(&str) -> bool) -> bool {
    url.scheme().is_some_and(|scheme| allowed(&scheme.to_string().to_lowercase()))
}

struct Received {
    max: usize,
    allowed: fn(&str) -> bool,
    /// None once it is more than `max`, or led where it may not.
    bytes: Mutex<Option<Vec<u8>>>,
    done: async_channel::Sender<Option<Vec<u8>>>,
}

impl Received {
    fn bytes(&self) -> MutexGuard<'_, Option<Vec<u8>>> {
        self.bytes.lock().unwrap_or_else(|error| error.into_inner())
    }
}

define_class!(
    /// Takes in a download as it comes, so that no more of it is held or fetched than may be.
    // SAFETY: `NSObject` has no requirements for its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = Received]
    struct Download;

    unsafe impl NSObjectProtocol for Download {}

    unsafe impl NSURLSessionDelegate for Download {}

    unsafe impl NSURLSessionTaskDelegate for Download {
        #[unsafe(method(URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:))]
        fn redirected(
            &self,
            _: &NSURLSession,
            task: &NSURLSessionTask,
            _: &NSHTTPURLResponse,
            request: &NSURLRequest,
            go_on: &DynBlock<dyn Fn(*mut NSURLRequest)>,
        ) {
            if request.URL().is_some_and(|url| has_scheme(&url, self.ivars().allowed)) {
                go_on.call((std::ptr::from_ref(request).cast_mut(),));
            } else {
                self.ivars().bytes().take();
                task.cancel();
                go_on.call((std::ptr::null_mut(),));
            }
        }

        #[unsafe(method(URLSession:task:didCompleteWithError:))]
        fn completed(&self, _: &NSURLSession, _: &NSURLSessionTask, error: Option<&NSError>) {
            let bytes = self.ivars().bytes().take().filter(|_| error.is_none());
            let _ = self.ivars().done.try_send(bytes);
        }
    }

    unsafe impl NSURLSessionDataDelegate for Download {
        #[unsafe(method(URLSession:dataTask:didReceiveData:))]
        fn received(&self, _: &NSURLSession, task: &NSURLSessionDataTask, data: &NSData) {
            let mut received = self.ivars().bytes();
            if received.as_ref().is_some_and(|bytes| bytes.len() + data.length() > self.ivars().max) {
                received.take();
                task.cancel();
            }
            if let Some(bytes) = &mut *received {
                bytes.extend(data.to_vec());
            }
        }
    }
);

impl Download {
    fn new(
        max: usize,
        allowed: fn(&str) -> bool,
        done: async_channel::Sender<Option<Vec<u8>>>,
    ) -> Retained<Self> {
        let received = Received { max, allowed, bytes: Mutex::new(Some(Vec::new())), done };
        // SAFETY: `init` of `NSObject` can be called on it.
        unsafe { msg_send![super(Self::alloc().set_ivars(received)), init] }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use futures_lite::future::block_on;

    use super::fetch;

    /// A server with a file, one without an end, one that never comes, and ways to them. Counts what it
    /// sent.
    fn serve() -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let sent = Arc::new(AtomicUsize::new(0));
        let count = sent.clone();
        std::thread::spawn(move || {
            for mut client in listener.incoming().map_while(Result::ok) {
                let count = count.clone();
                std::thread::spawn(move || {
                    let mut request = String::new();
                    let mut lines = BufReader::new(client.try_clone().unwrap());
                    lines.read_line(&mut request).unwrap();
                    while lines.read_line(&mut String::new()).is_ok_and(|length| length > 2) {}
                    let path = request.split(' ').nth(1).unwrap();
                    let head = match path {
                        "/file" => "200 OK\r\nContent-Length: 5\r\n\r\nhello",
                        "/way" => "302 Found\r\nLocation: /file\r\nContent-Length: 0\r\n\r\n",
                        "/out" => "302 Found\r\nLocation: ftp://127.0.0.1/file\r\nContent-Length: 0\r\n\r\n",
                        "/never" => "200 OK\r\nContent-Length: 5\r\n\r\nhe",
                        _ => "200 OK\r\n\r\n",
                    };
                    let _ = client.write_all(format!("HTTP/1.1 {head}").as_bytes());
                    if path == "/never" {
                        std::thread::sleep(Duration::from_secs(600));
                    }
                    while path == "/endless" && client.write_all(&[7; 1 << 16]).is_ok() {
                        count.fetch_add(1 << 16, Ordering::Relaxed);
                    }
                });
            }
        });
        (address, sent)
    }

    #[test]
    fn a_download_is_bounded_in_size_and_time_and_stays_where_it_may() {
        let (address, sent) = serve();
        let get = |path: &str, max, seconds| {
            block_on(fetch(&format!("{address}{path}"), max, seconds, |scheme| scheme == "http"))
        };
        assert_eq!(get("/file", 5, 60.).as_deref(), Some(&b"hello"[..]));
        assert_eq!(get("/file", 4, 60.), None);
        assert_eq!(get("/way", 5, 60.).as_deref(), Some(&b"hello"[..]));
        assert_eq!(get("/out", 5, 60.), None);
        let start = Instant::now();
        assert_eq!(get("/endless", 1 << 20, 600.), None);
        assert!(sent.load(Ordering::Relaxed) < 100 << 20, "{}", sent.load(Ordering::Relaxed));
        assert_eq!(get("/never", 5, 1.), None);
        assert!(start.elapsed() < Duration::from_secs(120));
        // Not even asked for.
        assert_eq!(block_on(fetch(&format!("{address}/file"), 5, 60., |scheme| scheme == "https")), None);
    }
}
