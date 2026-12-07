//! b-mend58  judge 44a's fault 10 as the lead decided it): unsaved work without the mark of the version that kept it (`minor` in its
//! header: 0.4.x's, or 0.5.0's, and nothing in it tells which) is taken up as it is shown now, and the notes say what an older Pounce may have shown otherwise.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use pn_base::Id;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A DNG that holds a tone curve, which 0.4 took out of its light above white.
fn dng(at: &Path) {
    let curve: Vec<u8> = (0..=64).flat_map(|i| { let x = i as f32 / 64.0; [x, x.powf(0.55)] }).flat_map(f32::to_le_bytes).collect();
    let more = vec![(50730, 10, 1, [1i32, 1].iter().flat_map(|x| x.to_le_bytes()).collect()), (50940, 11, 130, curve)];
    dng::write_with(at, 480, 320, "2026:09:03 06:45:12", |x, _| [0.08 * 1.35f64.powi((x * 10 / 480) as i32); 3], more);
}
/// The photos of clips as they are exported.
fn pictures(d: &photos::Desk, clips: &[String], name: &str) -> Vec<Vec<[f32; 4]>> {
    clips.iter().enumerate().map(|(i, c)| {
        let o = d.f.call("photo", json!({"op": "export", "ids": [c], "folder": d.dir.join(format!("{name}{i}")), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap_or_else(|| panic!("exported {c}: {o}")))).unwrap().px
    }).collect()
}
fn said(d: &photos::Desk, answer: &Value) -> String {
    d.f.call("project_get", json!({}))["project"]["notes"].to_string() + &answer.to_string()
}

/// A person works in 0.5.0 in a film that is saved: they import a DNG with a tone curve and a photo of another shape than the album, give both clarity, and the
/// program ends before they save. 0.5.0 wrote the journal that this version writes, without `minor`. Taken up after the update every photo is the picture that
/// it was, to the last pixel; the notes say that an older Pounce may have made the work, and name that DNG and those photos, not the DNG that the film had.
/// The same work with its mark (from 0.5.1 on) is taken up the same, and nothing is said.
#[test]
fn unsaved_work_of_050_is_taken_up_as_it_was_shown_and_told() {
    let d = photos::desk("b58-050");
    let (one, two) = (d.dir.join("DJI_0001.dng"), d.dir.join("DJI_0002.dng"));
    dng(&one);
    dng(&two);
    let square = d.dir.join("square.png");
    let px = (0..240 * 240).map(|k| { let (x, y) = ((k % 240) as f32 / 240.0, (k / 240) as f32 / 240.0); [x, y, 0.4, 1.0] }).collect();
    pn_media::save_image(&square, &pn_media::Image { w: 240, h: 240, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let import = |f: &PathBuf| d.f.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let had = import(&one);
    let placed = |ids: &[&String]| -> Vec<String> {
        let o = d.f.call("photo", json!({"op": "album", "name": "D", "ids": ids}));
        o["added"].as_array().unwrap_or_else(|| panic!("placed: {o}")).iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect()
    };
    let mut clips = placed(&[&had]);
    let film = d.dir.join("film.pounce");
    d.f.call("project", json!({"op": "save_as", "path": film}));
    // not saved
    let (made, shape) = (import(&two), import(&square));
    let new = placed(&[&made, &shape]);
    d.f.call("photo", json!({"op": "edit", "ids": new, "values": {"clarity": 40}}));
    clips.extend(new.iter().cloned());
    let was = pictures(&d, &clips, "was");
    let kept = PathBuf::from(d.f.call("project", json!({"op": "autosave"}))["autosaved"].as_str().expect("unsaved work"));
    let marked = std::fs::read_to_string(&kept).unwrap();
    // (the first one is of the header, which the file begins with)
    let of_050 = marked.replacen(&format!(",\"minor\":{}", pn_model::FORMAT_MINOR), "", 1);
    let head = |t: &str| serde_json::from_str::<Value>(t).unwrap()["journal"].clone();
    assert!(marked.starts_with("{\"journal\":") && head(&marked)["minor"] == pn_model::FORMAT_MINOR && head(&of_050).is_object() && head(&of_050).get("minor").is_none(), "{} {}", head(&marked), head(&of_050));
    for (what, text, told) in [("marked", &marked, false), ("of 0.5.0", &of_050, true)] {
        let f = d.dir.join(format!("work {what}.pounce"));
        std::fs::write(&f, text).unwrap();
        let r = d.f.call("project", json!({"op": "recover", "path": f, "discard": true}));
        let notes = said(&d, &r);
        let p = d.f.app.project();
        let dng: Id = pn_commands::id_of(&json!(made)).unwrap();
        assert!(!p.media[&dng].decode.raw.curve_out && p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).all(|c| !c.by_frame), "{what}: nothing is shown as 0.4 showed it; {notes}");
        let now = pictures(&d, &clips, &format!("{what} "));
        for ((c, x), y) in clips.iter().zip(&was).zip(&now) {
            assert!(x == y, "{what}: {c} is another picture; {notes}");
        }
        let older = notes.contains("this unsaved work may have been made by an older Pounce (0.4, or 0.5.0) and is shown as this version shows it");
        assert_eq!(older, told, "{what}: {notes}");
        if told {
            assert!(notes.contains(&format!("white: {made}")) && !notes.contains(&format!("white: {had}")), "{what}, the DNG: {notes}");
            assert!(notes.contains("frame of their album: clip:") && new.iter().any(|c| notes.contains(c.as_str())), "{what}, the photos: {notes}");
        }
    }
}
