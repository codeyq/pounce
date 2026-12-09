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
    /// Parts of cells: w, h, parts a side; 1: they say the ways.
    fine: [f32; 4],
    /// Left, top of the cells that what is plain is made of, from the first of the patches; px of the frame where those begin.
    plain: [f32; 4],
    /// The first and the last cell (x, y each) of a photo whose rim the patches reach.
    edge: [f32; 4],
}
/// A spot with the cells of its patchwork, read once.
struct Ready {
    spot: Spot,
    ways: Vec<[i32; 2]>,
    /// How much lighter every cell is than where it comes from (powers of e), and 1 if it is plain; none: nowhere.
    light: Vec<[f32; 4]>,
    /// What its patchwork covers: left, top, right, bottom in shares of the photo.
    covers: [f32; 4],
    /// The way and light of every part of a cell, where seams were moved off the cells (and a cell beyond, for the soft rim); empty: the cells say all.
    fine: Vec<[i32; 2]>,
    fine_light: Vec<[f32; 4]>,
    /// Cells that what is plain goes on from and is made of, from the first of the patches: left, top, right, bottom.
    plain: Option<[i32; 4]>,
    /// Of a hole that only a part of is plain: which of those cells show nothing else, row by row; empty: what is there is told by its colours alone.
    open: Vec<u32>,
    /// It is not plain but out of focus.
    soft: bool,
}
/// Cells that the colours of what is plain are the mean of (a standard deviation): what is finer is copied.
const NEAR: f32 = 1.4;
/// And those that what is larger in it is the mean of, which is not copied.
const WIDE: f32 = 6.0;
/// Turns that its colours are solved in, and how little one of them does at most (1: nothing): in a hole that is 70 cells wide nothing is left of the first guess.
const TURNS: usize = 160;
const FAR: f32 = 0.999;
fn read(text: &str) -> Arc<Vec<Ready>> {
    static LAST: Mutex<Vec<(u64, Arc<Vec<Ready>>)>> = Mutex::new(vec![]);
    let key = hash64(text.as_bytes(), text.len() as u64);
    if let Some(v) = LAST.lock().iter().find(|x| x.0 == key).map(|x| x.1.clone()) {
        return v;
    }
    let of = |spot: Spot| {
        let (mut ways, mut light, mut covers) = (vec![], vec![], [1.0f32, 1.0, 0.0, 0.0]);
        let (mut fine, mut fine_light, mut plain, mut bare, mut soft) = (vec![], vec![], None, vec![], false);
        if let Some(p) = &spot.patches {
            let v = p.ways();
            for (i, _) in v.iter().enumerate().filter(|x| x.1.is_some()) {
                let (x, y) = ((i as u32 % p.w) as f32, (i as u32 / p.w) as f32);
                let at = |k: usize, c: f32, n: u32| p.area[k] + (p.area[k + 2] - p.area[k]) * c / n as f32;
                covers = [covers[0].min(at(0, x - 1.0, p.w)), covers[1].min(at(1, y - 1.0, p.h)), covers[2].max(at(0, x + 2.0, p.w)), covers[3].max(at(1, y + 2.0, p.h))]
            }
            light = p.light().into_iter().map(|c| [c[0], c[1], c[2], 0.0]).collect();
            ways = v.into_iter().map(|w| w.map_or([i32::MIN; 2], |w| w.map(i32::from))).collect();
            let (of, open) = (p.plain(), p.open());
            let of = of.or_else(|| p.soft().inspect(|_| soft = true));
            // (at the edge of a sky every part of a cell says what it is)
            let k = p.part.max(1) as usize;
            let whole = |i: usize| { let w = p.w as usize; ways[i / (w * k) / k * w + i % (w * k) / k] };
            let cells = || (0..ways.len() * k * k).map(|i| Some(whole(i)).filter(|v: &[i32; 2]| v[0] != i32::MIN).map(|v| v.map(|v| v as i16))).collect::<Vec<_>>();
            if let Some(f) = p.fine().or_else(|| (of.is_some() && open.is_some()).then(cells)) {
                (fine, fine_light) = parts(p, &f)
            }
            if let Some(of) = of {
                let b = mark(p, &of, &ways, &mut light, &fine, &mut fine_light);
                plain = Some(b);
                if let Some((at, v)) = &open {
                    plain = Some(edges(p, *at, v, b, &fine, &mut fine_light));
                    bare = spread(*at, v, plain.unwrap_or(b))
                }
            }
        }
        Ready { spot, ways, light, covers, fine, fine_light, plain, open: bare, soft }
    };
    let v: Arc<Vec<Ready>> = Arc::new(spots(text).into_iter().filter(|s| !s.off && s.amount > 0.0).map(of).collect());
    let mut last = LAST.lock();
    last.insert(0, (key, v.clone()));
    last.truncate(16);
    v
}
/// The ways and light of the parts of cells, and of those a cell beyond them: there the rim is soft, and it is laid from the part nearest to it.
fn parts(p: &pn_vision::heal::Patches, f: &[Option<[i16; 2]>]) -> (Vec<[i32; 2]>, Vec<[f32; 4]>) {
    let lit = p.fine_light(f);
    let k = p.part.max(1) as usize;
    let (w, h) = (p.w as usize * k, p.h as usize * k);
    let mut ways: Vec<[i32; 2]> = f.iter().map(|w| w.map_or([i32::MIN; 2], |w| w.map(i32::from))).collect();
    let mut light: Vec<[f32; 4]> = (0..ways.len()).map(|i| lit.get(i).map_or([0.0; 4], |c| [c[0], c[1], c[2], 0.0])).collect();
    for _ in 0..k {
        let next: Vec<(usize, usize)> = (0..w * h)
            .filter(|i| ways[*i][0] == i32::MIN)
            .filter_map(|i| { let (x, y) = (i % w, i / w); [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))].into_iter().find(|(a, b)| *a < w && *b < h && ways[b * w + a][0] != i32::MIN).map(|(a, b)| (i, b * w + a)) })
            .collect();
        for (i, j) in next {
            (ways[i], light[i]) = (ways[j], light[j])
        }
    }
    (ways, light)
}
/// Writes down with the light of cells and parts which are plain, and gives the cells that they are made of and go on from.
fn mark(p: &pn_vision::heal::Patches, of: &[bool], ways: &[[i32; 2]], light: &mut Vec<[f32; 4]>, fine: &[[i32; 2]], fine_light: &mut [[f32; 4]]) -> [i32; 4] {
    let (w, h, k) = (p.w as usize, p.h as usize, p.part.max(1) as usize);
    light.resize(w * h, [0.0; 4]);
    let mut b = [0, 0, w as i32, h as i32];
    for i in (0..w * h).filter(|i| of[*i]) {
        light[i][3] = 1.0;
        if ways[i][0] != i32::MIN {
            let (u, v) = ((i % w) as i32 + ways[i][0].div_euclid(k as i32), (i / w) as i32 + ways[i][1].div_euclid(k as i32));
            b = [b[0].min(u), b[1].min(v), b[2].max(u + 2), b[3].max(v + 2)]
        }
    }
    let fw = w * k;
    for i in (0..fine_light.len()).filter(|i| fine[*i][0] != i32::MIN) {
        let (x, y) = (i % fw / k, i / fw / k);
        let of_it = |x: usize, y: usize| x < w && y < h && of[y * w + x] && ways[y * w + x][0] != i32::MIN;
        // (a part beyond the hole is laid as one beside it)
        let is = if ways[y * w + x][0] != i32::MIN { of[y * w + x] } else { (0..9).any(|n| of_it((x + n % 3).wrapping_sub(1), (y + n / 3).wrapping_sub(1))) };
        fine_light[i][3] = is as u8 as f32
    }
    let rim = (WIDE * 2.0) as i32;
    [b[0] - rim, b[1] - rim, b[2] + rim, b[3] + rim]
}
/// Of a hole that only a part of is plain, which parts of cells are: 1 those that are made of nothing else, 2 those that its edge is in, 0 others. `at`, `open`: where
/// nothing else is seen (`Patches::open`). Gives the cells `b` with those that they are made of.
fn edges(p: &pn_vision::heal::Patches, at: [i32; 4], open: &[bool], b: [i32; 4], fine: &[[i32; 2]], fine_light: &mut [[f32; 4]]) -> [i32; 4] {
    let k = p.part.max(1) as i32;
    let fw = p.w as i32 * k;
    let is = |x: i32, y: i32| { let (u, v) = (x - at[0], y - at[1]); u >= 0 && v >= 0 && u < at[2] && v < at[3] && open[(v * at[2] + u) as usize] };
    for i in (0..fine_light.len()).filter(|i| fine[*i][0] != i32::MIN) {
        let (x, y) = ((i as i32 % fw + fine[i][0]).div_euclid(k), (i as i32 / fw + fine[i][1]).div_euclid(k));
        let n = (0..9).filter(|n| is(x + n % 3 - 1, y + n / 3 - 1)).count();
        fine_light[i][3] = if n == 9 { 1.0 } else if n > 0 { 2.0 } else { 0.0 }
    }
    [b[0].min(at[0]), b[1].min(at[1]), b[2].max(at[0] + at[2]), b[3].max(at[1] + at[3])]
}
/// Where nothing but what is plain is seen, over cells `b`.
fn spread(at: [i32; 4], open: &[bool], b: [i32; 4]) -> Vec<u32> {
    let w = b[2] - b[0];
    (0..w * (b[3] - b[1])).map(|i| { let (u, v) = (i % w + b[0] - at[0], i / w + b[1] - at[1]); (u >= 0 && v >= 0 && u < at[2] && v < at[3] && open[(v * at[2] + u) as usize]) as u32 }).collect()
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
            from: [from[0], from[1], if !has { 0.0 } else if !r.open.is_empty() { 4.0 } else if r.plain.is_some() { 3.0 } else if r.light.is_empty() { 1.0 } else { 2.0 }, 0.0],
            area: [0.0; 4],
            grid: [0.0; 4],
            fine: [0.0; 4],
            plain: [0.0; 4],
            edge: [0.0; 4],
        };
        if let Some(q) = s.patches.as_ref().filter(|_| has) {
            let (aw, ah) = (((q.area[2] - q.area[0]) * aspect).max(1e-6), (q.area[3] - q.area[1]).max(1e-6));
            u.area = [q.area[0] * aspect, q.area[1], q.w as f32 / aw, q.h as f32 / ah];
            // a part of a cell to the right, and one down
            let part = q.part.max(1) as f32;
            let (a, b) = (aw / q.w as f32 / part, ah / q.h as f32 / part);
            (u.from[0], u.from[1]) = (x[0] * a, x[1] * a);
            u.grid = [q.w as f32, q.h as f32, y[0] * b, y[1] * b];
            u.fine = [q.w as f32 * part, q.h as f32 * part, part, if r.fine.is_empty() { 0.0 } else { 1.0 }];
            if let Some(b) = r.plain {
                let o = to([q.area[0], q.area[1]]);
                u.plain = [b[0] as f32, b[1] as f32, o[0], o[1]];
                if r.soft { u.from[3] = q.over.max(1.0).powi(-2) }
                let edge = |at: bool, v: u32| if at { v as f32 } else { v as f32 + if v == 0 { -9.0 } else { 9.0 } };
                u.edge = [edge(q.area[0] < 1e-5, 0), edge(q.area[1] < 1e-5, 0), edge(q.area[2] > 1.0 - 1e-5, q.w - 1), edge(q.area[3] > 1.0 - 1e-5, q.h - 1)]
            }
        }
        let path: Vec<[f32; 2]> = if points.is_empty() { vec![[0.0; 2]] } else { points.iter().map(|q| [q[0] * aspect, q[1]]).collect() };
        let path = c.env.q.buffer_with(&path);
        let ways = c.env.q.buffer_with(if r.ways.is_empty() { &[[i32::MIN; 2]] } else { &r.ways[..] });
        let lit = c.env.q.buffer_with(if r.light.is_empty() { &[[0f32; 4]] } else { &r.light[..] });
        let fine = c.env.q.buffer_with(if r.fine.is_empty() { &[[i32::MIN; 2]] } else { &r.fine[..] });
        let fine_lit = c.env.q.buffer_with(if r.fine_light.is_empty() { &[[0f32; 4]] } else { &r.fine_light[..] });
        let seam = match s.how {
            // (a patchwork that has its light with it needs none from around it)
            How::Remove | How::Heal if !has || r.light.is_empty() => {
                let e = c.pass(&M, "rt_seam").ins(&[&out, &out]).params(&[u]).bufs(&[&path, &ways, &lit, &fine, &fine_lit]).at(pw, ph, fmt::RGBA16F)?;
                let mut light = repair::spread(c, &e)?;
                // twice more without what stands beside it there: the light of a place is not that of a twig that touches its rim. Every place is held against what is
                // around it (with itself it always agrees)
                let again = RtU { from: [u.from[0], u.from[1], u.from[2], 1.0], ..u };
                let wide = (pw.min(ph) as f32 * 0.22).max(2.0);
                for _ in 0..2 {
                    let around = blur::gaussian(c, &light, wide, wide)?;
                    let e = c.pass(&M, "rt_seam").ins(&[&out, &around]).params(&[again]).bufs(&[&path, &ways, &lit, &fine, &fine_lit]).at(pw, ph, fmt::RGBA16F)?;
                    light = repair::spread(c, &e)?
                }
                light
            }
            _ => out.clone(),
        };
        let plain = match (r.plain.filter(|_| has), &s.patches) {
            (Some(b), Some(q)) => {
                let (gw, gh) = ((b[2] - b[0]) as u32, (b[3] - b[1]) as u32);
                let bare = c.env.q.buffer_with(if r.open.is_empty() { &[1u32] } else { &r.open[..] });
                let bufs = [&path, &ways, &lit, &bare];
                let cells = c.pass(&M, if r.soft { "rt_soft" } else { "rt_cells" }).ins(&[&out]).params(&[u]).bufs(&bufs).at(gw, gh, fmt::RGBA16F)?;
                let near = blur::gaussian(c, &cells, NEAR, NEAR)?;
                let wide = if r.soft { near.clone() } else { blur::gaussian(c, &cells, WIDE, WIDE)? };
                // what is around the hole; in it the colours go on from there as those of what is copied do
                let around = c.pass(&M, "rt_around").ins(&[&cells]).params(&[u]).bufs(&bufs).at(q.w, q.h, fmt::RGBA16F)?;
                let even = if r.soft { NEAR / 2.0 } else { NEAR };
                let around = blur::gaussian(c, &around, even, even)?;
                let known = c.pass(&M, "rt_known").ins(&[&around]).params(&[u]).bufs(&bufs).at(q.w, q.h, fmt::RGBA16F)?;
                // (how firmly it keeps its colours is added to a number of neighbours: in 16 bits it would be lost beside that)
                let steps = c.pass(&M, if r.soft { "rt_soft_steps" } else { "rt_steps" }).ins(&[&near, &known, &wide]).params(&[u]).bufs(&bufs).at(q.w, q.h, if r.soft { fmt::RGBA32F } else { fmt::RGBA16F })?;
                // (from a first guess, turn by turn, each further than the one before says: Wang, "A Chebyshev semi-iterative approach for accelerating projective and
                // position-based dynamics", SIGGRAPH Asia 2015)
                let guess = repair::spread(c, &known)?;
                let mut last = c.pass(&M, "rt_copy").ins(&[&guess]).at(q.w, q.h, fmt::RGBA32F)?;
                let mut now = c.pass(&M, "rt_even").ins(&[&last, &steps, &last]).u(&[[1.0, 0.0, 0.0, 0.0]]).at(q.w, q.h, fmt::RGBA32F)?;
                let mut next = c.tex(q.w, q.h, fmt::RGBA32F);
                let mut further = 2.0 / (2.0 - FAR * FAR);
                for _ in 0..TURNS {
                    c.pass(&M, "rt_even").ins(&[&now, &steps, &last]).u(&[[further, 0.0, 0.0, 0.0]]).into(&[&next])?;
                    (last, now, next) = (now, next, last);
                    further = 4.0 / (4.0 - FAR * FAR * further)
                }
                let mem = c.pass(&M, "rt_copy").ins(&[&now]).at(q.w, q.h, fmt::RGBA16F)?;
                [near, mem]
            }
            _ => [out.clone(), out.clone()],
        };
        let part = c.pass(&M, "rt_lay").ins(&[&out, &seam, &plain[0], &plain[1]]).params(&[u]).bufs(&[&path, &ways, &lit, &fine, &fine_lit]).at(pw, ph, t.format())?;
        c.pass(&M, "rt_put").ins(&[&part]).params(&[u]).dispatch(&[&out], pw as usize, ph as usize)?
    }
    Ok(out)
}
