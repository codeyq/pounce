//! What a landscape is made of: water, plants, what is built, mountains, ground. Every place of a small picture of a photo is asked questions, the surest of which are what the system says
//! of parts of the photo around it, and decisions that were made of photos that were marked by hand (examples/land_photos.rs; nothing of anybody else's) say how surely it is each of them;
//! twice more, with what was said of what is around it. At the size of the mask the colours on both sides of an edge say where it runs.
use crate::frames::Picture;
use crate::mask::Mask;
use crate::sky::look::{Around, Looks, Small, boxed, first, ranks};
use crate::sky::photo::pieces;
use crate::sky::scene::{Edges, LEAK, STEP, detail};
use crate::sky::surely;
use crate::sky::trees::Forest;
use rayon::prelude::*;
use std::sync::OnceLock;

/// What a place may be: water, plants, what is built, mountains and rock, natural ground, made ground, sky, anything else.
pub const KINDS: usize = 8;
pub const WATER: usize = 0;
pub const PLANTS: usize = 1;
pub const BUILT: usize = 2;
pub const MOUNTAINS: usize = 3;
pub const EARTH: usize = 4;
pub const PAVED: usize = 5;
pub const SKY: usize = 6;
pub const STAGES: usize = 3;
/// Words that the system knows; of some that mean nearly the same the surest counts.
pub const WORDS: [&[&str]; 44] = [
    &["water", "water_body"],
    &["lake", "river", "waterways", "creek"],
    &["ocean"],
    &["liquid"],
    &["waterfall"],
    &["pool"],
    &["shore", "beach"],
    &["harbour", "dock", "pier"],
    &["watercraft"],
    &["plant", "vegetation"],
    &["tree", "forest", "evergreen"],
    &["foliage", "shrub"],
    &["branch"],
    &["grass"],
    &["flower"],
    &["moss"],
    &["structure"],
    &["building", "domicile", "house_single"],
    &["roof"],
    &["skyscraper", "cityscape", "tower"],
    &["bridge"],
    &["fence"],
    &["brick"],
    &["portal", "window"],
    &["ruins", "castle", "monument"],
    &["hill", "mountain"],
    &["cliff", "canyon"],
    &["rocks"],
    &["glacier", "ice", "iceberg"],
    &["land"],
    &["sand", "sand_dune", "desert"],
    &["snow"],
    &["road", "street", "path"],
    &["sidewalk", "parking_lot"],
    &["railroad"],
    &["stairs", "deck"],
    &["sky"],
    &["cloudy"],
    &["people"],
    &["vehicle", "machine"],
    &["animal"],
    &["material", "wood_processed"],
    &["outdoor"],
    &["interior_room"],
];
/// How surely each of them is there, 0 to 1.
pub type Said = [f32; WORDS.len()];
/// Parts of a photo that overlap by half, row by row.
struct Grid {
    nx: usize,
    ny: usize,
    /// The size of a part, in shares of the photo.
    part: [f32; 2],
}
impl Grid {
    fn new(w: usize, h: usize, share: f32) -> Grid {
        let (w, h) = (w as f32, h as f32);
        let side = (w.max(h) * share).min(w).min(h);
        let many = |n: f32| ((n - side) / side * 2.0).round() as usize + 1;
        Grid { nx: many(w), ny: many(h), part: [side / w, side / h] }
    }
    fn parts(&self) -> impl Iterator<Item = [f32; 4]> + '_ {
        let at = |i: usize, n: usize, part: f32| if n > 1 { (1.0 - part) * i as f32 / (n - 1) as f32 } else { (1.0 - part) * 0.5 };
        (0..self.nx * self.ny).map(move |k| { let (x, y) = (at(k % self.nx, self.nx, self.part[0]), at(k / self.nx, self.ny, self.part[1])); [x, y, x + self.part[0], y + self.part[1]] })
    }
    /// What is said of a place: of the parts whose middles are nearest.
    fn at(&self, v: &[Said], uv: [f32; 2]) -> Said {
        let along = |u: f32, n: usize, part: f32| if n > 1 { ((u - part * 0.5) / (1.0 - part) * (n - 1) as f32).clamp(0.0, (n - 1) as f32) } else { 0.0 };
        let (x, y) = (along(uv[0], self.nx, self.part[0]), along(uv[1], self.ny, self.part[1]));
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let g = |a: usize, b: usize| &v[(j + b).min(self.ny - 1) * self.nx + (i + a).min(self.nx - 1)];
        let (a, b, c, d) = (g(0, 0), g(1, 0), g(0, 1), g(1, 1));
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}
const SHARES: [f32; 2] = [0.3, 0.15];
/// The parts of a photo of which it is asked what is in them (left, top, right, bottom in shares of it).
pub fn parts(w: usize, h: usize) -> Vec<[f32; 4]> {
    SHARES.iter().flat_map(|s| Grid::new(w, h, *s).parts().collect::<Vec<_>>()).collect()
}
/// Columns of `look` that are not asked of a photo (as in `sky::scene`).
fn not(k: usize) -> bool {
    (27..=30).contains(&k) || (34..=60).contains(&k)
}
/// What is asked first. `said`: of each of `parts`.
pub fn asked(p: &Picture, s: &Small, said: &[Said]) -> Looks {
    let (w, h, n) = (s.w, s.h, s.w * s.h);
    let col = |f: &dyn Fn(usize) -> f32| -> Vec<f32> { (0..n).map(f).collect() };
    let mut all: Vec<Vec<f32>> = first(s).all.into_iter().enumerate().filter(|(k, _)| !not(*k)).map(|x| x.1).collect();
    all.push(surely(s).iter().map(|v| { let v = v.clamp(0.004, 0.996); (v / (1.0 - v)).ln() }).collect());
    // how fine what is there is
    let d = detail(p, s);
    let wide: Vec<Vec<f32>> = [1, 4, 10].iter().map(|r| boxed(&d, w, h, *r, *r)).collect();
    all.push(ranks(&wide[1]));
    all.push(d);
    all.extend(wide);
    // its colour, with that around it: how green, how blue, how light
    let hi = |c: &[f32; 3]| c.iter().fold(0.02f32, |a, v| a.max(*v));
    for f in [&|i: usize| (s.c[i][1] - s.c[i][0].max(s.c[i][2])) / hi(&s.c[i]), &|i: usize| (s.c[i][2] - s.c[i][0]) / hi(&s.c[i]), &|i: usize| s.c[i].iter().sum::<f32>() / 3.0] as [&dyn Fn(usize) -> f32; 3] {
        let v = col(f);
        let r = [3, 10].map(|r| boxed(&v, w, h, r, r));
        all.push(v);
        all.extend(r)
    }
    let mut from = 0;
    for share in SHARES {
        let g = Grid::new(w, h, share);
        let many = g.nx * g.ny;
        let v = &said[from..from + many];
        from += many;
        let at: Vec<Said> = (0..n).into_par_iter().map(|i| g.at(v, [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32])).collect();
        for k in 0..WORDS.len() { all.push(at.iter().map(|v| v[k]).collect()) }
    }
    Looks { n, all }
}
fn moved(v: &[f32], w: usize, h: usize, dy: i32) -> Vec<f32> {
    (0..w * h).map(|i| v[((i / w) as i32 + dy).clamp(0, h as i32 - 1) as usize * w + i % w]).collect()
}
/// What is asked when something has been said of every place: how surely it is each kind.
pub fn asked_again(s: &Small, e: &Edges, p: &[Vec<f32>]) -> Vec<Vec<f32>> {
    let (w, h) = (s.w, s.h);
    p.par_iter()
        .flat_map_iter(|p| {
            let near = boxed(p, w, h, 2, 2);
            let far = (h / 8).max(1) as i32;
            let share = p.iter().sum::<f32>() / p.len().max(1) as f32;
            [e.flow(p, 0.03), e.flow(p, 0.002), boxed(p, w, h, 6, 6), boxed(p, w, h, 18, 18), moved(&near, w, h, -far), moved(&near, w, h, far), vec![share; p.len()], p.clone()]
        })
        .collect()
}
/// How surely every place is each kind, by the decisions of one set: stage after stage, in each of them kind after kind.
pub fn said(stages: &[Forest], s: &Small, e: &Edges, l: &mut Looks) -> Vec<Vec<f32>> {
    let own = l.all.len();
    let mut p: Vec<Vec<f32>> = vec![];
    for stage in stages.chunks(KINDS) {
        l.all.truncate(own);
        if !p.is_empty() { l.all.extend(asked_again(s, e, &p)) }
        p = stage.iter().map(|f| f.sum(l).iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect()).collect();
        // (it is one of them)
        for i in 0..l.n {
            let sum: f32 = p.iter().map(|v| v[i]).sum::<f32>().max(1e-4);
            p.iter_mut().for_each(|v| v[i] /= sum)
        }
    }
    l.all.truncate(own);
    p
}
static TREES: &[u8] = include_bytes!("land/trees.bin");
fn stages() -> &'static [Forest] {
    static F: OnceLock<Vec<Forest>> = OnceLock::new();
    F.get_or_init(|| {
        let mut b = TREES;
        std::iter::from_fn(|| if b.is_empty() { None } else { Forest::read(&mut b) }).collect()
    })
}
/// How surely every place of the small picture is each kind. `said`: of each of `parts`.
pub fn coarse(p: &Picture, s: &Small, said_of: &[Said]) -> Vec<Vec<f32>> {
    let e = Edges::new(s, STEP, LEAK);
    said(stages(), s, &e, &mut asked(p, s, said_of))
}
/// What of `WORDS` says that a kind is there.
const OF: [&[usize]; KINDS] = [&[0, 1, 2, 4, 5, 6, 7, 8], &[9, 10, 11, 12, 13, 14, 15], &[16, 17, 18, 19, 20, 21, 22, 23, 24], &[25, 26, 27, 28], &[27, 29, 30, 31], &[32, 33, 34, 35], &[36, 37], &[]];
/// How surely the system says of the parts around every place that some kinds are there.
pub fn told(s: &Small, said: &[Said], kinds: &[usize]) -> Vec<f32> {
    let (w, h) = (s.w, s.h);
    let first = Grid::new(w, h, SHARES[0]);
    let (a, b) = said.split_at(first.nx * first.ny);
    let second = Grid::new(w, h, SHARES[1]);
    let of: Vec<usize> = kinds.iter().flat_map(|k| OF[*k].iter().copied()).collect();
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let uv = [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32];
            let (a, b) = (first.at(a, uv), second.at(b, uv));
            of.iter().map(|k| a[*k].max(b[*k])).fold(0.0, f32::max)
        })
        .collect()
}
/// How much the colours beside an edge say.
const BY: f32 = 0.5;
/// So sure a piece of it is somewhere, and so surely the system says it of that piece; of a small one (a share of the photo) more.
const SURE: f32 = 0.66;
const TOLD: f32 = 0.1;
const SMALL: f32 = 0.004;
const SMALL_SURE: f32 = 0.6;
const SMALL_TOLD: f32 = 0.3;
/// Where it is, at the size of the picture: 255 what surely is. `q`: how surely every place of the small picture is; `told`: what the system says of it.
pub fn fine(p: &Picture, s: &Small, q: &[f32], told: &[f32]) -> Mask {
    let none = Mask::empty(p.w, p.h);
    let (w, h) = (s.w, s.h);
    let mut f = Edges::new(s, 0.008, 3e-4).flow(q, 0.004);
    // what is nowhere sure is something else that looks like it
    let mut is = 0;
    for piece in pieces(w, h, |i| f[i] > 0.5) {
        let mut v: Vec<f32> = piece.iter().map(|i| q[*i]).collect();
        v.sort_by(f32::total_cmp);
        let most = piece.iter().map(|i| told[*i]).fold(0.0, f32::max);
        let small = piece.len() as f32 <= SMALL * (w * h) as f32;
        if v[v.len() * 9 / 10] < SURE || most < TOLD || small && (v[v.len() / 2] < SMALL_SURE || most < SMALL_TOLD) {
            piece.iter().for_each(|i| f[*i] = 1.0 - f[*i])
        } else {
            is += piece.len()
        }
    }
    if is * 500 < w * h {
        return none;
    }
    let here = Around::new(s, &f, (h / 14).max(2));
    let to = |v: &[f32]| Mask { w: w as u32, h: h as u32, v: v.iter().map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8).collect() };
    let (soft, wide) = (to(&f), to(&boxed(&f, w, h, 2, 2)));
    // (the mean of nine: a blade of grass that is lighter is grass)
    let step = (p.w.max(p.h) / 1500).max(1) as i32;
    let colour = |x: i32, y: i32| {
        let mut s = [0f32; 3];
        (-1..=1).for_each(|b| (-1..=1).for_each(|a| {
            let o = ((y + b * step).clamp(0, p.h as i32 - 1) as usize * p.w as usize + (x + a * step).clamp(0, p.w as i32 - 1) as usize) * 4;
            (0..3).for_each(|k| s[k] += p.bgra[o + 2 - k] as f32 / (9.0 * 255.0))
        }));
        s
    };
    let logit = |v: f32| (v.clamp(0.012, 0.988) / (1.0 - v.clamp(0.012, 0.988))).ln();
    let v = (0..p.w * p.h)
        .into_par_iter()
        .map(|i| {
            let uv = [((i % p.w) as f32 + 0.5) / p.w as f32, ((i / p.w) as f32 + 0.5) / p.h as f32];
            let (at, near) = (soft.at(uv), wide.at(uv));
            let open = (4.0 * near * (1.0 - near)).min(1.0);
            let e = logit(at) + if open > 0.1 { BY * open * here.says(colour((i % p.w) as i32, (i / p.w) as i32), uv) } else { 0.0 };
            // (half of it is hardly ever meant)
            let t = ((1.0 / (1.0 + (-1.5 * e).exp()) - 0.25) / 0.5).clamp(0.0, 1.0);
            (255.0 * t * t * (3.0 - 2.0 * t)).round() as u8
        })
        .collect();
    Mask { w: p.w, h: p.h, v }
}
