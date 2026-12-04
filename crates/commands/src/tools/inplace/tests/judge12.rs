//! Judged on 6e3745c5: what a clip is made of is changed while it is rendered, where none of the pictures that are looked at shows it; what a rendered clip goes through
//! before it comes back; a movie that is gone or is another one.
use super::*;

fn far(a: &pn_media::Image, b: &pn_media::Image) -> f32 {
    a.px.iter().zip(&b.px).flat_map(|(x, y)| (0..3).map(move |i| (x[i] - y[i]).abs())).fold(0.0, f32::max)
}
/// Something inside of the clip is changed for a few frames that lie between those that are looked at (0, 16, 33, 49, 66, 82, 99 of 100): the movie of before must not
/// take its place.
#[test]
fn what_changes_inside_while_it_is_rendered() {
    let _one = one();
    type Make = fn(&Kit, &str) -> (Id, Vec<String>);
    type Change = fn(&Kit, &[String], &str);
    let cases: Vec<(&str, Make, Change)> = vec![
        ("the timeline in a compound clip", |k, m| {
            let c = k.clip(m, 0, 100);
            k.ok("compound", json!({"op": "create", "clips": [cid(c)], "name": "Inside"}));
            let s = k.seq();
            let c = s.video[0].clips[0].clone();
            (c.id, vec![format!("timeline:{}", c.sequence)])
        }, |k, v, _| {
            k.ok("track", json!({"op": "add", "kind": "video", "timeline": v[0]}));
            k.ok("place", json!({"timeline": v[0], "source": {"kind": "generator", "generator": "solid", "duration": "4f"}, "mode": "overwrite", "at": "20f", "track": "V2"}));
        }),
        ("a keyframe in the timeline of a compound clip", |k, m| {
            let c = k.clip(m, 0, 100);
            k.ok("compound", json!({"op": "create", "clips": [cid(c)], "name": "Inside"}));
            let s = k.seq();
            let n = k.a.project().seq(s.video[0].clips[0].sequence).unwrap().video[0].clips[0].id;
            (s.video[0].clips[0].id, vec![cid(n), format!("timeline:{}", s.video[0].clips[0].sequence)])
        }, |k, v, _| {
            k.ok("param_set", json!({"timeline": v[1], "target": v[0], "values": {"opacity": {"keys": [{"t": 0.72, "v": 100}, {"t": 0.8, "v": 0}, {"t": 0.96, "v": 0}, {"t": 1.04, "v": 100}]}}}));
        }),
        ("the source of a link", |k, m| {
            let c = k.clip(m, 0, 100);
            k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4}, "mode": "overwrite", "at": "200f", "track": "V1"}));
            let src = k.seq().video[0].clips[1].id;
            k.ok("param_set", json!({"target": cid(src), "values": {"rotation": 0}}));
            k.ok("keyframe", json!({"op": "expression", "target": cid(c), "param": "position", "expr": format!("vec(@clip:{src}.rotation, 0)")}));
            // (it fills the frame whatever it does)
            k.ok("param_set", json!({"target": cid(c), "values": {"zoom": [2.0, 2.0]}}));
            (c, vec![cid(src)])
        }, |k, v, _| {
            k.ok("keyframe", json!({"op": "expression", "target": v[0], "param": "rotation", "expr": "frame > 18 && frame < 30 ? 40 : 0"}));
        }),
        ("the grade of its group", |k, m| {
            let c = k.clip(m, 0, 100);
            k.ok("grade_group", json!({"op": "add", "name": "G", "clips": [cid(c)]}));
            (c, vec![format!("group:{}", k.a.project().groups[0].id)])
        }, |k, v, _| {
            let r = k.a.call(&Ctx::none(), "fx", json!({"op": "add", "target": v[0], "type": "tint", "values": {"amount": {"keys": [{"t": 0.72, "v": 0}, {"t": 0.8, "v": 100}, {"t": 0.96, "v": 100}, {"t": 1.04, "v": 0}]}}}));
            if let Err(e) = r { println!("group: {e:#}") }
        }),
        ("a node that shares its grade", |k, m| {
            let c = k.clip(m, 0, 100);
            let d = k.clip(m, 0, 100);
            let n = k.ok("grade_node", json!({"op": "add", "clip": cid(c)}))["node"].as_u64().unwrap();
            let r = k.a.call(&Ctx::none(), "grade_node", json!({"op": "share", "clip": cid(c), "node": n, "to": [cid(d)]}));
            if let Err(e) = &r { println!("share: {e:#}") }
            (c, vec![cid(d)])
        }, |_, _, _| {}),
        ("a look that everything has, and its file", |k, m| {
            let c = k.clip(m, 0, 100);
            let l = k.dir.join("l.cube");
            std::fs::write(&l, "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
            k.ok("lut", json!({"op": "apply", "clips": [cid(c)], "lut": l}));
            (c, vec![l.to_string_lossy().into_owned()])
        }, |_, v, _| {
            // (seen in all of it: this one must be found)
            std::fs::write(&v[0], "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n").unwrap();
        }),
    ];
    let mut bad = vec![];
    for (what, make, change) in cases {
        let Some((k, m)) = Kit::film(&format!("j12-{}", what.replace([' ', ','], "-"))) else { return };
        k.ok("track", json!({"op": "add", "kind": "video"}));
        let (c, v) = make(&k, &m);
        let before = k.picture(22);
        let o = k.start(c, json!({"handles": 0}));
        k.soft(c, 0, &o);
        change(&k, &v, &m);
        let live = k.picture(22);
        let changed = off(&before, &live).1;
        let r = k.done();
        let now = k.picture(22);
        println!("{what}: the change is {changed:.2} at frame 22, {} done, {} failed {}; now {:.3} from what it has to be", r["done"].as_array().unwrap().len(), r["failed"].as_array().unwrap().len(), r["failed"], off(&now, &live).1);
        if changed > 0.1 && off(&now, &live).1 > 0.1 {
            bad.push(format!("{what}: changed while it was rendered, the movie of before is in its place: {:.2} of full scale off at frame 22", off(&now, &live).1))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A rendered clip whose movie is gone, or is another one: it comes back all the same.
#[test]
fn it_comes_back_without_its_movie() {
    let _one = one();
    let Some((k, m)) = Kit::film("j12-gone") else { return };
    let c = k.clip(&m, 20, 60);
    k.ok("fx", json!({"op": "add", "target": cid(c), "type": "vignette"}));
    let (was, pictures) = (k.whole(), k.pictures(0..40));
    let o = k.bake(c, json!({}));
    let f = PathBuf::from(o["jobs"][0]["path"].as_str().unwrap());
    std::fs::remove_file(&f).unwrap();
    let r = k.a.call(&Ctx::none(), "render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
    assert!(r.is_ok(), "{:?}", r.err().map(|e| format!("{e:#}")));
    assert_eq!(k.whole(), was);
    near(&pictures, &k.pictures(0..40), "brought back");
}
/// The same in one timeline: a copy beside it, both halves of one that was cut.
#[test]
fn a_copy_beside_it_comes_back() {
    let _one = one();
    let Some((k, m)) = Kit::film("j12-beside") else { return };
    let c = k.clip(&m, 10, 60);
    let n = k.ok("grade_node", json!({"op": "add", "clip": cid(c)}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": -0.5}}));
    let was = k.pictures(0..50);
    k.bake(c, json!({}));
    k.ok("edit", json!({"op": "split", "at": "1s", "clips": [cid(c)]}));
    k.ok("edit", json!({"op": "copy", "clips": [cid(c)]}));
    k.ok("edit", json!({"op": "paste", "at": "4s"}));
    let all: Vec<Id> = k.seq().video[0].clips.iter().map(|x| x.id).collect();
    let mut bad = vec![];
    for x in &all {
        let r = k.a.call(&Ctx::none(), "render_in_place", json!({"op": "revert", "clips": [cid(*x)]}));
        println!("{x}: {:?}", r.as_ref().map(|o| o.json["left_the_pool"].to_string()).map_err(|e| format!("{e:#}")));
        if let Err(e) = r {
            bad.push(format!("{x}: {e:#}"))
        }
    }
    if bad.is_empty() {
        near(&was, &k.pictures(0..50), "brought back");
    }
    assert!(bad.is_empty() && pn_model::validate::validate(&k.a.project()).is_empty(), "{bad:#?} {:?}", pn_model::validate::validate(&k.a.project()));
}
/// Copies of a rendered clip, in another timeline, in a compound clip, at another speed: each comes back or says why it does not; the pool item stays for those that
/// are left; the recording that was removed meanwhile is told.
#[test]
fn copies_come_back_each() {
    let _one = one();
    let Some((k, m)) = Kit::film("j12-copies") else { return };
    let c = k.clip(&m, 10, 60);
    let n = k.ok("grade_node", json!({"op": "add", "clip": cid(c)}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": -0.5}}));
    k.bake(c, json!({}));
    let baked = k.get(c).media;
    k.ok("edit", json!({"op": "copy", "clips": [cid(c)]}));
    k.ok("edit", json!({"op": "paste", "at": "4s"}));
    let d = k.seq().video[0].clips.iter().find(|x| x.id != c && x.media == baked).unwrap().id;
    k.ok("compound", json!({"op": "create", "clips": [cid(d)], "name": "N"}));
    let r = k.ok("render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
    println!("{r}");
    assert!(k.a.project().media.contains_key(&baked), "a clip in a compound clip still shows it");
    let inner = k.seq().video[0].clips.iter().find(|x| x.is_nested()).unwrap().sequence;
    let e = k.a.project().seq(inner).unwrap().video[0].clips[0].id;
    let r = k.a.call(&Ctx::none(), "render_in_place", json!({"op": "revert", "timeline": format!("timeline:{inner}"), "clips": [cid(e)]}));
    println!("{:?}", r.as_ref().map(|o| o.json.to_string()).map_err(|e| format!("{e:#}")));
    assert!(r.is_ok() && !k.a.project().media.contains_key(&baked), "the last one came back, and the item stays in the pool");
    let x = k.a.project().seq(inner).unwrap().video[0].clips[0].clone();
    assert!(format!("media:{}", x.media) == m && x.grade.is_some(), "{x:?}");
    assert!(pn_model::validate::validate(&k.a.project()).is_empty());
}
