//! Deband, dehaze, beauty, noise reduction and flicker removal.
use super::*;

pub(super) static M: Module = Module::new("fx.restore", &[include_str!("restore.metal")]);

/// Local mean and variance around every pixel at the pyramid level they were computed at: (mean, variance, 1 / scale).
fn edge_stats(c: &mut Ctx, t: &Tex, sigma: f32) -> Result<(Tex, Tex, f32)> {
    let (k, r) = blur::pyr_level(sigma);
    let mut s = t.clone();
    for _ in 0..k {
        s = blur::down2(c, &s)?
    }
    let m = blur::gaussian(c, &s, r, r)?;
    let v = c.pass(&M, "rs_var").ins(&[&s, &m]).like(&m)?;
    let v = blur::gaussian(c, &v, r, r)?;
    Ok((m, v, 1.0 / (1u32 << k) as f32))
}
pub(crate) fn deband(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (strength, grain) = (p.pct("strength"), p.pct("grain"));
    if strength <= 0.0 && grain <= 0.0 {
        return Ok(t.clone());
    }
    let reach = (p.f("radius") * c.px * 0.5).max(1.0);
    let (m, v, k) = edge_stats(c, t, reach)?;
    let eps = strength * 0.011;
    let matched = p.pct("match_grain");
    let u = [[(eps * eps).max(1e-9), k, grain * 0.008, matched], [0.0; 4]];
    if matched <= 0.0 || strength <= 0.0 {
        return c.pass(&M, "rs_deband").modes(&[0]).ins(&[t, &m, &v]).u(&u).like(t);
    }
    // how much noise the picture has around each place: what its diagonals differ by, which steps of a gradient hardly have
    let n = c.pass(&M, "rs_noise").ins(&[t]).at(t.width().div_ceil(2), t.height().div_ceil(2), fmt::R16F)?;
    let (n, _) = blur::gaussian_low(c, &n, (reach * 0.5).max(4.0))?;
    let u = [u[0], [f32::from_bits(c.frame_index() as u32), 0.0, 0.0, 0.0]];
    c.pass(&M, "rs_deband").modes(&[1]).ins(&[t, &m, &v, &n]).u(&u).like(t)
}
pub(crate) fn dehaze(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (amount, sat) = (p.pct("amount"), p.pct("saturation"));
    if amount == 0.0 && sat == 0.0 {
        return Ok(t.clone());
    }
    let (w, h) = (t.width().div_ceil(4), t.height().div_ceil(4));
    let q = c.px / 4.0;
    let mut d = c.pass(&M, "rs_haze_prep").ins(&[t]).at(w, h, fmt::RGBA16F)?;
    let r = (14.0 * q).round().max(1.0);
    for dir in [[1.0, 0.0], [0.0, 1.0]] {
        d = c.pass(&M, "rs_haze_min").ins(&[&d]).u(&[[dir[0], dir[1], r, 0.0]]).like(&d)?
    }
    let (mut air, mut first) = (d.clone(), 0.0f32);
    while first < 0.5 || air.width() > 1 || air.height() > 1 {
        air = c.pass(&M, "rs_haze_air").ins(&[&air]).u(&[[first, 0.0, 0.0, 0.0]]).at(
            air.width().div_ceil(4),
            air.height().div_ceil(4),
            fmt::RGBA32F,
        )?;
        first = 1.0
    }
    let g = c.pass(&M, "rs_haze_guide").ins(&[&d, &air]).at(w, h, fmt::RGBA32F)?;
    let s = (22.0 * q).max(1.0);
    let g = blur::gaussian(c, &g, s, s)?;
    let ab = c.pass(&M, "rs_haze_ab").ins(&[&g]).at(w, h, Fmt::RG16Float)?;
    let ab = blur::gaussian(c, &ab, s * 0.7, s * 0.7)?;
    c.pass(&M, "rs_haze").ins(&[t, &ab, &air]).u(&[[amount, p.pct("shadows"), sat, 0.25]]).like(t)
}
pub(crate) fn beauty(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (amount, show) = (p.pct("amount"), p.on("show_mask"));
    let (bright, warm) = (p.pct("brighten"), p.pct("warmth"));
    let spots = p.pct("blemishes");
    if amount <= 0.0 && spots <= 0.0 && bright == 0.0 && warm == 0.0 && !show {
        return Ok(t.clone());
    }
    let (m, v, k) = edge_stats(c, t, (p.f("radius") * c.px * 0.5).max(0.6))?;
    let hue = p.v("hue");
    let eps = 0.028 + 0.05 * amount;
    let u =
        [[hue[0], hue[1], hue[2].max(0.005), 0.0], [amount, p.pct("detail") * 0.9, bright, warm], [k, eps * eps, show as u8 as f32, spots]];
    let mask = c.pass(&M, "rs_skin").ins(&[t]).u(&u).at(t.width().div_ceil(2), t.height().div_ceil(2), fmt::R16F)?;
    let s = 2.0 * c.px;
    let mask = blur::gaussian(c, &mask, s, s)?;
    let fine = blur::gaussian(c, t, 1.3 * c.px, 1.3 * c.px)?;
    c.pass(&M, "rs_beauty").ins(&[t, &m, &v, &fine, &mask]).u(&u).like(t)
}
/// `near`: the same layer at neighbouring timeline frames.
pub(crate) fn noise_reduction(c: &mut Ctx, p: &P, t: &Tex, near: &[(i32, Tex)]) -> Result<Tex> {
    let mut cur = t.clone();
    let (tl, tc) = (p.pct("t_luma"), p.pct("t_chroma"));
    let (l, ch) = (p.pct("luma"), p.pct("chroma"));
    if !near.is_empty() && (tl > 0.0 || tc > 0.0) {
        cur = nr::temporal(c, &cur, near, nr::Temporal { luma: tl, chroma: tc, motion: p.pct("motion"), range: Default::default() }, l <= 0.0 && ch <= 0.0)?
    }
    if l > 0.0 || ch > 0.0 {
        let s = nr::Spatial { luma: l, chroma: ch, radius: p.i("radius"), mode: p.i("mode"), blend: 1.0, alpha: true };
        cur = nr::spatial(c, &cur, &s)?
    }
    Ok(cur)
}
/// Brightness cells: (columns, rows) by mode (auto, 50 Hz, 60 Hz, time lapse). Mains flicker of rolling shutters shows as bands.
fn flicker_cells(mode: i32) -> (u32, u32) {
    match mode {
        1 | 2 => (1, 90),
        3 => (4, 3),
        _ => (12, 7),
    }
}
/// `small`: reduced pictures of the layer, the current frame first, with their offsets in frames. `lock`: the last of them is the reference.
pub(crate) fn flicker_removal(c: &mut Ctx, p: &P, t: &Tex, small: &[(i32, Tex)], lock: bool) -> Result<Tex> {
    let (strength, mode, color) = (p.pct("strength"), p.i("mode"), p.on("color"));
    let n = small.len().min(17);
    if strength <= 0.0 || n < 2 {
        return Ok(t.clone());
    }
    let (cols, rows) = flicker_cells(mode);
    let table = c.tex(cols * rows, n as u32, fmt::RGBA32F);
    for (i, (_, s)) in small.iter().take(n).enumerate() {
        c.pass(&M, "rs_stat").ins(&[s]).u(&[[cols as f32, rows as f32, i as f32, color as u8 as f32]]).into(&[&table])?
    }
    let reach = small.iter().map(|s| s.0.abs()).max().unwrap_or(1).max(1) as f32;
    let mut u = vec![[cols as f32, rows as f32, n as f32, strength], [lock as u8 as f32, 0.0, 0.0, 0.0]];
    // mains flicker averages out over any window; slow exposure steps of a time lapse want a soft one
    // (a cosine window that ends at nothing: what pulses faster than it is long is gone to a few hundredths, where one that is cut off leaves a tenth)
    let weight = |k: i32| if matches!(mode, 1 | 2) { 1.0 } else { 0.5 + 0.5 * (std::f32::consts::PI * k as f32 / (reach + 1.0)).cos() };
    // locked: it is as the reference is, whatever comes between
    let of = |i: usize| if lock { (i == 1) as u8 as f32 } else { small.get(i).map_or(0.0, |s| weight(s.0)) };
    u.extend((0..17).map(|i| [of(i), 0.0, 0.0, 0.0]));
    let gain = c.pass(&M, "rs_gain").ins(&[&table]).u(&u).at(cols, rows, fmt::RGBA16F)?;
    c.pass(&M, "rs_flicker").ins(&[t, &gain]).like(t)
}
