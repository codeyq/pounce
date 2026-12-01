//! What is told of a title's bounds is what is drawn: the box that a selection, a hit and the notice "outside of the frame" go by holds every pixel, and the
//! ink of a plain title ends where its pixels end. Titles by chance: fonts with and without an italic of their own, weights, columns, strokes, shadow, glow,
//! bevel, box, accent line. Nothing here is the product's word but the bounds.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;
use serde_json::{Value, json};

const W: u32 = 960;
const H: u32 = 540;
struct Rng(u64);
impl Rng {
    fn of(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % n
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.of(n) == 0
    }
}
const TEXTS: [&str; 10] = ["Agfy Qj|", "你好，世界", "Wide ÅÉÎ\nsecond line", "江南\n梅雨时节", "مرحبا", "fiffl AVAWA", "「引用」とテスト", "x", "0123456789", "ﬃ ǅ Ω ß"];
const FONTS: [&str; 8] = ["PingFang SC", "Helvetica Neue", "Songti SC", "Zapfino", "Times New Roman", "Hiragino Sans", "SF Pro", "Snell Roundhand"];
/// A title by chance, and how it is styled in words.
fn title(g: &mut Rng) -> (Value, Vec<&'static str>) {
    let mut v = json!({
        "text": TEXTS[g.of(TEXTS.len())], "font": FONTS[g.of(FONTS.len())], "size": 20 + g.of(110), "weight": 100 * (1 + g.of(9)), "align": (["left", "center", "right", "justify"][g.of(4)]),
        "valign": (["top", "middle", "bottom"][g.of(3)]), "tracking": g.of(200) as i64 - 50, "line_spacing": 0.7 + g.of(120) as f64 / 100.0,
        "position": [0.35 + g.of(30) as f64 / 100.0, 0.35 + g.of(30) as f64 / 100.0],
        "shadow_offset": [g.of(60) as i64 - 30, g.of(60) as i64 - 30], "box_color": [0, 0, 1, 1], "shadow_color": [0, 0, 0, 1],
    });
    let mut style = vec![];
    let mut set = |on: bool, name: &'static str, more: Value| {
        if on {
            style.push(name);
            more.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        }
        on
    };
    set(g.one_in(6), "vertical", json!({"direction": "vertical"}));
    set(g.one_in(3), "italic", json!({"italic": true}));
    if set(g.one_in(3), "stroke", json!({"stroke_width": 1 + g.of(20)})) && set(g.one_in(2), "stroke2", json!({"stroke2_width": 1 + g.of(12)})) {
        set(g.one_in(2), "stroke3", json!({"stroke3_width": 1 + g.of(12)}));
    }
    set(g.one_in(4), "shadow", json!({"shadow": true, "shadow_blur": g.of(50)}));
    if set(g.one_in(5), "box", json!({"box": true})) {
        set(g.one_in(2), "outline", json!({"box_stroke": 1 + g.of(12)}));
    }
    set(g.one_in(5), "glow", json!({"glow": true, "glow_radius": 4 + g.of(60)}));
    set(g.one_in(8), "line", json!({"line": true}));
    set(g.one_in(8), "bevel", json!({"bevel": true}));
    (v, style)
}
fn params(v: &Value) -> ParamSet {
    let mut p = ParamSet::default();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
    }
    p
}
#[test]
fn bounds_hold_what_is_drawn() {
    let mut g = Rng(0x9e37_79b9_7f4a_7c15);
    let enc = || Encoding::new(space("rec709"), 203.0, 100.0);
    let (mut out, mut ink, mut plain, mut seen) = (vec![], vec![], 0, std::collections::BTreeSet::new());
    for n in 0..900 {
        let (v, style) = title(&mut g);
        let p = params(&v);
        let t = Time::from_secs(2.0);
        let tex = titles::render_title(&gpu().main, &Request { params: &p, t, tau: 2.0, dur: 4.0, w: W, h: H, enc: enc() }).unwrap();
        let i = read_image(&gpu().main, &tex, "rec709").unwrap();
        let (mut x0, mut y0, mut x1, mut y1) = (W as f32, H as f32, 0.0f32, 0.0f32);
        for (k, px) in i.px.iter().enumerate() {
            // (what is under a hundredth is not looked for: glows and shadows end gently)
            if px[3] > 0.01 {
                let (x, y) = ((k as u32 % W) as f32, (k as u32 / W) as f32);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1.0), y1.max(y + 1.0));
            }
        }
        assert!(x1 > x0, "{n}: nothing is drawn: {v}");
        seen.extend(style.iter().copied());
        let b = titles::measure_params(&p, t, W, H);
        let what = || format!("{n}: {} of {} px in {}, {}: drawn [{x0}, {y0}, {x1}, {y1}]", v["text"], v["size"], v["font"], style.join("+"));
        let o = b.outer;
        let over = [o.x - x0, o.y - y0, x1 - o.r(), y1 - o.b()].into_iter().fold(f32::MIN, f32::max);
        if over > 1.0 {
            out.push((over, format!("{}, told [{:.1}, {:.1}, {:.1}, {:.1}]", what(), o.x, o.y, o.r(), o.b())));
        }
        if style.iter().all(|s| ["italic", "vertical"].contains(s)) {
            let k = b.ink;
            // (what lies outside of the frame is not seen, and what is seen of the rest may end anywhere)
            if k.x < 0.0 || k.y < 0.0 || k.r() > W as f32 || k.b() > H as f32 || x0 < 1.0 || y0 < 1.0 || x1 >= W as f32 || y1 >= H as f32 {
                continue;
            }
            plain += 1;
            let off = [k.x - x0, k.y - y0, k.r() - x1, k.b() - y1].into_iter().map(f32::abs).fold(0.0, f32::max);
            if off > 1.5 {
                ink.push((off, format!("{}, ink [{:.1}, {:.1}, {:.1}, {:.1}]", what(), k.x, k.y, k.r(), k.b())));
            }
        }
    }
    assert!(plain > 100 && seen.len() == 11, "{plain} {seen:?}");
    let worst = |v: &mut Vec<(f32, String)>| {
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.iter().take(12).map(|x| format!("{:.1} px: {}", x.0, x.1)).collect::<Vec<_>>().join("\n")
    };
    assert!(out.is_empty() && ink.is_empty(), "{} drawn outside of their bounds:\n{}\n{} with other ink:\n{}", out.len(), worst(&mut out), ink.len(), worst(&mut ink));
}
