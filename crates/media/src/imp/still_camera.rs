//! Cameras on a cable that speak PTP, through macOS (ImageCaptureCore, which is loaded when the person asks for a camera). Nothing is looked for by itself, and nothing at all where
//! devices are not used (`person::devices`). The shape of the calls: Apple's headers (ICDeviceBrowser.h, ICDevice.h, ICCameraDevice.h), and the crate image-capture 0.1.0 (MIT, notice in
//! tools/third_party.py), which says what the two pieces of an answer are; no line of it is here.
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{AnyThread, MainThreadMarker, define_class, msg_send};
use objc2_foundation::NSData;
use parking_lot::Mutex;
use pn_base::{Context, Result, anyhow, bail, ensure, person, sys};
use std::ffi::CStr;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

const KIT: &CStr = c"/System/Library/Frameworks/ImageCaptureCore.framework/ImageCaptureCore";
/// ICDeviceTypeMaskCamera and ICDeviceLocationTypeMaskLocal (ICDeviceBrowser.h, ICDevice.h).
const CAMERAS: usize = 0x1 | 0x100;
/// What a camera sends at once is no larger.
const MOST: usize = 2 << 30;
type Obj = *mut AnyObject;

/// An object of the framework that is kept, and spoken to on the main thread alone.
struct Kept(Retained<AnyObject>);
// SAFETY: it is moved between threads and only ever sent messages on the main thread (`on_main`); retaining and releasing are safe on any.
unsafe impl Send for Kept {}
impl Kept {
    /// (Main thread.)
    fn get(&self) -> &AnyObject {
        &self.0
    }
}
impl Clone for Kept {
    fn clone(&self) -> Kept {
        Kept(self.0.clone())
    }
}
/// What the framework has told.
#[derive(Default)]
struct Room {
    browser: Option<Kept>,
    there: Vec<(String, String, Kept)>,
    events: Vec<(u16, Vec<u32>)>,
    /// The camera that is open was taken away.
    gone: bool,
}
static ROOM: Mutex<Room> = Mutex::new(Room { browser: None, there: vec![], events: vec![], gone: false });

