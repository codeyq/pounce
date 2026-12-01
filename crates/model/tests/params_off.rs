//! Disabled parameters and keyframes (G-29, G-47): kept, not evaluated, and files stay readable in both directions.
use pn_base::*;
use pn_model::*;
use serde_json::json;

fn t(s: f64) -> Time {
    Time::from_secs(s)
}
fn opacity(p: &ParamSet, at: f64) -> f32 {
    p.float(schemas::clip_video(), "opacity", t(at))
}
#[test]
fn a_disabled_parameter_keeps_its_value_and_evaluates_to_the_default() {
    let s = schemas::clip_video();
    let mut p = ParamSet::default();
    p.set_f(s, "opacity", 40.0).unwrap();
    p.set_off(s, "opacity", true).unwrap();
    assert!(p.is_off("opacity") && opacity(&p, 0.0) == 100.0 && p.find("opacity").unwrap().v[0] == 40.0);
    // editing it while it is disabled changes the stored value only
    p.set_f(s, "opacity", 100.0).unwrap();
    assert!(p.is_off("opacity"));
    p.set_f(s, "opacity", 25.0).unwrap();
    p.set_off(s, "opacity", false).unwrap();
    assert_eq!((opacity(&p, 0.0), p.is_off("opacity")), (25.0, false));
    p.reset("opacity");
    assert!(p.is_empty());
    // a default can be disabled too and leaves nothing behind when enabled again
    p.set_off(s, "opacity", true).unwrap();
    assert!(p.is_off("opacity"));
    p.set_off(s, "opacity", false).unwrap();
    assert!(p == ParamSet::default());
    // texts
    let mut q = ParamSet::default();
    q.set_text("font", "Menlo");
    q.set_off(schemas::title(), "font", true).unwrap();
    assert_eq!(q.text("font"), "");
    q.set_off(schemas::title(), "font", false).unwrap();
    assert_eq!(q.text("font"), "Menlo");
}
#[test]
fn files_round_trip_and_old_readers_see_the_default() {
    let s = schemas::clip_video();
    let mut p = ParamSet::default();
    p.set_f(s, "opacity", 40.0).unwrap();
    p.set(s, "position", [10.0, 20.0, 0.0, 0.0], None).unwrap();
    p.set_keys(s, "rotation", vec![Keyframe::new(t(0.0), 0.0), Keyframe { off: true, ..Keyframe::new(t(1.0), 90.0).with(Interp::Bezier) }, Keyframe::new(t(2.0), 10.0)]).unwrap();
    for id in ["opacity", "position", "rotation"] {
        p.set_off(s, id, true).unwrap();
    }
    let j = serde_json::to_value(&p).unwrap();
    assert_eq!(j["opacity"], json!({"off": 40}));
    assert_eq!(j["position"], json!({"off": [10, 20]}));
    // a reader that does not know "off" finds neither a value nor "k" in these objects and uses the default
    assert!(j["rotation"].get("k").is_none() && j["rotation"]["off"].get("k").is_some());
    let back: ParamSet = serde_json::from_value(j.clone()).unwrap();
    assert!(back == p && serde_json::to_value(&back).unwrap() == j);
    // MCP text, both ways
    let v = p.to_view(s, None);
    assert_eq!(v["opacity"], json!({"enabled": false, "value": 40}));
    let mut q = ParamSet::default();
    for (k, x) in v.as_object().unwrap() {
        q.set_json(s, k, x, None).unwrap();
    }
    assert!(q == p);
    q.set_json(s, "opacity", &json!({"enabled": true}), None).unwrap();
    assert_eq!(opacity(&q, 0.0), 40.0);
}
#[test]
fn interpolation_skips_disabled_keyframes() {
    let k = |at: f64, v: f32, off: bool| Keyframe { off, ..Keyframe::new(t(at), v) };
    let e = |ks: &[Keyframe], at: f64| eval_keys(ks, t(at), false)[0];
    let ks = [k(0.0, 0.0, false), k(1.0, 50.0, true), k(2.0, 10.0, false)];
    assert_eq!((e(&ks, 1.0), e(&ks, 0.0), e(&ks, 2.0), e(&ks, 9.0), e(&ks, -1.0)), (5.0, 0.0, 10.0, 10.0, 0.0));
    let ks = [k(0.0, 3.0, true), k(1.0, 50.0, false), k(2.0, 10.0, true)];
    assert_eq!((e(&ks, -1.0), e(&ks, 0.0), e(&ks, 1.5), e(&ks, 3.0)), (50.0, 50.0, 50.0, 50.0));
    assert_eq!(e(&[k(0.0, 7.0, true), k(1.0, 8.0, true)], 5.0), 7.0);
}
#[test]
fn values_as_people_write_them() {
    let s = schemas::clip_video();
    let mut p = ParamSet::default();
    for (id, v, want) in [("zoom", json!("150 %"), [1.5, 1.5]), ("opacity", json!("35%"), [35.0, 0.0]), ("rotation", json!("−45°"), [-45.0, 0.0]), ("position", json!([null, 7]), [0.0, 7.0])] {
        p.set_json(s, id, &v, None).unwrap();
        assert_eq!(p.value(s, id, Time::ZERO)[..2], want, "{id}");
    }
    p.set_json(s, "position", &json!([3, null]), None).unwrap();
    assert_eq!(p.value(s, "position", Time::ZERO)[..2], [3.0, 7.0]);
    assert!(p.set_json(s, "opacity", &json!("3 dB"), None).is_err());
    assert!(p.set_json(s, "opacity", &json!("x"), None).is_err());
}
