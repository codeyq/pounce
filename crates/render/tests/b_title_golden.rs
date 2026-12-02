//! Animation frames of titles whose letters, paths, frames and layers move (title-advanced), and where characters that look different meet (title-rich-text), beside
//! stored pictures (`stored/title-advanced.png`, `stored/title-runs.png`: 8 bits). The pictures belong to the fonts of one macOS (`stored/system.txt`).
//! POUNCE_BLESS=1 makes them again, and then somebody looks at them.
use pn_base::*;
use pn_media::Image;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;
use serde_json::{Value, json};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
const W: usize = 320;
const H: usize = 180;
const TIMES: [f64; 5] = [0.0, 0.5, 1.0, 1.5, 2.5];

fn params(v: &Value) -> ParamSet {
    let mut p = ParamSet::default();
    for (k, v) in v.as_object().unwrap() {
        if k == "runs" {
            p.set_text("runs#", &v.to_string())
        } else {
            p.set_json(schemas::title(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"))
        }
    }
    p
}
/// On grey, so that what is dark is seen as well.
fn draw(p: &ParamSet, t: f64) -> Vec<[f32; 4]> {
    let enc = Encoding::new(pn_color::space("rec709"), 203.0, 100.0);
    let r = Request { params: p, t: Time::from_secs(t), tau: t, dur: 3.0, w: W as u32, h: H as u32, enc };
    let i = read_image(&pn_gpu::gpu().main, &titles::render_framed(&pn_gpu::gpu().main, &r, &[], Time::from_secs(t), 0.04).unwrap(), "rec709").unwrap();
    i.px.iter().map(|c| [0, 1, 2, 3].map(|k| if k < 3 { (c[k] + 0.35 * (1.0 - c[3])).clamp(0.0, 1.0) } else { 1.0 })).collect()
}
/// One row a title, one column a moment.
fn sheet(list: &[(&str, Value)], times: &[f64]) -> (usize, usize, Vec<[f32; 4]>) {
    let (w, h) = (W * times.len(), H * list.len());
    let mut px = vec![[0.0; 4]; w * h];
    for (row, (_, v)) in list.iter().enumerate() {
        let p = params(v);
        for (col, t) in times.iter().enumerate() {
            for (i, c) in draw(&p, *t).into_iter().enumerate() {
                px[(row * H + i / W) * w + col * W + i % W] = c
            }
        }
    }
    (w, h, px)
}
fn compare(file: &str, (w, h, px): (usize, usize, Vec<[f32; 4]>), names: &[&str], cols: usize) {
    let system = String::from_utf8_lossy(&std::process::Command::new("/usr/bin/sw_vers").arg("-buildVersion").output().unwrap().stdout).trim().to_string();
    let path = std::path::Path::new(DIR).join(file);
    if std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1") {
        let i = Image { w: w as u32, h: h as u32, px: px.clone(), color_space: "srgb".into() };
        pn_media::save_image(&path, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
    } else if include_str!("stored/system.txt").trim() != system {
        eprintln!("pictures of another macOS, not compared");
        return;
    }
    let was = pn_media::load_image(&path).unwrap();
    assert_eq!((was.w as usize, was.h as usize), (w, h));
    for (row, name) in names.iter().enumerate() {
        for col in 0..cols {
            let worst = (0..W * H)
                .map(|i| (row * H + i / W) * w + col * W + i % W)
                .flat_map(|i| (0..3).map(move |k| (i, k)))
                .map(|(i, k)| (px[i][k] - was.px[i][k]).abs())
                .fold(0.0f32, f32::max);
            assert!(worst <= 1.01 / 255.0, "{name}, picture {col}: {:.1} codes off", worst * 255.0);
        }
    }
}
fn keys(v: &[(f64, Value)]) -> Value {
    json!({"keys": v.iter().map(|(t, v)| json!({"t": t, "v": v})).collect::<Vec<_>>()})
}
#[test]
fn moving_letters_are_the_stored_frames() {
    let base = |more: Value| {
        let mut b = json!({"text": "Letters 字", "font": "PingFang SC", "weight": 600, "size": 150, "max_width": 4});
        more.as_object().unwrap().iter().for_each(|(k, v)| b[k] = v.clone());
        b
    };
    let list = [
        ("per-character transform", base(json!({"unit_offset": keys(&[(0.0, json!([0, 0])), (1.0, json!([0.2, -0.8])), (2.5, json!([0, 0.4]))]), "unit_rotation": keys(&[(0.0, json!(0)), (2.0, json!(60))]), "unit_scale": keys(&[(0.5, json!([1, 1])), (2.0, json!([1.4, 0.7]))]), "unit_opacity": keys(&[(0.0, json!(100)), (2.5, json!(50))])}))),
        ("write-on", base(json!({"write_on": keys(&[(0.0, json!([0, 0])), (1.0, json!([0, 0.7])), (2.5, json!([0.5, 1]))])}))),
        ("followers", base(json!({"unit_offset": keys(&[(0.0, json!([0, 0])), (0.5, json!([0, -1])), (1.0, json!([0, 0]))]), "unit_delay": 0.12}))),
        ("followers, from the end", base(json!({"unit_scale": keys(&[(0.0, json!([0, 0])), (0.6, json!([1, 1]))]), "unit_delay": 0.2, "anim_order": "backward"}))),
        ("on a circle", base(json!({"size": 80, "path": "circle", "path_radius": 0.3, "path_offset": keys(&[(0.0, json!(-40)), (2.5, json!(40))])}))),
        ("on a curve", base(json!({"size": 90, "path": "points", "path_points": "0.05,0.75,0,0,0.25,-0.7 0.95,0.7,-0.3,-0.6,0,0", "stroke_width": 6, "stroke_color": "#203060"}))),
        ("layers", base(json!({"fill": "linear", "color": "#ffe9a8", "color2": "#c05010", "fill_angle": keys(&[(0.0, json!(0)), (2.5, json!(180))]), "stroke_width": 6, "stroke_color": "#301000", "stroke2_width": 5, "stroke2_color": "#ffffff", "stroke3_width": 4, "stroke3_color": "#0040a0", "shadow": true, "shadow_offset": [14, 18], "shadow_blur": 10, "inner": true, "inner_blur": 6, "glow": true, "glow_radius": 40, "bevel": true, "bevel_size": 5}))),
        ("in a frame", base(json!({"text": "A frame holds these words, however many there are of them.", "size": keys(&[(0.0, json!(50)), (2.5, json!(160))]), "max_width": 0.5, "frame_height": 0.5, "frame_fit": "shrink", "align": "left", "valign": "top", "position": [0.6, 0.5]}))),
        ("beyond its frame", base(json!({"text": "A frame holds these words, however many there are of them.", "size": keys(&[(0.0, json!(50)), (2.5, json!(120))]), "max_width": 0.5, "frame_height": 0.5, "align": "right", "valign": "bottom", "position": [0.4, 0.5]}))),
    ];
    let names: Vec<&str> = list.iter().map(|l| l.0).collect();
    let s = sheet(&list, &TIMES);
    // each of them moves (the one on the curve stands), and none is another one
    for (row, (name, _)) in list.iter().enumerate() {
        let cell = |row: usize, col: usize| (0..W * H).map(|i| s.2[(row * H + i / W) * s.0 + col * W + i % W]).collect::<Vec<[f32; 4]>>();
        let differ = |a: &[[f32; 4]], b: &[[f32; 4]]| a.iter().zip(b).filter(|(x, y)| (0..3).any(|k| (x[k] - y[k]).abs() > 0.1)).count();
        assert!(*name == "on a curve" || differ(&cell(row, 1), &cell(row, 3)) > 100, "{name} stands");
        for other in (0..list.len()).filter(|o| *o != row) {
            assert!(differ(&cell(row, 3), &cell(other, 3)) > 200, "{name} looks like {}", list[other].0);
        }
    }
    compare("title-advanced.png", s, &names, TIMES.len());
}
/// Where looks of characters meet: colours, sizes, weights, fonts, emoji, highlights, readings, a picture; in lines that wrap and in columns.
#[test]
fn where_looks_meet_is_as_stored() {
    let file = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/title-runs-{}.png", std::process::id()));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let logo = Image { w: 60, h: 30, px: (0..1800).map(|i| if i % 60 < 30 { [0.9, 0.2, 0.1, 1.0] } else { [0.1, 0.4, 0.9, 1.0] }).collect(), color_space: "srgb".into() };
    pn_media::save_image(&file, &logo, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let base = |text: &str, runs: Value, more: Value| {
        let mut b = json!({"text": text, "font": "PingFang SC", "weight": 400, "size": 110, "max_width": 0.95, "runs": runs});
        more.as_object().unwrap().iter().for_each(|(k, v)| b[k] = v.clone());
        b
    };
    let list = [
        ("colours", base("Redgreen蓝色", json!([{"from": 0, "to": 3, "color": [1, 0.1, 0.1, 1]}, {"from": 3, "to": 8, "color": [0.1, 0.8, 0.1, 1]}, {"from": 8, "to": 9, "color": [0.2, 0.3, 1, 1]}]), json!({}))),
        ("sizes and weights", base("Smallbig大small", json!([{"from": 5, "to": 8, "size": 1.8, "weight": 900}, {"from": 8, "to": 9, "size": 1.4, "italic": true}, {"from": 9, "to": 14, "size": 0.6}]), json!({}))),
        ("fonts", base("HelvMenlo宋体", json!([{"from": 0, "to": 4, "font": "Helvetica"}, {"from": 4, "to": 9, "font": "Menlo"}, {"from": 9, "to": 11, "font": "Songti SC"}]), json!({}))),
        ("emoji and a picture", base("A😀B\u{25A0}C👩‍👩‍👧D", json!([{"from": 3, "to": 4, "image": file.to_string_lossy()}, {"from": 4, "to": 5, "color": [1, 0.8, 0, 1]}]), json!({}))),
        ("wrapped", base("One two three four five six", json!([{"from": 4, "to": 13, "color": [1, 0.8, 0, 1], "underline": true}, {"from": 14, "to": 23, "highlight": [0.1, 0.4, 0.9, 1], "stroke_color": [0, 0, 0, 1]}]), json!({"size": 120, "stroke_width": 3}))),
        ("columns", base("竖排Ab文字12月", json!([{"from": 0, "to": 2, "color": [1, 0.3, 0.2, 1], "ruby": "shu"}, {"from": 6, "to": 8, "combine": true, "color": [1, 0.8, 0, 1]}, {"from": 4, "to": 6, "emphasis": true}]), json!({"size": 90, "direction": "vertical"}))),
    ];
    let names: Vec<&str> = list.iter().map(|l| l.0).collect();
    let s = sheet(&list, &[1.0]);
    // without its looks every one of them is another picture
    for (row, (name, v)) in list.iter().enumerate() {
        let mut plain = v.clone();
        plain["runs"] = json!([]);
        let p = draw(&params(&plain), 1.0);
        let n = (0..W * H).filter(|i| (0..3).any(|k| (s.2[(row * H + i / W) * s.0 + i % W][k] - p[*i][k]).abs() > 0.1)).count();
        assert!(n > 100, "{name}: {n}");
    }
    compare("title-runs.png", s, &names, 1);
    let _ = std::fs::remove_file(file);
}