fn text(o: Obj) -> String {
    if o.is_null() {
        return String::new();
    }
    // SAFETY: an NSString, which a CFString is.
    unsafe { (*(o as *const objc2_core_foundation::CFString)).to_string() }
}
define_class!(
    // SAFETY: NSObject has no subclassing requirements and it does not implement Drop. It has no state: what is told goes into ROOM. The one that is made lives as long as the program,
    // because the framework does not keep its delegates.
    #[unsafe(super = NSObject)]
    #[name = "PounceStillCameras"]
    struct Told;

    impl Told {
        #[unsafe(method(deviceBrowser:didAddDevice:moreComing:))]
        fn added(&self, _b: &AnyObject, d: &AnyObject, _more: Bool) {
            // SAFETY: both are properties of ICDevice that are strings.
            let (id, name): (Obj, Obj) = unsafe { (msg_send![d, UUIDString], msg_send![d, name]) };
            let (id, name) = (text(id), text(name));
            // SAFETY: a live object, kept beyond the call.
            if let Some(k) = unsafe { Retained::retain(d as *const AnyObject as Obj) }.filter(|_| !id.is_empty()) {
                let mut r = ROOM.lock();
                r.there.retain(|x| x.0 != id);
                r.there.push((id, name, Kept(k)))
            }
        }
        #[unsafe(method(deviceBrowser:didRemoveDevice:moreGoing:))]
        fn removed(&self, _b: &AnyObject, d: &AnyObject, _more: Bool) {
            // SAFETY: as above.
            let id: Obj = unsafe { msg_send![d, UUIDString] };
            let id = text(id);
            ROOM.lock().there.retain(|x| x.0 != id)
        }
        #[unsafe(method(didRemoveDevice:))]
        fn gone(&self, _d: &AnyObject) {
            ROOM.lock().gone = true
        }
        #[unsafe(method(cameraDevice:didReceivePTPEvent:))]
        fn event(&self, _c: &AnyObject, d: &NSData) {
            if d.len() <= 64
                && let Some(e) = event(&d.to_vec())
            {
                let mut r = ROOM.lock();
                // (nobody fetches them: the first are the ones)
                if r.events.len() < 1000 {
                    r.events.push(e)
                }
            }
        }
        // what has to be there, and says nothing that is needed
        #[unsafe(method(device:didOpenSessionWithError:))]
        fn opened(&self, _d: &AnyObject, _e: Obj) {}
        #[unsafe(method(device:didCloseSessionWithError:))]
        fn closed(&self, _d: &AnyObject, _e: Obj) {}
        #[unsafe(method(device:didEncounterError:))]
        fn failed(&self, _d: &AnyObject, _e: Obj) {}
        #[unsafe(method(cameraDevice:didAddItems:))]
        fn items(&self, _c: &AnyObject, _i: &AnyObject) {}
        #[unsafe(method(cameraDevice:didRemoveItems:))]
        fn fewer(&self, _c: &AnyObject, _i: &AnyObject) {}
        #[unsafe(method(cameraDevice:didRenameItems:))]
        fn renamed(&self, _c: &AnyObject, _i: &AnyObject) {}
        #[unsafe(method(cameraDevice:didReceiveThumbnail:forItem:error:))]
        fn thumb(&self, _c: &AnyObject, _t: Obj, _i: Obj, _e: Obj) {}
        #[unsafe(method(cameraDevice:didReceiveMetadata:forItem:error:))]
        fn about(&self, _c: &AnyObject, _m: Obj, _i: Obj, _e: Obj) {}
        #[unsafe(method(cameraDeviceDidChangeCapability:))]
        fn can(&self, _c: &AnyObject) {}
        #[unsafe(method(deviceDidBecomeReadyWithCompleteContentCatalog:))]
        fn ready(&self, _c: &AnyObject) {}
        #[unsafe(method(cameraDeviceDidRemoveAccessRestriction:))]
        fn unlocked(&self, _d: &AnyObject) {}
        #[unsafe(method(cameraDeviceDidEnableAccessRestriction:))]
        fn locked(&self, _d: &AnyObject) {}
    }
);
/// The one that is told, for as long as the program runs. (Main thread.)
fn told() -> Obj {
    static ONE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *ONE.get_or_init(|| {
        // SAFETY: the designated initialiser of NSObject.
        let t: Retained<Told> = unsafe { msg_send![Told::alloc(), init] };
        Retained::into_raw(t) as usize
    }) as Obj
}
fn on_main<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Result<R> {
    ensure!(MainThreadMarker::new().is_none(), "a camera is not waited for by the window");
    let (tx, rx) = channel();
    DispatchQueue::main().exec_async(move || {
        let _ = tx.send(autoreleasepool(|_| f()));
    });
    rx.recv_timeout(Duration::from_secs(10)).map_err(|_| anyhow!("cameras are used in the window of Pounce"))
}
/// The cameras that are connected: what each is known by, and its name. They are looked for until one is there, for so long at most.
pub fn find(most: Duration) -> Result<Vec<(String, String)>> {
    ensure!(person::devices(), "devices are not used here (POUNCE_DEVICES=none)");
    sys::lazy::symbol(KIT, c"ICCameraDeviceCanAcceptPTPCommands").context("this macOS cannot use cameras")?;
    let class = AnyClass::get(c"ICDeviceBrowser").context("this macOS cannot use cameras")?;
    on_main(move || {
        let mut r = ROOM.lock();
        if r.browser.is_some() {
            return;
        }
        // SAFETY: the usual initialiser; the delegate answers everything that its protocols require and lives as long as the program; the mask is of cameras on a cable.
        unsafe {
            let b: Option<Retained<AnyObject>> = msg_send![class, new];
            if let Some(b) = b {
                let () = msg_send![&*b, setDelegate: told()];
                let () = msg_send![&*b, setBrowsedDeviceTypeMask: CAMERAS];
                r.browser = Some(Kept(b.clone()));
                // (it tells of what is there at once)
                drop(r);
                let () = msg_send![&*b, start];
            }
        }
    })?;
    let end = Instant::now() + most;
    while ROOM.lock().there.is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50))
    }
    Ok(ROOM.lock().there.iter().map(|x| (x.0.clone(), x.1.clone())).collect())
}
/// No more is looked for.
pub fn stop_looking() {
    let Some(b) = ROOM.lock().browser.take() else { return };
    ROOM.lock().there.clear();
    let _ = on_main(move || {
        // SAFETY: no arguments. What it tells afterwards goes into ROOM, which stays.
        let () = unsafe { msg_send![b.get(), stop] };
    });
}
/// A camera that is open.
pub struct StillCamera {
    name: String,
    c: Kept,
}
impl StillCamera {
    pub fn open(id: &str) -> Result<StillCamera> {
        ensure!(person::devices(), "devices are not used here (POUNCE_DEVICES=none)");
        let (name, c) = ROOM.lock().there.iter().find(|x| x.0 == id).map(|x| (x.1.clone(), x.2.clone())).context("that camera is not connected")?;
        let (tx, rx) = channel();
        let k = c.clone();
        {
            let mut r = ROOM.lock();
            r.gone = false;
            r.events.clear()
        }
        on_main(move || {
            let done = RcBlock::new(move |e: Obj| {
                let _ = tx.send(super::eye::error_of(e));
            });
            // SAFETY: a camera of the browser; the delegate as in `find`; the block takes an error or none and is copied by the call.
            unsafe {
                let () = msg_send![k.get(), setDelegate: told()];
                let none: Obj = std::ptr::null_mut();
                let () = msg_send![k.get(), requestOpenSessionWithOptions: none, completion: &*done];
            }
        })?;
        match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(None) => Ok(StillCamera { name, c }),
            Ok(Some(e)) => bail!("the camera {name} cannot be used: {e}"),
            Err(_) => bail!("the camera does not answer"),
        }
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    /// One question of PTP: the code of the answer, its numbers, and what it brought.
    pub fn ask(&self, op: u16, params: &[u32], out: Option<&[u8]>) -> Result<(u16, Vec<u32>, Vec<u8>)> {
        ensure!(!ROOM.lock().gone, "the camera is not connected any more");
        let (command, out, k) = (command(op, params), out.map(<[u8]>::to_vec), self.c.clone());
        let (tx, rx) = channel();
        on_main(move || {
            let command = NSData::with_bytes(&command);
            let out = out.map(|o| NSData::with_bytes(&o));
            let done = RcBlock::new(move |a: *const NSData, b: *const NSData, e: Obj| {
                let copy = |d: *const NSData| {
                    // SAFETY: data or none, valid while the block runs.
                    unsafe { d.as_ref() }.filter(|d| d.len() <= MOST).map(|d| d.to_vec()).unwrap_or_default()
                };
                let _ = tx.send(match super::eye::error_of(e) {
                    Some(e) => Err(e),
                    None => Ok((copy(a), copy(b))),
                });
            });
            let none: *const NSData = std::ptr::null();
            let o = out.as_deref().map_or(none, |o| o as *const NSData);
            // SAFETY: an open camera; data that lives until the call has taken it; the block takes two pieces of data and an error, and is copied by the call.
            unsafe {
                let () = msg_send![k.get(), requestSendPTPCommand: &*command, outData: o, completion: &*done];
            }
        })?;
        // (a large picture over a slow cable)
        let (a, b) = rx.recv_timeout(Duration::from_secs(120)).map_err(|_| anyhow!("the camera does not answer"))?.map_err(|e| anyhow!("the camera does not answer: {e}"))?;
        let (r, data) = match (response(&b), response(&a)) {
            (Some(r), _) => (r, a),
            (None, Some(r)) => (r, b),
            _ => bail!("the camera gave an answer that is none"),
        };
        Ok((r.0, r.1, bare(op, data)))
    }
    /// What it said by itself since.
    pub fn events(&self) -> Vec<(u16, Vec<u32>)> {
        std::mem::take(&mut ROOM.lock().events)
    }
}
impl Drop for StillCamera {
    fn drop(&mut self) {
        let k = self.c.clone();
        // (nothing waits for it)
        DispatchQueue::main().exec_async(move || {
            // SAFETY: no arguments.
            let () = unsafe { msg_send![k.get(), requestCloseSession] };
        });
    }
}
// ------------------------------------------------------------------ containers (PTP over USB: USB Still Image Capture Device Definition, 1.0, clause 7.1)
/// Length, kind (1: a question), code, number of the transaction (the system gives it), and up to five numbers.
fn command(op: u16, params: &[u32]) -> Vec<u8> {
    let p = &params[..params.len().min(5)];
    let mut v = (12 + p.len() as u32 * 4).to_le_bytes().to_vec();
    v.extend(1u16.to_le_bytes());
    v.extend(op.to_le_bytes());
    v.extend(0u32.to_le_bytes());
    p.iter().for_each(|x| v.extend(x.to_le_bytes()));
    v
}
fn numbers(d: &[u8]) -> Vec<u32> {
    d.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}
