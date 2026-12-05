//! OpenFX plug-ins in helpers of their own (fx-openfx): bundles described, pictures in shared memory, Metal, parameters at their time, colour
//! management, overlays and the pen, crashes and hangs that take only their helper, and the blocklist; whole numbers, transitions, generators, second
//! pictures; every change of a parameter is heard. The plug-ins are tests/ofx/plugins.m,
//! and the examples of the OpenFX association, built here with clang.
use pn_base::*;
use pn_color::{ColorSpace, Gamut, Transfer};
use pn_media::ofx::{self, Instance, Kind, Opened, Overlay, Plugin};
use pn_model::ParamSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[path = "ofx/association.rs"]
mod association;
#[path = "ofx/bundle.rs"]
mod built;
use built::bundle;
fn setup() -> Home {
    ofx::set_helper(env!("CARGO_BIN_EXE_pounce-ofx-host").into(), &[], &[]);
    Home::new()
}
fn plugins() -> Vec<Plugin> {
    ofx::probe(&bundle(), false).unwrap()
}
fn plugin(id: &str) -> Plugin {
    plugin_as(id, Kind::Effect)
}
fn plugin_as(id: &str, kind: Kind) -> Plugin {
    plugins().into_iter().find(|p| p.id == format!("app.pounce.test.{id}") && p.kind == kind).unwrap_or_else(|| panic!("{id}"))
}
fn how(w: u32, h: u32) -> Opened {
    Opened { w, h, rate: 25.0, frames: 100.0, working: ACESCG, second: false }
}
fn open(id: &str, w: u32, h: u32) -> Result<Instance> {
    Instance::open(&plugin(id), how(w, h), 0.0, &ParamSet::default())
}
const ACESCG: ColorSpace = ColorSpace { gamut: Gamut::Ap1, tf: Transfer::Linear };
/// A picture of w×h: red rising to the right, green upwards (y up as OpenFX has it: row 0 of the memory is the bottom).
fn picture(w: u32, h: u32) -> Vec<f32> {
    let mut v = vec![];
    for y in 0..h {
        for x in 0..w {
            v.extend([x as f32 / w as f32, y as f32 / h as f32, 0.25, 1.0])
        }
    }
    v
}
fn run(i: &mut Instance, w: u32, h: u32, frame: f64, set: &ParamSet) -> Result<(Vec<f32>, ofx::Rendered)> {
    i.hear(frame, set)?;
    let (a, b) = i.pictures(w, h)?;
    a.iter().for_each(|a| a.upload(0, 0, w, h, bytemuck::cast_slice(&picture(w, h))));
    let r = i.render(frame, set, 1.0, 0.0)?;
    Ok((bytemuck::cast_slice::<u8, f32>(&b.read()).to_vec(), r))
}

