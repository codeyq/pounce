//! Widgets. Every control is a builder: `Button::new("Export").primary().show(ui)`. Common attributes: `.at(rect)`, `.w(points)`,
//! `.fill()`, `.key("stable id")`, `.tip("description")`, `.unavailable(Some("reason"))`.
pub mod bars;
pub mod basic;
pub mod button;
pub mod choice;
pub mod color_pick;
pub mod curve;
pub mod display;
pub mod dock;
pub mod dropdown;
pub mod graph;
pub mod keys;
pub mod lists;
pub mod menu;
pub mod meter;
pub mod osc;
pub mod panel;
pub mod param;
pub mod ramp;
pub mod range;
pub mod scroll;
pub mod sheet;
pub mod text_edit;
pub mod time;
pub mod timecode;
pub mod toggle;
pub mod typed;
pub mod wheel;

pub use bars::*;
pub use basic::*;
pub use button::*;
pub use choice::*;
pub use curve::*;
pub use display::*;
pub use dock::*;
pub use dropdown::*;
pub use graph::*;
pub use keys::*;
pub use lists::*;
pub use menu::*;
pub use meter::*;
pub use osc::*;
pub use panel::*;
pub use param::*;
pub use ramp::*;
pub use range::*;
pub use scroll::*;
pub use sheet::*;
pub use text_edit::*;
pub use time::*;
pub use timecode::*;
pub use toggle::*;
pub use wheel::*;

use crate::core::{Caption, Flags, Id, Node, Place, Response, Role, Shortcut, Ui};
use pn_base::Rect;

/// Attributes shared by every control.
#[derive(Copy, Clone, Default)]
pub struct Attr<'a> {
    pub place: Place,
    pub key: Option<&'a str>,
    /// Description for the tooltip and assistive technology.
    pub tip: &'a str,
    pub shortcut: Option<Shortcut>,
    /// Why the control cannot be used; None = enabled.
    pub reason: Option<&'a str>,
    /// Address for agents.
    pub addr: &'a str,
    /// The command it runs.
    pub command: &'a str,
}
/// Implements the common builder methods for a widget with a field `a: Attr<'a>`.
#[macro_export]
macro_rules! attrs {
    ($t:ident) => {
        impl<'a> $t<'a> {
            /// Explicit rect instead of the flow.
            pub fn at(mut self, r: pn_base::Rect) -> Self {
                self.a.place = $crate::core::Place::At(r);
                self
            }
            /// Fixed width in the flow.
            pub fn w(mut self, w: f32) -> Self {
                self.a.place = $crate::core::Place::W(w);
                self
            }
            /// All remaining width of the flow.
            pub fn fill(mut self) -> Self {
                self.a.place = $crate::core::Place::Fill;
                self
            }
            /// Stable key for ids and automation paths (default: the label).
            pub fn key(mut self, k: &'a str) -> Self {
                self.a.key = Some(k);
                self
            }
            /// Description shown in the tooltip.
            pub fn tip(mut self, t: &'a str) -> Self {
                self.a.tip = t;
                self
            }
            pub fn shortcut(mut self, s: $crate::core::Shortcut) -> Self {
                self.a.shortcut = Some(s);
                self
            }
            /// With a reason the control is disabled and explains why.
            pub fn unavailable(mut self, reason: Option<&'a str>) -> Self {
                self.a.reason = reason;
                self
            }
            /// Address for agents, shown in the tooltip.
            pub fn addr(mut self, a: &'a str) -> Self {
                self.a.addr = a;
                self
            }
        }
    };
}

impl Ui {
    /// Start a control: resolves rect and id and enters the disabled scope.
    pub(crate) fn begin_ctl(&mut self, a: &Attr, key: &str, w: f32, h: f32) -> (Rect, Id) {
        let r = self.place(a.place, w, h);
        let r = self.draw.snap_rect(r);
        let id = self.make_id(a.key.unwrap_or(key));
        if let Some(s) = a.reason {
            self.push_reason(s);
        }
        (r, id)
    }
    /// Outline of a control at rest where contrast is increased (8.1).
    pub fn rest_outline(&mut self, r: Rect, radius: f32) {
        let line = self.theme.line_firm;
        if line.r > 0.3 {
            let hair = self.draw.hair();
            self.draw.stroke(r, radius, hair, line);
        }
    }
    /// Finish a control: tooltip and automation node.
    pub(crate) fn end_ctl(
        &mut self,
        a: &Attr,
        o: &Response,
        key: &str,
        name: &str,
        role: Role,
        icon_only: bool,
        f: impl FnOnce(&mut Node),
    ) {
        let reason = self.unavailable_reason().map(str::to_string);
        if o.hovered {
            let mut sub = String::new();
            for s in [reason.as_deref().unwrap_or(""), a.tip, a.addr] {
                if !s.is_empty() {
                    if !sub.is_empty() {
                        sub.push('\n');
                    }
                    sub.push_str(s);
                }
            }
            if icon_only || !sub.is_empty() || a.shortcut.is_some() {
                self.tooltip_of(o, name, a.shortcut, (!sub.is_empty()).then_some(sub.as_str()), a.command);
            }
            // The hint line says what it is and, if it cannot be used, why (G-25, G-73).
            let why = reason.as_deref().unwrap_or(a.tip);
            let hint = if why.is_empty() { name.to_string() } else { format!("{name} · {}", why.lines().next().unwrap_or("")) };
            if self.forced == 0 {
                self.set_hint(&hint);
            }
        }
        let (tip, addr, sc) = (a.tip, a.addr, a.shortcut);
        self.node(o.id, a.key.unwrap_or(key), o.rect, role, name, |n| {
            n.desc = tip.into();
            n.addr = addr.into();
            n.shortcut = sc.map_or(String::new(), |s| s.label());
            n.flag(Flags::HOVERED, o.hovered);
            n.flag(Flags::PRESSED, o.held);
            f(n);
        });
        if a.reason.is_some() {
            self.pop_reason();
        }
        if (o.focused || self.forced & 4 != 0) && self.focus_ring(o.id) {
            self.ring(o.rect, crate::theme::R3);
        }
    }
}
