//! What is behind a picture that leaves a part of the frame empty (upright footage in a wide frame, and the other way round): the picture itself, as
//! large as the frame and blurred or not, the picture turned over at its edges, or a colour.
use super::*;
use crate::plan::geometry;
use pn_model::schemas::cv;

static M: Module = Module::new("fx.fill", &[include_str!("fill.metal")]);
pub(super) static WARM: &Module = &M;

const BLURRED: i32 = 0;
const SCALED: i32 = 1;
const MIRRORED: i32 = 2;

/// Size of the source of a layer, in its pixels.
pub(super) fn source_size(plan: &Plan, l: &Layer) -> (f64, f64) {
    match &l.content {
        Content::Frame { .. } => l.media.as_ref().and_then(|m| m.info.video.get(l.clip.stream as usize).or(m.info.video.first())).filter(|v| v.width > 0 && v.height > 0).map_or((plan.seq.width as f64, plan.seq.height as f64), |v| (v.width as f64, v.height as f64)),
        Content::Nested(p) => (p.seq.width as f64, p.seq.height as f64),
        Content::Offline => (16.0, 9.0),
        _ => (plan.seq.width as f64, plan.seq.height as f64),
    }
}
/// A rectangle inside of what a convex quad leaves of the picture (0..1 both ways).
fn inside(quad: [[f64; 2]; 4]) -> [f64; 4] {
    let turn = (0..4).map(|i| quad[i][0] * quad[(i + 1) % 4][1] - quad[(i + 1) % 4][0] * quad[i][1]).sum::<f64>().signum();
    // how far a point is inside of side `i`
    let depth = |p: [f64; 2], i: usize| {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) * turn
    };
    let mut part: Vec<[f64; 2]> = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for i in 0..4 {
        let was = std::mem::take(&mut part);
        for (k, p) in was.iter().enumerate() {
            let q = was[(k + 1) % was.len()];
            let (a, b) = (depth(*p, i), depth(q, i));
            if a >= 0.0 {
                part.push(*p)
            }
            if (a >= 0.0) != (b >= 0.0) {
                let t = a / (a - b);
                part.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t])
            }
        }
    }
    if part.len() < 3 {
        return [0.0; 4];
    }
    let mid = [0, 1].map(|c| part.iter().map(|p| p[c]).sum::<f64>() / part.len() as f64);
    let half = [0, 1].map(|c| part.iter().map(|p| (p[c] - mid[c]).abs()).fold(0.0, f64::max));
    let at = |k: f64| [mid[0] - k * half[0], mid[1] - k * half[1], mid[0] + k * half[0], mid[1] + k * half[1]];
    let fits = |r: [f64; 4]| {
        let ins = |p: [f64; 2]| p.iter().all(|v| (-1e-9..=1.0 + 1e-9).contains(v)) && (0..4).all(|i| depth(p, i) >= -1e-9);
        ins([r[0], r[1]]) && ins([r[2], r[1]]) && ins([r[2], r[3]]) && ins([r[0], r[3]])
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    if fits(at(1.0)) {
        lo = 1.0
    }
    for _ in 0..30 {
        let m = (lo + hi) * 0.5;
        if fits(at(m)) { lo = m } else { hi = m }
    }
    at(lo)
}
/// Where the picture lies: where it is in the frame, and what is seen of it (uv).
fn lies(plan: &Plan, l: &Layer, w: u32, h: u32) -> (crate::plan::Geometry, [f64; 4]) {
    let (s, lt) = (schemas::clip_video(), l.local_t);
    let (sw, sh) = source_size(plan, l);
    let g = geometry(&l.clip, lt, sw, sh, &plan.seq, w, h);
    let mut seen = [0.0, 0.0, 1.0, 1.0];
    let crop = l.clip.video.get(s, cv::CROP, lt).map(f64::from);
    let soft = l.clip.video.f(s, cv::CROP_SOFT, lt) as f64;
    if crop != [0.0; 4] || soft > 0.0 {
        // pixels of the timeline of the picture before its transform (`Setup::place`)
        let mut fit = Clip::default();
        let _ = fit.video.set_f(s, "fit", plan.seq.scaling_of(&l.clip, lt) as f32);
        let (fw, fh) = geometry(&fit, Time::ZERO, sw, sh, &plan.seq, plan.seq.width, plan.seq.height).size;
        // (every side is as soft, cropped or not)
        let cut = [crop[0], crop[2], crop[1], crop[3]].map(|c| c + soft);
        if l.clip.video.b(s, cv::CROP_STAYS, lt) {
            // the part of the frame where the uncropped picture lay: of the moved one what is in it
            let (tw, th) = (plan.seq.width as f64, plan.seq.height as f64);
            let (kx, ky, x, y) = (w as f64 / tw, h as f64 / th, (tw - fw) * 0.5, (th - fh) * 0.5);
            let (x0, y0, x1, y1) = ((x + cut[0]) * kx, (y + cut[1]) * ky, (x + fw - cut[2]) * kx, (y + fh - cut[3]) * ky);
            seen = inside([[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|p| {
                let v = g.inv.apply([p[0], p[1], 1.0]);
                [v[0] / v[2], v[1] / v[2]]
            }))
        } else {
            seen = [cut[0] / fw, cut[1] / fh, 1.0 - cut[2] / fw, 1.0 - cut[3] / fh]
        }
    }
    (g, seen)
}
/// The part of the frame that a picture takes (0 to 1): where it lies, without what is cropped off and what is outside. What masks and keys leave of it is not asked.
pub fn covered(plan: &Plan, l: &Layer) -> f64 {
    let (w, h) = (plan.opts.w as f64, plan.opts.h as f64);
    let (g, seen) = lies(plan, l, plan.opts.w, plan.opts.h);
    if seen[0] >= seen[2] || seen[1] >= seen[3] {
        return 0.0;
    }
    let m = g.inv.inverse();
    let at = |u: f64, v: f64| Some(m.apply([u, v, 1.0])).filter(|p| p[2] > 1e-6).map(|p| [p[0] / p[2], p[1] / p[2]]);
    let corners: Option<Vec<[f64; 2]>> = [(seen[0], seen[1]), (seen[2], seen[1]), (seen[2], seen[3]), (seen[0], seen[3])].into_iter().map(|(u, v)| at(u, v)).collect();
    // (a picture that goes past the camera: the box that it is seen in)
    let mut part = corners.unwrap_or_else(|| vec![[g.bounds[0], g.bounds[1]], [g.bounds[2], g.bounds[1]], [g.bounds[2], g.bounds[3]], [g.bounds[0], g.bounds[3]]]);
    for (axis, edge, side) in [(0, 0.0, 1.0), (0, w, -1.0), (1, 0.0, 1.0), (1, h, -1.0)] {
        let d = |p: &[f64; 2]| (p[axis] - edge) * side;
        let all = std::mem::take(&mut part);
        for (i, a) in all.iter().enumerate() {
            let b = &all[(i + 1) % all.len()];
            if d(a) >= 0.0 {
                part.push(*a)
            }
            if (d(a) < 0.0) != (d(b) < 0.0) {
                let k = d(a) / (d(a) - d(b));
                part.push([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k])
            }
        }
    }
    let n = part.len();
    let twice: f64 = (0..n).map(|i| part[i][0] * part[(i + 1) % n][1] - part[(i + 1) % n][0] * part[i][1]).sum();
    (twice.abs() / 2.0 / (w * h)).min(1.0)
}
pub(crate) fn background(c: &mut Ctx, l: &Layer, p: &P, t: &Tex) -> Result<Tex> {
    let (w, h) = (t.width(), t.height());
    let mode = p.i("mode");
    if !matches!(mode, BLURRED | SCALED | MIRRORED) {
        let b = solid(c, c.code_color(p.v("color")))?;
        return c.pass(&M, "fl_under").ins(&[t, &b]).u(&[[1.0, 0.0, 0.0, 0.0]]).like(t);
    }
    let (g, seen) = lies(c.env.plan, l, w, h);
    let (inv, size) = (g.inv, g.size);
    let part = [(seen[2] - seen[0]) * size.0, (seen[3] - seen[1]) * size.1];
    if part.iter().any(|v| *v < 2.0) || !inv.0.iter().all(|v| v.is_finite()) {
        return Ok(t.clone());
    }
    let fwd = inv.inverse();
    // as large as it must be to leave nothing empty
    let k = (w as f64 / part[0]).max(h as f64 / part[1]) * p.f("zoom").max(1.0) as f64;
    let rows = |m: &Mat3| std::array::from_fn::<_, 3, _>(|r| [m.0[r * 3] as f32, m.0[r * 3 + 1] as f32, m.0[r * 3 + 2] as f32, 0.0]);
    let (a, b) = (rows(&inv), rows(&fwd));
    // pixels at its edges are partly empty, where they do not lie between those of the frame
    let between = seen == [0.0, 0.0, 1.0, 1.0] && g.bounds.iter().all(|v| (v - v.round()).abs() < 0.01);
    let edge = |px: f64| if between { 0.5 / px } else { 1.5 / px };
    let u = [
        a[0], a[1], a[2], b[0], b[1], b[2],
        seen.map(|v| v as f32),
        [((seen[0] + seen[2]) * 0.5) as f32, ((seen[1] + seen[3]) * 0.5) as f32, (1.0 / (k * size.0)) as f32, (1.0 / (k * size.1)) as f32],
        [edge(size.0) as f32, edge(size.1) as f32, 0.0, 0.0],
    ];
    let mut back = c.pass(&M, "fl_spread").modes(&[(mode == MIRRORED) as i32]).ins(&[t]).u(&u).like(t)?;
    if mode == BLURRED {
        let s = p.f("blur") * c.px * 0.5;
        back = blur::gaussian(c, &back, s, s)?
    }
    c.pass(&M, "fl_under").ins(&[t, &back]).u(&[[p.pct("brightness"), (mode == BLURRED) as u8 as f32, 0.0, 0.0]]).like(t)
}
