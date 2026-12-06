//! A clip that is taken apart while somebody goes on with it, and clips beside sound that stays in one piece : what comes back fits what the clip is then, and both parts
//! together are the sound that was there. Voices are spoken into files. With the helpers of pn-audio (`cargo build -p pn-audio --bins`).
use pn_audio::{Mixer, RenderOpts};
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Once};
use std::time::Duration;

const SR: usize = 48_000;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
impl Rig {
    fn new() -> Arc<Rig> {
        static S: Once = Once::new();
        S.call_once(|| {
            let exe = std::env::current_exe().unwrap();
            let helper = exe.ancestors().map(|d| d.join("pounce-au-host")).find(|f| f.is_file()).expect("cargo build -p pn-audio --bins");
            pn_audio::au::set_helper(helper, &[]);
        });
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("b-mend42-stems-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { next_id: 100, ..Default::default() };
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), ..Default::default() });
        p.active_sequence = id;
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let r = Arc::new(Rig { app: App::new(e), dir, _home: Home::new() });
        r.run("track", json!({"op": "add", "kind": "audio"}));
        r
    }
    fn call(&self, tool: &str, v: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, v).map(|o| o.json)
    }
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    fn seq(&self) -> SequenceRef {
        self.app.engine.project().active().unwrap().clone()
    }
    fn heard(&self) -> Vec<f32> {
        let mut out = vec![0.0; 2 * 26 * SR];
        Mixer::new(SR as u32).render(&self.app.engine.project(), &self.seq(), 0, &mut out, &*self.app.engine.sound.assets, &RenderOpts::offline());
        out
    }
    fn media(&self, name: &str, x: &[f32]) -> String {
        let f = self.dir.join(format!("{name}.wav"));
        pn_audio::offline::write_wav(&f, SR as u32, 1, 24, x).unwrap();
        self.run("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
    }
    fn place(&self, m: &str, at: f64, a: f64, b: f64) -> String {
        self.run("place", json!({"source": {"media": m, "in": a, "out": b}, "mode": "overwrite", "at": at, "audio_track": "A1"}))["audio"][0].as_str().unwrap().to_string()
    }
    /// Files that were written for parts.
    fn written(&self) -> usize {
        let all = pn_engine::walk::walk(&support_path(), Default::default(), &|_| true, &|| false).found;
        all.into_iter().filter(|f| f.path.extension().is_some_and(|e| e == "wav")).count()
    }
    /// Takes clips apart; somebody makes these calls while the first of it is under way, every time that something is under way where `always`.
    fn meanwhile(self: &Arc<Self>, clips: &[&str], calls: &[(&str, Value)], always: bool) -> Result<Value> {
        self.during(json!({"op": "separate", "clips": clips}), calls, always)
    }
    fn during(self: &Arc<Self>, work: Value, calls: &[(&str, Value)], always: bool) -> Result<Value> {
        let n = AtomicU32::new(0);
        let last = std::sync::Mutex::new(0.0);
        let go = |x: f64| {
            // (once for every piece of work: when it begins)
            let mut l = last.lock().unwrap();
            let begins = n.load(Ordering::SeqCst) == 0 || always && x != *l;
            *l = x;
            if !begins {
                return;
            }
            n.fetch_add(1, Ordering::SeqCst);
            // (the hand of the person is another thread)
            let (r, calls) = (self.clone(), calls.iter().map(|c| (c.0.to_string(), c.1.clone())).collect::<Vec<_>>());
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let all: Result<Vec<Value>> = calls.into_iter().map(|(t, v)| r.call(&t, v)).collect();
                drop(tx.send(all.map(drop).map_err(|e| format!("{e:#}"))))
            });
            rx.recv_timeout(Duration::from_secs(30)).expect("the edit waits for the parts").unwrap_or_else(|e| panic!("{calls:?}: {e}", calls = "edit"))
        };
        let r = self.app.call(&Ctx { progress: &|x, _| go(x), ..Ctx::none() }, "audio_process", work).map(|o| o.json);
        assert!(n.load(Ordering::SeqCst) > 0, "nothing was changed meanwhile");
        r
    }
    /// How far what is heard now is from what is heard one step before.
    fn off(&self) -> f32 {
        let now = self.heard();
        self.run("history", json!({"op": "undo"}));
        let want = self.heard();
        self.run("history", json!({"op": "redo"}));
        assert!(want.iter().any(|v| v.abs() > 0.05), "there is nothing to hear");
        most(&now, &want)
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn most(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0, |m, (a, b)| m.max((a - b).abs()))
}
/// A voice with a chord under it, 40 s of it.
fn scene() -> Option<Vec<f32>> {
    static N: AtomicU32 = AtomicU32::new(0);
    let f = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("b-mend42-say-{}-{}.wav", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let words = "The harbour lies quiet in the morning, and then the first boats come in. Nobody speaks, everybody knows what has to be done before the market opens.";
    let ok = std::process::Command::new("/usr/bin/say").args(["-v", "Daniel", "--data-format=LEF32@48000", "-o"]).arg(&f).arg(words).status().is_ok_and(|s| s.success());
    let b = std::fs::read(&f).ok().filter(|_| ok);
    let _ = std::fs::remove_file(&f);
    let b = b?;
    let d = b.windows(4).position(|w| w == b"data")? + 8;
    let v: Vec<f32> = b[d..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
    let one = |i: usize| {
        let t = i as f64 / SR as f64;
        0.5 * v[i % v.len()] + (0.04 * [196.0, 246.9, 293.7].iter().map(|f| (std::f64::consts::TAU * f * t).sin()).sum::<f64>()) as f32
    };
    Some((0..40 * SR).map(one).collect())
}
/// Whatever becomes of it meanwhile is taken apart as it is then, in one step, and nothing is left on the disk that nobody uses.
#[test]
fn a_clip_is_taken_apart_as_it_is_then() {
    let Some(x) = scene() else { return skips::missing("the voices of macOS") };
    let mut bad = vec![];
    type Calls = fn(&str, &str) -> Vec<(&'static str, Value)>;
    let all: [(&str, Calls); 9] = [
        ("longer", |c, _| vec![("trim", json!({"op": "resize", "clips": [c], "edge": "tail", "to": 20.0}))]),
        ("earlier at its head", |c, _| vec![("trim", json!({"op": "resize", "clips": [c], "edge": "head", "to": 0.0}))]),
        ("shorter", |c, _| vec![("trim", json!({"op": "resize", "clips": [c], "edge": "head", "to": 3.0}))]),
        ("moved", |c, _| vec![("edit", json!({"op": "move", "clips": [c], "to": 9.0}))]),
        ("slower", |c, _| vec![("speed", json!({"op": "set", "clips": [c], "speed": 0.5}))]),
        ("backwards and then shorter", |c, _| vec![("speed", json!({"op": "set", "clips": [c], "reverse": true})), ("trim", json!({"op": "resize", "clips": [c], "edge": "tail", "to": 4.0}))]),
        ("split", |_, _| vec![("edit", json!({"op": "split", "at": 4.0}))]),
        ("another part of it", |c, _| vec![("trim", json!({"op": "slip", "clip": c, "delta": 12.0}))]),
        ("another recording", |c, m| {
            let _ = c;
            vec![("place", json!({"source": {"media": m, "in": 12.0}, "mode": "replace", "at": 3.0, "audio_track": "A1"}))]
        }),
    ];
    for (what, calls) in all {
        let r = Rig::new();
        let m = r.media("a", &x);
        let other = r.media("b", &x[7 * SR..30 * SR]);
        let c = r.place(&m, 2.0, 12.0, 18.0);
        let calls = calls(&c, &other);
        match r.meanwhile(&[&c], &calls, false) {
            Ok(_) => {
                let off = r.off();
                println!("{what}: {off:.6} apart, {} files", r.written());
                if off > 1e-4 || r.written() != 2 {
                    bad.push(format!("{what}: {off} apart, {} files", r.written()))
                }
            }
            Err(e) => bad.push(format!("{what}: {e:#}")),
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What is not there any more is not brought back, and nothing is left of the work; of several the others are taken apart, and it is said.
#[test]
fn what_is_gone_stays_gone() {
    let Some(x) = scene() else { return skips::missing("the voices of macOS") };
    for (what, call) in [("deleted", json!({"op": "delete"})), ("undone", Value::Null)] {
        let r = Rig::new();
        let m = r.media("a", &x);
        let c = r.place(&m, 2.0, 12.0, 15.0);
        let (tool, mut v) = if call.is_null() { ("history", json!({"op": "undo"})) } else { ("edit", call) };
        if tool == "edit" {
            v["clips"] = json!([c])
        }
        let e = format!("{:#}", r.meanwhile(&[&c], &[(tool, v)], false).expect_err(what));
        println!("{what}: {e}");
        assert!(e.contains("not on the timeline any more") && e.contains("nothing was replaced"), "{e}");
        assert_eq!((r.seq().audio[0].clips.len(), r.seq().audio.len(), r.written()), (0, 1, 0), "{what}");
    }
    let r = Rig::new();
    let m = r.media("a", &x);
    let (a, b) = (r.place(&m, 1.0, 2.0, 4.0), r.place(&m, 9.0, 20.0, 22.0));
    let o = r.meanwhile(&[&a, &b], &[("edit", json!({"op": "delete", "clips": [a]}))], false).unwrap();
    assert_eq!((o["separated"].as_array().unwrap().len(), &o["separated"][0]["clip"]), (1, &json!(b)), "{o}");
    assert!(o["warnings"].to_string().contains("not taken apart"), "{o}");
    assert!(r.off() < 1e-4 && r.written() == 2);
    // its track is locked: it stays as it is
    let r = Rig::new();
    let m = r.media("a", &x);
    let c = r.place(&m, 2.0, 12.0, 15.0);
    let e = format!("{:#}", r.meanwhile(&[&c], &[("track", json!({"op": "set", "track": "A1", "values": {"locked": true}}))], false).unwrap_err());
    assert!(e.contains("locked") && r.written() == 0, "{e}");
}
/// Somebody who never stops changing it: nothing is replaced, it says so, and nothing is left of the work.
#[test]
fn a_clip_that_is_never_still_is_left_alone() {
    let Some(x) = scene() else { return skips::missing("the voices of macOS") };
    let r = Rig::new();
    // (so long that there is always another part of it that nobody has taken apart yet)
    let m = r.media("a", &x.iter().cycle().take(400 * SR).copied().collect::<Vec<_>>());
    let c = r.place(&m, 2.0, 5.0, 7.0);
    let e = match r.meanwhile(&[&c], &[("trim", json!({"op": "slip", "clip": c, "delta": 2.0}))], true) {
        Ok(o) => panic!("it was taken apart: {o}"),
        Err(e) => format!("{e:#}"),
    };
    println!("{e}");
    assert!(e.contains("changed faster than they are taken apart") && e.contains("nothing was replaced"), "{e}");
    let s = r.seq();
    assert_eq!((s.audio.len(), s.audio[0].clips.len(), r.written()), (1, 1, 0));
    assert_eq!(format!("media:{}", s.audio[0].clips[0].media), m, "it plays its own recording");
}
/// Beside sound that stays in one piece: a cut that is not heard, one with another level, a fade within one sound, fades on both sides, at another speed, backwards, as long as the recording
/// begins behind them; one of two, and both.
#[test]
fn beside_a_sound_in_one_piece() {
    let Some(x) = scene() else { return skips::missing("the voices of macOS") };
    let mut bad = vec![];
    let fade = |r: &Rig, c: &str, d: &str| r.run("transition", json!({"op": "set", "clips": [c], "edge": "head", "type": "audio_fade", "dur": d}));
    for (what, both) in [("a cut", false), ("a cut", true), ("another level", false), ("a fade in one sound", false), ("a fade in one sound", true), ("fades on both sides", false), ("slower", false), ("slower", true), ("backwards", false), ("from the first sample on", false)] {
        let r = Rig::new();
        let m = r.media("a", &x);
        let (b, all) = match what {
            "fades on both sides" | "from the first sample on" => {
                let from = if what == "fades on both sides" { 8.0 } else { 0.0 };
                let (a, b, c) = (r.place(&m, 1.0, 1.0, 3.0), r.place(&m, 3.0, from, from + 2.0), r.place(&m, 5.0, 14.0, 16.0));
                fade(&r, &b, "20f");
                fade(&r, &c, "15f");
                (b.clone(), vec![a, b, c])
            }
            _ => {
                let a = r.place(&m, 1.0, 4.0, 9.0);
                match what {
                    "slower" => drop(r.run("speed", json!({"op": "set", "clips": [a], "speed": 0.8}))),
                    "backwards" => drop(r.run("speed", json!({"op": "set", "clips": [a], "reverse": true}))),
                    _ => {}
                }
                r.run("edit", json!({"op": "split", "at": 3.0}));
                let b = format!("clip:{}", r.seq().audio[0].clips[1].id);
                match what {
                    "another level" => drop(r.run("param_set", json!({"target": b, "values": {"volume": -9.0}}))),
                    "a fade in one sound" => drop(fade(&r, &b, "20f")),
                    _ => {}
                }
                (b.clone(), vec![a, b])
            }
        };
        let ids = if both { all } else { vec![b] };
        match r.call("audio_process", json!({"op": "separate", "clips": ids})) {
            Ok(_) => {
                let off = r.off();
                println!("{what}, both {both}: {off:.6} apart");
                if off > 1e-4 {
                    bad.push(format!("{what}, both {both}: {off} apart"))
                }
            }
            Err(e) => bad.push(format!("{what}, both {both}: {e:#}")),
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Bouncing takes a while as well: a clip that is made longer meanwhile is left as it is, and that is said; one that is moved or named is bounced.
#[test]
fn a_clip_that_is_changed_while_it_is_bounced_stays() {
    let x: Vec<f32> = (0..20 * SR).map(|i| (i as f32 * 0.03).sin() * 0.2).collect();
    let r = Rig::new();
    let m = r.media("a", &x);
    let c = r.place(&m, 2.0, 3.0, 8.0);
    let e = format!("{:#}", r.during(json!({"op": "bounce", "clips": [c]}), &[("trim", json!({"op": "resize", "clips": [c], "edge": "tail", "to": 12.0}))], false).expect_err("bounced"));
    assert!(e.contains("was changed while it was bounced") && r.written() == 0, "{e}");
    r.during(json!({"op": "bounce", "clips": [c]}), &[("edit", json!({"op": "move", "clips": [c], "to": 4.0})), ("edit", json!({"op": "rename", "clips": [c], "name": "Wave"}))], false).unwrap();
    assert!(r.off() < 1e-4);
}
