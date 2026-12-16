//! A harmony: one or two more voices that sing a third, a fifth or an octave above or below the voice, as the key and scale have it (in C major the third
//! above A is C, above C it is E). The note that is sung is found as pitch correction finds it; each voice is a pitch shift of this engine to the note of
//! the harmony, so that it is in tune also where the voice is not. Where nothing is sung the voices are quiet.
use super::tune::{Ear, KEYS, nearest, steps};
use super::{Fx, FxCtx, Par, factory};
use crate::dsp::{Block, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet, schemas};

/// Steps of the scale of each voice of a harmony (of a scale of seven notes), and semitones of the chromatic one (a third is four, a fifth seven).
fn voices(h: &str) -> (&'static [i32], &'static [i32]) {
    match h {
        "fifth_up" => (&[4], &[7]),
        "third_fifth_up" => (&[2, 4], &[4, 7]),
        "octave_up" => (&[7], &[12]),
        // chromatic: a major third below, as a third above is one
        "third_down" => (&[-2], &[-4]),
        "fifth_down" => (&[-4], &[-7]),
        "octave_down" => (&[-7], &[-12]),
        _ => (&[2], &[4]),
    }
}
/// The note so many steps of the scale from a note of it.
fn step(n: f64, key: i32, scale: &[i32], k: i32) -> f64 {
    let n = n.round() as i32;
    let len = scale.len() as i32;
    let Some(i) = scale.iter().position(|s| *s == (n - key).rem_euclid(12)) else { return n as f64 };
    let base = n - scale[i];
    let j = i as i32 + k;
    (base + 12 * j.div_euclid(len) + scale[j.rem_euclid(len) as usize]) as f64
}
/// How quickly a voice follows a new note, and comes and goes (seconds).
const FOLLOW: f64 = 0.015;
const FADE: f64 = 0.03;

struct Voice {
    pitch: Box<dyn Fx>,
    set: LiveSet,
    shift: f64,
    want: f64,
    sound: Block,
}
pub(super) struct HarmonyFx {
    rate: f64,
    voices: Vec<Voice>,
    /// Indices in the set of the pitch shift: semitones, formant, mix.
    at: [usize; 3],
    /// key, scale, harmony, level, formant
    p: [Par; 5],
    ear: Ear,
    blocks: usize,
    note: Option<f64>,
    /// How loud the voices are now (0..1), and what they go to.
    gain: f64,
    on: f64,
    /// The voice itself, as late as the pitch shift.
    dry: Vec<Block>,
    pos: usize,
    /// The level of the voices at the end of the last quantum: within one it goes evenly to the next, so that nothing steps.
    was: f32,
}
impl HarmonyFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let ps: &'static ParamSchema = schemas::audio_fx("pitch_shift").expect("pitch_shift");
        let mut q = ParamSet::default();
        schemas::begin("pitch_shift", &mut q);
        let _ = q.set_f(ps, "mix", 100.0);
        let made = || Voice { pitch: factory("pitch_shift").expect("pitch_shift")(rate, ps, &q), set: LiveSet::new(ps, &q, rate), shift: 0.0, want: 0.0, sound: Block::ZERO };
        // (two whatever is chosen: the latency is that of one)
        let voices = vec![made(), made()];
        let late = voices[0].pitch.latency();
        let at = ["semitones", "formant", "mix"].map(|k| ps.find(k).expect("pitch_shift param"));
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(HarmonyFx {
            rate,
            voices,
            at,
            p: [p("tonic", 0.0), p("scale", 0.0), p("harmony", 0.0), p("level", 70.0), p("formant", 1.0)],
            ear: Ear::new(rate, late),
            blocks: 0,
            note: None,
            gain: 0.0,
            on: 0.0,
            dry: vec![Block::ZERO; late / Q],
            was: 0.0,
            pos: 0,
        })
    }
    fn steer(&mut self, c: &FxCtx) -> usize {
        let key = KEYS.iter().position(|k| *k == self.p[0].choice(c.p)).unwrap_or(0) as i32;
        let scale = steps(self.p[1].choice(c.p));
        let (seven, chromatic) = voices(self.p[2].choice(c.p));
        let ks = if scale.len() == 12 { chromatic } else { seven };
        self.blocks += 1;
        if self.blocks % 2 == 0 {
            match self.ear.heard() {
                Some(f) => {
                    let m = 69.0 + 12.0 * (f / 440.0).log2();
                    let n = nearest(m, key, scale, self.note);
                    self.note = Some(n);
                    for (v, k) in self.voices.iter_mut().zip(ks) {
                        v.want = step(n, key, scale, *k) - m
                    }
                    self.on = 1.0;
                }
                None => {
                    self.note = None;
                    self.on = 0.0;
                }
            }
        }
        let k = |t: f64| 1.0 - (-(Q as f64) / (t * self.rate)).exp();
        let (follow, fade) = (k(FOLLOW), k(FADE));
        self.gain += (self.on - self.gain) * fade;
        let formant = if self.p[4].on(c.p) { 1.0 } else { 0.0 };
        for v in &mut self.voices {
            // a voice that is not heard comes in on its note
            v.shift += (v.want - v.shift) * if self.gain < 1e-3 { 1.0 } else { follow };
            v.set.put(self.at[0], v.shift as f32);
            v.set.put(self.at[1], formant);
        }
        ks.len()
    }
}
impl Fx for HarmonyFx {
    fn latency(&self) -> usize {
        self.voices[0].pitch.latency()
    }
    fn settle(&self, _: &LiveSet) -> usize {
        self.voices[0].pitch.settle(&self.voices[0].set) + self.ear.reach()
    }
    fn reset(&mut self, c: &FxCtx) {
        self.ear.clear();
        (self.blocks, self.note, self.gain, self.on, self.pos, self.was) = (0, None, 0.0, 0.0, 0, 0.0);
        self.dry.fill(Block::ZERO);
        for v in &mut self.voices {
            (v.shift, v.want) = (0.0, 0.0);
            v.set.put(self.at[0], 0.0);
            v.pitch.reset(&FxCtx { p: &v.set, ..*c })
        }
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        self.ear.listen(b);
        let n = self.steer(c);
        // every voice is made, also one that is not heard, so that it is ready when it is chosen
        for v in &mut self.voices {
            v.sound = *b;
            v.pitch.process(&mut v.sound, &FxCtx { p: &v.set, ..*c })
        }
        let dry = std::mem::replace(&mut self.dry[self.pos], *b);
        self.pos = (self.pos + 1) % self.dry.len().max(1);
        let g = (self.p[3].frac(c.p).clamp(0.0, 1.0) as f64 * self.gain) as f32;
        for ch in 0..2 {
            for i in 0..Q {
                let g = self.was + (g - self.was) * (i + 1) as f32 / Q as f32;
                b.ch[ch][i] = dry.ch[ch][i] + g * self.voices[..n].iter().map(|v| v.sound.ch[ch][i]).sum::<f32>();
            }
        }
        self.was = g;
    }
}
