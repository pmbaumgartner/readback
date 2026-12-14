//! The documents macOS asks the app to open: Finder's Open and Open With, a double-click
//! with Readback as the default app and a drop on the Dock icon. Each arrives as an
//! open-documents Apple Event, which winit does not handle.
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject},
    sel,
};
use objc2_app_kit::NSApplicationWillFinishLaunchingNotification;
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter,
};
use readback_backend::{events::Registry, paths::DocumentPath};
use std::{
    path::PathBuf,
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    },
};
static INSTALL: Once = Once::new();
static CONTEXT: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();
pub fn attach(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
}
static REOPEN: AtomicBool = AtomicBool::new(false);
pub fn take_reopen() -> bool {
    REOPEN.swap(false, Ordering::Relaxed)
}
const REOPEN_APPLICATION: u32 = u32::from_be_bytes(*b"rapp");

/// `kCoreEventClass`, `kAEOpenDocuments` and `keyDirectObject`.
const CORE_EVENTS: u32 = u32::from_be_bytes(*b"aevt");
const OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReadbackOpenDocuments"]
    #[ivars = Registry]
    struct OpenDocuments;

    impl OpenDocuments {
        #[unsafe(method(willFinishLaunching:))]
        fn will_finish_launching(&self, _: &NSNotification) {
            let handler: &AnyObject = self.as_ref();
            let manager = NSAppleEventManager::sharedAppleEventManager();
            // SAFETY: the selector names the method below, which takes the event and its
            // reply, and this object lives as long as the app.
            let _: () = unsafe {
                msg_send![
                    &*manager,
                    setEventHandler: handler,
                    andSelector: sel!(openDocuments:withReply:),
                    forEventClass: CORE_EVENTS,
                    andEventID: OPEN_DOCUMENTS
                ]
            };
            let _: () = unsafe {
                msg_send![&*manager, setEventHandler: handler,
                    andSelector: sel!(reopen:withReply:),
                    forEventClass: CORE_EVENTS, andEventID: REOPEN_APPLICATION]
            };
        }

        #[unsafe(method(reopen:withReply:))]
        fn reopen(&self, _: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            REOPEN.store(true, Ordering::Relaxed);
            if let Some(ctx) = CONTEXT.get() { ctx.request_repaint(); }
        }

        #[unsafe(method(openDocuments:withReply:))]
        fn open_documents(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            for path in paths(event) {
                match DocumentPath::resolve(&path) {
                    Ok(target) => {
                        self.ivars().open(&target);
                    }
                    Err(e) => log::warn!("macOS asked to open {}: {e}", path.display()),
                }
            }
        }
    }
);

/// The files an open-documents event names.
fn paths(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    // SAFETY: paramDescriptorForKeyword: takes a four-character code and returns a
    // descriptor or nil.
    let list: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
    let Some(list) = list else {
        return vec![];
    };
    (1..=list.numberOfItems())
        .filter_map(|i| list.descriptorAtIndex(i)?.fileURLValue()?.path())
        .map(|path| PathBuf::from(path.to_string()))
        .collect()
}

/// Hand each Markdown document macOS asks the app to open to the registry, which keeps
/// it for the window until one subscribes. Call before eframe starts, on the main thread.
pub fn listen(registry: Registry) {
    let Some(mtm) = MainThreadMarker::new() else {
        log::error!("Finder cannot open documents: not started on the main thread");
        return;
    };
    INSTALL.call_once(|| {
        let this = OpenDocuments::alloc(mtm).set_ivars(registry);
        // SAFETY: NSObject's init on a freshly allocated object.
        let observer: Retained<OpenDocuments> = unsafe { msg_send![super(this), init] };
        // NSApplication installs its own handler while it finishes launching, replacing one
        // installed earlier, and the launch's documents arrive right after: install it then.
        // SAFETY: the selector names the method above, which takes the notification.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &observer,
                sel!(willFinishLaunching:),
                Some(NSApplicationWillFinishLaunchingNotification),
                None,
            );
        }
        // Neither the notification center nor the event manager keeps it alive.
        std::mem::forget(observer);
    });
}
