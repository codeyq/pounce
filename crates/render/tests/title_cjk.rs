//! title-cjk: the space between Chinese and Latin, and variable fonts, measured in the picture, with the faults that must fail.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::*;
use pn_render::text_ffi::Face;
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;
use serde_json::{Value, json};

const W: u32 = 1280;
const H: u32 = 360;
/// Pixels of a size of 300.
const EM: f64 = 100.0;

fn params(v: &Value) -> ParamSet {
    let mut p = ParamSet::default();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
    }
    p
}
fn draw(v: &Value) -> Image {
    let p = params(v);
    let enc = Encoding::new(space("rec709"), 203.0, 100.0);
    let t = titles::render_title(&gpu().main, &Request { params: &p, t: Time::from_secs(2.0), tau: 2.0, dur: 4.0, w: W, h: H, enc }).unwrap();
    read_image(&gpu().main, &t, "rec709").unwrap()
}
fn with(base: &Value, more: Value) -> Value {
    let mut b = base.clone();
    for (k, v) in more.as_object().unwrap() {
        b[k] = v.clone()
    }
    b
}
/// From and to of every letter along the line, to a fraction of a pixel: letters whose ink is one piece.
fn pieces(i: &Image) -> Vec<[f64; 2]> {
    let col: Vec<f64> = (0..W).map(|x| (0..H).map(|y| i.px[(y * W + x) as usize][3] as f64).fold(0.0, f64::max)).collect();
    let mut v: Vec<[f64; 2]> = vec![];
    let mut open = false;
    for (x, a) in col.iter().enumerate() {
        if *a > 0.02 && !open {
            v.push([x as f64 + 1.0 - a, 0.0]);
            open = true
        }
        if *a <= 0.02 && open {
            v.last_mut().unwrap()[1] = x as f64 - 1.0 + col[x - 1];
            open = false
        }
    }
    v
}
/// Space between letter n and the next.
fn gaps(i: &Image) -> Vec<f64> {
    pieces(i).windows(2).map(|w| w[1][0] - w[0][1]).collect()
}
/// Between Chinese and Latin, digits too, on both sides: the space that is asked for, an eighth of the size by itself. Nowhere else: not between two of
/// one kind, not where a space was typed, not beside punctuation.
#[test]
fn chinese_and_latin_keep_a_distance() {
    let base = |text: &str| json!({"text": text, "font": "PingFang SC", "weight": 500, "size": 300, "max_width": 4});
    // (text, which of its gaps are between the two)
    let texts: [(&str, &[bool]); 6] = [
        ("田H田", &[true, true]),
        ("日日HH日", &[false, true, false, true]),
        ("田2日", &[true, true]),
        ("田 H 田", &[false, false]),
        ("日、H", &[false, false]),
        ("田日田", &[false, false]),
    ];
    for (text, both) in texts {
        let none = gaps(&draw(&with(&base(text), json!({"cjk_spacing": 0}))));
        assert_eq!(none.len(), both.len(), "{text}: {none:?}");
        // off by how much at most
        let off = |v: &Value, spacing: f64| {
            let g = gaps(&draw(v));
            assert_eq!(g.len(), none.len());
            g.iter().zip(&none).zip(both).map(|((g, n), b)| (g - n - if *b { spacing / 1000.0 * EM } else { 0.0 }).abs()).fold(0.0, f64::max)
        };
        for (spacing, v) in [(125.0, base(text)), (250.0, with(&base(text), json!({"cjk_spacing": 250}))), (60.0, with(&base(text), json!({"cjk_spacing": 60})))] {
            let d = off(&v, spacing);
            println!("{text} {spacing}: {d:.2} pixels");
            assert!(d < 0.6, "{text} {spacing}: {d}");
            // everywhere instead of there
            let everywhere = off(&with(&v, json!({"cjk_spacing": 0, "tracking": spacing})), spacing);
            assert!(both.iter().all(|b| *b) || everywhere > 2.0, "{text} {spacing}: {everywhere}");
            if both.contains(&true) {
                let (ignored, half) = (off(&with(&v, json!({"cjk_spacing": 0})), spacing), off(&with(&v, json!({"cjk_spacing": spacing / 2.0})), spacing));
                assert!(ignored > 2.0 && half > 2.0, "{text} {spacing}: {ignored} {half}");
            }
        }
    }
}
fn ink(i: &Image) -> f64 {
    i.px.iter().map(|p| p[3] as f64).sum()
}
/// Variable fonts: any weight, not just those that have a name, each heavier than the one before (PingFang has no axes here); the axes of a font by
/// their names, each with an effect all the way, limited to its range. A font with named weights only is the fault that the first of these has to see.
#[test]
fn variable_fonts_take_any_place_on_their_axes() {
    // the widths of the stems of an I, in steps of 25
    let stems = |font: &str, text: &str| -> Vec<f64> {
        (12..=28).map(|n| ink(&draw(&json!({"text": text, "font": font, "weight": n * 25, "size": 300, "max_width": 4})))).collect()
    };
    let steps = |v: &[f64]| v.windows(2).filter(|w| w[1] > w[0] * 1.002).count();
    let mut seen = vec![];
    for (font, text) in [("", "IHE"), ("SF Pro", "IHE"), ("New York", "IHE"), ("PingFang SC", "永日"), ("SF Mono", "IHE"), ("SF Pro Rounded", "IHE")] {
        let axes = titles::font_axes(font);
        let Some(a) = axes.iter().find(|a| a.tag == "wght" && a.min <= 300.0 && a.max >= 700.0) else {
            println!("'{font}' has no weights from 300 to 700: {:?}", axes.iter().map(|a| (a.tag.clone(), a.min, a.max)).collect::<Vec<_>>());
            continue;
        };
        let v = stems(font, text);
        println!("'{font}' {:?}: {} of 16 steps", (a.min, a.max), steps(&v));
        assert_eq!(steps(&v), 16, "'{font}': {v:.0?}");
        seen.push(font);
    }
    assert!(!seen.is_empty(), "no variable font");
    let named = stems("Helvetica Neue", "IHE");
    assert!(titles::font_axes("Helvetica Neue").is_empty() && steps(&named) < 8, "named weights only: {}", steps(&named));
    // axes by name
    let mut tried = 0;
    for font in ["", "SF Pro", "New York", "Skia", "PingFang SC", "SF Compact"] {
        let (face, found) = Face::resolve(font, 400, false, 300.0);
        if !font.is_empty() && !found {
            continue;
        }
        let base = json!({"text": "Hamburg 永", "font": font, "weight": 400, "size": 200, "max_width": 4});
        let plain = draw(&base);
        let apart = |a: &Image, b: &Image| a.px.iter().zip(&b.px).filter(|(a, b)| (a[3] - b[3]).abs() > 0.2).count();
        assert_eq!(apart(&draw(&with(&base, json!({"axes": "zzzz=3"}))), &plain), 0, "'{font}': an axis it does not have");
        for a in titles::font_axes(font) {
            let at = |v: f32| draw(&with(&base, json!({"axes": format!("{}={v}", a.tag)})));
            let (lo, mid, hi) = (at(a.min), at((a.min + a.max) / 2.0), at(a.max));
            let (x, y, z) = (apart(&lo, &mid), apart(&mid, &hi), apart(&lo, &hi));
            println!("'{font}' {} {} to {}: {x} {y} {z} pixels", a.tag, a.min, a.max);
            // some axes are there without an effect on these letters
            if z < 100 {
                continue;
            }
            tried += 1;
            assert!(z > x.min(y), "'{font}' {}: the middle lies between", a.tag);
            assert_eq!((apart(&at(a.max + 5000.0), &hi), apart(&at(a.min - 5000.0), &lo)), (0, 0), "'{font}' {}: limited to its range", a.tag);
            // the picture is of the place that CoreText says the font stands at
            for v in [a.min, (a.min + a.max) / 2.0, a.max] {
                let f = face.with_axes(&[(a.tag.clone(), v)]);
                // it says nothing of an axis that is where it always is
                let got = f.place(&a.tag).unwrap_or(a.def);
                assert!((got - v).abs() <= 1e-3 * (a.max - a.min), "'{font}' {}: at {got}, not {v}", a.tag);
            }
        }
    }
    assert!(tried >= 2, "{tried} axes");
}
/// A word of Latin letters and digits in Chinese or Japanese is one word: wherever the line has room for it, it is not torn, in lines and in columns, by the
/// rules and by the strict ones; in sentences that begin and end with what may (rules written here, not those of the product).
#[test]
fn latin_words_stay_whole() {
    let words = ["HDR10", "A7R", "A7R5", "H265", "Rec709", "ProRes", "Zf", "4K60p", "24.5%", "iPhone15"];
    let texts = [
        ("Hiragino Sans", ["この作品は", "で撮影されました。", "ソニーの", "で収録した映像です。", "納品は", "になります。"]),
        ("PingFang SC", ["这部作品用", "拍摄而成。", "相机是", "两台机器，", "在电影里用", "信号交付。"]),
    ];
    let mut torn = vec![];
    let (mut lines, mut broken) = (0, 0);
    for (font, t) in texts {
        for (k, w) in words.iter().enumerate() {
            let x = words[(k + 4) % words.len()];
            let text = format!("{}{w}{}{}{x}{}{}{w}{}", t[0], t[1], t[2], t[3], t[4], t[5]);
            for strict in [0, 1] {
                for direction in [0, 1] {
                    for max in (14..130).step_by(2) {
                        let p = params(&json!({"text": text, "font": font, "size": 60, "max_width": max as f64 / 100.0, "line_breaking": if strict == 1 { "strict" } else { "normal" }, "direction": if direction == 1 { "vertical" } else { "horizontal" }}));
                        let b = titles::measure_params(&p, Time::ZERO, 1920, 1080);
                        let across = |l: &titles::LineBounds| if direction == 1 { l.rect.h } else { l.rect.w };
                        let room = max as f32 / 100.0 * if direction == 1 { 1080.0 } else { 1920.0 };
                        lines += b.lines.len();
                        for (i, l) in b.lines.iter().enumerate().take(b.lines.len().saturating_sub(1)) {
                            broken += 1;
                            // what is torn, and the length of it: where it does not fit into a line by itself it has to be
                            for v in [*w, x] {
                                for (a, m) in text.match_indices(v) {
                                    if a < l.end && l.end < a + m.len() {
                                        let alone = params(&json!({"text": v, "font": font, "size": 60, "max_width": 4, "direction": if direction == 1 { "vertical" } else { "horizontal" }}));
                                        let need = across(&titles::measure_params(&alone, Time::ZERO, 1920, 1080).lines[0]);
                                        if need + 60.0 < room {
                                            torn.push(format!("{v} of {need:.0} in {room:.0}, {font} strict {strict} vertical {direction}: {:?}", b.lines.iter().skip(i).take(2).map(|l| &text[l.start..l.end]).collect::<Vec<_>>()));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(lines > 10_000 && broken > 8_000, "{lines} {broken}");
    assert!(torn.is_empty(), "{} torn:\n{}", torn.len(), torn.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}
/// Kinsoku, strict, against the lists of JIS X 4051 and GB/T 15834 written here: sentences by chance of both languages at every width, in lines and in columns. No
/// line begins with what closes, with small kana, the long mark or a mark of repetition, none ends with what opens; nothing is lost.
#[test]
fn no_line_begins_or_ends_with_what_may_not() {
    const NOT_FIRST: &str = "、。，．：；？！）」』】〕〉》｝］’”々ゝゞヽヾーぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ・…‥";
    const NOT_LAST: &str = "（「『【〔〈《｛［‘“";
    let ja: Vec<&str> = "この映画は|とても|きれいな|ジャケット|っていう|「静かな|光」|（夜明け前）|でしょう？|はい、|そうです。|ちょっと|待って！|々々|ページ|・|カメラ|、|しゃしん|『雪』|みゅーじっく|……|を撮影した。".split('|').collect();
    let zh: Vec<&str> = "这部电影|非常|安静，|“清晨的光”|（黎明之前）|对吧？|是的。|《冰川》|走吧！|他说：|摄影机|；|‘远山’|……|在水边|【注】|慢慢地|展开、|消失。".split('|').collect();
    let mut x = 2463534242u64;
    let mut rnd = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    let (mut said, mut breaks) = (vec![], 0);
    for (font, words) in [("Hiragino Sans", &ja), ("PingFang SC", &zh)] {
        for _ in 0..60 {
            // (no runs of what holds together that are longer than a line: one of them at a time)
            let mut text = String::new();
            for _ in 0..8 + rnd(10) {
                let w = words[rnd(words.len())];
                if !(w.chars().all(|c| NOT_FIRST.contains(c)) && text.chars().last().is_none_or(|c| NOT_FIRST.contains(c))) {
                    text += w
                }
            }
            for direction in ["horizontal", "vertical"] {
                for max in (30..130).step_by(7) {
                    let p = params(&json!({"text": text, "font": font, "size": 60, "max_width": max as f64 / 100.0, "line_breaking": "strict", "direction": direction}));
                    let b = titles::measure_params(&p, Time::ZERO, 1920, 1080);
                    let lines: Vec<&str> = b.lines.iter().map(|l| &text[l.start..l.end]).collect();
                    if lines.concat() != text {
                        said.push(format!("{direction} {max}: {lines:?} of {text}"));
                    }
                    for (i, l) in lines.iter().enumerate() {
                        breaks += (i > 0) as usize;
                        let (a, z) = (l.chars().next(), l.chars().last());
                        // (a text may begin with anything, and end so)
                        if i > 0 && a.is_some_and(|c| NOT_FIRST.contains(c)) {
                            said.push(format!("{font} {direction} {max}: a line begins with {}: {lines:?}", a.unwrap()));
                        }
                        if i + 1 < lines.len() && z.is_some_and(|c| NOT_LAST.contains(c)) {
                            said.push(format!("{font} {direction} {max}: a line ends with {}: {lines:?}", z.unwrap()));
                        }
                    }
                }
            }
        }
    }
    assert!(breaks > 5000, "{breaks}");
    assert!(said.is_empty(), "{} of {breaks}:\n{}", said.len(), said.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}
