//! b-mend66, ai-provenance ("record AI operations per clip"): a photo that is written into a file names the agents who made something that is seen in it, in every format and by every way
//! of writing photos; who only writes it, or puts it into an album, has made nothing of it.
mod common;
use common::*;
use pn_commands::Ctx;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn by(k: &Kit, who: &'static str, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn go(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// An album of three photos that `who` made: (kit, clips).
fn album(name: &str, who: &'static str) -> (Kit, Vec<String>) {
    let k = empty(name);
    go(&k, "project", json!({"op": "new", "name": "P", "discard": true}));
    let files: Vec<PathBuf> = (0..3)
        .map(|n| {
            // (no numbers: files of numbers in a row are the frames of one recording)
            let f = k.dir.join(format!("{}.png", ["east", "north", "west"][n]));
            let px = (0..96 * 64).map(|i| [0.15 + 0.2 * n as f32 + (i % 96) as f32 / 400.0, 0.4, 0.3 + (i / 96) as f32 / 300.0, 1.0]).collect();
            std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w: 96, h: 64, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
            f
        })
        .collect();
    let ids: Vec<Value> = go(&k, "media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    by(&k, who, "photo", json!({"op": "album", "name": "A", "ids": ids}));
    let clips = k.p().active().unwrap().video.iter().flat_map(|t| &t.clips).map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>();
    assert_eq!(clips.len(), 3);
    (k, clips)
}
fn out(k: &Kit, name: &str) -> PathBuf {
    let d = k.dir.join(name);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// What comes into another project from a folder: names of the files, and who is named on each.
fn come(k: &Kit, d: &Path) -> Vec<(String, Vec<String>)> {
    go(k, "project", json!({"op": "new", "name": "Other", "discard": true}));
    // (pages are brought in by their names)
    let pages = std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "pdf"));
    go(k, "media_import", json!({"paths": pages.chain([d.to_path_buf()]).collect::<Vec<_>>()}));
    let mut v: Vec<_> = k.p().media.values().map(|m| (m.name.clone(), m.by_ai.keys().cloned().collect())).collect();
    v.sort();
    v
}
fn t(n: &str) -> Vec<String> {
    if n.is_empty() { vec![] } else { vec![n.to_string()] }
}
/// The agent edited the second of three: it alone is theirs, as every kind of file that photos are written as (HEIC is made by the hardware encoder and left out).
#[test]
fn every_kind_of_file_of_a_photo() {
    for format in ["jpeg", "png", "png8", "tiff", "tiff8", "exr", "avif"] {
        let _home = pn_base::Home::new();
        let (k, c) = album(&format!("bm66-kind-{format}"), "person");
        by(&k, "agent:t", "photo", json!({"op": "edit", "ids": [c[1]], "values": {"exposure": 0.7}}));
        let d = out(&k, "out");
        go(&k, "photo", json!({"op": "export", "ids": c, "folder": d, "format": format}));
        let v = come(&k, &d);
        assert_eq!(v.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), [t(""), t("t"), t("")], "{format}: {v:?}");
    }
}
/// As a job of the render queue, of an album; smaller, sharper, by two presets at once; on paper. Copied under another name.
#[test]
fn every_way_of_writing_photos() {
    let _home = pn_base::Home::new();
    let (k, c) = album("bm66-ways", "person");
    by(&k, "agent:t", "photo", json!({"op": "edit", "ids": [c[1]], "values": {"exposure": 0.7}}));
    let d = out(&k, "out");
    let j = go(&k, "render", json!({"op": "add", "photos": "A", "values": {"format": "png", "within": {"long": 48}, "sharpen": "screen"}, "path": out(&k, "out/queue")}));
    let r = go(&k, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert_eq!(r["state"], "done", "{r}");
    go(&k, "photo", json!({"op": "export", "ids": c, "folder": out(&k, "out/presets"), "presets": ["web", "print"]}));
    go(&k, "photo", json!({"op": "print", "ids": [c[1]], "path": d.join("agents.pdf")}));
    go(&k, "photo", json!({"op": "print", "ids": [c[0], c[2]], "columns": 2, "path": d.join("own.pdf")}));
    std::fs::copy(d.join("queue/north.png"), d.join("copied.png")).unwrap();
    let v = come(&k, &d);
    assert!(v.len() >= 3 + 6 + 2 + 1, "{v:?}");
    for (name, who) in &v {
        let theirs = name.starts_with("north") || name == "agents.pdf" || name == "copied.png";
        assert_eq!(*who, t(if theirs { "t" } else { "" }), "{name}: {v:?}");
    }
}
/// Photos that are numbered one after the other come in as one recording, which is of the agent who edited one of them.
#[test]
fn photos_that_come_in_as_one_recording() {
    for edited in [true, false] {
        let _home = pn_base::Home::new();
        let (k, c) = album(&format!("bm66-row-{edited}"), "person");
        // (another one, so that the book is not empty)
        by(&k, "agent:t", "photo", json!({"op": "edit", "ids": [c[2]], "values": {"exposure": 0.7}}));
        go(&k, "photo", json!({"op": "export", "ids": [c[2]], "folder": out(&k, "else"), "format": "exr"}));
        let d = out(&k, "out");
        go(&k, "photo", json!({"op": "export", "ids": if edited { c.clone() } else { vec![c[0].clone(), c[1].clone()] }, "folder": d, "format": "exr", "name": "shot{n}"}));
        let v = come(&k, &d);
        assert!(v.len() == 1 && v[0].1 == t(if edited { "t" } else { "" }), "{v:?}");
    }
}
/// An agent makes the album, says what is good in it, and writes the photos: nobody is named.
#[test]
fn who_only_writes_a_photo_made_nothing_of_it() {
    let _home = pn_base::Home::new();
    let (k, c) = album("bm66-only", "agent:t");
    by(&k, "agent:t", "photo", json!({"op": "tag", "ids": [c[0]], "rating": 4, "title": "The first"}));
    let d = out(&k, "out");
    by(&k, "agent:t", "photo", json!({"op": "export", "ids": c, "folder": d, "format": "png", "within": {"long": 64}, "sharpen": "screen"}));
    let j = by(&k, "agent:t", "render", json!({"op": "add", "photos": "A", "values": {"format": "jpeg"}, "path": d}));
    assert_eq!(by(&k, "agent:t", "job", json!({"op": "wait", "job": j["job"], "timeout": 25}))["state"], "done");
    by(&k, "agent:t", "photo", json!({"op": "print", "ids": c, "path": d.join("p.pdf")}));
    let v = come(&k, &d);
    assert!(v.len() == 7 && v.iter().all(|x| x.1.is_empty()), "{v:?}");
}
/// What lies over a photo in its album, and what is done to all of the album, is seen in the photo.
#[test]
fn what_is_seen_over_a_photo_is_whose_it_is() {
    for what in ["a title over the second", "a grade of all"] {
        let _home = pn_base::Home::new();
        let (k, c) = album(&format!("bm66-over-{}", what.len()), "person");
        let q = k.p().active().unwrap().clone();
        let second = q.find(c[1][5..].parse().unwrap()).unwrap().2.clone();
        match what {
            "a grade of all" => by(&k, "agent:t", "grade_node", json!({"op": "add", "clip": format!("timeline:{}", q.id)})),
            _ => by(&k, "agent:t", "title", json!({"op": "add", "at": second.start.secs(), "dur": second.dur.secs(), "text": "words"})),
        };
        let d = out(&k, "out");
        go(&k, "photo", json!({"op": "export", "ids": c, "folder": d, "format": "png"}));
        let v = come(&k, &d);
        let want = if what == "a grade of all" { ["t", "t", "t"] } else { ["", "t", ""] };
        assert_eq!(v.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), want.map(t), "{what}: {v:?}");
    }
}
/// Words over a photo are of who wrote them: in the call, or in a preset that the person takes.
#[test]
fn a_watermark_is_of_who_wrote_it() {
    for (who, preset) in [("person", false), ("agent:t", false), ("person", true), ("agent:t", true)] {
        let _home = pn_base::Home::new();
        let (k, c) = album(&format!("bm66-mark-{}-{preset}", who.len()), "person");
        let d = out(&k, "out");
        if preset {
            by(&k, who, "photo", json!({"op": "export_save", "preset": "Mine", "values": {"format": "png", "watermark": "© somebody"}}));
            go(&k, "photo", json!({"op": "export", "ids": c, "folder": d, "preset": "Mine"}));
        } else {
            by(&k, who, "photo", json!({"op": "export", "ids": c, "folder": d, "format": "png", "watermark": "© somebody"}));
        }
        let v = come(&k, &d);
        assert!(v.len() == 3 && v.iter().all(|x| x.1 == t(if who == "person" { "" } else { "t" })), "{who}, by a preset {preset}: {v:?}");
    }
}
/// What is missing is called as the call calls it.
#[test]
fn a_folder_that_is_missing_is_asked_for_by_its_name() {
    let (k, c) = album("bm66-folder", "person");
    let no = |tool: &str, a: Value| format!("{:#}", k.run_as(&PERSON, tool, a).expect_err("no folder"));
    let e = no("photo", json!({"op": "export", "ids": c}));
    assert!(e.contains("(folder)") && !e.contains("path"), "{e}");
    let e = no("render", json!({"op": "add", "photos": c}));
    assert!(e.contains("(path)"), "{e}");
}
