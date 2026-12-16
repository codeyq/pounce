//! Tables that stand for the camera conversion and the grade of a clip (color-lut-export: "LUT vs grade ΔE ≤ 1 on random colors"): what the grade makes of codes, as floating numbers of the
//! real pipeline; how far a table is from it, as it is seen, on a lattice of places in every one of its cells and then around the worst of them; and the values and the curves for which the worst
//! is least.
use super::view::codes_plan;
use super::*;
use crate::difference::{Lab, de2000};
use pn_color as pc;
use pn_color::lut_fit::{bent, straight};
use rayon::prelude::*;

type C = [f32; 3];
/// Places a side that a table is measured at, about (`sub_of`): three parts and more of every cell of the largest table, and the same places for 17, 33 and 65 points.
const PLACES: usize = 193;
/// A curve in front of a table: so many codes.
const CURVE: usize = 1025;
/// Random colours of the footage that the mean is taken over ("on random colors"); the same ones for every export. Nothing is made by them: what a table says of itself is not of the
/// colours that it was made nearest to alone.
const RANDOM: usize = 1 << 17;
/// What lies outside of the codes of the footage (noise below black) counts this much.
const OUTSIDE: f32 = 0.3;

/// The codes of each channel that footage read as `space` holds (color-lut-export: random colours are colours that the source can hold): of a log that its
/// maker publishes from black, below which a channel is less than no light and no colour of the camera's gamut (S-Log3 95 of 1023, N-Log 127.2, D-Log
/// 0.0929, Apple Log 0.1505:  3), to the top of its codes, where the published encodings end (Sony: "0 to 1023"; Apple: 1200 %
/// at 1023; the curves of Nikon and DJI to their last code); the points where Pounce's rendering reaches white (`Transfer::sensor_clip`) lie below what
/// cameras record (N-Log 13.0 of 12.5, D-Log 9.4 of 9.0, 7.5) and bound nothing. Of a curve that is a fit (D-Log M, whose black DJI's cameras record at
/// code 0, 2.1), of one that is not published or one's own, and of every other picture every code.
pub(crate) fn recorded(space: &str) -> [f32; 2] {
    let tf = pc::space(space).tf;
    let black = tf.is_log() && !matches!(tf, pc::Transfer::DLogM | pc::Transfer::Own(_)) && pc::unpublished(space).is_none();
    [if black { tf.encode(0.0).clamp(0.0, 1.0) as f32 } else { 0.0 }, 1.0]
}
/// Who waits for a table, and may not want it any more. The work is done on a thread of its own (`made`): whoever cancels has their answer at once, and the work ends at its next pause.
pub(crate) struct Wait {
    told: Option<std::sync::mpsc::Sender<(f64, &'static str)>>,
    cancelled: std::sync::atomic::AtomicBool,
    done: parking_lot::Mutex<f64>,
}
impl Wait {
    /// Nobody asks how far it is, and nobody cancels.
    pub(crate) fn alone() -> Arc<Wait> {
        Arc::new(Wait { told: None, cancelled: Default::default(), done: Default::default() })
    }
    fn on(&self) -> Result<()> {
        ensure!(!self.cancelled.load(std::sync::atomic::Ordering::Relaxed), CANCELLED);
        Ok(())
    }
    /// The next part of the work begins, and what was before it is done: `share` of what is left. (How much there is shows on the way: a table that is near enough at once needs no second one.)
    fn next(&self, share: f64, what: &'static str) -> Result<()> {
        let done = { let mut d = self.done.lock(); *d += (0.97 - *d) * share; *d };
        if let Some(t) = &self.told {
            let _ = t.send((done, what));
        }
        self.on()
    }
}
const CANCELLED: &str = "cancelled: no LUT was written";
/// Numbers of a fixed seed from 0 to 1 (SplitMix64, as Java's `SplittableRandom` has it).
struct Numbers(u64);
impl Numbers {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
    fn gauss(&mut self) -> f32 {
        (-2.0 * (1.0 - self.next()).max(1e-9).ln()).sqrt() * (std::f32::consts::TAU * self.next()).cos()
    }
}
/// What a clip's transform and grade make of codes, in floats of 32 bits.
pub(crate) struct Codes {
    project: ProjectRef,
    seq: SequenceRef,
    clip: Clip,
    output: Option<String>,
    wait: Arc<Wait>,
    plans: parking_lot::Mutex<std::collections::HashMap<u32, Arc<pn_render::Plan>>>,
}
impl Codes {
    pub(crate) fn new(app: &App, seq: &SequenceRef, clip: &Clip, output: Option<&str>, wait: &Arc<Wait>) -> Codes {
        Codes { project: app.project(), seq: seq.clone(), clip: clip.clone(), output: output.map(str::to_string), wait: wait.clone(), plans: Default::default() }
    }
    pub(crate) fn of(&self, codes: &[C]) -> Result<Vec<C>> {
        self.at(codes.len(), |i| codes[i])
    }
    /// Of `n` codes, which are told as they are needed.
    fn at(&self, n: usize, code: impl Fn(usize) -> C + Sync) -> Result<Vec<C>> {
        const W: usize = 2048;
        const MOST: usize = W * 512;
        let mut out: Vec<C> = Vec::with_capacity(n);
        let mut from = 0;
        while from < n {
            self.wait.on()?;
            let many = (n - from).min(MOST);
            let h = many.div_ceil(W).max(2) as u32;
            let plan = match self.plans.lock().get(&h) {
                Some(p) => p.clone(),
                None => Arc::new(codes_plan(&self.project, &self.seq, &self.clip, (W as u32, h), self.output.as_deref())?),
            };
            self.plans.lock().insert(h, plan.clone());
            let mut pb = pn_media::PixelBuffer::new(W as u32, h, pn_gpu::fourcc(b"RGfA"))?;
            pb.map_write(0, |d, bpr| {
                d.par_chunks_mut(bpr).enumerate().for_each(|(y, row)| {
                    for x in 0..W.min(many.saturating_sub(y * W)) {
                        let v = code(from + y * W + x);
                        for (k, f) in [v[0], v[1], v[2], 1.0].iter().enumerate() {
                            row[x * 16 + k * 4..x * 16 + k * 4 + 4].copy_from_slice(&f.to_le_bytes())
                        }
                    }
                })
            })?;
            let pb = pb.freeze();
            let tex = pb.texture(0, pn_gpu::fmt::RGBA32F)?;
            let f = Arc::new(pn_media::VideoFrame {
                pb,
                index: 0,
                pts: Time::ZERO,
                dur: Time::SECOND,
                crop: [0.0, 0.0, W as f32, h as f32],
                layout: pn_media::Layout::Rgba,
                color: Default::default(),
                planes: vec![tex],
                concealed: false,
            });
            // (an HDR picture and a log need more than the eleven bits of a half float: a table and its measure went through them, and it said more than it was off by)
            let img = pn_gpu::autorelease(|| pn_render::render_image_in(&pn_gpu::gpu().background, &plan, &move |_: &pn_render::Need| Some(f.clone()), pn_gpu::fmt::RGBA32F))?.0;
            out.par_extend(img.px[..many].par_iter().map(|q| [q[0], q[1], q[2]]));
            from += many
        }
        Ok(out)
    }
}
/// How the values of a table are seen: as the display of the output shows them, or through a monitor that converts them by itself (log), which is the conversion of Pounce.
pub(crate) struct Eye {
    pub lab: Lab,
    pub through: Option<Codes>,
    /// The values are codes of a signal from 0 to 1 (a camera's log, HLG): a monitor cuts what is beyond.
    pub signal: bool,
    pub wait: Arc<Wait>,
}
impl Eye {
    fn lab(&self, v: C) -> C {
        self.lab.at([v[0].clamp(0.0, 1.0), v[1].clamp(0.0, 1.0), v[2].clamp(0.0, 1.0), 1.0]).map(|x| x as f32)
    }
    fn held(&self, v: C) -> C {
        if self.signal || self.through.is_none() { v.map(|x| x.clamp(0.0, 1.0)) } else { v }
    }
    /// L*a*b* of values.
    fn of(&self, n: usize, v: impl Fn(usize) -> C + Sync) -> Result<Vec<C>> {
        match &self.through {
            // (a million at a time: who cancels waits for no more)
            None => {
                let mut out = Vec::with_capacity(n);
                for from in (0..n).step_by(1 << 20) {
                    self.wait.on()?;
                    out.par_extend((from..n.min(from + (1 << 20))).into_par_iter().with_min_len(4096).map(|i| self.lab(v(i))))
                }
                Ok(out)
            }
            Some(c) => Ok(c.at(n, |i| self.held(v(i)))?.par_iter().with_min_len(4096).map(|s| self.lab(*s)).collect()),
        }
    }
}
fn apart(a: C, b: C) -> f32 {
    if a == b { 0.0 } else { de2000(a.map(f64::from), b.map(f64::from)) as f32 }
}
/// How a reader makes a colour of the points around it. A .cube does not say; Pounce and programs of grading read in tetrahedra, many monitors and boxes in cubes (trilinear).
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Read {
    Tetrahedra,
    Cubes,
}
/// The points of a cell that a place in it is read from, by their offset in the table, and their shares.
fn shares(n: usize, f: C, read: Read) -> ([u32; 8], [f32; 8]) {
    let (mut at, mut w) = ([0u32; 8], [0.0f32; 8]);
    let step = [1usize, n, n * n];
    match read {
        Read::Cubes => {
            for k in 0..8usize {
                let b = [k & 1, k >> 1 & 1, k >> 2 & 1];
                at[k] = (0..3).map(|c| b[c] * step[c]).sum::<usize>() as u32;
                w[k] = (0..3).map(|c| if b[c] == 1 { f[c] } else { 1.0 - f[c] }).product()
            }
        }
        Read::Tetrahedra => {
            let mut o = [0usize, 1, 2];
            o.sort_by(|a, b| f[*b].total_cmp(&f[*a]));
            w[0] = 1.0 - f[o[0]];
            let mut q = 0;
            for k in 0..3 {
                q += step[o[k]];
                at[k + 1] = q as u32;
                w[k + 1] = if k < 2 { f[o[k]] - f[o[k + 1]] } else { f[o[2]] }
            }
        }
    }
    (at, w)
}
/// Into how many parts a cell of a table of n points is divided.
fn sub_of(n: usize) -> usize {
    ((PLACES - 1) as f64 / (n - 1) as f64).round().max(3.0) as usize
}
/// The places of a table: a lattice of `sub` parts a side in every one of its cells, behind its curves, with what the grade makes of them as it is seen.
struct Lattice {
    n: usize,
    sub: usize,
    m: usize,
    /// Of each channel at each of the m places of an axis: its code is one that the footage has.
    inside: Vec<[bool; 3]>,
    want: Vec<C>,
    lab: Vec<C>,
    /// Places beside those of the lattice, in the table's own 0 to 1 (`search` found the table far off there): their colours stand behind those of the lattice.
    more: Vec<C>,
    /// The points whose three places are the same stand for greys: there is no curve in front of the table.
    greys: bool,
}
impl Lattice {
    fn axes(n: usize, sub: usize, curve: Option<&[C]>, of: [f32; 2]) -> (Vec<C>, Vec<[bool; 3]>) {
        let m = (n - 1) * sub + 1;
        let code: Vec<C> = (0..m).map(|i| { let x = i as f32 / (m - 1) as f32; std::array::from_fn(|k| curve.map_or(x, |c| straight(c, k, x))) }).collect();
        // (the first place below black is held to what it is as well: the cell there begins outside of the footage and ends inside)
        let inside = code.iter().map(|c| c.map(|v| (of[0] - 1e-6..=of[1] + 1e-6).contains(&v))).collect();
        (code, inside)
    }
    fn new(n: usize, curve: Option<&[C]>, of: [f32; 2], grade: &Codes, eye: &Eye) -> Result<Lattice> {
        let sub = sub_of(n);
        let m = (n - 1) * sub + 1;
        let (code, inside) = Lattice::axes(n, sub, curve, of);
        let want = grade.at(m * m * m, |j| [code[j % m][0], code[j / m % m][1], code[j / m / m][2]])?;
        let want: Vec<C> = if eye.signal { want.into_par_iter().map(|v| eye.held(v)).collect() } else { want };
        let lab = eye.of(want.len(), |i| want[i])?;
        Ok(Lattice { n, sub, m, inside, want, lab, more: vec![], greys: curve.is_none() })
    }
    fn add(&mut self, places: Vec<(C, C, C)>) {
        for (p, want, lab) in places {
            self.more.push(p);
            self.want.push(want);
            self.lab.push(lab)
        }
    }
    fn whole(&self) -> usize {
        self.m * self.m * self.m
    }
    /// The same places for a table of other points, where its cells divide these.
    fn of_points(mut self, n: usize) -> Lattice {
        assert_eq!((self.m - 1) % (n - 1), 0);
        (self.n, self.sub) = (n, (self.m - 1) / (n - 1));
        self
    }
    fn points(&self) -> Vec<C> {
        let (n, s, m) = (self.n, self.sub, self.m);
        (0..n * n * n).map(|i| self.want[((i / n / n) * m * m + (i / n % n) * m + i % n) * s]).collect()
    }
    fn counts(&self, j: usize) -> f32 {
        let m = self.m;
        if j >= self.whole() {
            return 1.0;
        }
        if self.inside[j % m][0] && self.inside[j / m % m][1] && self.inside[j / m / m][2] { 1.0 } else { OUTSIDE }
    }
    fn patterns(&self, read: Read) -> Vec<([u32; 8], [f32; 8])> {
        let s = self.sub + 1;
        let own = (0..s * s * s).map(|i| shares(self.n, [i % s, i / s % s, i / s / s].map(|v| v as f32 / self.sub as f32), read));
        let within = |p: &C| { let q = p.map(|v| v * (self.n - 1) as f32); q.map(|v| v - (v as usize).min(self.n - 2) as f32) };
        own.chain(self.more.iter().map(|p| shares(self.n, within(p), read))).collect()
    }
    /// The first point of the cell of a place, and which of the patterns of a cell it has.
    fn cell(&self, j: usize) -> (u32, u32) {
        let (m, s, n) = (self.m, self.sub, self.n);
        if let Some(k) = j.checked_sub(self.whole()) {
            let i = self.more[k].map(|v| ((v * (n - 1) as f32) as usize).min(n - 2));
            return ((i[2] * n * n + i[1] * n + i[0]) as u32, ((s + 1) * (s + 1) * (s + 1) + k) as u32);
        }
        let p = [j % m, j / m % m, j / m / m];
        let i = p.map(|v| (v / s).min(n - 2));
        let f: [usize; 3] = std::array::from_fn(|k| p[k] - i[k] * s);
        ((i[2] * n * n + i[1] * n + i[0]) as u32, ((f[2] * (s + 1) + f[1]) * (s + 1) + f[0]) as u32)
    }
    /// What the table says there.
    fn got(&self, table: &[C], pat: &[([u32; 8], [f32; 8])], j: usize, read: Read) -> C {
        let (at, p) = self.cell(j);
        let (o, w) = &pat[p as usize];
        let mut v = [0.0f32; 3];
        for k in 0..if read == Read::Cubes { 8 } else { 4 } {
            let t = table[(at + o[k]) as usize];
            (0..3).for_each(|c| v[c] += t[c] * w[k])
        }
        v
    }
    /// CIEDE2000 at every place.
    fn off(&self, table: &[C], eye: &Eye, read: Read) -> Result<Vec<f32>> {
        let pat = self.patterns(read);
        let mut out = Vec::with_capacity(self.want.len());
        for from in (0..self.want.len()).step_by(1 << 20) {
            let n = (self.want.len() - from).min(1 << 20);
            let seen = eye.of(n, |i| self.got(table, &pat, from + i, read))?;
            out.par_extend(seen.par_iter().zip(&self.lab[from..from + n]).with_min_len(4096).map(|(a, b)| apart(*a, *b)))
        }
        Ok(out)
    }
    /// The same at some of them.
    fn off_at(&self, table: &[C], pat: &[([u32; 8], [f32; 8])], at: &[u32], eye: &Eye, read: Read) -> Result<Vec<f32>> {
        let seen = eye.of(at.len(), |i| self.got(table, pat, at[i] as usize, read))?;
        Ok(seen.par_iter().zip(at).with_min_len(1024).map(|(a, j)| apart(*a, self.lab[*j as usize])).collect())
    }
}
fn most(v: impl IndexedParallelIterator<Item = f32>) -> f32 {
    v.reduce(|| 0.0, f32::max)
}
/// The square of CIEDE2000 around a colour by differences in L*, a* and b* (CIE 142-2001: its weights at that colour): a, b, c of the diagonal, then ab, ac, bc.
fn lab_metric(lab: C) -> [f64; 6] {
    let [l, a, b] = lab.map(f64::from);
    let p7 = |c: f64| { let c = c.powi(7); (c / (c + 25f64.powi(7))).sqrt() };
    let g = 1.0 + 0.5 * (1.0 - p7(a.hypot(b)));
    let (a1, c) = (a * g, (a * g).hypot(b));
    let (ca, sa) = if c > 1e-6 { (a1 / c, b / c) } else { (1.0, 0.0) };
    let h = sa.atan2(ca).to_degrees().rem_euclid(360.0);
    let r = |d: f64| d.to_radians().cos();
    let t = 1.0 - 0.17 * r(h - 30.0) + 0.24 * r(2.0 * h) + 0.32 * r(3.0 * h + 6.0) - 0.20 * r(4.0 * h - 63.0);
    let l50 = (l - 50.0).powi(2);
    let (sl, sc, sh) = (1.0 + 0.015 * l50 / (20.0 + l50).sqrt(), 1.0 + 0.045 * c, 1.0 + 0.015 * c * t);
    let rt = -(60.0 * (-((h - 275.0) / 25.0).powi(2)).exp()).to_radians().sin() * 2.0 * p7(c);
    // chroma and hue as sums of a and b
    let (u, v) = ([ca * g / sc, sa / sc], [-sa * g / sh, ca / sh]);
    [1.0 / (sl * sl), u[0] * u[0] + v[0] * v[0] + rt * u[0] * v[0], u[1] * u[1] + v[1] * v[1] + rt * u[1] * v[1], 0.0, 0.0, u[0] * u[1] + v[0] * v[1] + 0.5 * rt * (u[0] * v[1] + u[1] * v[0])]
}
/// The same by differences of the values of a table: `steps` are the L*a*b* a step `h` of each channel away.
fn metric(lab: C, steps: [C; 3], h: C) -> [f32; 6] {
    let q = lab_metric(lab);
    let j: [[f64; 3]; 3] = std::array::from_fn(|k| std::array::from_fn(|i| ((steps[k][i] - lab[i]) / h[k]) as f64));
    let m = |a: &[f64; 3], b: &[f64; 3]| q[0] * a[0] * b[0] + q[1] * a[1] * b[1] + q[2] * a[2] * b[2] + q[5] * (a[1] * b[2] + a[2] * b[1]);
    [m(&j[0], &j[0]), m(&j[1], &j[1]), m(&j[2], &j[2]), m(&j[0], &j[1]), m(&j[0], &j[2]), m(&j[1], &j[2])].map(|x| x as f32)
}
fn times(m: &[f32; 6], d: C) -> C {
    [m[0] * d[0] + m[3] * d[1] + m[4] * d[2], m[3] * d[0] + m[1] * d[1] + m[5] * d[2], m[4] * d[0] + m[5] * d[1] + m[2] * d[2]]
}
fn long(m: &[f32; 6], d: C) -> f32 {
    let q = times(m, d);
    (q[0] * d[0] + q[1] * d[1] + q[2] * d[2]).max(0.0).sqrt()
}
/// A step of a channel that stays within 0 to 1.
fn step(v: f32) -> f32 {
    if v + 0.004 <= 1.0 { 0.004 } else { -0.004 }
}
/// The metrics at values that the grade makes (`want`, `lab`).
fn metrics(eye: &Eye, want: &[C], lab: &[C]) -> Result<Vec<[f32; 6]>> {
    let near = |k: usize| eye.of(want.len(), |i| { let mut v = eye.held(want[i]); v[k] += step(v[k]); v });
    let (r, g, b) = (near(0)?, near(1)?, near(2)?);
    Ok((0..want.len()).into_par_iter().with_min_len(1024).map(|i| metric(lab[i], [r[i], g[i], b[i]], eye.held(want[i]).map(step))).collect())
}

/// A place that a fit goes by.
struct Place {
    at: u32,
    pattern: u32,
    /// What is left of the difference where nothing has moved yet.
    rest: C,
    want: C,
    m: [f32; 6],
    counts: f32,
}
/// Values of a table nearest to the grade at its worst: the places that are off by more than a part of the worst, and all that the points around them touch, again and again with what is
/// farther off counting more (C. Lawson's weights), each time by conjugate gradients in the distance of CIEDE2000 around each colour. Where a display or the signal of a
/// monitor is at its end a value may go past it: what is read between the points is nearer then, and is cut there.
/// What comes out is not worse than `start` at the places; with it how far each place is off (`Lattice::counts` times).
/// `known`: that of `start`, at as many of the first places as it was measured at.
fn fitted(x: &Lattice, start: Vec<C>, known: Vec<f32>, eye: &Eye, read: Read, wait: &Wait) -> Result<(Vec<C>, Vec<f32>)> {
    // (one that is fitted already is fitted to some places more)
    let (stages, rounds) = if known.is_empty() { (5, 24) } else { (2, 12) };
    const STEPS: usize = 8;
    const LIVE: usize = 2_000_000;
    let pat = x.patterns(read);
    let corners = if read == Read::Cubes { 8 } else { 4 };
    let n3 = start.len();
    // (a cell of a table of few points has many places: every second one a side, or third, is enough to go by, and all of them tell how far it has come)
    let stride = (x.sub / 3).max(1);
    let m = x.m;
    let sparse = |j: usize| j >= x.whole() || [j % m, j / m % m, j / m / m].iter().all(|p| p % stride == 0);
    let mut table = start;
    let mut e = if known.is_empty() {
        let mut e = x.off(&table, eye, read)?;
        e.par_iter_mut().enumerate().for_each(|(j, e)| *e *= x.counts(j));
        e
    } else {
        let mut e = known;
        let rest: Vec<u32> = (e.len() as u32..x.want.len() as u32).collect();
        e.extend(x.off_at(&table, &pat, &rest, eye, read)?.iter().zip(&rest).map(|(e, j)| e * x.counts(*j as usize)));
        e
    };
    let mut worst = most(e.par_iter().copied());
    for _ in 0..stages {
        if worst < 0.25 {
            break;
        }
        // the points that move: those around places that are off
        let mut limit = 0.4 * worst;
        let (moves, live) = loop {
            wait.on()?;
            let mut moves = vec![false; n3];
            let hot: Vec<u32> = e.par_iter().enumerate().filter(|(_, e)| **e > limit).map(|(j, _)| j as u32).collect();
            for j in hot {
                let (at, p) = x.cell(j as usize);
                let (o, w) = &pat[p as usize];
                (0..corners).filter(|k| w[*k] > 0.0).for_each(|k| moves[(at + o[k]) as usize] = true)
            }
            // (greys stay what the grade makes of them: an eye sees a tint there first, also one that a display does not show and that comes out when the picture is made darker behind the table)
            if x.greys {
                (0..x.n).for_each(|i| moves[i * (x.n * x.n + x.n + 1)] = false)
            }
            let live: Vec<u32> = (0..e.len() as u32)
                .into_par_iter()
                .with_min_len(1 << 14)
                .filter(|j| {
                    let (at, p) = x.cell(*j as usize);
                    let (o, w) = &pat[p as usize];
                    (0..corners).any(|k| moves[(at + o[k]) as usize] && w[k] > 0.0)
                })
                .collect();
            if live.len() <= LIVE || limit > 0.8 * worst {
                break (moves, live);
            }
            limit *= 1.2
        };
        let all_of_them = live;
        let live: Vec<u32> = all_of_them.par_iter().copied().filter(|j| sparse(*j as usize) || e[*j as usize] > 0.6 * worst).collect();
        // their numbers among those that move
        let mut slot = vec![u32::MAX; n3];
        let mut many = 0u32;
        for (s, m) in slot.iter_mut().zip(&moves) {
            if *m {
                (*s, many) = (many, many + 1)
            }
        }
        let many = many as usize;
        wait.on()?;
        let want: Vec<C> = live.par_iter().map(|j| x.want[*j as usize]).collect();
        let lab: Vec<C> = live.par_iter().map(|j| x.lab[*j as usize]).collect();
        let m = metrics(eye, &want, &lab)?;
        let places: Vec<Place> = live
            .par_iter()
            .zip(&want)
            .zip(&m)
            .map(|((j, w), m)| {
                let (at, pattern) = x.cell(*j as usize);
                let (got, w) = (x.got(&table, &pat, *j as usize, read), eye.held(*w));
                Place { at, pattern, rest: std::array::from_fn(|k| w[k] - got[k]), want: w, m: *m, counts: x.counts(*j as usize) }
            })
            .collect();
        // how far each is moved by `d`
        let moved = |d: &[C], s: &Place| -> C {
            let (o, w) = &pat[s.pattern as usize];
            let mut v = [0.0f32; 3];
            for k in 0..corners {
                let t = slot[(s.at + o[k]) as usize];
                if t != u32::MAX {
                    let q = d[t as usize];
                    (0..3).for_each(|c| v[c] += q[c] * w[k])
                }
            }
            v
        };
        let ends = eye.signal || eye.through.is_none();
        // what is off as it is seen: a value past an end of the display is that end
        let left = |d: &[C], s: &Place| -> C {
            let v = moved(d, s);
            std::array::from_fn(|k| { let r = s.rest[k] - v[k]; if ends { s.want[k] - (s.want[k] - r).clamp(0.0, 1.0) } else { r } })
        };
        // as it is seen, and by how much the square around its colour is wrong of it (it is right of what is little off)
        let seen = |d: &[C]| -> Result<Vec<(f32, f32)>> {
            let got = eye.of(places.len(), |i| { let (s, r) = (&places[i], left(d, &places[i])); std::array::from_fn(|k| s.want[k] - r[k]) })?;
            Ok(places
                .par_iter()
                .zip(&lab)
                .zip(&got)
                .with_min_len(1024)
                .map(|((s, l), g)| {
                    let (near, is) = (long(&s.m, left(d, s)), apart(*g, *l));
                    (is * s.counts, if near > 1e-3 { (is / near).clamp(0.2, 5.0) } else { 1.0 })
                })
                .collect())
        };
        let mut d = vec![[0.0f32; 3]; many];
        let mut off = seen(&d)?;
        let top = |e: &[(f32, f32)]| most(e.par_iter().map(|e| e.0));
        let mut now_at = top(&off);
        let mut stood = 0;
        let mut weight = vec![1.0f32; places.len()];
        // (held to where it was: a point that no place asks stays there)
        let hold = 1.0f32;
        for _ in 0..rounds {
            wait.on()?;
            let t = top(&off).max(1e-6);
            // (where that brings nothing more, by a power of how far off each is now, and a higher one every time: what is nearly the worst counts with it, all else hardly)
            let power = [0, 6, 12, 24, 48][stood.min(4)];
            weight.par_iter_mut().zip(&off).for_each(|(w, e)| *w = if power == 0 { (*w * (e.0 / t).max(0.03)).max(1e-9) } else { (e.0 / t).powi(power).max(1e-9) });
            let all = weight.par_iter().map(|w| *w as f64).sum::<f64>() / weight.len().max(1) as f64;
            weight.par_iter_mut().for_each(|w| *w = (*w as f64 / all) as f32);
            // (a channel that is at the end of the display, and which the table puts past it, is right)
            let right: Vec<[bool; 3]> = places.par_iter().map(|s| { let v = moved(&d, s); std::array::from_fn(|k| ends && { let g = s.want[k] - (s.rest[k] - v[k]); s.want[k] <= 0.0 && g < 0.0 || s.want[k] >= 1.0 && g > 1.0 }) }).collect();
            let pull = |v: &[C], rest: bool| -> Vec<C> {
                let parts = rayon::current_num_threads().max(1);
                let len = places.len().div_ceil(parts).max(1);
                let sums: Vec<Vec<C>> = places
                    .par_chunks(len)
                    .enumerate()
                    .map(|(c, part)| {
                        let mut o = vec![[0.0f32; 3]; many];
                        for (i, s) in part.iter().enumerate() {
                            let (w, r) = (weight[c * len + i] * off[c * len + i].1.powi(2), right[c * len + i]);
                            let g = moved(v, s);
                            let q = times(&s.m, std::array::from_fn(|k| if r[k] { 0.0 } else if rest { s.rest[k] - g[k] } else { g[k] }));
                            let (at, share) = &pat[s.pattern as usize];
                            for k in 0..corners {
                                let t = slot[(s.at + at[k]) as usize];
                                if t != u32::MAX && share[k] > 0.0 {
                                    let o = &mut o[t as usize];
                                    (0..3).filter(|c| !r[*c]).for_each(|c| o[c] += q[c] * share[k] * w)
                                }
                            }
                        }
                        o
                    })
                    .collect();
                (0..many).into_par_iter().with_min_len(1024).map(|i| std::array::from_fn(|k| sums.iter().map(|s| s[i][k]).sum::<f32>() + if rest { -hold * v[i][k] } else { hold * v[i][k] })).collect()
            };
            let dot = |a: &[C], b: &[C]| -> f64 { a.par_iter().zip(b).with_min_len(1024).map(|(a, b)| (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) as f64).sum() };
            let mut to = d.clone();
            let mut r = pull(&to, true);
            let mut p = r.clone();
            let mut rr = dot(&r, &r);
            for _ in 0..STEPS {
                if rr <= 1e-20 {
                    break;
                }
                wait.on()?;
                let ap = pull(&p, false);
                let a = (rr / dot(&p, &ap).max(1e-30)) as f32;
                for i in 0..many {
                    (0..3).for_each(|k| {
                        to[i][k] += a * p[i][k];
                        r[i][k] -= a * ap[i][k]
                    })
                }
                let new = dot(&r, &r);
                let b = (new / rr) as f32;
                p.iter_mut().zip(&r).for_each(|(p, r)| (0..3).for_each(|k| p[k] = r[k] + b * p[k]));
                rr = new
            }
            // as far towards it as the worst falls
            stood += 1;
            for part in [1.0f32, 0.5, 0.2] {
                let q: Vec<C> = d.iter().zip(&to).map(|(d, t)| std::array::from_fn(|k| d[k] + part * (t[k] - d[k]))).collect();
                let e = seen(&q)?;
                let t = top(&e);
                if t < now_at {
                    if t < 0.995 * now_at {
                        stood = 0
                    }
                    (d, off, now_at) = (q, e, t);
                    break;
                }
            }
            if stood == 4 {
                break;
            }
        }
        let mut next = table.clone();
        for (i, s) in slot.iter().enumerate().filter(|s| *s.1 != u32::MAX) {
            (0..3).for_each(|k| next[i][k] += d[*s as usize][k])
        }
        let now = x.off_at(&next, &pat, &all_of_them, eye, read)?;
        let mut then = e.clone();
        all_of_them.iter().zip(&now).for_each(|(j, v)| then[*j as usize] = v * x.counts(*j as usize));
        let w = most(then.par_iter().copied());
        if w >= worst {
            break;
        }
        let little = w > 0.97 * worst;
        (table, e, worst) = (next, then, w);
        if little {
            break;
        }
    }
    Ok((table, e))
}
/// The table of half as many cells said by twice as many: read in tetrahedra the same colours everywhere (those of a cell are made of those of its eight parts, and what is new lies in the
/// middle of an edge of one).
fn finer(n: usize, t: &[C]) -> Vec<C> {
    let m = 2 * n - 1;
    (0..m * m * m)
        .map(|i| {
            let p = [i % m, i / m % m, i / m / m];
            let at = |q: [usize; 3]| (q[2] * n + q[1]) * n + q[0];
            let (low, high) = (t[at(p.map(|v| v / 2))], t[at(p.map(|v| v.div_ceil(2)))]);
            std::array::from_fn(|k| 0.5 * (low[k] + high[k]))
        })
        .collect()
}
/// Curves that put the points of a table where it is off most: in every slab of cells of every channel the worst becomes alike. Made of what is known of the grade on the places of an even
/// lattice (`x`), nothing is rendered for it; where the footage begins at black, hardly a point is left below it.
fn evened(x: &Lattice, n: usize, eye: &Eye, wait: &Wait) -> Result<Vec<C>> {
    const ROUNDS: usize = 40;
    let m = x.m;
    let fine = pc::Lut { n: m, table: x.want.clone(), ..Default::default() };
    // places to measure at: a ninth of the lattice, and more of them on the faces of the footage, where colours are most colourful
    let ends: [[usize; 2]; 3] = std::array::from_fn(|k| [x.inside.iter().position(|v| v[k]).unwrap_or(0), x.inside.iter().rposition(|v| v[k]).unwrap_or(m - 1)]);
    let at: Vec<u32> = (0..(m * m * m) as u32)
        .into_par_iter()
        .filter(|j| {
            let j = *j as usize;
            let p = [j % m, j / m % m, j / m / m];
            let face = (0..3).any(|k| p[k] == ends[k][0] || p[k] == ends[k][1]);
            if face { (p[0] + p[1] + p[2]) % 2 == 1 } else { (p[0] + 3 * p[1] + 5 * p[2]) % 9 == 4 }
        })
        .collect();
    let want: Vec<C> = at.par_iter().map(|j| x.want[*j as usize]).collect();
    let lab: Vec<C> = at.par_iter().map(|j| x.lab[*j as usize]).collect();
    let metric = metrics(eye, &want, &lab)?;
    let mut curve: Vec<C> = (0..CURVE).map(|i| [i as f32 / (CURVE - 1) as f32; 3]).collect();
    let mut best: Option<(f32, Vec<C>)> = None;
    let mut close = vec![[1.0f64; 3]; CURVE];
    for _ in 0..ROUNDS {
        wait.on()?;
        let axis: Vec<C> = (0..n).map(|i| std::array::from_fn(|k| straight(&curve, k, i as f32 / (n - 1) as f32))).collect();
        let table: Vec<C> = (0..n * n * n).into_par_iter().with_min_len(1024).map(|i| fine.sample([axis[i % n][0], axis[i / n % n][1], axis[i / n / n][2]])).collect();
        let t = pc::Lut { n, table, ..Default::default() };
        // each place behind the curves: in which slab, and where in it
        let there: Vec<C> = (0..m).map(|i| std::array::from_fn(|k| bent(&curve, k, i as f32 / (m - 1) as f32))).collect();
        let slabs = at
            .par_chunks(1 << 14)
            .enumerate()
            .map(|(c, part)| {
                let mut s = vec![[0.0f32; 3]; n - 1];
                for (i, j) in part.iter().enumerate() {
                    let (i, j) = (c * (1 << 14) + i, *j as usize);
                    let p = [there[j % m][0], there[j / m % m][1], there[j / m / m][2]];
                    let (w, g) = (eye.held(want[i]), eye.held(t.sample(p)));
                    let e = long(&metric[i], std::array::from_fn(|k| w[k] - g[k])) * x.counts(j);
                    for k in 0..3 {
                        let q = ((p[k] * (n - 1) as f32) as usize).min(n - 2);
                        s[q][k] = s[q][k].max(e)
                    }
                }
                s
            })
            .reduce(|| vec![[0.0f32; 3]; n - 1], |mut a, b| { a.iter_mut().zip(b).for_each(|(a, b)| (0..3).for_each(|k| a[k] = a[k].max(b[k]))); a });
        let worst = slabs.iter().flatten().fold(0.0f32, |a, b| a.max(*b));
        if best.as_ref().is_none_or(|b| worst < b.0) {
            best = Some((worst, curve.clone()))
        }
        for (d, c) in close.iter_mut().zip(&curve) {
            for k in 0..3 {
                let s = ((c[k] * (n - 1) as f32) as usize).min(n - 2);
                let near = [s.saturating_sub(1), s, (s + 1).min(n - 2)].map(|j| slabs[j][k] as f64).iter().sum::<f64>() / 3.0;
                d[k] *= (near / worst.max(1e-6) as f64).max(0.02).powf(0.35)
            }
        }
        for k in 0..3 {
            let mean = close.iter().map(|d| d[k]).sum::<f64>() / CURVE as f64;
            close.iter_mut().for_each(|d| d[k] /= mean);
            let mut sum = vec![0.0f64; CURVE];
            (1..CURVE).for_each(|i| sum[i] = sum[i - 1] + 0.5 * (close[i][k] + close[i - 1][k]) + 0.03);
            (0..CURVE).for_each(|i| curve[i][k] = (sum[i] / sum[CURVE - 1]) as f32)
        }
    }
    Ok(best.expect("a round").1)
}

/// From here on a table is far off whatever is done, and it is not worth a second to make it a tenth nearer: an export stays within three.
const FAR: f32 = 4.0;
/// How far a table is from the grade that it stands for, in CIEDE2000.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Off {
    /// The most found, and the code where it is.
    pub worst: f32,
    pub at: C,
}
/// A table with what is known of it.
pub(crate) struct Made {
    pub lut: pc::Lut,
    /// Read in tetrahedra, and in cubes.
    pub off: [Off; 2],
    /// Over random colours of the footage, in tetrahedra.
    pub mean: f64,
    /// Of how many colours.
    pub colours: usize,
}
/// What a table is asked for.
pub(crate) struct Ask {
    pub n: usize,
    /// With curves in front of it.
    pub shaper: bool,
    /// The points are what the grade makes of them, and no more: a table for log monitoring, a plain conversion, light.
    pub plain: bool,
    /// The codes of the footage (`recorded`).
    pub of: [f32; 2],
}
/// What a search found.
struct Found {
    off: Off,
    colours: usize,
    /// Places that are nearly as far off.
    hot: Vec<C>,
}
/// What a table is measured with.
struct Measure<'a> {
    grade: &'a Codes,
    eye: &'a Eye,
    of: [f32; 2],
}
impl Measure<'_> {
    /// The code of a place in a table's own 0 to 1.
    fn code(&self, curve: Option<&[C]>, p: C) -> C {
        std::array::from_fn(|k| curve.map_or(p[k], |c| straight(c, k, p[k])).clamp(self.of[0], self.of[1]))
    }
    /// What the grade makes of places, and how it is seen.
    fn want(&self, curve: Option<&[C]>, p: &[C]) -> Result<(Vec<C>, Vec<C>)> {
        let want = self.grade.at(p.len(), |i| self.code(curve, p[i]))?;
        let lab = self.eye.of(want.len(), |i| want[i])?;
        Ok((want, lab))
    }
    fn apart(&self, n: usize, table: &[C], curve: Option<&[C]>, p: &[C], read: Read) -> Result<Vec<f32>> {
        let (want, got) = (self.want(curve, p)?.1, self.eye.of(p.len(), |i| read_at(n, table, p[i], read))?);
        Ok(want.par_iter().zip(&got).map(|(a, b)| apart(*a, *b)).collect())
    }
    /// Over random colours of the footage.
    fn mean(&self, n: usize, table: &[C], curve: Option<&[C]>) -> Result<f64> {
        let mut g = Numbers(0x9e37_79b9_7f4a_7c15);
        let random: Vec<C> = (0..RANDOM).map(|_| std::array::from_fn(|k| { let c = self.of[0] + (self.of[1] - self.of[0]) * g.next(); curve.map_or(c, |q| bent(q, k, c)) })).collect();
        let e = self.apart(n, table, curve, &random, Read::Tetrahedra)?;
        Ok(e.iter().map(|v| *v as f64).sum::<f64>() / e.len() as f64)
    }
    /// The worst of a table: from the places of its cells (`first`), around the 512 worst that lie apart, then around fewer of them, with steps of every length from a thousandth of a cell to one and a half in one, two or
    /// three channels, until none of them grows any more.
    /// `short`: one on the way, which is asked where a table is off and not by how much at most.
    fn search(&self, x: &Lattice, table: &[C], curve: Option<&[C]>, first: &[f32], read: Read, short: bool) -> Result<Found> {
        const SEEDS: usize = 512;
        const ROUNDS: usize = 30;
        const BLOCKS: usize = 40;
        let n = x.n;
        let cell = 1.0 / (n - 1) as f32;
        let end = |v: f32| -> C { std::array::from_fn(|k| curve.map_or(v, |c| bent(c, k, v))) };
        let (lo, hi) = (end(self.of[0]), end(self.of[1]));
        let m = x.m;
        // the worst place of each block of cells
        let place = |j: usize| [j % m, j / m % m, j / m / m].map(|v| v as f32 / (m - 1) as f32);
        type Seeds = Vec<(f32, C)>;
        let none = || -> Seeds { vec![(0.0, [0.0; 3]); BLOCKS * BLOCKS * BLOCKS] };
        let block = |p: &C| { let i = p.map(|v| ((v * BLOCKS as f32) as usize).min(BLOCKS - 1)); (i[2] * BLOCKS + i[1]) * BLOCKS + i[0] };
        let worse = |mut a: Seeds, b: Seeds| -> Seeds { a.iter_mut().zip(b).for_each(|(a, b)| if b.0 > a.0 { *a = b }); a };
        let own = first[..x.whole()]
            .par_chunks(1 << 18)
            .enumerate()
            .map(|(c, part)| {
                let mut seeds = none();
                for (j, e) in part.iter().enumerate().map(|(i, e)| (c * (1 << 18) + i, *e)).filter(|(j, e)| *e > 0.0 && x.counts(*j) == 1.0) {
                    let p = place(j);
                    let b = &mut seeds[block(&p)];
                    if e > b.0 {
                        *b = (e, p)
                    }
                }
                seeds
            })
            .reduce(none, worse);
        self.eye.wait.on()?;
        // and colours between the places: anywhere, on the ends of the codes, and close beside the points of the table, where a narrow edge hides from places that lie on them
        let seed = 0x2545_f491_4f6c_dd1d ^ (read == Read::Cubes) as u64;
        let besides: Vec<C> = (0..if short { 64 } else { 256u64 })
            .into_par_iter()
            .flat_map_iter(|part| {
                let mut g = Numbers(seed ^ (part + 1) << 32);
                (0..1 << 12).map(move |_| {
                    std::array::from_fn(|k| {
                        let (w, v) = (g.next(), lo[k] + (hi[k] - lo[k]) * g.next());
                        if w < 0.4 { v } else if w < 0.55 { lo[k] } else if w < 0.7 { hi[k] } else { let d = cell * 0.5 * 10f32.powf(-4.0 * g.next()); ((v / cell).round() * cell + if w < 0.85 { d } else { -d }).clamp(lo[k], hi[k]) }
                    })
                })
            })
            .collect();
        let mut more = none();
        for (p, e) in besides.iter().zip(self.apart(n, table, curve, &besides, read)?) {
            let b = &mut more[block(p)];
            if e > b.0 {
                *b = (e, *p)
            }
        }
        let mut seeds = worse(own, more);
        self.eye.wait.on()?;
        let mut g = Numbers(seed);
        seeds.sort_by(|a, b| b.0.total_cmp(&a.0));
        seeds.truncate(SEEDS);
        let (mut still, mut colours) = (0, first.len() + besides.len());
        // (many of the worst lie in one place: a fortieth of a cell apart is enough, and so many are)
        let mut hot: Vec<(f32, C)> = vec![];
        let mut there = std::collections::HashSet::new();
        for round in 0..ROUNDS {
            // (after some rounds around fewer of them, with more colours each)
            let (few, one) = match (short, round) { (true, 0..3) => (SEEDS, 256), (true, _) => (SEEDS / 4, 1024), (_, 0..4) => (SEEDS, 512), (_, 4..8) => (SEEDS / 2, 1024), _ => (SEEDS / 4, 2048) };
            let mut tries: Vec<C> = Vec::with_capacity(few * one);
            for s in &seeds[..few] {
                for _ in 0..one {
                    let d = cell * 1.5 * 10f32.powf(-3.0 * g.next());
                    let w = g.next();
                    tries.push(std::array::from_fn(|c| if w < 0.3 && (w * 10.0) as usize != c || w > 0.8 && ((w - 0.8) * 15.0) as usize == c { s.1[c] } else { (s.1[c] + d * g.gauss()).clamp(lo[c], hi[c]) }))
                }
            }
            self.eye.wait.on()?;
            let e = self.apart(n, table, curve, &tries, read)?;
            colours += tries.len();
            let before = seeds[0].0;
            for (k, s) in seeds[..few].iter_mut().enumerate() {
                let mut best = *s;
                for i in k * one..(k + 1) * one {
                    if e[i] > best.0 {
                        best = (e[i], tries[i])
                    }
                }
                *s = best
            }
            for (e, p) in e.iter().zip(&tries).filter(|(e, _)| **e > 0.8 * before) {
                if hot.len() < 60_000 && there.insert(p.map(|v| (v / cell * 40.0) as u32)) {
                    hot.push((*e, *p))
                }
            }
            seeds.sort_by(|a, b| b.0.total_cmp(&a.0));
            still = if seeds[0].0 > before * 1.002 || round < if short { 4 } else { 8 } { 0 } else { still + 1 };
            if still == if short { 1 } else { 3 } {
                break;
            }
        }
        let worst = seeds[0].0;
        hot.retain(|h| h.0 > 0.8 * worst);
        hot.sort_by(|a, b| b.0.total_cmp(&a.0));
        hot.truncate(20_000);
        Ok(Found { off: Off { worst, at: self.code(curve, seeds[0].1) }, colours, hot: hot.into_iter().map(|h| h.1).collect() })
    }
}
/// A table read at a place of its own 0 to 1.
fn read_at(n: usize, t: &[C], p: C, read: Read) -> C {
    let p = p.map(|v| v.clamp(0.0, 1.0) * (n - 1) as f32);
    let i = p.map(|v| (v as usize).min(n - 2));
    let (o, w) = shares(n, std::array::from_fn(|k| p[k] - i[k] as f32), read);
    let at = i[2] * n * n + i[1] * n + i[0];
    let mut v = [0.0f32; 3];
    for k in 0..8 {
        let q = t[at + o[k] as usize];
        (0..3).for_each(|c| v[c] += q[c] * w[k])
    }
    v
}
/// A table in the making.
struct Try {
    x: Lattice,
    curve: Option<Vec<C>>,
    table: Vec<C>,
    /// How far it is off at each place, and what a short search found between them.
    e: Vec<f32>,
    found: Found,
}
impl Try {
    fn worst(&self) -> f32 {
        self.found.off.worst
    }
}
impl Measure<'_> {
    /// The table that is nearest to the grade at its worst on the places of `x`, and then in those that a search finds it farther off at between them, as long as that brings something. The
    /// lattice comes back alone where the table is not nearer than `beat`.
    fn settled(&self, mut x: Lattice, curve: Option<Vec<C>>, beat: f32, wait: &Wait) -> Result<(Option<Try>, Option<Lattice>)> {
        wait.next(0.35, "fitting")?;
        let read = Read::Tetrahedra;
        let (mut table, mut e) = fitted(&x, x.points(), vec![], self.eye, read, wait)?;
        if most(e.par_iter().copied()) >= beat {
            return Ok((None, Some(x)));
        }
        wait.next(0.35, "measuring")?;
        let mut found = self.search(&x, &table, curve.as_deref(), &e, read, true)?;
        // (what a monitor makes of a log bends more sharply than what a display is given, and is worth more of them)
        let (rounds, little) = if self.eye.through.is_some() { (4, 0.99) } else { (2, 0.97) };
        for _ in 0..rounds {
            let at_places = most(e.par_iter().copied());
            if found.off.worst < 0.9 || found.off.worst < 1.04 * at_places || found.off.worst > FAR {
                break;
            }
            wait.next(0.2, "fitting")?;
            let places = std::mem::take(&mut found.hot);
            let (want, lab) = self.want(curve.as_deref(), &places)?;
            x.add((0..places.len()).map(|i| (places[i], want[i], lab[i])).collect());
            let (t, f) = fitted(&x, table.clone(), e.clone(), self.eye, read, wait)?;
            wait.next(0.2, "measuring")?;
            let again = self.search(&x, &t, curve.as_deref(), &f, read, true)?;
            let better = again.off.worst < found.off.worst;
            let enough = again.off.worst > little * found.off.worst;
            if better {
                (table, e, found) = (t, f, Found { colours: found.colours + again.colours, ..again })
            }
            if enough {
                break;
            }
        }
        if found.off.worst >= beat { Ok((None, Some(x))) } else { Ok((Some(Try { x, curve, table, e, found }), None)) }
    }
    /// Without curves. A table of 33 or 65 points that is off by more than 1 says what the one of half as many cells says, where that is nearer.
    fn even(&self, x: Lattice, wait: &Wait) -> Result<Try> {
        let n = x.n;
        let t = self.settled(x, None, f32::MAX, wait)?.0.context("a table")?;
        if t.worst() <= 1.0 || !matches!(n, 33 | 65) {
            return Ok(t);
        }
        let Try { x, table, e, found, .. } = t;
        let half = n / 2 + 1;
        Ok(match self.settled(x.of_points(half), None, found.off.worst, wait)? {
            (Some(less), _) => Try { x: less.x.of_points(n), curve: None, table: finer(half, &less.table), e: less.e, found: less.found },
            (None, x) => Try { x: x.context("the lattice")?.of_points(n), curve: None, table, e, found },
        })
    }
}
/// The best table that was found for what is asked, and what it is off by: values that are nearest to the grade at their worst, between its points as well as in them, behind curves that put the
/// points where it is off most, if curves are wanted. One of 33 or 65 points is never farther off than one of fewer, and one behind curves never farther than one without, where that is more
/// than 1.
fn make(grade: &Codes, eye: &Eye, ask: &Ask, title: &str, wait: &Wait) -> Result<Made> {
    let n = ask.n;
    let by = Measure { grade, eye, of: ask.of };
    wait.next(0.02, "rendering")?;
    let x = Lattice::new(n, None, ask.of, grade, eye)?;
    let t = if ask.plain || n < 3 {
        let table = x.points();
        wait.next(0.4, "measuring")?;
        let first = x.off(&table, eye, Read::Tetrahedra)?;
        let found = by.search(&x, &table, None, &first, Read::Tetrahedra, true)?;
        // (curves that are asked for and have nothing to do are straight ones)
        Try { x, curve: ask.shaper.then(|| vec![[0.0; 3], [1.0; 3]]), table, e: first, found }
    } else if !ask.shaper {
        by.even(x, wait)?
    } else {
        wait.next(0.1, "placing the points")?;
        let curve = evened(&x, n, eye, wait)?;
        wait.next(0.1, "rendering")?;
        let behind = by.settled(Lattice::new(n, Some(&curve), ask.of, grade, eye)?, Some(curve), f32::MAX, wait)?.0.context("a table")?;
        let without = match behind.worst() {
            w if w <= 1.0 => None,
            w if w <= FAR => by.settled(x, None, w, wait)?.0,
            w => Some(by.even(x, wait)?).filter(|t| t.worst() < w),
        };
        match without {
            // (the same points as without curves: straight ones)
            Some(t) => Try { curve: Some(vec![[0.0; 3], [1.0; 3]]), ..t },
            None => behind,
        }
    };
    wait.next(0.4, "measuring")?;
    let most = by.search(&t.x, &t.table, t.curve.as_deref(), &t.e, Read::Tetrahedra, false)?;
    // (what a search on the way found is found)
    let off = if t.worst() > most.off.worst { t.found.off } else { most.off };
    wait.next(0.5, "measuring")?;
    let first = t.x.off(&t.table, eye, Read::Cubes)?;
    let cubes = by.search(&t.x, &t.table, t.curve.as_deref(), &first, Read::Cubes, false)?;
    let mean = by.mean(n, &t.table, t.curve.as_deref())?;
    Ok(Made { off: [off, cubes.off], mean, colours: most.colours + cubes.colours + RANDOM, lut: pc::Lut { title: title.into(), n, table: t.table, shaper: t.curve.unwrap_or_default(), ..Default::default() } })
}
/// What `make` makes, on a thread of its own, while `told` hears how far it is and `cancelled` is asked every moment.
pub(crate) fn made(of: impl FnOnce(&Arc<Wait>) -> (Codes, Eye), ask: Ask, title: &str, told: &dyn Fn(f64, &str), cancelled: &dyn Fn() -> bool) -> Result<Made> {
    use std::sync::mpsc::{RecvTimeoutError, channel};
    let (tell, hear) = channel();
    let wait = Arc::new(Wait { told: Some(tell), cancelled: Default::default(), done: Default::default() });
    let (grade, eye) = of(&wait);
    let (give, take) = channel();
    let (theirs, title) = (wait.clone(), title.to_string());
    pn_base::sys::spawn("pounce.lut", pn_base::sys::Qos::UserInitiated, move || drop(give.send(make(&grade, &eye, &ask, &title, &theirs))));
    loop {
        let got = take.recv_timeout(std::time::Duration::from_millis(20));
        hear.try_iter().for_each(|(done, what)| told(done, what));
        if cancelled() {
            wait.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
            bail!(CANCELLED)
        }
        match got {
            Ok(m) => return m,
            Err(RecvTimeoutError::Timeout) => (),
            Err(RecvTimeoutError::Disconnected) => bail!("the GPU draws nothing, also after everything on it was made anew"),
        }
    }
}
