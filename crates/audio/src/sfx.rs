//! Sound effects that come with Pounce: made here, from noise and tones, the same every time. 48 kHz, stereo.
//!
//! | What | How |
//! |---|---|
//! | Whooshes, wind, rain, waves | noise through filters that move |
//! | Booms, pops, hearts | sines whose pitch falls or rises |
//! | Bells, chimes | partials that die away one after the other |
//! | Rooms around them | a network of eight delays |
use std::f32::consts::{PI, TAU};

pub const RATE: u32 = 48_000;
const R: f32 = RATE as f32;

/// A sound that can be made.
pub struct Sound {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    /// The folder it is kept in, in both languages.
    pub folder: (&'static str, &'static str),
    make: fn() -> Vec<[f32; 2]>,
}
const MOVE: (&str, &str) = ("Transitions", "转场");
const HITS: (&str, &str) = ("Hits", "重击");
const SMALL: (&str, &str) = ("Interface", "提示音");
const THINGS: (&str, &str) = ("Things", "物品");
const BROKEN: (&str, &str) = ("Glitches", "故障");
const OUTSIDE: (&str, &str) = ("Nature", "自然");

const fn s(id: &'static str, en: &'static str, zh: &'static str, folder: (&'static str, &'static str), make: fn() -> Vec<[f32; 2]>) -> Sound {
    Sound { id, en, zh, folder, make }
}
pub const SOUNDS: &[Sound] = &[
    s("swish", "Swish", "嗖", MOVE, swish),
    s("whoosh", "Whoosh", "呼啸", MOVE, whoosh),
    s("whoosh_deep", "Deep Whoosh", "低沉呼啸", MOVE, whoosh_deep),
    s("riser", "Riser", "上升", MOVE, riser),
    s("fall", "Fall", "下坠", MOVE, fall),
    s("hit", "Hit", "重击", HITS, hit),
    s("boom", "Boom", "低音轰鸣", HITS, boom),
    s("braam", "Braam", "震撼长音", HITS, braam),
    s("thunder", "Thunder", "雷声", OUTSIDE, thunder),
    s("pop", "Pop", "啵", SMALL, pop),
    s("bubbles", "Bubbles", "气泡", SMALL, bubbles),
    s("click", "Click", "点击", SMALL, click),
    s("ding", "Ding", "叮", SMALL, ding),
    s("chime", "Chime", "提示", SMALL, chime),
    s("success", "Success", "成功", SMALL, success),
    s("error", "Error", "错误", SMALL, error),
    s("sparkle", "Sparkle", "闪亮", SMALL, sparkle),
    s("beep", "Censor Beep", "消音", SMALL, beep),
    s("shutter", "Camera Shutter", "相机快门", THINGS, shutter),
    s("typing", "Typing", "键盘打字", THINGS, typing),
    s("clock", "Clock", "时钟滴答", THINGS, clock),
    s("heart", "Heartbeat", "心跳", THINGS, heart),
    s("glitch", "Glitch", "故障", BROKEN, glitch),
    s("static", "Static", "电视雪花", BROKEN, snow),
    s("rewind", "Rewind", "倒带", BROKEN, rewind),
    s("stop", "Tape Stop", "急停", BROKEN, stop),
    s("wind", "Wind", "风声", OUTSIDE, wind),
    s("rain", "Rain", "雨声", OUTSIDE, rain),
    s("waves", "Waves", "海浪", OUTSIDE, waves),
    s("fire", "Campfire", "篝火", OUTSIDE, fire),
    s("crickets", "Crickets", "虫鸣", OUTSIDE, crickets),
];
/// The samples of a sound.
pub fn make(id: &str) -> Option<Vec<[f32; 2]>> {
    SOUNDS.iter().find(|s| s.id == id).map(|s| (s.make)())
}

