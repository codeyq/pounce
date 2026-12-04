//! Letters as bodies in space: where the layout puts them, through what their animation does to them, with a depth.
use super::glyphs::{Aff, Scene};
use super::layout::TextLayout;
use super::anim::{self, Anim, Phase, Unit};
use super::{Encoding, Placed, Style};
use crate::comp::shapes::flattened;
use crate::*;
use pn_three::solid::{Edge, Extrude, extrude};
use pn_three::{M34, Mesh};

/// A title that is of bodies.
pub(crate) fn is_body(p: &ParamSet) -> bool {
    // (one look at what is set: nothing is asked of a title that is flat)
    p.find("d3").is_some() && p.get(schemas::title(), schemas::tt::D3, Time::ZERO)[0] > 0.5
}
/// One letter in space (px of a 1080-line frame from its middle).
pub(crate) struct Body {
    pub mesh: Arc<Mesh>,
    pub place: M34,
    /// A swatch of its own.
    pub color: [f32; 4],
    pub alpha: f32,
    /// What of it is seen, as of flat letters: in px of a 1080-line frame from its middle, before the title is turned.
    pub cut: Option<Cut>,
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Cut {
    /// From, to, softness, axis (1 x, 2 y).
    pub wipe: [f32; 4],
    pub clip: [f32; 4],
}
/// The letters of a title at a moment.
pub(crate) struct Bodies {
    pub list: Vec<Body>,
    /// The box of the text.
    pub area: [f64; 4],
    /// Px of a 1080-line frame that a point is.
    pub point: f64,
    /// Letters without an outline (pictures) that are left out.
    pub missing: usize,
    /// Letters that are blurred as they come and go, which bodies are not.
    pub blurred: bool,
}
/// How a moment lies in the life of what shows the title.
#[derive(Copy, Clone)]
pub(crate) struct When {
    pub t: Time,
    pub tau: f64,
    pub dur: f64,
}
fn shape(lay: &TextLayout, cell: u32, size: f64, e: &Extrude) -> Option<Arc<Mesh>> {
    let id = lay.cells[cell as usize];
    let face = &lay.faces[id.face as usize];
    if face.is_color() {
        return None;
    }
    let text = format!("{} {} {cell} {} {e:?} {} {}", lay.cells_key, id.gid, size.to_bits(), face.skew, face.bold);
    let mesh = three::bodies::kept(hash64(text.as_bytes(), 0x6c65_7474), || {
        // a quarter of a px of a 1080-line frame is as round as is seen; large letters are seen nearer
        let tol = (0.12 / size).max(1e-6);
        let lines = flattened(&face.face.glyph_area(id.gid), tol);
        let skew = face.skew as f64;
        let put = |q: &[f64; 2]| {
            let (x, y) = (q[0] + skew * q[1], q[1]);
            // y up; on its side: (x, y) → (y, -x)
            let (x, y) = if id.turn { (y, -x) } else { (x, y) };
            [x * size, -y * size]
        };
        let lines = lines.iter().map(|l| pn_three::outline::cleaned(&l.pts.iter().map(put).collect::<Vec<_>>(), 1e-3 * size.min(1.0))).collect();
        Mesh::new(extrude(lines, e))
    });
    (!mesh.is_empty()).then_some(mesh)
}
pub(crate) fn extrusion(p: &ParamSet, t: Time) -> Extrude {
    let s = schemas::title();
    let f = |i: usize| p.get(s, i, t)[0] as f64;
    use schemas::tt::*;
    Extrude {
        depth: f(D3_DEPTH),
        bevel: f(D3_BEVEL),
        edge: [Edge::Flat, Edge::Round, Edge::Hollow, Edge::Step][(f(D3_EDGE) as usize).min(3)],
        both: f(D3_BOTH) > 0.5,
    }
}
/// `w`, `h`: the frame, px.
pub(crate) fn bodies(p: &ParamSet, when: When, w: u32, h: u32) -> Bodies {
    let (st, lay) = Style::laid_out(p, when.t, w, h, true);
    let px = h as f64 / 1080.0;
    let mut out = Bodies { list: vec![], area: [0.0; 4], point: 1.0, missing: 0, blurred: false };
    if lay.lines.is_empty() {
        return out;
    }
    let phase = anim::phase(when.tau, when.dur, st.a_in, st.d_in as f64, st.a_out, st.d_out as f64);
    let (li, lo) = anim::lengths(when.dur, st.a_in, st.d_in as f64, st.a_out, st.d_out as f64);
    let roll = (st.roll != 0 && when.dur > 0.0).then_some(super::Roll { tau: when.tau, dur: when.dur, frame: 0.0 });
    let pl = Placed::new(&st, &lay, w, h, roll);
    let path = if lay.vertical { None } else { super::path::Along::of(p, when.t, w, h, st.anchor[0]) };
    let enc = Encoding::new(space("rec709"), 100.0, 100.0);
    let a_now = match phase {
        Phase::Hold => Anim::None,
        Phase::In(_) => st.a_in,
        Phase::Out(_) => st.a_out,
    };
    // what fades as a whole
    let fade = if a_now.whole(st.tune.unit) { anim::box_xf(Anim::Fade, phase).alpha } else { 1.0 };
    let now = super::glyphs::Moment { phase: anim::text_progress(a_now, st.boxed.is_some(), phase), tau: when.tau, dur: when.dur, stands: [when.tau - li, when.dur - lo - when.tau] };
    let scene = Scene { st: &st, lay: &lay, pl: &pl, params: p, t: when.t, now, words: None, enc: &enc, w, h, margin: 0.0, path: path.as_ref(), deco: anim::DECOR_REST };
    let unit = st.tune.unit.unwrap_or(Unit::Char);
    let count = match unit {
        Unit::Block => 1,
        Unit::Line => lay.lines.len() as u32,
        Unit::Word => lay.words.len() as u32,
        Unit::Char => lay.visible,
    };
    let letters = scene.letters(count);
    let e = extrusion(p, when.t);
    let at = |v: [f32; 2]| [(v[0] as f64 - w as f64 * 0.5) / px, (v[1] as f64 - h as f64 * 0.5) / px];
    let b = pl.letters(&lay);
    let (p0, p1) = (at([b[0], b[1]]), at([b[2], b[3]]));
    out.area = [p0[0], p0[1], p1[0], p1[1]];
    let size = pl.kk as f64 / px;
    out.point = pl.k as f64 / px;
    for g in &lay.glyphs {
        let ch = &lay.chars[g.ch as usize];
        let ln = &lay.lines[ch.line as usize];
        let mut k = scene.motion(ch, ln, &letters);
        if let Some(pa) = &path {
            let (x, y) = (pl.along(&lay, (ch.x0 + ch.x1) * 0.5), pl.line_y(&lay, ln.para, ln.baseline));
            let first = &lay.lines[0];
            let beside = y - pl.line_y(&lay, first.para, first.baseline);
            let Some((q, turn)) = pa.at(pa.from + x - (pl.ox + pl.tw * st.anchor[0])) else { continue };
            let (s, c) = turn.sin_cos();
            k.m = Aff::about([x, y], 1.0, 1.0, turn, [q[0] - s * beside - x, q[1] + c * beside - y]).after(&k.m)
        }
        let alpha = k.alpha * ln.alpha * fade;
        if alpha <= 0.0 {
            continue;
        }
        out.blurred |= k.blur > 0.0;
        // a wipe and a mask, where a flat letter would have them
        let on = |v: f32, y: bool| (v as f64 - if y { h } else { w } as f64 * 0.5) / px;
        let (wx, wy) = (|v: f32| on(v, false), |v: f32| on(v, true));
        let cut = (k.wipe.is_some() || k.clip != super::glyphs::ALL).then(|| {
            let wipe = k.wipe.map_or([0.0; 4], |x| {
                let y = x[3] > 1.5;
                [on(x[0], y) as f32, on(x[1], y) as f32, (x[2] as f64 / px) as f32, x[3]]
            });
            let c = k.clip;
            let far = |v: f32, f: &dyn Fn(f32) -> f64| if v.abs() >= 1e5 { v } else { f(v) as f32 };
            Cut { wipe, clip: [far(c[0], &wx), far(c[1], &wy), far(c[2], &wx), far(c[3], &wy)] }
        });
        let (cell, origin) = match k.swap {
            0 => (g.cell, pl.glyph(&lay, g)),
            s => scene.other(s, ch, ln, g),
        };
        let Some(mesh) = shape(&lay, cell, size, &e) else {
            let id = lay.cells[cell as usize];
            out.missing += lay.faces[id.face as usize].is_color() as usize;
            continue;
        };
        let m = k.m.0.map(f64::from);
        let o = at(k.m.at(origin));
        let deep = (m[0] * m[3] - m[1] * m[2]).abs().sqrt();
        let mut place = M34([[m[0], m[2], 0.0, o[0]], [m[1], m[3], 0.0, o[1]], [0.0, 0.0, deep, 0.0]]);
        // each by itself, about the middle of what is animated together
        if !letters.is_empty() {
            let half = ((ln.x1 - ln.x0) * 0.5).max(1e-3);
            let c = (((ch.x0 + ch.x1) * 0.5 - (ln.x0 + ln.x1) * 0.5).abs() / half).min(1.0);
            let l = letters[(scene.who(unit, ch, c).i as usize).min(letters.len() - 1)];
            if l.turn != [0.0; 2] || l.away != 0.0 {
                let mid = at(k.m.at(scene.middle(unit, ch, ln)));
                let mid = [mid[0], mid[1], e.depth * 0.5 * deep];
                let em = (ln.size * pl.kk) as f64 / px;
                let turned = M34::faced([l.turn[0] as f64, l.turn[1] as f64, 0.0]);
                place = M34::moved([mid[0], mid[1], mid[2] + l.away as f64 * em]).mul(&turned).mul(&M34::moved(mid.map(|v| -v))).mul(&place)
            }
        }
        let own = (ch.look as usize).checked_sub(1).and_then(|i| st.spec.runs.looks.get(i)).and_then(|r| r.color);
        out.list.push(Body { mesh, place, color: own.unwrap_or(st.color), alpha, cut })
    }
    out
}
/// Moments at which letters are where, for a title that moves.
pub(crate) fn moves(p: &ParamSet) -> bool {
    p.any_animated() || ["anim_in", "anim_out", "roll", "anim_hold"].iter().any(|i| p.float(schemas::title(), i, Time::ZERO) > 0.5)
}
