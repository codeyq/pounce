//! From the card to the first cut: what is written in pictures is found by typing it (ai-ocr-objects).
mod common;
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
#[path = "../../vision/tests/common/slate.rs"]
#[allow(dead_code)]
mod slates;
use common::*;
use pn_base::*;
use pn_vision::geom::Box2;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const BOLD: &str = "/System/Library/Fonts/Supplemental/Arial Bold.ttf";
const HAN: &str = "/System/Library/Fonts/Hiragino Sans GB.ttc";
/// Six seconds in 25 frames: a sign in Chinese up to 1.48 s, and a word that goes from left to right from 2 to 4 s (200 points a second).
fn signs() -> Option<PathBuf> {
    let vf = format!(
        "drawtext=fontfile='{HAN}':text='禁止停车':fontsize=72:fontcolor=white:x=120:y=500:enable='lt(t,1.5)',drawtext=fontfile='{BOLD}':text='LIGHTHOUSE':fontsize=72:fontcolor=yellow:x=100+200*(t-2):y=160:enable='between(t,2,3.99)'"
    );
    fixture("b-prep-signs.mp4", &["-f", "lavfi", "-i", "color=c=0x24405c:s=1280x720:r=25:d=6", "-vf", &vf, "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
}
/// Brings a file in; its address.
fn import(k: &Kit, f: &Path) -> String {
    let had: Vec<Id> = k.p().media.keys().copied().collect();
    k.ok("media_import", json!({"paths": [f]}));
    format!("media:{}", k.p().media.keys().find(|i| !had.contains(i)).unwrap())
}
fn found(k: &Kit, q: &str) -> Vec<Value> {
    k.ok("media_search", json!({"mode": "seen", "query": q}))["hits"].as_array().unwrap().clone()
}
/// Where the yellow letters are at a time of the film.
fn ink(t: f64) -> Box2 {
    let o = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(signs().unwrap())
        .args(["-vf", &format!("select='gte(n,{})'", (t * 25.0 + 1e-3).floor()), "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    let (mut x0, mut y0, mut x1, mut y1) = (1280, 720, 0, 0);
    for (i, c) in o.stdout.chunks_exact(3).enumerate().filter(|(_, c)| c[0] > 160 && c[1] > 160 && c[2] < 110) {
        let _ = c;
        (x0, y0, x1, y1) = (x0.min(i % 1280), y0.min(i / 1280), x1.max(i % 1280 + 1), y1.max(i / 1280 + 1));
    }
    Box2::new(x0 as f32 / 1280.0, y0 as f32 / 720.0, (x1 - x0) as f32 / 1280.0, (y1 - y0) as f32 / 720.0)
}
fn at(h: &Value) -> Box2 {
    let n = |x: &str| h["bounds"][x].as_f64().unwrap() as f32;
    Box2::new(n("x"), n("y"), n("w"), n("h"))
}
/// The whole way: read, kept, found by typing it with the time at which it is seen and the place where it stands, by the search of the pool and by a smart bin; one step
/// takes it back; after saving, packing and opening elsewhere it is found all the same.
#[test]
fn a_word_on_a_sign_is_found_by_typing_it() {
    let _home = pn_base::Home::new();
    let k = empty("b-prep-signs");
    let Some(f) = signs() else { return };
    let here = k.dir.join("day.mp4");
    std::fs::copy(&f, &here).unwrap();
    let id = import(&k, &here);
    // nothing is known before, and the answer says what to do
    let o = k.ok("media_search", json!({"mode": "seen", "query": "lighthouse"}));
    assert!(o["hits"] == json!([]) && o["hint"].as_str().unwrap().contains("op=ocr"), "{o}");
    // what is read and not kept changes nothing
    let o = k.ok("media_analyze", json!({"op": "ocr", "ids": [id]}));
    assert!(o["results"][0]["text"].as_array().unwrap().len() >= 2 && found(&k, "lighthouse").is_empty(), "{o}");
    let o = k.ok("media_analyze", json!({"op": "ocr", "ids": [id], "write": true}));
    assert_eq!(o["kept"], 2, "{o}");
    let check = |k: &Kit| {
        let h = found(k, "Lighthouse");
        assert_eq!(h.len(), 1, "{h:?}");
        let (from, to) = (h[0]["from"].as_f64().unwrap(), h[0]["to"].as_f64().unwrap());
        assert!((2.0..2.6).contains(&from) && (3.4..4.0).contains(&to), "{from} {to}");
        // it lies on the letters when it is first seen, and in every frame while they move
        assert!(at(&h[0]).iou(&ink(from)) >= 0.8, "{:?} {:?}", at(&h[0]), ink(from));
        let m = k.p().media.values().next().unwrap().clone();
        let s = m.sights().find(|s| s.1.text == "LIGHTHOUSE").unwrap().1;
        for i in 0..8 {
            let t = s.from + (s.to - s.from) * i / 8;
            let [x, y, w, h] = s.at(t);
            assert!(Box2::new(x, y, w, h).iou(&ink(t.secs())) >= 0.8, "{}: {:?} {:?}", t.secs(), s.at(t), ink(t.secs()));
        }
        assert_eq!(found(k, "停车").len(), 1);
        assert!(found(k, "harbour").is_empty());
    };
    check(&k);
    // the search of the pool and smart bins
    let names = |k: &Kit, a: Value| k.ok("media_get", a)["items"].as_array().unwrap().len();
    assert_eq!([("lighthouse", 1), ("seen:lighthouse", 1), ("seen:停车", 1), ("seen:harbour", 0), ("seen:yes", 1), ("seen:no", 0), ("seen:day.mp4", 0)].map(|q| names(&k, json!({"text": q.0})) == q.1), [true; 7]);
    let b = k.ok("media_set", json!({"op": "bin_create", "name": "Signs", "query": "seen:lighthouse"}))["bin"].clone();
    assert_eq!(names(&k, json!({"bin": b})), 1);
    // one step
    k.ok("history", json!({"op": "undo"}));
    k.ok("history", json!({"op": "undo"}));
    assert!(found(&k, "lighthouse").is_empty());
    k.ok("history", json!({"op": "redo"}));
    k.ok("history", json!({"op": "redo"}));
    check(&k);
    // turned by hand the places are of another picture: it is looked at again
    k.ok("media_set", json!({"op": "set", "ids": [id], "values": {"rotation": 90}}));
    assert!(found(&k, "lighthouse").is_empty() && names(&k, json!({"text": "seen:no"})) == 1);
    k.ok("history", json!({"op": "undo"}));
    // saved and opened
    let p = k.dir.join("Film.pounce");
    k.ok("project", json!({"op": "save_as", "path": p}));
    k.ok("project", json!({"op": "open", "path": p, "discard": true}));
    check(&k);
    // packed and opened elsewhere, where the recording lies under another name
    let pack = k.dir.join("Pack");
    k.ok("project_package", json!({"op": "archive", "path": pack}));
    k.ok("project", json!({"op": "new", "discard": true}));
    k.ok("project_package", json!({"op": "restore", "path": pack, "to": k.dir.join("Elsewhere")}));
    assert!(k.p().media.values().next().unwrap().path.contains("Elsewhere"));
    check(&k);
    // what is read in pictures does not go where they do not go
    let light = k.dir.join("Light");
    k.ok("project_package", json!({"op": "archive", "path": light, "media": "none", "keep_private": false}));
    let text = std::fs::read_dir(&light).unwrap().flatten().find(|f| f.path().extension().is_some_and(|x| x == "pounce")).map(|f| std::fs::read_to_string(f.path()).unwrap()).unwrap();
    assert!(!text.contains("LIGHTHOUSE"));
}
/// A part that is looked at again takes the place of what was known of it, and no more.
#[test]
fn a_part_is_looked_at_by_itself() {
    let _home = pn_base::Home::new();
    let k = empty("b-prep-part");
    let Some(f) = signs() else { return };
    let id = import(&k, &f);
    k.ok("media_analyze", json!({"op": "ocr", "ids": [id], "to": 1.8, "write": true}));
    assert_eq!((found(&k, "停车").len(), found(&k, "lighthouse").len()), (1, 0));
    k.ok("media_analyze", json!({"op": "ocr", "ids": [id], "from": 1.8, "write": true}));
    assert_eq!((found(&k, "停车").len(), found(&k, "lighthouse").len()), (1, 1));
    k.ok("media_analyze", json!({"op": "ocr", "ids": [id], "from": 4.5, "write": true}));
    assert_eq!((found(&k, "停车").len(), found(&k, "lighthouse").len()), (1, 1));
}

// ------------------------------------------------------------------ ai-slate: the clap
const SR: usize = 48_000;
struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f64 / (1u64 << 31) as f64 * 2.0 - 1.0) as f32
    }
}
/// A voice from `t` on, for `len` seconds.
fn voice(v: &mut [f32], t: f64, len: f64, gain: f32) {
    for i in 0..(len * SR as f64) as usize {
        let x = i as f64 / SR as f64;
        let e = (std::f64::consts::PI * x / len).sin().max(0.0).sqrt() as f32;
        let s: f32 = (1..16).map(|k| (std::f64::consts::TAU * 130.0 * k as f64 * x).sin() as f32 / k as f32).sum();
        if let Some(o) = v.get_mut((t * SR as f64) as usize + i) {
            *o += s * e * gain
        }
    }
}
fn clap(v: &mut [f32], at: usize, seed: u64) {
    let mut r = Rng(seed);
    for i in 0..SR / 5 {
        v[at + i] += 0.7 * r.f() * (-(i as f32) / SR as f32 / 0.008).exp()
    }
}
/// What a recorder has of a take: who speaks, then the clap, then the scene.
fn recorder(k: &Kit, name: &str, secs: usize, claps: &[usize]) -> PathBuf {
    let mut r = Rng(5);
    let mut v: Vec<f32> = (0..secs * SR).map(|_| 0.001 * r.f()).collect();
    for i in 0..secs * 2 {
        let t = i as f64 * 0.5 + 0.1;
        if claps.iter().all(|c| (t - *c as f64 / SR as f64).abs() > 0.7) {
            voice(&mut v, t, 0.3, 0.12)
        }
    }
    claps.iter().enumerate().for_each(|(i, c)| clap(&mut v, *c, 90 + i as u64));
    let f = k.dir.join(name);
    pn_audio::offline::write_wav(&f, SR as u32, 1, 24, &v).unwrap();
    f
}
/// The slate of `slates::take`, filmed by a camera without a microphone: its sticks are closed for the first time in picture `at`.
fn silent_film(k: &Kit, at: usize) -> Option<PathBuf> {
    use std::io::Write;
    let text = |t: &str, y: u32| format!(",drawtext=fontfile='{BOLD}':text='{t}':fontsize=48:fontcolor=0x101010:x=20:y={y}");
    let o = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", &format!("color=c=0xf2f2ee:s=460x200{}{}{}", text("SCENE 24B", 14), text("TAKE 7", 76), text("ROLL A012", 138)), "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .ok()?;
    let board = pn_vision::frames::Picture::from_rgb(460, 200, &o.stdout);
    let f = k.dir.join(format!("slate-{at}.mp4"));
    let mut c = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "960x540", "-r", "25", "-i", "-", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "20", "-pix_fmt", "yuv420p", "-threads", "4"])
        .arg(&f)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = c.stdin.take()?;
    for p in slates::take(&board, at, 3, 1.5, true) {
        pipe.write_all(&p.rgb()).ok()?;
    }
    drop(pipe);
    c.wait().ok()?.success().then_some(f)
}
/// A camera that heard nothing and a recorder come together by the clap: to a frame. Of a recorder that heard several the marks say which; what has none is named.
#[test]
fn a_silent_camera_and_a_recorder_meet_at_the_clap() {
    let _home = pn_base::Home::new();
    let k = empty("b-prep-clap");
    let Some(film) = silent_film(&k, 60) else { return };
    let at = 5 * SR + 6000;
    let (film, one, many) = (import(&k, &film), import(&k, &recorder(&k, "one.wav", 12, &[at])), import(&k, &recorder(&k, "many.wav", 20, &[at, 13 * SR + 777])));
    let o = k.ok("media_sync", json!({"op": "find", "ids": [film, one], "method": "clap", "reference": film}));
    let item = |o: &Value, id: &str| o["items"].as_array().unwrap().iter().find(|x| x["media"] == id).cloned().unwrap_or_else(|| panic!("{o}"));
    let (f, s) = (item(&o, &film), item(&o, &one));
    assert_eq!((f["evidence"]["heard"].clone(), s["evidence"]["heard"].clone()), (json!(false), json!(true)), "{o}");
    assert!(f["evidence"]["slate"].as_str().unwrap().contains("scene 24B"), "{o}");
    // the recorder began so much earlier than the camera
    let want = 60.0 / 25.0 - at as f64 / SR as f64;
    assert!((s["at_s"].as_f64().unwrap() - want).abs() <= 0.0405, "{want}: {o}");
    // its place in the sound is known to the sample
    assert!((s["evidence"]["clap_s"].as_f64().unwrap() - at as f64 / SR as f64).abs() < 0.0005, "{o}");
    let o = k.ok("media_sync", json!({"op": "find", "ids": [film, many], "method": "clap"}));
    assert!(o["unmatched"][0]["why"].as_str().unwrap().contains("2 claps (5.12 s, 13.02 s)"), "{o}");
    k.ok("media_set", json!({"op": "mark", "ids": [many], "in": "10s", "out": "16s"}));
    let o = k.ok("media_sync", json!({"op": "find", "ids": [film, many], "method": "clap", "reference": film}));
    assert!((item(&o, &many)["at_s"].as_f64().unwrap() - (2.4 - 13.0162)).abs() <= 0.0405, "{o}");
    // it is attached by it like by anything else, in one step
    k.ok("media_sync", json!({"op": "attach", "ids": [film], "sounds": [one], "method": "clap"}));
    let id = pn_commands::parse_id(&film).unwrap();
    assert_eq!(k.p().media[&id].synced.len(), 1);
    k.ok("history", json!({"op": "undo"}));
    assert!(k.p().media[&id].synced.is_empty());
    // what never claps is told
    let mut v = vec![0f32; 6 * SR];
    voice(&mut v, 1.0, 0.4, 0.2);
    let f = k.dir.join("quiet.wav");
    pn_audio::offline::write_wav(&f, SR as u32, 1, 24, &v).unwrap();
    let quiet = import(&k, &f);
    let o = k.ok("media_sync", json!({"op": "find", "ids": [film, quiet], "method": "clap"}));
    assert_eq!((o["unmatched"][0]["media"].as_str(), o["unmatched"][0]["why"].as_str()), (Some(quiet.as_str()), Some("no clap is heard in it")));
}

