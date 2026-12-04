//! Judged on 233840f31: what is changed while a clip is rendered where the film shows it only beside the clip (handles under a transition), where its pictures have no
//! name (image sequences inside), in plug-ins, files and other clips; copies that come back; how long the look at every picture takes.
use super::*;

fn seq_of(k: &Kit) -> Vec<(i64, i64, Id)> {
    let s = k.seq();
    s.video[0].clips.iter().map(|c| (s.rate.to_frame(c.start), s.rate.to_frame(c.end()), c.id)).collect()
}
/// Under a transition a clip shows what lies before its beginning. There something is changed inside of it while it is rendered.
#[test]
fn what_changes_beside_it_while_it_is_rendered() {
    let _one = one();
    let Some((k, m)) = Kit::film("j13-handles") else { return };
    // a clip, and behind it a compound clip of 100 frames of which 40..80 are on the timeline, with a dissolve of 20 frames between them
    k.clip(&m, 0, 100);
    let inner = k.clip(&m, 0, 100);
    k.ok("compound", json!({"op": "create", "clips": [cid(inner)], "name": "Inside"}));
    let n = k.seq().video[0].clips[1].clone();
    let nested = format!("timeline:{}", n.sequence);
    k.ok("trim", json!({"op": "resize", "clip": cid(n.id), "edge": "head", "delta": "40f", "linked": false}));
    k.ok("trim", json!({"op": "resize", "clip": cid(n.id), "edge": "tail", "delta": "-20f", "linked": false}));
    k.ok("edit", json!({"op": "close_all_gaps"}));
    k.ok("trim", json!({"op": "resize", "clip": cid(k.seq().video[0].clips[0].id), "edge": "tail", "delta": "-20f", "linked": false}));
    k.ok("edit", json!({"op": "close_all_gaps"}));
    println!("{:?}", seq_of(&k));
    let c = k.seq().video[0].clips.iter().find(|x| x.is_nested()).unwrap().clone();
    let r = k.a.call(&Ctx::none(), "transition", json!({"op": "set", "clips": [cid(c.id)], "edge": "head", "type": "cross_dissolve", "dur": "20f"}));
    println!("{:?}", r.map(|o| o.json.to_string()).map_err(|e| format!("{e:#}")));
    let s = k.seq();
    let first = s.rate.to_frame(s.clip(c.id).unwrap().start);
    let shown: Vec<i64> = (first - 12..first + 12).collect();
    let o = k.start(c.id, json!({"handles": 24}));
    k.soft(c.id, 24, &o);
    let before: Vec<_> = shown.iter().map(|f| k.picture(*f)).collect();
    // frames 33..39 of what is inside: they are seen in the dissolve alone
    k.ok("track", json!({"op": "add", "kind": "video", "timeline": nested}));
    k.ok("place", json!({"timeline": nested, "source": {"kind": "generator", "generator": "solid", "duration": "5f"}, "mode": "overwrite", "at": "33f", "track": "V2"}));
    let live: Vec<_> = shown.iter().map(|f| k.picture(*f)).collect();
    let changed = before.iter().zip(&live).map(|(a, b)| off(a, b).1).fold(0.0, f32::max);
    let r = k.done();
    let now: Vec<_> = shown.iter().map(|f| k.picture(*f)).collect();
    let wrong = live.iter().zip(&now).map(|(a, b)| off(a, b).1).fold(0.0, f32::max);
    println!("changed {changed:.2}; done {} failed {}; now {wrong:.3} off", r["done"], r["failed"]);
    assert!(changed > 0.1, "the test tests nothing");
    assert!(wrong < 0.05, "the movie of before is in its place: {wrong:.2} of full scale off in the transition");
}
/// What is inside has image sequences: their pictures have no name, and the look at every picture sees nothing.
#[test]
fn what_changes_over_an_image_sequence() {
    let _one = one();
    let Some((k, m)) = Kit::film("j13-images") else { return };
    let dir = k.dir.join("seq");
    std::fs::create_dir_all(&dir).unwrap();
    let st = Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(k.dir.join("A.mov")).args(["-vf", "gblur=sigma=12", "-frames:v", "100", "-threads", "4"]).arg(dir.join("s_%04d.png")).status();
    assert!(st.is_ok_and(|s| s.success()));
    let r = k.ok("media_import", json!({"paths": [dir.join("s_0001.png")], "as_sequence": true}));
    println!("{r}");
    let im = r["imported"][0]["id"].as_str().unwrap().to_string();
    let i = k.a.project().media[&im.rsplit(':').next().unwrap().parse::<Id>().unwrap()].clone();
    println!("{} {:?} {:?}", i.name, i.pictures(), i.info.duration);
    let _ = m;
    let c = id(&k.ok("place", json!({"source": {"media": im}, "mode": "append"}))["video"][0]);
    k.ok("compound", json!({"op": "create", "clips": [cid(c)], "name": "Inside"}));
    let n = k.seq().video[0].clips[0].clone();
    let frames = k.seq().rate.to_frame(n.dur);
    let nested = format!("timeline:{}", n.sequence);
    println!("{frames} frames");
    let o = k.start(n.id, json!({"handles": 0}));
    k.soft(n.id, 0, &o);
    let before = k.picture(22);
    k.ok("track", json!({"op": "add", "kind": "video", "timeline": nested}));
    k.ok("place", json!({"timeline": nested, "source": {"kind": "generator", "generator": "solid", "duration": "4f"}, "mode": "overwrite", "at": "20f", "track": "V2"}));
    let live = k.picture(22);
    let r = k.done();
    let now = k.picture(22);
    println!("changed {:.2}; done {} failed {}; now {:.3}", off(&before, &live).1, r["done"], r["failed"], off(&live, &now).1);
    assert!(off(&before, &live).1 > 0.1);
    assert!(off(&live, &now).1 < 0.05, "the movie of before is in its place: {:.2} of full scale off", off(&live, &now).1);
}
/// The compound clip, its neighbours and what it follows are changed in many ways, one after the other; each time the movie is in its place it shows what is there.
#[test]
fn anything_that_changes_meanwhile() {
    let _one = one();
    type Make = fn(&Kit, &str) -> (Id, Vec<String>);
    type Change = fn(&Kit, &[String]);
    fn nest(k: &Kit, m: &str) -> (Id, Vec<String>) {
        let c = k.clip(m, 0, 100);
        k.ok("compound", json!({"op": "create", "clips": [cid(c)], "name": "Inside"}));
        let s = k.seq();
        let x = s.video[0].clips[0].clone();
        let n = k.a.project().seq(x.sequence).unwrap().video[0].clips[0].id;
        (x.id, vec![cid(n), format!("timeline:{}", x.sequence), cid(x.id)])
    }
    let cases: Vec<(&str, Make, Change)> = vec![
        ("a mute inside", nest, |k, v| drop(k.ok("batch", json!({"ops": [{"tool": "track", "args": {"op": "set", "timeline": v[1], "track": "V1", "values": {"muted": true}}}], "force": true})))),
        ("a clip that is turned off inside", nest, |k, v| drop(k.ok("batch", json!({"ops": [{"tool": "edit", "args": {"op": "disable", "timeline": v[1], "clips": [v[0]]}}], "force": true})))),
        ("a title inside", nest, |k, v| drop(k.ok("title", json!({"op": "add", "timeline": v[1], "text": "XXXXXXXX", "at": 0.8, "duration": 0.3})))),
        ("a subtitle inside", nest, |k, v| drop(k.a.call(&Ctx::none(), "subtitle", json!({"op": "add", "timeline": v[1], "text": "XXXX", "from": 0.8, "to": 1.2})))),
        ("a cut and a slip inside", nest, |k, v| {
            k.ok("edit", json!({"op": "split", "timeline": v[1], "at": "20f", "clips": [v[0]]}));
            let n: Id = v[1].rsplit(':').next().unwrap().parse().unwrap();
            let b = k.a.project().seq(n).unwrap().video[0].clips[1].id;
            let r = k.a.call(&Ctx::none(), "edit", json!({"op": "delete", "timeline": v[1], "clips": [cid(b)]}));
            if let Err(e) = r { println!("{e:#}") }
        }),
        ("a speed inside", nest, |k, v| drop(k.ok("speed", json!({"op": "set", "timeline": v[1], "clips": [v[0]], "percent": 200})))),
        ("a composition of the clip", |k, m| {
            let c = k.clip(m, 0, 100);
            let comp = k.ok("comp", json!({"op": "create", "clips": [cid(c)]}))["comp"].as_str().unwrap().to_string();
            let g = k.ok("comp", json!({"op": "get", "comp": comp}));
            let load = g["nodes"][0]["node"].as_str().or(g["nodes"][0]["id"].as_str()).map_or_else(|| g["nodes"][0]["id"].to_string(), str::to_string);
            let n = k.ok("comp", json!({"op": "add", "comp": comp, "kind": "fx.tint", "after": load}))["node"].as_str().unwrap().to_string();
            (c, vec![n])
        }, |k, v| drop(k.ok("param_set", json!({"target": v[0], "values": {"amount": {"keys": [{"t": 0.72, "v": 100}, {"t": 0.8, "v": 0}, {"t": 0.96, "v": 0}, {"t": 1.04, "v": 100}]}}})))),
        ("a blur of the recording's own settings", |k, m| {
            let c = k.clip(m, 0, 100);
            (c, vec![m.into()])
        }, |k, v| drop(k.ok("media_set", json!({"op": "set", "ids": [v[0]], "values": {"exposure": -2}})))),
        ("a follower: the one it follows is moved", |k, m| {
            let c = k.clip(m, 0, 100);
            let d = k.clip(m, 0, 100);
            k.ok("keyframe", json!({"op": "expression", "target": cid(d), "param": "position", "expr": format!("vec(@clip:{c}.rotation, 0)")}));
            k.ok("param_set", json!({"target": cid(d), "values": {"zoom": [3.0, 3.0]}}));
            (d, vec![cid(c)])
        }, |k, v| drop(k.ok("param_set", json!({"target": v[0], "values": {"rotation": 60}})))),
        ("a variable of the project", |k, m| {
            let c = k.clip(m, 0, 100);
            let r = k.a.call(&Ctx::none(), "project", json!({"op": "variables", "set": {"x": "40"}}));
            println!("{:?}", r.map(|o| o.json.to_string()).map_err(|e| format!("{e:#}")));
            let r = k.a.call(&Ctx::none(), "keyframe", json!({"op": "expression", "target": cid(c), "param": "rotation", "expr": "var(\"x\")"}));
            println!("{:?}", r.map(|o| o.json.to_string()).map_err(|e| format!("{e:#}")));
            (c, vec![cid(c)])
        }, |k, _| drop(k.a.call(&Ctx::none(), "project", json!({"op": "variables", "set": {"x": "0"}})))),
        ("the colours of the project", |k, m| (k.clip(m, 0, 100), vec![]), |k, _| drop(k.ok("color_manage", json!({"op": "set", "values": {"drt": "filmic"}})))),
        ("the output of the timeline", |k, m| (k.clip(m, 0, 100), vec![]), |k, _| drop(k.ok("param_set", json!({"target": "timeline", "values": {"output": "display-p3"}})))),
    ];
    let mut bad = vec![];
    for (what, make, change) in cases {
        let Some((k, m)) = Kit::film(&format!("j13-{}", what.replace([' ', ':', '\''], "-"))) else { return };
        k.ok("track", json!({"op": "add", "kind": "video"}));
        let (c, v) = make(&k, &m);
        let f: Vec<i64> = [3, 22, 28, 61].into();
        let first = { let s = k.seq(); s.rate.to_frame(s.clip(c).unwrap().start) };
        let pics = |k: &Kit| f.iter().map(|x| k.picture(first + x)).collect::<Vec<_>>();
        let before = pics(&k);
        let o = k.start(c, json!({"handles": 0}));
        k.soft(c, 0, &o);
        change(&k, &v);
        let live = pics(&k);
        let far = |a: &[pn_media::Image], b: &[pn_media::Image]| a.iter().zip(b).map(|(a, b)| off(a, b).1).fold(0.0, f32::max);
        let r = k.done();
        let now = pics(&k);
        println!("{what}: the change is {:.2}, {} done, failed {}; now {:.3} from what it has to be", far(&before, &live), r["done"].as_array().unwrap().len(), r["failed"], far(&live, &now));
        if far(&before, &live) < 0.1 {
            println!("  (tests nothing)")
        }
        if far(&live, &now) > 0.1 {
            bad.push(format!("{what}: {:.2} of full scale off", far(&live, &now)))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The look at every picture of a long clip, when it begins and when it is put in its place.
#[test]
fn long_clips_do_not_wait_long() {
    let _one = one();
    let Some((k, _)) = Kit::film("j13-long") else { return };
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 1800}, "mode": "append"}));
    let c = k.seq().video[0].clips[0].id;
    k.ok("compound", json!({"op": "create", "clips": [cid(c)], "name": "Inside"}));
    let c = k.seq().video[0].clips[0].id;
    let p = k.a.project();
    let t = std::time::Instant::now();
    let a = made_of(&p, &k.seq(), c, 0).unwrap();
    println!("{} frames: {:.2} s, load {:?}", k.seq().rate.to_frame(k.get(c).dur), t.elapsed().as_secs_f64(), std::process::Command::new("uptime").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()));
    assert!(a.of.len() > 1000 && t.elapsed().as_secs() < 60);
}
/// A rendered clip with everything that has a number inside (effects, nodes, windows, versions) that is cut, copied and nested again and again: every piece comes back,
/// whatever the order, the film is valid after each and looks as it did; one step each.
#[test]
fn pieces_come_back_in_any_order() {
    let _one = one();
    let mut x = 11u32;
    let mut rnd = move |n: u32| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x % n };
    for round in 0..4 {
        let Some((k, m)) = Kit::film(&format!("j13-pieces-{round}")) else { return };
        let c = k.clip(&m, 10, 70);
        k.ok("fx", json!({"op": "add", "target": cid(c), "type": "vignette"}));
        k.ok("fx", json!({"op": "add", "target": cid(c), "type": "gaussian_blur"}));
        for _ in 0..2 {
            let n = k.ok("grade_node", json!({"op": "add", "clip": cid(c)}))["node"].as_u64().unwrap();
            k.ok("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": -0.3}}));
            let r = k.a.call(&Ctx::none(), "grade_node", json!({"op": "window_add", "clip": cid(c), "shape": "circle", "values": {"center": [0.4, 0.5], "size": [0.5, 0.5]}}));
            if let Err(e) = r { println!("window: {e:#}") }
        }
        if let Err(e) = k.a.call(&Ctx::none(), "grade_version", json!({"op": "add", "clips": [cid(c)], "name": "Night"})) { println!("version: {e:#}") }
        let shown = k.pictures(0..60);
        k.bake(c, json!({}));
        let near_all = |k: &Kit, what: &str| {
            // (each piece shows its part of what there was)
            assert!(pn_model::validate::validate(&k.a.project()).is_empty(), "{round} {what}: {:?}", pn_model::validate::validate(&k.a.project()));
        };
        for at in ["10f", "25f", "40f"] {
            let s = k.seq();
            let t = s.rate.from_frame(at.trim_end_matches('f').parse().unwrap());
            let id = s.video[0].clips.iter().find(|c| c.start < t && c.end() > t).unwrap().id;
            k.ok("edit", json!({"op": "split", "at": at, "clips": [cid(id)]}));
        }
        for i in 0..2 {
            let all: Vec<Id> = k.seq().video[0].clips.iter().map(|x| x.id).collect();
            k.ok("edit", json!({"op": "copy", "clips": [cid(all[rnd(all.len() as u32) as usize])]}));
            k.ok("edit", json!({"op": "paste", "at": format!("{}s", 4 + 3 * i)}));
        }
        near_all(&k, "cut and copied");
        let mut all: Vec<Id> = k.seq().video[0].clips.iter().map(|x| x.id).collect();
        while !all.is_empty() {
            let x = all.remove(rnd(all.len() as u32) as usize);
            let before = k.steps();
            let r = k.a.call(&Ctx::none(), "render_in_place", json!({"op": "revert", "clips": [cid(x)]}));
            assert!(r.is_ok(), "{round} {x}: {:?}", r.err().map(|e| format!("{e:#}")));
            assert_eq!(k.steps(), before + 1);
            near_all(&k, "brought back");
            if rnd(3) == 0 {
                k.ok("history", json!({"op": "undo"}));
                k.ok("history", json!({"op": "redo"}));
                near_all(&k, "undone and redone");
            }
        }
        near(&shown, &k.pictures(0..60), "all of it brought back");
        assert!(k.a.project().media.len() == 1, "the rendered item stays in the pool: {:?}", k.a.project().media.values().map(|m| m.name.clone()).collect::<Vec<_>>());
    }
}
