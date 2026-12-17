//! Windows: the main one and those `Ui::window` opens. Each has its own swapchain and display link.
#![allow(unsafe_code)]
use super::app::{self, Request, g};
use super::view::View;
use super::{AppEvent, RunOpts, frame};
use crate::core::{Display, Event, MouseButton, WindowId, WindowKind, WindowOpts, WindowView};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_quartz_core::{CADisplayLink, CAFrameRateRange};
use pn_base::{Vec2, vec2};
use pn_gpu::{DisplayCodes, Surface, profile_of};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) struct Win {
    pub id: WindowId,
    key: String,
    opts: WindowOpts,
    window: Retained<NSWindow>,
    view: Retained<View>,
    pub surface: Surface,
    link: Retained<CADisplayLink>,
    _delegate: Retained<WinDelegate>,
    pub waits: Cell<u32>,
    /// The person wants it closed.
    close: Cell<bool>,
}
/// Size in points, backing scale, EDR headroom, refresh rate.
pub(super) struct Viewport {
    pub size: Vec2,
    pub scale: f32,
    pub headroom: f32,
    pub hz: f32,
}

#[derive(Default)]
pub(super) struct WinIvars {
    id: Cell<u8>,
    full: Cell<bool>,
}
define_class!(
    // SAFETY: NSObject has no subclassing requirements and WinDelegate does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "PounceWindowDelegate"]
    #[ivars = WinIvars]
    pub(super) struct WinDelegate;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for WinDelegate {}

    // SAFETY: the signatures below match the protocol.
    unsafe impl NSWindowDelegate for WinDelegate {
        #[unsafe(method(windowShouldClose:))]
        fn should_close(&self, _w: &NSWindow) -> bool {
            self.may_close()
        }
        #[unsafe(method(windowDidBecomeKey:))]
        fn became_key(&self, _n: &NSNotification) {
            app::push(Event::WindowFocus(true));
        }
        #[unsafe(method(windowDidResignKey:))]
        fn resigned_key(&self, _n: &NSNotification) {
            app::push(Event::WindowFocus(false));
        }
        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn occlusion(&self, _n: &NSNotification) {
            let on = with(self.id(), |w| w.window.occlusionState().contains(NSWindowOcclusionState::Visible));
            if let Some(on) = on {
                g(|s| s.turns.borrow_mut().see(self.id(), on))
            }
            if self.id().is_main() {
                frame::set_visible(on.unwrap_or(true));
            } else if on == Some(true) {
                frame::request();
            }
        }
        #[unsafe(method(windowDidMove:))]
        fn moved(&self, _n: &NSNotification) {
            save_frame(self.id());
        }
        #[unsafe(method(windowDidChangeScreen:))]
        fn screen_changed(&self, _n: &NSNotification) {
            resized(self.id(), false);
            app::push_app(AppEvent::ScreenChanged);
        }
        #[unsafe(method(windowWillEnterFullScreen:))]
        fn will_enter_full(&self, _n: &NSNotification) {
            // The empty toolbar would become a bar of its own over our top bar.
            with(self.id(), |w| w.window.setToolbar(None));
        }
        #[unsafe(method(windowDidEnterFullScreen:))]
        fn entered_full(&self, _n: &NSNotification) {
            self.ivars().full.set(true);
            match self.id().is_main() {
                true => app::push_app(AppEvent::FullScreen(true)),
                false => frame::request(),
            }
        }
        #[unsafe(method(windowDidExitFullScreen:))]
        fn exited_full(&self, _n: &NSNotification) {
            self.ivars().full.set(false);
            if !self.id().is_main() {
                return frame::request();
            }
            with_win(|w| compact_title_bar(&w.window, self.mtm()));
            app::push_app(AppEvent::FullScreen(false));
        }
        #[unsafe(method(window:willUseFullScreenPresentationOptions:))]
        fn presentation(&self, _w: &NSWindow, _o: NSApplicationPresentationOptions) -> NSApplicationPresentationOptions {
            NSApplicationPresentationOptions::FullScreen
                | NSApplicationPresentationOptions::AutoHideMenuBar
                | NSApplicationPresentationOptions::AutoHideDock
        }
    }
);
impl WinDelegate {
    fn new(mtm: MainThreadMarker, id: WindowId) -> Retained<WinDelegate> {
        let this = WinDelegate::alloc(mtm).set_ivars(WinIvars { id: Cell::new(id.0), full: Cell::new(false) });
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
    fn id(&self) -> WindowId {
        WindowId(self.ivars().id.get())
    }
    fn may_close(&self) -> bool {
        if !self.id().is_main() {
            // The application stops building it, and then it goes.
            with(self.id(), |w| w.close.set(true));
            frame::request();
            return false;
        }
        if !app::may_quit() {
            return false;
        }
        let alone = g(|s| s.wins.borrow().len()) == 1;
        if !alone {
            // the others go with it
            g(|s| s.requests.borrow_mut().push(Request::Quit));
            frame::request();
        }
        alone
    }
}
/// Use a window.
pub(super) fn with<R>(id: WindowId, f: impl FnOnce(&Win) -> R) -> Option<R> {
    g(|s| s.wins.try_borrow().ok()?.iter().find(|w| w.id == id).map(f))
}
pub(super) fn with_win<R>(f: impl FnOnce(&Win) -> R) -> Option<R> {
    with(WindowId::MAIN, f)
}
/// Use every window.
pub(super) fn each(mut f: impl FnMut(&Win)) {
    g(|s| {
        if let Ok(w) = s.wins.try_borrow() {
            w.iter().for_each(&mut f);
        }
    })
}
pub(super) fn with_view<R>(id: WindowId, f: impl FnOnce(&View) -> R) -> Option<R> {
    let v = with(id, |w| w.view.clone())?;
    Some(f(&v))
}
pub(super) fn ns_window() -> Option<Retained<NSWindow>> {
    ns_window_of(WindowId::MAIN)
}
pub(super) fn ns_window_of(id: WindowId) -> Option<Retained<NSWindow>> {
    with(id, |w| w.window.clone())
}
/// Window with a display link (main thread).
pub(super) fn of_link(link: &objc2::runtime::AnyObject) -> Option<WindowId> {
    let mut id = None;
    each(|w| {
        if std::ptr::addr_eq(&*w.link, link) {
            id = Some(w.id);
        }
    });
    id
}
/// The refresh that the display link of a window is about: when it comes, and how long one lasts (host time, s).
pub(super) fn refresh_of(id: WindowId) -> Option<(f64, f64)> {
    with(id, |w| (w.link.targetTimestamp(), w.link.targetTimestamp() - w.link.timestamp()))
}
/// The next refresh of that display, also between two of them.
pub(super) fn next_refresh(id: WindowId) -> Option<(f64, f64)> {
    let (at, lasts) = refresh_of(id)?;
    Some((crate::presented::next(at, lasts, objc2_quartz_core::CACurrentMediaTime()), lasts))
}
/// Window under a point of the screen.
pub(super) fn at_screen(p: NSPoint) -> Option<WindowId> {
    let mtm = MainThreadMarker::new()?;
    let n = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(p, 0, mtm);
    let mut id = None;
    each(|w| {
        if w.window.windowNumber() == n {
            id = Some(w.id);
        }
    });
    id
}
/// The link that sets the pace is not ticking: the main window's, or any when that one is covered.
pub(super) fn paused() -> bool {
    let main = with_win(|w| seen(w).then(|| w.link.isPaused())).flatten();
    main.unwrap_or_else(|| {
        let mut all = true;
        each(|w| all &= w.link.isPaused());
        all
    })
}
pub(super) fn seen(w: &Win) -> bool {
    g(|s| s.turns.borrow().seen(w.id))
}
/// Pause or start the links. Those of covered windows stay paused, and those that still have a frame to show keep ticking.
pub(super) fn pause_links(on: bool) {
    each(|w| {
        let on = on && !g(|s| s.turns.borrow().pending(w.id)) || !seen(w);
        if w.link.isPaused() != on {
            w.link.setPaused(on);
        }
    });
}
fn compact_title_bar(w: &NSWindow, mtm: MainThreadMarker) {
    let tb = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &NSString::from_str("main"));
    w.setToolbar(Some(&tb));
    w.setToolbarStyle(NSWindowToolbarStyle::UnifiedCompact);
}
pub(super) fn create(mtm: MainThreadMarker, o: &RunOpts) {
    let screen =
        NSScreen::mainScreen(mtm).map(|s| s.visibleFrame()).unwrap_or(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 900.0)));
    let (w, h) = o.size.map_or((screen.size.width * 0.9, screen.size.height * 0.9), |(w, h)| (w as f64, h as f64));
    let (w, h) = (w.max(1180.0).min(screen.size.width), h.max(720.0).min(screen.size.height));
    let opts = WindowOpts { title: o.title.clone(), min: vec2(1180.0, 720.0), ..Default::default() };
    let win = make(mtm, WindowId::MAIN, "", &opts, centred(screen, w, h), titled());
    compact_title_bar(&win.window, mtm);
    // A saved frame for this display arrangement wins over the first-launch size.
    if o.size.is_none() {
        restore_frame(&win, mtm);
    }
    g(|s| s.wins.borrow_mut().insert(0, win));
    g(|s| s.turns.borrow_mut().open(WindowId::MAIN));
    resized(WindowId::MAIN, false);
}
/// Open a further window (outside of frames).
fn open(id: WindowId, key: &str, o: &WindowOpts) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let home = ns_window().and_then(|w| w.screen()).map(|s| screen_id(&s));
    let screens = NSScreen::screens(mtm);
    let win = match o.kind {
        WindowKind::Display(d) => {
            let Some(s) = screens.iter().find(|s| screen_id(s) == d) else {
                // not there any more: as if it had been closed
                g(|s| s.refused.borrow_mut().push(id));
                return frame::request();
            };
            let win = make(mtm, id, key, o, s.frame(), NSWindowStyleMask::Borderless);
            // Over the menu bar and the Dock of that display, on every space.
            win.window.setLevel(NSMainMenuWindowLevel + 1);
            win.window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
            win.window.setHasShadow(false);
            win.window.setFrame_display(s.frame(), false);
            win
        }
        WindowKind::Window => {
            let s = screens.iter().find(|s| Some(screen_id(s)) != home).or_else(|| NSScreen::mainScreen(mtm));
            let v = s.map(|s| s.visibleFrame()).unwrap_or(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 900.0)));
            let (w, h) = if o.size.x > 0.0 { (o.size.x as f64, o.size.y as f64) } else { (960.0, 600.0) };
            let win = make(mtm, id, key, o, centred(v, w.min(v.size.width), h.min(v.size.height)), titled());
            restore_frame(&win, mtm);
            win
        }
    };
    let w = win.window.clone();
    g(|s| s.wins.borrow_mut().push(win));
    g(|s| s.turns.borrow_mut().open(id));
    w.orderFrontRegardless();
    resized(id, false);
    frame::request();
}
/// Close a further window (outside of frames).
fn close(id: WindowId) {
    let Some(w) = g(|s| {
        let mut v = s.wins.borrow_mut();
        let k = v.iter().position(|w| w.id == id && !id.is_main())?;
        Some(v.remove(k))
    }) else {
        return;
    };
    g(|s| s.turns.borrow_mut().close(id));
    crate::presented::closed(id);
    w.link.invalidate();
    w.window.setDelegate(None);
    w.window.orderOut(None);
    w.window.close();
    if g(|s| s.pointer_win.get()) == id {
        g(|s| s.pointer_win.set(WindowId::MAIN));
        app::push(Event::Window(WindowId::MAIN));
    }
}
fn titled() -> NSWindowStyleMask {
    NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView
}
fn centred(s: NSRect, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(s.origin.x + (s.size.width - w) * 0.5, s.origin.y + (s.size.height - h) * 0.5), NSSize::new(w, h))
}
fn make(mtm: MainThreadMarker, id: WindowId, key: &str, o: &WindowOpts, r: NSRect, style: NSWindowStyleMask) -> Win {
    // SAFETY: released when closed is turned off below, so the Retained stays the owner.
    let win = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), r, style, NSBackingStoreType::Buffered, false)
    };
    // SAFETY: see above.
    unsafe { win.setReleasedWhenClosed(false) };
    win.setTitle(&NSString::from_str(&o.title));
    if style.contains(NSWindowStyleMask::Titled) {
        win.setTitlebarAppearsTransparent(true);
        win.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        win.setTabbingMode(NSWindowTabbingMode::Disallowed);
        win.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
        let (mw, mh) = if o.min.x > 0.0 { (o.min.x, o.min.y) } else { (480.0, 320.0) };
        win.setContentMinSize(NSSize::new(mw as f64, mh as f64));
    }
    win.setAcceptsMouseMovedEvents(true);
    win.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(14.0 / 255.0, 14.0 / 255.0, 14.0 / 255.0, 1.0)));
    win.setAnimationBehavior(NSWindowAnimationBehavior::None);
    let d = WinDelegate::new(mtm, id);
    win.setDelegate(Some(ProtocolObject::from_ref(&*d)));
    let view = View::new(mtm, NSRect::new(NSPoint::new(0.0, 0.0), r.size), id);
    let surface = Surface::new();
    // A further window is presented when its own display is ready: one more buffer never waits.
    surface.set_buffers(if id.is_main() { 2 } else { 3 });
    view.setLayer(Some(surface.layer()));
    view.setWantsLayer(true);
    view.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::DuringViewResize);
    view.setLayerContentsPlacement(NSViewLayerContentsPlacement::TopLeft);
    win.setContentView(Some(&view));
    win.makeFirstResponder(Some(&view));
    let target = app::delegate().expect("the application runs");
    // SAFETY: the delegate implements pounceTick: and lives as long as the process.
    let link = unsafe { view.displayLinkWithTarget_selector(&target, sel!(pounceTick:)) };
    link.setPreferredFrameRateRange(CAFrameRateRange::new(60.0, 120.0, 120.0));
    // SAFETY: the main run loop; common modes keep frames coming during menus and live resize.
    unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
    link.setPaused(true);
    Win {
        id,
        key: key.into(),
        opts: o.clone(),
        window: win,
        view,
        surface,
        link,
        _delegate: d,
        waits: Cell::new(0),
        close: Cell::new(false),
    }
}
/// Number of a display.
fn screen_id(s: &NSScreen) -> u32 {
    let d = s.deviceDescription();
    d.objectForKey(&NSString::from_str("NSScreenNumber")).and_then(|n| n.downcast::<NSNumber>().ok()).map_or(0, |n| n.unsignedIntValue())
}
pub(super) fn displays(mtm: MainThreadMarker) -> Vec<Display> {
    let home = ns_window().and_then(|w| w.screen()).map(|s| screen_id(&s));
    NSScreen::screens(mtm)
        .iter()
        .map(|s| Display {
            id: screen_id(&s),
            name: s.localizedName().to_string(),
            size: vec2(s.frame().size.width as f32, s.frame().size.height as f32),
            scale: s.backingScaleFactor() as f32,
            main: Some(screen_id(&s)) == home,
            hz: s.maximumFramesPerSecond() as f32,
            headroom: s.maximumPotentialExtendedDynamicRangeColorComponentValue().max(1.0) as f32,
            now: s.maximumExtendedDynamicRangeColorComponentValue().max(1.0) as f32,
            reference: s.maximumReferenceExtendedDynamicRangeColorComponentValue().max(0.0) as f32,
        })
        .collect()
}
/// Codes of a display, when they were looked at, and the profile that they are of.
struct Codes {
    id: u32,
    at: Instant,
    profile: Vec<u8>,
    codes: Option<Arc<DisplayCodes>>,
}
/// What a display makes of its codes. Its profile is looked at once a second (a calibration puts another one there), and worked out when it is another one.
pub(super) fn codes(mtm: MainThreadMarker, id: u32) -> Option<Arc<DisplayCodes>> {
    thread_local!(static KEPT: RefCell<Vec<Codes>> = const { RefCell::new(vec![]) });
    KEPT.with_borrow_mut(|v| {
        if let Some(x) = v.iter().find(|x| x.id == id && x.at.elapsed() < Duration::from_secs(1)) {
            return x.codes.clone();
        }
        let space = NSScreen::screens(mtm).iter().find(|s| screen_id(s) == id).and_then(|s| s.colorSpace()).and_then(|s| s.CGColorSpace());
        let profile = space.as_deref().map(profile_of).unwrap_or_default();
        let (at, i) = (Instant::now(), v.iter().position(|x| x.id == id));
        match i {
            Some(i) if v[i].profile == profile => v[i].at = at,
            Some(i) => v[i] = Codes { id, at, profile, codes: space.as_deref().and_then(DisplayCodes::of).map(Arc::new) },
            None => v.push(Codes { id, at, profile, codes: space.as_deref().and_then(DisplayCodes::of).map(Arc::new) }),
        }
        v[i.unwrap_or(v.len() - 1)].codes.clone()
    })
}
/// A further window as it is now.
pub(super) fn view_of(id: WindowId) -> Option<WindowView> {
    if g(|s| s.refused.borrow().contains(&id)) {
        return Some(WindowView { size: vec2(1.0, 1.0), scale: 1.0, p3: true, close: true });
    }
    with(id, |w| {
        let b = w.view.bounds().size;
        // its display was unplugged
        let gone = match w.opts.kind {
            WindowKind::Display(d) => w.window.screen().is_none_or(|s| screen_id(&s) != d),
            WindowKind::Window => false,
        };
        WindowView {
            size: vec2(b.width as f32, b.height as f32),
            scale: w.window.backingScaleFactor() as f32,
            p3: true,
            close: w.close.get() || gone,
        }
    })
}
/// Bring the window to the front.
pub(super) fn show(activate: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(w) = ns_window() else { return };
    if activate {
        w.makeKeyAndOrderFront(None);
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    } else {
        w.orderFrontRegardless();
    }
    frame::run();
}
/// Match the layer to the view.
pub(super) fn resized(id: WindowId, live: bool) {
    let changed = with(id, |w| {
        let b = w.view.bounds().size;
        let k = w.window.backingScaleFactor();
        let l = w.surface.layer();
        if l.contentsScale() != k {
            l.setContentsScale(k);
        }
        w.surface.set_size((b.width * k).round() as u32, (b.height * k).round() as u32)
    })
    .unwrap_or(false);
    if changed {
        g(|s| s.turns.borrow_mut().at_once(id));
        if live || g(|s| s.core.try_borrow().is_ok_and(|c| c.is_some())) {
            // The new size is drawn in the same transaction that resizes the window: nothing stretches or flickers.
            frame::run();
        }
        frame::request();
    }
}
pub(super) fn viewport(id: WindowId) -> Option<Viewport> {
    with(id, |w| {
        let b = w.view.bounds().size;
        let s = w.window.screen();
        let of = |s: &Retained<NSScreen>| Display::most(s.maximumExtendedDynamicRangeColorComponentValue() as f32, s.maximumReferenceExtendedDynamicRangeColorComponentValue() as f32);
        let headroom = if w.surface.edr() { s.as_ref().map_or(1.0, of) } else { 1.0 };
        let hz = s.map_or(60, |s| s.maximumFramesPerSecond());
        Viewport {
            size: vec2(b.width as f32, b.height as f32),
            scale: w.window.backingScaleFactor() as f32,
            headroom,
            hz: hz as f32,
        }
    })
}
/// While a window is being resized its frames belong to the resize transaction.
pub(super) fn live_resize(id: WindowId) -> bool {
    with(id, |w| w.view.inLiveResize()).unwrap_or(false)
}
pub(super) fn full_screen(id: WindowId) -> bool {
    with(id, |w| w.window.styleMask().contains(NSWindowStyleMask::FullScreen) || !w.window.styleMask().contains(NSWindowStyleMask::Titled))
        .unwrap_or(false)
}
/// Left inset of the top bar: right edge of the zoom button + 12 (4.1).
pub(super) fn inset(id: WindowId) -> f32 {
    if full_screen(id) {
        return 12.0;
    }
    with(id, |w| {
        let b = w.window.standardWindowButton(NSWindowButton::ZoomButton)?;
        let r = b.convertRect_toView(b.bounds(), None);
        Some((r.origin.x + r.size.width) as f32 + 12.0)
    })
    .flatten()
    .unwrap_or(84.0)
}
/// Height of the title bar reserved by the system (4.1).
pub(super) fn title_height(id: WindowId) -> f32 {
    let (h, range) = (
        with(id, |w| (w.window.frame().size.height - w.window.contentLayoutRect().size.height) as f32),
        if id.is_main() { 38.0..=52.0 } else { 28.0..=52.0 },
    );
    h.unwrap_or(40.0).clamp(*range.start(), *range.end())
}
pub(super) fn perform(r: Request) {
    match r {
        Request::DragWindow => {
            let Some(e) = g(|s| s.mouse_event.borrow().clone()) else { return };
            if e.r#type() == NSEventType::LeftMouseDown {
                if let Some(w) = ns_window_of(g(|s| s.pointer_win.get())) {
                    w.performWindowDragWithEvent(&e);
                }
                // The drag swallows the release.
                app::push(Event::MouseUp { pos: frame::pointer(), button: MouseButton::Left });
            }
        }
        Request::TitleAction => {
            let d = NSUserDefaults::standardUserDefaults();
            let a = d.stringForKey(&NSString::from_str("AppleActionOnDoubleClick")).map(|s| s.to_string()).unwrap_or("Maximize".into());
            if let Some(w) = ns_window_of(g(|s| s.pointer_win.get())) {
                match a.as_str() {
                    "None" => {}
                    "Minimize" => w.performMiniaturize(None),
                    _ => w.performZoom(None),
                }
            }
            app::push(Event::MouseUp { pos: frame::pointer(), button: MouseButton::Left });
        }
        Request::DragFiles(f) => {
            with_view(g(|s| s.pointer_win.get()), |v| v.start_file_drag(&f));
        }
        Request::Print(f) => super::plat::print(&f),
        Request::FullScreen(id) => {
            if let Some(w) = ns_window_of(id) {
                w.toggleFullScreen(None);
            }
        }
        Request::Close(id) => {
            if let Some(w) = ns_window_of(id) {
                w.performClose(None);
            }
        }
        Request::Quit => {
            g(|s| s.quitting.set(true));
            if let Some(m) = MainThreadMarker::new() {
                NSApplication::sharedApplication(m).terminate(None);
            }
        }
        Request::Edr(id, on) => {
            with(id, |w| w.surface.set_edr(on));
            frame::request();
        }
        Request::Open(id, key, o) => open(id, &key, &o),
        Request::Update(id, o) => {
            with(id, |w| w.window.setTitle(&NSString::from_str(&o.title)));
        }
        Request::CloseWindow(id) => {
            g(|s| s.refused.borrow_mut().retain(|r| *r != id));
            close(id);
        }
    }
}
/// Name of the saved frame: depends on the displays that are connected.
fn frame_key(mtm: MainThreadMarker, key: &str) -> String {
    let mut d: Vec<String> = NSScreen::screens(mtm)
        .iter()
        .map(|s| s.frame())
        .map(|f| format!("{:.0},{:.0},{:.0},{:.0}", f.origin.x, f.origin.y, f.size.width, f.size.height))
        .collect();
    d.sort();
    format!("PounceWindow {key}{}{}", if key.is_empty() { "" } else { " " }, d.join(" "))
}
pub(super) fn save_frame(id: WindowId) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if full_screen(id) || g(|s| s.opts.borrow().size.is_some()) {
        return;
    }
    // these are the person's settings of the system
    pn_base::sandbox();
    if let Some((w, key)) = with(id, |w| (w.window.clone(), w.key.clone())) {
        let f = w.frame();
        let v = format!("{} {} {} {}", f.origin.x, f.origin.y, f.size.width, f.size.height);
        // SAFETY: a string is a property list value.
        unsafe {
            NSUserDefaults::standardUserDefaults()
                .setObject_forKey(Some(&NSString::from_str(&v)), &NSString::from_str(&frame_key(mtm, &key)))
        };
    }
}
fn restore_frame(win: &Win, mtm: MainThreadMarker) {
    let w = &win.window;
    let Some(s) = NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str(&frame_key(mtm, &win.key))) else { return };
    let n: Vec<f64> = s.to_string().split(' ').filter_map(|x| x.parse().ok()).collect();
    let [x, y, ww, h] = n[..] else { return };
    let min = w.contentMinSize();
    let r = NSRect::new(NSPoint::new(x, y), NSSize::new(ww.max(min.width), h.max(min.height)));
    // Only if it is still reachable.
    let on = NSScreen::screens(mtm).iter().any(|s| {
        let v = s.visibleFrame();
        r.origin.x + 100.0 < v.origin.x + v.size.width
            && r.origin.x + r.size.width - 100.0 > v.origin.x
            && r.origin.y + r.size.height - 20.0 <= v.origin.y + v.size.height + 60.0
            && r.origin.y + r.size.height > v.origin.y + 60.0
    });
    if on {
        w.setFrame_display(r, false);
    }
}
