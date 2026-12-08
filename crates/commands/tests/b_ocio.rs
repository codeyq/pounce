//! An OpenColorIO configuration of a project (cm-ocio): what is in it, a view that renders, what goes with it, and what is refused.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn config() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../color/tests/ocio/config.ocio").canonicalize().unwrap()
}
fn names(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(|x| x["name"].as_str().or(x.as_str()).unwrap()).collect()
}
#[test]
fn a_configuration_is_read_used_and_taken_away() {
    let k = empty("b-ocio");
    let before = k.p();
    // nothing is there
    let o = k.ok("color_manage", json!({"op": "ocio"}));
    assert!(o["ocio"]["config"] == "" && o["ocio"]["renders"] == false, "{o}");
    let e = k.no("color_manage", json!({"op": "ocio", "display": "sRGB - Display"}));
    assert!(e.contains("give config"), "{e}");
    // read: the rendering stays what it is
    let o = k.ok("color_manage", json!({"op": "ocio", "config": config()}));
    let c = &o["contains"];
    assert_eq!((c["version"].as_str(), c["aces_interchange"].as_str(), c["spaces_in_all"].as_u64()), (Some("2.4"), Some("ACES2065-1"), Some(14)));
    assert_eq!(names(&c["displays"]), ["sRGB - Display", "Rec.1886 Rec.709 - Display"]);
    assert_eq!((c["displays"][0]["output"].as_str(), c["displays"][1]["output"].as_str()), (Some("srgb"), Some("rec709")));
    assert_eq!(names(&c["displays"][0]["views"]), ["ACES 1.0", "ACES 1.0 warm", "Un-tone-mapped", "Raw"]);
    assert_eq!(c["displays"][0]["views"][1]["looks"], "+Warm, -Contrast");
    assert_eq!(names(&c["looks"]), ["Warm", "Contrast", "Corrected", "Not there"]);
    let hidden: Vec<&Value> = c["spaces"].as_array().unwrap().iter().filter(|s| s["inactive"] == true).collect();
    assert!(hidden.len() == 1 && hidden[0]["name"] == "Hidden", "{c}");
    let p = k.p();
    assert_eq!((p.color.ocio.as_str(), p.color.drt.as_str(), p.color.output.as_str()), (config().to_str().unwrap(), "pounce2", before.color.output.as_str()));
    let o = k.ok("color_manage", json!({"op": "ocio", "text": "acescc"}));
    assert_eq!(names(&o["contains"]["spaces"]), ["ACEScct"]);
    // the folder of it does as well, and the first view of the first display is what is not said
    let o = k.ok("color_manage", json!({"op": "ocio", "config": config().parent().unwrap(), "display": "sRGB - Display"}));
    assert!(o["ocio"]["renders"] == true && o["ocio"]["view"] == "ACES 1.0" && o["warnings"].to_string().contains("output is sRGB now"), "{o}");
    let p = k.p();
    assert_eq!((p.color.drt.as_str(), p.color.output.as_str()), ("ocio", "srgb"));
    k.app.engine.doc.undo();
    assert_eq!(k.p().color.drt, "pounce2");
    k.app.engine.doc.redo();
    // another view, another display, looks of one's own
    k.ok("color_manage", json!({"op": "ocio", "view": "ACES 1.0 warm", "looks": "Corrected"}));
    assert_eq!((k.p().color.ocio_view.as_str(), k.p().color.ocio_looks.as_str()), ("ACES 1.0 warm", "Corrected"));
    k.ok("color_manage", json!({"op": "ocio", "display": "rec.1886 rec.709 - display", "view": "aces 2.0"}));
    let p = k.p();
    assert_eq!((p.color.ocio_display.as_str(), p.color.ocio_view.as_str(), p.color.ocio_looks.as_str(), p.color.output.as_str()), ("Rec.1886 Rec.709 - Display", "ACES 2.0", "", "rec709"));
    let o = k.ok("color_manage", json!({"op": "ocio", "display": "Rec.2100-PQ - Display"}));
    assert!(o["ocio"]["display"] == "Rec.2100-PQ - Display" && k.p().color.output == "pq" && k.p().color.peak_nits == 1000.0, "{o}");
    // the rendering of Pounce again, and back
    k.ok("color_manage", json!({"op": "set", "values": {"drt": "pounce"}}));
    k.ok("param_set", json!({"target": "project", "values": {"drt": "ocio"}}));
    assert_eq!(k.p().color.drt, "ocio");
    // saved and opened
    let t = serde_json::to_string(&*k.p()).unwrap();
    let q: pn_model::Project = serde_json::from_str(&t).unwrap();
    assert!(q == *k.p() && pn_model::colour_ids::unknown(&q).is_empty());
    // taken away
    k.ok("color_manage", json!({"op": "ocio", "config": ""}));
    let p = k.p();
    assert_eq!((p.color.ocio.as_str(), p.color.ocio_view.as_str(), p.color.drt.as_str()), ("", "", "pounce2"));
    let e = k.no("color_manage", json!({"op": "set", "values": {"drt": "ocio"}}));
    assert!(e.contains("needs a view"), "{e}");
    let e = k.no("param_set", json!({"target": "project", "values": {"drt": "ocio"}}));
    assert!(e.contains("needs a view"), "{e}");
}
#[test]
fn what_is_wrong_is_said_and_changes_nothing() {
    let k = empty("b-ocio-wrong");
    let d = k.dir.join("cfg");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("config.ocio");
    std::fs::write(&f, "ocio_profile_version: 2\ncolorspaces:\n  - !<ColorSpace> {name: a, isdata: [}\n").unwrap();
    let before = k.p();
    for (a, want) in [
        (json!({"op": "ocio", "config": d.join("nothing.ocio")}), "there is no file"),
        (json!({"op": "ocio", "config": &f}), "line 3"),
        (json!({"op": "ocio", "config": config(), "display": "Nowhere"}), "has no display 'Nowhere'"),
        (json!({"op": "ocio", "config": config(), "display": "sRGB - Display", "view": "Nowhere"}), "has no view 'Nowhere'"),
        (json!({"op": "ocio", "config": config(), "display": "sRGB - Display", "looks": "Nowhere"}), "no look 'Nowhere'"),
        (json!({"op": "ocio", "config": config(), "display": "sRGB - Display", "looks": "Not there"}), "nowhere.cube"),
        (json!({"op": "ocio", "config": "", "view": "x"}), "takes the configuration away"),
    ] {
        let e = k.no("color_manage", a.clone());
        assert!(e.contains(want), "{a}: {e}");
        assert_eq!(*k.p(), *before, "{a}");
    }
    // a file that was mended is read again
    std::fs::write(&f, "ocio_profile_version: 2\ncolorspaces:\n  - !<ColorSpace> {name: a}\ndisplays:\n  sRGB:\n    - !<View> {name: Plain, colorspace: a}\n").unwrap();
    let o = k.ok("color_manage", json!({"op": "ocio", "config": &f}));
    assert_eq!((o["contains"]["version"].as_str(), o["contains"]["displays"][0]["output"].as_str()), (Some("2.0"), Some("srgb")));
    // what it lacks for a rendering is said: which of its spaces is ACES
    let e = k.no("color_manage", json!({"op": "ocio", "view": "Plain"}));
    assert!(e.contains("aces_interchange"), "{e}");
}
/// The effect is one like any other: by command, with its words, on a clip and in a node.
#[test]
fn the_effect_is_set_like_any_other() {
    let k = empty("b-ocio-fx");
    k.ok("color_manage", json!({"op": "ocio", "config": config()}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": "2s"}}));
    let c = k.p().active().unwrap().video[0].clips[0].id;
    let o = k.ok("fx", json!({"op": "add", "clips": [format!("clip:{c}")], "type": "ocio"}));
    let fx = k.p().active().unwrap().clip(c).unwrap().fx[0].id;
    k.ok("param_set", json!({"target": format!("fx:{fx}"), "values": {"mode": "display", "display": "sRGB - Display", "view": "ACES 1.0", "from": "ACEScg"}}));
    let g = k.ok("param_get", json!({"target": format!("fx:{fx}")}));
    assert!(g.to_string().contains("ACES 1.0"), "{g} {o}");
    let e = k.ok("schema_get", json!({"kind": "effect", "id": "ocio"}));
    for w in ["space", "display", "look", "file", "cdl", "saturation", "inverse"] {
        assert!(e.to_string().contains(w), "{w}: {e}");
    }
}
