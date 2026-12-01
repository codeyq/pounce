//! Windows of Audio Units, in the helper process (`crate::au::host`): the view that a unit brings along, in a window of the system, and what is turned in it.
//! Only its main thread may come here. Nothing in this module is called while `POUNCE_AU_NO_WINDOWS` is set.
use super::unit::UnitSeat;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_audio_toolbox::*;
use objc2_core_foundation::*;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{NonNull, null, null_mut};
use std::time::{Duration, Instant};

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}
/// A change of a parameter or the beginning or end of one; the union of the header has the layout of its first member.
#[repr(C)]
struct Event {
    kind: u32,
    param: AudioUnitParameter,
}
type Proc = unsafe extern "C-unwind" fn(*mut c_void, *mut c_void, *const Event, u64, f32);
#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C-unwind" {
    fn AUEventListenerCreate(p: Proc, user: *mut c_void, run_loop: *const c_void, mode: *const c_void, interval: f32, granularity: f32, out: *mut *mut c_void) -> i32;
    fn AUEventListenerAddEventType(l: *mut c_void, object: *mut c_void, e: *const Event) -> i32;
    fn AUListenerDispose(l: *mut c_void) -> i32;
    fn AUParameterListenerNotify(l: *mut c_void, object: *mut c_void, p: *const AudioUnitParameter) -> i32;
}
const VALUE: u32 = 0;
const BEGIN: u32 = 1;
const END: u32 = 2;

