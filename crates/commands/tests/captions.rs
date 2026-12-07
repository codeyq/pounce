//! Subtitles: tracks that hold through every edit and through a file, pictures in wide and tall frames, what leaves with a render.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

const R: FrameRate = FrameRate::new(25, 1);
fn kit(name: &str, size: [u32; 2], secs: u32) -> Kit {
    let k = empty(name);
    k.app.engine.doc.reset(Project { name: "T".into(), ..Default::default() });
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": size}));
    k.ok("color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": secs.to_string(), "params": {"color": "#70807a"}}, "mode": "append"}));
    k
}
fn seq(k: &Kit) -> SequenceRef {
    k.p().active().unwrap().clone()
}
/// Captions of every track: from, to (frames), text.
fn state(s: &Sequence) -> Vec<Vec<(i64, i64, String)>> {
    let one = |c: &ClipRef| (s.rate.to_frame(c.start), s.rate.to_frame(c.end()), c.gen_params.text("text").to_string());
    s.subs.iter().map(|t| t.clips.iter().map(one).collect()).collect()
}
/// What has to be true of subtitle tracks after anything.
fn check(k: &Kit, what: &str) {
    let p = k.p();
    let bad = pn_model::validate::validate(&p);
    assert!(bad.is_empty(), "{what}: {bad:?}");
    let s = p.active().unwrap();
    for t in &s.subs {
        for c in t.clips.iter() {
            let f = s.rate.frame_dur().0;
            assert!(c.start.0 >= 0 && c.dur.0 >= f && c.start.0 % f == 0 && c.dur.0 % f == 0, "{what}: {:?} {:?}", c.start, c.dur);
            assert!(c.kind == ClipKind::Title, "{what}: {:?}", c.kind);
        }
        for w in t.clips.windows(2) {
            assert!(w[0].end() <= w[1].start, "{what}: {} and {} lie over each other", w[0].gen_params.text("text"), w[1].gen_params.text("text"));
        }
    }
}

