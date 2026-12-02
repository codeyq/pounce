//! Mends of the judge's faults on 5aa54fe1 and what lies beside them: what may be a screen or a plate is named and no check passes it; an axis that has no keyframe
//! where a place is set.
mod common;
#[path = "../../vision/tests/common/displays.rs"]
mod displays;
use common::*;
use displays::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

const W: usize = 1280;
const H: usize = 720;
const FRAMES: usize = 30;
/// A movie of drawn pictures as a clip of a timeline.
fn film(name: &str, draw: impl Fn(usize) -> Vec<u8>) -> Option<(Kit, String)> {
    use std::io::Write;
    let out = scratch(&format!("m5-film-{name}")).join("film.mp4");
    let mut c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "14", "-pix_fmt", "yuv420p"])
        .arg(&out)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = c.stdin.take()?;
    for f in 0..FRAMES {
        pipe.write_all(&draw(f)).ok()?;
    }
    drop(pipe);
    c.wait().ok()?.success().then_some(())?;
    let k = empty(&format!("m5-{name}"));
    set_cache_dir(Some(k.dir.join("cache")));
    let m = k.ok("media_import", json!({"paths": [out]}))["imported"][0]["id"].clone();
    k.ok("timeline", json!({"op": "from_media", "name": "T", "media": [m]}));
    let c = format!("clip:{}", k.p().active().unwrap().video[0].clips[0].id);
    Some((k, c))
}
fn screen(x: f32, f: f32, frame: f32, shows: Shows) -> Screen {
    Screen { c: [(x + 0.002 * f) * W as f32, 0.45 * H as f32], size: [340.0, 210.0], frame, turn: 0.0, away: 0.05, shows, light: 1.0 }
}
/// A screen in a silver frame on the left, one without any on the right.
fn two(f: usize) -> Vec<u8> {
    let (a, b) = (screen(0.22, f as f32, 11.0, Shows::Page), screen(0.7, f as f32, 0.0, Shows::Table));
    let mut px = framed(W as u32, H as u32, Room::Wall, &[a], f as f32, SILVER);
    let other = framed(W as u32, H as u32, Room::Wall, &[b], f as f32, SILVER);
    for (y, x) in (0..H).flat_map(|y| (0..W).map(move |x| (y, x))) {
        if b.at(x as f32 + 0.5, y as f32 + 0.5).is_some() {
            let o = (y * W + x) * 3;
            px[o..o + 3].copy_from_slice(&other[o..o + 3]);
        }
    }
    px
}
fn names(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| x["entry"].as_str().or(x.as_str()).unwrap().to_string()).collect()
}
/// What is surely a screen is covered; what may be one is in the review, is covered when it is named, and as long as it is seen no check passes: it says where it is
/// and in which frames.
#[test]
fn what_may_be_a_screen_is_named_and_not_passed() {
    let Some((k, c)) = film("two", two) else { return skips::missing("ffmpeg") };
    let find = || k.ok("privacy", json!({"op": "find", "clips": [c], "kinds": ["screens"]}));
    let check = || k.ok("privacy", json!({"op": "check", "clips": [c], "kinds": ["screens"]}));
    let o = check();
    assert!(o["pass"] == json!(false) && o["screens_found"].as_u64().unwrap() >= FRAMES as u64 * 9 / 10 && o["not_judged"].to_string().contains("without a dark frame"), "{o}");
    let r = find();
    let mut all = names(&r["entries"]);
    all.sort();
    assert_eq!((all, names(&r["covers"])), (vec!["maybe:1".to_string(), "screen:1".into()], vec!["screen:1".to_string()]), "{r}");
    let may = r["entries"].as_array().unwrap().iter().find(|e| e["entry"] == "maybe:1").unwrap();
    assert!(may["what"].as_str().unwrap().contains("poster") && may["seen"][0]["best"]["box"][0].as_f64().unwrap() > 0.5 && r["note"].as_str().unwrap().contains("maybe:1"), "{r}");
    let o = k.ok("privacy", json!({"op": "apply", "review": r["review"]}));
    assert!(o["entries"] == json!(["screen:1"]) && o["left_visible"] == json!(["maybe:1"]) && o["notes"].to_string().contains("maybe:1"), "{o}");
    // one is covered, the other is seen
    let o = check();
    let n = &o["not_judged"];
    assert!(o["pass"] == json!(false) && o["screens_found"] == json!(0), "{o}");
    let (x, w) = (n[0]["box"][0].as_f64().unwrap(), n[0]["box"][2].as_f64().unwrap());
    assert!(n.as_array().unwrap().len() == 1 && (0.5..0.65).contains(&x) && (0.2..0.4).contains(&w) && n[0]["why"].as_str().unwrap().contains("look at it"), "{o}");
    assert!(o["frames_not_judged"].as_u64().unwrap() >= FRAMES as u64 * 9 / 10, "{o}");
    // named, it is covered, and nothing is left
    let o = k.ok("privacy", json!({"op": "apply", "review": r["review"], "only": ["maybe:1"]}));
    assert_eq!((&o["entries"], &o["left_visible"]), (&json!(["maybe:1"]), &json!([])));
    let o = k.ok("privacy", json!({"op": "check", "clips": [c]}));
    assert!(o["pass"] == json!(true) && o["screens_found"] == json!(0) && o["not_judged"] == json!([]), "without a word about kinds what is covered is judged: {o}");
    assert_eq!(k.ok("privacy", json!({"op": "list"}))["clips"][0]["covered"], json!(["screen:1", "maybe:1"]));
    // some of it is seen where its cover lies beside it
    k.ok("privacy", json!({"op": "remove", "clips": [c]}));
    assert!(check()["pass"] == json!(false));
}
/// A review with nothing but what may be a screen: nothing is covered without a word, and it says what to do.
#[test]
fn nothing_but_what_may_be_one() {
    let Some((k, c)) = film("may", |f| framed(W as u32, H as u32, Room::Wall, &[screen(0.5, f as f32, 12.0, Shows::Page)], f as f32, WHITE)) else { return skips::missing("ffmpeg") };
    let r = k.ok("privacy", json!({"op": "find", "clips": [c], "kinds": ["screens"]}));
    assert_eq!((names(&r["entries"]), names(&r["covers"])), (vec!["maybe:1".to_string()], vec![]));
    let was = k.p();
    let e = k.run("privacy", json!({"op": "apply", "review": r["review"]})).unwrap_err();
    assert!(format!("{e:#}").contains("maybe:1") && *k.p() == *was, "{e:#}");
    let e = k.run("privacy", json!({"op": "apply", "review": r["review"], "exclude": ["maybe:1"]})).unwrap_err();
    assert_eq!(format!("{e:#}"), "nothing is left to cover");
    // the workflow says it, too, and is not wrecked by it
    let o = k.run("recipe", json!({"op": "run", "id": "privacy", "params": {"clips": [c], "kinds": ["screens"]}}));
    assert!(o.as_ref().is_ok_and(|o| o["steps"].to_string().contains("without a dark frame")), "{o:?}");
    // one that is covered is judged without a word about kinds
    k.ok("privacy", json!({"op": "apply", "review": r["review"], "only": ["maybe:1"]}));
    let o = k.ok("privacy", json!({"op": "check", "clips": [c]}));
    assert_eq!((&o["pass"], &o["screens_found"], &o["not_judged"]), (&json!(true), &json!(0), &json!([])), "{o}");
}
/// A text that may be a plate, and is none by its form: a check of a clip on which nothing is covered does not pass it either.
#[test]
fn what_may_be_a_plate_is_named_and_not_passed() {
    let k = empty("m5-plates");
    set_cache_dir(Some(k.dir.join("cache")));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [960, 540]}));
    let g = k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "0.2"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    k.ok("param_set", json!({"target": g.replace("clip:", "generator:"), "values": {"color": "#E8E8E4"}}));
    let check = || k.ok("privacy", json!({"op": "check", "clips": [g], "kinds": ["plates"]}));
    assert_eq!((&check()["pass"], &check()["not_judged"]), (&json!(true), &json!([])));
    // (four signs: no plate that is known, but who knows)
    let t = k.ok("title", json!({"op": "add", "text": "KX 45", "at": 0, "dur": "0.2", "values": {"font": "Helvetica Bold", "size": 260, "color": "#101010", "position": [0.5, 0.5]}}));
    let o = check();
    assert!(o["pass"] == json!(false) && o["plates_found"] == json!(0) && o["not_judged"][0]["why"].as_str().unwrap().contains("may be a number plate") && o["frames_not_judged"] == json!(5), "{t} {o}");
}
fn moving(name: &str) -> (Kit, String) {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    let c = k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    k.ok("param_set", json!({"target": c, "values": {"position": {"keys": [{"t": 0, "v": [-200, -90], "ease": [0.8, 0, 0.2, 1]}, {"t": 4, "v": [200, 90]}]}}}));
    k.ok("keyframe", json!({"op": "separate", "target": c, "param": "position"}));
    k.ok("keyframe", json!({"op": "add", "target": c, "param": "position_y", "at": "40f", "value": 120}));
    (k, c)
}
fn axes(k: &Kit, c: &str) -> Vec<Vec<(i64, f32)>> {
    let id: Id = c[5..].parse().unwrap();
    let p = k.p();
    let x = p.active().unwrap().clip(id).unwrap().clone();
    let r = FrameRate::new(25, 1);
    x.video.axes("position").unwrap().iter().map(|l| l.iter().map(|k| (r.to_frame(k.t - x.key_origin), k.v[0])).collect()).collect()
}
/// Of [x, y] the axis that has no keyframe there gets one, where it is told another place than it has; its other keyframes stay; a null, or the place where it is,
/// makes none. With a time to go to it comes there.
#[test]
fn an_axis_without_a_keyframe_there_goes_where_it_is_told() {
    let (k, c) = moving("m5-axes");
    let was = axes(&k, &c);
    let edit = |e: Value| k.ok("keyframe", json!({"op": "edit", "edits": [e]}));
    let here = { let p = k.p(); let x = p.active().unwrap().clip(c[5..].parse().unwrap()).unwrap().clone(); x.video.value(schemas::clip_video(), "position", x.local_time(x.start + FrameRate::new(25, 1).from_frame(40)))[0] };
    let o = edit(json!({"target": c, "param": "position", "at": "40f", "v": [33, 44]}));
    assert!(o["warnings"].to_string().contains("position_x"), "{o}");
    assert_eq!(axes(&k, &c), vec![vec![was[0][0], (40, 33.0), was[0][1]], vec![was[1][0], (40, 44.0), was[1][2]]]);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(axes(&k, &c), was);
    for v in [json!([null, 44]), json!([here, 44])] {
        let o = edit(json!({"target": c, "param": "position", "at": "40f", "v": v}));
        assert_eq!((axes(&k, &c)[0].clone(), axes(&k, &c)[1][1]), (was[0].clone(), (40, 44.0)), "{o}");
        k.ok("history", json!({"op": "undo"}));
    }
    edit(json!({"target": c, "param": "position", "at": "40f", "to": "60f", "v": [7, 8]}));
    assert_eq!(axes(&k, &c), vec![vec![was[0][0], (60, 7.0), was[0][1]], vec![was[1][0], (60, 8.0), was[1][2]]]);
    k.ok("history", json!({"op": "undo"}));
    // what is taken away is taken away where it is
    let o = edit(json!({"target": c, "param": "position", "at": "40f", "remove": true, "v": [1, 2]}));
    assert!(!o["warnings"].to_string().contains("position_x"), "{o}");
    assert_eq!(axes(&k, &c), vec![was[0].clone(), vec![was[1][0], was[1][2]]]);
}
/// An axis without any keyframe has a number: that is what is set, and it is said. Handles of an axis that has no keyframe there are left out with a word.
#[test]
fn an_axis_without_keyframes_and_handles_that_go_nowhere() {
    let (k, c) = moving("m5-number");
    let o = k.ok("keyframe", json!({"op": "ease", "target": c, "param": "position", "at": "40f", "handles": {"out": [10, 20]}}));
    assert!(o["warnings"].to_string().contains("position_x") && o["warnings"].to_string().contains("handles"), "{o}");
    let o = k.ok("keyframe", json!({"op": "edit", "edits": [{"target": c, "param": "position", "at": "40f", "handles": {"out": [10, 20]}}]}));
    assert!(o["warnings"].to_string().contains("position_x") && o["warnings"].to_string().contains("handles"), "{o}");
    let o = k.ok("keyframe", json!({"op": "edit", "edits": [{"target": c, "param": "position", "at": "40f", "handles": {"out": [null, 20]}}]}));
    assert!(!o["warnings"].to_string().contains("handles"), "{o}");
    k.ok("keyframe", json!({"op": "clear", "target": c, "param": "position_x"}));
    assert!(axes(&k, &c)[0].is_empty());
    let o = k.ok("keyframe", json!({"op": "edit", "edits": [{"target": c, "param": "position", "at": "40f", "v": [-55, 10]}]}));
    assert!(o["warnings"].to_string().contains("position_x") && axes(&k, &c)[0].is_empty(), "{o}");
    let p = k.p();
    let x = p.active().unwrap().clip(c[5..].parse().unwrap()).unwrap().clone();
    for f in [0, 40, 99] {
        assert_eq!(x.video.value(schemas::clip_video(), "position", x.local_time(x.start + FrameRate::new(25, 1).from_frame(f)))[0], -55.0);
    }
    assert_eq!(axes(&k, &c)[1][1], (40, 10.0));
}
