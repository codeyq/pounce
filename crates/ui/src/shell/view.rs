//! The content view: layer host, mouse, keyboard, input method, dragging.
#![allow(unsafe_code)]
use super::app::{g, push};
use super::{frame, input, window};
use crate::core::{DragPhase, Event, ImeEvent, ImeState, Key, MouseButton, Phase, TouchPhase, WindowId};
use crate::text::ct::{byte_of_utf16, utf16_of};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use pn_base::{Vec2, vec2};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Ivars {
    id: Cell<WindowId>,
    /// Key event being interpreted by the input method.
    interpreting: RefCell<Option<Retained<NSEvent>>>,
    /// Something came out of it.
    handled: Cell<bool>,
    area: RefCell<Option<Retained<NSTrackingArea>>>,
}
define_class!(
    // SAFETY: NSView has no subclassing requirements that are violated here and View does not implement Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PounceView"]
    #[ivars = Ivars]
    pub(super) struct View;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for View {}

    // ---------------------------------------------------------------- view
    impl View {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn can_move_window(&self) -> bool {
            false
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, e: Option<&NSEvent>) -> bool {
            e.is_some_and(|e| {
                let p = self.point(e);
                let id = self.id();
                // a clean picture on a display is never the active window
                let bare = self.window().is_some_and(|w| !w.styleMask().contains(NSWindowStyleMask::Titled));
                bare || g(|s| s.first_click.borrow().iter().any(|r| r.0 == id && r.1.contains(p)))
            })
        }
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: calls the overridden method with its own argument.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            window::resized(self.id(), self.inLiveResize());
        }
        #[unsafe(method(viewDidChangeBackingProperties))]
        fn backing_changed(&self) {
            // SAFETY: super call without arguments.
            let _: () = unsafe { msg_send![super(self), viewDidChangeBackingProperties] };
            window::resized(self.id(), false);
            super::app::push_app(super::AppEvent::ScreenChanged);
        }
        #[unsafe(method(viewWillStartLiveResize))]
        fn start_resize(&self) {
            // SAFETY: super call without arguments.
            let _: () = unsafe { msg_send![super(self), viewWillStartLiveResize] };
            window::with(self.id(), |w| w.surface.set_transactional(true));
        }
        #[unsafe(method(viewDidEndLiveResize))]
        fn end_resize(&self) {
            // SAFETY: super call without arguments.
            let _: () = unsafe { msg_send![super(self), viewDidEndLiveResize] };
            window::with(self.id(), |w| w.surface.set_transactional(false));
            window::save_frame(self.id());
            frame::request();
        }
        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking(&self) {
            // SAFETY: super call without arguments.
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            if let Some(a) = self.ivars().area.take() {
                self.removeTrackingArea(&a);
            }
            let o = NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::MouseMoved
                | NSTrackingAreaOptions::CursorUpdate
                | NSTrackingAreaOptions::ActiveAlways
                | NSTrackingAreaOptions::InVisibleRect
                | NSTrackingAreaOptions::EnabledDuringMouseDrag;
            // SAFETY: the owner is the view itself, which implements the tracking methods.
            let a = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), self.bounds(), o, Some(self), None) };
            self.addTrackingArea(&a);
            self.ivars().area.replace(Some(a));
        }
        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            false
        }
        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<NSArray<NSAccessibilityElement>>> {
            Some(super::ax::children(self, self.id()))
        }
        #[unsafe(method_id(accessibilityFocusedUIElement))]
        fn accessibility_focus(&self) -> Option<Retained<super::ax::Element>> {
            super::ax::focused(self, self.id())
        }
        #[unsafe(method(cursorUpdate:))]
        fn cursor_update(&self, _e: &NSEvent) {
            super::cursor::refresh();
        }
    }

    // ---------------------------------------------------------------- mouse
    impl View {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, e: &NSEvent) {
            self.press(e, MouseButton::Left);
        }
        #[unsafe(method(rightMouseDown:))]
        fn right_down(&self, e: &NSEvent) {
            self.press(e, MouseButton::Right);
        }
        #[unsafe(method(otherMouseDown:))]
        fn other_down(&self, e: &NSEvent) {
            if e.buttonNumber() == 2 {
                self.press(e, MouseButton::Middle);
            }
        }
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, e: &NSEvent) {
            self.release(e, MouseButton::Left);
        }
        #[unsafe(method(rightMouseUp:))]
        fn right_up(&self, e: &NSEvent) {
            self.release(e, MouseButton::Right);
        }
        #[unsafe(method(otherMouseUp:))]
        fn other_up(&self, e: &NSEvent) {
            if e.buttonNumber() == 2 {
                self.release(e, MouseButton::Middle);
            }
        }
        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, e: &NSEvent) {
            self.moved(e);
        }
        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, e: &NSEvent) {
            self.moved(e);
        }
        #[unsafe(method(rightMouseDragged:))]
        fn right_dragged(&self, e: &NSEvent) {
            self.moved(e);
        }
        #[unsafe(method(otherMouseDragged:))]
        fn other_dragged(&self, e: &NSEvent) {
            self.moved(e);
        }
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, e: &NSEvent) {
            self.moved(e);
        }
        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _e: &NSEvent) {
            // it may be in another window already
            if g(|s| s.pointer_win.get()) == self.id() {
                push(Event::MouseLeave);
            }
        }
        #[unsafe(method(scrollWheel:))]
        fn scroll(&self, e: &NSEvent) {
            let pos = self.at(e);
            let precise = e.hasPreciseScrollingDeltas();
            let (x, y) = (e.scrollingDeltaX() as f32, e.scrollingDeltaY() as f32);
            let k = if precise { 1.0 } else { crate::core::grammar::WHEEL_PAN };
            let lim = |v: f32| if precise { v } else { v.clamp(-4.0, 4.0) };
            let (p, m) = (e.phase(), e.momentumPhase());
            let phase = if m.contains(NSEventPhase::Began) || m.contains(NSEventPhase::Changed) {
                Phase::Momentum
            } else if m.contains(NSEventPhase::Ended) || m.contains(NSEventPhase::Cancelled) {
                Phase::MomentumEnded
            } else if p.contains(NSEventPhase::Began) || p.contains(NSEventPhase::MayBegin) {
                Phase::Began
            } else if p.contains(NSEventPhase::Changed) {
                Phase::Changed
            } else if p.contains(NSEventPhase::Ended) || p.contains(NSEventPhase::Cancelled) {
                Phase::Ended
            } else {
                Phase::None
            };
            self.sync_mods(e);
            push(Event::Scroll { pos, delta: vec2(lim(x) * k, lim(y) * k), precise, phase });
        }
        #[unsafe(method(magnifyWithEvent:))]
        fn magnify(&self, e: &NSEvent) {
            let pos = self.at(e);
            push(Event::Magnify { pos, amount: e.magnification() as f32 });
        }
        #[unsafe(method(smartMagnifyWithEvent:))]
        fn smart_magnify(&self, e: &NSEvent) {
            let pos = self.at(e);
            push(Event::SmartZoom { pos });
        }
        #[unsafe(method(swipeWithEvent:))]
        fn swipe(&self, e: &NSEvent) {
            let pos = self.at(e);
            push(Event::Swipe { pos, delta: vec2(e.deltaX() as f32, e.deltaY() as f32) });
        }
        #[unsafe(method(pressureChangeWithEvent:))]
        fn pressure(&self, e: &NSEvent) {
            push(Event::Pressure { stage: e.stage().clamp(0, 2) as u8, pressure: e.pressure() });
        }
        // Fingers on the display. (Those on a trackpad come as scrolling and pinching: the view asks for direct ones alone.)
        #[unsafe(method(touchesBeganWithEvent:))]
        fn touches_began(&self, e: &NSEvent) {
            self.touches(e, NSTouchPhase::Began, TouchPhase::Began);
        }
        #[unsafe(method(touchesMovedWithEvent:))]
        fn touches_moved(&self, e: &NSEvent) {
            self.touches(e, NSTouchPhase::Moved, TouchPhase::Moved);
        }
        #[unsafe(method(touchesEndedWithEvent:))]
        fn touches_ended(&self, e: &NSEvent) {
            self.touches(e, NSTouchPhase::Ended, TouchPhase::Ended);
        }
        #[unsafe(method(touchesCancelledWithEvent:))]
        fn touches_cancelled(&self, e: &NSEvent) {
            self.touches(e, NSTouchPhase::Cancelled, TouchPhase::Cancelled);
        }
    }

    // ---------------------------------------------------------------- keyboard
    impl View {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, e: &NSEvent) {
            self.key(e);
        }
        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, e: &NSEvent) -> bool {
            self.equivalent(e)
        }
        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, e: &NSEvent) {
            push(Event::Mods(input::mods_of(e.modifierFlags())));
        }
        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _s: Option<&AnyObject>) {
            push(Event::Key { key: Key::Escape, mods: crate::core::Mods::NONE, repeat: false });
        }
        // Edit menu of the menu bar.
        #[unsafe(method(copy:))]
        fn copy(&self, _s: Option<&AnyObject>) {
            push(Event::Edit(crate::text::edit::EditCmd::Copy));
        }
        #[unsafe(method(cut:))]
        fn cut(&self, _s: Option<&AnyObject>) {
            push(Event::Edit(crate::text::edit::EditCmd::Cut));
        }
        #[unsafe(method(paste:))]
        fn paste(&self, _s: Option<&AnyObject>) {
            push(Event::Edit(crate::text::edit::EditCmd::Paste));
        }
        #[unsafe(method(selectAll:))]
        fn select_all(&self, _s: Option<&AnyObject>) {
            push(Event::Edit(crate::text::edit::EditCmd::SelectAll));
        }
    }

    // ---------------------------------------------------------------- input method
    // SAFETY: the signatures match the protocol.
    unsafe impl NSTextInputClient for View {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text(&self, s: &AnyObject, range: NSRange) {
            self.ivars().handled.set(true);
            let text = plain(s);
            if text.is_empty() {
                return;
            }
            let replace = doc_range(range);
            let composing = ime(|i| i.marked.is_some()).unwrap_or(false);
            shadow(|i| {
                let r = replace.clone().or(i.marked.clone()).unwrap_or(i.sel.clone());
                put(i, r, &text);
                i.marked = None;
            });
            if composing || replace.is_some() {
                push(Event::Ime(ImeEvent::Commit { text, replace }));
            } else {
                push(Event::Text(text));
            }
        }
        #[unsafe(method(doCommandBySelector:))]
        fn do_command(&self, sel: Sel) {
            self.ivars().handled.set(true);
            let e = self.ivars().interpreting.borrow().clone();
            // Keys with a meaning of their own travel as keys; the editor resolves them like everybody else's.
            if let Some((key, mods)) = e.as_ref().and_then(|e| input::key_of(e)) {
                if !matches!(key, Key::Char(_) | Key::Space) {
                    push(Event::Key { key, mods, repeat: e.is_some_and(|e| e.isARepeat()) });
                    return;
                }
            }
            if let Some(c) = input::edit_selector(sel) {
                push(Event::Edit(c));
            }
        }
        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked(&self, s: &AnyObject, sel: NSRange, range: NSRange) {
            self.ivars().handled.set(true);
            let text = plain(s);
            let b = |u: usize| byte_of_utf16(&text, u);
            let inner = b(sel.location.min(1 << 30))..b((sel.location + sel.length).min(1 << 30));
            let replace = doc_range(range);
            shadow(|i| {
                let r = replace.clone().or(i.marked.clone()).unwrap_or(i.sel.clone());
                let at = r.start;
                put(i, r, &text);
                i.marked = (!text.is_empty()).then_some(at..at + text.len());
                i.sel = at + inner.start..at + inner.end;
            });
            push(Event::Ime(ImeEvent::Marked { text, sel: inner, replace }));
        }
        #[unsafe(method(unmarkText))]
        fn unmark(&self) {
            shadow(|i| i.marked = None);
            push(Event::Ime(ImeEvent::Unmark));
        }
        #[unsafe(method(selectedRange))]
        fn selected_range(&self) -> NSRange {
            ime(|i| utf16_range(&i.text, &i.sel)).unwrap_or(NSRange { location: NSNotFound as usize, length: 0 })
        }
        #[unsafe(method(markedRange))]
        fn marked_range(&self) -> NSRange {
            ime(|i| i.marked.as_ref().map(|m| utf16_range(&i.text, m))).flatten().unwrap_or(NSRange { location: NSNotFound as usize, length: 0 })
        }
        #[unsafe(method(hasMarkedText))]
        fn has_marked(&self) -> bool {
            ime(|i| i.marked.is_some()).unwrap_or(false)
        }
        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))]
        fn substring(&self, range: NSRange, actual: *mut NSRange) -> Option<Retained<NSAttributedString>> {
            self.text_in(range, actual)
        }
        #[unsafe(method_id(validAttributesForMarkedText))]
        fn valid_attributes(&self) -> Retained<NSArray<NSAttributedStringKey>> {
            NSArray::new()
        }
        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, _range: NSRange, _actual: *mut NSRange) -> NSRect {
            let c = ime(|i| i.caret).unwrap_or(pn_base::rect(0.0, 0.0, 1.0, 16.0));
            let r = NSRect::new(NSPoint::new(c.x as f64, c.y as f64), NSSize::new(c.w.max(1.0) as f64, c.h as f64));
            // the text may be in another window than the one with the keyboard
            window::with_view(g(|s| s.ime_win.get()), |v| {
                let r = v.convertRect_toView(r, None);
                v.window().map_or(r, |w| w.convertRectToScreen(r))
            })
            .unwrap_or(r)
        }
        #[unsafe(method(characterIndexForPoint:))]
        fn character_index(&self, _p: NSPoint) -> usize {
            NSNotFound as usize
        }
    }

    // ---------------------------------------------------------------- dragging
    // SAFETY: the signatures match the protocol.
    unsafe impl NSDraggingDestination for View {
        #[unsafe(method(draggingEntered:))]
        fn drag_entered(&self, d: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.drag(d, DragPhase::Over)
        }
        #[unsafe(method(draggingUpdated:))]
        fn drag_updated(&self, d: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.drag(d, DragPhase::Over)
        }
        #[unsafe(method(draggingExited:))]
        fn drag_exited(&self, _d: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            push(Event::Files { pos: vec2(-1e4, -1e4), paths: vec![], phase: DragPhase::Leave });
        }
        #[unsafe(method(prepareForDragOperation:))]
        fn drag_prepare(&self, _d: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            g(|s| s.accept_files.get())
        }
        #[unsafe(method(performDragOperation:))]
        fn drag_perform(&self, d: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.drag(d, DragPhase::Drop);
            true
        }
    }
    // SAFETY: the signature matches the protocol.
    unsafe impl NSDraggingSource for View {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn source_mask(&self, _s: &NSDraggingSession, _c: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy | NSDragOperation::Link | NSDragOperation::Generic
        }
    }
);
/// It comes from a pen on a tablet. (Other kinds of events have no subtype, and asking them is an error.)
fn tablet(e: &NSEvent) -> bool {
    matches!(e.r#type(), NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged | NSEventType::LeftMouseUp) && e.subtype() == NSEventSubtype::TabletPoint
}
/// How hard a pen is pressed, before what it does.
fn pen(e: &NSEvent) {
    if tablet(e) {
        push(Event::Pressure { stage: 0, pressure: e.pressure() })
    }
}
impl View {
    pub fn new(mtm: MainThreadMarker, r: NSRect, id: WindowId) -> Retained<View> {
        let this = View::alloc(mtm).set_ivars(Ivars { id: Cell::new(id), ..Default::default() });
        // SAFETY: NSView's designated initializer.
        let v: Retained<View> = unsafe { msg_send![super(this), initWithFrame: r] };
        // SAFETY: constant pasteboard type name.
        let types = NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]);
        v.registerForDraggedTypes(&types);
        // fingers on the display (those on a trackpad have their gestures)
        v.setAllowedTouchTypes(NSTouchTypeMask::Direct);
        v
    }
    /// ⌘ combinations: ours if the registry or the text editor knows them, else the menu bar's (Quit, Hide, Minimize).
    fn equivalent(&self, e: &NSEvent) -> bool {
        if e.r#type() != NSEventType::KeyDown || !self.window().is_some_and(|w| w.isKeyWindow()) {
            return false;
        }
        let Some((key, mods)) = input::key_of(e) else { return false };
        if !mods.cmd() || !input::wants(key, mods) {
            return false;
        }
        push(Event::Key { key, mods, repeat: e.isARepeat() });
        true
    }
    fn text_in(&self, range: NSRange, actual: *mut NSRange) -> Option<Retained<NSAttributedString>> {
        let (s, r) = ime(|i| {
            let a = byte_of_utf16(&i.text, range.location);
            let b = byte_of_utf16(&i.text, range.location.saturating_add(range.length)).max(a);
            (i.text[a..b].to_string(), utf16_range(&i.text, &(a..b)))
        })?;
        if !actual.is_null() {
            // SAFETY: AppKit passes a valid pointer or null.
            unsafe { *actual = r };
        }
        Some(NSAttributedString::from_nsstring(&NSString::from_str(&s)))
    }
    pub fn id(&self) -> WindowId {
        self.ivars().id.get()
    }
    /// Window and position of a drag between widgets, which may have left this window.
    fn follow(&self, e: &NSEvent) -> Option<(WindowId, Vec2)> {
        if !g(|s| s.dragging.get()) {
            return None;
        }
        let screen = self.window()?.convertPointToScreen(e.locationInWindow());
        let id = window::at_screen(screen).filter(|id| *id != self.id())?;
        let p = window::with_view(id, |v| Some(v.convertPoint_fromView(v.window()?.convertPointFromScreen(screen), None)))??;
        Some((id, vec2(p.x as f32, p.y as f32)))
    }
    fn point(&self, e: &NSEvent) -> Vec2 {
        let p = self.convertPoint_fromView(e.locationInWindow(), None);
        vec2(p.x as f32, p.y as f32)
    }
    /// Position of an event; frozen while the cursor is captured.
    fn at(&self, e: &NSEvent) -> Vec2 {
        if g(|s| s.captured.get()) {
            return frame::pointer();
        }
        let (id, p) = self.follow(e).unwrap_or_else(|| (self.id(), self.point(e)));
        enter(id);
        g(|s| s.pointer.set(p));
        p
    }
    fn sync_mods(&self, e: &NSEvent) {
        let m = input::mods_of(e.modifierFlags());
        if g(|s| {
            let last = s.events.borrow().iter().rev().find_map(|e| if let Event::Mods(m) = e { Some(*m) } else { None });
            last.is_none_or(|l| l != m)
        }) && input::current_mods() != m
        {
            push(Event::Mods(m));
        }
    }
    fn touches(&self, e: &NSEvent, of: NSTouchPhase, phase: TouchPhase) {
        enter(self.id());
        self.sync_mods(e);
        for t in e.touchesMatchingPhase_inView(of, Some(self)) {
            let p = t.locationInView(Some(self));
            // SAFETY: an object that answers `hash`, as every one does.
            let id: usize = unsafe { msg_send![&*t.identity(), hash] };
            push(Event::Touch { id: id as u64, pos: vec2(p.x as f32, p.y as f32), phase, pressure: None });
        }
    }
    fn press(&self, e: &NSEvent, b: MouseButton) {
        g(|s| *s.mouse_event.borrow_mut() = Some(e.copy()));
        self.sync_mods(e);
        pen(e);
        let pos = self.at(e);
        push(Event::MouseDown { pos, button: b, clicks: e.clickCount().max(1) as u32 });
        // A press in the title bar may have to move the window with this very event.
        if pos.y < 56.0 && b == MouseButton::Left {
            frame::run();
        }
    }
    fn release(&self, e: &NSEvent, b: MouseButton) {
        let pos = self.at(e);
        push(Event::MouseUp { pos, button: b });
        if tablet(e) {
            push(Event::Pressure { stage: 0, pressure: 0.0 })
        }
    }
    fn moved(&self, e: &NSEvent) {
        g(|s| *s.mouse_event.borrow_mut() = Some(e.copy()));
        self.sync_mods(e);
        pen(e);
        let was = g(|s| s.pointer_win.get());
        let old = frame::pointer();
        let captured = g(|s| s.captured.get());
        let pos = self.at(e);
        // Positions in two windows have nothing to do with each other.
        let old = if g(|s| s.pointer_win.get()) == was { old } else { vec2(-1e4, -1e4) };
        // Physical motion keeps flowing while the cursor stands still.
        let delta = if captured || old.x < -1e3 { vec2(e.deltaX() as f32, e.deltaY() as f32) } else { pos - old };
        let delta = if old.x < -1e3 && !captured { vec2(0.0, 0.0) } else { delta };
        push(Event::MouseMove { pos, delta });
    }
    fn key(&self, e: &NSEvent) {
        let k = input::key_of(e);
        let editing = g(|s| s.ime.borrow().is_some());
        let mods = input::mods_of(e.modifierFlags());
        if editing && !mods.cmd() {
            self.ivars().handled.set(false);
            self.ivars().interpreting.replace(Some(e.copy()));
            self.interpretKeyEvents(&NSArray::from_slice(&[e]));
            self.ivars().interpreting.replace(None);
            if self.ivars().handled.get() {
                return;
            }
        }
        if let Some((key, mods)) = k {
            push(Event::Key { key, mods, repeat: e.isARepeat() });
        }
    }
    fn drag(&self, d: &ProtocolObject<dyn NSDraggingInfo>, phase: DragPhase) -> NSDragOperation {
        let p = self.convertPoint_fromView(d.draggingLocation(), None);
        let pos = vec2(p.x as f32, p.y as f32);
        enter(self.id());
        g(|s| s.pointer.set(pos));
        push(Event::Files { pos, paths: files_of(&d.draggingPasteboard()), phase });
        // The answer is about the last frame: make it this position's.
        frame::run();
        if phase == DragPhase::Drop || g(|s| s.accept_files.get()) { NSDragOperation::Copy } else { NSDragOperation::None }
    }
    /// Hand files to other applications, continuing the current mouse drag.
    pub fn start_file_drag(&self, files: &[PathBuf]) {
        let Some(e) = g(|s| s.mouse_event.borrow().clone()) else { return };
        let p = self.convertPoint_fromView(e.locationInWindow(), None);
        let ws = NSWorkspace::sharedWorkspace();
        let items: Vec<Retained<NSDraggingItem>> = files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let path = NSString::from_str(&f.to_string_lossy());
                let url = NSURL::fileURLWithPath(&path);
                let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), ProtocolObject::from_ref(&*url));
                let icon = ws.iconForFile(&path);
                let r = NSRect::new(NSPoint::new(p.x - 16.0 + 6.0 * i as f64, p.y - 16.0 + 6.0 * i as f64), NSSize::new(32.0, 32.0));
                // SAFETY: an image is a valid dragging image content.
                unsafe { item.setDraggingFrame_contents(r, Some(&icon)) };
                item
            })
            .collect();
        let refs: Vec<&NSDraggingItem> = items.iter().map(|i| &**i).collect();
        self.beginDraggingSessionWithItems_event_source(&NSArray::from_slice(&refs), &e, ProtocolObject::from_ref(self));
        // The session swallows the release.
        push(Event::MouseUp { pos: frame::pointer(), button: MouseButton::Left });
    }
}
/// The pointer is in this window now.
fn enter(id: WindowId) {
    if g(|s| s.pointer_win.replace(id)) != id {
        push(Event::Window(id));
    }
}
/// Paths on a pasteboard.
pub(super) fn files_of(p: &NSPasteboard) -> Vec<PathBuf> {
    let classes = NSArray::from_slice(&[objc2::class!(NSURL)]);
    // SAFETY: NSURL implements NSPasteboardReading; no options.
    let Some(o) = (unsafe { p.readObjectsForClasses_options(&classes, None) }) else { return vec![] };
    o.iter()
        .filter_map(|u| u.downcast::<NSURL>().ok())
        .filter(|u| u.isFileURL())
        .filter_map(|u| u.path())
        .map(|p| PathBuf::from(p.to_string()))
        .collect()
}
/// NSString or NSAttributedString → text.
fn plain(o: &AnyObject) -> String {
    if let Some(a) = o.downcast_ref::<NSAttributedString>() {
        a.string().to_string()
    } else if let Some(s) = o.downcast_ref::<NSString>() {
        s.to_string()
    } else {
        String::new()
    }
}
fn ime<R>(f: impl FnOnce(&ImeState) -> R) -> Option<R> {
    g(|s| s.ime.borrow().as_ref().map(f))
}
/// Keep the copy of the editor state right until the next frame replaces it: input methods ask in between.
fn shadow(f: impl FnOnce(&mut ImeState)) {
    g(|s| {
        if let Some(i) = s.ime.borrow_mut().as_mut() {
            f(i)
        }
    })
}
fn put(i: &mut ImeState, r: Range<usize>, t: &str) {
    let (a, b) = (r.start.min(i.text.len()), r.end.min(i.text.len()));
    if i.text.is_char_boundary(a) && i.text.is_char_boundary(b) && a <= b {
        i.text.replace_range(a..b, t);
        i.sel = a + t.len()..a + t.len();
    }
}
fn utf16_range(s: &str, r: &Range<usize>) -> NSRange {
    let (a, b) = (utf16_of(s, r.start), utf16_of(s, r.end));
    NSRange { location: a, length: b.saturating_sub(a) }
}
fn doc_range(r: NSRange) -> Option<Range<usize>> {
    if r.location == NSNotFound as usize {
        return None;
    }
    ime(|i| byte_of_utf16(&i.text, r.location)..byte_of_utf16(&i.text, r.location.saturating_add(r.length)))
}
/// Text editor state of a finished frame.
pub(super) fn set_ime(new: Option<ImeState>) {
    let changed = g(|s| {
        let mut cur = s.ime.borrow_mut();
        let was = cur.is_some();
        let moved = cur.as_ref().map(|i| i.caret) != new.as_ref().map(|i| i.caret);
        *cur = new;
        (was, cur.is_some(), moved)
    });
    let Some(mtm) = MainThreadMarker::new() else { return };
    if let Some(c) = NSTextInputContext::currentInputContext(mtm) {
        match changed {
            (true, false, _) => c.discardMarkedText(),
            (_, true, true) => c.invalidateCharacterCoordinates(),
            _ => {}
        }
    }
}
