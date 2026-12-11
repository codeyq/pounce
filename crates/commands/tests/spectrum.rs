//! `generator op=spectrum`: a sound is seen as bars that move with it.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn film(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    k
}
fn clip(k: &Kit, id: &Value) -> Clip {
    k.p().active().unwrap().clip(id.as_str().unwrap().trim_start_matches("clip:").parse().unwrap()).unwrap().as_ref().clone()
}
#[test]
fn a_sound_is_seen() {
    let k = film("spectrum");
    assert!(k.no("generator", json!({"op": "spectrum"})).contains("nothing to measure"));
    // two seconds of nothing, four of a tone, and music on another track
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "8s"}, "mode": "append"}));
    let e = k.no("generator", json!({"op": "spectrum"}));
    assert!(e.contains("there is no sound"), "{e}");
    k.ok("place", json!({"source": {"kind": "generator", "generator": "tone", "duration": "4s", "params": {"hz": 1000}}, "mode": "overwrite", "at": "2s"}));
    let was = k.p();
    let o = k.ok("generator", json!({"op": "spectrum", "values": {"style": "mirrored", "color": "#ff0000"}}));
    println!("{o}");
    let x = clip(&k, &o["clip"]);
    assert_eq!((x.start, x.end(), x.generator.as_str(), x.name.as_str()), (Time::from_secs(2.0), Time::from_secs(6.0), "spectrum", "Audio Spectrum"));
    assert_eq!(validate::validate(&k.p()), Vec::<String>::new());
    let v = |t: f64| spectrum::at(x.gen_params.text(spectrum::KEPT), t);
    let most = |v: [f32; spectrum::BANDS]| (0..spectrum::BANDS).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap();
    assert!(most(v(1.0)).abs_diff(17) <= 1 && v(1.0)[most(v(1.0))] > 0.8, "{:?}", v(1.0));
    // what is kept of the sound is shown to nobody: who asks for its parameters gets those that can be set
    let t = k.ok("param_get", json!({"target": o["params"]})).to_string();
    assert!(t.contains("mirrored") && !t.contains("levels") && t.len() < 4000, "{t}");
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*k.p().active().unwrap().video, *was.active().unwrap().video);
    for (a, want) in [(json!({"values": {"colour": 1}}), "has no 'colour'"), (json!({"target": "media:1"}), "media:1"), (json!({"clip": "clip:999999"}), "999999")] {
        let mut x = json!({"op": "spectrum"});
        x.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        let e = k.no("generator", x);
        assert!(e.contains(want), "{want}: {e}");
    }
}
#[test]
fn it_is_drawn_as_it_sounds_and_hears_again() {
    let k = film("spectrum-drawn");
    k.ok("sound_library", json!({"op": "compose", "style": "upbeat", "seed": 3, "secs": 12}));
    let track = format!("A{}", 1 + k.p().active().unwrap().audio.iter().position(|t| !t.clips.is_empty()).unwrap());
    let o = k.ok("generator", json!({"op": "spectrum", "target": track, "from": "2s", "to": "10s"}));
    let x = clip(&k, &o["clip"]);
    assert_eq!((x.start.secs(), x.end().secs()), (2.0, 10.0));
    // (numbers of 16 bits, floating)
    let on = |p: &[u8]| (0x34cd..0x8000).contains(&u16::from_ne_bytes([p[2], p[3]]));
    // how much of the picture is lit, at every half second
    let lit = |k: &Kit, f: &[i64]| -> Vec<usize> { k.pictures(f).iter().map(|p| p.chunks_exact(8).filter(|p| on(p)).count()).collect() };
    let at: Vec<i64> = (0..14).map(|i| 60 + i * 12).collect();
    let first = lit(&k, &at);
    println!("{first:?}");
    assert!(first.iter().all(|n| *n > 60 && *n < 320 * 60) && first.iter().collect::<std::collections::HashSet<_>>().len() > 8, "{first:?}");
    // every style is another picture
    let mut seen = vec![k.pictures(&[100])[0].clone()];
    for s in ["mirrored", "wave", "ring"] {
        k.ok("param_set", json!({"target": o["params"], "values": {"style": s, "position": [0.5, 0.5]}}));
        let p = k.pictures(&[100])[0].clone();
        assert!(p.chunks_exact(8).filter(|p| on(p)).count() > 40 && seen.iter().all(|x| *x != p), "{s}");
        seen.push(p)
    }
    // cut in two, both halves show what they did
    k.ok("param_set", json!({"target": o["params"], "values": {"style": "bars", "position": [0.5, 0.88]}}));
    let before = k.pictures(&[70, 160]);
    k.ok("edit", json!({"op": "split", "at": "4s", "clips": [o["clip"]]}));
    assert!(k.pictures(&[70, 160]) == before);
    k.ok("history", json!({"op": "undo"}));
    // the music is taken away from a part of it, and it hears again
    k.ok("edit", json!({"op": "lift", "from": "5s", "to": "8s", "tracks": [track]}));
    assert!(k.pictures(&[160]) == before[1..]);
    let n = k.ok("generator", json!({"op": "spectrum", "target": track, "clip": o["clip"]}));
    assert_eq!((&n["clip"], k.p().active().unwrap().video.iter().map(|t| t.clips.len()).sum::<usize>()), (&o["clip"], 1));
    let v = lit(&k, &[70, 160]);
    assert!(v[1] < v[0] && k.pictures(&[160]) != before[1..], "{v:?}");
    // a project that is saved and opened has it
    let f = k.dir.join("p.pounce");
    k.ok("project", json!({"op": "save", "path": f}));
    let p = k.pictures(&[70, 200]);
    k.ok("project", json!({"op": "new", "name": "Q"}));
    k.ok("project", json!({"op": "open", "path": f}));
    assert!(k.pictures(&[70, 200]) == p);
}
