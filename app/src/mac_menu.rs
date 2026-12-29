//! "About BridgeCraft" in the Mac's own menu opens our window. Without this it
//! opens the system's, which can only show a name and a version. Also what our own menu asks of the Mac.
//! All unsafe code of the app is in this file and in graphics.rs.
use eframe::egui;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSMenuItem};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ASKED: AtomicBool = AtomicBool::new(false);
/// Whether About was chosen since the last call.
pub fn about_asked() -> bool { ASKED.swap(false, Relaxed) }

define_class!(
    // SAFETY: NSObject asks nothing special of its subclasses, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[ivars = egui::Context]
    struct AboutTarget;

    impl AboutTarget {
        #[unsafe(method(showAbout:))]
        fn show_about(&self, _sender: Option<&AnyObject>) {
            ASKED.store(true, Relaxed);
            self.ivars().request_repaint();
        }
    }
);

impl AboutTarget {
    fn new(ctx: egui::Context) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ctx);
        // SAFETY: `init` of NSObject has this signature.
        unsafe { msg_send![super(this), init] }
    }
}

/// Puts the window in the Dock.
pub fn minimize() {
    let Some(app) = MainThreadMarker::new().map(NSApplication::sharedApplication) else { return };
    if let Some(window) = app.keyWindow().or_else(|| app.mainWindow()) { window.miniaturize(None) }
}

/// Call this once the window library has made its menu.
pub fn take_over_about(ctx: &egui::Context) {
    let Some(menu) = MainThreadMarker::new().and_then(|m| NSApplication::sharedApplication(m).mainMenu()) else { return };
    let system = Some(sel!(orderFrontStandardAboutPanel:));
    let Some(about) = menu.itemArray().iter().filter_map(|i| i.submenu()).flat_map(|m| m.itemArray().to_vec()).find(|i| i.action() == system) else { return };
    point_at(&about, AboutTarget::new(ctx.clone()));
}

fn point_at(item: &NSMenuItem, target: Retained<AboutTarget>) {
    // SAFETY: the target has a method of this name that takes a sender. A menu doesn't
    // keep its target alive, so this one is never freed. There is one for each run.
    unsafe {
        item.setTarget(Some(&target));
        item.setAction(Some(sel!(showAbout:)));
    }
    std::mem::forget(target);
}

/// Chooses About as a click would, for the pictures debug builds take.
#[cfg(debug_assertions)]
pub fn choose_about() {
    let Some(menu) = MainThreadMarker::new().and_then(|m| NSApplication::sharedApplication(m).mainMenu()) else { return };
    let Some(app) = menu.itemArray().iter().next().and_then(|i| i.submenu()) else { return };
    app.performActionForItemAtIndex(0);
}
