//! Compositions: random edits keep them sound and undo exactly, files come back as they were, unknown kinds survive, circles are refused.
mod common;
use common::*;
use pn_base::*;
use pn_model::comp_kinds::{self, PortType};
use pn_model::edit::*;
use pn_model::links;
use pn_model::serialize::{project_bytes, project_from_str};
use pn_model::validate::{repair, validate};
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 33) as usize % n.max(1)
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
}
const R: FrameRate = FrameRate::new(25, 1);
fn world() -> (Project, Id, Id) {
    let mut p = Project::default();
    let m = footage(&mut p, R, 500, 0);
    let s = new_sequence(&mut p, "main", R, 1920, 1080, 3, 1).unwrap();
    p.active_sequence = s;
    let c = place(&mut p, s, &media(m), PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
    (p, s, c)
}
fn add(p: &mut Project, comp: Id, kind: &str) -> Id {
    add_comp_node(p, comp, &NewNode { kind: kind.into(), ..Default::default() }).unwrap()
}
fn sound(p: &Project) {
    assert_eq!(validate(p), Vec::<String>::new());
}
fn round_trip(p: &Project) -> Project {
    let bytes = project_bytes(p, None).unwrap();
    let q = project_from_str(&bytes, None).unwrap();
    assert_eq!(project_bytes(&q, None).unwrap(), bytes);
    q
}

#[test]
fn a_clip_becomes_a_composition_in_place() {
    let (mut p, s, c) = world();
    p.clip_mut(s, c).unwrap().video.set_f(schemas::clip_video(), "opacity", 50.0).unwrap();
    let before = p.clone();
    let old = p.seq(s).unwrap().clip(c).unwrap().clone();
    let (id, comp) = comp_of_clips(&mut p, s, &[c], "").unwrap();
    sound(&p);
    let n = p.seq(s).unwrap().clip(c).unwrap().clone();
    assert_eq!((id, n.kind, n.comp, n.video.clone()), (c, ClipKind::Comp, comp, old.video.clone()));
    let g = p.comp(comp).unwrap();
    assert_eq!((g.nodes.len(), g.output, g.nodes[0].media), (1, g.nodes[0].id, old.media));
    // the loader shows the frame the clip showed
    let l = &g.nodes[0];
    let k = l.schema().unwrap();
    for f in [0, 1, 77, 499] {
        let tl = R.from_frame(f);
        let t = links::comp_time(&p, &n, tl);
        let src = l.src_in + t.mul_f64(l.params.float(k, "speed", t) as f64);
        assert_eq!(R.to_frame(src), R.to_frame(old.source_time(tl)), "frame {f}");
    }
    assert_eq!(round_trip(&p).comps, p.comps);
    // and back
    let d = Document::new(before);
    let before = (*d.snapshot()).clone();
    let _ = d.edit("x", "", |p| comp_of_clips(p, s, &[c], ""));
    d.undo();
    assert!(*d.snapshot() == before);
}
#[test]
fn several_tracks_become_merged_layers() {
    let (mut p, s, c) = world();
    let m = p.seq(s).unwrap().clip(c).unwrap().media;
    let up = p.seq(s).unwrap().video[1].id;
    let d = place(&mut p, s, &media(m), PlaceMode::Overwrite, R.from_frame(50), Some(up), None, None).unwrap().video[0];
    p.clip_mut(s, d).unwrap().video.set_f(schemas::clip_video(), "blend", 4.0).unwrap();
    let (id, comp) = comp_of_clips(&mut p, s, &[c, d], "Both").unwrap();
    sound(&p);
    let g = p.comp(comp).unwrap().clone();
    assert_eq!(g.nodes.iter().map(|n| n.kind.as_str()).collect::<Vec<_>>(), ["timeline", "timeline", "merge"]);
    assert_eq!(g.nodes[2].inputs, [g.nodes[0].id, g.nodes[1].id]);
    let k = comp_kinds::kind("merge").unwrap().schema;
    assert_eq!(g.nodes[2].params.float(k, "blend", Time::ZERO), 4.0);
    let x = p.seq(s).unwrap().clip(id).unwrap();
    assert_eq!((x.kind, x.start, x.dur), (ClipKind::Comp, Time::ZERO, R.from_frame(550)));
    // it cannot show the timeline it is in
    let t = add_comp_node(&mut p, comp, &NewNode { kind: "timeline".into(), sequence: s, ..Default::default() });
    assert!(t.unwrap_err().to_string().contains("the timeline it is in"));
    sound(&p);
    // a clip of it cannot be placed into a timeline that it shows
    let inner = g.nodes[0].sequence;
    let spec = SourceSpec { kind: ClipKind::Comp, comp, src_out: Some(Time::SECOND), ..Default::default() };
    let e = place(&mut p, inner, &spec, PlaceMode::PlaceOnTop, Time::ZERO, None, None, None).unwrap_err();
    assert!(e.to_string().contains("it shows this timeline"), "{e}");
    let r = round_trip(&p);
    assert_eq!(r.comps, p.comps);
}
#[test]
fn wires_are_typed_and_acyclic() {
    let (mut p, _, _) = world();
    let c = new_comp(&mut p, "");
    let (a, b, m, e, t) = (
        add(&mut p, c, "color"),
        add(&mut p, c, "gradient"),
        add(&mut p, c, "merge"),
        add(&mut p, c, "mask.ellipse"),
        add(&mut p, c, "transform"),
    );
    connect_comp_nodes(&mut p, c, a, m, 0).unwrap();
    connect_comp_nodes(&mut p, c, b, t, 0).unwrap();
    connect_comp_nodes(&mut p, c, t, m, 1).unwrap();
    connect_comp_nodes(&mut p, c, e, m, 2).unwrap();
    // an image on a mask port is its alpha; a mask on an image port is refused with what to do
    connect_comp_nodes(&mut p, c, a, t, 1).unwrap();
    let x = connect_comp_nodes(&mut p, c, e, t, 0).unwrap_err().to_string();
    assert!(x.contains("Set Alpha"), "{x}");
    let x = connect_comp_nodes(&mut p, c, m, t, 0).unwrap_err().to_string();
    assert!(x.contains("circle"), "{x}");
    assert!(connect_comp_nodes(&mut p, c, a, m, 3).unwrap_err().to_string().contains("no port 3"));
    assert!(connect_comp_nodes(&mut p, c, e, 0, 0).unwrap_err().to_string().contains("image"));
    assert!(
        add_comp_node(&mut p, c, &NewNode { kind: "fx.noise_reduction".into(), ..Default::default() })
            .unwrap_err()
            .to_string()
            .contains("other frames")
    );
    assert!(add_comp_node(&mut p, c, &NewNode { kind: "nix".into(), ..Default::default() }).is_err());
    sound(&p);
    // into a wire, and out again
    let g = add_comp_node(&mut p, c, &NewNode { kind: "gain".into(), wire: Some((t, m, 1)), ..Default::default() }).unwrap();
    let n = |p: &Project, i: Id| p.comp(c).unwrap().node(i).unwrap().clone();
    assert_eq!((n(&p, g).inputs, n(&p, m).inputs), (vec![t], vec![a, g, e]));
    remove_comp_nodes(&mut p, c, &[g]).unwrap();
    assert_eq!(n(&p, m).inputs, vec![a, t, e]);
    insert_on_wire(&mut p, c, t, m, 0).unwrap();
    assert_eq!((n(&p, t).inputs[0], n(&p, m).inputs[0]), (a, t));
}
#[test]
fn groups_come_and_go_without_a_change() {
    let (mut p, _, _) = world();
    let c = new_comp(&mut p, "");
    let a = add(&mut p, c, "color");
    let g = add_comp_node(&mut p, c, &NewNode { kind: "gain".into(), after: Some(a), ..Default::default() }).unwrap();
    let t = add_comp_node(&mut p, c, &NewNode { kind: "transform".into(), after: Some(g), ..Default::default() }).unwrap();
    let m = add(&mut p, c, "merge");
    connect_comp_nodes(&mut p, c, a, m, 0).unwrap();
    connect_comp_nodes(&mut p, c, t, m, 1).unwrap();
    connect_comp_nodes(&mut p, c, m, 0, 0).unwrap();
    let before = p.comp(c).unwrap().clone();
    let k = group_comp_nodes(&mut p, c, &[g, t], "Two").unwrap();
    sound(&p);
    let x = p.comp(c).unwrap().clone();
    assert_eq!((x.nodes.len(), x.node(m).unwrap().inputs.clone(), x.node(k).unwrap().inputs.clone()), (3, vec![a, k], vec![a]));
    assert_eq!(x.path_to(t), Some(vec![k]));
    // published: the group has a parameter of its own
    let id = publish(&mut p, c, g, "exposure", "Light").unwrap();
    let s = p.comp(c).unwrap().node(k).unwrap().schema().unwrap();
    assert_eq!((s.defs.len(), s.defs[0].id, s.defs[0].en), (1, id.as_str(), "Light"));
    assert!(std::ptr::eq(s, p.comp(c).unwrap().node(k).unwrap().schema().unwrap()), "one table per layout");
    mutate_comp(&mut p, c, |_, c| c.find_mut(k).unwrap().params.set_f(s, &id, 2.0)).unwrap();
    round_trip(&p);
    let list = ungroup_comp_nodes(&mut p, c, k).unwrap();
    assert_eq!(list.len(), 2);
    sound(&p);
    let after = p.comp(c).unwrap();
    assert_eq!(after.node(g).unwrap().params.float(comp_kinds::kind("gain").unwrap().schema, "exposure", Time::ZERO), 2.0);
    for n in &before.nodes {
        assert_eq!(after.node(n.id).unwrap().inputs, n.inputs, "node {}", n.id);
    }
    assert_eq!(after.output, before.output);
}
#[test]
fn kinds_and_fields_of_later_versions_survive() {
    let (mut p, _, _) = world();
    let c = new_comp(&mut p, "Later");
    let a = add(&mut p, c, "color");
    let b = add_comp_node(&mut p, c, &NewNode { kind: "gain".into(), after: Some(a), ..Default::default() }).unwrap();
    let mut v: Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    {
        let g = &mut v["comps"][c.to_string()];
        g["flow"] = json!({"x": 1});
        let n = g["nodes"].as_array_mut().unwrap().iter_mut().find(|n| n["id"] == b).unwrap();
        n["type"] = json!("particles.emit");
        n["params"] = json!({"rate": 12.5, "seed": [1, 2], "mode": {"k": [[0, 1], [705600000, 2]]}});
        n["solver"] = json!({"steps": 4});
    }
    let text = serde_json::to_string_pretty(&v).unwrap();
    let q = project_from_str(&text, None).unwrap();
    assert!(validate(&q).is_empty(), "{:?}", validate(&q));
    let n = q.comp(c).unwrap().node(b).unwrap();
    assert_eq!((n.kind.as_str(), n.info().is_none(), n.inputs.clone()), ("particles.emit", true, vec![a]));
    assert_eq!(serde_json::from_str::<Value>(&project_bytes(&q, None).unwrap()).unwrap(), v);
    assert!(q.foreign.notes.iter().any(|n| n.contains("solver")), "{:?}", q.foreign.notes);
    // it can be moved, wired and removed, and its own values stay
    let mut q = q;
    mutate_comp(&mut q, c, |_, g| {
        g.find_mut(b).unwrap().pos = [5.0, 6.0];
        Ok(())
    })
    .unwrap();
    let w: Value = serde_json::from_str(&project_bytes(&q, None).unwrap()).unwrap();
    let n = w["comps"][c.to_string()]["nodes"].as_array().unwrap().iter().find(|n| n["id"] == b).unwrap().clone();
    assert_eq!((n["params"]["rate"].clone(), n["solver"]["steps"].clone(), n["pos"].clone()), (json!(12.5), json!(4), json!([5.0, 6.0])));
}
#[test]
fn links_are_files_too() {
    let (mut p, s, c) = world();
    let v = schemas::clip_video();
    let k = p.clip_mut(s, c).unwrap();
    k.video.set_json(v, "opacity", &json!({"link": "50 + 10 * sin(time)", "value": 80}), None).unwrap();
    k.video.set_json(v, "rotation", &json!({"link": "@clip.opacity / 2"}), None).unwrap();
    k.video.set_json(v, "zoom", &json!({"link": "vec(1, 2)", "value": {"enabled": false, "value": 3}}), None).unwrap();
    let q = round_trip(&p);
    let x = &q.seq(s).unwrap().clip(c).unwrap().video;
    assert_eq!(*x, p.seq(s).unwrap().clip(c).unwrap().video);
    assert_eq!((&*x.link("rotation").unwrap().text, x.float(v, "opacity", Time::ZERO)), ("@clip.opacity / 2", 80.0));
    // values
    let seq = q.seq(s).unwrap();
    let (r, problems) = links::resolved(&q, seq, seq.clip(c).unwrap(), Time::SECOND).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    let t = seq.clip(c).unwrap().local_time(Time::SECOND);
    let want = 50.0 + 10.0 * 1f64.sin();
    assert!(
        (r.video.float(v, "opacity", t) as f64 - want).abs() < 1e-4 && (r.video.float(v, "rotation", t) as f64 - want / 2.0).abs() < 1e-4
    );
    assert_eq!(r.video.float(v, "zoom", t), 1.0, "taken out of the result");
    assert!(!r.video.has_links() || r.video.is_off("zoom"));
    // motion is seen by motion blur
    let d = R.frame_dur();
    let m = 50.0 + 10.0 * (1.0 + d.secs()).sin();
    assert!((r.video.float(v, "opacity", t + d) as f64 - m).abs() < 1e-4);
    // a text that cannot be read is kept
    let mut w: Value = serde_json::from_str(&project_bytes(&q, None).unwrap()).unwrap();
    let clip = w["sequences"][s.to_string()]["video"][0]["clips"][0].as_object_mut().unwrap();
    clip["video"]["opacity"]["link"] = json!("@later:5.x + magic(3)");
    let z = project_from_str(&w.to_string(), None).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&project_bytes(&z, None).unwrap()).unwrap(), w);
    let seq = z.seq(s).unwrap();
    let (r, problems) = links::resolved(&z, seq, seq.clip(c).unwrap(), Time::SECOND).unwrap();
    assert!(problems[0].contains("unknown reference"), "{problems:?}");
    assert_eq!(r.video.float(v, "opacity", t), 80.0, "its own value");
}
#[test]
fn circles_are_refused_and_broken_links_stay_visible() {
    let (mut p, s, c) = world();
    let v = schemas::clip_video();
    let set = |p: &mut Project, k: &str, l: &str| p.clip_mut(s, c).unwrap().video.set_json(v, k, &json!({ "link": l }), None);
    p.clip_mut(s, c).unwrap().video.set_f(v, "rotation", 40.0).unwrap();
    set(&mut p, "opacity", "@clip.rotation").unwrap();
    sound(&p);
    set(&mut p, "rotation", "@this.opacity + 1").unwrap();
    let bad = validate(&p);
    assert!(bad.iter().any(|b| b.contains("circle") && b.contains("opacity") && b.contains("rotation")), "{bad:?}");
    // evaluating ends, with the own values
    let seq = p.seq(s).unwrap();
    let (r, problems) = links::resolved(&p, seq, seq.clip(c).unwrap(), Time::ZERO).unwrap();
    assert!(!problems.is_empty() && r.video.float(v, "opacity", Time::ZERO) > 0.0);
    // a file with a circle opens, one link shorter
    repair(&mut p);
    sound(&p);
    assert!(p.foreign.notes.iter().any(|n| n.contains("its link was removed")), "{:?}", p.foreign.notes);
    // through a composition
    let (mut p, s, c) = world();
    let (_, comp) = comp_of_clips(&mut p, s, &[c], "").unwrap();
    let m = p.comp(comp).unwrap().nodes[0].id;
    let g = add_comp_node(&mut p, comp, &NewNode { kind: "gain".into(), after: Some(m), ..Default::default() }).unwrap();
    let id = publish(&mut p, comp, g, "exposure", "").unwrap();
    let k = comp_kinds::kind("gain").unwrap().schema;
    mutate_comp(&mut p, comp, |_, c| c.find_mut(g).unwrap().params.set_json(k, "saturation", &json!({"link": "@this.exposure"}), None))
        .unwrap();
    let ps = p.comp(comp).unwrap().published_schema();
    p.clip_mut(s, c).unwrap().gen_params.set_json(ps, &id, &json!({"link": format!("@comp:{comp}/{g}.saturation")}), None).unwrap();
    assert!(validate(&p).iter().any(|b| b.contains("circle")), "{:?}", validate(&p));
    // missing objects are no error, but told
    let (mut p, s, c) = world();
    p.clip_mut(s, c).unwrap().video.set_json(v, "opacity", &json!({"link": "@clip:999999.opacity", "value": 30}), None).unwrap();
    sound(&p);
    let seq = p.seq(s).unwrap();
    let (r, problems) = links::resolved(&p, seq, seq.clip(c).unwrap(), Time::ZERO).unwrap();
    assert!(problems[0].contains("not there"), "{problems:?}");
    assert_eq!(r.video.float(v, "opacity", Time::ZERO), 30.0);
    // sound refuses them
    let e = p.clip_mut(s, c).unwrap().audio.set_json(schemas::clip_audio(), "volume", &json!({"link": "1"}), None).unwrap_err();
    assert!(e.to_string().contains("sound has no links"), "{e}");
}
#[test]
fn shared_references_cannot_explode() {
    let (mut p, s, c) = world();
    let v = schemas::clip_video();
    // a chain in which each looks at the next twice: 2^n without a memo
    let comp = new_comp(&mut p, "");
    let mut last = 0;
    let k = comp_kinds::kind("gain").unwrap().schema;
    for i in 0..28 {
        let n = add(&mut p, comp, "gain");
        let l = if i == 0 { "0.5".to_string() } else { format!("(@comp/{last}.exposure + @comp/{last}.exposure) / 2") };
        mutate_comp(&mut p, comp, |_, c| c.find_mut(n).unwrap().params.set_json(k, "exposure", &json!({ "link": l }), None)).unwrap();
        last = n;
    }
    p.clip_mut(s, c).unwrap().video.set_json(v, "opacity", &json!({"link": format!("@comp:{comp}/{last}.exposure * 100")}), None).unwrap();
    sound(&p);
    let seq = p.seq(s).unwrap();
    let t = std::time::Instant::now();
    let (r, problems) = links::resolved(&p, seq, seq.clip(c).unwrap(), Time::ZERO).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(r.video.float(v, "opacity", Time::ZERO), 50.0);
    assert!(t.elapsed().as_millis() < 500);
}
#[test]
fn copies_follow_their_own_parts() {
    let (mut p, s, c) = world();
    let f = p.new_id();
    p.clip_mut(s, c).unwrap().fx.push(Effect::new(f, "gaussian_blur"));
    p.clip_mut(s, c)
        .unwrap()
        .video
        .set_json(schemas::clip_video(), "opacity", &json!({"link": format!("@fx:{f}.radius + @clip:{c}.rotation")}), None)
        .unwrap();
    let load = copy_clips(&p, s, &[c]).unwrap();
    let new = paste_clips(&mut p, s, &load, Time::ZERO, PlaceMode::Append, 0).unwrap()[0];
    let n = p.seq(s).unwrap().clip(new).unwrap().clone();
    let want = format!("@fx:{}.radius + @clip:{new}.rotation", n.fx[0].id);
    assert_eq!(&*n.video.link("opacity").unwrap().text, want);
    sound(&p);
}
#[test]
fn the_clipboard_brings_compositions_along() {
    let (mut p, s, c) = world();
    let (_, comp) = comp_of_clips(&mut p, s, &[c], "Key").unwrap();
    let load = copy_clips(&p, s, &[c]).unwrap();
    // at home: the same one
    let here = paste_clips(&mut p, s, &load, Time::ZERO, PlaceMode::Append, 0).unwrap()[0];
    assert_eq!(p.seq(s).unwrap().clip(here).unwrap().comp, comp);
    assert_eq!(p.comp_users(comp).len(), 2);
    let u = unique_comp(&mut p, s, here, None).unwrap();
    assert_ne!(u, comp);
    assert_ne!(p.comp(u).unwrap().nodes[0].id, p.comp(comp).unwrap().nodes[0].id);
    sound(&p);
    // elsewhere: a copy with its media
    let mut q = Project { uuid: "0123456789abcdef0123456789abcdef".into(), ..Default::default() };
    let t = new_sequence(&mut q, "other", R, 1920, 1080, 1, 1).unwrap();
    let there = paste_clips(&mut q, t, &load, Time::ZERO, PlaceMode::Append, 0).unwrap()[0];
    sound(&q);
    let g = q.comp(q.seq(t).unwrap().clip(there).unwrap().comp).unwrap();
    let m = q.media_item(g.nodes[0].media).unwrap();
    assert_eq!(m.path, p.media_item(p.comp(comp).unwrap().nodes[0].media).unwrap().path);
    // nodes
    let load = copy_comp_nodes(&p, comp, &[p.comp(comp).unwrap().nodes[0].id]).unwrap();
    let v = paste_comp_nodes(&mut p, comp, 0, &load, None).unwrap();
    assert_eq!(v.len(), 1);
    sound(&p);
    assert!(delete_comp(&mut p, comp).unwrap_err().to_string().contains("used by"));
}
#[test]
fn random_edits_keep_every_composition_sound() {
    let n: usize =
        std::env::var("POUNCE_FUZZ_OPS").ok().and_then(|v| v.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 1500 } else { 20_000 });
    for seed in 1..=3u64 {
        let mut g = Rng(seed * 0x9e37_79b9);
        let (mut p, s, c) = world();
        let (_, comp) = comp_of_clips(&mut p, s, &[c], "").unwrap();
        let inner = new_sequence(&mut p, "inner", R, 1920, 1080, 1, 1).unwrap();
        let kinds = comp_kinds::all();
        let d = Document::new(p);
        let mut done = 0;
        for step in 0..n {
            let before = d.snapshot();
            let cp = before.comp(comp).unwrap().clone();
            let ids: Vec<Id> = cp.all_nodes().iter().map(|n| n.id).collect();
            let any = |g: &mut Rng| if ids.is_empty() || g.below(40) == 0 { 424_242 } else { g.pick(&ids) };
            let dice = if ids.len() > 60 && g.below(2) == 0 { 2 } else { g.below(17) };
            let some: Vec<Id> = (0..1 + g.below(4)).map(|_| any(&mut g)).collect();
            let (a, b, port) = (any(&mut g), any(&mut g), g.below(5));
            let kind = kinds[g.below(kinds.len())].clone();
            let r: Result<()> = d.edit("x", "", |p| match dice {
                0 | 1 => {
                    let wire =
                        p.comp(comp).unwrap().find(a).and_then(|n| n.inputs.iter().position(|i| *i != 0).map(|k| (n.inputs[k], a, k)));
                    let after = (g.below(3) == 0).then_some(b);
                    let wire = wire.filter(|_| g.below(3) == 0);
                    let seq = if g.below(6) == 0 { s } else { inner };
                    add_comp_node(p, comp, &NewNode { kind, after, wire, sequence: seq, media: 0, ..Default::default() }).map(|_| ())
                }
                2 => remove_comp_nodes(p, comp, &some),
                3..=6 => connect_comp_nodes(p, comp, if g.below(8) == 0 { 0 } else { a }, if g.below(10) == 0 { 0 } else { b }, port),
                7 => insert_on_wire(p, comp, a, b, port),
                8 => group_comp_nodes(p, comp, &some, "G").map(|_| ()),
                9 => ungroup_comp_nodes(p, comp, a).map(|_| ()),
                10 => {
                    let id =
                        cp.find(a).and_then(|n| n.schema()).and_then(|s| s.defs.get(g.below(s.defs.len().max(1)))).map_or("x", |d| d.id);
                    publish(p, comp, a, id, "").map(|_| ())
                }
                11 => {
                    let load = copy_comp_nodes(p, comp, &some)?;
                    let group =
                        cp.all_nodes().iter().filter(|n| n.inner.is_some()).map(|n| n.id).next().filter(|_| g.below(2) == 0).unwrap_or(0);
                    paste_comp_nodes(p, comp, group, &load, None).map(|_| ())
                }
                12 => {
                    let l = format!("@comp/{b}.{} + 1", ["opacity", "exposure", "center", "scale"][g.below(4)]);
                    let id = ["opacity", "exposure", "center", "scale"][g.below(4)];
                    mutate_comp(p, comp, |_, c| {
                        let n = c.find_mut(a).context("node")?;
                        let s = n.schema().context("schema")?;
                        n.params.set_json(s, id, &json!({ "link": l }), None)
                    })
                }
                13 => reset_comp(p, comp).and_then(|_| if g.below(8) == 0 { Ok(()) } else { bail!("only tried") }),
                14 | 15 => {
                    let take = cp.find(b).and_then(|n| n.info()).map(|k| k.data_ins().map(|x| x.0.id).collect::<Vec<_>>()).unwrap_or_default();
                    let param = if take.is_empty() { "x" } else { g.pick(&take) };
                    let out = ["value", "a", "point", "color", "switch", "nothing"][g.below(6)];
                    connect_comp_data(p, comp, if g.below(3) == 0 { a } else { cp.all_nodes().iter().find(|n| n.kind == "control").map_or(a, |n| n.id) }, out, b, param)
                }
                _ => unique_comp(p, s, c, None).map(|_| ()).and_then(|_| bail!("only tried")),
            });
            let now = d.snapshot();
            assert!(acyclic(now.comp(comp).unwrap()), "seed {seed} step {step} op {dice}: a circle");
            match r {
                Ok(_) => {
                    done += 1;
                    let bad = validate(&now);
                    assert!(bad.is_empty(), "seed {seed} step {step} op {dice}: {bad:?}");
                    if *now != *before {
                        d.undo();
                        assert!(*d.snapshot() == *before, "seed {seed} step {step}: undo");
                        d.redo();
                    }
                }
                Err(_) => assert!(
                    now.comps == before.comps && now.next_id == before.next_id,
                    "seed {seed} step {step} op {dice}: a failure changed something"
                ),
            }
            if step % 97 == 0 {
                let q = round_trip(&now);
                assert!(q.comps == now.comps, "seed {seed} step {step}");
            }
        }
        assert!(done * 4 > n, "seed {seed}: only {done} of {n} operations did something");
    }
}
#[test]
fn damaged_compositions_are_repaired() {
    let (mut p, s, c) = world();
    let (_, comp) = comp_of_clips(&mut p, s, &[c], "").unwrap();
    for k in ["merge", "transform", "mask.path", "shape", "group", "key.screen"] {
        add(&mut p, comp, k);
    }
    let text = project_bytes(&p, None).unwrap();
    let mut g = Rng(77);
    let mut opened = 0;
    for _ in 0..500 {
        let mut v: Value = serde_json::from_str(&text).unwrap();
        for _ in 0..1 + g.below(4) {
            let mut at = &mut v["comps"];
            loop {
                let n = match &*at {
                    Value::Object(o) => o.len(),
                    Value::Array(a) => a.len(),
                    _ => 0,
                };
                if n == 0 || g.below(5) == 0 {
                    break;
                }
                let k = g.below(n);
                at = match at {
                    Value::Object(o) => o.values_mut().nth(k).unwrap(),
                    Value::Array(a) => &mut a[k],
                    _ => unreachable!(),
                };
            }
            *at = [
                json!(0),
                json!(-1),
                json!(1e300),
                json!(null),
                json!([]),
                json!({}),
                json!("x"),
                json!(9007199254740993u64),
                json!(true),
                json!([[1, 2], 3]),
            ][g.below(10)]
            .clone();
        }
        if let Ok(q) = project_from_str(&v.to_string(), None) {
            opened += 1;
            assert_eq!(validate(&q), Vec::<String>::new());
            let again = project_from_str(&project_bytes(&q, None).unwrap(), None).unwrap();
            assert_eq!(again.comps, q.comps);
        }
    }
    assert!(opened > 100, "{opened}");
    // a wire in a circle and a double id
    let mut q = p.clone();
    {
        let g = Arc::make_mut(q.comps.get_mut(&comp).unwrap());
        let (a, b) = (g.nodes[1].id, g.nodes[2].id);
        g.node_mut(a).unwrap().inputs = vec![b];
        g.node_mut(b).unwrap().inputs = vec![a];
        g.nodes[4].id = a;
        g.output = 99_999;
    }
    assert!(!validate(&q).is_empty());
    repair(&mut q);
    sound(&q);
    assert_eq!(q.comp(comp).unwrap().nodes.len(), 7);
}
#[test]
fn ports_match_the_kinds() {
    // every kind can be fed at each of its ports
    for id in comp_kinds::all() {
        let k = comp_kinds::kind(&id).unwrap();
        let mut p = Project::default();
        let c = new_comp(&mut p, "");
        let (i, m, o, n) = (add(&mut p, c, "color"), add(&mut p, c, "mask.rect"), add(&mut p, c, "shape.rect"), add(&mut p, c, &id));
        let e = add(&mut p, c, "particle.emitter");
        let (sc, mt) = (add(&mut p, c, "3d.shape"), add(&mut p, c, "mat.pbr"));
        let dp = add(&mut p, c, "deep.read");
        for (at, d) in k.ports.iter().enumerate() {
            let from = match d.ty {
                PortType::Deep => dp,
                PortType::Mask => m,
                PortType::Shape => o,
                PortType::Particles => e,
                PortType::Scene => sc,
                PortType::Material => mt,
                _ => i,
            };
            connect_comp_nodes(&mut p, c, from, n, at).unwrap_or_else(|e| panic!("{id}.{}: {e}", d.id));
            // and what does not fit is refused with the way out
            match d.ty {
                PortType::Image => {
                    for (bad, word) in [(m, "Set Alpha"), (o, "Draw Shape"), (e, "Draw Particles"), (sc, "Draw Scene"), (mt, "a material goes to a thing"), (dp, "Deep to Image")] {
                        let e = connect_comp_nodes(&mut p, c, bad, n, at).unwrap_err().to_string();
                        assert!(e.contains(word), "{id}.{}: {e}", d.id)
                    }
                }
                PortType::Particles => {
                    for bad in [i, m, o] {
                        let e = connect_comp_nodes(&mut p, c, bad, n, at).unwrap_err().to_string();
                        assert!(e.contains("only particle nodes"), "{id}.{}: {e}", d.id)
                    }
                }
                PortType::Scene => {
                    for (bad, word) in [(i, "Image Plane"), (m, "only nodes of space"), (mt, "only nodes of space"), (e, "only nodes of space")] {
                        let e = connect_comp_nodes(&mut p, c, bad, n, at).unwrap_err().to_string();
                        assert!(e.contains(word), "{id}.{}: {e}", d.id)
                    }
                }
                PortType::Material => {
                    for (bad, word) in [(i, "put a material between"), (o, "only material nodes"), (sc, "only material nodes")] {
                        let e = connect_comp_nodes(&mut p, c, bad, n, at).unwrap_err().to_string();
                        assert!(e.contains(word), "{id}.{}: {e}", d.id)
                    }
                }
                PortType::Shape => {
                    for bad in [i, m] {
                        let e = connect_comp_nodes(&mut p, c, bad, n, at).unwrap_err().to_string();
                        assert!(e.contains("only shape nodes"), "{id}.{}: {e}", d.id)
                    }
                }
                PortType::Deep => {
                    for bad in [i, m, o, sc] {
                        let e = connect_comp_nodes(&mut p, c, bad, n, at).unwrap_err().to_string();
                        assert!(e.contains("only deep nodes"), "{id}.{}: {e}", d.id)
                    }
                }
                _ => connect_comp_nodes(&mut p, c, o, n, at).unwrap(),
            }
        }
        sound(&p);
    }
}
/// One number of a size in two directions is both, wherever it is written: also under a published name, in keys, with a unit, from a link.
#[test]
fn a_plain_number_is_both_directions() {
    let (mut p, s, c) = world();
    let (_, g) = comp_of_clips(&mut p, s, &[c], "").unwrap();
    let n = add(&mut p, g, "transform");
    let id = publish(&mut p, g, n, "scale", "Enlargement").unwrap();
    assert_eq!(id, "enlargement");
    let k = comp_kinds::kind("transform").unwrap().schema;
    let own = p.comp(g).unwrap().published_schema();
    for (s, id) in [(k, "scale"), (own, "enlargement"), (schemas::clip_video(), "zoom"), (comp_kinds::kind("merge").unwrap().schema, "scale")] {
        let get = |v: serde_json::Value| {
            let mut x = ParamSet::default();
            x.set_json(s, id, &v, None).unwrap();
            let v = x.value(s, id, Time::SECOND);
            [v[0], v[1]]
        };
        assert_eq!(get(serde_json::json!(2)), [2.0, 2.0], "{id}");
        assert_eq!(get(serde_json::json!([2, 3])), [2.0, 3.0], "{id}");
        assert_eq!(get(serde_json::json!("150 %")), [1.5, 1.5], "{id}");
        assert_eq!(get(serde_json::json!({"keys": [{"t": 0, "v": 1}, {"t": 2, "v": 3}]})), [2.0, 2.0], "{id}");
    }
    // a pair that is no size keeps its other half
    let mut x = ParamSet::default();
    x.set_json(k, "center", &serde_json::json!(0.25), None).unwrap();
    assert_eq!(x.value(k, "center", Time::ZERO)[..2], [0.25, 0.5]);
    // a link that makes one number
    mutate_comp(&mut p, g, |_, c| c.find_mut(n).unwrap().params.set_link(k, "scale", "1.25 * 2")).unwrap();
    let seq = p.seq(s).unwrap();
    let clip = seq.clip(c).unwrap();
    let e = links::Eval::of_comp(&p, seq, links::User::new(&p, clip, None, g, Time::ZERO));
    match e.value(links::Owner::Comp(g, n), "scale", Time::ZERO) {
        Ok(expr::Val::Num(v, 2)) => assert_eq!(v[..2], [2.5, 2.5]),
        x => panic!("{x:?}"),
    }
    // and the clip by the published name
    p.clip_mut(s, c).unwrap().gen_params.set_link(own, "enlargement", "3").unwrap();
    assert_eq!(validate(&p), Vec::<String>::new());
    let seq = p.seq(s).unwrap();
    let (r, problems) = links::resolved(&p, seq, seq.clip(c).unwrap(), Time::ZERO).unwrap();
    assert_eq!((r.gen_params.value(own, "enlargement", Time::ZERO)[..2].to_vec(), problems), (vec![3.0, 3.0], vec![]));
}
/// Free curves and paths in a file: every number comes back, nothing is foreign, and a number that was lost does not take the handles along.
#[test]
fn free_curves_are_files_too() {
    let (mut p, s, c) = world();
    let key = |t: f64, i: Interp, off: bool| Keyframe {
        interp: i,
        off,
        ease: [0.25, 0.5, 0.75, 1.0],
        h: [[1.5, -2.25, 0.0, 0.0], [0.125, 40.0, 0.0, 0.0]],
        ..Keyframe::vec(Time::from_secs(t), [t as f32, 2.0, 0.0, 0.0])
    };
    let keys = vec![key(0.0, Interp::Spline, false), key(1.0, Interp::Path, true), key(2.0, Interp::Path, false), key(3.0, Interp::Spline, true), key(4.0, Interp::Bezier, false)];
    p.clip_mut(s, c).unwrap().video.set_keys(schemas::clip_video(), "position", keys).unwrap();
    let have = p.seq(s).unwrap().clip(c).unwrap().video.keys("position").unwrap().to_vec();
    assert_eq!(have[..4].iter().map(|k| (k.interp, k.off, k.h[1][1])).collect::<Vec<_>>(), [(Interp::Spline, false, 40.0), (Interp::Path, true, 40.0), (Interp::Path, false, 40.0), (Interp::Spline, true, 40.0)]);
    let q = round_trip(&p);
    assert_eq!(**q.seq(s).unwrap().clip(c).unwrap().video.keys("position").unwrap(), have);
    assert!(q.foreign.is_empty(), "nothing in it is unknown");
    // with something damaged elsewhere the file is read the careful way: the keys are the same
    let mut f: serde_json::Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    f["color"]["paper_white"] = serde_json::Value::Null;
    let d = project_from_str(&f.to_string(), None).unwrap();
    assert_eq!(**d.seq(s).unwrap().clip(c).unwrap().video.keys("position").unwrap(), have);
    // a handle that cannot be read is said, not lost in silence
    let mut f: serde_json::Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    let k = within(&mut f, "position").unwrap();
    assert_eq!((k["k"][0][2].as_str(), k["k"][0][4].as_str(), k["k"][1][4].as_str()), (Some("spline"), Some("on"), Some("off")));
    k["k"][0][4] = "soft".into();
    let d = project_from_str(&f.to_string(), None).unwrap();
    assert!(!d.foreign.is_empty());
}
/// The first value of this name anywhere in a file.
fn within<'a>(v: &'a mut serde_json::Value, key: &str) -> Option<&'a mut serde_json::Value> {
    match v {
        serde_json::Value::Object(o) => {
            if o.contains_key(key) {
                return o.get_mut(key);
            }
            o.values_mut().find_map(|x| within(x, key))
        }
        serde_json::Value::Array(a) => a.iter_mut().find_map(|x| within(x, key)),
        _ => None,
    }
}
#[test]
fn values_go_back_with_their_links() {
    let (mut p, s, c) = world();
    let v = &mut p.clip_mut(s, c).unwrap().video;
    v.set_link(schemas::clip_video(), "opacity", "50").unwrap();
    assert!(v.has_links() && !v.is_default("opacity") && !v.is_empty());
    v.reset("opacity");
    assert!(!v.has_links() && v.is_default("opacity") && v.is_empty());
}
/// The numbers that place the masks of an effect are parameters in every way a file is read.
#[test]
fn masks_of_effects_are_files_too() {
    let (mut p, s, c) = world();
    let (id, m) = (p.new_id(), p.new_id());
    let mut e = Effect::new(id, "gaussian_blur");
    e.masks.push(Arc::new(vector::VShape::new(m, vector::ellipse([0.5, 0.5], [0.2, 0.3]))));
    e.mask_params.set(schemas::window(), "track_pos", [0.1, 0.2, 0.0, 0.0], None).unwrap();
    p.clip_mut(s, c).unwrap().fx.push(e.clone());
    assert_eq!(round_trip(&p).seq(s).unwrap().clip(c).unwrap().fx[0], e);
    // a number that was not finite when it was saved: the default, and the file is not lost
    let mut f: serde_json::Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    *within(&mut f, "track_pos").unwrap() = serde_json::Value::Null;
    let d = project_from_str(&f.to_string(), None).unwrap();
    let x = &d.seq(s).unwrap().clip(c).unwrap().fx[0];
    assert!(x.mask_params.is_empty() && x.masks.len() == 1, "{:?}", x.mask_params);
    // and it is said
    assert!(d.foreign.notes.len() == 1 && d.foreign.notes[0].contains("track_pos"), "{:?}", d.foreign.notes);
}
#[test]
fn templates_keep_their_ends() {
    let g = Comp { duration: Time::SECOND * 10, intro: Time::SECOND * 2, outro: Time::SECOND, ..Default::default() };
    let at = |u: f64, dur: f64| {
        let (t, k) = g.fitted(Time::from_secs(u), Time::from_secs(dur));
        ((t.secs() * 1e6).round() / 1e6, (k * 1e6).round() / 1e6)
    };
    // twice the middle: 7 s in 14
    assert_eq!([at(0.0, 17.0), at(1.5, 17.0), at(2.0, 17.0), at(9.0, 17.0), at(16.0, 17.0), at(16.5, 17.0), at(17.0, 17.0)], [(0.0, 1.0), (1.5, 1.0), (2.0, 0.5), (5.5, 0.5), (9.0, 0.5), (9.5, 1.0), (10.0, 1.0)]);
    // its own length is itself
    assert!((0..=20).all(|i| at(i as f64 * 0.5, 10.0).0 == i as f64 * 0.5));
    // no room for both: cut in proportion
    assert_eq!([at(0.5, 1.5), at(0.99, 1.5), at(1.0, 1.5), at(1.5, 1.5)], [(0.5, 1.0), (0.99, 1.0), (9.5, 1.0), (10.0, 1.0)]);
}
/// Handles of a smoothed path are a third of the way to the neighbour, in the direction of both.
#[test]
fn smooth_paths_have_handles_of_a_third() {
    let k = |t: f64, x: f32, y: f32| Keyframe::vec(Time::from_secs(t), [x, y, 0.0, 0.0]);
    let mut v = vec![k(0.0, 0.0, 0.0), k(1.0, 30.0, 0.0), k(5.0, 30.0, 60.0)];
    curves::smooth(&mut v, |_| true, true);
    let l = (30.0f32 * 30.0 + 60.0 * 60.0).sqrt();
    let near = |a: [f32; 4], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
    assert!(near(v[0].h[0], [10.0, 0.0]) && near(v[0].h[1], [-10.0 * 30.0 / l, -10.0 * 60.0 / l]), "{:?}", v[0].h);
    assert!(near(v[1].h[0], [20.0 * 30.0 / l, 20.0 * 60.0 / l]) && near(v[1].h[1], [0.0, -20.0]), "{:?}", v[1].h);
    assert!(v[..2].iter().all(|k| k.interp == Interp::Path));
}
#[test]
fn numbers_become_text_with_and_without_groups() {
    let (p, s, c) = world();
    let seq = p.seq(s).unwrap();
    let show = |e: &str| -> String {
        let mut q = p.clone();
        let id = add_title(&mut q, s, e);
        let seq = q.seq(s).unwrap();
        match links::Eval::new(&q, seq).value(links::Owner::Own(id), "text", Time::ZERO) {
            Ok(expr::Val::Text(t)) => t,
            x => panic!("{e}: {x:?}"),
        }
    };
    for (e, want) in [("text(1234567, 0, 1)", "1,234,567"), ("text(1234567.891, 2, 1)", "1,234,567.89"), ("text(-1234, 0, 1)", "-1,234"), ("text(999, 0, 1)", "999"), ("text(1234.5, 1)", "1234.5"), ("\"a\" & text(2, 0)", "a2")] {
        assert_eq!(show(e), want, "{e}");
    }
    assert!(seq.clip(c).is_some());
}
fn add_title(p: &mut Project, s: Id, link: &str) -> Id {
    let spec = SourceSpec { kind: ClipKind::Title, generator: "basic".into(), src_in: Some(Time::ZERO), src_out: Some(Time::SECOND), ..Default::default() };
    let id = place(p, s, &spec, PlaceMode::PlaceOnTop, Time::ZERO, None, None, None).unwrap().video[0];
    p.clip_mut(s, id).unwrap().gen_params.set_link(schemas::title(), "text", link).unwrap();
    id
}