/// sub-track, sub-edit: timed captions on tracks of their own with a language, a look and an eye; edited like clips, whatever is done no two lie over
/// each other and none lasts nothing; what is refused changes nothing; a file holds all of it.
#[test]
fn tracks_hold_through_every_edit() {
    let k = kit("caption-edits", [1920, 1080], 60);
    let items: Vec<Value> = (0..14)
        .map(|i| json!({"text": format!("第{i}条字幕，说一句不长的话 and some words {i}"), "start": 1.0 + i as f64 * 3.0, "end": 3.2 + i as f64 * 3.0}))
        .collect();
    k.ok("subtitle", json!({"op": "add_many", "items": items}));
    k.ok("track", json!({"op": "add", "kind": "subtitle", "name": "English"}));
    let items: Vec<Value> =
        (0..10).map(|i| json!({"text": format!("Line {i} of the other language"), "start": 1.2 + i as f64 * 4.0, "end": 4.0 + i as f64 * 4.0})).collect();
    k.ok("subtitle", json!({"op": "add_many", "items": items, "track": "S2"}));
    k.ok("subtitle", json!({"op": "language", "track": "S1", "language": "zh-Hans"}));
    k.ok("subtitle", json!({"op": "language", "track": "S2", "language": "en"}));
    k.ok("subtitle", json!({"op": "style", "track": "S2", "values": {"size": 40, "color": "#ffe14d"}}));
    k.ok("track", json!({"op": "set", "track": "S2", "values": {"muted": true}}));
    check(&k, "made");
    let first = seq(&k);
    let heads = |s: &Sequence| s.subs.iter().map(|t| (t.language.clone(), t.style.clone(), t.muted, t.name.clone())).collect::<Vec<_>>();
    assert_eq!(heads(&first).iter().map(|h| h.0.as_str()).collect::<Vec<_>>(), ["zh-Hans", "en"]);
    let mut seed = 7u64;
    let mut rnd = |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let (mut done, mut refused) = (std::collections::BTreeMap::<String, u32>::new(), std::collections::BTreeMap::<String, u32>::new());
    for step in 0..700 {
        let s = seq(&k);
        let all: Vec<Id> = s.subs.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
        if all.len() < 6 {
            assert!(k.app.engine.doc.undo());
            continue;
        }
        let one = all[rnd(all.len() as u64) as usize];
        let c = format!("clip:{one}");
        let (ti, at) = s.subs.iter().enumerate().find_map(|(i, t)| t.index_of(one).map(|n| (i, n))).unwrap();
        let next = s.subs[ti].clips.get(at + 1).map(|c| format!("clip:{}", c.id));
        let clip = s.clip(one).unwrap().clone();
        let frames = |n: i64| format!("{n}f");
        let by = frames(rnd(121) as i64 - 60);
        let inside = R.to_frame(clip.start) + rnd(R.to_frame(clip.dur).max(1) as u64) as i64;
        let (tool, mut a): (&str, Value) = match rnd(26) {
            0 => ("edit", json!({"op": "move", "clips": [c], "dt": by, "mode": "overwrite"})),
            1 => ("edit", json!({"op": "move", "clips": [c], "dt": by, "mode": "insert"})),
            2 => ("edit", json!({"op": "nudge", "clips": [c], "dt": frames(rnd(5) as i64 - 2)})),
            3 => ("edit", json!({"op": "split", "at": frames(inside), "clips": [c]})),
            4 => ("edit", json!({"op": "delete", "clips": [c]})),
            5 => ("edit", json!({"op": "ripple_delete", "clips": [c]})),
            6 => ("edit", json!({"op": "duplicate", "clips": [c], "dt": by})),
            7 => ("edit", json!({"op": "insert_gap", "at": frames(inside), "dur": frames(1 + rnd(20) as i64)})),
            8 => ("trim", json!({"op": "resize", "clip": c, "edge": "head", "delta": by})),
            9 => ("trim", json!({"op": "resize", "clip": c, "edge": "tail", "delta": by})),
            10 => ("trim", json!({"op": "resize", "clip": c, "edge": "tail", "delta": by, "overwrite": true})),
            11 => ("trim", json!({"op": "ripple", "clip": c, "edge": "tail", "delta": by})),
            12 => ("trim", json!({"op": "roll", "clip": c, "delta": frames(rnd(21) as i64 - 10)})),
            13 => ("trim", json!({"op": "slide", "clip": c, "delta": frames(rnd(21) as i64 - 10)})),
            14 => ("subtitle", json!({"op": "split", "clips": [c], "at": frames(inside)})),
            15 => match &next {
                Some(n) => ("subtitle", json!({"op": "merge", "clips": [c, n]})),
                None => ("subtitle", json!({"op": "split", "clips": [c]})),
            },
            16 => ("subtitle", json!({"op": "shift", "clips": [c], "by": by})),
            17 => ("subtitle", json!({"op": "shift", "clips": [c], "by": by, "ripple": true})),
            18 => ("subtitle", json!({"op": "snap", "clips": [c], "to": "edits", "within": 2.0})),
            19 => ("subtitle", json!({"op": "set", "clips": [c], "start": frames(rnd(1500) as i64), "end": frames(rnd(1500) as i64)})),
            20 => ("subtitle", json!({"op": "fix", "track": format!("S{}", ti + 1)})),
            21 => ("subtitle", json!({"op": "replace", "find": "a", "with": "长长的替换文字"})),
            22 => ("subtitle", json!({"op": "add", "text": format!("新的 {step}"), "at": frames(rnd(1400) as i64), "dur": frames(1 + rnd(90) as i64), "track": format!("S{}", ti + 1)})),
            23 => ("edit", json!({"op": "close_all_gaps", "track": format!("S{}", ti + 1)})),
            24 => ("edit", json!({"op": "extract", "from": frames(inside), "to": frames(inside + 1 + rnd(30) as i64), "tracks": [format!("S{}", ti + 1)]})),
            _ => ("edit", json!({"op": "lift", "from": frames(inside), "to": frames(inside + 1 + rnd(30) as i64)})),
        };
        if rnd(9) == 0 {
            // steps back and forward are edits too
            if rnd(2) == 0 { k.app.engine.doc.undo() } else { k.app.engine.doc.redo() };
            check(&k, &format!("{step}: undo"));
        }
        a["label"] = json!("step");
        let was = serde_json::to_value(&*k.p()).unwrap();
        let name = format!("{tool} {}", a["op"].as_str().unwrap());
        match k.run(tool, a.clone()) {
            Ok(_) => *done.entry(name.clone()).or_default() += 1,
            Err(e) => {
                assert!(!format!("{e:#}").is_empty());
                *refused.entry(name.clone()).or_default() += 1;
                let now = serde_json::to_value(&*k.p()).unwrap();
                assert!(was == now, "{step}: {tool} {a} was refused and changed something: {e:#}");
            }
        }
        check(&k, &format!("{step}: {tool} {a}"));
        assert_eq!(heads(&seq(&k)), heads(&first), "{step}: {name}");
        if step % 100 == 99 {
            // through a file
            let text = serialize::project_bytes(&k.p(), None).unwrap();
            let q = serialize::project_from_str(&text, None).unwrap();
            let s = q.active().unwrap();
            assert!(state(s) == state(&seq(&k)) && heads(s) == heads(&first), "{step}: the file");
            assert!(serialize::project_bytes(&q, None).unwrap() == text, "{step}: written again");
        }
    }
    println!("done {done:?}\nrefused {refused:?}");
    assert!(done.len() >= 18, "most of them can be done: {done:?}");
    // what is not shown is not in the picture
    // (of several tracks the one that is meant is named)
    assert!(k.no("subtitle", json!({"op": "clear"})).contains("give track"));
    for t in (1..=seq(&k).subs.len()).map(|i| format!("S{i}")) {
        k.ok("subtitle", json!({"op": "clear", "track": t}));
    }
    k.ok("subtitle", json!({"op": "add", "text": "one", "at": 1.0, "dur": "2", "track": "S1"}));
    k.ok("subtitle", json!({"op": "add", "text": "two", "at": 1.0, "dur": "2", "track": "S2"}));
    let both = |a: bool, b: bool| {
        k.ok("track", json!({"op": "set", "track": "S1", "values": {"muted": !a}}));
        k.ok("track", json!({"op": "set", "track": "S2", "values": {"muted": !b}}));
        k.pictures(&[50]).remove(0)
    };
    let (none, x, y, z) = (both(false, false), both(true, false), both(false, true), both(true, true));
    assert!(none != x && none != y && x != y && z != x && z != y);
}

