//! A sound that is put into the sound field (aud-ambisonics): a clip that is no field itself is one or two sources of a field of order 3, in the
//! direction and at the height that it says, and is heard through the decoders of recorded fields (`sound_field`): on the loudspeakers of its track,
//! binaurally while the listener asks for it, and in a field mix as AmbiX.
//!
//! It is placed last: its speed, effects, volume and fades are those of its own sound, the same for every loudspeaker. Its pan would say a second time
//! where it is, and does nothing. What is one channel is one source, which its spread makes wide (a cap of that angle, as loud); of two channels each
//! is a source of its own, as far apart as the spread says. The middle of both is as loud as it was on two loudspeakers, wherever it is.
use crate::dsp::{Block, Q};
use crate::field::{self, Encoded, Near};
use crate::live::Keyed;
use crate::plan::{Member, Run};
use crate::sound_field::{self, head_now, on_headphones};
use crate::strip::apply_matrix;
use pn_base::Time;
use pn_model::{ChannelFormat, Clip, schemas, schemas::ca};
use std::sync::Arc;

const ORDER: usize = field::MAX_ORDER;
const C: usize = 16;

/// Where a clip is in the field: direction (to the left), height and spread, in degrees.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place([Keyed; 3]);
impl Place {
    pub fn of(c: &Clip) -> Place {
        Place([ca::FIELD_AZIMUTH, ca::FIELD_ELEVATION, ca::FIELD_SPREAD].map(|k| Keyed::new(&schemas::clip_audio().defs[k], &c.audio)))
    }
    pub fn at(&self, t: Time) -> [f32; 3] {
        self.0.each_ref().map(|k| k.at(t))
    }
}
/// Legendre polynomials of degree 0 to 4 (Abramowitz & Stegun 22.3.8).
fn legendre(x: f64) -> [f64; 5] {
    let y = x * x;
    [1.0, x, 0.5 * (3.0 * y - 1.0), 0.5 * x * (5.0 * y - 3.0), 0.125 * (35.0 * y * y - 30.0 * y + 3.0)]
}
/// What of each degree is left of a source that is spread evenly over a cap (`half` its angle from the middle): the mean of P_l over it, which is
/// (P_{l-1} - P_{l+1}) / ((2l + 1)(1 - cos half)) (A&S 22.8.5 integrated).
fn cap(half: f64) -> [f64; 4] {
    if half < 1e-3 {
        return [1.0; 4];
    }
    let (x, p) = (half.cos(), legendre(half.cos()));
    std::array::from_fn(|l| if l == 0 { 1.0 } else { (p[l - 1] - p[l + 1]) / ((2 * l + 1) as f64 * (1.0 - x)) })
}
/// The harmonics of left and right of a sound. `one`: it is one channel (both are the same). `power`: what a source has of each degree behind the max-rE
/// weights of the decoders. `head`: where the head points (the field is turned the other way).
fn encode(at: [f32; 3], one: bool, power: &[f64; 4], head: Option<&[[f64; 3]; 3]>) -> Encoded {
    let [az, el, spread] = at.map(|d| (d as f64).to_radians());
    let half = 0.5 * spread;
    let turned = |v: [f64; 3]| head.map_or(v, |r| [0, 1, 2].map(|i| (0..3).map(|k| r[k][i] * v[k]).sum()));
    let mut out = [[0.0; C]; 2];
    let ahead = field::unit(az, el);
    if one || half < 1e-3 {
        let w = cap(if one { half } else { 0.0 });
        let left = power.iter().zip(&w).map(|(p, w)| p * w * w).sum::<f64>() / power.iter().sum::<f64>();
        let g = (0.5 / left).sqrt();
        field::sh_vec(ORDER, turned(ahead), &mut out[0]);
        out[0].iter_mut().enumerate().for_each(|(j, y)| *y *= g * w[j.isqrt()]);
        out[1] = out[0];
        return out;
    }
    // side by side: around it on the circle through its left and its right
    let (side, (s, c)) = ([-az.sin(), az.cos(), 0.0], half.sin_cos());
    let p = legendre(spread.cos());
    let like = power.iter().zip(&p).map(|(w, p)| w * p).sum::<f64>() / power.iter().sum::<f64>();
    let g = (1.0 / (1.0 + like)).sqrt();
    for (o, s) in out.iter_mut().zip([s, -s]) {
        field::sh_vec(ORDER, turned([0, 1, 2].map(|k| c * ahead[k] + s * side[k])), o);
        o.iter_mut().for_each(|y| *y *= g);
    }
    out
}
/// Where the left and the right of a sound of two channels are that is put there, as `encode` has them: direction to the left and height, in degrees.
pub(crate) fn sides(azimuth: f64, elevation: f64, spread: f64) -> [(f64, f64); 2] {
    let (az, el, half) = (azimuth.to_radians(), elevation.to_radians(), 0.5 * spread.to_radians());
    let (ahead, side, (s, c)) = (field::unit(az, el), [-az.sin(), az.cos(), 0.0], half.sin_cos());
    [s, -s].map(|s| {
        let [x, y, z] = [0, 1, 2].map(|k| c * ahead[k] + s * side[k]);
        (y.atan2(x).to_degrees(), z.clamp(-1.0, 1.0).asin().to_degrees())
    })
}
/// How loud each of them is: both together are as loud as the sound was, however near they are.
pub(crate) fn side_gain(spread: f64) -> f64 {
    let re = field::max_re(ORDER);
    let power: [f64; 4] = std::array::from_fn(|l| (2 * l + 1) as f64 * re[l] * re[l]);
    let like = power.iter().zip(legendre(spread.to_radians().cos())).map(|(w, p)| w * p).sum::<f64>() / power.iter().sum::<f64>();
    (1.0 / (1.0 + like)).sqrt()
}
#[derive(Copy, Clone, PartialEq)]
enum On {
    Off,
    Fills,
    On,
}
struct Ears {
    near: Near,
    on: On,
}
/// What a voice keeps of a clip that is placed: the two rows that its pair has of the decoder (or of AmbiX), and what they make of its left and right.
/// (A decoder is even for sources that are points. One that is wide is as loud as it was by what all the loudspeakers get.)
pub(crate) struct Placed {
    one: bool,
    power: [f64; 4],
    rows: Encoded,
    /// All loudspeakers of its track, where it is heard on such.
    all: Option<Arc<Vec<f64>>>,
    /// Where it is, and the matrix [ll, lr, rl, rr] of that; the matrix at the end of the last quantum; the rest of a jump that an edit made.
    at: [f32; 3],
    of: [f32; 4],
    m: [f32; 4],
    off: [f32; 4],
    decay: f32,
    fresh: bool,
    ears: Option<Box<Ears>>,
}
impl Placed {
    /// `field`: a pair of AmbiX of an order (`RenderOpts::field`); `live`: what is played, not rendered.
    pub fn new(run: &Run, field: Option<(u8, u8)>, live: bool, rate: u32) -> Placed {
        let mut rows = [[0.0; C]; 2];
        let (f, pair) = (run.id.format, run.id.pair as usize);
        let mut all = None;
        match field {
            Some((to, k)) => {
                for (o, r) in rows.iter_mut().enumerate() {
                    let n = 2 * k as usize + o;
                    if n < field::channels(to as usize) {
                        r[n] = 1.0;
                    }
                }
            }
            None => {
                let (d, first) = sound_field::speakers(ORDER, f, pair);
                rows.iter_mut().zip(d.chunks_exact(C).skip(first)).for_each(|(r, d)| r.copy_from_slice(d));
                all = Some(d);
            }
        }
        let re = field::max_re(ORDER);
        let ears = (field.is_none() && live && pair == 0 && f != ChannelFormat::Mono)
            .then(|| Box::new(Ears { near: Near::new(sound_field::binaural(ORDER, rate)), on: On::Off }));
        Placed {
            one: run.id.one,
            power: std::array::from_fn(|l| (2 * l + 1) as f64 * re[l] * re[l]),
            rows,
            all,
            at: [f32::NAN; 3],
            of: [0.0; 4],
            m: [0.0; 4],
            off: [0.0; 4],
            decay: (-(Q as f64) / (0.012 * rate as f64)).exp() as f32,
            fresh: true,
            ears,
        }
    }
    fn aim(&mut self, at: [f32; 3]) {
        if at == self.at {
            return;
        }
        self.at = at;
        let e = encode(at, self.one, &self.power, None);
        let dot = |r: &[f64], y: &[f64; C]| r.iter().zip(y).map(|(r, y)| r * y).sum::<f64>();
        let k = match &self.all {
            Some(d) if self.one => (0.5 / d.chunks_exact(C).map(|r| dot(r, &e[0]).powi(2)).sum::<f64>()).sqrt(),
            _ => 1.0,
        };
        let g = |o: usize, i: usize| (k * dot(&self.rows[o], &e[i])) as f32;
        self.of = [g(0, 0), g(0, 1), g(1, 0), g(1, 1)];
    }
    /// An edit put it elsewhere: it goes there from where it is. `t`: the time of its keys.
    pub fn moved(&mut self, m: &Member, t: Time) {
        if let Some(p) = m.place.as_ref().filter(|_| !self.fresh) {
            self.aim(p.at(t));
            self.off = std::array::from_fn(|k| self.m[k] - self.of[k]);
        }
    }
    /// Puts the sound of a quantum into the field, from where it was to where it is at its end. `keys`: the times of its keys at both ends.
    pub fn put(&mut self, x: &mut Block, m: &Member, keys: (Time, Time), bus: &mut Block) {
        let Some(p) = &m.place else { return };
        let begins = std::mem::take(&mut self.fresh);
        if begins {
            self.aim(p.at(keys.0));
            self.m = self.of;
        }
        self.aim(p.at(keys.1));
        let mut to = self.of;
        if self.off != [0.0; 4] {
            self.off.iter_mut().for_each(|o| *o = if o.abs() < 1e-5 { 0.0 } else { *o * self.decay });
            to.iter_mut().zip(&self.off).for_each(|(t, o)| *t += o);
        }
        let from = std::mem::replace(&mut self.m, to);
        let want = on_headphones();
        let Some(e) = self.ears.as_deref_mut().filter(|e| want || e.on != On::Off) else {
            apply_matrix(x, &from, &to);
            return bus.add(x);
        };
        let h = head_now();
        let r = field::turn(h[0], h[1], h[2]);
        if e.on == On::Off {
            e.near.reset();
        }
        let mut y = Block::ZERO;
        let [l, rt] = &mut y.ch;
        e.near.process(&encode(self.at, self.one, &self.power, Some(&r)), [&x.ch[0], &x.ch[1]], l, rt);
        // what is switched while it plays fills the filters of the head in one quantum and goes over in the next
        let was = e.on;
        e.on = match was {
            _ if !want => On::Off,
            On::Off if !begins => On::Fills,
            _ => On::On,
        };
        if was != On::On && !begins || e.on != On::On {
            apply_matrix(x, &from, &to);
            // (how much of it is on the loudspeakers at both ends)
            let part = |on: On| (on != On::On) as u8 as f32;
            y.crossfade(x, part(was), part(e.on));
        }
        bus.add(&y);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The mean of a degree over a cap, summed instead of by its formula.
    #[test]
    fn a_cap_is_the_mean_over_it() {
        for half in [0.1, 0.5, 1.2f64] {
            let n = 20_000;
            let (mut sum, mut all) = ([0.0; 4], 0.0);
            for k in 0..n {
                let t = half * (k as f64 + 0.5) / n as f64;
                let p = legendre(t.cos());
                all += t.sin();
                (0..4).for_each(|l| sum[l] += t.sin() * p[l]);
            }
            let c = cap(half);
            assert!((0..4).all(|l| (sum[l] / all - c[l]).abs() < 1e-6), "{half}: {sum:?} {c:?}");
        }
        assert!(cap(1e-3).iter().zip(cap(0.0)).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}
