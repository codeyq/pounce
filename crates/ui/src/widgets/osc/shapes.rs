//! Gradient window, track point, wipe.
use super::*;
use crate::i18n::tr;

/// Gradient: full on one side of a line, nothing on the other.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GradientGeom {
    pub center: Vec2,
    /// Degrees; 0 = the line is horizontal, full above.
    pub rotation: f32,
    /// Softness to both sides in picture pixels.
    pub soft: f32,
}
/// Track point: pattern box inside a search box (half sizes).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TrackGeom {
    pub center: Vec2,
    pub inner: Vec2,
    pub outer: Vec2,
}
/// Wipe line: position of its middle in the frame (0..1 of width and height) and angle (0 = vertical line).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct WipeGeom {
    pub pos: Vec2,
    pub angle: f32,
    /// How far to both sides one picture becomes the other, as a share of the height of the frame.
    pub soft: f32,
}
impl Default for WipeGeom {
    fn default() -> Self {
        WipeGeom { pos: vec2(0.5, 0.5), angle: 0.0, soft: 0.0 }
    }
}
impl Gizmos {
    pub fn gradient(&self, ui: &mut Ui, key: &str, g: &GradientGeom, look: &OscLook) -> OscOut<GradientGeom> {
        let id = ui.make_id(key);
        ui.push_scope_id(id, key);
        ui.draw.push_clip(self.area);
        let mut out = OscOut::default();
        let far = self.map.size.len();
        let at = |p: Vec2| self.map.to_screen(g.center + rot(p, g.rotation));
        let line = [at(vec2(-far, 0.0)), at(vec2(far, 0.0))];
        let bid = ui.id_of("body");
        let m = ui.input.mouse;
        let mut lines = vec![PullLine { part: OscPart::Body, pts: vec![line.to_vec()], closed: false, name: tr("ui.position").text, reach: REACH }];
        if look.subject && look.locked.is_none() {
            for (i, s) in [(0, -1.0), (1, 1.0)] {
                let pts = if g.soft > 0.5 { vec![vec![at(vec2(-far, s * g.soft)), at(vec2(far, s * g.soft))]] } else { vec![] };
                lines.push(PullLine { part: OscPart::Softness(i), pts, closed: false, name: tr("ui.softness").text, reach: REACH });
            }
        }
        let near = nearest(&lines, m) == Some(0);
        if near && !look.subject {
            self.sibling.set(true);
        }
        let hit = if near || ui.active() == bid { rect(m.x - 6.0, m.y - 6.0, 12.0, 12.0) } else { rect(0.0, 0.0, 0.0, 0.0) };
        let body = ui.interact(hit, bid, Sense::CLICK | Sense::DRAG);
        (out.hovered, out.clicked, out.open, out.menu) = (body.hovered, body.clicked, body.double_clicked, body.right_clicked);
        self.line(ui, &line, false, look, body.hovered);
        if look.subject && look.locked.is_none() {
            if body.hovered || body.held {
                ui.cursor(Cursor::Grab);
                ui.set_hint(tr("ui.position").text);
            }
            let live = dragged_part::<GradientGeom>(ui, id);
            let mut parts = vec![(OscPart::Body, body)];
            for p in lines.iter().skip(1).flat_map(|l| l.pieces()) {
                self.soft(ui, p, false);
            }
            for (p, r) in self.pulled(ui, id, &lines) {
                out.hovered |= r.hovered;
                out.clicked |= r.clicked;
                out.menu |= r.right_clicked;
                parts.push((p, r));
            }
            for (i, s) in [-1.0f32, 1.0].into_iter().enumerate() {
                let k = ["softA", "softB"][i];
                let pid = ui.id_of(k);
                let extra = if g.soft * self.map.scale().y < 14.0 { rot(vec2(0.0, s * 14.0), g.rotation) } else { vec2(0.0, 0.0) };
                let r = self.handle(
                    ui,
                    pid,
                    k,
                    tr("ui.softness").text,
                    HandleKind::Diamond,
                    at(vec2(0.0, s * g.soft)) + extra,
                    0.0,
                    live == Some(OscPart::Softness(i as u8)),
                );
                parts.push((OscPart::Softness(i as u8), r));
            }
            let c = at(vec2(0.0, 0.0));
            let p = c + rot(vec2(72.0, 0.0), g.rotation);
            let pid = ui.id_of("rotate");
            let r = self.handle(ui, pid, "rotate", tr("ui.rotation").text, HandleKind::Disc, p, 0.0, live == Some(OscPart::Rotate));
            parts.push((OscPart::Rotate, r));
            let pid = ui.id_of("center");
            let r = self.handle(ui, pid, "center", tr("ui.position").text, HandleKind::Cross, c, 0.0, live == Some(OscPart::Anchor));
            parts.push((OscPart::Anchor, r));
            out.typed = parts.iter().find(|(p, r)| *p != OscPart::Body && r.double_clicked).map(|(p, _)| *p);
            out.busy = parts.iter().any(|(_, r)| r.hovered || r.held);
            out.edit = drive(
                ui,
                self,
                id,
                &parts,
                g,
                |s| s.center,
                |ui, s, part, pull| {
                    let mut n = *s;
                    let step = grammar::stepped(pull.mods);
                    match part {
                        OscPart::Body | OscPart::Anchor => {
                            n.center = s.center + pull.d;
                            let fix = self.settle(ui, id, &[n.center.x], &[n.center.y], look);
                            n.center = n.center + fix;
                        }
                        OscPart::Rotate => {
                            n.rotation = s.rotation + pull.turn;
                            if step {
                                n.rotation = (n.rotation / 15.0).round() * 15.0;
                            }
                        }
                        OscPart::Softness(i) => {
                            let d = rot(pull.d, -s.rotation).y * if i == 0 { -1.0 } else { 1.0 };
                            n.soft = (s.soft + d).max(0.0);
                            if step {
                                n.soft = (n.soft / 50.0).round() * 50.0;
                            }
                        }
                        _ => {}
                    }
                    n
                },
            );
            let live = dragged_part::<GradientGeom>(ui, id);
            if !look.numbers {
                out.dragged = live;
            } else if let Some(p) = live {
                let now = out.edit.as_ref().map_or(*g, |e| e.value);
                let s = match p {
                    OscPart::Rotate => crate::num!("{:.1}°", now.rotation),
                    OscPart::Softness(_) => format!("{:.0}", now.soft),
                    _ => format!("{:.0}, {:.0}", now.center.x, now.center.y),
                };
                let s = format!("{}  {}", part_name(if p == OscPart::Anchor { OscPart::Body } else { p }), s.replace('-', "−"));
                ui.drag_plate(&s, false);
            }
        }
        ui.draw.pop_clip();
        ui.pop_scope();
        if out.clicked && !look.addr.is_empty() {
            ui.choose_subject(look.addr);
        }
        out
    }
    pub fn track_point(&self, ui: &mut Ui, key: &str, g: &TrackGeom, look: &OscLook) -> OscOut<TrackGeom> {
        let id = ui.make_id(key);
        ui.push_scope_id(id, key);
        ui.draw.push_clip(self.area);
        let mut out = OscOut::default();
        let quad = |h: Vec2| [vec2(-h.x, -h.y), vec2(h.x, -h.y), vec2(h.x, h.y), vec2(-h.x, h.y)].map(|p| self.map.to_screen(g.center + p));
        let (inner, outer) = (quad(g.inner), quad(g.outer));
        let m = ui.input.mouse;
        let bid = ui.id_of("body");
        let hot = inside_poly(&inner, m);
        // the sides of both boxes, which lie over what they enclose: the edges 0 to 3 of the pattern, 4 to 7 of the search area
        let mut lines = vec![];
        if look.subject && look.locked.is_none() {
            let sc = self.map.scale();
            let reach = reach(hot, (g.inner.x * sc.x).min(g.inner.y * sc.y));
            for (set, q) in [(0u8, &inner), (4, &outer)] {
                let name = if set == 0 { tr("ui.pattern").text } else { tr("ui.search_area").text };
                lines.extend((0..4u8).map(|i| PullLine { part: OscPart::Edge(set + i), pts: vec![vec![q[i as usize], q[(i as usize + 1) % 4]]], closed: false, name, reach }));
            }
        }
        let body =
            ui.interact(if hot || ui.active() == bid { bounds(&inner) } else { rect(0.0, 0.0, 0.0, 0.0) }, bid, Sense::CLICK | Sense::DRAG);
        (out.hovered, out.clicked, out.open, out.menu) = (body.hovered, body.clicked, body.double_clicked, body.right_clicked);
        self.line(ui, &outer, true, &OscLook { subject: false, ..*look }, false);
        self.line(ui, &inner, true, look, body.hovered);
        if look.subject && look.locked.is_none() {
            let live = dragged_part::<TrackGeom>(ui, id);
            let mut parts = vec![(OscPart::Body, body)];
            for (p, r) in self.pulled(ui, id, &lines) {
                out.hovered |= r.hovered;
                out.clicked |= r.clicked;
                out.menu |= r.right_clicked;
                parts.push((p, r));
            }
            for (set, q) in [(0u8, &inner), (4, &outer)] {
                let name = if set == 0 { tr("ui.pattern").text } else { tr("ui.search_area").text };
                // a side that has no room for a bar between its corners is pulled by its line (G-66)
                let room = |i: u8| (q[i as usize] - q[(i as usize + 1) % 4]).len() >= 28.0;
                for i in (0..4u8).filter(|i| room(*i)) {
                    let k = format!("{}.{}", if set == 0 { "pattern" } else { "search" }, ["top", "right", "bottom", "left"][i as usize]);
                    let pid = ui.id_of(&k);
                    let part = OscPart::Edge(set + i);
                    let at = (q[i as usize] + q[(i as usize + 1) % 4]) * 0.5;
                    let r = self.handle(ui, pid, &k, name, HandleKind::Side { vertical: i % 2 == 1 }, at, 0.0, live == Some(part));
                    parts.push((part, r));
                }
                for i in 0..4u8 {
                    let k = format!("{}{i}", if set == 0 { "pattern" } else { "search" });
                    let pid = ui.id_of(&k);
                    let part = OscPart::Corner(set + i);
                    let r = self.handle(
                        ui,
                        pid,
                        &k,
                        if set == 0 { tr("ui.pattern").text } else { tr("ui.search_area").text },
                        HandleKind::Corner,
                        q[i as usize],
                        0.0,
                        live == Some(part),
                    );
                    parts.push((part, r));
                }
            }
            let pid = ui.id_of("center");
            let r = self.handle(
                ui,
                pid,
                "center",
                tr("ui.position").text,
                HandleKind::Cross,
                self.map.to_screen(g.center),
                0.0,
                live == Some(OscPart::Anchor),
            );
            parts.push((OscPart::Anchor, r));
            out.busy = parts.iter().any(|(_, r)| r.hovered || r.held);
            out.edit = drive(
                ui,
                self,
                id,
                &parts,
                g,
                |s| s.center,
                |ui, s, part, pull| {
                    let mut n = *s;
                    match part {
                        OscPart::Edge(i) => {
                            // one axis of both sides of the middle
                            let (wide, sign) = (i % 2 == 1, if matches!(i & 3, 1 | 2) { 1.0 } else { -1.0 });
                            let d = if wide { vec2(sign * pull.d.x, 0.0) } else { vec2(0.0, sign * pull.d.y) };
                            let grow = |h: Vec2| vec2((h.x + d.x).max(2.0), (h.y + d.y).max(2.0));
                            if i < 4 {
                                n.inner = grow(s.inner);
                                n.outer = vec2(s.outer.x.max(n.inner.x), s.outer.y.max(n.inner.y));
                            } else {
                                n.outer = grow(s.outer);
                                n.outer = vec2(n.outer.x.max(s.inner.x), n.outer.y.max(s.inner.y));
                            }
                        }
                        OscPart::Corner(i) => {
                            let sign = [vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0)][(i & 3) as usize];
                            let grow = |h: Vec2| vec2((h.x + sign.x * pull.d.x).max(2.0), (h.y + sign.y * pull.d.y).max(2.0));
                            if i < 4 {
                                n.inner = grow(s.inner);
                                n.outer = vec2(s.outer.x.max(n.inner.x), s.outer.y.max(n.inner.y));
                            } else {
                                n.outer = grow(s.outer);
                                n.outer = vec2(n.outer.x.max(s.inner.x), n.outer.y.max(s.inner.y));
                            }
                        }
                        _ => {
                            n.center = s.center + pull.d;
                            if grammar::stepped(pull.mods) {
                                let fix = self.settle(ui, id, &[n.center.x], &[n.center.y], look);
                                n.center = n.center + fix;
                            }
                        }
                    }
                    n
                },
            );
            if let Some(p) = dragged_part::<TrackGeom>(ui, id) {
                let now = out.edit.as_ref().map_or(*g, |e| e.value);
                let s = match p {
                    OscPart::Corner(0..4) | OscPart::Edge(0..4) => format!("{}  {:.0} × {:.0}", tr("ui.pattern").text, now.inner.x * 2.0, now.inner.y * 2.0),
                    OscPart::Corner(_) | OscPart::Edge(_) => format!("{}  {:.0} × {:.0}", tr("ui.search_area").text, now.outer.x * 2.0, now.outer.y * 2.0),
                    _ => crate::num!("{}  {:.1}, {:.1}", tr("ui.position").text, now.center.x, now.center.y).replace('-', "−"),
                };
                ui.drag_plate(&s, false);
            }
        }
        ui.draw.pop_clip();
        ui.pop_scope();
        if out.clicked && !look.addr.is_empty() {
            ui.choose_subject(look.addr);
        }
        out
    }
    /// Wipe line over the whole picture with its slit grip and the disc for the angle; the grip alone where it is no subject.
    pub fn wipe(&self, ui: &mut Ui, key: &str, g: &WipeGeom, look: &OscLook) -> OscOut<WipeGeom> {
        let id = ui.make_id(key);
        ui.push_scope_id(id, key);
        let mut out = OscOut::default();
        let r = self.map.rect.intersect(&self.area);
        ui.draw.push_clip(r);
        let c = vec2(self.map.rect.x + g.pos.x * self.map.rect.w, self.map.rect.y + g.pos.y * self.map.rect.h);
        let dir = rot(vec2(0.0, 1.0), g.angle);
        let far = self.map.rect.w + self.map.rect.h;
        let line = [c - dir * far, c + dir * far];
        let m = ui.input.mouse;
        let bid = ui.id_of("body");
        // the line itself, and how soft it is on both sides
        let (across, wide) = (rot(vec2(1.0, 0.0), g.angle), g.soft * self.map.rect.h);
        let mut lines = vec![PullLine { part: OscPart::Body, pts: vec![line.to_vec()], closed: false, name: "", reach: 5.0 }];
        for (i, k) in [(0u8, -1.0f32), (1, 1.0)] {
            let pts = if wide > 0.5 { vec![line.map(|p| p + across * (k * wide)).to_vec()] } else { vec![] };
            lines.push(PullLine { part: OscPart::Softness(i), pts, closed: false, name: tr("ui.softness").text, reach: REACH });
        }
        let hot = nearest(&lines, m) == Some(0);
        let body = ui.interact(
            if hot || ui.active() == bid { rect(m.x - 6.0, m.y - 6.0, 12.0, 12.0) } else { rect(0.0, 0.0, 0.0, 0.0) },
            bid,
            Sense::CLICK | Sense::DRAG,
        );
        let body = body.cursor(ui, HandleKind::Side { vertical: true }.cursor(g.angle));
        (out.hovered, out.clicked, out.menu) = (body.hovered, body.clicked, body.right_clicked);
        self.line(ui, &line, false, look, body.hovered);
        let live = dragged_part::<WipeGeom>(ui, id);
        let mut parts = vec![(OscPart::Body, body)];
        for p in lines.iter().skip(1).flat_map(|l| l.pieces()) {
            self.soft(ui, p, false);
        }
        for (p, r) in self.pulled(ui, id, &lines) {
            out.hovered |= r.hovered;
            out.menu |= r.right_clicked;
            parts.push((p, r));
        }
        for (i, k) in [(0u8, -1.0f32), (1, 1.0)] {
            // on the other half of the line than the disc; the two never sit on each other
            let p = c - dir * (self.map.rect.h * 0.2) + across * (k * wide.max(9.0));
            let key = ["softA", "softB"][i as usize];
            let pid = ui.id_of(key);
            if look.subject {
                let r = self.handle(ui, pid, key, tr("ui.softness").text, HandleKind::Diamond, p, 0.0, live == Some(OscPart::Softness(i)));
                parts.push((OscPart::Softness(i), r));
            }
        }
        let pid = ui.id_of("grip");
        let grip = self.handle(ui, pid, "grip", look.name, HandleKind::Slit, c, g.angle, live == Some(OscPart::Anchor));
        parts.push((OscPart::Anchor, grip));
        let pid = ui.id_of("rotate");
        let end = c + dir * (self.map.rect.h * 0.3);
        if look.subject {
            let disc = self.handle(ui, pid, "rotate", tr("ui.rotation").text, HandleKind::Disc, end, 0.0, live == Some(OscPart::Rotate));
            parts.push((OscPart::Rotate, disc));
        }
        out.busy = parts.iter().any(|(_, r)| r.hovered || r.held);
        out.open = parts.iter().any(|(_, r)| r.double_clicked);
        let sz = self.map.size;
        out.edit = drive(
            ui,
            self,
            id,
            &parts,
            g,
            |s| vec2(s.pos.x * sz.x, s.pos.y * sz.y),
            |ui, s, part, pull| {
                let mut n = *s;
                if let OscPart::Softness(i) = part {
                    let d = rot(pull.to - pull.from, -s.angle).x * if i == 0 { -1.0 } else { 1.0 };
                    n.soft = (s.soft + d / self.map.rect.h.max(1.0)).clamp(0.0, 1.0);
                    if grammar::stepped(pull.mods) {
                        n.soft = (n.soft * 20.0).round() / 20.0;
                    }
                } else if part == OscPart::Rotate {
                    n.angle = s.angle + pull.turn;
                    if grammar::stepped(pull.mods) {
                        n.angle = (n.angle / 15.0).round() * 15.0;
                    }
                } else {
                    let mut p = vec2(s.pos.x * sz.x, s.pos.y * sz.y) + pull.d;
                    if grammar::stepped(pull.mods) {
                        let fix = self.settle(ui, id, &[p.x], &[p.y], look);
                        p = p + fix;
                    }
                    n.pos = vec2((p.x / sz.x).clamp(0.0, 1.0), (p.y / sz.y).clamp(0.0, 1.0));
                }
                n
            },
        );
        if let Some(p) = dragged_part::<WipeGeom>(ui, id) {
            let now = out.edit.as_ref().map_or(*g, |e| e.value);
            let s = match p {
                OscPart::Softness(_) => crate::num!("{}  {:.1} %", tr("ui.softness").text, now.soft * 100.0),
                _ => format!("{}  {}", look.name, crate::num!("{:.1} %  {:.0}°", now.pos.x * 100.0, now.angle)).replace('-', "−"),
            };
            ui.drag_plate(&s, false);
        }
        ui.draw.pop_clip();
        ui.pop_scope();
        out
    }
}
