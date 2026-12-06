//! Places of a photograph that were repaired (`retouch`): each is laid from where its spot says (`pn_vision::heal`), in full detail at any size of the picture, one
//! after the other, so that a later one can take from what an earlier one made. Nothing is searched for here: that was done when the spot was set.
use super::*;
use pn_vision::heal::{How, Spot, spots};

static M: Module = Module::new("fx.retouch", &[include_str!("retouch.metal")]);

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct RtU {
    photo: [[f32; 4]; 2],
    at: [f32; 4],
    spot: [f32; 4],
    from: [f32; 4],
    area: [f32; 4],
    grid: [f32; 4],
}
/// A spot with the cells of its patchwork, read once.
struct Ready {
    spot: Spot,
    ways: Vec<[i32; 2]>,
    /// How much lighter every cell is than where it comes from (powers of e); one: nowhere.
    light: Vec<[f32; 4]>,
    /// What its patchwork covers: left, top, right, bottom in shares of the photo.
    covers: [f32; 4],
}
fn read(text: &str) -> Arc<Vec<Ready>> {
    static LAST: Mutex<Vec<(u64, Arc<Vec<Ready>>)>> = Mutex::new(vec![]);
    let key = hash64(text.as_bytes(), text.len() as u64);
    if let Some(v) = LAST.lock().iter().find(|x| x.0 == key).map(|x| x.1.clone()) {
        return v;
    }
    let of = |spot: Spot| {
        let (mut ways, mut light, mut covers) = (vec![], vec![], [1.0f32, 1.0, 0.0, 0.0]);
        if let Some(p) = &spot.patches {
            let v = p.ways();
            for (i, _) in v.iter().enumerate().filter(|x| x.1.is_some()) {
                let (x, y) = ((i as u32 % p.w) as f32, (i as u32 / p.w) as f32);
                let at = |k: usize, c: f32, n: u32| p.area[k] + (p.area[k + 2] - p.area[k]) * c / n as f32;
                covers = [covers[0].min(at(0, x - 1.0, p.w)), covers[1].min(at(1, y - 1.0, p.h)), covers[2].max(at(0, x + 2.0, p.w)), covers[3].max(at(1, y + 2.0, p.h))]
            }
            light = p.light().into_iter().map(|c| [c[0], c[1], c[2], 0.0]).collect();
            ways = v.into_iter().map(|w| w.map_or([i32::MIN; 2], |w| w.map(i32::from))).collect()
        }
        Ready { spot, ways, light, covers }
    };
    let v: Arc<Vec<Ready>> = Arc::new(spots(text).into_iter().filter(|s| !s.off && s.amount > 0.0).map(of).collect());
    let mut last = LAST.lock();
    last.insert(0, (key, v.clone()));
    last.truncate(16);
    v
}
pub(super) fn run(c: &mut Ctx, l: &Layer, p: &P, t: &Tex) -> Result<Tex> {
    let list = read(p.text("spots"));
    if list.is_empty() {
        return Ok(t.clone());
    }
    let (sw, sh) = fill::source_size(c.env.plan, l);
    let aspect = (sw / sh.max(1.0)) as f32;
    let to = onto_frame(c.env, l);
    // (a photo has no perspective of its own in its frame: three places say how it lies)
    let o = to([0.0, 0.0]);
    let side = |q: [f32; 2], k: f32| { let a = to(q); [(a[0] - o[0]) / k, (a[1] - o[1]) / k] };
    let (x, y) = (side([1.0, 0.0], aspect), side([0.0, 1.0], 1.0));
    let det = x[0] * y[1] - y[0] * x[1];
    if det.abs() < 1e-9 {
        return Ok(t.clone());
    }
    let photo = [[y[1] / det, -y[0] / det, (y[0] * o[1] - y[1] * o[0]) / det, 0.0], [-x[1] / det, x[0] / det, (x[1] * o[0] - x[0] * o[1]) / det, 0.0]];
    let px = y[0].hypot(y[1]);
    let way = |d: [f32; 2]| [d[0] * aspect * x[0] + d[1] * y[0], d[0] * aspect * x[1] + d[1] * y[1]];
    let (w, h) = (t.width() as f32, t.height() as f32);
    let out = c.pass(&M, "rt_copy").ins(&[t]).like(t)?;
    for r in list.iter() {
        let s = &r.spot;
        let has = s.patches.is_some() && s.how == How::Remove;
        if s.how != How::RedEye && !has && s.from.is_none() {
            continue;
        }
        // (the whole of a thing is what its patchwork covers)
        let points: &[[f32; 2]] = if s.whole && has { &[] } else { &s.points };
        // the part of the picture that it needs
        let rim = s.radius * 1.4 + 4.0 / px;
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut grow = |q: [f32; 2]| { let a = to(q); b = [b[0].min(a[0]), b[1].min(a[1]), b[2].max(a[0]), b[3].max(a[1])] };
        for q in points {
            for (i, j) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                grow([q[0] + i * rim / aspect, q[1] + j * rim])
            }
        }
        if points.is_empty() {
            for (i, j) in [(0, 1), (2, 1), (0, 3), (2, 3)] {
                grow([r.covers[i], r.covers[j]])
            }
        }
        let (x0, y0) = (b[0].floor().max(0.0), b[1].floor().max(0.0));
        let (pw, ph) = (b[2].ceil().min(w) - x0, b[3].ceil().min(h) - y0);
        if pw < 1.0 || ph < 1.0 {
            continue;
        }
        let (pw, ph) = (pw as u32, ph as u32);
        let from = way(s.from.unwrap_or([0.0; 2]));
        let mut u = RtU {
            photo,
            at: [x0, y0, px, points.len() as f32],
            spot: [s.radius, s.soft, s.amount, match s.how { How::Clone => 1.0, How::RedEye => 2.0, _ => 0.0 }],
            from: [from[0], from[1], if !has { 0.0 } else if r.light.is_empty() { 1.0 } else { 2.0 }, 0.0],
            area: [0.0; 4],
            grid: [0.0; 4],
        };
        if let Some(q) = s.patches.as_ref().filter(|_| has) {
            let (aw, ah) = (((q.area[2] - q.area[0]) * aspect).max(1e-6), (q.area[3] - q.area[1]).max(1e-6));
            u.area = [q.area[0] * aspect, q.area[1], q.w as f32 / aw, q.h as f32 / ah];
            // a part of a cell to the right, and one down
            let part = q.part.max(1) as f32;
            let (a, b) = (aw / q.w as f32 / part, ah / q.h as f32 / part);
            (u.from[0], u.from[1]) = (x[0] * a, x[1] * a);
            u.grid = [q.w as f32, q.h as f32, y[0] * b, y[1] * b]
        }
        let path: Vec<[f32; 2]> = if points.is_empty() { vec![[0.0; 2]] } else { points.iter().map(|q| [q[0] * aspect, q[1]]).collect() };
        let path = c.env.q.buffer_with(&path);
        let ways = c.env.q.buffer_with(if r.ways.is_empty() { &[[i32::MIN; 2]] } else { &r.ways[..] });
        let lit = c.env.q.buffer_with(if r.light.is_empty() { &[[0f32; 4]] } else { &r.light[..] });
        let seam = match s.how {
            // (a patchwork that has its light with it needs none from around it)
            How::Remove | How::Heal if !has || r.light.is_empty() => {
                let e = c.pass(&M, "rt_seam").ins(&[&out, &out]).params(&[u]).bufs(&[&path, &ways, &lit]).at(pw, ph, fmt::RGBA16F)?;
                let mut light = repair::spread(c, &e)?;
                // twice more without what stands beside it there: the light of a place is not that of a twig that touches its rim. Every place is held against what is
                // around it (with itself it always agrees)
                let again = RtU { from: [u.from[0], u.from[1], u.from[2], 1.0], ..u };
                let wide = (pw.min(ph) as f32 * 0.22).max(2.0);
                for _ in 0..2 {
                    let around = blur::gaussian(c, &light, wide, wide)?;
                    let e = c.pass(&M, "rt_seam").ins(&[&out, &around]).params(&[again]).bufs(&[&path, &ways, &lit]).at(pw, ph, fmt::RGBA16F)?;
                    light = repair::spread(c, &e)?
                }
                light
            }
            _ => out.clone(),
        };
        let part = c.pass(&M, "rt_lay").ins(&[&out, &seam]).params(&[u]).bufs(&[&path, &ways, &lit]).at(pw, ph, t.format())?;
        c.pass(&M, "rt_put").ins(&[&part]).params(&[u]).dispatch(&[&out], pw as usize, ph as usize)?
    }
    Ok(out)
}
