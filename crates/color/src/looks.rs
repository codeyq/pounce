//! Built-in LUTs generated procedurally (no third-party data): camera log -> Rec.709 conversions and creative looks (Rec.709 gamma 2.4 in and out).
use crate::drt::*;
use crate::lut::Lut;
use crate::space::*;
pub struct LookDef {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub group: &'static str,
}
const fn l(id: &'static str, en: &'static str, zh: &'static str, group: &'static str) -> LookDef {
    LookDef { id, en, zh, group }
}
/// Built-in looks. They are made for finished pictures (Rec.709, gamma 2.4), but for the group "film" (`input`).
pub const LOOKS: &[LookDef] = &[
    l("clean_cinema", "Clean Cinema", "干净电影", "cinema"),
    l("print_warm", "Print Film Warm", "胶片暖调", "cinema"),
    l("print_cool", "Print Film Cool", "胶片冷调", "cinema"),
    l("teal_orange", "Teal & Orange", "青橙", "cinema"),
    l("bleach", "Bleach Bypass", "漂白旁路", "cinema"),
    l("silver", "Silver Desat", "银盐低饱和", "cinema"),
    l("night_blue", "Day for Night", "日拍夜", "cinema"),
    l("neon", "Neon Night", "霓虹夜", "cinema"),
    l("travel_vivid", "Travel Vivid", "旅行鲜明", "travel"),
    l("golden_hour", "Golden Hour", "黄金时刻", "travel"),
    l("alpine", "Alpine Clear", "高山通透", "travel"),
    l("ocean", "Ocean Teal", "海洋青", "travel"),
    l("desert", "Desert Dust", "沙漠暖尘", "travel"),
    l("forest", "Forest Deep", "森林浓绿", "travel"),
    l("pastel", "Pastel Air", "清透粉彩", "soft"),
    l("matte", "Matte Fade", "哑光褪色", "soft"),
    l("vintage", "Vintage 70s", "复古七零", "soft"),
    l("cream", "Cream Skin", "奶油肤色", "soft"),
    l("noir", "Noir B&W", "黑色电影", "mono"),
    l("mono_soft", "Soft B&W", "柔和黑白", "mono"),
    l("sepia", "Sepia", "棕褐", "mono"),
    l("film_print", "Film Print", "胶片拷贝", "film"),
    l("film_print_warm", "Film Print, Warm", "胶片拷贝 暖", "film"),
    l("film_print_cool", "Film Print, Cool", "胶片拷贝 冷", "film"),
    l("film_vivid", "Vivid Film", "鲜艳胶片", "film"),
    l("film_mono", "Black and White Film", "黑白胶片", "film"),
    l("contrast_low", "Low Contrast", "低反差", "utility"),
    l("contrast_high", "High Contrast", "高反差", "utility"),
];
/// Space that a built-in LUT expects: "rec709" = a finished picture.
pub fn input(id: &str) -> Option<&'static str> {
    if let Some(sp) = id.strip_suffix("_to_rec709") {
        return find_space(sp).filter(|s| s.space.scene_referred()).map(|s| s.id);
    }
    if is_chart(id) {
        return Some("rec709");
    }
    LOOKS.iter().find(|l| l.id == id).map(|l| if l.group == "film" { crate::film::INPUT } else { "rec709" })
}
/// What a colour chart has left of a clip: a table whose points are its name (`chart_shown::Table`).
pub fn is_chart(id: &str) -> bool {
    id.starts_with(crate::chart_shown::LOOK)
}
/// Is there a built-in LUT of this name? (Making one takes a while; asking does not.)
pub fn exists(id: &str) -> bool {
    match id.strip_suffix("_to_rec709") {
        Some(sp) => find_space(sp).is_some_and(|s| s.space.scene_referred()),
        None if is_chart(id) => crate::chart_shown::Table::read(id).is_some(),
        None => LOOKS.iter().any(|l| l.id == id),
    }
}
/// "log2_709:<space id>" style conversions exposed per camera: builtin:<space>_to_rec709
pub fn builtin(id: &str) -> Option<Lut> {
    if let Some(sp) = id.strip_suffix("_to_rec709") {
        let s = find_space(sp)?.space;
        if !s.scene_referred() {
            return None;
        }
        let d = DrtParams::new(Drt::Pounce, s.gamut, space("rec709"), 100.0).clip(s.tf.sensor_clip());
        return Some(Lut::from_fn(65, &format!("{sp} to Rec.709"), |v| d.apply(v.map(|x| s.tf.decode(x as f64))).map(|x| x as f32)));
    }
    if is_chart(id) {
        return crate::chart_shown::Table::read(id).map(|t| t.lut());
    }
    let def = LOOKS.iter().find(|l| l.id == id)?;
    if let Some(f) = crate::film::Film::of(id) {
        let c = space(crate::film::INPUT);
        let m = c.gamut.to(crate::film::LAYERS);
        return Some(Lut::from_fn(65, def.en, |v| f.render(m.apply(v.map(|x| c.tf.decode(x as f64)))).map(|x| x as f32)));
    }
    Some(Lut::from_fn(33, def.en, |v| look(def.id, v)))
}
type V = [f32; 3];
fn luma(v: V) -> f32 {
    0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
}
fn map(v: V, f: impl Fn(f32) -> f32) -> V {
    v.map(f)
}
fn sat(v: V, k: f32) -> V {
    let y = luma(v);
    map(v, |x| y + (x - y) * k)
}
fn mixv(a: V, b: V, t: f32) -> V {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// S-curve around 0.45 with strength k (k>0 more contrast), fixed at 0 and 1.
fn scurve(x: f32, k: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let p = 1.0 + k.abs();
    let s = if x < 0.45 { 0.45 * (x / 0.45).powf(p) } else { 1.0 - 0.55 * ((1.0 - x) / 0.55).powf(p) };
    if k >= 0.0 { s } else { x * 2.0 - s }
}
/// Split tone: add tint by luminance (shadows, highlights), luminance preserving.
fn split(v: V, sh: V, hi: V, k: f32) -> V {
    let y = luma(v);
    let (ws, wh) = ((1.0 - smooth(0.0, 0.55, y)) * smooth(0.0, 0.06, y), smooth(0.4, 0.95, y) * (1.0 - smooth(0.97, 1.0, y)));
    let t: V = std::array::from_fn(|i| v[i] + (sh[i] * ws + hi[i] * wh) * k);
    let dy = luma(t) - y;
    map(t, |x| x - dy)
}
fn lift(v: V, a: f32, b: f32) -> V {
    map(v, |x| a + x * (b - a))
}
fn hue_band(v: V, center: f32, width: f32) -> f32 {
    let (mx, mn) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
    let d = mx - mn;
    if d < 1e-4 {
        return 0.0;
    }
    let h = if mx == v[0] {
        ((v[1] - v[2]) / d).rem_euclid(6.0)
    } else if mx == v[1] {
        (v[2] - v[0]) / d + 2.0
    } else {
        (v[0] - v[1]) / d + 4.0
    } / 6.0;
    let dist = ((h - center + 0.5).rem_euclid(1.0) - 0.5).abs();
    (1.0 - smooth(width * 0.4, width, dist)) * smooth(0.03, 0.25, d / mx.max(1e-4))
}
/// Scale saturation / shift luma inside a hue band.
fn hue_sat(v: V, center: f32, width: f32, ks: f32, dl: f32) -> V {
    let w = hue_band(v, center, width);
    let s = sat(v, 1.0 + (ks - 1.0) * w);
    map(s, |x| x + dl * w)
}
/// Turns the hues of a band: + = from blue over magenta, red, yellow, green and cyan to blue.
fn rot(v: V, center: f32, width: f32, deg: f32) -> V {
    let w = hue_band(v, center, width);
    let (c, s) = ((deg * w).to_radians().cos(), (deg * w).to_radians().sin());
    let y = luma(v);
    let (cb, cr) = ((v[2] - y) * 0.5389, (v[0] - y) * 0.6350);
    let (cb2, cr2) = (cb * c - cr * s, cb * s + cr * c);
    let (r, b) = (y + cr2 / 0.6350, y + cb2 / 0.5389);
    [r, (y - 0.2126 * r - 0.0722 * b) / 0.7152, b]
}
const RED: f32 = 0.0;
const ORANGE: f32 = 0.07;
const YELLOW: f32 = 0.15;
const GREEN: f32 = 0.33;
const CYAN: f32 = 0.5;
const BLUE: f32 = 0.62;
fn look(id: &str, v: V) -> V {
    let s = |v: V, k: f32| map(v, |x| scurve(x, k));
    let o = match id {
        "clean_cinema" => {
            let a = s(v, 0.12);
            let a = split(a, [-0.01, 0.0, 0.015], [0.015, 0.005, -0.015], 1.0);
            let a = hue_sat(a, GREEN, 0.12, 0.85, -0.01);
            sat(a, 0.96)
        }
        "print_warm" => {
            let a = s(v, 0.28);
            let a = lift(a, 0.018, 0.965);
            let a = split(a, [-0.015, 0.008, 0.012], [0.035, 0.012, -0.035], 1.0);
            let a = rot(a, GREEN, 0.14, 10.0);
            hue_sat(hue_sat(a, BLUE, 0.14, 0.82, -0.02), RED, 0.1, 1.06, -0.015)
        }
        "print_cool" => {
            let a = s(v, 0.25);
            let a = lift(a, 0.02, 0.96);
            let a = split(a, [-0.02, 0.005, 0.03], [0.0, 0.01, 0.01], 1.0);
            sat(hue_sat(a, YELLOW, 0.1, 0.85, 0.0), 0.95)
        }
        "teal_orange" => {
            let a = s(v, 0.18);
            let a = split(a, [-0.05, 0.012, 0.045], [0.05, 0.015, -0.05], 1.0);
            let a = rot(rot(a, GREEN, 0.13, 28.0), BLUE, 0.13, -22.0);
            hue_sat(hue_sat(a, ORANGE, 0.09, 1.12, 0.0), CYAN, 0.14, 1.1, -0.02)
        }
        "bleach" => {
            let a = sat(v, 0.45);
            let y = luma(v);
            let a = mixv(a, map(a, |x| if x < 0.5 { 2.0 * x * y } else { 1.0 - 2.0 * (1.0 - x) * (1.0 - y) }), 0.55);
            s(a, 0.12)
        }
        "silver" => {
            let a = sat(s(v, 0.15), 0.62);
            split(lift(a, 0.015, 0.975), [0.0, 0.004, 0.016], [0.01, 0.006, -0.006], 1.0)
        }
        "night_blue" => {
            let a = map(v, |x| x.powf(1.25) * 0.62);
            let a = sat(a, 0.45);
            split(a, [-0.04, 0.0, 0.07], [-0.03, 0.0, 0.05], 1.2)
        }
        "neon" => {
            let a = s(v, 0.22);
            let a = split(a, [-0.02, -0.015, 0.06], [0.03, -0.01, 0.03], 1.0);
            let a = hue_sat(a, BLUE, 0.16, 1.2, 0.0);
            hue_sat(rot(a, RED, 0.12, -10.0), RED, 0.12, 1.18, 0.0)
        }
        "travel_vivid" => {
            let a = s(v, 0.14);
            let a = hue_sat(a, BLUE, 0.15, 1.18, -0.025);
            let a = hue_sat(a, GREEN, 0.15, 1.12, 0.0);
            hue_sat(a, ORANGE, 0.1, 1.06, 0.01)
        }
        "golden_hour" => {
            let a = s(v, 0.1);
            let a = split(a, [0.005, 0.0, -0.005], [0.07, 0.03, -0.07], 1.0);
            let a = rot(a, YELLOW, 0.12, -8.0);
            hue_sat(a, ORANGE, 0.12, 1.12, 0.015)
        }
        "alpine" => {
            let a = s(v, 0.16);
            let a = split(a, [-0.01, 0.0, 0.02], [0.0, 0.004, 0.012], 1.0);
            let a = hue_sat(a, BLUE, 0.16, 1.15, -0.04);
            hue_sat(rot(a, GREEN, 0.14, -8.0), GREEN, 0.14, 0.95, -0.01)
        }
        "ocean" => {
            let a = s(v, 0.12);
            let a = rot(rot(a, BLUE, 0.15, -14.0), GREEN, 0.12, 14.0);
            let a = hue_sat(a, CYAN, 0.16, 1.2, 0.0);
            split(a, [-0.015, 0.012, 0.02], [0.02, 0.006, -0.012], 1.0)
        }
        "desert" => {
            let a = s(v, 0.12);
            let a = split(a, [0.02, 0.0, -0.02], [0.045, 0.02, -0.04], 1.0);
            hue_sat(hue_sat(a, BLUE, 0.16, 0.75, 0.01), ORANGE, 0.12, 1.1, 0.0)
        }
        "forest" => {
            let a = s(v, 0.18);
            let a = rot(a, GREEN, 0.15, 12.0);
            let a = hue_sat(a, GREEN, 0.15, 0.9, -0.04);
            split(lift(a, 0.012, 0.98), [-0.01, 0.014, 0.008], [0.02, 0.012, -0.02], 1.0)
        }
        "pastel" => {
            let a = map(v, |x| x.powf(0.88));
            let a = sat(lift(a, 0.05, 0.97), 0.8);
            split(a, [0.0, 0.01, 0.025], [0.02, 0.0, 0.012], 1.0)
        }
        "matte" => {
            let a = lift(s(v, 0.08), 0.07, 0.94);
            sat(split(a, [0.0, 0.006, 0.02], [0.015, 0.008, -0.01], 1.0), 0.9)
        }
        "vintage" => {
            let a = lift(s(v, 0.1), 0.055, 0.93);
            let a = split(a, [0.0, 0.02, 0.01], [0.05, 0.03, -0.05], 1.0);
            sat(rot(a, RED, 0.12, 8.0), 0.85)
        }
        "cream" => {
            let a = map(v, |x| x.powf(0.94));
            let a = hue_sat(a, ORANGE, 0.1, 0.92, 0.025);
            split(lift(a, 0.02, 0.975), [0.01, 0.004, 0.0], [0.02, 0.012, -0.01], 1.0)
        }
        "noir" => {
            let y = 0.36 * v[0] + 0.50 * v[1] + 0.14 * v[2];
            [scurve(y, 0.5); 3]
        }
        "mono_soft" => {
            let y = 0.30 * v[0] + 0.59 * v[1] + 0.11 * v[2];
            [0.03 + 0.93 * scurve(y, 0.05); 3]
        }
        "sepia" => {
            let y = luma(v);
            split([scurve(y, 0.1); 3], [0.05, 0.015, -0.04], [0.06, 0.03, -0.07], 1.0)
        }
        "contrast_low" => s(v, -0.22),
        "contrast_high" => s(v, 0.35),
        _ => v,
    };
    o.map(|x| x.clamp(0.0, 1.0))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Hue (degrees) and chroma of a display colour in OKLab.
    fn hue(v: V) -> (f64, f64) {
        let z = Gamut::Rec709.to_xyz().apply(v.map(|x| (x as f64).max(0.0).powf(2.4)));
        let m1 = crate::Mat3([
            0.8189330101,
            0.3618667424,
            -0.1288597137,
            0.0329845436,
            0.9293118715,
            0.0361456387,
            0.0482003018,
            0.2643662691,
            0.6338517070,
        ]);
        let m2 = crate::Mat3([
            0.2104542553,
            0.7936177850,
            -0.0040720468,
            1.9779984951,
            -2.4285922050,
            0.4505937099,
            0.0259040371,
            0.7827717662,
            -0.8086757660,
        ]);
        let o = m2.apply(m1.apply(z).map(|x| x.cbrt()));
        (o[2].atan2(o[1]).to_degrees().rem_euclid(360.0), o[1].hypot(o[2]))
    }
    /// Water, sky and foliage go to teal in the teal looks, never to violet; skin stays skin.
    #[test]
    fn teal_is_teal() {
        for id in ["teal_orange", "ocean"] {
            let l = builtin(id).unwrap();
            for w in
                [[0.10, 0.28, 0.45], [0.22, 0.42, 0.62], [0.35, 0.55, 0.75], [0.15, 0.35, 0.42], [0.45, 0.62, 0.85], [0.08, 0.16, 0.36]]
            {
                let (a, b) = (hue(w), hue(l.sample(w)));
                assert!(b.0 < a.0 + 1.0 && b.0 > 170.0, "{id}: {w:?} turns from {a:?} to {b:?}");
                assert!(b.1 > a.1 * 0.6, "{id}: {w:?} loses its colour, {a:?} to {b:?}");
            }
            for g in [[0.25, 0.42, 0.18], [0.35, 0.5, 0.25]] {
                let (a, b) = (hue(g), hue(l.sample(g)));
                assert!(b.0 > a.0 - 1.0 && b.0 < 200.0, "{id}: green {g:?} turns from {a:?} to {b:?}");
            }
            for s in [[0.78, 0.58, 0.48], [0.55, 0.38, 0.30], [0.36, 0.24, 0.19]] {
                let (a, b) = (hue(s), hue(l.sample(s)));
                assert!((b.0 - a.0).abs() < 14.0, "{id}: skin {s:?} turns from {a:?} to {b:?}");
            }
        }
    }
    #[test]
    fn looks_are_sane() {
        for d in LOOKS {
            let l = builtin(d.id).unwrap();
            let (k, w) = (l.sample([0.0; 3]), l.sample([1.0; 3]));
            assert!(luma(k) < 0.12, "{} black {k:?}", d.id);
            assert!(luma(w) > 0.55, "{} white {w:?}", d.id);
            let mut last = -1.0;
            for i in 0..=32 {
                let y = luma(l.sample([i as f32 / 32.0; 3]));
                assert!(y >= last - 0.012, "{} not monotone at {i}", d.id);
                last = y
            }
        }
        for s in ["nlog", "slog3-sgamut3cine", "dlogm", "dlog-dgamut", "applelog"] {
            let l = builtin(&format!("{s}_to_rec709")).unwrap();
            let sp = space(s);
            let g = l.sample([sp.mid_grey() as f32; 3]);
            assert!((g[0] - 0.40).abs() < 0.01, "{s} grey {g:?}");
        }
    }
}
