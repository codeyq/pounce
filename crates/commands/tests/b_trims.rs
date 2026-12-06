//! Deliverables of one timeline (cm-trims): targets with their light, trims of clips and of the timeline for each, a sizing for each, pictures that are kept for
//! each, and renders for one whatever is shown.
mod common;
use common::*;
use pn_base::Id;

use pn_render::{Plan, RenderOpts};
use serde_json::{Value, json};
use std::sync::Arc;

fn kit(name: &str) -> (Kit, Vec<Id>) {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [64, 36]}));
    for _ in 0..2 {
        k.ok("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": "2s"}, "mode": "append"}));
    }
    let v: Vec<Id> = k.p().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    assert_eq!(v.len(), 2);
    (k, v)
}
fn targets(k: &Kit) {
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "values": {"output": "rec709", "peak_nits": 100}}));
    k.ok("color_manage", json!({"op": "trim", "target": "HDR", "values": {"output": "pq", "peak_nits": 1000, "paper_white": 203}}));
}
fn show(k: &Kit, t: &str) {
    let a = if t.is_empty() { json!({"op": "trim", "show": false}) } else { json!({"op": "trim", "target": t, "show": true}) };
    k.ok("color_manage", a);
}
/// One picture of each clip.
fn seen(k: &Kit) -> Vec<Vec<u8>> {
    k.pictures(&[10, 60])
}
fn px(k: &Kit, f: i64) -> Vec<[f32; 4]> {
    let p = k.p();
    let s = p.active().unwrap().clone();
    pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(f), &RenderOpts::new(64, 36)).unwrap().px)
}
fn identity(k: &Kit, f: i64) -> Option<pn_render::identity::Key> {
    let p = k.p();
    let s = p.active().unwrap().clone();
    Plan::build(&p, &s, s.rate.from_frame(f), &RenderOpts::new(64, 36)).identity().ok().map(|i| i.key)
}
#[test]
fn each_trim_renders_by_itself() {
    let (k, c) = kit("b-trims");
    let plain = seen(&k);
    targets(&k);
    // a target alone changes nothing that is not seen for it
    assert!(seen(&k) == plain);
    let clip = |i: usize| format!("clip:{}", c[i]);
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "clips": [clip(0)], "values": {"exposure": -1.0}}));
    k.ok("color_manage", json!({"op": "trim", "target": "HDR", "clips": [clip(0)], "values": {"exposure": 0.5, "saturation": -20}}));
    k.ok("color_manage", json!({"op": "trim", "target": "HDR", "clips": [clip(1)], "values": {"zoom": 2.0, "position": [8, 0]}}));
    assert!(seen(&k) == plain, "what is trimmed for a target is not seen without it");
    show(&k, "SDR");
    let sdr = seen(&k);
    assert!(sdr[0] != plain[0] && sdr[1] == plain[1], "the first clip is trimmed, the second one is as it was (the light is the project's)");
    show(&k, "HDR");
    let hdr = seen(&k);
    assert!(hdr[0] != sdr[0] && hdr[1] != sdr[1] && hdr[0] != plain[0]);
    let o = k.ok("color_manage", json!({"op": "trim"}));
    assert_eq!((o["shown"].as_str(), o["targets"][0]["clips"].as_i64(), o["targets"][1]["clips"].as_i64()), (Some("HDR"), Some(1), Some(2)), "{o}");
    // a change of one leaves the other as it is, to the bit
    k.ok("color_manage", json!({"op": "trim", "target": "HDR", "clips": [clip(0)], "values": {"exposure": -2.0}}));
    show(&k, "SDR");
    assert!(seen(&k) == sdr);
    show(&k, "HDR");
    assert!(seen(&k)[0] != hdr[0] && seen(&k)[1] == hdr[1]);
    show(&k, "");
    assert!(seen(&k) == plain);
    // the trim is behind the grade: what the grade makes it makes brighter or darker in the same way
    let before = {
        show(&k, "SDR");
        px(&k, 10)
    };
    k.ok("param_set", json!({"target": format!("node:{}/1", c[0]), "values": {"exposure": 1.0}}));
    let after = px(&k, 10);
    show(&k, "");
    let bare = px(&k, 10);
    let at = 18 * 64 + 20;
    assert!(after[at][1] > before[at][1] && after[at][1] < bare[at][1], "{} {} {}", before[at][1], after[at][1], bare[at][1]);
}
/// The whole of a timeline has a grade and a sizing of its own for a target.
#[test]
fn a_timeline_is_trimmed_and_sized_for_a_target() {
    let (k, _) = kit("b-trims-whole");
    targets(&k);
    let plain = seen(&k);
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "whole": true, "values": {"blanking": [0, 0, 9, 9], "saturation": -100, "exposure": 0.5}}));
    assert!(seen(&k) == plain);
    show(&k, "HDR");
    let hdr = seen(&k);
    show(&k, "SDR");
    let a = px(&k, 10);
    assert!(a[2 * 64 + 60][..3] == [0.0; 3] && a[33 * 64 + 60][..3] == [0.0; 3] && a[18 * 64 + 60][0] > 0.5, "the bars of this target");
    let p = k.p();
    let s = p.active().unwrap();
    assert!(s.sizing.is_empty() && s.grade.is_none() && s.trims.len() == 1, "the timeline itself is as it was");
    show(&k, "HDR");
    assert!(seen(&k) == hdr);
    let o = k.ok("color_manage", json!({"op": "trim", "target": "SDR", "whole": true, "remove": true}));
    assert_eq!(o["target"]["timelines"], json!([]));
    show(&k, "SDR");
    assert!(k.p().active().unwrap().trims.is_empty() && px(&k, 10)[2 * 64 + 60][0] > 0.5);
}
/// The light of a target is what the timeline is shown, measured and written in; its own settings are kept beside it.
#[test]
fn a_target_brings_its_light() {
    let (k, _) = kit("b-trims-light");
    targets(&k);
    k.ok("param_set", json!({"target": "timeline", "values": {"output": "display-p3"}}));
    let color = |k: &Kit| {
        let p = k.p();
        let c = p.color_of(p.active().unwrap()).into_owned();
        (c.output, c.peak_nits)
    };
    assert_eq!(color(&k).0, "display-p3");
    show(&k, "HDR");
    assert_eq!(color(&k), ("pq".into(), 1000.0));
    let p = k.p();
    let s = p.active().unwrap().clone();
    let plan = Plan::build(&p, &s, pn_base::Time::ZERO, &RenderOpts::new(64, 36));
    assert!(plan.out == pn_color::space("pq") && plan.peak == 1000.0, "{:?} {}", plan.out, plan.peak);
    // a setting of the timeline is read and changed as its own while it is seen for a target
    let g = k.ok("param_get", json!({"target": "timeline", "params": ["output", "target"]}));
    assert!(g.to_string().contains("display-p3") && g.to_string().contains("HDR"), "{g}");
    k.ok("param_set", json!({"target": "timeline", "values": {"target": ""}}));
    assert_eq!(color(&k).0, "display-p3");
    // what a target is not
    for (a, why) in [
        (json!({"op": "trim", "target": "Cinema"}), "no target 'Cinema'"),
        (json!({"op": "trim", "target": "Cinema", "values": {"peak_nits": 48}}), "made for"),
        (json!({"op": "trim", "target": "Cinema", "values": {"output": "nope"}}), "nope"),
        (json!({"op": "trim", "target": "HDR", "values": {"peak_nits": 0}}), "peak_nits"),
        (json!({"op": "trim", "target": "HDR", "values": {"size": 3}}), "no setting 'size'"),
        (json!({"op": "trim", "target": "a/b", "values": {"output": "pq"}}), "without /"),
        (json!({"op": "trim", "target": "HDR", "clips": ["all"], "whole": true, "values": {"exposure": 1}}), "not both"),
        (json!({"op": "trim", "target": "HDR", "clips": ["all"], "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "trim", "target": "HDR", "clips": ["all"]}), "values say"),
        (json!({"op": "trim", "values": {"exposure": 1}}), "which target"),
    ] {
        let e = k.no("color_manage", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    let e = k.no("param_set", json!({"target": "timeline", "values": {"target": "Cinema"}}));
    assert!(e.contains("no target 'Cinema'"), "{e}");
}
/// Addresses of trims are those of any parameters, one step each; keyframes are not taken.
#[test]
fn a_trim_is_set_like_any_other_parameters() {
    let (k, c) = kit("b-trims-address");
    targets(&k);
    let addr = format!("trim:{}/HDR", c[0]);
    k.ok("param_set", json!({"target": addr, "values": {"exposure": 0.75}}));
    let get = |k: &Kit| k.ok("param_get", json!({"target": addr, "params": ["exposure"]})).to_string();
    assert!(get(&k).contains("0.75"), "{}", get(&k));
    k.ok("history", json!({"op": "undo"}));
    assert!(k.p().active().unwrap().clip(c[0]).unwrap().trims.is_empty());
    let e = k.no("param_set", json!({"target": format!("trim:{}", c[0]), "values": {"exposure": 1.0}}));
    assert!(e.contains("seen for none"), "{e}");
    show(&k, "HDR");
    k.ok("param_set", json!({"target": format!("trim:{}", c[0]), "values": {"exposure": 1.0}}));
    let e = k.no("param_set", json!({"target": addr, "values": {"exposure": {"keys": [{"t": 0.0, "v": 0.0}, {"t": 1.0, "v": 1.0}]}}}));
    assert!(e.contains("no keyframes"), "{e}");
    // put back to what it is by itself there is no trim
    k.ok("color_manage", json!({"op": "trim", "target": "HDR", "clips": [format!("clip:{}", c[0])], "values": {"exposure": null}}));
    assert!(k.p().active().unwrap().clip(c[0]).unwrap().trims.is_empty());
    // a locked track keeps it
    let t = k.p().active().unwrap().video[0].id;
    k.ok("track", json!({"op": "set", "track": format!("track:{t}"), "values": {"locked": true}}));
    let e = k.no("color_manage", json!({"op": "trim", "target": "HDR", "clips": ["all"], "values": {"exposure": 1.0}}));
    assert!(e.contains("locked"), "{e}");
}
/// Pictures are kept for each: what was made for one is found again when it is seen again, and never shown for another.
#[test]
fn each_target_has_pictures_of_its_own() {
    let (k, c) = kit("b-trims-cache");
    targets(&k);
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "clips": [format!("clip:{}", c[0])], "values": {"exposure": -1.0}}));
    let mut ids = vec![];
    for t in ["", "SDR", "HDR", "SDR", "", "HDR"] {
        show(&k, t);
        ids.push((t, identity(&k, 10).expect("a picture that can be kept")));
    }
    for (i, a) in ids.iter().enumerate() {
        for b in &ids[i + 1..] {
            assert_eq!(a.1 == b.1, a.0 == b.0, "{} {}", a.0, b.0);
        }
    }
    // a trim of one does not touch what was kept for the other
    let hdr = ids[2].1;
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "clips": [format!("clip:{}", c[0])], "values": {"exposure": -2.0}}));
    show(&k, "HDR");
    assert!(identity(&k, 10) == Some(hdr));
    show(&k, "SDR");
    assert!(identity(&k, 10) != Some(ids[1].1));
}
/// Kept in the file, taken along by copies, gone with the target; a render is for one whatever is seen.
#[test]
fn kept_copied_rendered_and_taken_away() {
    let (k, c) = kit("b-trims-kept");
    targets(&k);
    k.ok("color_manage", json!({"op": "trim", "target": "HDR", "clips": [format!("clip:{}", c[0])], "values": {"exposure": -1.0, "zoom": 1.5}}));
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "whole": true, "values": {"exposure": 0.5}}));
    let file = k.dir.join("trims.pounce");
    k.ok("project", json!({"op": "save_copy", "path": file}));
    let p = pn_model::serialize::load_project(&file).unwrap();
    let q = k.p();
    assert_eq!((&p.targets, &p.active().unwrap().trims, &p.active().unwrap().clip(c[0]).unwrap().trims), (&q.targets, &q.active().unwrap().trims, &q.active().unwrap().clip(c[0]).unwrap().trims));
    assert!(p.targets.len() == 2 && !p.active().unwrap().trims.is_empty());
    // and into another project, which has a target of one of these names already
    let mut mine = pn_model::Project::default();
    mine.targets = vec![pn_model::trims::Target { name: "SDR".into(), output: "display-p3".into(), ..Default::default() }];
    pn_model::merge::absorb(&mut mine, p.clone(), "");
    assert_eq!(mine.targets.iter().map(|t| (t.name.as_str(), t.output.as_str())).collect::<Vec<_>>(), [("SDR", "display-p3"), ("HDR", "pq")]);
    // a copy of a clip, and both parts of one that is cut
    k.ok("edit", json!({"op": "split", "at": "1s"}));
    assert_eq!(k.p().active().unwrap().video[0].clips.iter().filter(|c| !c.trims.is_empty()).count(), 2);
    k.ok("history", json!({"op": "undo"}));
    // renders: one still for each, the timeline is seen for none
    let still = |t: &str| -> Vec<u8> {
        let f = k.dir.join(format!("{}.png", if t.is_empty() { "plain" } else { t }));
        let o = k.ok("render", json!({"op": "add", "path": f, "settings": {"kind": "still", "image_format": "png16", "target": t, "color_space": "rec709"}, "from": "10f", "to": "11f", "overwrite": true}));
        let job = o["job"].as_str().unwrap().to_string();
        for _ in 0..60 {
            let r = k.ok("job", json!({"op": "wait", "job": job, "timeout": 10}));
            if ["done", "failed", "cancelled"].iter().any(|s| r["state"] == *s) {
                assert_eq!(r["state"], "done", "{r}");
                break;
            }
        }
        std::fs::read(&f).unwrap()
    };
    let (none, sdr, hdr) = (still(""), still("SDR"), still("HDR"));
    assert!(none != sdr && none != hdr && sdr != hdr);
    assert_eq!(k.p().active().unwrap().target, "");
    show(&k, "HDR");
    assert!(still("") == hdr, "without one it is what is seen");
    show(&k, "");
    let e = k.no("render", json!({"op": "add", "path": k.dir.join("x.png"), "settings": {"kind": "still", "image_format": "png16", "target": "Cinema"}}));
    assert!(e.contains("no target 'Cinema'"), "{e}");
    // gone with its target, in one step
    k.ok("color_manage", json!({"op": "trim", "target": "HDR", "remove": true}));
    let p = k.p();
    assert!(p.targets.len() == 1 && p.active().unwrap().clip(c[0]).unwrap().trims.is_empty());
    k.ok("history", json!({"op": "undo"}));
    assert!(!k.p().active().unwrap().clip(c[0]).unwrap().trims.is_empty());
}
/// Inside of a compound clip as outside; damaged ones are mended or left out when a file is opened.
#[test]
fn nested_and_damaged() {
    let (k, c) = kit("b-trims-nested");
    targets(&k);
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "clips": [format!("clip:{}", c[0])], "values": {"exposure": -2.0}}));
    show(&k, "SDR");
    let flat = px(&k, 10);
    k.ok("compound", json!({"op": "create", "clips": [format!("clip:{}", c[0])], "name": "Inside"}));
    let nested = px(&k, 10);
    let worst = flat.iter().zip(&nested).flat_map(|(a, b)| (0..3).map(move |i| (a[i] - b[i]).abs())).fold(0f32, f32::max);
    assert!(worst < 0.01, "{worst}");
    let file = k.dir.join("damaged.pounce");
    let mut v: Value = serde_json::to_value(&*k.p()).unwrap();
    let seq = k.p().active_sequence.to_string();
    v["sequences"][&seq]["trims"] = json!([{"target": "", "params": {}}, {"target": "SDR"}, {"target": "SDR"}]);
    std::fs::write(&file, v.to_string()).unwrap();
    let p = pn_model::serialize::load_project(&file).unwrap();
    assert!(p.active().unwrap().trims.iter().all(|t| !t.target.is_empty()) && p.active().unwrap().trims.len() <= 1, "{:?}", p.active().unwrap().trims);
    let _ = Arc::new(());
}
