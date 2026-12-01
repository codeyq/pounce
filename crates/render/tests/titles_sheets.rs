//! Contact sheets of titles for the eye: POUNCE_SHEETS=<dir> cargo test -p pn-render --test titles_sheets. Without it every preset and every
//! animation is drawn once, small.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::schemas::{self, TITLE_ANIMS, TITLE_HOLDS, TITLE_PRESETS};
use pn_model::*;
use pn_render::text_ffi::{Canvas, Face};
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;

fn set(p: &mut ParamSet, json: &str) {
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap();
    }
}
fn make(json: &str) -> ParamSet {
    let mut p = ParamSet::default();
    set(&mut p, json);
    p
}
fn frame(p: &ParamSet, tau: f64, dur: f64, w: u32, h: u32) -> Image {
    let enc = Encoding::new(space("rec709"), 203.0, 100.0);
    let t = titles::render_framed(
        &gpu().main,
        &Request { params: p, t: Time::from_secs(tau), tau, dur, w, h, enc },
        &[],
        Time::from_secs(tau),
        0.04,
    )
    .unwrap();
    read_image(&gpu().main, &t, "rec709").unwrap()
}
fn sheets() -> Option<std::path::PathBuf> {
    std::env::var_os("POUNCE_SHEETS").map(Into::into)
}
/// Procedural photo-like backgrounds (display encoded).
fn background(dark: bool, u: f32, v: f32) -> [f32; 3] {
    let n = |x: f32, y: f32| ((x * 12.9898 + y * 78.233).sin() * 43758.547).fract().abs();
    let hills = |x: f32, s: f32, o: f32| 0.5 + 0.12 * (x * s + o).sin() + 0.06 * (x * s * 2.7 + o * 1.7).sin();
    let mut c = if dark {
        [0.05 + 0.10 * (1.0 - v), 0.07 + 0.11 * (1.0 - v), 0.13 + 0.16 * (1.0 - v)]
    } else {
        [0.62 + 0.30 * (1.0 - v), 0.74 + 0.20 * (1.0 - v), 0.86 + 0.12 * (1.0 - v)]
    };
    for (k, (s, o, d)) in [(5.0, 0.3, 0.0), (7.0, 2.1, 0.14), (11.0, 4.0, 0.27)].into_iter().enumerate() {
        if v > hills(u, s, o) + d {
            let f = 1.0 - 0.25 * k as f32;
            c = if dark { [0.10 * f, 0.12 * f, 0.15 * f] } else { [0.50 * f + 0.15, 0.62 * f + 0.1, 0.55 * f + 0.1] };
        }
    }
    let sun = ((u - 0.72) * 1.78).hypot(v - 0.26);
    let g = (-sun * sun * 30.0).exp() * if dark { 0.55 } else { 0.5 };
    let grain = (n(u * 913.0, v * 577.0) - 0.5) * 0.012;
    [c[0] + g + grain, c[1] + g * 0.82 + grain, c[2] + g * 0.55 + grain].map(|x| x.clamp(0.0, 1.0))
}
fn backdrop(w: u32, h: u32, dark: bool) -> std::sync::Arc<Vec<[f32; 3]>> {
    type Key = (u32, u32, bool);
    static C: std::sync::Mutex<Vec<(Key, std::sync::Arc<Vec<[f32; 3]>>)>> = std::sync::Mutex::new(vec![]);
    let mut c = C.lock().unwrap();
    if let Some(e) = c.iter().find(|e| e.0 == (w, h, dark)) {
        return e.1.clone();
    }
    let v: Vec<[f32; 3]> =
        (0..h).flat_map(|y| (0..w).map(move |x| background(dark, (x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32))).collect();
    c.push(((w, h, dark), std::sync::Arc::new(v)));
    c.last().unwrap().1.clone()
}
/// Composite over a backdrop in the display encoding, as sRGB bytes.
fn over(img: &Image, dark: bool) -> Vec<u8> {
    let b = backdrop(img.w, img.h, dark);
    let lut: Vec<u8> = (0..4096)
        .map(|i| (Transfer::Srgb.encode(Transfer::Gamma24.decode(i as f64 / 4095.0)).clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    img.px
        .iter()
        .zip(b.iter())
        .flat_map(|(p, b)| {
            [0, 1, 2, 3].map(|c| if c == 3 { 255 } else { lut[((p[c] + b[c] * (1.0 - p[3])).clamp(0.0, 1.0) * 4095.0 + 0.5) as usize] })
        })
        .collect()
}
fn half(px: &[u8], w: u32, h: u32, k: u32) -> Vec<u8> {
    let (dw, dh) = (w / k, h / k);
    let mut o = Vec::with_capacity((dw * dh * 4) as usize);
    for y in 0..dh {
        for x in 0..dw {
            for c in 0..4 {
                let mut s = 0u32;
                for j in 0..k {
                    for i in 0..k {
                        s += px[(((y * k + j) * w + x * k + i) * 4 + c) as usize] as u32;
                    }
                }
                o.push(((s + k * k / 2) / (k * k)) as u8);
            }
        }
    }
    o
}
fn sheet(path: &std::path::Path, cells: &[(String, Vec<u8>)], cols: u32, cw: u32, ch: u32) {
    let rows = (cells.len() as u32).div_ceil(cols);
    let (gap, cap) = (8, 20);
    let mut c = Canvas::new(cols * (cw + gap) + gap, rows * (ch + cap + gap) + gap, [0.11, 0.11, 0.12, 1.0]);
    let face = Face::ui(500, 12.0);
    for (i, (_, px)) in cells.iter().enumerate() {
        let (x, y) = (gap + (i as u32 % cols) * (cw + gap), gap + (i as u32 / cols) * (ch + cap + gap));
        c.blit(x as i32, (y + cap) as i32, cw, ch, px);
    }
    c.draw(|p| {
        for (i, (l, _)) in cells.iter().enumerate() {
            let (x, y) = (gap + (i as u32 % cols) * (cw + gap), gap + (i as u32 / cols) * (ch + cap + gap));
            p.text(l, x as f32 + 2.0, y as f32 + 14.0, &face, [0.8, 0.8, 0.82, 1.0], 0.0);
        }
    });
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, pn_media::encode_image(&c.image(), pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
}

/// A title as a small picture: drawn at k times the size of the cell.
fn cell(p: &ParamSet, tau: f64, dur: f64, (cw, ch): (u32, u32), k: u32, dark: bool) -> Vec<u8> {
    half(&over(&frame(p, tau, dur, cw * k, ch * k), dark), cw * k, ch * k, k)
}
fn ink(i: &Image) -> f64 {
    i.px.iter().map(|p| p[3] as f64).sum()
}
#[test]
fn every_preset_in_every_shape() {
    let shapes = [("16x9", 480u32, 270u32), ("9x16", 270, 480), ("1x1", 360, 360)];
    for p in TITLE_PRESETS {
        let mut ps = titles::preset(p.id).unwrap_or_else(|| panic!("{}: damaged", p.id));
        for (name, w, h) in shapes {
            let b = titles::measure_params(&ps, Time::ZERO, w * 4, h * 4);
            assert!(!b.missing_font, "{} {name}: its font is not on every Mac", p.id);
            let rolls = ps.i(schemas::title(), schemas::tt::ROLL, Time::ZERO) != 0;
            assert!(
                rolls || b.text.x > -1.0 && b.text.r() < (w * 4) as f32 + 1.0 && b.text.y > -1.0 && b.text.b() < (h * 4) as f32 + 1.0,
                "{} {name}: {:?}",
                p.id,
                b.text
            );
            assert!(ink(&frame(&ps, 2.0, 4.0, w, h)) > 20.0, "{} {name}: nothing is drawn", p.id);
        }
        ps.set_text("text", "");
        assert_eq!(ink(&frame(&ps, 2.0, 4.0, 64, 64)), 0.0, "{}", p.id);
    }
    let Some(dir) = sheets() else { return };
    for (name, w, h) in shapes {
        for dark in [true, false] {
            let cells: Vec<(String, Vec<u8>)> = TITLE_PRESETS
                .iter()
                .map(|p| (format!("{} {}", p.id, p.zh), cell(&titles::preset(p.id).unwrap(), 2.0, 4.0, (w, h), 4, dark)))
                .collect();
            for (n, part) in cells.chunks(if name == "16x9" { 20 } else { 24 }).enumerate() {
                sheet(
                    &dir.join(format!("presets-{name}-{}-{n}.png", if dark { "dark" } else { "light" })),
                    part,
                    if name == "16x9" { 4 } else { 6 },
                    w,
                    h,
                );
            }
        }
    }
}
#[test]
fn every_animation() {
    for (i, a) in TITLE_ANIMS.iter().enumerate().skip(1) {
        let p = make(&format!(r##"{{"text":"光是 Light","size":90,"anim_in":{i},"anim_in_dur":1,"anim_out":{i},"anim_out_dur":1}}"##));
        let rest = ink(&frame(&p, 2.0, 4.0, 240, 135));
        let mid = ink(&frame(&p, 0.45, 4.0, 240, 135));
        assert!(rest > 100.0 && mid > 1.0 && ink(&frame(&p, 0.0, 4.0, 240, 135)) < 1.0, "{}: {rest} {mid}", a.id);
    }
    let Some(dir) = sheets() else { return };
    let (cw, ch) = (240u32, 80u32);
    // the middle band of a frame
    let band = |p: &ParamSet, t: f64| {
        let (w, h) = (cw * 4, ch * 4 * 3 / 2);
        let f = over(&frame(p, t, 4.0, w, h), true);
        let y0 = (h - ch * 4) / 2;
        half(&f[(y0 * w * 4) as usize..((y0 + ch * 4) * w * 4) as usize], w, ch * 4, 4)
    };
    for (lang, text, size) in [("zh", "光是时间的笔触", 190), ("en", "Light writes time", 170)] {
        for (what, at) in [("in", [0.08, 0.2, 0.35, 0.5, 0.7, 0.9]), ("out", [3.1, 3.3, 3.5, 3.65, 3.8, 3.92])] {
            let mut cells = vec![];
            for (i, a) in TITLE_ANIMS.iter().enumerate().skip(1) {
                let p = make(&format!(
                    r##"{{"text":"{text}","size":{size},"weight":700,"max_width":3,"anim_in":{i},"anim_in_dur":1,"anim_out":{i},"anim_out_dur":1}}"##
                ));
                cells.extend(at.map(|t| (format!("{} {} {t:.2}", a.id, a.zh), band(&p, t))));
            }
            for (n, part) in cells.chunks(6 * 15).enumerate() {
                sheet(&dir.join(format!("anim-{what}-{lang}-{n}.png")), part, 6, cw, ch);
            }
        }
    }
    let mut cells = vec![];
    for (i, a) in TITLE_HOLDS.iter().enumerate().skip(1) {
        let p = make(&format!(r##"{{"text":"光是时间的笔触","size":190,"weight":700,"max_width":3,"anim_hold":{i},"hold_period":1.6}}"##));
        cells.extend([0.5, 0.9, 1.3, 1.7, 2.1, 3.4].map(|t| (format!("{} {} {t:.1}", a.id, a.zh), band(&p, t))));
    }
    sheet(&dir.join("anim-hold.png"), &cells, 6, cw, ch);
}
#[test]
fn layouts_and_styles() {
    let run = |from: u32, to: u32| TextRun { from, to, ..Default::default() };
    let rich = |json: &str, runs: Vec<TextRun>| titles::rich_params(&make(json), &runs);
    let read = |t: &str, kind: &str| -> Vec<TextRun> {
        titles::readings(t, kind).into_iter().map(|(a, b, t)| TextRun { ruby: t, ..run(a, b) }).collect()
    };
    let cases: Vec<(&str, ParamSet)> = vec![
        (
            "vertical songti",
            make(
                r##"{"text":"春江潮水连海平，海上明月共潮生。滟滟随波千万里，何处春江无月明！","font":"Songti SC","size":64,"direction":1,"max_width":0.7,"line_spacing":1.6,"align":2,"valign":0,"position":[0.85,0.12]}"##,
            ),
        ),
        (
            "vertical quotes, numbers",
            make(
                r##"{"text":"他说：“2026年11月25日，我们走吧！”——（好的）……于是大家都笑了!? 共3次","font":"PingFang SC","size":60,"direction":1,"max_width":0.75,"line_spacing":1.5}"##,
            ),
        ),
        (
            "vertical Latin",
            make(r##"{"text":"用Pounce剪辑\n第12集 Episode","size":72,"direction":1,"max_width":0.85,"line_spacing":1.6}"##),
        ),
        (
            "vertical ja",
            make(
                r##"{"text":"吾輩は猫である。名前はまだ無い。「ニャー」と泣いていた事だけは記憶している。","font":"Hiragino Mincho ProN","size":60,"direction":1,"max_width":0.75,"line_spacing":1.7}"##,
            ),
        ),
        ("ruby pinyin", rich(r##"{"text":"赛里木湖的清晨","size":110,"weight":600}"##, read("赛里木湖的清晨", "pinyin"))),
        ("furigana", rich(r##"{"text":"漢字を食べる日本語","font":"Hiragino Sans","size":100}"##, read("漢字を食べる日本語", "furigana"))),
        (
            "vertical furigana",
            rich(
                r##"{"text":"漢字を食べる日本語","font":"Hiragino Mincho ProN","size":90,"direction":1}"##,
                read("漢字を食べる日本語", "furigana"),
            ),
        ),
        (
            "rich",
            rich(
                r##"{"text":"一段文字里的重点与 Emphasis","size":80,"weight":500}"##,
                vec![
                    TextRun { color: Some([1.0, 0.8, 0.2, 1.0]), weight: Some(900.0), size: Some(1.35), ..run(5, 7) },
                    TextRun { underline: Some(true), ..run(8, 17) },
                    TextRun { highlight: Some([0.2, 0.45, 1.0, 0.9]), ..run(0, 2) },
                    TextRun { emphasis: Some(true), ..run(2, 4) },
                ],
            ),
        ),
        (
            "strike, baseline",
            rich(
                r##"{"text":"原价 ¥199 现价 ¥99  H2O x2","size":80,"weight":700}"##,
                vec![
                    TextRun { strike: Some(true), color: Some([0.7, 0.7, 0.7, 1.0]), ..run(3, 7) },
                    TextRun { color: Some([1.0, 0.3, 0.25, 1.0]), size: Some(1.4), ..run(11, 14) },
                    TextRun { size: Some(0.6), baseline: Some(-0.12), ..run(17, 18) },
                    TextRun { size: Some(0.6), baseline: Some(0.36), ..run(21, 22) },
                ],
            ),
        ),
        (
            "gradient by character",
            make(r##"{"text":"逐字渐变 Each","size":130,"weight":900,"fill":1,"fill_scope":3,"color":"#ffe45c","color2":"#ff4d6d"}"##),
        ),
        (
            "gradient over the title",
            make(r##"{"text":"整体横向渐变","size":130,"weight":900,"fill":1,"fill_angle":0,"color":"#33e0ff","color2":"#c04dff"}"##),
        ),
        ("radial", make(r##"{"text":"径向","size":200,"weight":900,"fill":2,"color":"#ffffff","color2":"#2f6bff"}"##)),
        (
            "metal",
            make(
                r##"{"text":"鎏金岁月","font":"Songti SC","size":170,"weight":900,"fill":1,"fill_stops":"#fff6d0 0, #f0cd7a 0.38, #a8722a 0.52, #f7dc94 0.66, #7c4f17 1","bevel":1,"bevel_size":4,"shadow":1,"shadow_blur":20}"##,
            ),
        ),
        (
            "three strokes",
            make(
                r##"{"text":"三层描边","size":150,"weight":900,"color":"#ffe14d","stroke_width":6,"stroke_color":"#d4145a","stroke2_width":6,"stroke2_color":"#ffffff","stroke3_width":5,"stroke3_color":"#3a0a4a"}"##,
            ),
        ),
        (
            "gradient stroke",
            make(
                r##"{"text":"渐变描边","size":150,"weight":900,"color":"#101418","stroke_width":7,"stroke_fill":1,"stroke_color":"#ffe45c","stroke_color_b":"#ff3d7f"}"##,
            ),
        ),
        (
            "inner shadow",
            make(
                r##"{"text":"内阴影","size":170,"weight":900,"color":"#f2efe6","inner":1,"inner_offset":[0,5],"inner_blur":9,"inner_color":[0,0,0,0.75]}"##,
            ),
        ),
        (
            "glow",
            make(r##"{"text":"发光文字","size":150,"weight":600,"glow":1,"glow_color":"#27b8ff","glow_radius":50,"glow_strength":150}"##),
        ),
        ("bevel", make(r##"{"text":"浮雕","size":200,"weight":900,"color":"#3f7fd6","bevel":1,"bevel_size":7,"bevel_strength":80}"##)),
        (
            "line boxes",
            make(
                r##"{"text":"逐行底色\n长短不一的两行文字","size":80,"weight":700,"line_spacing":1.45,"box":1,"box_scope":1,"box_color":"#e6343ee6","box_pad":[18,8],"box_radius":10}"##,
            ),
        ),
        (
            "box outline",
            make(r##"{"text":"边框","size":120,"box":1,"box_color":"#00000066","box_stroke":4,"box_pad":[40,20],"box_radius":24}"##),
        ),
        (
            "justify",
            make(
                r##"{"text":"两端对齐的一段中文文字，行末整齐，标点压缩，适合较长的说明与片尾文字排版。The last line stays.","size":52,"align":3,"max_width":0.5,"line_spacing":1.5}"##,
            ),
        ),
        ("features", make(r##"{"text":"0123456789 1/2","size":100,"font":"SF Pro","features":"zero, frac"}"##)),
        (
            "variable weights",
            rich(
                r##"{"text":"轻重粗细 Weight","size":100,"font":"SF Pro"}"##,
                (0..11).map(|i| TextRun { weight: Some((100.0 + 80.0 * i as f32).min(900.0)), ..run(i, i + 1) }).collect(),
            ),
        ),
        ("mixed", make(r##"{"text":"在 iPhone 16 Pro 上拍摄 4K 120fps 视频，Apple ProRes 格式。","size":64,"max_width":0.7}"##)),
        ("credits", make(r##"{"text":"导演\t林晓\n摄影指导\tJane Doe\n剪辑\t周宁","size":64,"line_spacing":1.6}"##)),
        ("missing glyph", make("{\"text\":\"缺字 \u{10FFFD} 与 𠮷\",\"font\":\"Helvetica Neue\",\"size\":110}")),
    ];
    for (name, p) in &cases {
        assert!(ink(&frame(p, 2.0, 4.0, 480, 270)) > 50.0, "{name}");
        // the same every time
        let (a, b) = (frame(p, 2.0, 4.0, 320, 180), frame(p, 2.0, 4.0, 320, 180));
        assert!(a.px == b.px, "{name}");
    }
    let Some(dir) = sheets() else { return };
    let cells: Vec<(String, Vec<u8>)> = cases.iter().map(|(n, p)| (n.to_string(), cell(p, 2.0, 4.0, (640, 360), 3, true))).collect();
    for (n, part) in cells.chunks(9).enumerate() {
        sheet(&dir.join(format!("styles-{n}.png")), part, 3, 640, 360);
    }
}
