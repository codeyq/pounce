//! b-mend51: what judge 42a found beside its red tests , mended. Whatever an agent changes that changes the film is in
//! its credentials, by whatever command (walked here, every one an agent may call); a file of more than one name is read for others only where the person
//! at the Mac that renders allows it. No network, no window, no device, no hardware encoder.
mod common;
use common::*;
use pn_commands::Ctx;
use pn_engine::farm;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn picture(name: &Path, rgb: [f32; 3]) {
    let img = pn_media::Image { w: 64, h: 36, px: vec![[rgb[0], rgb[1], rgb[2], 1.0]; 64 * 36], color_space: "srgb".into() };
    std::fs::write(name, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
}

// ------------------------------------------------------------------ ai-provenance
/// The film "Film" that a person made: generators, a still of a medium, a title over them on V2, bars under part of it, a compound clip of a generator,
/// a clip in a grade group. Ids of the examples (clip:12, media:7 …) are those of this film's things, where they are named.
struct Film {
    k: Kit,
    id: pn_base::Id,
    names: Vec<(&'static str, String)>,
}
fn made() -> Film {
    let k = empty("b51-walk");
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 36]}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [64, 36]}));
    for g in ["ramp", "smpte_bars", "solid", "ramp"] {
        person(&k, "place", json!({"source": {"kind": "generator", "generator": g, "duration": 1}, "mode": "append"}));
    }
    let f = k.dir.join("grey.png");
    picture(&f, [0.4, 0.45, 0.5]);
    let m = person(&k, "media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    person(&k, "track", json!({"op": "add", "kind": "video"}));
    person(&k, "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": 1}, "mode": "overwrite", "at": 3, "track": "V2"}));
    person(&k, "title", json!({"op": "add", "text": "Film", "at": "10f", "dur": "20f", "track": "V2"}));
    let ids: Vec<pn_base::Id> = k.p().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    person(&k, "compound", json!({"op": "create", "clips": [format!("clip:{}", ids[3])], "name": "Inner"}));
    person(&k, "grade_group", json!({"op": "add", "clips": [format!("clip:{}", ids[2])], "name": "Night"}));
    let group = k.p().groups[0].id;
    let g = person(&k, "grade_group", json!({"op": "grade", "group": group, "side": "after"}));
    let node = g.to_string().split("node:").nth(1).map(|x| x.split('"').next().unwrap().to_string()).unwrap_or_else(|| panic!("{g}"));
    let s = k.p().active().unwrap().clone();
    let v1: Vec<pn_base::Id> = s.video[0].clips.iter().map(|c| c.id).collect();
    let title = s.video[1].clips.iter().find(|c| c.kind == pn_model::ClipKind::Title).unwrap().id;
    let inner = k.p().sequences.values().find(|q| q.name == "Inner").unwrap().id;
    let c = |i: usize| format!("clip:{}", v1[i.min(v1.len() - 1)]);
    let names = vec![
        ("clip:12", c(0)),
        ("clip:13", c(1)),
        ("clip:14", c(2)),
        ("clip:15", c(4)),
        ("clip:17", c(3)),
        ("clip:21", c(1)),
        ("clip:31", format!("clip:{title}")),
        ("node:12/1", format!("node:{}/1", v1[0])),
        ("media:7", m.clone()),
        ("media:8", m.clone()),
        ("media:9", m.clone()),
        ("media:10", m.clone()),
        ("timeline:4", format!("timeline:{inner}")),
        ("timeline:3", format!("timeline:{inner}")),
        ("/Volumes/Work", k.dir.to_string_lossy().into_owned()),
        ("node:G", format!("node:{node}")),
    ];
    Film { id: s.id, k, names }
}
impl Film {
    fn named(&self, a: &str) -> Value {
        let mut t = a.to_string();
        for (x, y) in &self.names {
            t = t.replace(x, y)
        }
        serde_json::from_str(&t).unwrap()
    }
    /// Pictures of the film, wherever the active timeline is.
    fn pictures(&self) -> Option<Vec<Vec<u8>>> {
        let p = self.k.p();
        let s = p.seq(self.id)?.clone();
        let one = |f: i64| {
            pn_gpu::autorelease(|| {
                let i = self.k.app.engine.render_frame(&s, s.rate.from_frame(f), &pn_render::RenderOpts::new(s.width, s.height)).ok()?;
                Some(i.px.iter().flatten().flat_map(|x| x.to_bits().to_ne_bytes()).collect::<Vec<u8>>())
            })
        };
        [3, 15, 37, 62, 80, 90, 112].into_iter().map(one).collect()
    }
    /// The credentials of the film name the agent t.
    fn names_t(&self) -> bool {
        let p = self.k.p();
        let Some(s) = p.seq(self.id) else { return false };
        pn_engine::export::credentials::by_ai(&p, s, (pn_base::Time::ZERO, s.duration().max(pn_base::Time::SECOND))).iter().any(|d| d.0 == "t")
    }
}
/// Whatever an agent may call that changes what the film shows, the film's credentials name the agent. Every tool and operation is walked as the agent
/// t would call it: the examples of the tools (with the things of this film), each operation bare, and what the examples do not have of hiding, soloing,
/// taking away, media, groups, compound clips and the project's colour. Before each, the film is as the person made it; after it, its pictures are
/// compared, and where they differ, its credentials have to name t. Left out: what opens a device, the window, a recogniser, the encoder or another project,
/// and what waits (named in `NOT`).
#[test]
fn every_call_of_an_agent_that_changes_the_film_is_in_its_credentials() {
    let film = made();
    let k = &film.k;
    let start = k.p().clone();
    let before = film.pictures().expect("the film has pictures");
    assert_eq!(film.pictures().unwrap(), before, "the pictures of the film are the same each time");
    assert!(!film.names_t(), "a person made it");
    // (they open devices, the window, programs and recognisers of this Mac, the encoder, other projects, or wait)
    const NOT: &[&str] = &[
        "ui_control", "ui_snapshot", "prefs", "audio_record", "media_proxy", "media_transcode", "render_in_place", "render", "job", "transcribe", "media_search", "motion_track", "stabilize", "lens", "mask",
        "assistants", "audio_units", "openfx", "media_release", "privacy", "variant", "audio_monitor", "capture", "device", "remote", "hook", "script", "model", "sound_library", "project_manager", "playback",
        "macro", "tasks", "cache", "diagnostics", "help", "app_info", "schema_get", "perf_stats", "assemble",
    ];
    let skip = |t: &str, a: &Value| {
        NOT.contains(&t)
            || ["discover", "follow", "wait", "audition", "listen", "record", "start", "play"].contains(&a["op"].as_str().unwrap_or(""))
            || t == "project" && ["new", "open", "recover", "close", "revert", "older", "switch", "seal", "unseal"].contains(&a["op"].as_str().unwrap_or(""))
            || t == "deliver" && a["op"] != "credentials"
    };
    let mut all: Vec<(String, Value)> = pn_commands::examples::EXAMPLES.iter().map(|(t, a)| (t.to_string(), film.named(a))).collect();
    for t in pn_commands::tools::all() {
        all.extend(t.ops.iter().map(|o| (t.name.to_string(), json!({"op": o}))));
        if t.ops.is_empty() {
            all.push((t.name.to_string(), json!({})))
        }
    }
    // what the examples do not have: hiding, soloing and taking away; media, groups and compound clips; the colour of the project
    let s = k.p().active().unwrap().clone();
    let (v1, m) = (s.video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>(), film.names[8].1.clone());
    let mut must = vec![];
    for (t, a) in [
        ("track", json!({"op": "set", "track": "V2", "values": {"muted": true}})),
        ("track", json!({"op": "set", "track": "V1", "values": {"solo": true}})),
        ("track", json!({"op": "remove", "track": "V2"})),
        ("edit", json!({"op": "ripple_delete", "clips": [v1[1]]})),
        ("edit", json!({"op": "delete", "clips": [v1[1]]})),
        ("edit", json!({"op": "disable", "clips": [v1[1]]})),
        ("media_set", json!({"op": "transform", "ids": [m], "mode": "lut", "lut": "builtin:teal_orange"})),
        ("media_set", json!({"op": "set", "ids": [m], "values": {"exposure": 2}})),
        ("color_manage", json!({"op": "input", "ids": [m], "space": "display-p3"})),
        ("param_set", json!({"target": film.names[15].1, "values": {"saturation": -80}})),
        ("fx", json!({"op": "add", "target": "timeline", "type": "glow", "timeline": "Inner"})),
        ("fx", json!({"op": "add", "target": "track:V1", "type": "gaussian_blur", "timeline": "Inner"})),
        ("fx", json!({"op": "add", "target": "timeline", "type": "glow"})),
        ("color_manage", json!({"op": "set", "values": {"drt": "aces2"}})),
        ("color_manage", json!({"op": "set", "values": {"output": "display-p3"}})),
        ("timeline", json!({"op": "settings", "timeline": "Film", "values": {"size": [48, 36]}})),
        ("timeline", json!({"op": "settings", "timeline": "Film", "values": {"scaling": "stretch"}})),
    ] {
        must.push(all.len());
        all.push((t.into(), a))
    }
    // every effect of pictures, transition and generator, as `schema_get` shows how it is put there
    let shown = |kind: &str, s: &'static pn_model::ParamSchema| {
        let x = pn_commands::examples::of_schema(kind, "video", s);
        (x["tool"].as_str().unwrap().to_string(), film.named(&x["args"].to_string()))
    };
    all.extend(pn_model::schemas::all_video_fx().map(|s| shown("effect", s)));
    all.extend(pn_model::schemas::all_transitions().filter(|s| !s.id.starts_with("audio_")).map(|s| shown("transition", s)));
    all.extend(pn_model::schemas::all_generators().map(|s| shown("generator", s)));
    let (mut slipped, mut tried, mut done, mut changed, mut named) = (vec![], 0, 0, 0, 0);
    let t0 = Instant::now();
    let mut failed = vec![];
    for (i, (tool, a)) in all.into_iter().enumerate() {
        if skip(&tool, &a) || !pn_commands::examples::walkable(&tool, &a) {
            continue;
        }
        k.app.engine.doc.reset((*start).clone());
        k.app.engine.playback.set_sequence(film.id);
        tried += 1;
        if let Err(e) = k.run(&tool, a.clone()) {
            if must.contains(&i) {
                failed.push(format!("{tool} {a}: {e:#}"))
            }
            continue;
        }
        done += 1;
        let Some(now) = film.pictures() else { continue };
        if now != before {
            changed += 1;
            match film.names_t() {
                true => {
                    named += 1;
                    println!("changed: {tool} {a}")
                }
                false => slipped.push(format!("{tool} {a}")),
            }
        }
        assert!(t0.elapsed() < Duration::from_secs(900), "the walk takes too long ({tried} calls)");
    }
    println!("{tried} calls, {done} done, {changed} changed the film, {named} of them are in its credentials");
    assert!(tried > 600 && done > 300 && changed > 30, "the walk tries what changes the film: {tried} calls, {done} done, {changed} changed it");
    assert!(failed.is_empty(), "what the walk has to try was refused:\n{}", failed.join("\n"));
    assert!(slipped.is_empty(), "{} calls of the agent t changed the film, and its credentials do not say so:\n{}", slipped.len(), slipped.join("\n"));
}

