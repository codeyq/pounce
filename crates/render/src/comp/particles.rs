//! Particles of compositions (comp-particles): emitters, forces, bounces, flocks and what particles spawn, in steps of a fixed length from the beginning of the
//! composition. Every number of chance is made of the seed and of which particle it is, so that a moment is the same whenever and however it is reached.
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// Length of a step, seconds.
pub(crate) const STEP: f64 = 1.0 / 60.0;
/// Particles of one system that live at once.
pub(crate) const MOST: usize = 30_000;
/// Steps that are gone for one picture: half an hour.
const FARTHEST: u64 = 108_000;
/// What is worked out of a system from its beginning on, at most: so many pairs of a flock, or as much of other things. On an M4 Pro a picture
/// that is reached at once takes at most 30 s (`the_longest_picture`, at a load of 40); one after the other they cost no more each than they do.
pub(crate) const WORK: u64 = 20_000_000_000;
/// What a particle costs in a step, in pairs: by itself, and by what is done to it.
fn cost(d: &Does) -> u64 {
    match d {
        Does::Nothing | Does::Gravity(_) | Does::Drag(_) => 1,
        Does::Attract { .. } => 16,
        Does::Vortex { .. } | Does::Bounce { .. } => 6,
        Does::Turbulence { .. } => 150,
        // (those that are near each other are counted)
        Does::Flock { .. } => 20,
        Does::Spawn { .. } => 4,
    }
}
/// Systems whose states are kept, particles in all of them.
const SYSTEMS: usize = 8;
const KEPT: usize = 1_500_000;
pub(crate) type V = [f64; 3];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, k: f64) -> V {
    a.map(|x| x * k)
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> V {
    let l = len(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { [0.0; 3] }
}
/// pcg3d: Jarzynski and Olano, Hash Functions for GPU Rendering, JCGT 9(3), 2020.
fn pcg3d(v: [u32; 3]) -> [u32; 3] {
    let mut v = v.map(|x| x.wrapping_mul(1664525).wrapping_add(1013904223));
    let step = |v: &mut [u32; 3]| {
        v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[2]));
        v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
        v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]))
    };
    step(&mut v);
    v = v.map(|x| x ^ (x >> 16));
    step(&mut v);
    v
}
/// A number 0..1 of a seed, a particle and what it is for.
pub(crate) fn chance(seed: u32, id: u64, what: u32) -> f64 {
    (pcg3d([seed ^ (what.wrapping_mul(0x9e37_79b9)), id as u32, (id >> 32) as u32 ^ what])[0] >> 8) as f64 / 16777216.0
}
/// -1..1.
fn swing(seed: u32, id: u64, what: u32) -> f64 {
    chance(seed, id, what) * 2.0 - 1.0
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Region {
    Point,
    Line,
    Rect,
    Ellipse,
    Box,
    Sphere,
}
/// What an emitter is set to at a moment. Lengths are px of a 1080-line frame from the middle of the frame, x to the right, y down, z away.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Emitter {
    pub region: Region,
    pub at: V,
    pub size: V,
    /// Particles a second, and at its beginning.
    pub rate: f64,
    pub burst: f64,
    pub from: f64,
    /// 0: for ever.
    pub long: f64,
    pub life: f64,
    pub life_var: f64,
    pub angle: f64,
    pub pitch: f64,
    pub spread: f64,
    pub speed: f64,
    pub speed_var: f64,
    pub size_px: f64,
    pub size_var: f64,
    pub turn: f64,
    pub turn_var: f64,
    pub spin: f64,
    pub spin_var: f64,
    pub seed: u32,
    /// It takes the places of a picture.
    pub image: bool,
    /// The frame, for that.
    pub frame: [f64; 2],
}
/// What a node does to particles.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Does {
    Nothing,
    /// The same everywhere, px a second a second.
    Gravity(V),
    Attract { at: V, strength: f64, falloff: f64, radius: f64 },
    Vortex { at: V, strength: f64, radius: f64 },
    Turbulence { strength: f64, scale: f64, speed: f64, seed: u32 },
    /// Share of its speed that it loses in a second, as a rate.
    Drag(f64),
    /// 0 floor, 1 box, 2 ellipsoid.
    Bounce { shape: i32, at: V, size: V, outside: bool, elastic: f64, friction: f64 },
    Flock { range: f64, separation: f64, alignment: f64, cohesion: f64, limit: f64 },
    Spawn { every: f64, count: u32, speed: f64, spread: f64, life: f64, size: f64, inherit: f64, seed: u32 },
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct One {
    pub id: u64,
    /// Which emitter it is of.
    pub of: u16,
    /// What it was spawned by, plus one.
    pub by: u16,
    pub pos: V,
    pub vel: V,
    pub age: f64,
    pub life: f64,
    pub size: f64,
    pub turn: f64,
    pub spin: f64,
    /// Where in the picture it comes from.
    pub uv: [f32; 2],
}
/// An emitter and what its particles go through, in order: numbers of nodes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stream {
    pub emitter: usize,
    pub through: Vec<usize>,
}
/// What nodes are set to at a time (seconds of the composition).
pub(crate) trait Set {
    fn emitter(&mut self, node: usize, t: f64) -> Emitter;
    fn does(&mut self, node: usize, t: f64) -> Does;
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// Steps from the beginning.
    pub at: u64,
    pub list: Vec<One>,
    /// Per stream: what is left of a particle, and how many there were.
    owed: Vec<f64>,
    born: Vec<u64>,
    /// No room for one that was to be born.
    pub full: bool,
    /// What was worked out so far, and that it goes no farther.
    work: u64,
    pub tired: bool,
}
pub(crate) struct System {
    pub streams: Vec<Stream>,
    /// When it begins, seconds of the composition.
    pub from: f64,
    /// How much of it is worked out (`WORK`).
    pub most: u64,
}
/// Where gradient noise (the one that custom programs have) rises, and how steeply: its derivative, exactly.
fn slope(p: V) -> V {
    let b = p.map(f64::floor);
    let f = [0, 1, 2].map(|i| p[i] - b[i]);
    let w = f.map(|f| f * f * f * (f * (f * 6.0 - 15.0) + 10.0));
    let dw = f.map(|f| 30.0 * f * f * (f - 1.0) * (f - 1.0));
    let mut out = [0.0; 3];
    for c in 0..8usize {
        let at = [c & 1, c >> 1 & 1, c >> 2];
        let g = pcg3d([0, 1, 2].map(|i| (b[i] as i64 + at[i] as i64) as u32)).map(|h| (h >> 8) as f64 * (2.0 / 16777216.0) - 1.0);
        let v = dot(g, [0, 1, 2].map(|i| f[i] - at[i] as f64));
        let k = [0, 1, 2].map(|i| if at[i] == 1 { w[i] } else { 1.0 - w[i] });
        let d = [0, 1, 2].map(|i| if at[i] == 1 { dw[i] } else { -dw[i] });
        out = add(out, add([d[0] * k[1] * k[2] * v, k[0] * d[1] * k[2] * v, k[0] * k[1] * d[2] * v], mul(g, k[0] * k[1] * k[2])))
    }
    out
}
/// A field that turns without gathering anywhere: the curl of three noises.
fn curl(p: V, seed: u32) -> V {
    let s = seed as f64 * 17.13;
    let [a, b, c] = [0, 1, 2].map(|k| slope([p[0] + s + k as f64 * 31.7, p[1] - s * 0.7 + k as f64 * 11.3, p[2] + k as f64 * 5.9]));
    [c[1] - b[2], a[2] - c[0], b[0] - a[1]]
}
/// A direction within a cone around (angle, pitch): degrees, a cone of 360 is all around.
fn aimed(angle: f64, pitch: f64, spread: f64, a: f64, b: f64, flat: bool) -> V {
    let half = (spread.clamp(0.0, 360.0) * 0.5).to_radians();
    if flat {
        let w = angle.to_radians() + half * (a * 2.0 - 1.0);
        return [w.cos(), w.sin(), 0.0];
    }
    let (w, p) = (angle.to_radians(), pitch.to_radians());
    let axis = [w.cos() * p.cos(), w.sin() * p.cos(), p.sin()];
    // evenly over the cap
    let z = 1.0 - a * (1.0 - half.cos());
    let (r, f) = ((1.0 - z * z).max(0.0).sqrt(), b * std::f64::consts::TAU);
    let side = unit(if axis[2].abs() < 0.9 { [axis[1], -axis[0], 0.0] } else { [0.0, axis[2], -axis[1]] });
    let up = [axis[1] * side[2] - axis[2] * side[1], axis[2] * side[0] - axis[0] * side[2], axis[0] * side[1] - axis[1] * side[0]];
    add(mul(axis, z), add(mul(side, r * f.cos()), mul(up, r * f.sin())))
}
impl Emitter {
    fn born(&self, of: u16, id: u64, flat: bool) -> One {
        let r = |k: u32| chance(self.seed, id, k);
        let w = |k: u32| swing(self.seed, id, k);
        let mut uv = [0.0f32; 2];
        let pos = if self.image {
            uv = [r(1) as f32, r(2) as f32];
            [(uv[0] as f64 - 0.5) * self.frame[0], (uv[1] as f64 - 0.5) * self.frame[1], self.at[2]]
        } else {
            let h = mul(self.size, 0.5);
            let d = match self.region {
                Region::Point => [0.0; 3],
                Region::Line => [h[0] * w(1), 0.0, 0.0],
                Region::Rect => [h[0] * w(1), h[1] * w(2), 0.0],
                Region::Box => [h[0] * w(1), h[1] * w(2), h[2] * w(3)],
                Region::Ellipse => {
                    let (a, q) = (r(1) * std::f64::consts::TAU, r(2).sqrt());
                    [h[0] * q * a.cos(), h[1] * q * a.sin(), 0.0]
                }
                Region::Sphere => {
                    let d = aimed(0.0, 0.0, 360.0, r(1), r(2), false);
                    let q = r(3).cbrt();
                    [h[0] * q * d[0], h[1] * q * d[1], h[2] * q * d[2]]
                }
            };
            add(self.at, d)
        };
        let speed = self.speed * (1.0 + self.speed_var * w(4)).max(0.0);
        let vel = mul(aimed(self.angle, self.pitch, self.spread, r(5), r(6), flat), speed);
        One {
            id,
            of,
            by: 0,
            pos,
            vel,
            age: 0.0,
            life: (self.life * (1.0 + self.life_var * w(7))).max(STEP),
            size: self.size_px * (1.0 + self.size_var * w(8)).max(0.0),
            turn: self.turn + self.turn_var * w(9) * 180.0,
            spin: self.spin * (1.0 + self.spin_var * w(10)),
            uv,
        }
    }
}
/// Particles of a stream by the cells of a grid in which they are: cell after cell, in each as they come.
struct Cells {
    at: HashMap<[i64; 3], (u32, u32)>,
    /// Their numbers in the list, where they are and how fast, who they are.
    list: Vec<(u32, V, V, u64)>,
}
fn cell(p: V, range: f64) -> [i64; 3] {
    p.map(|x| (x / range).floor() as i64)
}
fn cells(list: &[One], of: u16, range: f64) -> Cells {
    let mut all: Vec<([i64; 3], u32)> = list.iter().enumerate().filter(|p| p.1.of == of).map(|(i, p)| (cell(p.pos, range), i as u32)).collect();
    all.sort_unstable();
    let mut at = HashMap::new();
    for c in all.chunk_by(|a, b| a.0 == b.0) {
        let from = (c.as_ptr() as usize - all.as_ptr() as usize) / size_of_val(&c[0]);
        at.insert(c[0].0, (from as u32, (from + c.len()) as u32));
    }
    let list = all.iter().map(|(_, i)| { let p = &list[*i as usize]; (*i, p.pos, p.vel, p.id) }).collect();
    Cells { at, list }
}
impl Cells {
    /// Those that may be near what is in a cell, in order.
    fn near(&self, c: [i64; 3]) -> impl Iterator<Item = &[(u32, V, V, u64)]> {
        (0..27).filter_map(move |k| self.at.get(&[c[0] + k / 9 - 1, c[1] + k / 3 % 3 - 1, c[2] + k % 3 - 1])).map(|(a, b)| &self.list[*a as usize..*b as usize])
    }
    /// What one of them is drawn to by the others.
    fn pull(&self, (i, pos, vel, id): &(u32, V, V, u64), range: f64, k: [f64; 3]) -> Option<(usize, V)> {
        let (mut away, mut with, mut mid, mut n) = ([0.0; 3], [0.0; 3], [0.0; 3], 0.0);
        // (a little more than can be near: the root is not asked for the rest)
        let far = range * range * 1.000_001;
        for (j, at, v, other) in self.near(cell(*pos, range)).flatten() {
            let d = sub(*pos, *at);
            let l = dot(d, d);
            if l > far || j == i {
                continue;
            }
            let l = l.sqrt();
            if l >= range {
                continue;
            }
            // (two at one place part by who they are)
            away = add(away, if l > 1e-9 { mul(d, (1.0 - l / range) / l) } else { [if id < other { 1.0 } else { -1.0 }, 0.0, 0.0] });
            with = add(with, *v);
            mid = add(mid, *at);
            n += 1.0
        }
        if n == 0.0 {
            return None;
        }
        let to = sub(mul(mid, 1.0 / n), *pos);
        let with = sub(mul(with, 1.0 / n), *vel);
        Some((*i as usize, add(add(mul(away, k[0]), mul(with, k[1])), mul(to, k[2]))))
    }
}
/// What each of a stream is drawn to by the others of it, and how many pairs were looked at.
fn flocked(list: &[One], of: u16, range: f64, k: [f64; 3]) -> (Vec<(usize, V)>, u64) {
    let c = cells(list, of, range);
    let pairs: u64 = c.at.iter().map(|(at, (a, b))| (b - a) as u64 * c.near(*at).map(|x| x.len() as u64).sum::<u64>()).sum();
    let one = |part: &[(u32, V, V, u64)]| part.iter().filter_map(|p| c.pull(p, range, k)).collect::<Vec<_>>();
    // (each is worked out by itself: how many do it changes nothing)
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    if pairs < 400_000 || threads < 2 {
        return (one(&c.list), pairs);
    }
    let size = c.list.len().div_ceil(threads * 4).max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let parts: Vec<&[(u32, V, V, u64)]> = c.list.chunks(size).collect();
    let out = Mutex::new(Vec::with_capacity(c.list.len()));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(p) = parts.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let v = one(p);
                    out.lock().unwrap_or_else(|e| e.into_inner()).extend(v)
                }
            });
        }
    });
    (out.into_inner().unwrap_or_else(|e| e.into_inner()), pairs)
}
/// Keeps a particle on its side of something.
fn bounce(p: &mut One, shape: i32, at: V, size: V, outside: bool, elastic: f64, friction: f64) {
    // (how far through, and the way back)
    let hit = |pos: V| -> Option<(f64, V)> {
        match shape {
            // the side above it is free
            0 => {
                let d = pos[1] - at[1];
                (d > 0.0).then_some((d, [0.0, -1.0, 0.0]))
            }
            1 => {
                let d = sub(pos, at);
                let over = [0, 1, 2].map(|i| d[i].abs() - size[i] * 0.5);
                // (one without depth is flat)
                let axes: &[usize] = if size[2] > 0.0 { &[0, 1, 2] } else { &[0, 1] };
                if outside {
                    let i = axes.iter().copied().max_by(|a, b| over[*a].total_cmp(&over[*b]))?;
                    let mut n = [0.0; 3];
                    n[i] = d[i].signum();
                    axes.iter().all(|i| over[*i] < 0.0).then_some((-over[i], n))
                } else {
                    let i = axes.iter().copied().max_by(|a, b| over[*a].total_cmp(&over[*b]))?;
                    let mut n = [0.0; 3];
                    n[i] = -d[i].signum();
                    (over[i] > 0.0).then_some((over[i], n))
                }
            }
            _ => {
                let d = sub(pos, at);
                let h = [0, 1, 2].map(|i| (size[i] * 0.5).max(if i == 2 && size[2] <= 0.0 { f64::INFINITY } else { 1e-6 }));
                let q = [d[0] / h[0], d[1] / h[1], d[2] / h[2]];
                let l = len(q);
                let n = unit([q[0] / h[0], q[1] / h[1], q[2] / h[2]]);
                let r = h.iter().copied().filter(|x| x.is_finite()).fold(f64::INFINITY, f64::min);
                match outside {
                    true => (l < 1.0).then_some(((1.0 - l) * r, n)),
                    false => (l > 1.0).then_some(((l - 1.0) * r, mul(n, -1.0))),
                }
            }
        }
    };
    if let Some((far, n)) = hit(p.pos) {
        p.pos = add(p.pos, mul(n, far));
        let into = dot(p.vel, n);
        if into < 0.0 {
            let along = sub(p.vel, mul(n, into));
            p.vel = add(mul(along, 1.0 - friction), mul(n, -into * elastic))
        }
    }
}
impl System {
    /// One step of `dt` seconds from the state (its own time is not touched).
    fn step(&self, s: &mut State, dt: f64, set: &mut dyn Set, flat: bool) {
        let t = self.from + s.at as f64 * STEP;
        s.owed.resize(self.streams.len(), 0.0);
        s.born.resize(self.streams.len(), 0);
        let mut spawned: Vec<One> = vec![];
        for (k, st) in self.streams.iter().enumerate() {
            let of = k as u16;
            let does: Vec<Does> = st.through.iter().map(|n| set.does(*n, t)).collect();
            let mut pull: Vec<V> = vec![[0.0; 3]; s.list.len()];
            let mut limit = f64::INFINITY;
            s.work = s.work.saturating_add(s.list.len() as u64 * (8 + does.iter().map(cost).sum::<u64>()));
            for d in &does {
                if let Does::Flock { range, separation, alignment, cohesion, limit: l } = d {
                    if *l > 0.0 {
                        limit = limit.min(*l)
                    }
                    let (pulled, pairs) = flocked(&s.list, of, range.max(1.0), [*separation, *alignment, *cohesion]);
                    s.work = s.work.saturating_add(pairs);
                    for (i, a) in pulled {
                        pull[i] = add(pull[i], a)
                    }
                }
            }
            for (i, p) in s.list.iter_mut().enumerate().filter(|p| p.1.of == of) {
                let mut a = pull[i];
                let mut drag = 0.0;
                for d in &does {
                    match d {
                        Does::Gravity(g) => a = add(a, *g),
                        Does::Attract { at, strength, falloff, radius } => {
                            let v = sub(*at, p.pos);
                            let l = len(v);
                            if l > 1e-6 && (*radius <= 0.0 || l < *radius) {
                                // as strong as it says a hundred px away
                                a = add(a, mul(v, strength / l * (100.0 / l.max(10.0)).powf(*falloff)))
                            }
                        }
                        Does::Vortex { at, strength, radius } => {
                            let v = sub(p.pos, *at);
                            let l = (v[0] * v[0] + v[1] * v[1]).sqrt();
                            if l > 1e-6 && (*radius <= 0.0 || l < *radius) {
                                let k = strength / l * if *radius > 0.0 { 1.0 - l / radius } else { 1.0 };
                                a = add(a, [-v[1] * k, v[0] * k, 0.0])
                            }
                        }
                        Does::Turbulence { strength, scale, speed, seed } => {
                            let q = mul(p.pos, 1.0 / scale.max(1.0));
                            let c = curl([q[0], q[1], q[2] + t * speed], *seed);
                            a = add(a, mul(if flat { [c[0], c[1], 0.0] } else { c }, *strength))
                        }
                        Does::Drag(k) => drag += k,
                        _ => {}
                    }
                }
                if flat {
                    a[2] = 0.0
                }
                p.vel = add(p.vel, mul(a, dt));
                // (exactly what is left after that time, whatever the step is)
                p.vel = mul(p.vel, (-drag * dt).exp());
                let v = len(p.vel);
                if v > limit {
                    p.vel = mul(p.vel, limit / v)
                }
                p.pos = add(p.pos, mul(p.vel, dt));
                p.turn += p.spin * dt;
                let before = p.age;
                p.age += dt;
                for d in &does {
                    if let Does::Bounce { shape, at, size, outside, elastic, friction } = d {
                        bounce(p, *shape, *at, *size, *outside, *elastic, *friction)
                    }
                }
                // (so far away that nobody sees it)
                if p.pos.iter().chain(&p.vel).any(|x| !x.is_finite() || x.abs() > 1e7) {
                    p.age = f64::INFINITY;
                    continue;
                }
                // what it leaves behind: its children have children of the nodes behind
                for (j, d) in does.iter().enumerate() {
                    let Does::Spawn { every, count, speed, spread, life, size, inherit, seed } = d else { continue };
                    if (j as u16) < p.by {
                        continue;
                    }
                    let due = |age: f64| if *every > 0.0 { (age.min(p.life) / every).floor() as u32 } else { (age >= p.life) as u32 };
                    for had in due(before) + 1..=due(p.age) {
                        if spawned.len() >= MOST {
                            s.full = true;
                            break;
                        }
                        for c in 0..*count {
                            let id = (p.id ^ (had as u64) << 40 ^ (c as u64 + 1) << 48 ^ (j as u64 + 1) << 56).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                            let w = aimed(0.0, 0.0, *spread, chance(*seed, id, 1), chance(*seed, id, 2), flat);
                            // (a narrow cone goes where the particle goes)
                            let w = if *spread < 360.0 && len(p.vel) > 1e-6 { unit(add(mul(unit(p.vel), 2.0 * (1.0 - spread / 360.0)), w)) } else { w };
                            if spawned.len() >= MOST {
                                s.full = true;
                                break;
                            }
                            spawned.push(One {
                                id,
                                of,
                                by: j as u16 + 1,
                                pos: p.pos,
                                vel: add(mul(p.vel, *inherit), mul(w, speed * (0.5 + 0.5 * chance(*seed, id, 3)))),
                                age: 0.0,
                                life: (life * (0.75 + 0.5 * chance(*seed, id, 4))).max(STEP),
                                size: p.size * size,
                                turn: p.turn,
                                spin: p.spin,
                                uv: p.uv,
                            })
                        }
                    }
                }
            }
        }
        s.list.retain(|p| p.age < p.life);
        for p in spawned {
            if s.list.len() < MOST { s.list.push(p) } else { s.full = true }
        }
        for (k, st) in self.streams.iter().enumerate() {
            let e = set.emitter(st.emitter, t);
            let (a, b) = (e.from, if e.long > 0.0 { e.from + e.long } else { f64::INFINITY });
            let on = (b.min(t + dt) - a.max(t)).max(0.0);
            // (in one step, whatever the last digits of its time are)
            let first = ((a - self.from) / STEP + 1e-7).floor().max(0.0) as u64 == s.at && a <= t + dt;
            let mut now = if first { e.burst.max(0.0) } else { 0.0 };
            let burst = now;
            s.owed[k] += e.rate.max(0.0) * on;
            // (a sum of sixtieths is a whole number but for its last digits)
            let whole = (s.owed[k] + 1e-7).floor();
            s.owed[k] -= whole;
            now += whole;
            for j in 0..now as u64 {
                if s.list.len() >= MOST {
                    s.full = true;
                    break;
                }
                let id = s.born[k] | (k as u64 + 1) << 44;
                s.born[k] += 1;
                let mut p = e.born(k as u16, id, flat);
                // evenly over the step, and as far as it has come since
                let late = if (j as f64) < burst { dt } else { dt * (1.0 - (j as f64 - burst + 0.5) / whole.max(1.0)) };
                p.age = late;
                p.pos = add(p.pos, mul(p.vel, late));
                p.turn += p.spin * late;
                if p.age < p.life {
                    s.list.push(p)
                }
            }
        }
    }
    /// The state at a time. `key`: what names the system, when states of it may be kept.
    pub(crate) fn at(&self, t: f64, key: Option<u64>, set: &mut dyn Set, flat: bool) -> State {
        let gone = (t - self.from).max(0.0);
        let n = ((gone / STEP + 1e-7).floor() as u64).min(FARTHEST);
        let mut s = key.and_then(|k| take(k, n)).unwrap_or_default();
        while s.at < n {
            // (so far it goes, whichever picture is asked for first)
            if s.work > self.most {
                if let Some(k) = key {
                    keep(k, &s, false)
                }
                s.tired = true;
                return s;
            }
            self.step(&mut s, STEP, set, flat);
            s.at += 1;
            // every second, and where the last picture was
            if let Some(k) = key.filter(|_| s.at % 60 == 0 || s.at == n) {
                keep(k, &s, s.at % 60 == 0)
            }
        }
        // the rest of a step, which nobody keeps
        let rest = (gone - n as f64 * STEP).clamp(0.0, STEP);
        if rest > 1e-9 && t > self.from {
            let mut x = s.clone();
            self.step(&mut x, rest, set, flat);
            return x;
        }
        s
    }
}
#[derive(Default)]
struct Shelf {
    key: u64,
    /// Every second of it, and the last one that was asked for.
    marks: Vec<State>,
    last: Option<State>,
}
static SHELF: Mutex<VecDeque<Shelf>> = Mutex::new(VecDeque::new());
fn take(key: u64, n: u64) -> Option<State> {
    let g = SHELF.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.iter().find(|s| s.key == key)?;
    s.marks.iter().chain(&s.last).filter(|x| x.at <= n).max_by_key(|x| x.at).cloned()
}
fn keep(key: u64, x: &State, mark: bool) {
    let mut g = SHELF.lock().unwrap_or_else(|e| e.into_inner());
    let i = match g.iter().position(|s| s.key == key) {
        Some(i) => i,
        None => {
            g.push_back(Shelf { key, ..Default::default() });
            g.len() - 1
        }
    };
    let mut s = g.remove(i).unwrap_or_default();
    if mark {
        if let Err(at) = s.marks.binary_search_by_key(&x.at, |m| m.at) {
            s.marks.insert(at, x.clone())
        }
    } else {
        s.last = Some(x.clone())
    }
    g.push_back(s);
    let size = |s: &Shelf| s.marks.iter().chain(&s.last).map(|x| x.list.len() + 1).sum::<usize>();
    while g.len() > SYSTEMS || g.len() > 1 && g.iter().map(size).sum::<usize>() > KEPT {
        g.pop_front();
    }
    // one system alone may be large: its oldest marks go
    if let Some(s) = g.back_mut() {
        while size(s) > KEPT && s.marks.len() > 1 {
            s.marks.remove(0);
        }
    }
}
static BOUND: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(WORK);
pub(crate) fn bound() -> u64 {
    BOUND.load(std::sync::atomic::Ordering::Relaxed)
}
/// Another bound than its own (tests).
#[doc(hidden)]
pub fn bound_to(n: Option<u64>) {
    BOUND.store(n.unwrap_or(WORK), std::sync::atomic::Ordering::Relaxed)
}
/// Forgets what is kept (tests).
pub fn forget() {
    SHELF.lock().unwrap_or_else(|e| e.into_inner()).clear()
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Fixed(Vec<Emitter>, Vec<Does>);
    impl Set for Fixed {
        fn emitter(&mut self, n: usize, _: f64) -> Emitter {
            self.0[n].clone()
        }
        fn does(&mut self, n: usize, _: f64) -> Does {
            self.1[n].clone()
        }
    }
    fn emitter() -> Emitter {
        Emitter {
            region: Region::Point,
            at: [0.0; 3],
            size: [0.0; 3],
            rate: 60.0,
            burst: 0.0,
            from: 0.0,
            long: 0.0,
            life: 100.0,
            life_var: 0.0,
            angle: 0.0,
            pitch: 0.0,
            spread: 0.0,
            speed: 100.0,
            speed_var: 0.0,
            size_px: 10.0,
            size_var: 0.0,
            turn: 0.0,
            turn_var: 0.0,
            spin: 0.0,
            spin_var: 0.0,
            seed: 1,
            image: false,
            frame: [1920.0, 1080.0],
        }
    }
    fn run(e: Emitter, does: Vec<Does>, t: f64, flat: bool) -> State {
        let sys = System { streams: vec![Stream { emitter: 0, through: (0..does.len()).collect() }], from: 0.0, most: WORK };
        sys.at(t, None, &mut Fixed(vec![e], does), flat)
    }
    fn one() -> Emitter {
        Emitter { rate: 0.0, burst: 1.0, ..emitter() }
    }
    /// So many as it says, evenly, and each where its speed has brought it.
    #[test]
    fn emitters_emit() {
        let s = run(emitter(), vec![], 2.0, true);
        assert_eq!(s.list.len(), 120);
        let far = s.list.iter().map(|p| p.pos[0]).fold(0.0, f64::max);
        assert!((far - 200.0).abs() < 1.0, "{far}");
        // evenly apart
        let mut x: Vec<f64> = s.list.iter().map(|p| p.pos[0]).collect();
        x.sort_by(f64::total_cmp);
        assert!(x.windows(2).all(|w| (w[1] - w[0] - 100.0 / 60.0).abs() < 1e-6), "{:?}", &x[..4]);
        // a fraction of a rate is made good over time
        assert_eq!(run(Emitter { rate: 1.5, ..emitter() }, vec![], 10.01, true).list.len(), 15);
        // for so long, with so many at once, for so long a life
        assert_eq!(run(Emitter { long: 0.5, ..emitter() }, vec![], 2.0, true).list.len(), 30);
        assert_eq!(run(Emitter { rate: 0.0, burst: 500.0, ..emitter() }, vec![], 1.0, true).list.len(), 500);
        assert_eq!(run(Emitter { life: 0.5, ..emitter() }, vec![], 2.0, true).list.len(), 30);
        // a beginning on the border of two steps is in one of them
        for k in 0..240 {
            let e = Emitter { rate: 0.0, burst: 3.0, from: k as f64 / 60.0, ..emitter() };
            let sys = System { streams: vec![Stream { emitter: 0, through: vec![] }], from: 0.0, most: WORK };
            assert_eq!(sys.at(5.0, None, &mut Fixed(vec![e], vec![]), true).list.len(), 3, "{k}");
        }
        // regions hold what is born in them
        for (r, depth) in [(Region::Line, false), (Region::Rect, false), (Region::Ellipse, false), (Region::Box, true), (Region::Sphere, true)] {
            let e = Emitter { region: r, size: [200.0, 100.0, 60.0], speed: 0.0, rate: 0.0, burst: 2000.0, ..emitter() };
            let s = run(e, vec![], 0.5, false);
            assert!(s.list.iter().all(|p| p.pos[0].abs() <= 100.0 && p.pos[1].abs() <= 50.0 && p.pos[2].abs() <= 30.0), "{r:?}");
            assert_eq!(s.list.iter().any(|p| p.pos[2].abs() > 1.0), depth, "{r:?}");
            let reach = s.list.iter().map(|p| p.pos[0].abs()).fold(0.0, f64::max);
            assert!(reach > 90.0, "{r:?} {reach}");
        }
        // a cone
        let s = run(Emitter { spread: 60.0, rate: 0.0, burst: 2000.0, ..emitter() }, vec![], 1.0, false);
        assert!(s.list.iter().all(|p| p.pos[0] >= 100.0 * 30f64.to_radians().cos() - 1e-6));
        assert!(s.list.iter().any(|p| p.pos[0] < 100.0 * 25f64.to_radians().cos()));
    }
    /// The slope of the noise is that of the noise that custom programs have.
    #[test]
    fn the_field_is_the_curl_of_the_noise() {
        const H: f64 = 1e-5;
        for i in 0..200u64 {
            let p = [1, 2, 3].map(|k| chance(9, i, k) * 20.0 - 10.0);
            let g = slope(p);
            for axis in 0..3 {
                let (mut a, mut b) = (p, p);
                a[axis] += H;
                b[axis] -= H;
                let d = (pn_model::pixel_code::noise(a) - pn_model::pixel_code::noise(b)) / (2.0 * H);
                assert!((d - g[axis]).abs() < 1e-4, "{p:?} {axis}: {d} {}", g[axis]);
            }
        }
    }
    /// Forces against their formulas.
    #[test]
    fn forces_are_what_they_are_called() {
        // falling: half of g t squared (steps of a sixtieth)
        let s = run(Emitter { speed: 0.0, ..one() }, vec![Does::Gravity([0.0, 600.0, 0.0])], 2.0, true);
        assert!((s.list[0].pos[1] - 1200.0).abs() < 25.0, "{:?}", s.list[0].pos);
        // drag: exp(-k t)
        let s = run(one(), vec![Does::Drag(0.5)], 2.0, true);
        assert!((s.list[0].vel[0] - 100.0 * (-1.0f64).exp()).abs() < 1.0, "{:?}", s.list[0].vel);
        // towards a place, and not beyond its reach
        let pull = |radius| run(Emitter { speed: 0.0, ..one() }, vec![Does::Attract { at: [200.0, 0.0, 0.0], strength: 50.0, falloff: 0.0, radius }], 1.0, true).list[0].pos[0];
        assert!((pull(0.0) - 25.0).abs() < 1.5 && pull(100.0) == 0.0, "{} {}", pull(0.0), pull(100.0));
        // round a place
        let s = run(Emitter { at: [100.0, 0.0, 0.0], speed: 0.0, ..one() }, vec![Does::Vortex { at: [0.0; 3], strength: 60.0, radius: 0.0 }], 0.5, true);
        assert!(s.list[0].vel[1] > 25.0 && s.list[0].vel[0].abs() < 8.0, "{:?}", s.list[0].vel);
        // turbulence: not the same everywhere, the same for the same seed
        let t = |seed| run(Emitter { rate: 0.0, burst: 50.0, region: Region::Rect, size: [800.0, 800.0, 0.0], speed: 0.0, ..emitter() }, vec![Does::Turbulence { strength: 300.0, scale: 100.0, speed: 0.3, seed }], 1.0, true);
        assert!(t(1) == t(1) && t(1) != t(2));
        let v: Vec<f64> = t(1).list.iter().map(|p| p.vel[0]).collect();
        assert!(v.iter().any(|x| *x > 10.0) && v.iter().any(|x| *x < -10.0));
        assert!(t(1).list.iter().all(|p| p.pos[2] == 0.0), "what is flat stays flat");
    }
    #[test]
    fn bounces_keep_to_their_side() {
        // a floor gives back what it says
        let s = run(Emitter { angle: 90.0, speed: 300.0, ..one() }, vec![Does::Bounce { shape: 0, at: [0.0, 150.0, 0.0], size: [0.0; 3], outside: false, elastic: 0.5, friction: 0.0 }], 1.0, true);
        assert!((s.list[0].vel[1] + 150.0).abs() < 1e-6, "{:?}", s.list[0].vel);
        for (shape, outside) in [(1, false), (2, false)] {
            let e = Emitter { spread: 360.0, speed: 400.0, rate: 200.0, ..emitter() };
            let s = run(e, vec![Does::Bounce { shape, at: [0.0; 3], size: [300.0, 200.0, 0.0], outside, elastic: 1.0, friction: 0.0 }], 5.0, true);
            assert!(s.list.len() > 900 && s.list.iter().all(|p| p.pos[0].abs() <= 151.0 && p.pos[1].abs() <= 101.0), "{shape}");
        }
        // nothing comes into what is kept out of
        for shape in [1, 2] {
            let e = Emitter { at: [-400.0, 0.0, 0.0], speed: 300.0, spread: 30.0, rate: 200.0, ..emitter() };
            let s = run(e, vec![Does::Bounce { shape, at: [0.0; 3], size: [200.0, 200.0, 0.0], outside: true, elastic: 0.8, friction: 0.0 }], 4.0, true);
            let inside = |p: &One| if shape == 1 { p.pos[0].abs() < 99.0 && p.pos[1].abs() < 99.0 } else { p.pos[0].hypot(p.pos[1]) < 99.0 };
            assert!(!s.list.iter().any(inside) && s.list.iter().any(|p| p.vel[0] < -50.0), "{shape}");
        }
    }
    #[test]
    fn flocks_go_together_and_apart() {
        let e = Emitter { spread: 360.0, speed: 100.0, rate: 0.0, burst: 120.0, region: Region::Rect, size: [300.0, 300.0, 0.0], ..emitter() };
        let spread = |s: &State| {
            let n = s.list.len() as f64;
            let m = s.list.iter().fold([0.0; 3], |m, p| add(m, p.vel));
            s.list.iter().map(|p| len(sub(p.vel, mul(m, 1.0 / n)))).sum::<f64>() / n
        };
        let flock = |separation, alignment, cohesion, limit| Does::Flock { range: 200.0, separation, alignment, cohesion, limit };
        let (alone, aligned) = (run(e.clone(), vec![], 2.0, true), run(e.clone(), vec![flock(0.0, 3.0, 0.0, 0.0)], 2.0, true));
        assert!(spread(&aligned) < 0.4 * spread(&alone), "{} {}", spread(&aligned), spread(&alone));
        let wide = |s: &State| s.list.iter().map(|p| len(p.pos)).sum::<f64>() / s.list.len() as f64;
        let still = Emitter { speed: 0.0, ..e.clone() };
        assert!(wide(&run(still.clone(), vec![flock(400.0, 0.0, 0.0, 0.0)], 1.0, true)) > 1.2 * wide(&run(still.clone(), vec![], 1.0, true)));
        assert!(wide(&run(still.clone(), vec![flock(0.0, 0.0, 2.0, 0.0)], 1.0, true)) < 0.9 * wide(&run(still, vec![], 1.0, true)));
        assert!(run(e, vec![flock(4000.0, 0.0, 0.0, 80.0)], 1.0, true).list.iter().all(|p| len(p.vel) <= 80.0 + 1e-9));
    }
    #[test]
    fn particles_spawn() {
        let sp = |every, count| Does::Spawn { every, count, speed: 100.0, spread: 360.0, life: 1.0, size: 0.5, inherit: 0.0, seed: 3 };
        // at the end of its life
        let e = Emitter { rate: 0.0, burst: 10.0, life: 1.0, ..emitter() };
        assert_eq!(run(e.clone(), vec![sp(0.0, 8)], 0.9, true).list.len(), 10);
        let s = run(e.clone(), vec![sp(0.0, 8)], 1.2, true);
        assert!(s.list.len() == 80 && s.list.iter().all(|p| p.by == 1 && (p.size - 5.0).abs() < 1e-9), "{}", s.list.len());
        // children have none of it
        assert!(run(e, vec![sp(0.0, 8)], 4.0, true).list.is_empty());
        // on its way
        let s = run(Emitter { life: 10.0, ..one() }, vec![sp(0.25, 1)], 1.1, true);
        assert_eq!(s.list.iter().filter(|p| p.by == 1).count(), 4);
        // two of them: each has its own; children of the first have children of the second, and nobody after that
        let of = |t: f64| {
            let s = run(Emitter { rate: 0.0, burst: 1.0, life: 0.5, ..emitter() }, vec![sp(0.0, 2), sp(0.0, 3)], t, true);
            [1, 2].map(|k| s.list.iter().filter(|p| p.by == k).count())
        };
        assert_eq!([of(0.6), of(1.9), of(4.0)], [[2, 3], [0, 6], [0, 0]]);
    }
    /// A moment is the same however it is reached: from the beginning, from what is kept, with other moments before and between.
    #[test]
    fn it_is_replayed_by_its_seed() {
        let does = vec![Does::Gravity([0.0, 200.0, 0.0]), Does::Turbulence { strength: 400.0, scale: 150.0, speed: 1.0, seed: 5 }, Does::Bounce { shape: 1, at: [0.0; 3], size: [900.0, 500.0, 0.0], outside: false, elastic: 0.7, friction: 0.1 }, Does::Flock { range: 60.0, separation: 100.0, alignment: 0.5, cohesion: 0.2, limit: 600.0 }, Does::Spawn { every: 0.0, count: 2, speed: 50.0, spread: 360.0, life: 0.7, size: 0.5, inherit: 0.5, seed: 2 }];
        let e = Emitter { spread: 90.0, angle: -90.0, speed: 400.0, speed_var: 0.5, life: 1.5, life_var: 0.3, rate: 150.0, spin: 90.0, spin_var: 1.0, ..emitter() };
        let sys = System { streams: vec![Stream { emitter: 0, through: (0..does.len()).collect() }], from: 0.0, most: WORK };
        let with = |seed: u32| Fixed(vec![Emitter { seed, ..e.clone() }], does.clone());
        let fresh = |t: f64| sys.at(t, None, &mut with(7), true);
        let key = 0x5eed_0001;
        for t in [3.3, 0.5, 2.0, 3.3, 1.0 / 3.0, 3.3166, 3.3166, 3.5, 2.999, 4.0] {
            let kept = sys.at(t, Some(key), &mut with(7), true);
            assert!(kept == fresh(t), "{t}");
        }
        assert!(fresh(3.3).list.len() > 150);
        assert!(sys.at(3.3, None, &mut with(8), true) != fresh(3.3), "another seed is another system");
        forget();
        assert!(sys.at(3.3, Some(key), &mut with(7), true) == fresh(3.3));
    }
    /// Never more than there is room for, and it is told.
    #[test]
    fn there_is_a_limit() {
        let s = run(Emitter { rate: 20000.0, ..emitter() }, vec![], 4.0, true);
        assert!(s.list.len() <= MOST && s.full);
        assert!(!run(emitter(), vec![], 4.0, true).full);
    }
    /// What the others of a flock do to each, by looking at all of them; whoever looks at the near ones alone, and however many do it, finds the same.
    #[test]
    fn those_that_are_near_are_all_that_count() {
        let all = |list: &[One], of: u16, range: f64, k: [f64; 3]| -> Vec<(usize, V)> {
            let mut out = vec![];
            for (i, p) in list.iter().enumerate().filter(|p| p.1.of == of) {
                let (mut away, mut vel, mut mid, mut n) = ([0.0; 3], [0.0; 3], [0.0; 3], 0.0);
                for (j, q) in list.iter().enumerate().filter(|q| q.1.of == of && q.0 != i) {
                    let _ = j;
                    let d = sub(p.pos, q.pos);
                    let l = len(d);
                    if l >= range {
                        continue;
                    }
                    away = add(away, if l > 1e-9 { mul(d, (1.0 - l / range) / l) } else { [if p.id < q.id { 1.0 } else { -1.0 }, 0.0, 0.0] });
                    vel = add(vel, q.vel);
                    mid = add(mid, q.pos);
                    n += 1.0
                }
                if n > 0.0 {
                    out.push((i, add(add(mul(away, k[0]), mul(sub(mul(vel, 1.0 / n), p.vel), k[1])), mul(sub(mul(mid, 1.0 / n), p.pos), k[2]))))
                }
            }
            out
        };
        for (n, wide, range) in [(60, 400.0, 90.0), (900, 900.0, 200.0), (2500, 300.0, 120.0), (3, 5.0, 4000.0)] {
            let e = Emitter { region: Region::Box, size: [wide, wide, wide / 4.0], ..emitter() };
            let mut list: Vec<One> = (0..n).map(|i| One { of: (i % 5 == 4) as u16, ..e.born(0, i, false) }).collect();
            // (some at one place)
            let p = list[0].pos;
            list[1].pos = p;
            for of in [0, 1] {
                let (mut got, pairs) = flocked(&list, of, range, [3.0, 2.0, 1.0]);
                got.sort_by_key(|x| x.0);
                let want = all(&list, of, range, [3.0, 2.0, 1.0]);
                assert_eq!(got.len(), want.len());
                assert!(pairs >= want.len() as u64);
                for (a, b) in got.iter().zip(&want) {
                    assert!(a.0 == b.0 && len(sub(a.1, b.1)) <= 1e-9 * (1.0 + len(b.1)), "{n}: {a:?} {b:?}");
                }
            }
        }
    }
    /// So much is worked out of a system and no more: there it stands, whichever picture was asked for first and whatever is kept, and it says so.
    #[test]
    fn what_takes_too_long_stands_still() {
        let e = Emitter { rate: 600.0, life: 100.0, speed: 20.0, spread: 360.0, ..emitter() };
        let does = vec![Does::Flock { range: 300.0, separation: 10.0, alignment: 0.5, cohesion: 0.2, limit: 600.0 }];
        let sys = |most: u64| System { streams: vec![Stream { emitter: 0, through: vec![0] }], from: 0.0, most };
        let at = |t: f64, key: Option<u64>, most: u64| sys(most).at(t, key, &mut Fixed(vec![e.clone()], does.clone()), true);
        let far = at(4.0, None, 60_000_000);
        assert!(far.tired && far.at > 30 && far.at < 200, "{} steps", far.at);
        assert!(far.work > 60_000_000 && far.work < 70_000_000, "{}", far.work);
        // the same from here on, with and without what is kept, forth and back
        let key = 0x5eed_0009;
        for t in [9.0, 0.5, 4.0, far.at as f64 * STEP + 0.001, 60.003, far.at as f64 * STEP + 0.002, far.at as f64 * STEP, 9.0] {
            let (a, b) = (at(t, None, 60_000_000), at(t, Some(key), 60_000_000));
            assert!(a == b, "{t}");
            assert_eq!(a.tired, t > far.at as f64 * STEP + STEP);
            assert!(!a.tired || a == far, "{t}");
        }
        // what is within it is as it was
        let end = (far.at - 1) as f64 * STEP;
        assert!(at(end, None, 60_000_000).list == at(end, None, u64::MAX).list);
        assert!(!at(4.0, None, WORK).tired);
        // ten thousand without a flock go on for minutes
        let s = sys(WORK).at(1.0, None, &mut Fixed(vec![Emitter { rate: 10_000.0, ..e.clone() }], vec![Does::Turbulence { strength: 1.0, scale: 100.0, speed: 1.0, seed: 1 }]), true);
        assert!(s.work < WORK / 60 / 4, "{} of {WORK} in a second", s.work);
    }
    /// The longest that a picture can take: thirty thousand in a flock and all forces.
    #[test]
    #[ignore = "measures time"]
    fn the_longest_picture() {
        for (range, wide) in [(120.0, 100_000.0), (400.0, 1000.0), (4000.0, 100.0)] {
            let e = Emitter { rate: 10_000.0, life: 60.0, speed: wide, spread: 360.0, ..emitter() };
            let sp = Does::Spawn { every: 0.25, count: 2, speed: 100.0, spread: 360.0, life: 1.0, size: 0.5, inherit: 0.0, seed: 3 };
            let does = vec![Does::Flock { range, separation: 10.0, alignment: 0.5, cohesion: 0.2, limit: 600.0 }, sp.clone(), sp, Does::Bounce { shape: 1, at: [0.0; 3], size: [1920.0, 1080.0, 0.0], outside: false, elastic: 0.7, friction: 0.1 }, Does::Attract { at: [0.0; 3], strength: 50.0, falloff: 1.0, radius: 0.0 }, Does::Vortex { at: [0.0; 3], strength: 60.0, radius: 0.0 }, Does::Turbulence { strength: 300.0, scale: 100.0, speed: 0.3, seed: 1 }, Does::Drag(0.5)];
            let sys = System { streams: vec![Stream { emitter: 0, through: (0..does.len()).collect() }], from: 0.0, most: WORK };
            let t = std::time::Instant::now();
            let s = sys.at(60.0, None, &mut Fixed(vec![e], does), true);
            println!("range {range}: {} steps of {} with {} particles, {} in {:?}", s.at, 3600, s.list.len(), s.work, t.elapsed());
        }
    }
}
