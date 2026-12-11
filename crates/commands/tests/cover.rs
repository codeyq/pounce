//! Covers of films (`cover`): moments that are found, pictures with words that are made of them.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;

/// A picture of somewhere: hills under a sky, with something in front; `n` changes where and which colours, `bars` how much is black above and below.
fn scene(k: &Kit, n: usize, (w, h): (u32, u32), bars: f32) -> PathBuf {
    let mut px = vec![[0.0f32, 0.0, 0.0, 1.0]; (w * h) as usize];
    let hue = |c: usize| 0.35 + 0.3 * ((n * 7 + c * 5) as f32 * 0.9).sin();
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            if v < bars || v > 1.0 - bars {
                continue;
            }
            let ridge = 0.5 + 0.08 * (u * 9.0 + n as f32).sin() + 0.03 * (u * 31.0 + n as f32 * 2.0).sin();
            let grain = ((x * 13 + y * 29 + (x * y) % 17) % 11) as f32 / 11.0;
            let d = ((u - 0.3 - 0.1 * (n % 4) as f32).powi(2) * 3.2 + (v - 0.6).powi(2)).sqrt();
            let c = if d < 0.13 {
                [0.9, 0.35 + 0.1 * grain, 0.1]
            } else if v < ridge {
                [0.45 + 0.2 * v, 0.6 + 0.15 * v, 0.9]
            } else {
                [hue(0) * (0.6 + 0.4 * grain), hue(1) * (0.6 + 0.4 * grain), hue(2) * (0.5 + 0.3 * grain)]
            };
            px[(y * w + x) as usize] = [c[0], c[1], c[2], 1.0];
        }
    }
    let f = k.dir.join(format!("scene{n}-{w}-{:.0}.png", bars * 100.0));
    std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    f
}
/// A film of `n` such pictures, two seconds each.
fn scenes(name: &str, n: usize, bars: f32) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [640, 360]}));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("Film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [640, 360]}));
    let files: Vec<PathBuf> = (0..n).map(|i| scene(&k, i, (640, 360), bars)).collect();
    let o = k.ok("media_import", json!({"paths": files}));
    for m in o["imported"].as_array().unwrap() {
        k.ok("place", json!({"source": m["id"], "mode": "append", "duration": "2s"}));
    }
    k
}
fn seq_of(p: &Project, v: &Value) -> SequenceRef {
    let id: Id = v.as_str().unwrap().trim_start_matches("timeline:").parse().unwrap();
    p.seq(id).unwrap().clone()
}
fn frame(k: &Kit, timeline: &Value, to: &str) -> pn_media::Image {
    let f = k.dir.join(to);
    k.ok("frame_save", json!({"op": "frame", "timeline": timeline, "at": "0f", "path": f, "overwrite": true}));
    pn_media::load_image(&f).unwrap()
}
/// Moments that differ, each from a shot of its own, inside of what was asked for; nothing is changed by looking.
#[test]
fn moments_are_found() {
    let k = scenes("cover-find", 5, 0.0);
    let was = k.p();
    let o = k.ok("cover", json!({"op": "find", "count": 4}));
    let v = o["moments"].as_array().unwrap();
    assert_eq!(v.len(), 4, "{o}");
    let mut shots: Vec<i64> = v.iter().map(|m| (m["seconds"].as_f64().unwrap() / 2.0) as i64).collect();
    let scores: Vec<f64> = v.iter().map(|m| m["score"].as_f64().unwrap()).collect();
    assert!(scores.windows(2).all(|w| w[0] >= w[1]), "best first: {scores:?}");
    shots.sort_unstable();
    shots.dedup();
    assert_eq!(shots.len(), 4, "{v:?}");
    assert_eq!(*k.p(), *was);
    // with markers: once each, whatever is asked again; one step takes them back
    let o = k.ok("cover", json!({"op": "find", "count": 3, "mark": true, "name": "封面"}));
    let marks = |k: &Kit| k.p().active().unwrap().markers.iter().map(|m| (m.t.secs(), m.name.clone())).collect::<Vec<_>>();
    assert!(o["marked"] == 3 && marks(&k).len() == 3 && marks(&k).iter().all(|m| m.1.starts_with("封面 ")), "{o} {:?}", marks(&k));
    assert_eq!(k.ok("cover", json!({"op": "find", "count": 3, "mark": true, "name": "封面"}))["marked"], 0);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(marks(&k).len(), 0);
    let o = k.ok("cover", json!({"op": "find", "from": "4s", "to": "6s"}));
    assert!(o["moments"].as_array().unwrap().iter().all(|m| (4.0..6.0).contains(&m["seconds"].as_f64().unwrap())), "{o}");
    assert!(k.no("cover", json!({"op": "find", "from": "6s", "to": "6s"})).contains("empty"));
    k.ok("timeline", json!({"op": "create", "name": "Nothing", "rate": "25", "size": [64, 64]}));
    assert!(k.no("cover", json!({"op": "find"})).contains("is empty"));
}
/// A timeline of each shape: the picture fills it, the words are inside of it, the film is as it was, and one step takes all of it back.
#[test]
fn covers_are_made() {
    let k = scenes("cover-make", 2, 0.0);
    let was = k.p();
    let o = k.ok("cover", json!({"op": "make", "at": "3s", "text": "三天两夜在山里", "small": "第一集", "shape": ["16:9", "3:4", "9:16"]}));
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    assert_eq!(p.active_sequence, was.active_sequence, "the film stays open");
    assert_eq!(p.seq(p.active_sequence), was.seq(was.active_sequence));
    let v = o["covers"].as_array().unwrap();
    for (c, (w, h)) in v.iter().zip([(1920, 1080), (1080, 1440), (1080, 1920)]) {
        let s = seq_of(&p, &c["timeline"]);
        assert_eq!((s.width, s.height, s.video.len(), s.audio.len()), (w, h, 3, 0), "{c}");
        assert!(s.name.starts_with("Film cover "), "{}", s.name);
        for t in &s.video[1..] {
            let b = pn_render::titles::measure(&s, &t.clips[0], Time::ZERO, w, h).outer;
            assert!(b.x >= 0.0 && b.y >= 0.0 && b.r() <= w as f32 && b.b() <= h as f32, "{c}: {b:?}");
        }
        let text = s.video[1].clips[0].gen_params.text("text").to_string();
        assert_eq!(text.replace('\n', ""), "三天两夜在山里");
        assert_eq!(s.video[2].clips[0].gen_params.text("text"), "第一集");
        // (no edge of it is black: the picture fills it)
        let i = frame(&k, &c["timeline"], &format!("{w}.png"));
        let at = |x: u32, y: u32| i.px[(y * i.w + x) as usize];
        for (x, y) in [(1, 1), (i.w - 2, 1), (1, i.h - 2), (i.w - 2, i.h - 2)] {
            assert!(at(x, y)[..3].iter().any(|c| *c > 0.08), "{c} at {x} {y}: {:?}", at(x, y));
        }
    }
    let f = PathBuf::from(o["file"].as_str().unwrap());
    assert!(f.is_file() && f.parent().unwrap() == k.dir.join("Covers"), "{}", f.display());
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().sequences.len(), was.sequences.len());
    assert_eq!(k.p().media.len(), was.media.len());
    // the next one has a file of its own
    let o = k.ok("cover", json!({"op": "make", "at": "3s", "name": "Poster", "open": true}));
    assert_ne!(o["file"].as_str().unwrap(), f.to_str().unwrap());
    let s = seq_of(&k.p(), &o["covers"][0]["timeline"]);
    assert_eq!((s.name.as_str(), s.width, s.height, s.video.len()), ("Poster", 1920, 1080, 1), "no words, no tracks for them");
    assert_eq!(k.p().active_sequence, s.id);
}
/// Before anything is made it is said what would be, and nothing is written; what cannot be is refused, and nothing is written either.
#[test]
fn nothing_is_written_before_it_is_made() {
    let k = scenes("cover-dry", 2, 0.0);
    let was = k.p();
    let o = k.ok("cover", json!({"op": "make", "at": "1s", "text": "x", "shape": "1:1", "dry_run": true}));
    assert_eq!(o["covers"][0]["size"], json!([1080, 1080]), "{o}");
    for a in [json!({"op": "make", "at": "1s", "text": "x", "style": "nonsense"}), json!({"op": "make", "at": "1s", "text": "x", "shape": "round"}), json!({"op": "make", "at": "99s"}), json!({"op": "make", "at": "1s", "small": "x"})] {
        let e = k.no("cover", a.clone());
        assert!(!e.is_empty(), "{a}");
    }
    assert_eq!(*k.p(), *was);
    assert!(!k.dir.join("Covers").exists());
}
/// What is written on the film is not on the cover, and neither are its bars.
#[test]
fn the_film_is_shown_bare() {
    let k = scenes("cover-bare", 1, 0.0);
    let film_now = k.p().active_sequence;
    let a = k.ok("cover", json!({"op": "make", "at": "1s", "name": "Plain"}));
    k.ok("title", json!({"op": "add", "text": "ON THE FILM", "at": 0, "dur": 2, "timeline": format!("timeline:{film_now}")}));
    k.ok("subtitle", json!({"op": "add", "text": "what is said", "at": 0, "dur": 2, "timeline": format!("timeline:{film_now}")}));
    let b = k.ok("cover", json!({"op": "make", "at": "1s", "name": "Written", "timeline": format!("timeline:{film_now}")}));
    let (x, y) = (frame(&k, &a["covers"][0]["timeline"], "a.png"), frame(&k, &b["covers"][0]["timeline"], "b.png"));
    let most = x.px.iter().zip(&y.px).flat_map(|(p, q)| (0..3).map(move |c| (p[c] - q[c]).abs())).fold(0.0, f32::max);
    assert!(most < 0.02, "{most}");
    // bars
    let k = scenes("cover-bars", 1, 0.13);
    for shape in ["16:9", "1:1", "9:16"] {
        let o = k.ok("cover", json!({"op": "make", "at": "1s", "shape": shape}));
        let i = frame(&k, &o["covers"][0]["timeline"], "bars.png");
        for y in [1, i.h - 2] {
            let dark = (0..i.w).filter(|x| i.px[(y * i.w + x) as usize][..3].iter().all(|c| *c < 0.06)).count();
            assert!(dark * 20 < i.w as usize, "{shape}: {dark} of {} are black in row {y}", i.w);
        }
    }
}
/// Who looks for it by what it is called finds it, in both languages.
#[test]
fn it_is_found_by_its_names() {
    let k = empty("cover-names");
    for (text, tool) in [("thumbnail", "cover"), ("封面", "cover"), ("音效", "sound_library"), ("sound effects", "sound_library")] {
        let o = k.ok("schema_get", json!({"kind": "tools", "text": text}));
        assert!(o["tools"].as_array().unwrap().iter().any(|t| t["name"] == tool), "{text}: {o}");
    }
}