#[test]
fn bundles_are_described_in_a_helper() {
    let _h = setup();
    let all = plugins();
    // what lies outside of the folders is nobody's plug-in, also when it was looked at; in one that the person added it is
    assert!(ofx::find("ofx:app.pounce.test.wipe").is_none() && ofx::folders().iter().all(|f| !f.exists()), "{:?}", ofx::folders());
    ofx::set_folders(vec![bundle().parent().unwrap().into()]);
    // (one of them is an effect and a transition)
    assert_eq!((all.len(), ofx::find("ofx:app.pounce.test.wipe").map(|p| p.kind)), (22, Some(Kind::Effect)), "{all:#?}");
    let inv = plugin("invert");
    assert!(inv.problem.is_empty() && inv.metal && inv.context == "OfxImageEffectContextFilter" && inv.label == "invert", "{inv:#?}");
    assert_eq!((inv.params.len(), inv.params[0].pid.as_str(), inv.params[0].def.as_slice(), inv.params[0].max.as_slice()), (1, "amount", &[1.0][..], &[1.0][..]));
    let p = plugin("params");
    let ids: Vec<&str> = p.params.iter().map(|x| x.pid.as_str()).collect();
    assert_eq!(ids, ["group", "page", "button", "d", "i", "b", "c", "s", "rgba", "xy", "ixy", "xyz", "text", "two_words"]);
    assert_eq!(p.param("d").map(|d| d.parent.as_str()), Some("group"));
    assert_eq!(p.param("s").map(|s| (s.enums.clone(), s.def.clone())), Some((vec!["alpha".to_string(), "beta".to_string()], vec![1.0])));
    // the table of Pounce: values only, ending with the mix of every effect
    let t = ofx::table(&p).unwrap();
    let defs: Vec<(&str, pn_model::ParamType)> = t.defs.iter().map(|d| (d.id, d.ty)).collect();
    use pn_model::ParamType as T;
    assert_eq!(defs, [("d", T::Float), ("i", T::Int), ("b", T::Bool), ("c", T::Choice), ("s", T::Str), ("rgba", T::Color), ("xy", T::Vec2), ("ixy", T::Vec2), ("xyz", T::Vec3), ("text", T::Str), ("two_words", T::Float), ("mix", T::Float)]);
    assert_eq!((t.defs[0].def[0], t.defs[0].min, t.defs[0].max, t.defs[3].choices), (0.25, -10.0, 10.0, &["zero", "one", "two"][..]));
    // no limits said: the number has none, its slider has
    let free = t.def("two_words").unwrap();
    assert_eq!((free.min, free.max, free.smin, free.smax), (-1e9, 1e9, -10.0, 10.0));
    assert_eq!(pn_model::schemas::video_fx("ofx:app.pounce.test.params").map(|s| s.id), Some("ofx:app.pounce.test.params"));
    assert_eq!(plugin("overlay").overlay, Overlay::Draws);
    assert_eq!(plugin("colour").colour, "OfxImageEffectColourManagementCore");
    // what cannot be is said
    for (id, why) in [("third", "it needs a third picture (Shadow)"), ("alpha", "its picture Source is of OfxImageComponentAlpha only"), ("paints", "it says OfxImageEffectContextPaint")] {
        assert!(plugin(id).problem.contains(why), "{:?}", plugin(id).problem)
    }
    // a bundle in the folders is found by any path to it, and no other
    let here = bundle().canonicalize().unwrap();
    assert!(ofx::installed().contains(&here));
    let other = bundle().join("../PounceTests.ofx.bundle/Contents/..");
    assert_eq!((ofx::lies_here(&other), ofx::lies_here(Path::new("/nonexistent/X.ofx.bundle"))), (Some(here), None));
    assert!(ofx::probe(Path::new("/nonexistent/X.ofx.bundle"), false).is_err());
}
#[test]
fn pictures_cross_in_shared_memory_with_metal_and_without() {
    let _h = setup();
    for (id, metal) in [("invert", "metal"), ("params", "")] {
        let mut i = open(id, 64, 32).unwrap();
        let (out, r) = run(&mut i, 64, 32, 0.0, &ParamSet::default()).unwrap();
        let src = picture(64, 32);
        let at = |x: usize, y: usize, c: usize| (y * 64 + x) * 4 + c;
        if id == "invert" {
            assert!(r.messages.iter().any(|m| m.contains(metal)), "{:?}", r.messages);
            for (x, y) in [(0, 0), (63, 0), (10, 31), (40, 17)] {
                for c in 0..3 {
                    assert!((out[at(x, y, c)] - (1.0 - src[at(x, y, c)])).abs() < 1e-6, "{x} {y} {c}")
                }
                assert_eq!(out[at(x, y, 3)], 1.0)
            }
        } else {
            // what is not written by the parameters is the picture as it was, rows in their order
            assert_eq!(out[at(10, 5, 0)..at(10, 5, 4)], src[at(10, 5, 0)..at(10, 5, 4)]);
        }
    }
}
#[test]
fn parameters_reach_the_plug_in_at_their_time() {
    let _h = setup();
    let p = plugin("params");
    let s = ofx::table(&p).unwrap();
    let mut i = Instance::open(&p, how(16, 4), 0.0, &ParamSet::default()).unwrap();
    // defaults
    let (o, _) = run(&mut i, 16, 4, 0.0, &ParamSet::default()).unwrap();
    assert_eq!(o[..20], [0.25, 3.0, 1.0, 2.0, 1.0, 0.1, 0.2, 0.3, 0.4, 5.0, 6.0, 7.0, 8.0, 1.0, 2.0, 3.0, 5.0, b'h' as f32, 0.0, 0.0]);
    // values of Pounce, one of them keyed: frame 25 is one second
    let mut set = ParamSet::default();
    set.add_key(s, "d", pn_model::Keyframe::new(Time::ZERO, -2.0)).unwrap();
    set.add_key(s, "d", pn_model::Keyframe::new(Time::from_secs(1.0), 4.0)).unwrap();
    set.set(s, "i", [-7.0, 0.0, 0.0, 0.0], None).unwrap();
    // (a choice of strings by its name, or by what it is called)
    set.set_json(s, "s", &serde_json::json!("alpha"), None).unwrap();
    set.set(s, "xy", [1.5, -2.5, 0.0, 0.0], None).unwrap();
    set.set_text("text", "Zebra");
    let (o, _) = run(&mut i, 16, 4, 0.0, &set).unwrap();
    assert_eq!((o[0], o[1], o[4], o[9], o[10], o[16], o[17], o[18]), (-2.0, -7.0, 0.0, 1.5, -2.5, 5.0, b'Z' as f32, 2.0));
    let (o, _) = run(&mut i, 16, 4, 25.0, &set).unwrap();
    assert_eq!((o[0], o[19]), (4.0, 25.0));
    let (o, _) = run(&mut i, 16, 4, 12.5, &set).unwrap();
    assert!(o[0] > -2.0 && o[0] < 4.0, "{}", o[0]);
}
#[test]
fn the_plug_in_is_given_the_space_it_asks_for() {
    let _h = setup();
    let i = open("colour", 8, 8).unwrap();
    // gamma 1.8 is not had: the next it asks for
    assert_eq!(i.source.as_ref().map(|s| (s.0.as_str(), s.1)), Some(("ACEScct", ColorSpace { gamut: Gamut::Ap1, tf: Transfer::ACEScct })));
    assert_eq!(i.output.as_ref().map(|s| s.0.as_str()), Some("ACEScct"));
    let mut i = i;
    let (_, r) = run(&mut i, 8, 8, 0.0, &ParamSet::default()).unwrap();
    assert!(r.messages.iter().any(|m| m.ends_with("source=ACEScct")), "{:?}", r.messages);
    // one that works in no space is given the pictures as they are
    assert!(open("invert", 8, 8).unwrap().source.is_none());
}
#[test]
fn the_overlay_draws_and_the_pen_sets_parameters() {
    let _h = setup();
    let mut i = open("overlay", 64, 64).unwrap();
    let set = ParamSet::default();
    let prims = i.draw(0.0, &set, 1.0).unwrap();
    let kinds: Vec<&str> = prims.iter().map(|p| p.kind.as_str()).collect();
    assert_eq!(kinds, ["lines", "rectangle", "text"]);
    assert_eq!(prims[0].points, [[12.0, 16.0], [20.0, 16.0], [16.0, 12.0], [16.0, 20.0]]);
    assert_eq!((prims[0].colour, prims[0].width, prims[1].stipple, prims[2].text.as_str()), ([1.0, 0.0, 0.0, 1.0], 2.0, 2, "centre"));
    // away from the cross the pen is not taken
    assert!(!i.pen("down", [50.0, 50.0], 0.0, &set, 1.0).unwrap().0);
    let (taken, ..) = i.pen("down", [17.0, 15.0], 0.0, &set, 1.0).unwrap();
    assert!(taken);
    let (_, changes, _) = i.pen("move", [30.0, 40.0], 0.0, &set, 1.0).unwrap();
    assert_eq!(changes, [serde_json::json!({"pid": "centre", "v": [30.0, 40.0, 0.0, 0.0]})]);
    let (_, changes, _) = i.pen("up", [31.0, 41.0], 0.0, &set, 1.0).unwrap();
    assert_eq!(changes[0]["v"], serde_json::json!([31.0, 41.0, 0.0, 0.0]));
}
#[test]
fn a_plug_in_that_crashes_or_hangs_takes_only_its_helper() {
    let _h = setup();
    let mut good = open("invert", 16, 16).unwrap();
    let mut bad = open("crash", 16, 16).unwrap();
    let e = format!("{:#}", run(&mut bad, 16, 16, 0.0, &ParamSet::default()).unwrap_err());
    assert!(e.contains("crashed (signal 30"), "{e}");
    assert!(!ofx::running(bad.pid()));
    // and stays so, without asking it again
    assert_eq!(format!("{:#}", run(&mut bad, 16, 16, 0.0, &ParamSet::default()).unwrap_err()), e);
    assert!(run(&mut good, 16, 16, 0.0, &ParamSet::default()).is_ok());
    let mut hangs = open("hang", 16, 16).unwrap();
    ofx::set_wait(Duration::from_millis(1500));
    let t = std::time::Instant::now();
    let e = format!("{:#}", run(&mut hangs, 16, 16, 0.0, &ParamSet::default()).unwrap_err());
    ofx::set_wait(Duration::from_secs(20));
    assert!(e.contains("does not answer within 1.5 s"), "{e}");
    assert!(t.elapsed() < Duration::from_secs(5) && !ofx::running(hangs.pid()), "{:?}", t.elapsed());
    assert!(run(&mut good, 16, 16, 0.0, &ParamSet::default()).is_ok());
    // what a plug-in says when it fails is said
    let mut fails = open("fails", 16, 16).unwrap();
    let e = format!("{:#}", run(&mut fails, 16, 16, 3.0, &ParamSet::default()).unwrap_err());
    assert!(e.contains("no licence for this Mac on frame 3"), "{e}");
}
/// One that works for longer than a hang is given has its time: the first picture of a heavy plug-in on a busy Mac.
#[test]
fn one_that_is_at_work_is_waited_for() {
    let _h = setup();
    let mut i = open("works", 16, 16).unwrap();
    ofx::set_wait(Duration::from_millis(900));
    let r = run(&mut i, 16, 16, 0.0, &ParamSet::default());
    ofx::set_wait(Duration::from_secs(20));
    assert!(r.is_ok(), "{:#}", r.err().unwrap());
}
#[test]
fn what_failed_is_blocked_until_it_changes_or_is_allowed() {
    let _h = setup();
    plugins();
    assert!(ofx::blocked("app.pounce.test.copy").is_none());
    ofx::block("ofx:app.pounce.test.copy", "the plug-in crashed (signal 11)");
    assert_eq!(ofx::blocked("app.pounce.test.copy").map(|b| b.why), Some("the plug-in crashed (signal 11)".to_string()));
    assert!(ofx::state().iter().any(|(k, _)| k == "app.pounce.test.copy"));
    assert!(ofx::allow("app.pounce.test.copy") && ofx::blocked("app.pounce.test.copy").is_none() && !ofx::allow("app.pounce.test.copy"));
}
/// Whole numbers of 8 and 16 bits: what a texture holds is what the plug-in reads, and back.
#[test]
fn whole_numbers_cross_as_they_are() {
    let _h = setup();
    for (id, f, most) in [("bytes", pn_gpu::Fmt::RGBA8Unorm, 255.0f32), ("shorts", pn_gpu::Fmt::RGBA16Unorm, 65535.0)] {
        let mut i = open(id, 64, 8).unwrap();
        // (linear light is given as codes)
        assert_eq!(i.source.as_ref().map(|s| s.1), Some(ColorSpace { gamut: Gamut::Ap1, tf: Transfer::Srgb }), "{id}");
        let (a, b) = i.pictures(64, 8).unwrap();
        assert_eq!((a[0].format(), b.format()), (f, f));
        let code = |k: usize| ((k * 37 % 2048) as f32 / 2047.0 * most).floor();
        let (wide, n) = (most > 255.0, 64 * 8 * 4);
        let bytes: Vec<u8> = (0..n).flat_map(|k| if wide { (code(k) as u16).to_le_bytes().to_vec() } else { vec![code(k) as u8] }).collect();
        a[0].upload(0, 0, 64, 8, &bytes);
        i.render(0.0, &ParamSet::default(), 1.0, 0.0).unwrap();
        let got = b.read();
        for k in 0..n {
            let v = if wide { u16::from_le_bytes([got[k * 2], got[k * 2 + 1]]) as f32 } else { got[k] as f32 };
            assert_eq!(v, if k % 4 == 3 { code(k) } else { most - code(k) }, "{id} {k}")
        }
    }
    // one that takes floats and gives either, as its parameter says: it is asked again when that changes
    let mut i = open("convert", 16, 4).unwrap();
    let depths = |i: &Instance| i.depths.iter().map(|d| d.1.clone()).collect::<Vec<_>>();
    assert_eq!(depths(&i), ["OfxBitDepthFloat", "OfxBitDepthFloat"]);
    let mut set = ParamSet::default();
    set.set_f(ofx::table(&i.plugin).unwrap(), "out", 1.0).unwrap();
    i.hear(0.0, &set).unwrap();
    assert_eq!(depths(&i), ["OfxBitDepthFloat", "OfxBitDepthByte"]);
    let (a, b) = i.pictures(16, 4).unwrap();
    a[0].upload(0, 0, 16, 4, bytemuck::cast_slice(&[0.5f32; 16 * 4 * 4]));
    i.render(0.0, &set, 1.0, 0.0).unwrap();
    assert_eq!(b.read()[..4], [32, 128, 128, 128]);
}
/// A transition goes by its progress between two pictures, a generator has none, an effect a second one when there is one. One plug-in is an effect as well.
#[test]
fn transitions_generators_and_second_pictures() {
    let _h = setup();
    let set = ParamSet::default();
    let wipe = plugin_as("wipe", Kind::Transition);
    // how far it is is Pounce's, its course and what stands in for missing media are those of every transition
    let ids: Vec<&str> = ofx::table(&wipe).unwrap().defs.iter().map(|d| d.id).collect();
    assert_eq!(ids, ["reverse", "ease", "ease_from", "ease_to", "missing"]);
    assert_eq!(ofx::table(&plugin("wipe")).unwrap().defs.iter().map(|d| d.id).collect::<Vec<_>>(), ["lift", "mix"]);
    let mut i = Instance::open(&wipe, how(8, 2), 0.0, &set).unwrap();
    let (a, b) = i.pictures(8, 2).unwrap();
    for (t, v) in a.iter().zip([0.25f32, 0.75]) {
        t.upload(0, 0, 8, 2, bytemuck::cast_slice(&[v; 8 * 2 * 4]))
    }
    assert_eq!(a.len(), 2);
    for (k, want) in [(0.25, 2), (0.75, 6)] {
        i.render(3.0, &set, 1.0, k).unwrap();
        let o: Vec<f32> = bytemuck::cast_slice::<u8, f32>(&b.read()).to_vec();
        let new = (0..8).filter(|x| o[x * 4] == 0.75).count();
        assert_eq!((new, o[0], o[7 * 4]), (want, 0.75, 0.25), "{k}");
    }
    let makes = plugin_as("makes", Kind::Generator);
    assert_eq!(ofx::table(&makes).unwrap().defs.iter().map(|d| d.id).collect::<Vec<_>>(), ["colour"]);
    let mut i = Instance::open(&makes, how(8, 2), 0.0, &set).unwrap();
    let (a, b) = i.pictures(8, 2).unwrap();
    i.render(50.0, &set, 1.0, 0.0).unwrap();
    let o: Vec<f32> = bytemuck::cast_slice::<u8, f32>(&b.read()).to_vec();
    assert_eq!((a.len(), &o[..8]), (0, &[0.5, 0.25, 0.125, 1.0, 0.5, 0.25, 0.125, 1.0][..]));
    // two pictures: one over the other; with one alone it says what it lacks
    let second = plugin("second");
    assert_eq!((second.second(), ofx::table(&second).unwrap().defs.iter().map(|d| d.id).collect::<Vec<_>>()), (Some(("Matte", false)), vec!["media", "mix"]));
    let mut i = Instance::open(&second, Opened { second: true, ..how(4, 2) }, 0.0, &set).unwrap();
    let (a, b) = i.pictures(4, 2).unwrap();
    a[0].upload(0, 0, 4, 2, bytemuck::cast_slice(&[0.5f32; 32]));
    a[1].upload(0, 0, 4, 2, bytemuck::cast_slice(&[0.25f32; 32]));
    i.render(0.0, &set, 1.0, 0.0).unwrap();
    assert_eq!(bytemuck::cast_slice::<u8, f32>(&b.read())[0], 0.125);
    let mut i = Instance::open(&second, how(4, 2), 0.0, &set).unwrap();
    assert_eq!(i.pictures(4, 2).unwrap().0.len(), 1);
    assert!(i.render(0.0, &set, 1.0, 0.0).is_err());
}
/// A plug-in hears of every change of its parameters before it renders, and who made it; what it sets in answer to an edit is told, what it sets in answer to
/// anything else (an undo) is not kept.
#[test]
fn every_change_of_a_parameter_is_heard() {
    let _h = setup();
    let p = plugin("hears");
    let s = ofx::table(&p).unwrap();
    let mut set = ParamSet::default();
    let mut i = Instance::open(&p, how(4, 2), 0.0, &set).unwrap();
    let heard = |i: &mut Instance, set: &ParamSet| {
        let m = run(i, 4, 2, 0.0, set).unwrap().1.messages;
        m.last().and_then(|m| m.split_once("heard ")).map(|m| m.1.trim().to_string()).unwrap()
    };
    assert_eq!(heard(&mut i, &set), "");
    // an edit: it sets b in answer, and hears of that too
    set.set_f(s, "a", 3.0).unwrap();
    let l = i.answer(None, 0.0, &set).unwrap();
    assert_eq!(l, [serde_json::json!({"pid": "b", "v": [6.0, 0.0, 0.0, 0.0]})]);
    set.set_f(s, "b", 6.0).unwrap();
    assert_eq!(heard(&mut i, &set), "aU3 bP6");
    // nothing new, nothing heard
    assert!(i.answer(None, 0.0, &set).unwrap().is_empty());
    assert_eq!(heard(&mut i, &set), "aU3 bP6");
    // back to what was: both are heard of, and b is what the project says, not what it would set
    set = ParamSet::default();
    set.set_f(s, "b", 1.0).unwrap();
    assert_eq!(heard(&mut i, &set), "aU3 bP6 aU0 bP0 bU1");
    assert_eq!(heard(&mut i, &set), "aU3 bP6 aU0 bP0 bU1");
    set.set_f(s, "b", 0.0).unwrap();
    assert_eq!(heard(&mut i, &set), "aU3 bP6 aU0 bP0 bU1 bU0");
    // a button
    assert_eq!(i.plugin.buttons().map(|b| (b.pid.as_str(), b.label.as_str())).collect::<Vec<_>>(), [("zero", "Back to Zero")]);
    assert_eq!(i.answer(Some("zero"), 0.0, &set).unwrap().len(), 2);
    assert!(heard(&mut i, &set).ends_with("zeroU0 aP0 bP0"), "{}", heard(&mut i, &set));
    // an answer that nobody took is put back, and is no change of the project
    set.set_f(s, "a", 1.0).unwrap();
    i.answer(None, 0.0, &set).unwrap();
    set.set_f(s, "a", 1.5).unwrap();
    i.hear(0.0, &set).unwrap();
    assert_eq!(i.answer(None, 0.0, &set).unwrap(), [serde_json::json!({"pid": "b", "v": [3.0, 0.0, 0.0, 0.0]})]);
    // a picture was drawn before who made the edit asked: the answer is there all the same, once
    set.set_f(s, "a", 2.0).unwrap();
    i.hear(0.0, &set).unwrap();
    assert_eq!(i.answer(None, 0.0, &set).unwrap(), [serde_json::json!({"pid": "b", "v": [4.0, 0.0, 0.0, 0.0]})]);
    assert!(i.answer(None, 0.0, &set).unwrap().is_empty());
    // what was undone has no answer
    set.set_f(s, "a", 7.0).unwrap();
    i.hear(0.0, &set).unwrap();
    set.set_f(s, "a", 0.0).unwrap();
    i.hear_only(0.0, &set).unwrap();
    assert!(i.answer(None, 0.0, &set).unwrap().is_empty());
    // keys are changes as well
    set.add_key(s, "a", pn_model::Keyframe::new(Time::ZERO, 5.0)).unwrap();
    assert!(heard(&mut i, &set).ends_with("aU5 bP10 bU0"), "{}", heard(&mut i, &set));
}
/// The plug-ins of the OpenFX association are drawn as they were (tests/ofx/association.json): what each of their uses gives of two pictures, or leaves, or why not.
/// What those do that say what they do is compared with that. POUNCE_WRITE_GOLDEN=1 writes the file again.
#[test]
fn plug_ins_of_the_association_are_drawn_as_they_were() {
    use serde_json::{Value, json};
    let _h = setup();
    let dir = association::bundles();
    // (one of them writes a log where it stands)
    std::env::set_current_dir(dir.parent().unwrap()).unwrap();
    let (w, h) = (64u32, 32u32);
    /// The pixels of a picture as numbers, whatever its depth.
    fn numbers(t: &pn_gpu::Tex) -> Vec<f32> {
        let b = t.read();
        match t.format() {
            pn_gpu::Fmt::RGBA8Unorm => b.iter().map(|v| *v as f32 / 255.0).collect(),
            pn_gpu::Fmt::RGBA16Unorm => b.chunks_exact(2).map(|v| u16::from_le_bytes([v[0], v[1]]) as f32 / 65535.0).collect(),
            _ => bytemuck::cast_slice::<u8, f32>(&b).to_vec(),
        }
    }
    fn fill(t: &pn_gpu::Tex, w: u32, h: u32, v: &[f32]) {
        let b: Vec<u8> = match t.format() {
            pn_gpu::Fmt::RGBA8Unorm => v.iter().map(|v| (v * 255.0).round() as u8).collect(),
            pn_gpu::Fmt::RGBA16Unorm => v.iter().flat_map(|v| ((v * 65535.0).round() as u16).to_le_bytes()).collect(),
            _ => bytemuck::cast_slice(v).to_vec(),
        };
        t.upload(0, 0, w, h, &b)
    }
    let mut bundles: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
    bundles.sort();
    let mut now = serde_json::Map::new();
    for b in &bundles {
        let name = b.file_name().unwrap().to_string_lossy().replace(".ofx.bundle", "");
        let l = match ofx::probe(b, true) {
            Ok(l) => l,
            Err(e) => {
                now.insert(name, json!({"problem": format!("{e:#}")}));
                continue;
            }
        };
        for p in l {
            let use_of = format!("{name} {} {}", p.id, p.kind.word());
            if !p.problem.is_empty() {
                now.insert(use_of, json!({"problem": p.problem}));
                continue;
            }
            let t = ofx::table(&p).unwrap();
            let mut set = ParamSet::default();
            // (a gain of one is no picture of a gain)
            if t.def("scale").is_some() {
                set.set_f(t, "scale", 1.5).unwrap()
            }
            // (and what paints with a clear colour paints nothing)
            if t.def("colour").is_some_and(|d| d.ty == pn_model::ParamType::Color) {
                set.set(t, "colour", [1.0, 0.5, 0.25, 1.0], None).unwrap()
            }
            let mut i = match Instance::open(&p, how(w, h), 3.0, &set) {
                Ok(i) => i,
                Err(e) => {
                    now.insert(use_of, json!({"opens": format!("{e:#}")}));
                    continue;
                }
            };
            let (ins, out) = i.pictures(w, h).unwrap();
            let (a, b) = (picture(w, h), picture(w, h).iter().map(|v| 1.0 - v * 0.5).collect::<Vec<_>>());
            ins.iter().zip([&a, &b]).for_each(|(t, v)| fill(t, w, h, v));
            let o = match i.render(3.0, &set, 1.0, 0.25) {
                Ok(r) if r.identity.is_some() => json!({"leaves": r.identity}),
                Ok(_) => {
                    let o = numbers(&out);
                    let most = |f: &dyn Fn(usize) -> f32| (0..o.len()).filter(|k| k % 4 != 3).map(|k| (o[k] - f(k)).abs()).fold(0.0f32, f32::max);
                    let off = match p.id.as_str() {
                        "uk.co.thefoundry.BasicGainPlugin" | "com.OpenFXSample.GPUGain" => most(&|k| 1.5 * a[k]),
                        "uk.co.thefoundry.OfxInvertExample" | "net.sf.openfx.invertPlugin" => most(&|k| 1.0 - a[k]),
                        "net.sf.openfx.crossFade" => most(&|k| a[k] * 0.75 + b[k] * 0.25),
                        _ => 0.0,
                    };
                    assert!(off < 0.005, "{use_of}: {off} at the most from what it says it does");
                    // every eighth pixel of five rows
                    let at = |x: usize, y: usize| o[(y * w as usize + x) * 4..][..4].iter().map(|v| (*v as f64 * 1e3).round() / 1e3).collect::<Vec<f64>>();
                    let rows = [3, 9, 15, 22, 29].map(|y| (0..8).map(|x| at(x * 8, y)).collect::<Vec<_>>());
                    json!({"gives": rows})
                }
                Err(e) => json!({"fails": format!("{e:#}")}),
            };
            let o = match p.overlay {
                Overlay::Draws => json!({"picture": o, "draws": i.draw(3.0, &set, 1.0).map_err(|e| format!("{e:#}"))}),
                _ => o,
            };
            now.insert(use_of, o);
        }
    }
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ofx/association.json");
    if std::env::var_os("POUNCE_WRITE_GOLDEN").is_some() {
        let lines: Vec<String> = now.iter().map(|(k, v)| format!("{}: {v}", json!(k))).collect();
        std::fs::write(&file, format!("{{\n{}\n}}\n", lines.join(",\n"))).unwrap();
        return;
    }
    let was: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    /// The same, with numbers that are near.
    fn near(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() <= 0.003,
            (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b)),
            (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| near(v, w))),
            _ => a == b,
        }
    }
    let of = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(of(&was), of(&Value::Object(now.clone())));
    let bad: Vec<String> = now.iter().filter(|(k, v)| !near(v, &was[*k])).map(|(k, v)| format!("{k}: {v}\n   was {}", was[k])).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// What a plug-in that copies costs at 4K (RGBA of floats, 133 MB a picture): the round trip to its helper, its Metal copy and the wait for the
