//! Cursor shapes, and the hidden cursor that stands still while a value is scrubbed.
#![allow(unsafe_code)]
use super::app::g;
use crate::core::Cursor;
use crate::render::{FrameOpts, Painter, Renderer};
use crate::{Color, rgb};
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_app_kit::*;
use objc2_foundation::*;
use pn_base::{rect, vec2};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

thread_local! {
    static CUR: Cell<Cursor> = const { Cell::new(Cursor::Arrow) };
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
    static ICONS: RefCell<HashMap<&'static str, Retained<NSCursor>>> = RefCell::new(HashMap::new());
}
fn shape(c: Cursor) -> Retained<NSCursor> {
    match c {
        Cursor::Arrow | Cursor::Hidden => NSCursor::arrowCursor(),
        Cursor::Text => NSCursor::IBeamCursor(),
        Cursor::Pointer => NSCursor::pointingHandCursor(),
        Cursor::Grab => NSCursor::openHandCursor(),
        Cursor::Grabbing => NSCursor::closedHandCursor(),
        Cursor::ResizeH => NSCursor::columnResizeCursor(),
        Cursor::ResizeV => NSCursor::rowResizeCursor(),
        Cursor::ResizeNwse => {
            NSCursor::frameResizeCursorFromPosition_inDirections(NSCursorFrameResizePosition::TopLeft, NSCursorFrameResizeDirections::All)
        }
        Cursor::ResizeNesw => {
            NSCursor::frameResizeCursorFromPosition_inDirections(NSCursorFrameResizePosition::TopRight, NSCursorFrameResizeDirections::All)
        }
        Cursor::Crosshair => NSCursor::crosshairCursor(),
        Cursor::NotAllowed => NSCursor::operationNotAllowedCursor(),
        Cursor::Copy => NSCursor::dragCopyCursor(),
        Cursor::Icon(name, x, y) => {
            ICONS.with(|m| m.borrow_mut().entry(name).or_insert_with(|| icon(name, x, y).unwrap_or_else(NSCursor::crosshairCursor)).clone())
        }
    }
}
/// White icon with a black rim, readable over any picture.
fn icon(name: &'static str, x: f32, y: f32) -> Option<Retained<NSCursor>> {
    const PT: f32 = 24.0;
    let (w, h) = (48, 48);
    let mut p = Painter::new();
    p.begin(vec2(PT, PT), 2.0, false, true);
    let r = rect(2.0, 2.0, 20.0, 20.0);
    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-0.75, -0.75), (0.75, 0.75), (-0.75, 0.75), (0.75, -0.75)] {
        p.icon(r.offset(dx, dy), name, 20.0, rgb(0x000000));
    }
    p.icon(r, name, 20.0, rgb(0xFFFFFF));
    p.finish();
    let o = FrameOpts { clear: Color::CLEAR, wide: false, headroom: 1.0, time: 0.0 };
    let (px, _) = Renderer::new().ok()?.render_rgba8(&mut p, w, h, &o).ok()?;
    let img = image(&px, w, h, PT as f64, PT as f64)?;
    let k = 20.0 / 24.0;
    Some(NSCursor::initWithImage_hotSpot(NSCursor::alloc(), &img, NSPoint::new(2.0 + x as f64 * k, 2.0 + y as f64 * k)))
}
/// NSImage of premultiplied RGBA8 rows.
pub(super) fn image(px: &[u8], w: u32, h: u32, pw: f64, ph: f64) -> Option<Retained<NSImage>> {
    // SAFETY: null planes ask AppKit to allocate; the geometry describes tightly packed RGBA8.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            w as isize,
            h as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            (w * 4) as isize,
            32,
        )
    }?;
    let d = rep.bitmapData();
    if d.is_null() || px.len() < (w * h * 4) as usize {
        return None;
    }
    // SAFETY: the representation owns w*h*4 bytes (bytesPerRow = 4w).
    unsafe { std::ptr::copy_nonoverlapping(px.as_ptr(), d, (w * h * 4) as usize) };
    rep.setSize(NSSize::new(pw, ph));
    let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(pw, ph));
    img.addRepresentation(&rep);
    Some(img)
}
pub(super) fn apply(c: Cursor, capture: bool) {
    let was = g(|s| s.captured.replace(capture));
    if was != capture {
        // Motion keeps flowing while the pointer itself stays where it is.
        objc2_core_graphics::CGAssociateMouseAndMouseCursorPosition(!capture);
    }
    let hide = capture || c == Cursor::Hidden;
    if HIDDEN.with(|h| h.replace(hide)) != hide {
        if hide { NSCursor::hide() } else { NSCursor::unhide() }
    }
    if CUR.with(|k| k.replace(c)) != c && !hide {
        shape(c).set();
    }
}
/// Show the current shape again (AppKit resets it).
pub(super) fn refresh() {
    shape(CUR.with(Cell::get)).set();
}
