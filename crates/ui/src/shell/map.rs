//! Pictures of the map of the system (MapKit, `MKMapSnapshotter`): a part of the world as Apple Maps draws it, fetched over the network, at the size that is asked
//! for. The framework is loaded when a map is asked for the first time.
#![allow(unsafe_code)]
use crate::core::{MapAsk, MapPicture, Ticket, Waker};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{Encode, Encoding, msg_send};
use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSImage, NSScreen};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;
use objc2_foundation::*;
use std::cell::RefCell;

const FRAMEWORK: &str = "/System/Library/Frameworks/MapKit.framework";
/// `MKMapSizeWorld`: the world is so many points of a map wide and high.
const WORLD: f64 = 268_435_456.0;

/// `MKMapRect`: its origin (`MKMapPoint`) and its size (`MKMapSize`), each of two doubles.
#[repr(C)]
#[derive(Copy, Clone)]
struct MapRect {
    origin: [f64; 2],
    size: [f64; 2],
}
// SAFETY: the layout and the encoding of MKMapRect, `{?={?=dd}{?=dd}}`.
unsafe impl Encode for MapRect {
    const ENCODING: Encoding = Encoding::Struct("?", &[Encoding::Struct("?", &[Encoding::Double, Encoding::Double]), Encoding::Struct("?", &[Encoding::Double, Encoding::Double])]);
}
fn class(name: &str) -> Option<&'static AnyClass> {
    static LOADED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // SAFETY: a framework of the system, which is made to be loaded at any time and stays.
    LOADED.get_or_init(|| NSBundle::bundleWithPath(&NSString::from_str(FRAMEWORK)).is_some_and(|b| unsafe { b.load() }));
    AnyClass::get(&std::ffi::CString::new(name).ok()?)
}
/// The picture of a snapshot, as `w` by `h` pixels of sRGB.
fn pixels(image: &NSImage, w: u32, h: u32) -> Option<MapPicture> {
    // SAFETY: no rectangle, context or hints: the image as it is.
    let cg = unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    let (wu, hu) = (w as usize, h as usize);
    let mut px = vec![0u8; wu * hu * 4];
    // SAFETY: a constant name of CoreGraphics.
    let srgb = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
    {
        // SAFETY: px is valid for w*h*4 bytes and outlives the context.
        let ctx: CFRetained<CGContext> = unsafe { CGBitmapContextCreate(px.as_mut_ptr().cast(), wu, hu, 8, wu * 4, srgb.as_deref(), CGImageAlphaInfo::PremultipliedLast.0) }?;
        CGContext::set_interpolation_quality(Some(&ctx), CGInterpolationQuality::High);
        CGContext::draw_image(Some(&ctx), CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: w as f64, height: h as f64 } }, Some(&cg));
    }
    Some(MapPicture { w, h, px })
}
/// Asks the system for the map of a part of the world; the ticket answers when it has drawn it.
pub(super) fn picture(a: MapAsk, waker: Waker) -> Ticket<Result<MapPicture, String>> {
    let out = Ticket::new();
    let (Some(options), Some(snapshotter)) = (class("MKMapSnapshotOptions"), class("MKMapSnapshotter")) else {
        out.set(Err("this Mac has no maps".into()));
        return out;
    };
    let ok = a.w > 0 && a.h > 0 && a.w <= 8192 && a.h <= 8192 && a.of[2] > a.of[0] && a.of[3] > a.of[1];
    if !ok {
        out.set(Err("no part of the world".into()));
        return out;
    }
    // (the system draws at the scale of the screen: so many points make the pixels that are asked for)
    let scale = NSScreen::mainScreen(objc2::MainThreadMarker::new().expect("the main thread")).map_or(2.0, |s| s.backingScaleFactor()).max(1.0);
    let r = MapRect { origin: [a.of[0] * WORLD, a.of[1] * WORLD], size: [(a.of[2] - a.of[0]) * WORLD, (a.of[3] - a.of[1]) * WORLD] };
    // SAFETY: `new` and the properties of MKMapSnapshotOptions with the types that MapKit declares (MKMapRect, NSSize, NSAppearance), `initWithOptions:` and
    // `startWithCompletionHandler:` of MKMapSnapshotter, whose handler gets a snapshot or an error on the main queue. The snapshotter is kept until it has answered.
    unsafe {
        let o: Retained<AnyObject> = msg_send![options, new];
        let _: () = msg_send![&o, setMapRect: r];
        let _: () = msg_send![&o, setSize: NSSize::new(a.w as f64 / scale, a.h as f64 / scale)];
        let look = NSAppearance::appearanceNamed(if a.dark { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua });
        let _: () = msg_send![&o, setAppearance: look.as_deref()];
        let s: Retained<AnyObject> = msg_send![msg_send![snapshotter, alloc], initWithOptions: &*o];
        let kept = RefCell::new(Some(s.clone()));
        let (to, size) = (out.clone(), (a.w, a.h));
        let done = RcBlock::new(move |shot: *mut AnyObject, err: *mut NSError| {
            let said = match (shot.as_ref(), err.as_ref()) {
                (Some(shot), _) => {
                    let image: Option<Retained<NSImage>> = msg_send![shot, image];
                    image.and_then(|i| pixels(&i, size.0, size.1)).ok_or_else(|| "the map came without a picture".to_string())
                }
                (None, Some(e)) => Err(e.localizedDescription().to_string()),
                (None, None) => Err("the map did not come".into()),
            };
            to.set(said);
            kept.borrow_mut().take();
            waker.wake();
        });
        let _: () = msg_send![&s, startWithCompletionHandler: &*done];
    }
    out
}