/// No wire and no data wire leads back to where it came from: seen by this walk alone, in every group.
fn acyclic(c: &Comp) -> bool {
    fn walk(c: &Comp, at: Id, open: &mut Vec<Id>, done: &mut std::collections::HashSet<Id>) -> bool {
        if open.contains(&at) {
            return false;
        }
        let Some(n) = c.node(at).filter(|_| !done.contains(&at)) else { return true };
        open.push(at);
        let ok = n.inputs.iter().filter(|i| **i != 0).all(|i| walk(c, *i, open, done));
        open.pop();
        done.insert(at);
        ok
    }
    fn data(c: &Comp, at: (Id, String), open: &mut Vec<(Id, String)>) -> bool {
        if open.contains(&at) {
            return false;
        }
        let Some((from, out)) = c.find(at.0).and_then(|n| data_wire(c, n, &at.1)) else { return true };
        open.push(at);
        let ok = data(c, (from, out), open);
        open.pop();
        ok
    }
    let mut done = std::collections::HashSet::new();
    c.nodes.iter().all(|n| walk(c, n.id, &mut vec![], &mut done) && n.inner.as_ref().is_none_or(|g| acyclic(g))) && c.all_nodes().iter().all(|n| n.params.links().all(|(p, _)| data(c, (n.id, p.to_string()), &mut vec![])))
}
/// Values flow over wires that have a type, from controls to parameters; a circle of them is refused, and so is what does not fit.
#[test]
fn data_wires_are_typed() {
    let (mut p, s, clip) = world();
    let (_, c) = comp_of_clips(&mut p, s, &[clip], "").unwrap();
    let load = p.comp(c).unwrap().nodes[0].id;
    let k = add(&mut p, c, "control");
    let t = add(&mut p, c, "transform");
    let m = add(&mut p, c, "merge");
    let i = add(&mut p, c, "color");
    let set = |p: &mut Project, n: Id, id: &str, v: serde_json::Value| mutate_comp(p, c, |_, c| { let n = c.find_mut(n).unwrap(); let s = n.schema().unwrap(); n.params.set_json(s, id, &v, None) }).unwrap();
    set(&mut p, k, "value", json!(30));
    set(&mut p, k, "a", json!(0.5));
    set(&mut p, k, "point", json!([0.25, 0.75]));
    set(&mut p, k, "color", json!([0.5, 0.25, 1.0, 1.0]));
    set(&mut p, k, "switch", json!(true));
    // what fits: a number, a point, a colour, a switch; a number for both directions
    for (out, to, param) in [("value", t, "rotation"), ("point", t, "center"), ("switch", t, "flip_h"), ("a", t, "scale"), ("color", i, "color"), ("value", m, "opacity"), ("switch", m, "gain")] {
        connect_comp_data(&mut p, c, k, out, to, param).unwrap_or_else(|e| panic!("{out} to {param}: {e}"));
        let g = p.comp(c).unwrap();
        assert_eq!(data_wire(g, g.find(to).unwrap(), param), Some((k, out.to_string())));
    }
    sound(&p);
    // what comes out at the other end
    let project = p.clone();
    let seq = project.seq(s).unwrap();
    let at = seq.clip(clip).unwrap().clone();
    let at = std::sync::Arc::new(at);
    let user = links::User::new(&project, &at, None, c, at.start);
    let e = links::Eval::of_comp(&project, seq, user);
    let got = |n: Id, id: &str| {
        let n = project.comp(c).unwrap().find(n).unwrap();
        let set = e.node(c, n, Time::ZERO, Time::SECOND / 25).expect("values");
        set.value(n.schema().unwrap(), id, Time::ZERO)
    };
    assert_eq!((got(t, "rotation")[0], got(t, "center")[..2].to_vec(), got(t, "flip_h")[0], got(t, "scale")[..2].to_vec()), (30.0, vec![0.25, 0.75], 1.0, vec![0.5, 0.5]));
    assert_eq!((got(i, "color"), got(m, "opacity")[0], got(m, "gain")[0]), ([0.5, 0.25, 1.0, 1.0], 30.0, 1.0));
    // what does not fit is refused with what it is and what it takes
    let before = p.clone();
    for (from, out, to, param, why) in [
        (k, "value", i, "color", "takes a colour"),
        (k, "color", t, "center", "takes a point"),
        (k, "point", t, "rotation", "takes a number"),
        (k, "value", t, "flip_h", "takes a switch"),
        (k, "color", m, "opacity", "takes a number"),
        (k, "value", m, "operator", "choice or a text"),
        (k, "value", t, "nothing", "no parameter"),
        (k, "nothing", t, "rotation", "gives no"),
        (t, "rotation", m, "opacity", "begins at a Control"),
        (load, "start", t, "rotation", "begins at a Control"),
        (424_242, "value", t, "rotation", "no node"),
        (k, "value", 424_242, "rotation", "no node"),
    ] {
        let e = connect_comp_data(&mut p, c, from, out, to, param).unwrap_err().to_string();
        assert!(e.contains(why), "{out} to {param}: {e}");
        assert_eq!(p, before);
    }
    // circles: of a control with itself, of two
    let l = add(&mut p, c, "control");
    connect_comp_data(&mut p, c, k, "value", l, "a").unwrap();
    for (from, out, to, param) in [(l, "a", k, "value"), (k, "value", k, "value")] {
        let e = connect_comp_data(&mut p, c, from, out, to, param).unwrap_err().to_string();
        assert!(e.contains("circle") || e.contains("itself"), "{e}");
    }
    assert!(acyclic(p.comp(c).unwrap()));
    // kinds say which ports there are
    let k = comp_kinds::kind("control").unwrap();
    assert_eq!(k.data_outs().map(|x| (x.0.id, x.1.word())).collect::<Vec<_>>(), [("value", "number"), ("a", "number"), ("b", "number"), ("c", "number"), ("point", "point"), ("color", "colour"), ("color_b", "colour"), ("switch", "switch")]);
    assert!(comp_kinds::kind("gain").unwrap().data_outs().next().is_none());
    assert_eq!([PortType::Image, PortType::Mask, PortType::Data].map(|t| t.word()), ["image", "mask", "data"]);
    // a file keeps them
    assert_eq!(round_trip(&p).comps, p.comps);
}
/// Reset makes a composition what it was made as, whatever was done to it since, also in a copy of its own; one step back undoes it.
#[test]
fn reset_is_the_graph_as_it_was_made() {
    let spoil = |p: &mut Project, c: Id| {
        let g = p.comp(c).unwrap().clone();
        let a = add(p, c, "gain");
        let m = add(p, c, "merge");
        connect_comp_nodes(p, c, g.output, a, 0).unwrap();
        connect_comp_nodes(p, c, a, m, 0).unwrap();
        connect_comp_nodes(p, c, m, 0, 0).unwrap();
        publish(p, c, a, "exposure", "Light").unwrap();
        // and what it was made of is gone
        remove_comp_nodes(p, c, &g.nodes.iter().map(|n| n.id).collect::<Vec<_>>()).unwrap();
        assert_ne!(p.comp(c).unwrap().nodes, g.nodes);
    };
    let wires = |c: &Comp| -> Vec<(String, Id, Id, Vec<usize>)> {
        let at = |id: Id| c.nodes.iter().position(|n| n.id == id).map_or(0, |i| i + 1);
        c.nodes.iter().map(|n| (n.kind.clone(), n.media, n.sequence, n.inputs.iter().map(|i| at(*i)).collect())).collect()
    };
    // one clip; several tracks; a title
    for case in 0..3 {
        let (mut p, s, clip) = world();
        let clips = match case {
            0 => vec![clip],
            1 => {
                let up = add_track(&mut p, s, TrackKind::Video, None, "").unwrap();
                let m = p.seq(s).unwrap().clip(clip).unwrap().media;
                let d = place(&mut p, s, &SourceSpec { media: m, want_audio: false, ..Default::default() }, PlaceMode::Overwrite, Time::ZERO, Some(up), None, None).unwrap().video[0];
                vec![clip, d]
            }
            _ => vec![add_title(&mut p, s, "1")],
        };
        let (user, c) = comp_of_clips(&mut p, s, &clips, "").unwrap();
        let made = p.comp(c).unwrap().clone();
        assert_eq!(made.made.as_ref().map(|m| m.to_vec()), Some(made.nodes.clone()), "case {case}");
        spoil(&mut p, c);
        sound(&p);
        // what it shows again is still needed
        assert_eq!(p.comp(c).unwrap().sources(), made.sources(), "case {case}");
        // a copy of its own, and a file, know it too
        let mut own = p.clone();
        let copy = unique_comp(&mut own, s, user, None).unwrap();
        reset_comp(&mut own, copy).unwrap();
        sound(&own);
        let g = own.comp(copy).unwrap();
        assert_eq!((wires(g), g.nodes.iter().position(|n| n.id == g.output)), (wires(&made), made.nodes.iter().position(|n| n.id == made.output)), "case {case}");
        assert!(g.nodes.iter().all(|n| made.node(n.id).is_none()), "ids of its own");
        let mut q = round_trip(&p);
        let before = q.clone();
        reset_comp(&mut q, c).unwrap();
        sound(&q);
        let g = q.comp(c).unwrap();
        assert_eq!((&g.nodes, g.output, g.published.len()), (&made.nodes, made.output, 0), "case {case}");
        // once more changes nothing; undo brings the work back
        let d = Document::new(before.clone());
        d.edit("Reset", "", |p| reset_comp(p, c)).unwrap();
        assert_ne!(d.snapshot().comps, before.comps);
        d.undo();
        assert_eq!(d.snapshot().comps, before.comps);
    }
    // one that was made empty is empty, an effect is its input
    let (mut p, _, _) = world();
    let c = new_comp(&mut p, "");
    let n = add(&mut p, c, "color");
    connect_comp_nodes(&mut p, c, n, 0, 0).unwrap();
    reset_comp(&mut p, c).unwrap();
    assert_eq!((p.comp(c).unwrap().nodes.len(), p.comp(c).unwrap().output), (0, 0));
    let i = add(&mut p, c, "input");
    let g = add_comp_node(&mut p, c, &NewNode { kind: "gain".into(), after: Some(i), ..Default::default() }).unwrap();
    connect_comp_nodes(&mut p, c, g, 0, 0).unwrap();
    reset_comp(&mut p, c).unwrap();
    assert_eq!((p.comp(c).unwrap().nodes.iter().map(|n| n.kind.as_str()).collect::<Vec<_>>(), p.comp(c).unwrap().output), (vec!["input"], i));
    // of an earlier version's nothing is known: nothing is thrown away
    let (mut p, s, clip) = world();
    let (_, c) = comp_of_clips(&mut p, s, &[clip], "").unwrap();
    mutate_comp(&mut p, c, |_, c| {
        c.made = None;
        Ok(())
    })
    .unwrap();
    let before = p.clone();
    assert!(reset_comp(&mut p, c).unwrap_err().to_string().contains("not known"));
    assert_eq!(p, before);
}
/// The curve of a B-spline is the sum of its points by the basis functions of Cox and de Boor, whichever way it is written down.
#[test]
fn b_splines_are_their_basis() {
    // N(i, 4) over the knots 0, 1, 2, ...
    fn basis(i: i64, k: i64, t: f64) -> f64 {
        if k == 1 {
            return (i as f64 <= t && t < (i + 1) as f64) as u8 as f64;
        }
        let (a, b) = ((t - i as f64) / (k - 1) as f64, ((i + k) as f64 - t) / (k - 1) as f64);
        a * basis(i, k - 1, t) + b * basis(i + 1, k - 1, t)
    }
    let mut g = Rng(77);
    for n in [3usize, 4, 7, 12] {
        let pts: Vec<pn_model::vector::VPoint> = (0..n).map(|_| pn_model::vector::VPoint { feather: [g.below(50) as f32, g.below(50) as f32], ..pn_model::vector::VPoint::corner(g.below(1000) as f32 / 1000.0, g.below(1000) as f32 / 1000.0) }).collect();
        for open in [false, true] {
            let b = pn_model::vector::b_spline(&pts, open);
            assert_eq!(b.len(), n);
            let at = |i: i64| -> [f64; 2] {
                let p = |i: i64| pts[i as usize].p.map(f64::from);
                let m = n as i64;
                if !open {
                    p(i.rem_euclid(m))
                } else if i < 0 {
                    [0, 1].map(|c| 2.0 * p(0)[c] - p(1)[c])
                } else if i >= m {
                    [0, 1].map(|c| 2.0 * p(m - 1)[c] - p(m - 2)[c])
                } else {
                    p(i)
                }
            };
            for s in 0..if open { n - 1 } else { n } {
                for k in 0..=8 {
                    let u = k as f64 / 8.0;
                    let (a, z) = (&b[s], &b[(s + 1) % n]);
                    let got = pn_model::vector::cubic(a.p.map(f64::from), a.h_out.map(f64::from), z.h_in.map(f64::from), z.p.map(f64::from), u);
                    // the piece s is made by the points s - 1 to s + 2; its basis functions over t = 3 + u
                    let t = 3.0 + u.min(1.0 - 1e-12);
                    let want = [0, 1].map(|c| (0..4).map(|j| basis(j, 4, t) * at(s as i64 - 1 + j)[c]).sum::<f64>());
                    assert!((got[0] - want[0]).hypot(got[1] - want[1]) < 1e-6, "{n} {open} {s} {u}: {got:?} {want:?}");
                }
            }
            if open {
                let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;
                assert!(near(b[0].p, pts[0].p) && near(b[n - 1].p, pts[n - 1].p), "it begins and ends at its ends");
            }
        }
    }
}
/// What a composition was made of cannot keep a file from being opened: where it cannot be read it is forgotten, and that is said once.
#[test]
fn damage_in_what_it_was_made_of_is_said() {
    let (mut p, s, c) = world();
    let (_, comp) = comp_of_clips(&mut p, s, &[c], "").unwrap();
    let text = project_bytes(&p, None).unwrap();
    for bad in [json!(0), json!(-1), json!(1e300), json!({}), json!("x"), json!(true), json!([[1, 2], 3]), json!([{"id": -1}]), json!([{"inputs": 3}])] {
        let mut v: Value = serde_json::from_str(&text).unwrap();
        v["comps"][comp.to_string()]["made"] = bad.clone();
        let mut q = project_from_str(&v.to_string(), None).unwrap_or_else(|e| panic!("{bad}: {e:#}"));
        assert_eq!(q.foreign.repairs().len(), 1, "{bad}: {:?}", q.foreign.notes);
        assert!(q.foreign.notes[0].contains("cannot be reset"), "{bad}: {:?}", q.foreign.notes);
        assert_eq!((q.comps[&comp].made.is_none(), &q.comps[&comp].nodes), (true, &p.comps[&comp].nodes), "{bad}");
        assert!(reset_comp(&mut q, comp).is_err());
    }
    // a graph that cannot be is not made again
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["comps"][comp.to_string()]["made"][0]["inputs"] = json!([424_242]);
    let mut q = project_from_str(&v.to_string(), None).unwrap();
    let before = q.clone();
    assert!(reset_comp(&mut q, comp).is_err());
    assert_eq!(q, before);
}

