//! fx-sky: the sky that was found (`pn_vision::sky`) replaced by one that is made, or by a composition; what stands before it in its light. It goes along with
//! the track of the effect's outline, when it has one.
use super::*;

pub(super) static M: Module = Module::new("fx.sky", &[include_str!("sky.metal")]);

fn mean(c: &mut Ctx, t: &Tex, m: &Tex) -> Result<Tex> {
    let mut x = c.pass(&M, "sk_weigh").ins(&[t, m]).u(&[[0.0; 4]]).at(256, 128, fmt::RGBA16F)?;
    while x.width() > 1 || x.height() > 1 {
        x = c.pass(&M, "sk_half").ins(&[&x]).at(x.width().div_ceil(2), x.height().div_ceil(2), fmt::RGBA16F)?
    }
    Ok(x)
}
pub(crate) fn run(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, p: &P, t: &Tex, space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let Some(m) = r.laid(cmd, env, l, pn_vision::mask::sky(), "sky", info)? else { return Ok(t.clone()) };
    let from = p.i("from") == 1;
    let pic = match (from, f.comp) {
        (false, _) => None,
        (true, 0) => {
            info.warn("fx", "sky: it has no picture yet (fx op=graphic)".into());
            return Ok(t.clone());
        }
        (true, _) => Some(comp::apply(r, cmd, env, l, f, t, info)?),
    };
    let lies = outlined(env, l);
    let to = onto_frame(env, l);
    let mut ctx = Ctx::new(cmd, env, l.local_t, space);
    let c = &mut ctx;
    let (w, h) = (t.width(), t.height());
    let (fw, fh) = (w as f32, h as f32);
    let mut k = depth::along(c, t, &m, p.pct("edges"), 720.0)?;
    let shrink = p.f("shrink") * c.px;
    if shrink.abs() > 0.3 {
        let s = shrink.abs() * 0.6;
        let b = blur::gaussian(c, &k, s, s)?;
        let u = if shrink > 0.0 { [0.6, 0.95, 0.0, 0.0] } else { [0.05, 0.4, 0.0, 0.0] };
        k = c.pass(&repair::M, "rp_level").ins(&[&b]).u(&[u]).like(&b)?
    }
    let s = p.f("feather") * c.px * 0.5;
    if s > 0.3 {
        k = blur::gaussian(c, &k, s, s)?
    }
    if p.on("show_mask") {
        let white = if pn_color::is_hdr(c.space) && c.space == c.env.plan.out { c.space.tf.encode(1.0) as f32 } else { 1.0 };
        return c.pass(&repair::M, "rp_show").ins(&[t, &k]).u(&[[white, 0.0, 0.0, 0.0]]).like(t);
    }
    // where a pixel of the frame is in the sky: as the picture of the clip lies, as the track went, as it was set
    let q = P::new(schemas::window(), &f.mask_params, c.t);
    let (d, size, turn) = match f.masks.is_empty() {
        true => ([0.0f32; 4], 1.0f32, 0.0f32),
        false => (q.v("track_pos"), q.f("track_scale"), q.rad("track_rotation")),
    };
    let mid = f.outlines_middle(c.t).unwrap_or([0.5, 0.5]);
    let aspect = lies.as_ref().map_or(fw / fh, |x| x.0 as f32 / fh);
    let place = |x: [f32; 2]| {
        // (a place of the sky as it lay at first, in pictures of the clip) -> frame
        let v = [(x[0] - mid[0]) * aspect, x[1] - mid[1]];
        let v = [(v[0] * turn.cos() - v[1] * turn.sin()) * size, (v[0] * turn.sin() + v[1] * turn.cos()) * size];
        to([mid[0] + d[0] + v[0] / aspect, mid[1] + d[1] + v[1]])
    };
    let (o, x, y) = (place([0.0, 0.0]), place([1.0, 0.0]), place([0.0, 1.0]));
    // sky px (of the frame's size) = scale * (frame px -> picture 0..1) * size - position
    let fwd = [(x[0] - o[0]) / fw, (y[0] - o[0]) / fh, (x[1] - o[1]) / fw, (y[1] - o[1]) / fh];
    let det = fwd[0] * fwd[3] - fwd[1] * fwd[2];
    let inv = if det.abs() < 1e-9 { [1.0, 0.0, 0.0, 1.0] } else { [fwd[3] / det, -fwd[1] / det, -fwd[2] / det, fwd[0] / det] };
    let z = 1.0 / p.f("scale").max(0.01);
    let a = inv.map(|v| v * z);
    let pos = p.v("position");
    let ctr = [fw * 0.5, fh * 0.5];
    let off = [0, 1].map(|i| {
        let (m0, m1) = (inv[i * 2], inv[i * 2 + 1]);
        let base = -(m0 * o[0] + m1 * o[1]);
        (base - ctr[i]) * z + ctr[i] - pos[i] * fh * z
    });
    let (top, horizon) = (c.linear_color(p.v("top")), c.linear_color(p.v("horizon")));
    let u = [top, horizon, a, [off[0], off[1], p.f("height"), p.pct("clouds")], [z.max(0.05), p.f("speed") * c.secs(), p.f("seed"), 0.0], [fw, fh, pic.is_some() as u8 as f32, 0.0]];
    let none = plain([0.0; 4]);
    let sky = c.pass(&M, "sk_made").ins(&[pic.as_ref().unwrap_or(&none)]).u(&u).at(w, h, fmt::RGBA16F)?;
    // the sky that was, beside every edge
    let near = c.pass(&M, "sk_weigh").ins(&[t, &k]).u(&[[0.0; 4]]).at(w.div_ceil(4), h.div_ceil(4), fmt::RGBA16F)?;
    let s = fh * 0.012 / 4.0;
    let near = blur::gaussian(c, &near, s.max(1.0), s.max(1.0))?;
    let was = c.pass(&repair::M, "rp_take").ins(&[&near]).at(w, h, fmt::RGBA16F)?;
    let (mo, mn) = (mean(c, t, &k)?, mean(c, &sky, &k)?);
    let u = [[p.pct("relight"), p.pct("brightness"), p.pct("haze"), 0.0], [fh, 0.0, 0.0, 0.0], horizon];
    // air lies where the sky ends below
    let air = blur::gaussian(c, &k, fh * 0.03, fh * 0.03)?;
    let haze = c.pass(&M, "sk_air").ins(&[&k, &air]).u(&u).at(w, h, fmt::R16F)?;
    c.pass(&M, "sk_lay").ins(&[t, &sky, &k, &was, &mo, &mn, &haze]).u(&u).like(t)
}
