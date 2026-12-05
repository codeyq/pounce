//! What is kept of rendered pictures, by project (play-cache-manager), and that a render ignores how little playback decodes (play-decode-quality).
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

fn pictures(d: &Path) -> Vec<PathBuf> {
    let sub = std::fs::read_dir(d).into_iter().flatten().flatten();
    sub.flat_map(|e| std::fs::read_dir(e.path()).into_iter().flatten().flatten()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pnpic")).collect()
}
fn bytes(d: &Path) -> u64 {
    pictures(d).iter().map(|p| std::fs::metadata(p).map_or(0, |m| m.len())).sum()
}
fn film_of_noise(name: &str, seed: u32) -> Project {
    let mut p = Project { uuid: new_uuid(), name: name.into(), next_id: 100, ..Default::default() };
    let c = Clip { id: 51, kind: ClipKind::Generator, generator: "noise".into(), dur: Time::SECOND * 2, ..Default::default() };
    let t = Track { id: 50, clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { width: 320, height: 176 + 4 * seed, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() });
    p
}
/// Two projects in one folder: what the list says of each, and of all, is what the disk holds; one that is removed frees what it said and leaves the other whole;
/// what was not used for the days that were set goes, when it is asked for and by itself when Pounce starts, and what was used stays; the folder and the size
/// of the pictures are settings, and what is in the folder before is not left behind in silence.
#[test]
fn sizes_are_those_of_the_disk() {
    let _home = Home::new();
    let k = empty("b-cache");
    let dir = k.dir.join("fast disk");
    std::fs::create_dir_all(&dir).unwrap();
    let cli = pn_commands::Ctx { actor: "cli", ..pn_commands::Ctx::none() };
    let call = |a: Value| k.run_as(&cli, "cache", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"));
    k.app.engine.cache.pretend(|s| s.mode = pn_engine::cache::Mode::Off);
    let mut ids = vec![];
    let mut said = vec![];
    for (n, (name, from, to)) in [("First", 0, 12), ("Second", 5, 30)].into_iter().enumerate() {
        k.app.engine.doc.reset(film_of_noise(name, n as u32 + 1));
        let s = call(json!({"op": "set", "mode": "manual", "scale": "full", "folder": dir, "days": 0}));
        assert!(s["folder"].as_str().unwrap().starts_with(&*dir.to_string_lossy()), "{s}");
        let r = call(json!({"op": "render", "from": format!("{from}f"), "to": format!("{to}f"), "timeout": 25}));
        assert_eq!((r["left"].as_i64(), r["failed"].as_i64()), (Some(0), Some(0)), "{r}");
        ids.push(k.p().uuid.clone());
        call(json!({"op": "unmark", "from": "0f"}));
    }
    let at = k.app.engine.cache.store().dir().to_path_buf();
    assert!(at.starts_with(&dir), "{}", at.display());
    assert_eq!(pictures(&at).len(), 37, "{}", at.display());
    let list = call(json!({"op": "list"}));
    assert_eq!((list["pictures"]["pictures"].as_u64(), list["pictures"]["bytes"].as_u64()), (Some(37), Some(bytes(&at))), "{list}");
    for (id, n) in ids.iter().zip([12u64, 25]) {
        let x = list["projects"].as_array().unwrap().iter().find(|p| p.to_string().contains(id.as_str())).unwrap_or_else(|| panic!("{id} {list}"));
        assert_eq!(x["pictures"].as_u64(), Some(n), "{x}");
        said.push(x["bytes"].as_u64().unwrap());
    }
    assert_eq!(said.iter().sum::<u64>(), bytes(&at), "{list}");
    // one goes, and frees what it said
    let before = bytes(&at);
    let r = call(json!({"op": "clear", "what": "project", "project": ids[0]}));
    assert_eq!((r["removed"].as_u64(), r["bytes"].as_u64()), (Some(12), Some(said[0])));
    assert_eq!((pictures(&at).len(), before - bytes(&at)), (25, said[0]));
    let v = call(json!({"op": "verify", "from": "5f", "to": "30f", "samples": 25}));
    assert_eq!((v["compared"].as_i64(), v["equal"].as_i64()), (Some(25), Some(25)), "{v}");
    // (this one makes no more of them by itself)
    k.app.engine.cache.pretend(|s| s.mode = pn_engine::cache::Mode::Off);
    std::thread::sleep(Duration::from_millis(300));
    let there = pictures(&at).len();
    assert!((25..=27).contains(&there), "{there}");
    // what was used long ago: ten of them
    let old = |days: u64, n: usize| {
        for f in pictures(&at).iter().take(n) {
            std::fs::File::options().append(true).open(f).unwrap().set_modified(SystemTime::now() - Duration::from_secs(days * 86_400)).unwrap();
        }
    };
    old(40, 10);
    let fresh = pn_commands::App::new(pn_engine::Engine::new());
    fresh.engine.cache.pretend(|s| {
        s.mode = pn_engine::cache::Mode::Off;
        s.folder = dir.to_string_lossy().into_owned();
        s.days = 0;
    });
    let c2 = |a: Value| fresh.call(&cli, "cache", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json;
    assert_eq!(c2(json!({"op": "clear", "what": "unused", "days": 60}))["removed"], 0);
    assert_eq!(c2(json!({"op": "clear", "what": "unused", "days": 30}))["removed"], 10);
    assert_eq!(pictures(&at).len(), there - 10);
    // by itself, when the next one starts
    old(20, 6);
    let next = pn_commands::App::new(pn_engine::Engine::with(Document::new(film_of_noise("Fourth", 12))));
    next.engine.cache.pretend(|s| {
        s.mode = pn_engine::cache::Mode::Manual;
        s.folder = dir.to_string_lossy().into_owned();
        s.days = 14;
    });
    next.engine.cache.run();
    let t = Instant::now();
    while pictures(&at).len() > there - 16 && t.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(pictures(&at).len(), there - 16, "six were not used for twenty days");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(pictures(&at).len(), there - 16);
    next.engine.cache.pretend(|s| s.mode = pn_engine::cache::Mode::Off);
    // the size of what is kept
    k.app.engine.doc.reset(film_of_noise("Third", 9));
    let mut sizes = vec![];
    for scale in ["full", "half", "quarter"] {
        call(json!({"op": "set", "scale": scale}));
        let b = bytes(&at);
        let r = call(json!({"op": "render", "from": "0f", "to": "4f", "timeout": 25}));
        assert_eq!(r["left"].as_i64(), Some(0), "{r}");
        sizes.push(bytes(&at) - b);
        call(json!({"op": "unmark", "from": "0f"}));
    }
    assert!(sizes[0] > 3 * sizes[1] && sizes[1] > 3 * sizes[2] && sizes[2] > 0, "{sizes:?}");
    let e = format!("{:#}", k.run_as(&cli, "cache", json!({"op": "set", "folder": "/no/such/folder"})).unwrap_err());
    assert!(e.contains("not a folder"), "{e}");
    call(json!({"op": "set", "folder": "", "scale": "auto", "mode": "off"}));
}
/// How little playback decodes is of one project on this Mac; what is written for delivery is the same to the byte whatever it is.
#[test]
fn a_render_ignores_how_little_playback_decodes() {
    let _home = Home::new();
    let k = empty("b-decode");
    let Some(f) = movie() else { return };
    k.ok("project", json!({"op": "new", "name": "One", "discard": true}));
    k.ok("media_import", json!({"paths": [f]}));
    let m = k.p().media.keys().next().copied().unwrap();
    k.ok("timeline", json!({"op": "from_media", "media": [format!("media:{m}")], "name": "T"}));
    let render = |name: &str| -> Vec<Vec<u8>> {
        let d = k.dir.join(name);
        let r = k.ok("render", json!({"op": "add", "path": d.join("f.png"), "from": "3f", "to": "8f", "settings": {"kind": "image_sequence", "image_format": "png8"}}));
        let j = r["job"].as_str().unwrap().to_string();
        for _ in 0..40 {
            let s = k.ok("job", json!({"op": "wait", "job": j, "timeout": 5}));
            if s["state"] != "rendering" && s["state"] != "queued" && s["state"] != "running" {
                break;
            }
        }
        let mut v: Vec<PathBuf> = pn_engine::walk::walk(&d, Default::default(), &|_| true, &|| false).found.into_iter().map(|f| f.path).filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
        v.sort();
        assert_eq!(v.len(), 5, "{r}");
        v.iter().map(|p| std::fs::read(p).unwrap()).collect()
    };
    let full = render("full");
    // decoded whole: the fine lines of the test card are there (a quarter of it has none that are narrower than four pixels)
    let first = pn_engine::walk::walk(&k.dir.join("full"), Default::default(), &|_| true, &|| false).found.into_iter().map(|f| f.path).filter(|p| p.extension().is_some_and(|e| e == "png")).min().unwrap();
    let i = pn_media::load_image(&first).unwrap();
    let (w, h) = (i.w as usize, i.h as usize);
    let g = |x: usize, y: usize| i.px[y * w + x][1];
    let fine: f32 = (0..h).flat_map(|y| (1..w - 1).map(move |x| (x, y))).map(|(x, y)| (2.0 * g(x, y) - g(x - 1, y) - g(x + 1, y)).abs()).sum::<f32>() / (w * h) as f32;
    assert!(fine > 0.02, "{fine}");
    let r = k.ok("playback", json!({"op": "set", "decode": "quarter"}));
    assert_eq!((r["decode"].as_str(), r["media_that_can"].as_u64()), (Some("quarter"), Some(1)), "{r}");
    assert_eq!(k.app.engine.playback.view().decode, 4);
    assert!(render("quarter") == full, "the render took what playback decodes");
    let one = k.dir.join("one.pounce");
    k.ok("project", json!({"op": "save_as", "path": one}));
    // another project has its own, and the first has it still
    k.ok("project", json!({"op": "new", "name": "Two", "discard": true}));
    assert_eq!(k.ok("playback", json!({"op": "get"}))["decode"], "full");
    k.ok("project", json!({"op": "open", "path": one}));
    assert_eq!(k.ok("playback", json!({"op": "get"}))["decode"], "quarter");
    // a setting of the project like its others: the same value by another name, no step of the history, and a rehearsal leaves it as it is
    assert_eq!(k.ok("project_settings", json!({"op": "get"}))["decode"], "quarter");
    let steps = k.app.engine.doc.position();
    let r = k.ok("project_settings", json!({"op": "set", "values": {"decode": "half"}}));
    assert_eq!((r["decode"].as_str(), k.app.engine.playback.view().decode), (Some("half"), 2), "{r}");
    assert_eq!((k.app.engine.doc.position(), k.ok("playback", json!({"op": "get"}))["decode"].as_str()), (steps, Some("half")));
    k.ok("project_settings", json!({"op": "set", "values": {"decode": "full"}, "dry_run": true}));
    assert_eq!(k.app.engine.playback.view().decode, 2, "a rehearsal");
    let e = k.no("project_settings", json!({"op": "set", "values": {"decode": "eighth", "name": "Other"}}));
    assert!(e.contains("full, half or quarter") && k.p().name != "Other", "{e}");
    k.ok("project_settings", json!({"op": "set", "values": {"decode": "quarter", "notes": "with others"}}));
    assert_eq!((k.app.engine.playback.view().decode, &*k.p().notes), (4, "with others"));
    // and with it as small as it goes a delivery is the same once more
    assert!(render("again") == full, "the render took what playback decodes");
    k.ok("playback", json!({"op": "set", "decode": "full"}));
}
/// CineForm is decoded smaller too: playback counts it, and the window shows the choice where there is such media (both ask `MediaItem::decodes_smaller`).
#[test]
fn cineform_is_media_that_can_be_decoded_smaller() {
    let _home = Home::new();
    let k = empty("b-decode-cf");
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../cineform/tests/vectors/sdk422.mov");
    k.ok("project", json!({"op": "new", "name": "CineForm", "discard": true}));
    assert_eq!(k.ok("playback", json!({"op": "get"}))["media_that_can"], 0);
    k.ok("media_import", json!({"paths": [f]}));
    let r = k.ok("playback", json!({"op": "get"}));
    assert_eq!(r["media_that_can"], 1, "{r}");
    assert!(k.p().media.values().all(|m| m.info.video[0].codec == "cineform"));
}
