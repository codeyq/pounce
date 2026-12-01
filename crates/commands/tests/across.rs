//! What two milestones mean together: things that no branch could test by itself.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn two_clips(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 64]}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 64]}));
    for _ in 0..2 {
        k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
    }
    k
}
/// A variant has buses, sends and groups of its own, the same ones every time it follows.
#[test]
fn variants_carry_the_mixer() {
    let k = two_clips("buses");
    let b = k.ok("audio_bus", json!({"op": "add", "name": "Voices", "sources": ["track:A1"]}))["bus"].clone();
    k.ok("audio_bus", json!({"op": "add", "name": "Room", "sources": ["track:A1", b], "how": "send", "level": -12}));
    k.ok("audio_bus", json!({"op": "group", "sources": ["track:A1"], "name": "All"}));
    let r = k.ok("variant", json!({"op": "create", "shape": "9:16"}));
    let id = |p: &Project| *p.story.variants.keys().next().unwrap_or_else(|| panic!("{r}"));
    let look = |p: &Project| {
        let (m, v) = (p.active().unwrap().clone(), p.sequences[&id(p)].clone());
        let m = if m.id == v.id { p.sequences[&p.story.variants[&v.id].master].clone() } else { m };
        assert_eq!(validate::validate(p), Vec::<String>::new());
        assert!(m.buses[0].id != v.buses[0].id && v.buses[0].name == "Voices");
        assert_eq!((m.audio[0].feed.out, v.audio[0].feed.out), (m.buses[0].id, v.buses[0].id));
        assert_eq!((v.audio[0].feed.sends[0].bus, v.buses[0].feed.sends[0].bus, v.audio[0].feed.vca), (v.buses[1].id, v.buses[1].id, v.vcas[0].id));
        v.buses[0].id
    };
    let first = look(&k.p());
    k.ok("timeline", json!({"op": "activate", "name": "Cut"}));
    k.ok("param_set", json!({"target": b, "values": {"volume": -6}}));
    k.ok("variant", json!({"op": "update"}));
    assert_eq!(look(&k.p()), first, "the same bus");
    assert_ne!(k.p().sequences[&id(&k.p())].buses[0].audio, ParamSet::default());
}
/// A project with variants is taken into another one: they still follow, and nothing of them is behind.
#[test]
fn variants_travel() {
    let k = two_clips("travel");
    k.ok("variant", json!({"op": "create", "shape": "9:16"}));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("P.pounce")}));
    let f = k.dir.join("P.pouncepkg");
    k.ok("project_package", json!({"op": "write", "path": f}));
    let o = two_clips("travel-there");
    let before = o.p();
    let r = o.ok("project_package", json!({"op": "merge", "path": f}));
    let p = o.p();
    assert_eq!((p.story.variants.len(), p.up_to_date().len(), p.sequences.len()), (1, 1, 3), "{r}");
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    // an update finds its clips again: nothing is made twice
    let v = *p.story.variants.keys().next().unwrap();
    let u: Value = o.ok("variant", json!({"op": "update", "timeline": format!("timeline:{v}")}));
    assert_eq!(o.p().sequences[&v].tracks().map(|t| t.clips.len()).sum::<usize>(), p.sequences[&v].tracks().map(|t| t.clips.len()).sum::<usize>(), "{u}");
    assert!(before.sequences.iter().all(|(k, s)| p.sequences[k] == *s));
    // only the variant: it is a timeline like any other
    let one = k.dir.join("one.pouncepkg");
    let t = k.p().story.variants.keys().next().copied().unwrap();
    k.ok("project_package", json!({"op": "write", "path": one, "timelines": [format!("timeline:{t}")]}));
    let x = empty("travel-one");
    x.ok("project_package", json!({"op": "restore", "path": one, "to": x.dir.join("R")}));
    assert!(x.p().story.variants.is_empty() && x.p().sequences.len() == 1);
}
/// A recording that a camera wrote as two files.
fn pieces(name: &str) -> Option<Kit> {
    let part = |i: u32| {
        let v = format!("testsrc2=size=320x180:rate=25,trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS", (i - 1) * 50, i * 50);
        fixture(&format!("piece{i}.mp4"), &["-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", "sine=440:d=2:r=48000", "-c:v", "libx264", "-preset", "ultrafast", "-g", "25", "-c:a", "aac"])
    };
    let (a, b) = (part(1)?, part(2)?);
    let k = empty(name);
    let src = k.dir.join("card");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::copy(a, src.join("GX010123.MP4")).unwrap();
    std::fs::copy(b, src.join("GX020123.MP4")).unwrap();
    k.ok("project", json!({"op": "new", "name": "Card", "rate": "25", "size": [320, 180]}));
    let r = k.ok("media_import", json!({"paths": [src]}));
    let p = k.p();
    assert_eq!(p.media.len(), 1, "one recording: {r}");
    assert_eq!(p.media.values().next().unwrap().info.video[0].frames, 100, "{r}");
    k.ok("timeline", json!({"op": "from_media", "media": [format!("media:{}", p.media.keys().next().unwrap())], "name": "Cut"}));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("Card.pounce")}));
    Some(k)
}
const JOINS: [i64; 5] = [0, 49, 50, 51, 99];
fn frames(k: &Kit) -> i64 {
    let p = k.p();
    let m = p.media.values().next().unwrap();
    assert!(!m.offline && pn_media::probe(std::path::Path::new(&m.path)).unwrap().video[0].frames == m.info.video[0].frames, "{}", m.path);
    m.info.video[0].frames
}
/// Every piece goes along: archives, copies and moves show the whole recording, and a move takes all of it.
#[test]
fn recordings_in_pieces_travel_whole() {
    let Some(k) = pieces("pieces") else { return };
    k.app.allow("move").unwrap();
    let before = k.pictures(&JOINS);
    let d = k.dir.join("Archive");
    let w = k.ok("project_package", json!({"op": "archive", "path": d, "handles": "5f"}));
    assert_eq!(w["left_out"], json!([]), "{w}");
    assert!(d.join("Media/GX010123/GX010123.MP4").is_file() && d.join("Media/GX010123/GX020123.MP4").is_file(), "{w}");
    let o = empty("pieces-there");
    let r = o.ok("project_package", json!({"op": "restore", "path": d, "to": o.dir.join("R")}));
    assert_eq!((r["offline"].clone(), frames(&o)), (json!([]), 100), "{r}");
    assert!(o.pictures(&JOINS) == before);
    let to = k.dir.join("copied");
    let r = k.ok("media_manage", json!({"op": "copy", "to": to}));
    assert_eq!((r["failed"].clone(), frames(&k)), (json!([]), 100), "{r}");
    assert!(k.pictures(&JOINS) == before && std::path::Path::new(&k.p().media.values().next().unwrap().path).starts_with(&to));
    let r = k.ok("media_manage", json!({"op": "move", "to": k.dir.join("moved")}));
    assert_eq!((r["failed"].clone(), frames(&k)), (json!([]), 100), "{r}");
    assert!(k.pictures(&JOINS) == before);
    assert!(!to.join("GX010123/GX010123.MP4").exists() && !to.join("GX010123/GX020123.MP4").exists(), "all of it went: {r}");
}
/// Words of the project stand for something in file names and burned-in texts, and nothing else does.
#[test]
fn words_of_the_project_are_words_of_a_render() {
    let k = two_clips("words");
    k.app.engine.doc.edit("x", "", |p| {
        p.vars.insert("client".into(), "ACME/West".into());
        Ok(())
    }).unwrap();
    let set = |v: Value| k.run("param_set", json!({"target": "job:0", "values": v}));
    set(json!({"file_name": "{client} {timeline}", "burn_top": "{client} {timecode}"})).unwrap();
    let c = k.ok("render", json!({"op": "check", "job": "job:0"}));
    assert!(!c.to_string().contains("stands for nothing"), "{c}");
    let p = k.p();
    let s = p.active().unwrap();
    assert_eq!(pn_engine::job::file_stem_of(&p.draft, &p, s), "ACME_West Cut");
    set(json!({"burn_top": "{nobody}", "file_name": "{nobody}"})).unwrap();
    let c = k.ok("render", json!({"op": "check", "job": "job:0"}));
    assert!(c.to_string().matches("stands for nothing").count() >= 2, "{c}");
}
/// Compositions go where the clips go that show them, and what a parameter follows is the clip beside it: in copies of timelines, variants,
/// packages of one timeline, archives with handles and merges.
#[test]
fn compositions_and_expressions_travel() {
    let Some(k) = pieces("comps") else { return };
    let clip = k.p().active().unwrap().video[0].clips[0].id;
    k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")], "name": "Inside"}));
    k.ok("comp", json!({"op": "create", "name": "Unused"}));
    // its sound would use the recording too
    let sound = k.p().active().unwrap().audio[0].clips[0].id;
    k.ok("edit", json!({"op": "unlink", "clips": [format!("clip:{sound}")]}));
    k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{sound}")]}));
    // the composition shows a part of it alone
    k.ok("trim", json!({"op": "resize", "clip": format!("clip:{clip}"), "edge": "tail", "to": "52f"}));
    let t = k.ok("title", json!({"op": "add", "text": "T", "at": "0f", "dur": "2"}));
    let title = format!("{}", t["clip"].as_str().or(t["clips"][0].as_str()).unwrap_or_else(|| panic!("{t}")));
    k.ok("param_set", json!({"target": title, "values": {"opacity": {"link": format!("@clip:{clip}.opacity * 0.5")}}}));
    k.ok("param_set", json!({"target": format!("clip:{clip}"), "values": {"opacity": 80}}));
    k.ok("project", json!({"op": "save"}));
    const SHOWN: [i64; 4] = [0, 20, 49, 51];
    let before = k.pictures(&SHOWN);
    // the title of a timeline follows the composition of the same timeline
    let follows = |p: &Project, s: Id| {
        assert_eq!(validate::validate(p), Vec::<String>::new());
        let s = &p.sequences[&s];
        let c = s.tracks().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title).unwrap();
        let text = c.video.link("opacity").unwrap().text.to_string();
        let id: Id = text.strip_prefix("@clip:").and_then(|t| t.split('.').next()).and_then(|t| t.parse().ok()).unwrap();
        let on = s.clip(id).unwrap_or_else(|| panic!("{text} is not in {}", s.name));
        assert!(on.kind == ClipKind::Comp && p.comps[&on.comp].name == "Inside", "{text}");
        id
    };
    let main = k.p().active_sequence;
    assert_eq!(follows(&k.p(), main), clip);
    k.ok("timeline", json!({"op": "duplicate", "timeline": format!("timeline:{main}"), "name": "Copy"}));
    let copy = k.p().sequences.values().find(|s| s.name == "Copy").unwrap().id;
    assert_ne!(follows(&k.p(), copy), clip);
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{main}")}));
    k.ok("variant", json!({"op": "create", "shape": "9:16"}));
    let v = *k.p().story.variants.keys().next().unwrap();
    let in_variant = follows(&k.p(), v);
    assert_ne!(in_variant, clip);
    k.ok("variant", json!({"op": "update", "timeline": format!("timeline:{v}")}));
    assert_eq!(follows(&k.p(), v), in_variant, "an update finds its clips again");
    // one timeline as a package: its composition and what that loads, and nothing else
    let f = k.dir.join("one.pouncepkg");
    k.ok("project_package", json!({"op": "write", "path": f, "timelines": [format!("timeline:{main}")], "used_only": true, "media": "originals"}));
    let o = empty("comps-there");
    let r = o.ok("project_package", json!({"op": "restore", "path": f, "to": o.dir.join("R")}));
    let p = o.p();
    assert_eq!((p.comps.len(), p.media.len(), p.sequences.len(), r["offline"].clone()), (1, 1, 1, json!([])), "{r}");
    assert!(o.pictures(&SHOWN) == before, "the same pictures from the package");
    // an archive with handles does not cut what a composition shows from any place on
    let d = k.dir.join("Archive");
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{main}")}));
    k.ok("project_package", json!({"op": "archive", "path": d, "handles": "5f"}));
    let a = empty("comps-archive");
    a.ok("project_package", json!({"op": "restore", "path": d, "to": a.dir.join("R")}));
    assert!(a.pictures(&SHOWN) == before && a.p().comps.len() == 2);
    // taken into another project, where the same numbers mean other things
    let x = two_clips("comps-merge");
    x.ok("comp", json!({"op": "create", "name": "Own"}));
    let r = x.ok("project_package", json!({"op": "merge", "path": f}));
    let p = x.p();
    let s = p.sequences.values().find(|s| s.name == "Cut" && s.tracks().any(|t| t.clips.iter().any(|c| c.kind == ClipKind::Comp))).unwrap_or_else(|| panic!("{r}")).id;
    follows(&p, s);
    assert_eq!(p.comps.values().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Own", "Inside"]);
    // without its media it is told as one that has nothing to show
    let e = k.dir.join("empty.pouncepkg");
    k.ok("project_package", json!({"op": "write", "path": e, "timelines": [format!("timeline:{main}")], "used_only": true}));
    let n = empty("comps-empty");
    n.ok("project_package", json!({"op": "restore", "path": e, "to": n.dir.join("R")}));
    let gone = k.dir.join("card.away");
    std::fs::rename(k.dir.join("card"), &gone).unwrap();
    n.ok("project", json!({"op": "open", "path": n.p().path, "discard": true}));
    let found = n.ok("project", json!({"op": "validate"}))["findings"].to_string();
    assert!(found.contains("loaders of compositions have nothing to show") && !found.contains("do not apply"), "{found}");
}
/// What only a composition loads is used: it is counted, not removed unasked, and emptying the trash keeps it; a timeline that it loads too.
#[test]
fn what_compositions_load_is_in_use() {
    let Some(k) = pieces("comps-used") else { return };
    let p = k.p();
    let (m, main) = (*p.media.keys().next().unwrap(), p.active_sequence);
    let clip = p.active().unwrap().video[0].clips[0].id;
    k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")], "name": "Inside"}));
    // its sound would use the recording too
    let sound = k.p().active().unwrap().audio[0].clips[0].id;
    k.ok("edit", json!({"op": "unlink", "clips": [format!("clip:{sound}")]}));
    k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{sound}")]}));
    assert!(k.p().sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).all(|c| c.media != m), "only the composition shows it");
    let used = |k: &Kit| k.ok("media_get", json!({"ids": [format!("media:{m}")], "fields": ["basic", "usage"]}))["items"][0].clone();
    let u = used(&k);
    assert!(u["used_by"].as_array().is_some_and(|v| !v.is_empty()), "{u}");
    assert_eq!(k.ok("media_get", json!({"unused": true}))["total"], 0);
    assert!(k.no("media_set", json!({"op": "remove", "ids": [format!("media:{m}")]})).contains("still used by"));
    // a timeline that a composition shows, and a composition that no timeline shows
    let t = k.ok("timeline", json!({"op": "create", "name": "Loaded", "rate": "25", "size": [64, 64]}));
    assert!(t.is_object());
    let loaded = k.p().sequences.values().find(|s| s.name == "Loaded").unwrap().id;
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{main}")}));
    let c = k.ok("comp", json!({"op": "create", "name": "Alone"}))["comp"].clone();
    k.ok("comp", json!({"op": "add", "comp": c, "kind": "timeline", "source": format!("timeline:{loaded}")}));
    k.ok("media_set", json!({"op": "trash", "ids": [format!("media:{m}"), format!("timeline:{loaded}")]}));
    let r = k.ok("media_set", json!({"op": "trash_empty"}));
    let p = k.p();
    assert!(p.media.contains_key(&m), "{r}");
    assert!(p.sequences.contains_key(&loaded), "{r}");
    assert_eq!(validate::validate(&p), Vec::<String>::new());
}
