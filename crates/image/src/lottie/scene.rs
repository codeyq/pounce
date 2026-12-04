//! What an animation shows at a frame: outlines, colours and groups, first what lies at the bottom.
use super::paths::{Mat, Path};
use super::props::Prop;
use super::{Animation, Item, Layer, LayerKind, MAX_DEEP, Overrides, PaintProp, Pos, TextDoc, Transform, hex};
use std::collections::HashMap;

/// Things that are drawn in one frame, and points of their outlines: beyond that a file is not drawn on.
const MOST: usize = 100_000;
const MOST_POINTS: usize = 2_000_000;
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Add,
}
impl Blend {
    pub(crate) fn of(n: i64) -> Blend {
        use Blend::*;
        [Normal, Multiply, Screen, Overlay, Darken, Lighten, ColorDodge, ColorBurn, HardLight, SoftLight, Difference, Exclusion, Hue, Saturation, Color, Luminosity, Add]
            .get(usize::try_from(n).unwrap_or(0))
            .copied()
            .unwrap_or_default()
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MaskMode {
    Add,
    Subtract,
    Intersect,
    Lighten,
    Darken,
    Difference,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MatteMode {
    Alpha,
    AlphaInverted,
    Luma,
    LumaInverted,
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Stop {
    pub at: f64,
    /// Straight.
    pub color: [f64; 4],
}
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Color([f64; 4]),
    /// In the space of `Pen::m`. Radial: from the centre `from` (its focus) to a circle through `to`.
    Gradient { radial: bool, from: [f64; 2], to: [f64; 2], focus: [f64; 2], stops: Vec<Stop>, alpha: f64 },
}
#[derive(Clone, Debug, PartialEq)]
pub struct Pen {
    pub width: f64,
    /// 1 butt, 2 round, 3 square; 1 miter, 2 round, 3 bevel.
    pub cap: u8,
    pub join: u8,
    pub miter: f64,
    pub dash: Vec<f64>,
    pub phase: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct TextDraw {
    pub doc: TextDoc,
    pub family: String,
    pub style: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    /// Outlines in the space of `m`, which the pen and gradients are in too.
    Fill { paths: Vec<Path>, even_odd: bool, paint: Paint, m: Mat, blend: Blend },
    Stroke { paths: Vec<Path>, pen: Pen, paint: Paint, m: Mat, blend: Blend },
    Text { text: Box<TextDraw>, m: Mat },
    /// The picture of an asset, at its own size in the space of `m`.
    Image { id: String, m: Mat, size: [f64; 2] },
    /// Put together first, then laid over what is there.
    Group(Box<Group>),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub opacity: f64,
    pub blend: Blend,
    /// Nothing is seen outside of it.
    pub clip: Option<Path>,
    /// In order: how it joins those before it, inverted, opacity, outlines.
    pub masks: Vec<(MaskMode, bool, f64, Vec<Path>)>,
    pub matte: Option<(MatteMode, Vec<Draw>)>,
    pub items: Vec<Draw>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub items: Vec<Draw>,
    /// It is more than is drawn in one frame: some of it is missing.
    pub cut: bool,
}
struct Build<'a> {
    a: &'a Animation,
    over: &'a Overrides,
    left: usize,
    points: usize,
    cut: bool,
}
pub(super) fn matrix(t: &Transform, at: f64, turn: bool) -> Mat {
    let a = t.anchor.xy(at);
    let s = t.scale.xy(at);
    let (p, heading) = match &t.pos {
        Pos::One(p) => (p.xy(at), if turn { p.heading(at) } else { 0.0 }),
        Pos::Split(x, y) => {
            let of = |at: f64| [x.num(at), y.num(at)];
            let (p, q, r) = (of(at), of(at - 0.005), of(at + 0.005));
            let d = [r[0] - q[0], r[1] - q[1]];
            (p, if turn && d != [0.0; 2] { d[1].atan2(d[0]).to_degrees() } else { 0.0 })
        }
    };
    let mut m = Mat::moved(-a[0], -a[1]).then(&Mat::scaled(s[0] / 100.0, s[1] / 100.0));
    let k = t.skew.num(at);
    if k != 0.0 {
        let axis = t.skew_axis.num(at);
        let skew = Mat([1.0, 0.0, (-k).to_radians().tan(), 1.0, 0.0, 0.0]);
        m = m.then(&Mat::turned(-axis)).then(&skew).then(&Mat::turned(axis))
    }
    m.then(&Mat::turned(t.turn.num(at) + heading)).then(&Mat::moved(p[0], p[1]))
}
fn share(p: &Prop, at: f64) -> f64 {
    (p.num(at) / 100.0).clamp(0.0, 1.0)
}
/// A part of the shapes of a layer that has been put together.
#[derive(Clone)]
enum Made {
    Style { style: usize, leaves: Vec<usize>, m: Mat },
    Group { opacity: f64, items: Vec<Made> },
    /// Once more, elsewhere.
    Again { m: Mat, opacity: f64, items: Vec<Made> },
}
struct Leaf {
    path: Vec<Path>,
    /// From its own space into that of the layer.
    m: Mat,
}
struct Shapes<'a> {
    leaves: Vec<Leaf>,
    styles: Vec<&'a Item>,
}
impl Build<'_> {
    fn spend(&mut self, n: usize) -> bool {
        if self.left < n {
            (self.left, self.cut) = (0, true);
            return false;
        }
        self.left -= n;
        true
    }
    fn colour(&self, id: Option<&str>, c: [f64; 4]) -> [f64; 4] {
        match id.and_then(|i| self.over.get(i)).and_then(|v| hex(v)) {
            Some(n) => [n[0], n[1], n[2], c[3]],
            None => c,
        }
    }
    // -------------------------------------------------------------- layers
    fn layers(&mut self, list: &[Layer], at: f64, base: &Mat, deep: usize) -> Vec<Draw> {
        let mut out = vec![];
        let by: HashMap<i64, usize> = list.iter().enumerate().map(|(i, l)| (l.ind, i)).collect();
        // the first of the list lies on top
        for i in (0..list.len()).rev() {
            let l = &list[i];
            if l.is_matte || l.hidden {
                continue;
            }
            if !self.spend(1) {
                return out;
            }
            if let Some(mut g) = self.layer(list, &by, i, at, base, deep) {
                if let Some(mode) = l.matte {
                    let source = match l.matte_by {
                        Some(n) => by.get(&n).copied(),
                        None => i.checked_sub(1),
                    };
                    let m = source.filter(|s| *s != i).and_then(|s| self.layer(list, &by, s, at, base, deep));
                    g.matte = Some((mode, m.map(|g| vec![Draw::Group(Box::new(g))]).unwrap_or_default()))
                }
                // (what is plain is not put together first)
                let plain = g.opacity >= 1.0 && g.blend == Blend::Normal && g.clip.is_none() && g.masks.is_empty() && g.matte.is_none();
                if plain { out.extend(g.items) } else { out.push(Draw::Group(Box::new(g))) }
            }
        }
        out
    }
    fn place(&self, list: &[Layer], by: &HashMap<i64, usize>, i: usize, at: f64) -> Mat {
        let mut m = matrix(&list[i].t, at, list[i].turn);
        let mut next = list[i].parent.and_then(|p| by.get(&p).copied());
        // (a circle of parents ends)
        for _ in 0..256 {
            let Some(k) = next else { break };
            m = m.then(&matrix(&list[k].t, at, list[k].turn));
            next = list[k].parent.and_then(|p| by.get(&p).copied())
        }
        m
    }
    /// One layer, its masks, its opacity. None: it is not there now.
    fn layer(&mut self, list: &[Layer], by: &HashMap<i64, usize>, i: usize, at: f64, base: &Mat, deep: usize) -> Option<Group> {
        let l = &list[i];
        if at < l.from || at >= l.to {
            return None;
        }
        let m = self.place(list, by, i, at).then(base);
        if !m.finite() {
            return None;
        }
        let mut g = Group { opacity: share(&l.t.opacity, at), blend: l.blend, ..Default::default() };
        if g.opacity <= 0.0 {
            return Some(Group { items: vec![], ..g });
        }
        g.items = match &l.kind {
            LayerKind::Nothing => vec![],
            LayerKind::Comp { id, w, h, remap } => {
                let a = self.a;
                let inner = a.comps.get(id)?;
                if deep >= MAX_DEEP {
                    self.cut = true;
                    return None;
                }
                let t = match remap {
                    Some(p) => p.num(at) * a.rate,
                    None => (at - l.start) / l.stretch,
                };
                g.clip = Some(Path::rect([w / 2.0, h / 2.0], [*w, *h], 0.0).through(&m));
                self.layers(inner, t, &m, deep + 1)
            }
            LayerKind::Solid { w, h, color } => {
                let c = self.colour(Some(&format!("color:{}", l.name)), *color);
                vec![Draw::Fill { paths: vec![Path::rect([w / 2.0, h / 2.0], [*w, *h], 0.0)], even_odd: false, paint: Paint::Color(c), m, blend: Blend::Normal }]
            }
            LayerKind::Image { id } => {
                let i = self.a.images.get(id)?;
                vec![Draw::Image { id: id.clone(), m, size: [i.w, i.h] }]
            }
            LayerKind::Shapes(items) => self.shapes(items, at, &m),
            LayerKind::Text(docs) => self.text(l, docs, at, &m),
        };
        for k in &l.masks {
            let paths: Vec<Path> = k.path.at(at).iter().map(|p| p.through(&m)).collect();
            g.masks.push((k.mode, k.inverted, share(&k.opacity, at), paths))
        }
        Some(g)
    }
    // -------------------------------------------------------------- text
    fn text(&mut self, l: &Layer, docs: &[(f64, TextDoc)], at: f64, m: &Mat) -> Vec<Draw> {
        let Some((_, d)) = docs.iter().rev().find(|d| d.0 <= at).or(docs.first()) else { return vec![] };
        let mut doc = d.clone();
        if let Some(t) = self.over.get(&format!("text:{}", l.name)) {
            doc.text = t.chars().take(20_000).collect()
        }
        if let Some(c) = doc.fill {
            doc.fill = Some(self.colour(Some(&format!("color:{}", l.name)), c))
        }
        let font = self.a.fonts.get(&doc.font).cloned().unwrap_or_default();
        // letters that the file brings along, when it has all of them
        let glyph = |c: char| self.a.chars.get(&(font.family.clone(), c.to_string()));
        let known = !self.a.chars.is_empty() && doc.size_box.is_none() && doc.text.chars().all(|c| c == '\n' || c == ' ' || glyph(c).is_some());
        if !known {
            return vec![Draw::Text { text: Box::new(TextDraw { doc, family: font.family, style: font.style }), m: *m }];
        }
        let k = doc.size / 100.0;
        let mut out = vec![];
        for (n, line) in doc.text.split('\n').enumerate() {
            let wide = |c: char| glyph(c).map_or(25.0, |g| g.width) * k + doc.tracking / 1000.0 * doc.size;
            let all: f64 = line.chars().map(wide).sum();
            let mut x = match doc.justify {
                1 => -all,
                2 => -all / 2.0,
                _ => 0.0,
            };
            for c in line.chars() {
                if let Some(g) = glyph(c) {
                    let place = Mat::scaled(k, k).then(&Mat::moved(x, n as f64 * doc.line - doc.shift)).then(m);
                    let mut paths = vec![];
                    outlines(&g.shapes, &Mat::ONE, &mut paths);
                    if !self.spend(1) {
                        return out;
                    }
                    if let Some(c) = doc.fill {
                        out.push(Draw::Fill { paths: paths.clone(), even_odd: false, paint: Paint::Color(c), m: place, blend: Blend::Normal })
                    }
                    if let Some((c, w)) = doc.stroke {
                        let s = Draw::Stroke { paths, pen: Pen { width: w / k.max(1e-6), cap: 1, join: 1, miter: 4.0, dash: vec![], phase: 0.0 }, paint: Paint::Color(c), m: place, blend: Blend::Normal };
                        if doc.stroke_over { out.push(s) } else { out.insert(out.len().saturating_sub(doc.fill.is_some() as usize), s) }
                    }
                }
                x += wide(c)
            }
        }
        out
    }
    // -------------------------------------------------------------- shapes
    fn shapes(&mut self, items: &[Item], at: f64, m: &Mat) -> Vec<Draw> {
        let mut s = Shapes { leaves: vec![], styles: vec![] };
        let (_, made) = self.scope(items, at, &Mat::ONE, &mut s);
        let mut out = vec![];
        self.drawn(&made, &s, at, m, &mut out, 0);
        out
    }
    /// A list of shapes and what is said of them: the leaves that those outside can style too, and what is drawn, the first on top.
    fn scope<'a>(&mut self, items: &'a [Item], at: f64, m: &Mat, s: &mut Shapes<'a>) -> (Vec<usize>, Vec<Made>) {
        let (mut leaves, mut made): (Vec<usize>, Vec<Made>) = (vec![], vec![]);
        for i in items {
            if !self.spend(1) {
                break;
            }
            let mut leaf = |p: Vec<Path>, back: bool| {
                self.points += p.iter().map(|p| p.nodes.len()).sum::<usize>();
                let path = if back { p.iter().map(Path::reversed).collect() } else { p };
                s.leaves.push(Leaf { path, m: *m });
                leaves.push(s.leaves.len() - 1)
            };
            match i {
                Item::Ellipse { p, s, back } => leaf(vec![Path::ellipse(p.xy(at), s.xy(at))], *back),
                Item::Rect { p, s, r, back } => leaf(vec![Path::rect(p.xy(at), s.xy(at), r.num(at))], *back),
                Item::Path { p, back } => leaf(p.at(at), *back),
                Item::Star { p, or, os, r, pt, ir, is, star, back } => {
                    leaf(vec![Path::star(p.xy(at), pt.num(at), r.num(at), or.num(at), os.num(at), ir.num(at), is.num(at), *star)], *back)
                }
                Item::Group(items, t) => {
                    let (own, opacity) = match t {
                        Some(t) => (matrix(t, at, false).then(m), share(&t.opacity, at)),
                        None => (*m, 1.0),
                    };
                    let (l, g) = self.scope(items, at, &own, s);
                    leaves.extend(l);
                    if !g.is_empty() && opacity > 0.0 {
                        made.push(Made::Group { opacity, items: g })
                    }
                }
                Item::Fill { .. } | Item::Stroke { .. } => {
                    s.styles.push(i);
                    made.push(Made::Style { style: s.styles.len() - 1, leaves: leaves.clone(), m: *m })
                }
                Item::Trim { s: a, e, o, one_after_other } => self.trim(s, &leaves, [a.num(at), e.num(at), o.num(at)], *one_after_other),
                Item::Round(r) => {
                    let r = r.num(at);
                    leaves.iter().for_each(|l| s.leaves[*l].path.iter_mut().for_each(|p| *p = p.rounded(r)))
                }
                Item::Pucker(a) => {
                    let a = a.num(at);
                    leaves.iter().for_each(|l| s.leaves[*l].path.iter_mut().for_each(|p| *p = p.puckered(a)))
                }
                Item::Repeat { n, offset, below, t } => {
                    let (n, offset) = (n.num(at).ceil().clamp(0.0, 10_000.0) as usize, offset.num(at));
                    let Some(back) = m.back() else { continue };
                    let mut all = vec![];
                    for k in 0..n {
                        if !self.spend(made.len().max(1)) {
                            break;
                        }
                        let x = k as f64 + offset;
                        let u = if n > 1 { k as f64 / (n - 1) as f64 } else { 0.0 };
                        let (a, b) = (share(&t.opacity_from, at), share(&t.opacity_to, at));
                        let c = Made::Again { m: back.then(&repeated(t, at, x)).then(m), opacity: a + (b - a) * u, items: made.clone() };
                        // the first one lies at the bottom, or on top
                        if *below { all.push(c) } else { all.insert(0, c) }
                    }
                    made = all
                }
            }
        }
        if self.points > MOST_POINTS {
            (self.left, self.cut) = (0, true)
        }
        (leaves, made)
    }
    fn trim(&mut self, s: &mut Shapes, leaves: &[usize], [a, e, o]: [f64; 3], one_after_other: bool) {
        let turn = o / 360.0 - (o / 360.0).trunc();
        let share = |x: f64| (x / 100.0).clamp(0.0, 1.0);
        let (from, to) = (share(a.min(e)), share(a.max(e)));
        if from == to {
            leaves.iter().for_each(|l| s.leaves[*l].path.clear());
            return;
        }
        if to - from >= 1.0 {
            return;
        }
        let (from, to) = (from + turn, to + turn);
        if !one_after_other {
            for l in leaves {
                let p = std::mem::take(&mut s.leaves[*l].path);
                s.leaves[*l].path = p.iter().flat_map(|p| p.trimmed(from, to)).collect()
            }
            return;
        }
        // all of them as one line
        let all: f64 = leaves.iter().flat_map(|l| &s.leaves[*l].path).map(Path::length).sum();
        if all <= 0.0 {
            return;
        }
        let shift = from.floor();
        let (from, to) = (from - shift, to - shift);
        let parts: Vec<(f64, f64)> = if to > 1.0 { vec![(from, 1.0), (0.0, to - 1.0)] } else { vec![(from, to)] };
        let mut at = 0.0;
        for l in leaves {
            let old = std::mem::take(&mut s.leaves[*l].path);
            for p in old {
                let n = p.length() / all;
                for (a, b) in &parts {
                    let (x, y) = ((a - at).max(0.0), (b - at).min(n));
                    if n > 0.0 && y > x {
                        s.leaves[*l].path.extend(p.trimmed(x / n, y / n))
                    }
                }
                at += n
            }
        }
    }
    fn drawn(&mut self, made: &[Made], s: &Shapes, at: f64, m: &Mat, out: &mut Vec<Draw>, deep: usize) {
        if deep > 128 {
            self.cut = true;
            return;
        }
        // the first lies on top
        for x in made.iter().rev() {
            if !self.spend(1) {
                return;
            }
            match x {
                Made::Style { style, leaves, m: own } => {
                    if let Some(d) = self.style(s.styles[*style], s, leaves, at, own, m) {
                        out.push(d)
                    }
                }
                Made::Group { opacity, items } => {
                    let mut v = vec![];
                    self.drawn(items, s, at, m, &mut v, deep + 1);
                    put(out, v, *opacity)
                }
                Made::Again { m: own, opacity, items } => {
                    let mut v = vec![];
                    self.drawn(items, s, at, &own.then(m), &mut v, deep + 1);
                    put(out, v, *opacity)
                }
            }
        }
    }
    fn style(&mut self, i: &Item, s: &Shapes, leaves: &[usize], at: f64, own: &Mat, m: &Mat) -> Option<Draw> {
        // outlines in the space of the style
        let back = own.back()?;
        let mut paths = vec![];
        for l in leaves.iter().map(|l| &s.leaves[*l]) {
            let to = l.m.then(&back);
            self.points += l.path.iter().map(|p| p.nodes.len()).sum::<usize>();
            paths.extend(l.path.iter().filter(|p| !p.nodes.is_empty()).map(|p| if to == Mat::ONE { p.clone() } else { p.through(&to) }))
        }
        if self.points > MOST_POINTS {
            (self.left, self.cut) = (0, true);
            return None;
        }
        if paths.is_empty() {
            return None;
        }
        let m = own.then(m);
        match i {
            Item::Fill { paint, opacity, even_odd, blend } => Some(Draw::Fill { paths, even_odd: *even_odd, paint: self.paint(paint, share(opacity, at), at)?, m, blend: *blend }),
            Item::Stroke { paint, opacity, width, cap, join, miter, dash, blend } => {
                let width = width.num(at);
                if !(width > 0.0 && width < 1e6) {
                    return None;
                }
                let (mut lens, mut phase) = (vec![], 0.0);
                for (kind, v) in dash {
                    let v = v.num(at);
                    if *kind == 2 { phase = v } else { lens.push(v) }
                }
                if lens.iter().any(|x| *x < 0.0) || lens.iter().sum::<f64>() <= 1e-6 {
                    lens.clear()
                }
                let pen = Pen { width, cap: *cap, join: *join, miter: *miter, dash: lens, phase };
                Some(Draw::Stroke { paths, pen, paint: self.paint(paint, share(opacity, at), at)?, m, blend: *blend })
            }
            _ => None,
        }
    }
    fn paint(&self, p: &PaintProp, opacity: f64, at: f64) -> Option<Paint> {
        Some(match p {
            PaintProp::Color(c, unit, id) => {
                let c = self.colour(id.as_deref(), unit.read(&c.at(at)));
                Paint::Color([c[0], c[1], c[2], c[3] * opacity])
            }
            PaintProp::Gradient { radial, stops, n, s, e, h, a } => {
                let v = stops.at(at);
                let (from, to) = (s.xy(at), e.xy(at));
                let stops = gradient(&v, *n);
                if stops.is_empty() {
                    return None;
                }
                let d = [to[0] - from[0], to[1] - from[1]];
                let r = d[0].hypot(d[1]);
                // the focus: a share of the radius, at an angle to the line; at most 99 of 100 (as lottie-web, MIT, draws it: on the circle there would be
                // no cone)
                let (k, w) = ((h.num(at) / 100.0).clamp(-0.99, 0.99), d[1].atan2(d[0]) + a.num(at).to_radians());
                let focus = if *radial { [from[0] + w.cos() * k * r, from[1] + w.sin() * k * r] } else { from };
                Paint::Gradient { radial: *radial, from, to, focus, stops, alpha: opacity }
            }
        })
    }
}
/// A transform as often as that (also in part, and backwards).
fn repeated(t: &Transform, at: f64, x: f64) -> Mat {
    let (a, s, p) = (
        t.anchor.xy(at),
        t.scale.xy(at),
        match &t.pos {
            Pos::One(p) => p.xy(at),
            Pos::Split(u, v) => [u.num(at), v.num(at)],
        },
    );
    let pow = |s: f64| if s >= 0.0 { (s / 100.0).powf(x) } else { (s / 100.0).powi(x.round() as i32) };
    Mat::moved(-a[0], -a[1]).then(&Mat::scaled(pow(s[0]), pow(s[1]))).then(&Mat::turned(t.turn.num(at) * x)).then(&Mat::moved(a[0] + p[0] * x, a[1] + p[1] * x))
}
fn put(out: &mut Vec<Draw>, items: Vec<Draw>, opacity: f64) {
    if opacity <= 0.0 || items.is_empty() {
        return;
    }
    if opacity >= 1.0 {
        out.extend(items)
    } else {
        out.push(Draw::Group(Box::new(Group { opacity, items, ..Default::default() })))
    }
}
fn outlines(items: &[Item], m: &Mat, out: &mut Vec<Path>) {
    for i in items {
        match i {
            Item::Group(g, t) => {
                let own = t.as_ref().map_or(*m, |t| matrix(t, 0.0, false).then(m));
                outlines(g, &own, out)
            }
            Item::Path { p, .. } => out.extend(p.at(0.0).iter().map(|p| p.through(m))),
            Item::Rect { p, s, r, .. } => out.push(Path::rect(p.xy(0.0), s.xy(0.0), r.num(0.0)).through(m)),
            Item::Ellipse { p, s, .. } => out.push(Path::ellipse(p.xy(0.0), s.xy(0.0)).through(m)),
            _ => {}
        }
    }
}
/// "Gradient": `n` stops of (place, red, green, blue), then stops of (place, alpha), at places of their own. Each list is in the order of its places (a stop that a
/// file has out of order goes to its place; of those in one place the order of the file stays); colour and opacity are two gradients over one line, as players draw
/// them (the opacity as a mask of its own). Stops in one place are an edge: up to it what is seen goes to the first of them, from it on the last one holds (SVG 1.1,
/// 13.2.4: "the latter gradient stop controls the color value at the overlap point"), in colour and in opacity alike.
fn gradient(v: &[f64], n: usize) -> Vec<Stop> {
    let n = if n == 0 { v.len() / 4 } else { n.min(v.len() / 4) };
    let mut colors: Vec<(f64, [f64; 3])> = v[..n * 4].as_chunks::<4>().0.iter().map(|c| (c[0].clamp(0.0, 1.0), [c[1], c[2], c[3]].map(|x| x.clamp(0.0, 1.0)))).collect();
    let mut alphas: Vec<(f64, [f64; 1])> = v[n * 4..].as_chunks::<2>().0.iter().map(|c| (c[0].clamp(0.0, 1.0), [c[1].clamp(0.0, 1.0)])).collect();
    if colors.is_empty() {
        return vec![];
    }
    // (stable: stops in one place keep the order of the file)
    colors.sort_by(|a, b| a.0.total_cmp(&b.0));
    alphas.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Stop> = vec![];
    let mut at: Vec<f64> = colors.iter().map(|c| c.0).chain(alphas.iter().map(|a| a.0)).collect();
    at.sort_by(f64::total_cmp);
    at.dedup();
    for t in at {
        let both = |up_to: bool| {
            let c = side(&colors, t, up_to);
            let a = if alphas.is_empty() { 1.0 } else { side(&alphas, t, up_to)[0] };
            Stop { at: t, color: [c[0], c[1], c[2], a] }
        };
        let (before, from) = (both(true), both(false));
        if before.color != from.color {
            out.push(before)
        }
        out.push(from)
    }
    out
}
/// The value of stops in order of their places at `t`: as it comes up to `t` (`up_to`; the first of the stops there), or from `t` on (the last of them).
fn side<const N: usize>(l: &[(f64, [f64; N])], t: f64, up_to: bool) -> [f64; N] {
    // the first stop behind t, or (up to it) the first one at t
    let i = if up_to { l.partition_point(|c| c.0 < t) } else { l.partition_point(|c| c.0 <= t) };
    if up_to && l.get(i).is_some_and(|c| c.0 == t) {
        return l[i].1;
    }
    let (Some(a), Some(b)) = (i.checked_sub(1).map(|k| l[k]), l.get(i)) else { return l[i.min(l.len() - 1)].1 };
    if a.0 == t {
        return a.1;
    }
    let k = (t - a.0) / (b.0 - a.0).max(1e-12);
    std::array::from_fn(|c| a.1[c] + (b.1[c] - a.1[c]) * k)
}
impl Animation {
    /// What is drawn at a frame (counted from `from`).
    pub fn frame(&self, n: f64, over: &Overrides) -> Frame {
        let mut b = Build { a: self, over, left: MOST, points: 0, cut: false };
        let items = b.layers(&self.layers, self.from + n, &Mat::ONE, 0);
        Frame { items, cut: b.cut }
    }
}
