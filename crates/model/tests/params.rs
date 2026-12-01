//! Parameters: what a write reports, whole numbers, keyframes under retiming.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use serde_json::json;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}

#[test]
fn a_write_says_what_it_changed() {
    let s = schemas::clip_video();
    let mut v = ParamSet::default();
    assert!(v.apply_json(s, "opacity", &json!(40), None).unwrap().exact());
    let a = v.apply_json(s, "opacity", &json!(400.0), None).unwrap();
    assert_eq!(a.notes, ["opacity: 100 was stored for 400 (limits 0 to 100 %)"]);
    assert_eq!(v.float(s, "opacity", Time::ZERO), 100.0);
    let a = v.apply(s, "position", [1e9, 5.0, 0.0, 0.0], None).unwrap();
    assert_eq!((a.notes.len(), v.value(s, "position", Time::ZERO)[..2].to_vec()), (1, vec![32768.0, 5.0]));
    let a = v.apply_keys(s, "opacity", vec![Keyframe::new(f(0), -5.0), Keyframe::new(f(9), 50.0)]).unwrap();
    assert!(a.notes.len() == 1 && a.notes[0].contains("0 was stored for -5"));
    assert!(v.apply_key(s, "opacity", Keyframe::new(f(3), 700.0)).unwrap().notes[0].contains("700"));
    assert!(v.set_f(s, "opacity", f32::NAN).is_err() && v.set_f(s, "nope", 1.0).is_err());
    // a nested write reports too
    assert_eq!(v.apply_json(s, "rotation", &json!({"enabled": false, "value": 99999999.0}), None).unwrap().notes.len(), 1);
}
#[test]
fn whole_numbers_are_whole_for_every_reader() {
    let s = schemas::clip_video();
    let mut v = ParamSet::default();
    // a choice has no nearest choice
    for bad in [json!(1.6), json!(-1), json!(999), json!("nope")] {
        assert!(v.set_json(s, "blend", &bad, None).is_err(), "{bad}");
    }
    assert!(v.set_f(s, "blend", 1.6).unwrap_err().to_string().contains("normal|add|subtract"));
    assert!(v.set_f(s, "flip_h", 0.4).is_err() && v.set_json(s, "flip_h", &json!(2), None).is_err());
    v.set_json(s, "blend", &json!("subtract"), None).unwrap();
    assert!(v.apply(s, "flip_h", [1.0, 0., 0., 0.], None).unwrap().exact());
    let t = schemas::title();
    let mut w = ParamSet::default();
    let a = w.apply(t, "weight", [612.4, 0., 0., 0.], None).unwrap();
    assert!(a.notes[0].contains("612 was stored for 612.4") && a.notes[0].contains("whole"));
    // a file that holds a fraction: shown and rendered as the same choice
    let v: ParamSet = serde_json::from_value(json!({"blend": 1.6})).unwrap();
    let i = s.find("blend").unwrap();
    assert_eq!((v.to_view(s, None)["blend"].clone(), v.i(s, i, Time::ZERO), v.get(s, i, Time::ZERO)[0]), (json!("subtract"), 2, 2.0));
}
#[test]
fn setting_a_value_enables_the_key() {
    let s = schemas::clip_video();
    let mut v = ParamSet::default();
    v.set_keys(
        s,
        "opacity",
        vec![Keyframe::new(f(0), 10.0), Keyframe { off: true, ..Keyframe::new(f(10), 20.0) }, Keyframe::new(f(20), 30.0)],
    )
    .unwrap();
    assert_eq!(v.float(s, "opacity", f(10)), 20.0);
    v.set(s, "opacity", [80.0, 0., 0., 0.], Some(f(10))).unwrap();
    assert_eq!(v.float(s, "opacity", f(10)), 80.0);
    assert!(!v.keys("opacity").unwrap()[1].off);
}
#[test]
fn reversing_plays_the_animation_backwards() {
    use Interp::*;
    let lists: &[&[(i64, f32, Interp, bool)]] = &[
        &[(0, 10., Hold, false), (120, 90., Hold, false)],
        &[(0, 10., Hold, false), (60, 90., Linear, false), (120, 30., Hold, false), (200, 70., Bezier, false), (230, 0., Linear, false)],
        &[(30, 10., Linear, false), (60, 90., Hold, false), (90, 20., Linear, false)],
        &[
            (30, 10., Bezier, false),
            (60, 55., Hold, true),
            (90, 20., Linear, false),
            (120, 60., Hold, false),
            (150, 5., Linear, true),
            (180, 100., Linear, false),
        ],
        &[(50, 10., Hold, false)],
        &[(50, 10., Hold, true), (90, 60., Linear, true)],
    ];
    let s = schemas::clip_video();
    for (n, list) in lists.iter().enumerate() {
        for (id, scale) in [("opacity", 1.0), ("flip_h", 0.0)] {
            for speed in [1.0, 2.0, 0.5] {
                let mut g = Rig::new(R24);
                let (v, _) = g.put(0, 0, 240);
                let seq = g.s;
                let keys: Vec<Keyframe> = list
                    .iter()
                    .map(|k| Keyframe {
                        off: k.3,
                        ..Keyframe::new(f(k.0), if scale == 0.0 { (k.1 > 50.0) as u8 as f32 } else { k.1 }).with(k.2)
                    })
                    .collect();
                g.p.clip_mut(seq, v).unwrap().video.set_keys(s, id, keys).unwrap();
                let at = |g: &Rig, t: Time| {
                    let c = g.c(v);
                    c.video.float(s, id, c.local_time(t))
                };
                let before: Vec<f32> = (0..240).map(|k| at(&g, f(k) + f(1) / 2)).collect();
                set_speed(&mut g.p, seq, v, speed, true, false, false, true).unwrap();
                let shown = |g: &Rig, k: i64| at(g, g.c(v).end() - (f(k) + f(1) / 2).mul_f64(1.0 / speed));
                for k in 0..240 {
                    let x = shown(&g, k);
                    assert!(
                        (x - before[k as usize]).abs() < 0.02,
                        "list {n} {id} x{speed}: content frame {k}: {x} was {}",
                        before[k as usize]
                    );
                }
                // there and back
                set_speed(&mut g.p, seq, v, 1.0, false, false, false, true).unwrap();
                for k in 0..240 {
                    let x = at(&g, f(k) + f(1) / 2);
                    assert!(
                        (x - before[k as usize]).abs() < 0.02,
                        "list {n} {id} x{speed} back: frame {k}: {x} was {}",
                        before[k as usize]
                    );
                }
                assert_eq!(g.c(v).video.keys(id).unwrap().len(), list.len(), "no keys pile up");
            }
        }
    }
}
/// Links of parameters that have no value of their own stand in the text as they stand in a tree, whoever writes it.
#[test]
fn links_alone_are_written() {
    let s = schemas::clip_video();
    for values in [0, 1] {
        let mut v = ParamSet::default();
        if values == 1 {
            v.set_f(s, "rotation", 3.0).unwrap()
        }
        for id in ["opacity", "zoom"] {
            v.set_link(s, id, "@this.rotation * 2").unwrap()
        }
        let text = serde_json::to_string(&v).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), serde_json::to_value(&v).unwrap(), "{text}");
        assert!(serde_json::from_str::<ParamSet>(&text).unwrap() == v && serde_json::to_string_pretty(&v).unwrap().contains("@this.rotation * 2"));
    }
}
