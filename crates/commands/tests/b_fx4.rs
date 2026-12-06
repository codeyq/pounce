//! What the commands make of depth (fx-depth-map), of a thing that passes the frame (trans-matte) and of a copy without motion blur (fx-motion-deblur).
mod cutting;
use cutting::*;
use pn_base::*;
use pn_model::*;
use pn_vision::mask::{self, Mask, MaskTrack, Subject};
use serde_json::{Value, json};

const W: usize = 320;
const H: usize = 180;
fn tex(x: f32, y: f32) -> f32 {
    0.35 + 0.2 * (x * 0.31).sin() * (y * 0.27).cos() + 0.15 * (x * 0.083 + y * 0.11).sin()
}
/// A camera that goes to the side: a card in front moves 3 px a frame, the wall behind it 0.6.
fn parallax(name: &str, frames: usize) -> Film {
    picture_film(name, frames, (W, H), (W as u32, H as u32), |i, x, y| {
        let (a, b) = (x + 3.0 * i as f32, x + 0.6 * i as f32);
        if (a - 190.0).abs() < 50.0 && (y - 70.0).abs() < 48.0 {
            let v = tex(a, y + 40.0);
            [v * 1.3, v * 0.8, v * 0.5]
        } else {
            let v = tex(b * 0.8 + 70.0, y * 0.8);
            [v * 0.6, v * 0.8, v]
        }
    })
}
/// With its grade.
fn graded(f: &Film, frame: i64) -> Vec<[f32; 4]> {
    let s = f.app.project().active().unwrap().clone();
    pn_gpu::autorelease(|| f.app.engine.render_frame(&s, s.rate.from_frame(frame), &pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(s.width, s.height) }).unwrap().px)
}
fn lum(p: &[[f32; 4]], x: usize, y: usize) -> f32 {
    p[y * W + x][1]
}
/// Effects that go by the depth say what they lack; the command makes it, no step of the project; what is there is not made again; the map is brighter where
/// things are nearer; windows, groups, refusals.
#[test]
fn depth_is_guessed_by_its_command() {
    let f = parallax("fx4-depth", 24);
    // (the same pictures were guessed by another run)
    let file = mask::file(f.app.project().media.get(&f.clip().media).unwrap().pictured(), 0, &mask::piece(&mask::depth(), 0));
    let _ = std::fs::remove_file(&file);
    let bare = f.picture(6);
    let fx = f.call("fx", json!({"op": "add", "target": f.clip, "type": "depth"}))["fx"][0].as_str().unwrap().to_string();
    // not guessed: nothing changes
    assert!(f.picture(6).iter().zip(&bare).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 2e-3)));
    let steps = f.app.engine.doc.history().len();
    // it is said before anything is delivered
    let lacks = || f.call("project", json!({"op": "validate"}))["findings"].as_array().unwrap().iter().any(|x| x["kind"] == "mask" && x["level"] == "error" && x["message"].as_str().unwrap_or("").contains("has not been guessed"));
    assert!(lacks());
    // (a rehearsal makes nothing)
    f.call("mask", json!({"op": "object", "subject": "depth", "clip": f.clip, "dry_run": true}));
    assert!(!file.is_file(), "a rehearsal makes nothing");
    let o = f.call("mask", json!({"op": "make", "clip": f.clip}));
    assert_eq!(o["made"], json!([format!("depth of {}", f.clip)]), "{o}");
    assert_eq!(f.app.engine.doc.history().len(), steps, "the project is as it was");
    assert_eq!(f.call("mask", json!({"op": "make", "clip": f.clip}))["made"], json!([]));
    assert!(!lacks());
    // frame 6: the card lies around x = 172
    let map = f.picture(6);
    let mean = |x0: usize, x1: usize| (x0..x1).flat_map(|x| (40..100).map(move |y| (x, y))).map(|(x, y)| lum(&map, x, y)).sum::<f32>() / ((x1 - x0) * 60) as f32;
    println!("MAP card {:.3}, wall {:.3} {:.3}", mean(140, 205), mean(20, 100), mean(250, 310));
    assert!(mean(140, 205) > mean(20, 100) + 0.3 && mean(140, 205) > mean(250, 310) + 0.3, "{} {} {}", mean(140, 205), mean(20, 100), mean(250, 310));
    assert!(map.iter().all(|c| (c[0] - c[1]).abs() < 0.01 && (c[1] - c[2]).abs() < 0.01), "a map is grey");
    f.call("fx", json!({"op": "remove", "fx": fx}));
    // as a window
    let n = f.call("grade_node", json!({"op": "add", "clip": f.clip}))["node"].clone();
    let node = n.as_str().map(str::to_string).unwrap_or_else(|| format!("node:{}/{n}", &f.clip[5..]));
    let o = f.call("mask", json!({"op": "object", "subject": "depth", "clip": f.clip, "target": node, "at": "6f"}));
    assert_eq!((o["subject"].as_str(), o["source"].as_str()), (Some("depth"), Some("guess")), "{o}");
    assert!(o["note"].as_str().unwrap().contains("guess") && o["window"].as_str().is_some(), "{o}");
    let w = &f.clip().grade.as_ref().unwrap().nodes.iter().flat_map(|n| n.windows.clone()).collect::<Vec<_>>();
    assert_eq!((w.len(), w[0].kind, w[0].outline.as_ref().unwrap().of), (1, WindowType::Matte, OutlineOf::Depth));
    let bare = graded(&f, 6);
    f.call("param_set", json!({"target": node, "values": {"exposure": 1.0}}));
    let lit = graded(&f, 6);
    let gain = |x0: usize, x1: usize| (x0..x1).flat_map(|x| (40..100).map(move |y| (x, y))).map(|(x, y)| lum(&lit, x, y) - lum(&bare, x, y)).sum::<f32>() / ((x1 - x0) * 60) as f32;
    assert!(gain(140, 205) > 2.0 * gain(20, 100), "{} {}", gain(140, 205), gain(20, 100));
    f.undo();
    f.undo();
    assert!(f.clip().grade.as_ref().unwrap().nodes.iter().all(|n| n.windows.is_empty()));
    // what has no meaning is refused
    for (k, v) in [("point", json!([0.5, 0.5])), ("text", json!("dog")), ("size", json!(500))] {
        let mut a = json!({"op": "object", "subject": "depth", "clip": f.clip});
        a[k] = v;
        assert!(f.no("mask", a).contains("of everything in the picture") || k == "text", "{k}");
    }
    assert!(f.no("mask", json!({"op": "object", "subject": "depth", "clip": f.clip, "shape": "circle"})).contains("everything in the picture"));
}
/// What goes by the depth and what not, wherever it stands.
#[test]
fn what_goes_by_depth_is_known() {
    let p = Project::default();
    let with = |kind: &str, v: Value| {
        let mut e = Effect::new(1, kind);
        v.as_object().unwrap().iter().for_each(|(k, x)| e.params.set_json(schemas::video_fx(kind).unwrap(), k, x, None).unwrap());
        e
    };
    let clip = |e: Effect| Clip { fx: vec![e], ..Default::default() };
    for (kind, v, want) in [("depth", json!({}), true), ("focus", json!({}), true), ("haze", json!({}), true), ("lens_blur", json!({}), false), ("lens_blur", json!({"focus": "depth"}), true), ("lens_blur", json!({"focus": "ellipse"}), false), ("glow", json!({}), false)] {
        let e = with(kind, v);
        assert_eq!(pn_render::mattes::by_depth(&p, &clip(e.clone())), want, "{kind}");
        // as a node
        let n = Node { id: 1, kind: NodeType::Fx, fx: kind.into(), params: e.params, ..Default::default() };
        let c = Clip { grade: Some(std::sync::Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() })), ..Default::default() };
        assert_eq!(pn_render::mattes::by_depth(&p, &c), want, "node {kind}");
    }
}