// ------------------------------------------------------------------ out-remote
/// A film of a second of a still of the shared folder, sent to the folder; `private.png` of this Mac beside it.
fn sent(name: &str) -> (Kit, std::path::PathBuf, String) {
    let k = empty(name);
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [64, 36]}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [64, 36]}));
    let dir = k.dir.join("storage");
    std::fs::create_dir_all(dir.join("foot")).unwrap();
    picture(&dir.join("foot/still.png"), [1.0, 0.0, 0.0]);
    picture(&k.dir.join("private.png"), [0.0, 1.0, 0.0]);
    let m = person(&k, "media_import", json!({"paths": [dir.join("foot/still.png")]}))["imported"][0]["id"].clone();
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    let job = person(&k, "render", json!({"op": "add", "path": k.dir.join("a.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone();
    let id = person(&k, "deliver", json!({"op": "dispatch", "job": job, "folder": dir}))["id"].as_str().unwrap().to_string();
    (k, dir, id)
}
fn other_mac(k: &Kit, dir: &Path, secs: u64) -> farm::Job {
    let w = farm::Worker::start(k.app.engine.exporter.clone(), dir, |_| {}).unwrap();
    let t = Instant::now();
    let j = loop {
        let j = farm::jobs(dir).into_iter().next().expect("the job is in the folder");
        if matches!(j.state, farm::State::Done(_) | farm::State::Failed(_)) || t.elapsed() > Duration::from_secs(secs) {
            break j;
        }
        std::thread::sleep(Duration::from_millis(5))
    };
    drop(w);
    j
}
/// A file of the folder that has another name (a hard link) is not read for others: the job says why, and only the person at the Mac that renders may
/// allow it for that job; then it is rendered.
#[test]
fn a_file_of_two_names_is_read_only_where_the_person_allows_it() {
    let (k, dir, id) = sent("b51-farm-names");
    std::fs::hard_link(dir.join("foot/still.png"), k.dir.join("second name.png")).unwrap();
    let j = other_mac(&k, &dir, 60);
    let why = match &j.state {
        farm::State::Failed(v) => v.iter().map(|o| o.error.clone()).collect::<Vec<_>>().join("\n"),
        s => panic!("a file of two names was read for others: {s:?}"),
    };
    assert!(why.contains("still.png has more than one name") && why.contains(&id), "{why}");
    // an agent may not allow it, the person may
    let e = format!("{:#}", k.run("deliver", json!({"op": "node_add", "allow": [id]})).unwrap_err());
    assert!(e.contains("only the person at this Mac"), "{e}");
    person(&k, "deliver", json!({"op": "node_add", "allow": [id]}));
    person(&k, "deliver", json!({"op": "retry", "id": id, "folder": dir}));
    let j = other_mac(&k, &dir, 120);
    assert!(matches!(j.state, farm::State::Done(_)), "allowed by the person: {:?}", j.state);
}

// ------------------------------------------------------------------ out-upload
/// The proposed cover of a job is the picture of its movie's first chapter as the timeline has it only while the chapters of the timeline are those of the
/// movie; when they changed since (the first chapter taken away), the picture of a chapter that the movie does not begin with is no cover of it: one a
/// third into the movie is.
#[test]
fn the_cover_of_a_job_is_not_of_chapters_that_changed_since() {
    let k = empty("b51-up-thumb");
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [128, 72]}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [128, 72]}));
    for g in ["ramp", "smpte_bars", "solid"] {
        person(&k, "place", json!({"source": {"kind": "generator", "generator": g, "duration": 1}, "mode": "append"}));
    }
    person(&k, "marker", json!({"op": "add", "at": 0, "role": "chapter", "title": "Start", "thumbnail": 0.5}));
    person(&k, "marker", json!({"op": "add", "at": 1, "role": "chapter", "title": "Bars", "thumbnail": 2.5}));
    let f = k.dir.join("film.mp4");
    let j = person(&k, "render", json!({"op": "add", "path": f, "settings": {"codec": "av1", "audio": "none", "chapters": true}}));
    let t = Instant::now();
    while person(&k, "job", json!({"op": "wait", "job": j["job"], "timeout": 5}))["state"] != "done" {
        assert!(t.elapsed() < Duration::from_secs(180), "the job never ended");
    }
    let id = k.p().active().unwrap().markers.iter().find(|m| m.title() == "Start").map(|m| m.id).expect("the marker Start");
    person(&k, "marker", json!({"op": "remove", "id": id}));
    let h = person(&k, "deliver", json!({"op": "upload", "service": "youtube", "job": j["job"]}));
    let mean = |px: &[[f32; 4]]| px.iter().fold([0.0f32; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]).map(|x| x / px.len() as f32);
    let cover = mean(&pn_media::load_image(Path::new(h["cover"].as_str().unwrap())).unwrap().px);
    let at = |s: f64| {
        let (_, _, px) = pn_media::thumbnail(&f, 0, pn_base::Time::from_secs(s), 320, 180, true).unwrap();
        mean(&px.chunks_exact(4).map(|b| [b[2] as f32 / 255.0, b[1] as f32 / 255.0, b[0] as f32 / 255.0, 1.0]).collect::<Vec<_>>())
    };
    let far = |a: [f32; 3], b: [f32; 3]| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>();
    let (third, solid) = (at(1.0), at(2.5));
    assert!(far(third, solid) > 0.1, "the test needs two pictures that look otherwise");
    assert!(far(cover, third) < 0.1, "the cover ({cover:?}) is the picture of the chapter Bars, which the movie does not begin with ({solid:?}), not one a third into it ({third:?})");
}
