//! A voice of another kind: a child, a deep voice, a robot, a monster, a cartoon. One effect made of others of this engine (pitch, tremolo, flanger, distortion,
//! filter), with the values that each kind has. The pitch shift comes first and is one for all kinds: it goes to the semitones of the kind that is chosen, as
//! pitch correction moves it. What follows it is made for every kind when the effect is made and runs all the time, each as late as the latest of them; so
//! another kind (picked while it plays, or keyframed) is heard at once, as it sounds when it was chosen from the start, without a gap and without anything
//! made on the audio thread, and the latency (that of the pitch and of the latest kind) is one whatever is chosen and the one there is.
use super::{Fx, FxCtx, Par, factory};
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet, schemas};

pub const STYLES: [&str; 5] = ["child", "deep", "robot", "monster", "cartoon"];
/// The pitch of a kind (semitones; formants kept), and the effects after it with their values.
type Parts = ((f32, bool), Vec<(&'static str, Vec<(&'static str, f32)>)>);
fn parts(style: &str) -> Parts {
    match style {
        // higher, with the resonances of a smaller head
        "child" => ((5.0, false), vec![("filter", vec![("type", 1.0), ("freq", 140.0)])]),
        // lower, as the same person
        "deep" => ((-5.0, true), vec![("filter", vec![("type", 0.0), ("freq", 9000.0)])]),
        // a quick beat of loud and quiet and a metal ring
        "robot" => (
            (0.0, true),
            vec![
                ("tremolo", vec![("rate", 36.0), ("depth", 100.0), ("shape", 0.0)]),
                ("flanger", vec![("rate", 0.05), ("depth", 0.2), ("delay", 4.0), ("feedback", 70.0), ("mix", 50.0)]),
            ],
        ),
        "monster" => ((-9.0, false), vec![("distortion", vec![("type", 0.0), ("drive", 10.0)])]),
        _ => ((9.0, false), vec![]),
    }
}
/// A change of kind goes over so long (seconds) from what follows the pitch of the one to that of the other.
const FADE: f64 = 0.01;

