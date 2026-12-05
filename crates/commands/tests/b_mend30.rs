//! OpenFX plug-ins: their code runs where the person put it or said so; what one is told and what is made of its answer is
//! of this timeline and this moment; as many helpers as what is drawn needs. The plug-ins are those of crates/media/tests/ofx, the helper is this test program.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::ofx;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

#[path = "../../media/tests/ofx/bundle.rs"]
mod tests;
#[path = "../../media/tests/ofx/unruly.rs"]
mod judge;

/// Hosts the plug-ins when this program is started as the helper.
#[test]
fn helper() {
    if std::env::var_os("POUNCE_OFX_BE_HELPER").is_some() {
        let _ = ofx::host::run();
        std::process::exit(0)
    }
}
/// What is known of plug-ins is the process's: one test at a time.
fn turn() -> MutexGuard<'static, ()> {
    static T: Mutex<()> = Mutex::new(());
    T.lock().unwrap_or_else(|e| e.into_inner())
}
fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend30-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
/// Bundles write a line here whenever their code runs.
fn mark() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend30-ran-{}", std::process::id()))
}
fn ran() -> usize {
    std::fs::read_to_string(mark()).unwrap_or_default().lines().count()
}
fn by(app: &Arc<App>, who: &str, tool: &str, a: Value) -> Result<Value, String> {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
#[track_caller]
fn ok(app: &Arc<App>, tool: &str, a: Value) -> Value {
    by(app, "agent:t", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
}
fn folders(app: &Arc<App>, who: &str, l: &[&Path]) -> Result<Value, String> {
    by(app, who, "openfx", json!({"op": "folders", "folders": l}))
}
/// A film of 64x64 at 25 frames with one grey clip of four seconds; `with`: the folders of the test plug-ins are added.
fn film(with: bool) -> (Home, Arc<App>, String) {
    ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1"), ("POUNCE_JUDGE25_RAN", mark().to_str().unwrap())]);
    let home = Home::new();
    let e = Engine::new();
    e.sound.set_silent();
    let app = App::new(e);
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    let clip = grey(&app, "#808080");
    let dirs = [tests::bundle(), judge::bundle(&[])].map(|b| b.parent().unwrap().to_path_buf());
    folders(&app, "person", &dirs.iter().filter(|_| with).map(|d| d.as_path()).collect::<Vec<_>>()).unwrap();
    (home, app, clip)
}
fn grey(app: &Arc<App>, colour: &str) -> String {
    let o = ok(app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4}, "mode": "append"}));
    let c = o["video"][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    ok(app, "param_set", json!({"target": format!("generator:{}", &c[5..]), "values": {"color": colour}}));
    c
}
fn add(app: &Arc<App>, clip: &str, id: &str) -> String {
    let o = ok(app, "fx", json!({"op": "add", "target": clip, "type": format!("ofx:app.pounce.{id}")}));
    o["fx"][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string()
}
/// The middle of the picture as it is shown, and what is said of it.
fn look(app: &Arc<App>, at: f64) -> ([f32; 3], Vec<String>) {
    let q = app.engine.active().unwrap();
    let (p, info) = app.engine.render_frame_info(&q, Time::from_secs(at), &pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(64, 64) }).unwrap();
    let x = p.px[32 * 64 + 32];
    ([x[0], x[1], x[2]], info.warnings)
}
fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 0.006)
}

