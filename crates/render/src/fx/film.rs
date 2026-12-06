//! Film grain, vignette, film stocks, damaged film.
use super::*;

/// Old film twice: the program of SDR is, text for text, the one it always was.
pub(super) static M: Module = Module::new(
    "fx.film",
    &[
        include_str!("film.metal"),
        "#define FM_HDR 0\n#define FM_OLD fm_old",
        include_str!("old_film.metal"),
        "#undef FM_HDR\n#undef FM_OLD\n#define FM_HDR 1\n#define FM_OLD fm_old_hdr",
        include_str!("old_film.metal"),
    ],
);

/// `size`: distance between grains in px@1080. Amounts 0..1. The same frame of the same clip always gets the same grain.
pub(crate) struct Grain {
    pub amount: f32,
    pub size: f32,
    pub softness: f32,
    pub color: f32,
    /// Shadows, midtones, highlights.
    pub response: [f32; 3],
    pub seed: u32,
}
/// `last`: there is nothing to come behind it.
pub(crate) fn grain(c: &mut Ctx, t: &Tex, g: &Grain, last: bool) -> Result<Tex> {
    if g.amount <= 0.0 {
        return Ok(t.clone());
    }
    let size = g.size.max(0.5);
    let (w, h) = (t.width() as f32, t.height() as f32);
    let rows = 1080.0 / size;
    let cols = rows * w / h;
    let frame = c.frame_index().rem_euclid(1 << 24) as u32;
    // one margin cell on the far edges so that the interpolation never clamps inside the frame
    let field = |c: &mut Ctx, k: f32, salt: u32| -> Result<Tex> {
        let (lw, lh) = ((cols * k).ceil() as u32 + 2, (rows * k).ceil() as u32 + 2);
        c.pass(&M, "fm_lattice").params(&[[g.seed * 2 + salt, frame, lw, lh]]).at(lw, lh, fmt::RGBA16F)
    };
    let (mut a, mut b) = (field(c, 1.0, 0)?, field(c, 0.5, 1)?);
    // where several grains share a pixel it shows their average, exactly as a reduced final frame would
    let mut per_px = rows / h;
    while per_px > 4.0 {
        (a, b) = (blur::down2(c, &a)?, blur::down2(c, &b)?);
        per_px *= 0.5
    }
    let samples = (per_px * 1.6).ceil().clamp(1.0, 4.0);
    let u = [[g.amount, g.softness, g.color, per_px], [g.response[0], g.response[1], g.response[2], samples]];
    let pass = c.pass(&M, "fm_grain").ins(&[t, &a, &b]).u(&u);
    if last { pass.out(t) } else { pass.within().like(t) }
}
pub(crate) fn film_grain(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let g = Grain {
        amount: p.pct("amount"),
        size: p.f("size"),
        softness: p.pct("softness"),
        color: p.pct("saturation"),
        response: [p.pct("shadows"), p.pct("midtones"), p.pct("highlights")],
        seed: p.i("seed").max(0) as u32,
    };
    grain(c, t, &g, true)
}
pub(crate) fn vignette(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let amount = p.pct("amount");
    if amount == 0.0 {
        return Ok(t.clone());
    }
    let (mut from, [mut w, mut h]) = c.env.plan.place_of(t);
    // (of a photo, not of what lies beside it in the frame of its album)
    if let Some([x, y]) = c.env.plan.photo() {
        (from[0], from[1]) = (from[0] - w * (1.0 - x) * 0.5, from[1] - h * (1.0 - y) * 0.5);
        (w, h) = (w * x, h * y)
    }
    let (ctr, color, round) = (p.v("center"), c.linear_color(p.v("color")), p.pct("roundness"));
    // roundness: 0 ellipse of the frame, +1 circle, -1 rounded rectangle
    let r = w.hypot(h) * 0.5;
    let k = round.max(0.0);
    let half = [w * 0.5 + (r - w * 0.5) * k, h * 0.5 + (r - h * 0.5) * k];
    let exponent = 2.0 + (-round).max(0.0).powi(2) * 8.0;
    let u = [
        [ctr[0] * w - from[0], ctr[1] * h - from[1], 1.0 / half[0], 1.0 / half[1]],
        [amount, 0.35 + p.pct("size") * 1.3, p.pct("feather") * 0.75, exponent],
        [color[0], color[1], color[2], p.pct("highlights")],
    ];
    c.pass(&M, "fm_vignette").ins(&[t]).u(&u).out(t)
}
/// Characteristic of a film stock in display code values about mid grey.
struct Stock {
    /// Contrast of each layer at mid grey.
    slope: [f32; 3],
    /// How hard the curve ends: 0 keeps detail to the end, 1 flattens out.
    toe: f32,
    shoulder: f32,
    /// Speed of each layer, stops.
    shift: [f32; 3],
    /// Share each layer loses to the other two.
    couple: f32,
    shadow: [f32; 3],
    high: [f32; 3],
    sat: f32,
    black: f32,
    white: f32,
    mono: bool,
}
const PRINT: Stock = Stock {
    slope: [1.24, 1.24, 1.22],
    toe: 0.35,
    shoulder: 0.30,
    shift: [0.02, 0.0, -0.02],
    couple: 0.055,
    shadow: [-0.004, 0.002, 0.004],
    high: [0.008, 0.003, -0.012],
    sat: 0.98,
    black: 0.012,
    white: 0.98,
    mono: false,
};
fn stock(i: i32) -> Stock {
    match i {
        1 => Stock {
            slope: [1.26, 1.24, 1.18],
            shift: [0.16, 0.03, -0.18],
            shadow: [0.008, -0.002, -0.010],
            high: [0.016, 0.006, -0.034],
            sat: 1.0,
            ..PRINT
        },
        2 => Stock {
            slope: [1.20, 1.24, 1.26],
            shift: [-0.14, 0.0, 0.12],
            shadow: [-0.016, 0.002, 0.018],
            high: [-0.010, 0.004, 0.010],
            sat: 0.92,
            ..PRINT
        },
        // camera negative as scanned: long, flat, low saturation
        3 => Stock {
            slope: [0.74, 0.74, 0.73],
            toe: 0.0,
            shoulder: 0.0,
            shift: [0.0; 3],
            couple: 0.02,
            shadow: [0.0; 3],
            high: [0.0; 3],
            sat: 0.84,
            black: 0.085,
            white: 0.88,
            ..PRINT
        },
        // slide film: steep, deep blacks, vivid
        4 => Stock {
            slope: [1.46, 1.48, 1.48],
            toe: 0.6,
            shoulder: 0.5,
            shift: [0.0; 3],
            couple: 0.085,
            shadow: [-0.004, -0.002, 0.010],
            sat: 1.06,
            black: 0.0,
            white: 1.0,
            ..PRINT
        },
        // silver left in the print
        5 => Stock {
            slope: [1.55; 3],
            toe: 0.55,
            shoulder: 0.35,
            shift: [0.0; 3],
            couple: 0.0,
            shadow: [-0.006, 0.0, 0.008],
            high: [0.0; 3],
            sat: 0.42,
            black: 0.006,
            ..PRINT
        },
        6 => Stock {
            slope: [0.96, 0.92, 0.86],
            toe: 0.0,
            shoulder: 0.1,
            shift: [0.14, 0.0, -0.06],
            couple: 0.03,
            shadow: [0.030, 0.018, 0.034],
            high: [0.020, 0.006, -0.040],
            sat: 0.72,
            black: 0.05,
            white: 0.93,
            ..PRINT
        },
        7 => Stock { slope: [1.32; 3], shift: [0.0; 3], couple: 0.0, shadow: [0.0; 3], high: [0.0; 3], sat: 0.0, mono: true, ..PRINT },
        _ => PRINT,
    }
}
pub(crate) fn film_look(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let strength = p.pct("strength");
    let s = stock(p.i("stock"));
    let mut cur = t.clone();
    // the gate weaves and the lamp flickers as the film runs: 24 pictures a second whatever the timeline does
    let frame = (c.t.secs() * 24.0).floor().rem_euclid((1 << 22) as f64) as u32;
    let roll = |k: u32, f: u32| Dice([29, f, k], 0).roll() - 0.5;
    let (weave, flicker) = (p.pct("weave"), p.pct("flicker"));
    if weave > 0.0 {
        let slow = (frame as f32 * 0.31).sin() * 0.5;
        let (x, y) = (weave * 4.0 * c.px * (roll(1, frame) * 0.5 + slow * 0.5), weave * 8.0 * c.px * (roll(2, frame) + slow * 0.4));
        cur = c.pass(&M, "fm_weave").ins(&[&cur]).u(&[[x, y, 0.0, 0.0]]).like(t)?
    }
    let bloom = p.pct("bloom");
    if bloom > 0.0 {
        let level = light::Level { threshold: 0.55, scale: c.white(), limit: 0.45, dim: 0.0 };
        let b = light::Bloom { level, knee: 0.6, radius: 90.0 * c.px, intensity: bloom * 0.9, tint: [1.0; 4], saturation: 0.0, blend: 1 };
        cur = light::bloom(c, &cur, &b)?
    }
    let hal = p.pct("halation");
    if hal > 0.0 {
        let level = light::Level::of(c, p, "halation_threshold");
        let v = light::Halation { level, radius: 20.0, intensity: hal, color: [1.0, 0.36, 0.14, 1.0], spread: 0.6, background: 1.0 };
        cur = light::halate(c, &cur, &v)?
    }
    if strength > 0.0 {
        let k = s.couple;
        // the green layer is held back least by blue: skies stay away from violet
        let rows = [[2.0, -1.1, -0.9], [-0.9, 1.4, -0.5], [-0.9, -1.1, 2.0]];
        let row = |i: usize| -> [f32; 4] { std::array::from_fn(|j| if j > 2 { 0.0 } else { (i == j) as u8 as f32 + k * rows[i][j] }) };
        let u = [
            [s.slope[0], s.slope[1], s.slope[2], s.toe],
            [s.shift[0], s.shift[1], s.shift[2], s.shoulder],
            row(0),
            row(1),
            row(2),
            [s.shadow[0], s.shadow[1], s.shadow[2], 0.0],
            [s.high[0], s.high[1], s.high[2], 0.0],
            [strength, s.sat, s.black, s.white],
            [p.pct("contrast"), p.pct("saturation"), p.pct("fade"), s.mono as u8 as f32],
        ];
        cur = c.pass(&M, "fm_stock").ins(&[&cur]).u(&u).like(t)?
    }
    // dyes: saturated colours denser, or lighter
    let density = p.pct("density");
    if density != 0.0 {
        cur = c.pass(&M, "fm_density").ins(&[&cur]).u(&[[density, 0.0, 0.0, 0.0]]).like(t)?
    }
    let split = p.pct("split");
    if split > 0.0 {
        let s = tones::Split { shadows: p.v("split_shadows"), highlights: p.v("split_highlights"), strength: split, balance: 0.0, preserve: true };
        cur = tones::split(c, &cur, &s)?
    }
    let vignette = p.pct("vignette");
    if vignette > 0.0 || flicker > 0.0 {
        let gain = ((roll(3, frame) * 0.7 + roll(4, frame / 6) * 0.5) * flicker * 0.5).exp2();
        let (w, h) = (t.width() as f32, t.height() as f32);
        cur = c.pass(&M, "fm_lamp").ins(&[&cur]).u(&[[gain, vignette, 2.0 / w, 2.0 / h]]).like(t)?
    }
    let color = if s.mono { 0.0 } else { 0.3 };
    let g = Grain { amount: p.pct("grain"), size: 1.3, softness: 0.35, color, response: [0.75, 1.0, 0.4], seed: 11 };
    grain(c, &cur, &g, true)
}
/// Random numbers 0..1 of one place and moment.
struct Dice([u32; 3], u32);
impl Dice {
    fn roll(&mut self) -> f32 {
        self.1 += 1;
        let [a, b, c] = self.0;
        hash64(&[a, b, c, self.1].map(u32::to_le_bytes).concat(), 5) as u32 as f32 / u32::MAX as f32
    }
}
/// Scratches live for several projected frames, dust for one. Rows of three vectors as in `MarkU`.
fn damage(seed: u32, frame: u32, aspect: f32, scratches: f32, dust: f32) -> (Vec<[[f32; 4]; 3]>, usize) {
    let mut v = vec![];
    for i in 0..7u32 {
        let life = 4 + (Dice([seed, i, 11], 0).roll() * 20.0) as u32;
        let mut d = Dice([seed, i, 4096 + (frame + i * 5) / life], 0);
        if d.roll() > scratches * 0.95 {
            continue;
        }
        let tremble = (Dice([seed, i, frame], 7).roll() - 0.5) * 0.002;
        let (x, width, opacity, light) =
            (d.roll() * aspect + tremble, 0.0004 + 0.0011 * d.roll(), 0.25 + 0.5 * d.roll(), (d.roll() > 0.45) as u8 as f32);
        v.push([[x, width, opacity, light], [2.0 + 5.0 * d.roll(), frame as f32 * 0.5, (d.roll() * 4096.0).floor(), 0.0], [0.0; 4]])
    }
    let n = v.len();
    for i in 0..(dust * 26.0) as u32 {
        let mut d = Dice([seed, frame, 8192 + i], 0);
        let (x, y) = (d.roll() * aspect, d.roll());
        let (light, opacity) = ((d.roll() > 0.35) as u8 as f32, 0.55 + 0.4 * d.roll());
        if d.roll() > 0.86 {
            let (a, len, bend) = (d.roll() * std::f32::consts::TAU, 0.015 + 0.04 * d.roll(), (d.roll() - 0.5) * 0.8);
            let at = |u: f32, w: f32| [x + (a.cos() * u - a.sin() * w) * len, y + (a.sin() * u + a.cos() * w) * len];
            let (m, e) = (at(0.5, bend * 0.7), at(1.0, 0.0));
            v.push([[x, y, len * 1.3, 0.0007], [0.0, opacity, light, 0.0], [m[0], m[1], e[0], e[1]]])
        } else {
            let r = 0.0007 + 0.0042 * d.roll().powi(4);
            v.push([[x, y, r * 1.3 + 0.003, 0.0], [r, opacity, light, (d.roll() * 4096.0).floor()], [0.0; 4]])
        }
    }
    (v, n)
}
pub(crate) fn old_film(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    // film runs at 18 frames per second whatever the timeline does
    let frame = (c.t.secs() * 18.0).floor().rem_euclid((1 << 22) as f64) as u32;
    let seed = p.i("seed").max(0) as u32;
    let (jitter, flicker, hdr) = (p.pct("jitter"), p.pct("flicker"), paint::hdr_out(c.env.plan));
    let rnd = |k: u32, frame: u32| Dice([seed, frame, k], 0).roll() - 0.5;
    let slow = (frame as f32 * 0.35).sin() * 0.5;
    let (w, h) = (t.width() as f32, t.height() as f32);
    let (marks, scratches) = damage(seed, frame, w / h, p.pct("scratches"), p.pct("dust"));
    let gain = 1.0 + (rnd(3, frame) * 0.5 + rnd(4, frame / 5) * 0.4) * flicker * 0.55;
    let u = [
        [scratches as f32, (marks.len() - scratches) as f32, gain, 0.18 * flicker],
        [p.pct("burns"), p.pct("sepia"), p.pct("vignette"), 0.0],
        [h, w / h, jitter * 3.0 * c.px * rnd(1, frame), jitter * 9.0 * c.px * (rnd(2, frame) + slow * 0.6)],
        [f32::from_bits(seed), f32::from_bits(frame), 0.0, 0.0],
    ];
    let none = [[[0.0f32; 4]; 3]];
    let out = c
        .pass(&M, if hdr { "fm_old_hdr" } else { "fm_old" })
        .ins(&[t])
        .u(&u)
        .data(if marks.is_empty() { &none } else { &marks })
        .like(t)?;
    let g = Grain {
        amount: p.pct("grain") * 1.2,
        size: 1.8,
        softness: 0.4,
        color: 0.0,
        response: [0.8, 1.0, 0.7],
        seed: seed.wrapping_add(frame * 3),
    };
    let grained = grain(c, &out, &g, false)?;
    if !hdr || grained.ptr_eq(&out) {
        return Ok(grained);
    }
    c.pass(&M, "fm_spare").ins(&[&grained, &out]).like(t)
}