struct Kind {
    semitones: f32,
    formant: f32,
    /// The effects after the pitch, and the frames by which each is ahead of the output of the voice changer.
    after: Vec<(Box<dyn Fx>, LiveSet, usize)>,
    /// So much later than its own effects make it, that it is as late as the latest kind (whole quanta).
    pad: Vec<Block>,
    at: usize,
    out: Block,
}
pub(super) struct ChangerFx {
    style: Par,
    pitch: Box<dyn Fx>,
    set: LiveSet,
    /// Indices in the set of the pitch shift: semitones, formant.
    at: [usize; 2],
    kinds: Vec<Kind>,
    /// The kind that is heard, the one before it, and how far the change from that one has come (1: it is over).
    now: usize,
    was: usize,
    fade: f32,
    step: f32,
    latency: usize,
}
fn set_of(kind: &str, values: &[(&str, f32)], rate: f64) -> Option<(Box<dyn Fx>, LiveSet)> {
    let s: &'static ParamSchema = schemas::audio_fx(kind)?;
    let mut p = ParamSet::default();
    schemas::begin(kind, &mut p);
    for (k, v) in values {
        let _ = p.set_f(s, k, *v);
    }
    Some((factory(kind)?(rate, s, &p), LiveSet::new(s, &p, rate)))
}
impl ChangerFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let ps: &'static ParamSchema = schemas::audio_fx("pitch_shift").expect("pitch_shift");
        let (pitch, set) = set_of("pitch_shift", &[("mix", 100.0)], rate).expect("pitch_shift");
        let at = ["semitones", "formant"].map(|k| ps.find(k).expect("pitch_shift param"));
        let mut kinds: Vec<Kind> = STYLES
            .iter()
            .map(|style| {
                let ((semitones, formant), after) = parts(style);
                let after = after.into_iter().filter_map(|(kind, values)| set_of(kind, &values, rate)).map(|(f, p)| (f, p, 0)).collect();
                Kind { semitones, formant: if formant { 1.0 } else { 0.0 }, after, pad: vec![], at: 0, out: Block::ZERO }
            })
            .collect();
        let own = |k: &Kind| k.after.iter().map(|a| a.0.latency()).sum::<usize>();
        let most = kinds.iter().map(own).max().unwrap_or(0);
        for k in &mut kinds {
            let pad = most - own(k);
            k.pad = vec![Block::ZERO; pad / Q];
            // each is ahead of the output by the latency of those after it and the pad
            let mut ahead = pad;
            for a in k.after.iter_mut().rev() {
                a.2 = ahead;
                ahead += a.0.latency();
            }
        }
        let latency = pitch.latency() + most;
        let step = (Q as f64 / (FADE * rate)).min(1.0) as f32;
        let mut c = ChangerFx { style: Par::new(s, "style", 0.0), pitch, set, at, kinds, now: 0, was: 0, fade: 1.0, step, latency };
        c.tune(0);
        Box::new(c)
    }
    fn chosen(&self, p: &LiveSet) -> usize {
        STYLES.iter().position(|x| *x == self.style.choice(p)).unwrap_or(0)
    }
    /// The pitch goes to that of a kind.
    fn tune(&mut self, k: usize) {
        self.set.put(self.at[0], self.kinds[k].semitones);
        self.set.put(self.at[1], self.kinds[k].formant);
    }
}
/// The context of what lies `d` frames before the output in it.
fn ahead<'a>(c: &FxCtx<'a>, p: &'a LiveSet, d: usize) -> FxCtx<'a> {
    let d = d as i64;
    FxCtx { p, sample: c.sample + d, clock: c.clock + d, local: c.local + d, ..*c }
}
impl Fx for ChangerFx {
    fn latency(&self) -> usize {
        self.latency
    }
    fn settle(&self, _: &LiveSet) -> usize {
        let after = self.kinds.iter().map(|k| k.after.iter().map(|(f, p, _)| f.settle(p)).sum::<usize>() + k.pad.len() * Q).max().unwrap_or(0);
        self.pitch.settle(&self.set) + after + self.latency
    }
    fn reset(&mut self, c: &FxCtx) {
        self.now = self.chosen(c.p);
        (self.was, self.fade) = (self.now, 1.0);
        self.tune(self.now);
        let late = self.latency - self.pitch.latency();
        self.pitch.reset(&ahead(c, &self.set, late));
        for k in &mut self.kinds {
            for (f, p, d) in &mut k.after {
                f.reset(&ahead(c, p, *d))
            }
            k.pad.fill(Block::ZERO);
            k.at = 0;
        }
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let want = self.chosen(c.p);
        if want != self.now {
            // from what is heard now, also in the middle of another change
            self.was = if self.fade < 0.5 { self.was } else { self.now };
            (self.now, self.fade) = (want, 0.0);
            self.tune(want);
        }
        let late = self.latency - self.pitch.latency();
        self.pitch.process(b, &ahead(c, &self.set, late));
        for k in &mut self.kinds {
            let mut x = *b;
            for (f, p, d) in &mut k.after {
                f.process(&mut x, &ahead(c, p, *d))
            }
            if !k.pad.is_empty() {
                x = std::mem::replace(&mut k.pad[k.at], x);
                k.at = (k.at + 1) % k.pad.len();
            }
            k.out = x;
        }
        let (new, old) = (&self.kinds[self.now].out, &self.kinds[self.was].out);
        if self.fade >= 1.0 || self.was == self.now {
            *b = *new;
            return;
        }
        for ch in 0..CH {
            for i in 0..Q {
                let t = (self.fade + self.step * (i + 1) as f32 / Q as f32).min(1.0);
                b.ch[ch][i] = old.ch[ch][i] + (new.ch[ch][i] - old.ch[ch][i]) * t;
            }
        }
        self.fade = (self.fade + self.step).min(1.0);
    }
}
