//! S1 and S3 of the eighth V-6 review: pictures with numbers in their names. A still is the file that was named; a sequence is asked for (film formats
//! are one by themselves), is one item, and knows its members. Nothing here needs the hardware encoder.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::ImageFormat;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn room(n: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures/out").join(format!("{}-numbered-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| set_cache_dir(Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures/cache"))));
    d.canonicalize().unwrap()
}
/// A picture that says which one it is, 0 to 26.
fn colour(k: u32) -> [f32; 4] {
    let v = |x: u32| x as f32 / 2.0;
    [v(k % 3), v(k / 3 % 3), v(k / 9 % 3), 1.0]
}
fn put(p: &Path, k: u32) {
    put_as(p, k, 64, 36)
}
fn put_as(p: &Path, k: u32, w: u32, h: u32) {
    let f = match p.extension().unwrap().to_str().unwrap() {
        "png" => ImageFormat::Png8,
        "tif" | "tiff" => ImageFormat::Tiff8,
        "exr" => ImageFormat::Exr,
        "dpx" => ImageFormat::Dpx10,
        _ => ImageFormat::Jpeg,
    };
    let i = pn_media::Image { w, h, px: vec![colour(k); (w * h) as usize], color_space: "srgb".into() };
    pn_media::save_image(p, &i, f, 1.0).unwrap()
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// Which picture it is.
fn which(px: [f32; 4]) -> u32 {
    let v = |x: f32| (x.clamp(0.0, 1.0) * 2.0).round() as u32;
    v(px[0]) + 3 * v(px[1]) + 9 * v(px[2])
}
fn shown(app: &App, secs: f64) -> u32 {
    let s = app.engine.active().unwrap();
    let img = app.engine.render_frame(&s, Time::from_secs(secs), &pn_render::RenderOpts::new(64, 36)).unwrap();
    which(img.px[18 * 64 + 32])
}
fn import(app: &App, a: Value) -> Vec<MediaItem> {
    let o = call(app, "media_import", a);
    let p = app.engine.doc.snapshot();
    o["imported"].as_array().unwrap().iter().map(|m| MediaItem::clone(&p.media[&m["id"].as_str().map_or_else(|| m["id"].as_u64().unwrap(), |s| s.rsplit(':').next().unwrap().parse().unwrap())])).collect()
}
fn addr(m: &MediaItem) -> String {
    format!("media:{}", m.id)
}
fn lay(app: &App, m: &MediaItem) {
    call(app, "timeline", json!({"op": "from_media", "name": m.name, "media": [addr(m)]}));
}
fn findings(o: &Value) -> Vec<String> {
    o["findings"].as_array().into_iter().flatten().map(|f| format!("{}:{}", f["kind"].as_str().unwrap(), f["level"].as_str().unwrap())).collect()
}
fn frames(m: &MediaItem) -> i64 {
    m.info.video[0].frames
}

// ------------------------------------------------------------------ S1
/// However many lie beside it, under whatever name a program or a person gives.
#[test]
fn a_still_is_the_file_that_was_named() {
    let d = room("still");
    for name in ["logo-v{}", "slide_{:02}", "Kapitel {}", "2026-11-27 10.{:02}", "q_{:04}", "IMG{:05}"] {
        let of = |k: u32| name.replace("{:02}", &format!("{k:02}")).replace("{:04}", &format!("{k:04}")).replace("{:05}", &format!("{k:05}")).replace("{}", &k.to_string());
        let w = d.join(name.replace(['{', '}', ':'], ""));
        std::fs::create_dir_all(&w).unwrap();
        for k in 1..=12 {
            put(&w.join(of(k) + ".png"), k)
        }
        let app = App::new(Engine::new());
        let f = w.join(of(3) + ".png");
        let m = import(&app, json!({"paths": [f]}));
        assert!(m.len() == 1 && m[0].info.is_still() && m[0].path == f.to_string_lossy(), "{name}: {:?}", m[0].info.video);
        lay(&app, &m[0]);
        for t in [0.0, 0.2, 2.0, 4.5] {
            assert_eq!(shown(&app, t), 3, "{name}: at {t}");
        }
        // it is said of none of them that it is another one
        let o = call(&app, "media_get", json!({}));
        assert!(!o.to_string().contains("another"), "{name}: {o}");
        // any length
        let c = app.engine.active().unwrap().video[0].clips[0].clone();
        call(&app, "trim", json!({"op": "resize", "clip": format!("clip:{}", c.id), "edge": "tail", "to": "30s"}));
        assert_eq!(shown(&app, 29.0), 3);
    }
}
#[test]
fn a_folder_of_stills_is_its_stills() {
    let d = room("folder");
    for k in 1..=12 {
        put(&d.join(format!("slide_{k:02}.png")), k);
        put(&d.join(format!("b{k}.tif")), k);
        put(&d.join(format!("c{k}.jpg")), k);
    }
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d]}));
    assert_eq!(m.len(), 36);
    assert!(m.iter().all(|m| m.info.is_still()));
    for m in m.iter().filter(|m| m.path.ends_with("png") || m.path.ends_with("tif")) {
        lay(&app, m);
        let k: String = file_stem(&m.path).chars().filter(|c| c.is_ascii_digit()).collect();
        assert_eq!(shown(&app, 0.5), k.parse::<u32>().unwrap(), "{}", m.name);
    }
    let o = call(&app, "media_get", json!({}));
    assert!(!o.to_string().contains("another"), "{o}");
    assert_eq!(call(&app, "media_relink", json!({"op": "list"}))["replaced"], Value::Null);
}
/// WebP, BMP and the like as well, where somebody can write them here.
#[test]
fn other_formats_are_stills() {
    let d = room("other");
    let a = d.join("a.png");
    put(&a, 5);
    for ext in ["webp", "bmp", "tga", "gif", "jp2"] {
        let w = d.join(ext);
        std::fs::create_dir_all(&w).unwrap();
        let one = w.join(format!("x_001.{ext}"));
        if !Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&a).arg(&one).status().is_ok_and(|s| s.success()) {
            continue;
        }
        (2..=12).for_each(|k| drop(std::fs::copy(&one, w.join(format!("x_{k:03}.{ext}"))).unwrap()));
        if pn_media::probe(&one).is_err() {
            continue;
        }
        let app = App::new(Engine::new());
        let all: Vec<PathBuf> = (1..=12).map(|k| w.join(format!("x_{k:03}.{ext}"))).collect();
        let m = import(&app, json!({"paths": all}));
        assert!(m.len() == 12 && m.iter().all(|m| m.info.is_still() || ext == "gif"), "{ext}: {} items", m.len());
        assert!(m.iter().all(|m| m.info.container != "image_sequence"), "{ext}");
    }
}
/// Asked for: one item, named after what it is, from the first picture on.
#[test]
fn a_sequence_is_asked_for() {
    let d = room("asked");
    for k in 1..=12 {
        put(&d.join(format!("q_{k:04}.png")), k)
    }
    put(&d.join("alone_7.png"), 20);
    let app = App::new(Engine::new());
    for (n, paths, whole) in [
        ("one of them", vec![d.join("q_0005.png")], true),
        ("the folder", vec![d.clone()], false),
        ("a pattern", vec![d.join("q_%04d.png")], true),
        ("another pattern", vec![d.join("q_####.png")], true),
    ] {
        let app = App::new(Engine::new());
        let m = import(&app, json!({"paths": paths, "as_sequence": true}));
        let run: Vec<&MediaItem> = m.iter().filter(|m| m.info.container == "image_sequence").collect();
        assert_eq!((run.len(), m.len()), (1, if whole { 1 } else { 2 }), "{n}");
        let r = run[0];
        assert!(frames(r) == 12 && !r.info.is_still() && r.name.contains("q_0001") && r.name.contains("0012"), "{n}: {} of {}", r.name, frames(r));
        lay(&app, r);
        for k in 0..12u32 {
            assert_eq!(shown(&app, (k as f64 + 0.5) / 24.0), k + 1, "{n}");
        }
        let o = call(&app, "media_get", json!({"ids": [addr(r)]}));
        assert_eq!(o["items"][0]["sequence"]["pictures"], json!(12), "{n}: {o}");
        assert!(o["items"][0]["replaced"].is_null(), "{n}: {o}");
    }
    // a pattern is a sequence without being asked, and no still by being refused one
    let m = import(&app, json!({"paths": [d.join("q_%04d.png")]}));
    assert_eq!((m.len(), frames(&m[0])), (1, 12));
    // both are there at the same time, each itself
    let still = import(&app, json!({"paths": [d.join("q_0001.png")]}));
    assert!(still.len() == 1 && still[0].info.is_still());
    assert!(import(&app, json!({"paths": [d.join("q_0001.png")]})).is_empty(), "it is there");
    assert!(import(&app, json!({"paths": [d], "as_sequence": true})).iter().all(|m| m.path.contains("alone")), "it is there");
    // what was named is what it is made of
    let app = App::new(Engine::new());
    let some: Vec<PathBuf> = (4..=7).map(|k| d.join(format!("q_{k:04}.png"))).collect();
    let m = import(&app, json!({"paths": some, "as_sequence": true}));
    assert_eq!((m.len(), frames(&m[0])), (1, 4));
    lay(&app, &m[0]);
    assert_eq!((shown(&app, 0.02), shown(&app, 3.5 / 24.0)), (4, 7));
    // nothing to make one of
    let e = app.call(&Ctx::none(), "media_import", json!({"paths": [d.join("alone_7.png")], "as_sequence": true}));
    assert!(e.is_err() || e.unwrap().json.to_string().contains("no other"), "it is said");
}
/// Film formats are sequences by themselves, of at least two pictures of one size.
#[test]
fn film_formats_are_sequences() {
    for ext in ["exr", "dpx"] {
        let d = room(&format!("film-{ext}"));
        let f = |n: &str, k: u32| d.join(format!("{n}.{k:04}.{ext}"));
        for k in 1..=5 {
            put(&f("shot", k), k)
        }
        // (a hole of up to ten numbers is a hole)
        for k in 24..=25 {
            put(&f("shot", k), k)
        }
        for k in [1, 2, 5] {
            put(&f("hole", k), k)
        }
        put(&f("single", 3), 3);
        // two sizes in one row
        for k in 1..=4 {
            put_as(&f("sizes", k), k, if k < 3 { 64 } else { 80 }, 36)
        }
        let app = App::new(Engine::new());
        let m = import(&app, json!({"paths": [d]}));
        let shape: BTreeMap<String, i64> = m.iter().map(|m| (m.name.clone(), frames(m))).collect();
        assert_eq!(shape.values().sum::<i64>(), 5 + 2 + 5 + 1 + 2 + 2, "{shape:?}");
        assert_eq!(m.len(), 6, "{shape:?}");
        let o = call(&app, "media_get", json!({}));
        let seq = o["items"].as_array().unwrap().iter().filter(|m| m["sequence"]["pictures"].is_number()).count();
        assert_eq!(seq, 5, "each says so: {o}");
        let hole = o["items"].as_array().unwrap().iter().find(|m| m["name"].as_str().unwrap().starts_with("hole")).unwrap();
        assert_eq!(hole["sequence"]["missing"], json!([format!("hole.0003.{ext}"), format!("hole.0004.{ext}")]), "{hole}");
        let shot = m.iter().find(|m| m.name.contains("shot") && frames(m) == 5).unwrap();
        lay(&app, shot);
        for k in 0..5u32 {
            assert_eq!(shown(&app, (k as f64 + 0.5) / 24.0), k + 1, "{ext}");
        }
        // single when asked
        let app = App::new(Engine::new());
        let m = import(&app, json!({"paths": [d], "as_sequence": false}));
        assert!(m.len() == 15 && m.iter().all(|m| m.info.is_still()), "{}", m.len());
        for m in m.iter().filter(|m| m.name.starts_with("shot")) {
            lay(&app, m);
            let k: u32 = file_stem(&m.path).rsplit('.').next().unwrap().parse().unwrap();
            assert_eq!((shown(&app, 0.0), shown(&app, 0.5)), (k, k), "{}", m.name);
        }
        // one of them stands for the run that it lies in
        let app = App::new(Engine::new());
        let m = import(&app, json!({"paths": [f("shot", 3)]}));
        assert_eq!((m.len(), frames(&m[0])), (1, 5));
        lay(&app, &m[0]);
        assert_eq!(shown(&app, 0.02), 1);
    }
}
/// What was saved as a sequence by the old rule is the same item with the same frames, and no other recording.
#[test]
fn the_old_rule_in_saved_projects() {
    let d = room("old");
    for k in 1..=12 {
        put(&d.join(format!("q_{k:04}.png")), k)
    }
    // as an earlier version wrote it: under the path that was named, with the facts of the whole run
    let mut p = Project::default();
    let first = pn_media::probe(&d.join("q_0001.png")).unwrap();
    let mut info = MediaInfo { container: "image_sequence".into(), duration: FrameRate::new(24, 1).from_frame(12), ..first };
    info.video[0].frames = 12;
    info.video[0].duration = info.duration;
    info.video[0].rate = FrameRate::new(24, 1);
    info.meta.insert("sequence.first".into(), "1".into());
    info.file_size = (1..=12).map(|k| std::fs::metadata(d.join(format!("q_{k:04}.png"))).unwrap().len()).sum();
    // (the size and the time of a run are those of that version: all of them, and the first)
    let m = p.add_media(MediaItem { name: "q_0005.png".into(), path: d.join("q_0005.png").to_string_lossy().into_owned(), info: info.clone(), ..Default::default() });
    let c = Clip { id: p.new_id(), media: m, name: "q".into(), dur: FrameRate::new(24, 1).from_frame(12), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let s = p.add_sequence(Sequence { rate: FrameRate::new(24, 1), width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    p.active_sequence = s;
    let film = d.join("film.pounce");
    pn_model::serialize::prepare(&p, &film, pn_base::output::Taken::Replace).unwrap().commit(false).unwrap();
    let app = App::new(Engine::new());
    let o = call(&app, "project", json!({"op": "open", "path": film}));
    assert!(o["replaced_media"].is_null(), "{o}");
    let see = |app: &App| (0..12u32).map(|k| shown(app, (k as f64 + 0.5) / 24.0)).collect::<Vec<_>>();
    let all: Vec<u32> = (1..=12).collect();
    assert_eq!(see(&app), all);
    let id = app.engine.doc.snapshot().media.keys().next().copied().unwrap();
    let said = call(&app, "media_get", json!({"ids": [format!("media:{id}")]}));
    assert!(said["items"][0]["replaced"].is_null(), "{said}");
    let o = call(&app, "project", json!({"op": "validate"}));
    assert!(findings(&o).is_empty(), "{o}");
    // what came later does not move it
    put(&d.join("q_0000.png"), 25);
    put(&d.join("q_0013.png"), 26);
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "open", "path": film}));
    assert_eq!(see(&app), all, "pictures that came later are shown");
    // and one that is gone does not either
    std::fs::remove_file(d.join("q_0005.png")).unwrap();
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "open", "path": film}));
    let now = see(&app);
    assert_eq!((now[..4].to_vec(), now[5..].to_vec()), (all[..4].to_vec(), all[5..].to_vec()));
    assert!(!app.engine.doc.snapshot().media[&id].offline, "eleven of them are there");
    // a still that was saved is one, also where eight lie beside it now
    let app = App::new(Engine::new());
    let one = d.join("one");
    std::fs::create_dir_all(&one).unwrap();
    (1..=3).for_each(|k| put(&one.join(format!("s{k}.png")), k));
    let m = import(&app, json!({"paths": [one.join("s2.png")]}));
    lay(&app, &m[0]);
    let film = one.join("film.pounce");
    call(&app, "project", json!({"op": "save_as", "path": film}));
    (4..=12).for_each(|k| put(&one.join(format!("s{k}.png")), k));
    let app = App::new(Engine::new());
    let o = call(&app, "project", json!({"op": "open", "path": film}));
    assert!(o["replaced_media"].is_null(), "{o}");
    assert_eq!((shown(&app, 0.0), shown(&app, 1.0)), (2, 2));
}
/// Folders with any names and numbers: one item per still, one per sequence, each file in exactly one of them, and each shows what it is.
#[test]
fn any_folder() {
    let d = room("any");
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut dice = move |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 33) % n
    };
    for round in 0..25 {
        let w = d.join(round.to_string());
        std::fs::create_dir_all(&w).unwrap();
        // path -> (picture, extension, name before the number, number)
        let mut files: BTreeMap<PathBuf, (u32, String, String, i64)> = BTreeMap::new();
        for _ in 0..1 + dice(4) {
            let ext = ["png", "png", "tif", "exr", "dpx"][dice(5) as usize];
            let stem = ["a", "b_", "c.", "d-v", "e 2 "][dice(5) as usize];
            let pad = dice(5) as usize;
            let mut k = dice(3) as i64 + [0, 7, 97, 996][dice(4) as usize];
            for _ in 0..1 + dice(14) {
                if dice(6) == 0 {
                    k += 1 + dice(3) as i64
                }
                let p = w.join(format!("{stem}{k:0pad$}.{ext}"));
                let c = dice(27) as u32;
                if !files.contains_key(&p) {
                    put(&p, c);
                    files.insert(p, (c, ext.into(), stem.into(), k));
                }
                k += 1;
            }
        }
        for how in [Value::Null, json!(false), json!(true)] {
            let app = App::new(Engine::new());
            let mut a = json!({"paths": [w], "bins": false});
            if !how.is_null() {
                a["as_sequence"] = how.clone()
            }
            let items = import(&app, a);
            let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
            for m in &items {
                let film = m.path.ends_with("exr") || m.path.ends_with("dpx");
                let first = PathBuf::from(&m.path);
                let (_, ext, stem, k0) = files[&first].clone();
                if m.info.is_still() {
                    assert!(seen.insert(first.clone()), "round {round} {how}: {} twice", m.path);
                    lay(&app, m);
                    assert_eq!(shown(&app, 0.5), files[&first].0, "round {round} {how}: {}", m.path);
                } else {
                    assert!(how == json!(true) || (how.is_null() && film), "round {round} {how}: {} is a sequence, nobody asked", m.path);
                    lay(&app, m);
                    let mut last = files[&first].0;
                    for i in 0..frames(m) {
                        let f = files.iter().find(|(p, f)| (f.1.as_str(), f.2.as_str(), f.3) == (ext.as_str(), stem.as_str(), k0 + i) && !seen.contains(*p));
                        match f {
                            Some((p, f)) => {
                                last = f.0;
                                seen.insert(p.clone());
                            }
                            None => assert!(how == json!(true) || film, "round {round} {how}: a hole in {}", m.name),
                        }
                        assert_eq!(shown(&app, (i as f64 + 0.5) / 24.0), last, "round {round} {how}: {} picture {i}", m.name);
                    }
                }
            }
            assert_eq!(seen.len(), files.len(), "round {round} {how}: every file is in one item");
            let o = call(&app, "media_get", json!({"limit": 500}));
            assert!(!o.to_string().contains("\"replaced\""), "round {round} {how}: {o}");
        }
    }
}

