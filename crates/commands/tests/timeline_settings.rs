//! What a timeline has of its own (edit-timeline-settings): rate, size, scaling, colour output, audio and what its meters aim at; the picture of a 9:16
//! timeline is the one that the scaling says, point by point.
mod common;
use common::*;
use pn_base::*;
use pn_engine::Engine;
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};

/// Two timelines of one picture: red grows to the right, green downwards. 128 x 72, on 72 x 128.
fn kit(name: &str) -> (Kit, String, String, String) {
    let k = empty(name);
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let s = edit::new_sequence(&mut p, "Tall", FrameRate::new(25, 1), 72, 128, 1, 1).unwrap();
    let wide = edit::new_sequence(&mut p, "Wide", FrameRate::new(25, 1), 128, 72, 1, 1).unwrap();
    p.active_sequence = s;
    k.app.engine.doc.reset(p);
    let still = k.dir.join("ramp.png");
    let px = (0..128 * 72).map(|i| [((i % 128) as f32 + 0.5) / 128.0, ((i / 128) as f32 + 0.5) / 72.0, 0.4, 1.0]).collect();
    std::fs::write(&still, pn_media::encode_image(&pn_media::Image { w: 128, h: 72, px, color_space: "rec709-g24".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
    let m = k.ok("media_import", json!({"paths": [still]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "rec709-g24"}}));
    let c = k.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "overwrite", "at": "0"}))["video"][0].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "overwrite", "at": "0", "timeline": format!("timeline:{wide}")}));
    (k, format!("timeline:{s}"), format!("timeline:{wide}"), c)
}
fn picture(k: &Kit, timeline: &str) -> pn_media::Image {
    let q = k.app.project().seq(timeline[9..].parse().unwrap()).cloned().unwrap();
    pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::ZERO, &RenderOpts { quality: Quality::High, ..RenderOpts::new(q.width, q.height) }).unwrap())
}
/// Where a point of the timeline (72 x 128) lies in the source (0..1), by how it is scaled. None: outside of it.
fn source_of(scaling: &str, x: f64, y: f64) -> Option<(f64, f64)> {
    let (kx, ky) = match scaling {
        "fit" => (72.0 / 128.0, 72.0 / 128.0),
        "fill" => (128.0 / 72.0, 128.0 / 72.0),
        "stretch" => (72.0 / 128.0, 128.0 / 72.0),
        _ => (1.0, 1.0),
    };
    let (u, v) = ((x - 36.0) / (128.0 * kx) + 0.5, (y - 64.0) / (72.0 * ky) + 0.5);
    ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)).then_some((u, v))
}
#[track_caller]
fn is(k: &Kit, timeline: &str, scaling: &str, what: &str) {
    let i = picture(k, timeline);
    assert_eq!((i.w, i.h), (72, 128));
    let (mut inside, mut outside) = (0, 0);
    for y in (1..127usize).step_by(3) {
        for x in (1..71usize).step_by(3) {
            let p = i.px[y * 72 + x];
            // not where the edge of the picture lies
            let near = [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)].map(|(a, b)| source_of(scaling, x as f64 + 0.5 + a, y as f64 + 0.5 + b).is_some());
            let want = match source_of(scaling, x as f64 + 0.5, y as f64 + 0.5) {
                Some((u, v)) if near == [true; 4] => {
                    inside += 1;
                    [u as f32, v as f32, 0.4]
                }
                None if near == [false; 4] => {
                    outside += 1;
                    [0.0; 3]
                }
                _ => continue,
            };
            assert!((0..3).all(|c| (p[c] - want[c]).abs() < 0.012), "{what}: at {x} {y} {:?} instead of {want:?}", &p[..3]);
        }
    }
    let shown = match scaling { "fit" => (200, 400), "none" => (300, 300), _ => (900, 0) };
    assert!(inside >= shown.0 && (outside >= shown.1), "{what}: {inside} points of the picture, {outside} of what is around it");
}
/// 16:9 footage on a 9:16 timeline: whole, filling it, stretched, or as large as it is; a clip that says it itself is not asked.
#[test]
fn a_tall_timeline_frames_wide_footage_as_it_is_set() {
    let (k, tall, wide, clip) = kit("tl-scaling");
    let set = |v: Value| k.ok("timeline", json!({"op": "settings", "timeline": tall, "values": v}));
    let before = picture(&k, &wide);
    is(&k, &tall, "fit", "as it comes");
    for s in ["fill", "stretch", "none", "fit", "fill"] {
        let o = set(json!({"scaling": s}));
        assert_eq!((o["settings"]["scaling"].as_str(), o["own"].as_array().unwrap().contains(&json!("scaling"))), (Some(s), s != "fit"), "{o}");
        is(&k, &tall, s, s);
        // what the clip shows is told
        assert_eq!(k.ok("param_get", json!({"target": clip, "params": ["fit"]}))["params"][0]["value"], s);
    }
    // the clip's own choice stands, also the one that is usual elsewhere
    for own in ["fit", "stretch", "none"] {
        k.ok("param_set", json!({"target": clip, "values": {"fit": own}}));
        is(&k, &tall, own, &format!("the clip's own {own} on a timeline that fills"));
    }
    k.ok("param_set", json!({"target": clip, "values": {"fit": null}}));
    is(&k, &tall, "fill", "its own taken back");
    // a crop is of the picture as it is scaled, and one clip inside another timeline keeps how it looks
    k.ok("compound", json!({"op": "create", "clips": [clip], "name": "inside"}));
    is(&k, &tall, "fill", "inside a compound clip");
    let c = k.app.project().seq(tall[9..].parse().unwrap()).unwrap().video[0].clips[0].id;
    set(json!({"scaling": "fit"}));
    is(&k, &tall, "fill", "the compound clip has a size of its own");
    k.ok("compound", json!({"op": "decompose", "clip": format!("clip:{c}")}));
    is(&k, &tall, "fill", "taken out of it");
    assert!(picture(&k, &wide).px == before.px, "the other timeline is as it was");
}
/// Rate, size, colour, sound and targets are the timeline's alone; null is the project's; one step, and nothing by halves.
#[test]
fn settings_are_read_set_and_taken_back() {
    let (k, tall, wide, _) = kit("tl-settings");
    let get = |t: &str| k.ok("timeline", json!({"op": "settings", "timeline": t}));
    let first = get(&tall);
    assert_eq!(first["settings"], json!({"rate": "25", "size": [72, 128], "pixel_aspect": 1, "scaling": "fit", "vr180": false, "sphere": false, "stereo": false, "output": "rec709", "peak_nits": 100, "sample_rate": "48000", "loudness_lufs": -14, "true_peak": -1, "start_timecode": "00:00:00:00", "drop_frame": false, "mode": "tracks", "note": ""}));
    let other = get(&wide);
    let steps = k.app.engine.doc.position().0;
    let v = json!({"rate": "50", "size": [90, 160], "pixel_aspect": 1.25, "scaling": "fill", "output": "pq", "sample_rate": "44100", "loudness_lufs": -23, "true_peak": -2, "start_timecode": "01:00:00:00", "note": "for phones"});
    let o = k.ok("timeline", json!({"op": "settings", "timeline": tall, "values": v, "label": "Vertical"}));
    assert_eq!((k.app.engine.doc.position().0, k.app.engine.doc.history().last().unwrap().label.as_str()), (steps + 1, "Vertical"));
    for (id, x) in v.as_object().unwrap() {
        assert_eq!(o["settings"][id], *x, "{id}");
    }
    assert_eq!(o["settings"]["peak_nits"], 1000, "HDR10 is mastered for 1000 nits");
    assert!(["scaling", "output", "peak_nits", "loudness_lufs", "true_peak"].iter().all(|i| o["own"].as_array().unwrap().contains(&json!(i))), "{o}");
    assert_eq!(get(&wide), other, "the other one is the project's");
    let p = k.app.project();
    assert_eq!((p.color.output.as_str(), p.color.peak_nits), ("rec709-g24", 100.0));
    // it is in the file
    let path = k.dir.join("p.pounce");
    k.ok("project", json!({"op": "save_as", "path": path}));
    let again = pn_commands::App::new(Engine::new());
    again.call(&pn_commands::Ctx::none(), "project", json!({"op": "open", "path": path})).unwrap();
    let there = again.call(&pn_commands::Ctx::none(), "timeline", json!({"op": "settings", "timeline": tall})).unwrap().json;
    assert_eq!(there["settings"], o["settings"]);
    // the project changes: what is not its own follows, what is stays
    k.ok("color_manage", json!({"op": "set", "values": {"output": "display-p3"}}));
    assert_eq!((get(&tall)["settings"]["output"].clone(), get(&wide)["settings"]["output"].clone()), (json!("pq"), json!("display-p3")));
    k.ok("history", json!({"op": "undo"}));
    let o = k.ok("timeline", json!({"op": "settings", "timeline": tall, "values": {"scaling": null, "output": null, "peak_nits": null, "loudness_lufs": null, "true_peak": null}}));
    assert!(!["scaling", "output", "peak_nits", "loudness_lufs", "true_peak"].iter().any(|i| o["own"].as_array().unwrap().contains(&json!(i))), "{o}");
    k.ok("history", json!({"op": "undo"}));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(get(&tall), first);
    let was = k.app.project();
    for (v, says) in [(json!({"name": "x"}), "unknown setting 'name'"), (json!({"scaling": "zoom"}), "scaling"), (json!({"output": "nix"}), "nix"), (json!({"peak_nits": 5}), "peak_nits"), (json!({"true_peak": 3}), "true_peak"), (json!({"scaling": "fill", "loudness_lufs": -99}), "loudness_lufs")] {
        let e = k.no("timeline", json!({"op": "settings", "timeline": tall, "values": v}));
        assert!(e.contains(says), "{v}: {e}");
    }
    k.ok("timeline", json!({"op": "settings", "timeline": tall, "values": {"scaling": "fill"}, "dry_run": true}));
    assert!(*k.app.project() == *was, "nothing by halves, and not by a rehearsal");
}
/// Colour output: what is shown and what is written are the same pictures as with that output in the project; the other timeline stays.
#[test]
fn a_timeline_has_a_colour_output_of_its_own() {
    let (k, tall, wide, _) = kit("tl-colour");
    k.ok("color_manage", json!({"op": "set", "values": {"drt": "pounce", "working": "davinci-intermediate"}}));
    let (sdr, other) = (picture(&k, &tall), picture(&k, &wide));
    // as the project's
    k.ok("color_manage", json!({"op": "set", "values": {"output": "pq", "peak_nits": 600}}));
    let want = picture(&k, &tall);
    assert!(want.color_space == "pq" && want.px != sdr.px);
    k.ok("history", json!({"op": "undo"}));
    // as the timeline's
    k.ok("timeline", json!({"op": "settings", "timeline": tall, "values": {"output": "pq", "peak_nits": 600}}));
    let got = picture(&k, &tall);
    assert!(got.color_space == "pq" && got.px == want.px, "the same picture as with that output in the project");
    let now = picture(&k, &wide);
    assert!(now.color_space == other.color_space && now.px == other.px);
    // inside of another one its pictures are not those of an output: the one that is played has it
    let m = k.app.project().media.keys().next().copied().unwrap();
    let inner = k.ok("timeline", json!({"op": "create", "name": "Inner", "size": [128, 72], "rate": "25"}))["timeline"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"media": format!("media:{m}"), "duration": "1s"}, "mode": "overwrite", "at": "0", "timeline": inner}));
    k.ok("timeline", json!({"op": "settings", "timeline": wide, "values": {"output": "rec709"}}));
    let outer = k.ok("timeline", json!({"op": "create", "name": "Outer", "size": [128, 72], "rate": "25"}))["timeline"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"kind": "compound", "timeline": inner}, "mode": "overwrite", "at": "0", "timeline": outer}));
    let plain = picture(&k, &outer);
    k.ok("timeline", json!({"op": "settings", "timeline": inner, "values": {"output": "pq"}}));
    let with = picture(&k, &outer);
    assert!(picture(&k, &inner).color_space == "pq" && with.color_space == plain.color_space && with.px == plain.px, "{}", with.color_space);
    k.ok("timeline", json!({"op": "settings", "timeline": outer, "values": {"output": "pq"}}));
    assert_eq!(picture(&k, &outer).color_space, "pq");
    // a job without a colour space of its own writes it, and says so
    let job = k.ok("render", json!({"op": "add", "path": k.dir.join("a.png"), "timeline": tall, "start": false, "settings": {"kind": "still", "image_format": "png16"}}))["job"].clone();
    assert!(k.ok("job", json!({"op": "get", "job": job}))["summary"].as_str().unwrap().contains("PQ"), "{}", k.ok("job", json!({"op": "get", "job": job})));
    k.ok("render", json!({"op": "start", "job": job}));
    let o = k.ok("job", json!({"op": "wait", "job": job, "timeout": 25}));
    assert_eq!(o["state"], "done", "{o}");
    let file = pn_media::load_image(std::path::Path::new(o["path"].as_str().unwrap())).unwrap();
    assert!(file.px.iter().zip(&want.px).all(|(a, b)| (0..3).all(|c| (a[c] - b[c].clamp(0.0, 1.0)).abs() < 0.004)), "the file has the same pictures");
    // the viewer
    let pb = &k.app.engine.playback;
    k.ok("timeline", json!({"op": "activate", "timeline": tall}));
    pb.set_view(pn_engine::playback::ViewSettings { w: 72, h: 128, quality: Quality::High, ..Default::default() });
    pb.seek(Time::ZERO, false);
    let t = std::time::Instant::now();
    let f = loop {
        if let Some(f) = pb.current().filter(|f| f.complete && f.out_space == "pq") {
            break f;
        }
        assert!(t.elapsed().as_secs() < 60, "{:?}", pb.current().map(|f| f.out_space.clone()));
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(f.peak, 600.0);
    // a colour space of the job wins
    let set = pn_engine::export::ExportSettings { color_space: "rec709".into(), ..Default::default() };
    let (p, q) = (k.app.project(), k.app.project().seq(tall[9..].parse().unwrap()).cloned().unwrap());
    assert_eq!((set.space(&p, &q), set.peak(&p, &q)), ("rec709".to_string(), 100.0));
}
/// What the meters aim at, and what is made as loud as that.
#[test]
fn a_timeline_aims_at_a_loudness_of_its_own() {
    let (k, tall, wide, _) = kit("tl-loud");
    k.ok("param_set", json!({"target": "job:0", "values": {"loudness_lufs": -16, "true_peak": -1.5}}));
    let of = |t: &str| { let o = k.ok("timeline", json!({"op": "settings", "timeline": t})); (o["settings"]["loudness_lufs"].as_f64().unwrap(), o["settings"]["true_peak"].as_f64().unwrap()) };
    assert_eq!((of(&tall), of(&wide)), ((-16.0, -1.5), (-16.0, -1.5)), "the project's");
    k.ok("timeline", json!({"op": "settings", "timeline": tall, "values": {"loudness_lufs": -27}}));
    assert_eq!((of(&tall), of(&wide)), ((-27.0, -1.5), (-16.0, -1.5)));
    let p = k.app.project();
    let s = p.seq(tall[9..].parse().unwrap()).unwrap();
    assert_eq!((s.loudness, s.true_peak), (Some(-27.0), None));
    assert_eq!(k.ok("project_settings", json!({"op": "get"}))["monitoring"], json!({"loudness_lufs": -16.0, "true_peak": -1.5}));
}
/// A picture that is moved to keep its subject in a tall frame is moved from where the timeline has it.
#[test]
fn reframing_starts_from_what_the_timeline_shows() {
    let Some(m) = movie() else { return };
    let (k, tall, _, _) = kit("tl-reframe");
    let m = k.ok("media_import", json!({"paths": [m]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let c = k.ok("place", json!({"source": {"media": m, "in": "0", "out": "1s"}, "mode": "append", "timeline": tall}))["video"][0].as_str().unwrap().to_string();
    let zoom = |k: &Kit| k.ok("media_analyze", json!({"op": "reframe", "clips": [c], "aspect": ["9:16"]}))["results"][0]["proposals"][0]["values"]["zoom"].clone();
    let fit = zoom(&k);
    k.ok("param_set", json!({"target": c, "values": {"fit": "fill"}}));
    let fill = zoom(&k);
    assert_ne!(fit, fill, "{fit}");
    k.ok("param_set", json!({"target": c, "values": {"fit": null}}));
    k.ok("timeline", json!({"op": "settings", "timeline": tall, "values": {"scaling": "fill"}}));
    assert_eq!(zoom(&k), fill, "as with that scaling in the clip");
    k.ok("param_set", json!({"target": c, "values": {"fit": "fit"}}));
    assert_eq!(zoom(&k), fit, "its own");
}
/// Another application asks no timeline how it scales: a document has it on the clips, or says that it is not there.
#[test]
fn the_scaling_goes_into_documents_with_the_clips() {
    for format in ["otio", "fcpxml", "xmeml"] {
        for s in ["fill", "stretch", "none"] {
            let (k, tall, ..) = kit(&format!("tl-out-{format}-{s}"));
            k.ok("timeline", json!({"op": "settings", "timeline": tall, "values": {"scaling": s}}));
            let file = k.dir.join(format!("out.{}", if format == "xmeml" { "xml" } else { format }));
            let o = k.ok("interchange", json!({"op": "export", "timeline": tall, "path": file, "format": format}));
            let there: Vec<Id> = k.app.project().sequences.keys().copied().collect();
            k.ok("interchange", json!({"op": "import", "path": file}));
            let new = *k.app.project().sequences.keys().find(|i| !there.contains(i)).unwrap();
            let said = o["warnings"].to_string();
            // (no other application stretches)
            let told = said.contains("stretched scaling");
            assert_eq!(told, s == "stretch" && format != "otio", "{format} {s}: {said}");
            if told {
                continue;
            }
            is(&k, &format!("timeline:{new}"), s, &format!("{format}: {s}"));
        }
    }
}
/// clip-scaling, core-project-settings: how pictures of another shape are scaled and what is to be known is said for the project, and new timelines begin with it,
/// however they are made; those that are there stay, and each can have its own. Clips that say it themselves stay as they are.
#[test]
fn new_timelines_begin_with_what_the_project_says() {
    let (k, tall, _, clip) = kit("tl-project");
    let m = format!("media:{}", k.app.project().active().unwrap().clip(clip[5..].parse().unwrap()).unwrap().media);
    let get = |t: &str| k.ok("timeline", json!({"op": "settings", "timeline": t}));
    let before = picture(&k, &tall).px;
    let mut made = vec![];
    for (n, s) in ["stretch", "none", "fill", "fit"].into_iter().enumerate() {
        // by either of the two ways to say it
        let steps = k.app.engine.doc.position().0;
        if n % 2 == 0 {
            let o = k.ok("project_settings", json!({"op": "set", "values": {"scaling": s, "notes": format!("day {n}")}}));
            let _ = o;
        } else {
            k.ok("param_set", json!({"target": "project", "values": {"scaling": s, "note": format!("day {n}")}}));
        }
        assert_eq!(k.app.engine.doc.position().0, steps + 1);
        let o = k.ok("project_settings", json!({"op": "get"}));
        assert_eq!((o["scaling"].clone(), o["notes"].clone()), (json!(s), json!(format!("day {n}"))));
        let t = k.ok("timeline", json!({"op": "create", "name": s, "rate": "25", "size": [72, 128]}))["timeline"].as_str().unwrap().to_string();
        k.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}));
        is(&k, &t, s, s);
        let o = get(&t);
        assert_eq!((o["settings"]["scaling"].clone(), o["settings"]["note"].clone(), o["own"].as_array().unwrap().iter().any(|x| x == "scaling" || x == "note")), (json!(s), json!(format!("day {n}")), false), "{o}");
        made.push((t, s, n));
        // the others are as they were
        for (t, s, n) in &made {
            assert_eq!((get(t)["settings"]["scaling"].clone(), get(t)["settings"]["note"].clone()), (json!(s), json!(format!("day {n}"))));
            is(&k, t, s, "later");
        }
        assert!(picture(&k, &tall).px == before);
    }
    // a clip that says it, and a timeline that does
    k.ok("project_settings", json!({"op": "set", "values": {"scaling": "fill"}}));
    let t = k.ok("timeline", json!({"op": "create", "name": "own", "rate": "25", "size": [72, 128]}))["timeline"].as_str().unwrap().to_string();
    let c = k.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}))["video"][0].clone();
    k.ok("param_set", json!({"target": c, "values": {"fit": "stretch"}}));
    is(&k, &t, "stretch", "the clip's own");
    k.ok("param_set", json!({"target": c, "values": {"fit": null}}));
    is(&k, &t, "fill", "the project's, by its timeline");
    k.ok("timeline", json!({"op": "settings", "timeline": t, "values": {"scaling": "none", "note": "mine"}}));
    is(&k, &t, "none", "the timeline's own");
    assert!(get(&t)["own"].as_array().unwrap().iter().filter(|x| *x == "scaling" || *x == "note").count() == 2);
    k.ok("timeline", json!({"op": "settings", "timeline": t, "values": {"scaling": null, "note": null}}));
    is(&k, &t, "fill", "nothing of its own");
    assert_eq!(get(&t)["settings"]["note"], json!("day 3"));
    // made from media, and for a first clip
    k.ok("project_settings", json!({"op": "set", "values": {"scaling": "stretch", "notes": "last"}}));
    let t = k.ok("timeline", json!({"op": "from_media", "media": [m], "name": "From"}))["timeline"].clone();
    assert_eq!((get(t.as_str().unwrap())["settings"]["scaling"].clone(), get(t.as_str().unwrap())["settings"]["note"].clone()), (json!("stretch"), json!("last")));
    // a copy is a copy
    let d = k.ok("timeline", json!({"op": "duplicate", "timeline": made[1].0}))["timeline"].clone();
    assert_eq!((get(d.as_str().unwrap())["settings"]["scaling"].clone(), get(d.as_str().unwrap())["settings"]["note"].clone()), (json!("none"), json!("day 1")));
    // in the file, and in the words of what changed
    let path = k.dir.join("s.pounce");
    k.ok("project", json!({"op": "save_as", "path": path}));
    let again = pn_commands::App::new(Engine::new());
    let call = |tool: &str, a: Value| again.call(&pn_commands::Ctx::none(), tool, a).unwrap().json;
    call("project", json!({"op": "open", "path": path}));
    let o = call("project_settings", json!({"op": "get"}));
    assert_eq!((o["scaling"].clone(), o["notes"].clone()), (json!("stretch"), json!("last")));
    assert_eq!(call("timeline", json!({"op": "settings", "timeline": made[0].0}))["settings"]["note"], json!("day 0"));
    // settings that are kept for new projects have it
    for v in [json!("zoom"), json!(7), json!(true), json!(null)] {
        let was = k.app.project();
        assert!(k.no("project_settings", json!({"op": "set", "values": {"scaling": v}})).contains("fit, fill, stretch, none"), "{v}");
        assert!(*k.app.project() == *was);
    }
}
/// edit-sequence: a timeline is made with what it is to have, its first timecode among it, as one step; what cannot be is refused and nothing is made.
#[test]
fn timelines_are_made_with_their_settings() {
    let (k, _, _, _) = kit("tl-create");
    let first = |n: &str| k.ok("timeline_get", json!({"timeline": n, "format": "full"}));
    let steps = k.app.engine.doc.position().0;
    let v = json!({"start_timecode": "01:00:00:00", "note": "reel 1", "scaling": "fill", "output": "pq", "loudness_lufs": -23});
    let o = k.ok("timeline", json!({"op": "create", "name": "Reel 1", "rate": "25", "size": [640, 360], "video_tracks": 3, "audio_tracks": 1, "values": v}));
    let t = o["timeline"].as_str().unwrap().to_string();
    assert_eq!(k.app.engine.doc.position().0, steps + 1, "one step");
    let q = k.app.project().seq(t[9..].parse().unwrap()).cloned().unwrap();
    assert_eq!((q.name.as_str(), q.rate, q.width, q.height, q.video.len(), q.audio.len()), ("Reel 1", FrameRate::new(25, 1), 640, 360, 3, 1));
    assert_eq!((q.start_tc, q.notes.as_str(), q.scaling, q.output.as_str(), q.loudness), (Time::SECOND * 3600, "reel 1", 1, "pq", Some(-23.0)));
    let s = k.ok("timeline", json!({"op": "settings", "timeline": t}));
    for (id, x) in v.as_object().unwrap() {
        assert_eq!(s["settings"][id], *x, "{id}");
    }
    assert!(first(&t).to_string().contains("01:00:00:00"), "{}", first(&t));
    // drop frame by its separators, at the rate it is made with; also when that one is among the values
    for (rate, values, tc, drop) in [
        (json!("29.97"), json!({"start_timecode": "01:00:00;00"}), "01:00:00;00", true),
        (json!("29.97"), json!({"start_timecode": "10:00:00;00", "drop_frame": true}), "10:00:00;00", true),
        (json!("29.97"), json!({"drop_frame": false, "start_timecode": "00:59:30:00"}), "00:59:30:00", false),
        (json!("60"), json!({"start_timecode": "00:00:01:59"}), "00:00:01:59", false),
        (Value::Null, json!({"start_timecode": "01:00:00:47", "rate": "48"}), "01:00:00:47", false),
    ] {
        let mut a = json!({"op": "create", "name": "tc", "size": [64, 36], "values": values});
        if !rate.is_null() {
            a["rate"] = rate
        }
        let t = k.ok("timeline", a)["timeline"].as_str().unwrap().to_string();
        let q = k.app.project().seq(t[9..].parse().unwrap()).cloned().unwrap();
        assert_eq!((q.rate.timecode(q.rate.to_frame(q.start_tc), q.drop_frame).as_str(), q.drop_frame), (tc, drop), "{values}");
    }
    // nothing by halves
    let was = k.app.project();
    for (a, says) in [
        (json!({"values": {"start_timecode": "25:99:00:00"}}), "start_timecode"),
        (json!({"values": {"name": "x"}}), "unknown setting 'name'"),
        (json!({"values": {"scaling": "zoom"}}), "scaling"),
        (json!({"values": 7}), "expected object"),
        (json!({"rate": "25", "values": {"rate": "24"}}), "given twice"),
        (json!({"values": {"drop_frame": true}, "rate": "25"}), "drop frame needs"),
    ] {
        let mut a = a;
        (a["op"], a["name"]) = (json!("create"), json!("bad"));
        let e = k.no("timeline", a.clone());
        assert!(e.contains(says), "{a}: {e}");
    }
    k.ok("timeline", json!({"op": "create", "name": "later", "values": {"start_timecode": "01:00:00:00"}, "dry_run": true}));
    assert!(*k.app.project() == *was, "refused or rehearsed, nothing is made");
    k.ok("history", json!({"op": "undo"}));
}
/// edit-sequence: without a rate and a size a timeline takes those of the first picture that comes to it, as its file was read: by `from_media`, and by the first
/// clip that is placed on one that nobody gave a rate; a still says the size only.
#[test]
fn a_timeline_is_as_the_file_of_its_first_clip() {
    let files = [
        ("match-ntsc.mov", "30000/1001", "320x180", "30000/1001", [320u32, 180]),
        ("match-film.mov", "24000/1001", "200x400", "24000/1001", [200, 400]),
        ("match-50.mov", "50", "180x100", "50", [180, 100]),
    ];
    for (name, r, size, rate, wh) in files {
        let Some(f) = fixture(name, &["-f", "lavfi", "-i", &format!("color=gray:s={size}:r={r}:d=1"), "-c:v", "prores_ks"]) else { return println!("skipped: no ffmpeg") };
        let k = empty("tl-match");
        k.ok("project", json!({"op": "new", "name": "M", "discard": true, "rate": "30", "size": [1000, 600]}));
        // nobody has chosen: the settings of the project are no choice
        let mut p = (*k.app.project()).clone();
        p.default_chosen = false;
        k.app.engine.doc.reset(p);
        let auto = k.ok("timeline", json!({"op": "create", "name": "before"}))["timeline"].clone();
        let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        let info = k.app.project().media[&m[6..].parse::<Id>().unwrap()].info.clone();
        assert_eq!((info.video[0].rate.to_string(), info.video[0].width, info.video[0].height), (FrameRate::parse(rate).unwrap().to_string(), wh[0], wh[1]), "{name}: what was read");
        let is = |t: &Value, how: &str| {
            let q = k.app.project().seq(t.as_str().unwrap()[9..].parse().unwrap()).cloned().unwrap();
            assert_eq!((q.rate, q.width, q.height), (info.video[0].rate, wh[0], wh[1]), "{name}: {how}");
        };
        is(&k.ok("timeline", json!({"op": "from_media", "media": [m], "name": "a"}))["timeline"], "from_media");
        // one that nobody gave a rate: before something is placed it has the project's
        let q = k.app.project().seq(auto.as_str().unwrap()[9..].parse().unwrap()).cloned().unwrap();
        assert_eq!((q.rate, q.width, q.height, q.auto), (FrameRate::new(30, 1), 1000, 600, true));
        k.ok("place", json!({"source": m, "mode": "append", "timeline": auto}));
        is(&auto, "the first clip that is placed");
        // one that somebody gave one keeps it
        let t = k.ok("timeline", json!({"op": "create", "name": "c", "rate": "25", "size": [64, 36]}))["timeline"].clone();
        k.ok("place", json!({"source": m, "mode": "append", "timeline": t}));
        let q = k.app.project().seq(t.as_str().unwrap()[9..].parse().unwrap()).cloned().unwrap();
        assert_eq!((q.rate, q.width, q.height), (FrameRate::new(25, 1), 64, 36), "{name}");
        // a still before it: the movie says the rate
        let still = k.dir.join("plate.png");
        std::fs::write(&still, pn_media::encode_image(&pn_media::Image { w: 90, h: 50, px: vec![[0.5; 4]; 90 * 50], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        let s = k.ok("media_import", json!({"paths": [still]}))["imported"][0]["id"].clone();
        is(&k.ok("timeline", json!({"op": "from_media", "media": [s, m], "name": "d"}))["timeline"], "a still and the movie");
        let t = k.ok("timeline", json!({"op": "from_media", "media": [s], "name": "e"}))["timeline"].clone();
        let q = k.app.project().seq(t.as_str().unwrap()[9..].parse().unwrap()).cloned().unwrap();
        assert_eq!((q.width, q.height, q.rate), (90, 50, k.app.project().default_rate), "a still has a size only");
    }
}
/// edit-append: where a track would have to be made and new_tracks is false nothing is placed, and it says which; without it the track is made. What is there is
/// used either way, picture and sound linked.
#[test]
fn tracks_are_made_only_if_allowed() {
    let k = empty("tl-tracks");
    k.ok("project", json!({"op": "new", "name": "T", "rate": "25", "size": [64, 36], "discard": true}));
    let tone = k.dir.join("tone.wav");
    pn_media::write_wav(&tone, 48000, 2, 16, &vec![0.1; 96_000]).unwrap();
    let still = k.dir.join("plate.png");
    std::fs::write(&still, pn_media::encode_image(&pn_media::Image { w: 64, h: 36, px: vec![[0.5; 4]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let o = k.ok("media_import", json!({"paths": [still, tone]}));
    let (p, a) = (o["imported"][0]["id"].clone(), o["imported"][1]["id"].clone());
    let tracks = |t: &Value| { let q = k.app.project().seq(t.as_str().unwrap()[9..].parse().unwrap()).cloned().unwrap(); (q.video.len(), q.audio.len(), q.tracks().map(|x| x.clips.len()).sum::<usize>()) };
    for (v, n, src, makes) in [(0, 1, &p, "V1"), (1, 0, &a, "A1")] {
        let t = k.ok("timeline", json!({"op": "create", "name": "x", "video_tracks": v, "audio_tracks": n}))["timeline"].clone();
        let was = k.app.project();
        for mode in ["append", "insert", "overwrite"] {
            let mut c = json!({"source": {"media": src, "duration": "1s"}, "mode": mode, "timeline": t, "new_tracks": false});
            if mode != "append" {
                c["at"] = json!("0")
            }
            let e = k.no("place", c);
            assert!(e.contains(&format!("{makes} would have to be made")) && e.contains("new_tracks"), "{mode}: {e}");
        }
        assert!(*k.app.project() == *was, "nothing is done");
        k.ok("place", json!({"source": {"media": src, "duration": "1s"}, "timeline": t}));
        assert_eq!(tracks(&t), (1, 1, 1), "made");
        // it is there now
        k.ok("place", json!({"source": {"media": src, "duration": "1s"}, "timeline": t, "new_tracks": false}));
        assert_eq!(tracks(&t), (1, 1, 2));
    }
    // over what lies there: another track above
    let t = k.ok("timeline", json!({"op": "create", "name": "y", "video_tracks": 1, "audio_tracks": 1}))["timeline"].clone();
    k.ok("place", json!({"source": {"media": p, "duration": "2s"}, "timeline": t}));
    let e = k.no("place", json!({"source": {"media": p, "duration": "1s"}, "mode": "on_top", "at": "0", "timeline": t, "new_tracks": false}));
    assert!(e.contains("V2 would have to be made"), "{e}");
    k.ok("place", json!({"source": {"media": p, "duration": "1s"}, "mode": "on_top", "at": "0", "timeline": t, "new_tracks": true}));
    assert_eq!(tracks(&t), (2, 1, 2));
}
/// core-project-settings: what the meters aim at is set for the project, is in its file and is read back; what cannot be is refused.
#[test]
fn what_the_meters_aim_at_is_read_back() {
    let (k, _, _, _) = kit("tl-monitoring");
    let get = || k.ok("project_settings", json!({"op": "get"}))["monitoring"].clone();
    assert_eq!(get(), json!({"loudness_lufs": -14.0, "true_peak": -1.0}));
    for (lufs, peak) in [(-23.0, -1.0), (-16.0, -3.0), (-27.5, -2.0)] {
        k.ok("project_settings", json!({"op": "set", "values": {"monitoring": {"loudness_lufs": lufs, "true_peak": peak}}}));
        assert_eq!(get(), json!({"loudness_lufs": lufs, "true_peak": peak}));
        let path = k.dir.join("m.pounce");
        k.ok("project", json!({"op": "save_as", "path": path, "overwrite": true}));
        let again = pn_commands::App::new(Engine::new());
        let call = |tool: &str, a: Value| again.call(&pn_commands::Ctx::none(), tool, a).unwrap().json;
        call("project", json!({"op": "open", "path": path}));
        assert_eq!(call("project_settings", json!({"op": "get"}))["monitoring"], json!({"loudness_lufs": lufs, "true_peak": peak}), "in the file");
        // a new timeline aims at it
        let t = call("timeline", json!({"op": "create", "name": "n"}))["timeline"].clone();
        let o = call("timeline", json!({"op": "settings", "timeline": t}));
        assert_eq!((o["settings"]["loudness_lufs"].as_f64(), o["settings"]["true_peak"].as_f64()), (Some(lufs), Some(peak)));
    }
    let was = k.app.project();
    // what cannot be is refused with what can be, not brought there
    for (k_, v) in [("loudness_lufs", json!(-99.0)), ("loudness_lufs", json!("-99 LUFS")), ("loudness_lufs", json!(3)), ("true_peak", json!(9.0)), ("true_peak", json!(-70))] {
        let range = { let d = schemas::job().def(k_).unwrap(); (d.min, d.max) };
        let e = k.no("project_settings", json!({"op": "set", "values": {"notes": "with it", "monitoring": {k_: v}}}));
        assert!(e.contains(k_) && e.contains(&range.0.to_string()) && e.contains(&range.1.to_string()) && e.contains(v.to_string().trim_matches('"')), "{v}: {e}");
        assert!(*k.app.project() == *was, "{v} left something behind");
    }
    let get_of = get();
    assert_eq!(get_of, json!({"loudness_lufs": -27.5, "true_peak": -2.0}));
    for v in [json!({"loudness_lufs": "loud"}), json!({"volume": 1}), json!(7)] {
        k.no("project_settings", json!({"op": "set", "values": {"monitoring": v}}));
        assert!(*k.app.project() == *was, "{v}");
    }
}
