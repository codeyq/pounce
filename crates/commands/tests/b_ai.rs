//! What the analysis of shots and faces says (ai-shot-analysis, ai-faces), on rendered people whose places, sizes and numbers are known: the fixtures are drawn
//! here, nobody's picture is in them.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
mod common;
use common::*;
use people::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;

const W: u32 = 960;
const H: u32 = 540;
/// A movie of rendered pictures.
fn filmed(name: &str, frames: usize, mut picture: impl FnMut(usize) -> Vec<u8>) -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/ai");
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.canonicalize().ok()?.join(format!("{name}.mp4"));
    if out.is_file() {
        return Some(out);
    }
    let tmp = out.with_file_name(format!("{name}-{}.mp4", std::process::id()));
    let size = format!("{W}x{H}");
    let c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", &size, "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-crf", "14", "-pix_fmt", "yuv420p"])
        .arg(&tmp)
        .stdin(std::process::Stdio::piped())
        .spawn();
    let Ok(mut c) = c else {
        pn_base::skips::missing("ffmpeg");
        return None;
    };
    let mut pipe = c.stdin.take()?;
    for i in 0..frames {
        pipe.write_all(&picture(i)).ok()?;
    }
    drop(pipe);
    c.wait().ok()?.success().then_some(())?;
    std::fs::rename(&tmp, &out).ok()?;
    Some(out)
}
fn at(who: usize, x: f32, y: f32, size: f32, yaw: f32) -> Place {
    Place { who: Person { yaw, ..Person::cast(who) }, head: [x, y], size }
}
fn import(k: &Kit, f: &PathBuf) -> String {
    k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
/// Of every shot: how near it is, how many people are in it, whether the camera turns and which way, and the colours that it is made of.
#[test]
fn a_shot_says_its_size_its_people_its_moves_and_its_colours() {
    let k = empty("b-ai-shots");
    let mut says = vec![];
    for (name, people, want) in [
        ("close", vec![at(0, 0.5, 0.45, 0.34, 0.1)], (&["close", "extreme_close", "medium_close"][..], 1)),
        ("medium", vec![at(1, 0.35, 0.36, 0.15, 0.1), at(3, 0.66, 0.36, 0.15, -0.1)], (&["medium", "medium_close", "medium_wide"], 2)),
        ("wide", vec![at(2, 0.3, 0.45, 0.06, 0.0), at(4, 0.5, 0.45, 0.06, 0.0), at(5, 0.7, 0.45, 0.06, 0.0)], (&["wide", "medium_wide", "extreme_wide"], 3)),
    ] {
        let Some(f) = filmed(&format!("shot-{name}"), 30, |i| portrait(W, H, &people.iter().map(|p| Place { head: [p.head[0], p.head[1] + 0.002 * (i as f32 * 0.4).sin()], ..*p }).collect::<Vec<_>>(), 1.0).bgra) else { return };
        let m = import(&k, &f);
        let r = k.ok("media_analyze", json!({"op": "shot_type", "ids": [m], "step": 6}));
        let s = &r["results"][0]["shots"][0];
        says.push(format!("{name}: {} {}", s["size"], s["people"]));
        let size = s["size"].as_str().or(s["size"]["size"].as_str()).unwrap_or("").to_string();
        assert!(want.0.contains(&size.as_str()), "{name}: {s}");
        assert_eq!(s["people"].as_u64(), Some(want.1), "{name}: {s}");
        let moves: Vec<&str> = s["camera"].as_array().unwrap().iter().filter_map(|c| c["move"].as_str()).collect();
        assert!(!moves.iter().any(|m| m.contains("pan") || m.contains("zoom")), "{name} stands still: {moves:?}");
    }
    println!("{says:?}");
    // nearer is never called farther
    // a camera that turns: a wall of patches that moves through the picture, to the left as the camera goes to the right
    for (name, step, word) in [("right", 6.0f32, "pan_right"), ("left", -6.0, "pan_left")] {
        let Some(f) = filmed(&format!("pan-{name}"), 50, |i| {
            let mut p = vec![255u8; (W * H * 4) as usize];
            for y in 0..H as usize {
                for x in 0..W as usize {
                    let u = x as f32 + i as f32 * step + 2000.0;
                    let v = 120.0 + 60.0 * ((u * 0.031).sin() * (y as f32 * 0.027).cos()) + 40.0 * ((u * 0.11).sin() + (y as f32 * 0.093).sin()) * 0.5 + if ((u / 48.0) as i32 + y as i32 / 48) % 2 == 0 { 20.0 } else { 0.0 };
                    let o = (y * W as usize + x) * 4;
                    (p[o], p[o + 1], p[o + 2]) = (v as u8, (v * 0.9) as u8, (v * 0.7) as u8);
                }
            }
            p
        }) else { return };
        let m = import(&k, &f);
        let r = k.ok("media_analyze", json!({"op": "shot_type", "ids": [m], "step": 10}));
        let moves: Vec<&str> = r["results"][0]["shots"][0]["camera"].as_array().unwrap().iter().filter_map(|c| c["move"].as_str()).collect();
        assert!(moves.contains(&word), "{name}: {moves:?}");
        assert_eq!(r["results"][0]["shots"][0]["people"].as_u64(), Some(0));
    }
    // the colours that a shot is made of, each with its share: of two shots in one recording each its own; they are those of all its pictures, not of one
    const RED: [u8; 3] = [200, 60, 40];
    const BLUE: [u8; 3] = [30, 90, 180];
    const GREEN: [u8; 3] = [40, 150, 60];
    const GREY: [u8; 3] = [120, 120, 120];
    let bgra = |c: [u8; 3]| [c[2], c[1], c[0], 255];
    // the first is red and blue at its beginning and green from its middle on, the second grey with a blue strip
    let Some(f) = filmed("shot-colours", 100, |i| {
        (0..W as usize * H as usize)
            .flat_map(|k| {
                let (x, y) = (k % W as usize, k / W as usize);
                // (something to hold on to: without it there is no camera)
                let dot = (x / 24 + y / 24) % 2 == 0 && (x % 24 < 4) && (y % 24 < 4);
                let c = match i {
                    _ if dot && i < 50 => [235, 235, 235],
                    _ if dot => [20, 20, 20],
                    0..=24 => if x < W as usize / 2 { RED } else { BLUE },
                    25..=49 => GREEN,
                    _ => if x < W as usize * 4 / 5 { GREY } else { BLUE },
                };
                bgra(c)
            })
            .collect()
    }) else { return };
    let m = import(&k, &f);
    let r = k.ok("media_analyze", json!({"op": "shot_type", "ids": [m], "step": 5, "write": true}));
    let shots = r["results"][0]["shots"].as_array().unwrap().clone();
    let rgb = |h: &str| [1, 3, 5].map(|i| i32::from_str_radix(&h[i..i + 2], 16).unwrap());
    // the share of a shot that is about this colour
    let share = |s: &Value, c: [u8; 3]| s["colors"].as_array().unwrap().iter().filter(|x| rgb(x["color"].as_str().unwrap()).iter().zip(c).all(|(a, b)| (a - b as i32).abs() < 26)).map(|x| x["share"].as_f64().unwrap()).sum::<f64>();
    let at = |t: f64| shots.iter().find(|s| s["start"].as_f64().unwrap() <= t && s["end"].as_f64().unwrap() >= t).unwrap_or_else(|| panic!("{r}"));
    // (a change of all of it in one frame is a cut as well: what is asked is what the shots are made of, wherever they are parted)
    let mean = |c: [u8; 3]| {
        let (mut sum, mut all) = (0.0, 0.0);
        for s in shots.iter().filter(|s| s["end"].as_f64().unwrap() < 2.05) {
            let d = s["end"].as_f64().unwrap() - s["start"].as_f64().unwrap();
            sum += d * share(s, c);
            all += d;
        }
        sum / all
    };
    for (c, want) in [(RED, 0.25), (BLUE, 0.25), (GREEN, 0.5)] {
        assert!((mean(c) - want).abs() < 0.08, "{c:?}: {} of {want}: {r}", mean(c));
    }
    let last = at(3.0);
    for (c, want) in [(GREY, 0.8), (BLUE, 0.2), (RED, 0.0), (GREEN, 0.0)] {
        assert!((share(last, c) - want).abs() < 0.05, "{c:?}: {} of {want}: {last}", share(last, c));
    }
    // most first, not more than five, and together what is seen
    for s in &shots {
        let v: Vec<f64> = s["colors"].as_array().unwrap().iter().map(|c| c["share"].as_f64().unwrap()).collect();
        assert!((1..=5).contains(&v.len()) && v.windows(2).all(|w| w[0] >= w[1]) && (v.iter().sum::<f64>() - 1.0).abs() < 0.02, "{s}");
    }
    // kept with the media for culling: found by searching
    let meta = k.ok("media_get", json!({"ids": [m], "fields": ["meta"]})).to_string();
    assert!(meta.contains("shot.colors") && meta.contains("shot.people"), "{meta}");
    // (of the whole recording what covers most of it comes first: the grey, 1.6 of 4 seconds)
    let at = meta.find("shot.colors").map(|i| i + meta[i..].find('#').unwrap()).unwrap();
    assert!(rgb(&meta[at..at + 7]).iter().all(|x| (x - 120).abs() < 26), "{}", &meta[at - 20..at + 60]);
    // the colours that stand for a picture, with their share: two thirds and one third
    let Some(f) = filmed("two-colours", 10, |_| (0..W as usize * H as usize).flat_map(|i| if i % (W as usize) < 640 { [40, 60, 200, 255] } else { [180, 120, 30, 255] }).collect()) else { return };
    let m = import(&k, &f);
    k.ok("timeline", json!({"op": "from_media", "media": [m], "name": "T"}));
    let r = k.ok("media_analyze", json!({"op": "palette", "at": "3f", "count": 2}));
    let c = r["colors"].as_array().or(r["palette"].as_array()).unwrap_or_else(|| panic!("{r}"));
    let share = |x: &Value| x["share"].as_f64().unwrap();
    assert!(c.len() == 2 && (share(&c[0]) - 0.667).abs() < 0.03 && (share(&c[1]) - 0.333).abs() < 0.03, "{r}");
}
/// Three of four people in each of six recordings.
fn cast(n: usize, i: usize) -> Vec<(usize, Place)> {
    // (each recording has three of them, in other places, turned and lit otherwise)
    let who = [n % 4, (n + 1) % 4, (n + 2) % 4];
    let t = i as f32 / 24.0;
    who.iter().enumerate().map(|(j, w)| (*w, at(*w, 0.2 + 0.3 * j as f32 + 0.02 * (t * 3.0 + n as f32).sin(), 0.4 + 0.03 * ((n * 7 + j) as f32).sin(), 0.13 + 0.015 * ((n + j) % 3) as f32, 0.25 * ((n * 3 + j * 5) as f32).sin()))).collect()
}
/// Detection: mean average precision at least 0.9. Grouping: at least 95 % of the tracks lie with those of their own person, and everybody is one or two groups.
/// What somebody is called is found by search and makes a smart bin; who is named otherwise is found by the new name alone; taken back with one step.
#[test]
fn faces_are_found_grouped_and_named() {
    let k = empty("b-ai-faces");
    let mut ids = vec![];
    for n in 0..6 {
        let light = 0.8 + 0.08 * n as f32;
        let Some(f) = filmed(&format!("cast4-{n}"), 24, |i| portrait(W, H, &cast(n, i).into_iter().map(|x| x.1).collect::<Vec<_>>(), light).bgra) else { return };
        ids.push(import(&k, &f));
    }
    let o = k.ok("media_analyze", json!({"op": "faces", "ids": ids, "step": 3}));
    let people = o["people"].as_array().unwrap();
    let num = |v: &Value| v.as_f64().unwrap() as f32;
    // what each track shows: the person whose face is nearest to the best frame of it
    let mut found = vec![];
    for p in people {
        for t in p["tracks"].as_array().unwrap() {
            let n = ids.iter().position(|m| *m == t["media"]).unwrap();
            let b: Vec<f32> = t["best"]["bounds"].as_array().map(|b| b.iter().map(num).collect()).unwrap_or_else(|| { let b = &t["best"]["bounds"]; ["x", "y", "w", "h"].iter().map(|k| num(&b[*k])).collect() });
            let frame = t["best"]["frame"].as_u64().unwrap_or(0) as usize;
            let (cx, cy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
            let near = cast(n, frame).into_iter().map(|(w, pl)| (((pl.head[0] - cx) * W as f32).hypot((pl.head[1] - cy) * H as f32) / (pl.size * H as f32), w)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            found.push((p["person"].as_u64().unwrap(), n, near.1, near.0, t["samples"].as_u64().unwrap()));
        }
    }
    let right = found.iter().filter(|f| f.3 < 0.8).count();
    // every person of every recording is one track: precision and recall of the tracks
    let there: std::collections::BTreeSet<(usize, usize)> = found.iter().filter(|f| f.3 < 0.8).map(|f| (f.1, f.2)).collect();
    let (precision, recall) = (right as f64 / found.len() as f64, there.len() as f64 / 18.0);
    println!("{} tracks, precision {precision:.3}, recall {recall:.3}", found.len());
    assert!(precision * recall >= 0.9, "{found:?}");
    // purity: of every group the largest share of one person
    let mut pure = 0;
    for p in people.iter().map(|p| p["person"].as_u64().unwrap()) {
        let mut by = std::collections::BTreeMap::new();
        found.iter().filter(|f| f.0 == p).for_each(|f| *by.entry(f.2).or_insert(0) += 1);
        pure += by.values().max().copied().unwrap_or(0);
    }
    let purity = pure as f64 / found.len() as f64;
    let mut groups = std::collections::BTreeMap::<usize, std::collections::BTreeSet<u64>>::new();
    found.iter().for_each(|f| drop(groups.entry(f.2).or_default().insert(f.0)));
    assert!(groups.len() == 4 && groups.values().all(|g| g.len() <= 2), "{groups:?}");
    println!("purity {purity:.3}, groups of each {:?}", groups.iter().map(|g| (g.0, g.1.len())).collect::<Vec<_>>());
    assert!(purity >= 0.95, "{found:?}");
    // names
    let first = found.iter().find(|f| f.2 == 0).unwrap().0;
    let with: Vec<&String> = (0..6).filter(|n| found.iter().any(|f| f.0 == first && f.1 == *n)).map(|n| &ids[n]).collect();
    let steps = k.app.engine.doc.history().len();
    let r = k.ok("media_analyze", json!({"op": "faces", "ids": ids, "step": 3, "names": {first.to_string(): "Anna"}}));
    assert_eq!(r["people"].as_array().unwrap().iter().find(|p| p["person"] == first).unwrap()["name"], "Anna");
    assert_eq!(k.app.engine.doc.history().len(), steps + 1);
    let search = |q: &str| -> Vec<String> { let mut v: Vec<String> = k.ok("media_get", json!({"text": q}))["items"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect(); v.sort(); v };
    let mut want: Vec<String> = with.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(search("person:Anna"), want);
    assert_eq!(search("person:no").len(), 6 - want.len());
    let b = k.ok("media_set", json!({"op": "bin_auto", "kinds": ["person"]}));
    assert!(b["bins"].to_string().contains("Anna"), "{b}");
    k.ok("media_analyze", json!({"op": "faces", "ids": ids, "step": 3, "names": {first.to_string(): "Berta"}}));
    assert!(search("person:Anna").is_empty());
    assert_eq!(search("person:Berta"), want);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(search("person:Anna"), want);
    for (bad, word) in [(json!({"99": "x"}), "there is no person 99"), (json!({"x": "y"}), "no number"), (json!({"1": 5}), "a name is a text")] {
        let e = k.no("media_analyze", json!({"op": "faces", "ids": ids, "step": 6, "names": bad}));
        assert!(e.contains(word), "{e}");
    }
}
/// ai-visual-search: an example finds the stretch that shows the same, with its time range, in another recording as well, before everything else; what was
/// measured once lies on this Mac, and is found again without being measured (another session of the same project, nothing measured).
#[test]
fn an_example_finds_its_stretch() {
    let wall = |i: usize, hue: f32| -> Vec<u8> {
        (0..W as usize * H as usize).flat_map(|k| {
            let (x, y) = ((k % W as usize) as f32 + i as f32 * 1.5, (k / W as usize) as f32);
            let v = if ((x / 60.0) as i32 + (y / 60.0) as i32) % 2 == 0 { 220.0 } else { 40.0 };
            [(v * hue) as u8, (v * 0.8) as u8, (v * (1.2 - hue)) as u8, 255]
        }).collect()
    };
    let soft = |i: usize| -> Vec<u8> {
        (0..W as usize * H as usize).flat_map(|k| {
            let (x, y) = ((k % W as usize) as f32 / W as f32, (k / W as usize) as f32 / H as f32);
            let v = 90.0 + 120.0 * (1.0 - y) + 10.0 * (x * 3.0 + i as f32 * 0.02).sin();
            [(v * 1.1).min(255.0) as u8, (v * 0.9) as u8, (v * 0.5) as u8, 255]
        }).collect()
    };
    let people = |i: usize| portrait(W, H, &[at(1, 0.4 + 0.001 * i as f32, 0.45, 0.2, 0.1), at(2, 0.75, 0.42, 0.17, -0.1)], 1.0).bgra;
    // sky, wall, people; and people, sky
    let Some(a) = filmed("three-scenes", 180, |i| match i / 60 { 0 => soft(i), 1 => wall(i, 0.7), _ => people(i) }) else { return };
    let Some(b) = filmed("two-scenes", 120, |i| match i / 60 { 0 => people(i + 20), _ => soft(i + 9) }) else { return };
    let k = empty("b-ai-search");
    let (a, b) = (import(&k, &a), import(&k, &b));
    let search = |x: Value| k.ok("media_search", x)["hits"].as_array().unwrap().clone();
    let span = |h: &Value| (h["media"].as_str().unwrap().to_string(), h["from"].as_f64().unwrap(), h["to"].as_f64().unwrap());
    for (at, want) in [(3.2, vec![(&a, 2.4, 4.8)]), (5.5, vec![(&a, 4.8, 7.2), (&b, 0.0, 2.4)]), (1.0, vec![(&a, 0.0, 2.4), (&b, 2.4, 4.8)])] {
        let hits = search(json!({"like": format!("{a}@{at}"), "measure": true, "count": 6, "images": false}));
        assert!(hits.len() >= want.len(), "{at}: {hits:?}");
        for h in hits.iter().take(want.len()) {
            let (m, f, t) = span(h);
            assert!(want.iter().any(|w| *w.0 == m && f >= w.1 - 0.3 && t <= w.2 + 0.3) && t > f, "{at}: {h} is none of {want:?}");
            // and most of it
            assert!(want.iter().any(|w| *w.0 == m && t.min(w.2) - f.max(w.1) > 0.75 * (w.2 - w.1)), "{at}: {f} to {t} of {want:?}");
        }
    }
    // the measures are of this Mac: another session finds without measuring
    let p = k.app.engine.doc.snapshot();
    let other = pn_commands::App::new(pn_engine::Engine::with(pn_model::Document::new((*p).clone())));
    let o = other.call(&pn_commands::Ctx::none(), "media_search", json!({"like": format!("{a}@5.5"), "count": 2, "images": false})).unwrap().json;
    let got: std::collections::BTreeSet<String> = o["hits"].as_array().unwrap().iter().map(|h| span(h).0).collect();
    assert_eq!((o["searched"].as_u64(), got.contains(&a), got.contains(&b)), (Some(2), true, true), "{o}");
}
