//! Drives the window with real AppKit events, for `examples/shellcheck`. Call on the main thread, outside of frames.
#![allow(unsafe_code)]
use super::window;
use crate::core::Shortcut;
use objc2::MainThreadMarker;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::*;
use objc2_core_graphics::{CGEvent, CGScrollEventUnit};
use objc2_foundation::*;
use pn_base::Vec2;

fn window_point(p: Vec2) -> Option<(objc2::rc::Retained<NSWindow>, NSPoint)> {
    let w = window::ns_window()?;
    let q = window::with_view(crate::core::WindowId::MAIN, |v| v.convertPoint_toView(NSPoint::new(p.x as f64, p.y as f64), None))?;
    Some((w, q))
}
fn mouse(ty: NSEventType, p: Vec2, clicks: isize) {
    let (Some(mtm), Some((w, q))) = (MainThreadMarker::new(), window_point(p)) else { return };
    let e = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        ty,
        q,
        NSEventModifierFlags::empty(),
        NSProcessInfo::processInfo().systemUptime(),
        w.windowNumber(),
        None,
        0,
        clicks,
        1.0,
    );
    let Some(e) = e else { return };
    if w.isKeyWindow() || ty == NSEventType::MouseMoved {
        NSApplication::sharedApplication(mtm).sendEvent(&e);
        return;
    }
    // A background process may not become active: the press would only activate the window.
    window::with_view(crate::core::WindowId::MAIN, |v| match ty {
        NSEventType::LeftMouseDown => v.mouseDown(&e),
        NSEventType::LeftMouseUp => v.mouseUp(&e),
        _ => v.mouseDragged(&e),
    });
}
pub fn move_to(p: Vec2) {
    mouse(NSEventType::MouseMoved, p, 0);
}
pub fn press(p: Vec2, clicks: isize) {
    mouse(NSEventType::LeftMouseDown, p, clicks);
}
pub fn drag(p: Vec2) {
    mouse(NSEventType::LeftMouseDragged, p, 1);
}
pub fn release(p: Vec2) {
    mouse(NSEventType::LeftMouseUp, p, 1);
}
/// Class of the view that gets a press at this point of the window.
pub fn hit(p: Vec2) -> String {
    let Some((w, q)) = window_point(p) else { return String::new() };
    // SAFETY: the frame view is the superview of the content view.
    let root = w.contentView().and_then(|v| unsafe { v.superview() });
    root.and_then(|r| r.hitTest(q)).map_or("none".into(), |v| v.class().name().to_string_lossy().into_owned())
}
/// Press and release a key. `text` is what the layout would produce.
pub fn key(s: &str, text: &str) {
    let (Some(mtm), Some(w), Some(k)) = (MainThreadMarker::new(), window::ns_window(), Shortcut::parse(s)) else { return };
    let mut f = NSEventModifierFlags::empty();
    use crate::core::Mods;
    for (m, n) in [
        (Mods::CMD, NSEventModifierFlags::Command),
        (Mods::SHIFT, NSEventModifierFlags::Shift),
        (Mods::ALT, NSEventModifierFlags::Option),
        (Mods::CTRL, NSEventModifierFlags::Control),
    ] {
        if k.mods.has(m) {
            f |= n;
        }
    }
    let code = match k.key {
        crate::core::Key::Enter => 36,
        crate::core::Key::Escape => 53,
        crate::core::Key::Left => 123,
        crate::core::Key::Backspace => 51,
        crate::core::Key::Char('z') => 6,
        crate::core::Key::Char('a') => 0,
        crate::core::Key::Char('b') => 11,
        crate::core::Key::Char('n') => 45,
        crate::core::Key::Space => 49,
        _ => 0,
    };
    for ty in [NSEventType::KeyDown, NSEventType::KeyUp] {
        let t = NSString::from_str(text);
        let e = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(ty, NSPoint::new(0.0, 0.0), f, NSProcessInfo::processInfo().systemUptime(), w.windowNumber(), None, &t, &t, false, code);
        if let Some(e) = e {
            NSApplication::sharedApplication(mtm).sendEvent(&e);
        }
    }
}
/// What an input method does: composition, then commit.
pub fn compose(steps: &[&str], commit: &str) {
    let none = NSRange { location: NSNotFound as usize, length: 0 };
    window::with_view(crate::core::WindowId::MAIN, |v| {
        for s in steps {
            let n = s.encode_utf16().count();
            // SAFETY: strings and ranges as AppKit passes them.
            unsafe { v.setMarkedText_selectedRange_replacementRange(&NSString::from_str(s), NSRange { location: n, length: 0 }, none) };
        }
        // SAFETY: as above.
        unsafe { v.insertText_replacementRange(&NSString::from_str(commit), none) };
    });
}
/// Candidate window position (screen points) and marked range, as the input method asks for them.
pub fn ime_state() -> String {
    window::with_view(crate::core::WindowId::MAIN, |v| {
        // SAFETY: a null actual range is allowed.
        let r = unsafe { v.firstRectForCharacterRange_actualRange(NSRange { location: 0, length: 0 }, std::ptr::null_mut()) };
        let (m, s) = (v.markedRange(), v.selectedRange());
        format!(
            "caret {:.0},{:.0} {:.0}x{:.0} marked {:?} selected {}+{}",
            r.origin.x,
            r.origin.y,
            r.size.width,
            r.size.height,
            (m.location != NSNotFound as usize).then_some((m.location, m.length)),
            s.location,
            s.length
        )
    })
    .unwrap_or_default()
}
pub fn scroll(dx: i32, dy: i32) {
    let Some(e) = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 2, dy, dx, 0) else { return };
    if let Some(n) = NSEvent::eventWithCGEvent(&e) {
        window::with_view(crate::core::WindowId::MAIN, |v| v.scrollWheel(&n));
    }
}
pub fn resize(w: f64, h: f64) {
    if let Some(n) = window::ns_window() {
        let mut f = n.frame();
        f.size = NSSize::new(w, h);
        n.setFrame_display(f, true);
    }
}
/// What assistive technology sees: number of elements and the first of them.
pub fn accessibility() -> String {
    window::with_view(crate::core::WindowId::MAIN, |v| {
        let c = super::ax::children(v, crate::core::WindowId::MAIN);
        let names: Vec<String> = c
            .iter()
            .take(4)
            .map(|e| {
                format!(
                    "{} {:?}",
                    e.accessibilityRole().map(|r| r.to_string()).unwrap_or_default(),
                    e.accessibilityLabel().map(|l| l.to_string()).unwrap_or_default()
                )
            })
            .collect();
        format!("{} elements: {}", c.count(), names.join(", "))
    })
    .unwrap_or_default()
}
/// Window, title bar and layer in numbers.
pub fn info() -> String {
    let Some(w) = window::ns_window() else { return String::new() };
    let b = |k: NSWindowButton| {
        w.standardWindowButton(k).map_or(String::new(), |b| {
            let r = b.convertRect_toView(b.bounds(), None);
            let top = w.frame().size.height - r.origin.y - r.size.height;
            format!("{:.0},{:.0} {:.0}x{:.0}", r.origin.x, top, r.size.width, r.size.height)
        })
    };
    let l = window::with_win(|w| format!("{:?} {:?}", w.surface.size(), w.surface.format())).unwrap_or_default();
    let v = window::viewport(crate::core::WindowId::MAIN)
        .map_or(String::new(), |v| format!("{}x{} @{} {} Hz headroom {:.2}", v.size.x, v.size.y, v.scale, v.hz, v.headroom));
    format!(
        "view {v}; drawable {l}; title bar {:.0}, inset {:.0}; buttons close {} zoom {}; key {}",
        window::title_height(crate::core::WindowId::MAIN),
        window::inset(crate::core::WindowId::MAIN),
        b(NSWindowButton::CloseButton),
        b(NSWindowButton::ZoomButton),
        w.isKeyWindow()
    )
}
pub fn displays() -> Vec<crate::core::Display> {
    MainThreadMarker::new().map(window::displays).unwrap_or_default()
}
/// A further window in numbers.
pub fn window_info(id: crate::core::WindowId) -> String {
    let Some(v) = window::viewport(id) else { return "no window".into() };
    window::with(id, |w| {
        format!(
            "{}x{} @{} {} Hz headroom {:.2}; drawable {:?} {:?}; title bar {:.0}, inset {:.0}; visible {}",
            v.size.x,
            v.size.y,
            v.scale,
            v.hz,
            v.headroom,
            w.surface.size(),
            w.surface.format(),
            window::title_height(id),
            window::inset(id),
            window::seen(w)
        )
    })
    .unwrap_or_default()
}
/// Press and release in a further window, as the window server would deliver it.
pub fn click_in(id: crate::core::WindowId, p: Vec2) {
    let Some(w) = window::ns_window_of(id) else { return };
    window::with_view(id, |v| {
        let q = v.convertPoint_toView(NSPoint::new(p.x as f64, p.y as f64), None);
        for (ty, n) in [(NSEventType::MouseMoved, 0), (NSEventType::LeftMouseDown, 1), (NSEventType::LeftMouseUp, 1)] {
            let e = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                ty,
                q,
                NSEventModifierFlags::empty(),
                NSProcessInfo::processInfo().systemUptime(),
                w.windowNumber(),
                None,
                0,
                n,
                1.0,
            );
            let Some(e) = e else { return };
            match ty {
                NSEventType::LeftMouseDown => v.mouseDown(&e),
                NSEventType::LeftMouseUp => v.mouseUp(&e),
                _ => v.mouseMoved(&e),
            }
        }
    });
}
/// The close button of a further window.
pub fn close(id: crate::core::WindowId) {
    if let Some(w) = window::ns_window_of(id) {
        w.performClose(None);
    }
}
struct OnMain<T>(T);
// SAFETY: created and consumed on the main thread only (checked below); the queue never touches it in between.
unsafe impl<T> Send for OnMain<T> {}
impl<T: FnOnce()> OnMain<T> {
    fn call(self) {
        (self.0)()
    }
}
/// Run on the main thread after a while.
pub fn after(d: std::time::Duration, f: impl FnOnce() + 'static) {
    assert!(MainThreadMarker::new().is_some(), "main thread only");
    let f = OnMain(f);
    super::app::after(d.as_secs_f32(), move || f.call());
}
/// Paste files as Finder would and read them back through the pasteboard path.
pub fn pasteboard_files(paths: &[&str]) -> usize {
    let p = NSPasteboard::pasteboardWithUniqueName();
    let urls: Vec<_> = paths.iter().map(|s| NSURL::fileURLWithPath(&NSString::from_str(s))).collect();
    let objs: Vec<&ProtocolObject<dyn NSPasteboardWriting>> = urls.iter().map(|u| ProtocolObject::from_ref(&**u)).collect();
    p.clearContents();
    p.writeObjects(&NSArray::from_slice(&objs));
    super::view::files_of(&p).len()
}
