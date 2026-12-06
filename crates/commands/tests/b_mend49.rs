//! b-mend49: what judge 41b found, and what was found beside it. One number across versions (a film of 0.4.1 saved in 0.5 is what it was for 0.4.1;
//! what 0.4.1 changes there is read in its numbers), both eyes of a pair, what is said of a picture that its RAW replaces, jobs of photos of 0.4.1 and
//! jobs of photos that are rendered again.
mod cutting;
mod photos;
use photos::*;
use pn_base::{Id, Time};
use pn_model::expr::Val;
use pn_model::links::{Eval, Owner};
use serde_json::{Value, json};

// ------------------------------------------------------------------ one number across versions
fn open(d: &Desk, name: &str, text: &str) {
    let f = d.dir.join(name);
    std::fs::write(&f, text.replace("\"@/", &format!("\"{}/", d.dir.display()))).unwrap();
    d.f.call("project", json!({"op": "open", "path": f}));
}
fn value(d: &Desk, o: Owner, id: &str, secs: f64) -> f64 {
    let p = d.f.app.project();
    let s = p.sequences.values().find(|s| s.video.iter().any(|t| t.clips.iter().any(|c| c.id == 7))).unwrap().clone();
    match Eval::new(&p, &s).value(o, id, Time::from_secs(secs)) {
        Ok(Val::Num(x, _)) => x[0] as f64,
        x => panic!("{}.{id}: {x:?}", o.address()),
    }
}
fn notes(d: &Desk) -> String {
    d.f.call("project_get", json!({}))["project"]["notes"].to_string()
}
/// What a version before 8 keeps of a file when it saves it: `now` of the expressions goes (0.4.1 drops what it does not know inside of a link; measured
/// with its release build, see b-mend49.md).
fn as_041_saves(text: &str) -> String {
    fn walk(v: &mut Value) {
        match v {
            Value::Object(o) => {
                if o.contains_key("link") {
                    o.shift_remove("now");
                }
                o.values_mut().for_each(walk)
            }
            Value::Array(a) => a.iter_mut().for_each(walk),
            _ => {}
        }
    }
    let mut v: Value = serde_json::from_str(text).unwrap();
    walk(&mut v);
    serde_json::to_string_pretty(&v).unwrap()
}
/// The links of a saved film as they stand there: (link, now).
fn said(text: &str) -> Vec<(String, Option<String>)> {
    fn walk(v: &Value, out: &mut Vec<(String, Option<String>)>) {
        match v {
            Value::Object(o) => {
                if let Some(l) = o.get("link").and_then(Value::as_str) {
                    out.push((l.into(), o.get("now").and_then(Value::as_str).map(str::to_string)))
                }
                o.values().for_each(|x| walk(x, out))
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    walk(&serde_json::from_str(text).unwrap(), &mut out);
    out
}
/// The film of 0.4.1, opened in 0.5 and saved: `link` is what 0.4.1 wrote, word for word, and what 0.4.1 reads of the file and keeps when it saves it
/// gives what it gave. (judge41b_one reads the saved file as a file of minor 7; here `now` is taken away as 0.4.1 takes it away, so that only `link` counts.)
#[test]
fn what_041_reads_of_a_film_saved_in_05_is_what_it_wrote() {
    let d = desk("m49-back");
    open(&d, "film.pounce", include_str!("judge40_film_041.json"));
    let three = |d: &Desk| [value(d, Owner::Node(7, 9), "saturation", 0.5), value(d, Owner::Node(7, 9), "contrast", 0.5), value(d, Owner::Clip(8), "opacity", 2.5)];
    let here = three(&d);
    let saved = d.dir.join("saved.pounce");
    d.f.call("project", json!({"op": "save_as", "path": saved}));
    let text = std::fs::read_to_string(&saved).unwrap();
    let mut links: Vec<String> = said(&text).into_iter().map(|x| x.0).collect();
    links.sort();
    assert_eq!(links, ["1.25", "@node:7/9.saturation * 40", "value * 1.5"], "what 0.4.1 reads, as it wrote it");
    let back = desk("m49-back-041");
    open(&back, "x.pounce", &as_041_saves(&text));
    let there = three(&back);
    assert!(here.iter().zip(there).all(|(a, b)| (a - b).abs() < 1e-3) && (here[0] - 1.65).abs() < 1e-3, "{here:?} against {there:?}");
    // (it says that a version before 8 saved it: the expressions are read in its numbers again)
    assert!(notes(&back).contains("a version before 8 (0.4) saved this film"), "{}", notes(&back));
    // saved in 0.5 and opened again, nothing is said of it
    let d2 = desk("m49-back-05");
    open(&d2, "y.pounce", &text);
    assert!(!notes(&d2).contains("expression(s)"), "{}", notes(&d2));
}
/// Expressions that are written in 0.5 (in the numbers of now) are said back in the numbers of 0.4 for 0.4.1, so that it shows what 0.5 shows: one on
/// contrast of a grade node, one that reads it; one on the contrast of an effect, which is said as it is kept in both, stands there once, without `now`.
#[test]
fn expressions_of_05_are_said_back_to_041() {
    let d = desk("m49-said");
    open(&d, "film.pounce", include_str!("judge40_film_041.json"));
    d.f.call("link", json!({"op": "set", "target": "node:8/10.contrast", "expression": "value * 2"}));
    d.f.call("link", json!({"op": "set", "target": "clip:7.opacity", "expression": "@node:8/10.contrast + 10"}));
    d.f.call("fx", json!({"op": "add", "target": "clip:8", "type": "soft_focus"}));
    let fxid: Id = d.f.app.project().sequences.values().find_map(|s| s.clip(8).map(|c| c.fx.last().unwrap().id)).unwrap();
    d.f.call("link", json!({"op": "set", "target": format!("fx:{fxid}.contrast"), "expression": "value + 10"}));
    let four = |d: &Desk| [value(d, Owner::Node(8, 10), "contrast", 2.5), value(d, Owner::Clip(7), "opacity", 0.5), value(d, Owner::Fx(fxid), "contrast", 2.5), value(d, Owner::Node(7, 9), "saturation", 0.5)];
    let here = four(&d);
    // (the value of a node is the factor that the file keeps: contrast 30 is 1.3, twice is 60, which is 1.6)
    assert!((here[0] - 1.6).abs() < 1e-3 && (here[1] - 70.0).abs() < 1e-3, "contrast 30 twice, and what reads it: {here:?}");
    let saved = d.dir.join("saved.pounce");
    d.f.call("project", json!({"op": "save_as", "path": saved}));
    let text = std::fs::read_to_string(&saved).unwrap();
    let s = said(&text);
    let of = |now: &str| s.iter().find(|x| x.1.as_deref() == Some(now) || x.0 == now).cloned();
    assert!(of("value * 2").is_some_and(|x| x.1.as_deref() == Some("value * 2") && x.0 != "value * 2"), "{s:?}");
    assert_eq!(of("value + 10"), Some(("value + 10".into(), None)), "the effect's contrast is said as it is kept: {s:?}");
    let back = desk("m49-said-041");
    open(&back, "x.pounce", &as_041_saves(&text));
    let there = four(&back);
    assert!(here.iter().zip(there).all(|(a, b)| (a - b).abs() < 1e-3), "{here:?} against {there:?}");
}

/// The round trip 0.5 → 0.4.1 → 0.5, with the release build of 0.4.1 (`b_mend49_film_041.json`): the film of `expressions_of_05_are_said_back_to_041`
/// (zz: written by 0.5 as that test writes it), opened by 0.4.1, which read 70, 1.25, 1.65, 66, 10 and 1.6 as 0.5 shows them, set saturation of node 9
/// to `value * 1.2` (1.32 there, and the opacity that reads it 52.8) and saved it, keeping minor 8 and dropping `now`. Opened here, what 0.4.1 wrote is
/// read in its numbers, what it left is what it was, and the notes say that a version before 8 saved the film.
#[test]
fn what_041_changed_in_a_film_of_05_is_read_in_its_numbers() {
    let d = desk("m49-041");
    open(&d, "film.pounce", include_str!("b_mend49_film_041.json"));
    let got = [
        value(&d, Owner::Node(7, 9), "saturation", 0.5),
        value(&d, Owner::Clip(8), "opacity", 2.5),
        value(&d, Owner::Node(7, 9), "contrast", 0.5),
        value(&d, Owner::Node(8, 10), "contrast", 2.5),
        value(&d, Owner::Clip(7), "opacity", 0.5),
        value(&d, Owner::Fx(11), "contrast", 2.5),
    ];
    let want = [1.32, 52.8, 1.25, 1.6, 70.0, 10.0];
    assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3), "{got:?} against {want:?}");
    let n = notes(&d);
    assert!(n.contains("a version before 8 (0.4) saved this film") && n.contains("node:7/9.saturation"), "{n}");
    // saved here, 0.4.1 reads its own words again
    let saved = d.dir.join("again.pounce");
    d.f.call("project", json!({"op": "save_as", "path": saved}));
    let s = said(&std::fs::read_to_string(&saved).unwrap());
    assert!(s.iter().any(|x| x.0 == "value * 1.2" && x.1.is_some()), "{s:?}");
}

// ------------------------------------------------------------------ both eyes
struct Pair {
    d: Desk,
    left: String,
    right: String,
}
fn pair(name: &str) -> Pair {
    let d = desk(name);
    let (l, r) = (d.photo("left.jpg", USUAL), d.photo("right.jpg", Taken { scene: 1, ..USUAL }));
    d.f.call("immersive", json!({"op": "pair", "left": l, "right": r}));
    Pair { d, left: l, right: r }
}
fn eye_of(d: &Desk, left: &str) -> Option<Id> {
    let p = d.f.app.project();
    p.media[&pn_commands::id_of(&json!(left)).unwrap()].decode.right_eye.map(|e| e.media)
}
/// With force, the recording of a right eye goes and the pair is parted in the same step, and that is said; undo brings both back.
#[test]
fn removing_a_right_eye_with_force_parts_the_pair() {
    let g = pair("m49-force");
    let r: Id = pn_commands::id_of(&json!(g.right)).unwrap();
    let no = g.d.f.no("media_set", json!({"op": "remove", "ids": [g.right]}));
    assert!(no.contains("pair") && no.contains("left.jpg"), "{no}");
    let o = g.d.f.call("media_set", json!({"op": "remove", "ids": [g.right], "force": true}));
    let p = g.d.f.app.project();
    assert!(!p.media.contains_key(&r) && eye_of(&g.d, &g.left).is_none() && o.to_string().contains("parted"), "{o}");
    g.d.f.undo();
    assert_eq!(eye_of(&g.d, &g.left), Some(r));
}
/// Both eyes in the Trash, and nothing uses the left one: emptying it removes both (the right one is used only while its left one stays).
#[test]
fn a_right_eye_goes_with_its_left_one() {
    let g = pair("m49-both");
    g.d.f.call("media_set", json!({"op": "trash", "ids": [g.left, g.right]}));
    let o = g.d.f.call("media_set", json!({"op": "trash_empty"}));
    let p = g.d.f.app.project();
    let [l, r] = [&g.left, &g.right].map(|m| pn_commands::id_of(&json!(m)).unwrap());
    assert!(!p.media.contains_key(&l) && !p.media.contains_key(&r) && o["removed"]["media"] == 2, "{o}");
}

// ------------------------------------------------------------------ jobs of photos
/// The film preset that 0.4.1 set on a job of photos (png16) is no preset of it: `job op=get` does not show it, and R on its card leaves it.
#[test]
fn a_job_of_photos_has_no_preset_of_films() {
    let d = desk("m49-preset");
    let src = desk("m49-preset photos");
    src.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }]);
    for n in ["DSC_0000.jpg", "DSC_0001.jpg"] {
        std::fs::copy(src.dir.join(n), d.dir.join(n)).unwrap();
    }
    open(&d, "film.pounce", include_str!("judge41b_job_041.json"));
    let s = d.f.call("job", json!({"op": "get", "job": "job:14"}));
    assert!(s["kind"] == "photos" && s.get("preset").is_none(), "{s}");
    assert_eq!(pn_commands::tools::photo_job_preset(&d.f.app.project().queue[0]), None);
}
fn files(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    v.sort();
    v
}
fn wait(d: &Desk, job: &Value) -> Value {
    for _ in 0..12 {
        let s = d.f.call("job", json!({"op": "wait", "job": job, "timeout": 10}));
        if !matches!(s["state"].as_str(), Some("queued" | "running")) {
            return s;
        }
    }
    panic!("{job} did not end within two minutes")
}
/// `render op=start overwrite=true` reaches a job of photos: a file of the same name that it did not write is refused without it and replaced with it.
/// The job is as it was (overwrite is of this start).
#[test]
fn start_with_overwrite_reaches_a_job_of_photos() {
    let d = desk("m49-over");
    d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }]);
    let to = d.dir.join("out");
    let o = d.f.call("render", json!({"op": "add", "photos": "A", "values": {"format": "png"}, "path": to, "start": false}));
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(to.join("DSC_0000.png"), b"somebody's").unwrap();
    let no = d.f.no("render", json!({"op": "start", "job": o["job"]}));
    assert!(no.contains("is there already"), "{no}");
    d.f.call("render", json!({"op": "start", "job": o["job"], "overwrite": true}));
    let s = wait(&d, &o["job"]);
    assert!(s["state"] == "done" && files(&to) == ["DSC_0000.png", "DSC_0001.png"] && std::fs::read(to.join("DSC_0000.png")).unwrap() != b"somebody's", "{s} {:?}", files(&to));
    let job = d.f.call("job", json!({"op": "get", "job": o["job"]}));
    assert!(job["values"].get("overwrite").is_none_or(|v| v == false), "{job}");
}
/// A job of photos that is done keeps its result in another session (results of earlier sessions are of its kind), and one that is rendered again
/// writes its own photos again.
#[test]
fn a_job_of_photos_keeps_its_result_and_its_photos() {
    let d = desk("m49-past");
    d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }]);
    let to = d.dir.join("out");
    let o = d.f.call("render", json!({"op": "add", "photos": "A", "values": {"format": "png"}, "path": to}));
    assert_eq!(wait(&d, &o["job"])["state"], "done");
    let f = d.dir.join("film.pounce");
    d.f.call("project", json!({"op": "save_as", "path": f}));
    // another session: what it knows of the job is what the library keeps
    let app = pn_commands::App::new(pn_engine::Engine::new());
    let call = |tool: &str, v: Value| pn_gpu::autorelease(|| app.call(&pn_commands::Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json;
    call("project", json!({"op": "open", "path": f}));
    assert_eq!(call("job", json!({"op": "get", "job": o["job"]}))["state"], "done");
    call("render", json!({"op": "start", "job": o["job"]}));
    let mut s = Value::Null;
    for _ in 0..12 {
        s = call("job", json!({"op": "wait", "job": o["job"], "timeout": 10}));
        if !matches!(s["state"].as_str(), Some("queued" | "running")) {
            break;
        }
    }
    assert_eq!((s["state"].as_str(), files(&to)), (Some("done"), vec!["DSC_0000.png".to_string(), "DSC_0001.png".to_string()]), "{s}");
}

// ------------------------------------------------------------------ what is said of a picture
/// Beside what judge 41b's test asks: everything else that a person says of a picture goes to its RAW, by the list that names it: what the person
/// wrote about it (scene, take), the good take, keywords and notes, and of its photo in the album its label and note.
#[test]
fn everything_said_of_the_first_picture_goes_to_its_raw() {
    use std::time::{Duration, Instant};
    let (d, src) = (desk("m49-said-raw"), desk("m49-said-raw source"));
    let dir = d.dir.join("Studio");
    std::fs::create_dir_all(&dir).unwrap();
    d.f.call("photo", json!({"op": "follow", "folder": dir, "new_album": "Shoot"}));
    let (t0, mut at) = (Instant::now(), 0.0);
    let mut wait = |s: f64| {
        (0..(s / 0.5).ceil() as usize)
            .map(|_| {
                at += 0.5;
                pn_gpu::autorelease(|| pn_engine::watched::poll(&d.f.app.engine, t0 + Duration::from_secs_f64(at), pn_engine::watched::REST)).len()
            })
            .sum::<usize>()
    };
    src.photo("A.jpg", USUAL);
    std::fs::write(dir.join("A.jpg"), std::fs::read(src.dir.join("A.jpg")).unwrap()).unwrap();
    assert_eq!(wait(2.0), 1);
    let list = |d: &Desk| d.f.call("photo", json!({"op": "list", "album": "Shoot"}))["photos"].as_array().cloned().unwrap_or_default();
    let c = list(&d)[0]["clip"].clone();
    let m = list(&d)[0]["media"].clone();
    d.f.call("media_set", json!({"op": "set", "ids": [m], "values": {"keywords": ["bride"], "notes": "the first one", "meta": {"scene": "12", "take": "3"}}}));
    d.f.call("keywords", json!({"op": "rate", "ids": [m], "good": true}));
    d.f.call("param_set", json!({"target": c, "timeline": "Shoot", "values": {"label": "teal", "note": "keep"}}));
    let px = 600 * 400;
    let raw = pn_media::dng(
        &pn_media::Light { w: 600, h: 400, px: (0..px).map(|_| [0.1, 0.12, 0.2].map(half::f16::from_f32)).collect(), full: 1.0, kelvin: 4300.0, tint: 6.0 },
        &pn_media::Dng { says: [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f"), ("date", "2026:05:04 10:00:00")].map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect(), ..Default::default() },
    )
    .unwrap();
    std::fs::write(dir.join("A.dng"), raw).unwrap();
    assert_eq!(wait(2.0), 1);
    let l = list(&d);
    assert_eq!((l.len(), l[0]["name"].as_str()), (1, Some("A.dng")), "{l:?}");
    let id = pn_commands::id_of(&l[0]["clip"]).unwrap();
    let p = d.f.app.project();
    let (clip, m) = p.sequences.values().find_map(|s| s.clip(id).map(|c| (c.clone(), p.media[&c.media].clone()))).unwrap();
    let got = (m.field("scene").to_string(), m.field("take").to_string(), m.good, m.keywords.clone(), m.notes.clone(), format!("{:?}", clip.label), clip.note.clone());
    assert!(got.0 == "12" && got.1 == "3" && got.2 && got.3 == ["bride"] && got.4 == "the first one" && got.5.to_lowercase().contains("teal") && got.6 == "keep", "{got:?}");
}

// ------------------------------------------------------------------ a followed photo
/// (The lead, from the looks of the photo page on preview 12.) A photo that comes into a followed folder is not seen as its camera shows it before its
/// settings come: every state of the project that has it in its album has it as it is developed at the end (the settings of the photo before it, here
/// grey and darker), also the first one.
#[test]
fn a_followed_photo_is_seen_developed_from_the_first() {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    let (d, src) = (desk("m49-follow"), desk("m49-follow source"));
    let dir = d.dir.join("Studio");
    std::fs::create_dir_all(&dir).unwrap();
    for (i, t) in [USUAL, Taken { at: 300, scene: 2, ..USUAL }].into_iter().enumerate() {
        src.photo(&format!("DSC_000{i}.jpg"), t);
    }
    d.f.call("photo", json!({"op": "follow", "folder": dir}));
    let (t0, mut at) = (Instant::now(), 0.0);
    let mut wait = |s: f64| {
        (0..(s / 0.5).ceil() as usize)
            .map(|_| {
                at += 0.5;
                pn_gpu::autorelease(|| pn_engine::watched::poll(&d.f.app.engine, t0 + Duration::from_secs_f64(at), pn_engine::watched::REST)).len()
            })
            .sum::<usize>()
    };
    let shoot = |n: usize| std::fs::copy(src.dir.join(format!("DSC_000{n}.jpg")), dir.join(format!("DSC_000{n}.jpg"))).unwrap();
    shoot(0);
    assert_eq!(wait(2.0), 1);
    let first = d.f.call("photo", json!({"op": "list", "album": "Studio"}))["photos"][0]["clip"].clone();
    d.f.call("photo", json!({"op": "edit", "ids": [first], "values": {"exposure": -0.5, "saturation": -100}}));
    // every state that the window can show from now on
    let seen: Arc<Mutex<Vec<pn_model::ProjectRef>>> = Arc::default();
    let keep = seen.clone();
    let token = d.f.app.engine.doc.listen(move |p, _| keep.lock().unwrap().push(p.clone()));
    shoot(1);
    assert_eq!(wait(2.0), 1);
    d.f.app.engine.doc.unlisten(token);
    let p = d.f.app.project();
    let media = p.media.values().find(|m| m.name == "DSC_0001.jpg").map(|m| m.id).unwrap();
    let clip_in = |p: &pn_model::Project| p.sequences.values().filter(|s| s.album).flat_map(|s| s.video.iter().flat_map(|t| t.clips.iter())).find(|c| c.media == media).map(|c| serde_json::to_value((&c.grade, &c.video, &c.fx, &c.group)).unwrap());
    let end = clip_in(&p).expect("in its album");
    let states = seen.lock().unwrap().clone();
    let shown: Vec<bool> = states.iter().filter_map(|s| clip_in(s)).map(|c| c == end).collect();
    assert!(!shown.is_empty() && shown.iter().all(|x| *x), "states that have it in its album, as it is developed at the end or not: {shown:?}");
}