/// What a picture has to show, made without subtitle tracks: title clips whose every parameter is said here.
fn said(name: &str, size: [u32; 2], list: &[(&str, Value)]) -> pn_media::Image {
    let k = kit(name, size, 10);
    for (text, values) in list {
        let mut v = json!({"weight": 500, "valign": "bottom", "stroke_width": 2.5, "stroke_color": "#000000", "shadow": true, "shadow_blur": 6,
            "shadow_offset": [0, 4], "shadow_color": "#00000099", "shadow_strength": 100, "second_weight": 0, "second_opacity": 82});
        v["max_width"] = json!(if size[0] < size[1] { 0.72 } else { 0.9 });
        for (n, x) in values.as_object().unwrap() {
            v[n] = x.clone()
        }
        k.ok("title", json!({"op": "add", "text": text, "at": 0.0, "dur": "4", "values": v}));
    }
    k.app.engine.render_frame(&seq(&k), Time::from_secs(1.0), &pn_render::RenderOpts::new(size[0], size[1])).unwrap()
}
/// Largest difference (of 255) of a picture from what it has to show. A right one has none: the same letters are drawn by the same code (measured 0 in
/// every render and in every wide pair; 6 in tall pairs, where `pair` measures in a frame of 607 pixels for 607.5 and the first language is a 43rd of a
/// pixel off: 12 is twice that). A wrong one is another letter somewhere, black, white or yellow where it should not be: what is missing differs
/// by 143, the colour of the second language by 178, a size that is 7 % off by 209, another language by 242. 100 lies below all of them.
/// Counts of pixels say less: the yellow of a tall pair is 83 pixels when it is right, 124 when it is 9 % too large and 29 in the other language.
const RIGHT: i32 = 12;
const WRONG: i32 = 100;
/// (largest difference of 255, pixels that differ by more than 40 of 255).
fn apart(a: &pn_media::Image, b: &pn_media::Image) -> (i32, usize) {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let d = |x: &[f32; 4], y: &[f32; 4]| (0..3).map(|c| ((x[c] - y[c]).abs() * 255.0).round() as i32).max().unwrap();
    let v: Vec<i32> = a.px.iter().zip(&b.px).map(|(x, y)| d(x, y)).collect();
    (*v.iter().max().unwrap(), v.iter().filter(|d| **d > 40).count())
}
fn yellow(i: &pn_media::Image) -> usize {
    i.px.iter().filter(|p| p[0] > 0.9 && p[1] > 0.8 && p[2] < 0.5).count()
}
fn white(i: &pn_media::Image) -> usize {
    i.px.iter().filter(|p| p[..3].iter().all(|v| *v > 0.97)).count()
}

const STORED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
fn system() -> String {
    let o = std::process::Command::new("/usr/bin/sw_vers").arg("-buildVersion").output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}
