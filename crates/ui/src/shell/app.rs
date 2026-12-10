//! NSApplication: lifecycle, files, single instance, shared state of the main thread.
#![allow(unsafe_code)]
use super::frame::Core;
use super::window::Win;
use super::{App, AppEvent, Ctx, RunOpts, frame, menu, plat, window};
use crate::core::{Event, ImeState, Ui, Waker, WindowId, WindowOpts};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use pn_base::{Rect, Result, Vec2, logi, vec2};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// Work a frame asked for that must not run inside it (it would spin the run loop or re-enter).
pub(super) enum Request {
    DragWindow,
    TitleAction,
    DragFiles(Vec<PathBuf>),
    /// The system's panel for printing a PDF.
    Print(PathBuf),
    FullScreen(WindowId),
    Close(WindowId),
    Quit,
    Edr(WindowId, bool),
    Open(WindowId, String, WindowOpts),
    Update(WindowId, WindowOpts),
    CloseWindow(WindowId),
}
/// State of the main thread. Only touched between AppKit callbacks, never across one.
pub(super) struct Shared {
    pub core: RefCell<Option<Box<Core>>>,
    /// The main window first.
    pub wins: RefCell<Vec<Win>>,
    /// Windows that could not be opened (their display is gone).
    pub refused: RefCell<Vec<WindowId>>,
    /// Window the pointer was seen in last, and window of the text being edited.
    pub pointer_win: Cell<WindowId>,
    pub ime_win: Cell<WindowId>,
    /// A drag from widget to widget is followed into other windows.
    pub dragging: Cell<bool>,
    pub events: RefCell<Vec<Event>>,
    pub app_events: RefCell<Vec<AppEvent>>,
    pub requests: RefCell<Vec<Request>>,
    /// Last mouse event, for window drags and dragging sessions.
    pub mouse_event: RefCell<Option<Retained<NSEvent>>>,
    /// Text editor state of the last frame, updated by the input method in between.
    pub ime: RefCell<Option<ImeState>>,
    pub pointer: Cell<Vec2>,
    pub captured: Cell<bool>,
    pub accept_files: Cell<bool>,
    pub first_click: RefCell<Vec<(WindowId, Rect)>>,
    pub want: Cell<bool>,
    pub in_frame: Cell<bool>,
    pub visible: Cell<bool>,
    pub quitting: Cell<bool>,
    pub timer: Cell<u64>,
    pub idle: Cell<u32>,
    pub lock: RefCell<Option<std::fs::File>>,
    pub make: RefCell<Option<Make>>,
    pub opts: RefCell<RunOpts>,
    pub menu: RefCell<menu::MenuState>,
    pub delegate: RefCell<Option<Retained<Delegate>>>,
}
pub(super) type Make = Box<dyn FnOnce(&mut Ctx) -> Box<dyn App>>;
thread_local! {
    static G: Shared = Shared {
        core: RefCell::new(None),
        wins: RefCell::new(vec![]),
        refused: RefCell::new(vec![]),
        pointer_win: Cell::new(WindowId::MAIN),
        ime_win: Cell::new(WindowId::MAIN),
        dragging: Cell::new(false),
        events: RefCell::new(vec![]),
        app_events: RefCell::new(vec![]),
        requests: RefCell::new(vec![]),
        mouse_event: RefCell::new(None),
        ime: RefCell::new(None),
        pointer: Cell::new(vec2(-1e4, -1e4)),
        captured: Cell::new(false),
        accept_files: Cell::new(false),
        first_click: RefCell::new(vec![]),
        want: Cell::new(false),
        in_frame: Cell::new(false),
        visible: Cell::new(true),
        quitting: Cell::new(false),
        timer: Cell::new(0),
        idle: Cell::new(0),
        lock: RefCell::new(None),
        make: RefCell::new(None),
        opts: RefCell::new(RunOpts::default()),
        menu: RefCell::new(menu::MenuState::default()),
        delegate: RefCell::new(None),
    };
}
pub(super) fn g<R>(f: impl FnOnce(&Shared) -> R) -> R {
    G.with(f)
}
static WAKE: AtomicBool = AtomicBool::new(false);
/// Schedules a frame from any thread; many calls before the next frame are one.
pub(super) fn waker() -> Waker {
    Waker::new(|| {
        if !WAKE.swap(true, Ordering::AcqRel) {
            dispatch2::DispatchQueue::main().exec_async(|| {
                WAKE.store(false, Ordering::Release);
                push(Event::Tick);
            });
        }
    })
}
/// Queue an event and make sure a frame handles it.
pub(super) fn push(e: Event) {
    g(|s| s.events.borrow_mut().push(e));
    frame::request();
}
pub(super) fn push_app(e: AppEvent) {
    g(|s| s.app_events.borrow_mut().push(e));
    frame::request();
}