// ------------------------------------------------------------------ what they are made of
/// Numbers by chance, the same ones every time.
pub(crate) struct Chance(pub(crate) u32);
impl Chance {
    pub(crate) fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    /// 0..1
    pub(crate) fn part(&mut self) -> f32 {
        (self.next() >> 8) as f32 / 16_777_216.0
    }
    pub(crate) fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.part()
    }
    pub(crate) fn white(&mut self) -> f32 {
        self.part() * 2.0 - 1.0
    }
}
/// Noise that has less the higher it is, 3 dB an octave: white noise through filters of first order, two octaves apart, each half as loud as the one below it.
#[derive(Default)]
pub(crate) struct Pink([f32; 5]);
impl Pink {
    pub(crate) fn next(&mut self, c: &mut Chance) -> f32 {
        const CORNER: [f32; 5] = [25.0, 100.0, 400.0, 1600.0, 6400.0];
        let w = c.white();
        let (mut sum, mut g) = (0.0, 1.0);
        for (v, hz) in self.0.iter_mut().zip(CORNER) {
            // (a step of a filter of first order: 1 - e^(-2 pi hz / rate), nearly)
            let k = TAU * hz / R;
            *v += k / (1.0 + k) * (w - *v);
            sum += *v * g;
            g *= 0.5
        }
        sum * 3.0 + w * 0.06
    }
}
/// A filter of second order whose corner may move with every sample (trapezoidal integration).
#[derive(Default, Clone, Copy)]
pub(crate) struct Filter([f32; 2]);
impl Filter {
    /// Low, band and high.
    pub(crate) fn run(&mut self, x: f32, hz: f32, q: f32) -> [f32; 3] {
        let g = (PI * hz.clamp(10.0, R * 0.45) / R).tan();
        let k = 1.0 / q.max(0.1);
        let a = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.0[1];
        let v1 = a * self.0[0] + g * a * v3;
        let v2 = self.0[1] + g * v1;
        self.0 = [2.0 * v1 - self.0[0], 2.0 * v2 - self.0[1]];
        [v2, v1, x - k * v1 - v2]
    }
}
/// The phase of a tone, 0..1.
#[derive(Default)]
pub(crate) struct Phase(pub(crate) f32);
impl Phase {
    fn next(&mut self, hz: f32) -> f32 {
        let p = self.0;
        self.0 = (self.0 + hz / R).fract();
        p
    }
    pub(crate) fn sine(&mut self, hz: f32) -> f32 {
        (self.next(hz) * TAU).sin()
    }
    /// A sawtooth without what folds back (a polynomial at its step).
    pub(crate) fn saw(&mut self, hz: f32) -> f32 {
        let (p, d) = (self.next(hz), hz / R);
        let step = if p < d { let t = p / d; t + t - t * t - 1.0 } else if p > 1.0 - d { let t = (p - 1.0) / d; t * t + t + t + 1.0 } else { 0.0 };
        2.0 * p - 1.0 - step
    }
}
pub(crate) fn n(secs: f32) -> usize {
    (secs * R) as usize
}
pub(crate) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}
/// From `a` to `b` by equal steps of the ear.
pub(crate) fn glide(a: f32, b: f32, t: f32) -> f32 {
    a * (b / a).powf(t.clamp(0.0, 1.0))
}
/// Up to 1 at `top` and down to 0 at 1, softly.
pub(crate) fn hump(t: f32, top: f32) -> f32 {
    let x = if t < top { t / top } else { (1.0 - t) / (1.0 - top) };
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
/// Halved every `half` seconds.
pub(crate) fn dies(t: f32, half: f32) -> f32 {
    0.5f32.powf(t / half)
}
/// To the left (-1) and to the right (1), as loud everywhere.
pub(crate) fn pan(x: f32, p: f32) -> [f32; 2] {
    let a = (p.clamp(-1.0, 1.0) + 1.0) * PI * 0.25;
    [x * a.cos(), x * a.sin()]
}
fn mix(a: &mut [[f32; 2]], b: [f32; 2], i: usize) {
    if let Some(x) = a.get_mut(i) {
        *x = [x[0] + b[0], x[1] + b[1]]
    }
}
/// A room: eight delays that feed each other, darker with every turn. `secs`: until it is a thousandth; `wet`: how much of it is heard.
pub(crate) fn room(x: &[[f32; 2]], secs: f32, dark: f32, wet: f32, tail: f32) -> Vec<[f32; 2]> {
    const LONG: [usize; 8] = [1427, 1637, 1811, 1987, 2239, 2477, 2707, 2971];
    let mut lines: Vec<Vec<f32>> = LONG.iter().map(|l| vec![0.0; *l]).collect();
    let keep = LONG.map(|l| 0.001f32.powf(l as f32 / R / secs.max(0.05)));
    let mut low = [0.0f32; 8];
    let k = 1.0 - (-TAU * dark / R).exp();
    // (what rings in it ends softly)
    let soft = n(0.04).min(x.len() / 3).max(1);
    (0..x.len() + n(tail))
        .map(|i| {
            let end = ((x.len().saturating_sub(i)) as f32 / soft as f32).min(1.0);
            let d = x.get(i).map_or([0.0; 2], |v| v.map(|a| a * end));
            let mut out = [0.0f32; 8];
            for j in 0..8 {
                low[j] += k * (lines[j][i % LONG[j]] - low[j]);
                out[j] = low[j] * keep[j]
            }
            // (a matrix of Hadamard, by sums and differences: nothing is lost in it)
            let mut v = out;
            for step in [1, 2, 4] {
                for a in (0..8).filter(|a| a & step == 0) {
                    (v[a], v[a + step]) = (v[a] + v[a + step], v[a] - v[a + step])
                }
            }
            for j in 0..8 {
                lines[j][i % LONG[j]] = v[j] * 0.353_553_4 + d[j % 2] * 0.5
            }
            [d[0] + wet * (out[0] + out[2] - out[4] + out[6]), d[1] + wet * (out[1] + out[3] - out[5] + out[7])]
        })
        .collect()
}
/// As loud as it may be, without a step at its ends and without an offset.
fn finish(mut x: Vec<[f32; 2]>, peak_db: f32) -> Vec<[f32; 2]> {
    // what is below what is heard goes
    let (mut lo, k) = ([0.0f32; 2], 1.0 - (-TAU * 18.0 / R).exp());
    for v in &mut x {
        for c in 0..2 {
            lo[c] += k * (v[c] - lo[c]);
            v[c] -= lo[c]
        }
    }
    let end = n(0.02).min(x.len() / 4).max(1);
    let len = x.len();
    for i in 0..end {
        let g = (i as f32 / end as f32 * PI * 0.5).sin();
        x[len - 1 - i] = x[len - 1 - i].map(|v| v * g);
    }
    let start = n(0.001).min(len / 4).max(1);
    for (i, v) in x.iter_mut().take(start).enumerate() {
        *v = v.map(|a| a * i as f32 / start as f32)
    }
    let top = x.iter().flatten().fold(0.0f32, |a, v| a.max(v.abs())).max(1e-9);
    let g = 10f32.powf(peak_db / 20.0) / top;
    x.iter_mut().for_each(|v| *v = v.map(|a| a * g));
    x
}
/// Without what is lower than that.
fn above(x: Vec<[f32; 2]>, hz: f32) -> Vec<[f32; 2]> {
    let mut f = [[Filter::default(); 2]; 2];
    x.into_iter().map(|v| [0, 1].map(|k| { let y = f[0][k].run(v[k], hz, 0.6)[2]; f[1][k].run(y, hz, 0.8)[2] })).collect()
}
/// What goes on and on: the end runs into the beginning.
fn around(x: Vec<[f32; 2]>, over: f32) -> Vec<[f32; 2]> {
    let o = n(over).min(x.len() / 3).max(1);
    let len = x.len() - o;
    let mut y = x[..len].to_vec();
    for i in 0..o {
        let t = (i as f32 + 0.5) / o as f32 * PI * 0.5;
        y[i] = [0, 1].map(|c| x[i][c] * t.sin() + x[len + i][c] * t.cos())
    }
    let top = y.iter().flatten().fold(0.0f32, |a, v| a.max(v.abs())).max(1e-9);
    y.iter().map(|v| v.map(|a| a * 0.5 / top)).collect()
}
pub(crate) fn soft(x: f32) -> f32 {
    x.tanh()
}
/// A bell at `hz`: partials as they are in one.
fn bell(hz: f32, secs: f32, soft: f32) -> Vec<f32> {
    const PARTS: [(f32, f32, f32); 6] = [(1.0, 1.0, 1.0), (2.0, 0.55, 0.7), (2.76, 0.32, 0.45), (5.4, 0.2, 0.25), (8.93, 0.1, 0.12), (0.5, 0.18, 1.2)];
    let mut ph: [Phase; 6] = Default::default();
    (0..n(secs))
        .map(|i| {
            let t = i as f32 / R;
            let hit = (t / 0.002).min(1.0);
            PARTS.iter().zip(&mut ph).map(|((k, a, d), p)| p.sine(hz * k) * a * if *k > 2.0 { soft } else { 1.0 } * dies(t, 0.16 * d * secs)).sum::<f32>() * hit
        })
        .collect()
}
/// Something hard that is struck: a few tones that end at once, and the noise of the stroke.
fn knock(c: &mut Chance, tones: &[(f32, f32)], half: f32, noise: f32) -> Vec<f32> {
    let mut f = Filter::default();
    (0..n(half * 14.0))
        .map(|i| {
            let t = i as f32 / R;
            let ring: f32 = tones.iter().map(|(hz, a)| (TAU * hz * t).sin() * a).sum::<f32>() * dies(t, half);
            ring + f.run(c.white(), tones[0].0 * 1.3, 0.8)[1] * noise * dies(t, half * 0.45)
        })
        .collect()
}

// ------------------------------------------------------------------ transitions
/// Air that goes by: noise in a band that rises to `hz.1` and falls, from one side to the other.
fn air(seed: u32, secs: f32, top: f32, hz: (f32, f32, f32), q: f32, body: f32) -> Vec<[f32; 2]> {
    let mut c = Chance(seed);
    let (mut pink, mut low) = ([Pink::default(), Pink::default()], [Filter::default(); 2]);
    let mut band = [Filter::default(); 2];
    let len = n(secs);
    (0..len)
        .map(|i| {
            let t = i as f32 / len as f32;
            let corner = if t < top { glide(hz.0, hz.1, (t / top).powf(1.4)) } else { glide(hz.1, hz.2, ((t - top) / (1.0 - top)).powf(0.8)) };
            let a = hump(t, top).powf(1.6);
            let side = lerp(-0.75, 0.75, (t - 0.1) / 0.8);
            let v = [0, 1].map(|k| {
                let x = pink[k].next(&mut c);
                (band[k].run(x, corner, q)[1] * 2.4 + low[k].run(x, corner * 0.35, 0.8)[0] * body) * a
            });
            let l = pan(1.0, side);
            [v[0] * l[0] * 1.3, v[1] * l[1] * 1.3]
        })
        .collect()
}
fn swish() -> Vec<[f32; 2]> {
    finish(room(&above(air(0x1234_5671, 0.36, 0.42, (900.0, 5200.0, 1500.0), 1.1, 0.2), 320.0), 0.35, 5000.0, 0.14, 0.15), -3.0)
}
fn whoosh() -> Vec<[f32; 2]> {
    finish(room(&above(air(0x2345_6789, 0.95, 0.52, (260.0, 2600.0, 420.0), 1.0, 0.7), 110.0), 0.6, 4000.0, 0.16, 0.3), -3.0)
}
fn whoosh_deep() -> Vec<[f32; 2]> {
    let mut x = air(0x3456_7891, 1.7, 0.55, (70.0, 620.0, 90.0), 0.9, 1.6);
    let mut sub = Phase::default();
    let len = x.len();
    for (i, v) in x.iter_mut().enumerate() {
        let t = i as f32 / len as f32;
        // it trembles as something large does
        let tremble = 1.0 + 0.18 * (TAU * 13.0 * i as f32 / R).sin();
        let s = sub.sine(glide(38.0, 62.0, hump(t, 0.55))) * hump(t, 0.55).powi(2) * 0.25;
        *v = v.map(|a| soft((a * tremble + s) * 1.6))
    }
    finish(room(&x, 1.2, 2500.0, 0.2, 0.6), -2.5)
}
fn riser() -> Vec<[f32; 2]> {
    let mut c = Chance(0x4567_8912);
    let len = n(3.0);
    let (mut pink, mut band) = ([Pink::default(), Pink::default()], [Filter::default(); 2]);
    let mut saws: [Phase; 6] = Default::default();
    let mut open = [Filter::default(); 2];
    let mut beat = Phase::default();
    let x: Vec<[f32; 2]> = (0..len)
        .map(|i| {
            let t = i as f32 / len as f32;
            let loud = (t * t * 0.9 + 0.1 * t).min(1.0);
            let hz = glide(98.0, 392.0, t * t);
            let pulse = 1.0 - 0.45 * smooth((t - 0.45) / 0.3) * (0.5 + 0.5 * beat.sine(lerp(5.0, 18.0, (t - 0.45) / 0.55)));
            let tone = [0, 1].map(|k| [0, 1, 2].iter().map(|j| saws[k * 3 + j].saw(hz * (1.0 + (*j as f32 - 1.0) * 0.006 + k as f32 * 0.003))).sum::<f32>() / 3.0);
            [0, 1].map(|k| {
                let noise = band[k].run(pink[k].next(&mut c), glide(300.0, 9500.0, t), 1.6)[1] * 2.2;
                let tone = open[k].run(tone[k], glide(220.0, 6500.0, t), 1.1)[0] * 0.45;
                (noise * 0.8 + tone) * loud * pulse
            })
        })
        .collect();
    finish(room(&x, 1.0, 6000.0, 0.2, 0.5), -3.0)
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn fall() -> Vec<[f32; 2]> {
    let mut c = Chance(0x5678_9123);
    let len = n(1.6);
    let (mut tone, mut second, mut pink, mut band) = (Phase::default(), Phase::default(), Pink::default(), Filter::default());
    let x: Vec<[f32; 2]> = (0..len)
        .map(|i| {
            let t = i as f32 / len as f32;
            let hz = glide(880.0, 46.0, t.powf(0.7));
            let a = (t / 0.02).min(1.0) * (1.0 - smooth((t - 0.75) / 0.25));
            let v = tone.sine(hz) * 0.7 + second.sine(hz * 1.503) * 0.2;
            let air = band.run(pink.next(&mut c), hz * 3.0, 1.2)[1] * 0.9 * (1.0 - t);
            pan(soft((v + air) * 1.3) * a, (t * 9.0).sin() * 0.25 * (1.0 - t))
        })
        .collect();
    finish(room(&x, 1.1, 3000.0, 0.22, 0.6), -3.0)
}

// ------------------------------------------------------------------ hits
fn struck(seed: u32, hz: (f32, f32), fast: f32, half: f32, crack: f32, drive: f32) -> Vec<[f32; 2]> {
    let mut c = Chance(seed);
    let (mut p, mut f) = (Phase::default(), Filter::default());
    (0..n(half * 9.0))
        .map(|i| {
            let t = i as f32 / R;
            let body = p.sine(hz.1 + (hz.0 - hz.1) * dies(t, fast)) * dies(t, half) * (t / 0.0015).min(1.0);
            let noise = f.run(c.white(), glide(5200.0, 700.0, t / 0.12), 0.7)[0] * dies(t, 0.018) * crack;
            let v = soft((body + noise) * drive);
            [v, v]
        })
        .collect()
}
fn hit() -> Vec<[f32; 2]> {
    finish(room(&struck(0x6789_1234, (190.0, 52.0), 0.018, 0.09, 0.9, 2.2), 0.9, 4200.0, 0.22, 0.5), -2.0)
}
fn boom() -> Vec<[f32; 2]> {
    finish(room(&struck(0x7891_2345, (120.0, 34.0), 0.05, 0.28, 0.5, 2.6), 2.4, 1600.0, 0.3, 1.2), -1.5)
}
fn braam() -> Vec<[f32; 2]> {
    let len = n(2.8);
    let mut saws: [Phase; 8] = Default::default();
    let mut f = [Filter::default(); 2];
    let x: Vec<[f32; 2]> = (0..len)
        .map(|i| {
            let t = i as f32 / R;
            // it swells, stands and dies away; what is high comes late and goes first
            let a = (t / 0.06).min(1.0) * dies((t - 0.9).max(0.0), 0.5) * (1.0 - smooth((t - 2.0) / 0.8));
            let corner = glide(180.0, 2100.0, (t / 0.22).min(1.0)) * dies((t - 0.5).max(0.0), 0.7).max(0.08);
            let v = [0, 1].map(|k| {
                let base = 55.0 * (1.0 - 0.012 * dies(t, 0.08));
                let x: f32 = [(1.0, 1.0), (1.006, 0.8), (1.498, 0.5), (2.0, 0.6)].iter().enumerate().map(|(j, (m, g))| saws[k * 4 + j].saw(base * m * (1.0 + k as f32 * 0.004)) * g).sum();
                soft(f[k].run(x * 0.6, corner, 0.9)[0] * 2.2) * a
            });
            [v[0] * 0.9 + v[1] * 0.2, v[1] * 0.9 + v[0] * 0.2]
        })
        .collect();
    finish(room(&x, 2.2, 2600.0, 0.22, 1.2), -2.0)
}
fn thunder() -> Vec<[f32; 2]> {
    let mut c = Chance(0x0789_1235);
    let len = n(5.5);
    let (mut pink, mut low) = ([Pink::default(), Pink::default()], [Filter::default(); 2]);
    // a crack, and the claps that follow it from farther away
    let claps: Vec<(f32, f32, f32)> = (0..9).map(|k| (if k == 0 { 0.05 } else { c.between(0.1, 2.6) }, if k == 0 { 1.0 } else { c.between(0.2, 0.6) }, c.between(0.12, 0.5))).collect();
    let x: Vec<[f32; 2]> = (0..len)
        .map(|i| {
            let t = i as f32 / R;
            let a: f32 = claps.iter().map(|(at, g, h)| if t < *at { 0.0 } else { g * ((t - at) / 0.012).min(1.0) * dies(t - at, *h) }).sum::<f32>() + 0.12 * hump((t / 5.5).min(1.0), 0.2);
            let corner = 90.0 + 2600.0 * dies((t - 0.05).max(0.0), 0.12) + 260.0 * dies(t, 1.2);
            [0, 1].map(|k| soft(low[k].run(pink[k].next(&mut c), corner, 0.7)[0] * a * 5.0))
        })
        .collect();
    finish(room(&x, 2.8, 1200.0, 0.3, 1.0), -2.0)
}

// ------------------------------------------------------------------ small ones
fn drop_of(hz: (f32, f32), secs: f32) -> Vec<f32> {
    let mut p = Phase::default();
    let len = n(secs);
    (0..len)
        .map(|i| {
            let t = i as f32 / len as f32;
            p.sine(glide(hz.0, hz.1, t.powf(0.7))) * (t / 0.04).min(1.0) * (1.0 - t).powi(2)
        })
        .collect()
}
fn pop() -> Vec<[f32; 2]> {
    let x: Vec<[f32; 2]> = drop_of((340.0, 1050.0), 0.085).into_iter().map(|v| [v, v]).collect();
    finish(room(&x, 0.18, 5000.0, 0.1, 0.06), -4.0)
}
fn bubbles() -> Vec<[f32; 2]> {
    let mut c = Chance(0x8912_3456);
    let mut x = vec![[0.0; 2]; n(0.75)];
    let mut at = 0.0;
    for k in 0..7 {
        let base = 320.0 * 1.14f32.powi(k) * c.between(0.9, 1.15);
        let side = c.between(-0.5, 0.5);
        for (i, v) in drop_of((base, base * 2.4), c.between(0.05, 0.08)).into_iter().enumerate() {
            mix(&mut x, pan(v * 0.8, side), n(at) + i)
        }
        at += c.between(0.06, 0.11)
    }
    finish(room(&x, 0.25, 5000.0, 0.14, 0.1), -4.0)
}
fn click() -> Vec<[f32; 2]> {
    let mut c = Chance(0x9123_4567);
    let mut x = vec![[0.0; 2]; n(0.07)];
    for (at, g) in [(0.0, 1.0), (0.028, 0.45)] {
        for (i, v) in knock(&mut c, &[(2600.0, 0.6), (4300.0, 0.4)], 0.0022, 0.8).into_iter().enumerate() {
            mix(&mut x, [v * g, v * g], n(at) + i)
        }
    }
    finish(x, -6.0)
}
fn both(x: Vec<f32>) -> Vec<[f32; 2]> {
    x.into_iter().map(|v| [v, v]).collect()
}
fn ding() -> Vec<[f32; 2]> {
    finish(room(&both(bell(1568.0, 1.5, 1.0)), 1.2, 7000.0, 0.14, 0.4), -5.0)
}
/// Notes one after the other: when, how high, how loud.
fn notes(of: &[(f32, f32, f32)], secs: f32, ring: f32, hard: f32) -> Vec<[f32; 2]> {
    let mut x = vec![[0.0; 2]; n(secs)];
    for (at, hz, g) in of {
        for (i, v) in bell(*hz, ring, hard).into_iter().enumerate() {
            mix(&mut x, pan(v * g, (hz / 880.0).log2() * 0.2), n(*at) + i)
        }
    }
    x
}
fn chime() -> Vec<[f32; 2]> {
    finish(room(&notes(&[(0.0, 659.26, 0.9), (0.13, 880.0, 1.0)], 1.2, 1.0, 0.35), 0.9, 5000.0, 0.16, 0.3), -5.0)
}
fn success() -> Vec<[f32; 2]> {
    finish(room(&notes(&[(0.0, 523.25, 0.8), (0.09, 659.26, 0.85), (0.18, 783.99, 0.9), (0.27, 1046.5, 1.0)], 1.5, 1.1, 0.4), 1.0, 5500.0, 0.18, 0.4), -5.0)
}
fn error() -> Vec<[f32; 2]> {
    let mut x = vec![[0.0; 2]; n(0.5)];
    let mut f = Filter::default();
    for (at, hz) in [(0.0, 196.0), (0.2, 155.56)] {
        let mut p = [Phase::default(), Phase::default()];
        let len = n(0.17);
        for i in 0..len {
            let t = i as f32 / len as f32;
            let v = f.run((p[0].saw(hz) + p[1].saw(hz * 1.008)) * 0.5, 1500.0, 0.8)[0] * (t / 0.03).min(1.0) * ((1.0 - t) / 0.15).min(1.0);
            mix(&mut x, [v, v], n(at) + i)
        }
    }
    finish(room(&x, 0.3, 3000.0, 0.1, 0.1), -6.0)
}
fn sparkle() -> Vec<[f32; 2]> {
    let mut c = Chance(0x1923_4567);
    const SCALE: [f32; 5] = [1.0, 1.122_46, 1.259_92, 1.498_31, 1.681_79];
    let mut x = vec![[0.0; 2]; n(1.5)];
    for k in 0..26 {
        let at = 0.9 * (k as f32 / 26.0) + c.between(0.0, 0.03);
        let hz = 1046.5 * SCALE[(c.next() % 5) as usize] * 2f32.powi(if k < 9 { 0 } else { (c.next() % 2) as i32 + (k > 17) as i32 });
        let (g, side) = (c.between(0.25, 0.7) * hump(k as f32 / 26.0 * 0.9 + 0.05, 0.45), c.between(-0.8, 0.8));
        for (i, v) in bell(hz, 0.5, 0.25).into_iter().enumerate() {
            mix(&mut x, pan(v * g, side), n(at) + i)
        }
    }
    finish(room(&x, 1.6, 8000.0, 0.3, 0.7), -5.0)
}
fn beep() -> Vec<[f32; 2]> {
    let mut p = Phase::default();
    let len = n(1.0);
    let x = (0..len).map(|i| { let a = (i as f32 / n(0.006) as f32).min(1.0).min((len - i) as f32 / n(0.006) as f32); let v = p.sine(1000.0) * a; [v, v] }).collect();
    finish(x, -14.0)
}

// ------------------------------------------------------------------ things
fn shutter() -> Vec<[f32; 2]> {
    let mut c = Chance(0x2923_4567);
    let mut x = vec![[0.0; 2]; n(0.28)];
    // the mirror goes up, the curtain runs, both come back
    for (at, hz, g, h) in [(0.0, 1150.0, 0.8, 0.008), (0.012, 2900.0, 0.5, 0.004), (0.105, 3400.0, 0.7, 0.004), (0.118, 950.0, 1.0, 0.011), (0.135, 2100.0, 0.35, 0.006)] {
        for (i, v) in knock(&mut c, &[(hz, 0.5), (hz * 1.83, 0.3)], h, 1.6).into_iter().enumerate() {
            mix(&mut x, [v * g, v * g * 0.95], n(at) + i)
        }
    }
    finish(room(&x, 0.16, 5000.0, 0.12, 0.08), -4.0)
}
fn typing() -> Vec<[f32; 2]> {
    let mut c = Chance(0x3923_4567);
    let mut x = vec![[0.0; 2]; n(2.9)];
    let mut at = 0.03;
    while at < 2.7 {
        let space = c.part() < 0.16;
        let (hz, g, side) = (if space { c.between(650.0, 800.0) } else { c.between(1500.0, 2300.0) }, c.between(0.55, 1.0), c.between(-0.35, 0.35));
        for (dt, k) in [(0.0, 1.0), (c.between(0.055, 0.08), 0.4)] {
            for (i, v) in knock(&mut c, &[(hz, 0.35), (hz * 2.31, 0.2), (hz * 0.23, 0.35)], 0.0055, 1.2).into_iter().enumerate() {
                mix(&mut x, pan(v * g * k, side), n(at + dt) + i)
            }
        }
        at += if c.part() < 0.12 { c.between(0.25, 0.4) } else { c.between(0.085, 0.17) }
    }
    finish(room(&x, 0.2, 5000.0, 0.1, 0.05), -6.0)
}
fn clock() -> Vec<[f32; 2]> {
    let mut c = Chance(0x4923_4567);
    let mut x = vec![[0.0; 2]; n(4.0)];
    for k in 0..8 {
        let hz = if k % 2 == 0 { 2350.0 } else { 1850.0 };
        for (i, v) in knock(&mut c, &[(hz, 0.5), (hz * 1.61, 0.35), (hz * 0.31, 0.2)], 0.006, 1.0).into_iter().enumerate() {
            mix(&mut x, [v, v], n(k as f32 * 0.5 + 0.01) + i)
        }
    }
    finish(room(&x, 0.35, 4500.0, 0.14, 0.0), -8.0)
}
fn heart() -> Vec<[f32; 2]> {
    let mut x = vec![[0.0; 2]; n(4.3)];
    for k in 0..5 {
        for (dt, hz, g) in [(0.0, 58.0, 1.0), (0.26, 49.0, 0.75)] {
            let mut p = Phase::default();
            for i in 0..n(0.28) {
                let t = i as f32 / R;
                let v = soft(p.sine(hz + 45.0 * dies(t, 0.012)) * (t / 0.006).min(1.0) * dies(t, 0.045) * 2.0) * g;
                mix(&mut x, [v, v], n(k as f32 * 0.857 + dt + 0.02) + i)
            }
        }
    }
    finish(room(&x, 0.4, 700.0, 0.18, 0.0), -3.0)
}

// ------------------------------------------------------------------ what is broken
fn glitch() -> Vec<[f32; 2]> {
    let mut c = Chance(0x5923_4567);
    let mut x = vec![];
    while x.len() < n(0.7) {
        let len = n(c.between(0.012, 0.07));
        let (kind, hz, side, g) = (c.next() % 5, glide(90.0, 5200.0, c.part()), c.between(-0.9, 0.9), c.between(0.4, 1.0));
        let (mut p, mut held) = (Phase::default(), 0.0);
        let coarse = 2 + (c.next() % 30) as usize;
        for i in 0..len {
            if i % coarse == 0 {
                held = match kind {
                    0 => c.white(),
                    1 => if p.next(hz * coarse as f32) < 0.5 { 0.8 } else { -0.8 },
                    2 => (p.sine(hz * coarse as f32) * 4.0).round() / 4.0,
                    3 => p.saw((hz * coarse as f32).min(R * 0.4)) * 0.8,
                    _ => 0.0,
                }
            }
            x.push(pan(held * g * 0.8, side))
        }
    }
    finish(x, -6.0)
}
fn snow() -> Vec<[f32; 2]> {
    let mut c = Chance(0x6923_4567);
    let mut f = [Filter::default(); 2];
    let mut hum = Phase::default();
    let x = (0..n(2.6))
        .map(|i| {
            let t = i as f32 / R;
            let h = hum.saw(50.0) * 0.05;
            let dip = 1.0 - 0.25 * (TAU * 25.0 * t).sin().max(0.0);
            let crack = if c.part() < 0.0006 { c.white() * 2.0 } else { 0.0 };
            [0, 1].map(|k| f[k].run(c.white() * dip + crack, 5200.0, 0.6)[0] * 0.8 + h)
        })
        .collect();
    around(x, 0.5).into_iter().map(|v| v.map(|a| a * 0.6)).collect()
}
fn rewind() -> Vec<[f32; 2]> {
    let mut c = Chance(0x7923_4567);
    let len = n(1.3);
    let (mut p, mut q, mut f, mut pink) = (Phase::default(), Phase::default(), Filter::default(), Pink::default());
    let x = (0..len)
        .map(|i| {
            let t = i as f32 / len as f32;
            // voices that run backwards, fast: tones that slide up again and again
            let turn = lerp(9.0, 22.0, t);
            let k = (t * 1.3 * turn).fract();
            let hz = glide(500.0, 2600.0, k) * lerp(0.8, 1.6, t);
            let v = p.sine(hz) * 0.4 + q.saw(hz * 0.5) * 0.15 + pink.next(&mut c) * 0.5;
            let a = (0.35 + 0.65 * hump(k, 0.6)) * (t / 0.04).min(1.0) * ((1.0 - t) / 0.06).min(1.0);
            pan(f.run(v, hz * 1.4, 1.2)[1] * 1.6 * a, (t * 21.0).sin() * 0.4)
        })
        .collect::<Vec<_>>();
    finish(x, -5.0)
}
fn stop() -> Vec<[f32; 2]> {
    let mut c = Chance(0x8923_4567);
    let len = n(1.0);
    let mut p: [Phase; 4] = Default::default();
    let (mut f, mut pink) = ([Filter::default(); 2], Pink::default());
    let x = (0..len)
        .map(|i| {
            let t = i as f32 / len as f32;
            let speed = (1.0 - t).powf(1.6).max(0.02);
            let chord: f32 = [220.0, 277.18, 329.63, 440.0].iter().zip(&mut p).map(|(hz, p)| p.saw(hz * speed)).sum::<f32>() * 0.25;
            let v = chord + pink.next(&mut c) * 0.25;
            let a = (t / 0.01).min(1.0) * ((1.0 - t) / 0.2).min(1.0);
            [0, 1].map(|k| f[k].run(v, 4200.0 * speed + 60.0, 0.8)[0] * a)
        })
        .collect();
    finish(x, -4.0)
}

// ------------------------------------------------------------------ outside
/// Numbers that wander between 0 and 1, about once in `secs`.
struct Wander {
    from: f32,
    to: f32,
    at: f32,
    step: f32,
}
impl Wander {
    fn new(c: &mut Chance, secs: f32) -> Wander {
        Wander { from: c.part(), to: c.part(), at: c.part(), step: 1.0 / secs / R }
    }
    pub(crate) fn next(&mut self, c: &mut Chance) -> f32 {
        self.at += self.step;
        if self.at >= 1.0 {
            (self.from, self.to, self.at) = (self.to, c.part(), self.at - 1.0)
        }
        lerp(self.from, self.to, smooth(self.at))
    }
}
fn wind() -> Vec<[f32; 2]> {
    let mut c = Chance(0x9923_4567);
    let (mut pink, mut f, mut howl) = ([Pink::default(), Pink::default()], [Filter::default(); 2], [Filter::default(); 2]);
    let mut w: Vec<Wander> = [2.2, 2.6, 0.7].map(|s| Wander::new(&mut c, s)).into();
    let x: Vec<[f32; 2]> = (0..n(12.5))
        .map(|_| {
            let g: Vec<f32> = w.iter_mut().map(|w| w.next(&mut c)).collect();
            let loud = 0.25 + 0.6 * g[0] + 0.15 * g[2];
            [0, 1].map(|k| {
                let v = pink[k].next(&mut c);
                (f[k].run(v, 180.0 + 520.0 * g[0], 0.7)[0] * 1.4 + howl[k].run(v, 420.0 + 500.0 * g[1], 6.0)[1] * 0.5 * g[0]) * loud
            })
        })
        .collect();
    around(above(x, 60.0), 2.5)
}
fn rain() -> Vec<[f32; 2]> {
    let mut c = Chance(0x1A23_4567);
    let (mut pink, mut high, mut low) = ([Pink::default(), Pink::default()], [Filter::default(); 2], [Filter::default(); 2]);
    let len = n(11.0);
    let mut x: Vec<[f32; 2]> = (0..len)
        .map(|_| {
            [0, 1].map(|k| {
                let v = pink[k].next(&mut c);
                high[k].run(v, 1400.0, 0.6)[2] * 0.55 + low[k].run(v, 420.0, 0.6)[0] * 0.18
            })
        })
        .collect();
    // drops: little rings of water
    for _ in 0..(11.0 * 190.0) as usize {
        let (at, hz, g, side) = ((c.part() * len as f32) as usize, glide(1500.0, 7500.0, c.part()), c.part().powi(3) * 0.5 + 0.03, c.between(-0.9, 0.9));
        let half = c.between(0.0015, 0.005);
        for i in 0..n(half * 8.0) {
            let t = i as f32 / R;
            mix(&mut x, pan((TAU * hz * t * (1.0 + t * 9.0)).sin() * dies(t, half) * g, side), at + i)
        }
    }
    around(above(x, 260.0), 1.0)
}
fn waves() -> Vec<[f32; 2]> {
    let mut c = Chance(0x2A23_4567);
    let secs = 17.0f32;
    let (mut pink, mut f, mut hiss) = ([Pink::default(), Pink::default()], [Filter::default(); 2], [Filter::default(); 2]);
    // each wave: when it breaks, how high it is, on which side
    let all = [(2.6, 0.8, -0.3), (7.4, 1.0, 0.25), (12.6, 0.7, -0.1), (17.4, 0.85, 0.2)];
    let x: Vec<[f32; 2]> = (0..n(secs))
        .map(|i| {
            let t = i as f32 / R;
            let (mut rush, mut foam, mut side) = (0.0f32, 0.0f32, 0.0f32);
            for (at, g, p) in all {
                let d = t - at;
                let r = g * if d < 0.0 { (d / 0.9).exp() } else { dies(d, 0.8) };
                rush += r;
                side += r * p;
                foam += g * if d < 0.0 { 0.0 } else { (d / 0.5).min(1.0) * dies(d, 1.1) }
            }
            let l = pan(1.414, side.clamp(-0.6, 0.6));
            [0, 1].map(|k| {
                let v = pink[k].next(&mut c);
                (f[k].run(v, 160.0 + 1500.0 * rush.min(1.2), 0.6)[0] * (0.12 + rush) + hiss[k].run(v, 3000.0, 0.6)[2] * (0.03 + foam * 0.35)) * l[k]
            })
        })
        .collect();
    around(above(x, 70.0), 2.5)
}
fn fire() -> Vec<[f32; 2]> {
    let mut c = Chance(0x3A23_4567);
    let (mut pink, mut low) = ([Pink::default(), Pink::default()], [Filter::default(); 2]);
    let len = n(11.0);
    let mut w = Wander::new(&mut c, 0.4);
    let mut x: Vec<[f32; 2]> = (0..len)
        .map(|_| {
            let g = w.next(&mut c);
            [0, 1].map(|k| low[k].run(pink[k].next(&mut c), 220.0 + 260.0 * g, 0.7)[0] * (0.1 + 0.14 * g))
        })
        .collect();
    for _ in 0..(11.0 * 16.0) as usize {
        let (at, g, side) = ((c.part() * len as f32) as usize, c.part().powi(3) * 1.3 + 0.06, c.between(-0.6, 0.6));
        let (hz, half) = (glide(900.0, 5500.0, c.part()), c.between(0.0008, 0.004));
        for (i, v) in knock(&mut c, &[(hz, 0.3)], half, 2.4).into_iter().enumerate() {
            mix(&mut x, pan(v * g, side), at + i)
        }
    }
    around(above(x, 60.0), 1.0)
}
fn crickets() -> Vec<[f32; 2]> {
    let mut c = Chance(0x4A23_4567);
    let len = n(11.0);
    let (mut pink, mut f) = ([Pink::default(), Pink::default()], [Filter::default(); 2]);
    let mut x: Vec<[f32; 2]> = (0..len).map(|_| [0, 1].map(|k| f[k].run(pink[k].next(&mut c), 900.0, 0.6)[0] * 0.012)).collect();
    // some sing at once, each at a pitch, a pace and a place of its own
    for k in 0..5 {
        let (hz, pace, side, g) = (c.between(3900.0, 4900.0), c.between(0.55, 1.1), -0.8 + 0.4 * k as f32, c.between(0.15, 0.5));
        let mut at = c.between(0.0, 0.8);
        while at < 11.0 {
            for pulse in 0..3 {
                let len = n(0.018);
                for i in 0..len {
                    let t = i as f32 / R;
                    let a = hump(i as f32 / len as f32, 0.4);
                    mix(&mut x, pan(((TAU * hz * t).sin() + 0.15 * (TAU * hz * 2.0 * t).sin()) * a * g, side), n(at + pulse as f32 * 0.032) + i)
                }
            }
            at += pace * c.between(0.92, 1.08)
        }
    }
    around(x, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn db(x: f32) -> f32 {
        20.0 * x.max(1e-9).log10()
    }
    /// Every sound can be made, is as loud as it should be and not louder, begins and ends without a step, has no offset, and is the same every time.
    #[test]
    fn every_sound_is_sound() {
        let mut ids = std::collections::BTreeSet::new();
        for s in SOUNDS {
            assert!(ids.insert(s.id), "{}", s.id);
            let x = make(s.id).unwrap();
            let secs = x.len() as f32 / R;
            let top = x.iter().flatten().fold(0.0f32, |a, v| a.max(v.abs()));
            let mean = [0, 1].map(|c| x.iter().map(|v| v[c] as f64).sum::<f64>() / x.len() as f64);
            let loud = (x.iter().flatten().map(|v| (*v as f64).powi(2)).sum::<f64>() / (x.len() * 2) as f64).sqrt() as f32;
            println!("{:12} {secs:6.2} s, peak {:6.1} dB, mean {:6.1} dB", s.id, db(top), db(loud));
            assert!(x.iter().flatten().all(|v| v.is_finite()), "{}", s.id);
            assert!((0.03..=20.0).contains(&secs), "{}: {secs} s", s.id);
            assert!((-15.0..=-1.0).contains(&db(top)), "{}: peak {} dB", s.id, db(top));
            assert!(db(loud) > -45.0, "{}: {} dB", s.id, db(loud));
            assert!(mean.iter().all(|m| m.abs() < 0.004), "{}: {mean:?}", s.id);
            if s.folder != OUTSIDE && s.id != "static" || s.id == "thunder" {
                for e in [x[0], x[x.len() - 1]] {
                    assert!(e.iter().all(|v| v.abs() < 0.02), "{}: {e:?} at its end", s.id);
                }
            } else {
                // what goes on and on has no step where it begins again
                let step = [0, 1].map(|c| (x[0][c] - x[x.len() - 1][c]).abs());
                let usual = x.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
                assert!(step.iter().all(|s| *s <= usual), "{}: {step:?}, {usual}", s.id);
            }
            assert!(make(s.id).unwrap() == x, "{} is another one every time", s.id);
        }
        assert!(make("nothing").is_none());
    }
    /// The middle of what is heard, in Hz, over a part of a sound.
    fn centre(x: &[[f32; 2]], a: f32, b: f32) -> f32 {
        let y: Vec<f32> = x[(a * x.len() as f32) as usize..(b * x.len() as f32) as usize].iter().map(|v| v[0] + v[1]).collect();
        // (how steep it is against how large it is)
        let d: f32 = y.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
        let e: f32 = y.iter().map(|v| v * v).sum();
        (d / e.max(1e-12)).sqrt() * R / TAU
    }
    /// They do what their names say.
    #[test]
    fn they_do_what_they_are_called() {
        let x = make("riser").unwrap();
        assert!(centre(&x, 0.6, 0.8) > 2.0 * centre(&x, 0.05, 0.25));
        let x = make("fall").unwrap();
        assert!(centre(&x, 0.4, 0.6) * 2.0 < centre(&x, 0.0, 0.15));
        let x = make("boom").unwrap();
        assert!(centre(&x, 0.2, 0.5) < 120.0, "{}", centre(&x, 0.2, 0.5));
        let x = make("stop").unwrap();
        assert!(centre(&x, 0.6, 0.8) * 2.0 < centre(&x, 0.0, 0.2));
        // from the left to the right
        for id in ["swish", "whoosh"] {
            let x = make(id).unwrap();
            let side = |a: f32, b: f32| { let y = &x[(a * x.len() as f32) as usize..(b * x.len() as f32) as usize]; let e = |c: usize| y.iter().map(|v| v[c] * v[c]).sum::<f32>(); e(0) / e(1) };
            assert!(side(0.1, 0.3) > 2.0 && side(0.5, 0.65) < 0.7, "{id}: {} {}", side(0.1, 0.3), side(0.5, 0.65));
        }
        // loudest in the middle
        let x = make("whoosh").unwrap();
        let e = |a: f32, b: f32| x[(a * x.len() as f32) as usize..(b * x.len() as f32) as usize].iter().flatten().map(|v| v * v).sum::<f32>();
        assert!(e(0.3, 0.5) > 4.0 * e(0.0, 0.2) && e(0.3, 0.5) > 4.0 * e(0.8, 1.0));
    }
}
