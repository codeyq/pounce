//! Beds on more loudspeakers than a main output has (aud-immersive-other): a timeline as PCM, one channel for every loudspeaker of a layout with heights, up to the
//! 24 of 22.2, in a file of the Audio Definition Model that says which is which (`objects`). It is what is handed to the encoders of immersive formats: those
//! themselves are their makers'.
//!
//! The bed of the timeline goes to the loudspeakers that it is made for. What is put into the sound field, and loudspeakers that the layout does not have, are
//! panned between the three loudspeakers around their direction, with constant power (V. Pulkki, Virtual sound source positioning using vector base amplitude
//! panning, J. Audio Eng. Soc. 45(6), 1997). Where a layout has none above or below, loudspeakers are thought there: what is below one of the middle is heard from that
//! one, what is straight up or down from all around it (as ITU-R BS.2127-1 6.1.3 does).
use crate::Assets;
use crate::objects::Objects;
use crate::offline::WavWriter;
use pn_adm::{Block, Item, Kind, Loudness, Scene, Speaker};
use pn_base::{Context, Result, Taken, bail};
use pn_model::{Project, Sequence};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Layouts by their usual names: a layout of ITU-R BS.2051-3 (or of BS.2094-1), and loudspeakers besides.
pub const LAYOUTS: [(&str, &str, &[&str]); 9] = [
    ("5.1.2", "2+5+0", &[]),
    ("5.1.4", "4+5+0", &[]),
    ("7.1.2", "7.1.2", &[]),
    ("7.1.4", "4+7+0", &[]),
    ("9.1.4", "4+9+0", &[]),
    // 5.1 with heights at the front, the surrounds and the centre, and one overhead
    ("11.1", "4+5+0", &["U+000", "T+000"]),
    // 7.1 with the same
    ("13.1", "0+7+0", &["U+030", "U-030", "U+000", "U+110", "U-110", "T+000"]),
    ("10.2", "3+7+0", &[]),
    ("22.2", "9+10+3", &[]),
];
/// The loudspeakers of a layout, in the order of their channels.
pub fn speakers(name: &str) -> Option<Vec<Speaker>> {
    let l = LAYOUTS.iter().find(|l| l.0 == name)?;
    let mut v = Speaker::layout(l.1)?;
    for s in l.2 {
        v.push(Speaker::named(s)?)
    }
    Some(v)
}

