//! ai-audio-classify: what is speech, music, a crowd, an effect or silence. At least 90 % of the seconds of what is made here are named right, and at
//! least 90 % of the recordings that this Mac has (crowds among them: those cannot be made, nobody takes a made one for one). Kept with the media, searched
//! for, gathered by smart bins.
use pn_commands::heard::{self, Kind, Part};
use pn_commands::{App, Ctx};
use pn_base::{FrameRate, Time};
use pn_model::*;
use pn_vision::apple::sounds::Heard;
use serde_json::{Value, json};
use pn_media::AudioAsset;
use pn_audio::MemAsset;
use pn_testgen::audio::{ambience, dsp::Buf, music, sfx, voice};
use std::collections::BTreeMap;

const SR: usize = 48000;
struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn noise(&mut self) -> f32 {
        (0..4).map(|_| self.f() - 0.5).sum::<f32>()
    }
}
fn seconds(b: &Buf, secs: f64) -> Vec<f32> {
    let mut x = b.interleaved();
    x.truncate((secs * SR as f64) as usize * 2);
    x
}
fn fixtures() -> Vec<(String, Kind, Vec<f32>)> {
    let mut v: Vec<(String, Kind, Vec<f32>)> = vec![];
    for (l, t) in [("en", &voice::EN), ("zh", &voice::ZH), ("babble", &voice::EN)] {
        v.push((format!("voice {l}"), Kind::Speech, seconds(&voice::narration(l, t, 0.25).0, 14.0)));
    }
    // a voice over music
    let mut b = voice::narration("en", &voice::EN, 0.25).0;
    let m = music::render(&music::Spec { mood: "calm".into(), bpm: 72.0, secs: 16.0, seed: 8 }).0;
    b.mix(&m, 0.12);
    v.push(("voice over music".into(), Kind::Speech, seconds(&b, 12.0)));
    for (mood, bpm, seed) in [("cinematic", 84.0f32, 11u64), ("travel", 104.0, 23), ("electronic", 120.0, 5), ("calm", 72.0, 8)] {
        v.push((format!("music {mood}"), Kind::Music, seconds(&music::render(&music::Spec { mood: mood.into(), bpm, secs: 14.0, seed }).0, 14.0)));
    }
    for k in ["wind", "ocean", "birds", "forest", "city", "car", "water", "village"] {
        v.push((k.into(), Kind::Effects, seconds(&ambience::ambience(k, 8.0, 3), 8.0)));
    }
    for n in ["whoosh", "whoosh_fast", "impact", "shutter", "click", "notification"] {
        v.push((n.into(), Kind::Effects, sfx::make(n, 1).interleaved()));
    }
    let mut r = Rng(5);
    v.push(("nothing".into(), Kind::Silence, vec![0.0; SR * 2 * 8]));
    v.push(("the noise of a microphone".into(), Kind::Silence, (0..SR * 2 * 8).map(|_| r.noise() * 0.0002).collect()));
    v
}
fn of(v: &[Part], k: Kind) -> f64 {
    v.iter().filter(|p| p.kind == k).map(|p| p.to - p.from).sum()
}
#[test]
fn nine_seconds_of_ten_are_right() {
    let mut per: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
    let mut named = (0, 0);
    for (name, kind, x) in fixtures() {
        let t = MemAsset::new(SR as u32, 2, x);
        let secs = t.frames() as f64 / SR as f64;
        let v = heard::listen(&t, 0.0, secs, &|_| true).unwrap();
        // pauses of a voice are silence, and no mistake
        let all = v.iter().filter(|p| kind == Kind::Silence || p.kind != Kind::Silence).map(|p| p.to - p.from).sum::<f64>();
        let right = of(&v, kind);
        println!("{name:>26} {:8} {right:5.1} of {all:5.1} s  {}  {}", kind.id(), heard::told(&v), v.iter().max_by(|a, b| a.sure.total_cmp(&b.sure)).map_or("", |p| &p.like));
        let e = per.entry(kind.id()).or_default();
        (e.0, e.1) = (e.0 + right, e.1 + all);
        named = (named.0 + (heard::main_kind(&v) == kind) as usize, named.1 + 1);
        // they follow each other without a gap
        assert!(v[0].from == 0.0 && (v.last().unwrap().to - secs).abs() < 1e-6 && v.windows(2).all(|w| w[0].to == w[1].from && w[0].kind != w[1].kind), "{name}: {v:?}");
        assert!(v.iter().all(|p| (0.0..=1.0).contains(&p.sure)));
    }
    let (right, all) = per.values().fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    println!("{per:?} {:.1} % of the seconds, {} of {} files", right / all * 100.0, named.0, named.1);
    assert!(right / all >= 0.9, "{per:?}");
    for (k, (r, a)) in &per {
        assert!(r / a >= 0.8, "{k}: {r:.1} of {a:.1} s");
    }
    assert!(named.0 as f64 >= named.1 as f64 * 0.9, "{named:?}");
}
/// Voices of this Mac, spoken into a file (nothing is heard): as many as there are, each in its own language. None where there are no voices.
fn voices(n: usize, what: &str, text: &dyn Fn(usize, &str) -> String) -> Vec<Vec<f32>> {
    let list = std::process::Command::new("say").args(["-v", "?"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    // (voices that sing or ring are none)
    let odd = ["Albert", "Bad News", "Bahh", "Bells", "Boing", "Bubbles", "Cellos", "Wobble", "Good News", "Jester", "Organ", "Superstar", "Trinoids", "Whisper", "Zarvox", "Fred", "Junior", "Kathy", "Ralph"];
    let all: Vec<(String, String)> = list
        .lines()
        .filter_map(|l| {
            let (left, own) = l.split_once('#')?;
            let (name, _) = left.trim_end().rsplit_once(char::is_whitespace)?;
            Some((name.trim().to_string(), own.trim().to_string()))
        })
        .filter(|v| !odd.contains(&v.0.as_str()) && !v.0.is_empty())
        .collect();
    let mut names: Vec<(String, String)> = vec![];
    for v in all {
        if !names.iter().any(|n| n.0 == v.0) {
            names.push(v)
        }
    }
    let step = (names.len() / n.max(1)).max(1);
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/heard");
    let _ = std::fs::create_dir_all(&dir);
    let picked: Vec<&(String, String)> = names.iter().step_by(step).take(n).collect();
    let mut out = vec![];
    for (k, (name, own)) in picked.into_iter().enumerate() {
        let f = dir.join(format!("{what}-{k}.wav"));
        if !f.is_file() {
            let tmp = dir.join(format!("{what}-{k}-{}.wav", std::process::id()));
            let ok = std::process::Command::new("say").args(["-v", name, "--data-format=LEI16@48000", "-o"]).arg(&tmp).arg(text(k, own)).status().is_ok_and(|s| s.success());
            if !ok || std::fs::rename(&tmp, &f).is_err() {
                continue;
            }
        }
        let Ok(a) = pn_media::open_audio(&f, 0, SR as u32) else { continue };
        let n = a.frames() as usize;
        if a.wait_ready(a.frames()).is_err() {
            continue;
        }
        let mut x = vec![0.0; n * a.channels() as usize];
        a.read(0, &mut x);
        let ch = a.channels() as usize;
        out.push(x.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect());
    }
    out
}
/// A hall: what is said in it comes back from its walls, duller each time.
fn hall(dry: &[f32], secs: f32, wet: f32, seed: u64) -> Vec<f32> {
    let mut r = Rng(seed);
    let n = dry.len();
    let mut out: Vec<f32> = dry.to_vec();
    let taps: Vec<(usize, f32)> = (0..420)
        .map(|_| {
            let t = 0.012 + (secs - 0.012) * r.f();
            ((t * SR as f32) as usize, (r.f() - 0.5) * 2.0 * wet * (-6.9 * t / secs).exp())
        })
        .collect();
    let mut low = 0.0f32;
    let dull: Vec<f32> = dry.iter().map(|x| { low += 0.22 * (x - low); low }).collect();
    for (d, g) in taps {
        for i in d..n {
            out[i] += dull[i - d] * g;
        }
    }
    out
}
fn loud(mut x: Vec<f32>, rms: f32) -> Vec<f32> {
    let e = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
    x.iter_mut().for_each(|v| *v = (*v * rms / e.max(1e-6)).clamp(-1.0, 1.0));
    x.iter().flat_map(|v| [*v, *v]).collect()
}
/// Many of them at once, each from its own time on and again, at its own distance.
fn together(v: &[Vec<f32>], secs: f32, layers: usize, seed: u64) -> Vec<f32> {
    let mut r = Rng(seed);
    let n = (secs * SR as f32) as usize;
    let mut out = vec![0.0; n];
    for l in 0..layers {
        let x = &v[l % v.len()];
        let gain = 0.25 + 0.75 * r.f();
        // (somebody who speaks a little faster or slower is somebody else)
        let k = 0.9 + 0.2 * r.f();
        let len = (x.len() as f32 / k) as usize;
        let mut at = -((r.f() * len as f32) as i64);
        while at < n as i64 {
            for i in 0..len {
                let o = at + i as i64;
                if o >= 0 && (o as usize) < n {
                    let p = i as f32 * k;
                    let j = p as usize;
                    let a = x.get(j).copied().unwrap_or(0.0);
                    let b = x.get(j + 1).copied().unwrap_or(0.0);
                    out[o as usize] += gain * (a + (b - a) * p.fract());
                }
            }
            at += len as i64 + (r.f() * 0.8 * SR as f32) as i64;
        }
    }
    out
}
/// Crowds: many who talk or call at once, near, in a room, in a hall; from voices of this Mac, in their languages. None of it is anybody's recording. (Applause and
/// laughter cannot be made: they are among the recordings of this Mac.) And what is none: one voice, also in a room and with noise behind it, and two in turn.
#[test]
fn crowds_are_crowds() {
    let talk = voices(28, "talk", &|_, own| format!("{own} {own}"));
    let cry = voices(24, "cry", &|k, _| ["Yeah! Woo! Yeah!", "Hooray! Bravo! Yeah!", "Woohoo! Yes! Yes!", "Oh yeah! Woo!", "Bravo! Bravo! Woo!"][k % 5].into());
    if talk.len() < 16 || cry.len() < 12 {
        return pn_base::skips::missing("voices of this Mac to speak with (say -v)");
    }
    let secs = 10.0;
    let mut r = Rng(9);
    let noise = |x: &[f32], db: f32, r: &mut Rng| -> Vec<f32> {
        let e = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt() * 10f32.powf(-db / 20.0);
        x.iter().map(|v| v + r.noise() * 1.7 * e).collect()
    };
    let mut list: Vec<(&str, Kind, Vec<f32>)> = vec![];
    for (name, layers, room, wet) in [("a dozen who talk", 14, 0.0, 0.0), ("a room full of people", 24, 0.5, 0.35), ("a foyer", 40, 0.5, 0.35), ("a crowd", 60, 0.0, 0.0)] {
        let x = together(&talk, secs, layers, layers as u64 + 40);
        list.push((name, Kind::Crowd, loud(if room > 0.0 { hall(&x, room, wet, 3) } else { x }, 0.08)));
    }
    list.push(("a crowd that calls", Kind::Crowd, loud(together(&cry, secs, 24, 5), 0.12)));
    list.push(("many who call", Kind::Crowd, loud(together(&cry, secs, 40, 6), 0.12)));
    for (k, x) in talk.iter().enumerate().step_by(5) {
        let x = together(std::slice::from_ref(x), secs, 1, k as u64);
        list.push(("one", Kind::Speech, loud(x.clone(), 0.08)));
        list.push(("one in a room", Kind::Speech, loud(hall(&x, 0.5, 0.35, 3), 0.08)));
        list.push(("one, and noise", Kind::Speech, loud(noise(&x, 12.0, &mut r), 0.08)));
    }
    // two who speak in turn, two seconds each
    let (a, b) = (together(&talk[1..2], secs, 1, 1), together(&talk[6..7], secs, 1, 2));
    let turn: Vec<f32> = a.iter().zip(&b).enumerate().map(|(i, (a, b))| if (i / (2 * SR)) % 2 == 0 { *a } else { *b }).collect();
    list.push(("two in turn", Kind::Speech, loud(turn, 0.08)));
    let mut per: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
    for (name, kind, x) in list {
        let t = MemAsset::new(SR as u32, 2, x);
        let secs = t.frames() as f64 / SR as f64;
        let v = heard::listen(&t, 0.0, secs, &|_| true).unwrap();
        let all = v.iter().filter(|p| p.kind != Kind::Silence).map(|p| p.to - p.from).sum::<f64>();
        println!("{name:>26} {:8} {:5.1} of {all:5.1} s  {}", kind.id(), of(&v, kind), heard::told(&v));
        let e = per.entry(kind.id()).or_default();
        (e.0, e.1) = (e.0 + of(&v, kind), e.1 + all);
    }
    println!("{per:?}");
    for (k, (r, a)) in &per {
        assert!(*a > 30.0 && r / a >= 0.9, "{k}: {r:.1} of {a:.1} s");
    }
}
/// What tells one voice from many: somebody who speaks rests and rings, a crowd does neither.
#[test]
fn one_voice_is_not_many() {
    // pulses of one pitch with pauses between words, and forty of them, each with its own pitch and its own times
    let one = |hz: f32, seed: u64| -> Vec<f32> {
        let mut r = Rng(seed);
        let (mut x, mut on, mut left, mut phase) = (vec![], true, 0usize, 0.0f32);
        for _ in 0..SR * 4 {
            if left == 0 {
                on = !on;
                left = (SR as f32 * if on { 0.12 + 0.2 * r.f() } else { 0.05 + 0.25 * r.f() }) as usize;
            }
            left -= 1;
            phase = (phase + hz / SR as f32).fract();
            x.push(if on { (1..12).map(|k| (std::f32::consts::TAU * phase * k as f32).sin() / k as f32).sum::<f32>() * 0.1 } else { 0.0 });
        }
        x
    };
    let (spread, pitched) = heard::voices(&one(140.0, 1), SR as u32);
    assert!(spread > 0.6 && pitched > 0.6, "{spread} {pitched}");
    let mut all = vec![0f32; SR * 4];
    for k in 0..40u64 {
        one(90.0 + 7.3 * k as f32, k + 2).iter().zip(&mut all).for_each(|(a, b)| *b += a);
    }
    let (spread, pitched) = heard::voices(&all, SR as u32);
    assert!((0.11..0.42).contains(&spread) && pitched < 0.12, "{spread} {pitched}");
    // the noise of a fan is nobody either: it does not move
    let mut r = Rng(3);
    let (spread, _) = heard::voices(&(0..SR * 4).map(|_| r.noise() * 0.1).collect::<Vec<_>>(), SR as u32);
    assert!(spread < 0.1, "{spread}");
    assert_eq!(heard::voices(&vec![0.0; SR], SR as u32), (9.0, 1.0), "nothing is nobody");
}
/// Real recordings, where this Mac has some: the sounds that iMovie comes with, and voices of the system. (They are not ours: nothing of them is kept.)
#[test]
fn recordings_of_this_mac() {
    let own = "/Applications/iMovie.app/Contents/Resources/iLife Sound Effects";
    let voices = "/System/Library/PrivateFrameworks/SiriTTSService.framework/Versions/A/Resources/InteractiveVoicePreviews";
    let files = |d: &str| -> Vec<std::path::PathBuf> {
        let mut v: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| ["caf", "m4a", "wav", "aiff"].iter().any(|x| e == *x))).collect();
        v.sort();
        v
    };
    let mut all: Vec<(Kind, std::path::PathBuf)> = vec![];
    for d in ["Ambience", "Animals", "Booms", "Foley", "Machines", "Sports", "Sci-Fi"] {
        all.extend(files(&format!("{own}/{d}")).into_iter().map(|f| (Kind::Effects, f)));
    }
    all.extend(files(&format!("{own}/Jingles")).into_iter().step_by(7).map(|f| (Kind::Music, f)));
    let neither = ["Swimming", "Small Child Giggle", "Children Aaaah", "Busy Station"];
    all.extend(files(&format!("{own}/People")).into_iter().filter(|f| !neither.iter().any(|n| f.to_string_lossy().contains(n))).map(|f| (Kind::Crowd, f)));
    all.extend(files(voices).into_iter().step_by(13).map(|f| (Kind::Speech, f)));
    if all.len() < 150 {
        return pn_base::skips::missing("recordings of this Mac (sounds of the system and its voices)");
    }
    let mut per: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for (kind, f) in all {
        let Ok(a) = pn_media::open_audio(&f, 0, SR as u32) else { continue };
        let Ok(v) = heard::listen(&*a, 0.0, 12.0, &|_| true) else { continue };
        let is = heard::main_kind(&v);
        let e = per.entry(kind.id()).or_default();
        (e.0, e.1) = (e.0 + (is == kind) as usize, e.1 + 1);
        if is != kind {
            let best = v.iter().max_by(|a, b| a.sure.total_cmp(&b.sure)).unwrap();
            println!("{:8} {} {} like {} {:.2}", kind.id(), f.file_name().unwrap().to_string_lossy(), heard::told(&v), best.like, best.sure);
        }
    }
    println!("{per:?}");
    let (r, n) = per.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    assert!(r as f64 >= n as f64 * 0.9, "{r} of {n}: {per:?}");
    assert!(per.len() == 4 && per.values().all(|(r, n)| *r as f64 >= *n as f64 * 0.8), "{per:?}");
}
fn heard_as(v: &[(&str, f32)]) -> Vec<Heard> {
    // windows of a second and a half, each half second anew, over five seconds
    (0..8).map(|k| Heard { from: k as f64 * 0.5, to: k as f64 * 0.5 + 1.5, kinds: v.iter().map(|x| (x.0.to_string(), x.1)).collect() }).collect()
}
/// What the words of the classifier become: the group that it is surest of, words that are understood before everything, and an effect where it is sure of
/// nothing.
#[test]
fn words_become_kinds() {
    let mut r = Rng(1);
    let x: Vec<f32> = (0..SR * 5).map(|_| r.noise() * 0.1).collect();
    for (words, kind, like) in [
        (vec![("speech", 0.9), ("music", 0.95)], Kind::Speech, "speech"),
        (vec![("speech", 0.5), ("music", 0.7)], Kind::Music, "music"),
        (vec![("whispering", 0.8)], Kind::Speech, "whispering"),
        (vec![("piano", 0.6), ("music", 0.4), ("water", 0.3)], Kind::Music, "piano"),
        (vec![("piano", 0.5), ("rain", 0.45)], Kind::Effects, "rain"),
        (vec![("applause", 0.6), ("rain", 0.5)], Kind::Crowd, "applause"),
        (vec![("cheering", 0.4), ("speech", 0.35)], Kind::Crowd, "cheering"),
        (vec![("laughter", 0.9)], Kind::Crowd, "laughter"),
        (vec![("chatter", 0.5), ("music", 0.1)], Kind::Crowd, "chatter"),
        (vec![("dog_bark", 0.7), ("speech", 0.2)], Kind::Effects, "dog_bark"),
        (vec![("silence", 0.9), ("engine", 0.2)], Kind::Effects, "engine"),
        // sure of nothing
        (vec![("music", 0.1), ("door", 0.05)], Kind::Effects, "door"),
    ] {
        let v = heard::judge(&heard_as(&words), &x, SR as u32, 0.0, 0.0, 5.0);
        assert!(v.len() == 10 && v.iter().all(|p| p.kind == kind && p.like == like), "{words:?}: {v:?}");
    }
    // quiet is silence, whatever is said
    let v = heard::judge(&heard_as(&[("speech", 0.9)]), &vec![0.0; SR * 5], SR as u32, 0.0, 0.0, 5.0);
    assert!(v.iter().all(|p| p.kind == Kind::Silence && p.sure == 1.0));
    // a half second of it, too
    let mut y = x.clone();
    y[SR * 195 / 100..SR * 255 / 100].fill(0.0);
    let v = heard::judge(&heard_as(&[("speech", 0.9)]), &y, SR as u32, 0.0, 0.0, 5.0);
    assert_eq!(v.iter().filter(|p| p.kind == Kind::Silence).map(|p| p.from).collect::<Vec<_>>(), [2.0]);
    // nearer windows count more: the change is where it is
    let mut h = heard_as(&[("speech", 0.9)]);
    h.iter_mut().filter(|w| w.from >= 2.0).for_each(|w| w.kinds = vec![("music".into(), 0.9)]);
    let v = heard::judge(&h, &x, SR as u32, 0.0, 0.0, 5.0);
    let at = v.iter().find(|p| p.kind == Kind::Music).unwrap().from;
    assert!((2.0..=3.0).contains(&at), "{at}");
    // without a classifier: the features of our own
    let v = heard::judge(&[], &x, SR as u32, 0.0, 0.0, 5.0);
    assert!(v.iter().all(|p| p.kind == Kind::Effects && p.like.is_empty()), "{v:?}");
    // what is kept says the shares, the greatest first
    let p = |from: f64, to: f64, kind| Part { from, to, kind, sure: 1.0, like: String::new() };
    let v = [p(0.0, 8.0, Kind::Speech), p(8.0, 9.5, Kind::Music), p(9.5, 10.0, Kind::Silence)];
    assert_eq!((heard::told(&v).as_str(), heard::main_kind(&v)), ("speech 80 %, music 15 %, silence 5 %", Kind::Speech));
    assert_eq!(heard::main_kind(&[p(0.0, 9.0, Kind::Silence), p(9.0, 10.0, Kind::Crowd)]), Kind::Crowd, "what sounds is what it is");
    assert_eq!(heard::main_kind(&[p(0.0, 9.0, Kind::Silence)]), Kind::Silence);
}
struct Kit {
    app: std::sync::Arc<App>,
    d: std::path::PathBuf,
    _home: pn_base::Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
}
/// The command: parts, shares, the main kind; a part of a recording, a clip; kept on request, undone, found, in a smart bin.
#[test]
fn it_is_kept_and_found() {
    let home = pn_base::Home::new();
    let d = std::env::temp_dir().join(format!("pn-heard-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    let mut talk = seconds(&voice::narration("en", &voice::EN, 0.25).0, 8.0);
    talk.extend(seconds(&music::render(&music::Spec { mood: "calm".into(), bpm: 72.0, secs: 12.0, seed: 8 }).0, 4.0));
    let water = seconds(&ambience::ambience("water", 6.0, 3), 6.0);
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    for (id, n, x) in [(7, "talk.wav", &talk), (8, "water.wav", &water)] {
        pn_audio::offline::write_wav(&d.join(n), SR as u32, 2, 24, x).unwrap();
        let dur = Time::from_secs(x.len() as f64 / 2.0 / SR as f64);
        let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: SR as u32, duration: dur, ..Default::default() }];
        p.add_media(MediaItem { id, name: n.into(), path: d.join(n).to_string_lossy().into(), info: MediaInfo { duration: dur, audio, ..Default::default() }, ..Default::default() });
    }
    p.add_media(MediaItem { id: 9, name: "mute.mov".into(), path: d.join("talk.wav").to_string_lossy().into(), ..Default::default() });
    let clip = Clip { id: 120, media: 7, src_in: Time::from_secs(9.0), dur: Time::SECOND * 2, ..Default::default() };
    let t = Track { id: 20, kind: TrackKind::Audio, clips: vec![std::sync::Arc::new(clip)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), audio: vec![std::sync::Arc::new(t)], ..Default::default() });
    let e = pn_engine::Engine::with(Document::new(p));
    e.sound.set_silent();
    let k = Kit { app: App::new(e), d, _home: home };
    let o = k.run("media_analyze", json!({"op": "sound", "ids": ["media:7", "media:8"]}));
    let (a, b) = (&o["results"][0], &o["results"][1]);
    assert_eq!((a["media"].as_str(), a["kind"].as_str(), b["kind"].as_str()), (Some("media:7"), Some("speech"), Some("effects")), "{o}");
    assert!((a["shares"]["speech"].as_f64().unwrap() - 0.66).abs() < 0.12 && (a["shares"]["music"].as_f64().unwrap() - 0.33).abs() < 0.12, "{a}");
    let parts = a["parts"].as_array().unwrap();
    assert!(parts[0]["from"] == 0.0 && parts[0]["kind"] == "speech" && parts.last().unwrap()["to"] == 12.0 && parts.last().unwrap()["kind"] == "music", "{a}");
    assert!((parts.last().unwrap()["from"].as_f64().unwrap() - 8.0).abs() <= 1.0, "{a}");
    assert!(k.app.project().media[&7].info.meta.is_empty(), "nothing is kept unasked");
    // a part, and a clip: what it shows, not all of its recording
    let o = k.run("media_analyze", json!({"op": "sound", "ids": ["media:7"], "from": "9s", "to": "11s"}));
    assert_eq!((o["results"][0]["kind"].as_str(), o["results"][0]["parts"][0]["from"].as_f64()), (Some("music"), Some(9.0)), "{o}");
    let o = k.run("media_analyze", json!({"op": "sound", "clips": ["clip:120"]}));
    assert_eq!((o["results"][0]["kind"].as_str(), o["results"][0]["clip"].as_str(), o["results"][0]["parts"][0]["from"].as_f64()), (Some("music"), Some("clip:120"), Some(9.0)), "{o}");
    // kept, in one step
    let found = |k: &Kit, q: &str| -> Vec<u64> {
        let o = k.run("media_get", json!({"text": q}));
        let mut v: Vec<u64> = o["items"].as_array().unwrap_or_else(|| panic!("{o}")).iter().map(|m| m["id"].as_str().unwrap()[6..].parse().unwrap()).collect();
        v.sort();
        v
    };
    assert_eq!(found(&k, "sound:no"), [7, 8, 9]);
    let o = k.run("media_analyze", json!({"op": "sound", "ids": ["media:7", "media:8"], "write": true}));
    assert!(o["results"].as_array().unwrap().len() == 2);
    let m = k.app.project().media[&7].info.meta.clone();
    assert!(m["sound.kind"] == "speech" && m["sound.heard"].starts_with("speech ") && m["sound.heard"].contains(", music "), "{m:?}");
    for (q, want) in [("sound:speech", vec![7]), ("sound:music", vec![7]), ("sound:effects", vec![8]), ("sound:crowd", vec![]), ("sound:yes", vec![7, 8]), ("sound:no", vec![9]), ("-sound:speech", vec![8, 9]), ("sound:speech sound:effects", vec![])] {
        assert_eq!(found(&k, q), want, "{q}");
    }
    let b = k.run("media_set", json!({"op": "bin_create", "name": "Voices", "query": "sound:speech"}))["bin"].clone();
    let o = k.run("media_get", json!({"bin": b}));
    assert!(o["items"].as_array().unwrap().len() == 1 && o["items"][0]["id"] == "media:7", "{o}");
    let o = k.run("media_get", json!({"text": "sound:noise"}));
    assert!(o.to_string().contains("can match nothing"), "{o}");
    k.run("history", json!({"op": "undo", "count": 2}));
    assert!(k.app.project().media.values().all(|m| m.info.meta.is_empty()));
    // what has no sound, what is not there
    for (v, why) in [(json!({"ids": ["media:9"]}), "has no sound"), (json!({"ids": ["media:77"]}), "no media:77"), (json!({}), "give ids"), (json!({"ids": ["media:7"], "from": "20s"}), "20")] {
        let mut v = v;
        v["op"] = json!("sound");
        let e = k.call("media_analyze", v.clone()).err().unwrap_or_else(|| panic!("{v} went through"));
        assert!(e.contains(why), "{v}: {e}");
    }
    std::fs::remove_file(k.d.join("water.wav")).unwrap();
    let e = k.call("media_analyze", json!({"op": "sound", "ids": ["media:7", "media:8"]})).unwrap_err();
    assert!(e.contains("water.wav' is offline"), "before anything is listened to: {e}");
}

