//! Mosaic, edges, tone effects, glitch, scanlines.
use super::*;

pub(super) static M: Module = Module::new("fx.stylize", &[include_str!("stylize.metal")]);

pub(crate) fn mosaic(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (w, h) = (t.width() as f32, t.height() as f32);
    let (size, shape) = (p.f("size") * c.px, p.i("shape"));
    if size < 1.0 {
        return Ok(t.clone());
    }
    let (ctr, half) = (p.v("center"), p.v("region_size"));
    let half = [(half[0] * w).max(0.5), (half[1] * h).max(0.5)];
    let feather = p.pct("feather") * half[0].min(half[1]);
    // cells are laid out from the middle of the frame
    let origin = [w * 0.5, h * 0.5];
    // rows of hexagons and triangles are lower than their cells are wide, and every other one is moved by half a cell
    let row = if matches!(shape, 1 | 2) { size * 0.866_025_4 } else { size };
    let spare = if matches!(shape, 1 | 2) { 2.0 } else { 0.0 };
    let first = [(-origin[0] / size).floor() - spare, (-origin[1] / row).floor() - spare];
    let cols = ((w - origin[0]) / size).ceil() + spare - first[0];
    let rows = ((h - origin[1]) / row).ceil() + spare - first[1];
    let across = if shape == 2 { cols * 2.0 } else { cols };
    let u = |scale: f32| {
        [
            [origin[0], origin[1], size, scale],
            [ctr[0] * w, ctr[1] * h, half[0], half[1]],
            [feather, p.f("region"), across, rows],
            [first[0], first[1], 0.0, 0.0],
        ]
    };
    if matches!(shape, 0 | 3) {
        let rows_ = c.pass(&M, "st_rows").ins(&[t]).u(&u(1.0)).at(across as u32, t.height(), fmt::RGBA32F)?;
        let cells = c.pass(&M, "st_columns").ins(&[&rows_]).u(&u(1.0)).at(across as u32, rows as u32, fmt::RGBA16F)?;
        return c.pass(&M, "st_mosaic").modes(&[shape, 0]).ins(&[t, &cells]).u(&u(1.0)).like(t);
    }
    // the others: a box pyramid down to some twenty texels per cell, then the share of each texel that lies in it
    let (mut l, mut k) = (t.clone(), 1.0f32);
    while size / k > 40.0 {
        l = c.pass(&M, "st_half").ins(&[&l]).at(l.width().div_ceil(2), l.height().div_ceil(2), l.format())?;
        k *= 2.0
    }
    let cells = c.pass(&M, "st_cells_of").modes(&[shape, 0]).ins(&[&l]).u(&u(1.0 / k)).at(across as u32, rows as u32, fmt::RGBA16F)?;
    c.pass(&M, "st_mosaic").modes(&[shape, 0]).ins(&[t, &cells]).u(&u(1.0 / k)).like(t)
}
/// Variance (px²) the 3×3 derivative of `st_edges` adds.
const DERIVATIVE: f32 = 0.36;
pub(crate) fn edge_detect(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (color, bg, style) = (c.code_color(p.v("color")), c.code_color(p.v("background")), p.i("style"));
    // the pencil needs tone from a wider surrounding, the others just the edge scale
    let s = (p.f("thickness") * c.px * if style == 3 { 1.4 } else { 0.6 }).max(DERIVATIVE.sqrt());
    let pre = (s * s - DERIVATIVE).sqrt();
    let soft = blur::gaussian(c, t, pre, pre)?;
    // a step of height 1 reaches 1 at any scale: the gradient of a blurred step is 1 / (sqrt(tau) sigma)
    let gain = s * std::f32::consts::TAU.sqrt();
    let u = [color, bg, [p.pct("threshold"), gain, 0.0, 0.0]];
    let pass = c.pass(&M, "st_edges").modes(&[style, 0]).ins(&[t, &soft]).u(&u);
    if style != 2 {
        return pass.out(t);
    }
    let out = pass.like(t)?;
    let radius = p.f("thickness") * c.px * 18.0;
    let b = light::Bloom {
        level: light::Level { threshold: 0.08, scale: 1.0, limit: 0.0, dim: 0.0 },
        knee: 0.8,
        radius,
        intensity: 2.2,
        tint: [1.0; 4],
        saturation: 0.35,
        blend: 0,
    };
    light::bloom(c, &out, &b)
}
pub(crate) fn posterize(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let u = [[p.i("levels").max(2) as f32, p.pct("softness"), 0.0, 0.0], [0.0; 4], [0.0; 4]];
    c.pass(&M, "st_posterize").modes(&[p.i("mode"), 0]).ins(&[t]).u(&u).out(t)
}
pub(crate) fn invert(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    c.pass(&M, "st_invert").modes(&[p.i("channel"), 0]).ins(&[t]).u(&[[0f32; 4]; 3]).out(t)
}
pub(crate) fn tint(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let amount = p.pct("amount");
    if amount <= 0.0 {
        return Ok(t.clone());
    }
    let u = [c.code_color(p.v("shadows")), c.code_color(p.v("highlights")), [amount, p.on("preserve") as u8 as f32, 0.0, 0.0]];
    c.pass(&M, "st_tint").ins(&[t]).u(&u).out(t)
}
pub(crate) fn scanlines(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (spacing, opacity) = (p.f("spacing").max(0.1), p.pct("opacity"));
    if opacity <= 0.0 {
        return Ok(t.clone());
    }
    let scroll = (p.f("speed") as f64 * c.t.secs()).rem_euclid(spacing as f64) as f32;
    let u = [[spacing, p.pct("thickness"), opacity, scroll], [1.0 / c.px, 0.0, 0.0, 0.0]];
    c.pass(&M, "st_scan").ins(&[t]).u(&u).like(t)
}
pub(crate) fn glitch(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let amount = p.pct("amount");
    if amount <= 0.0 && p.pct("mosh") <= 0.0 {
        return Ok(t.clone());
    }
    let tick = (c.t.secs() * p.f("speed") as f64).floor().rem_euclid((1 << 22) as f64) as u32;
    let seed = p.i("seed").max(0) as u32;
    // the dice of one moment: whether anything happens in it at all
    let dice = |t: u32| hash64(&[seed, t, 91].map(u32::to_le_bytes).concat(), 3) as u32 as f32 / u32::MAX as f32;
    let mut cur = t.clone();
    let mosh = p.pct("mosh");
    if mosh > 0.0 {
        // blocks are dragged on from where they were when a whole picture came last, further with every moment
        const RUN: u32 = 12;
        let since = tick % RUN;
        if since > 0 {
            let u = [
                [mosh, p.f("block").max(1.0), c.px, since as f32 / RUN as f32],
                [f32::from_bits(seed * 7907 + tick / RUN), f32::from_bits(since), 0.0, 0.0],
                [0.0; 4],
            ];
            cur = c.pass(&M, "st_mosh").ins(&[&cur]).u(&u).like(t)?
        }
    }
    if amount <= 0.0 || dice(tick) >= p.pct("chance") {
        return Ok(cur);
    }
    shatter(c, &cur, amount, p.f("block").max(1.0), p.f("shift"), p.pct("noise"), tick.wrapping_add(seed * 7907))
}
/// Digital damage; lengths in px@1080. The same `tick` always gives the same accident.
pub(crate) fn shatter(c: &mut Ctx, t: &Tex, amount: f32, block: f32, shift: f32, noise: f32, tick: u32) -> Result<Tex> {
    // white, and what an amplitude of one code value is here (`white_code`, `code_amp`)
    let hdr = pn_color::is_hdr(c.space);
    let code = |x: f64| c.space.tf.encode(x) as f32;
    let (white, amp) = if hdr { (code(1.0), (code(1.0) - code(0.18)) / 0.5105) } else { (1.0, 1.0) };
    let u = [[amount, block, shift, noise], [c.px, white, amp, 0.0], [0.0, f32::from_bits(tick), f32::from_bits(tick / 3), 0.0]];
    c.pass(&M, "st_glitch").ins(&[t]).u(&u).like(t)
}