/// sub-style: captions in wide and tall frames look as the stored pictures (of one macOS: they hold its fonts): the built-in look, the looks of a
/// track, regions, balanced lines, and what single captions say over their track. POUNCE_WRITE=1 writes them.
#[test]
fn captions_look_as_stored() {
    let write = std::env::var_os("POUNCE_WRITE").is_some();
    let dir = std::path::Path::new(STORED);
    let known = std::fs::read_to_string(dir.join("system.txt")).unwrap_or_default();
    if !write && known.trim() != system() {
        eprintln!("pictures of {}, this is {}: not compared", known.trim(), system());
    }
    let mut worst = (0, String::new());
    for (shape, size) in [("16x9", [640u32, 360u32]), ("9x16", [360, 640])] {
        let k = kit(&format!("caption-looks-{shape}"), size, 30);
        let texts = ["清晨的湖面像一面镜子", "我们沿着岸边慢慢走，谁也没有说话，因为那一刻实在太安静了", "Two lines of English\nand the second one", "混排 with 2026 年，标点。"];
        let items: Vec<Value> = texts.iter().enumerate().map(|(i, t)| json!({"text": t, "start": i as f64 * 2.0, "end": i as f64 * 2.0 + 1.8})).collect();
        k.ok("subtitle", json!({"op": "add_many", "items": items}));
        let id = |i: usize| format!("clip:{}", seq(&k).subs[0].clips[i].id);
        let mut own = 0;
        let looks: Vec<(&str, Vec<Value>)> = vec![
            ("plain", vec![]),
            ("boxed", vec![json!({"op": "style", "preset": "boxed"})]),
            ("top", vec![json!({"op": "style", "preset": "plain", "region": "top_left"})]),
            ("serif", vec![json!({"op": "style", "region": "bottom", "values": {"font": "Songti SC", "weight": 700, "size": 60, "color": "#ffe14d", "stroke_width": 4, "shadow": false, "max_width": 0.6}})]),
            ("even", vec![json!({"op": "style", "values": {"line_balance": "even"}})]),
            ("fill", vec![json!({"op": "style", "values": {"line_balance": "fill"}})]),
            // single ones over the track
            (
                "own",
                vec![
                    json!({"op": "clip_style", "clips": [id(0)], "values": {"color": "#33aaff", "size": 90}}),
                    json!({"op": "clip_style", "clips": [id(1)], "region": "middle", "values": {"box": true, "box_color": "#1b2a41"}}),
                ],
            ),
        ];
        for (look, steps) in looks {
            for a in steps {
                k.ok("subtitle", a);
            }
            for i in 0..texts.len() {
                // the rest of the looks on two of them
                if look != "plain" && look != "own" && !(1..3).contains(&i) {
                    continue;
                }
                let s = seq(&k);
                let t = Time::from_secs(i as f64 * 2.0 + 0.8);
                let img = k.app.engine.render_frame(&s, t, &pn_render::RenderOpts::new(size[0], size[1])).unwrap();
                let name = format!("captions-{shape}-{look}-{i}.png");
                if write {
                    std::fs::create_dir_all(dir).unwrap();
                    std::fs::write(dir.join("system.txt"), system()).unwrap();
                    pn_media::save_image(&dir.join(&name), &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
                } else if known.trim() == system() {
                    let was = pn_media::load_image(&dir.join(&name)).unwrap_or_else(|e| panic!("{name}: {e:#}"));
                    assert_eq!((was.w, was.h), (img.w, img.h));
                    let d = was.px.iter().zip(&img.px).map(|(a, b)| (0..3).map(|c| ((a[c] - b[c]).abs() * 255.0).round() as i32).max().unwrap()).max().unwrap();
                    if d > worst.0 {
                        worst = (d, name.clone())
                    }
                    assert!(d <= 2, "{name}: {d} of 255");
                }
                // a caption's own colour is in the picture, the colour of its track is not
                if look == "own" && i == 0 {
                    own = img.px.iter().filter(|p| p[2] > 0.95 && p[0] < 0.3).count();
                    assert_eq!(yellow(&img), 0, "{shape}");
                }
            }
        }
        // taken away, the track's look is back
        k.ok("subtitle", json!({"op": "clip_style", "clips": [id(0)], "reset": true}));
        let img = k.app.engine.render_frame(&seq(&k), Time::from_secs(0.8), &pn_render::RenderOpts::new(size[0], size[1])).unwrap();
        // right: the colour of the track in letters of two thirds of the size (60, not 90), which is 0.44 of the area, and not a pixel of the caption's
        // own colour (measured 386 of 1123 and 371 of 1170, and 0). Were its own look lost before, there would have been none of its colour; were it
        // kept now, none of the track's; were its size kept, as many as before
        let (blue, track) = (img.px.iter().filter(|p| p[2] > 0.95 && p[0] < 0.3).count(), yellow(&img));
        println!("{shape}: own colour {own} pixels, then the track's {track}");
        assert!(blue == 0 && track > 0 && own as f64 > 1.5 * track as f64, "{shape}: {own} {track} {blue}");
    }
    println!("the most: {} of 255 {}", worst.0, worst.1);
}
/// sub-style: each thing that a look can say, one at a time, in wide and tall frames: a track that says it has another picture, a single caption that says
/// it has the very same one whatever its track says instead, and loses it with a reset. A property that is ignored on either makes one of these false.
#[test]
fn each_look_on_a_track_and_on_a_caption() {
    for size in [[640u32, 360u32], [360, 640]] {
        let k = kit(&format!("caption-each-{}", size[0]), size, 10);
        k.ok("subtitle", json!({"op": "add", "text": "我们沿着岸边慢慢走，谁也没有说话，因为那一刻实在太安静了", "at": 0.0, "dur": "4"}));
        let c = format!("clip:{}", seq(&k).subs[0].clips[0].id);
        let shown = || k.app.engine.render_frame(&seq(&k), Time::from_secs(1.0), &pn_render::RenderOpts::new(size[0], size[1])).unwrap();
        let track = |v: Value| {
            k.ok("subtitle", v);
        };
        let one = |mut v: Value| {
            (v["op"], v["clips"]) = (json!("clip_style"), json!([c]));
            k.ok("subtitle", v);
        };
        let as_new = k.p();
        let back = |p: &ProjectRef| k.app.engine.doc.reset(Project::clone(p));
        let styles: [(&str, Value, Value); 12] = [
            ("font", json!("Songti SC"), json!("Kaiti SC")),
            ("weight", json!(900), json!(300)),
            ("size", json!(60), json!(30)),
            ("color", json!("#33aaff"), json!("#ffe14d")),
            ("stroke_width", json!(7), json!(0)),
            ("stroke_color", json!("#d4145a"), json!("#ffffff")),
            ("shadow", json!(false), json!(true)),
            ("shadow_blur", json!(40), json!(0)),
            ("box", json!(true), json!(false)),
            ("position", json!([0.45, 0.4]), json!([0.55, 0.7])),
            ("max_width", json!(0.4), json!(0.7)),
            ("line_balance", json!("fill"), json!("even")),
        ];
        for (id, value, other) in styles {
            back(&as_new);
            if id == "line_balance" {
                // there have to be lines to balance
                track(json!({"op": "style", "values": {"max_width": 0.5}}))
            };
            let (before, without) = (k.p(), shown());
            track(json!({"op": "style", "values": {id: value}}));
            let with = shown();
            let d = apart(&with, &without);
            println!("{} {id}: {d:?}", size[0]);
            assert!(d.0 > RIGHT, "{id}: {d:?}");
            back(&before);
            one(json!({"values": {id: value}}));
            assert_eq!(apart(&shown(), &with), (0, 0), "{id}: the caption says it");
            track(json!({"op": "style", "values": {id: other}}));
            assert_eq!(apart(&shown(), &with), (0, 0), "{id}: the caption says it, the track something else");
            one(json!({"reset": true}));
            let d = apart(&shown(), &with);
            assert!(d.0 > RIGHT, "{id}: {d:?}");
        }
        // places by name: where the letters are
        back(&as_new);
        track(json!({"op": "set", "clips": [c], "text": "短的字幕"}));
        let none = kit(&format!("caption-none-{}", size[0]), size, 10);
        let blank = none.app.engine.render_frame(&seq(&none), Time::from_secs(1.0), &pn_render::RenderOpts::new(size[0], size[1])).unwrap();
        let ink = |i: &pn_media::Image| -> [f32; 4] {
            let mut b = [1.0f32, 1.0, 0.0, 0.0];
            for (n, _) in i.px.iter().zip(&blank.px).enumerate().filter(|(_, (a, b))| (0..3).any(|c| (a[c] - b[c]).abs() > 0.15)) {
                let (x, y) = ((n as u32 % i.w) as f32 / i.w as f32, (n as u32 / i.w) as f32 / i.h as f32);
                b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
            }
            b
        };
        let short = k.p();
        for (name, x, y) in [("bottom", 1, 2), ("bottom_left", 0, 2), ("bottom_right", 2, 2), ("top", 1, 0), ("top_left", 0, 0), ("top_right", 2, 0), ("middle", 1, 1)] {
            back(&short);
            track(json!({"op": "style", "region": name}));
            let (a, b) = (shown(), ink(&shown()));
            let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            let third = |v: f32| if v < 0.4 { 0 } else if v < 0.6 { 1 } else { 2 };
            assert_eq!((third(cx), third(cy)), (x, y), "{name} in {size:?}: {b:?}");
            back(&short);
            one(json!({"region": name}));
            assert_eq!(apart(&shown(), &a), (0, 0), "{name}");
            track(json!({"op": "style", "region": if name == "top" { "bottom_left" } else { "top" }}));
            assert_eq!(apart(&shown(), &a), (0, 0), "{name}");
        }
    }
}
const ZH: [&str; 2] = ["清晨的湖面像一面镜子", "我们沿着岸边慢慢走，谁也没有说话"];
const EN: [&str; 2] = ["The lake was a mirror that morning", "We walked along the shore and nobody said a word, it was that quiet"];
/// sub-bilingual: two languages one above the other, each with its look, in wide and tall frames, as stored.
#[test]
fn two_languages_look_as_stored() {
    let write = std::env::var_os("POUNCE_WRITE").is_some();
    let dir = std::path::Path::new(STORED);
    let known = std::fs::read_to_string(dir.join("system.txt")).unwrap_or_default();
    for (shape, size) in [("16x9", [640u32, 360u32]), ("9x16", [360, 640])] {
        let k = kit(&format!("caption-pair-{shape}"), size, 10);
        k.ok("subtitle", json!({"op": "add_many", "items": [{"text": ZH[0], "start": 0.0, "end": 2.0}, {"text": ZH[1], "start": 2.0, "end": 4.0}]}));
        k.ok("subtitle", json!({"op": "language", "track": "S1", "language": "zh-Hans"}));
        let o = k.ok("subtitle", json!({"op": "pair", "track": "S1", "texts": EN, "language": "en"}));
        assert_eq!(o["paired"], 2, "{o}");
        // the second language smaller and of another colour; the first keeps its own
        k.ok("subtitle", json!({"op": "style", "track": "S2", "values": {"size": 32, "color": "#ffe14d"}}));
        let s = seq(&k);
        for i in 0..2 {
            let t = Time::from_secs(i as f64 * 2.0 + 1.0);
            let place = |n: usize| pn_render::titles::measure(&s, &s.subs[n].clips[i], t, size[0], size[1]).outer;
            let (a, b) = (place(0), place(1));
            assert!(a.b() <= b.y + 6.0 || b.b() <= a.y + 6.0, "{shape} {i}: {a:?} {b:?}");
            // they stand on each other with the size that the second has now: the tallest of it touches the first but for a little
            let gap = (b.y - a.b()).max(a.y - b.b());
            assert!(i == 0 || gap < 0.03 * size[1] as f32, "{shape} {i}: {gap} {a:?} {b:?}");
            assert_eq!((s.subs[0].clips[i].start, s.subs[0].clips[i].dur), (s.subs[1].clips[i].start, s.subs[1].clips[i].dur));
            let img = k.app.engine.render_frame(&s, t, &pn_render::RenderOpts::new(size[0], size[1])).unwrap();
            // the same made of titles. The second language was broken into lines, the first stands above the tallest of it
            let en: Vec<&str> = s.subs[1].clips.iter().map(|c| c.gen_params.text("text")).collect();
            assert!(en.iter().zip(EN).all(|(a, b)| a.replace('\n', " ") == b) && en[1].contains('\n'), "{en:?}");
            let foot = if size[0] < size[1] { 0.76 } else { 0.93 };
            let (big, wide) = if size[0] < size[1] { (58, 0.72) } else { (46, 0.9) };
            let tall = en.iter().map(|t| {
                let mut p = ParamSet::default();
                for (n, v) in [("size", 32.0), ("weight", 500.0), ("max_width", wide), ("valign", 2.0)] {
                    p.set_f(schemas::title(), n, v).unwrap()
                }
                p.set_text("text", t);
                pn_render::titles::measure_params(&p, Time::ZERO, size[0] * 3, size[1] * 3).text.h / (size[1] * 3) as f32
            });
            let up = foot - tall.fold(0.0, f32::max) - 0.012;
            let (zh, en) = (ZH[i], en[i]);
            let first = |text, n: i32| (text, json!({"size": n, "position": [0.5, up], "color": "#ffffff"}));
            let second = |text, n: i32| (text, json!({"size": n, "position": [0.5, foot], "color": "#ffe14d"}));
            let made = |n: &str, l: &[(&str, Value)]| said(&format!("pair-{shape}-{i}-{n}"), size, l);
            let right = made("right", &[first(zh, big), second(en, 32)]);
            let wrong = [
                ("the second is missing", made("a", &[first(zh, big)])),
                ("the first is missing", made("b", &[second(en, 32)])),
                ("the second in the size of the first", made("c", &[first(zh, big), second(en, big)])),
                ("the second a little larger", made("d", &[first(zh, big), second(en, 35)])),
                ("both in one language", made("e", &[first(zh, big), second(zh, 32)])),
                ("the other way around", made("f", &[first(en, big), second(zh, 32)])),
                ("without its colour", made("g", &[first(zh, big), (en, json!({"size": 32, "position": [0.5, foot], "color": "#ffffff"}))])),
            ];
            let is = apart(&img, &right);
            println!("{shape} {i}: yellow {} white {}, from what is said {is:?}", yellow(&img), white(&img));
            for (n, w) in &wrong {
                let d = apart(&img, w);
                println!("    {n}: yellow {} white {}, apart {d:?}", yellow(w), white(w));
                assert!(d.0 > WRONG, "{n}: {d:?}");
            }
            assert!(is.0 <= RIGHT, "{shape} {i}: {is:?}");
            let name = format!("captions-{shape}-pair-{i}.png");
            if write {
                pn_media::save_image(&dir.join(&name), &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
            } else if known.trim() == system() {
                let was = pn_media::load_image(&dir.join(&name)).unwrap();
                let d = was.px.iter().zip(&img.px).map(|(a, b)| (0..3).map(|c| ((a[c] - b[c]).abs() * 255.0).round() as i32).max().unwrap()).max().unwrap();
                assert!(d <= 2, "{name}: {d} of 255");
            }
        }
    }
}
/// sub-deliver: subtitles in the picture of a render or not, and files beside it, one per language, with the times of the render.
#[test]
fn captions_leave_with_a_render() {
    const SIZE: [u32; 2] = [640, 360];
    let k = kit("caption-deliver", SIZE, 10);
    k.ok("subtitle", json!({"op": "add_many", "items": [{"text": "一", "start": 1.0, "end": 2.0}, {"text": "二\n行", "start": 4.0, "end": 6.0}, {"text": "三", "start": 8.0, "end": 9.0}]}));
    k.ok("track", json!({"op": "add", "kind": "subtitle"}));
    k.ok("subtitle", json!({"op": "add", "text": "two", "at": 6.0, "dur": "1", "track": "S2"}));
    k.ok("subtitle", json!({"op": "language", "track": "S1", "language": "zh-Hans"}));
    k.ok("subtitle", json!({"op": "language", "track": "S2", "language": "en"}));
    let wait = |j: &Value| loop {
        let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
        if !matches!(r["state"].as_str(), Some("queued" | "running")) {
            assert_eq!(r["state"], "done", "{r}");
            break r;
        }
    };
    let still = |name: &str, at: f64, burn: bool| {
        let out = k.dir.join(name);
        wait(&k.ok("render", json!({"op": "add", "path": out, "from": at, "to": at + 0.04, "settings": {"kind": "still", "image_format": "png16", "burn_subtitles": burn}})));
        pn_media::load_image(&out).unwrap()
    };
    let (with, without, none) = (still("a.png", 5.0, true), still("b.png", 5.0, false), still("c.png", 3.0, true));
    let diff = |a: &pn_media::Image, b: &pn_media::Image| -> Vec<(usize, usize)> {
        (0..360).flat_map(|y| (0..640).map(move |x| (x, y))).filter(|(x, y)| a.px[y * 640 + x] != b.px[y * 640 + x]).collect()
    };
    assert!(diff(&without, &none).is_empty(), "nothing is burnt in that is not asked for");
    let second = still("d.png", 6.5, true);
    // the same made of titles, and pictures that would be wrong
    let one = |text, n: i32| said(&format!("burn-{n}-{}", text == "two"), SIZE, &[(text, json!({"size": n, "position": [0.5, 0.93], "color": "#ffffff"}))]);
    for (what, is, text, other) in [("the first language", &with, "二\n行", "two"), ("the second", &second, "two", "二\n行")] {
        let d = apart(is, &one(text, 46));
        println!("{what}: {} pixels of it, from what is said {d:?}", apart(is, &without).1);
        assert!(d.0 <= RIGHT, "{what}: {d:?}");
        for (n, w) in [("missing", without.clone()), ("too small", one(text, 43)), ("too large", one(text, 49)), ("the other language", one(other, 46))] {
            let d = apart(is, &w);
            println!("    {n}: {} pixels of it, apart {d:?}", apart(&w, &without).1);
            assert!(d.0 > WRONG, "{what}, {n}: {d:?}");
        }
    }
    // files beside it, from 3 s to 8.5 s
    let out = k.dir.join("film.wav");
    wait(&k.ok("render", json!({"op": "add", "path": out, "from": 3.0, "to": 8.5, "settings": {"kind": "audio_only", "audio": "pcm24", "sidecar": "srt"}})));
    let read = |n: &str| std::fs::read_to_string(k.dir.join(n)).unwrap_or_else(|e| panic!("{n}: {e}; {:?}", std::fs::read_dir(&k.dir).unwrap().flatten().map(|f| f.file_name()).collect::<Vec<_>>()));
    assert_eq!(read("film.zh-Hans.srt").trim_end(), "1\n00:00:01,000 --> 00:00:03,000\n二\n行\n\n2\n00:00:05,000 --> 00:00:05,520\n三");
    assert_eq!(read("film.en.srt").trim_end(), "1\n00:00:03,000 --> 00:00:04,000\ntwo");
    for (kind, has) in [("vtt", "WEBVTT"), ("ass", "[Events]"), ("ttml", "<tt")] {
        let out = k.dir.join(format!("{kind}.wav"));
        wait(&k.ok("render", json!({"op": "add", "path": out, "from": 3.0, "to": 8.5, "settings": {"kind": "audio_only", "audio": "pcm24", "sidecar": kind}})));
        assert!(read(&format!("{kind}.en.{kind}")).contains(has), "{kind}");
    }
    // one track of them, hidden or not, and never two: both have words at 6.5 s
    k.ok("subtitle", json!({"op": "add", "text": "both", "at": 6.0, "dur": "1", "track": "S1"}));
    let burnt = |name: &str, s: Value| {
        let out = k.dir.join(name);
        let mut set = json!({"kind": "still", "image_format": "png16"});
        set.as_object_mut().unwrap().extend(s.as_object().unwrap().clone());
        wait(&k.ok("render", json!({"op": "add", "path": out, "from": 6.5, "to": 6.54, "settings": set})));
        pn_media::load_image(&out).unwrap()
    };
    let same = |a: &pn_media::Image, text: &'static str| apart(a, &one(text, 46)).0 <= RIGHT;
    let two = burnt("all.png", json!({}));
    assert!(!same(&two, "two") && !same(&two, "both"), "both tracks are there");
    assert!(same(&burnt("s2.png", json!({"burn_track": "S2"})), "two") && same(&burnt("s1.png", json!({"burn_track": "S1"})), "both"));
    assert!(diff(&burnt("every.png", json!({"burn_track": "all"})), &two).is_empty());
    k.ok("track", json!({"op": "set", "track": "S2", "values": {"muted": true}}));
    assert!(same(&burnt("hidden.png", json!({"burn_track": "S2"})), "two"), "one that is hidden can be named");
    assert!(same(&burnt("shown.png", json!({})), "both"), "and is not among those that show");
    k.ok("track", json!({"op": "set", "track": "S2", "values": {"muted": false}}));
    for (s, why) in [
        (json!({"burn_track": "S3"}), "S1, S2"),
        (json!({"burn_track": "V1"}), "S1, S2"),
        (json!({"burn_track": 3}), "no name"),
        (json!({"burn_track": "S1", "burn_subtitles": false}), "burn_subtitles is off"),
        (json!({"burn_track": "S1", "kind": "audio_only"}), "no picture"),
    ] {
        for op in ["add", "validate"] {
            let e = k.no("render", json!({"op": op, "path": k.dir.join("no.png"), "settings": s}));
            assert!(e.contains(why) && e.contains("burn_track"), "{s}: {e}");
        }
    }
    // a job that waits: by name, as it is kept, as it is told, and when the track is gone
    k.ok("track", json!({"op": "add", "kind": "subtitle"}));
    let j = k.ok("render", json!({"op": "add", "path": k.dir.join("later.png"), "from": 6.5, "to": 6.54, "start": false, "settings": {"kind": "still", "image_format": "png16", "burn_track": "S3"}}))["job"].clone();
    let told = || k.ok("param_get", json!({"target": j, "params": ["burn_track"], "all": true}))["params"][0]["value"].clone();
    assert_eq!(told(), "S3");
    k.ok("param_set", json!({"target": j, "values": {"burn_track": "S2"}}));
    assert_eq!(told(), "S2");
    assert_eq!(k.ok("param_get", json!({"target": j}))["values"]["burn_track"], "S2", "{}", k.ok("param_get", json!({"target": j})));
    let e = k.no("param_set", json!({"target": j, "values": {"burn_subtitles": false, "burn_track": "S1"}}));
    assert!(e.contains("burn_subtitles is off"), "{e}");
    k.ok("param_set", json!({"target": j, "values": {"burn_track": "all"}}));
    assert_eq!(told(), "all");
    k.ok("param_set", json!({"target": j, "values": {"burn_track": "S3"}}));
    k.ok("track", json!({"op": "remove", "track": "S3"}));
    assert!(told().as_str().unwrap().ends_with("(gone)"), "{}", told());
    let c = k.ok("render", json!({"op": "check", "job": j}));
    assert!(c.to_string().contains("is not a subtitle track"), "{c:#}");
    k.ok("render", json!({"op": "remove", "job": j}));
}
/// The same in a movie: a track per language, with the times of the render, for whoever opens the file. One small hardware encode: run by hand.
#[test]
#[ignore = "uses the hardware encoder"]
fn captions_leave_inside_a_movie() {
    let k = kit("caption-movie", [320, 180], 4);
    k.ok("subtitle", json!({"op": "add_many", "items": [{"text": "一", "start": 1.0, "end": 2.0}, {"text": "二\n行", "start": 2.0, "end": 3.0}]}));
    k.ok("track", json!({"op": "add", "kind": "subtitle"}));
    k.ok("subtitle", json!({"op": "add", "text": "two", "at": 2.0, "dur": "1", "track": "S2"}));
    k.ok("subtitle", json!({"op": "language", "track": "S1", "language": "zh-Hans"}));
    k.ok("subtitle", json!({"op": "language", "track": "S2", "language": "en"}));
    for (kind, codec) in [("timed_text", "timed text"), ("webvtt", "webvtt")] {
        let out = k.dir.join(format!("film-{kind}.mp4"));
        let j = k.ok("render", json!({"op": "add", "path": out, "from": 1.0, "to": 4.0, "settings": {"codec": "h264", "bitrate_mbps": 2, "audio": "none", "embed_subtitles": true, "embed_as": kind, "burn_subtitles": false}}));
        loop {
            let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
            if !matches!(r["state"].as_str(), Some("queued" | "running")) {
                assert_eq!(r["state"], "done", "{r}");
                break;
            }
        }
        let w = pn_media::words(&out).unwrap();
        assert_eq!(w.streams.iter().map(|s| (s.language.as_str(), s.codec.as_str())).collect::<Vec<_>>(), [("zh-Hans", codec), ("en", codec)]);
        let t = |s: f64| Time::from_secs(s);
        assert_eq!(pn_media::cues(&out, 0).unwrap(), [(t(0.0), t(1.0), "一".to_string()), (t(1.0), t(2.0), "二\n行".to_string())]);
        assert_eq!(pn_media::cues(&out, 1).unwrap(), [(t(1.0), t(2.0), "two".to_string())]);
        // and the file is what the job asked for, the texts too
        let o = k.ok("qc", json!({"op": "verify", "path": out, "job": j["job"]}));
        assert!(o["checks"].as_array().unwrap().iter().any(|c| c["check"] == "subtitles" && c["ok"] == true), "{o:#}");
    }
}
/// Words of a recording, at times between frames: text, first, last (ms of the media).
const SAID: [(&str, i64, i64); 14] = [
    ("Before", 1507, 1811),
    ("sunrise", 1833, 2349),
    ("the", 2361, 2467),
    ("valley", 2488, 2903),
    ("sleeps", 2911, 3333),
    ("The", 5013, 5144),
    ("first", 5161, 5477),
    ("light", 5486, 5817),
    ("comes", 5833, 6121),
    ("We", 8009, 8101),
    ("drove", 8113, 8499),
    ("all", 8507, 8702),
    ("night", 8713, 9090),
    ("long", 9101, 9419),
];
/// sub-edit, snap to speech: a caption begins with the frame in which its first word begins and ends with the frame in which its last one ends, wherever
/// the sound lies on the timeline; what nobody says, or says elsewhere, stays; cuts do not matter; a muted sound is not heard.
#[test]
fn captions_snap_to_what_is_said() {
    let k = kit("caption-speech", [640, 360], 20);
    let t = |v: i64| Time::from_scale(v, 1000);
    let mut p = Project::clone(&k.p());
    let words = SAID.iter().map(|(w, a, b)| Word { start: t(*a), end: t(*b), text: w.to_string(), confidence: 0.9, speaker: 0, edited: false, estimated: false }).collect();
    let media = p.add_media(MediaItem {
        name: "talk".into(),
        path: "/no/talk.wav".into(),
        offline: true,
        info: MediaInfo {
            duration: Time::SECOND * 20,
            audio: vec![AudioStream { sample_rate: 48000, channels: 1, duration: Time::SECOND * 20, ..Default::default() }],
            ..Default::default()
        },
        transcripts: vec![Transcript { language: "en".into(), source: "script".into(), words, ..Default::default() }.into()],
        ..Default::default()
    });
    let sid = p.active_sequence;
    // the sound begins a second into the recording, and three seconds into the timeline: two seconds later
    let c = Clip { id: p.new_id(), media, start: Time::SECOND * 3, src_in: Time::SECOND, dur: Time::SECOND * 12, ..Default::default() };
    let a = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![std::sync::Arc::new(c)], ..Default::default() };
    p.seq_mut(sid).unwrap().audio = vec![std::sync::Arc::new(a)];
    k.app.engine.doc.reset(p);
    k.ok("edit", json!({"op": "split", "at": "85f", "tracks": ["V1"]}));
    // (text, where it stands now (frames), where it is said: first and last word, or nowhere)
    let list: [(&str, i64, i64, Option<(usize, usize)>); 5] = [
        ("Before sunrise the valley sleeps", 92, 130, Some((0, 4))),
        // one word was misheard
        ("The first night comes", 160, 190, Some((5, 8))),
        ("Nobody ever said this here", 208, 232, None),
        ("We drove\nall night long", 240, 300, Some((9, 13))),
        // the same words, but ten seconds away
        ("the valley sleeps", 400, 440, None),
    ];
    let items: Vec<Value> = list.iter().map(|(t, a, b, _)| json!({"text": t, "start": *a as f64 / 25.0, "end": *b as f64 / 25.0})).collect();
    k.ok("subtitle", json!({"op": "add_many", "items": items}));
    let before = state(&seq(&k));
    // 2 s later, in frames of 40 ms: the one it begins in, and behind the one it ends in
    let at = |(a, b): (usize, usize)| ((SAID[a].1 + 2000) / 40, (SAID[b].2 + 2000 - 1) / 40 + 1);
    let o = k.ok("subtitle", json!({"op": "snap", "to": "speech", "track": "S1"}));
    assert_eq!((o["count"].as_u64(), o["of"].as_u64()), (Some(3), Some(5)), "{o}");
    let now = state(&seq(&k));
    for (i, (text, a, b, said)) in list.iter().enumerate() {
        let want = said.map_or((*a, *b), at);
        assert_eq!((now[0][i].0, now[0][i].1), want, "{text}");
    }
    // these are all other times than cuts would give, and other than it had
    assert!(list.iter().filter_map(|l| l.3).map(at).all(|(a, b)| a != 85 && b != 85 && !list.iter().any(|l| (l.1, l.2) == (a, b))));
    check(&k, "snapped");
    // it is said there already: nothing to do, and nothing done
    assert_eq!(k.ok("subtitle", json!({"op": "snap", "to": "speech", "track": "S1"}))["count"], 0);
    assert_eq!(state(&seq(&k)), now);
    while state(&seq(&k)) != before {
        assert!(k.app.engine.doc.undo(), "one step takes it back");
    }
    // nobody is heard
    k.ok("track", json!({"op": "set", "track": "A1", "values": {"muted": true}}));
    let e = k.no("subtitle", json!({"op": "snap", "to": "speech", "track": "S1"}));
    assert!(e.contains("nobody says anything"), "{e}");
    assert_eq!(state(&seq(&k)), before);
}
/// A caption that lies beside the clip that it is linked to is not copied with it, nor counted, and that is said; by itself it is (G-97 h).
#[test]
fn what_is_not_copied_with_a_clip_is_said() {
    let k = kit("captions-copied", [320, 180], 4);
    let v = seq(&k).video[0].clips[0].id;
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}, "mode": "append"}));
    let mut ids: Vec<Id> = vec![];
    for (at, text) in [(0.5, "over"), (2.5, "behind")] {
        let o = k.ok("subtitle", json!({"op": "add", "text": text, "at": at, "dur": 1.0}));
        ids.push(o["clip"].as_str().or(o["clips"][0].as_str()).unwrap_or_else(|| panic!("{o}"))[5..].parse().unwrap());
    }
    let mut p = Project::clone(&k.p());
    pn_model::edit::link_captions(&mut p, seq(&k).id, &[(ids[0], v), (ids[1], v)]).unwrap();
    k.app.engine.doc.reset(p);
    // (made shorter by hand, without a ripple)
    k.ok("trim", json!({"op": "resize", "clip": format!("clip:{v}"), "edge": "tail", "to": "2", "linked": false}));
    let o = k.ok("edit", json!({"op": "copy", "clips": [format!("clip:{v}")]}));
    assert!(o["copied"] == 2 && o["warnings"].to_string().contains("one caption"), "{o}");
    k.ok("edit", json!({"op": "paste", "at": "8", "mode": "insert"}));
    assert_eq!(seq(&k).video[0].clips.last().unwrap().end(), Time::from_secs(10.0));
    let mut all: Vec<(i64, String)> = state(&seq(&k)).into_iter().flatten().map(|c| (c.0, c.2)).collect();
    all.sort();
    assert_eq!(all, [(13, "over".to_string()), (63, "behind".into()), (213, "over".into())]);
    let o = k.ok("edit", json!({"op": "copy", "clips": [format!("clip:{}", ids[1])], "linked": false}));
    assert!(o["copied"] == 1 && o["warnings"].is_null(), "{o}");
    check(&k, "copied");
}
