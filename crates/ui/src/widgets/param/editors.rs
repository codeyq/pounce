//! Continuous editors of a number: slider (C-07), knob and fader (C-37), angle dial. They share the drag of G-19 to G-22; a click changes
//! nothing and a double-click is reported to the row, which puts the value back (G-31); it is typed in the number beside it.
use super::super::*;
use super::number::{NumCfg, NumOut};
use super::{KeyState, ParamKind};
use crate::core::grammar;
use crate::core::value::{DragSpec, quantize};
use crate::core::{EditPhase, Key, Mods, Scale, Sense};
use crate::render::BoxStyle;
use crate::theme::*;
use pn_base::{Rect, Vec2, rect, vec2};

impl Ui {
    pub(crate) fn slider(&mut self, id: Id, r: Rect, v: f32, c: &NumCfg) -> NumOut {
        let t = self.theme;
        let o = self.interact(r, id, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        let (smin, smax, scale) = (c.d.smin, c.d.smax, c.d.scale);
        let int = c.d.kind == ParamKind::Int;
        let tr = rect(r.x + 3.0, r.cy() - 1.5, (r.w - 6.0).max(1.0), 3.0);
        let mut out = NumOut::new(v, o);
        let u = scale.to_unit(v, smin, smax);
        let key = id.child("acc");
        // of several values the one that leads may be at its limit while the others go on
        let spread = self.spread(&o, c, u);
        let (own, slack) = (int || spread.is_some(), spread.unwrap_or_default());
        let base = if own && self.value_dragging(&o) { *self.state::<f32>(key) } else { u.clamp(0.0, 1.0) };
        let (land, _) = c.stepping(1.0 / tr.w);
        let spec =
            DragSpec { per_pt: 1.0 / tr.w, vertical: false, lo: -slack.0, hi: 1.0 + slack.1, capture: false, land: &land, step_speed: 1.0 };
        if let Some((nu, phase)) = self.unit_drag(&o, base, &spec) {
            if own {
                *self.state::<f32>(key) = nu;
            }
            let x = c.store(scale.from_unit(nu, smin, smax));
            out.v = if spread.is_some() { x } else { x.clamp(smin, smax) };
            out.spread = spread.is_some();
            out.phase = Some(phase);
            out.relative = true;
        }
        let drag = self.value_dragging(&o);
        let u = scale.to_unit(out.v, smin, smax);
        let uc = u.clamp(0.0, 1.0);
        let dim = o.unavailable || c.off;
        let hair = self.draw.hair();
        let track = self.surface().line;
        self.draw.rrect(tr, 1.5, track);
        let u0 = scale.to_unit(if c.def == c.d.def[0] { c.d.origin() } else { c.def }, smin, smax).clamp(0.0, 1.0);
        let ud = scale.to_unit(c.def, smin, smax);
        if (0.0..=1.0).contains(&ud) {
            let x = self.draw.snap(tr.x + ud * tr.w - 0.5);
            let y = self.draw.snap(tr.b() + 1.0);
            self.draw.vline(x, y, 5.0, if dim { t.line_strong } else { t.text_3 });
        }
        // decided by the application and not known here: no thumb at a value that is none
        if matches!(c.auto, Some(None)) && !drag {
            return out;
        }
        let x = tr.x + uc * tr.w;
        if c.mixed && !drag {
            let (a, b) = (scale.to_unit(c.lo, smin, smax).clamp(0.0, 1.0), scale.to_unit(c.hi, smin, smax).clamp(0.0, 1.0));
            self.draw.rrect(rect(tr.x + a * tr.w, tr.y, ((b - a) * tr.w).max(3.0), 3.0), 1.5, t.text_4);
            return out;
        }
        let fill = if dim {
            t.text_4
        } else if drag {
            t.accent
        } else if o.hovered {
            t.text_2
        } else {
            t.fill_rest
        };
        let (a, b) = (tr.x + u0.min(uc) * tr.w, tr.x + u0.max(uc) * tr.w);
        if b - a > 0.2 {
            let y = self.draw.snap(tr.y);
            self.draw.boxed_free(rect(a, y, b - a, 3.0), &BoxStyle::new(fill).radius(1.5));
        }
        // The slit narrows on its target.
        let size = if drag {
            (3.0, 15.0)
        } else if o.hovered && !dim {
            (6.0, 14.0)
        } else {
            (5.0, 13.0)
        };
        let w = self.animate(id.child("tw"), size.0, M_PUPIL);
        let h = self.animate(id.child("th"), size.1, M_PUPIL);
        let p = vec2(x, r.cy());
        match c.key {
            _ if dim => self.draw.slit(p, w, h, t.text_4, None),
            _ if drag => self.draw.slit(p, w, h, t.accent, None),
            KeyState::Between | KeyState::Mixed => self.draw.slit(p, w, h, t.bg_well, Some((hair * 2.0, t.accent))),
            KeyState::On => self.draw.slit(p, w, h, t.accent, None),
            KeyState::None => self.draw.slit(p, w, h, t.text_1, None),
        }
        if !(0.0..=1.0).contains(&u) || c.at_limit(out.v) {
            let ex = if u >= 0.5 { r.r() - 3.0 } else { r.x };
            self.draw.rect(rect(ex, r.cy() - 1.5, 3.0, 3.0), if c.at_limit(out.v) { t.warn } else { t.text_1 });
        }
        out
    }
    /// Pan-style knob: 270° arc from the top center, vertical drag.
    pub(crate) fn knob(&mut self, id: Id, r: Rect, v: f32, c: &NumCfg) -> NumOut {
        use std::f32::consts::PI;
        let t = self.theme;
        let o = self.interact(r, id, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        let (smin, smax, scale) = (c.d.smin, c.d.smax, c.d.scale);
        let u = scale.to_unit(v, smin, smax).clamp(0.0, 1.0);
        let mut out = NumOut::new(v, o);
        let per_pt = 1.0 / 200.0;
        let (land, step_speed) = c.stepping(per_pt);
        let spec = DragSpec { per_pt, vertical: true, lo: 0.0, hi: 1.0, capture: true, land: &land, step_speed };
        if let Some((nu, phase)) = self.unit_drag(&o, u, &spec) {
            out.v = c.store(scale.from_unit(nu, smin, smax));
            out.phase = Some(phase);
            out.relative = true;
        }
        let u = scale.to_unit(out.v, smin, smax).clamp(0.0, 1.0);
        let drag = self.value_dragging(&o);
        let dim = o.unavailable || c.off;
        let p = r.center();
        let rad = r.w.min(r.h) * 0.5 - 1.5;
        let ang = |u: f32| (135.0 + 270.0 * u) * PI / 180.0;
        let track = self.surface().line;
        self.draw.arc(p, rad, 3.0, ang(0.0), ang(1.0), track, track, false);
        let u0 = scale.to_unit(c.d.origin(), smin, smax);
        let fill = if dim {
            t.text_4
        } else if drag {
            t.accent
        } else if o.hovered {
            t.text_1
        } else {
            t.text_2
        };
        if (u - u0).abs() > 0.002 {
            self.draw.arc(p, rad, 3.0, ang(u0.min(u)), ang(u0.max(u)), fill, fill, false);
        }
        let (s, cs) = ang(u).sin_cos();
        let ink = if dim {
            t.text_4
        } else if drag {
            t.accent
        } else {
            t.text_1
        };
        self.draw.line(vec2(p.x + cs * 4.0, p.y + s * 4.0), vec2(p.x + cs * 10.0, p.y + s * 10.0), 1.5, ink);
        out
    }
    /// Angle dial: drag around it; ⌘ lands on 15°.
    pub(crate) fn dial(&mut self, id: Id, r: Rect, v: f32, c: &NumCfg) -> NumOut {
        #[derive(Default, Clone, Copy)]
        struct D {
            last: f32,
            acc: f32,
            start: f32,
            began: bool,
            live: bool,
        }
        let t = self.theme;
        let o = self.interact(r, id, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        let mut out = NumOut::new(v, o);
        out.relative = true;
        let p = r.center();
        let a = |m: Vec2| (m.y - p.y).atan2(m.x - p.x).to_degrees();
        let (m, mods) = (self.input.mouse, self.input.mods);
        let mut st = *self.state::<D>(id);
        if o.drag_started && !grammar::makes_copy(mods) {
            // the threshold does not count
            st = D { last: a(o.origin + o.total - o.travel()), acc: v, start: v, began: false, live: true };
        }
        if st.live {
            if o.dragging && self.input.take(Mods::NONE, Key::Escape) {
                st.live = false;
                out.v = st.start;
                out.phase = st.began.then_some(EditPhase::Cancel);
                self.release();
            } else if o.drag_ended || !o.held {
                st.live = false;
                out.phase = st.began.then_some(EditPhase::End);
            } else {
                let now = a(m);
                let mut d = now - st.last;
                d -= (d / 360.0).round() * 360.0;
                st.last = now;
                if c.d.left {
                    d = -d
                }
                if d != 0.0 {
                    st.acc += d * if grammar::careful(mods) { grammar::FINE } else { 1.0 };
                    let n = if grammar::stepped(mods) { c.d.targets().land(st.acc) } else { quantize(st.acc, 1) };
                    if n != v {
                        out.v = n;
                        out.phase = Some(if st.began { EditPhase::Change } else { EditPhase::Begin });
                        st.began = true;
                    }
                }
            }
        }
        *self.state::<D>(id) = st;
        let drag = st.live && st.began;
        let hair = self.draw.hair();
        self.draw.circle_bordered(p, 9.0, t.bg_well, hair, if o.hovered { t.line_strong } else { t.line_firm });
        // 0° points up
        let (s, cs) = (if c.d.left { -out.v } else { out.v } - 90.0).to_radians().sin_cos();
        let ink = if o.unavailable || c.off {
            t.text_4
        } else if drag {
            t.accent
        } else if out.v != c.def {
            t.text_1
        } else {
            t.text_2
        };
        self.draw.line(vec2(p.x + cs * 2.0, p.y + s * 2.0), vec2(p.x + cs * 7.0, p.y + s * 7.0), 1.5, ink);
        out
    }
    /// Vertical fader with the dB law: slot, cap, ticks at the left.
    pub(crate) fn fader(&mut self, id: Id, r: Rect, v: f32, c: &NumCfg) -> NumOut {
        let t = self.theme;
        let o = self.interact(r, id, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        let (smin, smax, scale) = (c.d.smin, c.d.smax, c.d.scale);
        let cap_h = 34.0f32.min(r.h * 0.4);
        let travel = rect(r.x, r.y + cap_h * 0.5, r.w, (r.h - cap_h).max(1.0));
        let u = scale.to_unit(v, smin, smax).clamp(0.0, 1.0);
        let mut out = NumOut::new(v, o);
        let (land, _) = c.stepping(1.0 / travel.h);
        let spec = DragSpec { per_pt: 1.0 / travel.h, vertical: true, lo: 0.0, hi: 1.0, capture: false, land: &land, step_speed: 1.0 };
        if let Some((nu, phase)) = self.unit_drag(&o, u, &spec) {
            // 0 dB holds the cap for 5 pt of travel (C-37).
            let m = self.input.mods;
            let held = scale == Scale::Fader
                && phase != EditPhase::Cancel
                && !grammar::careful(m)
                && !grammar::stepped(m)
                && (nu - scale.to_unit(0.0, smin, smax)).abs() * travel.h <= 2.5;
            out.v = if held { 0.0 } else { quantize(scale.from_unit(nu, smin, smax), 1) }.clamp(c.d.min, c.d.max);
            out.phase = Some(phase);
            out.relative = true;
        }
        let u = scale.to_unit(out.v, smin, smax).clamp(0.0, 1.0);
        let drag = self.value_dragging(&o);
        let dim = o.unavailable || c.off;
        let cx = self.draw.snap(r.cx());
        let hair = self.draw.hair();
        let sf = self.surface();
        self.draw.rrect(rect(cx - 1.5, r.y, 3.0, r.h), 1.5, sf.well);
        if scale == Scale::Fader {
            for db in [12.0, 6.0, 0.0, -5.0, -10.0, -15.0, -20.0, -30.0, -40.0, -50.0, -60.0] {
                if db < smin || db > smax {
                    continue;
                }
                let y = travel.b() - scale.to_unit(db, smin, smax) * travel.h;
                let w = if db == 0.0 { 6.0 } else { 4.0 };
                self.draw.hline(cx - 3.0 - w, y, w, if db == 0.0 { t.text_3 } else { t.line_strong });
            }
        }
        let y = travel.b() - u * travel.h;
        let cap = self.draw.snap_rect(rect(cx - 11.0, y - cap_h * 0.5, 22.0, cap_h));
        let fill = if dim {
            sf.off
        } else if drag {
            t.bg_pressed
        } else if o.hovered {
            sf.hover
        } else {
            sf.control
        };
        self.draw.boxed(cap, &BoxStyle::new(fill).radius(R3).border(hair, t.line_strong));
        let line = if dim {
            t.text_4
        } else if drag {
            t.accent
        } else {
            t.text_1
        };
        self.draw.rect(rect(cap.x, cap.cy() - 1.0, cap.w, 2.0), line);
        out
    }
}
