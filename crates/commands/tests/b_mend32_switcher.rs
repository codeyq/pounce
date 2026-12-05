//! fast-switcher-project: everything by the clock of what it belongs to. Lists that count otherwise than the recordings, behind midnight, on a clock of their own; inputs with clocks
//! of their own; camera originals whose clocks are off by frames or an hour, or that have none: their sound finds the frame, else how their picture moves; else it is said.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// ffmpeg, stopped (TERM) and red after a minute; None when there is no ffmpeg.
fn ffmpeg(args: &[&str]) -> Option<()> {
    let mut c = match Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).stdin(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(_) => {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
    };
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(s) = c.try_wait().unwrap() {
            assert!(s.success(), "ffmpeg {args:?}: {s}");
            return Some(());
        }
        if Instant::now() > until {
            let _ = Command::new("kill").args(["-TERM", &c.id().to_string()]).status();
            let _ = c.wait();
            panic!("ffmpeg {args:?} took more than a minute");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
/// The folder of a test: gone with it.
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Folder {
        let f = Folder(std::env::temp_dir().join(format!("pn-m32-{name}-{}", std::process::id())));
        std::fs::create_dir_all(f.0.join("Video ISO Files")).unwrap();
        f
    }
    fn iso(&self, name: &str) -> PathBuf {
        self.0.join("Video ISO Files").join(name)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// A recording of the show (its time `from` at the head): a set of its own that stands still, with somebody who walks through it, and what everybody heard.
#[derive(Clone, Copy)]
struct Rec<'a> {
    tc: &'a str,
    secs: f64,
    from: f64,
    sound: bool,
    walks: bool,
    set: u32,
    w: u32,
}
const REC: Rec = Rec { tc: "", secs: 6.0, from: 0.0, sound: true, walks: true, set: 0, w: 64 };
fn record(p: &Path, r: Rec) -> Option<()> {
    let Rec { tc, secs, from, sound, walks, set, w } = r;
    let h = w * 9 / 16;
    let on = if walks { format!("between(X,mod((T+{from})*W/5,W),mod((T+{from})*W/5,W)+W/6)*between(Y,H*3/8,H*7/8)") } else { "0".into() };
    let still = |k: u32| format!("90+80*sin(X*{}/W+{set})*cos(Y*{}/H-{set})", 9 + 4 * k, 12 - 3 * k);
    let view = format!("color=c=black:s={w}x{h}:r=25:d={secs},format=gbrp,geq=r='if({on},255,{})':g='if({on},255,{})':b='if({on},255,{})'", still(0), still(1), still(2));
    // (rows of tones that begin where nothing else does)
    let heard = format!("aevalsrc='0.4*sin(2*PI*(300+40*(t+{from}))*(t+{from}))*(0.6+0.4*sin(7*(t+{from})*(t+{from})))':s=48000:d={secs}");
    let p = p.to_string_lossy();
    let mut a = vec!["-f", "lavfi", "-i", &view];
    if sound {
        a.extend(["-f", "lavfi", "-i", &heard, "-c:a", "pcm_s16le"])
    }
    a.extend(["-c:v", "prores_ks", "-profile:v", "0", "-threads", "4"]);
    if !tc.is_empty() {
        a.extend(["-timecode", tc])
    }
    a.push(&p);
    ffmpeg(&a)
}
/// A recording of one colour, at any rate.
fn colour(p: &Path, c: &str, rate: &str, tc: &str, frames: u32) -> Option<()> {
    let (view, n, p) = (format!("color=c={c}:s=64x36:r={rate}"), frames.to_string(), p.to_string_lossy());
    let mut a = vec!["-f", "lavfi", "-i", &view, "-frames:v", &n, "-c:v", "prores_ks", "-profile:v", "0", "-threads", "4"];
    if !tc.is_empty() {
        a.extend(["-timecode", tc])
    }
    a.push(&p);
    ffmpeg(&a)
}
fn call(app: &App, tool: &str, v: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
}
fn list(dir: &Path, events: &[(usize, &str, &str)]) {
    let mut s = String::from("TITLE: SHOW\nFCM: NON-DROP FRAME\n\n");
    for (i, (cam, a, b)) in events.iter().enumerate() {
        s += &format!("{:03}  CAM{cam}     V     C        {a} {b} {a} {b}\n* FROM CLIP NAME: Show CAM {cam} 01.mov\n\n", i + 1)
    }
    std::fs::write(dir.join("Show.edl"), s).unwrap();
}
fn cuts(o: &Value, fps: f64) -> Vec<(i64, u64)> {
    o["cuts"].as_array().unwrap().iter().map(|c| ((c["at_s"].as_f64().unwrap() * fps).round() as i64, c["angle"].as_u64().unwrap())).collect()
}
/// Where the recordings of every angle lie, in frames of 25.
fn angles(app: &App, o: &Value) -> Vec<Vec<i64>> {
    let s = app.project().seq(pn_commands::id_of(&o["multicam"]).unwrap()).unwrap().clone();
    s.video.iter().map(|t| t.clips.iter().map(|c| s.rate.to_frame_round(c.start)).collect()).collect()
}
/// Timecode of 50 pictures a second counts 25: a list as it is then, with enough cuts to see it, and one with two cuts that is told so.
#[test]
fn a_list_of_half_the_frames() {
    let _home = Home::new();
    let f = Folder::new("half");
    for (n, c) in [(1, "red"), (2, "lime")] {
        if colour(&f.iso(&format!("Show CAM {n} 01.mov")), c, "50", "10:00:00:00", 400).is_none() {
            return;
        }
    }
    let app = App::new(Engine::new());
    let at = ["10:00:00:05", "10:00:01:02", "10:00:01:20", "10:00:02:13", "10:00:03:07", "10:00:04:01", "10:00:05:11", "10:00:06:24", "10:00:07:10"];
    let events: Vec<(usize, &str, &str)> = at.windows(2).enumerate().map(|(i, w)| (1 + i % 2, w[0], w[1])).collect();
    list(&f.0, &events);
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0}));
    assert_eq!(cuts(&o, 50.0)[1..5], [(54, 1), (90, 0), (126, 1), (164, 0)], "{o}");
    assert!(o["warnings"].to_string().contains("it is read at 25") && o["list_rate"] == "25", "{}", o["warnings"]);
    list(&f.0, &[(1, "10:00:00:05", "10:00:02:10"), (2, "10:00:02:10", "10:00:06:00")]);
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0, "rate": "25"}));
    assert_eq!(cuts(&o, 50.0)[1], (120, 1), "{o}");
}
/// The recordings began before midnight, the list's first cut comes behind it.
#[test]
fn a_list_behind_midnight() {
    let _home = Home::new();
    let f = Folder::new("night");
    for (n, c) in [(1, "red"), (2, "lime")] {
        if colour(&f.iso(&format!("Show CAM {n} 01.mov")), c, "24000/1001", "23:59:58:00", 240).is_none() {
            return;
        }
    }
    list(&f.0, &[(2, "00:00:01:00", "00:00:03:00"), (1, "00:00:03:00", "00:00:05:00")]);
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0}));
    assert_eq!((cuts(&o, 24000.0 / 1001.0), &o["clock"]), (vec![(72, 1), (120, 0)], &json!("timecode")), "{o}");
}
/// Cameras at 23.976 and 29.97, one of which began behind midnight: a day of their timecode is longer than one of the clock.
#[test]
fn recordings_over_midnight_by_timecode() {
    for (rate, tc) in [(FrameRate::new(24000, 1001), ["23:59:50:00", "00:00:05:00"]), (FrameRate::new(30000, 1001), ["23:59:50:00", "00:00:05:00"]), (FrameRate::new(30000, 1001), ["23:59:50;00", "00:00:05;00"])] {
        let mut p = Project::default();
        let m = tc.map(|t| {
            let (start, drop) = rate.parse_timecode(t).unwrap();
            let d = rate.from_frame(1000);
            let info = MediaInfo { duration: d, video: vec![VideoStream { codec: "h264".into(), rate, duration: d, width: 1920, height: 1080, frames: 1000, par: 1.0, ..Default::default() }], start_tc: Some(start), drop_frame: drop, tc_rate: Some(rate), ..Default::default() };
            p.add_media(MediaItem { name: t.into(), path: format!("/m/{t}"), info, offline: true, ..Default::default() })
        });
        let app = App::new(Engine::new());
        app.engine.doc.reset(p);
        let o = call(&app, "media_sync", json!({"op": "find", "ids": m.map(|i| format!("media:{i}")), "method": "timecode"}));
        let at = o["offsets"][1].as_f64().unwrap() - o["offsets"][0].as_f64().unwrap();
        let want = rate.from_frame(15 * rate.nominal()).secs();
        assert!((at - want).abs() < 0.001, "{rate} {tc:?}: {at} s apart, not {want}");
    }
}
/// A list with a clock of its own: it is told, and its cuts can be moved.
#[test]
fn a_list_that_is_moved() {
    let _home = Home::new();
    let f = Folder::new("moved");
    for (n, c) in [(1, "red"), (2, "lime")] {
        if colour(&f.iso(&format!("Show CAM {n} 01.mov")), c, "25", "10:00:00:00", 150).is_none() {
            return;
        }
    }
    list(&f.0, &[(1, "14:23:10:00", "14:23:12:00"), (2, "14:23:12:00", "14:23:14:00")]);
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0}));
    assert_eq!(cuts(&o, 25.0), [(0, 0), (50, 1)], "{o}");
    assert!(o["warnings"].to_string().contains("another clock (14:23:10:00) than the recordings (10:00:00:00)"), "{}", o["warnings"]);
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0, "offset": "1s"}));
    assert_eq!(cuts(&o, 25.0), [(25, 0), (75, 1)], "{o}");
}
/// Parts of a recording in the order of their numbers, not of their letters; what the sources of sound recorded in as many parts lies beside them.
#[test]
fn parts_are_counted() {
    let _home = Home::new();
    let f = Folder::new("parts");
    for n in 1..=10u32 {
        if colour(&f.iso(&format!("Show CAM 1 {n}.mov")), "red", "25", "", 10 + n).is_none() {
            return;
        }
    }
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0}));
    let want: Vec<i64> = (1..=10).scan(0, |t, n| { let at = *t; *t += 10 + n; Some(at) }).collect();
    assert_eq!(angles(&app, &o), [want], "{o}");
    assert!(o["warnings"].to_string().contains("order of their numbers"), "{}", o["warnings"]);
}
/// Inputs that kept the timecode of their cameras: what they heard says where they lie; one that began 0.6 s later lies there.
#[test]
fn inputs_beside_each_other_by_their_sound() {
    let _home = Home::new();
    let f = Folder::new("own");
    for (n, tc, from, secs) in [(1, "10:00:00:00", 0.0, 6.0), (2, "14:23:10:05", 0.6, 5.4), (3, "10:00:00:07", 0.0, 6.0)] {
        if record(&f.iso(&format!("Show CAM {n} 01.mov")), Rec { tc, from, secs, set: n, ..REC }).is_none() {
            return;
        }
    }
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0}));
    assert_eq!((angles(&app, &o), &o["sync"]), (vec![vec![0], vec![15], vec![0]], &json!("sound")), "{o}");
    assert!(o["warnings"].to_string().contains("CAM 2, CAM 3 have another clock than CAM 1"), "{}", o["warnings"]);
}
/// What the cameras recorded themselves, of three inputs: where each began against the switcher (frames), what its clock says, and whether it has sound.
#[test]
fn originals_lie_where_they_were_recorded() {
    let _home = Home::new();
    let f = Folder::new("originals");
    let cards = Folder::new("originals-cards");
    for n in 1..=5 {
        if record(&f.iso(&format!("Show CAM {n} 01.mov")), Rec { tc: "10:00:00:00", set: n, ..REC }).is_none() {
            return;
        }
    }
    // (a clock 37 frames late; one that nobody set back in October; none; one without sound, 9 frames early; one that is right)
    let of = [("DSC_0001.MOV", -0.4, "10:00:01:02", true), ("C0002.MOV", 0.2, "11:00:00:05", true), ("DJI_0003.MOV", -0.2, "", true), ("DSC_0004.MOV", 0.0, "09:59:59:16", false), ("DSC_0005.MOV", 0.6, "10:00:00:15", true)];
    for (i, (name, from, tc, sound)) in of.iter().enumerate() {
        record(&cards.0.join(name), Rec { tc, from: *from, sound: *sound, set: i as u32 + 1, w: 128, secs: 6.0, ..REC }).unwrap();
    }
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0, "originals": [cards.0]}));
    let l = &o["originals"];
    let rows: Vec<(u64, i64, &str)> = l["originals"].as_array().unwrap_or_else(|| panic!("{o}")).iter().map(|r| (r["angle"].as_u64().unwrap(), (r["offset_s"].as_f64().unwrap() * 25.0).round() as i64, r["by"].as_str().unwrap())).collect();
    println!("{rows:?}\n{}", l["originals"]);
    assert_eq!(rows, [(0, -10, "sound"), (1, 5, "sound"), (2, -5, "sound"), (3, 0, "picture"), (4, 15, "sound")], "{l}");
    let off = |i: usize| (l["originals"][i]["timecode_off_s"].as_f64().unwrap_or(0.0) * 25.0).round();
    assert_eq!([off(0), off(1), off(3), off(4)], [37.0, 90_000.0, -9.0, 0.0], "{l}");
    assert!(l["warnings"].is_null(), "{}", l["warnings"]);
    // the frame that is shown is the one that the switcher shows
    let p = app.project();
    let mc = p.seq(pn_commands::id_of(&o["multicam"]).unwrap()).unwrap();
    for (k, (_, from, ..)) in of.iter().enumerate() {
        let c = mc.video[k].clips.iter().find(|c| !c.takes.is_empty()).unwrap();
        let t = &c.takes[1];
        assert_eq!(mc.rate.to_frame(t.src_in), mc.rate.to_frame_round(c.start) - (from * 25.0_f64).round() as i64, "angle {k}");
    }
}
/// Neither sound nor anything that moves: it lies by its timecode, that is said, and it can be moved; linked again it lies there alone, and is shown if it was.
#[test]
fn an_original_that_nothing_places_is_told_and_moved() {
    let _home = Home::new();
    let f = Folder::new("still");
    let cards = Folder::new("still-cards");
    if record(&f.iso("Show CAM 1 01.mov"), Rec { tc: "10:00:00:00", walks: false, ..REC }).is_none() {
        return;
    }
    record(&cards.0.join("C0001.MOV"), Rec { tc: "09:59:59:00", secs: 8.0, sound: false, walks: false, w: 128, ..REC }).unwrap();
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0, "originals": [cards.0]}));
    let l = &o["originals"];
    assert!(l["originals"][0]["by"] == "timecode" && l["warnings"].to_string().contains("C0001.MOV lie by their timecode alone"), "{l}");
    call(&app, "multicam", json!({"op": "use_originals", "timeline": o["multicam"]}));
    let take = || {
        let p = app.project();
        let c = p.seq(pn_commands::id_of(&o["multicam"]).unwrap()).unwrap().video[0].clips[0].clone();
        (c.takes.len(), c.take, FrameRate::new(25, 1).to_frame_round(c.src_in))
    };
    assert_eq!(take(), (2, 1, 25));
    let l = call(&app, "multicam", json!({"op": "originals", "timeline": o["multicam"], "paths": [cards.0], "shift": -0.2}));
    assert_eq!(take(), (2, 1, 30), "{l}");
}
/// Over minutes the clock of a camera runs away from that of the switcher: its recording is played as much faster.
#[test]
fn a_camera_whose_clock_runs_otherwise() {
    let _home = Home::new();
    let f = Folder::new("drift");
    let cards = Folder::new("drift-cards");
    let make = |p: &Path, rate: &str| {
        let heard = format!("aevalsrc='0.4*sin(2*PI*(300+3*t)*t)*(0.6+0.4*sin(0.9*t*t))+0.1*random(0)*sin(0.13*t*t)':s=48000:d=360,asetrate={rate},aresample=48000");
        ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=64x36:r=25:d=359", "-f", "lavfi", "-i", &heard, "-c:v", "prores_ks", "-profile:v", "0", "-c:a", "pcm_s16le", "-timecode", "10:00:00:00", "-threads", "4", "-shortest", &p.to_string_lossy()])
    };
    // (208 millionths: 75 ms over six minutes)
    if make(&f.iso("Show CAM 1 01.mov"), "48000").is_none() {
        return;
    }
    make(&cards.0.join("C0001.MOV"), "47990").unwrap();
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0, "originals": [cards.0]}));
    let r = &o["originals"]["originals"][0];
    println!("{r}");
    assert!((r["drift_ppm"].as_f64().unwrap_or(0.0).abs() - 208.0).abs() < 20.0, "{r}");
    let p = app.project();
    let t = p.seq(pn_commands::id_of(&o["multicam"]).unwrap()).unwrap().video[0].clips[0].takes[1].clone();
    assert!(((t.speed - 1.0).abs() - 2.08e-4).abs() < 3e-5, "{}", t.speed);
    call(&app, "multicam", json!({"op": "use_originals", "timeline": o["multicam"]}));
    assert!(pn_model::validate::validate(&app.project()).is_empty());
}
/// A CMX list says no frame rate: it counts as the media that it names do, not as the project makes new timelines; `rate` says otherwise.
#[test]
fn a_list_counts_as_its_media() {
    let _home = Home::new();
    let f = Folder::new("edl");
    let rate = FrameRate::new(25, 1);
    let mut p = Project::default();
    let d = rate.from_frame(5000);
    let info = MediaInfo { duration: d, video: vec![VideoStream { codec: "h264".into(), rate, duration: d, width: 1920, height: 1080, frames: 5000, par: 1.0, ..Default::default() }], start_tc: Some(900_000), tc_rate: Some(rate), ..Default::default() };
    p.add_media(MediaItem { name: "A001_C002.mov".into(), path: "/m/A001_C002.mov".into(), info, offline: true, ..Default::default() });
    let project = p.default_rate;
    assert_ne!(project, rate);
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let edl = f.0.join("cut.edl");
    let ev = |n: u32, name: &str, a: &str, b: &str, c: &str, d: &str| format!("{n:03}  AX       V     C        {a} {b} {c} {d}\n* FROM CLIP NAME: {name}\n\n");
    let write = |name: &str| std::fs::write(&edl, format!("TITLE: CUT\nFCM: NON-DROP FRAME\n\n{}{}", ev(1, name, "10:00:02:00", "10:00:04:10", "01:00:00:00", "01:00:02:10"), ev(2, name, "10:00:10:00", "10:00:11:00", "01:00:02:10", "01:00:03:10"))).unwrap();
    let read = |v: Value| {
        let o = call(&app, "interchange", v);
        let s = app.project().seq(pn_commands::id_of(&o["active"]).unwrap()).unwrap().clone();
        (s.rate, s.rate.to_frame_round(s.video[0].clips[1].start))
    };
    write("A001_C002.mov");
    assert_eq!(read(json!({"op": "import", "path": edl})), (rate, 60));
    assert_eq!(read(json!({"op": "import", "path": edl, "rate": "24"})), (FrameRate::new(24, 1), 58));
    write("another.mov");
    assert_eq!(read(json!({"op": "import", "path": edl})).0, project);
}
