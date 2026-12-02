//! multi-auto-switch: who speaks, by the sound of the angles and by the mouths in their pictures. A dialogue between people who are drawn (their faces are
//! found and their mouths read by the system), with the label of every tenth of a second: what is shown is who speaks in nine of ten of them or more, where
//! the microphones tell, where they hear the same, and where they tell wrong. What a picture cannot say is said, and the sound alone decides.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

const W: u32 = 640;
const H: u32 = 360;
const FPS: usize = 25;
const SR: usize = 48000;
/// Seconds of the dialogue.
const SECS: usize = 36;
const STEPS: usize = SECS * 10;

struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}
/// Who speaks from when to when, by turns, with pauses.
fn turns(seed: u64) -> Vec<(usize, f64, f64)> {
    let mut r = Rng(seed);
    let (mut v, mut at, mut who) = (vec![], 0.4, 0);
    while at < SECS as f64 - 1.5 {
        let long = (2.0 + 2.5 * r.unit()).min(SECS as f64 - 0.3 - at);
        v.push((who, at, at + long));
        at += long + 0.25 + 0.2 * r.unit();
        who = 1 - who;
    }
    v
}
fn label(v: &[(usize, f64, f64)]) -> Vec<Option<usize>> {
    (0..STEPS).map(|k| (k as f64 + 0.5) * 0.1).map(|t| v.iter().find(|x| x.1 <= t && t < x.2).map(|x| x.0)).collect()
}
/// Syllables of one person: how far the mouth is open, and how loud the voice is.
fn mouth(v: &[(usize, f64, f64)], who: usize, t: f64) -> f64 {
    let Some((_, a, _)) = v.iter().find(|x| x.0 == who && x.1 <= t && t < x.2) else { return 0.0 };
    let u = t - a;
    let wave = (std::f64::consts::TAU * 4.3 * u).sin() * 0.35 + (std::f64::consts::TAU * 2.1 * u + 1.0).sin() * 0.2 + 0.45;
    wave.clamp(0.0, 1.0)
}
/// The dry voice of a person.
fn voice(v: &[(usize, f64, f64)], who: usize) -> Vec<f32> {
    let mut r = Rng(77 + who as u64);
    let mut y = 0.0;
    (0..SECS * SR)
        .map(|i| {
            let t = i as f64 / SR as f64;
            let m = mouth(v, who, t);
            let f = 160.0 + 70.0 * who as f64;
            let x: f64 = (1..14).map(|h| (std::f64::consts::TAU * f * h as f64 * t).sin()).sum::<f64>() * 0.03 + (r.unit() - 0.5) * 0.06;
            y += 0.4 * (x - y);
            (y * m) as f32
        })
        .collect()
}
struct Film {
    path: PathBuf,
}
/// A movie with its sound, by software encoders. `people`: what the picture shows at a time.
fn movie(dir: &std::path::Path, name: &str, people: &dyn Fn(f64) -> Vec<Place>, sound: &[f32]) -> Option<Film> {
    let wav = dir.join(format!("{name}.raw"));
    std::fs::write(&wav, sound.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32000.0) as i16).to_le_bytes()).collect::<Vec<u8>>()).unwrap();
    let path = dir.join(format!("{name}.mov"));
    let Ok(mut child) = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", &format!("{W}x{H}"), "-r", &FPS.to_string(), "-i", "-"])
        .args(["-f", "s16le", "-ar", &SR.to_string(), "-ac", "1", "-i"])
        .arg(&wav)
        .args(["-map", "0:v", "-map", "1:a", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-crf", "14", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"])
        .arg(&path)
        .stdin(Stdio::piped())
        .spawn()
    else {
        pn_base::skips::missing("ffmpeg");
        return None;
    };
    let mut pipe = child.stdin.take().unwrap();
    // a mouth has six places: each picture is drawn once
    let mut made: HashMap<Vec<u32>, Vec<u8>> = HashMap::new();
    for i in 0..SECS * FPS {
        let p = people(i as f64 / FPS as f64);
        let key: Vec<u32> = p.iter().map(|x| (x.who.open * 5.0).round() as u32).collect();
        let px = made.entry(key).or_insert_with(|| {
            let q: Vec<Place> = p.iter().map(|x| Place { who: Person { open: (x.who.open * 5.0).round() / 5.0, ..x.who }, ..*x }).collect();
            portrait(W, H, &q, 1.0).bgra
        });
        pipe.write_all(px).unwrap();
    }
    drop(pipe);
    assert!(child.wait().unwrap().success());
    Some(Film { path })
}
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    clip: String,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b_lips/{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
impl Rig {
    fn new(dir: PathBuf, films: &[Film]) -> Rig {
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: W, height: H, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() })], ..Default::default() });
        let mut r = Rig { app: App::new(Engine::with(Document::new(p))), dir, clip: String::new() };
        let ids: Vec<Value> = films.iter().map(|f| r.ok("media_import", json!({"paths": [f.path]}))["imported"][0]["id"].clone()).collect();
        let o = r.ok("multicam", json!({"op": "create", "media": ids, "method": "start", "names": "file", "name": "Talk", "place": true}));
        r.clip = o["placed"]["video"][0].as_str().unwrap().to_string();
        r
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value, String> {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    fn switch(&self, rules: Value) -> Result<Value, String> {
        let mut x = json!({"min_shot": 1.0, "max_shot": 0, "reaction": 0, "lead": 0});
        for (k, v) in rules.as_object().unwrap() {
            x[k] = v.clone()
        }
        self.call("multicam", json!({"op": "auto_switch", "clip": self.clip, "rules": x, "dry_run": true}))
    }
}
/// The share of the spoken tenths in which the angle of the one who speaks is shown.
fn accuracy(o: &Value, label: &[Option<usize>]) -> f64 {
    let cuts: Vec<(f64, usize)> = o["cuts"].as_array().unwrap().iter().map(|c| (c["at"]["s"].as_f64().or(c["at"]["seconds"].as_f64()).unwrap_or_else(|| panic!("{c}")), c["angle"].as_u64().unwrap() as usize)).collect();
    let spoken: Vec<usize> = (0..label.len()).filter(|k| label[*k].is_some()).collect();
    let right = spoken.iter().filter(|k| cuts.iter().rev().find(|c| c.0 <= (**k as f64 + 0.5) * 0.1).map(|c| c.1) == label[**k]).count();
    right as f64 / spoken.len() as f64
}
fn one(v: &[(usize, f64, f64)], who: usize) -> impl Fn(f64) -> Vec<Place> + '_ {
    move |t| vec![Place { who: Person { open: mouth(v, who, t) as f32, ..Person::cast(who) }, head: [0.5, 0.42], size: 0.22 }]
}
fn mixed(own: &[f32], other: &[f32], k: f32, seed: u64) -> Vec<f32> {
    let mut r = Rng(seed);
    own.iter().zip(other).map(|(a, b)| a + k * b + (r.unit() as f32 - 0.5) * 0.002).collect()
}
#[test]
fn who_speaks_is_shown() {
    let v = turns(5);
    let l = label(&v);
    let (a, b) = (voice(&v, 0), voice(&v, 1));
    let dir = folder("dialog");
    // the same people, three kinds of microphones
    let tell = [mixed(&a, &b, 0.35, 1), mixed(&b, &a, 0.35, 2)];
    let same = [mixed(&a, &b, 1.0, 3), mixed(&b, &a, 1.0, 3)];
    // the first microphone is handled: what the second person says in two of three turns is loudest there
    let mut wrong = tell.clone();
    for (n, t) in v.iter().filter(|x| x.0 == 1).enumerate().filter(|x| x.0 % 3 != 2) {
        let _ = n;
        for i in (t.1 * SR as f64) as usize..(t.2 * SR as f64) as usize {
            (wrong[0][i], wrong[1][i]) = (b[i] * 1.0, b[i] * 0.35);
        }
    }
    let mut out = vec![];
    for (name, mics) in [("tell", tell), ("same", same), ("wrong", wrong)] {
        let d = dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        let Some(x) = movie(&d, "left", &one(&v, 0), &mics[0]) else { return };
        let Some(y) = movie(&d, "right", &one(&v, 1), &mics[1]) else { return };
        let r = Rig::new(d, &[x, y]);
        let with = r.switch(json!({})).unwrap();
        let without = r.switch(json!({"lips": false}));
        let heard = without.as_ref().map(|o| accuracy(o, &l)).unwrap_or(0.0);
        println!("{name}: {:.1} % with the mouths, {:.1} % by sound alone; {}", accuracy(&with, &l) * 100.0, heard * 100.0, with["lips"]);
        out.push((name, accuracy(&with, &l), heard, with));
    }
    for (name, seen, _, o) in &out {
        assert!(*seen >= 0.9, "{name}: {seen} {o}");
        assert!(o["warnings"].is_null() && o["warning"].is_null(), "{name}: nothing is in doubt: {o}");
        assert!(o["lips"].as_array().unwrap().iter().all(|x| x["not_told"].is_null() && x["seen_s"].as_f64().unwrap() > 20.0), "{}", o["lips"]);
    }
    assert!(out[0].2 >= 0.9, "where the microphones tell, the sound alone is enough: {}", out[0].2);
    assert!(out[1].2 < 0.7 && out[2].2 < 0.8, "where they do not, it is not: {} {}", out[1].2, out[2].2);
}
/// Rules: no shot shorter than the least length, the wide shot where several speak and at the beginning; what cannot be told of a picture is said.
#[test]
fn what_cannot_be_told_is_said() {
    let v = turns(9);
    let l = label(&v);
    let (a, b) = (voice(&v, 0), voice(&v, 1));
    let dir = folder("wide");
    let Some(left) = movie(&dir, "left", &one(&v, 0), &mixed(&a, &b, 0.35, 1)) else { return };
    // nobody in the picture, and both of them in the third
    let Some(right) = movie(&dir, "right", &|_| vec![], &mixed(&b, &a, 0.35, 2)) else { return };
    let both = |t: f64| vec![Place { who: Person { open: mouth(&v, 0, t) as f32, ..Person::cast(0) }, head: [0.3, 0.45], size: 0.16 }, Place { who: Person { open: mouth(&v, 1, t) as f32, ..Person::cast(1) }, head: [0.7, 0.45], size: 0.16 }];
    let Some(wide) = movie(&dir, "wide", &both, &mixed(&a, &b, 1.0, 4)) else { return };
    let r = Rig::new(dir, &[left, right, wide]);
    let o = r.switch(json!({"wide": ["wide"], "min_shot": 1.5, "opening": 2.0})).unwrap();
    let text = o.to_string();
    assert!(text.contains("'right': its picture shows no face; its sound alone decides"), "{text}");
    assert!(text.contains("'wide': its picture shows several faces that cannot be told apart; its sound alone decides"), "{text}");
    assert!(!text.contains("'left':"), "{text}");
    let cuts = o["cuts"].as_array().unwrap();
    assert_eq!((cuts[0]["angle"].as_u64(), cuts[0]["why"].as_str()), (Some(2), Some("opening")), "{o}");
    assert!(cuts.iter().all(|c| c["seconds"].as_f64().unwrap() >= 1.49), "{o}");
    // the sound alone finds them all the same, from the opening on
    let rest: Vec<Option<usize>> = l.iter().enumerate().map(|(k, x)| if k < 25 { None } else { *x }).collect();
    let x = accuracy(&o, &rest);
    assert!(x >= 0.9, "{x} {o}");
    // mouths that nobody asks for are not looked at
    let o = r.switch(json!({"lips": false, "wide": ["wide"]})).unwrap();
    assert!(o["lips"].is_null() && !o.to_string().contains("sound alone"), "{o}");
}