#[derive(Default)]
pub(super) struct DelegateIvars {}
define_class!(
    // SAFETY: NSObject has no subclassing requirements and Delegate does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "PounceAppDelegate"]
    #[ivars = DelegateIvars]
    pub(super) struct Delegate;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the signatures below match the protocol.
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _n: &NSNotification) {
            start(self.mtm());
        }
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn after_last_window(&self, _a: &NSApplication) -> bool {
            true
        }
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _a: &NSApplication) -> NSApplicationTerminateReply {
            if may_quit() { NSApplicationTerminateReply::TerminateNow } else { NSApplicationTerminateReply::TerminateCancel }
        }
        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _n: &NSNotification) {
            window::save_frame(WindowId::MAIN);
            frame::with_core(|c| c.app.event(AppEvent::WillQuit, &mut c.ui));
        }
        #[unsafe(method(applicationDidBecomeActive:))]
        fn did_become_active(&self, _n: &NSNotification) {
            push_app(AppEvent::Active(true));
        }
        #[unsafe(method(applicationDidResignActive:))]
        fn did_resign_active(&self, _n: &NSNotification) {
            push_app(AppEvent::Active(false));
        }
        #[unsafe(method(applicationDidChangeScreenParameters:))]
        fn screens_changed(&self, _n: &NSNotification) {
            push_app(AppEvent::ScreenChanged);
        }
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _a: &NSApplication, visible: bool) -> bool {
            if !visible {
                window::show(true);
                push_app(AppEvent::Reopen);
            }
            true
        }
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _a: &NSApplication, urls: &NSArray<NSURL>) {
            let (files, links): (Vec<_>, Vec<_>) = urls.iter().partition(|u| u.isFileURL());
            let files: Vec<PathBuf> = files.iter().filter_map(|u| u.path()).map(|p| PathBuf::from(p.to_string())).collect();
            if !files.is_empty() {
                push_app(AppEvent::OpenFiles(files));
            }
            let links: Vec<String> = links.iter().filter_map(|u| u.absoluteString()).map(|s| s.to_string()).collect();
            if !links.is_empty() {
                push_app(AppEvent::OpenLinks(links));
            }
        }
        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn secure_state(&self, _a: &NSApplication) -> bool {
            true
        }
    }

    impl Delegate {
        #[unsafe(method(pounceEvent:reply:))]
        fn apple_event(&self, event: &AnyObject, reply: &AnyObject) {
            // SAFETY: the system calls this with an event and its reply, on the main thread.
            unsafe { super::apple::event(event, reply) }
        }
        #[unsafe(method(pounceTick:))]
        fn tick(&self, link: &AnyObject) {
            let id = window::of_link(link).unwrap_or_default();
            if let Some((at, lasts)) = window::refresh_of(id).filter(|_| id.is_main()) {
                crate::presented::begins(at, lasts)
            }
            frame::tick(id);
            crate::presented::ends()
        }
        #[unsafe(method(pounceCommand:))]
        fn command(&self, sender: &NSMenuItem) {
            if let Some(id) = menu::command_of(sender.tag()) {
                push(Event::Command(id));
            }
        }
        #[unsafe(method(pounceOpen:))]
        fn open_note(&self, n: &NSNotification) {
            // Files of a second start of the application.
            let files: Vec<PathBuf> = n
                .object()
                .and_then(|o| o.downcast::<NSString>().ok())
                .map(|s| s.to_string().lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect())
                .unwrap_or_default();
            window::show(true);
            if !files.is_empty() {
                push_app(AppEvent::OpenFiles(files));
            }
        }
        #[unsafe(method(pounceDisplayOptions:))]
        fn display_options(&self, _n: &NSNotification) {
            push_app(AppEvent::ScreenChanged);
        }
        #[unsafe(method(pounceUnmount:))]
        fn unmount(&self, n: &NSNotification) {
            // SAFETY: a constant of AppKit.
            let key = unsafe { NSWorkspaceVolumeURLKey };
            let url = n.userInfo().and_then(|u| u.objectForKey(key)).and_then(|u| u.downcast::<NSURL>().ok());
            let Some(path) = url.and_then(|u| u.path()).map(|p| PathBuf::from(p.to_string())) else { return };
            // SAFETY: a constant of AppKit.
            let gone = unsafe { NSWorkspaceDidUnmountNotification };
            let e = if &*n.name() == gone { AppEvent::Unmounted(path) } else { AppEvent::WillUnmount(path) };
            // the system goes on when this returns
            if frame::with_core(|c| c.app.event(e.clone(), &mut c.ui)).is_none() {
                push_app(e);
            }
        }
        #[unsafe(method(pounceSleep:))]
        fn sleeps(&self, n: &NSNotification) {
            // SAFETY: a constant of AppKit.
            let woke = unsafe { NSWorkspaceDidWakeNotification };
            let e = if &*n.name() == woke { AppEvent::Woke } else { AppEvent::WillSleep };
            // the Mac sleeps when this returns
            if frame::with_core(|c| c.app.event(e.clone(), &mut c.ui)).is_none() {
                push_app(e);
            }
        }
        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, item: &NSMenuItem) -> bool {
            menu::validate(item)
        }
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, m: &NSMenu) {
            menu::refresh(m);
        }
    }

    // SAFETY: menuNeedsUpdate: above has the right signature.
    unsafe impl NSMenuDelegate for Delegate {}
);
impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Delegate> {
        let this = Delegate::alloc(mtm).set_ivars(DelegateIvars::default());
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
}
pub(super) fn delegate() -> Option<Retained<Delegate>> {
    g(|s| s.delegate.borrow().clone())
}
/// Ask the application whether it may quit; remembers a yes.
pub(super) fn may_quit() -> bool {
    if g(|s| s.quitting.get()) {
        return true;
    }
    let ok = frame::with_core(|c| c.app.may_quit(&mut c.ui)).unwrap_or(true);
    if ok {
        g(|s| s.quitting.set(true));
    } else {
        frame::request();
    }
    ok
}
pub(super) fn run(opts: RunOpts, make: Make) -> Result<()> {
    let mtm = MainThreadMarker::new().ok_or_else(|| pn_base::anyhow!("the interface runs on the main thread"))?;
    if opts.single_instance && !single_instance(&opts) {
        logi!("shell", "already running: handed over");
        return Ok(());
    }
    crate::render::ahead();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let d = Delegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*d)));
    g(|s| {
        *s.opts.borrow_mut() = opts;
        *s.make.borrow_mut() = Some(make);
        *s.delegate.borrow_mut() = Some(d);
    });
    // Key releases while ⌘ is held never reach views; a monitor sees all of them.
    let mon = RcBlock::new(|e: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event.
        super::input::key_up(unsafe { e.as_ref() });
        e.as_ptr()
    });
    // SAFETY: the handler returns the event it was given.
    let _keep = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyUp, &mon) };
    app.run();
    Ok(())
}
/// Take the instance lock. If another process has it, wake that one with our files.
fn single_instance(o: &RunOpts) -> bool {
    let dir = pn_base::support_dir();
    let _ = std::fs::create_dir_all(&dir);
    let name = format!("{}.lock", o.app_id);
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(&name)) else { return true };
    if f.try_lock().is_ok() {
        g(|s| *s.lock.borrow_mut() = Some(f));
        return true;
    }
    let files: Vec<String> = o.files.iter().map(|p| std::path::absolute(p).unwrap_or(p.clone()).to_string_lossy().into_owned()).collect();
    let c = NSDistributedNotificationCenter::defaultCenter();
    let n = NSString::from_str(&format!("{}.open", o.app_id));
    // SAFETY: plain strings; delivered immediately so that the process may exit.
    unsafe { c.postNotificationName_object_userInfo_deliverImmediately(&n, Some(&NSString::from_str(&files.join("\n"))), None, true) };
    false
}
/// How the system draws what it draws itself: menus, questions, the buttons of the window.
pub(super) fn appearance(mtm: MainThreadMarker, light: bool) {
    // SAFETY: constants of AppKit.
    let name = unsafe { if light { NSAppearanceNameAqua } else { NSAppearanceNameDarkAqua } };
    NSApplication::sharedApplication(mtm).setAppearance(NSAppearance::appearanceNamed(name).as_deref());
}
fn start(mtm: MainThreadMarker) {
    let opts = g(|s| s.opts.borrow().clone());
    let Some(d) = delegate() else { return };
    super::apple::install(&d);
    let app = NSApplication::sharedApplication(mtm);
    appearance(mtm, false);
    // Files of later starts, and system display options (reduced motion, contrast).
    let open = NSString::from_str(&format!("{}.open", opts.app_id));
    // SAFETY: the observer lives as long as the process and implements the selectors.
    unsafe {
        let c = NSDistributedNotificationCenter::defaultCenter();
        c.addObserver_selector_name_object_suspensionBehavior(
            &d,
            sel!(pounceOpen:),
            Some(&open),
            None,
            NSNotificationSuspensionBehavior::DeliverImmediately,
        );
        c.addObserver_selector_name_object(&d, sel!(pounceDisplayOptions:), Some(&NSString::from_str("AppleInterfaceThemeChangedNotification")), None);
        let w = NSWorkspace::sharedWorkspace().notificationCenter();
        w.addObserver_selector_name_object(
            &d,
            sel!(pounceDisplayOptions:),
            Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
            None,
        );
        for name in [NSWorkspaceWillUnmountNotification, NSWorkspaceDidUnmountNotification] {
            w.addObserver_selector_name_object(&d, sel!(pounceUnmount:), Some(name), None);
        }
        for name in [NSWorkspaceWillSleepNotification, NSWorkspaceDidWakeNotification] {
            w.addObserver_selector_name_object(&d, sel!(pounceSleep:), Some(name), None);
        }
    }
    let mut ui = Ui::new(Box::new(plat::MacPlatform::new(mtm)));
    let Some(make) = g(|s| s.make.borrow_mut().take()) else { return };
    let a = make(&mut Ctx { ui: &mut ui, waker: waker() });
    let core = match Core::new(ui, a) {
        Ok(c) => c,
        Err(e) => {
            pn_base::loge!("shell", "cannot start the renderer: {e:#}");
            let al = NSAlert::new(mtm);
            al.setMessageText(&NSString::from_str(&opts.title));
            al.setInformativeText(&NSString::from_str(&format!("{e:#}")));
            al.runModal();
            app.terminate(None);
            return;
        }
    };
    g(|s| *s.core.borrow_mut() = Some(Box::new(core)));
    menu::build(mtm);
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        plat::set_dock_icon(mtm, opts.icon);
    }
    window::create(mtm, &opts);
    if !opts.files.is_empty() {
        push_app(AppEvent::OpenFiles(opts.files.clone()));
    }
    window::show(opts.activate);
    if let Some(t) = opts.auto_close {
        after(t, || {
            g(|s| s.quitting.set(true));
            if let Some(m) = MainThreadMarker::new() {
                NSApplication::sharedApplication(m).terminate(None);
            }
        });
    }
}
/// Run on the main thread after some seconds.
pub(super) fn after(secs: f32, f: impl FnOnce() + Send + 'static) {
    let t = dispatch2::DispatchTime::try_from(std::time::Duration::from_secs_f32(secs.max(0.0)));
    if let Ok(t) = t {
        let _ = dispatch2::DispatchQueue::main().after(t, f);
    }
}