/// GPU, and the same on the CPU (a plug-in without Metal). Run by hand: `--ignored --nocapture`, the load beside it.
#[test]
#[ignore]
fn speed_of_a_pass_through_at_4k() {
    let _h = setup();
    let (w, h) = (3840, 2160);
    let mut metal = open("copy", w, h).unwrap();
    let mut cpu = open("params", w, h).unwrap();
    let set = ParamSet::default();
    for i in [&mut metal, &mut cpu] {
        i.pictures(w, h).unwrap();
        i.render(0.0, &set, 1.0, 0.0).unwrap();
    }
    let mut t = [vec![], vec![]];
    for n in 0..10 {
        for (k, i) in [&mut metal, &mut cpu].into_iter().enumerate() {
            let s = std::time::Instant::now();
            i.render(n as f64, &set, 1.0, 0.0).unwrap();
            t[k].push(s.elapsed().as_secs_f64() * 1000.0)
        }
    }
    let load = std::process::Command::new("uptime").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    for (k, name) in ["metal copy", "cpu copy (params)"].iter().enumerate() {
        let mut v = t[k].clone();
        v.sort_by(f64::total_cmp);
        eprintln!("{name}: median {:.2} ms, min {:.2} ms, max {:.2} ms ({load})", v[v.len() / 2], v[0], v[v.len() - 1]);
    }
}
