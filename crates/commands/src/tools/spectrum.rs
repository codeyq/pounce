//! `generator op=spectrum`: the sound of a film as bars, a wave or a ring that move with it.
use super::audio::Sound;
use super::*;
use pn_audio::dsp::fft::Fft;
use pn_model::edit as ed;
use pn_model::spectrum::{self, BANDS, RATE};

/// Seconds at most.
const LONGEST: f64 = 1800.0;
const HZ: f64 = 48000.0;
const SIZE: usize = 4096;
const STEP: usize = 2000;
/// Where the lowest band begins and the highest ends.
const FROM: f64 = 45.0;
const TO: f64 = 14000.0;
/// dB between nothing and all of a bar; what is as good as silence.
const RANGE: f32 = 42.0;
const SILENT: f32 = -75.0;
/// How much of it a bar falls in a second.
const FALL: f32 = 2.4;

/// What the bins of a spectrum are worth in a band: the louder the higher, as ears and music want it.
fn weights() -> Vec<Vec<(usize, f32)>> {
    let bin = HZ / SIZE as f64;
    let edge = |k: usize| FROM * (TO / FROM).powf(k as f64 / BANDS as f64) / bin;
    (0..BANDS)
        .map(|k| {
            let (a, b) = (edge(k), edge(k + 1));
            let tilt = ((a * b).sqrt() * bin / 1000.0).sqrt();
            let part = |i: usize| ((i as f64 + 0.5).min(b) - (i as f64 - 0.5).max(a)).max(0.0);
            (a.floor() as usize..=(b.ceil() as usize).min(SIZE / 2 - 1)).filter(|i| part(*i) > 0.0).map(|i| (i, (part(i) * tilt) as f32)).collect()
        })
        .collect()
}
/// Decibels of every band, step by step. Sound comes in pieces, of any length.
struct Heard {
    held: Vec<[f32; 2]>,
    /// The sample that the first one of them is.
    begin: i64,
    fft: Fft<f32>,
    window: Vec<f32>,
    weights: Vec<Vec<(usize, f32)>>,
    out: Vec<[f32; BANDS]>,
}
impl Heard {
    fn new() -> Heard {
        let window = (0..SIZE).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / SIZE as f64).cos()) as f32).collect();
        Heard { held: vec![[0.0; 2]; SIZE / 2], begin: -(SIZE as i64 / 2), fft: Fft::new(SIZE), window, weights: weights(), out: vec![] }
    }
    /// Interleaved stereo, where the last one ended.
    fn hear(&mut self, x: &[f32]) {
        self.held.extend(x.chunks_exact(2).map(|f| [f[0], f[1]]));
        // (the middle of a step is its moment)
        let at = |h: &Heard| (h.out.len() * STEP) as i64 - SIZE as i64 / 2 - h.begin;
        loop {
            let a = at(self) as usize;
            let Some(x) = self.held.get(a..a + SIZE) else { break };
            let (mut re, mut im): (Vec<f32>, Vec<f32>) = x.iter().zip(&self.window).map(|(f, w)| (f[0] * w, f[1] * w)).unzip();
            self.fft.forward(&mut re, &mut im);
            let whole = 4.0 * (SIZE as f32 / 4.0).powi(2);
            let power = |i: usize| (re[i] * re[i] + im[i] * im[i] + re[SIZE - i] * re[SIZE - i] + im[SIZE - i] * im[SIZE - i]) / whole;
            let band = |w: &Vec<(usize, f32)>| 10.0 * (w.iter().map(|(i, k)| power((*i).max(1)) * k).sum::<f32>() + 1e-12).log10();
            self.out.push(std::array::from_fn(|k| band(&self.weights[k])))
        }
        let done = (at(self).max(0) as usize).min(self.held.len());
        self.held.drain(..done);
        self.begin += done as i64
    }
    /// As high as bars are. None: nothing was heard.
    fn bars(mut self, samples: i64) -> Option<Vec<[f32; BANDS]>> {
        self.hear(&vec![0.0; SIZE * 2]);
        self.out.truncate((samples.max(0) as usize).div_ceil(STEP) + 1);
        // as loud as it is where it is loud
        let mut loud: Vec<f32> = self.out.iter().map(|x| x.iter().fold(f32::MIN, |a, b| a.max(*b))).filter(|x| *x > SILENT).collect();
        let k = loud.len().checked_sub(1)? * 19 / 20;
        let top = *loud.select_nth_unstable_by(k, f32::total_cmp).1;
        let mut last = [0f32; BANDS];
        for x in &mut self.out {
            for (v, l) in x.iter_mut().zip(&mut last) {
                *v = ((*v - (top + 3.0 - RANGE)) / RANGE).clamp(0.0, 1.0).powf(1.5).max(*l - FALL / RATE as f32);
                *l = *v
            }
        }
        Some(self.out)
    }
}
fn levels(app: &App, c: &Ctx, seq: &Sequence, what: &Sound) -> Result<Vec<[f32; BANDS]>> {
    let Sound::Mix(_, _, (f, t)) = what else { bail!("target: the main output, a track or a clip of the timeline") };
    ensure!((*t - *f).secs() <= LONGEST, "at most {} minutes at once; say which with from and to", LONGEST / 60.0);
    let (a, b) = what.samples();
    let mut h = Heard::new();
    what.each(app, c, (a, b), &mut |_, x| h.hear(x))?;
    h.bars(b - a).with_context(|| format!("there is no sound from {} to {}", tc(seq, *f), tc(seq, *t)))
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let (p, seq) = (app.project(), app.seq(a)?);
    let s = pn_model::schemas::generator(spectrum::ID).context("spectrum")?;
    let values = super::graphics::values(a);
    if let Some(k) = values.keys().find(|k| s.def(k).is_none()) {
        bail!("values: an audio spectrum has no '{k}', it has {}", s.defs.iter().map(|d| d.id).collect::<Vec<_>>().join(", "))
    }
    // one that is there hears again
    let old = match a.get("clip") {
        None => None,
        Some(_) => {
            let x = a.clip("clip", app, &seq)?;
            let x = seq.clip(x).with_context(|| format!("no clip:{x}"))?;
            ensure!(x.kind == ClipKind::Generator && x.generator == spectrum::ID, "'{}' is no audio spectrum", x.name);
            Some(x.clone())
        }
    };
    let mut what = super::audio::source_of(app, a, &p, &seq)?;
    let Sound::Mix(_, _, range) = &mut what else { bail!("target: the main output, a track or a clip of the timeline") };
    let mut before = 0;
    if let Some(x) = &old {
        let begin = x.start - x.key_origin;
        *range = (begin.max(Time::ZERO), x.end());
        before = ((range.0 - begin).secs() * RATE).round() as usize
    } else if !["from", "to"].iter().any(|k| a.get(k).is_some()) && seq.mark_in.is_none() && seq.mark_out.is_none() {
        // where there is sound
        let heard = || seq.audio.iter().flat_map(|t| &t.clips).filter(|x| x.enabled);
        if let (Some(f), Some(t)) = (heard().map(|x| x.start).min(), heard().map(|x| x.end()).max()) {
            let (f, t) = (range.0.max(f), range.1.min(t));
            if t > f {
                *range = (f, t)
            }
        }
    }
    let range = *range;
    let v = [vec![[0.0; BANDS]; before], levels(app, c, &seq, &what)?].concat();
    let text = spectrum::written(&v);
    let (id, info) = app.mutate(a, "Audio spectrum", |p| {
        let id = match &old {
            Some(x) => x.id,
            None => {
                let spec = ed::SourceSpec { kind: ClipKind::Generator, generator: spectrum::ID.into(), src_in: Some(Time::ZERO), src_out: Some(range.1 - range.0), ..Default::default() };
                let r = ed::place(p, seq.id, &spec, ed::PlaceMode::PlaceOnTop, range.0, None, None, None)?;
                *r.video.first().context("nothing was placed")?
            }
        };
        let x = p.clip_mut(seq.id, id)?;
        for (k, v) in &values {
            x.gen_params.set_json(s, k, v, None)?
        }
        x.gen_params.set_text(spectrum::KEPT, &text);
        Ok(id)
    })?;
    let x = json!({"clip": cid(id), "params": format!("generator:{id}"), "from": time_json(&seq, range.0), "to": time_json(&seq, range.1)});
    Ok(with(info, x).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tone(hz: f64, secs: f64, level: f64) -> Vec<f32> {
        (0..(secs * HZ) as usize).flat_map(|i| [(level * (std::f64::consts::TAU * hz * i as f64 / HZ).sin()) as f32; 2]).collect()
    }
    fn heard(x: &[f32], pieces: usize) -> Option<Vec<[f32; BANDS]>> {
        let mut h = Heard::new();
        x.chunks(pieces * 2).for_each(|x| h.hear(x));
        h.bars(x.len() as i64 / 2)
    }
    fn highest(v: &[f32; BANDS]) -> usize {
        (0..BANDS).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap()
    }
    #[test]
    fn a_tone_stands_in_its_band() {
        let band = |hz: f64| ((hz / FROM).ln() / (TO / FROM).ln() * BANDS as f64) as usize;
        for hz in [60.0, 220.0, 1000.0, 4000.0, 12000.0] {
            let v = heard(&tone(hz, 2.0, 0.3), 48000).unwrap();
            assert_eq!(v.len(), 49, "a step at every 24th of a second, and one at the end");
            assert!(v[10..40].iter().all(|x| highest(x).abs_diff(band(hz)) <= 1 && x[highest(x)] > 0.85), "{hz}: {} {}", highest(&v[20]), band(hz));
            // what is far from it is not seen
            assert!((0..BANDS).filter(|k| k.abs_diff(band(hz)) > 6).all(|k| v[20][k] < 0.2), "{hz}: {:?}", v[20]);
        }
    }
    #[test]
    fn it_moves_with_the_sound() {
        // silence, a tone, silence
        let x = [vec![0.0; 96000], tone(500.0, 0.5, 0.2), vec![0.0; 96000]].concat();
        let v = heard(&x, 48000).unwrap();
        let high = |i: usize| v[i][highest(&v[i])];
        assert!(high(20) < 0.05 && high(30) > 0.8 && high(58) < 0.05, "{} {} {}", high(20), high(30), high(58));
        // it comes at once and falls slowly
        assert!(high(25) > 0.7 && (0.2..0.95).contains(&high(39)), "{} {}", high(25), high(39));
        // whatever pieces it comes in
        for n in [1, 777, 5000, 1 << 20] {
            assert!(heard(&x, n).unwrap() == v, "{n}");
        }
        // loud or low, it is seen; nothing is nothing
        let low: Vec<f32> = x.iter().map(|x| x * 0.01).collect();
        assert!(heard(&low, 48000).unwrap().iter().zip(&v).all(|(a, b)| (0..BANDS).all(|k| (a[k] - b[k]).abs() < 0.05)));
        assert!(heard(&vec![0.0; 96000], 48000).is_none() && heard(&[], 1).is_none());
    }
}
