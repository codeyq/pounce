//! The editor of a VST 3 plug-in in a window of the system, in the helper process (`crate::vst3::host`). Only its main thread comes here.
//! While `POUNCE_AU_NO_WINDOWS` is set (every test) the view is attached to a view that is in no window: nothing is shown, and what the
//! plug-in's editor does by itself still happens.
use super::com::{PlugView, ViewRect};
use super::host::{self, Frame, Own};
use super::plug::Plugin;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::*;
use std::ffi::c_void;
use std::ptr::null;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

pub struct Window {
    /// None: in no window.
    app: Option<Retained<AnyObject>>,
    window: Option<Retained<AnyObject>>,
    _parent: Retained<AnyObject>,
    view: *mut c_void,
    _frame: Own<Frame>,
}
fn vt(view: *mut c_void) -> &'static PlugView {
    // SAFETY: a view of the plug-in begins with its table, which lives as long as its module.
    unsafe { &**view.cast::<*const PlugView>() }
}
/// The window of the plug-in's editor; None: it has none.
pub fn open(p: &mut Plugin, title: &str) -> Option<Window> {
    let hidden = std::env::var_os("POUNCE_AU_NO_WINDOWS").is_some();
    let view = p.view()?;
    // SAFETY: AppKit on the main thread with the types of its headers; the plug-in's view with its own methods.
    unsafe {
        let app: Option<Retained<AnyObject>> = if hidden {
            None
        } else {
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            // no icon in the Dock, no menu
            let _: bool = msg_send![&*app, setActivationPolicy: 1isize];
            let _: () = msg_send![&*app, finishLaunching];
            Some(app)
        };
        let mut r = ViewRect::default();
        (vt(view).get_size)(view, &mut r);
        let size = CGSize { width: ((r.right - r.left) as f64).max(160.0), height: ((r.bottom - r.top) as f64).max(80.0) };
        let rect = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size };
        let parent: Retained<AnyObject> = {
            let v: *mut AnyObject = msg_send![class!(NSView), alloc];
            let v: *mut AnyObject = msg_send![v, initWithFrame: rect];
            Retained::from_raw(v)?
        };
        let mut window = None;
        if !hidden {
            let w: *mut AnyObject = msg_send![class!(NSWindow), alloc];
            // title, close
            let w: *mut AnyObject = msg_send![w, initWithContentRect: rect, styleMask: 3usize, backing: 2usize, defer: false];
            let w = Retained::from_raw(w)?;
            let _: () = msg_send![&*w, setReleasedWhenClosed: false];
            let _: () = msg_send![&*w, setContentView: &*parent];
            let t = CFString::from_str(title);
            let _: () = msg_send![&*w, setTitle: &*t as *const CFString as *const AnyObject];
            // above the window of Pounce
            let _: () = msg_send![&*w, setLevel: 3isize];
            let _: () = msg_send![&*w, center];
            window = Some(w);
        }
        let frame = host::frame();
        let win = window.clone();
        *frame.get().resize.lock() = Some(Box::new(move |r: ViewRect| {
            let Some(w) = &win else { return true };
            let size = CGSize { width: (r.right - r.left).max(1) as f64, height: (r.bottom - r.top).max(1) as f64 };
            let _: () = msg_send![&**w, setContentSize: size];
            true
        }));
        (vt(view).set_frame)(view, frame.ptr());
        if (vt(view).attached)(view, Retained::as_ptr(&parent) as *mut c_void, c"NSView".as_ptr().cast()) != super::com::OK {
            (vt(view).set_frame)(view, std::ptr::null_mut());
            p.drop_view();
            return None;
        }
        if let (Some(w), Some(app)) = (&window, &app) {
            let _: () = msg_send![&**app, activateIgnoringOtherApps: true];
            let _: () = msg_send![&**w, makeKeyAndOrderFront: null::<AnyObject>()];
        }
        Some(Window { app, window, _parent: parent, view, _frame: frame })
    }
}
impl Window {
    /// What the system has for the window in the next hundredth of a second; false: it was closed.
    pub fn pump(&mut self) -> bool {
        // SAFETY: AppKit on the main thread.
        unsafe {
            let Some(app) = &self.app else {
                CFRunLoop::run_in_mode(kCFRunLoopDefaultMode, 0.01, false);
                return true;
            };
            objc2::rc::autoreleasepool(|_| {
                let until: Retained<AnyObject> = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.01f64];
                let mode = kCFRunLoopDefaultMode.map_or(null(), |m| m as *const CFRunLoopMode as *const AnyObject);
                loop {
                    let e: Option<Retained<AnyObject>> =
                        msg_send![&**app, nextEventMatchingMask: usize::MAX, untilDate: &*until, inMode: mode, dequeue: true];
                    let Some(e) = e else { break };
                    let _: () = msg_send![&**app, sendEvent: &*e];
                }
            });
            match &self.window {
                Some(w) => msg_send![&**w, isVisible],
                None => true,
            }
        }
    }
    /// Takes the view away; the plug-in keeps no view after it.
    pub fn close(self, p: &mut Plugin) {
        // SAFETY: the view's own methods; AppKit on the main thread.
        unsafe {
            (vt(self.view).removed)(self.view);
            (vt(self.view).set_frame)(self.view, std::ptr::null_mut());
            if let Some(w) = &self.window {
                let _: () = msg_send![&**w, setContentView: null::<AnyObject>()];
                let _: () = msg_send![&**w, close];
            }
        }
        p.drop_view();
    }
}