/// An answer (kind 3).
fn response(d: &[u8]) -> Option<(u16, Vec<u32>)> {
    let whole = (12..=32).contains(&d.len()) && d.len() % 4 == 0 && numbers(&d[..4]) == [d.len() as u32] && d[4..6] == [3, 0];
    whole.then(|| (u16::from_le_bytes([d[6], d[7]]), numbers(&d[12..])))
}
/// Something that the camera says by itself (kind 4), with the head of a container or without it.
fn event(d: &[u8]) -> Option<(u16, Vec<u32>)> {
    (d.len() >= 12 && d[4..6] == [4, 0]).then(|| (u16::from_le_bytes([d[6], d[7]]), numbers(&d[12..])))
}
/// What an answer brought, without the head of its container (kind 2) where it has one.
fn bare(op: u16, d: Vec<u8>) -> Vec<u8> {
    if d.len() >= 12 && numbers(&d[..4]) == [d.len() as u32] && d[4..6] == [2, 0] && d[6..8] == op.to_le_bytes() { d[12..].to_vec() } else { d }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn containers() {
        assert_eq!(command(0x1009, &[0xFFFF_C002]), [16, 0, 0, 0, 1, 0, 9, 0x10, 0, 0, 0, 0, 2, 0xC0, 0xFF, 0xFF]);
        assert_eq!(response(&[16, 0, 0, 0, 3, 0, 1, 0x20, 9, 0, 0, 0, 7, 0, 0, 0]), Some((0x2001, vec![7])));
        for no in [&[][..], &[12, 0, 0, 0, 1, 0, 1, 0x20, 0, 0, 0, 0], &[13, 0, 0, 0, 3, 0, 1, 0x20, 0, 0, 0, 0], &[0xFF, 0xD8, 0xFF]] {
            assert_eq!(response(no), None);
        }
        assert_eq!(event(&[16, 0, 0, 0, 4, 0, 2, 0x40, 0, 0, 0, 0, 5, 0, 0, 0]), Some((0x4002, vec![5])));
        assert_eq!(bare(0x1009, vec![14, 0, 0, 0, 2, 0, 9, 0x10, 0, 0, 0, 0, 8, 9]), [8, 9]);
        assert_eq!(bare(0x1009, vec![0xFF, 0xD8]), [0xFF, 0xD8]);
        // (what Cargo starts looks for no camera)
        assert!(find(Duration::from_secs(1)).unwrap_err().to_string().contains("not used here") && StillCamera::open("x").is_err());
    }
}
