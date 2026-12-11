//! `generator op=flight`: what a drone wrote of its flight is seen over its pictures.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Subtitles as a drone writes them: it rises a metre a second and flies north, ten metres a second.
fn subtitles(secs: f64) -> String {
    let t = |x: f64| format!("{:02}:{:02}:{:02},{:03}", 0, (x / 60.0) as u32 % 60, x as u32 % 60, ((x.fract() * 1000.0).round() as u32).min(999));
    (0..(secs * 25.0) as usize)
        .map(|i| {
            let s = i as f64 / 25.0;
            format!("{}\n{} --> {}\n<font size=\"28\">FrameCnt: {}, DiffTime: 40ms\n2026-09-03 08:06:00.000\n[iso: 100] [shutter: 1/59.9] [fnum: 1.7] [latitude: {:.6}] [longitude: 10.000000] [rel_alt: {:.3} abs_alt: {:.3}] [ct: 5600] </font>\n\n", i + 1, t(s), t(s + 0.04), i + 1, 40.0 + s * 10.0 / 111_194.93, 20.0 + s, 520.0 + s)
        })
        .collect()
}
/// A recording of a drone, and one without subtitles.
fn film(name: &str) -> Option<(Kit, Vec<String>)> {
    let from = movie()?;
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [1920, 1080]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    let files: Vec<PathBuf> = ["DJI_0001.mov", "other.mov"].iter().map(|n| k.dir.join(n)).collect();
    files.iter().for_each(|f| drop(std::fs::copy(&from, f).unwrap()));
    std::fs::write(k.dir.join("DJI_0001.SRT"), subtitles(30.0)).unwrap();
    let m = k.ok("media_import", json!({"paths": files}));
    let mut ids: Vec<Value> = m["imported"].as_array().unwrap().clone();
    ids.sort_by_key(|x| x["name"].to_string());
    let c = ids.iter().map(|x| k.ok("place", json!({"source": {"media": x["id"], "in": "0s", "out": "2s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    Some((k, c))
}
fn comp<'a>(p: &'a Project, o: &Value) -> &'a comp::Comp {
    p.comp(o["comp"].as_str().unwrap().trim_start_matches("comp:").parse().unwrap()).unwrap()
}
/// What a number of the flight is at a time.
fn number(p: &Project, o: &Value, k: &str, t: f64) -> f32 {
    let c = comp(p, o);
    let n = c.nodes.iter().find(|n| n.kind == "control").unwrap();
    n.params.value(n.schema().unwrap(), k, Time::from_secs(t))[0]
}
#[test]
fn a_flight_is_seen_over_its_pictures() {
    let Some((k, c)) = film("flight") else { return };
    let o = k.ok("generator", json!({"op": "flight"}));
    assert_eq!((o["made"].as_array().unwrap().len(), &o["left"][0]["clip"]), (1, &json!(c[1])), "{o}");
    let made = &o["made"][0];
    assert_eq!((&made["of"], &made["shows"]), (&json!(c[0]), &json!(["height", "speed", "distance", "route"])));
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let s = p.active().unwrap();
    let x = s.clip(made["clip"].as_str().unwrap().trim_start_matches("clip:").parse().unwrap()).unwrap();
    assert_eq!((x.kind, x.start.secs(), x.dur.secs()), (ClipKind::Comp, 0.0, 2.0));
    for (t, h) in [(0.0, 20.0), (1.0, 21.0), (1.8, 21.8)] {
        assert!((number(&p, made, "a", t) - h).abs() < 0.11, "{t}: {}", number(&p, made, "a", t));
        assert!((number(&p, made, "b", t) - 36.0).abs() < 1.1, "{t}: {}", number(&p, made, "b", t));
        assert!((number(&p, made, "c", t) as f64 - t * 10.0).abs() < 1.1, "{t}: {}", number(&p, made, "c", t));
    }
    // it is seen: white at the lower left, a line at the right
    let q = k.app.engine.active().unwrap();
    let with = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(1.0), &pn_render::RenderOpts::new(960, 540)).unwrap());
    k.ok("history", json!({"op": "undo"}));
    let q = k.app.engine.active().unwrap();
    let without = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(1.0), &pn_render::RenderOpts::new(960, 540)).unwrap());
    let changed = |x: std::ops::Range<u32>, y: std::ops::Range<u32>| y.flat_map(|y| x.clone().map(move |x| (y * 960 + x) as usize)).filter(|i| with.px[*i][..3].iter().zip(&without.px[*i][..3]).any(|(a, b)| (a - b).abs() > 0.1)).count();
    assert!(changed(30..500, 460..520) > 1000, "{}", changed(30..500, 460..520));
    assert!(changed(860..960, 360..520) > 200, "{}", changed(860..960, 360..520));
    assert_eq!(changed(0..860, 0..440), 0);
}
#[test]
fn what_is_seen_is_what_was_flown_then() {
    let Some((k, c)) = film("flight-then") else { return };
    // at half the speed
    k.ok("speed", json!({"op": "set", "clips": [c[0]], "speed": 0.5}));
    let o = k.ok("generator", json!({"op": "flight", "clips": [c[0]], "units": "imperial", "show": ["height", "speed"], "words": ["高度", "速度", "距离"]}));
    let (p, made) = (k.p(), &o["made"][0]);
    assert_eq!(made["shows"], json!(["height", "speed"]));
    let long = p.active().unwrap().clip(c[0].trim_start_matches("clip:").parse().unwrap()).unwrap().dur.secs();
    assert!((long - 4.0).abs() < 0.1, "{long}");
    assert!((number(&p, made, "a", 3.0) as f64 - 21.5 * 3.28084).abs() < 1.1, "{}", number(&p, made, "a", 3.0));
    assert!((number(&p, made, "b", 3.0) - 22.4).abs() < 1.1, "{}", number(&p, made, "b", 3.0));
    let texts: Vec<String> = comp(&p, made).nodes.iter().filter(|n| n.kind == "text").map(|n| n.params.text("text").to_string()).collect();
    assert!(texts.contains(&"高度".to_string()) && !texts.contains(&"距离".to_string()), "{texts:?}");
    // what cannot be
    for (a, words) in [(json!({"clips": [c[1]]}), "Video Subtitles"), (json!({"show": ["depth"]}), "none of height"), (json!({"words": ["one"]}), "three")] {
        let mut v = json!({"op": "flight"});
        a.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        let e = k.no("generator", v);
        assert!(e.contains(words), "{e}");
    }
}
/// To look at: FLIGHT_PICTURES=folder, of recordings of media/kit.
#[test]
fn pictures_of_a_flight() {
    let Some(to) = std::env::var_os("FLIGHT_PICTURES") else { return };
    let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../media/kit/DJI Mini 4 Pro/DJI_20260903070301_0004_D.MP4");
    for (name, size) in [("wide", [1920, 1080]), ("tall", [1080, 1920]), ("square", [1080, 1080])] {
        let k = empty(&format!("flight-pictures-{name}"));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": size}));
        let m = k.ok("media_import", json!({"paths": [kit]}))["imported"][0]["id"].clone();
        let c = k.ok("place", json!({"source": {"media": m, "in": "0s", "out": "4.5s"}, "mode": "append"}))["video"][0].clone();
        k.ok("grade", json!({"op": "auto", "clips": [c]}));
        let zoom = if size[1] > size[0] { 3.2 } else { 1.0 };
        k.ok("param_set", json!({"target": c, "values": {"zoom": [zoom, zoom]}}));
        println!("{}", k.ok("generator", json!({"op": "flight", "words": ["高度", "速度", "距离"]})));
        let q = k.app.engine.active().unwrap();
        for (i, t) in [0.3, 2.2, 4.2].iter().enumerate() {
            let img = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(*t), &pn_render::RenderOpts::new(size[0] as u32 / 2, size[1] as u32 / 2)).unwrap());
            pn_media::save_image(&Path::new(&to).join(format!("flight_{name}_{i}.jpg")), &img, pn_media::ImageFormat::Jpeg, 0.9).unwrap()
        }
    }
}
