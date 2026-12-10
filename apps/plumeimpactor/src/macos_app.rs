//! The Mac's Dock icon: there while the main window is open, gone while Sidelight waits in the menu bar. Opening
//! Sidelight again (from the Dock, Finder or Spotlight) while it has no window brings one back.

#[cfg(target_os = "macos")]
mod dock {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    /// Whether Sidelight was the app in front at the last look.
    static WAS_IN_FRONT: AtomicBool = AtomicBool::new(false);

    /// AppKit answers only on the main thread, where the window's updates run.
    fn app() -> Option<Retained<NSApplication>> {
        MainThreadMarker::new().map(NSApplication::sharedApplication)
    }

    pub(crate) fn show_in_dock(shown: bool) {
        let Some(app) = app() else {
            log::warn!("The Dock icon can only change on the main thread");
            return;
        };
        let policy = if shown {
            NSApplicationActivationPolicy::Regular
        } else {
            NSApplicationActivationPolicy::Accessory
        };
        if !app.setActivationPolicy(policy) {
            log::warn!("macOS didn't show or hide the Dock icon");
        }
    }

    /// Notes whether Sidelight is in front now, so `came_to_front` counts only later changes.
    pub(crate) fn note_front() {
        if let Some(app) = app() {
            WAS_IN_FRONT.store(app.isActive(), Relaxed);
        }
    }

    /// True once each time Sidelight comes to the front.
    pub(crate) fn came_to_front() -> bool {
        let Some(app) = app() else {
            return false;
        };
        let in_front = app.isActive();
        let was = WAS_IN_FRONT.swap(in_front, Relaxed);
        in_front && !was
    }
}

#[cfg(target_os = "macos")]
pub(crate) use dock::{came_to_front, note_front, show_in_dock};

#[cfg(not(target_os = "macos"))]
pub(crate) fn show_in_dock(_shown: bool) {}

#[cfg(not(target_os = "macos"))]
pub(crate) fn note_front() {}
