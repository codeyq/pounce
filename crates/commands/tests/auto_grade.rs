//! `grade(op=auto)` on path-traced camera footage whose true deviations are known (manifest.json of media/kit and media/kit.new).
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;

fn kit(name: &str) -> Option<(PathBuf, Vec<Value>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media").join(name).canonicalize().ok()?;
    let m: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).ok()?).ok()?;
    Some((dir, m["clips"].as_array()?.clone()))
}
struct Row {
    file: String,
    scene: String,
    space: String,
    ev: f64,
    mired: f64,
    /// Corrections.
    exposure: f64,
    temp: f64,
    evidence: Value,
    suggested: Option<f64>,
}
/// The clips as they are, and each a twentieth of a stop lighter and darker: (rows, corrections of those takes).
fn judge(clips: &[Value], dir: &std::path::Path) -> (Vec<Row>, Vec<[f64; 2]>) {
    let app = App::new(Engine::new());
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    let files: Vec<String> = clips.iter().map(|c| dir.join(c["file"].as_str().unwrap()).to_string_lossy().into_owned()).collect();
    call("media_import", json!({"paths": files}));
    let p = app.engine.doc.snapshot();
    let mut media: Vec<u64> = vec![];
    for f in &files {
        media.push(*p.media.iter().find(|m| m.1.path == *f).unwrap_or_else(|| panic!("{f} was not imported")).0);
    }
    call("timeline", json!({"op": "from_media", "name": "T", "media": media.iter().map(|m| format!("media:{m}")).collect::<Vec<_>>()}));
    let seq = app.engine.doc.snapshot().active().unwrap().clone();
    let ids: Vec<u64> = seq.video[0].clips.iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), clips.len());
    let ids: Vec<String> = ids.iter().map(|i| format!("clip:{i}")).collect();
    let auto = || call("grade", json!({"op": "auto", "clips": ids}))["clips"].as_array().unwrap().clone();
    let list = auto();
    let takes: Vec<Vec<f64>> = [0.05, -0.05]
        .map(|ev| {
            call("color_manage", json!({"op": "input", "clips": ids, "exposure": ev}));
            auto().iter().map(|r| r["exposure"].as_f64().unwrap()).collect()
        })
        .to_vec();
    let takes = (0..clips.len()).map(|i| [takes[0][i], takes[1][i]]).collect();
    let rows = clips
        .iter()
        .zip(list)
        .map(|(c, r)| Row {
            file: c["file"].as_str().unwrap().rsplit('/').next().unwrap().into(),
            scene: c["scene"].as_str().unwrap().into(),
            space: c["color_space"].as_str().unwrap().into(),
            ev: c["exposure_offset_ev"].as_f64().unwrap(),
            mired: c["wb_offset_mired"].as_f64().unwrap(),
            exposure: r["exposure"].as_f64().unwrap(),
            temp: r["temp"].as_f64().unwrap() * 0.75,
            evidence: r["evidence"].clone(),
            suggested: r["suggested_exposure"].as_f64(),
        })
        .collect();
    (rows, takes)
}
/// The estimator was made on `kit` and studio pictures of its own; `kit.new` is footage it was not made on.
fn balances_towards_the_truth(name: &str) {
    let Some((dir, clips)) = kit(name) else { return pn_base::skips::missing(&format!("media/{name}")) };
    let (rows, takes) = judge(&clips, &dir);
    println!("{:34} {:14} {:20} {:>6} {:>6} | {:>6} {:>6}", "file", "scene", "space", "ev", "mired", "corr ev", "mired");
    for r in &rows {
        println!(
            "{:34} {:14} {:20} {:+6.2} {:+6.1} | {:+6.2} {:+6.1} {}",
            r.file, r.scene, r.space, r.ev, r.mired, r.exposure, r.temp, r.evidence
        );
    }
    let (mut charts, mut balanced) = (0, 0);
    // where the exposure of the charts ends up: alike, whatever it was
    let ends: Vec<f64> = rows.iter().filter(|r| r.scene == "chart").map(|r| r.ev + r.exposure).collect();
    let (lo, hi) = ends.iter().fold((f64::MAX, f64::MIN), |m, e| (m.0.min(*e), m.1.max(*e)));
    assert!(ends.is_empty() || hi - lo < 0.75, "{name}: charts end between {lo:+.2} and {hi:+.2} stops");
    for r in rows.iter().filter(|r| r.scene == "chart" && r.ev <= -0.3 && name == "kit.new") {
        assert!(r.exposure > 0.6, "{} at {:+.2}: {:+.2}", r.file, r.ev, r.exposure);
    }
    // takes that hardly differ
    for (r, t) in rows.iter().zip(&takes) {
        assert!(
            t.iter().all(|e| (e - r.exposure).abs() <= 0.1),
            "{} {}: {:+.2}, and {t:+.2?} a twentieth of a stop off",
            r.file,
            r.scene,
            r.exposure
        );
    }
    for r in &rows {
        let who = format!("{} {}", r.file, r.scene);
        assert!(r.exposure.abs() <= 1.2 && r.temp.abs() <= 16.0, "{who}");
        // white balance: never noticeably the wrong way, never past the truth
        assert!((r.mired + r.temp).abs() <= r.mired.abs() + 2.5, "{who}: {:+.1} mired for a cast of {:+.1}", r.temp, r.mired);
        match r.scene.as_str() {
            "chart" if r.mired.abs() >= 6.0 => {
                charts += 1;
                balanced += ((r.mired + r.temp).abs() < 0.6 * r.mired.abs()) as u32
            }
            // the warmth of the evening and the colours of the night are wanted
            "ocean_golden" => assert!(r.temp.abs() <= 1.0 && r.exposure.abs() <= 0.2, "{who}"),
            "aurora" | "milky_way" | "city_neon" => {
                assert!(r.temp.abs() <= 1.0 && (-0.01..=0.121).contains(&r.exposure), "{who}: {:+.2}", r.exposure)
            }
            "highway_dusk" => assert!(r.temp.abs() <= 1.0 && (-0.01..=0.121).contains(&r.exposure), "{who}: {:+.2}", r.exposure),
            _ => {}
        }
        // what is kept dark is not suggested to be lighter, and says why; a suggestion does not take the light end past white
        let (wanted, reason) = (&r.evidence["wanted_stops"], r.evidence["reason"].as_str().unwrap_or(""));
        if reason.contains("at white") {
            assert!(r.evidence["high_stops"].as_f64().unwrap() > 1.2 && r.exposure < 0.1, "{who}: {}", r.evidence);
        }
        if r.evidence["low_key"] == true {
            assert!(
                wanted.is_null() && r.suggested.is_none() && reason.contains("dark on purpose"),
                "{who}: {} {:?}",
                r.evidence,
                r.suggested
            );
        }
        assert_eq!(wanted.is_null(), r.suggested.is_none(), "{who}: {} {:?}", r.evidence, r.suggested);
        if let Some(x) = wanted.as_f64().into_iter().chain(r.suggested).max_by(f64::total_cmp).filter(|x| *x > 0.0) {
            let high = r.evidence["high_stops"].as_f64().unwrap();
            assert!(x > 0.1 && high + x < 2.32 + 0.06, "{who}: +{x:.2} with the light end at {high:+.2}");
        }
        // no reference: a nudge, and what it would have been
        if r.ev <= -1.0 {
            let wanted = r.evidence["wanted_stops"].as_f64().unwrap();
            assert!(
                (0.1..=0.2).contains(&r.exposure) && r.evidence["unsure"] == true && wanted > 0.25,
                "{who}: {:+.2} for {:+.2}",
                r.exposure,
                r.ev
            );
        }
        if r.scene != "chart" {
            assert!((-0.01..=0.121).contains(&r.exposure), "{who}: {:+.2} without a reference", r.exposure);
        }
    }
    // in `kit` one chart stands in a light that is warmer than its wedge: two answers, none is taken
    assert!(charts > 1 && balanced + 1 >= charts && (name == "kit" || balanced == charts), "{balanced} of {charts} charts");
}
#[test]
fn balances_the_kit() {
    balances_towards_the_truth("kit");
}
#[test]
fn balances_footage_it_was_not_made_on() {
    balances_towards_the_truth("kit.new");
}
/// Grey surfaces of their own (a lit wall, a dark one, what a person would call right): nothing in them proves an exposure.
fn walls(levels: &[f32]) -> std::sync::Arc<App> {
    use pn_base::{FrameRate, Time};
    use pn_model::*;
    use std::sync::Arc;
    let mut p = Project { next_id: 100, ..Default::default() };
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let s = schemas::generator("solid").unwrap();
    let clips = levels
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let mut c = Clip {
                id: 11 + i as u64,
                name: format!("Wall {}", i + 1),
                kind: ClipKind::Generator,
                generator: "solid".into(),
                start: Time::SECOND * i as i64,
                dur: Time::SECOND,
                ..Default::default()
            };
            c.gen_params.set(s, s.defs[0].id, [*v, *v, *v, 1.0], None).unwrap();
            Arc::new(c)
        })
        .collect();
    let v = Track { id: 5, clips, ..Default::default() };
    let id = p.add_sequence(Sequence {
        name: "Walls".into(),
        width: 640,
        height: 360,
        rate: FrameRate::new(25, 1),
        video: vec![Arc::new(v)],
        ..Default::default()
    });
    p.active_sequence = id;
    App::new(Engine::with(Document::new(p)))
}
fn exposure_of(app: &App, clip: u64) -> f32 {
    let p = app.engine.doc.snapshot();
    let c = p.active().unwrap().clip(clip).unwrap().clone();
    c.grade.as_ref().map_or(0.0, |g| g.nodes[0].params.float(pn_model::schemas::node(), "exposure", pn_base::Time::ZERO))
}
/// Without proof the exposure is left almost alone; what it would have been comes as a call that sets exactly that, in one step and only when made.
#[test]
fn what_is_not_proven_comes_as_a_call() {
    let app = walls(&[0.25, 0.45, 0.25]);
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    let r = call("grade", json!({"op": "auto", "clips": ["clip:11", "clip:12", "clip:13"]}));
    let clips = r["clips"].as_array().unwrap();
    assert!(clips[0]["evidence"]["unsure"] == true && clips[0]["exposure"].as_f64().unwrap() <= 0.121, "{r}");
    let wanted = clips[0]["evidence"]["wanted_stops"].as_f64().unwrap();
    assert!(wanted > 0.4, "{r}");
    // said in tenths of a stop, as a person would
    let s = clips[0]["suggested_exposure"].as_f64().unwrap();
    assert!((s * 10.0 - (s * 10.0).round()).abs() < 1e-4 && (s - wanted).abs() <= 0.051, "{s} {wanted}");
    assert!(clips[1]["suggested_exposure"].is_null(), "nothing to suggest: {r}");
    // never by itself
    assert!(exposure_of(&app, 11) <= 0.121);
    let steps = app.engine.doc.history().len();
    let c = r["suggestion"].clone();
    assert_eq!((c["tool"].as_str(), c["args"]["ops"].as_array().map(Vec::len)), (Some("batch"), Some(2)), "{r}");
    call(c["tool"].as_str().unwrap(), c["args"].clone());
    assert!((exposure_of(&app, 11) as f64 - s).abs() < 1e-5 && (exposure_of(&app, 13) as f64 - s).abs() < 1e-5, "exactly that");
    let e12 = exposure_of(&app, 12);
    assert_eq!(app.engine.doc.history().len(), steps + 1);
    assert!(app.engine.doc.undo());
    assert!(exposure_of(&app, 11) <= 0.121 && exposure_of(&app, 13) <= 0.121 && exposure_of(&app, 12) == e12);
    // nothing to say: no call
    let app = walls(&[0.45]);
    let r = app.call(&Ctx::none(), "grade", json!({"op": "auto", "clips": ["clip:11"]})).unwrap().json;
    assert!(r["suggestion"].is_null(), "{r}");
}
