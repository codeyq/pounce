//! Mends of what judge fifteen found: who gives up what, what loses is kept and had back, what is locked, the lock of a film, its log, what is gone since a state.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
fn id(a: &str) -> Id {
    a.rsplit([':', '/']).next().unwrap().parse().unwrap()
}
fn picture(f: &Path, c: [f32; 3]) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let i = pn_media::Image { w: 16, h: 16, px: vec![[c[0], c[1], c[2], 1.0]; 256], color_space: "srgb".into() };
    pn_media::save_image(f, &i, pn_media::ImageFormat::Png8, 1.0).unwrap()
}
fn import(k: &Kit, name: &str, c: [f32; 3]) -> String {
    let f = k.dir.join(name);
    picture(&f, c);
    k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
fn put(k: &Kit, m: &str, track: &str, at: i64) -> String {
    k.ok("place", json!({"source": {"media": m, "duration": "25f"}, "mode": "overwrite", "at": format!("{at}f"), "track": track}))["video"][0].as_str().unwrap().to_string()
}
fn seq(k: &Kit) -> SequenceRef {
    k.p().active().unwrap().clone()
}
fn opacity(p: &Project, c: &str) -> f32 {
    p.sequences.values().find_map(|s| s.clip(id(c))).unwrap().video.float(schemas::clip_video(), "opacity", Time::ZERO)
}
/// A film with three clips and a nested bin, that Ann shares and Bo has open.
fn two(name: &str) -> (Kit, Kit, PathBuf, Vec<String>) {
    let a = empty(name);
    let f = a.dir.join("Film.pounce");
    a.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": f}));
    a.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 3, "audio_tracks": 2}));
    let m = import(&a, "red.png", [0.8, 0.2, 0.1]);
    let c = (0..3).map(|i| put(&a, &m, "V1", i * 50)).collect();
    a.ok("project", json!({"op": "save"}));
    a.ok("collab", json!({"op": "share", "name": "Ann"}));
    let b = Kit { app: App::new(Engine::new()), dir: a.dir.clone() };
    b.ok("project", json!({"op": "open", "path": f}));
    b.ok("collab", json!({"op": "share", "name": "Bo"}));
    (a, b, f, c)
}
fn seen() {
    std::thread::sleep(std::time::Duration::from_millis(2600))
}
/// An agent gives up what the person has made and not saved with their word only, and what it made itself without; what loses is named, is among the versions, and comes back.
#[test]
fn who_gives_up_what() {
    let (a, b, f, c) = two("m15-gives-up");
    b.run_as(&person(), "param_set", json!({"target": c[0], "values": {"opacity": 90}})).unwrap();
    b.ok("param_set", json!({"target": c[1], "values": {"opacity": 91}}));
    for (i, v) in [20, 21].iter().enumerate() {
        a.ok("param_set", json!({"target": c[i], "values": {"opacity": v}}));
    }
    a.ok("project", json!({"op": "save"}));
    let key = format!("{}.video.opacity", c[0]);
    let was = b.p();
    for v in [json!({"op": "refresh", "prefer": "theirs"}), json!({"op": "refresh", "resolve": {(c[0].clone()): "theirs"}, "prefer": "mine"})] {
        let e = b.no("collab", v.clone());
        assert!(e.contains(&c[0]) && e.contains("the unsaved work of person") && e.contains("nothing was changed") && e.contains("discard=true"), "{v}: {e}");
        assert_eq!(*b.p(), *was, "{v}");
    }
    // its own alone
    let o = b.ok("collab", json!({"op": "refresh", "resolve": {(c[1].clone()): "theirs", (c[0].clone()): "mine"}}));
    assert_eq!((opacity(&b.p(), &c[0]), opacity(&b.p(), &c[1])), (90.0, 21.0), "{o}");
    assert_eq!(o["kept"].as_array().unwrap().len(), 2, "each lost one: {o}");
    // with their word; the person by themselves
    for (who, v) in [(Ctx { actor: "agent:t", ..Ctx::none() }, json!({"op": "refresh", "prefer": "theirs", "discard": true})), (person(), json!({"op": "refresh", "prefer": "theirs"}))] {
        let w = if who.actor == "person" { 40 } else { 30 };
        b.ok("project", json!({"op": "save"}));
        a.ok("collab", json!({"op": "refresh"}));
        b.run_as(&person(), "param_set", json!({"target": c[0], "values": {"opacity": w}})).unwrap();
        a.ok("param_set", json!({"target": c[0], "values": {"opacity": w + 1}}));
        a.ok("project", json!({"op": "save"}));
        let o = b.run_as(&who, "collab", v).unwrap();
        assert_eq!(opacity(&b.p(), &c[0]), (w + 1) as f32);
        let k = &o["kept"][0];
        assert_eq!(k["whose"], "mine", "{o}");
        // among the versions, and back as a step
        let version = k["version"].as_str().unwrap();
        let l = b.ok("project", json!({"op": "versions"}));
        assert!(l["versions"].as_array().unwrap().iter().any(|x| x["id"] == version), "{l}");
        b.run_as(&person(), "project", json!({"op": "restore", "path": version})).unwrap();
        assert_eq!(opacity(&b.p(), &c[0]), w as f32, "what was given up is there again");
        b.run_as(&person(), "history", json!({"op": "undo"})).unwrap();
        assert_eq!(opacity(&b.p(), &c[0]), (w + 1) as f32);
    }
    let _ = (f, key);
}
/// A lock says that others have saved since, and keeps out what is in a locked bin however deep, compositions, the order and the settings of tracks, by commands, batches and
/// gestures; what is beside it goes.
#[test]
fn what_a_lock_keeps_out() {
    let (a, b, _, c) = two("m15-locks");
    let bin = |k: &Kit, n: &str, parent: Option<&str>| {
        let mut v = json!({"op": "bin_create", "name": n});
        if let Some(p) = parent { v["parent"] = json!(p) }
        k.ok("media_set", v);
        format!("bin:{}", k.p().bins.iter().find(|b| b.name == n).unwrap().id)
    };
    let (outer, free) = (bin(&a, "Outer", None), bin(&a, "Free", None));
    let inner = bin(&a, "Inner", Some(&outer));
    assert_eq!(a.p().bins.iter().find(|b| b.name == "Inner").unwrap().parent, id(&outer));
    let (m, n) = (import(&a, "in.png", [0.1, 0.2, 0.3]), import(&a, "out.png", [0.3, 0.2, 0.1]));
    let cut = format!("timeline:{}", seq(&a).id);
    a.ok("timeline", json!({"op": "create", "name": "Scene", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    let scene = format!("timeline:{}", seq(&a).id);
    put(&a, &m, "V1", 0);
    let comp = a.ok("comp", json!({"op": "create", "name": "Titles", "bin": inner}))["comp"].as_str().unwrap().to_string();
    a.ok("media_set", json!({"op": "bin_move", "ids": [m, scene], "bin": inner}));
    a.ok("timeline", json!({"op": "activate", "timeline": cut}));
    a.ok("project", json!({"op": "save"}));
    b.ok("collab", json!({"op": "refresh"}));
    // locked without having seen what others saved: said
    b.ok("param_set", json!({"target": c[2], "values": {"opacity": 11}}));
    b.ok("project", json!({"op": "save"}));
    let o = a.ok("collab", json!({"op": "lock", "objects": [outer, cut]}));
    assert!(o["saved_by_others"].is_string() && o["warning"].as_str().unwrap().contains("refresh"), "{o}");
    a.ok("collab", json!({"op": "refresh"}));
    let o = a.ok("collab", json!({"op": "lock", "objects": [outer]}));
    assert!(o["saved_by_others"].is_null(), "{o}");
    seen();
    let s = seq(&b).id;
    let calls = [
        ("media_set", json!({"op": "set", "ids": [m], "values": {"notes": "x"}})), ("media_set", json!({"op": "bin_rename", "bin": inner, "name": "x"})), ("media_set", json!({"op": "bin_move", "ids": [m], "bin": free})),
        ("media_set", json!({"op": "bin_move", "ids": [n], "bin": inner})), ("media_set", json!({"op": "bin_create", "name": "more", "parent": inner})), ("timeline", json!({"op": "rename", "timeline": scene, "name": "x"})),
        ("comp", json!({"op": "add", "comp": comp, "kind": "fx.invert"})), ("track", json!({"op": "move", "track": "V1", "index": 2, "timeline": cut})), ("track", json!({"op": "set", "track": "A1", "values": {"muted": true}, "timeline": cut})),
        ("track", json!({"op": "add", "kind": "audio", "timeline": cut})),
        ("batch", json!({"ops": [{"tool": "media_set", "args": {"op": "set", "ids": [n], "values": {"notes": "y"}}}, {"tool": "track", "args": {"op": "move", "track": "V1", "index": 2, "timeline": cut}}]})),
    ];
    for who in [person(), Ctx { actor: "agent:t", ..Ctx::none() }] {
        for (tool, v) in &calls {
            let was = b.p();
            let r = b.run_as(&who, tool, v.clone());
            assert!(*b.p() == *was, "{tool} {v} changed it: {r:?}");
            let e = format!("{:#}", r.err().unwrap_or_else(|| panic!("{tool} {v} was accepted")));
            assert!(e.contains("is locked by Ann") || e.contains("unknown") || e.contains("no op"), "{tool} {v}: {e}");
        }
    }
    // by hand
    let doc = &b.app.engine.doc;
    doc.gesture_begin("Move track");
    assert!(doc.gesture(|p| { let t = p.seq(s).unwrap().video[0].id; edit::move_track(p, s, t, 2) }).is_err());
    doc.gesture_cancel();
    // what lies beside goes
    b.ok("media_set", json!({"op": "set", "ids": [n], "values": {"notes": "free"}}));
    b.ok("media_set", json!({"op": "bin_rename", "bin": free, "name": "Freer"}));
    a.ok("collab", json!({"op": "unlock"}));
    seen();
    b.ok("track", json!({"op": "move", "track": "V1", "index": 2, "timeline": cut}));
    b.ok("media_set", json!({"op": "set", "ids": [m], "values": {"notes": "x"}}));
}
/// What loses in a merge is kept as a state of the film, whichever side it was on; a rehearsal keeps nothing; into a file, what stood there is among its states.
#[test]
fn what_loses_in_a_merge() {
    let k = empty("m15-merge");
    let f = k.dir.join("One.pounce");
    k.ok("project", json!({"op": "new", "name": "One", "rate": "25", "size": [64, 36], "path": f}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 3, "audio_tracks": 1}));
    let m = import(&k, "red.png", [0.8, 0.2, 0.1]);
    let c: Vec<String> = (0..2).map(|i| put(&k, &m, "V1", i * 50)).collect();
    k.ok("project", json!({"op": "save"}));
    let (base, b) = (k.dir.join("base.pounce"), k.dir.join("b.pounce"));
    std::fs::copy(&f, &base).unwrap();
    std::fs::copy(&f, &b).unwrap();
    k.ok("project", json!({"op": "open", "path": b}));
    (0..2).for_each(|i| drop(k.ok("param_set", json!({"target": c[i], "values": {"opacity": 30 + i}}))));
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "open", "path": f}));
    (0..2).for_each(|i| drop(k.ok("param_set", json!({"target": c[i], "values": {"opacity": 60 + i}}))));
    let n = |k: &Kit| k.ok("project", json!({"op": "versions"}))["versions"].as_array().unwrap().iter().filter(|v| v["path"].as_str().unwrap().contains("/replaced-")).count();
    let call = json!({"op": "merge", "base": base, "b": b, "resolve": {(c[0].clone()): "a", (c[1].clone()): "b"}});
    let mut dry = call.clone();
    dry["dry_run"] = json!(true);
    let o = k.ok("project", dry);
    assert!(o["kept"].is_null() && n(&k) == 0, "{o}");
    let o = k.ok("project", call);
    let kept = o["kept"].as_array().unwrap();
    assert_eq!((kept.len(), &kept[0]["whose"], &kept[1]["whose"], n(&k)), (2, &json!("a"), &json!("b"), 2), "{o}");
    let of = |i: usize| serialize::load_project(Path::new(kept[i]["path"].as_str().unwrap())).unwrap();
    assert_eq!((opacity(&of(0), &c[0]), opacity(&of(0), &c[1]), opacity(&of(1), &c[0]), opacity(&of(1), &c[1])), (60.0, 61.0, 30.0, 31.0));
    assert_eq!((opacity(&k.p(), &c[0]), opacity(&k.p(), &c[1])), (60.0, 31.0));
    k.ok("project", json!({"op": "restore", "path": kept[1]["version"]}));
    assert_eq!(opacity(&k.p(), &c[0]), 30.0);
    k.ok("history", json!({"op": "undo"}));
    // nothing lost: nothing kept
    let o = k.ok("project", json!({"op": "merge", "base": base, "b": base}));
    assert!(o["kept"].is_null(), "{o}");
    // two files into one of them
    k.ok("project", json!({"op": "new", "name": "x"}));
    let was = std::fs::read(&b).unwrap();
    k.run_as(&person(), "project", json!({"op": "merge", "base": base, "a": f, "b": b, "path": b, "overwrite": true, "prefer": "a"})).unwrap();
    let v = k.ok("project", json!({"op": "versions", "path": b}));
    let all = v["versions"].as_array().unwrap().iter().chain(v["other_projects"].as_array().into_iter().flatten());
    assert!(all.into_iter().any(|x| std::fs::read(x["path"].as_str().unwrap()).unwrap() == was), "{v}");
}
/// The lock of a film is taken off by the person, or by an agent that has the right, and is said; not by one that has none, however it wraps the call.
#[test]
fn who_takes_the_lock_off() {
    sealed::keep_keys_here();
    let k = empty("m15-unseal");
    let f = k.dir.join("Secret.pounce");
    k.ok("project", json!({"op": "new", "name": "Secret", "rate": "25", "size": [64, 36], "path": f}));
    import(&k, "red.png", [0.8, 0.2, 0.1]);
    k.run_as(&person(), "project", json!({"op": "seal"})).unwrap();
    let locked = || !std::fs::read_to_string(&f).unwrap().contains("red.png");
    assert!(locked());
    let off = json!({"op": "seal", "on": false});
    for (tool, v) in [
        ("project", off.clone()), ("batch", json!({"ops": [{"tool": "project", "args": off}]})), ("command_run", json!({"id": "project", "args": off})),
        ("project", json!({"op": "seal", "on": "false"})),
    ] {
        let e = k.no(tool, v.clone());
        assert!(locked() && k.app.engine.doc.sealed().is_some(), "{tool} {v}: {e}");
        if tool == "project" {
            assert!(e.contains("take the lock off") && e.contains("--allow unlock") && e.contains("Nothing was done"), "{e}");
        }
    }
    // a rehearsal says what it would need
    let o = k.ok("project", json!({"op": "seal", "on": false, "dry_run": true}));
    assert!(locked() && o["needs_right"][0]["right"] == "unlock", "{o}");
    // locking needs nobody's word
    assert_eq!(k.ok("project", json!({"op": "seal"}))["note"], "it was locked already");
    k.app.allow("unlock").unwrap();
    let o = k.ok("project", json!({"op": "seal", "on": false}));
    assert!(!locked() && o["allowed"].to_string().contains("the lock of") && o["allowed"].to_string().contains("--allow unlock"), "{o}");
    k.run_as(&person(), "project", json!({"op": "seal"})).unwrap();
    k.run_as(&person(), "project", json!({"op": "seal", "on": false})).unwrap();
    assert!(!locked());
}
/// The log of calls of a film that is locked is sealed as its file is, also what was in it before; it is read where the key is; a code is written down nowhere.
#[test]
fn the_log_of_a_locked_film() {
    sealed::keep_keys_here();
    let k = empty("m15-log");
    let f = k.dir.join("Secret.pounce");
    k.ok("project", json!({"op": "new", "name": "Secret", "rate": "25", "size": [64, 36], "path": f}));
    k.ok("media_set", json!({"op": "bin_create", "name": "Xq7zBefore"}));
    let log = || pn_commands::audit::file(&k.p());
    let text = || std::fs::read_to_string(log()).unwrap_or_default();
    assert!(text().contains("Xq7zBefore"));
    let calls = k.ok("history", json!({"op": "log"}))["calls"].as_u64().unwrap();
    let code = k.run_as(&person(), "project", json!({"op": "seal"})).unwrap()["recovery"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "bin_create", "name": "Xq7zAfter"}));
    k.no("project", json!({"op": "open", "path": k.dir.join("nothing.pounce"), "recovery": code}));
    let t = text();
    assert!(!t.is_empty() && !t.contains("Xq7z") && !t.contains(&code[..20]), "{t}");
    let l = k.ok("history", json!({"op": "log", "format": "full", "limit": 100}));
    let all = l["entries"].to_string();
    assert!(l["calls"].as_u64().unwrap() > calls && all.contains("Xq7zBefore") && all.contains("Xq7zAfter") && !all.contains(&code[..20]), "{l}");
    // (a code that is given where another project is open)
    k.ok("project", json!({"op": "new", "name": "Other", "path": k.dir.join("Other.pounce")}));
    k.no("project", json!({"op": "open", "path": k.dir.join("nothing.pounce"), "recovery": code}));
    assert!(!text().is_empty() && !text().contains(&code[..20]));
    // another Mac: what it cannot read it does not show, and what is written stays
    k.ok("project", json!({"op": "open", "path": f}));
    sealed::forget_keys();
    assert_eq!(pn_commands::audit::read(&k.p()).len(), 0);
    sealed::recover(&code, "Secret").unwrap();
    assert!(pn_commands::audit::read(&k.p()).len() as u64 > calls);
}
// ------------------------------------------------------------------ edit-compare
fn start(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 36], "path": k.dir.join("film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    k
}
fn shot(k: &Kit, s: Id, f: i64) -> [i32; 3] {
    let s = k.p().sequences[&s].clone();
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(f), &pn_render::RenderOpts::new(64, 36))).unwrap();
    i.px[i.px.len() / 2 + 32].map(|x| (x * 255.0).round() as i32)[..3].try_into().unwrap()
}
/// What was here and is gone comes back with what shows it, once, under the number that it had, into its bin, with all that it needs, in one step; nothing else comes.
#[test]
fn what_is_gone_comes_back_once() {
    let k = start("m15-back");
    let s = seq(&k).id;
    k.ok("media_set", json!({"op": "bin_create", "name": "Day"}));
    let bin = format!("bin:{}", k.p().bins[0].id);
    let (m, n) = (import(&k, "a.png", [0.8, 0.1, 0.1]), import(&k, "b.png", [0.1, 0.1, 0.8]));
    k.ok("media_set", json!({"op": "bin_move", "ids": [m], "bin": bin}));
    let (c, d) = (put(&k, &m, "V1", 0), put(&k, &n, "V1", 50));
    k.ok("grade_group", json!({"op": "add", "clips": [c], "name": "Night"}));
    k.ok("compound", json!({"op": "create", "clips": [c], "name": "Inner"}));
    let was = k.p();
    let (red, blue) = (shot(&k, s, 5), shot(&k, s, 55));
    let copy = k.dir.join("backup.pounce");
    k.ok("project", json!({"op": "save_copy", "path": copy}));
    k.ok("snapshot", json!({"op": "add", "name": "with"}));
    let inner = was.sequences.keys().copied().find(|i| *i != s).unwrap();
    let group = was.groups[0].id;
    // all of it goes
    let clip = format!("clip:{}", seq(&k).video[0].clips[0].id);
    k.ok("edit", json!({"op": "delete", "clips": [clip, d]}));
    k.ok("timeline", json!({"op": "delete", "timeline": format!("timeline:{inner}")}));
    k.ok("media_set", json!({"op": "remove", "ids": [m, n]}));
    let _ = k.run("grade_group", json!({"op": "remove", "group": format!("group:{group}")}));
    let gone = k.p();
    assert!(!gone.media.contains_key(&id(&m)) && !gone.sequences.contains_key(&inner));
    for from in [copy.display().to_string(), "snapshot:with".into()] {
        let state = format!("timeline:{s}@{from}");
        // (looking changes nothing)
        let l = k.ok("timeline_compare", json!({"a": format!("timeline:{s}"), "b": state}));
        assert_eq!(l["summary"]["added"], 2, "{l}");
        assert_eq!(*k.p(), *gone);
        // one of them alone
        let key = l["rows"].as_array().unwrap().iter().find(|r| r["name"].as_str().unwrap().contains("b.png")).unwrap_or_else(|| panic!("{l}"))["key"].as_str().unwrap().to_string();
        let o = k.ok("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": state, "changes": [key]}));
        let p = k.p();
        assert!(o["came_back"].to_string().contains("b.png") && !o["came_back"].to_string().contains("Inner"), "{from}: {o}");
        assert!(p.media.contains_key(&id(&n)) && !p.media.contains_key(&id(&m)) && p.sequences.len() == 1, "{from}: {:?}", p.media.keys());
        assert_eq!(shot(&k, s, 55), blue, "{from}");
        // and the rest
        let o = k.ok("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": state}));
        let p = k.p();
        assert!(validate::validate(&p).is_empty());
        assert_eq!((shot(&k, s, 5), shot(&k, s, 55)), (red, blue), "{from}: {o}");
        assert_eq!((p.media.len(), p.sequences.len(), p.groups.len()), (2, 2, 1), "{from}: each once");
        assert!(p.sequences.contains_key(&inner) && p.media.get(&id(&m)).is_some_and(|x| x.bin == id(&bin)) && p.groups[0].name == "Night", "{from}: under its number, in its bin: {:?} {:?} {:?} {inner} {m} {bin}", p.sequences.keys().collect::<Vec<_>>(), p.media.values().map(|x| (x.id, x.bin, x.name.clone())).collect::<Vec<_>>(), p.groups.iter().map(|g| (g.id, g.name.clone())).collect::<Vec<_>>());
        assert_eq!(p.origins.of(inner), was.origins.of(inner), "{from}: whose it is");
        // again: there is nothing to take over
        let l = k.ok("timeline_compare", json!({"a": format!("timeline:{s}"), "b": state}));
        assert!(l["rows"].as_array().unwrap().is_empty(), "{from}: {l}");
        let o = k.ok("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": state}));
        assert!(o["came_back"].is_null() && k.p().media.len() == 2, "{o}");
        // two steps, taken back
        k.ok("history", json!({"op": "undo", "count": 2}));
        assert!(k.p().is_as(&gone), "{from}: one step each");
    }
}
/// What was undone since a state comes back under the number that it had (nothing is given that number again): merged again nothing comes twice; also in a film that several
/// share, and for whoever opens it afterwards.
#[test]
fn what_was_undone_comes_back_once() {
    for shared in [false, true] {
        let (k, s) = if shared {
            let (a, b, _, _) = two(&format!("m15-undone-shared"));
            drop(b);
            let s = seq(&a).id;
            (a, s)
        } else {
            let k = start("m15-undone");
            let s = seq(&k).id;
            (k, s)
        };
        let copy = k.dir.join("then.pounce");
        let was = k.p().media.len();
        let m = import(&k, "late.png", [0.2, 0.8, 0.2]);
        put(&k, &m, "V2", 300);
        k.ok("project", json!({"op": "save_copy", "path": copy}));
        k.ok("history", json!({"op": "undo", "count": 2}));
        assert_eq!(k.p().media.len(), was);
        // (something else takes the number that it had)
        import(&k, "other.png", [0.1, 0.1, 0.1]);
        let state = format!("timeline:{s}@{}", copy.display());
        let o = k.ok("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": state}));
        let p = k.p();
        let back = p.media.values().find(|x| x.name == "late.png").unwrap_or_else(|| panic!("{shared}: {o}"));
        assert!(back.id == id(&m) && validate::validate(&p).is_empty(), "{shared}: under its number");
        let o = k.ok("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": state}));
        assert!(o["came_back"].is_null() && k.p().media.values().filter(|x| x.name == "late.png").count() == 1, "{shared}: once: {o}");
        // and after a save, by whoever opens it
        k.ok("project", json!({"op": "save"}));
        let other = Kit { app: App::new(Engine::new()), dir: k.dir.clone() };
        other.ok("project", json!({"op": "open", "path": k.p().path}));
        let o = other.ok("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": state}));
        assert!(other.p().media.values().filter(|x| x.name == "late.png").count() == 1, "{shared}: once there too: {o}");
    }
}
/// What was made elsewhere is not brought along, nor what nobody can tell; and it is said why. What is brought while others edit the film keeps who gave it.
#[test]
fn what_cannot_be_told_is_refused() {
    let k = start("m15-untold");
    let s = seq(&k).id;
    let m = import(&k, "a.png", [0.8, 0.1, 0.1]);
    put(&k, &m, "V1", 0);
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "new", "name": "x"}));
    // as a version before wrote it: whose its numbers are nobody has noted
    let f = k.dir.join("film.pounce");
    let t = std::fs::read_to_string(&f).unwrap();
    let (at, end) = (t.find("  \"origins\"").unwrap(), t.find("  \"default_rate\"").unwrap());
    let old = format!("{}{}", &t[..at], &t[end..]);
    std::fs::write(&f, &old).unwrap();
    let copy = k.dir.join("backup.pounce");
    std::fs::write(&copy, &old).unwrap();
    let state = format!("timeline:{s}@{}", copy.display());
    let take = |k: &Kit| k.run("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": state}));
    // linked to another file in a session of before: no state that is open says what the number was
    k.ok("project", json!({"op": "open", "path": f}));
    let clip = format!("clip:{}", seq(&k).video[0].clips[0].id);
    k.ok("edit", json!({"op": "delete", "clips": [clip]}));
    let to = k.dir.join("elsewhere/a.png");
    picture(&to, [0.1, 0.8, 0.1]);
    k.ok("media_relink", json!({"op": "set", "id": m, "path": to}));
    assert!(take(&k).is_ok(), "in this session it is known");
    k.ok("history", json!({"op": "undo"}));
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "new", "name": "y"}));
    k.ok("project", json!({"op": "open", "path": f}));
    let e = format!("{:#}", take(&k).unwrap_err());
    assert!(e.contains("nothing was taken over") && e.contains("before it was noted whose a number is"), "{e}");
    // another one of that number, made by an earlier session: not taken for it
    std::fs::write(&f, &old).unwrap();
    k.ok("project", json!({"op": "open", "path": f}));
    let clip = format!("clip:{}", seq(&k).video[0].clips[0].id);
    k.ok("edit", json!({"op": "delete", "clips": [clip]}));
    k.ok("media_set", json!({"op": "remove", "ids": [m]}));
    let o = take(&k).unwrap();
    assert!(o["came_back"].to_string().contains("a.png") && k.p().media.len() == 1, "it was here when this was opened: {o}");
    // made in a copy that went its own way
    let k = start("m15-elsewhere");
    let s = seq(&k).id;
    k.ok("project", json!({"op": "save"}));
    let copy = k.dir.join("copy.pounce");
    std::fs::copy(k.dir.join("film.pounce"), &copy).unwrap();
    k.ok("project", json!({"op": "open", "path": copy}));
    let m = import(&k, "there.png", [0.1, 0.1, 0.8]);
    put(&k, &m, "V1", 0);
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "open", "path": k.dir.join("film.pounce")}));
    let e = k.no("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": format!("timeline:{s}@{}", copy.display())}));
    assert!(e.contains("nothing was taken over") && e.contains("there.png") && k.p().media.is_empty(), "{e}");
}
/// The same in a film that several have open: what comes back is the same thing for all of them.
#[test]
fn what_comes_back_in_a_shared_film() {
    let (a, b, f, c) = two("m15-back-shared");
    let s = seq(&a).id;
    let copy = a.dir.join("backup.pounce");
    a.ok("project", json!({"op": "save_copy", "path": copy}));
    let m = *a.p().media.keys().next().unwrap();
    a.ok("edit", json!({"op": "delete", "clips": c}));
    a.ok("media_set", json!({"op": "remove", "ids": [format!("media:{m}")]}));
    a.ok("project", json!({"op": "save"}));
    b.ok("collab", json!({"op": "refresh"}));
    assert!(b.p().media.is_empty());
    a.ok("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": format!("timeline:{s}@{}", copy.display())}));
    a.ok("project", json!({"op": "save"}));
    b.ok("collab", json!({"op": "refresh"}));
    for p in [a.p(), b.p(), std::sync::Arc::new(serialize::load_project(&f).unwrap())] {
        assert!(p.media.len() == 1 && p.sequences[&s].video[0].clips.len() == 3 && validate::validate(&p).is_empty());
        let x = *p.media.keys().next().unwrap();
        assert!(p.sequences[&s].video[0].clips.iter().all(|c| c.media == x));
        assert_eq!(p.origins.of(x), a.p().origins.of(m).or(p.origins.of(x)), "one thing for all of them");
    }
}
#[allow(dead_code)]
fn unused(_: Value) {}
