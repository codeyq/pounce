//! Footage whose curve has no published formula (cm-closed-logs): recognised by its metadata, through the maker's own LUT in the codes of the camera, and
//! said. The LUTs are made here: none of a maker is in the repository.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A movie of a ramp whose metadata say what it was recorded in.
fn movie(f: &Path, key: &str, says: &str, model: &str) -> bool {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-y", "-f", "lavfi", "-i", "gradients=s=64x36:c0=black:c1=white:x0=0:y0=18:x1=63:y1=18:r=25:d=0.4,format=yuv422p10le", "-c:v", "prores_ks", "-profile:v", "3", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"]);
    c.args(["-movflags", "use_metadata_tags", "-metadata", &format!("{key}={says}"), "-metadata", &format!("com.apple.quicktime.model={model}"), "-threads", "4"]).arg(f);
    c.status().is_ok_and(|s| s.success())
}
fn lut(f: &Path, k: f32) -> pn_color::Lut {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let l = pn_color::Lut::from_fn(17, "made here", |c| [1.0 - c[0] * k, c[1] * 0.5 + 0.2, (c[0] + c[2]) * 0.5]);
    std::fs::write(f, l.to_cube()).unwrap();
    l
}
/// The library of this test, as a folder of the project.
fn kit(name: &str) -> (Kit, PathBuf) {
    let k = empty(name);
    let d = k.dir.join("luts");
    let mut p = Project::default();
    p.lut_dirs = vec![d.to_string_lossy().into_owned()];
    k.app.engine.doc.reset(p);
    (k, d)
}
fn picture(k: &Kit) -> Vec<[f32; 4]> {
    let p = k.p();
    let s = p.active().unwrap().clone();
    let plan = pn_render::Plan::build(&p, &s, Time::ZERO, &pn_render::RenderOpts { quality: pn_render::Quality::High, exact: true, ..pn_render::RenderOpts::new(64, 36) });
    let set = k.app.engine.frames.collect(&plan);
    pn_gpu::autorelease(|| pn_render::render_image(&pn_gpu::gpu().background, &plan, &k.app.engine.frames.lookup(&set))).unwrap().0.px
}
fn timeline(k: &Kit, media: &str) {
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    k.ok("place", json!({"source": {"media": media, "in": 0.0, "out": 0.4, "audio": false}}));
}
const WAYS: [(&str, &str, &str, &str, &str); 4] = [
    ("com.blackmagic-design.camera.gamma", "Blackmagic Design Film Gen 4", "bmdfilm4", "Blackmagic Pocket 4K Film to Video v4.cube", "Blackmagic Film Gen 4"),
    ("com.blackmagic-design.camera.gamma", "Blackmagic Design Film Gen 6", "bmdfilm6", "Blackmagic Gen 6 Film to Video.cube", "Blackmagic Gen 6"),
    ("com.zcam.gamma", "Z-Log2", "zlog2", "Z-Log2 to Rec709.cube", "Z CAM Z-Log2"),
    ("com.omsystem.picturemode", "OM-Log400", "omlog400", "OM-Log400_to_BT709.cube", "OM System OM-Log400"),
];
#[test]
fn footage_goes_through_the_lut_of_its_maker_in_native_codes() {
    for (i, (key, says, id, file, name)) in WAYS.iter().enumerate() {
        let (k, d) = kit(&format!("b-closed-{i}"));
        let f = k.dir.join("A001.mov");
        if !movie(&f, key, says, "Pocket Cinema Camera 4K") {
            return skips::missing("ffmpeg");
        }
        // another curve's LUT lies there too
        lut(&d.join("S-Log3 to Rec709.cube"), 0.1);
        let l = lut(&d.join(file), 0.8);
        let o = k.ok("media_import", json!({"paths": [f]}));
        let media = o["imported"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(o["imported"][0]["space"], *id, "{o}");
        // the answer says that the curve is not published, and what its picture goes through
        let note = o["notes"].to_string();
        assert!(note.contains(name) && note.contains("no published formula") && note.contains("as they are through") && note.contains(file), "{note}");
        let m = k.p().media.values().next().unwrap().clone();
        assert_eq!((m.pipeline.mode, m.pipeline.lut_input.as_str(), file_name(&m.pipeline.lut)), (PipelineMode::Lut, "native", *file));
        let g = k.ok("media_get", json!({"ids": [media], "fields": ["color"]}));
        let g = g["items"][0]["color"]["curve"].clone();
        assert!(g["formula"] == "not published" && g["codes"] == "native" && g["lut"].as_str().unwrap().ends_with(file), "{g}");
        let c = k.ok("color_manage", json!({"op": "cameras"}))["cameras"][0].clone();
        assert!(c["space"] == *id && c["space_name"] == *name && c["curve"]["formula"] == "not published" && c["lut_fed_with"] == json!({"space": id, "from_lut_name": false, "converted": false}), "{c}");
        // the picture: the codes of the camera through the table, nothing else
        timeline(&k, &media);
        let px = picture(&k);
        let (bare, _) = { k.ok("media_set", json!({"op": "transform", "ids": [media], "mode": "bypass"})); (picture(&k), ()) };
        let mut worst = 0f32;
        for x in 4..60 {
            let (at, src) = (px[18 * 64 + x], bare[18 * 64 + x]);
            let want = l.sample([src[0], src[1], src[2]]);
            worst = (0..3).map(|c| (at[c] - want[c]).abs()).fold(worst, f32::max);
        }
        assert!(worst < 0.004, "{id}: {worst}");
        assert!(bare[18 * 64 + 8][1] < 0.3 && bare[18 * 64 + 55][1] > 0.7, "it is a ramp");
        // an import is one step
        let mut last = PipelineMode::Inherit;
        for _ in 0..8 {
            last = k.p().media.values().next().map_or(last, |m| m.pipeline.mode);
            k.app.engine.doc.undo();
        }
        assert!(k.p().media.is_empty() && last == PipelineMode::Lut, "{last:?}");
    }
}
#[test]
fn the_lut_for_the_camera_comes_first_and_a_rule_before_it() {
    let (k, d) = kit("b-closed-models");
    let f = k.dir.join("A001.mov");
    if !movie(&f, WAYS[0].0, WAYS[0].1, "Blackmagic Pocket Cinema Camera 6K") {
        return skips::missing("ffmpeg");
    }
    for n in ["Blackmagic Broadcast Film to Video v4.cube", "Blackmagic Pocket 4K Film to Video v4.cube", "Blackmagic Pocket 6K Film to Extended Video v4.cube", "Blackmagic Pocket 6K Film to Rec2020 HLG v4.cube", "Blackmagic Pocket 6K Film to Video v4.cube", "Blackmagic Gen 5 Film to Video.cube", "Blackmagic 4.6K Film to Video v3.cube", "Gen4 by somebody.cube"] {
        lut(&d.join(n), 0.5);
    }
    k.ok("media_import", json!({"paths": [f]}));
    let m = k.p().media.values().next().unwrap().clone();
    assert_eq!(file_name(&m.pipeline.lut), "Blackmagic Pocket 6K Film to Video v4.cube");
    // what is offered for the camera: those for this curve, that one among the first
    let o = k.ok("media_browse", json!({"op": "suggest", "ids": [format!("media:{}", m.id)]}));
    let names: Vec<&str> = o["cameras"][0]["luts"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    assert!(names.len() == 5 && names[..2].iter().all(|n| n.contains("6K")) && names.iter().all(|n| n.ends_with("v4")), "{names:?}");
    // whoever chose something for the camera keeps it
    k.app.engine.doc.undo();
    k.ok("color_manage", json!({"op": "rule_set", "match": "bmdfilm4", "mode": "bypass"}));
    k.ok("media_import", json!({"paths": [f]}));
    let p = k.p();
    let m = p.media.values().next().unwrap();
    assert_eq!((m.pipeline.mode, p.resolve_pipeline(None, Some(m)).mode), (PipelineMode::Inherit, PipelineMode::Bypass));
}
#[test]
fn chosen_by_hand_for_a_recording_a_clip_and_with_a_lut_of_ones_own() {
    let (k, d) = kit("b-closed-hand");
    let f = k.dir.join("A001.mov");
    if !movie(&f, "com.x.title", "nothing", "X") {
        return skips::missing("ffmpeg");
    }
    let o = k.ok("media_import", json!({"paths": [f]}));
    let media = o["imported"][0]["id"].as_str().unwrap().to_string();
    let at = |k: &Kit| k.p().media.values().next().unwrap().clone();
    // no LUT is there: it is said, the codes are shown as they are, and what to do
    let o = k.ok("color_manage", json!({"op": "input", "ids": [media], "space": "Z-Log2"}));
    assert!(o["curves"][0]["lut"].is_null() && o["curves"][0]["formula"] == "not published" && o["curves"][0]["text"].as_str().unwrap().contains("as they are"), "{o}");
    assert_eq!((at(&k).color_space(), at(&k).pipeline.mode), ("zlog2", PipelineMode::Inherit));
    assert_eq!(pn_color::space("zlog2"), pn_color::space("rec709"));
    // it is there now
    lut(&d.join("Z-Log2 to Rec709.cube"), 0.5);
    let o = k.ok("color_manage", json!({"op": "input", "ids": [media], "space": "zlog2"}));
    assert!(o["curves"][0]["lut"].as_str().unwrap().ends_with("Z-Log2 to Rec709.cube") && o["curves"][0]["codes"] == "native", "{o}");
    let before = k.p();
    // read as something else again: the LUT that was for the curve goes with it
    k.ok("color_manage", json!({"op": "input", "ids": [media], "space": "nlog"}));
    assert_eq!((at(&k).color_space(), at(&k).pipeline.mode), ("nlog", PipelineMode::Inherit));
    k.app.engine.doc.undo();
    assert_eq!(*k.p(), *before);
    // every way to say it
    k.ok("media_set", json!({"op": "set", "ids": [media], "values": {"color_space": "auto"}}));
    assert_eq!(at(&k).pipeline.mode, PipelineMode::Inherit);
    k.ok("media_set", json!({"op": "set", "ids": [media], "values": {"color_space": "zlog2"}}));
    assert_eq!(at(&k).pipeline.mode, PipelineMode::Lut);
    k.ok("param_set", json!({"target": media, "values": {"color_space": "auto"}}));
    k.ok("param_set", json!({"target": media, "values": {"color_space": "Z-Log2"}}));
    assert_eq!((at(&k).color_space(), at(&k).pipeline.mode), ("zlog2", PipelineMode::Lut));
    k.ok("param_set", json!({"target": media, "values": {"color_space": "auto"}}));
    // one clip alone
    timeline(&k, &media);
    let clip = k.p().active().unwrap().video[0].clips[0].id;
    let o = k.ok("color_manage", json!({"op": "input", "clips": [format!("clip:{clip}")], "space": "zlog2"}));
    assert!(o["curves"][0]["clip"] == format!("clip:{clip}") && o["curves"][0]["codes"] == "native", "{o}");
    let c = k.p().active().unwrap().clip(clip).unwrap().clone();
    assert_eq!((c.input.space.as_str(), c.grade.as_ref().unwrap().pipeline.mode), ("zlog2", PipelineMode::Lut));
    assert_eq!((at(&k).color_space() == "zlog2", at(&k).pipeline.mode), (false, PipelineMode::Inherit));
    // a LUT of one's own goes with such a curve alone
    let own = k.dir.join("mine.cube");
    lut(&own, 0.3);
    let o = k.ok("color_manage", json!({"op": "input", "ids": [media], "space": "vivolog", "lut": own}));
    assert!(o["curves"][0]["lut"].as_str().unwrap().ends_with("mine.cube"), "{o}");
    let e = k.no("color_manage", json!({"op": "input", "ids": [media], "space": "nlog", "lut": own}));
    assert!(e.contains("no published formula"), "{e}");
    // saved, opened: what it is is known
    let text = serde_json::to_string(&*k.p()).unwrap();
    let p: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(pn_model::colour_ids::unknown(&p), vec![]);
    let _: Value = json!({});
}
