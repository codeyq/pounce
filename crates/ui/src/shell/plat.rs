//! Platform services: clipboard, panels, alerts, notifications, Dock.
#![allow(unsafe_code)]
use super::app::{self, Request, g};
use super::{cursor, frame, view, window};
use crate::color::Color;
use crate::core::{Alert, Display, OpenPanel, Platform, SavePanel, Ticket, Waker, WindowId, WindowOpts, WindowView};
use crate::render::{BoxStyle, FrameOpts, Painter, Renderer};
use crate::theme::{Theme, ThemeOpts};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_uniform_type_identifiers::UTType;
use pn_base::{rect, vec2};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A class of PDFKit, which is read when something is printed.
fn class_of(name: &std::ffi::CStr) -> Option<&'static objc2::runtime::AnyClass> {
    objc2::runtime::AnyClass::get(name).or_else(|| {
        let b = NSBundle::bundleWithPath(&NSString::from_str("/System/Library/Frameworks/PDFKit.framework"))?;
        // SAFETY: a framework of the system.
        unsafe { b.load() }.then_some(())?;
        objc2::runtime::AnyClass::get(name)
    })
}
/// The system's panel for printing, over the main window.
pub(super) fn print(pdf: &Path) {
    let Some(doc) = class_of(c"PDFDocument") else { return };
    let u = NSURL::fileURLWithPath(&NSString::from_str(&pdf.to_string_lossy()));
    // SAFETY: PDFKit's own methods, on the main thread: a document of a file (or none), its first page (or none) with the size of its paper (box 0), and the operation that prints
    // it; scaling mode 0 keeps the size of its pages.
    let op: Option<Retained<NSPrintOperation>> = unsafe {
        let a: objc2::rc::Allocated<AnyObject> = msg_send![doc, alloc];
        let d: Option<Retained<AnyObject>> = msg_send![a, initWithURL: &*u];
        let Some(d) = d else { return };
        // (the paper is that of its pages, which have their own margins)
        let info: Retained<NSPrintInfo> = msg_send![&*NSPrintInfo::sharedPrintInfo(), copy];
        let page: Option<Retained<AnyObject>> = msg_send![&*d, pageAtIndex: 0usize];
        if let Some(p) = page {
            let b: NSRect = msg_send![&*p, boundsForBox: 0isize];
            info.setPaperSize(b.size)
        }
        info.setTopMargin(0.0);
        info.setBottomMargin(0.0);
        info.setLeftMargin(0.0);
        info.setRightMargin(0.0);
        msg_send![&*d, printOperationForPrintInfo: &*info, scalingMode: 0isize, autoRotate: true]
    };
    if let (Some(op), Some(w)) = (op, window::ns_window()) {
        // SAFETY: nobody is told when it is done, so there is no selector and nothing for it.
        unsafe { op.runOperationModalForWindow_delegate_didRunSelector_contextInfo(&w, None, None, std::ptr::null_mut()) }
    }
}
pub(super) struct MacPlatform {
    mtm: MainThreadMarker,
    /// Dock progress bar, created when first used.
    dock: Option<Retained<NSProgressIndicator>>,
    title: (String, bool),
    system: (Instant, bool, bool),
    /// What the system draws is dark on light.
    light: bool,
    /// The running activity and whether it keeps the Mac awake.
    activity: Option<(Retained<ProtocolObject<dyn NSObjectProtocol>>, bool)>,
    /// Displays stay on for as long as this is held.
    lit: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    /// Window the calls are about, and the further windows.
    current: WindowId,
    windows: Vec<(String, WindowId, WindowOpts)>,
}
impl MacPlatform {
    pub fn new(mtm: MainThreadMarker) -> MacPlatform {
        MacPlatform {
            mtm,
            dock: None,
            title: Default::default(),
            system: (Instant::now() - Duration::from_secs(60), false, false),
            light: false,
            activity: None,
            lit: None,
            current: WindowId::MAIN,
            windows: vec![],
        }
    }
    fn request(&self, r: Request) {
        g(|s| s.requests.borrow_mut().push(r));
        frame::request();
    }
    fn types(ext: &[String]) -> Retained<NSArray<UTType>> {
        let t: Vec<Retained<UTType>> =
            ext.iter().filter_map(|e| UTType::typeWithFilenameExtension(&NSString::from_str(e.trim_start_matches('.')))).collect();
        let r: Vec<&UTType> = t.iter().map(|t| &**t).collect();
        NSArray::from_slice(&r)
    }
}
fn url_path(u: &NSURL) -> Option<PathBuf> {
    u.path().map(|p| PathBuf::from(p.to_string()))
}
fn dir_url(p: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&p.to_string_lossy()), true)
}
impl Platform for MacPlatform {
    fn clipboard_text(&mut self) -> Option<String> {
        // SAFETY: constant pasteboard type name.
        NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string())
    }
    fn set_clipboard_text(&mut self, s: &str) {
        self.set_clipboard(&[], Some(s));
    }
    fn clipboard_data(&mut self, ty: &str) -> Option<Vec<u8>> {
        NSPasteboard::generalPasteboard().dataForType(&NSString::from_str(ty)).map(|d| d.to_vec())
    }
    fn set_clipboard(&mut self, items: &[(&str, Vec<u8>)], text: Option<&str>) {
        let p = NSPasteboard::generalPasteboard();
        p.clearContents();
        for (ty, d) in items {
            p.setData_forType(Some(&NSData::with_bytes(d)), &NSString::from_str(ty));
        }
        if let Some(t) = text {
            // SAFETY: constant pasteboard type name.
            p.setString_forType(&NSString::from_str(t), unsafe { NSPasteboardTypeString });
        }
    }
    fn clipboard_files(&mut self) -> Vec<PathBuf> {
        view::files_of(&NSPasteboard::generalPasteboard())
    }
    fn open_panel(&mut self, o: OpenPanel) -> Ticket<Vec<PathBuf>> {
        let t = Ticket::new();
        let p = NSOpenPanel::openPanel(self.mtm);
        p.setCanChooseFiles(o.files);
        p.setCanChooseDirectories(o.directories);
        p.setAllowsMultipleSelection(o.multiple);
        p.setCanCreateDirectories(o.directories);
        if !o.title.is_empty() {
            p.setMessage(Some(&NSString::from_str(&o.title)));
        }
        if !o.prompt.is_empty() {
            p.setPrompt(Some(&NSString::from_str(&o.prompt)));
        }
        if !o.extensions.is_empty() {
            p.setAllowedContentTypes(&Self::types(&o.extensions));
        }
        if let Some(d) = &o.dir {
            p.setDirectoryURL(Some(&dir_url(d)));
        }
        let choice = o.choice.as_ref().map(|c| {
            // SAFETY: no target, no action; the panel keeps the view.
            let b = unsafe { NSButton::checkboxWithTitle_target_action(&NSString::from_str(&c.label), None, None, self.mtm) };
            b.setState(if c.on.load(std::sync::atomic::Ordering::Relaxed) { NSControlStateValueOn } else { NSControlStateValueOff });
            b.sizeToFit();
            let size = b.frame().size;
            b.setFrameSize(NSSize::new(size.width + 32.0, size.height + 16.0));
            p.setAccessoryView(Some(&b));
            p.setAccessoryViewDisclosed(true);
            (b, c.on.clone())
        });
        let (out, panel) = (t.clone(), p.clone());
        let done = RcBlock::new(move |r: NSModalResponse| {
            if let Some((b, on)) = &choice {
                on.store(b.state() == NSControlStateValueOn, std::sync::atomic::Ordering::Relaxed)
            }
            let files = if r == NSModalResponseOK { panel.URLs().iter().filter_map(|u| url_path(&u)).collect() } else { vec![] };
            out.set(files);
            app::push(crate::core::Event::Tick);
        });
        match window::ns_window() {
            Some(w) => p.beginSheetModalForWindow_completionHandler(&w, &done),
            None => p.beginWithCompletionHandler(&done),
        }
        t
    }
    fn pick_photos(&mut self) -> Ticket<crate::core::Picked> {
        super::photos::pick(self.mtm, self.waker())
    }
    fn map(&mut self, a: crate::core::MapAsk) -> Ticket<Result<crate::core::MapPicture, String>> {
        super::map::picture(a, self.waker())
    }
    fn save_panel(&mut self, o: SavePanel) -> Ticket<Option<PathBuf>> {
        let t = Ticket::new();
        let p = NSSavePanel::savePanel(self.mtm);
        p.setNameFieldStringValue(&NSString::from_str(&o.name));
        p.setCanCreateDirectories(true);
        if !o.title.is_empty() {
            p.setMessage(Some(&NSString::from_str(&o.title)));
        }
        if !o.prompt.is_empty() {
            p.setPrompt(Some(&NSString::from_str(&o.prompt)));
        }
        if !o.extensions.is_empty() {
            p.setAllowedContentTypes(&Self::types(&o.extensions));
        }
        if let Some(d) = &o.dir {
            p.setDirectoryURL(Some(&dir_url(d)));
        }
        let (out, panel) = (t.clone(), p.clone());
        let done = RcBlock::new(move |r: NSModalResponse| {
            out.set(if r == NSModalResponseOK { panel.URL().and_then(|u| url_path(&u)) } else { None });
            app::push(crate::core::Event::Tick);
        });
        match window::ns_window() {
            Some(w) => p.beginSheetModalForWindow_completionHandler(&w, &done),
            None => p.beginWithCompletionHandler(&done),
        }
        t
    }
    fn alert(&mut self, a: Alert) -> Ticket<usize> {
        let t = Ticket::new();
        let n = NSAlert::new(self.mtm);
        n.setMessageText(&NSString::from_str(&a.title));
        n.setInformativeText(&NSString::from_str(&a.message));
        n.setAlertStyle(if a.critical { NSAlertStyle::Critical } else { NSAlertStyle::Informational });
        for (i, b) in a.buttons.iter().enumerate() {
            let b = n.addButtonWithTitle(&NSString::from_str(b));
            if a.destructive == Some(i) {
                b.setHasDestructiveAction(true);
            }
        }
        let out = t.clone();
        let done = RcBlock::new(move |r: NSModalResponse| {
            out.set((r - NSAlertFirstButtonReturn).max(0) as usize);
            app::push(crate::core::Event::Tick);
        });
        match window::ns_window() {
            Some(w) => n.beginSheetModalForWindow_completionHandler(&w, Some(&done)),
            None => t.set(0),
        }
        t
    }
    fn pick_color(&mut self) -> Ticket<Option<Color>> {
        let t = Ticket::new();
        let out = t.clone();
        let done = RcBlock::new(move |c: *mut NSColor| {
            // SAFETY: AppKit passes a valid color or null.
            let c = unsafe { c.as_ref() }.and_then(|c| c.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
            out.set(c.map(|c| Color { r: c.redComponent() as f32, g: c.greenComponent() as f32, b: c.blueComponent() as f32, a: 1.0 }));
            app::push(crate::core::Event::Tick);
        });
        // SAFETY: the block has the required signature and is copied by AppKit.
        unsafe { NSColorSampler::new().showSamplerWithSelectionHandler(&done) };
        t
    }
    fn notify(&mut self, title: &str, body: &str) {
        // Notifications need a bundle; a bare executable bounces its Dock icon instead.
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            NSApplication::sharedApplication(self.mtm).requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
            return;
        }
        notify(title, body);
    }
    fn dock_progress(&mut self, p: Option<f32>) {
        let tile = NSApplication::sharedApplication(self.mtm).dockTile();
        match p {
            Some(v) => {
                if self.dock.is_none() {
                    let icon = NSImageView::new(self.mtm);
                    icon.setImage(NSApplication::sharedApplication(self.mtm).applicationIconImage().as_deref());
                    icon.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), tile.size()));
                    let bar = NSProgressIndicator::initWithFrame(
                        NSProgressIndicator::alloc(self.mtm),
                        NSRect::new(NSPoint::new(tile.size().width * 0.1, 6.0), NSSize::new(tile.size().width * 0.8, 14.0)),
                    );
                    bar.setIndeterminate(false);
                    bar.setMinValue(0.0);
                    bar.setMaxValue(1.0);
                    icon.addSubview(&bar);
                    tile.setContentView(Some(&icon));
                    self.dock = Some(bar);
                }
                if let Some(b) = &self.dock {
                    b.setDoubleValue(v.clamp(0.0, 1.0) as f64);
                }
                tile.display();
            }
            None => {
                if self.dock.take().is_some() {
                    tile.setContentView(None);
                    tile.display();
                }
            }
        }
    }
    fn dock_badge(&mut self, s: &str) {
        NSApplication::sharedApplication(self.mtm).dockTile().setBadgeLabel((!s.is_empty()).then(|| NSString::from_str(s)).as_deref());
    }
    fn open_url(&mut self, url: &str) {
        if let Some(u) = NSURL::URLWithString(&NSString::from_str(url)) {
            NSWorkspace::sharedWorkspace().openURL(&u);
        }
    }
    fn open_text(&mut self, files: &[PathBuf]) {
        let files = files.to_vec();
        // (`open -t`: a file without an ending, as a licence is, has no program of its own)
        pn_base::sys::spawn("pounce.open", pn_base::sys::Qos::Utility, move || {
            drop(std::process::Command::new("/usr/bin/open").arg("-t").args(&files).stdin(std::process::Stdio::null()).status())
        });
    }
    fn reveal(&mut self, p: &Path) {
        let u = NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()));
        NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_slice(&[&*u]));
    }
    fn print(&mut self, pdf: &Path) {
        self.request(Request::Print(pdf.to_path_buf()));
    }
    fn beep(&mut self) {
        NSBeep();
    }
    fn drag_files(&mut self, paths: &[PathBuf]) {
        self.request(Request::DragFiles(paths.to_vec()));
    }
    fn waker(&self) -> Waker {
        app::waker()
    }
    fn reduced_motion(&self) -> bool {
        self.system.1
    }
    fn full_keyboard(&self) -> bool {
        self.system.2
    }
    fn poll(&mut self) {
        // System options change rarely and cost a few microseconds each.
        if self.system.0.elapsed() > Duration::from_secs(2) {
            let motion = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
            let keyboard = NSApplication::sharedApplication(self.mtm).isFullKeyboardAccessEnabled();
            self.system = (Instant::now(), motion, keyboard);
        }
    }
    fn increased_contrast(&self) -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
    }
    fn light(&self) -> bool {
        // (the application has an appearance of its own: what it is asked for would be that one)
        objc2_foundation::NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str("AppleInterfaceStyle")).is_none()
    }
    fn set_light(&mut self, on: bool) {
        if self.light != on {
            self.light = on;
            app::appearance(self.mtm, on)
        }
    }
    fn set_title(&mut self, t: &str, edited: bool) {
        // further windows have the title they were opened with
        if !self.current.is_main() || self.title == (t.to_string(), edited) {
            return;
        }
        self.title = (t.into(), edited);
        if let Some(w) = window::ns_window() {
            w.setTitle(&NSString::from_str(t));
            w.setDocumentEdited(edited);
        }
    }
    fn set_edr(&mut self, on: bool) {
        let id = self.current;
        if window::with(id, |w| w.surface.edr()) != Some(on) {
            self.request(Request::Edr(id, on));
        }
    }
    fn headroom(&self) -> f32 {
        window::viewport(self.current).map_or(1.0, |v| v.headroom)
    }
    fn toggle_fullscreen(&mut self) {
        self.request(Request::FullScreen(self.current));
    }
    fn fullscreen(&self) -> bool {
        window::full_screen(self.current)
    }
    fn titlebar_inset(&self) -> f32 {
        window::inset(self.current)
    }
    fn titlebar_height(&self) -> f32 {
        window::title_height(self.current)
    }
    fn close_window(&mut self) {
        self.request(Request::Close(self.current));
    }
    fn open_window(&mut self, key: &str, o: &WindowOpts) -> WindowId {
        if let Some(w) = self.windows.iter_mut().find(|w| w.0 == key) {
            let id = w.1;
            if w.2.kind != o.kind {
                // another kind of window is another window
                self.close_window_of(id);
            } else {
                if w.2 != *o {
                    w.2 = o.clone();
                    self.request(Request::Update(id, o.clone()));
                }
                return id;
            }
        }
        let Some(id) = (1..=255).map(WindowId).find(|id| !self.windows.iter().any(|w| w.1 == *id)) else { return WindowId::MAIN };
        self.windows.push((key.into(), id, o.clone()));
        self.request(Request::Open(id, key.into(), o.clone()));
        id
    }
    fn close_window_of(&mut self, id: WindowId) {
        self.windows.retain(|w| w.1 != id);
        self.request(Request::CloseWindow(id));
    }
    fn window_view(&self, id: WindowId) -> Option<WindowView> {
        window::view_of(id)
    }
    fn select_window(&mut self, id: WindowId) {
        self.current = id;
    }
    fn displays(&self) -> Vec<Display> {
        window::displays(self.mtm)
    }
    fn match_rate(&mut self, id: u32, rate: Option<f64>) {
        super::rates::match_rate(id, rate)
    }
    fn display_codes(&self, id: u32) -> Option<std::sync::Arc<pn_gpu::DisplayCodes>> {
        window::codes(self.mtm, id)
    }
    fn quit(&mut self) {
        self.request(Request::Quit);
    }
    fn busy(&mut self, on: bool, awake: bool) {
        if self.activity.as_ref().map(|a| a.1) == on.then_some(awake) {
            return;
        }
        let info = NSProcessInfo::processInfo();
        if let Some((a, _)) = self.activity.take() {
            // SAFETY: the object came from beginActivity below.
            unsafe { info.endActivity(&a) };
        }
        if on {
            let o = if awake { NSActivityOptions::UserInitiated } else { NSActivityOptions::UserInitiatedAllowingIdleSystemSleep };
            self.activity = Some((info.beginActivityWithOptions_reason(o, &NSString::from_str("Pounce is working")), awake));
        }
    }
    fn stay_lit(&mut self, film: bool, recorded: bool) {
        let on = recorded || film && super::frame::any_visible();
        if on == self.lit.is_some() {
            return;
        }
        let info = NSProcessInfo::processInfo();
        self.lit = match self.lit.take() {
            // SAFETY: the object came from beginActivity below.
            Some(a) => unsafe {
                info.endActivity(&a);
                None
            },
            None => Some(info.beginActivityWithOptions_reason(NSActivityOptions::IdleDisplaySleepDisabled | NSActivityOptions::UserInitiated, &NSString::from_str("Pounce shows a film"))),
        };
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {}
fn notify(title: &str, body: &str) {
    // SAFETY: documented UserNotifications API; objects are autoreleased or retained by the center; only called with a bundle.
    unsafe {
        let center: *mut AnyObject = msg_send![class!(UNUserNotificationCenter), currentNotificationCenter];
        if center.is_null() {
            return;
        }
        let ask = RcBlock::new(|_ok: objc2::runtime::Bool, _e: *mut NSError| {});
        let _: () = msg_send![center, requestAuthorizationWithOptions: 1usize << 2 | 1 << 1, completionHandler: &*ask];
        let content: Retained<AnyObject> = msg_send![class!(UNMutableNotificationContent), new];
        let _: () = msg_send![&*content, setTitle: &*NSString::from_str(title)];
        let _: () = msg_send![&*content, setBody: &*NSString::from_str(body)];
        let id = NSUUID::new().UUIDString();
        let req: *mut AnyObject = msg_send![class!(UNNotificationRequest), requestWithIdentifier: &*id, content: &*content, trigger: std::ptr::null::<AnyObject>()];
        let _: () = msg_send![center, addNotificationRequest: req, withCompletionHandler: std::ptr::null::<AnyObject>()];
    }
}
/// Mark of the application on a dark rounded square, for processes without a bundle.
pub(super) fn set_dock_icon(mtm: MainThreadMarker, name: &str) {
    const PT: f32 = 128.0;
    let t = Theme::get(ThemeOpts::default());
    let mut p = Painter::new();
    p.begin(vec2(PT, PT), 4.0, false, true);
    // macOS icon grid: 824 of 1024, corner radius 185.
    let r = rect(PT * 0.0977, PT * 0.0977, PT * 0.8047, PT * 0.8047);
    p.boxed_free(r, &BoxStyle::new(t.bg_app).radius(PT * 0.181));
    let m = r.h * 0.62;
    p.icon(rect(r.cx() - m * 0.5, r.cy() - m * 0.5 - r.h * 0.02, m, m), name, m, t.accent);
    p.finish();
    let o = FrameOpts { clear: Color::CLEAR, wide: false, headroom: 1.0, time: 0.0 };
    let Ok((px, _)) = Renderer::new().and_then(|mut r| r.render_rgba8(&mut p, 512, 512, &o)) else { return };
    if let Some(img) = cursor::image(&px, 512, 512, PT as f64, PT as f64) {
        // SAFETY: sets the icon for this run only.
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&img)) };
    }
}
