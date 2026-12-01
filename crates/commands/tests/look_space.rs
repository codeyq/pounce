//! Looks: mix 0 is the picture as it was, mix 1 is the look; a LUT in a place where it gets another space than it was made for is named, with what it
//! gets and where it would get the right thing, and one that gets the right thing is not.
mod patches;
use patches::*;
use pn_color::looks;
use serde_json::{Value, json};

fn map(c: &[V3], f: impl Fn(V3) -> V3) -> Vec<V3> {
    c.iter().map(|c| f(*c)).collect()
}
fn sample(id: &str) -> impl Fn(V3) -> V3 {
    let l = looks::builtin(id).unwrap();
    move |c| l.sample(c.map(|v| v as f32)).map(|v| v as f64)
}
fn mixed(a: &[V3], b: &[V3], k: f64) -> Vec<V3> {
    a.iter().zip(b).map(|(a, b)| [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * k)).collect()
}
/// Sentences that came with a result.
fn said(v: &Value) -> String {
    v.get("warnings").map(|w| w.to_string()).unwrap_or_default()
}
/// A clip of finished pictures on a Rec.709 timeline.
fn display(name: &str) -> Rig {
    let r = Rig::new(name, 1);
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709", "drt": "pounce"}}));
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "rec709"}));
    r
}
#[test]
fn mix_0_is_the_picture_and_mix_1_is_the_look() {
    let r = display("look-mix");
    let plain = r.shown(0);
    for id in ["teal_orange", "noir", "print_warm"] {
        let look = map(&plain, sample(id));
        assert!(apart(&plain, &look) > 0.02, "{id} does something");
        for mix in [0.0, 0.3, 1.0] {
            let w = r.ok("lut", json!({"op": "look", "clips": [r.clip(0)], "lut": format!("builtin:{id}"), "mix": mix}));
            r.is(0, &mixed(&plain, &look, mix), &format!("{id} {mix}"));
            assert_eq!(said(&w), "", "{id} gets what it was made for");
            r.ok("grade", json!({"op": "look", "clips": [r.clip(0)], "lut": format!("builtin:{id}"), "mix": mix}));
            r.is(0, &mixed(&plain, &look, mix), &format!("{id} {mix} by the other command"));
        }
    }
    r.ok("lut", json!({"op": "look", "clips": [r.clip(0)], "lut": ""}));
    r.is(0, &plain, "taken off");
}
/// A film look is the conversion of camera light: the codes of DaVinci Intermediate go in, Rec.709 comes out; without any of it the managed picture.
#[test]
fn a_film_look_is_the_conversion() {
    let r = Rig::new("look-film", 1);
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709", "drt": "pounce"}}));
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "nlog"}));
    let managed = r.shown(0);
    // N-Log as DaVinci Intermediate, without any code of Pounce
    let di = rows(&reference()["spaces"]["nlog"]);
    for id in ["film_print", "film_vivid", "film_mono"] {
        let film = map(&di, sample(id));
        assert!(apart(&film, &managed) > 0.05, "{id}");
        for mix in [0.0, 0.5, 1.0] {
            let w =
                r.ok("lut", json!({"op": "apply", "clips": [r.clip(0)], "lut": format!("builtin:{id}"), "stage": "camera", "mix": mix}));
            assert_eq!(said(&w), "", "{id} gets what it was made for");
            let got = r.shown(0);
            let want = mixed(&managed, &film, mix);
            for (g, w) in got.iter().zip(&want) {
                assert!((0..3).all(|c| (g[c] - w[c]).abs() < 4e-3), "{id} {mix}: {g:.4?} instead of {w:.4?}")
            }
        }
        // the same for a camera of another space
        r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "slog3-sgamut3cine"}));
        let want = map(&rows(&reference()["spaces"]["slog3-sgamut3cine"]), sample(id));
        let got = r.shown(0);
        assert!(got.iter().zip(&want).all(|(g, w)| (0..3).all(|c| (g[c] - w[c]).abs() < 4e-3)), "{id} on S-Log3");
        r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "nlog"}));
    }
}
/// Every wrong place is named, with the LUT, what it expects, what it gets and where it would be right.
#[test]
fn a_lut_in_the_wrong_space_is_named() {
    let r = Rig::new("look-wrong", 1);
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709", "drt": "pounce"}}));
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "nlog"}));
    let holds = |s: &str, parts: &[&str]| parts.iter().all(|p| s.contains(p));
    let listed = |r: &Rig| r.ok("grade", json!({"op": "get", "clips": [r.clip(0)]}))["grades"][0]["wrong_space"].to_string();
    // a film look on the finished picture
    let w = said(&r.ok("lut", json!({"op": "look", "clips": [r.clip(0)], "lut": "builtin:film_print"})));
    assert!(holds(&w, &["film_print", "DaVinci", "Rec.709", "stage=camera"]), "{w}");
    assert!(holds(&listed(&r), &["film_print", "stage=camera"]), "it is also told later");
    // a camera conversion on the finished picture
    let w = said(&r.ok("grade", json!({"op": "look", "clips": [r.clip(0)], "lut": "builtin:nlog_to_rec709"})));
    assert!(holds(&w, &["nlog_to_rec709", "N-Log", "stage=camera"]), "{w}");
    r.ok("lut", json!({"op": "look", "clips": [r.clip(0)], "lut": ""}));
    assert_eq!(listed(&r), "[]");
    // a look for finished pictures as the camera LUT
    let w = said(&r.ok("lut", json!({"op": "apply", "clips": [r.clip(0)], "lut": "builtin:teal_orange", "stage": "camera"})));
    assert!(holds(&w, &["teal_orange", "finished picture", "N-Log", "op=look"]), "{w}");
    // a conversion fed with another space than its own
    let w = said(&r.ok(
        "grade",
        json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "lut", "lut": "builtin:slog3-sgamut3cine_to_rec709", "lut_input": "native"}),
    ));
    assert!(holds(&w, &["slog3-sgamut3cine_to_rec709", "S-Log3", "N-Log", "lut_input=auto"]), "{w}");
    let w = said(&r.ok(
        "grade",
        json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "lut", "lut": "builtin:slog3-sgamut3cine_to_rec709", "lut_input": "auto"}),
    ));
    assert_eq!(w, "", "auto converts to what it expects");
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "inherit"}));
    // nodes work in DaVinci Intermediate
    let w = said(&r.ok("lut", json!({"op": "apply", "clips": [r.clip(0)], "lut": "builtin:teal_orange"})));
    assert!(holds(&w, &["teal_orange", "finished picture", "DaVinci", "node:", "op=look"]), "{w}");
    let w = said(&r.ok("lut", json!({"op": "apply", "clips": [r.clip(0)], "lut": "builtin:nlog_to_rec709"})));
    assert!(holds(&w, &["nlog_to_rec709", "N-Log", "DaVinci", "stage=camera"]), "{w}");
    assert_eq!(
        said(&r.ok("lut", json!({"op": "apply", "clips": [r.clip(0)], "lut": "builtin:film_print"}))),
        "",
        "codes of DaVinci Intermediate are what a film look expects"
    );
    // behind a conversion node a look gets what it was made for
    let first = r.clips()[0].grade.as_ref().unwrap().nodes[0].id;
    let t = r.ok("grade_node", json!({"op": "add", "clip": r.clip(0), "after": first, "kind": "transform"}))["node"].as_u64().unwrap();
    let last = r.ok("grade_node", json!({"op": "add", "clip": r.clip(0), "after": t}))["node"].as_u64().unwrap();
    let at = |n: u64| format!("node:{}/{n}", r.clips()[0].id);
    r.ok("lut", json!({"op": "apply", "targets": [at(first)], "lut": ""}));
    let w = said(&r.ok("lut", json!({"op": "apply", "targets": [at(last)], "lut": "builtin:teal_orange"})));
    assert!(holds(&w, &["teal_orange", "finished picture"]), "{w}");
    r.ok("grade_node", json!({"op": "set", "node": at(t), "values": {"out_space": "rec709", "tone_map": "drt"}}));
    assert_eq!(said(&r.ok("lut", json!({"op": "apply", "targets": [at(last)], "lut": "builtin:teal_orange"}))), "");
    let w = said(&r.ok("lut", json!({"op": "apply", "targets": [at(last)], "lut": "builtin:film_print"})));
    assert!(holds(&w, &["film_print", "Rec.709"]), "{w}");
    // none of it, off, or an unknown LUT: nothing is claimed
    assert_eq!(said(&r.ok("lut", json!({"op": "apply", "targets": [at(last)], "lut": "builtin:film_print", "mix": 0.0}))), "");
    r.ok("grade", json!({"op": "reset", "clips": [r.clip(0)]}));
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input/some table.cube");
    std::fs::write(&p, "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
    for place in [
        json!({"op": "look", "clips": [r.clip(0)], "lut": p}),
        json!({"op": "apply", "clips": [r.clip(0)], "lut": p}),
        json!({"op": "apply", "clips": [r.clip(0)], "lut": p, "stage": "camera"}),
    ] {
        assert_eq!(said(&r.ok("lut", place.clone())), "", "{place}");
    }
    // looks and an output that holds scene light
    r.ok("grade", json!({"op": "reset", "clips": [r.clip(0)]}));
    r.ok("color_manage", json!({"op": "set", "values": {"output": "davinci-intermediate"}}));
    let w = said(&r.ok("lut", json!({"op": "look", "clips": [r.clip(0)], "lut": "builtin:teal_orange"})));
    assert!(holds(&w, &["teal_orange", "displays", "scene light"]), "{w}");
}
/// Which looks suit a clip.
#[test]
fn looks_are_listed_with_what_they_expect_and_whether_they_fit() {
    let r = Rig::new("look-list", 1);
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709", "drt": "pounce"}}));
    let of = |r: &Rig, key: &str, lut: &str| -> Value {
        let l = r.ok("lut", json!({"op": "list", "clip": r.clip(0)}));
        l[key].as_array().unwrap().iter().find(|x| x["lut"] == lut).unwrap_or_else(|| panic!("{lut}")).clone()
    };
    for (space, film, own) in [("nlog", true, "nlog"), ("rec709", false, "")] {
        r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": space}));
        let (look, f) = (of(&r, "looks", "builtin:noir"), of(&r, "looks", "builtin:film_print"));
        assert_eq!((look["fits"].as_bool(), look["expects"].as_str()), (Some(true), Some("rec709")));
        assert_eq!(
            (f["fits"].as_bool(), f["expects"].as_str(), f["group"].as_str()),
            (Some(film), Some("davinci-intermediate"), Some("film")),
            "{space}"
        );
        for c in ["nlog", "slog3-sgamut3cine"] {
            assert_eq!(of(&r, "camera_to_rec709", &format!("builtin:{c}_to_rec709"))["fits"], json!(c == own), "{c} on {space}");
        }
    }
    r.ok("color_manage", json!({"op": "set", "values": {"output": "davinci-intermediate"}}));
    assert_eq!(of(&r, "looks", "builtin:noir")["fits"], json!(false), "no display");
}
