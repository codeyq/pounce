//! Sentences of definitions that had no assertion : pictures of frames, changes while several edit, rehearsals that meet a conflict,
//! a new project.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::playback::ViewSettings;
use pn_media::Image;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

fn run(app: &App, actor: &str, tool: &str, a: Value) -> Result<pn_commands::Out> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a))
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, "agent:t", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn no(app: &App, actor: &str, tool: &str, a: Value) -> String {
    match run(app, actor, tool, a.clone()) {
        Err(e) => format!("{e:#}"),
        Ok(o) => panic!("{tool} {a}: accepted: {}", o.json),
    }
}
/// Bars, then a field of one colour, 2 s each, 25 fps, 640 x 360; the first one is graded dark.
fn film() -> (Arc<App>, Vec<String>) {
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    let put = |g: &str| ok(&app, "place", json!({"source": {"kind": "generator", "generator": g, "duration": "2"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let v = vec![put("smpte_bars"), put("solid")];
    ok(&app, "grade_node", json!({"op": "add", "clip": v[0]}));
    ok(&app, "param_set", json!({"target": format!("node:{}/1", v[0].trim_start_matches("clip:")), "values": {"exposure": -2}}));
    (app, v)
}
fn scratch(n: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pn-sa-core-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
/// The picture of an answer, read from its file.
fn picture(o: &pn_commands::Out, d: &std::path::Path, ext: &str) -> Image {
    let f = d.join(format!("p.{ext}"));
    std::fs::write(&f, &o.images[0].bytes).unwrap();
    pn_media::load_image(&f).unwrap()
}
fn differ(a: &Image, b: &Image, by: f32) -> f64 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let off = a.px.iter().zip(&b.px).filter(|(x, y)| (0..3).any(|i| (x[i].clamp(0.0, 1.0) - y[i].clamp(0.0, 1.0)).abs() > by)).count();
    off as f64 / a.px.len() as f64
}
/// Left to right at the middle of every bar of the picture, some way above its lower part.
fn bars(i: &Image, x0: u32, w: u32) -> Vec<[f32; 3]> {
    (0..7).map(|k| i.px[((i.h / 3) * i.w + x0 + (w * (2 * k + 1)) / 14) as usize]).map(|p| [p[0], p[1], p[2]]).collect()
}
// ------------------------------------------------------------------ mcp-frame
/// A frame comes as a JPEG that is one and shows the frame; a PNG where that is asked for.
#[test]
fn a_frame_is_a_jpeg_of_it() {
    let (app, v) = film();
    let d = scratch("jpeg");
    for at in ["0.5s", "3s"] {
        let j = run(&app, "agent:t", "frame_get", json!({"op": "frame", "at": [at], "width": 640})).unwrap();
        assert_eq!((j.images.len(), j.images[0].mime), (1, "image/jpeg"));
        assert!(j.images[0].bytes.starts_with(&[0xff, 0xd8, 0xff]), "the bytes of one");
        let p = run(&app, "agent:t", "frame_get", json!({"op": "frame", "at": [at], "width": 640, "format": "png"})).unwrap();
        assert_eq!(p.images[0].mime, "image/png");
        let (jpeg, png) = (picture(&j, &d, "jpg"), picture(&p, &d, "png"));
        assert_eq!((jpeg.w, jpeg.h, png.w, png.h), (640, 360, 640, 360));
        // the picture that is rendered
        let q = app.project().active().unwrap().clone();
        let r = app.engine.render_frame(&q, Time::from_secs(at.trim_end_matches('s').parse().unwrap()), &pn_render::RenderOpts::new(640, 360)).unwrap();
        assert!(differ(&png, &r, 0.01) < 0.001, "{at}: {}", differ(&png, &r, 0.01));
        // (the edges of the bars are what a JPEG rounds)
        assert!(differ(&jpeg, &r, 0.06) < 0.04, "{at}: {}", differ(&jpeg, &r, 0.06));
    }
    // and another frame is another picture
    let one = |at: &str| picture(&run(&app, "agent:t", "frame_get", json!({"op": "frame", "at": [at], "width": 640})).unwrap(), &d, "jpg");
    assert!(differ(&one("0.5s"), &one("3s"), 0.06) > 0.3, "{v:?}");
}
/// Before and after: at the left without the grade, at the right with it, each the whole frame.
#[test]
fn before_is_left_and_after_is_right() {
    let (app, v) = film();
    let d = scratch("halves");
    let get = |a: Value| picture(&run(&app, "agent:t", "frame_get", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")), &d, "png");
    let pair = get(json!({"op": "before_after", "at": ["0.5s"], "width": 1280, "format": "png"}));
    let graded = get(json!({"op": "frame", "at": ["0.5s"], "width": 640, "format": "png"}));
    let plain = get(json!({"op": "frame", "at": ["0.5s"], "width": 640, "format": "png", "bypass_grades": true}));
    let (a, b) = (bars(&plain, 0, 640), bars(&graded, 0, 640));
    let far = |a: &[[f32; 3]], b: &[[f32; 3]]| a.iter().zip(b).flat_map(|(x, y)| (0..3).map(move |i| (x[i] - y[i]).abs())).fold(0f32, f32::max);
    assert!(far(&a, &b) > 0.2, "the grade is seen: {a:?} {b:?}");
    // where the two tiles lie: side by side, with or without a gap between them
    let half = pair.w / 2;
    let (l, r) = (bars(&pair, 0, half), bars(&pair, pair.w - half, half));
    assert!(far(&l, &a) < 0.05 && far(&r, &b) < 0.05, "left {l:?}, not {a:?}; right {r:?}, not {b:?}");
    // of a node alone: without it at the left
    let node = format!("node:{}/1", v[0].trim_start_matches("clip:"));
    let pair = get(json!({"op": "before_after", "clip": v[0], "node": node, "width": 1280, "format": "png"}));
    let (l, r) = (bars(&pair, 0, pair.w / 2), bars(&pair, pair.w - pair.w / 2, pair.w / 2));
    assert!(far(&l, &a) < 0.05 && far(&r, &b) < 0.05, "left {l:?}, not {a:?}; right {r:?}, not {b:?}");
}
/// The frame that an agent sees is the picture of the viewer.
#[test]
fn a_frame_is_what_the_viewer_shows() {
    let (app, _) = film();
    let d = scratch("viewer");
    app.engine.sound.set_silent();
    let pb = &app.engine.playback;
    let seq = app.project().active_sequence;
    pb.set_sequence(seq);
    pb.set_view(ViewSettings { w: 640, h: 360, quality: pn_render::Quality::High, ..ViewSettings::default() });
    for (frame, t) in [(12i64, "0.48s"), (75, "3s")] {
        pb.seek(FrameRate::new(25, 1).from_frame(frame), false);
        let since = Instant::now();
        let view = loop {
            if let Some(f) = pb.current().filter(|f| f.frame == frame && (f.tex.width(), f.tex.height()) == (640, 360) && f.complete) {
                break pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap();
            }
            assert!(since.elapsed() < Duration::from_secs(60), "the picture never came: {:?}", pb.error());
            std::thread::sleep(Duration::from_millis(5));
        };
        let got = picture(&run(&app, "agent:t", "frame_get", json!({"op": "frame", "at": [t], "width": 640, "format": "png"})).unwrap(), &d, "png");
        // one code of eight bits
        assert!(differ(&got, &view, 1.5 / 255.0) < 0.001, "{t}: {}", differ(&got, &view, 1.5 / 255.0));
    }
}
// ------------------------------------------------------------------ mcp-events
/// Changes since a revision, while agents and a person edit at once: none is missed, none comes twice, each with who made it.
#[test]
fn no_change_is_missed_or_told_twice() {
    const EDITS: usize = 40;
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    let who = ["agent:a", "agent:b", "agent:c", "person"];
    let clips: Vec<String> = who.iter().map(|_| ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    let first = app.engine.doc.revision();
    let done = AtomicBool::new(false);
    let (seen, made) = std::thread::scope(|s| {
        let reader = s.spawn(|| {
            let mut since = first;
            let mut seen: Vec<(u64, String, String)> = vec![];
            loop {
                let last = done.load(SeqCst);
                let o = run(&app, "agent:reader", "collab", json!({"op": "changes", "since": since})).unwrap_or_else(|e| panic!("{e:#}")).json;
                assert_eq!(o["since"], json!(since));
                for c in o["changes"].as_array().unwrap() {
                    seen.push((c["rev"].as_u64().unwrap(), c["by"].as_str().unwrap().into(), c["diff"].to_string()));
                }
                since = o["rev"].as_u64().unwrap();
                if last {
                    break seen;
                }
            }
        });
        let writers: Vec<_> = who
            .iter()
            .zip(&clips)
            .map(|(w, c)| {
                let app = &app;
                s.spawn(move || {
                    (0..EDITS)
                        .map(|k| run(app, w, "param_set", json!({"target": c, "values": {"rotation": k + 1}})).unwrap_or_else(|e| panic!("{w}: {e:#}")).json["rev"].as_u64().unwrap())
                        .collect::<Vec<u64>>()
                })
            })
            .collect();
        let made: Vec<Vec<u64>> = writers.into_iter().map(|w| w.join().unwrap()).collect();
        done.store(true, SeqCst);
        (reader.join().unwrap(), made)
    });
    // every edit once, in order
    let revs: Vec<u64> = seen.iter().map(|x| x.0).collect();
    assert_eq!(revs, (first + 1..=first + (who.len() * EDITS) as u64).collect::<Vec<u64>>());
    let by: BTreeMap<u64, usize> = made.iter().enumerate().flat_map(|(k, v)| v.iter().map(move |r| (*r, k))).collect();
    for (rev, actor, diff) in &seen {
        let k = by[rev];
        assert!(actor == who[k] || who[k] == "person" && actor.contains("person"), "{rev}: {actor}, not {}", who[k]);
        assert!(diff.contains(&clips[k]) && clips.iter().enumerate().all(|(j, c)| j == k || !diff.contains(&format!("{c}\""))), "{rev}: {diff}, of {}", clips[k]);
    }
}
/// What happened, in order: edits, the playhead and renders of several at once, each once and with who did it, also for readers who wait; a kind that is
/// not asked for does not come.
#[test]
fn what_happens_is_followed() {
    const EDITS: usize = 30;
    let (app, v) = film();
    app.engine.exporter.close();
    let d = scratch("follow");
    let first = ok(&app, "collab", json!({"op": "follow"}))["last"].as_u64().unwrap();
    let done = AtomicBool::new(false);
    let who = ["agent:a", "agent:b", "person"];
    let read = |kinds: Value, wait: f64| {
        let mut after = first;
        let mut seen: Vec<Value> = vec![];
        loop {
            let last = done.load(SeqCst);
            let o = run(&app, "agent:reader", "collab", json!({"op": "follow", "after": after, "kinds": kinds, "wait": wait})).unwrap_or_else(|e| panic!("{e:#}")).json;
            assert!(o["after"] == json!(after) && o.get("missed").is_none(), "{o}");
            seen.extend(o["events"].as_array().unwrap().iter().cloned());
            after = o["last"].as_u64().unwrap();
            if last {
                return seen;
            }
        }
    };
    let (all, waited, edits, made) = std::thread::scope(|s| {
        let readers = [s.spawn(|| read(json!(["edits", "playhead", "jobs"]), 0.0)), s.spawn(|| read(json!(["edits", "playhead", "jobs"]), 0.2)), s.spawn(|| read(json!(["edits"]), 0.0))];
        let writers: Vec<_> = who
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let (app, v) = (&app, &v);
                s.spawn(move || {
                    (0..EDITS)
                        .map(|k| {
                            if i < 2 && k % 10 == 4 {
                                run(app, w, "ui_control", json!({"op": "seek", "at": format!("{}f", 3 + k + 40 * i)})).unwrap_or_else(|e| panic!("{w}: {e:#}"));
                                std::thread::sleep(Duration::from_millis(300));
                            }
                            run(app, w, "param_set", json!({"target": v[i % 2], "values": {"rotation": 1 + k + 100 * i}})).unwrap_or_else(|e| panic!("{w}: {e:#}")).json["rev"].as_u64().unwrap()
                        })
                        .collect::<Vec<u64>>()
                })
            })
            .collect();
        let made: Vec<Vec<u64>> = writers.into_iter().map(|w| w.join().unwrap()).collect();
        // a render that is queued and taken back
        let job = run(&app, "agent:a", "render", json!({"op": "add", "path": d.join("x.wav"), "settings": {"kind": "audio_only", "audio": "pcm16"}})).unwrap().json["job"].clone();
        run(&app, "agent:b", "render", json!({"op": "cancel", "job": job})).unwrap();
        done.store(true, SeqCst);
        let [a, b, c] = readers.map(|r| r.join().unwrap());
        (a, b, c, made)
    });
    // each once, in order
    for l in [&all, &waited, &edits] {
        let n: Vec<u64> = l.iter().map(|e| e["n"].as_u64().unwrap()).collect();
        assert!(n.windows(2).all(|w| w[0] < w[1]) && n.first().is_some_and(|x| *x > first), "{n:?}");
    }
    // (a hand that moves the playhead on is one event: a reader who was there between has both)
    let no = |l: &[Value], kind: &str| l.iter().filter(|e| e["kind"] == kind).cloned().collect::<Vec<_>>();
    assert_eq!(no(&all, "edits"), no(&waited, "edits"));
    assert_eq!(no(&all, "edits"), edits, "only what is asked for");
    let by: BTreeMap<u64, &str> = made.iter().enumerate().flat_map(|(i, l)| l.iter().map(move |r| (*r, i))).map(|(r, i)| (r, who[i])).collect();
    let told: Vec<(u64, String)> = edits.iter().map(|e| (e["rev"].as_u64().unwrap(), e["by"].as_str().unwrap().to_string())).collect();
    // (edits of several threads may be told in another order than they were made: each has its revision)
    let revs: Vec<u64> = told.iter().map(|t| t.0).filter(|r| by.contains_key(r)).collect();
    let once: std::collections::BTreeSet<u64> = revs.iter().copied().collect();
    assert!(revs.len() == 3 * EDITS && once.len() == revs.len(), "none is missed, none comes twice: {} of {}", once.len(), revs.len());
    for (r, w) in &told {
        assert!(by.get(r).is_none_or(|x| x == w), "{r}: {w}, not {:?}", by.get(r));
    }
    assert!(edits.iter().filter(|e| by.contains_key(&e["rev"].as_u64().unwrap())).all(|e| e["diff"].to_string().contains("clip:")), "what it changed");
    // the playhead, by who moved it
    let heads = no(&all, "playhead");
    for (i, w) in who[..2].iter().enumerate() {
        for k in [4, 14, 24] {
            let f = 3 + k + 40 * i;
            assert!(heads.iter().any(|e| e["by"] == *w && e["at"]["f"] == json!(f) && e["playing"] == false), "{w} {f}: {heads:?}");
        }
    }
    // the render
    let jobs = no(&all, "jobs");
    assert!(jobs.iter().any(|e| e["state"] == "queued" && e["by"] == "agent:a") && jobs.last().is_some_and(|e| e["state"] == "cancelled" && e["by"] == "agent:b" && e["job"].as_str().is_some_and(|j| j.starts_with("job:"))), "{jobs:?}");
    // a reader who waits has it at once, and nothing comes when nothing happens
    let last = ok(&app, "collab", json!({"op": "follow"}))["last"].clone();
    let o = std::thread::scope(|s| {
        let h = s.spawn(|| run(&app, "agent:reader", "collab", json!({"op": "follow", "after": last, "wait": 20})).unwrap().json);
        std::thread::sleep(Duration::from_millis(200));
        let t = Instant::now();
        run(&app, "agent:a", "marker", json!({"op": "add", "at": "1s"})).unwrap();
        let o = h.join().unwrap();
        assert!(t.elapsed() < Duration::from_secs(10));
        o
    });
    assert!(o["events"].as_array().is_some_and(|l| l.len() == 1 && l[0]["kind"] == "edits" && l[0]["by"] == "agent:a"), "{o}");
    let o = run(&app, "agent:reader", "collab", json!({"op": "follow", "after": o["last"], "wait": 0.2})).unwrap().json;
    assert!(o["events"] == json!([]), "{o}");
    assert!(self::no(&app, "agent:t", "collab", json!({"op": "follow", "kinds": ["mouse"]})).contains("selection"));
    // a number of another run of the program is not waited for
    let e = self::no(&app, "agent:t", "collab", json!({"op": "follow", "after": 99999, "wait": 5}));
    assert!(e.contains(&o["last"].to_string()) && pn_commands::errors::told("collab", &e)["code"] == "stale", "{e}");
}
/// Who begins to play, who stops; and what comes to its end was stopped by nobody.
#[test]
fn what_plays_and_ends_is_followed() {
    let (app, _) = film();
    let first = ok(&app, "collab", json!({"op": "follow"}))["last"].clone();
    let heads = || run(&app, "agent:reader", "collab", json!({"op": "follow", "after": first, "kinds": ["playhead"]})).unwrap().json["events"].as_array().unwrap().clone();
    let until = |n: usize| {
        let t = Instant::now();
        while heads().len() < n && t.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(50))
        }
        heads()
    };
    run(&app, "agent:a", "ui_control", json!({"op": "play"})).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    run(&app, "agent:b", "ui_control", json!({"op": "pause"})).unwrap();
    let v = until(2);
    assert!(v.len() == 2 && v[0]["playing"] == true && v[0]["by"] == "agent:a" && v[1]["playing"] == false && v[1]["by"] == "agent:b", "{v:?}");
    std::thread::sleep(Duration::from_millis(300));
    run(&app, "agent:a", "playback", json!({"op": "range", "from": "40f", "to": "45f", "loop": false})).unwrap();
    let v = until(4);
    assert!(v.len() >= 4 && v[v.len() - 2]["playing"] == true && v[v.len() - 2]["by"] == "agent:a", "{v:?}");
    let end = v.last().unwrap();
    assert!(end["playing"] == false && end["by"] == "somebody" && end["at"]["f"] == 44, "{end}");
}
// ------------------------------------------------------------------ mcp-dry-run
/// Renders that several queue and take back at once: every state of each is told once and in its order, to who asks and to who waits.
#[test]
fn renders_under_stress_are_told_once() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let mut told = 0;
    for round in 0..8 {
        let dir = scratch(&format!("jobs-{round}"));
        let app = App::new(Engine::new());
        // nothing is rendered: what is queued waits
        app.engine.exporter.close();
        ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
        ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
        let first = ok(&app, "collab", json!({"op": "follow"}))["last"].as_u64().unwrap();
        let done = AtomicBool::new(false);
        let seen: Vec<Vec<Value>> = std::thread::scope(|s| {
            let reader = |wait: f64| {
                let (app, done) = (&app, &done);
                s.spawn(move || {
                    let (mut after, mut v) = (first, vec![]);
                    loop {
                        let last = done.load(SeqCst);
                        let o = run(app, "agent:reader", "collab", json!({"op": "follow", "after": after, "kinds": ["jobs"], "wait": wait})).unwrap().json;
                        v.extend(o["events"].as_array().unwrap().iter().cloned());
                        after = o["last"].as_u64().unwrap();
                        if last {
                            return v;
                        }
                    }
                })
            };
            let readers = [reader(0.0), reader(0.05), reader(0.0)];
            let writers: Vec<_> = (0..4)
                .map(|w| {
                    let (app, dir) = (&app, &dir);
                    s.spawn(move || {
                        for k in 0..10 {
                            let job = run(app, "agent:a", "render", json!({"op": "add", "path": dir.join(format!("x{w}-{k}.wav")), "settings": {"kind": "audio_only", "audio": "pcm16"}})).unwrap().json["job"].clone();
                            run(app, "agent:b", "render", json!({"op": "cancel", "job": job})).unwrap();
                        }
                    })
                })
                .collect();
            writers.into_iter().for_each(|w| w.join().unwrap());
            done.store(true, SeqCst);
            readers.into_iter().map(|r| r.join().unwrap()).collect()
        });
        for v in &seen {
            let mut of: std::collections::BTreeMap<String, Vec<String>> = Default::default();
            v.iter().for_each(|e| of.entry(e["job"].to_string()).or_default().push(e["state"].as_str().unwrap().into()));
            assert_eq!(of.len(), 40, "every job");
            for (job, states) in &of {
                // a reader may come when it is taken back already
                assert!([vec!["queued", "cancelled"], vec!["cancelled"]].iter().any(|w| w == states), "{job}: {states:?}");
                told += 1;
            }
            // numbers only grow
            assert!(v.windows(2).all(|w| w[0]["n"].as_u64() < w[1]["n"].as_u64()));
        }
        // all of them were told the same
        assert!(seen.windows(2).all(|w| w[0] == w[1]), "round {round}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert_eq!(told, 8 * 3 * 40);
}
/// A rehearsal says what would stand in its way: that it is based on an older state, that somebody reserved what it changes. Nothing is changed.
#[test]
fn a_rehearsal_names_conflicts() {
    let (app, v) = film();
    let rev = app.engine.doc.revision();
    run(&app, "agent:b", "param_set", json!({"target": v[1], "values": {"rotation": 5}})).unwrap();
    let (p, now) = (app.project(), app.engine.doc.revision());
    let set = |target: &str, rev: Option<u64>, dry: bool| {
        let mut a = json!({"target": target, "values": {"rotation": 9}, "dry_run": dry});
        if let Some(r) = rev {
            a["expect_rev"] = json!(r)
        }
        a
    };
    for dry in [true, false] {
        let e = no(&app, "agent:a", "param_set", set(&v[0], Some(rev), dry));
        assert!(e.contains(&rev.to_string()) && e.contains(&now.to_string()), "{dry}: {e}");
        let e = no(&app, "agent:a", "batch", json!({"ops": [{"tool": "param_set", "args": set(&v[0], None, false)}], "expect_rev": rev, "dry_run": dry}));
        assert!(e.contains(&rev.to_string()), "{dry}: {e}");
    }
    run(&app, "agent:b", "collab", json!({"op": "lease", "objects": [v[0]], "note": "grading"})).unwrap();
    let mut said = vec![];
    for dry in [true, false] {
        for (tool, a) in [
            ("param_set", set(&v[0], None, dry)),
            ("edit", json!({"op": "delete", "clips": [v[0]], "dry_run": dry})),
            ("batch", json!({"ops": [{"tool": "param_set", "args": set(&v[0], None, false)}], "dry_run": dry})),
        ] {
            let e = no(&app, "agent:a", tool, a);
            assert!(e.contains(&v[0]) && e.contains("reserved by agent:b") && e.contains("grading"), "{tool} {dry}: {e}");
            said.push(e.split(" for ").next().unwrap().to_string());
        }
    }
    assert_eq!(said[..3], said[3..], "the rehearsal says what the call says");
    // what nobody reserved is rehearsed
    let o = run(&app, "agent:a", "param_set", set(&v[1], Some(now), true)).unwrap().json;
    assert_eq!(o["dry_run"], true);
    assert!(app.project() == p && app.engine.doc.revision() == now);
}
// ------------------------------------------------------------------ core-project-lifecycle
/// A new project is empty: nothing of the one before is in it, neither what it holds nor what waits in its queue.
#[test]
fn a_new_project_has_nothing_of_the_old_one() {
    for who in ["person", "agent:t"] {
        let (app, v) = film();
        app.engine.exporter.close();
        let d = scratch("new");
        let still = d.join("a.png");
        pn_media::save_image(&still, &Image { w: 64, h: 36, px: vec![[0.4, 0.5, 0.6, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        ok(&app, "media_import", json!({"paths": [still]}));
        ok(&app, "media_set", json!({"op": "bin_create", "name": "Day 1"}));
        ok(&app, "still", json!({"op": "grab", "clip": v[0]}));
        ok(&app, "grade_group", json!({"op": "add", "name": "Night", "clips": [v[0]]}));
        ok(&app, "param_set", json!({"target": "project", "values": {"notes": "of the old one"}}));
        ok(&app, "render", json!({"op": "add", "path": d.join("out.wav"), "start": false, "settings": {"kind": "audio_only", "audio": "pcm16"}}));
        ok(&app, "snapshot", json!({"op": "add", "name": "before"}));
        let old = app.project();
        assert!(old.media.len() == 1 && old.sequences.len() == 1 && old.bins.len() == 1 && old.stills.len() == 1 && old.groups.len() == 1 && old.queue.len() == 1 && old.snapshots.len() == 1 && !old.notes.is_empty());
        assert!(ok(&app, "job", json!({"op": "list"}))["jobs"].as_array().is_some_and(|l| l.len() == 1));
        run(&app, who, "project", json!({"op": "new", "name": "Fresh", "discard": true})).unwrap_or_else(|e| panic!("{who}: {e:#}"));
        let p = app.project();
        // its name, who it is and the next id: everything else is as delivered (the colours as of every new project)
        let want = Project { name: p.name.clone(), uuid: p.uuid.clone(), next_id: p.next_id, color: ColorSettings::for_new(), ..Project::default() };
        assert!(*p == want, "{who}: {}", serde_json::to_string(&*p).unwrap());
        assert!(p.name == "Fresh" && p.uuid != old.uuid);
        let o = ok(&app, "job", json!({"op": "list"}));
        assert!(o["jobs"].as_array().is_some_and(Vec::is_empty), "{who}: {o}");
        for (tool, a, key) in [("media_get", json!({}), "items"), ("snapshot", json!({"op": "list"}), "snapshots")] {
            let o = ok(&app, tool, a);
            assert!(o[key].as_array().is_some_and(Vec::is_empty), "{who} {tool}: {o}");
        }
        assert!(!app.engine.doc.can_undo(), "{who}: nothing to go back to");
    }
}
// ------------------------------------------------------------------ mcp-errors, core-project-lifecycle
/// Situations with the code that they have to have, whatever the words are: a file that is missing, a lock, a reservation, an older revision.
#[test]
fn a_refusal_is_typed() {
    let (app, v) = film();
    let d = scratch("typed");
    let code = |tool: &str, e: &str| pn_commands::errors::told(tool, e);
    let mut bad = vec![];
    let mut is = |want: &str, field: Option<&str>, tool: &str, a: Value| {
        let e = no(&app, "agent:a", tool, a.clone());
        let o = code(tool, &e);
        if o["code"] != want || field.is_some_and(|f| o["field"] != f) {
            bad.push(format!("{tool} {a}: {o}"))
        }
    };
    // (core-project-lifecycle: a missing file returns a typed error)
    for a in [json!({"op": "open", "path": d.join("not there.pounce")}), json!({"op": "open", "path": d.join("not there.pounce"), "discard": true})] {
        is("file", None, "project", a);
    }
    is("missing_argument", Some("path"), "project", json!({"op": "open"}));
    is("not_found", None, "edit", json!({"op": "delete", "clips": ["clip:99999"]}));
    is("empty", Some("clips"), "edit", json!({"op": "delete", "clips": []}));
    is("unknown_argument", None, "edit", json!({"op": "delete", "clips": [v[0]], "sharp": 1}));
    is("invalid_value", Some("op"), "edit", json!({"op": "explode"}));
    is("out_of_range", None, "param_set", json!({"target": v[0], "values": {"opacity": 4000}, "at": "900s"}));
    is("stale", None, "param_set", json!({"target": v[0], "values": {"opacity": 40}, "expect_rev": 1}));
    is("needs_window", None, "ui_snapshot", json!({"kind": "tree"}));
    is("unknown_tool", None, "command_run", json!({"id": "no_such_tool"}));
    is("not_found", None, "fx", json!({"op": "remove", "fxs": ["fx:777"]}));
    ok(&app, "track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    is("locked", None, "edit", json!({"op": "delete", "clips": [v[0]]}));
    ok(&app, "track", json!({"op": "set", "track": "V1", "values": {"locked": false}}));
    run(&app, "agent:b", "collab", json!({"op": "lease", "objects": [v[0]]})).unwrap();
    is("reserved", None, "edit", json!({"op": "delete", "clips": [v[0]]}));
    std::fs::write(d.join("there.png"), b"x").unwrap();
    is("exists", None, "frame_save", json!({"op": "frame", "at": ["1s"], "path": d.join("there.png")}));
    assert!(bad.is_empty(), "{bad:#?}");
    // of a batch it is that of the operation, and the tool is named
    let e = no(&app, "agent:a", "batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1s"}}, {"tool": "fx", "args": {"op": "remove", "fxs": ["fx:777"]}}]}));
    let o = code("batch", &e);
    assert_eq!((o["code"].as_str(), o["tool"].as_str()), (Some("not_found"), Some("fx")), "{o}");
    // all codes can be read, in both languages
    let l = ok(&app, "schema_get", json!({"kind": "errors"}));
    assert!(l["errors"].as_array().is_some_and(|l| l.len() == pn_commands::errors::CODES.len() && l.iter().all(|c| ["code", "en", "zh", "hint", "hint_zh"].iter().all(|k| c[k].as_str().is_some_and(|x| !x.is_empty())))), "{l}");
}
// ------------------------------------------------------------------ mcp-frame: crop, space, node, overlays
/// A part of a frame is that part of the whole, as wide as was asked for; what is no part is refused.
#[test]
fn a_crop_is_that_part_of_the_frame() {
    let (app, _) = film();
    let d = scratch("crop");
    let get = |a: Value| run(&app, "agent:t", "frame_get", a);
    let whole = picture(&get(json!({"op": "frame", "at": ["0.5s"], "width": 640, "format": "png"})).unwrap(), &d, "png");
    for (c, size) in [([0.5, 0.0, 0.5, 1.0], (320, 360)), ([0.25, 0.25, 0.5, 0.5], (320, 180)), ([0.0, 0.5, 1.0, 0.5], (640, 180))] {
        let o = get(json!({"op": "frame", "at": ["0.5s"], "width": size.0, "format": "png", "crop": c})).unwrap();
        let part = picture(&o, &d, "png");
        assert_eq!(((part.w, part.h), o.json["size"].clone(), o.json["crop"].clone()), (size, json!([size.0, size.1]), json!(c)));
        let (x0, y0) = ((c[0] * 640.0) as u32, (c[1] * 360.0) as u32);
        let far = (0..part.h).flat_map(|y| (0..part.w).map(move |x| (x, y))).filter(|(x, y)| {
            let (a, b) = (part.px[(y * part.w + x) as usize], whole.px[((y + y0) * 640 + x + x0) as usize]);
            (0..3).any(|i| (a[i] - b[i]).abs() > 1.5 / 255.0)
        });
        assert!(far.count() * 500 < part.px.len(), "{c:?}");
    }
    // (never more points than the timeline has: nothing is made up)
    let o = picture(&get(json!({"op": "frame", "at": ["0.5s"], "width": 640, "crop": [0.0, 0.0, 0.5, 0.5], "format": "png"})).unwrap(), &d, "png");
    assert_eq!((o.w, o.h), (320, 180));
    // the same file
    let f = d.join("part.png");
    ok(&app, "frame_save", json!({"op": "frame", "at": ["0.5s"], "path": f, "crop": [0.5, 0, 0.5, 1]}));
    let f = pn_media::load_image(&f).unwrap();
    assert_eq!((f.w, f.h), (320, 360));
    for c in [json!([0.5, 0, 0.6, 1]), json!([0, 0, 0, 1]), json!([0, 0, 1]), json!([0, 0, -1, 1]), json!([]), json!("left")] {
        let e = no(&app, "agent:t", "frame_get", json!({"op": "frame", "at": ["0.5s"], "crop": c}));
        assert!(e.contains("crop"), "{c}: {e}");
    }
    for a in [json!({"op": "grid", "at": ["0.5s", "3s"], "crop": [0, 0, 1, 1]}), json!({"op": "frame", "at": ["0.5s", "3s"], "crop": [0, 0, 1, 1]})] {
        assert!(no(&app, "agent:t", "frame_get", a).contains("crop"));
    }
}
/// The picture in another space is the same picture in its code values.
#[test]
fn a_frame_is_had_in_another_space() {
    let (app, _) = film();
    let d = scratch("space");
    let get = |space: Option<&str>| {
        let mut a = json!({"op": "frame", "at": ["0.5s"], "width": 640, "format": "png"});
        if let Some(s) = space {
            a["space"] = json!(s)
        }
        run(&app, "agent:t", "frame_get", a).unwrap()
    };
    let own = get(None);
    let spaces: Vec<&str> = pn_color::spaces().into_iter().filter(|s| s.cat == pn_color::Category::Display).map(|s| s.id).collect();
    assert!(spaces.len() > 4, "{spaces:?}");
    let q = app.project().active().unwrap().clone();
    let mut differ_from_own = 0;
    for s in spaces {
        let o = get(Some(s));
        assert_eq!(o.json["space"], json!(s), "{}", o.json);
        let want = app.engine.render_frame(&q, Time::from_secs(0.5), &pn_render::RenderOpts { output: Some(s.into()), ..pn_render::RenderOpts::new(640, 360) }).unwrap();
        // (a PNG of eight bits)
        let p = picture(&o, &d, "png");
        assert!(differ(&p, &want, 2.5 / 255.0) < 0.002, "{s}: {}", differ(&p, &want, 2.5 / 255.0));
        differ_from_own += (differ(&p, &picture(&own, &d, "png"), 0.02) > 0.1) as usize;
    }
    assert!(differ_from_own >= 2, "other spaces are other code values: {differ_from_own}");
    let e = no(&app, "agent:t", "frame_get", json!({"op": "frame", "space": "p3-d56"}));
    assert!(e.contains("Did you mean"), "{e}");
    assert!(no(&app, "agent:t", "frame_get", json!({"op": "frame", "space": "nlog"})).contains("display"));
}
/// The picture as it comes out of a node: what is behind the node is not in it, what is before it is.
#[test]
fn a_frame_is_had_at_a_node() {
    let (app, v) = film();
    let d = scratch("node");
    let id = v[0].trim_start_matches("clip:").to_string();
    ok(&app, "grade_node", json!({"op": "add", "clip": v[0]}));
    let nodes: Vec<u64> = app.project().active().unwrap().video[0].clips[0].grade.as_ref().unwrap().nodes.iter().map(|n| n.id).collect();
    assert_eq!(nodes.len(), 3, "{nodes:?}");
    // (a chain: dark, red, and no colour at all)
    ok(&app, "param_set", json!({"target": format!("node:{id}/2"), "values": {"gain": [1.6, 1, 1, 1]}}));
    ok(&app, "param_set", json!({"target": format!("node:{id}/3"), "values": {"saturation": -100}}));
    let get = |a: Value| picture(&run(&app, "agent:t", "frame_get", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")), &d, "png");
    let at = |n: usize| get(json!({"op": "frame", "at": ["0.5s"], "width": 640, "format": "png", "node": format!("node:{id}/{n}")}));
    let full = get(json!({"op": "frame", "at": ["0.5s"], "width": 640, "format": "png"}));
    // without what is behind it
    let rev = app.engine.doc.revision();
    for n in 1..=3 {
        for k in 1..=3 {
            ok(&app, "param_set", json!({"target": format!("node:{id}/{k}"), "values": {"enabled": k <= n}}));
        }
        let want = get(json!({"op": "frame", "at": ["0.5s"], "width": 640, "format": "png"}));
        for k in 1..=3 {
            ok(&app, "param_set", json!({"target": format!("node:{id}/{k}"), "values": {"enabled": true}}));
        }
        let got = at(n);
        assert!(differ(&got, &want, 2.0 / 255.0) < 0.002, "node {n}: {}", differ(&got, &want, 2.0 / 255.0));
    }
    assert!(app.engine.doc.revision() > rev);
    assert!(differ(&at(1), &at(2), 0.02) > 0.1 && differ(&at(2), &at(3), 0.02) > 0.1 && differ(&at(3), &full, 2.0 / 255.0) < 0.002);
    let (p, rev) = (app.project(), app.engine.doc.revision());
    at(1);
    assert!(app.project() == p && app.engine.doc.revision() == rev, "only looked at");
    assert!(no(&app, "agent:t", "frame_get", json!({"op": "frame", "at": ["0.5s"], "node": format!("node:{id}/999")})).contains("999"));
}
/// Guides lie where they belong, over the picture and nowhere else; the timecode is that of the frame.
#[test]
fn overlays_lie_on_the_frame() {
    let (app, _) = film();
    let d = scratch("overlays");
    let get = |o: Value, at: &str| picture(&run(&app, "agent:t", "frame_get", json!({"op": "frame", "at": [at], "width": 640, "format": "png", "overlays": o})).unwrap(), &d, "png");
    let plain = picture(&run(&app, "agent:t", "frame_get", json!({"op": "frame", "at": ["3s"], "width": 640, "format": "png"})).unwrap(), &d, "png");
    let changed = |i: &Image| -> Vec<(u32, u32)> { (0..i.h).flat_map(|y| (0..i.w).map(move |x| (x, y))).filter(|(x, y)| { let k = (y * i.w + x) as usize; (0..3).any(|c| (i.px[k][c] - plain.px[k][c]).abs() > 0.02) }).collect() };
    let near = |v: u32, at: f64, n: u32| (v as f64 - at * n as f64).abs() <= 2.0;
    let t = changed(&get(json!(["thirds"]), "3s"));
    assert!(t.len() > 2000 && t.iter().all(|(x, y)| [1.0 / 3.0, 2.0 / 3.0].iter().any(|k| near(*x, *k, 640) || near(*y, *k, 360))), "{}", t.len());
    assert!([(213, 10), (427, 10), (10, 120), (10, 240)].iter().all(|p| t.iter().any(|q| q.0.abs_diff(p.0) <= 1 && q.1.abs_diff(p.1) <= 1)));
    let s = changed(&get(json!(["safe"]), "3s"));
    assert!(s.iter().all(|(x, y)| [0.035, 0.965, 0.05, 0.95].iter().any(|k| near(*x, *k, 640) || near(*y, *k, 360))) && s.len() > 3000, "{}", s.len());
    assert!(s.iter().all(|(x, y)| (20..=622).contains(x) && (10..=352).contains(y)), "inside of the action area");
    let c = changed(&get(json!(["center"]), "3s"));
    assert!(!c.is_empty() && c.iter().all(|(x, y)| x.abs_diff(320) <= 14 && y.abs_diff(180) <= 14), "{c:?}");
    // the timecode: at the lower left, another one at another time
    let (a, b) = (get(json!(["timecode"]), "3s"), get(json!(["timecode"]), "2.5s"));
    let t = changed(&a);
    assert!(t.len() > 500 && t.iter().all(|(x, y)| *y > 300 && *x < 320), "{}", t.len());
    assert!(differ(&a, &b, 0.1) > 0.0002);
    // and it is that of the frame, as it is read there
    for (at, want) in [("3s", "00:00:03:00"), ("2.48s", "00:00:02:12"), ("1.24s", "00:00:01:06")] {
        let i = picture(&run(&app, "agent:t", "frame_get", json!({"op": "frame", "at": [at], "width": 640, "format": "png", "overlays": ["timecode"]})).unwrap(), &d, "png");
        // the plate alone, large
        let (w, h, k) = (200u32, 26u32, 6u32);
        let rgb: Vec<u8> = (0..(h + 20) * k).flat_map(|y| (0..(w + 20) * k).map(move |x| (x, y))).flat_map(|(x, y)| {
            let (x, y) = ((x / k) as i64 - 10, (y / k) as i64 - 10);
            let p = if (0..w as i64).contains(&x) && (0..h as i64).contains(&y) { i.px[((i.h - h + y as u32) * i.w + x as u32) as usize] } else { [0.05, 0.05, 0.05, 1.0] };
            [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        }).collect();
        let read = pn_vision::apple::text(&pn_vision::frames::Picture::from_rgb((w + 20) * k, (h + 20) * k, &rgb), &["en-US"], false, None).unwrap();
        let digits = |t: &str| t.chars().filter(char::is_ascii_digit).collect::<String>();
        assert!(read.iter().any(|l| digits(&l.text) == digits(want)), "{at}: {:?}, not {want}", read.iter().map(|l| &l.text).collect::<Vec<_>>());
    }
    // together, with a crop: the guides are those of the frame
    let o = picture(&run(&app, "agent:t", "frame_get", json!({"op": "frame", "at": ["3s"], "width": 320, "format": "png", "overlays": ["thirds"], "crop": [0, 0, 0.5, 1]})).unwrap(), &d, "png");
    let k = (10 * o.w + 213) as usize;
    assert!((o.px[k][0] - plain.px[0][0]).abs() > 0.1 || (o.px[k + 1][0] - plain.px[0][0]).abs() > 0.1, "{:?}", &o.px[k - 1..k + 3]);
    assert!(no(&app, "agent:t", "frame_get", json!({"op": "frame", "overlays": ["grid"]})).contains("overlays"));
}
// ------------------------------------------------------------------ mcp-diff
/// A chain of edits of every kind; the revision after each.
fn states(app: &App, v: &[String]) -> Vec<u64> {
    let mut revs = vec![app.engine.doc.revision()];
    let edits = [
        ("param_set", json!({"target": v[1], "values": {"opacity": 40, "position": [12, -4]}})),
        ("marker", json!({"op": "add", "at": "1s", "name": "here"})),
        ("edit", json!({"op": "split", "at": "1s"})),
        ("title", json!({"op": "add", "text": "T", "at": 0, "dur": 1, "track": "V2"})),
        ("grade_node", json!({"op": "add", "clip": v[1]})),
        ("track", json!({"op": "add", "kind": "audio"})),
        ("media_set", json!({"op": "bin_create", "name": "Day"})),
        ("fx", json!({"op": "add", "clips": [v[1]], "type": "sharpen"})),
        ("keyframe", json!({"op": "add", "target": v[1], "param": "opacity", "at": "2.2s", "v": 10})),
        ("edit", json!({"op": "ripple_delete", "clips": [v[0]]})),
        ("timeline", json!({"op": "create", "name": "Second", "rate": "30"})),
        ("project_settings", json!({"op": "set", "values": {"notes": "n"}})),
        ("timeline", json!({"op": "activate", "timeline": "T"})),
        ("edit", json!({"op": "delete", "clips": [v[1]]})),
    ];
    for (t, a) in edits {
        ok(app, t, a);
        revs.push(app.engine.doc.revision());
    }
    revs
}
/// A difference that is applied to the one state gives the other, forwards and backwards, over one edit and over many; to another state it is refused.
#[test]
fn a_difference_that_is_applied_gives_the_other_state() {
    let (app, v) = film();
    let revs = states(&app, &v);
    let n = revs.len();
    // what the states are, whatever came of them by applying
    let whole = |p: &Project| {
        let mut p = p.clone();
        (p.uuid, p.path) = Default::default();
        // (ids that were given in between stay given)
        (p.next_id, p.origins) = Default::default();
        pn_model::serialize::project_bytes(&p, None).unwrap()
    };
    let steps = app.engine.doc.history().len();
    let state = |r: u64| -> Project {
        let k = revs.iter().position(|x| *x == r).unwrap() + steps - n;
        Project::clone(&app.engine.doc.state(k).unwrap_or_else(|| panic!("no state of {r}")))
    };
    let mut done = 0;
    for (i, j) in [(0, n - 1), (n - 1, 0), (3, 4), (4, 3), (2, 9), (9, 2), (5, 12), (12, 6), (1, 1)] {
        let o = ok(&app, "diff", json!({"op": "compare", "a": format!("rev:{}", revs[i]), "b": format!("rev:{}", revs[j]), "as": "json"}));
        assert_eq!(o["same"], json!(i == j), "{o}");
        assert!(i == j || !o["diff"].as_object().unwrap().is_empty(), "in words: {o}");
        // on a project that is in the one state
        let other = App::new(Engine::with(Document::new(state(revs[i]))));
        // (by the person: what an agent applies is noted with what it changes, as what an AI did)
        run(&other, "person", "diff", json!({"op": "apply", "patch": o["patch"]})).unwrap();
        assert!(whole(&other.project()) == whole(&state(revs[j])), "{i} to {j}: applied, it is not the other state");
        if i != j {
            assert!(other.engine.doc.undo() && whole(&other.project()) == whole(&state(revs[i])), "one step");
            // rehearsed, nothing is changed
            let r = ok(&other, "diff", json!({"op": "apply", "patch": o["patch"], "dry_run": true}));
            assert!(r["dry_run"] == true && whole(&other.project()) == whole(&state(revs[i])));
            // on another one it is refused, and nothing is changed
            let third = App::new(Engine::with(Document::new(state(revs[if i == 7 { 8 } else { 7 }]))));
            let before = whole(&third.project());
            let e = no(&third, "agent:t", "diff", json!({"op": "apply", "patch": o["patch"]}));
            assert!(e.contains("not what this difference begins with") && whole(&third.project()) == before, "{e}");
        }
        // a difference that somebody changed
        let mut bad = o["patch"].clone();
        bad["change"] = json!({"o": {"name": {"r": "other"}}, "x": []});
        let other = App::new(Engine::with(Document::new(state(revs[i]))));
        assert!(no(&other, "agent:t", "diff", json!({"op": "apply", "patch": bad})).contains("nothing was changed"));
        done += 1;
    }
    assert_eq!(done, 9);
}
/// Between project files, snapshots and steps; between timelines of two states; between grades.
#[test]
fn differences_of_files_timelines_and_grades() {
    let (app, v) = film();
    let d = scratch("diff");
    let (a, b) = (d.join("a.pounce"), d.join("b.pounce"));
    ok(&app, "project", json!({"op": "save_copy", "path": a}));
    ok(&app, "snapshot", json!({"op": "add", "name": "first"}));
    states(&app, &v);
    ok(&app, "project", json!({"op": "save_copy", "path": b}));
    let tl = app.project().sequences.values().find(|s| s.name == "T").unwrap().id;
    // two files: what one tool says of two states, without opening them
    let before = app.engine.doc.opened();
    let o = ok(&app, "diff", json!({"op": "compare", "a": a, "b": b}));
    assert!(o["same"] == false && o["diff"][format!("timeline:{tl}")].is_object() && o["diff"].to_string().contains("Second") && o.get("patch").is_none(), "{o}");
    assert_eq!(app.engine.doc.opened(), before, "nothing was opened");
    assert!(ok(&app, "diff", json!({"op": "compare", "a": a, "b": a}))["same"] == true);
    // a file and what is open
    let now = ok(&app, "diff", json!({"op": "compare", "a": b}));
    assert!(now["diff"].as_object().is_some_and(|m| m.keys().all(|k| k == "project")), "{now}");
    // a snapshot
    let s = ok(&app, "diff", json!({"op": "compare", "a": "snapshot:first"}));
    assert!(s["same"] == false && s["diff"].to_string().contains("Second"), "{s}");
    // a timeline as it was, against now; applied to it, it is that timeline again
    let o = ok(&app, "diff", json!({"op": "compare", "a": format!("timeline:{tl}"), "b": format!("timeline:{tl}@snapshot:first"), "as": "json"}));
    assert!(o["same"] == false && o["patch"]["of"] == "timeline" && o["diff"].to_string().contains("clip"), "{o}");
    ok(&app, "diff", json!({"op": "apply", "patch": o["patch"]}));
    let first = ok(&app, "diff", json!({"op": "compare", "a": format!("timeline:{tl}@snapshot:first"), "b": format!("timeline:{tl}")}));
    assert_eq!(first["same"], true, "{first}");
    assert!(app.project().sequences.len() == 2, "the other timeline is as it was");
    // grades: of two clips, of a still, of a version, of another state
    let (c, k) = (&v[0], &v[1]);
    ok(&app, "grade_node", json!({"op": "add", "clip": k}));
    ok(&app, "param_set", json!({"target": format!("node:{}/1", k.trim_start_matches("clip:")), "values": {"exposure": 1.5, "saturation": -60}}));
    let g = ok(&app, "diff", json!({"op": "compare", "a": c, "b": k, "as": "json"}));
    assert!(g["same"] == false && g["patch"]["of"] == "grade" && g["diff"]["grade"].to_string().contains("exposure"), "{g}");
    ok(&app, "diff", json!({"op": "apply", "patch": g["patch"]}));
    let p = app.project();
    let values = |x: &str| p.sequences.values().find_map(|q| q.clip(x.trim_start_matches("clip:").parse().unwrap())).unwrap().grade.clone().unwrap().nodes.iter().map(|n| serde_json::to_string(&n.params).unwrap()).collect::<Vec<_>>();
    assert!(values(c) == values(k) && validate::validate(&p).is_empty() && ok(&app, "diff", json!({"op": "compare", "a": c, "b": k}))["same"] == true);
    let e = no(&app, "agent:t", "diff", json!({"op": "apply", "patch": g["patch"]}));
    assert!(e.contains("not what this difference begins with"), "{e}");
    ok(&app, "still", json!({"op": "grab", "clip": c}));
    let id = app.project().stills.last().unwrap().id;
    assert_eq!(ok(&app, "diff", json!({"op": "compare", "a": format!("still:{id}"), "b": c}))["same"], true);
    let o = ok(&app, "diff", json!({"op": "compare", "a": format!("{c}@snapshot:first"), "b": c}));
    assert!(o["same"] == false && o["diff"]["grade"].as_array().is_some_and(|l| !l.is_empty()), "{o}");
    // what is none of them
    for (x, y, why) in [("nix", "now", "no state"), ("rev:999999", "now", "no revision"), ("step:9999", "now", "no step"), ("snapshot:nix", "now", "no snapshot"), ("/not/there.pounce", "now", "cannot open"), ("clip:12345", c, "no clip:12345"), (c, "now", "one kind"), ("timeline:99", "timeline:99", "no timeline:99")] {
        let e = no(&app, "agent:t", "diff", json!({"op": "compare", "a": x, "b": y}));
        assert!(e.contains(why), "{x}: {e}");
    }
}
/// The difference of two project files that nobody had open is one that can be applied: to the one that is opened then, and what comes of it is the other.
#[test]
fn a_difference_of_two_files_is_applied() {
    let (app, v) = film();
    let d = scratch("files");
    let (a, b) = (d.join("a.pounce"), d.join("b.pounce"));
    ok(&app, "project", json!({"op": "save_as", "path": a}));
    states(&app, &v);
    for (t, x) in [("grade_group", json!({"op": "add", "name": "Night", "clips": ["all"]})), ("audio_bus", json!({"op": "add", "name": "Voices"})), ("variables", json!({"op": "set", "name": "client", "value": "Sea"})), ("color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "bypass"}))] {
        ok(&app, t, x);
    }
    ok(&app, "project", json!({"op": "save_as", "path": b}));
    let there = |f: &std::path::Path| pn_model::serialize::load_project(f).unwrap();
    let whole = |p: &Project| {
        let mut p = p.clone();
        (p.uuid, p.path, p.ui) = Default::default();
        (p.next_id, p.origins) = Default::default();
        pn_model::serialize::project_bytes(&p, None).unwrap()
    };
    for (x, y) in [(&a, &b), (&b, &a)] {
        let o = ok(&app, "diff", json!({"op": "compare", "a": x, "b": y, "as": "json"}));
        assert!(o["same"] == false && o["patch"]["of"] == "project", "{o}");
        let other = App::new(Engine::new());
        run(&other, "person", "project", json!({"op": "open", "path": x, "discard": true})).unwrap();
        assert!(whole(&other.project()) != whole(&there(y)));
        // (by the person: what an agent applies is noted with what it changes, as what an AI did)
        run(&other, "person", "diff", json!({"op": "apply", "patch": o["patch"]})).unwrap();
        assert!(whole(&other.project()) == whole(&there(y)), "{} to {}", x.display(), y.display());
    }
}
/// A rehearsal says what the change costs: the clips it touches, the frames that are another picture afterwards, the time it took; of a render the frames
/// and the size of the file.
#[test]
fn a_rehearsal_says_the_cost() {
    let (app, v) = film();
    let tl = format!("timeline:{}", app.project().active_sequence);
    let dry = |tool: &str, mut a: Value| {
        a["dry_run"] = json!(true);
        ok(&app, tool, a)
    };
    let p = app.project();
    // one clip of two seconds
    let o = dry("param_set", json!({"target": v[0], "values": {"opacity": 40}}));
    assert_eq!((o["affected"].clone(), o["cost"]["clips"].clone(), o["cost"]["frames_drawn_again"].clone()), (json!([v[0]]), json!(1), json!(50)), "{o}");
    assert_eq!(o["cost"]["timelines"][&tl], json!({"frames": 50, "seconds": 2.0}));
    assert!(o["cost"]["ms"].as_f64().is_some_and(|m| m > 0.0 && m < 60_000.0), "{o}");
    // the second one moves: both (and the sound of the first), all four seconds
    let o = dry("edit", json!({"op": "ripple_delete", "clips": [v[0]]}));
    let all: Vec<String> = { let mut l: Vec<Id> = p.active().unwrap().tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).collect(); l.sort(); l.into_iter().map(|c| format!("clip:{c}")).collect() };
    assert_eq!((o["affected"].clone(), o["cost"]["frames_drawn_again"].clone()), (json!(all), json!(100)), "{o}");
    // of a batch: of all of it, what two steps touch is counted once
    let set = |x: i64| json!({"tool": "param_set", "args": {"target": v[0], "values": {"opacity": x}}});
    let o = dry("batch", json!({"ops": [set(10), set(20), {"tool": "param_set", "args": {"target": v[1], "values": {"rotation": 3}}}]}));
    assert_eq!((o["affected"].clone(), o["cost"]["clips"].clone(), o["cost"]["frames_drawn_again"].clone()), (json!([v[0], v[1]]), json!(2), json!(100)), "{o}");
    // what changes no picture of a clip
    let o = dry("marker", json!({"op": "add", "at": "1s"}));
    assert_eq!((o["affected"].clone(), o["cost"]["clips"].clone()), (json!([]), json!(0)), "{o}");
    // the whole timeline
    let o = dry("param_set", json!({"target": tl, "values": {"size": [320, 180]}}));
    assert_eq!(o["cost"]["frames_drawn_again"], json!(100), "{o}");
    // a render
    let o = dry("render", json!({"op": "add", "path": scratch("cost").join("film.mov"), "start": false}));
    assert!(o["cost"]["render"]["frames"] == 100 && o["cost"]["render"]["bytes"].as_u64().is_some_and(|b| b > 1000) && o["cost"]["render"]["seconds_of_film"] == 4.0, "{o}");
    assert!(app.project() == p, "nothing was changed");
    // and what is done says no cost: it is done
    assert!(ok(&app, "param_set", json!({"target": v[0], "values": {"opacity": 40}})).get("cost").is_none());
}
/// The rehearsal of taking a render out of the queue says that it would be stopped, and stops nothing.
#[test]
fn a_rehearsed_removal_stops_no_render() {
    let dir = scratch("rehearsed-removal");
    let app = App::new(Engine::new());
    // nothing is rendered: what is queued waits
    app.engine.exporter.close();
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
    let job = ok(&app, "render", json!({"op": "add", "start": true, "path": dir.join("x.wav"), "settings": {"kind": "audio_only", "audio": "pcm16"}}))["job"].clone();
    let state = || ok(&app, "job", json!({"op": "get", "job": job}))["state"].clone();
    let was = state();
    assert!(was == "queued", "{was}");
    let before = app.project();
    let o = run(&app, "agent:a", "render", json!({"op": "remove", "job": job, "dry_run": true})).unwrap().json;
    assert!(o["would_cancel"] == json!([job]) && *app.project() == *before, "{o}");
    assert_eq!(state(), was, "it goes on");
    ok(&app, "render", json!({"op": "remove", "job": job}));
    assert!(app.project().queue.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
