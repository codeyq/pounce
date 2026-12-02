//! What is heard in a recording: speech, music, a crowd, effects (everything else that sounds), silence. The system's classifier of sounds says what it
//! hears in windows of a second and a half; where there is none, the features of our own decide.
use pn_audio::analysis::activity::{self, FRAMES_PER_SEC, SoundClass};
use pn_base::*;
use pn_media::AudioAsset;
use pn_vision::apple::sounds::{Heard, classify};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Speech,
    Music,
    Crowd,
    Effects,
    Silence,
}
impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Speech, Kind::Music, Kind::Crowd, Kind::Effects, Kind::Silence];
    pub fn id(self) -> &'static str {
        ["speech", "music", "crowd", "effects", "silence"][self as usize]
    }
    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == s)
    }
}
/// A stretch of one kind, in seconds of the recording.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Part {
    pub from: f64,
    pub to: f64,
    pub kind: Kind,
    /// 0 to 1.
    pub sure: f32,
    /// What it sounds like most, in the words of the classifier ("bird_vocalization"); "" where it does not say.
    pub like: String,
}
/// Seconds that one decision is for.
const STEP: f64 = 0.5;
/// Seconds that the classifier hears at once, every half of one anew.
const WINDOW: f64 = 1.5;
/// Seconds that are listened to at a time.
const PIECE: f64 = 120.0;
/// What is less sure than that is an effect: speech, music and crowds are known better when they are there.
const SURE: f32 = 0.15;