/// (the judge's) Crowds and voices that the numbers were not chosen on: other people, other numbers of them, other small rooms; one who speaks in a room,
/// with a quieter second person behind. (In larger rooms that are made, of 0.6 s and more, the classifier of the system hears music and noises: crowds and single voices
/// alike. Only recordings can say what it does there.)
#[test]
fn crowds_of_other_people_in_other_rooms() {
    let talk = voices(60, "judge7", &|_, own| format!("{own} {own} {own}"));
    if talk.len() < 24 {
        return pn_base::skips::missing("voices of this Mac to speak with (say -v)");
    }
    // every second of them
    let (even, odd): (Vec<_>, Vec<_>) = talk.iter().cloned().enumerate().partition(|x| x.0 % 2 == 0);
    let (even, odd): (Vec<Vec<f32>>, Vec<Vec<f32>>) = (even.into_iter().map(|x| x.1).collect(), odd.into_iter().map(|x| x.1).collect());
    let secs = 10.0;
    let mut list: Vec<(String, Kind, Vec<f32>)> = vec![];
    for (who, v) in [("even", &even), ("odd", &odd)] {
        for (layers, t, wet) in [(12, 0.0, 0.0), (20, 0.25, 0.2), (32, 0.3, 0.25), (60, 0.0, 0.0)] {
            let x = together(v, secs, layers, layers as u64 * 7 + 1);
            list.push((format!("{layers} {who} in {t}"), Kind::Crowd, loud(if t > 0.0 { hall(&x, t, wet, 11) } else { x }, 0.05)));
        }
        for (k, x) in v.iter().enumerate().step_by(4) {
            let x = together(std::slice::from_ref(x), secs, 1, k as u64 + 100);
            let quiet = together(std::slice::from_ref(&v[(k + 5) % v.len()]), secs, 1, k as u64 + 200);
            let two: Vec<f32> = x.iter().zip(&quiet).map(|(a, b)| a + 0.2 * b).collect();
            list.push((format!("one {who}"), Kind::Speech, loud(x.clone(), 0.05)));
            list.push((format!("one {who} in a room"), Kind::Speech, loud(hall(&x, 0.3, 0.25, 5), 0.08)));
            list.push((format!("one {who}, another behind"), Kind::Speech, loud(two, 0.08)));
        }
    }
    let mut per: BTreeMap<&str, (f64, f64, f64)> = BTreeMap::new();
    for (name, kind, x) in list {
        let t = MemAsset::new(SR as u32, 2, x);
        let secs = t.frames() as f64 / SR as f64;
        let v = heard::listen(&t, 0.0, secs, &|_| true).unwrap();
        let all = v.iter().filter(|p| p.kind != Kind::Silence).map(|p| p.to - p.from).sum::<f64>();
        println!("{name:>30} {:8} {:5.1} of {all:5.1} s  {}", kind.id(), of(&v, kind), heard::told(&v));
        let e = per.entry(kind.id()).or_default();
        (e.0, e.1) = (e.0 + of(&v, kind), e.1 + all);
        e.2 += of(&v, if kind == Kind::Crowd { Kind::Speech } else { Kind::Crowd });
    }
    println!("{per:?}");
    for (k, (r, a, _)) in &per {
        assert!(*a > 30.0 && r / a >= 0.9, "{k}: {r:.1} of {a:.1} s");
    }
}

