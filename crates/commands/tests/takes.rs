//! What is used, subclips, keywords, shared bins, words in names.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// Media that are not there: enough for lists.
fn kit(name: &str) -> (Kit, Vec<Id>) {
    let k = empty(name);
    let r = FrameRate::new(25, 1);
    let mut ids = vec![];
    let mut p = Project { name: "T".into(), ..Default::default() };
    for i in 0..5i64 {
        let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 500, duration: r.from_frame(500), ..Default::default() };
        // the fifth is the first again
        let fp = if i == 4 { 100 } else { 100 + i as u64 };
        let info = MediaInfo { video: vec![v], duration: r.from_frame(500), fingerprint: fp, file_size: 10, start_tc: Some(90_000 + i * 1000), tc_rate: Some(r), ..Default::default() };
        ids.push(p.add_media(MediaItem { name: format!("C{i:03}"), path: format!("/no/C{i:03}.mov"), info, offline: true, ..Default::default() }));
    }
    k.app.engine.doc.reset(p);
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 64]}));
    for (m, a, d) in [(0, 10, 50), (1, 100, 25), (0, 200, 50), (4, 0, 10)] {
        k.ok("place", json!({"source": {"media": format!("media:{}", ids[m]), "in": format!("{a}f"), "duration": format!("{d}f")}, "mode": "append"}));
    }
    (k, ids)
}
#[test]
fn usage_equals_a_scan_of_the_timelines() {
    let (k, ids) = kit("usage");
    let u = k.ok("media_usage", json!({"op": "list"}));
    for (i, row) in u["media"].as_array().unwrap().iter().enumerate() {
        let p = k.p();
        let scan = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).filter(|c| c.media == ids[i]).count();
        assert_eq!(row["clips"].as_u64().unwrap() as usize, scan, "{row}");
    }
    // frames 10 to 60 and 200 to 250 of 500
    assert_eq!((&u["media"][0]["ranges_s"], &u["media"][0]["used_part"], &u["media"][0]["clips"]), (&json!([[0.4, 2.4], [8.0, 10.0]]), &json!(0.2), &json!(2)));
    // where they touch they are one; of one timeline alone
    k.ok("place", json!({"source": {"media": format!("media:{}", ids[0]), "in": "60f", "duration": "10f"}, "mode": "append"}));
    let one = k.ok("media_usage", json!({"op": "list", "ids": [format!("media:{}", ids[0])]}));
    assert_eq!((&one["media"][0]["ranges_s"], &one["media"][0]["used_part"], &one["count"]), (&json!([[0.4, 2.8], [8.0, 10.0]]), &json!(0.22), &json!(1)));
    k.ok("timeline", json!({"op": "create", "name": "Other", "rate": "25", "size": [64, 64]}));
    let other = k.ok("media_usage", json!({"op": "list", "timeline": "Other"}));
    assert!(other["media"].as_array().unwrap().iter().all(|m| m["clips"] == 0 && m["ranges_s"] == json!([]) && m["used_part"] == 0.0), "{other}");
    k.ok("history", json!({"op": "undo", "count": 2}));
    let n = k.ok("media_usage", json!({"op": "unused"}));
    assert_eq!(n["media"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect::<Vec<_>>(), ["C002", "C003"]);
    let d = k.ok("media_usage", json!({"op": "duplicates"}));
    let names: Vec<&str> = d["groups"][0].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert_eq!((d["groups"].as_array().unwrap().len(), names), (1, vec!["C000", "C004"]));
    let r = k.ok("media_usage", json!({"op": "unite", "ids": [format!("media:{}", ids[0]), format!("media:{}", ids[4])]}));
    assert_eq!(r["clips"], 1);
    assert!(k.p().active().unwrap().tracks().all(|t| t.clips.iter().all(|c| c.media != ids[4])));
    assert!(k.ok("media_usage", json!({"op": "duplicates"}))["groups"].as_array().unwrap().is_empty());
    k.ok("media_usage", json!({"op": "remove", "what": "unused"}));
    assert!(k.ok("media_usage", json!({"op": "unused"}))["media"].as_array().unwrap().is_empty());
    k.ok("history", json!({"op": "undo", "count": 2}));
    assert_eq!(k.ok("media_usage", json!({"op": "duplicates"}))["groups"].as_array().unwrap().len(), 1);
    // used differently: not the same thing
    k.ok("media_set", json!({"op": "set", "ids": [format!("media:{}", ids[4])], "values": {"exposure": 1}}));
    assert!(k.no("media_usage", json!({"op": "unite", "ids": [format!("media:{}", ids[0]), format!("media:{}", ids[4])]})).contains("differently"));
    assert!(k.no("media_usage", json!({"op": "unite", "ids": [format!("media:{}", ids[0]), format!("media:{}", ids[1])]})).contains("not the same recording"));
}
#[test]
fn subclips() {
    let (k, ids) = kit("subclips");
    let id = format!("media:{}", ids[0]);
    k.ok("media_set", json!({"op": "mark", "ids": [id], "in": "50f", "out": "150f"}));
    let r = k.ok("media_subclip", json!({"op": "create", "id": id}));
    assert_eq!((r["in_s"].as_f64(), r["out_s"].as_f64()), (Some(2.0), Some(6.0)), "the source marks");
    let sub: Id = r["id"].as_str().unwrap()[6..].parse().unwrap();
    let m = k.p().media[&sub].clone();
    assert!(m.limit.is_some() && m.mark_in.is_none() && m.path == k.p().media[&ids[0]].path && m.name != "C000");
    // placed, it is the range; trimmed, it stops there
    let r = k.ok("place", json!({"source": {"media": format!("media:{sub}")}, "mode": "append"}));
    let c = r["video"][0].as_str().unwrap().to_string();
    let get = |k: &Kit| k.p().active().unwrap().clip(c[5..].parse().unwrap()).unwrap().clone();
    let fr = FrameRate::new(25, 1);
    assert_eq!((get(&k).src_in, get(&k).dur), (fr.from_frame(50), fr.from_frame(100)));
    k.ok("trim", json!({"op": "resize", "clip": c, "edge": "tail", "delta": "20f"}));
    assert_eq!(get(&k).dur, fr.from_frame(100), "the limit holds");
    assert!(k.no("place", json!({"source": {"media": format!("media:{sub}"), "in": "10f", "out": "20f"}, "mode": "append"})).contains("outside"));
    k.ok("media_subclip", json!({"op": "lift", "ids": [format!("media:{sub}")]}));
    k.ok("trim", json!({"op": "resize", "clip": c, "edge": "tail", "delta": "20f"}));
    assert_eq!(get(&k).dur, fr.from_frame(120), "lifted");
    // from a clip of the timeline
    let first = k.p().active().unwrap().video[0].clips[0].clone();
    let r = k.ok("media_subclip", json!({"op": "create", "clip": format!("clip:{}", first.id), "name": "Best"}));
    let m = k.p().media[&r["id"].as_str().unwrap()[6..].parse().unwrap()].clone();
    assert_eq!((m.name.as_str(), m.limit), ("Best", Some([first.source_range().0, first.source_range().1])));
    k.ok("media_subclip", json!({"op": "set", "ids": [r["id"]], "out": "55f"}));
    assert_eq!(k.p().media[&m.id].limit, Some([fr.from_frame(10), fr.from_frame(55)]));
    assert!(k.no("media_subclip", json!({"op": "create", "id": id, "in": "0f", "out": "500f"})).contains("all of"));
    assert!(k.no("media_subclip", json!({"op": "create", "id": id, "in": "10f", "out": "5000f"})).contains("outside of media"));
    assert!(k.no("media_subclip", json!({"op": "lift", "ids": [id]})).contains("no subclip"));
    // through a file
    let f = k.dir.join("p.pounce");
    k.ok("project", json!({"op": "save_as", "path": f}));
    let q = pn_model::serialize::load_project(&f).unwrap();
    assert_eq!(q.media[&m.id].limit, k.p().media[&m.id].limit);
}
#[test]
fn keywords_and_ratings() {
    let (k, ids) = kit("keywords");
    let w = |s: &str| format!("{s}{}", std::process::id());
    let all: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
    k.ok("keywords", json!({"op": "apply", "ids": &all[..3], "names": [w("sea"), w("dawn")]}));
    k.ok("keywords", json!({"op": "apply", "ids": &all[..1], "names": [w("seagull")], "off": [w("dawn")]}));
    k.ok("keywords", json!({"op": "add", "names": [w("seaside")]}));
    k.ok("keywords", json!({"op": "favourite", "names": [w("seaside")]}));
    let s = k.ok("keywords", json!({"op": "suggest", "text": "sea"}));
    let mine: Vec<&str> = s["suggestions"].as_array().unwrap().iter().filter_map(|x| x.as_str()).filter(|x| x.ends_with(&std::process::id().to_string())).collect();
    assert_eq!(mine, [w("seaside"), w("sea"), w("seagull")], "favourites first, then what is used most");
    let l = k.ok("keywords", json!({"op": "list"}));
    let used = |n: String| l["keywords"].as_array().unwrap().iter().find(|x| x["name"] == json!(n)).unwrap()["used"].as_u64().unwrap();
    assert_eq!((used(w("sea")), used(w("dawn")), used(w("seaside"))), (3, 2, 0));
    k.ok("keywords", json!({"op": "rename", "name": w("dawn"), "to": w("sunrise")}));
    let q = k.ok("media_get", json!({"text": format!("key:{}", w("sunrise"))}));
    assert_eq!(q["items"].as_array().unwrap().len(), 2, "{q}");
    // stars, the good take, and a smart bin
    k.ok("keywords", json!({"op": "rate", "ids": &all[..2], "rating": 4, "good": true}));
    k.ok("keywords", json!({"op": "rate", "ids": &all[2..3], "rating": 5}));
    k.ok("keywords", json!({"op": "rate", "ids": &all[3..4], "rating": -1}));
    k.ok("media_set", json!({"op": "bin_create", "name": "Best", "query": "rating:>=4"}));
    let names = |q: Value| k.ok("media_get", q)["items"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(names(json!({"bin": "Best"})), ["C000", "C001", "C002"]);
    assert_eq!(names(json!({"text": "good:yes"})), ["C000", "C001"]);
    assert!(k.no("keywords", json!({"op": "rate", "ids": all, "rating": 9})).contains("-1 to 5"));
    assert!(k.no("keywords", json!({"op": "apply", "ids": all, "names": ["a,b"]})).contains("keyword"));
    assert!(k.no("keywords", json!({"op": "remove", "names": [w("sea"), w("dawn")]})).contains(&w("dawn")), "it was renamed");
    k.ok("keywords", json!({"op": "remove", "names": [w("sea"), w("sunrise"), w("seagull"), w("seaside")]}));
}
#[test]
fn a_shared_bin_is_seen_by_every_project() {
    let (k, ids) = kit("shared");
    let b = format!("Logos {}", std::process::id());
    let id = format!("media:{}", ids[1]);
    k.ok("media_set", json!({"op": "set", "ids": [id], "values": {"rating": 3, "notes": "n", "keywords": ["x"], "color_space": "slog3-sgamut3cine"}}));
    k.ok("variables", json!({"op": "fields", "ids": [id], "values": {"scene": "7"}}));
    k.ok("shared_bin", json!({"op": "create", "bin": b}));
    k.ok("shared_bin", json!({"op": "add", "bin": b, "ids": [id]}));
    let a = k.p().media[&ids[1]].clone();
    // another project
    let (o, _) = kit("shared-other");
    let l = o.ok("shared_bin", json!({"op": "list", "bin": b}));
    assert_eq!((l["items"][0]["name"].as_str(), l["items"][0]["there"].as_bool()), (Some("C001"), Some(false)));
    o.ok("project", json!({"op": "new", "discard": true}));
    let r = o.ok("shared_bin", json!({"op": "use", "bin": b}));
    let n = o.p().media[&r["added"][0].as_str().unwrap()[6..].parse().unwrap()].clone();
    let same = |m: &MediaItem| MediaItem { id: 0, bin: 0, order: 0.0, ..m.clone() };
    assert_eq!(same(&n), same(&a), "the same metadata");
    assert_eq!(o.ok("shared_bin", json!({"op": "use", "bin": b}))["there_already"].as_array().unwrap().len(), 1);
    assert_eq!(o.ok("shared_bin", json!({"op": "list", "text": "c001"}))["bins"][0]["bin"], json!(b));
    o.ok("shared_bin", json!({"op": "remove", "bin": b, "items": ["1"]}));
    assert!(o.no("shared_bin", json!({"op": "use", "bin": b})).contains("empty"));
    o.ok("shared_bin", json!({"op": "delete", "bin": b}));
    assert!(o.no("shared_bin", json!({"op": "list", "bin": b})).contains("no shared bin"));
    assert_eq!(o.p().media.len(), 1, "what projects use stays");
}
#[test]
fn names_from_words() {
    let (k, ids) = kit("words");
    k.ok("variables", json!({"op": "fields", "ids": [format!("media:{}", ids[0])], "values": {"scene": "12", "take": "3", "mood": "calm"}}));
    let d = k.ok("variables", json!({"op": "rename", "clips": ["track:V1"], "template": "{scene|or:X}_{index:2}_{media}", "start": 5, "dry_run": true}));
    let want = ["12_05_C000", "X_06_C001", "12_07_C000", "X_08_C004"];
    let got = |v: &Value| v["names"].as_array().unwrap().iter().map(|n| n["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(got(&d), want);
    assert_eq!(k.p().active().unwrap().video[0].clips[0].name, "C000", "only shown");
    k.ok("variables", json!({"op": "rename", "clips": ["track:V1"], "template": "{scene|or:X}_{index:2}_{media}", "start": 5}));
    assert_eq!(k.p().active().unwrap().video[0].clips.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), want);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().active().unwrap().video[0].clips[0].name, "C000");
    k.ok("variables", json!({"op": "rename", "ids": [format!("media:{}", ids[2])], "template": "B-{file}"}));
    assert_eq!(k.p().media[&ids[2]].name, "B-C002");
    // words of one's own
    k.ok("variables", json!({"op": "set", "name": "client", "value": "ACME"}));
    let e = k.ok("variables", json!({"op": "expand", "template": "{client} {timeline}"}));
    assert_eq!(e["texts"][0]["text"], "ACME Cut");
    assert!(k.no("variables", json!({"op": "expand", "template": "{nothing}"})).contains("client"), "the words there are");
    assert!(k.no("variables", json!({"op": "set", "name": "clip", "value": "x"})).contains("word of Pounce"));
    k.ok("variables", json!({"op": "set", "name": "client", "value": ""}));
    assert!(k.no("variables", json!({"op": "expand", "template": "{client}"})).contains("no word"));
    // a title speaks about what it lies over
    k.ok("title", json!({"op": "add", "text": "x", "at": "5f", "dur": "20f"}));
    let t = k.p().active().unwrap().video.last().unwrap().clips[0].id;
    k.ok("variables", json!({"op": "titles", "clips": [format!("clip:{t}")], "template": "{media} {src_tc}"}));
    let p = k.p();
    let text = p.active().unwrap().clip(t).unwrap().gen_params.text("text").to_string();
    assert_eq!(text, "C000 01:00:00:10");
    let l = k.ok("variables", json!({"op": "list", "clip": format!("clip:{}", p.active().unwrap().video[0].clips[0].id)}));
    let says = |w: &str| l["words"].as_array().unwrap().iter().find(|x| x["word"] == json!(format!("{{{w}}}"))).unwrap()["says"].clone();
    assert_eq!((says("scene"), says("mood"), says("take")), (json!("12"), json!("calm"), json!("3")));
}