// ------------------------------------------------------------------ ai-best-take
/// How a take went.
#[derive(Copy, Clone, Default)]
struct Went {
    said: &'static str,
    blur: f32,
    away: f32,
    noise: f32,
    gain: f32,
    /// Sound alone.
    deaf: bool,
}
/// A take of somebody who says this: words of 0.28 s, one every 0.36 s from 0.8 s on. Its transcript is written into it.
fn a_take(k: &Kit, name: &str, w: Went) -> Option<String> {
    let words: Vec<&str> = w.said.split(' ').collect();
    let secs = 1.6 + 0.36 * words.len() as f64;
    let mut r = Rng(name.len() as u64 + 3);
    let mut v: Vec<f32> = (0..(secs * SR as f64) as usize).map(|_| (0.0008 + w.noise) * r.f()).collect();
    let mut items = vec![];
    for (i, x) in words.iter().enumerate() {
        let t = 0.8 + 0.36 * i as f64;
        voice(&mut v, t, 0.28, 0.12 * if w.gain > 0.0 { w.gain } else { 1.0 });
        items.push(json!({"text": x, "start": t, "end": t + 0.28}));
    }
    v.iter_mut().for_each(|x| *x = x.clamp(-1.0, 1.0));
    let wav = k.dir.join(format!("{name}.wav"));
    pn_audio::offline::write_wav(&wav, SR as u32, 1, 16, &v).unwrap();
    let f = if w.deaf {
        wav
    } else {
        use people::*;
        let who = Person { yaw: w.away, ..Person::cast(1) };
        let p = portrait(1280, 720, &[Place { who, head: [0.5, 0.42], size: 0.26 }], 1.0);
        let (still, f) = (k.dir.join(format!("{name}.ppm")), k.dir.join(format!("{name}.mp4")));
        std::fs::write(&still, [b"P6\n1280 720\n255\n".as_slice(), &p.rgb()].concat()).unwrap();
        let vf = if w.blur > 0.0 { format!("gblur=sigma={},noise=alls=3:allf=t", w.blur) } else { "noise=alls=3:allf=t".into() };
        std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-loop", "1", "-framerate", "25", "-i"])
            .arg(&still)
            .arg("-i")
            .arg(&wav)
            .args(["-vf", &vf, "-t", &format!("{secs:.2}"), "-c:v", "libx264", "-preset", "ultrafast", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le", "-f", "mov", "-threads", "4"])
            .arg(&f)
            .status()
            .is_ok_and(|s| s.success())
            .then_some(f)?
    };
    let id = import(k, &f);
    k.ok("transcript", json!({"op": "import", "id": id, "language": "en", "items": items}));
    Some(id)
}
/// Planted flubs come last, and every take has what speaks for it and against it, in words; what could not be judged is said.
#[test]
fn flubbed_takes_come_last_and_say_why() {
    let _home = pn_base::Home::new();
    let k = empty("b-prep-takes");
    const LINE: &str = "we had driven all night to see this.";
    let w = |said| Went { said, ..Default::default() };
    let all = [
        ("filler", w("um we had driven uh all night to see this."), "filler"),
        ("again", w("we had driven we had driven all night to see this."), "again"),
        ("good", w(LINE), "as_written"),
        ("words", w("we had driven all day to see that."), "words"),
        ("soft", Went { blur: 9.0, ..w(LINE) }, "soft"),
        ("stopped", w("we had driven all night"), "unfinished"),
        ("away", Went { away: 0.55, ..w(LINE) }, "away"),
        ("noisy", Went { noise: 0.06, ..w(LINE) }, "noise"),
        ("good2", w(LINE), "as_written"),
        ("loud", Went { gain: 9.0, ..w(LINE) }, "clipped"),
        ("radio", Went { deaf: true, ..w(LINE) }, "as_written"),
    ];
    let mut ids = vec![];
    for (n, w, _) in &all {
        let Some(id) = a_take(&k, n, *w) else { return };
        ids.push(id)
    }
    let o = k.ok("media_analyze", json!({"op": "takes", "ids": ids}));
    let lines = o["lines"].as_array().unwrap();
    assert_eq!((lines.len(), lines[0]["line"].as_str()), (1, Some(LINE)), "{o}");
    let takes = lines[0]["takes"].as_array().unwrap();
    for t in takes {
        println!("{:>2} {:<12} {:.3} {} {} {}", t["place"], t["name"].as_str().unwrap(), t["score"].as_f64().unwrap(), t["parts"], t["why"], t["not_judged"]);
    }
    assert_eq!(takes.len(), all.len(), "{o}");
    let place = |n: &str| takes.iter().position(|t| file_stem(t["name"].as_str().unwrap()) == n).unwrap();
    assert!(place("good").max(place("good2")) == 1, "the two good ones are first");
    // what was flubbed is behind everything that was said as it stands
    let flubs = ["filler", "again", "words", "stopped"].map(place);
    assert!(flubs.iter().all(|f| *f > place("radio") && *f > place("good")), "{flubs:?}");
    for (n, _, why) in &all {
        let t = &takes[place(n)];
        assert!(t["why"].as_array().unwrap().iter().any(|w| w["what"] == *why && !w["text"].as_str().unwrap().is_empty()), "{n}: {t}");
    }
    assert!(takes[place("radio")]["not_judged"][0]["text"].as_str().unwrap().contains("no picture"), "{o}");
    // lines that are asked for; nothing is written
    let rev = k.p();
    let o = k.ok("media_analyze", json!({"op": "takes", "ids": [ids[2], ids[5]], "lines": ["We had driven all night to see this.", "Nobody came."]}));
    assert_eq!((o["lines"][0]["takes"].as_array().unwrap().len(), o["lines"][1]["takes"].as_array().unwrap().len()), (2, 0), "{o}");
    assert!(Arc::ptr_eq(&rev, &k.p()));
    assert!(k.no("media_analyze", json!({"op": "takes", "ids": [ids[2]]})).contains("nothing is said twice"));
}

// ------------------------------------------------------------------ measured
/// The search in 5,000 recordings with 50 sights each: what is typed is there at once.
#[test]
fn the_search_in_5000_recordings() {
    use pn_model::seen::{Place, Seen, Sight};
    use pn_model::*;
    let _home = pn_base::Home::new();
    let k = empty("b-prep-search");
    let words = ["EXIT", "Coffee and cake", "出口", "Platform 9", "禁止停车", "Open daily", "Harbour Street", "Museum"];
    k.app
        .engine
        .doc
        .edit("x", "", |p| {
            for i in 0..5000i64 {
                let v = VideoStream { codec: "h264".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), ..Default::default() };
                let sights = (0..50i64)
                    .map(|n| Sight { from: Time::SECOND * n, to: Time::SECOND * (n + 1), text: format!("{} {}", words[((i + n) % 8) as usize], (i * 50 + n) % 997), sure: 0.9, places: vec![Place { t: Time::SECOND * n, at: [0.1, 0.2, 0.3, 0.05] }] })
                    .collect();
                let mut m = MediaItem { name: format!("A{i:04}.MOV"), path: format!("/nowhere/A{i:04}.MOV"), info: MediaInfo { duration: Time::SECOND * 50, video: vec![v], ..Default::default() }, offline: true, ..Default::default() };
                m.seen = vec![Arc::new(Seen { sights, ..Default::default() })];
                p.add_media(m);
            }
            let m = p.media.keys().nth(3210).copied().unwrap();
            Arc::make_mut(&mut p.media_mut(m)?.seen[0]).sights[7].text = "LIGHTHOUSE".into();
            Ok(())
        })
        .unwrap();
    let time = |what: &str, f: &dyn Fn()| {
        let mut v: Vec<f64> = (0..5)
            .map(|_| {
                let t = std::time::Instant::now();
                f();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        v.sort_by(f64::total_cmp);
        println!("{what}: {:.0} ms (median of 5; load {})", v[2], std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default());
        v[0]
    };
    let least = time("a word in 250,000 sights of 5,000 recordings", &|| {
        let h = found(&k, "lighthouse");
        assert_eq!((h.len(), h[0]["from"].as_f64()), (1, Some(7.0)), "{h:?}");
    });
    // (a search that takes longer than this is seen to take its time, on a Mac that has nothing else to do)
    assert!(least < 1000.0, "{least} ms");
    time("the pool, of the same (seen:lighthouse)", &|| assert_eq!(k.ok("media_get", json!({"text": "seen:lighthouse"}))["items"].as_array().unwrap().len(), 1));
    // what is seen is not read by an edit that has nothing to do with it
    time("an edit (a name) in this project", &|| drop(k.ok("media_set", json!({"op": "set", "ids": [format!("media:{}", k.p().media.keys().next().unwrap())], "values": {"notes": format!("{:?}", std::time::Instant::now())}}))));
}
/// How fast footage is read, and what is kept of an hour of it: a street with signs that change every four seconds, in Full HD.
/// `cargo test -p pn-commands --test b_prep -- --ignored --nocapture reading_an_hour`
#[test]
#[ignore]
fn reading_an_hour() {
    let _home = pn_base::Home::new();
    let k = empty("b-prep-hour");
    let mut vf = String::from("null");
    for n in 0..60 {
        let (a, b) = (n / 4 * 4, n / 4 * 4 + 4);
        vf += &format!(",drawtext=fontfile='{BOLD}':text='{}':fontsize=44:fontcolor=white:x={}:y={}:enable='between(t,{a},{b})'", ["Harbour Street", "Coffee and cake", "EXIT 24", "Platform 9"][n % 4].to_string() + &format!(" {n}"), 80 + 420 * (n % 4), 120 + 190 * (n % 4));
    }
    let Some(f) = fixture("b-prep-street.mp4", &["-f", "lavfi", "-i", "gradients=s=1920x1080:r=25:d=60:speed=0.02", "-vf", &vf, "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]) else { return };
    let id = import(&k, &f);
    let size = |k: &Kit| pn_model::serialize::project_bytes(&k.p(), None).unwrap().len();
    for op in ["ocr", "objects"] {
        let (was, t) = (size(&k), std::time::Instant::now());
        let o = k.ok("media_analyze", json!({"op": op, "ids": [id], "write": true}));
        let secs = t.elapsed().as_secs_f64();
        println!("{op}: {:.1} times real time, {} kept, {:.0} kB of an hour; load {}", 60.0 / secs, o["kept"], (size(&k) - was) as f64 * 60.0 / 1e3, String::from_utf8_lossy(&std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().unwrap().stdout).trim());
    }
}