const SPEECH: &[&str] = &["speech", "whispering"];
/// People who are heard and do not say anything.
const CROWD: &[&str] = &["crowd", "cheering", "applause", "clapping", "chatter", "babble", "booing", "battle_cry", "laughter", "belly_laugh", "chuckle_chortle", "giggling", "snicker", "children_shouting", "shout", "yell", "screaming"];
const MUSIC: &[&str] = &[
    "music", "singing", "choir_singing", "rapping", "humming", "yodeling", "orchestra", "keyboard_musical", "synthesizer", "guitar", "acoustic_guitar", "electric_guitar", "bass_guitar", "guitar_strum", "guitar_tapping", "steel_guitar_slide_guitar",
    "plucked_string_instrument", "bowed_string_instrument", "wind_instrument", "brass_instrument", "percussion", "mallet_percussion", "drum", "drum_kit", "snare_drum", "bass_drum", "timpani", "tabla", "hi_hat", "cymbal", "tambourine", "piano",
    "electric_piano", "organ", "electronic_organ", "hammond_organ", "harpsichord", "accordion", "harmonica", "violin_fiddle", "cello", "double_bass", "harp", "banjo", "mandolin", "ukulele", "sitar", "zither", "flute", "clarinet", "oboe", "bassoon",
    "saxophone", "trumpet", "trombone", "french_horn", "bagpipes", "didgeridoo", "shofar", "theremin", "marimba_xylophone", "vibraphone", "glockenspiel", "steelpan", "singing_bowl", "disc_scratching",
];
/// What a window says about (speech, music, crowd, effects), and what it is most like of each.
fn groups(h: &Heard) -> ([f32; 4], [&str; 4]) {
    let (mut v, mut like) = ([0f32; 4], [""; 4]);
    for (k, c) in &h.kinds {
        let k = k.as_str();
        let g = match k {
            "silence" => continue,
            _ if SPEECH.contains(&k) => 0,
            _ if MUSIC.contains(&k) => 1,
            _ if CROWD.contains(&k) => 2,
            _ => 3,
        };
        if *c > v[g] {
            (v[g], like[g]) = (*c, k)
        }
    }
    // an instrument alone says less than that it is music
    if like[1] != "music" {
        v[1] *= 0.85
    }
    (v, like)
}
/// Mono, 48 kHz.
fn mono(a: &dyn AudioAsset, from: i64, n: usize) -> Vec<f32> {
    let ch = (a.channels() as usize).max(1);
    let mut x = vec![0f32; n * ch];
    a.read(from, &mut x);
    x.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect()
}
/// Kinds of what is heard between two times (seconds). `told`: how far it is, 0 to 1; false stops it.
pub fn listen(a: &dyn AudioAsset, from: f64, to: f64, told: &(dyn Fn(f64) -> bool + Sync)) -> Result<Vec<Part>> {
    let rate = a.sample_rate();
    ensure!(a.channels() > 0 && a.frames() > 0, "there is no sound");
    let to = to.min(a.frames() as f64 / rate as f64);
    ensure!(to > from, "nothing lies between {from} and {to} seconds");
    let mut out: Vec<Part> = vec![];
    let mut at = from;
    while at < to {
        ensure!(told((at - from) / (to - from)), "cancelled");
        let end = (at + PIECE).min(to);
        // a window more on each side, for the ends of the piece
        let (lo, hi) = ((at - WINDOW).max(from), (end + WINDOW).min(to));
        a.wait_until((hi * rate as f64) as i64, &|| !told((at - from) / (to - from)))?;
        let x = mono(a, (lo * rate as f64).round() as i64, ((hi - lo) * rate as f64).round() as usize);
        for p in piece(&x, rate, lo, at, end) {
            match out.last_mut() {
                Some(l) if l.kind == p.kind && (l.to - p.from).abs() < 1e-6 => {
                    let (n, m) = ((l.to - l.from) as f32, (p.to - p.from) as f32);
                    if p.sure > l.sure && !p.like.is_empty() || l.like.is_empty() {
                        l.like = p.like
                    }
                    l.sure = (l.sure * n + p.sure * m) / (n + m);
                    l.to = p.to
                }
                _ => out.push(p),
            }
        }
        at = end
    }
    Ok(out)
}
/// One decision for every step between `from` and `to` of sound that begins at `lo`.
fn piece(x: &[f32], rate: u32, lo: f64, from: f64, to: f64) -> Vec<Part> {
    let heard = hear(x, rate).unwrap_or_else(|e| {
        logw!("heard", "{e:#}");
        vec![]
    });
    judge(&heard, x, rate, lo, from, to)
}
/// How a stretch of voices goes up and down, and how much of it has a pitch: of somebody who speaks both are high, between words it is quiet and vowels
/// ring; of many at once neither, the pauses of one are filled by the others and their pitches are none together. (Spread of the loudness where voices are,
/// 300 to 4000 Hz, by its mean; share of what sounds that has one pitch.)
pub fn voices(x: &[f32], rate: u32) -> (f32, f32) {
    let k = |hz: f32| 1.0 - (-std::f32::consts::TAU * hz / rate as f32).exp();
    let (low, high) = (k(300.0), k(4000.0));
    let (mut a, mut b) = (0f32, 0f32);
    let hop = (rate / 100).max(1) as usize;
    let mut env: Vec<f32> = Vec::with_capacity(x.len() / hop + 1);
    for c in x.chunks(hop) {
        let mut e = 0.0;
        for v in c {
            a += low * (v - a);
            b += high * ((v - a) - b);
            e += b * b;
        }
        env.push((e / c.len() as f32).sqrt());
    }
    // (over three hundredths of a second: not the pitch)
    let env: Vec<f32> = (0..env.len()).map(|i| { let s = &env[i.saturating_sub(1)..(i + 2).min(env.len())]; s.iter().sum::<f32>() / s.len() as f32 }).collect();
    let mean = env.iter().sum::<f32>() / env.len().max(1) as f32;
    if mean < 1e-5 {
        return (9.0, 1.0);
    }
    let spread = (env.iter().map(|e| (e - mean) * (e - mean)).sum::<f32>() / env.len() as f32).sqrt() / mean;
    // the pitch, of a tenth of the rate
    let d = (rate / 8000).max(1) as usize;
    let y: Vec<f32> = x.chunks(d).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    let (n, step, lo, hi) = (400usize, 320usize, 20usize, 100usize);
    let (mut sounds, mut pitched) = (0, 0);
    let whole = (y.iter().map(|v| v * v).sum::<f32>() / y.len().max(1) as f32).sqrt();
    let mut at = 0;
    while at + n + hi < y.len() {
        let w = &y[at..at + n];
        let e: f32 = w.iter().map(|v| v * v).sum();
        if (e / n as f32).sqrt() > 0.5 * whole {
            sounds += 1;
            let best = (lo..hi)
                .map(|l| {
                    let q = &y[at + l..at + l + n];
                    let (c, f) = w.iter().zip(q).fold((0.0, 0.0), |s, (p, r)| (s.0 + p * r, s.1 + r * r));
                    c / (e * f).sqrt().max(1e-9)
                })
                .fold(0f32, f32::max);
            pitched += (best > 0.75) as usize;
        }
        at += step;
    }
    (spread, pitched as f32 / sounds.max(1) as f32)
}
/// Of many at once there is no rest and no pitch (`voices`); a voice in a hall or over noise has one of them at least, and what does not move at all is noise.
fn many((spread, pitched): (f32, f32)) -> bool {
    (0.11..0.42).contains(&spread) && pitched < 0.12
}
/// Seconds that are looked at for it.
const AROUND: f64 = 1.5;
/// The decisions, from what the classifier says about windows of the sound `x` (none: it cannot be asked).
pub fn judge(heard: &[Heard], x: &[f32], rate: u32, lo: f64, from: f64, to: f64) -> Vec<Part> {
    let frames = activity::frames(x, rate);
    let own = if heard.is_empty() { activity::classify(x, rate) } else { vec![] };
    let said: Vec<_> = heard.iter().map(|h| (h.from, h.to, groups(h))).collect();
    let steps = ((to - from) / STEP - 1e-6).ceil().max(1.0) as usize;
    // (asked only where somebody is heard, for a second at once)
    let mut at_once: std::collections::HashMap<i64, bool> = Default::default();
    let mut crowded = |c: f64| {
        *at_once.entry(c.floor() as i64).or_insert_with(|| {
            let m = c.floor() + 0.5;
            let i = |t: f64| ((t.max(0.0) * rate as f64) as usize).min(x.len());
            let w = &x[i(m - AROUND)..i(m + AROUND)];
            w.len() as f64 >= AROUND * rate as f64 && many(voices(w, rate))
        })
    };
    (0..steps)
        .map(|k| {
            let (a, b) = (from + k as f64 * STEP, (from + (k + 1) as f64 * STEP).min(to));
            let c = (a + b) * 0.5 - lo;
            let f = |t: f64| (((t - lo) * FRAMES_PER_SEC as f64) as usize).min(frames.len());
            if frames[f(a)..f(b).max(f(a) + 1).min(frames.len())].iter().all(|x| x.level < -60.0) {
                return Part { from: a, to: b, kind: Kind::Silence, sure: 1.0, like: String::new() };
            }
            // windows around the middle of the step, the nearer ones more
            let (mut v, mut w, mut best, mut like) = ([0f32; 4], 0f32, 0f32, [""; 4]);
            for (s, e, (g, l)) in &said {
                let near = 1.0 - ((s + e) * 0.5 - c).abs() / ((e - s) * 0.5).max(1e-9);
                if near > 0.0 {
                    let near = near as f32;
                    (0..4).for_each(|i| v[i] += g[i] * near);
                    w += near;
                    if near > best {
                        (best, like) = (near, *l)
                    }
                }
            }
            // (the end of the sound may be shorter than a window: the last one speaks for it)
            if w == 0.0 && let Some((_, _, (g, l))) = said.iter().min_by(|a, b| ((a.0 + a.1) * 0.5 - c).abs().total_cmp(&((b.0 + b.1) * 0.5 - c).abs())) {
                (v, w, like) = (*g, 1.0, *l)
            }
            if w > 0.0 {
                v = v.map(|x| x / w)
            }
            // words that are understood are what matters, whatever is behind them
            let pick = if v[0] >= 0.6 { 0 } else { (0..4).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap_or(3) };
            if w > 0.0 {
                let pick = if v[pick] < SURE { 3 } else { pick };
                // the classifier hears voices and takes many of them for one, or is sure of nothing
                let voices = if pick == 0 { v[1] < 0.6 && like[0] != "whispering" } else { v[0] >= 0.12 && v[pick] < 0.5 && v[1] < 0.35 };
                if voices && crowded(c) {
                    return Part { from: a, to: b, kind: Kind::Crowd, sure: v[0].max(v[2]).min(1.0), like: "babble".into() };
                }
                return Part { from: a, to: b, kind: Kind::ALL[pick], sure: v[pick].min(1.0), like: like[pick].into() };
            }
            // the system has no classifier that answers: the features of our own, which know no crowds
            let at = (c * rate as f64) as i64;
            let o = own.iter().find(|s| (s.span.start..s.span.end).contains(&at));
            let (kind, sure) = match o {
                Some(s) if s.class == SoundClass::Speech => (Kind::Speech, s.confidence),
                Some(s) if s.class == SoundClass::Music => (Kind::Music, s.confidence),
                o => (Kind::Effects, o.map_or(0.0, |s| s.confidence)),
            };
            Part { from: a, to: b, kind, sure, like: String::new() }
        })
        .collect()
}
/// What the classifier of the system hears; what is shorter than it can hear is followed by silence.
fn hear(x: &[f32], rate: u32) -> Result<Vec<Heard>> {
    let least = (WINDOW * 2.0 * rate as f64) as usize;
    let mut y = x.to_vec();
    if y.len() < least {
        y.resize(least, 0.0)
    }
    classify(&y, rate, WINDOW, 2.0 / 3.0)
}
/// How much of it is of each kind, 0 to 1.
pub fn shares(v: &[Part]) -> [f64; 5] {
    let mut s = [0f64; 5];
    for p in v {
        s[p.kind as usize] += p.to - p.from
    }
    let all: f64 = s.iter().sum::<f64>().max(1e-9);
    s.map(|x| x / all)
}
/// What it is: the kind that most of what sounds is of; silence when nothing does.
pub fn main_kind(v: &[Part]) -> Kind {
    let s = shares(v);
    (0..4).filter(|i| s[*i] > 0.0).max_by(|a, b| s[*a].total_cmp(&s[*b])).map_or(Kind::Silence, |i| Kind::ALL[i])
}
/// As it is kept with a media item: "speech 82 %, music 12 %, silence 6 %".
pub fn told(v: &[Part]) -> String {
    let s = shares(v);
    let mut k: Vec<usize> = (0..5).filter(|i| s[*i] >= 0.005).collect();
    k.sort_by(|a, b| s[*b].total_cmp(&s[*a]));
    k.iter().map(|i| format!("{} {:.0} %", Kind::ALL[*i].id(), s[*i] * 100.0)).collect::<Vec<_>>().join(", ")
}