/// Recordings of others, as FSD50K has them (Freesound, CC0 and CC BY 3.0; : crowds, speech, music and noises that people recorded and named. Not in the
/// repository: `PN_REAL_SOUNDS`, else target/scratch/real/fsd/wav of this tree; what is not there is said. Of each recording the kind that it is heard as most.
#[test]
fn recordings_of_others() {
    let dir = std::env::var_os("PN_REAL_SOUNDS").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/real/fsd/wav"));
    let list = std::fs::read_to_string(dir.join("list.txt")).unwrap_or_default();
    if list.is_empty() {
        return pn_base::skips::missing("recordings of FSD50K");
    }
    let mut per: BTreeMap<String, (usize, usize, f64, f64)> = BTreeMap::new();
    for l in list.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let (kind, id) = (f[0], f[1]);
        let Ok(a) = pn_media::open_audio(&dir.join(format!("{kind}-{id}.wav")), 0, SR as u32) else { continue };
        if a.wait_ready(a.frames()).is_err() {
            continue;
        }
        let v = heard::listen(&*a, 0.0, a.frames() as f64 / SR as f64, &|_| true).unwrap();
        let want = Kind::ALL.iter().copied().find(|k| k.id() == kind).unwrap();
        let main = heard::main_kind(&v);
        let sound = v.iter().filter(|p| p.kind != Kind::Silence).map(|p| p.to - p.from).sum::<f64>();
        let e = per.entry(kind.to_string()).or_default();
        (e.0, e.1, e.2, e.3) = (e.0 + (main == want) as usize, e.1 + 1, e.2 + of(&v, want), e.3 + sound);
        if main != want {
            println!("{kind} {id}: {} ({})", heard::told(&v), f[2]);
        }
    }
    let (right, all) = per.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    println!("{per:?}: {right} of {all} recordings");
    assert!(all >= 80 && right as f64 >= all as f64 * 0.9, "{per:?}");
    assert!(per.values().all(|e| e.0 as f64 >= e.1 as f64 * 0.8), "{per:?}");
}