// ------------------------------------------------------------------ S3
struct Run {
    d: PathBuf,
    app: Arc<App>,
    m: MediaItem,
}
impl Run {
    fn new(n: &str) -> Run {
        let d = room(n);
        for k in 1..=12 {
            put(&d.join(format!("q_{k:04}.png")), k)
        }
        let app = App::new(Engine::new());
        let m = import(&app, json!({"paths": [d.join("q_%04d.png")]}));
        assert_eq!((m.len(), frames(&m[0])), (1, 12));
        lay(&app, &m[0]);
        call(&app, "project", json!({"op": "save_as", "path": d.join("film.pounce")}));
        Run { m: m[0].clone(), d, app }
    }
    fn file(&self, k: u32) -> PathBuf {
        self.d.join(format!("q_{k:04}.png"))
    }
    /// What the opening says.
    fn again(&mut self) -> Value {
        self.app = App::new(Engine::new());
        call(&self.app, "project", json!({"op": "open", "path": self.d.join("film.pounce")}))
    }
    fn see(&self) -> Vec<u32> {
        call(&self.app, "project_get", json!({}));
        (0..12u32).map(|k| shown(&self.app, (k as f64 + 0.5) / 24.0)).collect()
    }
    fn item(&self) -> Value {
        call(&self.app, "media_get", json!({"ids": [addr(&self.m)]}))["items"][0].clone()
    }
    fn check(&self) -> Value {
        call(&self.app, "render", json!({"op": "check", "job": "job:0"}))
    }
    fn validate(&self) -> Value {
        call(&self.app, "project", json!({"op": "validate"}))
    }
    fn frame(&self, k: u32) -> Value {
        call(&self.app, "frame_get", json!({"op": "frame", "at": [format!("{}f", k - 1)]}))["frames"][0].clone()
    }
}
const ALL: [u32; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
/// It is there with no word about it.
fn quiet(r: &Run) {
    assert_eq!(r.see(), ALL);
    let i = r.item();
    assert!(i["replaced"].is_null() && i["sequence"]["missing"].is_null(), "{i}");
    let f = findings(&r.validate());
    assert!(f.is_empty(), "{f:?}");
}
#[test]
fn a_member_that_is_gone() {
    let mut r = Run::new("gone");
    quiet(&r);
    for k in [6u32, 1, 12] {
        for later in [false, true] {
            std::fs::remove_file(r.file(k)).unwrap();
            if later {
                let o = r.again();
                assert_eq!(o["offline_media"], json!([]), "{o}");
                // also where nothing is known but the path
                let text = std::fs::read_to_string(r.d.join("film.pounce")).unwrap();
                assert!(!pn_model::serialize::project_from_str(&text, None).unwrap().media[&r.m.id].offline);
            }
            let now = r.see();
            for i in ALL.into_iter().filter(|i| *i != k) {
                assert_eq!(now[i as usize - 1], i, "{k} is gone, in another session {later}: {now:?}");
            }
            assert_eq!(now[k as usize - 1], if k == 1 { 2 } else { k - 1 }, "the neighbour stands in");
            let i = r.item();
            assert!(!i["offline"].as_bool().unwrap_or(false), "{i}");
            assert_eq!(i["sequence"]["missing"], json!([format!("q_{k:04}.png")]), "{i}");
            assert!(i["replaced"].as_str().is_some_and(|s| s.contains(&format!("q_{k:04}.png")) && s.contains("missing")), "{i}");
            let o = r.frame(k);
            assert!(o["damage"].to_string().contains("missing"), "{o}");
            let o = call(&r.app, "frame_get", json!({"op": "frame", "at": [format!("{}f", k - 1)]}));
            assert!(o["warnings"].to_string().contains("is missing"), "{o}");
            for o in [r.check(), r.validate()] {
                let f = o["findings"].as_array().unwrap().iter().find(|f| f.to_string().contains(&format!("q_{k:04}.png")));
                assert!(f.is_some_and(|f| f["level"] == "error") && o["ok"] == json!(false), "{o}");
            }
            assert!(call(&r.app, "media_relink", json!({"op": "list"}))["replaced"].to_string().contains("missing"));
            put(&r.file(k), k);
            if later {
                r.again();
            }
            let now = r.see();
            assert_eq!(now, ALL, "it is there again");
        }
    }
}
#[test]
fn a_member_that_is_replaced() {
    for way in ["over", "into", "quiet", "new"] {
        let mut r = Run::new(&format!("replaced-{way}"));
        quiet(&r);
        let f = r.file(6);
        let time = std::fs::metadata(&f).unwrap().modified().unwrap();
        let beside = r.d.join("beside.png");
        match way {
            "over" => {
                put(&beside, 20);
                std::fs::rename(&beside, &f).unwrap()
            }
            "into" => {
                put(&beside, 20);
                std::fs::write(&f, std::fs::read(&beside).unwrap()).unwrap()
            }
            "quiet" => {
                put(&beside, 20);
                let (mut a, mut b) = (std::fs::read(&f).unwrap(), std::fs::read(&beside).unwrap());
                // (what comes behind the end of a PNG is not read)
                let n = a.len().max(b.len());
                (a.resize(n, 0), b.resize(n, 0));
                std::fs::write(&f, &a).unwrap();
                std::fs::File::options().write(true).open(&f).unwrap().set_modified(time).unwrap();
                call(&r.app, "media_relink", json!({"op": "set", "id": addr(&r.m), "path": r.d.join("q_0001.png")}));
                quiet(&r);
                call(&r.app, "project", json!({"op": "save"}));
                std::fs::write(&f, &b).unwrap();
                std::fs::File::options().write(true).open(&f).unwrap().set_modified(time).unwrap();
            }
            _ => {
                std::fs::remove_file(&f).unwrap();
                put(&f, 20)
            }
        }
        let want: Vec<u32> = ALL.into_iter().map(|k| if k == 6 { 20 } else { k }).collect();
        for session in ["the same", "the next"] {
            assert_eq!(r.see(), want, "{way}, {session} session");
            let i = r.item();
            assert_eq!(i["sequence"]["replaced"], json!(["q_0006.png"]), "{way}, {session}: {i}");
            let o = r.frame(6);
            assert!(o["damage"].is_null(), "{o}");
            for o in [r.check(), r.validate()] {
                let f = o["findings"].as_array().unwrap().iter().find(|f| f.to_string().contains("q_0006.png"));
                assert!(f.is_some_and(|f| f["kind"] == "replaced" && f["level"] == "warning"), "{way}: {o}");
            }
            r.again();
        }
        // taken as it is
        call(&r.app, "media_relink", json!({"op": "set", "id": addr(&r.m), "path": r.d.join("q_0001.png")}));
        assert_eq!(r.see(), want);
        assert!(r.item()["replaced"].is_null(), "{}", r.item());
    }
}
#[test]
fn a_member_that_is_no_picture() {
    let mut r = Run::new("junk");
    quiet(&r);
    std::fs::write(r.file(6), b"this is no picture at all").unwrap();
    for session in ["the same", "the next"] {
        let now = r.see();
        assert!(now[5] == 5 || now[5] == 7, "a neighbour: {now:?}");
        assert_eq!((now[4], now[6]), (5, 7));
        let i = r.item();
        assert_eq!(i["sequence"]["unreadable"], json!(["q_0006.png"]), "{session}: {i}");
        let o = r.frame(6);
        assert!(o["damage"].to_string().contains("q_0006.png"), "{session}: {o}");
        for o in [r.check(), r.validate()] {
            let f = o["findings"].as_array().unwrap().iter().find(|f| f.to_string().contains("q_0006.png"));
            assert!(f.is_some_and(|f| f["level"] == "error"), "{session}: {o}");
        }
        r.again();
    }
}
/// A render of a part that does not show it is not kept from being made.
#[test]
fn a_range_without_what_is_gone() {
    let r = Run::new("range");
    std::fs::remove_file(r.file(6)).unwrap();
    let check = |from: &str, to: &str, conceal: bool| {
        let set = if conceal { json!({"damaged": "conceal"}) } else { json!({}) };
        let j = call(&r.app, "render", json!({"op": "add", "start": false, "path": r.d.join(format!("{from}{conceal}.mov")), "from": from, "to": to, "settings": set}))["job"].clone();
        let o = call(&r.app, "render", json!({"op": "check", "job": j}));
        let f: Vec<String> = o["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "missing").map(|f| f["level"].as_str().unwrap().to_string()).collect();
        (f, o["ok"].as_bool().unwrap())
    };
    assert_eq!(check("0f", "5f", false), (vec!["warning".to_string()], true));
    assert_eq!(check("3f", "8f", false), (vec!["error".to_string()], false));
    assert_eq!(check("6f", "12f", false), (vec!["warning".to_string()], true));
    assert_eq!(check("0f", "12f", true), (vec!["warning".to_string()], true));
}
/// The last ones are gone: it is as long as it was, and it is said; new ones are said and not taken.
#[test]
fn the_end_and_what_is_new() {
    let mut r = Run::new("end");
    for k in 10..=12 {
        std::fs::remove_file(r.file(k)).unwrap()
    }
    for _ in 0..2 {
        let now = r.see();
        assert_eq!((now[..9].to_vec(), now[9..].to_vec()), (ALL[..9].to_vec(), vec![9, 9, 9]));
        assert_eq!(r.item()["sequence"]["missing"].as_array().map(Vec::len), Some(3), "{}", r.item());
        assert_eq!(r.check()["ok"], json!(false));
        let deep = call(&r.app, "render", json!({"op": "check", "job": "job:0", "deep": true}));
        assert_eq!(deep["ok"], json!(false), "{deep}");
        r.again();
    }
    (10..=15).for_each(|k| put(&r.file(k), k));
    for _ in 0..2 {
        assert_eq!(r.see(), ALL);
        let i = r.item();
        assert_eq!(i["sequence"]["new"], json!(["q_0013.png", "q_0014.png", "q_0015.png"]), "{i}");
        for o in [r.check(), r.validate()] {
            assert!(o["findings"].to_string().contains("q_0013.png") && o["ok"] == json!(true), "{o}");
        }
        r.again();
    }
    // naming it again takes them
    let o = call(&r.app, "media_relink", json!({"op": "set", "id": addr(&r.m), "path": r.d.join("q_0001.png")}));
    assert_eq!(r.item()["sequence"]["pictures"], json!(15), "{o} {}", r.item());
    assert!(r.item()["sequence"]["new"].is_null());
    assert_eq!(r.item()["name"], "q_0001-0015.png");
}
/// A hole is said at the import, and what lies in it later is read.
#[test]
fn a_hole_at_the_import() {
    let d = room("hole");
    for k in (1..=12).filter(|k| *k != 4) {
        put(&d.join(format!("q_{k:04}.png")), k)
    }
    let app = App::new(Engine::new());
    let o = call(&app, "media_import", json!({"paths": [d], "as_sequence": true}));
    assert!(o["imported"].as_array().unwrap().len() == 1 && o["imported"][0]["sequence"]["missing"] == json!(["q_0004.png"]), "{o}");
    let m = MediaItem::clone(app.engine.doc.snapshot().media.values().next().unwrap());
    lay(&app, &m);
    assert_eq!(shown(&app, 3.5 / 24.0), 3);
    assert!(call(&app, "frame_get", json!({"op": "frame", "at": ["3f"]}))["frames"][0]["damage"].to_string().contains("q_0004.png"));
    put(&d.join("q_0004.png"), 4);
    call(&app, "project_get", json!({}));
    assert_eq!(shown(&app, 3.5 / 24.0), 4, "read as it is now");
    assert_eq!(call(&app, "media_get", json!({"ids": [addr(&m)]}))["items"][0]["sequence"]["missing"], Value::Null);
}
/// What lies in the package of a project is what it is made of.
#[test]
fn an_archive_has_all_of_them() {
    let r = Run::new("archive");
    let to = r.d.join("archive");
    call(&r.app, "project", json!({"op": "archive", "path": to}));
    let film = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "pounce")).unwrap();
    for k in 1..=12 {
        std::fs::remove_file(r.file(k)).unwrap()
    }
    let app = App::new(Engine::new());
    let o = call(&app, "project", json!({"op": "open", "path": film}));
    assert!(o["replaced_media"].is_null(), "{o}");
    assert_eq!((0..12u32).map(|k| shown(&app, (k as f64 + 0.5) / 24.0)).collect::<Vec<_>>(), ALL);
}
/// Moved to another place: found by what it is.
#[test]
fn a_sequence_that_moved() {
    let r = Run::new("moved");
    let to = r.d.join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    (1..=12).for_each(|k| std::fs::rename(r.file(k), to.join(format!("q_{k:04}.png"))).unwrap());
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "open", "path": r.d.join("film.pounce")}));
    assert!(app.engine.doc.snapshot().media[&r.m.id].offline);
    let o = call(&app, "media_relink", json!({"op": "auto", "folders": [to]}));
    assert_eq!(o["relinked"].as_array().map(Vec::len), Some(1), "{o}");
    assert_eq!((0..12u32).map(|k| shown(&app, (k as f64 + 0.5) / 24.0)).collect::<Vec<_>>(), ALL);
    // what lay beside it in the old place is not what lies beside it here
    let r = Run::new("moved-beside");
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [r.file(1), r.file(2), r.file(3)], "as_sequence": true}));
    let to = r.d.join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    (1..=3).for_each(|k| std::fs::rename(r.file(k), to.join(format!("q_{k:04}.png"))).unwrap());
    let o = call(&app, "media_relink", json!({"op": "auto", "folders": [to]}));
    assert_eq!(o["relinked"].as_array().map(Vec::len), Some(1), "{o}");
    put(&to.join("q_0004.png"), 4);
    assert_eq!(parts_of(&app, &m[0])["new"], json!(["q_0004.png"]), "{}", parts_of(&app, &m[0]));
}
/// Of the same size and with the same ends, written while it is open: the picture follows, and it is said as of any recording.
#[test]
fn a_member_that_is_written_to() {
    let d = room("written");
    // (nothing is packed in a DPX: only the middle of these is different)
    let dpx = |p: &Path, mid: u32| {
        let (w, h) = (320u32, 400u32);
        let px = (0..w * h).map(|i| if (100..300).contains(&(i / w)) { colour(mid) } else { colour(0) }).collect();
        pn_media::save_image(p, &pn_media::Image { w, h, px, color_space: "rec709".into() }, ImageFormat::Dpx10, 1.0).unwrap()
    };
    let f = |k: u32| d.join(format!("shot.{k:04}.dpx"));
    (1..=5).for_each(|k| dpx(&f(k), k));
    let (a, b) = (std::fs::read(f(2)).unwrap(), std::fs::read(f(3)).unwrap());
    assert!(a.len() == b.len() && a[..1 << 16] == b[..1 << 16] && a[a.len() - (1 << 16)..] == b[b.len() - (1 << 16)..] && a != b);
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d]}));
    assert_eq!((m.len(), frames(&m[0])), (1, 5));
    lay(&app, &m[0]);
    let see = |k: u32| shown(&app, (k as f64 - 0.5) / 24.0);
    assert_eq!((see(2), see(3)), (2, 3));
    call(&app, "project_get", json!({}));
    std::fs::write(f(3), &a).unwrap();
    call(&app, "project_get", json!({}));
    assert_eq!((see(2), see(3), see(4)), (2, 2, 4));
    let i = call(&app, "media_get", json!({"ids": [addr(&m[0])]}))["items"][0].clone();
    assert!(i["replaced"].as_str().is_some_and(|t| t.contains("written") && t.contains("shot.0003.dpx")), "{i}");
    assert_eq!(i["sequence"]["written"], json!(["shot.0003.dpx"]), "{i}");
}
/// The same file as a still and as the first picture of a sequence, in one picture.
#[test]
fn a_still_and_a_sequence_of_one_file() {
    let d = room("both");
    (1..=9).for_each(|k| put(&d.join(format!("q_{k}.png")), k));
    let app = App::new(Engine::new());
    let run = import(&app, json!({"paths": [d.join("q_%d.png")]}));
    let still = import(&app, json!({"paths": [d.join("q_1.png")]}));
    assert_eq!((run.len(), still.len(), run[0].path.clone()), (1, 1, still[0].path.clone()));
    lay(&app, &run[0]);
    let s = app.engine.active().unwrap().id;
    let (clip, _) = app
        .engine
        .doc
        .edit("above", "", |p| {
            let id = p.new_id();
            let c = Clip { id, media: still[0].id, name: "s".into(), dur: Time::SECOND, ..Default::default() };
            let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
            p.seq_mut(s)?.video.push(Arc::new(t));
            Ok((id, ()))
        })
        .unwrap();
    call(&app, "param_set", json!({"target": format!("clip:{clip}"), "values": {"zoom": 0.5}}));
    for k in 0..9u32 {
        let s = app.engine.active().unwrap();
        let img = app.engine.render_frame(&s, Time::from_secs((k as f64 + 0.5) / 24.0), &pn_render::RenderOpts::new(64, 36)).unwrap();
        assert_eq!((which(img.px[18 * 64 + 32]), which(img.px[64 + 1])), (1, k + 1), "picture {k}");
    }
    // the sequence under the name of another of its pictures, as the old rule did
    let five = import(&app, json!({"paths": [d.join("q_5.png")]}));
    app.engine
        .doc
        .edit("old", "", |p| {
            p.media_mut(run[0].id)?.path = d.join("q_5.png").to_string_lossy().into_owned();
            let s = p.active_sequence;
            let c = p.seq_mut(s)?.clip_mut(clip).context("no clip")?;
            c.media = five[0].id;
            Ok(())
        })
        .unwrap();
    for k in 0..9u32 {
        let s = app.engine.active().unwrap();
        let img = app.engine.render_frame(&s, Time::from_secs((k as f64 + 0.5) / 24.0), &pn_render::RenderOpts::new(64, 36)).unwrap();
        assert_eq!((which(img.px[18 * 64 + 32]), which(img.px[64 + 1])), (5, k + 1), "picture {k}, the old name");
    }
    // the small pictures of a timeline
    let (p, s) = (app.engine.doc.snapshot(), app.engine.active().unwrap());
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let img = loop {
        if let Some(x) = app.engine.thumbs.timeline(77, &p, &s, Time::ZERO, None, 36, pn_engine::thumbs::Prio::Pointer) {
            break pn_render::output::read_image(&pn_gpu::gpu().background, &x, "srgb").unwrap();
        }
        assert!(std::time::Instant::now() < end, "no small picture");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let at = |x: u32, y: u32| which(img.px[(y * img.w + x) as usize]);
    assert_eq!((at(img.w / 2, img.h / 2), at(1, 1)), (5, 1), "small, the old name");
    // the small ones as well
    let px = |m: &MediaItem, t: f64| {
        let (w, h, x) = pn_media::thumbnail_as(Path::new(&m.path), 0, Time::from_secs(t), 64, 36, true, &m.source()).unwrap();
        let i = ((h / 2 * w + w / 2) * 4) as usize;
        [x[i + 2], x[i + 1], x[i], 255].map(|v| v as f32 / 255.0)
    };
    for k in [0u32, 4, 8] {
        let t = (k as f64 + 0.5) / 24.0;
        assert_eq!((which(px(&run[0], t)), which(px(&still[0], t))), (k + 1, 1));
    }
}
#[test]
fn an_import_says_what_it_made() {
    let d = room("says");
    (1..=12).for_each(|k| put(&d.join(format!("slide_{k:02}.png")), k));
    (1..=3).for_each(|k| put(&d.join(format!("x.{k:04}.exr")), k));
    let app = App::new(Engine::new());
    let o = call(&app, "media_import", json!({"paths": [d]}));
    assert!(o["notes"].to_string().contains("slide_01.png to slide_12.png are 12 stills"), "{o}");
    assert!(!o["notes"].to_string().contains("x.0001"), "{o}");
    let seq: Vec<&Value> = o["imported"].as_array().unwrap().iter().filter(|m| !m["sequence"].is_null()).collect();
    assert!(seq.len() == 1 && seq[0]["name"] == "x.0001-0003.exr" && seq[0]["sequence"] == json!({"pictures": 3, "first": "x.0001.exr", "last": "x.0003.exr"}), "{o}");
    // nothing is said where nothing is made
    let o = call(&app, "media_import", json!({"paths": [d]}));
    assert!(o["imported"].as_array().unwrap().is_empty() && o["notes"].is_null() && o["existing"].as_array().unwrap().len() == 13, "{o}");
    // a pattern that is to be stills is refused, and a pattern of nothing
    for a in [json!({"paths": [d.join("slide_%02d.png")], "as_sequence": false}), json!({"paths": [d.join("none_%04d.png")]})] {
        assert!(app.call(&Ctx::none(), "media_import", a.clone()).is_err(), "{a}");
    }
    // rehearsed
    let app = App::new(Engine::new());
    let o = call(&app, "media_import", json!({"paths": [d], "as_sequence": true, "dry_run": true}));
    assert!(o["imported"].as_array().unwrap().len() == 2 && app.engine.doc.snapshot().media.is_empty(), "{o}");
}
/// An item of the old rule knows what its pictures were when they were first looked at in a session.
#[test]
fn the_old_rule_follows_what_is_replaced() {
    let mut r = Run::new("old-follows");
    let film = r.d.join("film.pounce");
    // as it was saved before members were remembered
    let mut p = pn_model::serialize::load_project(&film).unwrap();
    let m = Arc::make_mut(p.media.get_mut(&r.m.id).unwrap());
    m.info.members = Members::default();
    m.info.fingerprint = pn_media::fingerprint(&r.file(1)).unwrap();
    m.path = r.file(5).to_string_lossy().into_owned();
    pn_model::serialize::prepare(&p, &film, pn_base::output::Taken::Replace).unwrap().commit(false).unwrap();
    assert!(!std::fs::read_to_string(&film).unwrap().contains("\"members\""));
    r.again();
    quiet(&r);
    put(&r.file(6), 20);
    let want: Vec<u32> = ALL.into_iter().map(|k| if k == 6 { 20 } else { k }).collect();
    assert_eq!(r.see(), want);
    assert_eq!(r.item()["sequence"]["replaced"], json!(["q_0006.png"]), "{}", r.item());
    std::fs::remove_file(r.file(1)).unwrap();
    assert_eq!(r.see()[1..], want[1..]);
    assert_eq!(r.item()["sequence"]["missing"], json!(["q_0001.png"]), "{}", r.item());
    assert!(!r.app.engine.doc.snapshot().media[&r.m.id].offline);
    put(&r.file(1), 1);
    put(&r.file(6), 6);
    assert_eq!(r.see(), ALL);
    let i = r.item();
    assert!(i["sequence"]["missing"].is_null() && i["sequence"]["replaced"].is_null(), "{i}");
    // saving does not make it something else
    call(&r.app, "project", json!({"op": "save"}));
    r.again();
    quiet(&r);
}
/// What was measured of a picture that was replaced is not used; it is the same for small pictures and everything kept by the stamp of the media. A rendered
/// picture is kept by the file that is seen in it (a time-lapse plays from the cache): another file, or one that is gone or comes, is another picture at once,
/// before anybody has looked at the item again.
#[test]
fn what_is_kept_is_of_the_pictures_that_are_there() {
    let r = Run::new("stamp");
    let stamp = |r: &Run| {
        call(&r.app, "project_get", json!({}));
        let m = r.app.engine.doc.snapshot().media[&r.m.id].clone();
        (m.info.stamp(), m.info.fingerprint)
    };
    // what rendered pictures are kept by, those of q_0003, q_0007 and q_0008
    let kept = |r: &Run| {
        // (a file is looked at twice a second at most)
        std::thread::sleep(std::time::Duration::from_millis(700));
        let (p, q) = (r.app.engine.doc.snapshot(), r.app.engine.active().unwrap());
        [3u32, 7, 8].map(|k| {
            let plan = pn_render::Plan::build(&p, &q, Time::from_secs((k as f64 - 0.5) / 24.0), &pn_render::RenderOpts::new(64, 36));
            plan.identity().unwrap_or_else(|e| panic!("q_{k:04} cannot be kept: {e:?}")).key
        })
    };
    let (one, a) = (stamp(&r), kept(&r));
    assert!(a[0] != a[1] && a[1] != a[2]);
    put(&r.file(7), 22);
    let b = kept(&r);
    assert!(b[1] != a[1] && (b[0], b[2]) == (a[0], a[2]), "another picture in its place is another one, and nothing else is");
    let two = stamp(&r);
    assert!(two.0 != one.0 && two.1 != one.1);
    let b = kept(&r);
    std::fs::remove_file(r.file(8)).unwrap();
    let c = kept(&r);
    assert!(c[2] != b[2] && (c[0], c[1]) == (b[0], b[1]), "one that is gone: the one before it stands in for it");
    let three = stamp(&r);
    assert!(three.0 != two.0 && three.1 != two.1);
    let c = kept(&r);
    put(&r.file(7), 7);
    put(&r.file(8), 8);
    let d = kept(&r);
    assert!(d[0] == c[0] && d[1] != c[1] && d[2] != c[2], "one that comes again");
    assert_eq!(stamp(&r).1, one.1, "the same pictures");
    // none that can be read: also that is another state of it
    let four = stamp(&r);
    (1..=12).for_each(|k| std::fs::write(r.file(k), b"none").unwrap());
    let five = stamp(&r);
    assert!(five.0 != four.0 && five.0 != one.0);
}
/// What measures pictures measures those of the sequence.
#[test]
fn a_sequence_is_measured() {
    let r = Run::new("measured");
    let o = call(&r.app, "media_analyze", json!({"op": "quality", "ids": [addr(&r.m)], "step": 1}));
    let x = &o["results"][0];
    assert_eq!((&x["range"]["last"], &x["shots"][0]["last"]), (&json!(11), &json!(11)), "{o}");
    // and what the story tools know of it is of all of them
    let m = r.app.engine.doc.snapshot().media[&r.m.id].clone();
    let shelf = pn_story::facts::Shelf(r.d.join("shelf"));
    assert_eq!(shelf.get(&m, &pn_vision::frames::Ctl::NONE).unwrap().frames, 12);
}
/// The first answer after it happened says it, once; so does the opening of a project of which it happened while nobody had it open.
#[test]
fn the_next_answer_says_it() {
    let mut r = Run::new("news");
    let news = |r: &Run| call(&r.app, "project_get", json!({}))["replaced_media"].clone();
    assert!(news(&r).is_null());
    put(&r.file(6), 20);
    std::fs::remove_file(r.file(7)).unwrap();
    let o = news(&r);
    assert!(o[0]["why"].as_str().is_some_and(|t| t.contains("q_0006.png is another") && t.contains("q_0007.png is missing")), "{o}");
    assert!(news(&r).is_null(), "once");
    r.app = App::new(Engine::new());
    let o = call(&r.app, "project", json!({"op": "open", "path": r.d.join("film.pounce")}));
    assert!(o["replaced_media"][0]["why"].as_str().is_some_and(|t| t.contains("q_0006.png")), "{o}");
    // what came is no news of its own, and is found where one looks
    let mut r = Run::new("news-new");
    put(&r.file(13), 13);
    assert!(news(&r).is_null());
    assert_eq!(r.item()["sequence"]["new"], json!(["q_0013.png"]));
    r.again();
    assert_eq!(r.item()["sequence"]["new"], json!(["q_0013.png"]));
}
/// A sequence that was named in part: what lies beside it is not new, and what comes behind that is.
#[test]
fn what_lay_beside_it_is_not_new() {
    let d = room("beside");
    (1..=9).for_each(|k| put(&d.join(format!("q_{k}.png")), k));
    let app = App::new(Engine::new());
    let some: Vec<PathBuf> = (3..=6).map(|k| d.join(format!("q_{k}.png"))).collect();
    let m = import(&app, json!({"paths": some, "as_sequence": true}));
    let new = || {
        call(&app, "project_get", json!({}));
        call(&app, "media_get", json!({"ids": [addr(&m[0])]}))["items"][0]["sequence"]["new"].clone()
    };
    assert!(new().is_null(), "{}", new());
    put(&d.join("q_10.png"), 10);
    put(&d.join("q_0.png"), 12);
    assert_eq!(new(), json!(["q_0.png", "q_10.png"]));
    // from the same picture on, and further than what was named: another item
    let some: Vec<PathBuf> = (0..=2).map(|k| d.join(format!("q_{k}.png"))).collect();
    let part = import(&app, json!({"paths": some, "as_sequence": true}));
    assert_eq!((part.len(), frames(&part[0])), (1, 3));
    // the whole of them is another item
    let all = import(&app, json!({"paths": [d], "as_sequence": true}));
    assert_eq!((all.len(), frames(&all[0])), (1, 11));
}
/// One of them was gone before anybody remembered what it was: what comes back is what was there, for all that is known.
#[test]
fn the_old_rule_with_one_that_was_gone() {
    let mut r = Run::new("old-gone");
    let film = r.d.join("film.pounce");
    let d = r.d.join("elsewhere");
    std::fs::create_dir_all(&d).unwrap();
    (1..=12).filter(|k| *k != 5).for_each(|k| put(&d.join(format!("q_{k:04}.png")), k));
    let mut p = pn_model::serialize::load_project(&film).unwrap();
    let m = Arc::make_mut(p.media.get_mut(&r.m.id).unwrap());
    m.info.members = Members::default();
    m.path = d.join("q_0003.png").to_string_lossy().into_owned();
    pn_model::serialize::prepare(&p, &film, pn_base::output::Taken::Replace).unwrap().commit(false).unwrap();
    r.again();
    let now = r.see();
    assert_eq!((now[4], r.item()["sequence"]["missing"].clone()), (4, json!(["q_0005.png"])), "{}", r.item());
    put(&d.join("q_0005.png"), 5);
    assert_eq!(r.see(), ALL);
    assert!(r.item()["sequence"]["replaced"].is_null() && r.item()["sequence"]["missing"].is_null(), "{}", r.item());
    put(&d.join("q_0009.png"), 20);
    assert_eq!(r.see()[8], 20);
    assert_eq!(r.item()["sequence"]["replaced"], json!(["q_0009.png"]), "{}", r.item());
}
/// Copied to another place by the program: the same item, with all of its pictures, and no other recording.
#[test]
fn a_sequence_that_is_managed() {
    let r = Run::new("managed");
    let to = r.d.join("Media");
    let before = r.app.engine.doc.snapshot().media[&r.m.id].clone();
    let o = call(&r.app, "media_manage", json!({"op": "copy", "to": to, "ids": [addr(&r.m)]}));
    let m = r.app.engine.doc.snapshot().media[&r.m.id].clone();
    assert!(m.path.starts_with(&*to.to_string_lossy()) && frames(&m) == 12 && m.info.fingerprint == before.info.fingerprint, "{o} {}", m.path);
    (1..=12).for_each(|k| std::fs::remove_file(r.file(k)).unwrap());
    quiet(&r);
    // and what is in a package of it
    let to = r.d.join("Package");
    call(&r.app, "project_package", json!({"op": "archive", "path": to}));
    let film = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "pounce")).unwrap();
    let mut r = r;
    std::fs::remove_dir_all(r.d.join("Media")).unwrap();
    r.app = App::new(Engine::new());
    call(&r.app, "project", json!({"op": "open", "path": film}));
    quiet(&r);
}
/// A folder that was copied with its pictures works with its own copy of them; where that is another sequence, with those of the old place.
#[test]
fn a_copied_folder_has_its_own_pictures() {
    let r = Run::new("copied");
    let copy = |n: &str| {
        let d = r.d.parent().unwrap().join(format!("{}-{n}", r.d.file_name().unwrap().to_string_lossy()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::read_dir(&r.d).unwrap().flatten().filter(|e| e.path().is_file()).for_each(|e| drop(std::fs::copy(e.path(), d.join(e.file_name())).unwrap()));
        d
    };
    let open = |d: &Path| {
        let app = App::new(Engine::new());
        call(&app, "project", json!({"op": "open", "path": d.join("film.pounce")}));
        let m = app.engine.doc.snapshot().media[&r.m.id].clone();
        (m.path.clone(), m.offline, (0..12u32).map(|k| shown(&app, (k as f64 + 0.5) / 24.0)).collect::<Vec<_>>())
    };
    let own = copy("own");
    assert_eq!(open(&own), (own.join("q_0001.png").to_string_lossy().into_owned(), false, ALL.to_vec()));
    // a picture of it is another one
    let other = copy("other");
    put(&other.join("q_0009.png"), 20);
    assert_eq!(open(&other), (r.file(1).to_string_lossy().into_owned(), false, ALL.to_vec()));
    // the first is not there, the others are
    let less = copy("less");
    std::fs::remove_file(less.join("q_0001.png")).unwrap();
    assert_eq!(open(&less).0, less.join("q_0001.png").to_string_lossy());
    // nor is the old place
    (1..=12).for_each(|k| std::fs::remove_file(r.file(k)).unwrap());
    assert_eq!(open(&less), (less.join("q_0001.png").to_string_lossy().into_owned(), false, [&[2][..], &ALL[1..]].concat()));
    for d in [own, other, less] {
        std::fs::remove_dir_all(d).unwrap()
    }
}

// ------------------------------------------------------------------ round 9
/// What lies at a place of the picture, as `which` says it; None: black, or nothing.
fn at(app: &App, secs: f64, x: f64, y: f64) -> Option<u32> {
    let s = app.engine.active().unwrap();
    let (w, h) = (320u32, 180u32);
    let img = app.engine.render_frame(&s, Time::from_secs(secs), &pn_render::RenderOpts::new(w, h)).unwrap();
    let px = img.px[((y * h as f64) as u32 * w + (x * w as f64) as u32) as usize];
    (px[0] + px[1] + px[2] > 0.1).then(|| which(px))
}
/// T2: a picture of another shape is shown whole and undistorted inside of the shape of the first, and that is said.
#[test]
fn pictures_of_another_shape() {
    let d = room("shape");
    // 3 stands upright, 5 is twice as wide, 6 is larger and of the same shape
    for (k, w, h) in [(1, 64, 36), (2, 64, 36), (3, 36, 64), (4, 64, 36), (5, 128, 36), (6, 128, 72), (7, 64, 36)] {
        put_as(&d.join(format!("q_{k:04}.png")), k, w, h)
    }
    let app = App::new(Engine::new());
    let o = call(&app, "media_import", json!({"paths": [d.join("q_%04d.png")]}));
    let m = MediaItem::clone(app.engine.doc.snapshot().media.values().next().unwrap());
    let want = json!(["q_0003.png (36 x 64)", "q_0005.png (128 x 36)"]);
    assert_eq!(o["imported"][0]["sequence"]["other_shape"], want, "{o}");
    assert!(o["notes"].to_string().contains("q_0003.png"), "{o}");
    assert_eq!(m.info.meta.get("sequence.shapes").map(String::as_str), Some("2:36x64,4:128x36"));
    lay(&app, &m);
    let t = |k: u32| (k as f64 - 0.5) / 24.0;
    for k in [1, 2, 4, 6, 7] {
        assert_eq!([at(&app, t(k), 0.02, 0.02), at(&app, t(k), 0.5, 0.5), at(&app, t(k), 0.98, 0.98)], [Some(k); 3], "{k}");
    }
    // upright: as high as the frame, (36 / 64) / (64 / 36) = 0.316 of its width, in the middle
    assert_eq!([0.30, 0.36, 0.5, 0.64, 0.70].map(|x| at(&app, t(3), x, 0.5)), [None, Some(3), Some(3), Some(3), None]);
    assert_eq!([0.02, 0.98].map(|y| at(&app, t(3), 0.5, y)), [Some(3); 2]);
    // wide: as wide as the frame, half as high
    assert_eq!([0.2, 0.28, 0.5, 0.72, 0.8].map(|y| at(&app, t(5), 0.5, y)), [None, Some(5), Some(5), Some(5), None]);
    assert_eq!([0.02, 0.98].map(|x| at(&app, t(5), x, 0.5)), [Some(5); 2]);
    // the small ones as well
    let (w, h, x) = pn_media::thumbnail_as(Path::new(&m.path), 0, Time::from_secs(t(3)), 64, 36, true, &m.source()).unwrap();
    let px = |fx: f64| {
        let i = ((h / 2 * w + (fx * w as f64) as u32) * 4) as usize;
        x[i] as u32 + x[i + 1] as u32 + x[i + 2] as u32
    };
    assert!((w, h) == (64, 36) && px(0.2) < 30 && px(0.5) > 100 && px(0.8) < 30, "{w} x {h}");
    // said
    let i = call(&app, "media_get", json!({"ids": [addr(&m)]}))["items"][0].clone();
    assert_eq!(i["sequence"]["other_shape"], want, "{i}");
    for o in [call(&app, "render", json!({"op": "check", "job": "job:0"})), call(&app, "project", json!({"op": "validate"}))] {
        let f = o["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "shape" && f.to_string().contains("q_0003.png"));
        assert!(f.is_some_and(|f| f["level"] == "warning") && o["ok"] == json!(true), "{o}");
    }
    let frame = |k: u32| call(&app, "frame_get", json!({"op": "frame", "at": [format!("{}f", k - 1)]}));
    assert!(frame(3)["warnings"].to_string().contains("q_0003.png") && frame(5)["warnings"].to_string().contains("128 x 36"), "{}", frame(3));
    assert!(frame(4)["warnings"].is_null() && frame(6)["warnings"].is_null(), "{}", frame(4));
    call(&app, "project", json!({"op": "save_as", "path": d.join("film.pounce")}));
    // of a project from before it was kept
    let mut p = pn_model::serialize::load_project(&d.join("film.pounce")).unwrap();
    Arc::make_mut(p.media.get_mut(&m.id).unwrap()).info.meta.retain(|k, _| k != "sequence.shapes");
    pn_model::serialize::prepare(&p, &d.join("old.pounce"), pn_base::output::Taken::Replace).unwrap().commit(false).unwrap();
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "open", "path": d.join("old.pounce")}));
    let i = call(&app, "media_get", json!({"ids": [addr(&m)]}))["items"][0].clone();
    assert!(i["sequence"]["other_shape"].to_string().contains("q_0003.png (36 x 64)"), "{i}");
    // what comes later is said as well, also in the next session
    put_as(&d.join("q_0007.png"), 7, 36, 64);
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "open", "path": d.join("film.pounce")}));
    let i = call(&app, "media_get", json!({"ids": [addr(&m)]}))["items"][0].clone();
    assert!(i["sequence"]["other_shape"].to_string().contains("q_0007.png (36 x 64)"), "{i}");
    assert_eq!([0.30, 0.5, 0.70].map(|x| at(&app, t(7), x, 0.5)), [None, Some(7), None]);
}
/// T3: two names of one file are two pictures of a sequence, and one still.
#[test]
fn one_file_under_several_names() {
    for link in ["hard", "soft"] {
        let d = room(&format!("links-{link}"));
        let tie = |a: &Path, b: &Path| if link == "hard" { std::fs::hard_link(a, b).unwrap() } else { std::os::unix::fs::symlink(a, b).unwrap() };
        let f = |k: u32| d.join(format!("q_{k:04}.png"));
        (1..=8).for_each(|k| put(&f(k), k));
        (9..=10).for_each(|k| tie(&f(8), &f(k)));
        let e = |k: u32| d.join(format!("x.{k:04}.exr"));
        [1, 2, 3, 6].into_iter().for_each(|k| put(&e(k), k));
        (4..=5).for_each(|k| tie(&e(3), &e(k)));
        for paths in [json!([d]), json!((1..=10).map(f).chain((1..=6).map(e)).collect::<Vec<_>>())] {
            let app = App::new(Engine::new());
            let m = import(&app, json!({"paths": paths, "as_sequence": true, "bins": false}));
            let shape: BTreeMap<String, i64> = m.iter().map(|m| (m.name.clone(), frames(m))).collect();
            assert_eq!(shape, BTreeMap::from([("q_0001-0010.png".to_string(), 10), ("x.0001-0006.exr".to_string(), 6)]), "{link}");
            lay(&app, m.iter().find(|m| m.name.starts_with('q')).unwrap());
            assert_eq!((0..10u32).map(|k| shown(&app, (k as f64 + 0.5) / 24.0)).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6, 7, 8, 8, 8]);
            assert!(m.iter().all(|m| parts_of(&app, m)["missing"].is_null()));
        }
        // without asking: eight stills, each file once; the film format is one sequence
        let app = App::new(Engine::new());
        let o = call(&app, "media_import", json!({"paths": [d], "bins": false}));
        let p = app.engine.doc.snapshot();
        let stills: Vec<&str> = p.media.values().filter(|m| m.info.is_still()).map(|m| m.name.as_str()).collect();
        assert_eq!(stills, (1..=8).map(|k| format!("q_{k:04}.png")).collect::<Vec<_>>(), "{link}");
        assert_eq!(p.media.len(), 9, "{link}: {o}");
        assert!(o["notes"].to_string().contains("q_0009.png"), "{link}: that two names are one file is said: {o}");
        // a movie of two names is one item
        let w = d.join("sound");
        std::fs::create_dir_all(&w).unwrap();
        pn_media::write_wav(&w.join("a.wav"), 48000, 1, 16, &[0.1; 48000]).unwrap();
        tie(&w.join("a.wav"), &w.join("b.wav"));
        let app = App::new(Engine::new());
        assert_eq!(import(&app, json!({"paths": [w]})).len(), 1, "{link}");
    }
}
fn parts_of(app: &App, m: &MediaItem) -> Value {
    call(app, "media_get", json!({"ids": [addr(m)]}))["items"][0]["sequence"].clone()
}
/// T4: taken as it is, a sequence keeps the places of its pictures by their numbers.
#[test]
fn places_are_by_their_numbers() {
    let set = |r: &Run, k: u32| call(&r.app, "media_relink", json!({"op": "set", "id": addr(&r.m), "path": r.file(k)}));
    // without its first one
    let mut r = Run::new("places-first");
    std::fs::remove_file(r.file(1)).unwrap();
    assert!(r.check()["findings"].to_string().contains("takes the sequence as it is"));
    for _ in 0..2 {
        let o = set(&r, 2);
        assert!(o["warnings"].to_string().contains("q_0001.png is missing"), "{o}");
        assert!(!r.check()["findings"].to_string().contains("takes the sequence as it is"), "it was taken as it is: {}", r.check());
        assert_eq!(r.see(), [&[2][..], &ALL[1..]].concat(), "what was number 5 stays the fifth");
        let i = r.item();
        assert_eq!((&i["sequence"]["pictures"], &i["sequence"]["missing"]), (&json!(12), &json!(["q_0001.png"])), "{i}");
        assert!(i["replaced"].is_null(), "{i}");
        for o in [r.check(), r.validate()] {
            assert!(o["ok"] == json!(false) && o["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "missing" && f.to_string().contains("q_0001.png")), "{o}");
        }
        // the folder has nothing that is not in the project
        let o = call(&r.app, "media_import", json!({"paths": [r.d], "as_sequence": true}));
        assert!(o["imported"].as_array().unwrap().is_empty() && o["existing"] == json!([addr(&r.m)]), "{o}");
        call(&r.app, "project", json!({"op": "save"}));
        r.again();
    }
    // an archive of it has the same places
    let to = r.d.join("archive");
    call(&r.app, "project", json!({"op": "archive", "path": to}));
    let film = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "pounce")).unwrap();
    (2..=12).for_each(|k| std::fs::remove_file(r.file(k)).unwrap());
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "open", "path": film}));
    assert_eq!((0..12u32).map(|k| shown(&app, (k as f64 + 0.5) / 24.0)).collect::<Vec<_>>(), [&[2][..], &ALL[1..]].concat());
    // a part of what is there is another sequence
    let r = Run::new("places-part");
    let o = call(&r.app, "media_import", json!({"paths": (5..=12).map(|k| r.file(k)).collect::<Vec<_>>(), "as_sequence": true}));
    assert_eq!(o["imported"].as_array().map(Vec::len), Some(1), "{o}");
    // the first is named, which is not there
    let r = Run::new("places-first-2");
    std::fs::remove_file(r.file(1)).unwrap();
    set(&r, 1);
    assert_eq!(r.see()[1..], ALL[1..]);
    // one picture is left, in the middle
    let r = Run::new("places-one");
    (1..=12).filter(|k| *k != 5).for_each(|k| std::fs::remove_file(r.file(k)).unwrap());
    let o = set(&r, 5);
    let i = r.item();
    assert_eq!((&i["sequence"]["pictures"], i["sequence"]["missing"].as_array().map(Vec::len)), (&json!(5), Some(4)), "{i}");
    assert!(o["behind_end"].as_array().is_some_and(|l| l.len() == 1 && (l[0]["by_s"].as_f64().unwrap() - 7.0 / 24.0).abs() < 0.01), "{o}");
    let o = r.check();
    assert!(o["ok"] == json!(false) && findings(&o).contains(&"short:error".to_string()) && findings(&o).contains(&"missing:error".to_string()), "{o}");
    // the first alone: it is no still of any length
    let r = Run::new("places-alone");
    (2..=12).for_each(|k| std::fs::remove_file(r.file(k)).unwrap());
    let o = set(&r, 1);
    assert!(o["behind_end"].as_array().is_some_and(|l| l.len() == 1), "{o}");
    let m = r.app.engine.doc.snapshot().media[&r.m.id].clone();
    assert!(!m.info.is_still() && frames(&m) == 1);
    assert!(findings(&r.check()).contains(&"short:error".to_string()), "{}", r.check());
    let o = r.frame(3);
    assert!(o["behind_end"].is_array(), "{o}");
    // the last one is gone: behind the end by one picture
    let mut r = Run::new("places-last");
    std::fs::remove_file(r.file(12)).unwrap();
    let o = set(&r, 1);
    for _ in 0..2 {
        assert_eq!(r.item()["sequence"]["pictures"], json!(11));
        assert!(findings(&r.check()).contains(&"short:error".to_string()) && findings(&r.validate()).contains(&"short:error".to_string()), "{}", r.check());
        assert!(r.frame(12)["behind_end"].is_array() && r.frame(11)["behind_end"].is_null(), "{} {}", r.frame(12), r.frame(11));
        call(&r.app, "project", json!({"op": "save"}));
        r.again();
    }
    assert!(o["behind_end"].as_array().is_some_and(|l| l.len() == 1 && (l[0]["by_s"].as_f64().unwrap() - 1.0 / 24.0).abs() < 0.005), "{o}");
    // new ones behind are taken, those before are not: the places stay, and that is said
    let r = Run::new("places-more");
    [0, 13, 14].into_iter().for_each(|k| put(&r.file(k), k));
    assert_eq!(r.see(), ALL);
    let o = set(&r, 1);
    assert_eq!((r.see(), r.item()["sequence"]["pictures"].clone()), (ALL.to_vec(), json!(14)));
    assert!(o["warnings"].to_string().contains("q_0000.png"), "{o}");
    assert!(r.item()["sequence"]["new"].is_null(), "{}", r.item());
    // a hole that is larger than the holes of an import
    let d = room("places-hole");
    (1..=40).for_each(|k| put(&d.join(format!("q_{k:04}.png")), k % 27));
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d.join("q_%04d.png")]}));
    lay(&app, &m[0]);
    (5..=30).for_each(|k| std::fs::remove_file(d.join(format!("q_{k:04}.png"))).unwrap());
    call(&app, "media_relink", json!({"op": "set", "id": addr(&m[0]), "path": d.join("q_0001.png")}));
    assert_eq!(parts_of(&app, &m[0])["pictures"], json!(40));
    assert_eq!(shown(&app, 34.5 / 24.0), 35 % 27);
    // numbers without zeros before them
    let d = room("places-plain");
    (1..=12).for_each(|k| put(&d.join(format!("q{k}.png")), k));
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d], "as_sequence": true, "bins": false}));
    lay(&app, &m[0]);
    (1..=2).for_each(|k| std::fs::remove_file(d.join(format!("q{k}.png"))).unwrap());
    for k in [11, 3, 12] {
        call(&app, "media_relink", json!({"op": "set", "id": addr(&m[0]), "path": d.join(format!("q{k}.png"))}));
        assert_eq!((parts_of(&app, &m[0])["pictures"].clone(), parts_of(&app, &m[0])["missing"].clone()), (json!(12), json!(["q1.png", "q2.png"])), "{k}");
        assert_eq!(shown(&app, 4.5 / 24.0), 5, "{k}");
    }
    // another stretch of the same numbers is another sequence
    let d = room("places-stretch");
    (1..=4).chain(101..=106).for_each(|k| put(&d.join(format!("q_{k:04}.png")), k % 27));
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d.join("q_0001.png")], "as_sequence": true}));
    assert_eq!(frames(&m[0]), 4);
    lay(&app, &m[0]);
    call(&app, "media_relink", json!({"op": "set", "id": addr(&m[0]), "path": d.join("q_0103.png")}));
    assert_eq!((parts_of(&app, &m[0])["first"].clone(), shown(&app, 0.02)), (json!("q_0101.png"), 101 % 27));
    // another sequence in its place is as it is
    let e = room("places-other");
    (7..=9).for_each(|k| put(&e.join(format!("other_{:04}.png", k + 96)), k));
    call(&app, "media_relink", json!({"op": "set", "id": addr(&m[0]), "path": e.join("other_0103.png")}));
    assert_eq!((parts_of(&app, &m[0])["pictures"].clone(), shown(&app, 0.02)), (json!(3), 7));
}
/// T5: what was to be a sequence and is none says so, whoever named it.
#[test]
fn a_sequence_that_could_not_be_made() {
    let d = room("none");
    (1..=5).for_each(|k| put(&d.join(format!("shot_{k:03}_final.png")), k));
    put(&d.join("alone_7.png"), 7);
    (1..=3).for_each(|k| put(&d.join(format!("run_{k}.png")), k));
    let app = App::new(Engine::new());
    let o = call(&app, "media_import", json!({"paths": [d], "as_sequence": true, "bins": false}));
    assert_eq!(o["imported"].as_array().unwrap().len(), 7, "{o}");
    let n = o["notes"].to_string();
    assert!(n.contains("shot_001_final.png") && n.contains("end in a number") && n.contains("alone_7.png") && !n.contains("run_1"), "{o}");
    // nothing at all came of it
    let app = App::new(Engine::new());
    let f: Vec<PathBuf> = (1..=5).map(|k| d.join(format!("shot_{k:03}_final.png"))).collect();
    let said = match app.call(&Ctx::none(), "media_import", json!({"paths": f, "as_sequence": true})) {
        Ok(o) => o.json.to_string(),
        Err(e) => format!("{e:#}"),
    };
    assert!(said.contains("end in a number"), "{said}");
    // nothing is said of sound and movies, and nothing where nobody asked
    let w = room("none-sound");
    pn_media::write_wav(&w.join("a.wav"), 48000, 1, 16, &[0.1; 48000]).unwrap();
    let app = App::new(Engine::new());
    assert!(call(&app, "media_import", json!({"paths": [w], "as_sequence": true}))["notes"].is_null());
    assert!(!call(&app, "media_import", json!({"paths": [d]}))["notes"].to_string().contains("end in a number"));
}
/// The same of what is drawn, not stored as pixels: it goes another way to the screen.
#[test]
fn drawings_of_another_shape() {
    let d = room("drawings");
    for (k, w, h) in [(2, 64, 36), (8, 36, 64), (2, 64, 36)].into_iter().enumerate().map(|(i, x)| (i + 1, x.1, x.2)) {
        let fill = if k == 2 { "rgb(255,255,0)" } else { "rgb(255,0,0)" };
        let text = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='{fill}'/></svg>");
        std::fs::write(d.join(format!("q_{k:04}.svg")), text).unwrap()
    }
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d.join("q_%04d.svg")], "as_sequence": true}));
    assert_eq!(m[0].info.meta.get("sequence.shapes").map(String::as_str), Some("1:36x64"), "{:?}", m[0].info.meta);
    lay(&app, &m[0]);
    let r = m[0].info.video[0].rate.fps();
    let t = |k: u32| (k as f64 - 0.5) / r;
    assert_eq!([0.02, 0.5, 0.98].map(|x| at(&app, t(1), x, 0.5)), [Some(2); 3]);
    assert_eq!([0.30, 0.36, 0.5, 0.64, 0.70].map(|x| at(&app, t(2), x, 0.5)), [None, Some(8), Some(8), Some(8), None]);
    assert_eq!([0.02, 0.98].map(|y| at(&app, t(2), 0.5, y)), [Some(8); 2]);
}
/// How wide a pixel is shown is no shape of the files: none of them is another one then.
#[test]
fn a_shape_is_not_how_wide_a_pixel_is() {
    let d = room("aspect");
    (1..=4).for_each(|k| put(&d.join(format!("q_{k:04}.png")), k));
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d.join("q_%04d.png")]}));
    call(&app, "media_set", json!({"op": "set", "ids": [addr(&m[0])], "values": {"par": 2}}));
    let x = app.engine.doc.snapshot().media[&m[0].id].clone();
    assert_eq!((x.info.video[0].width, x.info.video[0].coded_w), (128, 64));
    assert!(matches!(x.pictures(), Pictures::Run { shape: (64, 36), .. }), "{:?}", x.pictures());
    assert!(call(&app, "media_get", json!({"ids": [addr(&m[0])]}))["items"][0]["sequence"]["other_shape"].is_null());
    lay(&app, &x);
    // twice as wide as it was: half as high, black above and below
    let t = 2.5 / x.info.video[0].rate.fps();
    assert_eq!([0.02, 0.5, 0.98].map(|x| at(&app, t, x, 0.5)), [Some(3); 3]);
}
/// T5: a rate of one's own.
#[test]
fn a_sequence_at_another_rate() {
    let d = room("rate");
    (1..=12).for_each(|k| put(&d.join(format!("q_{k:04}.png")), k));
    for (rate, fps) in [(json!("12"), 12.0), (json!(6), 6.0), (json!("30000/1001"), 30000.0 / 1001.0)] {
        let app = App::new(Engine::new());
        let m = import(&app, json!({"paths": [d.join("q_%04d.png")], "rate": rate}));
        assert!((m[0].info.video[0].rate.fps() - fps).abs() < 1e-6 && (m[0].info.duration.secs() - 12.0 / fps).abs() < 1e-6, "{rate}");
        lay(&app, &m[0]);
        let see = |app: &App| (0..12).map(|k| shown(app, (k as f64 + 0.5) / fps)).collect::<Vec<_>>();
        assert_eq!(see(&app), ALL, "{rate}");
        call(&app, "project", json!({"op": "save_as", "path": d.join("film.pounce"), "overwrite": true}));
        // remembered, also where it is taken as it is
        let next = App::new(Engine::new());
        call(&next, "project", json!({"op": "open", "path": d.join("film.pounce")}));
        assert_eq!(see(&next), ALL, "{rate}");
        put(&d.join("q_0013.png"), 13);
        call(&next, "media_relink", json!({"op": "set", "id": addr(&m[0]), "path": d.join("q_0001.png")}));
        let i = next.engine.doc.snapshot().media[&m[0].id].info.clone();
        assert!((i.video[0].rate.fps() - fps).abs() < 1e-6 && i.video[0].frames == 13);
        std::fs::remove_file(d.join("q_0013.png")).unwrap();
        std::fs::remove_file(d.join("film.pounce")).unwrap();
        // again: what is there, unless another rate is asked for
        let o = call(&app, "media_import", json!({"paths": [d.join("q_%04d.png")]}));
        assert_eq!(o["existing"], json!([addr(&m[0])]), "{o}");
        let o = call(&app, "media_import", json!({"paths": [d.join("q_%04d.png")], "rate": rate}));
        assert_eq!(o["existing"], json!([addr(&m[0])]), "{o}");
        let o = import(&app, json!({"paths": [d.join("q_%04d.png")], "rate": 50}));
        assert!(o.len() == 1 && o[0].info.video[0].rate == FrameRate::new(50, 1) && o[0].id != m[0].id);
        // the small pictures
        let (w, h, x) = pn_media::thumbnail_as(Path::new(&m[0].path), 0, Time::from_secs(10.5 / fps), 64, 36, true, &m[0].source()).unwrap();
        let k = ((h / 2 * w + w / 2) * 4) as usize;
        assert_eq!(which([x[k + 2], x[k + 1], x[k], 255].map(|v| v as f32 / 255.0)), 11, "{rate}");
    }
    // a rate that is taken back: the one that the files say, or 24 (these say nothing)
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d.join("q_%04d.png")], "rate": 12}));
    assert_eq!(m[0].decode.rate, Some(FrameRate::new(12, 1)), "it is a choice about this media");
    call(&app, "media_set", json!({"op": "set", "ids": [addr(&m[0])], "values": {"sequence_rate": null}}));
    let x = app.engine.doc.snapshot().media[&m[0].id].clone();
    assert_eq!((x.decode.rate, x.info.video[0].rate), (None, FrameRate::new(24, 1)));
    lay(&app, &x);
    assert_eq!((0..12).map(|k| shown(&app, (k as f64 + 0.5) / 24.0)).collect::<Vec<_>>(), ALL);
    // of stills it means nothing, and that is said
    let app = App::new(Engine::new());
    let o = call(&app, "media_import", json!({"paths": [d], "rate": 12}));
    assert!(o["imported"].as_array().unwrap().len() == 12 && o["notes"].to_string().contains("rate"), "{o}");
    let app = App::new(Engine::new());
    for bad in [json!("x"), json!(0), json!("100000")] {
        assert!(app.call(&Ctx::none(), "media_import", json!({"paths": [d.join("q_%04d.png")], "rate": bad})).is_err(), "{bad}");
    }
}
/// Of a clip with speed points what a picture shows counts, not what others of the clip do.
#[test]
fn speed_points_behind_the_end() {
    let r = Run::new("speed");
    let id = r.app.engine.active().unwrap();
    let c = id.video[0].clips[0].id;
    let f = |k: i64| Time(FLICKS / 24 * k);
    r.app
        .engine
        .doc
        .edit("ramp", "", |p| {
            let s = p.seq_mut(id.id)?;
            let c = s.video.iter_mut().flat_map(|t| Arc::make_mut(t).clips.iter_mut()).find(|x| x.id == c).map(Arc::make_mut).unwrap();
            c.remap = vec![RemapPoint { t: f(0), src: f(0), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: f(12), src: f(24), interp: Interp::Linear, ..Default::default() }];
            Ok(())
        })
        .unwrap();
    assert!((1..=6).all(|k| r.frame(k)["behind_end"].is_null()), "{}", r.frame(1));
    assert!((8..=12).all(|k| r.frame(k)["behind_end"].is_array()), "{}", r.frame(8));
    assert!(findings(&r.check()).contains(&"short:error".to_string()));
}
/// What lies around a picture of another shape is nothing: what is below shows there.
#[test]
fn around_a_picture_of_another_shape() {
    let d = room("around");
    for (k, w, h) in [(1, 64, 36), (2, 36, 64)] {
        put_as(&d.join(format!("q_{k}.png")), k, w, h)
    }
    put(&d.join("below.png"), 12);
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d.join("q_%d.png"), d.join("below.png")]}));
    let (q, below) = (m.iter().find(|m| frames(m) == 2).unwrap(), m.iter().find(|m| m.info.is_still()).unwrap());
    lay(&app, q);
    let s = app.engine.active().unwrap().id;
    app.engine
        .doc
        .edit("below", "", |p| {
            let (a, b) = (p.new_id(), p.new_id());
            let s = p.seq_mut(s)?;
            let mut t = Track::clone(&s.video[0]);
            t.id = a;
            let k = Clip { id: b, media: below.id, name: below.name.clone(), src_in: Time::ZERO, link: 0, ..Clip::clone(&t.clips[0]) };
            t.clips = vec![Arc::new(k)];
            s.video.insert(0, Arc::new(t));
            Ok(())
        })
        .unwrap();
    assert_eq!([0.02, 0.5, 0.98].map(|x| at(&app, 0.02, x, 0.5)), [Some(1); 3]);
    assert_eq!([0.02, 0.5, 0.98].map(|x| at(&app, 1.5 / 24.0, x, 0.5)), [Some(12), Some(2), Some(12)]);
}
/// All of them have another size now: that is the size of the sequence. Some of them: theirs stays.
#[test]
fn all_pictures_of_another_size() {
    let size = |r: &Run| {
        let i = r.app.engine.doc.snapshot().media[&r.m.id].info.clone();
        (i.video[0].width, i.video[0].height)
    };
    for (w, h) in [(128, 72), (128, 36)] {
        let mut r = Run::new(&format!("size-{w}-{h}"));
        (1..=12).for_each(|k| put_as(&r.file(k), k, w, h));
        assert_eq!((r.see(), size(&r)), (ALL.to_vec(), (w, h)));
        assert!(r.item()["replaced"].is_string() && r.item()["sequence"]["other_shape"].is_null(), "{}", r.item());
        call(&r.app, "media_relink", json!({"op": "set", "id": addr(&r.m), "path": r.file(1)}));
        assert_eq!(size(&r), (w, h));
        call(&r.app, "project", json!({"op": "save"}));
        r.again();
        assert_eq!((r.see(), size(&r)), (ALL.to_vec(), (w, h)));
        assert!(r.item()["replaced"].is_null() && r.item()["sequence"]["other_shape"].is_null(), "{}", r.item());
    }
    // the first one only, and taken so
    let r = Run::new("size-first");
    put_as(&r.file(1), 1, 36, 64);
    assert_eq!((r.see(), size(&r)), (ALL.to_vec(), (64, 36)));
    for _ in 0..2 {
        assert_eq!(r.item()["sequence"]["other_shape"], json!(["q_0001.png (36 x 64)"]), "{}", r.item());
        assert_eq!([0.30, 0.5, 0.70].map(|x| at(&r.app, 0.02, x, 0.5)), [None, Some(1), None]);
        assert_eq!([0.02, 0.5, 0.98].map(|x| at(&r.app, 1.5 / 24.0, x, 0.5)), [Some(2); 3]);
        let o = call(&r.app, "media_relink", json!({"op": "set", "id": addr(&r.m), "path": r.file(1)}));
        assert_eq!(size(&r), (64, 36));
        assert!(o["warnings"].to_string().contains("q_0001.png (36 x 64)"), "{o}");
    }
    // a picture that has its shape again
    put_as(&r.file(1), 1, 64, 36);
    assert_eq!(r.see(), ALL);
    assert!(r.item()["sequence"]["other_shape"].is_null(), "{}", r.item());
}
/// As cameras write upright pictures: the shape is that of the picture as it is shown.
#[test]
fn turned_pictures_of_a_sequence() {
    let d = room("turned");
    for (k, w, h, turn) in [(1, 64, 36, 1), (2, 36, 64, 6), (3, 64, 36, 8), (4, 64, 36, 3)] {
        let i = pn_media::Image { w, h, px: vec![colour(k); (w * h) as usize], color_space: "srgb".into() };
        let j = pn_media::encode_image(&i, ImageFormat::Jpeg, 1.0).unwrap();
        let exif = [b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".as_slice(), &[turn, 0, 0, 0, 0, 0, 0]].concat();
        let v = [&[0xff, 0xd8, 0xff, 0xe1][..], &(exif.len() as u16 + 2).to_be_bytes(), &exif, &j[2..]].concat();
        std::fs::write(d.join(format!("q_{k}.jpg")), v).unwrap();
    }
    let app = App::new(Engine::new());
    let m = import(&app, json!({"paths": [d.join("q_1.jpg")], "as_sequence": true}));
    assert_eq!(parts_of(&app, &m[0])["other_shape"], json!(["q_3.jpg (36 x 64)"]));
    lay(&app, &m[0]);
    for k in [1, 2, 4] {
        assert_eq!([0.02, 0.5, 0.98].map(|x| at(&app, (k as f64 - 0.5) / 24.0, x, 0.5)), [Some(k); 3], "{k}");
    }
    assert_eq!([0.30, 0.5, 0.70].map(|x| at(&app, 2.5 / 24.0, x, 0.5)), [None, Some(3), None]);
}