/// Instances are set alike whichever of them is set; one that goes takes nothing along; versions hold what was set; notes stand in their graph.
#[test]
fn instances_versions_and_notes() {
    let mut p = Project::default();
    let c = new_comp(&mut p, "");
    let a = add(&mut p, c, "gain");
    let b = instance_comp_node(&mut p, c, a, None).unwrap();
    let d = instance_comp_node(&mut p, c, b, None).unwrap();
    let other = add(&mut p, c, "gain");
    let k = comp_kinds::kind("gain").unwrap().schema;
    let set = |p: &mut Project, n: Id, v: f32| mutate_comp(p, c, |_, g| g.find_mut(n).unwrap().params.set_f(k, "exposure", v)).unwrap();
    let get = |p: &Project, n: Id| p.comp(c).unwrap().find(n).unwrap().params.float(k, "exposure", Time::ZERO);
    for (n, v) in [(a, 1.0), (b, 2.0), (d, 3.0)] {
        set(&mut p, n, v);
        assert_eq!([a, b, d].map(|n| get(&p, n)), [v; 3], "set at {n}");
        assert_eq!(get(&p, other), 0.0);
    }
    // wires, places, names are of each
    mutate_comp(&mut p, c, |_, g| {
        g.find_mut(b).unwrap().label = "mine".into();
        g.find_mut(b).unwrap().connect(0, other);
        Ok(())
    })
    .unwrap();
    let n = |p: &Project, id| p.comp(c).unwrap().find(id).cloned();
    assert_eq!((n(&p, a).unwrap().label, n(&p, a).unwrap().inputs), (String::new(), vec![]));
    // the node itself goes: the others are instances of each other
    remove_comp_nodes(&mut p, c, &[a]).unwrap();
    sound(&p);
    set(&mut p, d, 4.0);
    assert_eq!((get(&p, b), get(&p, d)), (4.0, 4.0));
    let load = copy_comp_nodes(&p, c, &[d]).unwrap();
    let e = paste_comp_nodes(&mut p, c, 0, &load, None).unwrap()[0];
    set(&mut p, b, 5.0);
    assert_eq!((get(&p, d), get(&p, e)), (5.0, 5.0), "a copy of an instance is one");
    let c2 = new_comp(&mut p, "");
    let away = paste_comp_nodes(&mut p, c2, 0, &load, None).unwrap()[0];
    assert_eq!(p.comp(c2).unwrap().find(away).unwrap().instance, 0);
    free_instances(&mut p, c, &[e]).unwrap();
    set(&mut p, e, 6.0);
    assert_eq!((get(&p, b), get(&p, d), get(&p, e)), (5.0, 5.0, 6.0));
    assert!(free_instances(&mut p, c, &[e]).is_err() && instance_comp_node(&mut p, c, 9999, None).is_err());
    // versions
    assert_eq!(add_node_version(&mut p, c, e, "warm").unwrap(), 2);
    set(&mut p, e, 7.0);
    assert_eq!(add_node_version(&mut p, c, e, "").unwrap(), 3);
    set(&mut p, e, 8.0);
    for (v, want) in [(1, 6.0), (3, 8.0), (2, 7.0)] {
        choose_node_version(&mut p, c, e, v).unwrap();
        assert_eq!((get(&p, e), n(&p, e).unwrap().version), (want, v - 1));
    }
    assert!(choose_node_version(&mut p, c, e, 4).is_err() && choose_node_version(&mut p, c, e, 0).is_err());
    // the one that counts goes: the one before it counts; the last one is the node
    remove_node_version(&mut p, c, e, 2).unwrap();
    assert_eq!((get(&p, e), n(&p, e).unwrap().versions.len()), (6.0, 2));
    remove_node_version(&mut p, c, e, 2).unwrap();
    assert_eq!((get(&p, e), n(&p, e).unwrap().versions.len(), n(&p, e).unwrap().version), (6.0, 0, 0));
    assert!(remove_node_version(&mut p, c, e, 1).is_err());
    // instances and versions: another version of one is that of all
    add_node_version(&mut p, c, b, "").unwrap();
    set(&mut p, b, 1.5);
    choose_node_version(&mut p, c, b, 1).unwrap();
    assert_eq!((get(&p, b), get(&p, d)), (5.0, 5.0));
    // notes
    let m = GraphNote { kind: GraphNoteKind::Note, text: "look here".into(), rect: [10.0, 20.0, 200.0, 80.0], ..Default::default() };
    let id = set_mark(&mut p, c, 0, &m).unwrap();
    set_mark(&mut p, c, 0, &GraphNote { id, text: "done".into(), ..m.clone() }).unwrap();
    assert_eq!(p.comp(c).unwrap().marks, vec![GraphNote { id, text: "done".into(), ..m.clone() }]);
    assert!(set_mark(&mut p, c, 0, &GraphNote { rect: [0.0, 0.0, 0.0, 10.0], ..m.clone() }).is_err());
    assert!(set_mark(&mut p, c, 0, &GraphNote { id: 4711, ..m.clone() }).is_err() && remove_marks(&mut p, c, 0, &[4711]).is_err());
    let text = project_bytes(&p, None).unwrap();
    let back = project_from_str(&text, None).unwrap();
    assert_eq!(back.comp(c), p.comp(c));
    remove_marks(&mut p, c, 0, &[id]).unwrap();
    assert!(p.comp(c).unwrap().marks.is_empty());
    sound(&p);
}