/// Nobody but the person adds a folder: no agent, no command line, no macro that the person runs, no agent at the interface. What lies elsewhere is looked at for nobody,
/// by whatever path, and no command puts a bundle where plug-ins lie.
#[test]
fn code_of_others_runs_where_the_person_put_it() {
    let _t = turn();
    let (_h, app, clip) = film(false);
    let d = dir("folders");
    // (those of other tests have left theirs)
    let _ = std::fs::remove_file(mark());
    let (mine, other) = (d.join("Mine"), d.join("Downloads"));
    for (to, from) in [(&mine, judge::bundle(&[])), (&other, judge::bundle(&["-DJUDGE25_NEW"]))] {
        let b = to.join("Unruly.ofx.bundle/Contents/MacOS");
        std::fs::create_dir_all(&b).unwrap();
        std::fs::copy(ofx::host::binary(&from), b.join("Unruly.ofx")).unwrap();
    }
    for who in ["agent:t", "cli", "remote:pad", "script"] {
        let e = folders(&app, who, &[&mine]).unwrap_err();
        assert!(e.contains("only the person at this Mac adds a folder"), "{who}: {e}");
    }
    let e = app.activity.for_driver("agent:t".into(), || folders(&app, "person", &[&mine])).unwrap_err();
    assert!(e.contains("only the person"), "an agent at the interface: {e}");
    let set_up = app.activity.set_up("a macro", "", || folders(&app, "person", &[&mine])).unwrap_err();
    assert!(set_up.contains("only the person"), "a macro: {set_up}");
    // the person adds one: its bundles are named, and nobody has run them
    let o = folders(&app, "person", &[&mine]).unwrap();
    assert!(o["new"].as_array().unwrap().len() == 1 && o["added"] == json!([mine]), "{o}");
    let path = |b: &Path| json!({"op": "look", "bundle": b});
    for (who, b) in [("agent:t", other.join("Unruly.ofx.bundle")), ("person", other.join("Unruly.ofx.bundle")), ("agent:t", mine.join("../Downloads/Unruly.ofx.bundle"))] {
        let e = by(&app, who, "openfx", path(&b)).unwrap_err();
        assert!(e.contains("is none of the bundles in the folders"), "{who} {}: {e}", b.display());
    }
    assert!(by(&app, "agent:t", "fx", json!({"op": "list", "text": "judge"})).is_ok() && by(&app, "agent:t", "openfx", json!({"op": "state"})).is_ok());
    assert_eq!(ran(), 0, "code of a bundle ran, and nobody had asked for it");
    for who in ["agent:t", "cli"] {
        let e = by(&app, who, "frame_save", json!({"op": "frame", "path": mine.join("x.png"), "at": 0})).unwrap_err();
        assert!(e.contains("plug-ins are installed there"), "{who}: {e}");
    }
    // whoever asks for a plug-in of these folders has it
    let fx = add(&app, &clip, "judge.straight");
    assert!(ran() > 0 && look(&app, 1.0).1.is_empty());
    // a folder that the person takes away is not used any more, and an agent does not bring it back
    assert!(folders(&app, "agent:t", &[]).unwrap_err().contains("takes a folder of plug-ins away"));
    folders(&app, "person", &[]).unwrap();
    assert!(look(&app, 1.1).1.iter().any(|w| w.contains("is not on this Mac")) && folders(&app, "agent:t", &[&mine]).is_err());
    ok(&app, "fx", json!({"op": "remove", "fx": fx}));
    std::fs::remove_dir_all(&d).unwrap();
    let _ = std::fs::remove_file(mark());
}
/// Pounce starts, opens a project and draws: nothing looks at a bundle that is new. Whoever asks for one of its plug-ins has it.
#[test]
fn a_start_looks_at_nothing() {
    let _t = turn();
    let d = dir("start");
    let o = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "starts", "--test-threads=1", "--nocapture"])
        .env("POUNCE_M30_START", "1")
        .env("POUNCE_OFX_PATH", judge::bundle(&[]).parent().unwrap().canonicalize().unwrap())
        .env("POUNCE_HOME", &d)
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&o.stdout).into_owned();
    std::fs::remove_dir_all(&d).unwrap();
    let n: Vec<usize> = s.lines().filter_map(|l| l.split_once("M30 ")?.1.trim().parse().ok()).collect();
    assert!(n.len() == 2 && n[0] == 0 && n[1] > 0, "before anybody asked, and after: {n:?}\n{s}");
}
/// For the test above, in a program that knows nothing yet.
#[test]
fn starts() {
    if std::env::var_os("POUNCE_M30_START").is_none() {
        return;
    }
    let e = Engine::new();
    e.sound.set_silent();
    let app = App::new(e);
    ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1"), ("POUNCE_JUDGE25_RAN", mark().to_str().unwrap())]);
    // (and once more, with a helper)
    let app2 = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    let clip = grey(&app, "#808080");
    look(&app, 1.0);
    std::thread::sleep(std::time::Duration::from_secs(3));
    println!("\nM30 {}", ran());
    add(&app, &clip, "judge.straight");
    println!("\nM30 {}", ran());
    let _ = std::fs::remove_file(mark());
    drop(app2);
}
/// What the person blocked nobody else allows.
#[test]
fn what_the_person_blocked_stays_blocked() {
    let _t = turn();
    let (_h, app, clip) = film(true);
    add(&app, &clip, "test.copy");
    let call = |who: &str, op: &str| by(&app, who, "openfx", json!({"op": op, "id": "app.pounce.test.copy"}));
    call("person", "block").unwrap();
    assert!(call("agent:t", "allow").unwrap_err().contains("was blocked by the person"));
    call("person", "allow").unwrap();
    call("agent:t", "block").unwrap();
    call("agent:t", "allow").unwrap();
}
/// Colours are converted as they are, without their alpha in them, there and back; what is written as alpha where nothing is clear is nothing.
#[test]
fn colours_are_converted_without_their_alpha() {
    let _t = turn();
    let (_h, app, clip) = film(true);
    let whole = look(&app, 1.0).0;
    let half = grey(&app, "#80808080");
    let fx = add(&app, &half, "test.colour");
    let mode = |m: &str| ok(&app, "param_set", json!({"target": fx, "values": {"mode": m}}));
    mode("whole");
    let given = look(&app, 5.0).0;
    assert!(near(given, whole), "what a plug-in is given of grey that is half there, without its alpha: {given:?}, grey is {whole:?}");
    // half a grey is grey at half opacity
    mode("half");
    let a = look(&app, 5.1).0;
    let fx2 = add(&app, &clip, "test.colour");
    ok(&app, "param_set", json!({"target": fx2, "values": {"mode": "grey"}}));
    ok(&app, "param_set", json!({"target": clip, "values": {"opacity": 50}}));
    let b = look(&app, 1.2).0;
    assert!(near(a, b) && a[0] > 0.05, "grey that a plug-in makes half clear {a:?}, grey at half opacity {b:?}");
    ok(&app, "fx", json!({"op": "remove", "fx": fx2}));
    ok(&app, "param_set", json!({"target": clip, "values": {"opacity": 100}}));
    // what is left of it over nothing
    let alpha = |at: f64| {
        let o = pn_render::RenderOpts { exact: true, transparent: true, ..pn_render::RenderOpts::new(64, 64) };
        app.engine.render_frame(&app.engine.active().unwrap(), Time::from_secs(at), &o).unwrap().px[32 * 64 + 32][3]
    };
    assert_eq!(alpha(1.3), 1.0);
    add(&app, &clip, "test.opaque");
    assert_eq!(alpha(1.4), 1.0, "it says that nothing is clear, and writes a quarter");
}
/// A clip whose head is cut away begins anew for its plug-in, its keyframes lie where they are, and it is as long as it is now.
#[test]
fn the_time_of_a_plug_in_begins_with_its_clip() {
    let _t = turn();
    let (_h, app, clip) = film(true);
    let fx = add(&app, &clip, "judge.ruler");
    let _ = fx;
    let key = add(&app, &clip, "judge.length");
    ok(&app, "fx", json!({"op": "disable", "fx": key}));
    ok(&app, "trim", json!({"op": "resize", "clip": clip, "edge": "head", "delta": "1s"}));
    let c = app.engine.active().unwrap().video[0].clips.iter().find(|c| format!("clip:{}", c.id) == clip).unwrap().clone();
    assert_eq!((c.dur, c.key_origin), (Time::from_secs(3.0), Time::from_secs(1.0)), "the head of one second is gone");
    let at = c.start.secs() + 1.0;
    // (the ruler paints the frame that it is asked for, the other one how long it is)
    let frame = raw(&app, at)[2] * 100.0;
    assert!((frame - 25.0).abs() < 0.5, "a second after its beginning it is asked for frame {frame}");
    ok(&app, "fx", json!({"op": "enable", "fx": key}));
    let long = raw(&app, at + 0.1)[0] * 1000.0;
    assert!((long - 75.0).abs() < 1.5, "three seconds are said to be {long} frames");
    let p = add(&app, &clip, "judge.project");
    ok(&app, "param_set", json!({"target": p, "values": {"key": {"keys": [{"t": 0, "v": 0}, {"t": 4, "v": 1}]}}}));
    // (keyframes are at times of the content: two seconds into it, one behind the cut)
    let v = raw(&app, at)[2];
    assert!((v - 0.5).abs() < 0.02, "halfway between its keyframes it is told {v}");
}
/// What a plug-in is told of its clip is part of what its pictures are called by: one that was kept is not shown of a clip that is shorter now.
#[test]
fn a_kept_picture_is_of_the_clip_as_it_is() {
    let _t = turn();
    let (_h, app, clip) = film(true);
    let name = || {
        let q = app.engine.active().unwrap();
        pn_render::Plan::build(&app.project(), &q, Time::from_secs(1.0), &pn_render::RenderOpts::new(64, 64)).identity().unwrap().key
    };
    // (a generator counts what is left of it: the picture of a compound clip is the same however long that is)
    ok(&app, "compound", json!({"op": "create", "clips": [clip], "name": "C"}));
    let clip = format!("clip:{}", app.engine.active().unwrap().video[0].clips[0].id);
    let shorter = || ok(&app, "trim", json!({"op": "resize", "clip": clip, "edge": "tail", "delta": "-10f"}));
    ok(&app, "fx", json!({"op": "add", "target": clip, "type": "invert"}));
    let was = name();
    shorter();
    assert_eq!(name(), was, "an effect of Pounce is nothing else in a shorter clip");
    add(&app, &clip, "judge.length");
    let was = name();
    shorter();
    assert_ne!(name(), was, "the plug-in says how long its clip is, and its picture of before would be shown");
}
/// The working values of the middle of the picture: plug-ins that paint numbers are read without the output transform.
fn raw(app: &Arc<App>, at: f64) -> [f32; 3] {
    let q = app.engine.active().unwrap();
    let o = pn_render::RenderOpts { exact: true, raw: true, ..pn_render::RenderOpts::new(64, 64) };
    let x = app.engine.render_frame(&q, Time::from_secs(at), &o).unwrap().px[32 * 64 + 32];
    [x[0], x[1], x[2]]
}
/// A choice is one of those there are; one that a project has and the plug-in no longer is said, and its default stands in for it.
#[test]
fn a_choice_that_is_gone_is_said() {
    let _t = turn();
    let (_h, app, clip) = film(true);
    let fx = add(&app, &clip, "judge.choice");
    let e = by(&app, "agent:t", "param_set", json!({"target": fx, "values": {"look": "nothing"}})).unwrap_err();
    assert!(e.contains("half") && e.contains("quarter"), "{e}");
    let default = look(&app, 1.0).0;
    let id: Id = fx[3..].parse().unwrap();
    app.engine
        .doc
        .edit("another version", "", |p| {
            let s = p.active_sequence;
            let c = p.clip_mut(s, clip[5..].parse().unwrap())?;
            c.fx.iter_mut().find(|f| f.id == id).unwrap().params.set_text("look", "velvet");
            Ok(())
        })
        .unwrap();
    let (x, said) = look(&app, 1.1);
    assert!(near(x, default) && said.iter().any(|w| w.contains("'velvet' is no choice of look")), "{x:?} {default:?} {said:?}");
}
/// A frame that needs more plug-ins than a cut does keeps them from frame to frame; those of clips that are passed end.
#[test]
fn a_frame_keeps_what_it_needs() {
    let _t = turn();
    let (_h, app, clip) = film(true);
    ofx::drop_instances("app.pounce.judge.project");
    for _ in 0..7 {
        add(&app, &clip, "judge.project");
    }
    let pids = || {
        let mut l: Vec<u32> = ofx::instances().iter().filter(|i| i.1.ends_with("judge.project")).map(|i| i.2).collect();
        l.sort();
        l
    };
    for n in 0..3 {
        look(&app, 0.5 + n as f64 * 0.04);
    }
    let was = pids();
    look(&app, 0.7);
    assert!(was.len() == 7 && pids() == was, "seven of them on one clip, and some are started again for every frame: {was:?} {:?}", pids());
    for _ in 0..8 {
        let c = grey(&app, "#404040");
        add(&app, &c, "judge.project");
    }
    for n in 0..40 {
        look(&app, 4.2 + (n / 5) as f64 * 4.0 + (n % 5) as f64 * 0.04);
    }
    assert!(pids().len() <= 6, "clips that are passed keep their helpers: {:?}", pids());
    ofx::drop_instances("app.pounce.judge.project");
}
/// A plug-in that says itself that something crashed has not crashed: it is not blocked.
#[test]
fn its_own_words_do_not_block_a_plug_in() {
    let _t = turn();
    let (_h, app, clip) = film(true);
    add(&app, &clip, "test.claims");
    let said = look(&app, 1.0).1;
    assert!(said.iter().any(|w| w.contains("licence server crashed")) && ofx::blocked("app.pounce.test.claims").is_none(), "{said:?}");
}
/// Nothing that is made to be kept is made without a plug-in: not by rendering in place either.
#[test]
fn nothing_is_rendered_in_place_without_its_plug_in() {
    let _t = turn();
    let (_h, app, clip) = film(true);
    let d = dir("inplace");
    add(&app, &clip, "test.copy");
    by(&app, "person", "openfx", json!({"op": "block", "id": "app.pounce.test.copy"})).unwrap();
    let e = by(&app, "agent:t", "render_in_place", json!({"op": "start", "clips": [clip], "to": d})).unwrap_err();
    assert!(e.contains("app.pounce.test.copy") && std::fs::read_dir(&d).unwrap().count() == 0, "{e}");
    by(&app, "person", "openfx", json!({"op": "allow", "id": "app.pounce.test.copy"})).unwrap();
    std::fs::remove_dir_all(&d).unwrap();
}
