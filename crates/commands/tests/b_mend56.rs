//! b-mend56 : what 0.5 writes of a film carries its note, a film without it says what cannot be told, what goes with a recording is
//! pasted with it, a pair whose right eye 0.5 removes opens without a repair, macros that speak of contrast stay in their numbers.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use serde_json::{Value, json};
use std::path::Path;

fn noted(f: &Path) -> bool {
    pn_base::sys::noted(f, pn_model::older::WRITTEN).is_some()
}
/// Every way in which 0.5 writes a film notes what it wrote: a snapshot written as a film, a copy by the project manager, a template and its export, a library
/// that is backed up (judge 43a's test asks it of a rename, a duplicate and a move).
#[test]
fn every_way_in_which_05_writes_a_film_notes_it() {
    let d = photos::desk("m56-ways");
    d.album(&[photos::USUAL]);
    let lib = d.dir.join("library");
    std::fs::create_dir_all(&lib).unwrap();
    let film = lib.join("film.pounce");
    d.f.call("project", json!({"op": "save_as", "path": film}));
    d.f.call("snapshot", json!({"op": "add", "name": "one"}));
    let mut bad = vec![];
    let branch = d.dir.join("branch.pounce");
    let o = d.f.call("snapshot", json!({"op": "branch", "id": "one", "path": branch}));
    if !noted(&branch) {
        bad.push(format!("snapshot op=branch ({o}): no note"));
    }
    d.f.call("project", json!({"op": "save"}));
    let other = d.dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let o = d.f.call("project_manager", json!({"op": "copy", "path": film, "to": other}));
    if !noted(&other.join("film.pounce")) {
        bad.push(format!("project_manager op=copy ({o}): no note"));
    }
    d.f.call("project_template", json!({"op": "save", "name": "m56 template"}));
    let kept = pn_base::support_dir().join("Templates").join("m56 template.pounce");
    if !noted(&kept) {
        bad.push(format!("project_template op=save: no note on {}", kept.display()));
    }
    let exported = d.dir.join("template.pounce");
    let o = d.f.call("project_template", json!({"op": "export", "template": "m56 template", "path": exported}));
    if !noted(&exported) {
        bad.push(format!("project_template op=export ({o}): no note"));
    }
    std::fs::remove_file(&kept).unwrap();
    d.f.call("project_manager", json!({"op": "library_add", "path": lib, "name": "m56 library"}));
    let backup = d.dir.join("backup");
    let o = d.f.call("project_manager", json!({"op": "library_backup", "library": "m56 library", "to": backup}));
    d.f.call("project_manager", json!({"op": "library_remove", "name": "m56 library"}));
    if !noted(&backup.join("film.pounce")) {
        bad.push(format!("project_manager op=library_backup ({o}): the copy has no note"));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A DNG with a tone curve (as judge 43a's tests make it), in an album of a film that 0.5 saved; the film.
fn dng_film(d: &photos::Desk, dir: &Path) -> std::path::PathBuf {
    let curve: Vec<u8> = (0..=64)
        .flat_map(|i| {
            let x = i as f32 / 64.0;
            [x, x.powf(0.55)]
        })
        .flat_map(f32::to_le_bytes)
        .collect();
    let more = vec![(50730, 10, 1, [1i32, 1].iter().flat_map(|x| x.to_le_bytes()).collect()), (50940, 11, 130, curve)];
    std::fs::create_dir_all(dir).unwrap();
    dng::write_with(&dir.join("DJI_0001.dng"), 480, 320, "2026:09:03 06:45:12", |x, _| [0.08 * 1.35f64.powi((x * 10 / 480) as i32); 3], more);
    let m = d.f.call("media_import", json!({"paths": [dir.join("DJI_0001.dng")]}));
    d.f.call("photo", json!({"op": "album", "name": "D", "ids": [m["imported"][0]["id"]]}));
    let film = dir.join("film.pounce");
    d.f.call("project", json!({"op": "save_as", "path": film}));
    d.f.call("project", json!({"op": "close"}));
    film
}
/// A film without the note (here a copy of one of 0.5, with its DNG, in another folder: as one that 0.4.1 wrote anew, judge 43a's test) cannot be told from
/// one that 0.4.x wrote anew: its notes say so and name the DNG. The film that 0.5 saved opens without it, and so does what 0.5 kept of its work in an
/// autosave (no film).
#[test]
fn a_film_without_the_note_says_that_what_was_made_there_cannot_be_told() {
    let d = photos::desk("m56-lost");
    let film = dng_film(&d, &d.dir.join("first"));
    assert!(noted(&film));
    let o = d.f.call("project", json!({"op": "open", "path": film}));
    assert!(!o["notes"].to_string().contains("no note of the version"), "the film that 0.5 saved: {}", o["notes"]);
    d.f.call("marker", json!({"op": "add", "at": "0", "name": "kept"}));
    let kept = d.f.call("project", json!({"op": "autosave"}));
    let r = d.f.call("project", json!({"op": "recover", "path": kept["autosaved"], "discard": true}));
    assert!(!r.to_string().contains("no note of the version") && !d.f.call("project_get", json!({}))["project"]["notes"].to_string().contains("no note of the version"), "its autosave: {r}");
    d.f.call("project", json!({"op": "close", "discard": true}));
    let there = d.dir.join("copied");
    std::fs::create_dir_all(&there).unwrap();
    std::fs::copy(d.dir.join("first/DJI_0001.dng"), there.join("DJI_0001.dng")).unwrap();
    let copy = there.join("film.pounce");
    std::fs::write(&copy, std::fs::read(&film).unwrap()).unwrap();
    assert!(!noted(&copy), "(written anew: no attributes)");
    let o = d.f.call("project", json!({"op": "open", "path": copy}));
    let said = o["notes"].to_string();
    assert!(said.contains("no note of the version") && said.contains("DNG") && said.contains("media:"), "{said}");
}

/// What goes with a recording (its mattes; the right eye of a pair, judge 43a's test) is pasted with clips of it into another project, and named there by
/// what it became there.
#[test]
fn a_recording_pasted_into_another_project_brings_its_mattes() {
    let d = photos::desk("m56-mattes");
    let pic = |name: &str, v: f32| {
        let (w, h) = (64u32, 36u32);
        let px = (0..w * h).map(|k| [v + 0.3 * (k % w) as f32 / w as f32, v, 0.4, 1.0]).collect();
        let f = d.dir.join(name);
        pn_media::save_image(&f, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
        f
    };
    let (shot, matte) = (pic("shot.png", 0.1), pic("matte.png", 0.6));
    let m = d.f.call("media_import", json!({"paths": [shot, matte]}));
    let id = |i: usize| m["imported"][i]["id"].as_str().unwrap().to_string();
    d.f.call("media_set", json!({"op": "set", "ids": [id(0)], "values": {"mattes": [id(1)]}}));
    d.f.call("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [64, 36]}));
    let clip = d.f.call("place", json!({"source": {"media": id(0), "duration": "10f"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    d.f.call("edit", json!({"op": "copy", "clips": [clip]}));
    d.f.call("project", json!({"op": "new", "name": "other", "discard": true}));
    let (a, b, c) = (pic("grey.png", 0.5), pic("white.png", 0.9), pic("black.png", 0.0));
    d.f.call("media_import", json!({"paths": [a, b, c]}));
    d.f.call("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [64, 36]}));
    let o = d.f.call("edit", json!({"op": "paste", "at": "0"}));
    let p = d.f.app.project();
    let pasted = p.media.values().find(|m| m.path.ends_with("shot.png")).unwrap_or_else(|| panic!("the recording is pasted: {o}"));
    let names: Vec<String> = pasted.mattes.iter().map(|a| p.media.get(&a.media).map_or(format!("media {} (none)", a.media), |m| m.name.clone())).collect();
    assert_eq!(names, ["matte.png"], "the mattes of the pasted recording; answer {o}");
}

/// A recording of the right eye that 0.5 removes (with force: it parts the pair) leaves no pair that names nothing, and the film opens again without a
/// repair (the rule `media.eye` is for what a version before 8 removed).
#[test]
fn a_right_eye_that_05_removes_undoes_its_pair() {
    let d = photos::desk("m56-unpair");
    let pic = |name: &str| {
        let f = d.dir.join(name);
        pn_media::save_image(&f, &pn_media::Image { w: 64, h: 36, px: vec![[0.3, 0.3, 0.3, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
        f
    };
    let m = d.f.call("media_import", json!({"paths": [pic("left.png"), pic("right.png")]}));
    let id = |i: usize| m["imported"][i]["id"].as_str().unwrap().to_string();
    d.f.call("immersive", json!({"op": "pair", "left": id(0), "right": id(1)}));
    let r = d.f.call("media_set", json!({"op": "remove", "ids": [id(1)], "force": true}));
    let left = pn_commands::id_of(&json!(id(0))).unwrap();
    assert_eq!(d.f.app.project().media[&left].decode.right_eye, None, "{r}");
    let film = d.dir.join("film.pounce");
    d.f.call("project", json!({"op": "save_as", "path": film}));
    let o = d.f.call("project", json!({"op": "open", "path": film}));
    assert!(o["notes"].as_array().is_none_or(|n| n.is_empty()), "{}", o["notes"]);
}

/// A macro whose steps set a contrast is written in the numbers of now (version 2); one without stays readable by 0.4.x (version 1, judge 43a's test), and
/// says nothing of the numbers of 0.4.
#[test]
fn a_macro_that_speaks_of_contrast_keeps_the_numbers_of_now() {
    let f = cutting::picture_film("m56-macro", 1, (16, 16), (64, 64), |_, _, _| [0.4; 3]);
    let dir = pn_base::support_dir().join("Macros");
    let mut bad = vec![];
    for (name, steps, want) in [
        ("m56 contrast", json!([{"tool": "grade_node", "args": {"op": "set", "clip": f.clip, "node": 1, "values": {"contrast": 20}}}]), 2),
        ("m56 marker", json!([{"tool": "marker", "args": {"op": "add", "at": "0", "name": "here"}}]), 1),
    ] {
        f.call("macro", json!({"op": "set", "name": name, "steps": steps}));
        let file = dir.join(format!("{name}.json"));
        let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let got = f.call("macro", json!({"op": "get", "name": name}));
        std::fs::remove_file(&file).unwrap();
        if kept["version"].as_u64() != Some(want) || got.get("numbers").is_some() {
            bad.push(format!("{name}: version {} (want {want}), numbers {}", kept["version"], got["numbers"]));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
