//! Polygon and Bézier paths: points are objects in the application's selection.
use super::*;
use crate::core::{ItemEvent, Items, ItemsOpts, PopupOpts, Selection, Side};
use crate::i18n::tr;
use std::hash::Hash;

/// Vertex with its Bézier arms (absolute positions; equal to `p` = no arm).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PathPoint {
    pub p: Vec2,
    pub hin: Vec2,
    pub hout: Vec2,
}
impl PathPoint {
    pub fn corner(p: Vec2) -> Self {
        PathPoint { p, hin: p, hout: p }
    }
    /// Arms in one line.
    pub fn smooth(&self) -> bool {
        let (a, b) = (self.hin - self.p, self.hout - self.p);
        a.len() > 0.01 && b.len() > 0.01 && (a.x * b.y - a.y * b.x).abs() < 0.02 * a.len() * b.len() && a.x * b.x + a.y * b.y < 0.0
    }
    fn shift(&self, d: Vec2) -> Self {
        PathPoint { p: self.p + d, hin: self.hin + d, hout: self.hout + d }
    }
}
/// What the user did to a path.
#[derive(Clone, Debug, PartialEq)]
pub enum PathAct {
    Set {
        pts: Vec<PathPoint>,
        phase: EditPhase,
    },
    /// The whole shape was dragged.
    Moved {
        pts: Vec<PathPoint>,
        phase: EditPhase,
        copy: bool,
    },
    /// How far the softness reaches now (`PathOpts::soft`).
    Soft {
        soft: [f32; 2],
        part: OscPart,
        phase: EditPhase,
    },
}
/// What a path has besides its points.
#[derive(Copy, Clone, Debug, Default)]
pub struct PathOpts {
    /// How far its softness reaches to the inside and to the outside, in picture pixels: dashed lines, with a diamond each.
    pub soft: Option<[f32; 2]>,
    /// A cross in its middle that moves it, and a disc that turns it about its middle.
    pub turns: bool,
}
pub struct PathOut<K> {
    pub acts: Vec<PathAct>,
    pub events: Vec<ItemEvent<K>>,
    pub busy: bool,
    /// Click on the path.
    pub clicked: bool,
    pub menu: bool,
    /// What is pressed beside the shape: not its own, what lies there answers. (A pull there is a rubber band over the points.)
    pub beside: Option<Response>,
    /// Double click on a handle of its softness, its middle or its angle: the application puts it back; the one of these that is dragged (`OscOut`).
    pub back: Option<OscPart>,
    pub dragged: Option<OscPart>,
}
#[derive(Default, Clone)]
struct State {
    base: Vec<PathPoint>,
    last: Vec<PathPoint>,
    /// The point whose x and y are typed.
    typing: Option<usize>,
}
/// Screen polyline of a closed or open path.
fn flatten(pts: &[PathPoint], closed: bool, bezier: bool, map: &PictureMap, scale: f32) -> (Vec<Vec2>, usize) {
    if !bezier {
        return (pts.iter().map(|p| map.to_screen(p.p)).collect(), 1);
    }
    let n = pts.len();
    let segs: Vec<[Vec2; 4]> = (0..if closed { n } else { n.saturating_sub(1) })
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            [a.p, a.hout, b.hin, b.p].map(|p| map.to_screen(p))
        })
        .collect();
    let per = segs.iter().map(|c| bezier_points(c, scale)).max().unwrap_or(1);
    let mut o = Vec::with_capacity(segs.len() * per + 1);
    for c in segs {
        for k in 0..per {
            o.push(crate::render::bezier_at(c, k as f32 / per as f32));
        }
    }
    if !closed {
        if let Some(l) = pts.last() {
            o.push(map.to_screen(l.p));
        }
    }
    (o, per)
}
/// Lines that look like a cubic (chord error as for ellipses).
fn bezier_points(c: &[Vec2; 4], scale: f32) -> usize {
    crate::render::bezier_steps(*c, scale).max(4)
}
/// New point on a segment without changing the shape (de Casteljau).
pub fn split_path(pts: &[PathPoint], seg: usize, t: f32, bezier: bool) -> (Vec<PathPoint>, usize) {
    let mut o = pts.to_vec();
    let n = pts.len();
    let j = (seg + 1) % n;
    let (a, b) = (pts[seg], pts[j]);
    let l = |p: Vec2, q: Vec2| p + (q - p) * t;
    let new = if bezier {
        let (p01, p12, p23) = (l(a.p, a.hout), l(a.hout, b.hin), l(b.hin, b.p));
        let (p012, p123) = (l(p01, p12), l(p12, p23));
        o[seg].hout = p01;
        o[j].hin = p23;
        PathPoint { p: l(p012, p123), hin: p012, hout: p123 }
    } else {
        PathPoint::corner(l(a.p, b.p))
    };
    o.insert(seg + 1, new);
    (o, seg + 1)
}
/// Point `i` of a closed path with automatic arms.
pub fn smooth_point(pts: &[PathPoint], i: usize) -> PathPoint {
    let n = pts.len();
    let d = (pts[(i + 1) % n].p - pts[(i + n - 1) % n].p) * (1.0 / 6.0);
    let p = pts[i].p;
    PathPoint { p, hin: p - d, hout: p + d }
}
impl Gizmos {
    /// Closed path; `key_of(i)` names a point in the selection.
    #[allow(clippy::too_many_arguments)]
    pub fn path<K: Clone + Eq + Hash + 'static>(
        &self,
        ui: &mut Ui,
        key: &str,
        pts: &[PathPoint],
        bezier: bool,
        sel: &mut Selection<K>,
        key_of: &dyn Fn(usize) -> K,
        look: &OscLook,
    ) -> PathOut<K> {
        self.path_with(ui, key, pts, bezier, sel, key_of, look, &PathOpts::default())
    }
    /// The same with what `o` gives it.
    #[allow(clippy::too_many_arguments)]
    pub fn path_with<K: Clone + Eq + Hash + 'static>(
        &self,
        ui: &mut Ui,
        key: &str,
        pts: &[PathPoint],
        bezier: bool,
        sel: &mut Selection<K>,
        key_of: &dyn Fn(usize) -> K,
        look: &OscLook,
        o: &PathOpts,
    ) -> PathOut<K> {
        let id = ui.make_id(key);
        ui.push_scope_id(id, key);
        ui.draw.push_clip(self.area);
        let mut out = PathOut { acts: vec![], events: vec![], busy: false, clicked: false, menu: false, beside: None, back: None, dragged: None };
        let (line, per) = flatten(pts, true, bezier, &self.map, ui.draw.scale);
        let m = ui.input.mouse;
        let index = |k: &K| (0..pts.len()).position(|i| key_of(i) == *k);
        if !look.subject || look.locked.is_some() || pts.len() < 2 {
            let bid = ui.id_of("body");
            let near = line.len() > 2 && path_distance(&line, true, m).0 <= 6.0;
            if near && !look.subject {
                self.sibling.set(true);
            }
            let o = ui.interact(
                if near || ui.active() == bid { rect(m.x - 6.0, m.y - 6.0, 12.0, 12.0) } else { rect(0.0, 0.0, 0.0, 0.0) },
                bid,
                Sense::CLICK,
            );
            (out.clicked, out.menu) = (o.clicked, o.right_clicked);
            self.line(ui, &line, true, look, o.hovered);
            if let (Some(_), Some(p)) = (look.locked, line.first()) {
                swatch_locked(ui, *p);
            }
            if o.clicked && !look.addr.is_empty() {
                ui.choose_subject(look.addr);
            }
            ui.draw.pop_clip();
            ui.pop_scope();
            return out;
        }
        ui.mark_subject();
        let range = |a: &K, b: &K| -> Vec<K> {
            let (a, b) = (index(a).unwrap_or(0), index(b).unwrap_or(0));
            (a.min(b)..=a.max(b)).map(key_of).collect()
        };
        let opts = ItemsOpts { movable: true, verbs: true, ..Default::default() };
        // the line of a sibling is there to be pressed
        let area = if self.sibling.get() && ui.active() != ui.make_id("points") { rect(0.0, 0.0, 0.0, 0.0) } else { self.area };
        let mut it = Items::begin(ui, "points", area, sel, &range, opts);
        // with a modifier the hand is at the points
        let plain = ui.input.mods.0 & (Mods::CMD.0 | Mods::SHIFT.0 | Mods::ALT.0) == 0;
        out.beside = Some(Response { clicked: it.bg.clicked && plain, ..it.bg });
        // The shape itself: its inside moves it; an edge, which lies over it, is pulled; ⌥ on an edge makes a point and carries it (G-20).
        let bid = ui.id_of("body");
        let dist = path_distance(&line, true, m);
        let inside = inside_poly(&line, m);
        let bb = bounds(&line);
        let reach = reach(inside, bb.w.min(bb.h) * 0.5);
        let soft = self.path_soft_lines(ui, id, pts, bezier, &line, o, reach);
        // (of several lines in reach the nearest one: the soft ones lie over the edge, and take what is nearer to them)
        let adds = dist.0 <= reach + 2.0 && grammar::makes_copy(ui.input.mods);
        let on_line = dist.0 <= reach && !adds;
        let body_hit = inside && !self.sibling.get() || ui.active() == bid;
        let body = ui.interact(if body_hit { bb.inset(-6.0) } else { rect(0.0, 0.0, 0.0, 0.0) }, bid, Sense::CLICK | Sense::DRAG);
        (out.clicked, out.menu) = (body.clicked, body.right_clicked);
        if body.hovered {
            ui.cursor(Cursor::Grab);
        }
        self.line(ui, &line, true, look, body.hovered);
        // where the press was: the edge, and the point that ⌥ makes on it
        let at = ui.id_of("pressed");
        if ui.active().is_none() {
            let t = if bezier { ((dist.1 % per) as f32 + dist.2) / per as f32 } else { dist.2 };
            *ui.state::<(usize, f32)>(at) = ((dist.1 / per).min(pts.len() - 1), t);
        }
        let (seg, t_on) = *ui.state::<(usize, f32)>(at);
        let around = rect(m.x - 6.0, m.y - 6.0, 12.0, 12.0);
        let none = rect(0.0, 0.0, 0.0, 0.0);
        let (eid, nid) = (ui.id_of("edge"), ui.id_of("add"));
        let edge = ui.interact(if on_line || ui.active() == eid { around } else { none }, eid, Sense::CLICK | Sense::DRAG);
        let add = ui.interact(if adds || ui.active() == nid { around } else { none }, nid, Sense::CLICK | Sense::DRAG);
        out.clicked |= edge.clicked;
        out.menu |= edge.right_clicked || add.right_clicked;
        if (edge.hovered || edge.held) && seg < pts.len() {
            let l: Vec<Vec2> = (0..=per).map(|k| line[(seg * per + k) % line.len()]).collect();
            let k = path_distance(&l, false, m).1;
            ui.cursor(across(l[k], l[k + 1]));
            let c = if edge.held { ui.theme.accent } else { ui.theme.osc_line };
            ui.draw.polyline(&l, 2.5, c, false);
            ui.set_hint(tr("ui.edge").text);
        }
        let mut softs = vec![];
        if !soft.is_empty() {
            for l in &soft[1..] {
                l.pieces().for_each(|p| self.soft(ui, p, false));
            }
            softs = self.pulled(ui, id, &soft);
            for r in &softs {
                out.clicked |= r.1.clicked;
                out.menu |= r.1.right_clicked;
            }
        }
        let mut whole = vec![];
        self.path_handles(ui, id, pts, bezier, o, &mut softs, &mut whole);
        if add.hovered || add.held {
            ui.cursor(Cursor::Copy);
            ui.set_hint(tr("ui.add_point").text);
            if add.hovered && !add.held {
                ui.draw.ring(m, 4.0, 1.5, ui.theme.accent);
            }
        }
        // Points in front; arms of the selected point and its neighbours.
        let n = pts.len();
        let lit: Vec<bool> = (0..n).map(|i| it.selection().contains(&key_of(i))).collect();
        let mut arms = vec![];
        let live = dragged_part::<Vec<PathPoint>>(ui, id);
        for (i, p) in pts.iter().enumerate() {
            let show = bezier && (lit[i] || lit[(i + 1) % n] || lit[(i + n - 1) % n]);
            if show {
                for (s, h) in [(0u8, p.hin), (1, p.hout)] {
                    let (a, b) = (self.map.to_screen(p.p), self.map.to_screen(h));
                    if (a - b).len() < 1.0 {
                        continue;
                    }
                    let t = ui.theme;
                    ui.draw.line_butt(a, b, 2.0, t.osc_casing);
                    ui.draw.line_butt(a, b, ui.draw.hair(), t.osc_line);
                    let k = format!("arm.{i}.{s}");
                    let aid = ui.id_of(&k);
                    let part = OscPart::Arm(i as u16, s);
                    let r = self.handle(ui, aid, &k, tr("ui.arm").text, HandleKind::Arm, b, 0.0, live == Some(part));
                    arms.push((part, r));
                }
            }
        }
        for (i, p) in pts.iter().enumerate() {
            let c = self.map.to_screen(p.p);
            let k = key_of(i);
            let o = it.item(ui, i, &k, rect(c.x - 8.0, c.y - 8.0, 16.0, 16.0));
            let t = ui.theme;
            let d = if o.resp.hovered || o.dragging { 9.0 } else { 7.0 };
            let q = rect(c.x - d * 0.5, c.y - d * 0.5, d, d);
            let fill = if o.dragging {
                t.accent
            } else if o.lit {
                t.bg_black
            } else {
                t.osc_line
            };
            ui.draw.boxed_free(q.inset(-1.0), &BoxStyle::new(t.osc_casing));
            ui.draw.boxed_free(q, &BoxStyle::new(fill).border(1.5, if o.dragging { t.accent } else { t.osc_line }));
            out.busy |= o.resp.hovered || o.resp.held;
            let val = crate::core::minus(&crate::num!("{:.1} {:.1}", p.p.x, p.p.y));
            let addr = format!("{}[{i}]", look.addr);
            let seg = format!("point.{i}");
            ui.node(o.resp.id, seg.as_str(), rect(c.x - 8.0, c.y - 8.0, 16.0, 16.0), Role::Key, tr("ui.point").text, |x| {
                x.value(val).flag(Flags::SELECTED, o.selected);
                x.addr = addr;
                x.min_hit = 14.0;
            });
        }
        let all = || (0..n).map(key_of).collect::<Vec<K>>();
        let nav = |lead: Option<&K>, _: i32, dy: i32| -> Option<K> {
            let i = lead.and_then(index)? as i32;
            let n = n as i32;
            Some(key_of(match dy {
                i32::MIN => 0,
                i32::MAX => n - 1,
                d => (i + d).rem_euclid(n),
            } as usize))
        };
        let (events, moved) = it.end(ui, &all, &nav);
        let cur = pts.to_vec();
        // Arms and body through the shared drag.
        let new = OscPart::Point(seg as u16 + 1);
        let clicked = add.clicked;
        let mut parts = vec![(OscPart::Body, body), (OscPart::Segment(seg as u16), edge), (new, add)];
        parts.extend(arms);
        out.back = softs.iter().chain(&whole).find(|p| p.1.double_clicked).map(|p| p.0);
        parts.extend(whole);
        out.busy |= softs.iter().any(|(_, r)| r.hovered || r.held);
        out.busy |= parts.iter().any(|(_, r)| r.hovered || r.held);
        let edit = drive(
            ui,
            self,
            id,
            &parts,
            &cur,
            |s| path_middle(s, bezier),
            |ui, s, part, pull| {
                let mut v = s.clone();
                match part {
                    OscPart::Rotate => {
                        let turn = if grammar::stepped(pull.mods) { (pull.turn / 15.0).round() * 15.0 } else { pull.turn };
                        let c = path_middle(s, bezier);
                        let at = |p: Vec2| c + rot(p - c, turn);
                        for (w, q) in v.iter_mut().zip(s) {
                            *w = PathPoint { p: at(q.p), hin: at(q.hin), hout: at(q.hout) };
                        }
                        ui.drag_plate(&crate::num!("{}  {turn:.1}°", tr("ui.rotation").text).replace('-', "−"), false);
                    }
                    OscPart::Anchor => {
                        let c = path_middle(s, bezier) + pull.d;
                        let d = pull.d + self.settle(ui, id, &[c.x], &[c.y], look);
                        for (w, q) in v.iter_mut().zip(s) {
                            *w = q.shift(d);
                        }
                        let c = path_middle(&v, bezier);
                        ui.drag_plate(&format!("{}  {:.0}, {:.0}", tr("ui.position").text, c.x, c.y).replace('-', "−"), false);
                    }
                    OscPart::Arm(i, side) => {
                        let q = &s[i as usize];
                        let keep = q.smooth();
                        let w = &mut v[i as usize];
                        let h = if side == 0 { q.hin } else { q.hout } + pull.d;
                        if side == 0 {
                            w.hin = h
                        } else {
                            w.hout = h
                        }
                        if keep {
                            // The other arm stays in line with its own length.
                            let a = h - q.p;
                            let other = if side == 0 { q.hout } else { q.hin } - q.p;
                            let o = q.p - a * (other.len() / a.len().max(1e-3));
                            if side == 0 { w.hout = o } else { w.hin = o }
                        }
                    }
                    OscPart::Segment(i) => {
                        let ends = [i as usize, (i as usize + 1) % s.len()];
                        let p = ends.map(|k| s[k].p + pull.d);
                        let fix = self.settle(ui, id, &[p[0].x, p[1].x], &[p[0].y, p[1].y], look);
                        for k in ends {
                            v[k] = s[k].shift(pull.d + fix);
                        }
                        let mid = (v[ends[0]].p + v[ends[1]].p) * 0.5;
                        ui.drag_plate(&format!("{}  {:.0}, {:.0}", tr("ui.edge").text, mid.x, mid.y).replace('-', "−"), false);
                    }
                    OscPart::Point(_) => {
                        let (w, i) = split_path(s, seg.min(s.len() - 1), t_on, bezier);
                        v = w;
                        let fix = self.settle(ui, id, &[v[i].p.x + pull.d.x], &[v[i].p.y + pull.d.y], look);
                        v[i] = v[i].shift(pull.d + fix);
                        ui.drag_plate(&format!("{}  {:.0}, {:.0}", tr("ui.point").text, v[i].p.x, v[i].p.y).replace('-', "−"), false);
                    }
                    _ => {
                        for (w, q) in v.iter_mut().zip(s) {
                            *w = q.shift(pull.d);
                        }
                        let b = bounds(&v.iter().map(|p| p.p).collect::<Vec<_>>());
                        let fix = self.settle(ui, id, &[b.cx(), b.x, b.r()], &[b.cy(), b.y, b.b()], look);
                        for w in &mut v {
                            *w = w.shift(fix);
                        }
                    }
                }
                v
            },
        );
        if clicked {
            let (v, i) = split_path(pts, seg.min(n - 1), t_on, bezier);
            sel.replace(key_of(i));
            out.acts.push(PathAct::Set { pts: v, phase: EditPhase::Once });
        }
        if let Some(e) = edit {
            match (e.part, e.phase) {
                // the new point is the one that is worked on
                (OscPart::Point(i), p) if p.starts() => sel.replace(key_of(i as usize)),
                (OscPart::Point(_), EditPhase::Cancel) => sel.clear(),
                _ => {}
            }
            let body = e.part == OscPart::Body;
            out.acts.push(if body || e.part == OscPart::Anchor {
                PathAct::Moved { pts: e.value, phase: e.phase, copy: e.copy && body }
            } else {
                PathAct::Set { pts: e.value, phase: e.phase }
            });
        }
        // how soft it is is a drag of its own: two numbers instead of the points
        if let Some(now) = o.soft {
            let flat: Vec<Vec2> = flatten(pts, true, bezier, &PictureMap::new(rect(0.0, 0.0, self.map.size.x, self.map.size.y), self.map.size), 1.0).0;
            let sid = id.child("soft");
            let edit = drive(
                ui,
                self,
                sid,
                &softs,
                &now,
                |_| vec2(0.0, 0.0),
                |_, s, part, pull| {
                    let d = away_from(&flat, self.map.to_picture(pull.to)) - away_from(&flat, self.map.to_picture(pull.from));
                    let k = (part == OscPart::Softness(5)) as usize;
                    let mut v = *s;
                    v[k] = (s[k] + if k == 0 { -d } else { d }).max(0.0);
                    if grammar::stepped(pull.mods) {
                        let step = self.map.size.y * 0.05;
                        v[k] = (v[k] / step).round() * step;
                    }
                    v
                },
            );
            out.dragged = dragged_part::<[f32; 2]>(ui, sid);
            if let Some(e) = edit {
                out.acts.push(PathAct::Soft { soft: e.value, part: e.part, phase: e.phase });
            }
        }
        if let Some(mv) = moved {
            let mut st = ui.state::<State>(id).clone();
            if mv.phase == EditPhase::Begin {
                st.base = cur.clone();
                st.last = cur.clone();
            }
            let which: Vec<usize> = (0..st.base.len()).filter(|i| sel.contains(&key_of(*i))).collect();
            match mv.phase {
                EditPhase::Cancel => out.acts.push(PathAct::Set { pts: st.base.clone(), phase: EditPhase::Cancel }),
                EditPhase::End => out.acts.push(PathAct::Set { pts: st.last.clone(), phase: EditPhase::End }),
                phase if !which.is_empty() => {
                    let mut v = st.base.clone();
                    let g = index(&mv.grabbed).unwrap_or(which[0]).min(v.len() - 1);
                    let whole = which.len() == st.base.len();
                    let d = if whole { self.map.travel_whole(self.map.to_screen(st.base[g].p), mv.total) } else { self.map.travel_from(self.map.to_screen(st.base[g].p), mv.total) };
                    let probe = st.base[g].p + d;
                    let fix = self.settle(ui, id, &[probe.x], &[probe.y], look);
                    for i in &which {
                        v[*i] = st.base[*i].shift(d + fix);
                    }
                    let s = format!("{}  {:.0}, {:.0}", tr("ui.point").text, v[g].p.x, v[g].p.y).replace('-', "−");
                    ui.drag_plate(&s, false);
                    if v != st.last || phase == EditPhase::Begin {
                        st.last = v.clone();
                        out.acts.push(PathAct::Set { pts: v, phase });
                    }
                }
                _ => {}
            }
            *ui.state::<State>(id) = st;
        }
        for e in &events {
            match e {
                ItemEvent::Verb(c) => {
                    let which: Vec<usize> = (0..n).filter(|i| sel.contains(&key_of(*i))).collect();
                    self.path_verb(c, pts, bezier, &which, &mut out.acts);
                    if c == "object.remove" || c == "object.removeClose" {
                        sel.clear();
                    }
                }
                // a point is an object: a double-click (or Enter) opens it, x and y for typing (GT-2), as a point of a curve
                ItemEvent::Open(k) | ItemEvent::Rename(k) => {
                    if let Some(i) = index(k) {
                        ui.state::<State>(id).typing = Some(i);
                        ui.open_popup(id.child("type"), id);
                    }
                }
                _ => {}
            }
        }
        self.path_typing(ui, id, &cur, look.addr, &mut out.acts);
        out.events = events;
        ui.draw.pop_clip();
        ui.pop_scope();
        if out.clicked && !look.addr.is_empty() {
            ui.choose_subject(look.addr);
        }
        out
    }
    /// The dashed lines of its softness (4 inside, 5 outside, as of an ellipse), behind its own one, which is here for its distance.
    #[allow(clippy::too_many_arguments)]
    fn path_soft_lines(&self, ui: &mut Ui, id: Id, pts: &[PathPoint], bezier: bool, line: &[Vec2], o: &PathOpts, reach: f32) -> Vec<PullLine> {
        let Some(soft) = o.soft else { return vec![] };
        let sc = self.map.scale();
        let k = sc.x.max(sc.y).max(1e-6);
        let one = PictureMap::new(rect(0.0, 0.0, self.map.size.x, self.map.size.y), self.map.size);
        let flat = flatten(pts, true, bezier, &one, ui.draw.scale * k).0;
        let mut v = vec![PullLine { part: OscPart::Body, pts: vec![line.to_vec()], closed: true, name: "", reach }];
        for (i, d, name) in [(4u8, -soft[0], "ui.soft_in"), (5, soft[1], "ui.soft_out")] {
            let lines = if d.abs() * k > 0.5 { ui.state::<KeptLines>(id.child(("soft", i))).at(&flat, d, 4.0 / k).clone() } else { vec![] };
            let pts = lines.into_iter().map(|l| l.into_iter().map(|p| self.map.to_screen(p)).collect()).collect();
            v.push(PullLine { part: OscPart::Softness(i), pts, closed: false, name: tr(name).text, reach });
        }
        v
    }
    /// Diamonds of the softness in the middle of the longest edge but the first, the cross in the middle, the disc beyond the middle of the first edge (of a
    /// curve: beyond its first point): it turns with the shape.
    #[allow(clippy::too_many_arguments)]
    fn path_handles(&self, ui: &mut Ui, id: Id, pts: &[PathPoint], bezier: bool, o: &PathOpts, softs: &mut Vec<(OscPart, Response)>, whole: &mut Vec<(OscPart, Response)>) {
        let n = pts.len();
        let middle = path_middle(pts, bezier);
        // the middle of an edge, and the way out of the shape there
        let edge = |i: usize| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let c = if bezier { [a.p, a.hout, b.hin, b.p] } else { [a.p, a.p + (b.p - a.p) * (1.0 / 3.0), a.p + (b.p - a.p) * (2.0 / 3.0), b.p] };
            let (m, d) = (crate::render::bezier_at(c, 0.5), crate::render::bezier_at(c, 0.55) - crate::render::bezier_at(c, 0.45));
            let l = d.len().max(1e-4);
            (m, vec2(d.y, -d.x) * (1.0 / l), (b.p - a.p).len())
        };
        let one = PictureMap::new(rect(0.0, 0.0, self.map.size.x, self.map.size.y), self.map.size);
        if let Some(soft) = o.soft {
            let live = dragged_part::<[f32; 2]>(ui, id.child("soft"));
            let flat = flatten(pts, true, bezier, &one, 1.0).0;
            let long = (1..n).max_by(|a, b| edge(*a).2.total_cmp(&edge(*b).2)).unwrap_or(0);
            let (m, out, _) = edge(long);
            let out = if inside_poly(&flat, m + out * 0.5) { out * -1.0 } else { out };
            let near = (soft[0] + soft[1]) * self.map.scale().x < 14.0;
            for (i, d, k) in [(4u8, -soft[0], "softIn"), (5, soft[1], "softOut")] {
                // not further than the inside is deep
                let mut at = m + out * d;
                if d < 0.0 && (away_from(&flat, at) - d).abs() > 1.0 + d.abs() * 0.02 {
                    let deep = (1..=32).map(|j| m + out * (d * j as f32 / 32.0)).filter(|p| inside_poly(&flat, *p)).max_by(|a, b| away_from(&flat, *b).total_cmp(&away_from(&flat, *a)));
                    at = deep.unwrap_or(m);
                }
                let p = self.map.to_screen(at);
                let dir = self.map.to_screen(m + out * 8.0) - self.map.to_screen(m);
                let p = if near { p + dir * ((if i == 4 { -7.0 } else { 7.0 }) / dir.len().max(1e-4)) } else { p };
                let pid = ui.id_of(k);
                let name = if i == 4 { tr("ui.soft_in") } else { tr("ui.soft_out") };
                let r = self.handle(ui, pid, k, name.text, HandleKind::Diamond, p, 0.0, live == Some(OscPart::Softness(i)));
                softs.push((OscPart::Softness(i), r));
            }
        }
        if !o.turns {
            return;
        }
        let live = dragged_part::<Vec<PathPoint>>(ui, id);
        let c = self.map.to_screen(middle);
        let foot = self.map.to_screen(if bezier { pts[0].p } else { edge(0).0 });
        let d = foot - c;
        let d = if d.len() > 1.0 { d * (24.0 / d.len()) } else { vec2(0.0, -24.0) };
        // where the surround has no room for it, the stem points inwards (G-66)
        let room = self.area.inset(6.0);
        let p = if !room.contains(foot + d) && room.contains(foot - d) { foot - d } else { foot + d };
        let t = ui.theme;
        for (w, color) in [(3.0, t.osc_casing), (1.0, t.osc_line)] {
            ui.draw.line_butt(foot, p, w, color)
        }
        let pid = ui.id_of("rotate");
        let r = self.handle(ui, pid, "rotate", tr("ui.rotation").text, HandleKind::Disc, p, 0.0, live == Some(OscPart::Rotate));
        whole.push((OscPart::Rotate, r));
        let pid = ui.id_of("center");
        let r = self.handle(ui, pid, "center", tr("ui.position").text, HandleKind::Cross, c, 0.0, live == Some(OscPart::Anchor));
        whole.push((OscPart::Anchor, r));
    }
    /// Popover with x and y of a point, in pixels of the picture; its arms go with it. Its numbers are of the point (`window:3[1].x`): typed, the
    /// shape stays the subject that has its handles.
    fn path_typing(&self, ui: &mut Ui, id: Id, pts: &[PathPoint], addr: &str, acts: &mut Vec<PathAct>) {
        let pid = id.child("type");
        let Some(i) = ui.state::<State>(id).typing.filter(|i| *i < pts.len()) else { return };
        let p = pts[i];
        let c = self.map.to_screen(p.p);
        let anchor = rect(c.x - 5.0, c.y - 5.0, 10.0, 10.0);
        // (a point may lie beyond the frame, as far as the frame is wide and high)
        let size = self.map.size;
        let xd = ParamDesc::float("x", "X").range(-size.x, 2.0 * size.x).decimals(1).def(p.p.x);
        let yd = ParamDesc::float("y", "Y").range(-size.y, 2.0 * size.y).decimals(1).def(p.p.y);
        ui.popup(pid, &PopupOpts::new(anchor, 148.0).side(Side::Below).align(0.5), |ui| {
            let (mut x, mut y) = (p.p.x, p.p.y);
            ui.gap(2.0);
            let of = |c: &str| if addr.is_empty() { String::new() } else { format!("{addr}[{i}].{c}") };
            let a = ui.param_look_of(Place::Fill, ParamLook::Inline, &xd, &mut x, &of("x"));
            let b = ui.param_look_of(Place::Fill, ParamLook::Inline, &yd, &mut y, &of("y"));
            if a.changed || b.changed || a.ended || b.ended {
                let mut n = pts.to_vec();
                n[i] = p.shift(vec2(x - p.p.x, y - p.p.y));
                let phase = match (a.began || b.began, a.ended || b.ended, a.cancelled || b.cancelled) {
                    (_, _, true) => EditPhase::Cancel,
                    (true, true, _) => EditPhase::Once,
                    (true, false, _) => EditPhase::Begin,
                    (false, true, _) => EditPhase::End,
                    _ => EditPhase::Change,
                };
                acts.push(PathAct::Set { pts: n, phase });
            }
        });
        if !ui.popup_open(pid) {
            ui.state::<State>(id).typing = None;
        }
    }
    fn path_verb(&self, c: &str, pts: &[PathPoint], bezier: bool, which: &[usize], acts: &mut Vec<PathAct>) {
        if which.is_empty() {
            return;
        }
        let mut v = pts.to_vec();
        match c {
            "object.remove" | "object.removeClose" if pts.len() - which.len() >= 3 => {
                v = v.iter().enumerate().filter(|(i, _)| !which.contains(i)).map(|(_, p)| *p).collect();
            }
            // Automatic arms of a curve.
            "object.reset" if bezier => {
                for i in which {
                    v[*i] = smooth_point(pts, *i);
                }
            }
            c if c.starts_with("object.nudge") => {
                let k = if c.ends_with("Fine") {
                    0.1
                } else if c.ends_with("Stepped") {
                    10.0
                } else {
                    1.0
                };
                let d = vec2(if c.contains("Back") { -k } else { k }, 0.0);
                for i in which {
                    v[*i] = v[*i].shift(d);
                }
            }
            _ => return,
        }
        if v != pts {
            acts.push(PathAct::Set { pts: v, phase: EditPhase::Once });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curves_are_drawn_as_fine_as_they_bend() {
        for k in [1.0f32, 10.0, 60.0] {
            let c = [vec2(0.0, 0.0), vec2(0.0, 30.0 * k), vec2(40.0 * k, 30.0 * k), vec2(40.0 * k, 0.0)];
            let n = bezier_points(&c, 2.0);
            for i in 0..n {
                let (a, b) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
                let (p, q, m) = (crate::render::bezier_at(c, a), crate::render::bezier_at(c, b), crate::render::bezier_at(c, (a + b) * 0.5));
                assert!((m - (p + q) * 0.5).len() * 2.0 <= boxes::CHORD + 0.02, "{k}: {n}");
            }
        }
        let line = [vec2(0.0, 0.0), vec2(300.0, 0.0), vec2(600.0, 0.0), vec2(900.0, 0.0)];
        assert_eq!(bezier_points(&line, 2.0), 4);
    }
    #[test]
    fn splitting_keeps_the_shape() {
        let p = vec![
            PathPoint { p: vec2(0.0, 0.0), hin: vec2(0.0, 0.0), hout: vec2(30.0, 0.0) },
            PathPoint { p: vec2(100.0, 100.0), hin: vec2(70.0, 100.0), hout: vec2(100.0, 100.0) },
        ];
        let c = [p[0].p, p[0].hout, p[1].hin, p[1].p];
        let (q, i) = split_path(&p, 0, 0.5, true);
        assert_eq!((q.len(), i), (3, 1));
        assert!((q[1].p - crate::render::bezier_at(c, 0.5)).len() < 1e-3);
        let l = [q[0].p, q[0].hout, q[1].hin, q[1].p];
        assert!((crate::render::bezier_at(l, 0.5) - crate::render::bezier_at(c, 0.25)).len() < 1e-3);
        assert!(q[1].smooth());
        assert!(!PathPoint::corner(vec2(1.0, 1.0)).smooth());
    }
}