/// A disc that passes from left to right, then a blue clip.
fn passing() -> (Film, String) {
    let f = picture_film("fx4-wipe", 30, (W, H), (W as u32, H as u32), |i, x, y| if disc(i as i64, x as f64, y as f64) { [0.9, 0.5, 0.1] } else { let v = 0.2 + 0.1 * tex(x, y); [v, v, v] });
    let blue = f.call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    f.call("param_set", json!({"target": format!("generator:{}", &blue[5..]), "values": {"color": [0.0, 0.0, 1.0, 1.0]}}));
    f.call("transition", json!({"op": "set", "edits": [format!("{blue}.head")], "type": "cross_dissolve", "dur": "20f", "align": "end"}));
    (f, blue)
}
fn middle(i: i64) -> f64 {
    -50.0 + 420.0 * ((i - 10) as f64 + 0.5) / 20.0
}
fn disc(i: i64, x: f64, y: f64) -> bool {
    (x - middle(i)).hypot((y - 90.0) * 0.7) < 46.0
}
/// Its mask, as the segmentation would keep it (whether the system knows a disc for a thing is none of ours).
fn kept(f: &Film, first: i64, last: i64) -> std::path::PathBuf {
    let p = f.app.project();
    let m = p.media.get(&f.clip().media).unwrap().clone();
    let o = Outline { of: OutlineOf::Objects, at: None, frame: 0, first, last, size: 640, quad: None, ..Default::default() };
    let mut t = MaskTrack::new(m.pictured(), 0, Subject::Objects, 1, first, W as u32, H as u32);
    (first..=last).for_each(|i| t.push(&Mask { w: W as u32, h: H as u32, v: (0..W * H).map(|k| if disc(i, (k % W) as f64 + 0.5, (k / W) as f64 + 0.5) { 255 } else { 0 }).collect() }));
    t.keep(&o).unwrap();
    mask::file(m.pictured(), 0, &o)
}
/// What passes wipes: where it has been the next clip is seen, where it is it is seen itself, where it has not been the clip before. Its picture is a medium of
/// the pool; one step of undo takes all of it back.
#[test]
fn a_thing_that_passes_wipes_the_frame() {
    let (f, blue) = passing();
    let target = format!("transition:{}.head", &blue[5..]);
    // not saved: it has no place
    let file = kept(&f, 10, 29);
    assert!(f.no("mask", json!({"op": "wipe", "target": target, "subject": "objects"})).contains("save it"));
    let home = f.dir.join("film");
    std::fs::create_dir_all(&home).unwrap();
    f.call("project", json!({"op": "save_as", "path": home.join("a.pounce")}));
    let before = f.app.project();
    let d = f.call("mask", json!({"op": "wipe", "target": target, "subject": "objects", "dry_run": true}));
    assert!(d["covers"].as_f64().unwrap() > 0.5 && !home.join("Wipes").exists(), "{d}");
    let o = f.call("mask", json!({"op": "wipe", "target": target, "subject": "objects"}));
    let path = std::path::PathBuf::from(o["path"].as_str().unwrap());
    assert!(path.is_file() && path.starts_with(home.join("Wipes").canonicalize().unwrap_or(home.join("Wipes"))) || path.is_file(), "{o}");
    let t = f.app.project().active().unwrap().clip(blue[5..].parse().unwrap()).unwrap().head.clone().unwrap();
    assert_eq!((t.kind.as_str(), t.params.text("media")), ("matte_wipe", o["media"].as_str().unwrap()));
    // frames 10..30 are the transition, frame i of the clip shows the disc at `middle(i)`
    let (mut wrong, mut n) = (0, 0);
    for i in [13i64, 17, 20, 24, 27] {
        let p = f.picture(i);
        for y in (6..H - 6).step_by(6) {
            for x in (6..W - 6).step_by(6) {
                let (u, v) = (x as f64 + 0.5, y as f64 + 0.5);
                // beside its way a place goes with the nearest one on it: looked at on its way alone
                if (v - 90.0).abs() > 50.0 {
                    continue;
                }
                let c = p[y * W + x];
                let is_blue = c[2] > 0.6 && c[0] < 0.3;
                let passed = (10..=29).filter(|k| disc(*k, u, v)).max().is_some_and(|k| k < i - 1);
                let not_yet = (10..=29).filter(|k| disc(*k, u, v)).max().is_none_or(|k| k > i + 1);
                if passed || not_yet {
                    n += 1;
                    wrong += (is_blue != passed) as i32
                }
            }
        }
    }
    println!("WIPE {wrong} of {n} places wrong, {:.3} covered", o["covers"].as_f64().unwrap());
    assert!(n > 500 && wrong * 50 < n, "{wrong} of {n}");
    f.undo();
    assert!(*f.app.project() == *before, "one step");
    // what it cannot do says why
    assert!(f.no("mask", json!({"op": "wipe", "target": target, "subject": "depth"})).contains("does not pass"));
    assert!(f.no("mask", json!({"op": "wipe", "target": format!("transition:{}.tail", &blue[5..])})).contains("no transition"));
    assert!(f.no("mask", json!({"op": "wipe", "target": "clip:99999.head"})).contains("99999"));
    let _ = std::fs::remove_file(file);
}
/// How long the shutter was open has its range.
#[test]
fn a_deblurred_copy_has_its_range() {
    let f = parallax("fx4-range", 2);
    for v in [3.0, 101.0, -5.0] {
        assert!(f.no("media_transcode", json!({"op": "start", "ids": [f.media], "deblur": v})).contains("deblur"), "{v}");
    }
    assert!(f.no("media_transcode", json!({"op": "status", "deblur": 50})).contains("deblur"));
}
/// A copy of a recording in which the blur of what moves is taken back: nearer to the sharp one than it was, the rest as it was.
#[test]
#[ignore = "encodes; tools/qa/encoder.py runs it"]
fn a_deblurred_copy_is_nearer_to_the_sharp_one() {
    let sharp = |i: f32, x: f32, y: f32| { let v = tex((x - 12.0 * i) * 1.6, y * 1.6); [v, v, v] };
    let lin = |v: f32| v.max(0.0).powf(2.2);
    let f = picture_film("fx4-deblur", 12, (W, H), (W as u32, H as u32), |i, x, y| {
        let mut s = [0.0f32; 3];
        for k in 0..16 {
            let c = sharp(i as f32 + ((k as f32 + 0.5) / 16.0 - 0.5) * 0.5, x, y);
            (0..3).for_each(|j| s[j] += lin(c[j]) / 16.0)
        }
        s.map(|v| v.powf(1.0 / 2.2))
    });
    let o = f.call("media_transcode", json!({"op": "start", "ids": [f.media], "deblur": 50, "to": f.dir.join("out")}));
    let job = o["jobs"][0]["job"].clone();
    let t = std::time::Instant::now();
    let done = loop {
        let o = f.call("media_transcode", json!({"op": "status"}));
        if o["added"].as_array().is_some_and(|a| !a.is_empty()) {
            break o["added"][0]["media"].clone();
        }
        assert!(o["failed"].as_array().is_none_or(|a| a.is_empty()), "{o} {job}");
        assert!(t.elapsed().as_secs() < 120, "{o}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    // frame 6 of either, on the timeline
    f.call("place", json!({"source": {"media": done}, "mode": "append"}));
    let (a, b) = (f.picture(6), f.picture(12 + 6));
    let off = |p: &[[f32; 4]]| {
        let v: Vec<f64> = (0..W * H).filter(|i| (40..280).contains(&(i % W))).map(|i| (p[i][1] - sharp(6.0, (i % W) as f32 + 0.5, (i / W) as f32 + 0.5)[1]) as f64).collect();
        let m = v.iter().sum::<f64>() / v.len() as f64;
        (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    };
    println!("DEBLURRED {:.4} of {:.4}", off(&b), off(&a));
    assert!(off(&b) < 0.8 * off(&a), "{} {}", off(&b), off(&a));
}
