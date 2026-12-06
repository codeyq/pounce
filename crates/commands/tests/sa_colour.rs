//! Sentences of the colour items that no test said : a parameter set back, which transform wins, the input of one clip, rules by
//! what a file says of itself, printer points, shares of curves, the stack of effects, automatic balance. Pictures are 24 patches of known codes
//! (`patches`), shown in DaVinci Intermediate, and what is expected of them is worked out here.
mod patches;
use patches::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn node(r: &Rig, k: usize) -> String {
    let c = r.clips()[k].clone();
    format!("node:{}/{}", c.id, c.grade.as_ref().map_or(1, |g| g.nodes[0].id))
}
fn set(r: &Rig, target: &str, v: Value) {
    r.ok("param_set", json!({"target": target, "values": v}));
}
fn map(v: &[V3], f: impl Fn(V3) -> V3) -> Vec<V3> {
    v.iter().map(|c| f(*c)).collect()
}
fn codes() -> Vec<V3> {
    rows(&reference()["codes"]).iter().map(|c| c.map(|v| v / 65535.0)).collect()
}
/// A rig whose patches go through grades as they are: node space and output are the space that the files are said to be in.
fn plain(name: &str, files: usize) -> Rig {
    let r = Rig::new(name, files);
    let ids: Vec<String> = (0..files).map(|k| r.addr(k)).collect();
    r.ok("color_manage", json!({"op": "input", "ids": ids, "space": "davinci-intermediate", "range": "full"}));
    for k in 0..files {
        r.is(k, &codes(), "the patches are what is in the files");
    }
    r
}
// ------------------------------------------------------------------ color-reset
/// "Reset parameter": null sets one parameter of a node back to its default, of every kind, and nothing else of it.
#[test]
fn one_parameter_of_a_node_is_set_back() {
    let r = plain("reset", 1);
    let s = schemas::node();
    let all = json!({"exposure": 0.6, "gain": [1.2, 0.9, 1.0, 1.1], "qual_on": true, "qual_mode": "luma", "nr_frames": 2, "mix_r": [0.8, 0.2, 0.0], "soft_high": 30, "curve_mix": [50, 100, 100, 100]});
    let n = node(&r, 0);
    set(&r, &n, all.clone());
    let value = |id: &str| r.clips()[0].grade.as_ref().unwrap().nodes[0].params.value(s, id, Time::ZERO);
    let ids: Vec<&String> = all.as_object().unwrap().keys().collect();
    let before: Vec<[f32; 4]> = ids.iter().map(|k| value(k)).collect();
    for (k, id) in ids.iter().enumerate() {
        assert_ne!(value(id), s.def(id).unwrap().def, "{id} is not its default to begin with");
        let steps = r.app.engine.doc.position().0;
        set(&r, &n, json!({id.as_str(): null}));
        assert_eq!(value(id), s.def(id).unwrap().def, "{id} is its default");
        for (j, other) in ids.iter().enumerate().filter(|x| x.0 != k) {
            assert_eq!(value(other), before[j], "{other} stays while {id} is set back");
        }
        assert_eq!(r.app.engine.doc.position().0, steps + 1, "one step");
        assert!(r.app.engine.doc.undo());
        assert_eq!(value(id), before[k], "{id} taken back");
    }
    // and the picture is the one without it
    set(&r, &n, json!({"gain": null, "qual_on": null, "nr_frames": null, "mix_r": null, "soft_high": null, "curve_mix": null}));
    let with = r.shown(0);
    assert!(apart(&with, &codes()) > 0.02);
    set(&r, &n, json!({"exposure": null}));
    r.is(0, &codes(), "the exposure was the last thing there");
}
// ------------------------------------------------------------------ cm-engine
/// "Per-clip resolution order": what a clip says wins over its medium, that over the rule of its camera, that over the project.
#[test]
fn a_clip_wins_over_its_medium() {
    let r = Rig::new("order", 1);
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "nlog", "range": "full"}));
    // two clips of the one medium
    r.ok("place", json!({"source": {"media": r.addr(0), "in": "0", "out": "2"}, "mode": "append"}));
    let managed = rows(&reference()["spaces"]["nlog"]);
    let codes = codes();
    assert!(apart(&managed, &codes) > 0.05);
    let both = |a: &[V3], b: &[V3], what: &str| {
        r.is(0, a, what);
        r.is(1, b, what);
    };
    both(&managed, &managed, "the project");
    r.ok("color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "bypass"}));
    both(&codes, &codes, "the rule over the project");
    set(&r, &r.addr(0), json!({"mode": "managed"}));
    both(&managed, &managed, "the medium over the rule");
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "bypass"}));
    both(&codes, &managed, "the clip over the medium");
    // the other way round
    set(&r, &r.addr(0), json!({"mode": "bypass"}));
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "managed"}));
    both(&managed, &codes, "the clip over the medium, managed");
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "inherit"}));
    both(&codes, &codes, "the medium again");
}
// ------------------------------------------------------------------ cm-override
/// "Override space per clip": the picture of that clip is the direct transform of the space that was said, another clip of the same medium is not.
#[test]
fn a_space_of_one_clip() {
    let r = Rig::new("clip-space", 2);
    r.ok("place", json!({"source": {"media": r.addr(0), "in": "0", "out": "2"}, "mode": "append"}));
    let reference = reference();
    let own = r.shown(0);
    let all = |want: [&[V3]; 3], what: &str| (0..3).for_each(|k| r.is(k, want[k], what));
    for (id, want) in reference["spaces"].as_object().unwrap() {
        let want = rows(want);
        let steps = r.app.engine.doc.position().0;
        r.ok("color_manage", json!({"op": "input", "clips": [r.clip(0)], "space": id}));
        assert_eq!(r.app.engine.doc.position().0, steps + 1);
        all([&want, &own, &own], id);
        // the medium stays what it is
        assert!(r.app.engine.doc.snapshot().media[&r.media[0]].color_space_override.is_empty());
        assert!(r.app.engine.doc.undo());
        all([&own, &own, &own], "taken back");
    }
    // several at once, of one medium and of another; auto is the medium again, whatever that is
    let (nlog, slog) = (rows(&reference["spaces"]["nlog"]), rows(&reference["spaces"]["slog3-sgamut3cine"]));
    r.ok("color_manage", json!({"op": "input", "clips": [r.clip(1), r.clip(2)], "space": "nlog"}));
    all([&own, &nlog, &nlog], "two clips");
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "slog3-sgamut3cine"}));
    all([&slog, &nlog, &nlog], "the medium does not reach a clip that says otherwise");
    r.ok("color_manage", json!({"op": "input", "clips": [r.clip(2)], "space": "auto"}));
    all([&slog, &nlog, &slog], "auto");
    // as a parameter of the clip, and what is said of it
    set(&r, &r.clip(0), json!({"color_space": "nlog"}));
    all([&nlog, &nlog, &slog], "as a parameter");
    let o = r.ok("grade", json!({"op": "get", "clips": [r.clip(0)]}));
    assert_eq!(o["grades"][0]["space"], "nlog", "{o}");
    set(&r, &r.clip(0), json!({"color_space": null}));
    all([&slog, &nlog, &slog], "set back");
    // a rule finds it by the space that it is read as
    r.ok("color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "bypass"}));
    all([&slog, &codes(), &slog], "the rule of that space");
    let e = r.err("color_manage", json!({"op": "input", "clips": [r.clip(0)], "space": "no-such-space"}));
    assert!(e.contains("no-such-space"), "{e}");
    // another file in its place is read as that file says
    r.ok("color_manage", json!({"op": "rule_remove", "match": "nlog"}));
    r.ok("place", json!({"source": {"media": r.addr(0), "in": "0", "out": "2"}, "mode": "replace", "at": "2.5"}));
    all([&slog, &slog, &slog], "replaced");
}
/// "Override range per clip": of the clip that was named and of no other, by command and as a parameter. (The pictures: `clip_reading.rs` of pn-render, code
/// by code.) Files of RGB have no range of their own: it is refused, or left out with a word where others have one.
#[test]
fn a_range_of_one_clip() {
    let r = plain("clip-range", 2);
    let e = r.err("color_manage", json!({"op": "input", "clips": [r.clip(1)], "range": "video"}));
    assert!(e.contains("Y'CbCr") && e.contains(&r.clip(1)), "{e}");
    let e = r.err("param_set", json!({"target": r.clip(0), "values": {"range": "video"}}));
    assert!(e.contains("Y'CbCr"), "{e}");
    assert!(r.clips().iter().all(|c| !c.input.is_own()));
    // as of a movie
    r.app
        .engine
        .doc
        .edit("movie", "", |p| -> Result<()> {
            p.media_mut(r.media[0])?.info.video[0].codec = "prores_422_hq".into();
            Ok(())
        })
        .unwrap();
    r.ok("place", json!({"source": {"media": r.addr(0), "in": "0", "out": "2"}, "mode": "append"}));
    let of = |k: usize| r.app.engine.doc.snapshot().read_by(&r.clips()[k]).unwrap().full_range();
    assert_eq!((of(0), of(2)), (Some(true), Some(true)));
    r.ok("color_manage", json!({"op": "input", "clips": [r.clip(2)], "range": "video"}));
    assert_eq!((of(0), of(2)), (Some(true), Some(false)), "the clip that was named and no other");
    set(&r, &r.clip(0), json!({"range": "video"}));
    set(&r, &r.clip(2), json!({"range": "auto"}));
    assert_eq!((of(0), of(2)), (Some(false), Some(true)), "as a parameter; auto is the medium's");
    // with one of RGB among them
    let o = r.ok("color_manage", json!({"op": "input", "clips": [r.clip(1), r.clip(2)], "range": "video"}));
    assert!((of(2), r.clips()[1].input.is_own()) == (Some(false), false) && o.to_string().contains("Y'CbCr"), "{o}");
    // a clip that is not there
    let e = r.err("color_manage", json!({"op": "input", "clips": ["clip:424242"], "range": "full"}));
    assert!(e.contains("424242"), "{e}");
}
// ------------------------------------------------------------------ cm-camera-rules
/// "Rules matching metadata": by any tag of the file, by lens, ISO, maker, reel and name; several parts of a rule hold together; the first rule wins.
#[test]
fn rules_by_what_a_file_says_of_itself() {
    let r = Rig::new("rules", 3);
    let tags = [("NIKON CORPORATION", "NIKKOR Z 24-70mm f/2.8 S", "800", "3200"), ("SONY", "FE 35mm F1.4 GM", "12800", "5600"), ("NIKON CORPORATION", "NIKKOR Z 50mm f/1.8 S", "1600", "5600")];
    r.app
        .engine
        .doc
        .edit("tags", "", |p| -> Result<()> {
            for (id, t) in r.media.iter().zip(&tags) {
                let m = p.media_mut(*id)?;
                for (k, v) in [("camera.make", t.0), ("lens", t.1), ("iso", t.2), ("raw.kelvin", t.3)] {
                    m.info.meta.insert(k.into(), v.into());
                }
                m.color_space_override = "nlog".into();
            }
            Ok(())
        })
        .unwrap();
    let (managed, codes) = (rows(&reference()["spaces"]["nlog"]), codes());
    for (rule, hits) in [
        ("lens:24-70mm", [true, false, false]),
        ("lens:nikkor", [true, false, true]),
        ("make:sony", [false, true, false]),
        ("iso:800", [true, false, false]),
        ("iso:800-3200", [true, false, true]),
        ("file:rules-1", [false, true, false]),
        ("raw.kelvin=5600", [false, true, true]),
        // 560 is no part of 5600
        ("raw.kelvin=560", [false, false, false]),
        ("make:nikon & iso:1600", [false, false, true]),
        ("make:nikon & lens:35mm", [false, false, false]),
        ("nlog & make:sony", [false, true, false]),
        ("slog3-sgamut3cine & make:sony", [false, false, false]),
    ] {
        let o = r.ok("color_manage", json!({"op": "rule_set", "match": rule, "mode": "bypass"}));
        assert_eq!(o["rule"]["match"].as_str().unwrap_or(rule), rule, "{o}");
        for (k, hit) in hits.iter().enumerate() {
            r.is(k, if *hit { &codes } else { &managed }, rule);
        }
        r.ok("color_manage", json!({"op": "rule_remove", "match": rule}));
        r.is(0, &managed, "removed");
    }
    // the first one that is for a file
    r.ok("color_manage", json!({"op": "rule_set", "match": "lens:nikkor", "mode": "bypass"}));
    r.ok("color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "managed", "look": "builtin:bleach"}));
    r.is(0, &codes, "the first");
    // what comes in later is found by it
    let later = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input/rules-later.png");
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input/rules-0.png"), &later).unwrap();
    r.ok("color_manage", json!({"op": "rule_set", "match": "file:rules-later", "mode": "bypass"}));
    r.ok("media_import", json!({"paths": [later]}));
    let p = r.app.engine.doc.snapshot();
    let id = *p.media.keys().find(|m| !r.media.contains(*m)).unwrap();
    assert_eq!(p.resolve_pipeline(None, p.media.get(&id).map(|m| &**m)).mode, PipelineMode::Bypass, "on import");
    // what names nothing is refused
    for (bad, says) in [("lens:", "lens: needs a text"), ("iso:high", "a number or a range"), ("=5600", "needs both"), ("model:zf & ", "match"), ("shutter", "match is a color space id")] {
        let e = r.err("color_manage", json!({"op": "rule_set", "match": bad, "mode": "bypass"}));
        assert!(e.contains(says), "{bad}: {e}");
    }
}
// ------------------------------------------------------------------ color-primaries
/// "Printer-point steps": a point is 0.025 of density, a twelfth of a stop, of one light or of all; in the log codes of the node space.
#[test]
fn printer_points_are_twelfths_of_a_stop() {
    let r = plain("printer", 1);
    let n = node(&r, 0);
    // DaVinci Intermediate around mid grey: C (log2(x + A) + B), A 0.0075, C 0.07329248; a point is log2(10^0.025) stops there
    let one = 0.07329248 * 0.18 / (0.18 + 0.0075) * 10f64.powf(0.025).log2();
    // (what that is of a grey card: a twelfth of a stop of light)
    let sp = pn_color::space("davinci-intermediate");
    let stops = (sp.tf.decode(sp.tf.encode(0.18) + one) / 0.18).log2();
    assert!((stops * 12.0 - 1.0).abs() < 0.005, "{stops}");
    let codes = codes();
    // (the toe of the curve is linear: patches that are well above it)
    let light = |v: &[V3], k: usize, by: f64, what: &str| {
        let got = r.shown(0);
        for (g, w) in got.iter().zip(v).filter(|x| x.1[k] > 0.25 && x.1[k] + by < 0.95) {
            assert!((g[k] - w[k] - by).abs() < 6e-4, "{what}: {:.5} instead of {:.5}", g[k] - w[k], by);
        }
    };
    for (points, want) in [(json!([1, 0, 0, 0]), [1.0, 0.0, 0.0]), (json!([0, -3, 0]), [0.0, -3.0, 0.0]), (json!(2), [2.0, 2.0, 2.0]), (json!([0, 0, 1, 1]), [1.0, 1.0, 2.0])] {
        let steps = r.app.engine.doc.position().0;
        set(&r, &n, json!({"offset": {"points": points}}));
        assert_eq!(r.app.engine.doc.position().0, steps + 1);
        for (k, x) in want.iter().enumerate() {
            light(&codes, k, x * one, &points.to_string());
        }
        assert!(r.app.engine.doc.undo());
    }
    // they add up, and back again they are nothing
    for p in [5, 4, -9] {
        set(&r, &n, json!({"offset": {"points": [0, p, 0, 0]}}));
    }
    r.is(0, &codes, "nine up and nine down");
    for (bad, says) in [(json!({"offset": {"points": "much"}}), "points are"), (json!({"offset": {"points": [1, 0], "add": 1}}), "stand alone"), (json!({"offset": {"points": [1, 2, 3, 4, 5]}}), "up to four")] {
        let e = r.err("param_set", json!({"target": n, "values": bad}));
        assert!(e.contains(says), "{bad}: {e}");
    }
    let e = r.err("param_set", json!({"target": r.clip(0), "values": {"offset": {"points": 1}}}));
    assert!(e.contains("grade node"), "{e}");
}
// ------------------------------------------------------------------ color-curves
/// "Per-channel intensity": so much of the curve of that channel as it says, of every channel by itself.
#[test]
fn a_share_of_a_curve() {
    let r = plain("share", 1);
    let n = node(&r, 0);
    let codes = codes();
    let pts = [[0.0f32, 0.1], [0.4, 0.6], [1.0, 0.9]];
    let f = |x: f64| pn_color::eval_curve(&pts, x as f32, false, x as f32) as f64;
    for (k, ch) in ["r", "g", "b"].iter().enumerate() {
        r.ok("grade", json!({"op": "set_curve", "node": n, "curve": ch, "points": pts}));
        for share in [100.0, 50.0, 25.0, 0.0] {
            let mut v = [100.0; 4];
            v[k + 1] = share;
            // (the share of another channel does nothing to this one)
            v[(k + 1) % 3 + 1] = 10.0;
            set(&r, &n, json!({"curve_mix": v}));
            let want = map(&codes, |mut c| {
                c[k] += (f(c[k]) - c[k]) * share / 100.0;
                c
            });
            r.is(0, &want, &format!("{ch} at {share} %"));
        }
        r.ok("grade", json!({"op": "set_curve", "node": n, "curve": ch, "points": []}));
        r.is(0, &codes, "without a curve a share is nothing");
    }
    // luma: half way between the picture without it and the one with all of it
    r.ok("grade", json!({"op": "set_curve", "node": n, "curve": "y", "points": pts}));
    set(&r, &n, json!({"curve_mix": [100, 100, 100, 100]}));
    let whole = r.shown(0);
    assert!(apart(&whole, &codes) > 0.05);
    set(&r, &n, json!({"curve_mix": [0, 100, 100, 100]}));
    r.is(0, &codes, "none of the luma curve");
    set(&r, &n, json!({"curve_mix": [50, 100, 100, 100]}));
    let half = r.shown(0);
    assert!(apart(&half, &codes) > 0.02 && apart(&half, &whole) > 0.02, "half of it is neither");
}
// ------------------------------------------------------------------ fx-stack
/// "Ordered effects": the order of the list is the order of the work; an effect that is off is not in the picture, with all off it is the source bit
/// for bit; reset sets every value of an effect back, and no other effect.
#[test]
fn the_stack_is_worked_in_its_order() {
    let r = plain("stack", 1);
    let source = r.shown(0);
    let add = |kind: &str, v: Value| -> String {
        let o = r.ok("fx", json!({"op": "add", "target": r.clip(0), "type": kind}));
        let id = r.clips()[0].fx.last().unwrap_or_else(|| panic!("{o}")).id;
        if v != json!({}) {
            set(&r, &format!("fx:{id}"), v);
        }
        format!("fx:{id}")
    };
    // a LUT that makes one colour of everything, and an effect that turns it round: what stands last is what is seen
    let one = [0.3f32, 0.45, 0.6];
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input/one.cube");
    std::fs::write(&file, pn_color::Lut { title: "one".into(), n: 2, table: vec![one; 8], ..Default::default() }.to_cube()).unwrap();
    let lut = add("lut", json!({"path": file.to_string_lossy()}));
    let only_lut = r.shown(0);
    assert!(only_lut.iter().all(|c| (0..3).all(|k| (c[k] - only_lut[0][k]).abs() < 1e-3)), "one colour: {:?}", &only_lut[..3]);
    let turn = add("invert", json!({}));
    let order = |r: &Rig| r.clips()[0].fx.iter().map(|f| format!("fx:{}", f.id)).collect::<Vec<_>>();
    assert_eq!(order(&r), [lut.clone(), turn.clone()]);
    let lut_first = r.shown(0);
    assert!(apart(&lut_first, &only_lut) > 0.05, "the colour of the LUT is turned round");
    r.ok("fx", json!({"op": "reorder", "fx": turn, "index": 0}));
    assert_eq!(order(&r), [turn.clone(), lut.clone()]);
    let lut_last = r.shown(0);
    assert!(apart(&lut_last, &only_lut) < 1e-3, "what stands last is what is seen: {:?} {:?}", lut_last[0], only_lut[0]);
    r.ok("fx", json!({"op": "reorder", "fx": lut, "index": 0}));
    assert!(r.shown(0) == lut_first, "and back, bit for bit");
    // one that is off is not there
    r.ok("fx", json!({"op": "disable", "fx": turn}));
    assert!(r.shown(0) == only_lut, "without the second");
    r.ok("fx", json!({"op": "disable", "fx": lut}));
    assert!(r.shown(0) == source, "all of it off is the source, bit for bit");
    r.ok("fx", json!({"op": "enable", "fx": turn}));
    let only_turn = r.shown(0);
    assert!(apart(&only_turn, &source) > 0.05 && apart(&only_turn, &lut_first) > 0.05, "without the first");
    // reset: every value of that effect, and no other
    let soft = add("vignette", json!({"mix": 60}));
    let values = |id: &str| -> Vec<[f32; 4]> {
        let c = r.clips()[0].clone();
        let f = c.fx.iter().find(|f| format!("fx:{}", f.id) == id).unwrap().clone();
        let s = schemas::video_fx(&f.kind).unwrap();
        s.defs.iter().filter(|d| d.ty.comps() > 0).map(|d| f.params.value(s, d.id, Time::ZERO)).collect()
    };
    set(&r, &turn, json!({"mix": 35}));
    let s = schemas::video_fx("vignette").unwrap();
    let defaults: Vec<[f32; 4]> = s.defs.iter().filter(|d| d.ty.comps() > 0).map(|d| d.def).collect();
    let numbers: Vec<&str> = s.defs.iter().filter(|d| d.ty == pn_model::ParamType::Float).map(|d| d.id).collect();
    for id in &numbers {
        let d = s.def(id).unwrap();
        set(&r, &soft, json!({*id: (d.smin + (d.smax - d.smin) * 0.37)}));
    }
    let (was, other) = (values(&soft), values(&turn));
    assert!(was.iter().zip(&defaults).filter(|(a, b)| a != b).count() >= numbers.len().min(3), "{was:?}");
    let steps = r.app.engine.doc.position().0;
    r.ok("fx", json!({"op": "reset", "fx": soft}));
    assert_eq!(values(&soft), defaults, "every value is its default");
    assert_eq!((values(&turn), r.app.engine.doc.position().0), (other, steps + 1), "the other effect stays; one step");
    assert_eq!(order(&r), [lut, turn, soft]);
}
// ------------------------------------------------------------------ color-auto
/// A board with patches of all tones and a dozen colours in a grey room, under a light that is `cast` mired and tint units off, its stops `flat` times as
/// far from mid grey; as a camera records it (S-Log3, 16 bit, 1 % of noise). With the places of its greys.
fn board(name: &str, cast: [f64; 2], flat: f64) -> (Rig, Vec<(u32, u32)>) {
    let r = Rig::new(name, 0);
    let (w, h) = (480u32, 270u32);
    let (sp, g) = (pn_color::space("slog3-sgamut3cine"), pn_color::Gamut::Rec709);
    let mut s = 5u32;
    let mut n = move |a: f64, b: f64| {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        a + (b - a) * (s >> 8) as f64 / 16777216.0
    };
    // the light: along daylight and across it
    let m0 = 1e6 / 6504.0;
    let (w0, w1) = (pn_color::cct_xy(1e6 / m0), pn_color::cct_xy(1e6 / (m0 + cast[0])));
    let white = (g.white().0 + w1.0 + cast[1] * 0.00012 - w0.0, g.white().1 + w1.1 - cast[1] * 0.00030 - w0.1);
    let light = g.to_xyz().inverse().mul(&pn_color::bradford(g.white(), white)).mul(&g.to_xyz());
    let room: Vec<f64> = (0..144).map(|_| 0.05 * n(-1.0, 1.0).exp2()).collect();
    let grey = |i: usize| i % 8 != 1;
    let patches: Vec<V3> = (0..96)
        .map(|i| if grey(i) { [0.9 * (-n(0.0, 5.0)).exp2(); 3] } else { std::array::from_fn(|c| 0.25 * (1.0 + 0.8 * (i as f64 * 0.27 - c as f64 * 2.094).cos())) })
        .collect();
    let on = |v: f64, size: f64| (v - 0.5) / size + 0.5;
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f64 / w as f64, (i / w) as f64 / h as f64);
            let (a, b) = (on(x, 0.62), on(y, 0.62));
            let c = match (0.0..1.0).contains(&a) && (0.0..1.0).contains(&b) {
                false => [room[(y * 9.0) as usize * 16 + (x * 16.0) as usize]; 3],
                true if (a * 12.0).fract() < 0.8 && (b * 8.0).fract() < 0.8 => patches[(b * 8.0) as usize * 12 + (a * 12.0) as usize],
                true => [0.2; 3],
            };
            let c = c.map(|v| 0.18 * (v / 0.18).powf(flat) * (1.0 + n(-0.01, 0.01)));
            let c = g.to(sp.gamut).apply(light.apply(c)).map(|v| sp.tf.encode(v) as f32);
            [c[0], c[1], c[2], 1.0]
        })
        .collect();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input");
    let path = dir.join(format!("{name}-board.png"));
    pn_media::save_image(&path, &pn_media::Image { w, h, px, color_space: "rec709".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    r.ok("timeline", json!({"op": "create", "name": "C", "rate": "25", "size": [w, h]}));
    r.ok("media_import", json!({"paths": [path]}));
    let id = *r.app.engine.doc.snapshot().media.keys().next().unwrap();
    r.ok("color_manage", json!({"op": "input", "ids": [format!("media:{id}")], "space": "slog3-sgamut3cine", "range": "full"}));
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709-g24", "drt": "none"}}));
    r.ok("place", json!({"source": {"media": format!("media:{id}"), "in": "0", "out": "2"}, "mode": "append"}));
    let greys = (0..96)
        .filter(|i| grey(*i) && (0.06..0.8).contains(&patches[*i][0]))
        .map(|i| {
            let at = |k: usize, n: f64, size: f64| ((k as f64 + 0.4) / n - 0.5) * size + 0.5;
            ((at(i % 12, 12.0, 0.62) * w as f64) as u32, (at(i / 12, 8.0, 0.62) * h as f64) as u32)
        })
        .collect();
    (Rig { media: vec![id], ..r }, greys)
}
/// CIEDE2000 of every grey of the card to a grey of its own lightness.
fn off_neutral(r: &Rig, greys: &[(u32, u32)]) -> f64 {
    let q = r.app.engine.doc.snapshot().active().unwrap().clone();
    let i = r.app.engine.render_frame(&q, Time::SECOND, &pn_render::RenderOpts::new(480, 270)).unwrap();
    let lab = pn_commands::difference::Lab::of(&i.color_space);
    let all = greys.iter().map(|(x, y)| {
        // the mean of a patch: its noise is not its colour
        let mean: [f32; 4] = std::array::from_fn(|c| (0..49).map(|k| i.px[((y + k / 7 - 3) * 480 + x + k % 7 - 3) as usize][c]).sum::<f32>() / 49.0);
        let l = lab.at(mean);
        pn_commands::difference::de2000(l, [l[0], 0.0, 0.0])
    });
    assert!(greys.len() > 20);
    all.fold(0.0, f64::max)
}
/// "Auto balance (exposure, contrast, WB)": what is answered stands on the node, and the picture is that of the node with these values.
#[test]
fn what_auto_found_is_on_the_node_and_in_the_picture() {
    let (r, _) = board("auto-node", [13.0, 0.0], 1.0);
    let before = r.shown_at();
    let o = r.ok("grade", json!({"op": "auto", "clips": [r.clip(0)]}));
    let a = &o["clips"][0];
    let g = r.clips()[0].grade.clone().unwrap();
    for id in ["exposure", "temp", "tint", "contrast"] {
        // (as it is said, G-52a)
        let v = pn_model::spoken::of("node", id).show(g.nodes[0].params.value(schemas::node(), id, Time::ZERO)[0] as f64);
        let said = a[id].as_f64().unwrap_or_else(|| panic!("{id}: {a}"));
        assert!((v - said).abs() < 1e-3, "{id}: {v} on the node, {said} in the answer");
    }
    assert!(a["temp"].as_f64().unwrap().abs() > 2.0, "{a}");
    let auto = r.shown_at();
    assert!(auto != before, "the picture changed");
    // the same values by hand are the same picture
    r.ok("history", json!({"op": "undo"}));
    assert!(r.shown_at() == before);
    let n = node(&r, 0);
    set(&r, &n, json!({"exposure": a["exposure"], "temp": a["temp"], "tint": a["tint"], "contrast": a["contrast"]}));
    assert!(r.shown_at() == auto, "by hand");
}
/// "Cast fixtures neutralised to dE <= 3 on a grey card", by auto: every grey of the board, for lights as far off as auto goes (16 mired, 24 of tint).
#[test]
fn casts_are_neutral_to_three_after_auto() {
    for (name, cast) in [("warm", [14.0, 0.0]), ("cool", [-14.0, 0.0]), ("green", [0.0, -16.0]), ("magenta", [0.0, 16.0]), ("both", [10.0, 8.0]), ("none", [0.0, 0.0])] {
        let (r, greys) = board(&format!("cast-{name}"), cast, 1.0);
        let was = off_neutral(&r, &greys);
        let o = r.ok("grade", json!({"op": "auto", "clips": [r.clip(0)]}));
        let is = off_neutral(&r, &greys);
        assert!(is <= 3.0, "{name}: {is:.2} (it was {was:.2}): {o}");
        assert!(name == "none" || was > 3.5, "{name}: the cast is seen: {was:.2}");
    }
}
/// Contrast: a flat scene gets some of its range back, one that has its range stays.
#[test]
fn a_flat_scene_gets_contrast() {
    let contrast = |flat: f64, name: &str| {
        let (r, _) = board(name, [0.0; 2], flat);
        let o = r.ok("grade", json!({"op": "auto", "clips": [r.clip(0)]}));
        let c = o["clips"][0]["contrast"].as_f64().unwrap_or_else(|| panic!("{o}"));
        let range = o["clips"][0]["evidence"]["range_stops"].as_f64().unwrap();
        // (the answer says contrast as everywhere, 0 = as it is: G-52a)
        let on = r.clips()[0].grade.as_ref().unwrap().nodes[0].params.value(schemas::node(), "contrast", Time::ZERO)[0] as f64;
        (c, range, pn_model::spoken::of("node", "contrast").show(on))
    };
    let (c, range, on) = contrast(1.0, "flat-no");
    assert!(c == 0.0 && on == 0.0 && range > 4.0, "{c} {range}");
    let (c, range, on) = contrast(0.55, "flat-yes");
    assert!(range < 3.5 && c > 4.0 && c <= 20.0 && (on - c).abs() < 0.1, "{c} {range} {on}");
    let (more, ..) = contrast(0.4, "flat-more");
    assert!(more > 4.0 && more <= 20.0, "{more} {c}");
}
// ------------------------------------------------------------------ scope-vectorscope
/// "Hue readout" by command: hue and saturation of the mean chroma, as the vectorscope has them.
#[test]
fn the_hue_of_the_picture_in_degrees() {
    let r = Rig::new("hue", 0);
    r.ok("color_manage", json!({"op": "set", "values": {"working": "rec709-g24", "output": "rec709-g24", "drt": "none"}}));
    r.ok("timeline", json!({"op": "create", "name": "H", "rate": "25", "size": [320, 180]}));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input");
    for (k, deg) in [10.0f64, 102.9, 123.0, 200.0, 300.0].into_iter().enumerate() {
        let (y, m) = (0.5, 0.1);
        let (cb, cr) = (m * deg.to_radians().cos(), m * deg.to_radians().sin());
        let c = [y + 1.5748 * cr, y - 0.187324 * cb - 0.468124 * cr, y + 1.8556 * cb];
        let path = dir.join(format!("hue-{k}.png"));
        pn_media::save_image(&path, &pn_media::Image { w: 320, h: 180, px: vec![[c[0] as f32, c[1] as f32, c[2] as f32, 1.0]; 320 * 180], color_space: "rec709".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
        r.ok("media_import", json!({"paths": [path]}));
        let p = r.app.engine.doc.snapshot();
        let id = *p.media.iter().find(|(_, m)| m.path.ends_with(&format!("hue-{k}.png"))).unwrap().0;
        r.ok("color_manage", json!({"op": "input", "ids": [format!("media:{id}")], "space": "rec709-g24", "range": "full"}));
        r.ok("place", json!({"source": {"media": format!("media:{id}"), "in": "0", "out": "1"}, "mode": "append"}));
        let o = r.ok("scope_read", json!({"at": [format!("{}.5s", k)]}));
        let h = &o["frames"][0]["stats"]["cast_hue"];
        assert!((h["deg"].as_f64().unwrap_or_else(|| panic!("{o}")) - deg).abs() < 0.6, "{deg}: {h}");
        assert!((h["saturation_pct"].as_f64().unwrap() - 20.0).abs() < 0.5, "{h}");
    }
}
trait ShownAt {
    fn shown_at(&self) -> Vec<[f32; 4]>;
}
impl ShownAt for Rig {
    /// The frame of the first clip, every pixel.
    fn shown_at(&self) -> Vec<[f32; 4]> {
        let q = self.app.engine.doc.snapshot().active().unwrap().clone();
        self.app.engine.render_frame(&q, Time::SECOND, &pn_render::RenderOpts::new(480, 270)).unwrap().px
    }
}
