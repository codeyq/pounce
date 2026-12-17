//! The elements of `core::speak` as elements of the system (8.5): built when an assistive technology asks for them, kept by their path as long as they are
//! there, so that whoever stands on one stays on it.
#![allow(unsafe_code)]
use super::app::push;
use super::{frame, window};
use crate::core::speak::{self, Kind, Value};
use crate::core::{Event, Id, MouseButton, Ui, WindowId};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use pn_base::{Vec2, vec2};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

pub(super) struct Ivars {
    win: Cell<WindowId>,
    center: Cell<(f32, f32)>,
    id: Cell<Id>,
    can: Cell<speak::Acts>,
}
impl Default for Ivars {
    fn default() -> Self {
        Ivars { win: Cell::new(WindowId::MAIN), center: Cell::new((0.0, 0.0)), id: Cell::new(Id::NONE), can: Default::default() }
    }
}
define_class!(
    // SAFETY: NSAccessibilityElement has no subclassing requirements and Element does not implement Drop.
    #[unsafe(super(NSAccessibilityElement, NSObject))]
    #[name = "PounceElement"]
    #[ivars = Ivars]
    pub(super) struct Element;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for Element {}

    impl Element {
        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            let can = self.ivars().can.get().press;
            if can {
                self.click(MouseButton::Left);
            }
            can
        }
        #[unsafe(method(accessibilityPerformShowMenu))]
        fn menu(&self) -> bool {
            let can = self.ivars().can.get().menu;
            if can {
                self.click(MouseButton::Right);
            }
            can
        }
        #[unsafe(method(accessibilityPerformIncrement))]
        fn increment(&self) -> bool {
            self.step(true)
        }
        #[unsafe(method(accessibilityPerformDecrement))]
        fn decrement(&self) -> bool {
            self.step(false)
        }
        #[unsafe(method(setAccessibilityFocused:))]
        fn focus(&self, on: bool) {
            let id = self.ivars().id.get();
            frame::with_core(|c| c.ui.set_focus(if on { id } else { Id::NONE }, true));
            frame::request();
        }
    }
);
impl Element {
    /// A press and release where it is.
    fn click(&self, button: MouseButton) {
        let (x, y) = self.ivars().center.get();
        let pos = vec2(x, y);
        push(Event::Window(self.ivars().win.get()));
        push(Event::MouseMove { pos, delta: vec2(0.0, 0.0) });
        push(Event::MouseDown { pos, button, clicks: 1 });
        push(Event::MouseUp { pos, button });
    }
    /// One unit, as `[` and `]` change what has the keyboard (G-34).
    fn step(&self, up: bool) -> bool {
        let can = self.ivars().can.get().step;
        if can {
            let id = self.ivars().id.get();
            frame::with_core(|c| c.ui.step_value(id, up));
            frame::request();
        }
        can
    }
}
fn role(k: Kind) -> &'static NSAccessibilityRole {
    // SAFETY: constant strings of AppKit.
    unsafe {
        match k {
            Kind::Group | Kind::Dialog => NSAccessibilityGroupRole,
            Kind::List => NSAccessibilityListRole,
            Kind::Menu => NSAccessibilityMenuRole,
            Kind::MenuItem => NSAccessibilityMenuItemRole,
            Kind::Button => NSAccessibilityButtonRole,
            Kind::Link => NSAccessibilityLinkRole,
            Kind::Check => NSAccessibilityCheckBoxRole,
            Kind::Radio | Kind::Tab => NSAccessibilityRadioButtonRole,
            Kind::Slider => NSAccessibilitySliderRole,
            Kind::Field => NSAccessibilityTextFieldRole,
            Kind::TextArea => NSAccessibilityTextAreaRole,
            Kind::PopUp => NSAccessibilityPopUpButtonRole,
            Kind::Row => NSAccessibilityRowRole,
            Kind::Progress => NSAccessibilityProgressIndicatorRole,
            Kind::Level => NSAccessibilityLevelIndicatorRole,
            Kind::Splitter => NSAccessibilitySplitterRole,
            Kind::Image => NSAccessibilityImageRole,
            Kind::Text => NSAccessibilityStaticTextRole,
            Kind::Color => NSAccessibilityColorWellRole,
            Kind::Ruler => NSAccessibilityRulerRole,
            Kind::Handle => NSAccessibilityHandleRole,
            Kind::Item => NSAccessibilityLayoutItemRole,
            Kind::Area => NSAccessibilityLayoutAreaRole,
        }
    }
}
#[derive(Default)]
struct Kept {
    all: HashMap<(WindowId, String), Retained<Element>>,
    /// What lies in no other one, of the pass it was built in.
    top: HashMap<WindowId, (u64, Retained<NSArray<NSAccessibilityElement>>)>,
    focused: Option<Retained<Element>>,
    /// Somebody has asked: what comes is told.
    asked: bool,
    said: Vec<String>,
    focus: Id,
}
thread_local! {
    static KEPT: RefCell<Kept> = RefCell::default();
}
/// Elements of the last frame. The first request starts recording and returns what exists.
pub(super) fn children(parent: &super::view::View, id: WindowId) -> Retained<NSArray<NSAccessibilityElement>> {
    let told = frame::with_core(|c| {
        c.ui.set_recording(true);
        (c.ui.pass_no(), speak::elements(c.ui.tree(), id), c.ui.opts.scale.clamp(0.5, 3.0))
    });
    let Some((pass, list, k)) = told.filter(|t| !t.1.is_empty()) else {
        frame::request();
        return NSArray::new();
    };
    let Some(w) = window::ns_window_of(id) else { return NSArray::new() };
    KEPT.with_borrow_mut(|kept| {
        kept.asked = true;
        if let Some((_, top)) = kept.top.get(&id).filter(|t| t.0 == pass) {
            return top.clone();
        }
        kept.focused = None;
        let made: Vec<Retained<Element>> = list
            .iter()
            .map(|e| {
                let x = kept.all.get(&(id, e.path.clone())).cloned().unwrap_or_else(|| {
                    let x = Element::alloc().set_ivars(Ivars::default());
                    // SAFETY: NSAccessibilityElement's init.
                    let x: Retained<Element> = unsafe { msg_send![super(x), init] };
                    x
                });
                let v = e.rect;
                let r = NSRect::new(NSPoint::new((v.x * k) as f64, (v.y * k) as f64), NSSize::new((v.w * k) as f64, (v.h * k) as f64));
                let i = x.ivars();
                i.win.set(id);
                i.center.set((v.cx() * k, v.cy() * k));
                i.id.set(e.id);
                i.can.set(e.acts);
                x.setAccessibilityRole(Some(role(e.kind)));
                // SAFETY: constant strings of AppKit.
                let sub = unsafe {
                    match e.kind {
                        Kind::Dialog => Some(NSAccessibilityDialogSubrole),
                        Kind::Tab => Some(NSAccessibilityTabButtonSubrole),
                        _ => None,
                    }
                };
                x.setAccessibilitySubrole(sub);
                x.setAccessibilityFrame(w.convertRectToScreen(parent.convertRect_toView(r, None)));
                x.setAccessibilityLabel(Some(&NSString::from_str(&e.name)));
                x.setAccessibilityIdentifier(Some(&NSString::from_str(&e.path)));
                x.setAccessibilityHelp(Some(&NSString::from_str(&e.help)));
                x.setAccessibilityEnabled(e.enabled);
                x.setAccessibilitySelected(e.selected == Some(true));
                x.setAccessibilityExpanded(e.expanded == Some(true));
                let value: Option<Retained<AnyObject>> = match &e.value {
                    Value::None => None,
                    Value::Text(t) => Some(Retained::into_super(Retained::into_super(NSString::from_str(t)))),
                    Value::State(n) => Some(Retained::into_super(Retained::into_super(Retained::into_super(NSNumber::new_u8(*n))))),
                };
                // SAFETY: a string or a number is a valid value.
                unsafe { x.setAccessibilityValue(value.as_deref()) };
                if e.focused {
                    kept.focused = Some(x.clone());
                }
                x
            })
            .collect();
        let mut below: Vec<Vec<&NSAccessibilityElement>> = vec![vec![]; list.len()];
        let mut top: Vec<&NSAccessibilityElement> = vec![];
        for (x, e) in made.iter().zip(&list) {
            match e.parent {
                Some(p) => below[p].push(x),
                None => top.push(x),
            }
        }
        for ((x, e), kids) in made.iter().zip(&list).zip(&below) {
            let above: &AnyObject = match e.parent {
                Some(p) => &made[p],
                None => parent,
            };
            let kids = NSArray::from_slice(kids);
            // SAFETY: the parent outlives its elements, and the array holds elements.
            unsafe {
                x.setAccessibilityParent(Some(above));
                let kids: &NSArray = std::mem::transmute::<&NSArray<NSAccessibilityElement>, &NSArray>(&kids);
                x.setAccessibilityChildren(Some(kids));
            }
        }
        let top = NSArray::from_slice(&top);
        kept.all.retain(|k, _| k.0 != id);
        kept.all.extend(list.iter().zip(made).map(|(e, x)| ((id, e.path.clone()), x)));
        kept.top.insert(id, (pass, top.clone()));
        top
    })
}
/// The element that has the keyboard.
pub(super) fn focused(parent: &super::view::View, id: WindowId) -> Option<Retained<Element>> {
    children(parent, id);
    KEPT.with_borrow(|k| k.focused.clone())
}
/// After a frame: where the keyboard is now, and messages that have come.
pub(super) fn after(ui: &Ui) {
    let (focus, new) = KEPT.with_borrow_mut(|k| {
        if !k.asked {
            return (false, vec![]);
        }
        let new = speak::announced(&k.said, ui.tree());
        k.said = speak::messages(ui.tree());
        let now = speak::keyboard(ui.tree());
        let focus = std::mem::replace(&mut k.focus, now) != now;
        (focus, new)
    });
    let Some(w) = window::ns_window().filter(|_| focus || !new.is_empty()) else { return };
    let w: &AnyObject = &w;
    // SAFETY: the window is an element, the keys and values are those that AppKit names.
    unsafe {
        if focus {
            NSAccessibilityPostNotification(w, NSAccessibilityFocusedUIElementChangedNotification);
        }
        for t in new {
            let (text, level) = (NSString::from_str(&t), NSNumber::new_isize(NSAccessibilityPriorityLevel::Medium.0));
            let values: [&AnyObject; 2] = [&text, &level];
            let info = NSDictionary::from_slices(&[NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey], &values);
            NSAccessibilityPostNotificationWithUserInfo(w, NSAccessibilityAnnouncementRequestedNotification, Some(&info));
        }
    }
}
