//! Bins that are questions: rules in groups, what comes and goes with what is written, the ones that make themselves, shared ones.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn fails(app: &App, tool: &str, a: Value) -> String {
    let held = app.project();
    let e = format!("{:#}", app.call(&Ctx::none(), tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a} went through")));
    assert!(*app.project() == *held, "{tool} {a}: a refusal changed the project");
    e
}
struct Kit {
    app: Arc<App>,
    dir: std::path::PathBuf,
}
/// name, camera, day, space, frames a second, keywords, who speaks, there.
type Row = (&'static str, &'static str, &'static str, &'static str, i32, &'static [&'static str], &'static [&'static str], bool);
const ROWS: [Row; 6] = [
    ("a.mov", "NIKON Z f", "2026-09-03T06:00:00", "nlog", 60, &["night", "Dune"], &["Li Wei"], true),
    ("b.mov", "NIKON Z f", "2026-09-04T06:00:00", "nlog", 25, &["dune"], &[], true),
    ("c.mov", "ILCE-7RM5", "2026-09-04T09:00:00", "slog3", 25, &[], &["Anna (host)", "Li Wei"], true),
    ("d.mov", "ILCE-7RM5", "2026-10-01T09:00:00", "slog3", 25, &["night"], &[], false),
    ("e.wav", "", "2026-10-01T09:00:00", "", 0, &["room tone"], &[], true),
    ("f.mov", "", "", "rec709", 25, &[], &[], true),
];
fn kit(name: &str) -> Kit {
    let dir = std::env::temp_dir().join(format!("pn-smart-bins-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let app = App::new(Engine::new());
    app.engine.doc.edit("media", "", |p| {
        for (n, cam, day, space, fps, keys, who, there) in ROWS {
            let path = dir.join(n);
            if there {
                std::fs::write(&path, b"x").unwrap();
            }
            let rate = FrameRate::new(fps.max(1), 1);
            let mut info = MediaInfo { duration: Time::SECOND * 4, color_space: space.into(), ..Default::default() };
            if fps > 0 {
                info.video.push(VideoStream { codec: "hevc".into(), width: 1920, height: 1080, rate, frames: 4 * fps as i64, duration: Time::SECOND * 4, ..Default::default() });
            }
            info.audio.push(AudioStream { sample_rate: 48000, channels: 2, duration: Time::SECOND * 4, ..Default::default() });
            for (k, v) in [("camera.model", cam), ("date", day)] {
                if !v.is_empty() {
                    info.meta.insert(k.into(), v.into());
                }
            }
            let speakers: Vec<_> = who.iter().enumerate().map(|(i, w)| transcript::Speaker { id: i as u32 + 1, name: w.to_string(), ..Default::default() }).collect();
            let words: Vec<_> = speakers.iter().map(|s| transcript::Word { start: Time::SECOND * s.id as i64, end: Time::SECOND * s.id as i64 + Time::SECOND / 2, text: "hello".into(), speaker: s.id, ..Default::default() }).collect();
            let transcripts = if who.is_empty() { vec![] } else { vec![Arc::new(transcript::Transcript { language: "en".into(), speakers, words, ..Default::default() })] };
            p.add_media(MediaItem { name: n.into(), path: path.to_string_lossy().into(), info, keywords: keys.iter().map(|k| k.to_string()).collect(), transcripts, offline: !there, ..Default::default() });
        }
        Ok(())
    }).unwrap();
    Kit { app, dir }
}
impl Kit {
    /// Names of what a bin or a search shows.
    fn shows(&self, a: Value) -> BTreeSet<String> {
        call(&self.app, "media_get", a)["items"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect()
    }
    fn id(&self, name: &str) -> String {
        format!("media:{}", self.app.project().media.values().find(|m| m.name == name).unwrap().id)
    }
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}
/// A bin of rules in groups holds what they say, and follows what is written about its items.
#[test]
fn a_bin_of_rules_follows_what_is_written() {
    let k = kit("rules");
    let b = call(&k.app, "media_set", json!({"op": "bin_create", "name": "B", "query": "(cam:zf date:>=2026-09-04 | cam:ilce -date:>2026-09-04) -(rating:<0 | key:bad)"}))["bin"].clone();
    let b = format!("bin:{b}");
    let shown = || k.shows(json!({"bin": b}));
    assert_eq!(shown(), set(&["b.mov", "c.mov"]));
    // a date, a keyword, a rating, a camera
    call(&k.app, "media_set", json!({"op": "set", "ids": [k.id("b.mov")], "values": {"keywords": ["bad"]}}));
    assert_eq!(shown(), set(&["c.mov"]));
    call(&k.app, "media_set", json!({"op": "set", "ids": [k.id("b.mov")], "values": {"keywords": []}}));
    call(&k.app, "media_set", json!({"op": "set", "ids": [k.id("c.mov")], "values": {"rating": -1}}));
    assert_eq!(shown(), set(&["b.mov"]));
    call(&k.app, "media_set", json!({"op": "set", "ids": [k.id("c.mov")], "values": {"rating": 3}}));
    assert_eq!(shown(), set(&["b.mov", "c.mov"]));
    // another question, one step
    let held = k.app.project();
    call(&k.app, "media_set", json!({"op": "bin_set", "bin": b, "query": "kind:audio | (kind:video space:rec709)"}));
    assert_eq!(shown(), set(&["e.wav", "f.mov"]));
    call(&k.app, "history", json!({"op": "undo"}));
    assert_eq!(*k.app.project(), *held);
    // usage and media type
    call(&k.app, "timeline", json!({"op": "create", "name": "T", "rate": "25"}));
    call(&k.app, "place", json!({"source": {"media": k.id("f.mov"), "in": "0", "out": "1"}}));
    assert_eq!(k.shows(json!({"text": "used:>0 | kind:audio"})), set(&["e.wav", "f.mov"]));
    assert_eq!(k.shows(json!({"text": "-(used:0 | kind:audio)"})), set(&["f.mov"]));
    // a field without what it is compared with is a mistake, wherever it stands
    let e = fails(&k.app, "media_set", json!({"op": "bin_create", "name": "X", "query": "cam:zf (rating: | key:a)"}));
    assert!(e.contains("rating: names nothing"), "{e}");
}
/// Exactly one bin for everything there is several of: cameras, days, spaces, rates, keywords, who speaks; not used; not there.
#[test]
fn bins_make_themselves() {
    let k = kit("auto");
    let o = call(&k.app, "media_set", json!({"op": "bin_auto", "kinds": ["camera", "date", "space", "rate", "keyword", "person", "unused", "offline"]}));
    let made: BTreeSet<(String, String)> = o["made"].as_array().unwrap().iter().map(|b| (b["kind"].as_str().unwrap().into(), b["name"].as_str().unwrap().into())).collect();
    let want: BTreeSet<(String, String)> = [
        ("camera", "NIKON Z f"), ("camera", "ILCE-7RM5"),
        ("date", "2026-09-03"), ("date", "2026-09-04"), ("date", "2026-10-01"),
        ("rate", "25 fps"), ("rate", "60 fps"),
        ("keyword", "Dune"), ("keyword", "night"), ("keyword", "room tone"),
        ("person", "Anna (host)"), ("person", "Li Wei"),
        ("unused", "Not used"), ("offline", "Offline"),
    ].iter().map(|(a, b)| (a.to_string(), b.to_string())).chain(["nlog", "slog3", "rec709"].map(|s| ("space".to_string(), pn_color::find_space(s).unwrap().name.to_string()))).collect();
    assert_eq!(made, want);
    // each shows what it says
    let shown = |name: &str| {
        let p = k.app.project();
        let b = p.bins.iter().find(|b| b.name == name && !b.query.is_empty()).unwrap_or_else(|| panic!("{name}"));
        k.shows(json!({"bin": format!("bin:{}", b.id)}))
    };
    for (name, want) in [
        ("NIKON Z f", &["a.mov", "b.mov"][..]), ("2026-09-04", &["b.mov", "c.mov"]), ("25 fps", &["b.mov", "c.mov", "d.mov", "f.mov"]), ("Dune", &["a.mov", "b.mov"]), ("night", &["a.mov", "d.mov"]),
        ("room tone", &["e.wav"]), ("Anna (host)", &["c.mov"]), ("Li Wei", &["a.mov", "c.mov"]), ("Not used", &["a.mov", "b.mov", "c.mov", "d.mov", "f.mov"]), ("Offline", &["d.mov"]),
    ] {
        assert_eq!(shown(name), set(want), "{name}");
    }
    // again: only what is new
    let held = k.app.project();
    let o = call(&k.app, "media_set", json!({"op": "bin_auto", "kinds": ["keyword", "person"]}));
    assert!(o["made"].as_array().unwrap().is_empty() && k.app.project().bins == held.bins, "{o}");
    call(&k.app, "media_set", json!({"op": "set", "ids": [k.id("f.mov")], "values": {"keywords": ["title (card)"]}}));
    let o = call(&k.app, "media_set", json!({"op": "bin_auto", "kinds": ["keyword"]}));
    assert_eq!((o["made"].as_array().unwrap().len(), o["made"][0]["query"].as_str()), (1, Some("key:=\"title (card)\"")), "{o}");
    assert_eq!(shown("title (card)"), set(&["f.mov"]));
}
/// Sound that is kept with a picture goes with it through a shared bin: to the item that it is there, never to another one that has its number.
#[test]
fn a_shared_bin_keeps_the_sound_of_a_picture() {
    let _home = pn_base::Home::new();
    let k = kit("shared");
    call(&k.app, "media_sync", json!({"op": "attach", "ids": [k.id("f.mov")], "sounds": [k.id("e.wav")], "method": "offset", "offsets": [0.5]}));
    call(&k.app, "shared_bin", json!({"op": "create", "bin": "Music"}));
    call(&k.app, "shared_bin", json!({"op": "add", "bin": "Music", "ids": [k.id("f.mov"), k.id("e.wav")]}));
    call(&k.app, "shared_bin", json!({"op": "create", "bin": "Alone"}));
    call(&k.app, "shared_bin", json!({"op": "add", "bin": "Alone", "ids": [k.id("f.mov")]}));
    let other = |bin: &str| {
        // another project: its numbers are its own
        let app = App::new(Engine::new());
        app.engine.doc.edit("media", "", |p| {
            for i in 0..9 {
                p.add_media(MediaItem { name: format!("other {i}"), path: format!("/nowhere/{i}.mov"), offline: true, ..Default::default() });
            }
            Ok(())
        }).unwrap();
        let o = call(&app, "shared_bin", json!({"op": "use", "bin": bin}));
        let p = app.project();
        let m = p.media.values().find(|m| m.name == "f.mov").unwrap().clone();
        (o, p, m)
    };
    let (_, p, m) = other("Music");
    assert_eq!(m.synced.len(), 1);
    assert_eq!((p.media[&m.synced[0].media].name.as_str(), m.synced[0].at), ("e.wav", Time::SECOND / 2));
    assert!(validate::validate(&p).is_empty());
    // the same as in the first project, but for its numbers
    let a = k.app.project().media.values().find(|m| m.name == "f.mov").unwrap().clone();
    let plain = |m: &MediaItem| MediaItem { id: 0, bin: 0, order: 0.0, offline: false, synced: vec![], ..m.clone() };
    assert_eq!(plain(&a), plain(&m));
    // without its sound it comes without it, and that is said
    let (o, p, m) = other("Alone");
    assert!(m.synced.is_empty() && validate::validate(&p).is_empty(), "{:?}", m.synced);
    assert!(o.to_string().contains("e.wav"), "{o}");
}
