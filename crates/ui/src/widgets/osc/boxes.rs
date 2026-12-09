//! Transform, title, window and crop boxes; corner pin.
use super::*;
use crate::i18n::tr;

/// Box in picture pixels. `anchor` is the point it scales and rotates about.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BoxGeom {
    pub center: Vec2,
    pub size: Vec2,
    /// Degrees, clockwise.
    pub rotation: f32,
    pub anchor: Vec2,
    /// Softness: ellipse [inside, outside], rectangle [left, right, top, bottom], as a share of the half size; the same on every side
    /// (`Soft::Even`): how far it reaches in picture pixels, to the inside and to the outside.
    pub soft: [f32; 4],
    /// How round the corners of `BoxOpts::round` are, in picture pixels.
    pub radius: f32,
}
impl BoxGeom {
    pub fn corner(&self, i: u8) -> Vec2 {
        let h = self.size * 0.5;
        let s = [vec2(-h.x, -h.y), vec2(h.x, -h.y), vec2(h.x, h.y), vec2(-h.x, h.y)][(i & 3) as usize];
        self.center + rot(s, self.rotation)
    }
    /// What lies across from a corner or the middle of a side; of everything else the anchor.
    fn across(&self, part: OscPart) -> Vec2 {
        match part {
            OscPart::Corner(i) => self.corner(i + 2),
            OscPart::Edge(i) => (self.corner(i + 2) + self.corner(i + 3)) * 0.5,
            _ => self.anchor,
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BoxShape {
    Rect,
    Ellipse,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Soft {
    None,
    /// Inner and outer outline (ellipse).
    Radial,
    /// One value per side (rectangle).
    Sides,
    /// One value for all sides, to both hands of the outline (crop).
    Even,
}
/// Which handles a box has.
#[derive(Copy, Clone, Debug)]
pub struct BoxOpts<'a> {
    pub shape: BoxShape,
    pub corners: bool,
    pub sides: bool,
    pub rotate: bool,
    pub anchor: bool,
    /// Its inside and its outline are pressed. Otherwise they belong to what lies in it, and only the handles are its own.
    pub body: bool,
    /// A pull of the outline moves the side that is pulled (of an ellipse: both axes). Otherwise the outline belongs to the body.
    pub line: bool,
    /// The sides and corners that are pulled land on the targets too, not only what is moved.
    pub land: bool,
    /// What lies across from the side or corner that is pulled stays (a crop). Otherwise the anchor does.
    pub across: bool,
    pub soft: Soft,
    /// The box whose corners are round (`BoxGeom::radius`), drawn as dashed arcs with a diamond.
    pub round: Option<BoxGeom>,
    /// Size at 100 %: ⌘ lands on 25, 50, 75, 100, 150, 200 % of it.
    pub natural: Vec2,
    pub look: OscLook<'a>,
}
impl<'a> BoxOpts<'a> {
    pub fn transform(look: OscLook<'a>, natural: Vec2) -> Self {
        BoxOpts { shape: BoxShape::Rect, corners: true, sides: true, rotate: true, anchor: true, body: true, line: false, land: false, across: false, soft: Soft::None, round: None, natural, look }
    }
    pub fn window(look: OscLook<'a>, shape: BoxShape) -> Self {
        let soft = if shape == BoxShape::Ellipse { Soft::Radial } else { Soft::Sides };
        BoxOpts { shape, corners: true, sides: true, rotate: true, anchor: true, body: true, line: true, land: false, across: false, soft, round: None, natural: vec2(0.0, 0.0), look }
    }
}
#[cfg(test)]
pub(super) use crate::render::CHORD;
/// Corners of an ellipse with radii in points that looks round at `scale` device pixels per point.
fn ellipse_points(a: f32, b: f32, scale: f32) -> usize {
    crate::render::arc_steps(a.max(b) * scale, std::f32::consts::TAU)
}
const SIZES: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];
fn land_size(k: f32) -> f32 {
    if k > 2.0 { (k * 2.0).round() * 0.5 } else { SIZES.into_iter().min_by(|a, b| (a - k).abs().total_cmp(&(b - k).abs())).unwrap_or(k) }
}
/// How much further out `to` is than `from` in an ellipse, along the direction in which `from` lies; 1 = from the middle to the outline.
fn radial(s: &BoxGeom, from: Vec2, to: Vec2) -> f32 {
    let h = vec2((s.size.x * 0.5).max(1.0), (s.size.y * 0.5).max(1.0));
    let at = |p: Vec2| {
        let l = rot(p - s.center, -s.rotation);
        vec2(l.x / h.x, l.y / h.y)
    };
    let (a, b) = (at(from), at(to));
    let l = a.len();
    let u = if l > 1e-3 { a * (1.0 / l) } else { vec2(std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2) };
    (b.x - a.x) * u.x + (b.y - a.y) * u.y
}
/// Geometry of a drag (pure, tested).
pub fn box_drag(s: &BoxGeom, part: OscPart, from: Vec2, to: Vec2, turn: f32, stepped: bool, natural: Vec2) -> BoxGeom {
    let mut g = *s;
    let d = to - from;
    match part {
        OscPart::Body => {
            g.center = s.center + d;
            g.anchor = s.anchor + d;
        }
        OscPart::Anchor => g.anchor = s.anchor + d,
        OscPart::Corner(i) => {
            // About the anchor, aspect locked.
            let c = s.corner(i);
            let mut arm = c - s.anchor;
            if arm.len() < 4.0 {
                arm = c - s.center;
            }
            let l = arm.len().max(1e-3);
            let mut k = (1.0 + (d.x * arm.x + d.y * arm.y) / (l * l)).max(0.01);
            if stepped {
                k = if natural.x > 0.0 {
                    land_size(s.size.x * k / natural.x) * natural.x / s.size.x.max(1e-3)
                } else {
                    (k * 4.0).round().max(1.0) / 4.0
                };
            }
            g.size = s.size * k;
            g.center = s.anchor + (s.center - s.anchor) * k;
        }
        OscPart::Edge(i) => {
            // One axis about the anchor, in the box's own frame.
            let horizontal = i % 2 == 1;
            let sign = if i == 1 || i == 2 { 1.0 } else { -1.0 };
            let dl = rot(d, -s.rotation);
            let cl = rot(s.center - s.anchor, -s.rotation);
            let (half, c, dd, nat) =
                if horizontal { (s.size.x * 0.5, cl.x, dl.x, natural.x) } else { (s.size.y * 0.5, cl.y, dl.y, natural.y) };
            let arm = c + sign * half;
            let arm = if arm.abs() < 4.0 { sign * half } else { arm };
            let mut k = (1.0 + dd / arm).max(0.01);
            if stepped {
                let full = half * 2.0;
                k = if nat > 0.0 { land_size(full * k / nat) * nat / full.max(1e-3) } else { (k * 4.0).round().max(1.0) / 4.0 };
            }
            let mut nl = cl;
            if horizontal {
                g.size.x = s.size.x * k;
                nl.x = cl.x * k;
            } else {
                g.size.y = s.size.y * k;
                nl.y = cl.y * k;
            }
            g.center = s.anchor + rot(nl, s.rotation);
        }
        OscPart::Rotate => {
            let mut r = s.rotation + turn;
            if stepped {
                r = (r / 15.0).round() * 15.0;
            }
            g.rotation = r;
            g.center = s.anchor + rot(s.center - s.anchor, r - s.rotation);
        }
        OscPart::Rim => {
            let mut k = (1.0 + radial(s, from, to)).max(0.01);
            if stepped {
                k = (k * 4.0).round().max(1.0) / 4.0;
            }
            g.size = s.size * k;
            g.center = s.anchor + (s.center - s.anchor) * k;
        }
        OscPart::Softness(i) => {
            let dl = rot(d, -s.rotation);
            let h = s.size * 0.5;
            match i {
                4 => g.soft[0] = (s.soft[0] - radial(s, from, to)).clamp(0.0, 1.0),
                5 => g.soft[1] = (s.soft[1] + radial(s, from, to)).max(0.0),
                6 | 7 => {
                    // how far it is out of the nearest side
                    let out = |p: Vec2| {
                        let l = rot(p - s.center, -s.rotation);
                        (l.x.abs() - h.x).max(l.y.abs() - h.y)
                    };
                    let d = out(to) - out(from);
                    g.soft[0] = (s.soft[0] + if i == 6 { -d } else { d }).max(0.0);
                }
                0 => g.soft[0] = (s.soft[0] - dl.x / h.x.max(1.0)).max(0.0),
                1 => g.soft[1] = (s.soft[1] + dl.x / h.x.max(1.0)).max(0.0),
                2 => g.soft[2] = (s.soft[2] - dl.y / h.y.max(1.0)).max(0.0),
                _ => g.soft[3] = (s.soft[3] + dl.y / h.y.max(1.0)).max(0.0),
            }
            if stepped && !matches!(i, 6 | 7) {
                for x in &mut g.soft {
                    *x = (*x * 20.0).round() / 20.0;
                }
            }
        }
        _ => {}
    }
    g
}
/// Which of the numbers of a softness a part is.
fn soft_index(i: u8) -> usize {
    match i {
        4 | 6 | 7 => 0,
        5 => 1,
        i => i as usize & 3,
    }
}
impl Gizmos {
    /// Box with corners, sides, rotation, anchor and softness.
    pub fn boxed(&self, ui: &mut Ui, key: &str, g: &BoxGeom, o: &BoxOpts) -> OscOut<BoxGeom> {
        let id = ui.make_id(key);
        ui.push_scope_id(id, key);
        ui.draw.push_clip(self.area);
        let mut out = self.box_body(ui, id, key, g, o);
        ui.draw.pop_clip();
        ui.pop_scope();
        if out.clicked && !o.look.addr.is_empty() {
            ui.choose_subject(o.look.addr);
        }
        if o.look.subject {
            ui.mark_subject();
        }
        out.busy |= out.hovered;
        out
    }
    /// `scale` = device pixels per point: ellipses have as many corners as they need to look round.
    fn outline(&self, g: &BoxGeom, shape: BoxShape, kx: f32, ky: f32, scale: f32) -> Vec<Vec2> {
        let h = vec2(g.size.x * 0.5 * kx, g.size.y * 0.5 * ky);
        match shape {
            BoxShape::Rect => [vec2(-h.x, -h.y), vec2(h.x, -h.y), vec2(h.x, h.y), vec2(-h.x, h.y)]
                .iter()
                .map(|p| self.map.to_screen(g.center + rot(*p, g.rotation)))
                .collect(),
            BoxShape::Ellipse => {
                let k = self.map.scale();
                let n = ellipse_points(h.x.abs() * k.x.max(k.y), h.y.abs() * k.x.max(k.y), scale);
                (0..n)
                    .map(|i| {
                        let (s, c) = (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
                        self.map.to_screen(g.center + rot(vec2(h.x * c, h.y * s), g.rotation))
                    })
                    .collect()
            }
        }
    }
    fn box_body(&self, ui: &mut Ui, id: Id, key: &str, g: &BoxGeom, o: &BoxOpts) -> OscOut<BoxGeom> {
        let mut out = OscOut::default();
        let locked = o.look.locked.is_some();
        let m = ui.input.mouse;
        let path = self.outline(g, o.shape, 1.0, 1.0, ui.draw.scale);
        let near = o.body && path_distance(&path, true, m).0 <= 6.0;
        let inside = o.body && inside_poly(&path, m);
        if near && !o.look.subject {
            self.sibling.set(true);
        }
        // The inside belongs to the subject where no outline of another one runs; its lines, which lie over it, to what they show (G-20).
        let lines = if o.look.subject && !locked { self.box_lines(g, o, &path, inside, ui.draw.scale) } else { vec![] };
        let inside = inside && o.look.subject && !self.sibling.get();
        let bid = ui.id_of("body");
        let bb = bounds(&path).inset(-6.0);
        let hit = if ui.active() == bid || inside || near { bb } else { rect(0.0, 0.0, 0.0, 0.0) };
        let body = ui.interact(hit, bid, Sense::CLICK | Sense::DRAG);
        out.hovered = body.hovered;
        out.clicked = body.clicked;
        out.open = body.double_clicked;
        out.menu = body.right_clicked;
        self.line(ui, &path, true, &o.look, body.hovered);
        let val = crate::num!("{:.0}, {:.0}  {:.0} x {:.0}  {:.1}°", g.center.x, g.center.y, g.size.x, g.size.y, g.rotation);
        ui.node(bid, "body", bb.inset(6.0), Role::Custom, o.look.name, |n| {
            n.value(crate::core::minus(&val));
            n.addr = o.look.addr.into();
            n.flag(Flags::SELECTED, o.look.subject).flag(Flags::OFF, o.look.off);
            n.min_hit = 1.0;
        });
        let _ = key;
        if !o.look.subject {
            return out;
        }
        if body.hovered && !locked {
            ui.cursor(Cursor::Grab);
        }
        if locked {
            let c = self.map.to_screen(g.anchor);
            swatch_locked(ui, c);
            if body.clicked {
                ui.set_hint(o.look.locked.unwrap_or(""));
            }
            return out;
        }
        let live = dragged_part::<BoxGeom>(ui, id);
        let mut parts = vec![(OscPart::Body, body)];
        for l in lines.iter().filter(|l| matches!(l.part, OscPart::Softness(_) | OscPart::Radius)) {
            l.pieces().for_each(|p| self.soft(ui, p, l.closed));
        }
        for (p, r) in self.pulled(ui, id, &lines) {
            out.hovered |= r.hovered;
            out.clicked |= r.clicked;
            out.menu |= r.right_clicked;
            parts.push((p, r));
        }
        // Handles of very small objects stand outside of them (G-66).
        let sc = self.map.scale();
        let hs = vec2((g.size.x * 0.5 * sc.x).max(18.0) / sc.x, (g.size.y * 0.5 * sc.y).max(18.0) / sc.y);
        let at = |p: Vec2| self.map.to_screen(g.center + rot(p, g.rotation));
        let angle = g.rotation;
        if o.soft != Soft::None || o.round.is_some() {
            self.box_soft(ui, g, o, live, &mut parts);
        }
        if o.sides {
            for (i, (p, vertical)) in
                [(vec2(0.0, -hs.y), false), (vec2(hs.x, 0.0), true), (vec2(0.0, hs.y), false), (vec2(-hs.x, 0.0), true)]
                    .into_iter()
                    .enumerate()
            {
                let k = ["top", "right", "bottom", "left"][i];
                let pid = ui.id_of(k);
                let r = self.handle(
                    ui,
                    pid,
                    k,
                    tr("ui.size").text,
                    HandleKind::Side { vertical },
                    at(p),
                    angle,
                    live == Some(OscPart::Edge(i as u8)),
                );
                parts.push((OscPart::Edge(i as u8), r));
            }
        }
        if o.corners {
            // corners of something that is larger than the picture area stay in reach at its edges
            let (all, room) = (bounds(&path).intersect(&self.area), self.area.inset(6.0));
            let covers = all.w >= 40.0 && all.h >= 40.0;
            for (i, p) in [vec2(-hs.x, -hs.y), vec2(hs.x, -hs.y), vec2(hs.x, hs.y), vec2(-hs.x, hs.y)].into_iter().enumerate() {
                let k = ["topLeft", "topRight", "bottomRight", "bottomLeft"][i];
                let pid = ui.id_of(k);
                let cur = angle + if i % 2 == 0 { 45.0 } else { 135.0 };
                let c = at(p);
                let c = if covers { vec2(c.x.clamp(room.x, room.r().max(room.x)), c.y.clamp(room.y, room.b().max(room.y))) } else { c };
                let r = self.handle(ui, pid, k, tr("ui.size").text, HandleKind::Corner, c, angle, live == Some(OscPart::Corner(i as u8)));
                let r = r.cursor(ui, HandleKind::Corner.cursor(cur));
                parts.push((OscPart::Corner(i as u8), r));
            }
        }
        if o.rotate {
            let (a, up) = (at(vec2(0.0, -hs.y)), rot(vec2(0.0, -24.0), angle));
            // Where the surround has no room for it, the stem points inwards (G-66).
            let room = self.area.inset(6.0);
            let p = if !room.contains(a + up) && room.contains(a - up) { a - up } else { a + up };
            let t = ui.theme;
            let (c, e) = if (a.x - p.x).abs() < 0.02 { (ui.draw.on_grid(a, 1.0).x, ui.draw.on_grid(p, 1.0).x) } else { (a.x, p.x) };
            for (w, color) in [(3.0, t.osc_casing), (1.0, t.osc_line)] {
                ui.draw.line_butt(vec2(c, a.y), vec2(e, p.y), w, color)
            }
            let pid = ui.id_of("rotate");
            let r = self.handle(ui, pid, "rotate", tr("ui.rotation").text, HandleKind::Disc, p, 0.0, live == Some(OscPart::Rotate));
            parts.push((OscPart::Rotate, r));
        }
        if o.anchor {
            let pid = ui.id_of("anchor");
            let r = self.handle(
                ui,
                pid,
                "anchor",
                tr("ui.anchor").text,
                HandleKind::Cross,
                self.map.to_screen(g.anchor),
                0.0,
                live == Some(OscPart::Anchor),
            );
            parts.push((OscPart::Anchor, r));
        }
        out.busy = parts.iter().any(|(_, r)| r.hovered || r.held);
        // Double click on a handle types its numbers.
        let typed = ui.id_of("typed");
        for (p, r) in parts.iter().skip(1) {
            if r.double_clicked && o.look.numbers {
                *ui.state::<Option<OscPart>>(typed) = Some(*p);
                ui.open_popup(typed, id);
            } else if r.double_clicked {
                out.typed = Some(*p);
            }
        }
        out.edit = drive(
            ui,
            self,
            id,
            &parts,
            g,
            |s| s.anchor,
            |ui, s, part, pull| {
                // the place is that of the frame, also where the plane is tilted; everything else lies on the plane
                let map = if matches!(part, OscPart::Body | OscPart::Anchor) { PictureMap { warp: self.map.view, ..self.map } } else { self.map };
                let (from, to) = (map.to_picture(pull.from), map.to_picture(pull.to));
                let pulled = if o.across { BoxGeom { anchor: s.across(part), ..*s } } else { *s };
                let mut n = box_drag(&pulled, part, from, to, pull.turn, grammar::stepped(pull.mods), o.natural);
                if let (OscPart::Radius, Some(b)) = (part, &o.round) {
                    n.radius = round_drag(&BoxGeom { radius: s.radius, ..*b }, from, to);
                }
                if part == OscPart::Body {
                    let b = bounds(&self.outline(&n, BoxShape::Rect, 1.0, 1.0, 1.0));
                    let (p0, p1) = (self.map.to_picture(vec2(b.x, b.y)), self.map.to_picture(vec2(b.r(), b.b())));
                    let fix = self.settle(ui, id, &[n.center.x, p0.x, p1.x], &[n.center.y, p0.y, p1.y], &o.look);
                    n.center = n.center + fix;
                    n.anchor = n.anchor + fix;
                } else if part == OscPart::Anchor {
                    let fix = self.settle(ui, id, &[n.anchor.x], &[n.anchor.y], &o.look);
                    n.anchor = n.anchor + fix;
                } else if o.land && n.rotation == 0.0 && self.map.warp.is_none() && !grammar::stepped(pull.mods) {
                    self.land_sides(ui, id, part, &mut n, &o.look);
                }
                if o.across && matches!(part, OscPart::Corner(_) | OscPart::Edge(_)) {
                    n.anchor = s.anchor
                }
                n
            },
        );
        let live = dragged_part::<BoxGeom>(ui, id);
        if !o.look.numbers {
            out.dragged = live;
        } else if let Some(p) = live {
            let now = out.edit.as_ref().map_or(*g, |e| e.value);
            let s = match p {
                OscPart::Body => format!("{:.0}, {:.0}", now.center.x, now.center.y),
                OscPart::Corner(_) | OscPart::Edge(_) if o.natural.x > 0.0 => {
                    crate::num!("{:.1} × {:.1} %", now.size.x / o.natural.x * 100.0, now.size.y / o.natural.y.max(1.0) * 100.0)
                }
                OscPart::Corner(_) | OscPart::Edge(_) | OscPart::Rim => format!("{:.0} × {:.0}", now.size.x, now.size.y),
                OscPart::Rotate => crate::num!("{:.1}°", now.rotation),
                OscPart::Anchor => format!("{:.0}, {:.0}", now.anchor.x, now.anchor.y),
                OscPart::Softness(i) => crate::num!("{:.3}", now.soft[soft_index(i)]),
                OscPart::Radius => format!("{:.0}", now.radius),
                _ => String::new(),
            };
            let s = format!("{}  {}", part_name(p), s.replace('-', "−"));
            ui.drag_plate(&s, false);
        }
        self.box_type(ui, typed, g, o, &mut out);
        out
    }
    /// The pulled side, or one of the two of a pulled corner, on a target near it; about the anchor, as it is pulled.
    fn land_sides(&self, ui: &mut Ui, id: Id, part: OscPart, n: &mut BoxGeom, look: &OscLook) {
        let at = |i: u8| n.corner(i);
        let (p, xs, ys) = match part {
            OscPart::Corner(i) => (at(i), true, true),
            OscPart::Edge(i) => ((at(i) + at((i + 1) % 4)) * 0.5, i % 2 == 1, i % 2 == 0),
            _ => return,
        };
        let arm = p - n.anchor;
        let (mut xs, mut ys) = (xs && arm.x.abs() >= 1.0, ys && arm.y.abs() >= 1.0);
        let (px, py) = ([p.x], [p.y]);
        if xs && ys {
            // the shape stays: the nearer of the two
            let sc = self.map.scale();
            let far = |p: &[f32], t: &[f32], s: f32| self.land(p, t, grammar::SNAP_OUT / s).map_or(f32::MAX, |f| f.0.abs() * s);
            xs = far(&px, &self.targets.xs, sc.x) <= far(&py, &self.targets.ys, sc.y);
            ys = !xs;
        }
        let fix = self.settle(ui, id, &px[..xs as usize], &py[..ys as usize], look);
        let k = vec2(if arm.x.abs() >= 1.0 { (1.0 + fix.x / arm.x).max(0.01) } else { 1.0 }, if arm.y.abs() >= 1.0 { (1.0 + fix.y / arm.y).max(0.01) } else { 1.0 });
        let off = n.center - n.anchor;
        let k = match part {
            OscPart::Corner(_) => {
                let one = if xs { k.x } else { k.y };
                vec2(one, one)
            }
            _ => k,
        };
        n.size = vec2(n.size.x * k.x, n.size.y * k.y);
        n.center = n.anchor + vec2(off.x * k.x, off.y * k.y);
    }
    /// What can be pulled by its line: the sides of the outline, and the softness.
    fn box_lines(&self, g: &BoxGeom, o: &BoxOpts, path: &[Vec2], inside: bool, scale: f32) -> Vec<PullLine> {
        let sc = self.map.scale();
        // the inside of a small one can still be taken
        let half = (g.size.x * sc.x).abs().min((g.size.y * sc.y).abs()) * 0.5;
        let reach = reach(inside, half);
        let line = |part, pts, closed, name: &'static str| PullLine { part, pts, closed, name: tr(name).text, reach };
        let mut v = vec![];
        match o.shape {
            _ if !o.line => {}
            BoxShape::Ellipse => v.push(line(OscPart::Rim, vec![path.to_vec()], true, "ui.size")),
            BoxShape::Rect => v.extend((0..4).map(|i| line(OscPart::Edge(i as u8), vec![vec![path[i], path[(i + 1) % 4]]], false, "ui.size"))),
        }
        let s = g.soft;
        match o.soft {
            Soft::Radial => {
                for (i, k, name) in [(4u8, (1.0 - s[0]).max(0.0), "ui.soft_in"), (5, 1.0 + s[1], "ui.soft_out")] {
                    let pts = if (k - 1.0).abs() > 1e-3 { vec![self.outline(g, o.shape, k, k, scale)] } else { vec![] };
                    v.push(line(OscPart::Softness(i), pts, true, name));
                }
            }
            Soft::Sides => {
                let h = g.size * 0.5;
                let at = |p: Vec2| self.map.to_screen(g.center + rot(p, g.rotation));
                let (l, r, t, b) = (-h.x * (1.0 + s[0]), h.x * (1.0 + s[1]), -h.y * (1.0 + s[2]), h.y * (1.0 + s[3]));
                let ends = [(vec2(l, t), vec2(l, b)), (vec2(r, t), vec2(r, b)), (vec2(l, t), vec2(r, t)), (vec2(l, b), vec2(r, b))];
                for (i, (a, c)) in ends.into_iter().enumerate() {
                    let pts = if s[i] > 1e-3 { vec![vec![at(a), at(c)]] } else { vec![] };
                    v.push(line(OscPart::Softness(i as u8), pts, false, "ui.softness"));
                }
            }
            Soft::Even => {
                let h = g.size * 0.5;
                for (i, k) in [(6u8, -1.0f32), (7, 1.0)] {
                    let e = vec2(h.x + k * s[0], h.y + k * s[0]);
                    let drawn = s[0] * sc.x.max(sc.y) > 0.5 && e.x > 0.0 && e.y > 0.0;
                    let pts = if drawn { vec![self.outline(&BoxGeom { size: e * 2.0, ..*g }, BoxShape::Rect, 1.0, 1.0, scale)] } else { vec![] };
                    v.push(line(OscPart::Softness(i), pts, true, "ui.softness"));
                }
            }
            Soft::None => {}
        }
        if let Some(b) = &o.round {
            v.push(line(OscPart::Radius, round_corners(b, g.radius, &self.map, scale), false, "ui.radius"));
        }
        v
    }
    fn box_soft(&self, ui: &mut Ui, g: &BoxGeom, o: &BoxOpts, live: Option<OscPart>, parts: &mut Vec<(OscPart, Response)>) {
        match o.soft {
            Soft::Radial => {
                let (a, b) = ((1.0 - g.soft[0]).max(0.0), 1.0 + g.soft[1]);
                for (i, k) in [(4u8, a), (5, b)] {
                    let h = g.size * 0.5;
                    let q = std::f32::consts::FRAC_1_SQRT_2;
                    // The two diamonds never sit on each other.
                    let off = if i == 4 { -7.0 } else { 7.0 };
                    let p = self.map.to_screen(g.center + rot(vec2(h.x * k * q, h.y * k * q), g.rotation));
                    let dir = rot(vec2(q, q), g.rotation);
                    let p = if (b - a) * ((h.x + h.y) * 0.5) * self.map.scale().x < 14.0 { p + dir * off } else { p };
                    let (key, name) = if i == 4 { ("softIn", tr("ui.soft_in")) } else { ("softOut", tr("ui.soft_out")) };
                    let id = ui.id_of(key);
                    let r = self.handle(ui, id, key, name.text, HandleKind::Diamond, p, 0.0, live == Some(OscPart::Softness(i)));
                    parts.push((OscPart::Softness(i), r));
                }
            }
            Soft::Sides => {
                let h = g.size * 0.5;
                let at = |p: Vec2| self.map.to_screen(g.center + rot(p, g.rotation));
                let s = g.soft;
                let (l, r, t, b) = (-h.x * (1.0 + s[0]), h.x * (1.0 + s[1]), -h.y * (1.0 + s[2]), h.y * (1.0 + s[3]));
                let lines = [vec2(l, h.y * 0.5), vec2(r, h.y * 0.5), vec2(h.x * 0.5, t), vec2(h.x * 0.5, b)];
                for (i, d) in lines.into_iter().enumerate() {
                    let key = ["softLeft", "softRight", "softTop", "softBottom"][i];
                    let out = [vec2(-7.0, 0.0), vec2(7.0, 0.0), vec2(0.0, -7.0), vec2(0.0, 7.0)][i];
                    let id = ui.id_of(key);
                    let p = at(d) + if s[i] < 0.02 { rot(out, g.rotation) } else { vec2(0.0, 0.0) };
                    let r = self.handle(
                        ui,
                        id,
                        key,
                        tr("ui.softness").text,
                        HandleKind::Diamond,
                        p,
                        0.0,
                        live == Some(OscPart::Softness(i as u8)),
                    );
                    parts.push((OscPart::Softness(i as u8), r));
                }
            }
            Soft::Even => {
                let (h, sc) = (g.size * 0.5, self.map.scale());
                let near = 2.0 * g.soft[0] * sc.x < 14.0;
                for (i, k) in [(6u8, -1.0f32), (7, 1.0)] {
                    let key = if i == 6 { "softIn" } else { "softOut" };
                    let id = ui.id_of(key);
                    // the two never sit on each other
                    let p = self.map.to_screen(g.center + rot(vec2((h.x + k * g.soft[0]).max(0.0), h.y * 0.5), g.rotation));
                    let p = if near { p + rot(vec2(k * 7.0, 0.0), g.rotation) } else { p };
                    let r = self.handle(ui, id, key, tr("ui.softness").text, HandleKind::Diamond, p, 0.0, live == Some(OscPart::Softness(i)));
                    parts.push((OscPart::Softness(i), r));
                }
            }
            Soft::None => {}
        }
        if let Some(b) = &o.round {
            let (h, sc) = (b.size * 0.5, self.map.scale());
            // in the middle of the arc, and never on the corner
            let least = 11.0 / sc.x.min(sc.y).max(1e-6);
            let t = (g.radius.min(h.x).min(h.y) * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).max(least);
            let p = self.map.to_screen(b.center + rot(vec2(h.x - t, t - h.y), b.rotation));
            let id = ui.id_of("radius");
            let r = self.handle(ui, id, "radius", tr("ui.radius").text, HandleKind::Diamond, p, 0.0, live == Some(OscPart::Radius));
            parts.push((OscPart::Radius, r));
        }
    }
    fn box_type(&self, ui: &mut Ui, pid: Id, g: &BoxGeom, o: &BoxOpts, out: &mut OscOut<BoxGeom>) {
        if !ui.popup_open(pid) {
            return;
        }
        let Some(part) = *ui.state::<Option<OscPart>>(pid) else { return };
        let mut n = *g;
        let anchor = self.map.to_screen(g.anchor);
        let phase = match part {
            OscPart::Rotate => {
                let mut f = [(tr("ui.rotation").text, g.rotation, "°")];
                let p = type_numbers(ui, pid, anchor, &mut f);
                n = box_drag(g, OscPart::Rotate, anchor, anchor, f[0].1 - g.rotation, false, o.natural);
                p
            }
            OscPart::Anchor => {
                let mut f = [("X", g.anchor.x, "px"), ("Y", g.anchor.y, "px")];
                let p = type_numbers(ui, pid, anchor, &mut f);
                n.anchor = vec2(f[0].1, f[1].1);
                p
            }
            OscPart::Softness(i) => {
                let k = soft_index(i);
                let (one, unit) = if o.soft == Soft::Even { (1.0, "px") } else { (100.0, "%") };
                let mut f = [(tr("ui.softness").text, g.soft[k] * one, unit)];
                let p = type_numbers(ui, pid, anchor, &mut f);
                n.soft[k] = (f[0].1 / one).max(0.0);
                p
            }
            OscPart::Radius => {
                let mut f = [(tr("ui.radius").text, g.radius, "px")];
                let p = type_numbers(ui, pid, anchor, &mut f);
                n.radius = f[0].1.max(0.0);
                p
            }
            _ => {
                let mut f = [(tr("ui.width_px").text, g.size.x, "px"), (tr("ui.height_px").text, g.size.y, "px")];
                let p = type_numbers(ui, pid, anchor, &mut f);
                n.size = vec2(f[0].1.max(0.1), f[1].1.max(0.1));
                p
            }
        };
        if let Some(phase) = phase {
            out.edit = Some(OscEdit { value: n, part, phase, copy: false });
        }
    }
    /// Crop of a picture: `crop` is what stays visible, in picture pixels. The body moves the picture inside.
    pub fn crop(&self, ui: &mut Ui, key: &str, crop: Rect, look: &OscLook) -> OscOut<Rect> {
        let g = BoxGeom { center: crop.center(), size: vec2(crop.w, crop.h), anchor: crop.center(), ..Default::default() };
        // Edges and corners move only themselves: the opposite side is the anchor.
        let o = BoxOpts { rotate: false, anchor: false, line: true, ..BoxOpts::transform(*look, vec2(0.0, 0.0)) };
        let e = self.boxed(ui, key, &g, &o);
        let mut out =
            OscOut { edit: None, clicked: e.clicked, open: e.open, menu: e.menu, hovered: e.hovered, busy: e.busy, typed: e.typed, dragged: e.dragged };
        if let Some(x) = e.edit {
            let v = x.value;
            let (dx, dy) = (v.size.x - g.size.x, v.size.y - g.size.y);
            let mut r = crop;
            match x.part {
                OscPart::Edge(0) => {
                    r.y -= dy * 0.5;
                    r.h += dy * 0.5;
                }
                OscPart::Edge(1) => r.w += dx * 0.5,
                OscPart::Edge(2) => r.h += dy * 0.5,
                OscPart::Edge(3) => {
                    r.x -= dx * 0.5;
                    r.w += dx * 0.5;
                }
                _ => r = rect(v.center.x - v.size.x * 0.5, v.center.y - v.size.y * 0.5, v.size.x, v.size.y),
            }
            out.edit = Some(OscEdit { value: r, part: x.part, phase: x.phase, copy: x.copy });
        }
        out
    }
    /// Corner pin: four corners, each on its own; sides move two; the body moves all.
    pub fn corner_pin(&self, ui: &mut Ui, key: &str, q: &[Vec2; 4], look: &OscLook) -> OscOut<[Vec2; 4]> {
        let id = ui.make_id(key);
        ui.push_scope_id(id, key);
        ui.draw.push_clip(self.area);
        let mut out = OscOut::default();
        let scr: Vec<Vec2> = q.iter().map(|p| self.map.to_screen(*p)).collect();
        let m = ui.input.mouse;
        let bid = ui.id_of("body");
        let hot = inside_poly(&scr, m) || path_distance(&scr, true, m).0 <= 6.0;
        let hit = if hot || ui.active() == bid { bounds(&scr).inset(-6.0) } else { rect(0.0, 0.0, 0.0, 0.0) };
        let body = ui.interact(hit, bid, Sense::CLICK | Sense::DRAG);
        out.hovered = body.hovered;
        out.clicked = body.clicked;
        out.open = body.double_clicked;
        out.menu = body.right_clicked;
        self.line(ui, &scr, true, look, body.hovered);
        if look.subject && look.locked.is_none() {
            let live = dragged_part::<[Vec2; 4]>(ui, id);
            let mut parts = vec![(OscPart::Body, body)];
            for i in 0..4u8 {
                let (a, b) = (scr[i as usize], scr[(i as usize + 1) % 4]);
                let k = ["top", "right", "bottom", "left"][i as usize];
                let pid = ui.id_of(k);
                let ang = (b.y - a.y).atan2(b.x - a.x).to_degrees();
                let r = self.handle(
                    ui,
                    pid,
                    k,
                    tr("ui.size").text,
                    HandleKind::Side { vertical: false },
                    (a + b) * 0.5,
                    ang,
                    live == Some(OscPart::Edge(i)),
                );
                parts.push((OscPart::Edge(i), r));
            }
            // beyond the middle of the first edge: it turns with the corners
            {
                let (foot, mid) = ((scr[0] + scr[1]) * 0.5, self.map.to_screen(pin_middle(q)));
                let d = foot - mid;
                let d = if d.len() > 1.0 { d * (24.0 / d.len()) } else { vec2(0.0, -24.0) };
                let room = self.area.inset(6.0);
                let p = if !room.contains(foot + d) && room.contains(foot - d) { foot - d } else { foot + d };
                let t = ui.theme;
                for (w, color) in [(3.0, t.osc_casing), (1.0, t.osc_line)] {
                    ui.draw.line_butt(foot, p, w, color)
                }
                let pid = ui.id_of("rotate");
                let r = self.handle(ui, pid, "rotate", tr("ui.rotation").text, HandleKind::Disc, p, 0.0, live == Some(OscPart::Rotate));
                parts.push((OscPart::Rotate, r));
            }
            for i in 0..4u8 {
                let k = ["topLeft", "topRight", "bottomRight", "bottomLeft"][i as usize];
                let pid = ui.id_of(k);
                let r = self.handle(
                    ui,
                    pid,
                    k,
                    tr("ui.corner").text,
                    HandleKind::Corner,
                    scr[i as usize],
                    0.0,
                    live == Some(OscPart::Corner(i)),
                );
                parts.push((OscPart::Corner(i), r));
            }
            out.busy = parts.iter().any(|(_, r)| r.hovered || r.held);
            out.edit = drive(
                ui,
                self,
                id,
                &parts,
                q,
                pin_middle,
                |ui, s, part, pull| {
                    let mut n = *s;
                    if part == OscPart::Rotate {
                        let turn = if grammar::stepped(pull.mods) { (pull.turn / 15.0).round() * 15.0 } else { pull.turn };
                        let c = pin_middle(s);
                        ui.drag_plate(&crate::num!("{}  {turn:.1}°", tr("ui.rotation").text).replace('-', "−"), false);
                        return s.map(|p| c + rot(p - c, turn));
                    }
                    let which: &[usize] = match part {
                        OscPart::Corner(i) => &[0, 1, 2, 3][i as usize..i as usize + 1],
                        OscPart::Edge(0) => &[0, 1],
                        OscPart::Edge(1) => &[1, 2],
                        OscPart::Edge(2) => &[2, 3],
                        OscPart::Edge(_) => &[3, 0],
                        _ => &[0, 1, 2, 3],
                    };
                    for i in which {
                        n[*i] = s[*i] + pull.d;
                    }
                    let xs: Vec<f32> = which.iter().map(|i| n[*i].x).collect();
                    let ys: Vec<f32> = which.iter().map(|i| n[*i].y).collect();
                    let fix = self.settle(ui, id, &xs, &ys, look);
                    for i in which {
                        n[*i] = n[*i] + fix;
                    }
                    n
                },
            );
            if let (Some(p), Some(e)) = (dragged_part::<[Vec2; 4]>(ui, id).filter(|p| *p != OscPart::Rotate), &out.edit) {
                let c = match p {
                    OscPart::Corner(i) => e.value[i as usize],
                    _ => e.value[0],
                };
                let s = format!("{}  {:.0}, {:.0}", tr("ui.corner").text, c.x, c.y).replace('-', "−");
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
}
/// What the corners of a pin turn about.
fn pin_middle(q: &[Vec2; 4]) -> Vec2 {
    (q[0] + q[1] + q[2] + q[3]) * 0.25
}
pub(super) fn bounds(p: &[Vec2]) -> Rect {
    let (mut lo, mut hi) = (vec2(f32::MAX, f32::MAX), vec2(f32::MIN, f32::MIN));
    for q in p {
        lo = vec2(lo.x.min(q.x), lo.y.min(q.y));
        hi = vec2(hi.x.max(q.x), hi.y.max(q.y));
    }
    rect(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y)
}
pub(super) fn inside_poly(p: &[Vec2], m: Vec2) -> bool {
    let mut inside = false;
    let mut j = p.len().wrapping_sub(1);
    for i in 0..p.len() {
        let (a, b) = (p[i], p[j]);
        if (a.y > m.y) != (b.y > m.y) && m.x < (b.x - a.x) * (m.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;
    fn g() -> BoxGeom {
        BoxGeom { center: vec2(100.0, 100.0), size: vec2(80.0, 40.0), rotation: 0.0, anchor: vec2(100.0, 100.0), ..Default::default() }
    }
    #[test]
    fn ellipses_are_round_at_every_size() {
        for scale in [1.0, 2.0] {
            for r in [3.0f32, 30.0, 90.0, 400.0, 1500.0, 4000.0] {
                let n = ellipse_points(r, r * 0.3, scale);
                let chord = r * scale * (1.0 - (std::f32::consts::PI / n as f32).cos());
                assert!(chord <= CHORD + 0.01, "{r} at {scale}: {n} corners, {chord}");
            }
        }
        assert!(ellipse_points(20.0, 20.0, 1.0) <= 72, "small ones cost little");
    }
    #[test]
    fn corners_keep_the_aspect_about_the_anchor() {
        let n = box_drag(&g(), OscPart::Corner(2), vec2(140.0, 120.0), vec2(180.0, 140.0), 0.0, false, vec2(0.0, 0.0));
        assert!((n.size.x / n.size.y - 2.0).abs() < 1e-3 && (n.size.x - 160.0).abs() < 0.1);
        assert_eq!(n.center, vec2(100.0, 100.0));
        // With the anchor in the top left corner, that corner stays.
        let a = BoxGeom { anchor: vec2(60.0, 80.0), ..g() };
        let n = box_drag(&a, OscPart::Corner(2), vec2(140.0, 120.0), vec2(220.0, 160.0), 0.0, false, vec2(0.0, 0.0));
        assert!((n.corner(0) - vec2(60.0, 80.0)).len() < 0.01, "{:?}", n.corner(0));
        assert!((n.size.x - 160.0).abs() < 0.1);
    }
    #[test]
    fn sides_scale_one_axis_also_when_rotated() {
        let a = BoxGeom { rotation: 90.0, ..g() };
        // The right side of a box turned by 90° points down.
        let n = box_drag(&a, OscPart::Edge(1), vec2(100.0, 140.0), vec2(100.0, 160.0), 0.0, false, vec2(0.0, 0.0));
        assert!((n.size.x - 120.0).abs() < 0.1 && n.size.y == 40.0, "{n:?}");
    }
    #[test]
    fn stepped_lands_on_round_sizes_and_angles() {
        let n = box_drag(&g(), OscPart::Corner(2), vec2(140.0, 120.0), vec2(175.0, 137.0), 0.0, true, vec2(80.0, 40.0));
        assert!((n.size.x / 80.0 * 100.0 - 200.0).abs() < 0.1, "{}", n.size.x);
        let n = box_drag(&g(), OscPart::Rotate, vec2(0.0, 0.0), vec2(0.0, 0.0), 22.0, true, vec2(0.0, 0.0));
        assert_eq!(n.rotation, 15.0);
        let n = box_drag(
            &BoxGeom { anchor: vec2(60.0, 100.0), ..g() },
            OscPart::Rotate,
            vec2(0.0, 0.0),
            vec2(0.0, 0.0),
            90.0,
            false,
            vec2(0.0, 0.0),
        );
        assert!((n.center - vec2(60.0, 140.0)).len() < 1e-3);
    }
    #[test]
    fn softness_grows_outwards() {
        let n = box_drag(&g(), OscPart::Softness(1), vec2(0.0, 0.0), vec2(20.0, 0.0), 0.0, false, vec2(0.0, 0.0));
        assert!((n.soft[1] - 0.5).abs() < 1e-3);
        // the lines of an ellipse, pulled along the direction in which they are pressed, end where the hand ends
        let at = |s: &BoxGeom, p: Vec2| {
            let l = rot(p - s.center, -s.rotation);
            vec2(l.x / (s.size.x * 0.5), l.y / (s.size.y * 0.5)).len()
        };
        for (turn, deg) in [(0.0, 45.0f32), (0.0, 100.0), (30.0, 200.0), (30.0, 350.0)] {
            let b = BoxGeom { rotation: turn, soft: [0.3, 0.2, 0.0, 0.0], ..g() };
            let (sn, cs) = deg.to_radians().sin_cos();
            let on = |k: f32| b.center + rot(vec2(40.0 * cs * k, 20.0 * sn * k), turn);
            let n = box_drag(&b, OscPart::Softness(4), on(0.7), on(0.5), 0.0, false, vec2(0.0, 0.0));
            assert!((n.soft[0] - 0.5).abs() < 1e-3 && n.soft[1..] == b.soft[1..] && n.size == b.size, "{n:?}");
            let n = box_drag(&b, OscPart::Softness(5), on(1.2), on(1.9), 0.0, false, vec2(0.0, 0.0));
            assert!((n.soft[1] - 0.9).abs() < 1e-3 && n.soft[0] == 0.3 && n.size == b.size, "{n:?}");
            let n = box_drag(&b, OscPart::Rim, on(1.0), on(1.4), 0.0, false, vec2(0.0, 0.0));
            assert!((at(&n, on(1.4)) - 1.0).abs() < 1e-3 && (n.size.x / n.size.y - 2.0).abs() < 1e-3 && n.soft == b.soft && n.center == b.center, "{n:?}");
            // it does not turn inside out
            let n = box_drag(&b, OscPart::Rim, on(1.0), on(-3.0), 0.0, false, vec2(0.0, 0.0));
            assert!(n.size.x > 0.0 && n.size.y > 0.0);
            let n = box_drag(&b, OscPart::Softness(4), on(0.7), on(-3.0), 0.0, false, vec2(0.0, 0.0));
            assert_eq!(n.soft[0], 1.0);
        }
    }
    #[test]
    fn of_several_lines_the_nearest_is_taken() {
        let l = |part, x: f32, reach| PullLine { part, pts: vec![vec![vec2(x, 0.0), vec2(x, 100.0)]], closed: false, name: "", reach };
        let v = [l(OscPart::Edge(1), 50.0, 6.0), l(OscPart::Softness(1), 53.0, 6.0), l(OscPart::Softness(0), 80.0, 6.0)];
        let at = |x: f32| nearest(&v, vec2(x, 40.0)).map(|i| v[i].part);
        assert_eq!([40.0, 45.0, 51.4, 51.6, 58.0, 60.0, 78.0].map(at), [None, Some(OscPart::Edge(1)), Some(OscPart::Edge(1)), Some(OscPart::Softness(1)), Some(OscPart::Softness(1)), None, Some(OscPart::Softness(0))]);
        // one that is not drawn is not there
        assert_eq!(nearest(&[PullLine { pts: vec![], ..l(OscPart::Rim, 0.0, 6.0) }], vec2(0.0, 0.0)), None);
    }
    #[test]
    fn the_inside_of_a_small_shape_can_be_taken() {
        let z = Gizmos::new(PictureMap::new(rect(0.0, 0.0, 400.0, 300.0), vec2(400.0, 300.0)), rect(0.0, 0.0, 400.0, 300.0));
        for (half, want) in [(8.0, 2.0), (16.0, 4.0), (24.0, 6.0), (90.0, 6.0)] {
            let b = BoxGeom { size: vec2(half * 4.0, half * 2.0), soft: [0.1; 4], ..g() };
            for shape in [BoxShape::Ellipse, BoxShape::Rect] {
                let o = BoxOpts::window(OscLook::new("", ""), shape);
                let path = z.outline(&b, shape, 1.0, 1.0, 1.0);
                for (inside, want) in [(true, want), (false, REACH)] {
                    let l = z.box_lines(&b, &o, &path, inside, 1.0);
                    assert!(l.len() > 2 && l.iter().all(|l| l.reach == want), "{half} {inside}: {:?}", l.iter().map(|l| l.reach).collect::<Vec<_>>());
                }
            }
        }
    }
    #[test]
    fn the_cursor_over_a_line_points_across_it() {
        for (d, c) in [(vec2(0.0, 9.0), Cursor::ResizeH), (vec2(9.0, 0.0), Cursor::ResizeV), (vec2(-9.0, 0.5), Cursor::ResizeV), (vec2(9.0, -9.0), Cursor::ResizeNwse), (vec2(9.0, 9.0), Cursor::ResizeNesw)] {
            assert_eq!(across(vec2(5.0, 5.0), vec2(5.0, 5.0) + d), c, "{d:?}");
        }
    }
}
