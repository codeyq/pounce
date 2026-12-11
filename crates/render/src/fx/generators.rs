//! Generated pictures: colours, test signals, countdown, timecode. Code values of Rec.709 (the source space of generator clips).
use super::*;
use crate::text_ffi::{Canvas, Face};

pub(super) static M: Module = Module::new("fx.generators", &[include_str!("generators.metal")]);

pub(crate) fn generator(cmd: &mut Cmd, env: &Env, l: &Layer, info: &mut RenderInfo) -> Result<Tex> {
    let mut c = Ctx::new(cmd, env, l.local_t, l.src_space);
    let c = &mut c;
    // one that is not here or was not reviewed shows nothing, and says so
    let plugged = match l.clip.generator.starts_with(pn_model::plug::PLUG) {
        true => match plug::known(&l.clip.generator, env.plan.opts.live, info) {
            Some(p) => Some(p),
            None => return solid(c, [0.0; 4]),
        },
        false => None,
    };
    if l.clip.generator.starts_with(pn_model::plugins::OGRAF) {
        return html::generated(c, l, info);
    }
    if l.clip.generator.starts_with(pn_model::plugins::OFX) {
        return match ofx::generated(c, l, info) {
            Some(t) => Ok(t),
            None => solid(c, [0.0; 4]),
        };
    }
    let Some(s) = schemas::generator(&l.clip.generator) else {
        info.warn("fx", format!("unknown generator '{}'", l.clip.generator));
        return solid(c, [0.0; 4]);
    };
    let p = P::new(s, &l.clip.gen_params, l.local_t);
    if let Some(x) = plugged {
        let when = plug::When { secs: c.secs(), frame: c.frame_index() as f32, progress: share(l), ..Default::default() };
        return match plug::run(c, &p, &x, &[], when, info)? {
            Some(t) => Ok(t),
            None => solid(c, [0.0; 4]),
        };
    }
    match s.id {
        "solid" => {
            let k = c.code_color(p.v("color"));
            solid(c, [k[0] * k[3], k[1] * k[3], k[2] * k[3], k[3]])
        }
        "gradient" => {
            let a = p.rad("angle");
            let u = [c.code_color(p.v("color_a")), c.code_color(p.v("color_b")), [a.cos(), a.sin(), p.f("radial"), 0.0], [0.0; 4]];
            make(c, "gn_gradient", u)
        }
        "ramp" => make(c, "gn_ramp", [[p.i("steps") as f32, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4]]),
        "checkerboard" => {
            let u = [c.code_color(p.v("a")), c.code_color(p.v("b")), [(p.f("size") * c.px).max(0.5), 0.0, 0.0, 0.0], [0.0; 4]];
            make(c, "gn_checker", u)
        }
        "noise" => {
            let z = (p.f("speed") as f64 * c.t.secs()).rem_euclid(65536.0) as f32;
            let u = [(p.f("scale") * c.px).max(0.5), z, 0.35 + 2.4 * p.pct("contrast"), 0.0];
            make(c, "gn_noise", [u, [0.0; 4], [0.0; 4], [0.0; 4]])
        }
        "grid" => {
            let u = [c.code_color(p.v("color")), [0.0; 4], [(p.f("spacing") * c.px).max(1.0), p.f("width") * c.px, 0.0, 0.0], [0.0; 4]];
            make(c, "gn_grid", u)
        }
        "zone_plate" => {
            // phase k r² in timeline px: at the left and right edge the local frequency is `freq` times half a cycle per px
            let k = std::f32::consts::PI * p.f("freq") / env.plan.seq.width.max(1) as f32;
            make(c, "gn_zone", [[k, 1.0 / c.k, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4]])
        }
        "smpte_bars" => {
            let (w, h) = c.size();
            boxes(c, [0.0, 0.0, 0.0, 1.0], &smpte_bars(w, h))
        }
        "color_checker" => {
            let (w, h) = c.size();
            boxes(c, [0.105, 0.105, 0.105, 1.0], &color_checker(w, h, l.src_space))
        }
        "countdown" => countdown(c, l),
        "timecode" => timecode(c, &p, l),
        "ebu_bars" => {
            let (w, h) = c.size();
            boxes(c, [0.0, 0.0, 0.0, 1.0], &ebu_bars(w, h, if p.i("level") == 1 { 1.0 } else { 0.75 }))
        }
        "timer" => timer(c, &p, l),
        "bt2111_bars" => {
            let (w, h) = c.size();
            boxes(c, [0.0, 0.0, 0.0, 1.0], &bt2111_bars(w, h, p.i("signal")))
        }
        "palette" => palette(c, &p),
        pn_model::spectrum::ID => spectrum(c, &p, l),
        // it is heard, not seen
        "tone" | "ltc" => solid(c, [0.0; 4]),
        k => bail!("generator '{k}' is not implemented"),
    }
}
/// How much of the clip is over.
fn share(l: &Layer) -> f32 {
    let (from, long) = l.clip.life_run();
    ((l.seq_t - from).secs() / long.secs().max(1e-6)).clamp(0.0, 1.0) as f32
}
fn make(c: &mut Ctx, kernel: &'static str, u: [[f32; 4]; 4]) -> Result<Tex> {
    let (w, h) = c.size();
    c.pass(&M, kernel).u(&u).at(w, h, fmt::RGBA16F)
}
/// (x0, y0, x1, y1) px, code value at the left and right edge; the fourth of the left one: 1, or the number of steps of one width in between.
type Box_ = [[f32; 4]; 3];
fn flat(r: [f32; 4], c: [f32; 3]) -> Box_ {
    let v = [c[0], c[1], c[2], 1.0];
    [r, v, v]
}
fn boxes(c: &mut Ctx, background: [f32; 4], list: &[Box_]) -> Result<Tex> {
    let (w, h) = c.size();
    let u = [background, [list.len() as f32, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4]];
    c.pass(&M, "gn_boxes").u(&u).data(list).at(w, h, fmt::RGBA32F)
}
/// SMPTE RP 219 multiformat bars with -I / +Q patches. Percentages are R'G'B' code values; -I and +Q are the decoded Y'CbCr codes of the standard.
fn smpte_bars(w: u32, h: u32) -> Vec<Box_> {
    let (wf, hf) = (w as f32, h as f32);
    let y = [0.0, (hf * 7.0 / 12.0).round(), (hf * 8.0 / 12.0).round(), (hf * 9.0 / 12.0).round(), hf];
    let d = (wf / 8.0).round();
    // seven bars between the side panels; the middle one takes up the rounding, as in the standard's pixel tables
    let k = (206.0 * wf / 1920.0).round();
    let e: Vec<f32> = (0..=7).map(|i| if i <= 3 { d + i as f32 * k } else { wf - d - (7 - i) as f32 * k }).collect();
    // positions inside the bars in units of one bar
    let at = |u: f32| {
        let i = (u.floor() as usize).min(6);
        (e[i] + (e[i + 1] - e[i]) * (u - i as f32)).round()
    };
    let p = 0.75;
    let mut o = vec![flat([0.0, y[0], d, y[1]], [0.4; 3]), flat([wf - d, y[0], wf, y[1]], [0.4; 3])];
    let bars = [[p, p, p], [p, p, 0.0], [0.0, p, p], [0.0, p, 0.0], [p, 0.0, p], [p, 0.0, 0.0], [0.0, 0.0, p]];
    o.extend(bars.iter().enumerate().map(|(i, v)| flat([e[i], y[0], e[i + 1], y[1]], *v)));
    let ycc = |y: f32, cb: f32, cr: f32| -> [f32; 3] {
        let (m, off, _) = yuv_matrix(1, false, 10);
        m.apply([(y / 1023.0) as f64 - off[0], (cb / 1023.0) as f64 - off[1], (cr / 1023.0) as f64 - off[2]]).map(|v| v as f32)
    };
    let (minus_i, plus_q) = (ycc(244.0, 612.0, 395.0), ycc(141.0, 697.0, 606.0));
    o.push(flat([0.0, y[1], d, y[2]], [0.0, 1.0, 1.0]));
    o.push(flat([d, y[1], e[1], y[2]], minus_i));
    o.push(flat([e[1], y[1], wf - d, y[2]], [p; 3]));
    o.push(flat([wf - d, y[1], wf, y[2]], [0.0, 0.0, 1.0]));
    o.push(flat([0.0, y[2], d, y[3]], [1.0, 1.0, 0.0]));
    o.push(flat([d, y[2], e[1], y[3]], plus_q));
    o.push([[e[1], y[2], e[6], y[3]], [0.0, 0.0, 0.0, 1.0], [1.0; 4]]);
    o.push(flat([e[6], y[2], e[7], y[3]], [1.0; 3]));
    o.push(flat([wf - d, y[2], wf, y[3]], [1.0, 0.0, 0.0]));
    // pluge
    o.push(flat([0.0, y[3], wf, y[4]], [0.15; 3]));
    let t = 1.0 / 3.0;
    let steps = [(1.5, 0.0), (2.0, 1.0), (5.0 * t / 2.0, 0.0), (t, -0.02), (t, 0.0), (t, 0.02), (t, 0.0), (t, 0.04), (1.0, 0.0)];
    let mut u = 0.0;
    for (n, v) in steps {
        o.push(flat([at(u), y[3], at(u + n), y[4]], [v; 3]));
        u += n
    }
    o
}
/// EBU bars 100/0/75/0 (or 100/0/100/0): eight bars of one width, white at full level.
fn ebu_bars(w: u32, h: u32, p: f32) -> Vec<Box_> {
    let bars = [[1.0; 3], [p, p, 0.0], [0.0, p, p], [0.0, p, 0.0], [p, 0.0, p], [p, 0.0, 0.0], [0.0, 0.0, p], [0.0; 3]];
    let x = |i: usize| (w as f32 * i as f32 / 8.0).round();
    bars.iter().enumerate().map(|(i, c)| flat([x(i), 0.0, x(i + 1), h as f32], *c)).collect()
}
/// Space of the bars of BT.2111.
pub fn bars_space(p: &ParamSet) -> ColorSpace {
    let s = schemas::generator("bt2111_bars").expect("a generator");
    space(if p.value(s, "signal", Time::ZERO)[0].round() == 0.0 { "hlg" } else { "pq" })
}
/// Rec. ITU-R BT.2111-3 (05/2025): 10-bit codes of tables 2, 3 and 4, places of table 1, figures 1 to 3, ramps of tables 5 and 6.
/// `signal`: HLG narrow range, PQ narrow range, PQ full range.
fn bt2111_bars(w: u32, h: u32, signal: i32) -> Vec<Box_> {
    type Codes = [[i32; 3]; 6];
    const HLG: Codes = [[713, 719, 316], [538, 709, 718], [512, 706, 296], [651, 286, 705], [639, 269, 164], [227, 147, 702]];
    const PQ: Codes = [[569, 572, 381], [485, 566, 571], [474, 565, 368], [537, 362, 564], [531, 351, 257], [318, 236, 563]];
    const FULL: Codes = [[589, 593, 370], [491, 586, 592], [479, 585, 355], [552, 348, 584], [545, 335, 225], [296, 201, 582]];
    let full = signal == 2;
    let (white, rec709) = [(721, HLG), (573, PQ), (594, FULL)][signal.clamp(0, 2) as usize];
    let (top, black, grey) = if full { (1023, 0, 409) } else { (940, 64, 414) };
    let steps: [i32; 13] = if full {
        [0, 0, 102, 205, 307, 409, 512, 614, 716, 818, 921, 1023, 1023]
    } else {
        [4, 64, 152, 239, 327, 414, 502, 590, 677, 765, 852, 940, 1019]
    };
    let dark = if full { [0, 19, 41] } else { [48, 80, 99] };
    let code = |c: f32| if full { c / 1023.0 } else { (c - 64.0) / 876.0 };
    let of = |c: [i32; 3]| c.map(|c| code(c as f32));
    let one = |c: i32| of([c; 3]);
    let x = |n: i32| (n as f32 * w as f32 / 1920.0).round();
    let y = |n: i32| (n as f32 * h as f32 / 12.0).round();
    let (hf, wf) = (h as f32, w as f32);
    // edges of the bars: d d d e d d d between the sides
    let e = [240, 446, 652, 858, 1062, 1268, 1474, 1680];
    let mut o = vec![flat([0.0, 0.0, x(240), y(7)], one(grey)), flat([x(1680), 0.0, wf, y(7)], one(grey))];
    for (i, m) in [[1, 1, 1], [1, 1, 0], [0, 1, 1], [0, 1, 0], [1, 0, 1], [1, 0, 0], [0, 0, 1]].into_iter().enumerate() {
        let at = |v: i32| of(m.map(|k| if k == 1 { v } else { black }));
        o.push(flat([x(e[i]), 0.0, x(e[i + 1]), y(1)], at(top)));
        o.push(flat([x(e[i]), y(1), x(e[i + 1]), y(7)], at(white)));
    }
    // steps: the first under white, then two under every bar
    o.push(flat([0.0, y(7), x(240), y(8)], one(white)));
    o.push(flat([x(1680), y(7), wf, y(8)], one(white)));
    o.push(flat([x(240), y(7), x(446), y(8)], one(steps[0])));
    for i in 0..12 {
        let (a, b) = (e[1 + i / 2], e[2 + i / 2]);
        let m = (a + b) / 2;
        let (l, r) = if i % 2 == 0 { (a, m) } else { (m, b) };
        o.push(flat([x(l), y(7), x(r), y(8)], one(steps[i + 1])));
    }
    // the ramp: one code a pixel in 1920 of them
    let (stand, way, first, last) = if full { (618, 1022, 1, 1022) } else { (559, 1014, 5, 1018) };
    let (a, b) = (x(240 + stand), x(240 + stand + way));
    let ends = [first as f32, last as f32].map(code);
    o.push(flat([0.0, y(8), x(240), y(9)], one(black)));
    o.push(flat([x(240), y(8), a, y(9)], one(steps[0])));
    o.push([[a, y(8), b, y(9)], [ends[0], ends[0], ends[0], way as f32], [ends[1], ends[1], ends[1], 1.0]]);
    o.push(flat([b, y(8), wf, y(9)], one(steps[12])));
    // below: colours of BT.709 at the sides, black, white
    for (i, c) in rec709.into_iter().enumerate() {
        let a = if i < 3 { 80 * i as i32 } else { 1680 + 80 * (i as i32 - 3) };
        o.push(flat([x(a), y(9), x(a + 80), hf], of(c)));
    }
    let mut a = 240;
    for (n, c) in
        [(136, black), (70, dark[0]), (68, black), (70, dark[1]), (68, black), (70, dark[2]), (238, black), (438, white), (282, black)]
    {
        o.push(flat([x(a), y(9), x(a + n), hf], one(c)));
        a += n
    }
    o
}
/// Colours side by side, with what they are called (sRGB).
fn palette(c: &mut Ctx, p: &P) -> Result<Tex> {
    let (w, h) = c.size();
    let (wf, hf) = (w as f32, h as f32);
    let n = p.i("count").clamp(1, 8) as usize;
    let given: Vec<[f32; 4]> = (1..=n).map(|i| p.v(["color1", "color2", "color3", "color4", "color5", "color6", "color7", "color8"][i - 1])).collect();
    let layout = p.i("layout");
    let edge = |i: usize, len: f32| (len * i as f32 / n as f32).round();
    let field = |i: usize| match layout {
        1 => [0.0, edge(i, hf), wf, edge(i + 1, hf)],
        // a band at the bottom of the frame
        2 => [edge(i, wf), (hf * 0.82).round(), edge(i + 1, wf), hf],
        _ => [edge(i, wf), 0.0, edge(i + 1, wf), hf],
    };
    let list: Vec<Box_> = given
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let k = c.code_color(*v);
            flat(field(i), [k[0], k[1], k[2]])
        })
        .collect();
    let mut t = boxes(c, [0.0; 4], &list)?;
    if p.f("labels") > 0.5 {
        let size = (0.026 * wf.min(hf)).min(0.15 * wf / if layout == 1 { 1.0 } else { n as f32 }).max(4.0);
        let (face, _) = Face::resolve("SF Mono", 500, false, size);
        for (i, v) in given.iter().enumerate() {
            let s: String = v[..3].iter().fold("#".into(), |s, x| s + &format!("{:02X}", (x.clamp(0.0, 1.0) * 255.0).round() as u8));
            let r = field(i);
            // ink that can be read on it
            let lum = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
            let y = 0.2126 * lum(v[0]) + 0.7152 * lum(v[1]) + 0.0722 * lum(v[2]);
            let ink = if y > 0.179 { c.code_color([0.0, 0.0, 0.0, 1.0]) } else { c.code_color([1.0; 4]) };
            t = draw_text(c, &t, &s, &face, ((r[0] + r[2]) * 0.5, if layout == 1 { (r[1] + r[3]) * 0.5 } else { r[3] - 2.2 * size }), ink, 0.0)?;
        }
    }
    Ok(t)
}
/// The bands of a sound as bars, a wave or a ring (`pn_model::spectrum`).
fn spectrum(c: &mut Ctx, p: &P, l: &Layer) -> Result<Tex> {
    let (w, h) = (c.size().0 as f32, c.size().1 as f32);
    let n = p.i("count").clamp(4, 128) as usize;
    let v = pn_model::spectrum::bars(&pn_model::spectrum::at(p.text(pn_model::spectrum::KEPT), l.local_t.secs()), n);
    let list: Vec<[f32; 4]> = v.chunks(4).map(|x| std::array::from_fn(|i| x.get(i).copied().unwrap_or(0.0))).collect();
    let pos = p.v("position");
    let (style, wide, high) = (p.i("style"), p.pct("width") * w, p.pct("height") * h);
    // (a ring is as wide as it may be in both directions)
    let wide = if style == 3 { p.pct("width") * w.min(h) } else { wide };
    let u = [
        c.code_color(p.v("color")),
        c.code_color(p.v("color_b")),
        [pos[0] * w, pos[1] * h, wide.max(1.0), high.max(1.0)],
        [n as f32, style as f32, p.pct("thickness").clamp(0.02, 1.0), p.f("round")],
    ];
    c.pass(&M, "gn_spectrum").u(&u).data(&list).at(w as u32, h as u32, fmt::RGBA16F)
}
/// X-Rite ColorChecker Classic (after November 2014), CIE L*a*b* under D50.
pub const COLOR_CHECKER: [[f64; 3]; 24] = [
    [37.54, 14.37, 14.92],
    [64.66, 19.27, 17.50],
    [49.32, -3.82, -22.54],
    [43.46, -12.74, 22.72],
    [54.94, 9.61, -24.79],
    [70.48, -32.26, -0.37],
    [62.73, 35.83, 56.50],
    [39.43, 10.75, -45.17],
    [50.57, 48.64, 16.67],
    [30.10, 22.54, -20.87],
    [71.77, -24.13, 58.19],
    [71.51, 18.24, 67.37],
    [28.37, 15.42, -49.80],
    [54.38, -39.72, 32.27],
    [42.43, 51.05, 28.62],
    [81.80, 2.67, 80.41],
    [50.63, 51.28, -14.12],
    [49.57, -29.71, -28.32],
    [95.19, -1.03, 2.93],
    [81.29, -0.57, 0.44],
    [66.89, -0.75, -0.06],
    [50.76, -0.13, 0.14],
    [35.63, -0.46, -0.48],
    [20.64, 0.07, -0.46],
];
/// CIE D50 (xy).
const D50: (f64, f64) = (0.34567, 0.35850);
/// CIE L*a*b* (D50) -> linear RGB of a D65 gamut, Bradford adapted.
pub fn lab_to_rgb(lab: [f64; 3], g: Gamut) -> [f64; 3] {
    let fy = (lab[0] + 16.0) / 116.0;
    let f = [fy + lab[1] / 500.0, fy, fy - lab[2] / 200.0]
        .map(|t| if t > 6.0 / 29.0 { t * t * t } else { 3.0 * (6.0f64 / 29.0).powi(2) * (t - 4.0 / 29.0) });
    let w = white_xyz(D50);
    g.to_xyz().inverse().mul(&bradford(D50, g.white())).apply([f[0] * w[0], f[1] * w[1], f[2] * w[2]])
}
/// Patch rectangles (x0, y0, x1, y1 px) of the chart, row by row from dark skin to black.
pub fn color_checker_patches(w: u32, h: u32) -> Vec<[f32; 4]> {
    let cell = (h as f32 * 0.84 / 4.0).min(w as f32 * 0.84 / 6.0);
    let (x0, y0, gap) = ((w as f32 - cell * 6.0) * 0.5, (h as f32 - cell * 4.0) * 0.5, cell * 0.07);
    (0..24)
        .map(|i| {
            let (x, y) = (x0 + (i % 6) as f32 * cell, y0 + (i / 6) as f32 * cell);
            [x + gap, y + gap, x + cell - gap, y + cell - gap].map(f32::round)
        })
        .collect()
}
fn color_checker(w: u32, h: u32, s: ColorSpace) -> Vec<Box_> {
    let code = |lab: &[f64; 3]| lab_to_rgb(*lab, s.gamut).map(|v| s.tf.encode(v) as f32);
    color_checker_patches(w, h).into_iter().zip(&COLOR_CHECKER).map(|(r, lab)| flat(r, code(lab))).collect()
}
/// Coverage of one line of text and the offset of its baseline start.
fn text_mask(c: &mut Ctx, s: &str, face: &Face) -> (Tex, f32, f32) {
    let m = face.metrics();
    let (pad, size) = (4.0, face.size());
    let (w, h) = ((s.chars().count() as f32 * size * 0.9 + pad * 2.0).ceil() as u32, (m.ascent + m.descent + pad * 2.0).ceil() as u32);
    let mut cv = Canvas::new(w, h, [0.0; 4]);
    let mut width = 0.0;
    cv.draw(|pen| width = pen.text(s, pad, pad + m.ascent, face, [1.0; 4], 0.0));
    (c.env.q.texture_from(w, h, fmt::RGBA8, &cv.px), width, pad)
}
/// Centres `s` on (x, y) px by its digits' height over `t`. `plate`: opacity of a dark plate behind it.
fn draw_text(c: &mut Ctx, t: &Tex, s: &str, face: &Face, (x, y): (f32, f32), color: [f32; 4], plate: f32) -> Result<Tex> {
    let m = face.metrics();
    let (mask, width, pad) = text_mask(c, s, face);
    let ox = (x - width * 0.5 - pad).round();
    let oy = (y + m.cap * 0.5 - pad - m.ascent).round();
    let half = [width * 0.5 + m.cap * 0.55, m.cap * 0.95];
    let u = [color, [ox, oy, 0.0, 0.0], [x, y, m.cap * 0.22, plate], [half[0], half[1], 0.0, 0.0]];
    c.pass(&M, "gn_text").ins(&[t, &mask]).u(&u).like(t)
}
/// Seconds left in the clip (or in what it is a part of), one sweep of the hand per second.
fn countdown(c: &mut Ctx, l: &Layer) -> Result<Tex> {
    let (from, long) = l.clip.life_run();
    let left = (from + long - l.seq_t).secs().max(0.0);
    let n = left.ceil().max(1.0);
    let t = make(c, "gn_leader", [[(n - left).clamp(0.0, 1.0) as f32, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4]])?;
    let (w, h) = (t.width() as f32, t.height() as f32);
    let s = format!("{n:.0}");
    let (face, _) = Face::resolve("Helvetica Neue", 700, false, h * if s.len() > 1 { 0.36 } else { 0.56 });
    draw_text(c, &t, &s, &face, (w * 0.5, h * 0.5), [0.07, 0.07, 0.07, 1.0], 0.0)
}
fn timecode(c: &mut Ctx, p: &P, l: &Layer) -> Result<Tex> {
    let q = &c.env.plan.seq;
    let s = q.rate.timecode(q.rate.to_frame(l.seq_t + q.start_tc), q.drop_frame);
    let t = solid(c, [0.0; 4])?;
    let (face, _) = Face::resolve("Menlo", 700, false, (p.f("size") * c.px).max(4.0));
    let pos = p.v("position");
    draw_text(c, &t, &s, &face, (pos[0] * t.width() as f32, pos[1] * t.height() as f32), [1.0, 1.0, 1.0, 1.0], 0.62)
}

