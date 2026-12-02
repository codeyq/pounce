//! The tools of compositions, read one by one: comp, link, generator, outlines of effects, tracking of nodes, smooth keyframes.
mod reads;
use pn_base::Time;
use reads::*;

fn sub_of(app: &App) -> String {
    format!("clip:{}", app.project().active().unwrap().subs[0].clips[0].id)
}
fn made(f: &Film) -> (String, String) {
    let o = ok(&f.app, "comp", json!({"op": "create", "name": "One"}));
    let c = o["comp"].as_str().unwrap().to_string();
    let n = ok(&f.app, "comp", json!({"op": "add", "comp": c, "kind": "gen.solid", "to": 0}))["node"].as_str().unwrap().to_string();
    (c, n)
}
#[test]
fn compositions() {
    let f = film("comps");
    let (app, mut bad) = (&f.app, Wrong::default());
    let (c, n) = made(&f);
    let d = ok(app, "comp", json!({"op": "create", "name": "Two"}))["comp"].as_str().unwrap().to_string();
    let m = ok(app, "comp", json!({"op": "add", "comp": c, "kind": "mask.path"}))["node"].as_str().unwrap().to_string();
    let g = ok(app, "comp", json!({"op": "add", "comp": c, "kind": "grade", "after": n}))["node"].as_str().unwrap().to_string();
    let sh = ok(app, "comp", json!({"op": "shape_add", "comp": c, "node": m, "shape": "ellipse"}))["shape"].to_string();
    let media = app.project().media.values().next().unwrap().id;
    let num = |s: &str| s.rsplit('/').next().unwrap().to_string();
    let other = format!("{d}/{}", num(&n));
    for (a, w) in [
        // a node of another composition is not the node of that number here
        (json!({"op": "set", "comp": c, "node": other, "values": {"label": "x"}}), "comp"),
        (json!({"op": "remove", "comp": c, "nodes": [other]}), "comp"),
        (json!({"op": "connect", "comp": c, "from": other, "to": 0}), "comp"),
        (json!({"op": "kinds", "kind": "merge", "category": "key"}), "not both"),
        (json!({"op": "kinds", "category": "nix"}), "nix"),
        (json!({"op": "kinds", "kind": "nix"}), "nix"),
        (json!({"op": "get", "comp": "nix"}), "nix"),
        (json!({"op": "get", "comp": "comp:99999"}), "99999"),
        (json!({"op": "get", "comp": c, "clip": f.v}), "not both"),
        (json!({"op": "get", "comp": c, "fx": "fx:1"}), "fx"),
        (json!({"op": "get", "comp": c, "node": n}), "node"),
        (json!({"op": "create", "clips": []}), "clips"),
        (json!({"op": "create", "clips": [f.s]}), "video track"),
        (json!({"op": "effect", "clip": f.v, "clips": [f.solid]}), "not both"),
        (json!({"op": "effect", "clip": f.v, "comp": c, "name": "x"}), "name"),
        (json!({"op": "delete", "fx": "fx:1"}), "fx"),
        (json!({"op": "effect", "clip": f.s}), "sound"),
        (json!({"op": "effect", "clip": sub_of(app)}), "subtitle"),
        (json!({"op": "unique", "clip": f.v}), "composition"),
        (json!({"op": "add", "comp": c, "kind": "nix"}), "nix"),
                (json!({"op": "add", "comp": c, "kind": "transform", "after": n, "to": 0}), "not both"),
        (json!({"op": "add", "comp": c, "kind": "transform", "port": 0}), "port"),
        (json!({"op": "add", "comp": c, "kind": "transform", "group": n}), "group"),
        (json!({"op": "add", "comp": c, "kind": "transform", "after": "999"}), "999"),
        (json!({"op": "add", "comp": c, "kind": "media", "media": "media:99999"}), "99999"),
        (json!({"op": "add", "comp": c, "kind": "timeline", "source": "timeline:99999"}), "99999"),
        (json!({"op": "add", "comp": c, "kind": "transform", "media": format!("media:{media}")}), "media"),
        (json!({"op": "add", "comp": c, "kind": "transform", "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "add", "comp": c, "kind": "transform", "pos": [1]}), "pos"),
        (json!({"op": "connect", "comp": c, "from": 0, "to": m}), "from"),
        (json!({"op": "connect", "comp": c, "from": n, "to": g, "port": 99}), "99"),
        (json!({"op": "connect", "comp": c, "from": n, "to": g, "port": "nix"}), "nix"),
        (json!({"op": "connect", "comp": c, "from": g, "to": n}), ""),
        (json!({"op": "insert", "comp": c, "node": m, "to": "999"}), "999"),
        (json!({"op": "set", "comp": c, "values": {}}), "values"),
        (json!({"op": "set", "comp": c, "node": n, "values": {}}), "values"),
        (json!({"op": "set", "comp": c, "values": {"bin": "bin:99999"}}), "99999"),
        (json!({"op": "set", "comp": c, "node": n, "values": {"media": format!("media:{media}")}}), "media"),
        (json!({"op": "set", "comp": c, "node": n, "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "move", "comp": c, "positions": {}}), "positions"),
        (json!({"op": "move", "comp": c, "positions": {"999": [0, 0]}}), "999"),
        (json!({"op": "ungroup", "comp": c, "node": n}), "group"),
        (json!({"op": "publish", "comp": c, "node": n, "param": "nothing"}), "nothing"),
        (json!({"op": "unpublish", "comp": c, "id": "nothing"}), "nothing"),
        (json!({"op": "paste", "comp": c}), "clipboard"),
        (json!({"op": "shape_add", "comp": c, "node": n, "shape": "ellipse"}), "outlines"),
        (json!({"op": "shape_add", "comp": c, "node": m, "shape": "ellipse", "points": [[0, 0], [1, 0], [1, 1]]}), "points"),
        (json!({"op": "shape_add", "comp": c, "node": m, "shape": "nix"}), "nix"),
        (json!({"op": "shape_add", "comp": c, "node": m}), "points"),
        (json!({"op": "shape_add", "comp": c, "node": m, "points": []}), "points"),
        (json!({"op": "shape_add", "comp": c, "node": m, "points": [[0, 0]]}), "points"),
        (json!({"op": "shape_set", "comp": c, "node": m, "shape": sh}), "nothing"),
        (json!({"op": "shape_set", "comp": c, "node": m, "shape": "999", "invert": true}), "999"),
        (json!({"op": "shape_set", "comp": c, "node": m, "shape": sh, "key": true}), "points"),
        (json!({"op": "shape_set", "comp": c, "node": m, "shape": sh, "smooth": true}), "points"),
        (json!({"op": "shape_set", "comp": c, "node": m, "shape": sh, "opacity": 7}), "opacity"),
        (json!({"op": "shape_set", "comp": c, "node": m, "shape": sh, "feather": [1]}), "feather"),
        (json!({"op": "curve", "comp": c, "node": g, "curve": "y"}), "points"),
        (json!({"op": "curve", "comp": c, "node": n, "curve": "y", "points": [[0, 0], [1, 1]]}), "grade"),
        (json!({"op": "macro_add", "comp": c, "name": "nix"}), "nix"),
        (json!({"op": "macro_add", "comp": c, "name": "nix", "path": "/nowhere/x.pouncemacro"}), "not both"),
        (json!({"op": "macro_save", "comp": c, "node": n, "name": "x"}), "group"),
        (json!({"op": "macro_save", "comp": c, "name": "a/b"}), "a/b"),
        (json!({"op": "delete", "comp": c, "kind": "merge"}), "kind"),
    ] {
        bad.no(app, "comp", a, if w.is_empty() { &[] } else { std::slice::from_ref(&w) });
    }
    ok(app, "comp", json!({"op": "create", "name": "Two"}));
    bad.no(app, "comp", json!({"op": "get", "comp": "Two"}), &["2", "Two"]);
    bad.no(app, "comp", json!({"op": "delete", "comp": "Two"}), &["2", "Two"]);
    bad.says(app, "comp", json!({"op": "set", "comp": c, "node": n, "values": {"lut_mix": 9}}), &["clamped"]);
    bad.says(app, "comp", json!({"op": "add", "comp": c, "kind": "fx.gaussian_blur", "values": {"radius": 90000}}), &["clamped"]);
    for a in [
        json!({"op": "add", "comp": c, "kind": "transform", "after": g}),
        json!({"op": "set", "comp": c, "node": n, "values": {"label": "back"}}),
        json!({"op": "move", "comp": c, "positions": {num(&n): [3, 4]}}),
        json!({"op": "duplicate", "comp": c, "nodes": [n]}),
        json!({"op": "publish", "comp": c, "node": n, "param": "color"}),
        json!({"op": "shape_set", "comp": c, "node": m, "shape": sh, "invert": true}),
        json!({"op": "curve", "comp": c, "node": g, "curve": "y", "points": [[0, 0], [0.5, 0.6], [1, 1]]}),
        json!({"op": "effect", "clips": [f.v], "comp": c}),
        json!({"op": "create", "clips": [f.solid], "name": "three"}),
        json!({"op": "remove", "comp": c, "nodes": [m]}),
        json!({"op": "delete", "comp": d}),
    ] {
        bad.rehearsed(app, "comp", a);
    }
    bad.end()
}
#[test]
fn links() {
    let f = film("links");
    let (app, mut bad) = (&f.app, Wrong::default());
    let t = format!("{}.opacity", f.v);
    for (a, w) in [
        (json!({"op": "help", "target": t}), "target"),
        (json!({"op": "list", "expression": "1"}), "expression"),
        (json!({"op": "list", "target": "clip:99999"}), "99999"),
        (json!({"op": "list", "target": format!("{}.nothing", f.v)}), "nothing"),
        (json!({"op": "check", "target": f.v, "expression": "1"}), "parameter"),
        (json!({"op": "check", "target": t, "expression": "1 +"}), ""),
        (json!({"op": "check", "target": t, "expression": "@clip:99999.opacity"}), "99999"),
        (json!({"op": "check", "target": t, "expression": "1", "at": "9999"}), "02:46:39"),
        (json!({"op": "set", "target": format!("{}.nothing", f.v), "expression": "1"}), "nothing"),
        (json!({"op": "set", "target": t, "expression": format!("@{t}")}), "circle"),
        (json!({"op": "set", "target": t, "expression": "1", "bake": true}), "bake"),
        (json!({"op": "set", "target": format!("{}.opacity", f.s), "expression": "1"}), "opacity"),
        (json!({"op": "set", "target": "track:A1.volume", "expression": "1"}), "links"),
        (json!({"op": "remove", "target": t}), "no link"),
        (json!({"op": "remove", "target": t, "at": "1"}), "at"),
        (json!({"op": "remove", "target": t, "expression": "1"}), "expression"),
    ] {
        bad.no(app, "link", a, if w.is_empty() { &[] } else { std::slice::from_ref(&w) });
    }
    // the window is where the person is, and that may be behind the end
    app.engine.playback.seek(Time::from_secs(900.0), false);
    bad.check(run_as(app, "person", "link", json!({"op": "check", "target": t, "expression": "1", "at": "playhead"})).is_ok(), "a person behind the end".into());
    app.engine.playback.seek(Time::ZERO, false);
    bad.rehearsed(app, "link", json!({"op": "set", "target": t, "expression": "40 + time"}));
    bad.rehearsed(app, "link", json!({"op": "remove", "target": t, "bake": true, "at": "1"}));
    bad.end()
}
#[test]
fn graphics_and_outlines() {
    let f = film("graphics");
    let (app, mut bad) = (&f.app, Wrong::default());
    for (a, w) in [
        (json!({"op": "list", "type": "shape"}), "type"),
        (json!({"op": "add"}), "type"),
        (json!({"op": "add", "type": "nix"}), "nix"),
        (json!({"op": "add", "type": "shape", "clip": f.v}), "clip"),
        (json!({"op": "add", "type": "shape", "track": "A1"}), "A1"),
        (json!({"op": "add", "type": "shape", "track": "V9"}), "V9"),
        (json!({"op": "add", "type": "shape", "dur": "0"}), "dur"),
        (json!({"op": "add", "type": "shape", "dur": "-1"}), "-1"),
        (json!({"op": "add", "type": "shape", "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "add", "type": "callout.magnifier"}), "clip"),
        (json!({"op": "add", "type": "callout.magnifier", "clip": f.v, "at": 99}), "at"),
        (json!({"op": "add", "type": "callout.magnifier", "clip": f.v, "dur": 0}), "dur"),
        (json!({"op": "add", "type": "shape", "points": [[0, 0], [1, 0], [1, 1]]}), "type=path"),
        (json!({"op": "add", "type": "shape", "values": {"type": "path"}, "points": [[0, 0], [1, 0]]}), "points"),
        (json!({"op": "add", "type": "shape", "smooth": true}), "points"),
        (json!({"op": "add", "type": "callout.magnifier", "clip": f.v, "track": "V2"}), "track"),
        (json!({"op": "add", "type": "callout.magnifier", "clip": f.s}), "sound"),
    ] {
        bad.no(app, "generator", a, &[w]);
    }
    bad.rehearsed(app, "generator", json!({"op": "add", "type": "shape", "at": 1, "dur": 1, "track": "V3"}));
    bad.rehearsed(app, "generator", json!({"op": "add", "type": "callout.magnifier", "clip": f.v}));
    bad.rehearsed(app, "generator", json!({"op": "add", "type": "callout.magnifier", "clip": f.v, "at": 1, "dur": 1}));
    bad.rehearsed(app, "generator", json!({"op": "add", "type": "shape", "at": 1, "values": {"type": "path"}, "points": [[0.1, 0.1], [0.9, 0.1], [0.5, 0.9]], "smooth": true}));
    let fx = ok(app, "fx", json!({"op": "add", "target": f.v, "type": "gaussian_blur"}))["fx"][0].as_str().unwrap().to_string();
    let sh = ok(app, "mask", json!({"op": "add", "target": fx, "shape": "ellipse"}))["shape"].to_string();
    let snd = ok(app, "fx", json!({"op": "add", "target": f.s, "type": "reverb"}))["fx"][0].as_str().unwrap().to_string();
    for (a, w) in [
        (json!({"op": "add", "target": "fx:99999", "shape": "ellipse"}), "99999"),
        (json!({"op": "add", "target": snd, "shape": "ellipse"}), "video effect"),
        (json!({"op": "add", "target": f.s, "shape": "ellipse"}), "sound"),
        (json!({"op": "add", "target": fx, "shape": "nix"}), "nix"),
        (json!({"op": "add", "target": fx}), "points"),
        (json!({"op": "add", "target": fx, "shape": "ellipse", "points": [[0, 0], [1, 0], [1, 1]]}), "points"),
        (json!({"op": "add", "target": fx, "points": [[0, 0]]}), "points"),
        (json!({"op": "add", "target": fx, "shape": "ellipse", "clip": f.v}), "clip"),
        (json!({"op": "add", "target": fx, "shape": "ellipse", "opacity": 5}), "opacity"),
        (json!({"op": "set", "target": fx, "shape": sh}), "nothing"),
        (json!({"op": "set", "target": fx, "shape": "999", "invert": true}), "999"),
        (json!({"op": "set", "target": fx, "shape": sh, "key": true}), "points"),
        (json!({"op": "set", "target": fx, "shape": sh, "smooth": true}), "points"),
        (json!({"op": "delete", "target": fx, "shape": "999"}), "999"),
        (json!({"op": "delete", "target": fx, "shape": sh, "invert": true}), "invert"),
        (json!({"op": "place", "target": fx}), "values"),
        (json!({"op": "place", "target": fx, "values": {}}), "values"),
        (json!({"op": "place", "target": fx, "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "place", "target": fx, "values": {"track_scale": 1.5}, "at": "1"}), "key"),
        (json!({"op": "place", "target": fx, "values": {"track_scale": 1.5}, "at": "9999", "key": true}), "02:46:39"),
        (json!({"op": "get", "target": fx, "shape": sh}), "shape"),
    ] {
        bad.no(app, "mask", a, &[w]);
    }
    for a in [
        json!({"op": "add", "target": fx, "points": [[0.2, 0.2], [0.8, 0.2], [0.5, 0.8]], "smooth": true, "invert": true}),
        json!({"op": "set", "target": fx, "shape": sh, "opacity": 0.5}),
        json!({"op": "place", "target": fx, "values": {"track_scale": 1.5}, "at": "1", "key": true}),
        json!({"op": "delete", "target": fx, "shape": sh}),
    ] {
        bad.rehearsed(app, "mask", a);
    }
    let (c, n) = made(&f);
    for (a, w) in [
        (json!({"op": "node", "target": "comp:99999/1"}), "99999"),
        (json!({"op": "node", "target": n}), "cannot follow"),
        (json!({"op": "node", "target": f.v}), "node"),
        (json!({"op": "node", "target": format!("{c}/999")}), "999"),
        (json!({"op": "node", "target": fx, "follower": f.title}), "follower"),
        (json!({"op": "node", "target": fx, "model": "planar"}), "model"),
        (json!({"op": "attach", "clip": f.v, "follower": f.v, "points": [[0.5, 0.5]]}), "itself"),
        (json!({"op": "attach", "clip": f.v, "follower": f.s, "points": [[0.5, 0.5]]}), "not on a video track"),
        (json!({"op": "attach", "clip": f.v, "follower": "clip:99999", "points": [[0.5, 0.5]]}), "99999"),
        (json!({"op": "attach", "clip": f.v, "follower": f.title, "points": [[0.5, 0.5]], "every": 3}), "every"),
        (json!({"op": "attach", "clip": f.v, "follower": f.title, "target": fx}), "moving picture"),
        (json!({"op": "attach", "follower": f.title, "target": fx, "points": [[0.5, 0.5]]}), "not both"),
        (json!({"op": "attach", "follower": f.title, "target": "window:99999"}), "99999"),
        (json!({"op": "attach", "follower": f.title, "target": f.v}), "no track"),
    ] {
        bad.no(app, "motion_track", a, &[w]);
    }
    ok(app, "keyframe", json!({"op": "add", "target": f.v, "param": "opacity", "at": 1, "value": 20}));
    for (a, w) in [
        (json!({"op": "smooth", "target": f.v, "param": "opacity"}), "two keyframes"),
        (json!({"op": "smooth", "target": f.v, "param": "nothing"}), "nothing"),
        (json!({"op": "smooth", "target": f.v, "param": "opacity", "value": 1}), "value"),
        (json!({"op": "smooth", "target": f.v, "param": "opacity", "interp": "hold"}), "interp"),
    ] {
        bad.no(app, "keyframe", a, &[w]);
    }
    ok(app, "keyframe", json!({"op": "add", "target": f.v, "param": "opacity", "at": 2, "value": 90}));
    for (a, w) in [
        (json!({"op": "smooth", "target": f.v, "param": "opacity", "path": true}), "one number"),
        (json!({"op": "smooth", "target": f.v, "param": "opacity", "at": "3"}), "00:00:03"),
    ] {
        bad.no(app, "keyframe", a, &[w]);
    }
    bad.rehearsed(app, "keyframe", json!({"op": "smooth", "target": f.v, "param": "opacity"}));
    bad.end()
}
