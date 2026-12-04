//! fx-relight: lights of one's own on what is seen. The form is a guess and called one: bodies from their outlines (the system's people and things), the rest from
//! the guessed depth (`pn_vision::depth`), the fine from the picture's brightness.
use super::*;

pub(super) static M: Module = Module::new("fx.relight", &[include_str!("relight.metal")]);

/// Height of the picture in which a body is made.
const FORM: u32 = 256;

/// A body from its outline: rg = the square of its height (texels), the outline.
pub(crate) fn body(c: &mut Ctx, m: &Tex) -> Result<Tex> {
    let h = FORM.min(m.height()).max(16);
    let w = ((m.width() as f32 * h as f32 / m.height() as f32).round() as u32).max(16);
    // (smaller pictures of the outline are means of it, so that thin things stay)
    let mut lv = vec![c.pass(&M, "rl_begin").ins(&[m]).at(w, h, Fmt::RG32Float)?];
    while lv.last().is_some_and(|x| x.width().min(x.height()) >= 18) {
        let s = &lv[lv.len() - 1];
        let (a, b) = (s.width().div_ceil(2), s.height().div_ceil(2));
        lv.push(c.pass(&M, "rl_begin").ins(&[m]).at(a, b, Fmt::RG32Float)?)
    }
    let mut x = lv.pop().context("no levels")?;
    for _ in 0..160 {
        x = c.pass(&M, "rl_relax").ins(&[&x]).like(&x)?
    }
    while let Some(l) = lv.pop() {
        x = c.pass(&M, "rl_grow").ins(&[m, &x]).like(&l)?;
        for _ in 0..24 {
            x = c.pass(&M, "rl_relax").ins(&[&x]).like(&x)?
        }
    }
    Ok(x)
}
pub(crate) fn run(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, p: &P, t: &Tex, space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let what = p.i("what");
    let who = if what == 1 { OutlineOf::People } else { OutlineOf::Objects };
    let Some(d) = r.laid(cmd, env, l, pn_vision::mask::depth(), "depth", info)? else { return Ok(t.clone()) };
    let Some(m) = r.laid(cmd, env, l, pn_vision::mask::open(who, WHO), "relight", info)? else { return Ok(t.clone()) };
    let to = onto_frame(env, l);
    let mut ctx = Ctx::new(cmd, env, l.local_t, space);
    let c = &mut ctx;
    let (w, h) = (t.width() as f32, t.height() as f32);
    // (as large as the picture of the clip is: its lights go along when that is made smaller)
    let own = { let (a, b) = (to([0.5, 0.0]), to([0.5, 1.0])); (a[0] - b[0]).hypot(a[1] - b[1]).max(1.0) };
    let b = body(c, &m)?;
    let s = (p.f("smooth") * c.px).max(0.6);
    let d = blur::gaussian(c, &d, h * 0.012 + s, h * 0.012 + s)?;
    let fine = 1.2 * c.px.max(0.4);
    let y = c.pass(&spatial::M, "sp_luma").ins(&[t]).at(t.width(), t.height(), fmt::R16F)?;
    let y0 = blur::gaussian(c, &y, fine, fine)?;
    let y1 = blur::gaussian(c, &y, fine * 6.0, fine * 6.0)?;
    let u = [[p.pct("relief"), p.pct("detail") * 14.0 * c.px.max(0.3).recip(), b.height() as f32 / h, own]];
    let n = c.pass(&M, "rl_normal").ins(&[&b, &d, &y0, &y1]).u(&u).at(t.width(), t.height(), fmt::RGBA16F)?;
    let n = if p.f("smooth") > 0.0 { blur::gaussian(c, &n, s * 0.5, s * 0.5)? } else { n };
    let mut lights: Vec<[[f32; 4]; 4]> = vec![];
    for i in 1..=3 {
        let id = |s: &str| format!("{s}{i}");
        let kind = p.i(&id("type"));
        if kind == 0 || p.f(&id("power")) <= 0.0 {
            continue;
        }
        let at = p.v(&id("at"));
        let at = to([at[0], at[1]]);
        let aim = if i < 3 { let v = p.v(&id("to")); to([v[0], v[1]]) } else { to([0.5, 0.5]) };
        let k = p.pct(&id("power"));
        let col = c.linear_color(p.v(&id("color")));
        let cone = if i < 3 { (p.rad(&id("cone")) * 0.5).clamp(0.01, 1.5).cos() } else { 0.7 };
        lights.push([
            [at[0], at[1], p.f(&id("height")) * own, kind as f32],
            [aim[0], aim[1], (p.f(&id("reach")) * own).max(1.0), cone],
            [col[0] * k, col[1] * k, col[2] * k, k],
            [if i < 3 { p.pct(&id("soft")) } else { 0.5 }, 0.0, 0.0, 0.0],
        ])
    }
    let white = if pn_color::is_hdr(c.space) && c.space == c.env.plan.out { c.space.tf.encode(1.0) as f32 } else { 1.0 };
    let u = [[p.pct("ambient"), p.pct("shine"), lights.len() as f32, white], [own, (what != 0) as u8 as f32, w, 0.0]];
    if lights.is_empty() {
        lights.push([[0.0; 4]; 4])
    }
    let flat: Vec<[f32; 4]> = lights.into_iter().flatten().collect();
    c.pass(&M, "rl_shade").modes(&[p.i("view")]).ins(&[t, &n, &m]).u(&u).data(&flat).like(t)
}
