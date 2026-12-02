//! Where the scenes of a flat file change (media-scene-detect): a reel of 200 cuts and 20 dissolves as a movie, the threshold, and what is done with the list
//! that was looked through. (The rule itself, against other reels: engine/src/scenes.rs.)
mod common;
use common::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const W: usize = 128;
const H: usize = 72;
struct R(u64);
impl R {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 1_000_000) as f32 / 1e6
    }
    fn r(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
}
/// A view of somewhere: waves of colour, a camera that turns, something that passes by.
struct View {
    base: [f32; 3],
    waves: Vec<[f32; 7]>,
    turn: [f32; 2],
    ball: [f32; 6],
}
fn view(r: &mut R) -> View {
    View {
        base: std::array::from_fn(|_| r.r(0.15, 0.75)),
        waves: (0..6).map(|_| [r.r(-0.18, 0.18), r.r(-0.18, 0.18), r.r(0.0, 6.28), r.r(0.04, 0.14), r.r(0.2, 1.0), r.r(0.2, 1.0), r.r(0.2, 1.0)]).collect(),
        turn: [r.r(-1.6, 1.6), r.r(-0.6, 0.6)],
        ball: [r.r(10.0, 118.0), r.r(10.0, 62.0), r.r(-1.5, 1.5), r.r(6.0, 16.0), r.f(), r.f()],
    }
}
fn draw(v: &View, t: f32, r: &mut R) -> Vec<[f32; 3]> {
    let mut out = Vec::with_capacity(W * H);
    for y in 0..H {
        for x in 0..W {
            let (a, b) = (x as f32 + v.turn[0] * t, y as f32 + v.turn[1] * t);
            let mut p = v.base;
            for w in &v.waves {
                let k = (w[0] * a + w[1] * b + w[2]).sin() * w[3];
                (0..3).for_each(|c| p[c] += k * w[4 + c])
            }
            let (dx, dy) = (v.ball[0] + v.ball[2] * t - x as f32, v.ball[1] - y as f32);
            if dx * dx + dy * dy < v.ball[3] * v.ball[3] {
                p = [v.ball[4], v.ball[5], 0.4]
            }
            out.push(p.map(|c| (c + r.r(-0.015, 0.015)).clamp(0.0, 1.0)))
        }
    }
    out
}
type Truth = Vec<(i64, i64)>;
/// The reel as a movie, and where its scenes change: (from, to), both the same for a cut.
fn reel(name: &str, scenes: usize, mixed: usize, seed: u64) -> Option<(PathBuf, Truth)> {
    let mut r = R(seed);
    let every = scenes / mixed.max(1);
    let mut pictures: Vec<u8> = vec![];
    let mut put = |p: &[[f32; 3]]| pictures.extend(p.iter().flatten().map(|c| (c * 255.0 + 0.5) as u8));
    let (mut v, mut t, mut n) = (view(&mut r), 0.0, 0i64);
    let mut truth = vec![];
    for s in 1..=scenes {
        for _ in 0..r.r(14.0, 34.0) as usize {
            put(&draw(&v, t, &mut r));
            (t, n) = (t + 1.0, n + 1)
        }
        if s == scenes {
            break;
        }
        let next = view(&mut r);
        let a = n;
        let mut u = 0.0;
        if s % every == every / 2 && truth.iter().filter(|x: &&(i64, i64)| x.0 != x.1).count() < mixed {
            let len = r.r(10.0, 30.0) as usize;
            for k in 1..=len {
                let (x, y) = (draw(&v, t, &mut r), draw(&next, u, &mut r));
                let m = k as f32 / (len + 1) as f32;
                put(&x.iter().zip(&y).map(|(p, q)| std::array::from_fn(|c| p[c] * (1.0 - m) + q[c] * m)).collect::<Vec<_>>());
                (t, u, n) = (t + 1.0, u + 1.0, n + 1)
            }
        }
        truth.push((a, n));
        (v, t) = (next, u)
    }
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/exchange/fixtures");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.canonicalize().unwrap().join(format!("reel-{name}-{seed}.mov"));
    if !f.exists() {
        let tmp = f.with_file_name(format!("tmp-{}-reel-{name}.mov", std::process::id()));
        let c = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "prores_ks", "-profile:v", "1", "-threads", "4"])
            .arg(&tmp)
            .stdin(Stdio::piped())
            .spawn();
        let Ok(mut c) = c else {
            pn_base::skips::missing("ffmpeg");
            return None;
        };
        c.stdin.take().unwrap().write_all(&pictures).unwrap();
        assert!(c.wait().unwrap().success());
        std::fs::rename(&tmp, &f).unwrap();
    }
    Some((f, truth))
}
fn import(k: &Kit, f: &PathBuf) -> String {
    k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
fn cuts(k: &Kit, m: &str, sensitivity: f64) -> Vec<Value> {
    k.ok("media_analyze", json!({"op": "scene_cuts", "ids": [m], "sensitivity": sensitivity}))["results"][0]["cuts"].as_array().unwrap().clone()
}
/// 200 cuts and 20 dissolves, decoded from a movie and looked at as the product does: recall at least 0.98, precision at least 0.97. A dissolve is one change,
/// and is called one.
#[test]
fn two_hundred_cuts_and_twenty_dissolves() {
    let Some((f, truth)) = reel("long", 221, 20, 0x5eed_0001) else { return };
    assert_eq!((truth.len(), truth.iter().filter(|t| t.0 != t.1).count()), (220, 20));
    let k = empty("b-scenes-long");
    let m = import(&k, &f);
    let found = cuts(&k, &m, 0.5);
    let mut used = vec![false; truth.len()];
    let mut wrong = vec![];
    for c in &found {
        let at = c["frame"].as_i64().unwrap();
        let hit = truth.iter().position(|t| match c["kind"].as_str() {
            Some("cut") => t.0 == t.1 && (at - t.0).abs() <= 1,
            Some("dissolve") => t.0 != t.1 && at > t.0 - 3 && at < t.1 + 3 && c["to"].as_f64().unwrap() > c["from"].as_f64().unwrap() && c["frames"].as_i64().unwrap() > 4,
            _ => false,
        });
        match hit {
            Some(i) if !used[i] => used[i] = true,
            _ => wrong.push(c.clone()),
        }
    }
    let hits = used.iter().filter(|u| **u).count() as f64;
    let (recall, precision) = (hits / truth.len() as f64, hits / found.len() as f64);
    println!("recall {recall:.3}, precision {precision:.3}; wrong {wrong:?}; missed {:?}", truth.iter().zip(&used).filter(|x| !x.1).map(|x| x.0).collect::<Vec<_>>());
    assert!(recall >= 0.98 && precision >= 0.97, "recall {recall}, precision {precision}");
}
/// The threshold: less is found by a stricter one, more by a more sensitive one. Of the list some are chosen: only there the clips are divided, and the
/// subclips are the scenes between them, whole frames, without gaps, in a bin of the recording, one step that undo takes back.
#[test]
fn what_was_chosen_of_the_list_is_done() {
    let Some((f, truth)) = reel("short", 9, 1, 0x5eed_0002) else { return };
    let k = empty("b-scenes-short");
    let m = import(&k, &f);
    let n = |s: f64| cuts(&k, &m, s).len();
    let (strict, middle, open) = (n(0.0), n(0.5), n(1.0));
    assert!(strict <= middle && middle <= open, "{strict} {middle} {open}");
    // two greys that are nearly one
    let greys = fixture("two-greys.mov", &["-f", "lavfi", "-t", "1", "-i", "color=c=0x666666:size=128x72:rate=25", "-f", "lavfi", "-t", "1", "-i", "color=c=0x6a6a6a:size=128x72:rate=25", "-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0", "-c:v", "prores_ks", "-profile:v", "1"]);
    let greys = import(&k, &greys.unwrap());
    assert_eq!([0.0, 1.0].map(|s| cuts(&k, &greys, s).iter().map(|c| c["frame"].as_i64().unwrap()).collect::<Vec<_>>()), [vec![], vec![25]]);
    k.ok("media_set", json!({"op": "remove", "ids": [greys]}));
    let found = cuts(&k, &m, 0.5);
    assert_eq!(found.len(), truth.len(), "{found:?} {truth:?}");
    // every second of them
    let chosen: Vec<f64> = found.iter().step_by(2).map(|c| c["t"].as_f64().unwrap()).collect();
    let frames: Vec<i64> = chosen.iter().map(|t| (t * 25.0).round() as i64).collect();
    k.ok("timeline", json!({"op": "from_media", "media": [m], "name": "T"}));
    let c = k.p().active().unwrap().video[0].clips[0].id;
    k.ok("media_analyze", json!({"op": "split_at_cuts", "clips": [format!("clip:{c}")], "cuts": chosen}));
    let q = k.p().active().unwrap().clone();
    let starts: Vec<i64> = q.video[0].clips.iter().skip(1).map(|c| q.rate.to_frame_round(c.start)).collect();
    assert_eq!(starts, frames);
    k.ok("history", json!({"op": "undo"}));
    let bins = k.p().bins.len();
    let r = k.ok("media_analyze", json!({"op": "subclips", "ids": [m], "cuts": chosen}));
    let v = r["subclips"].as_array().unwrap();
    assert_eq!(v.len(), chosen.len() + 1, "{r}");
    let p = k.p();
    let bin = p.bins.iter().find(|b| format!("bin:{}", b.id) == r["bin"]).unwrap();
    assert!(p.bins.len() == bins + 1 && bin.name.starts_with("reel-short"));
    let (mut at, mut names) = (pn_base::Time::ZERO, vec![]);
    for x in v {
        let i = p.media.values().find(|i| format!("media:{}", i.id) == x["media"]).unwrap();
        let [a, b] = i.limit.unwrap();
        assert_eq!((a, i.bin), (at, bin.id));
        at = b;
        names.push(i.name.clone());
    }
    let whole = p.media.values().find(|i| format!("media:{}", i.id) == m.as_str()).unwrap();
    assert_eq!(at, whole.info.video[0].rate.from_frame(whole.info.video[0].frames));
    assert!(names[0].ends_with("· 01") && names[1].ends_with("· 02"), "{names:?}");
    k.ok("history", json!({"op": "undo"}));
    assert_eq!((k.p().bins.len(), k.p().media.len()), (bins, 1));
    // without a list it finds them itself
    let r = k.ok("media_analyze", json!({"op": "subclips", "ids": [m]}));
    assert_eq!(r["subclips"].as_array().unwrap().len(), truth.len() + 1);
    // a place that is none
    let e = k.no("media_analyze", json!({"op": "subclips", "ids": [m], "cuts": [9999]}));
    assert!(e.contains("is not inside of"), "{e}");
    let e = k.no("media_analyze", json!({"op": "subclips", "ids": [m, m], "cuts": [1]}));
    assert!(e.contains("one recording"), "{e}");
}
