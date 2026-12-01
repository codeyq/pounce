//! The automation tree as accessibility elements (8.5): built when an assistive technology asks for the view's children.
#![allow(unsafe_code)]
use super::app::push;
use super::{frame, window};
use crate::core::{Event, Flags, MouseButton, Node, Role};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use pn_base::{Vec2, vec2};
use std::cell::Cell;

#[derive(Default)]
pub(super) struct Ivars {
    win: Cell<crate::core::WindowId>,
    center: Cell<(f32, f32)>,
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
            let (x, y) = self.ivars().center.get();
            click(self.ivars().win.get(), vec2(x, y));
            true
        }
    }
);
/// A press and release where the widget is.
fn click(w: crate::core::WindowId, p: Vec2) {
    push(Event::Window(w));
    push(Event::MouseMove { pos: p, delta: vec2(0.0, 0.0) });
    push(Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 });
    push(Event::MouseUp { pos: p, button: MouseButton::Left });
}
fn role(n: &Node) -> &'static NSAccessibilityRole {
    // SAFETY: constant strings of AppKit.
    unsafe {
        match n.role {
            Role::Button | Role::Tab | Role::Badge => NSAccessibilityButtonRole,
            Role::Toggle | Role::Checkbox | Role::Switch => NSAccessibilityCheckBoxRole,
            Role::Radio => NSAccessibilityRadioButtonRole,
            Role::Slider | Role::Knob | Role::Fader | Role::Wheel => NSAccessibilitySliderRole,
            Role::Field | Role::Number | Role::Timecode => NSAccessibilityTextFieldRole,
            Role::TextArea => NSAccessibilityTextAreaRole,
            Role::Dropdown => NSAccessibilityPopUpButtonRole,
            Role::MenuItem => NSAccessibilityMenuItemRole,
            Role::Row | Role::TreeItem | Role::GridItem => NSAccessibilityRowRole,
            Role::Cell => NSAccessibilityCellRole,
            Role::Meter | Role::Progress => NSAccessibilityProgressIndicatorRole,
            Role::Splitter => NSAccessibilitySplitterRole,
            Role::Image => NSAccessibilityImageRole,
            Role::Link => NSAccessibilityLinkRole,
            Role::Text | Role::Tooltip | Role::Toast => NSAccessibilityStaticTextRole,
            Role::Color => NSAccessibilityColorWellRole,
            _ => NSAccessibilityGroupRole,
        }
    }
}
fn state(n: &Node) -> String {
    let words = [
        (Flags::CHECKED, "ui.ax_on"),
        (Flags::SELECTED, "ui.ax_selected"),
        (Flags::OFF, "ui.off"),
        (Flags::MIXED, "ui.mixed"),
        (Flags::EXPANDED, "ui.ax_expanded"),
    ];
    let mut v: Vec<String> = vec![];
    if !n.value.is_empty() {
        v.push(n.value.clone());
    }
    v.extend(words.iter().filter(|w| n.flags.has(w.0)).map(|w| crate::i18n::tr(w.1).text.to_string()));
    v.join(", ")
}
/// Elements of the last frame. The first request starts recording and returns what exists.
pub(super) fn children(parent: &super::view::View, id: crate::core::WindowId) -> Retained<NSArray<NSAccessibilityElement>> {
    let (nodes, k) = frame::with_core(|c| {
        c.ui.set_recording(true);
        (c.ui.tree().nodes.clone(), c.ui.opts.scale.clamp(0.5, 3.0))
    })
    .unwrap_or_default();
    if nodes.is_empty() {
        frame::request();
    }
    let Some(w) = window::ns_window_of(id) else { return NSArray::new() };
    let list: Vec<Retained<NSAccessibilityElement>> = nodes
        .iter()
        .filter(|n| n.win == id && !n.visible.is_empty() && !(n.label.is_empty() && n.value.is_empty()))
        .map(|n| {
            let v = n.visible;
            let r = NSRect::new(NSPoint::new((v.x * k) as f64, (v.y * k) as f64), NSSize::new((v.w * k) as f64, (v.h * k) as f64));
            let screen = w.convertRectToScreen(parent.convertRect_toView(r, None));
            let e = Element::alloc().set_ivars(Ivars { win: Cell::new(id), center: Cell::new((v.cx() * k, v.cy() * k)) });
            // SAFETY: NSAccessibilityElement's init.
            let e: Retained<Element> = unsafe { msg_send![super(e), init] };
            e.setAccessibilityRole(Some(role(n)));
            e.setAccessibilityFrame(screen);
            e.setAccessibilityLabel(Some(&NSString::from_str(&n.label)));
            e.setAccessibilityIdentifier(Some(&NSString::from_str(&n.path)));
            let help = [n.reason.as_str(), n.desc.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(". ");
            e.setAccessibilityHelp(Some(&NSString::from_str(&help)));
            e.setAccessibilityEnabled(!n.flags.has(Flags::UNAVAILABLE));
            // SAFETY: a string is a valid value; the parent outlives its elements.
            unsafe {
                e.setAccessibilityValue(Some(&NSString::from_str(&state(n)) as &AnyObject));
                e.setAccessibilityParent(Some(parent));
            }
            Retained::into_super(e)
        })
        .collect();
    let refs: Vec<&NSAccessibilityElement> = list.iter().map(|e| &**e).collect();
    NSArray::from_slice(&refs)
}