type V3 = [f64; 3];
/// Ahead, to the left, up.
fn unit(azimuth: f64, elevation: f64) -> V3 {
    let (a, e) = (azimuth.to_radians(), elevation.to_radians());
    [e.cos() * a.cos(), e.cos() * a.sin(), e.sin()]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
/// Pans between the loudspeakers of a layout.
pub struct Panner {
    channels: usize,
    /// The channels that the sound of each loudspeaker comes from, those that are only thought among them.
    from: Vec<Vec<usize>>,
    /// Three around every direction, and what their gains are made with: rows of the inverse of their directions.
    around: Vec<([usize; 3], [V3; 3])>,
}
impl Panner {
    /// None: they do not stand around anybody.
    pub fn new(of: &[Speaker]) -> Option<Panner> {
        let real: Vec<(usize, f64, f64)> = of.iter().enumerate().filter(|(_, s)| !s.lfe()).map(|(i, s)| (i, s.place().0, s.place().1)).collect();
        let mut at: Vec<(V3, Vec<usize>)> = real.iter().map(|(i, a, e)| (unit(*a, *e), vec![*i])).collect();
        let apart = |a: f64, b: f64| ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs();
        for (i, a, _) in real.iter().filter(|x| x.2.abs() < 10.0) {
            if real.iter().all(|x| x.2 > -10.0 || apart(x.1, *a) > 40.0) {
                at.push((unit(*a, -30.0), vec![*i]))
            }
        }
        for up in [1.0, -1.0] {
            if at.iter().all(|a| a.0[2] * up < 0.9) {
                at.push(([0.0, 0.0, up], vec![]))
            }
        }
        // the hull of all of them: each a little farther or nearer than the others, so that no four lie in one plane
        let off: Vec<V3> = at.iter().enumerate().map(|(i, a)| a.0.map(|x| x * (1.0 + 1e-4 * (((i * 7919 + 13) % 97) as f64 / 97.0)))).collect();
        let n = at.len();
        let mut around = vec![];
        for i in 0..n {
            for j in i + 1..n {
                for k in j + 1..n {
                    let m = cross(sub(off[j], off[i]), sub(off[k], off[i]));
                    let side = |x: usize| dot(m, sub(off[x], off[i]));
                    let (mut above, mut below) = (false, false);
                    for x in (0..n).filter(|x| ![i, j, k].contains(x)) {
                        (above, below) = (above | (side(x) > 0.0), below | (side(x) < 0.0));
                    }
                    if above && below {
                        continue;
                    }
                    let (a, b, c) = (at[i].0, at[j].0, at[k].0);
                    let d = dot(a, cross(b, c));
                    if d.abs() > 1e-6 {
                        around.push(([i, j, k], [cross(b, c), cross(c, a), cross(a, b)].map(|r| r.map(|x| x / d))))
                    }
                }
            }
        }
        let from = (0..n)
            .map(|v| {
                if !at[v].1.is_empty() {
                    return at[v].1.clone();
                }
                let mut near: Vec<usize> = around.iter().filter(|t| t.0.contains(&v)).flat_map(|t| t.0).flat_map(|x| at[x].1.clone()).collect();
                near.sort();
                near.dedup();
                near
            })
            .collect();
        (real.len() > 3 && !around.is_empty()).then_some(Panner { channels: of.len(), from, around })
    }
    /// The gain of every channel for a sound from there; their squares add up to 1.
    pub fn gains(&self, azimuth: f64, elevation: f64) -> Vec<f64> {
        let d = unit(azimuth, elevation);
        // (of those around it: rounding may leave none, then it is the one that is nearest to having it)
        let least = |t: &([usize; 3], [V3; 3])| t.1.iter().map(|r| dot(*r, d)).fold(f64::MAX, f64::min);
        let best = self.around.iter().max_by(|a, b| least(a).total_cmp(&least(b)));
        let mut out = vec![0.0; self.channels];
        let Some((who, rows)) = best else { return out };
        for (v, r) in who.iter().zip(rows) {
            let g = dot(*r, d).max(0.0);
            // (a millionth is the rounding of a direction that is a loudspeaker's)
            if g < 1e-6 {
                continue;
            }
            match &self.from[*v][..] {
                [c] => out[*c] += g,
                all => all.iter().for_each(|c| out[*c] = out[*c].hypot(g / (all.len() as f64).sqrt())),
            }
        }
        let all = out.iter().map(|g| g * g).sum::<f64>().sqrt().max(1e-9);
        out.iter_mut().for_each(|g| *g /= all);
        out
    }
    /// The same of a sound that is `spread` degrees wide.
    pub fn spread(&self, azimuth: f64, elevation: f64, spread: f64) -> Vec<f64> {
        if spread < 1.0 {
            return self.gains(azimuth, elevation);
        }
        // directions evenly over the cap: rings around its middle
        let d = unit(azimuth, elevation);
        let u = if d[2].abs() < 0.9 { cross(d, [0.0, 0.0, 1.0]) } else { cross(d, [1.0, 0.0, 0.0]) };
        let len = dot(u, u).sqrt();
        let u = u.map(|x| x / len);
        let w = cross(d, u);
        let half = (spread.min(360.0) / 2.0).to_radians();
        let mut power = vec![0.0; self.channels];
        for ring in 0..4 {
            let t = half * (ring as f64 + 0.5) / 4.0;
            let n = 4 + 8 * ring;
            for k in 0..n {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                let p: V3 = std::array::from_fn(|i| d[i] * t.cos() + (u[i] * a.cos() + w[i] * a.sin()) * t.sin());
                let g = self.gains(p[1].atan2(p[0]).to_degrees(), p[2].clamp(-1.0, 1.0).asin().to_degrees());
                power.iter_mut().zip(g).for_each(|(p, g)| *p += g * g * t.sin() / n as f64);
            }
        }
        let all = power.iter().sum::<f64>().max(1e-12);
        power.into_iter().map(|p| (p / all).sqrt()).collect()
    }
}
/// Where an object is at a sample of it: azimuth, elevation, width, gain.
fn place(blocks: &[Block], n: u64) -> [f64; 4] {
    let i = blocks.partition_point(|b| b.at <= n).saturating_sub(1);
    let Some(b) = blocks.get(i) else { return [0.0, 0.0, 0.0, 1.0] };
    let of = |b: &Block| [b.azimuth, b.elevation, b.width.max(b.height), b.gain];
    let Some(a) = i.checked_sub(1).map(|k| of(&blocks[k])) else { return of(b) };
    let long = b.jump.unwrap_or(b.dur);
    let f = if long == 0 { 1.0 } else { ((n - b.at.min(n)) as f64 / long as f64).min(1.0) };
    let mut to = of(b);
    // the short way round
    to[0] = a[0] + (to[0] - a[0] + 180.0).rem_euclid(360.0) - 180.0;
    std::array::from_fn(|k| a[k] + (to[k] - a[k]) * f)
}
/// How often the place of what moves is looked at (samples).
const STEP: usize = 240;
pub struct Wide {
    made: Objects,
    pan: Panner,
    to: Vec<Speaker>,
}
impl Wide {
    pub fn new(p: &Arc<Project>, s: &Sequence, rate: u32, range: (i64, i64), assets: Arc<dyn Assets>, layout: &str) -> Result<Wide> {
        let known = speakers(layout).and_then(|to| Some((Panner::new(&to)?, to)));
        let (pan, to) = known.with_context(|| format!("layout: {layout} is none of {}", LAYOUTS.map(|l| l.0).join(", ")))?;
        Ok(Wide { made: Objects::new(p, s, rate, range, assets)?, pan, to })
    }
    pub fn channels(&self) -> usize {
        self.to.len()
    }
    /// The programme that is written: one bed.
    pub fn scene(&self) -> Scene {
        let s = self.made.scene();
        let item = Item { name: "Bed".into(), start: 0, end: s.frames, gain: 1.0, importance: 10, content: Default::default(), tracks: (0..self.to.len()).collect(), kind: Kind::Bed { speakers: self.to.clone() } };
        Scene { name: s.name.clone(), rate: s.rate, frames: s.frames, loudness: None, items: vec![item] }
    }
    /// What a loudspeaker of another bed is here.
    fn there(&self, s: Speaker) -> Vec<f64> {
        let mut g = vec![0.0; self.to.len()];
        let same = self.to.iter().position(|x| *x == s).or_else(|| self.to.iter().position(|x| s.lfe() && x.lfe()));
        match same {
            Some(i) => g[i] = 1.0,
            None if s.lfe() => {}
            None => g = self.pan.gains(s.place().0, s.place().1),
        }
        g
    }
    /// Interleaved frames of all loudspeakers, from frame `at` of the programme.
    pub fn render(&mut self, at: u64, out: &mut [f32]) -> Result<()> {
        let (wide, n) = (self.to.len(), out.len() / self.to.len());
        let own = self.made.channels();
        let mut buf = vec![0.0f32; n * own];
        self.made.render(at, &mut buf)?;
        out.fill(0.0);
        let items = self.made.scene().items.clone();
        for x in &items {
            match &x.kind {
                Kind::Bed { speakers } => {
                    for (s, t) in speakers.iter().zip(&x.tracks) {
                        let g: Vec<f32> = self.there(*s).into_iter().map(|v| (v * x.gain) as f32).collect();
                        for (o, i) in out.chunks_exact_mut(wide).zip(buf.chunks_exact(own)) {
                            o.iter_mut().zip(&g).for_each(|(o, g)| *o += i[*t] * g)
                        }
                    }
                }
                Kind::Object { blocks } => {
                    let Some(t) = x.tracks.first().copied() else { continue };
                    let gains = |k: usize| -> Vec<f32> {
                        let [az, el, spread, gain] = place(blocks, (at + k as u64).saturating_sub(x.start));
                        self.pan.spread(az, el, spread).into_iter().map(|g| (g * gain * x.gain) as f32).collect()
                    };
                    // what stands still is panned once
                    let still = blocks.len() == 1;
                    let mut now = gains(0);
                    for k in (0..n).step_by(STEP) {
                        let m = STEP.min(n - k);
                        let then = if still { now.clone() } else { gains(k + m) };
                        for j in 0..m {
                            let v = buf[(k + j) * own + t];
                            if v != 0.0 {
                                let f = j as f32 / m as f32;
                                let o = &mut out[(k + j) * wide..][..wide];
                                o.iter_mut().zip(now.iter().zip(&then)).for_each(|(o, (a, b))| *o += v * (a + (b - a) * f))
                            }
                        }
                        now = then;
                    }
                }
            }
        }
        Ok(())
    }
}
/// Writes a range of a timeline as one bed of a layout, whole or not at all (`objects::write`).
#[allow(clippy::too_many_arguments)]
pub fn write(path: &Path, p: &Arc<Project>, s: &Sequence, rate: u32, range: (i64, i64), bits: u32, layout: &str, loudness: Option<Loudness>, assets: Arc<dyn Assets>, taken: Taken, told: &mut dyn FnMut(f64) -> bool) -> Result<(PathBuf, Scene)> {
    let mut m = Wide::new(p, s, rate, range, assets, layout)?;
    let scene = Scene { loudness, ..m.scene() };
    let c = m.channels();
    let mut w = WavWriter::create(path, rate, c as u32, bits, taken)?;
    w.follow(crate::objects::chunks(&scene)?);
    let (mut at, all, mut buf) = (0, scene.frames, vec![]);
    while at < all {
        let n = (all - at).min(rate as u64 / 4);
        buf.resize(n as usize * c, 0.0);
        m.render(at, &mut buf)?;
        w.write(&buf)?;
        at += n;
        if !told(at as f64 / all as f64) {
            bail!("cancelled");
        }
    }
    Ok((w.finish()?.1, scene))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every layout: a sound from where a loudspeaker stands comes from it alone; from anywhere else as loud, from around there, and without a jump.
    #[test]
    fn panned_between_loudspeakers() {
        for (name, ..) in LAYOUTS {
            let of = speakers(name).unwrap();
            let p = Panner::new(&of).unwrap();
            for (i, s) in of.iter().enumerate().filter(|(_, s)| !s.lfe()) {
                let g = p.gains(s.place().0, s.place().1);
                for (k, v) in g.iter().enumerate() {
                    assert!((v - (k == i) as u8 as f64).abs() < 1e-3, "{name} {s:?}: {g:?}");
                }
            }
            let lfe: Vec<usize> = of.iter().enumerate().filter(|x| x.1.lfe()).map(|x| x.0).collect();
            for az in (-180..180).step_by(7) {
                for el in (-90..=90).step_by(6) {
                    let (az, el) = (az as f64, el as f64);
                    let g = p.gains(az, el);
                    assert!((g.iter().map(|v| v * v).sum::<f64>() - 1.0).abs() < 1e-9 && g.iter().all(|v| *v >= 0.0), "{name} {az} {el}: {g:?}");
                    assert!(lfe.iter().all(|i| g[*i] == 0.0), "{name}: an effect channel");
                    let h = p.gains(az + 0.5, el);
                    let jump = g.iter().zip(&h).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                    // (two loudspeakers may stand five degrees apart)
                    assert!(jump < 0.2, "{name} {az} {el}: a jump of {jump}");
                    // where the layout has loudspeakers all around, it is heard from there
                    if el == 0.0 {
                        let mut v = [0.0; 3];
                        for (s, g) in of.iter().zip(&g) {
                            let u = unit(s.place().0, s.place().1);
                            (0..3).for_each(|i| v[i] += g * g * u[i]);
                        }
                        let off = (v[1].atan2(v[0]).to_degrees() - az + 180.0).rem_euclid(360.0) - 180.0;
                        assert!(off.abs() < 25.0, "{name} {az}: heard {off} degrees beside");
                    }
                    let s = p.spread(az, el, 60.0);
                    assert!((s.iter().map(|v| v * v).sum::<f64>() - 1.0).abs() < 1e-6, "{name} {az} {el}");
                }
            }
        }
        // wide: more loudspeakers
        let p = Panner::new(&speakers("22.2").unwrap()).unwrap();
        let n = |g: Vec<f64>| g.iter().filter(|g| **g > 0.05).count();
        assert!(n(p.spread(0.0, 0.0, 120.0)) > n(p.gains(0.0, 0.0)) + 4);
        assert_eq!((speakers("22.2").unwrap().len(), speakers("13.1").unwrap().len(), speakers("11.1").unwrap().len(), speakers("7.1")), (24, 14, 12, None));
    }
    #[test]
    fn places_of_what_moves() {
        let b = |at, dur, azimuth, jump| Block { at, dur, azimuth, jump, ..Default::default() };
        let v = [b(0, 100, 170.0, Some(0)), b(100, 100, -170.0, None), b(200, 50, 0.0, Some(0))];
        assert_eq!([0, 50, 100, 150, 199, 200, 240].map(|n| place(&v, n)[0].round()), [170.0, 170.0, 170.0, 180.0, 190.0, 0.0, 0.0].map(|x: f64| x));
        assert_eq!(place(&[], 5), [0.0, 0.0, 0.0, 1.0]);
    }
}