/// Who is told what happens in a window.
pub struct Says {
    pub begin: Box<dyn Fn(u32)>,
    pub value: Box<dyn Fn(u32, f32)>,
    pub end: Box<dyn Fn(u32)>,
}
pub struct Window {
    app: Retained<AnyObject>,
    window: Retained<AnyObject>,
    seat: UnitSeat,
    listener: *mut c_void,
    /// The address is what the listener has.
    _says: Box<Says>,
    /// Values that the view was told of.
    told: Vec<(u32, f32)>,
    at: Instant,
}
unsafe extern "C-unwind" fn heard(user: *mut c_void, _: *mut c_void, e: *const Event, _: u64, v: f32) {
    // SAFETY: `user` is the box of the window that the listener is of, which is disposed of before the box; the event is the system's, for this call.
    unsafe {
        let (Some(s), Some(e)) = (user.cast::<Says>().as_ref(), e.as_ref()) else { return };
        let p = e.param.mParameterID;
        match e.kind {
            VALUE => (s.value)(p, v),
            BEGIN => (s.begin)(p),
            END => (s.end)(p),
            _ => {}
        }
    }
}
/// The view of a unit, by its factory (version 2) or its view controller (version 3).
fn view(seat: &UnitSeat) -> Option<Retained<AnyObject>> {
    let unit = seat.unit();
    // SAFETY: properties with the types of their headers; objects are retained as the rules of their names say; this is the main thread.
    unsafe {
        let (mut n, mut w) = (0u32, 0u8);
        if AudioUnitGetPropertyInfo(unit, kAudioUnitProperty_CocoaUI, kAudioUnitScope_Global, 0, &mut n, &mut w as *mut u8 as *mut _) == 0 && n as usize >= 2 * size_of::<*const c_void>() {
            let mut b = vec![null::<c_void>(); (n as usize).div_ceil(size_of::<*const c_void>())];
            if AudioUnitGetProperty(unit, kAudioUnitProperty_CocoaUI, kAudioUnitScope_Global, 0, NonNull::new(b.as_mut_ptr())?.cast(), NonNull::from(&mut n)) != 0 {
                return None;
            }
            let url = CFRetained::from_raw(NonNull::new(b[0].cast_mut())?.cast::<CFURL>());
            let name = CFRetained::from_raw(NonNull::new(b[1].cast_mut())?.cast::<CFString>());
            let bundle: Option<Retained<AnyObject>> = msg_send![class!(NSBundle), bundleWithURL: &*url as *const CFURL as *const AnyObject];
            let bundle = bundle?;
            let _: bool = msg_send![&*bundle, load];
            let class: *const AnyObject = msg_send![&*bundle, classNamed: &*name as *const CFString as *const AnyObject];
            let class = NonNull::new(class.cast_mut())?;
            let factory: Option<Retained<AnyObject>> = msg_send![class.as_ref(), new];
            let size = CGSize { width: 0.0, height: 0.0 };
            return msg_send![&*factory?, uiViewForAudioUnit: unit.cast::<c_void>(), withSize: size];
        }
        let (mut n, mut w) = (0u32, 0u8);
        if AudioUnitGetPropertyInfo(unit, kAudioUnitProperty_RequestViewController, kAudioUnitScope_Global, 0, &mut n, &mut w as *mut u8 as *mut _) != 0 {
            return None;
        }
        let (tx, rx) = std::sync::mpsc::channel::<usize>();
        let done = block2::RcBlock::new(move |c: *mut AnyObject| {
            // (retained for the one that waits for it)
            let kept = Retained::retain(c).map_or(0, |c| Retained::into_raw(c) as usize);
            let _ = tx.send(kept);
        });
        let block: *const c_void = (&*done as *const block2::Block<dyn Fn(*mut AnyObject)>).cast();
        if AudioUnitSetProperty(unit, kAudioUnitProperty_RequestViewController, kAudioUnitScope_Global, 0, (&raw const block).cast(), size_of::<*const c_void>() as u32) != 0 {
            return None;
        }
        let end = Instant::now() + Duration::from_secs(5);
        let raw = loop {
            if let Ok(c) = rx.try_recv() {
                break c;
            }
            if Instant::now() > end {
                return None;
            }
            CFRunLoop::run_in_mode(kCFRunLoopDefaultMode, 0.01, false);
        };
        let controller = Retained::from_raw(raw as *mut AnyObject)?;
        let v: Option<Retained<AnyObject>> = msg_send![&*controller, view];
        // the controller lives as long as the helper does
        let _ = Retained::into_raw(controller);
        v
    }
}
/// The window of a unit; None: it has none.
pub fn open(seat: &UnitSeat, says: Says) -> Option<Window> {
    if std::env::var_os("POUNCE_AU_NO_WINDOWS").is_some() {
        return None;
    }
    // SAFETY: AppKit on the main thread, with the types of its headers.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        // no icon in the Dock, no menu
        let _: bool = msg_send![&*app, setActivationPolicy: 1isize];
        let _: () = msg_send![&*app, finishLaunching];
        let view = view(seat)?;
        let frame: CGRect = msg_send![&*view, frame];
        let size = CGSize { width: frame.size.width.max(160.0), height: frame.size.height.max(80.0) };
        let rect = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size };
        let w: *mut AnyObject = msg_send![class!(NSWindow), alloc];
        // title, close
        let w: *mut AnyObject = msg_send![w, initWithContentRect: rect, styleMask: 3usize, backing: 2usize, defer: false];
        let window = Retained::from_raw(w)?;
        let _: () = msg_send![&*window, setReleasedWhenClosed: false];
        let _: () = msg_send![&*window, setContentView: &*view];
        let title = CFString::from_str(&seat.name());
        let _: () = msg_send![&*window, setTitle: &*title as *const CFString as *const AnyObject];
        // above the window of Pounce
        let _: () = msg_send![&*window, setLevel: 3isize];
        let _: () = msg_send![&*window, center];
        let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
        let _: () = msg_send![&*window, makeKeyAndOrderFront: null::<AnyObject>()];
        let says = Box::new(says);
        let mut listener = null_mut();
        let rl = CFRunLoop::main()?;
        let mode = kCFRunLoopDefaultMode?;
        let user = &*says as *const Says as *mut c_void;
        if AUEventListenerCreate(heard, user, (&*rl as *const CFRunLoop).cast(), (mode as *const CFRunLoopMode).cast(), 0.01, 0.01, &mut listener) != 0 {
            return None;
        }
        let told = seat.values();
        for (id, _) in &told {
            let param = AudioUnitParameter { mAudioUnit: seat.unit(), mParameterID: *id, mScope: kAudioUnitScope_Global, mElement: 0 };
            for kind in [VALUE, BEGIN, END] {
                AUEventListenerAddEventType(listener, user, &Event { kind, param });
            }
        }
        Some(Window { app, window, seat: *seat, listener, _says: says, told, at: Instant::now() })
    }
}
impl Window {
    /// What the system has for the window in the next hundredth of a second; false: it was closed.
    pub fn pump(&mut self) -> bool {
        // SAFETY: AppKit on the main thread.
        unsafe {
            objc2::rc::autoreleasepool(|_| {
                let until: Retained<AnyObject> = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.01f64];
                let mode = kCFRunLoopDefaultMode.map_or(null(), |m| m as *const CFRunLoopMode as *const AnyObject);
                loop {
                    let e: Option<Retained<AnyObject>> = msg_send![&*self.app, nextEventMatchingMask: usize::MAX, untilDate: &*until, inMode: mode, dequeue: true];
                    let Some(e) = e else { break };
                    let _: () = msg_send![&*self.app, sendEvent: &*e];
                }
            });
            // what the application has set (undo, automation) is told to the view
            if self.at.elapsed() > Duration::from_millis(100) {
                self.at = Instant::now();
                let now = self.seat.values();
                for ((id, v), (_, old)) in now.iter().zip(&self.told).filter(|(a, b)| a.1 != b.1) {
                    let _ = (v, old);
                    let p = AudioUnitParameter { mAudioUnit: self.seat.unit(), mParameterID: *id, mScope: kAudioUnitScope_Global, mElement: 0 };
                    AUParameterListenerNotify(self.listener, (&*self._says as *const Says as *mut Says).cast(), &p);
                }
                self.told = now;
            }
            msg_send![&*self.window, isVisible]
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the listener is of this window; AppKit on the main thread.
        unsafe {
            AUListenerDispose(self.listener);
            let _: () = msg_send![&*self.window, setContentView: null::<AnyObject>()];
            let _: () = msg_send![&*self.window, close];
        }
    }
}
