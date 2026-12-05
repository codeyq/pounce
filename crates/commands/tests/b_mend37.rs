//! Recordings of a switcher whose sound repeats itself, with mixes in the program and lists that tell what they count by; pictures that are aligned as they are seen inside of their own frames.
mod cutting;
use cutting::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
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
        let f = Folder(std::env::temp_dir().join(format!("pn-m37-{name}-{}", std::process::id())));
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
fn call(app: &App, tool: &str, v: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
}
/// A drum machine: the same two seconds again and again. `still`: a picture that says nothing.
fn drums(p: &Path, from: f64, secs: f64, tc: &str, seed: u32, still: bool) -> Option<()> {
    let t = format!("(t+{from})");
    let beat = format!("aevalsrc='0.5*sin(2*PI*60*mod({t},0.5))*exp(-12*mod({t},0.5))+0.2*sin(2*PI*(300+130*floor(mod({t},2)/0.5))*mod({t},0.25))*exp(-9*mod({t},0.25))':s=48000:d={secs}");
    let noise = format!("anoisesrc=r=48000:a=0.01:seed={seed}:d={secs}");
    let view = if still { format!("smptebars=s=128x72:r=25:d={secs}") } else { format!("testsrc2=s=128x72:r=25:d={},trim=start={from},setpts=PTS-STARTPTS", from + secs) };
    let (n, p) = (secs.to_string(), p.to_string_lossy());
    let mut a = vec!["-f", "lavfi", "-i", &view, "-f", "lavfi", "-i", &beat, "-f", "lavfi", "-i", &noise, "-filter_complex", "[1][2]amix=inputs=2:normalize=0[a]", "-map", "0:v", "-map", "[a]", "-c:v", "prores_ks", "-profile:v", "0", "-c:a", "pcm_s16le", "-threads", "4", "-t", &n];
    if !tc.is_empty() {
        a.extend(["-timecode", tc])
    }
    a.push(&p);
    ffmpeg(&a)
}
/// A drum machine says nothing of where a card lies: the pictures do, else the timecode, which is said; one without timecode is not linked, and that is said.
#[test]
fn a_drum_machine_places_nothing() {
    let _home = Home::new();
    for (name, tc, still) in [("moves", "20:00:10:05", false), ("still", "20:00:10:05", true), ("bare", "", true)] {
        let (f, cards) = (Folder::new(name), Folder::new(&format!("{name}-cards")));
        if drums(&f.iso("Show CAM 1 01.mov"), 0.0, 40.0, "20:00:00:00", 1, still).is_none() {
            return;
        }
        drums(&cards.0.join("DSC_0001.MOV"), 10.0, 20.0, tc, 2, still).unwrap();
        let app = App::new(Engine::new());
        call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0}));
        let mc = app.project().sequences.values().find(|s| s.multicam).unwrap().id;
        let o = app.call(&Ctx::none(), "multicam", json!({"op": "originals", "timeline": format!("timeline:{mc}"), "paths": [cards.0]})).map(|o| o.json);
        let at = |o: &Value| o["originals"][0]["offset_s"].as_f64().unwrap();
        match name {
            "moves" => {
                let o = o.unwrap();
                assert!((at(&o) - 10.0).abs() < 0.021 && o["originals"][0]["by"] == "picture", "{o}");
            }
            "still" => {
                let o = o.unwrap();
                assert!((at(&o) - 10.2).abs() < 0.021 && o["originals"][0]["by"] == "timecode", "{o}");
                assert!(o["warnings"].to_string().contains("neither sound nor motion"), "{o}");
            }
            _ => {
                let e = format!("{:#}", o.unwrap_err());
                assert!(e.contains("repeats itself"), "{e}");
            }
        }
    }
}
fn colour(p: &Path, c: &str, rate: &str, tc: &str, frames: u32) -> Option<()> {
    let (view, n, p) = (format!("color=c={c}:s=64x36:r={rate}"), frames.to_string(), p.to_string_lossy());
    ffmpeg(&["-f", "lavfi", "-i", &view, "-frames:v", &n, "-c:v", "prores_ks", "-profile:v", "0", "-threads", "4", "-timecode", tc, &p])
}
/// A mix and a wipe of the program are there, as long as they were, over the pictures of both inputs.
#[test]
fn mixes_of_the_program() {
    let _home = Home::new();
    let f = Folder::new("mixes");
    for (n, c) in [(1, "red"), (2, "blue")] {
        if colour(&f.iso(&format!("Show CAM {n} 01.mov")), c, "25", "10:00:00:00", 250).is_none() {
            return;
        }
    }
    let l = "TITLE: SHOW\nFCM: NON-DROP FRAME\n\n001  CAM1     V     C        10:00:00:00 10:00:02:00 10:00:00:00 10:00:02:00\n* FROM CLIP NAME: Show CAM 1 01.mov\n\n002  CAM1     V     C        10:00:02:00 10:00:02:00 10:00:02:00 10:00:02:00\n002  CAM2     V     D    020 10:00:02:00 10:00:05:00 10:00:02:00 10:00:05:00\n* FROM CLIP NAME: Show CAM 1 01.mov\n* TO CLIP NAME: Show CAM 2 01.mov\n\n003  CAM2     V     C        10:00:05:00 10:00:05:00 10:00:05:00 10:00:05:00\n003  CAM1     V     W001 010 10:00:05:00 10:00:09:00 10:00:05:00 10:00:09:00\n* FROM CLIP NAME: Show CAM 2 01.mov\n* TO CLIP NAME: Show CAM 1 01.mov\n";
    std::fs::write(f.0.join("Show.edl"), l).unwrap();
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0}));
    let s = app.project().seq(pn_commands::id_of(&o["timeline"]).unwrap()).unwrap().clone();
    let fr = |t: Time| s.rate.to_frame_round(t);
    let v: Vec<_> = s.video[0].clips.iter().map(|c| (fr(c.start), c.angle, c.head.as_ref().map(|h| (fr(h.dur), h.kind.clone())))).collect();
    assert_eq!(v, [(0, 0, None), (50, 1, Some((20, "cross_dissolve".into()))), (125, 0, Some((10, "wipe".into())))], "{o}");
    // in the middle of the mix both are seen
    let o_ = pn_render::RenderOpts { raw: true, ..pn_render::RenderOpts::new(64, 36) };
    let c = pn_gpu::autorelease(|| app.engine.render_frame(&s, s.rate.from_frame(60), &o_).unwrap().px[64 * 18 + 32]);
    assert!(c[0] > 0.05 && c[2] > 0.05, "{c:?}");
    assert!(!o["warnings"].to_string().contains("is a cut"), "{}", o["warnings"]);
}
/// Recordings at 50 whose list tells what it counts: 50, or 24, of which no frame is above 23. Half of the recordings' rate is only guessed where it tells nothing.
#[test]
fn a_list_that_tells_its_rate() {
    let _home = Home::new();
    let f = Folder::new("tells");
    for (n, c) in [(1, "red"), (2, "lime")] {
        if colour(&f.iso(&format!("Show CAM {n} 01.mov")), c, "50", "10:00:00:00", 900).is_none() {
            return;
        }
    }
    // (the sources of a list count from elsewhere: five frames later)
    let tc = |n: i64| FrameRate::new(50, 1).timecode(n, false);
    let mut at = 36_000 * 50;
    let mut s = "TITLE: SHOW\nFCM: NON-DROP FRAME\n\n".to_string();
    for (i, len) in [60i64, 64, 70, 80, 54, 66, 106, 50, 70].into_iter().enumerate() {
        let n = 1 + i % 2;
        s += &format!("{:03}  CAM{n}     V     C        {} {} {} {}\n* FROM CLIP NAME: Show CAM {n} 01.mov\n\n", i + 1, tc(at + 40 - at % 50), tc(at + 40 - at % 50 + len), tc(at), tc(at + len));
        at += len
    }
    std::fs::write(f.0.join("Show.edl"), &s).unwrap();
    assert_eq!(pn_interchange::edl_counts(s.as_bytes()), Some(50));
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.0}));
    assert_eq!(o["list_rate"], "50", "{}", o["warnings"]);
    let tc = |n: i64| FrameRate::new(24, 1).timecode(n, false);
    let mut at = 36_000 * 24;
    let mut s = "TITLE: SHOW\nFCM: NON-DROP FRAME\n\n".to_string();
    for (i, len) in [30i64, 33, 37, 41, 29, 35, 47, 25, 40].into_iter().enumerate() {
        let n = 1 + i % 2;
        s += &format!("{:03}  CAM{n}     V     C        {} {} {} {}\n* FROM CLIP NAME: Show CAM {n} 01.mov\n\n", i + 1, tc(at + 20 - at % 24), tc(at + 20 - at % 24 + len), tc(at), tc(at + len));
        at += len
    }
    std::fs::write(f.0.join("Show.edl"), &s).unwrap();
    assert_eq!(pn_interchange::edl_counts(s.as_bytes()), Some(24));
    let o = call(&App::new(Engine::new()), "interchange", json!({"op": "import", "kind": "switcher", "path": f.0}));
    assert_eq!(o["list_rate"], "23.976", "{}", o["warnings"]);
}
// ------------------------------------------------------------------ aligning
const W: usize = 320;
const H: usize = 180;
fn white(name: &str) -> (Film, String) {
    let f = picture_film(&format!("m37-{name}"), 1, (160, 90), (W as u32, H as u32), |_, _, _| [1.0; 3]);
    let c = f.clip.clone();
    (f, c)
}
fn seen(f: &Film) -> [i64; 4] {
    let s = f.app.project().active().unwrap().clone();
    let p = pn_gpu::autorelease(|| f.app.engine.render_frame(&s, Time(0), &pn_render::RenderOpts { raw: true, ..pn_render::RenderOpts::new(s.width, s.height) }).unwrap().px);
    let mut b = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
    for (i, _) in p.iter().enumerate().filter(|(_, c)| c[0].max(c[1]).max(c[2]) > 0.3) {
        let (x, y) = ((i % W) as i64, (i / W) as i64);
        b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)]
    }
    b
}
/// Moved, turned, cropped and smaller inside of its frame, and that frame moved and turned in the timeline: the edge that is seen touches.
#[test]
fn what_its_frame_shows() {
    let mut bad = vec![];
    for (what, v) in [
        ("cropped", json!({"input_zoom": [0.5, 0.5], "crop": [100, 0, 0, 60]})),
        ("turned in both", json!({"input_rotation": 40, "input_zoom": [0.6, 0.6], "rotation": 15, "zoom": [0.5, 0.5]})),
        ("half out of its frame", json!({"input_position": [-120, 50], "zoom": [0.5, 0.5]})),
        ("in space", json!({"input_yaw": 40, "input_zoom": [0.5, 0.5]})),
    ] {
        let (f, c) = white("inside");
        f.call("param_set", json!({"target": c, "values": v}));
        for (anchor, k, at) in [("left", 0, 0), ("top", 1, 0), ("right", 2, W as i64), ("bottom", 3, H as i64)] {
            let o = f.call("edit", json!({"op": "align_frame", "clips": [c], "anchor": anchor, "at": 0}));
            let b = seen(&f);
            if (b[k] - at).abs() > 1 {
                bad.push(format!("{what}: {anchor}: seen {b:?}, said {}", o["clips"][0]["box"]))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    let (f, c) = white("away");
    f.call("param_set", json!({"target": c, "values": {"input_position": [1000, 0]}}));
    assert!(f.no("edit", json!({"op": "align_frame", "clips": [c], "anchor": "left", "at": 0})).contains("out of its own frame"));
}
/// A formula that takes what is put there, however much of it, is moved to the edge; one that does not is refused with the reason, and nothing changes.
#[test]
fn places_that_follow_formulas() {
    for (expr, goes) in [("value * 2", true), ("value * 0.5 + vec(30, 0)", true), ("vec(20, 10)", false)] {
        let (f, c) = white("formulas");
        f.call("param_set", json!({"target": c, "values": {"zoom": 0.5}}));
        f.call("keyframe", json!({"op": "expression", "target": c, "param": "position", "expr": expr}));
        let a = json!({"op": "align_frame", "clips": [c], "anchor": "left", "at": 0});
        if goes {
            f.call("edit", a);
            assert!(seen(&f)[0].abs() <= 1, "{expr}: {:?}", seen(&f));
        } else {
            assert!(f.no("edit", a).contains("follows a formula"));
        }
    }
}
