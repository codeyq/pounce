//! Tracking, stabilisation, masks and footage analysis as commands, on short pieces of the camera kit (media/kit).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_vision::mask::MaskTrack;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The tests of outline windows of one file, one after the other.
static MASKS: std::sync::Mutex<()> = std::sync::Mutex::new(());
const DUNES: &str = "NIKON Z f/DSC_2101.MOV";
const NEON: &str = "HD/CLIP0001.MP4";
/// Where there is something to hold on to in the dunes.
const RIPPLES: [f64; 2] = [0.78, 0.7];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
struct Rig {
    app: Arc<App>,
    clip: Id,
    media: Id,
}
/// A timeline with one clip of a kit file, `frames` long from source frame `from`.
fn rig(file: &str, from: i64, frames: i64) -> Option<Rig> {
    let path = root().join("media/kit").join(file);
    if !path.is_file() {
        pn_base::skips::missing(&format!("{}", path.display()));
        return None;
    }
    set_cache_dir(Some(root().join("target/scratch/vision/commands")));
    let app = App::new(Engine::new());
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    call("media_import", json!({"paths": [path.to_string_lossy()]}));
    let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
    call("timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
    let seq = app.engine.doc.snapshot().active().unwrap().clone();
    let clip = seq.video[0].clips[0].id;
    app.engine
        .doc
        .edit("piece", "", |p| {
            let c = p.clip_mut(seq.id, clip)?;
            (c.src_in, c.dur) = (seq.rate.from_frame(from), seq.rate.from_frame(frames));
            Ok(())
        })
        .unwrap();
    Some(Rig { app, clip, media })
}
impl Rig {
    fn call(&self, tool: &str, a: Value) -> Value {
        self.try_call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn try_call(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    fn error(&self, tool: &str, a: Value) -> String {
        format!("{:#}", self.app.call(&Ctx::none(), tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a} should fail")))
    }
    fn seq(&self) -> SequenceRef {
        self.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn clip(&self) -> ClipRef {
        self.seq().clip(self.clip).unwrap().clone()
    }
    fn window(&self, center: [f64; 2], size: [f64; 2]) -> String {
        let r = self.call("grade_node", json!({"op": "window_add", "clip": format!("clip:{}", self.clip), "shape": "circle", "values": {"center": center, "size": size}}));
        r["window"].as_str().unwrap().to_string()
    }
    fn params(&self) -> ParamSet {
        self.clip().grade.as_ref().unwrap().nodes[0].windows[0].params.clone()
    }
    fn edit(&self, f: impl FnOnce(&mut Clip)) {
        let id = self.seq().id;
        self.app
            .engine
            .doc
            .edit("test", "", |p| {
                f(p.clip_mut(id, self.clip)?);
                Ok(())
            })
            .unwrap();
    }
    fn key(&self, frame: i64) -> Time {
        let c = self.clip();
        c.local_time(c.start + self.seq().rate.from_frame(frame))
    }
}
fn v2(p: &ParamSet, id: &str, t: Time) -> [f64; 2] {
    let v = p.value(schemas::window(), id, t);
    [v[0] as f64, v[1] as f64]
}

#[test]
fn a_window_follows_and_can_be_continued() {
    let Some(r) = rig(DUNES, 60, 41) else { return };
    let w = r.window(RIPPLES, [0.13, 0.15]);
    let dry = r.call("motion_track", json!({"op": "run", "target": w, "at": "20f", "from": "16f", "to": "24f", "dry_run": true}));
    assert!(dry["dry_run"] == true && !r.params().animated("track_pos"), "{dry}");
    let rev = r.app.engine.doc.revision();
    let o =
        r.call("motion_track", json!({"op": "run", "target": w, "at": "20f", "model": "region", "direction": "both", "label": "Follow"}));
    println!("{o}");
    assert!(o["frames"] == 41 && o["stopped"] == false && o["confidence"].as_f64().unwrap() > 0.3, "{o}");
    assert!(o["error_px"].as_f64().unwrap() <= 0.33 && o["lost"].as_array().unwrap().is_empty(), "{o}");
    assert_eq!(r.app.engine.doc.revision(), rev + 1, "one undo step");
    let first = r.params();
    let moved = v2(&first, "track_pos", r.key(40));
    assert!((moved[0] - v2(&first, "track_pos", r.key(0))[0]).hypot(moved[1]) > 1e-3, "the camera moves in this clip: {moved:?}");
    // the window stands where it was at the reference frame
    let at = v2(&first, "track_pos", r.key(20));
    assert!(at[0].hypot(at[1]) < 1e-3, "{at:?}");
    // again from a later frame, forward: what is before stays, what comes after agrees
    r.call("motion_track", json!({"op": "run", "target": w, "at": "30f", "direction": "forward", "write": ["position"]}));
    let again = r.params();
    for i in 0..41 {
        let (a, b) = (v2(&first, "track_pos", r.key(i)), v2(&again, "track_pos", r.key(i)));
        let d = ((a[0] - b[0]) * 3840.0).hypot((a[1] - b[1]) * 2160.0);
        assert!(d < if i <= 30 { 0.6 } else { 2.0 }, "frame {i}: {d} px of UHD");
    }
    assert_eq!(first.keys("track_scale"), again.keys("track_scale"), "only the position was asked for");
    // one frame on
    let o = r.call("motion_track", json!({"op": "run", "target": w, "at": "10f", "direction": "backward", "range": "frame"}));
    assert_eq!(o["frames"], 2, "{o}");
    // the point tracker sees the same motion
    let p = r.call("motion_track", json!({"op": "point", "clip": format!("clip:{}", r.clip), "points": [RIPPLES], "at": "20f", "from": "10f", "to": "30f", "every": 1}));
    let path = p["points"][0]["path"].as_array().unwrap();
    assert_eq!(path.len(), 20, "{p}");
    let end = &path[19]["p"];
    let (a, want) = (v2(&first, "track_pos", r.key(29)), [end[0].as_f64().unwrap() - RIPPLES[0], end[1].as_f64().unwrap() - RIPPLES[1]]);
    println!("window {a:?} point {want:?}");
    assert!(((a[0] - want[0]) * 1920.0).hypot((a[1] - want[1]) * 1080.0) < 6.0, "{a:?} {want:?}");
    let o = r.call("motion_track", json!({"op": "clear", "target": w}));
    assert!(o["rev"].is_number() && !r.params().animated("track_pos"));
    // the shaded side of the dune shows nothing
    let dark = r.window([0.2, 0.8], [0.08, 0.08]);
    let e = r.error("motion_track", json!({"op": "run", "target": dark, "at": "20f", "from": "10f", "to": "30f"}));
    assert!(e.contains("enlarge") && r.clip().grade.as_ref().unwrap().nodes[0].windows[1].params.is_default("track_pos"), "{e}");
}
#[test]
fn stopping_keeps_what_exists() {
    let Some(r) = rig(DUNES, 60, 40) else { return };
    let w = r.window(RIPPLES, [0.13, 0.15]);
    let seen = AtomicUsize::new(0);
    let run = |partial: bool| {
        seen.store(0, Ordering::SeqCst);
        // the twelfth look at the flag
        let c = Ctx { cancelled: &|| seen.fetch_add(1, Ordering::SeqCst) >= 12, ..Ctx::none() };
        r.app.call(&c, "motion_track", json!({"op": "run", "target": w, "at": "0f", "direction": "forward", "partial": partial}))
    };
    assert!(format!("{:#}", run(false).err().unwrap()).contains("cancelled"));
    assert!(!r.params().animated("track_pos"));
    let o = run(true).unwrap().json;
    assert!(o["stopped"] == true && (8..20).contains(&o["frames"].as_i64().unwrap()), "{o}");
    let k = r.params().keys("track_pos").cloned().unwrap();
    assert!(k.last().unwrap().t < r.key(20), "keys end where the tracking ended");
}
#[test]
fn the_transform_of_the_clip_is_part_of_the_track() {
    let Some(r) = rig(DUNES, 60, 30) else { return };
    let w = r.window([0.4, 0.5], [0.1, 0.1]);
    // a still picture that is pushed, enlarged and turned by the clip's own keys
    let s = schemas::clip_video();
    r.edit(|c| {
        c.freeze = true;
        let t = |i: i64| FrameRate::new(60000, 1001).from_frame(i);
        for (id, a, b) in
            [("position", [0.0, 0.0], [300.0, -120.0]), ("zoom", [1.0, 1.0], [1.5, 1.5]), ("rotation", [0.0, 0.0], [20.0, 0.0])]
        {
            let k = |t, v: [f32; 2]| Keyframe::vec(t, [v[0], v[1], 0.0, 0.0]);
            c.video.set_keys(s, id, vec![k(t(0), a), k(t(29), b)]).unwrap();
        }
    });
    let o = r.call("motion_track", json!({"op": "run", "target": w, "at": "0f", "direction": "forward"}));
    assert_eq!(o["frames"], 30, "{o}");
    let (seq, c, p) = (r.seq(), r.clip(), r.params());
    let (sw, sh) = (seq.width as f64, seq.height as f64);
    for i in [0, 7, 15, 29] {
        let key = r.key(i);
        let to = |i: i64| pn_render::geometry(&c, r.key(i), 3840.0, 2160.0, &seq, seq.width, seq.height).inv;
        // where the middle of the window went with the picture
        let q = to(0).apply([0.4 * sw, 0.5 * sh, 1.0]);
        let g = to(i).inverse().apply([q[0] / q[2], q[1] / q[2], 1.0]);
        let want = [g[0] / g[2] / sw, g[1] / g[2] / sh];
        let got = v2(&p, "track_pos", key);
        assert!(((got[0] + 0.4 - want[0]) * 1920.0).hypot((got[1] + 0.5 - want[1]) * 1080.0) < 0.5, "{i}: {got:?} {want:?}");
        let k = i as f64 / 29.0;
        assert!(
            (v2(&p, "track_scale", key)[0] - (1.0 + 0.5 * k)).abs() < 0.004 && (v2(&p, "track_rotation", key)[0] - 20.0 * k).abs() < 0.15,
            "{i}"
        );
    }
}
#[test]
fn stabilisation_is_measured_set_and_removed() {
    let Some(r) = rig(DUNES, 60, 50) else { return };
    let clip = format!("clip:{}", r.clip);
    assert!(r.error("stabilize", json!({"op": "set", "clips": [clip], "lock": true})).contains("analyze"));
    let o = r.call("stabilize", json!({"op": "analyze", "clips": [clip], "handles": "10f", "strength": 90, "label": "Steady"}));
    println!("{o}");
    let set = r.clip().stabilization.clone().unwrap();
    let place = |s: &Stabilize| pn_vision::stabilize::file(r.app.engine.doc.snapshot().media[&r.media].info.fingerprint, 0, s);
    let x = &o["clips"][0];
    assert!(place(&set).is_file() && x["uncovered"] == 0 && x["weak_frames"] == 0, "{o}");
    assert!(set.first == 50 && x["frames"]["first"] == 50 && set.last == x["frames"]["last"].as_i64().unwrap(), "{o}");
    assert_eq!(r.clip().video.f(schemas::clip_video(), schemas::cv::STAB_STRENGTH, Time::ZERO), 90.0);
    let shake = |v: &Value| (v["shake_px"]["before"].as_f64().unwrap(), v["shake_px"]["after"].as_f64().unwrap());
    let (b, a) = shake(x);
    assert!(a <= b, "{b} {a}");
    // the picture is drawn through it
    let draw = || {
        let (p, seq) = (r.app.engine.doc.snapshot(), r.seq());
        let plan = pn_render::Plan::build(
            &p,
            &seq,
            seq.rate.from_frame(25),
            &pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(480, 270) },
        );
        let set = r.app.engine.frames.collect(&plan);
        let (img, info) = pn_render::render_image(&pn_gpu::gpu().main, &plan, &r.app.engine.frames.lookup(&set)).unwrap();
        assert!(info.complete && img.px.iter().all(|c| c[3] > 0.99));
        (img.px, info.warnings)
    };
    let frame = |on: f64| {
        r.call("param_set", json!({"target": clip, "values": {"stab_strength": on}}));
        let (px, warnings) = draw();
        assert!(warnings.is_empty(), "{warnings:?}");
        px
    };
    let steady = frame(100.0);
    assert!(steady != frame(0.0));
    frame(100.0);
    // the settings are in the project, what was measured can be lost: another Mac, an emptied cache (A-35)
    let saved = pn_model::serialize::project_bytes(&r.app.engine.doc.snapshot(), None).unwrap();
    std::fs::remove_file(place(&set)).unwrap();
    let (_, warnings) = draw();
    assert!(warnings.iter().any(|w| w.contains("measured again")), "{warnings:?}");
    let g = r.call("stabilize", json!({"op": "get", "clips": [clip]}));
    assert!(g["clips"][0]["missing"] == true && g["clips"][0]["settings"]["max_zoom"] == 1.2, "{g}");
    assert!(r.error("stabilize", json!({"op": "set", "clips": [clip], "lock": true})).contains("not on this Mac"));
    r.call("stabilize", json!({"op": "analyze", "clips": [clip]}));
    assert!(r.clip().stabilization.as_ref() == Some(&set) && place(&set).is_file(), "the same settings again");
    let (px, warnings) = draw();
    assert!(warnings.is_empty() && px == steady, "the same picture again");
    assert_eq!(pn_model::serialize::project_bytes(&r.app.engine.doc.snapshot(), None).unwrap(), saved);
    // other settings without measuring; undo finds what was there before
    let t = std::time::Instant::now();
    let o = r.call("stabilize", json!({"op": "set", "clips": [clip], "smooth": 0.8, "max_zoom": 1.4, "zoom": 0}));
    let now = r.clip().stabilization.clone().unwrap();
    assert!(t.elapsed().as_secs() < 20 && now.smooth == 0.8 && place(&now) == place(&set), "the measurement is the same: {o}");
    assert!(o["diff"].to_string().contains("stabilisation"), "{o}");
    assert_eq!(o["clips"][0]["settings"]["max_zoom"], 1.4);
    let o = r.call("stabilize", json!({"op": "analyze", "clips": [clip], "lock": true}));
    assert!(o["clips"][0]["settings"]["lock"] == true && o["clips"][0]["settings"]["max_zoom"] == 1.4, "{o}");
    assert_eq!(r.call("stabilize", json!({"op": "get", "clips": [clip]}))["clips"][0]["settings"]["lock"], true);
    r.call("history", json!({"op": "undo"}));
    assert_eq!(r.clip().stabilization, Some(now));
    // they are parameters of the clip like all others
    r.call("param_set", json!({"target": clip, "values": {"stab_max_zoom": 1.1, "stab_lock": true, "stab_mode": "translation"}}));
    let x = r.clip().stabilization.clone().unwrap();
    assert!(x.max_zoom == 1.1 && x.lock && x.model == StabModel::Translation && draw().1.is_empty(), "{x:?}");
    let g = r.call("param_get", json!({"target": clip, "params": ["stab_mode", "stab_max_zoom"]}));
    assert!(g.to_string().contains("translation") && g.to_string().contains("1.1"), "{g}");
    assert!(r.error("param_set", json!({"target": clip, "values": {"stab_mode": "perspective"}})).contains("mode=perspective"));
    r.call("stabilize", json!({"op": "remove", "clips": [clip]}));
    let e = r.error("param_set", json!({"target": clip, "values": {"stab_lock": true}}));
    assert!(e.contains("analyze"), "{e}");
    assert!(r.clip().stabilization.is_none() && r.clip().video.is_default("stab_strength"));
    assert!(r.error("stabilize", json!({"op": "analyze", "clips": [clip], "max_zoom": 9})).contains("max_zoom"));
    assert!(r.error("stabilize", json!({"op": "analyze", "clips": [clip], "rolling_shutter": "fast"})).contains("rolling_shutter"));
}
/// What is measured of the same footage with the same settings is the same each time, however busy the Mac is: what was lost is made again as it was.
#[test]
fn measuring_again_gives_the_same() {
    let Some(r) = rig(DUNES, 60, 50) else { return };
    let clip = format!("clip:{}", r.clip);
    r.call("stabilize", json!({"op": "analyze", "clips": [clip], "handles": "10f"}));
    let set = r.clip().stabilization.clone().unwrap();
    let place = pn_vision::stabilize::file(r.app.engine.doc.snapshot().media[&r.media].info.fingerprint, 0, &set);
    let first = std::fs::read(&place).unwrap();
    // (busy: other threads measure and draw meanwhile)
    let busy = std::sync::atomic::AtomicBool::new(true);
    std::thread::scope(|t| {
        for _ in 0..6 {
            t.spawn(|| while busy.load(std::sync::atomic::Ordering::Relaxed) { std::hint::black_box((0..200_000u64).map(|i| i.wrapping_mul(i)).sum::<u64>()); });
        }
        for i in 0..4 {
            r.call("stabilize", json!({"op": "analyze", "clips": [clip], "handles": "10f", "again": true}));
            let again = std::fs::read(&place).unwrap();
            if again != first {
                busy.store(false, std::sync::atomic::Ordering::Relaxed);
                let at = first.iter().zip(&again).position(|(a, b)| a != b);
                panic!("measured again ({i}): {} bytes, {} before; first difference at {at:?}", again.len(), first.len());
            }
        }
        busy.store(false, std::sync::atomic::Ordering::Relaxed);
    });
}
/// What a transition shows beside the cut is measured too, whatever the handles are, and measured again when it gets longer.
#[test]
fn stabilisation_reaches_as_far_as_transitions() {
    let Some(r) = rig(DUNES, 60, 30) else { return };
    r.call("edit", json!({"op": "split", "clips": [format!("clip:{}", r.clip)], "at": "15f"}));
    let ids: Vec<Id> = r.seq().video[0].clips.iter().map(|c| c.id).collect();
    let [a, b] = [ids[0], ids[1]];
    let put = |dur: &str| r.call("transition", json!({"op": "set", "edits": [format!("clip:{b}.head")], "dur": dur}));
    let measured = |id: Id| {
        r.call("stabilize", json!({"op": "analyze", "clips": [format!("clip:{id}")], "handles": 0}));
        let x = r.seq().clip(id).unwrap().stabilization.clone().unwrap();
        (x.first, x.last)
    };
    put("8f");
    // A shows 60..74 and four frames more, B 75..89 and the four before it
    assert_eq!((measured(a), measured(b)), ((60, 78), (71, 89)));
    put("16f");
    assert_eq!((measured(a), measured(b)), ((60, 82), (67, 89)));
    // a shorter one needs nothing new
    put("4f");
    assert_eq!((measured(a), measured(b)), ((60, 82), (67, 89)));
}
#[test]
fn a_tracked_window_knows_about_the_stabilisation() {
    let Some(r) = rig(DUNES, 60, 30) else { return };
    let clip = format!("clip:{}", r.clip);
    let w = r.window(RIPPLES, [0.13, 0.15]);
    r.call("stabilize", json!({"op": "analyze", "clips": [clip], "handles": 0, "lock": true, "max_zoom": 2.0}));
    let o = r.call("motion_track", json!({"op": "run", "target": w, "at": "15f"}));
    println!("{o}");
    // on a locked picture far things hardly move
    let p = r.params();
    let s = |i: i64| v2(&p, "track_pos", r.key(i));
    let travel = (0..30).map(|i| (s(i)[0] * 1920.0).hypot(s(i)[1] * 1080.0)).fold(0.0, f64::max);
    r.call("stabilize", json!({"op": "remove", "clips": [clip]}));
    r.call("motion_track", json!({"op": "clear", "target": w}));
    r.call("motion_track", json!({"op": "run", "target": w, "at": "15f"}));
    let p = r.params();
    let s = |i: i64| v2(&p, "track_pos", r.key(i));
    let free = (0..30).map(|i| (s(i)[0] * 1920.0).hypot(s(i)[1] * 1080.0)).fold(0.0, f64::max);
    println!("travel {travel:.2} px stabilised, {free:.2} px as shot");
    assert!(travel < free * 0.8, "{travel} {free}");
}
#[test]
fn footage_is_judged_and_described() {
    let Some(r) = rig(NEON, 10, 50) else { return };
    let clip = format!("clip:{}", r.clip);
    let media = format!("media:{}", r.media);
    let q = r.call("media_analyze", json!({"op": "quality", "clips": [clip], "step": 12}));
    println!("{q}");
    let s = &q["results"][0];
    assert!(s["clip"] == clip && s["range"]["first"] == 10 && s["range"]["last"] == 59, "{q}");
    assert!(s["shots"].as_array().unwrap().len() == 1 && (0.0..=1.0).contains(&s["shots"][0]["keeper"].as_f64().unwrap()), "{q}");
    let b = r.call("media_analyze", json!({"op": "best_frames", "ids": [media], "from": 0.0, "to": 1.0, "step": 5, "count": 2}));
    println!("{b}");
    assert_eq!(b["results"][0]["frames"].as_array().unwrap().len(), 2);
    let k = r.call("media_analyze", json!({"op": "shot_type", "clips": [clip], "step": 25}));
    println!("{k}");
    assert!(!k["results"][0]["shots"][0]["camera"].as_array().unwrap().is_empty());
    for op in ["ocr", "objects", "slate", "faces"] {
        let o = r.call("media_analyze", json!({"op": op, "ids": [media], "from": 0, "to": 0.6, "step": 12}));
        println!("{op}: {o}");
        assert!(o["results"].is_array() || o["people"].is_array());
    }
    let f = r.call("media_analyze", json!({"op": "reframe", "clips": [clip], "step": 12}));
    let p = f["results"][0]["proposals"].as_array().unwrap();
    assert!(p.len() == 3 && p[0]["aspect"] == "9:16" && p[0]["timeline"] == json!([1080.0, 1920.0]), "{f}");
    assert!(p[2]["timeline"] == json!([1080.0, 1350.0]), "{f}");
    // the proposal is what param_set takes
    r.call("param_set", json!({"target": clip, "values": p[0]["values"]}));
    let zoom = r.clip().video.value(schemas::clip_video(), "zoom", r.key(0));
    // 1080 x 1920 of a 16:9 source that was fitted: it has to grow by (16/9)^2
    assert!((zoom[0] as f64 - (16.0f64 / 9.0).powi(2)).abs() < 0.02, "{zoom:?}");
    assert!(r.error("media_analyze", json!({"op": "reframe", "clips": [clip], "aspect": ["tall"]})).contains("9:16"));
    assert!(r.error("media_analyze", json!({"op": "quality"})).contains("ids"));
}
#[test]
fn reframing_keys_the_clip_for_its_timeline() {
    let Some(r) = rig(NEON, 10, 30) else { return };
    let clip = format!("clip:{}", r.clip);
    assert!(r.error("stabilize", json!({"op": "reframe", "clips": [clip]})).contains("shape of the timeline"));
    let id = r.seq().id;
    r.app
        .engine
        .doc
        .edit("tall", "", |p| {
            let s = p.seq_mut(id)?;
            (s.width, s.height) = (1080, 1920);
            Ok(())
        })
        .unwrap();
    let o = r.call("stabilize", json!({"op": "reframe", "clips": [clip]}));
    println!("{o}");
    let (c, seq) = (r.clip(), r.seq());
    // the picture fills the frame all the time
    for i in 0..30 {
        let g = pn_render::geometry(&c, r.key(i), 1920.0, 1080.0, &seq, 1080, 1920);
        let b = g.bounds;
        assert!(b[0] <= 0.6 && b[1] <= 0.6 && b[2] >= 1079.4 && b[3] >= 1919.4, "{i}: {b:?}");
    }
}
#[test]
fn outline_windows_are_made_lost_and_made_again() {
    // (the masks of one file lie in one cache: the other test takes those of the file away)
    let _masks = MASKS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = rig(NEON, 10, 12) else { return };
    let clip = format!("clip:{}", r.clip);
    let o = r.call("mask", json!({"op": "object", "clip": clip, "subject": "people", "size": 320}));
    assert!(!o["masks"].as_array().unwrap().is_empty() || o["note"].is_string(), "{o}");
    let o = r.call("mask", json!({"op": "object", "clip": clip, "subject": "objects", "size": 320}));
    let v = o["masks"].as_array().unwrap();
    assert!(!v.is_empty(), "{o}");
    // every subject can be found again by its place
    let fp = r.app.engine.doc.snapshot().media[&r.media].info.fingerprint;
    for m in v {
        let x: Outline = serde_json::from_value(m["outline"].clone()).unwrap();
        let t = MaskTrack::load(&pn_vision::mask::file(fp, 0, &x), fp).unwrap();
        assert!(t.get(x.frame).unwrap().at(x.at.unwrap()) > 0.5 && x.first == 10 && x.last == 21, "{x:?}");
    }
    // a window for the one that is under a point
    let x: Outline = serde_json::from_value(v[0]["outline"].clone()).unwrap();
    let at = x.at.unwrap();
    let rev = r.app.engine.doc.revision();
    let out = r
        .app
        .call(&Ctx::none(), "mask", json!({"op": "object", "clip": clip, "subject": "objects", "size": 320, "at": format!("{}f", x.frame - 10), "point": at, "target": format!("node:{}/1", r.clip), "label": "Person"}))
        .unwrap();
    assert!(
        out.json["windows"].as_array().unwrap().len() == 1 && out.images.len() == 1 && r.app.engine.doc.revision() == rev + 1,
        "{}",
        out.json
    );
    let w = r.clip().grade.as_ref().unwrap().nodes[0].windows[0].clone();
    assert!(w.kind == WindowType::Matte && w.outline.is_some() && w.params.value(schemas::window(), "softness", Time::ZERO) == [0.0; 4]);
    // the node works on it only
    r.call("param_set", json!({"target": format!("node:{}/1", r.clip), "values": {"exposure": 3.0}}));
    let key = || {
        let (p, seq) = (r.app.engine.doc.snapshot(), r.seq());
        let node = r.clip().grade.as_ref().unwrap().nodes[0].id;
        let o = pn_render::RenderOpts { key: Some((r.clip, node)), exact: true, ..pn_render::RenderOpts::new(320, 180) };
        let plan = pn_render::Plan::build(&p, &seq, seq.rate.from_frame(x.frame - 10), &o);
        let set = r.app.engine.frames.collect(&plan);
        let (img, info) = pn_render::render_image(&pn_gpu::gpu().main, &plan, &r.app.engine.frames.lookup(&set)).unwrap();
        (img.px.iter().map(|c| c[0]).collect::<Vec<f32>>(), info.warnings)
    };
    let (k, warnings) = key();
    assert!(warnings.is_empty(), "{warnings:?}");
    let m = MaskTrack::load(&pn_vision::mask::file(fp, 0, w.outline.as_ref().unwrap()), fp).unwrap().get(x.frame).unwrap();
    let worst = (0..320 * 180).map(|i| (k[i] - m.v[i] as f32 / 255.0).abs()).sum::<f32>() / (320.0 * 180.0);
    assert!(worst < 0.01, "{worst}");
    // gone and made again
    std::fs::remove_file(pn_vision::mask::file(fp, 0, w.outline.as_ref().unwrap())).unwrap();
    let (none, warnings) = key();
    assert!(none.iter().all(|v| *v < 0.01) && warnings.iter().any(|w| w.contains("made again")), "{warnings:?}");
    let l = r.call("mask", json!({"op": "list", "clip": clip}));
    assert!(l["windows"][0]["missing"] == true, "{l}");
    let made = r.call("mask", json!({"op": "make", "clip": clip}));
    assert_eq!(made["made"].as_array().unwrap().len(), 1, "{made}");
    assert_eq!(key().0, k);
    // undo and redo
    r.call("history", json!({"op": "undo"}));
    r.call("history", json!({"op": "undo"}));
    assert!(r.clip().grade.as_ref().is_none_or(|g| g.nodes[0].windows.is_empty()));
    r.call("history", json!({"op": "redo"}));
    assert_eq!(r.clip().grade.as_ref().unwrap().nodes[0].windows[0], w);
    // a plain window around it
    let o = r.call("mask", json!({"op": "object", "clip": clip, "subject": "objects", "size": 320, "at": format!("{}f", x.frame - 10), "point": at, "target": format!("node:{}/1", r.clip), "shape": "circle"}));
    assert!(o["window"].is_string(), "{o}");
    let n = r.clip().grade.as_ref().unwrap().nodes[0].windows.len();
    assert!(n == 2 && r.clip().grade.as_ref().unwrap().nodes[0].windows[1].kind == WindowType::Circle);
    for f in l["files"].as_array().unwrap() {
        let _ = r.try_call("mask", json!({"op": "remove", "files": [f["file"]]}));
    }
    assert!(r.error("mask", json!({"op": "remove", "files": ["/etc/hosts"]})).contains("not a mask file"));
}
#[test]
fn a_running_track_says_where_it_is() {
    let Some(r) = rig(DUNES, 60, 60) else { return };
    let w = r.window(RIPPLES, [0.13, 0.15]);
    let id: Id = w.strip_prefix("window:").unwrap().parse().unwrap();
    let uuid = r.app.engine.doc.snapshot().uuid.clone();
    for (model, points) in [("region", json!(null)), ("point", json!([RIPPLES]))] {
        let seen = std::sync::Mutex::new(vec![]);
        let steps = std::sync::Mutex::new(vec![]);
        let progress = |_: f64, _: &str| {
            steps.lock().unwrap().push(std::time::Instant::now());
            if let Some(l) = pn_commands::tools::tracking(&r.app, &uuid, id) {
                let mut v = seen.lock().unwrap();
                if v.last().is_none_or(|x: &pn_commands::tools::Live| *x != l) {
                    v.push(l)
                }
            }
        };
        let c = Ctx { progress: &progress, ..Ctx::none() };
        let mut a = json!({"op": "run", "target": w, "at": "0f", "model": model, "direction": "forward"});
        if !points.is_null() {
            a["points"] = points
        }
        r.app.call(&c, "motion_track", a).unwrap();
        let v = seen.into_inner().unwrap();
        // at a frame that is 12 ms or more after the last report there is one: so there is one in every pause of twice that
        // between frames as they really came, however fast the machine is (the last may be over before it is seen)
        let steps = steps.into_inner().unwrap();
        let (mut due, mut last) = (0, steps.first().copied());
        for s in &steps {
            if last.is_some_and(|l| (*s - l).as_millis() >= 24) {
                due += 1;
                last = Some(*s);
            }
        }
        let took = steps.last().zip(steps.first()).map_or(0, |(b, a)| (*b - *a).as_millis());
        println!("{model}: {} reports, {due} due, {} steps in {took} ms", v.len(), steps.len());
        assert!(!v.is_empty() && v.len() + 1 >= due, "{model}: {} reports, {due} due, {} steps in {took} ms", v.len(), steps.len());
        let clip = r.clip();
        assert!(
            v.windows(2).all(|x| x[0].t < x[1].t) && v.iter().all(|l| clip.contains(l.t) && !l.points.is_empty() && l.seq == r.seq().id)
        );
        // what is shown is what the keys say afterwards
        let l = v.last().unwrap();
        let k = v2(&r.params(), "track_pos", clip.local_time(l.t));
        let (x, y) = match model {
            "region" => {
                let n = l.outline.len() as f32;
                (l.outline.iter().map(|p| p[0]).sum::<f32>() / n, l.outline.iter().map(|p| p[1]).sum::<f32>() / n)
            }
            _ => (l.points[0].0[0], l.points[0].0[1]),
        };
        let off = (x as f64 - RIPPLES[0] - k[0]).hypot(y as f64 - RIPPLES[1] - k[1]);
        assert!(off < 2e-3, "{model}: {off}");
        assert!(pn_commands::tools::tracking(&r.app, &uuid, id).is_none(), "the run is over");
    }
}
#[test]
fn a_place_in_the_picture_names_its_subject() {
    let Some(r) = rig(NEON, 10, 8) else { return };
    let clip = format!("clip:{}", r.clip);
    let o = r.call("mask", json!({"op": "object", "clip": clip, "subject": "objects", "size": 320}));
    let x: Outline = serde_json::from_value(o["masks"][0]["outline"].clone()).unwrap();
    let at = format!("{}f", x.frame - 10);
    // a click, and nothing else
    let m = r.call(
        "mask",
        json!({"op": "object", "clip": clip, "at": at, "point": x.at.unwrap(), "size": 320, "target": format!("node:{}/1", r.clip)}),
    );
    assert!(m["window"].is_string(), "{m}");
    let w = r.clip().grade.as_ref().unwrap().nodes[0].windows[0].outline.clone().unwrap();
    assert!(w.at.is_some() && w.of != OutlineOf::People, "{w:?}");
    // where there is only background
    let fp = r.app.engine.doc.snapshot().media[&r.media].info.fingerprint;
    let all: Vec<MaskTrack> =
        o["masks"].as_array().unwrap().iter().map(|m| MaskTrack::load(m["file"].as_str().unwrap().as_ref(), fp).unwrap()).collect();
    let free = (0..400).map(|k| [(k % 20) as f32 / 20.0 + 0.025, (k / 20) as f32 / 20.0 + 0.025]).find(|p| {
        all.iter().all(|t| {
            let m = t.get(x.frame).unwrap();
            [[0.0, 0.0], [0.06, 0.0], [-0.06, 0.0], [0.0, 0.06], [0.0, -0.06]].iter().all(|d| m.at([p[0] + d[0], p[1] + d[1]]) < 0.02)
        })
    });
    if let Some(p) = free {
        let e = r.try_call(
            "mask",
            json!({"op": "object", "clip": clip, "at": at, "point": p, "size": 320, "target": format!("node:{}/1", r.clip)}),
        );
        assert!(e.as_ref().is_err_and(|e| format!("{e:#}").contains("nothing was recognised")), "{e:?}");
    }
}
#[test]
fn the_outline_window_of_a_group_follows_every_clip() {
    // (the masks of one file lie in one cache: the other test takes those of the file away)
    let _masks = MASKS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = rig(NEON, 88, 12) else { return };
    // a second piece of the same file; a third that is not in the group
    let seq = r.seq().id;
    let ids: Vec<Id> = r
        .app
        .engine
        .doc
        .edit("more", "", |p| {
            let c = p.seq(seq).unwrap().clip(r.clip).unwrap().clone();
            let rate = p.seq(seq).unwrap().rate;
            let mut ids = vec![];
            for (k, from) in [(1, 8i64), (2, 40)] {
                let id = p.new_id();
                let x = Clip { id, start: c.start + c.dur.mul_f64(k as f64), src_in: rate.from_frame(from), ..Clip::clone(&c) };
                Arc::make_mut(&mut p.seq_mut(seq)?.video[0]).clips.push(Arc::new(x));
                ids.push(id)
            }
            Ok(ids)
        })
        .unwrap();
    let group = r.app.engine.doc.edit("group", "", |p| pn_model::edit::group_clips(p, seq, &[r.clip, ids[0]], None, "G")).unwrap();
    let fp = r.app.engine.doc.snapshot().media[&r.media].info.fingerprint;
    for e in std::fs::read_dir(cache_dir().join("masks")).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&format!("{fp:016x}")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let target = format!("group:{group}");
    let o = r.call("mask", json!({"op": "object", "subject": "objects", "size": 320, "target": target}));
    println!("{o}");
    assert_eq!(o["clips"].as_array().unwrap().len(), 2, "{o}");
    let node = r.app.engine.doc.snapshot().groups[0].pre.as_ref().unwrap().nodes[0].id;
    assert_eq!(o["node"], node);
    let target = format!("node:{group}/{node}");
    r.call("param_set", json!({"target": format!("node:{group}/{node}"), "values": {"exposure": 2.0}}));
    let shot = |frame: i64, bypass: bool| {
        let (p, seq) = (r.app.engine.doc.snapshot(), r.seq());
        let o = pn_render::RenderOpts { exact: true, bypass_grades: bypass, ..pn_render::RenderOpts::new(320, 180) };
        let plan = pn_render::Plan::build(&p, &seq, seq.rate.from_frame(frame), &o);
        let set = r.app.engine.frames.collect(&plan);
        let (img, info) = pn_render::render_image(&pn_gpu::gpu().main, &plan, &r.app.engine.frames.lookup(&set)).unwrap();
        (img.px, info.warnings)
    };
    let changed = |frame: i64| {
        let (a, warnings) = shot(frame, false);
        let b = shot(frame, true).0;
        let n = a.iter().zip(&b).filter(|(a, b)| (a[1] - b[1]).abs() > 0.02).count();
        (n as f64 / a.len() as f64, warnings)
    };
    for frame in [1, 5, 10, 13, 18, 22] {
        let (share, warnings) = changed(frame);
        assert!(warnings.is_empty(), "{frame}: {warnings:?}");
        assert!((0.002..0.8).contains(&share), "{frame}: {share} of the picture is brighter");
    }
    let (share, _) = changed(26);
    assert_eq!(share, 0.0, "a clip of no group");
    // what is gone is missed, and made again for every clip
    let clip = format!("clip:{}", r.clip);
    let l = r.call("mask", json!({"op": "list", "clip": clip}));
    assert!(l["windows"][0]["missing"] == false && l["windows"][0]["node"] == target, "{l}");
    std::fs::remove_file(pn_vision::mask::file(fp, 0, &pn_vision::mask::piece(&serde_json::from_value(o["outline"].clone()).unwrap(), 90)))
        .unwrap();
    assert_eq!(r.call("mask", json!({"op": "list", "clip": clip}))["windows"][0]["missing"], true);
    assert!(changed(3).1.iter().any(|w| w.contains("made again")));
    let made = r.call("mask", json!({"op": "make", "target": target}));
    assert_eq!(made["made"].as_array().unwrap().len(), 1, "{made}");
    assert_eq!(r.call("mask", json!({"op": "list", "clip": clip}))["windows"][0]["missing"], false);
    assert!(changed(3).1.is_empty());
    // a place is a place in one clip
    assert!(r.error("mask", json!({"op": "object", "target": target, "point": [0.5, 0.5]})).contains("in one clip"));
}
#[test]
fn detectors_see_the_levels_of_the_viewer() {
    // the range that a person sets for a camera whose flag lies (A-37)
    let Some(r) = rig(NEON, 10, 10) else { return };
    let mean = |range: Value| {
        r.call("media_set", json!({"op": "set", "ids": [format!("media:{}", r.media)], "values": {"range": range}}));
        let q = r.call(
            "media_analyze",
            json!({"op": "best_frames", "ids": [format!("media:{}", r.media)], "from": 0, "to": 0.3, "step": 5, "count": 1}),
        );
        q["results"][0]["frames"][0]["exposure"].as_f64().unwrap()
    };
    let (full, video) = (mean(json!("full")), mean(json!("video")));
    assert!((full - video).abs() > 1e-3, "{full} {video}");
}
#[test]
fn wrong_calls_say_what_to_do() {
    let Some(r) = rig(NEON, 10, 10) else { return };
    let w = r.window([0.5, 0.5], [0.1, 0.1]);
    assert!(r.error("motion_track", json!({"op": "run"})).contains("target"));
    assert!(r.error("motion_track", json!({"op": "run", "target": "clip:1"})).contains("window:<id>"));
    assert!(r.error("motion_track", json!({"op": "run", "target": w, "at": "5f", "direction": "sideways"})).contains("forward"));
    assert!(r.error("motion_track", json!({"op": "run", "target": w, "at": "end"})).contains("outside"));
    assert!(r.error("motion_track", json!({"op": "run", "target": w, "at": "0f", "direction": "backward"})).contains("nothing to track"));
    assert!(
        r.error("motion_track", json!({"op": "run", "target": w, "at": "2f", "write": ["colour"]})).contains("position, scale, rotation")
    );
    assert!(
        r.error("motion_track", json!({"op": "planar", "clip": format!("clip:{}", r.clip), "points": [[0.1, 0.1]]})).contains("at least 3")
    );
    // the window of a timeline has no footage of its own
    let seq = r.seq().id;
    let o = r.call("grade_node", json!({"op": "window_add", "clip": format!("timeline:{seq}"), "shape": "circle"}));
    assert!(r.error("motion_track", json!({"op": "run", "target": o["window"], "at": "2f"})).contains("the timeline"));
}
#[test]
fn a_flat_thing_gives_its_corners() {
    let Some(r) = rig(DUNES, 60, 20) else { return };
    let o = r.call("motion_track", json!({"op": "planar", "clip": format!("clip:{}", r.clip), "points": [[0.4, 0.5], [0.6, 0.5], [0.6, 0.7], [0.4, 0.7]], "at": "0f", "direction": "forward", "every": 5}));
    println!("{o}");
    let path = o["path"].as_array().unwrap();
    assert!(path.len() == 5 && path[0]["points"] == json!([[0.4, 0.5], [0.6, 0.5], [0.6, 0.7], [0.4, 0.7]]), "{o}");
    assert!(r.try_call("motion_track", json!({"op": "point", "clip": format!("clip:{}", r.clip), "points": []})).is_err());
}
/// What is measured in pictures is kept under the recording as a person turned it (`MediaItem::pictured`): under the recording alone it would be shown over a picture
/// that lies another way. Nobody names such a file by anything else.
#[test]
fn what_vision_keeps_is_of_the_picture_as_it_lies() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files: Vec<std::path::PathBuf> = ["commands/src/tools/vision.rs", "render/src/mattes.rs", "render/src/steady.rs", "render/src/identity.rs", "story/src/facts.rs"].map(|f| root.join(f)).to_vec();
    for d in ["commands/src/tools/vision", "vision/src", "vision/src/mask", "vision/src/stabilize"] {
        files.extend(std::fs::read_dir(root.join(d)).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "rs")));
    }
    assert!(files.len() > 25, "{}", files.len());
    for f in files {
        let t = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let code = t.split("#[cfg(test)]\nmod tests").next().unwrap_or("");
        assert!(!code.contains("info.fingerprint"), "{}: media.pictured() is the key of what is measured in pictures", f.display());
    }
}