/// Time on the clock of a timer. `t`: seconds since the head of the clip, at the beginning of its frame.
pub fn timer_text(t: f64, down: bool, start: f64, format: usize, rate: FrameRate) -> String {
    // the frame decides, not a rounding of it; a clock that counts down stands at 0 in the end
    let v = if down { (start - t).max(0.0) } else { start + t };
    let u = v + 1e-9;
    let whole = if down && format != 2 && format != 4 && format != 5 { (v - 1e-9).ceil().max(0.0) as u64 } else { u as u64 };
    let (h, m, s) = (whole / 3600, whole / 60 % 60, whole % 60);
    match format {
        1 => format!("{h}:{m:02}:{s:02}"),
        2 => format!("{}:{:02}.{}", whole / 60, s, ((u - u.floor()) * 10.0) as u64),
        3 => format!("{whole}"),
        4 => format!("{whole}.{:02}", ((u - u.floor()) * 100.0) as u64),
        5 => {
            let f = ((u - u.floor()) / rate.frame_dur().secs() + 1e-6) as u64;
            format!("{h}:{m:02}:{s:02}:{f:02}")
        }
        _ => format!("{}:{:02}", whole / 60, s),
    }
}
fn timer(c: &mut Ctx, p: &P, l: &Layer) -> Result<Tex> {
    let rate = c.env.plan.seq.rate;
    let t = (rate.snap_down(l.seq_t) - l.clip.life_run().0).secs().max(0.0);
    let s = timer_text(t, p.i("mode") == 1, p.f("start") as f64, p.i("format") as usize, rate);
    let t = solid(c, [0.0; 4])?;
    let (face, _) = Face::resolve("SF Pro", p.i("weight") as u16, false, (p.f("size") * c.px).max(4.0));
    // digits of one width: the clock does not jump about
    let face = face.with_features(&[("tnum".into(), 1)]);
    let (pos, color) = (p.v("position"), c.code_color(p.v("color")));
    draw_text(c, &t, &s, &face, (pos[0] * t.width() as f32, pos[1] * t.height() as f32), color, if p.f("plate") > 0.5 { 0.62 } else { 0.0 })
}
