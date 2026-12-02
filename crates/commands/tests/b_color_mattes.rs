//! color-key-mixer by commands: an external matte is a medium of the pool. It is made, joined, changed and taken away as one step each; it is used, goes with its
//! clip into another project, comes with an archive, and does not go where its project is not.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// A picture that is white at the left and black at the right.
fn matte(k: &Kit) -> Id {
    let f = k.dir.join("Left half.png");
    let px = (0..64 * 36).map(|i| if i % 64 < 32 { [1.0; 4] } else { [0.0, 0.0, 0.0, 1.0] }).collect();
    pn_media::save_image(&f, &pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let o = k.ok("media_import", json!({"paths": [f]}));
    o["imported"][0]["id"].as_u64().or_else(|| o["media"][0]["id"].as_u64()).unwrap_or_else(|| k.p().media.values().next_back().unwrap().id)
}
fn made(name: &str) -> (Kit, Id, Id) {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    let m = matte(&k);
    let c: Id = k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}))["video"][0].as_str().unwrap()[5..].parse().unwrap();
    k.ok("param_set", json!({"target": format!("generator:{c}"), "values": {"color": "#808080"}}));
    k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{c}")}));
    (k, c, m)
}
fn at(k: &Kit, x: usize) -> f32 {
    let q = k.app.engine.active().unwrap();
    k.app.engine.render_frame(&q, Time::from_secs(0.5), &pn_render::RenderOpts::new(64, 36)).unwrap().px[18 * 64 + x][0]
}
fn steps(k: &Kit) -> usize {
    k.app.engine.doc.position().0
}
fn nodes(k: &Kit, c: Id) -> Vec<Node> {
    k.p().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.clone()
}
#[test]
fn made_joined_changed_and_taken_away() {
    let _home = pn_base::Home::new();
    let (k, c, m) = made("mattes");
    let clip = format!("clip:{c}");
    let first = nodes(&k, c)[0].id;
    k.ok("param_set", json!({"target": format!("node:{c}/{first}"), "values": {"exposure": 1}}));
    let (bright, _) = (at(&k, 10), at(&k, 50));
    let plain = { k.ok("param_set", json!({"target": format!("node:{c}/{first}"), "values": {"exposure": 0}})); at(&k, 10) };
    k.ok("param_set", json!({"target": format!("node:{c}/{first}"), "values": {"exposure": 1}}));
    assert!(bright > plain + 0.1);
    // a node that hands it on, beside the others; its key is connected
    let n0 = steps(&k);
    let n = k.ok("grade_node", json!({"op": "add", "clip": clip, "kind": "matte", "media": format!("media:{m}")}))["node"].as_u64().unwrap();
    assert_eq!(steps(&k), n0 + 1);
    let x = nodes(&k, c).into_iter().find(|x| x.id == n).unwrap();
    assert_eq!((x.inputs.clone(), mattes::matte(&x), x.label.as_str()), (vec![0], Some(m), "Left half.png"));
    assert!((at(&k, 10) - bright).abs() < 1e-3, "nobody reads it yet");
    k.ok("grade_node", json!({"op": "connect", "clip": clip, "from": n, "to": first, "key": true}));
    assert!((at(&k, 10) - bright).abs() < 2e-3 && (at(&k, 50) - plain).abs() < 2e-3, "{} {}", at(&k, 10), at(&k, 50));
    k.ok("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"key_invert": true}}));
    assert!((at(&k, 50) - bright).abs() < 2e-3 && (at(&k, 10) - plain).abs() < 2e-3);
    k.ok("grade_node", json!({"op": "disconnect", "clip": clip, "to": first, "key": true}));
    // or a part of the node's own key
    k.ok("grade_node", json!({"op": "matte", "node": format!("node:{c}/{first}"), "media": format!("media:{m}"), "channel": "red"}));
    assert!((at(&k, 10) - bright).abs() < 2e-3 && (at(&k, 50) - plain).abs() < 2e-3);
    let x = nodes(&k, c).into_iter().find(|x| x.id == first).unwrap();
    assert_eq!(x.params.value(schemas::node(), "matte_channel", Time::ZERO)[0], 2.0);
    k.ok("grade_node", json!({"op": "matte", "node": format!("node:{c}/{first}")}));
    assert!((at(&k, 50) - bright).abs() < 2e-3 && mattes::matte(&nodes(&k, c).into_iter().find(|x| x.id == first).unwrap()).is_none());
    k.ok("param_set", json!({"target": format!("node:{c}/{first}"), "values": {"matte": format!("media:{m}")}}));
    assert!((at(&k, 50) - plain).abs() < 2e-3);
    // what cannot be says why
    let no = |tool: &str, v: Value, why: &str| {
        let e = k.no(tool, v.clone());
        assert!(e.contains(why), "{v}: {e}");
    };
    no("grade_node", json!({"op": "add", "clip": clip, "kind": "matte"}), "needs media");
    no("grade_node", json!({"op": "add", "clip": clip, "kind": "corrector", "media": format!("media:{m}")}), "kind=matte");
    no("grade_node", json!({"op": "matte", "node": format!("node:{c}/{first}"), "media": "media:999"}), "media:999");
    no("param_set", json!({"target": format!("node:{c}/{first}"), "values": {"matte": "media:999"}}), "media:999");
    no("param_set", json!({"target": format!("node:{c}/{first}"), "values": {"matte": "Left half"}}), "no media item");
    let q = k.p().active_sequence;
    k.ok("grade_node", json!({"op": "add", "clip": format!("timeline:{q}")}));
    let line = k.p().seq(q).unwrap().grade.as_ref().unwrap().nodes[0].id;
    no("param_set", json!({"target": format!("node:{q}/{line}"), "values": {"matte": format!("media:{m}")}}), "of a clip");
}
#[test]
fn it_belongs_to_its_project() {
    let _home = pn_base::Home::new();
    let (k, c, m) = made("mattes-project");
    let clip = format!("clip:{c}");
    let first = nodes(&k, c)[0].id;
    let addr = format!("node:{c}/{first}");
    k.ok("param_set", json!({"target": addr, "values": {"exposure": 1, "matte": format!("media:{m}")}}));
    let seen = [at(&k, 10), at(&k, 50)];
    // used: it is not removed without a word, and not found among what is unused
    let e = k.no("media_set", json!({"op": "remove", "ids": [format!("media:{m}")]}));
    assert!(e.contains("matte"), "{e}");
    assert!(pn_model::comp::use_counts(&k.p()).get(&m).is_some_and(|n| *n > 0));
    // a look for every project is without it, and says so
    let o = k.ok("grade", json!({"op": "save", "clip": clip, "name": "Half"}));
    assert!(o.to_string().contains("external matte"), "{o}");
    let path = o["path"].as_str().unwrap();
    assert!(!std::fs::read_to_string(path).unwrap().contains("media:"), "{path}");
    k.ok("grade_node", json!({"op": "preset_save", "node": addr, "name": "Key", "params": ["key"]}));
    assert!(!std::fs::read_to_string(support_dir().join("NodePresets.json")).unwrap().contains("media:"));
    // the file of the project, an archive, a clip that is taken to another project
    let file = k.dir.join("One.pounce");
    k.ok("project", json!({"op": "save_as", "path": file}));
    let same = |o: &Kit| [at(o, 10), at(o, 50)].iter().zip(&seen).all(|(a, b)| (a - b).abs() < 2e-3);
    let o = empty("mattes-project-2");
    o.ok("project", json!({"op": "open", "path": file}));
    assert!(same(&o));
    let d = k.dir.join("Archive");
    k.ok("project_package", json!({"op": "archive", "path": d}));
    let packed = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "pounce")).unwrap();
    std::fs::remove_file(k.dir.join("Left half.png")).unwrap();
    o.ok("project", json!({"op": "open", "path": packed, "discard": true}));
    assert!(same(&o), "{} {} {seen:?}", at(&o, 10), at(&o, 50));
    let there = o.p().media.values().find(|x| x.name.starts_with("Left half")).unwrap().id;
    assert_eq!(mattes::matte(&o.p().active().unwrap().video[0].clips[0].grade.as_ref().unwrap().nodes[0]), Some(there));
    // removed all the same it is gone from the node
    o.ok("media_set", json!({"op": "remove", "ids": [format!("media:{there}")], "force": true}));
    assert_eq!(mattes::matte(&o.p().active().unwrap().video[0].clips[0].grade.as_ref().unwrap().nodes[0]), None);
}
/// Two projects that become one: the numbers of media are others, the matte is the same picture.
#[test]
fn it_goes_into_another_project_with_its_clip() {
    let mut a = Project { next_id: 100, ..Default::default() };
    let m = a.add_media(MediaItem { name: "m".into(), path: "/m.png".into(), ..Default::default() });
    let mut n = Node { id: 120, ..Default::default() };
    mattes::set_matte(&mut n, Some(m));
    let g = std::sync::Arc::new(Grade { output: 120, nodes: vec![n], ..Default::default() });
    let c = Clip { id: 121, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND, grade: Some(g.clone()), versions: vec![g], ..Default::default() };
    a.next_id = 200;
    a.add_sequence(Sequence { video: vec![std::sync::Arc::new(Track { id: 130, clips: vec![std::sync::Arc::new(c)], ..Default::default() })], ..Default::default() });
    assert_eq!(comp::media_of(&a, &a.sequences.values().next().unwrap().video[0].clips[0]), [m, m]);
    let clip = a.sequences.values().next().unwrap().video[0].clips[0].clone();
    let mut c = Clip::clone(&clip);
    transition::map_pictures(&mut c, &mut |i| (i == m).then_some(77));
    assert!(mattes::of_clip(&c).eq([77, 77]));
    transition::map_pictures(&mut c, &mut |_| None);
    assert_eq!(mattes::of_clip(&c).count(), 0);
}
