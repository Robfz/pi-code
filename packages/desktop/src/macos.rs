//! What gpui doesn't offer: the Dock badge, and permission to show it.

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::runtime::Bool;
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

/// Shows `count` on the app's Dock icon, or nothing for 0.
pub fn set_dock_badge(count: usize) {
    // Tests run off the main thread, without a Dock icon.
    let Some(main_thread) = MainThreadMarker::new() else { return };
    let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
    NSApplication::sharedApplication(main_thread).dockTile().setBadgeLabel(label.as_deref());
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
