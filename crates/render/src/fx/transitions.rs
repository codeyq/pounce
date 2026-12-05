//! Transitions between two prepared layers. Progress 0 is exactly A, 1 exactly B; how it runs in between is the transition's course.
use super::blur::Edge;
use super::blurs::Path;
use super::*;
use pn_model::transition::{Ease, own_ease};
use std::f32::consts::PI;

pub(super) static M: Module = Module::new("fx.transitions", &[include_str!("transitions.metal")]);

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Where a transition is.
pub(super) struct Course {
    ease: Ease,
    /// Somebody chose it: it is not the kind's own.
    chosen: bool,
    /// As time runs, 0..1.
    pub raw: f32,
    /// One frame of the timeline as a share of the whole.
    frame: f32,
    /// Different places of a timeline get different accidents, the same one always the same.
    pub seed: f32,
    /// Seconds since it began: it goes the same way wherever the timeline around it begins.
    pub secs: f64,
}
impl Course {
    /// As the course has it.
    pub fn at(&self) -> f32 {
        self.ease.at(self.raw)
    }
    /// Some frames from now.
    pub fn near(&self, frames: f32) -> f32 {
        self.ease.at(self.raw + frames * self.frame)
    }
    /// The same for moves that have a course of their own: evenly, unless another one was chosen.
    pub fn even(&self, frames: f32) -> f32 {
        let x = (self.raw + frames * self.frame).clamp(0.0, 1.0);
        if self.chosen { self.ease.at(x) } else { x }
    }
    pub fn frame(&self) -> f32 {
        self.frame
    }
}
/// A cut in the middle, for moves that hide it.
pub(super) fn cut_at(course: &Course) -> [[f32; 4]; 4] {
    [[smooth(0.46, 0.54, course.at()), 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4]]
}
/// What a transition goes between; None shows nothing.
pub(crate) struct Sides<'a> {
    pub a: Option<&'a Tex>,
    pub b: Option<&'a Tex>,
    /// The picture whose brightness drives the transition.
    pub matte: Option<&'a Tex>,
    /// Different places of a timeline get different accidents, the same one always the same.
    pub seed: Id,
}
/// `frame`: what it is drawn into and whether that is opaque, when there is nothing else in it. The result is this texture then, where a pass of the
/// transition could write into it.
pub(crate) fn transition(
    cmd: &mut Cmd,
    env: &Env,
    tr: &Transition,
    progress: f32,
    sides: Sides,
    frame: Option<(Tex, bool)>,
    info: &mut RenderInfo,
) -> Result<Tex> {
    let mut c = Ctx::new(cmd, env, env.plan.t, env.plan.out);
    c.frame = frame;
    let c = &mut c;
    let empty = if sides.a.is_none() || sides.b.is_none() { Some(solid(c, [0.0; 4])?) } else { None };
    let side = |t: Option<&Tex>| t.or(empty.as_ref()).cloned().context("transition side");
    let (a, b) = (side(sides.a)?, side(sides.b)?);
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.0 {
        return Ok(a);
    }
    if p >= 1.0 {
        return Ok(b);
    }
    // one that is not here or was not reviewed is a dissolve, and says so
    let plugged = match tr.kind.starts_with(pn_model::plug::PLUG) {
        true => match plug::known(&tr.kind, env.plan.opts.live, info) {
            Some(p) => Some(p),
            None => return mix(c, MIX, &a, &b, [p, 0.0, 0.0], [0.0; 4]),
        },
        false => None,
    };
    if tr.kind.starts_with(pn_model::plugins::OFX) {
        let e = Ease::of(tr).or(own_ease(&tr.kind)).at(p);
        // (a clip may have one at each end)
        let at = sides.seed ^ (sides.b.is_none() as u64) << 63;
        let of = ofx::Of { id: at, kind: pn_model::plug::Kind::Transition, name: &tr.kind, params: &tr.params, t: Time::from_secs(p as f64 * tr.dur.secs()), from: Time::ZERO, dur: tr.dur, progress: e };
        let out = env.plan.out;
        return match ofx::drawn(c, &of, &[ofx::In(&a, out, false), ofx::In(&b, out, false)], out, info) {
            Some(t) => Ok(t),
            None => mix(c, MIX, &a, &b, [e, 0.0, 0.0], [0.0; 4]),
        };
    }
    let Some(s) = schemas::transition(&tr.kind) else {
        info.warn("fx", format!("unknown transition '{}'", tr.kind));
        return mix(c, MIX, &a, &b, [p, 0.0, 0.0], [0.0; 4]);
    };
    let v = P::new(s, &tr.params, Time::ZERO);
    let course = Course {
        ease: Ease::of(tr).or(own_ease(&tr.kind)),
        chosen: Ease::of(tr) != Ease::Auto,
        raw: p,
        frame: (env.plan.seq.rate.frame_dur().0 as f64 / tr.dur.0.max(1) as f64).min(1.0) as f32,
        seed: (hash64(&sides.seed.to_le_bytes(), 3) % 1021) as f32,
        secs: p as f64 * tr.dur.secs(),
    };
    let e = course.at();
    if let Some(x) = plugged {
        let when = plug::When { progress: e, secs: course.secs as f32, frame: (course.secs * env.plan.seq.rate.fps()).round() as f32, seed: course.seed };
        return match plug::run(c, &v, &x, &[&a, &b], when, info)? {
            Some(t) => Ok(t),
            None => mix(c, MIX, &a, &b, [e, 0.0, 0.0], [0.0; 4]),
        };
    }
    match tr.kind.as_str() {
        "cross_dissolve" => mix(c, if v.i("light") == 1 { FILM } else { MIX }, &a, &b, [e, 0.0, 0.0], [0.0; 4]),
        "additive_dissolve" => mix(c, ADD, &a, &b, [e, 0.0, 0.0], [0.0; 4]),
        "film_dissolve" => mix(c, FILM, &a, &b, [e, 0.0, 0.0], [0.0; 4]),
        "non_additive_dissolve" => mix(c, LIGHTER, &a, &b, [e, 0.0, 0.0], [0.0; 4]),
        "dip_to_color" => dip(c, &v, &a, &b, &course),
        "luma_fade" => luma_fade(c, &v, &a, &b, e),
        "wipe" | "iris" | "clock_wipe" | "barn_door" | "bands" | "x_wipe" | "spiral_wipe" | "gradient_wipe" => {
            trans_wipe::wipe(c, &tr.kind, &v, &a, &b, None, &course)
        }
        "matte_wipe" => {
            if sides.matte.is_none() {
                info.warn("fx", "the picture of an image wipe is missing: a plain gradient stands in for it".into());
            }
            trans_wipe::wipe(c, &tr.kind, &v, &a, &b, sides.matte, &course)
        }
        "shake" => trans_move::shake(c, &v, &a, &b, &course),
        "film_strip" => trans_move::strip(c, &v, &a, &b, &course),
        "push" | "slide" | "cover" | "split" => trans_move::sheets(c, &tr.kind, &v, &a, &b, &course),
        "whip_pan" => trans_move::whip(c, &v, &a, &b, &course),
        "cube" | "flip" => trans_move::faces(c, &tr.kind, &v, &a, &b, &course),
        "page_turn" => trans_move::page(c, &v, &a, &b, &course),
        "zoom_blur" | "spin" | "blur_dissolve" => moving(c, &tr.kind, &v, &a, &b, &course),
        "glitch" => glitch(c, &v, &a, &b, e, &course),
        "light_leak" => light_leak(c, &v, &a, &b, &course),
        "film_burn" => film_burn(c, &v, &a, &b, &course),
        "flash" => flash(c, &v, &a, &b, e),
        "pixelate" => pixelate(c, &v, &a, &b, e),
        "morph_cut" => c.overlap(|c| morph(c, &v, &a, &b, e)),
        k => {
            info.warn("fx", format!("'{k}' is not a video transition"));
            mix(c, MIX, &a, &b, [e, 0.0, 0.0], [0.0; 4])
        }
    }
}
const MIX: i32 = 0;
const ADD: i32 = 1;
const FILM: i32 = 2;
const DIP: i32 = 3;
const LUMA: i32 = 4;
const LIGHTER: i32 = 5;
/// (progress, softness, invert)
fn mix(c: &mut Ctx, mode: i32, a: &Tex, b: &Tex, [p, soft, invert]: [f32; 3], color: [f32; 4]) -> Result<Tex> {
    let u = [[p, soft, 0.0, 0.0], [invert, 0.0, 0.0, 0.0], [0.0; 4], color];
    c.pass(&M, "tr_dissolve").modes(&[mode, 0]).ins(&[a, b, &dummy2()]).u(&u).out(a)
}
/// A colour that was chosen, as titles and generators show it: the reference white of the timeline is its white.
pub(super) fn swatch(c: &Ctx, v: [f32; 4]) -> [f32; 4] {
    let plan = c.env.plan;
    crate::titles::Encoding::of(plan).swatch(v)
}
/// Out to the colour, a hold, and in again; the course runs once on each way. The colour is reached whatever the length is: the middle of an even
/// number of frames lies between two of them, so it is held for a frame at least.
fn dip(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    let hold = (v.f("hold").max(1.0) * course.frame).clamp(0.0, 1.0);
    let out = (1.0 - hold) * v.pct("out");
    let back = out + hold;
    let x = course.raw;
    // the way in is the way out turned round, so that a course that starts slowly leaves the colour as slowly
    let (k, side) = if x < out {
        (course.ease.at(x / out), 0.0)
    } else if x < back {
        (1.0, if x < out + hold * 0.5 { 0.0 } else { 1.0 })
    } else {
        (1.0 - course.ease.at((x - back) / (1.0 - back).max(1e-6)), 1.0)
    };
    let u = [[k, side, 0.0, 0.0], [0.0; 4], [0.0; 4], swatch(c, v.v("color"))];
    c.pass(&M, "tr_dissolve").modes(&[DIP, 0]).ins(&[a, b, &dummy2()]).u(&u).out(a)
}
fn luma_fade(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, e: f32) -> Result<Tex> {
    // the whole time is used, however dark or flat the picture is
    let range = c.pass(&M, "tr_range").ins(&[a]).at(1, 1, fmt::RGBA32F)?;
    let u = [[e, v.pct("softness"), 0.0, 0.0], [v.f("invert"), 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4]];
    c.pass(&M, "tr_dissolve").modes(&[LUMA, 0]).ins(&[a, b, &range]).u(&u).out(a)
}
/// Transitions that hide the change of pictures inside a fast blurred move.
fn moving(c: &mut Ctx, kind: &str, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    let (w, h, amount, p, e) = (a.width() as f32, a.height() as f32, v.pct("amount"), course.raw, course.at());
    let ctr = match kind {
        "zoom_blur" => {
            let q = v.v("center");
            [q[0] * w, q[1] * h]
        }
        _ => [w * 0.5, h * 0.5],
    };
    let bell = (PI * p).sin().powi(2);
    // the pictures change where the move is fastest
    let mut sim = [[1.0, 0.0, 1.0, 0.0], [smooth(0.35, 0.65, e), 0.0, 0.0, 0.0], [ctr[0], ctr[1], 0.0, 0.0]];
    let path = match kind {
        "zoom_blur" => {
            // A flies towards the viewer, B arrives from further away
            let z = 0.25 + 1.25 * amount;
            sim[0][0] = (z * e * 1.2).exp();
            sim[0][2] = (-z * (1.0 - e) * 0.6).exp();
            Some(Path::Zoom(ctr, bell * (0.12 + 0.75 * amount)))
        }
        "spin" => {
            let turn = (0.35 + 1.3 * amount) * PI;
            sim[0][1] = turn * e;
            sim[0][3] = -turn * (1.0 - e);
            let s = 1.0 + 0.35 * bell;
            (sim[0][0], sim[0][2]) = (s, s);
            Some(Path::Spin(ctr, bell * turn * 0.30))
        }
        _ => None,
    };
    // what is blurred is light
    let moves = path.filter(|p| blurs::moves(*p, w, h));
    let pass = c.pass(&M, "tr_sim").modes(&[1, moves.is_some() as i32]).ins(&[a, b]).u(&sim);
    match (moves, path) {
        (Some(path), _) => {
            let light = pass.at(a.width(), a.height(), fmt::RGBA16F)?;
            blurs::along(c, light, path, Edge::Mirror)
        }
        (None, Some(_)) => pass.out(a),
        (None, None) => {
            let m = pass.like(a)?;
            let s = (amount * 0.06 * h * (PI * p).sin().powf(1.3)).max(0.0);
            blur::gaussian(c, &m, s, s)
        }
    }
}
/// Light that rises over A until nothing else is seen and sinks over B; bright parts bloom first.
fn flash(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, e: f32) -> Result<Tex> {
    let (w, h, amount) = (a.width(), a.height(), v.pct("amount"));
    let u0 = [[smooth(0.40, 0.60, e), 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4]];
    // the rise is quicker than the fall
    let k = if e < 0.46 { smooth(0.0, 0.46, e).powf(1.4) } else { (1.0 - smooth(0.46, 1.0, e)).powf(2.0) };
    let quarter = c.pass(&M, "tr_light").modes(&[0, 0]).ins(&[a, b]).u(&u0).at(w.div_ceil(4), h.div_ceil(4), fmt::RGBA16F)?;
    let near = blur::gaussian(c, &quarter, h as f32 * 0.012, h as f32 * 0.012)?;
    let (wide, _) = blur::gaussian_low(c, &quarter, h as f32 * 0.045)?;
    let u = [[u0[0][0], k, 0.4 + 0.6 * amount, 0.0], [0.0; 4], [0.0; 4], c.linear_color(v.v("color"))];
    c.pass(&M, "tr_flash").ins(&[a, b, &near, &wide]).u(&u).out(a)
}
/// Both pictures in ever larger blocks; every size is half of the next, so that blocks join instead of crawling.
fn pixelate(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, e: f32) -> Result<Tex> {
    let (w, h) = (a.width(), a.height());
    let top = (v.f("size") * c.px).max(1.0);
    let levels = (top / (2.0 * c.px).max(1.0)).log2().max(1.0);
    let up = 1.0 - (2.0 * e - 1.0).abs();
    // the change of pictures takes place at the largest size
    let n = (levels * (1.0 - (up / 0.8).min(1.0))).round();
    let block = top / 2f32.powf(n);
    let share = smooth(0.40, 0.60, e);
    if block < 1.5 {
        return mix(c, MIX, a, b, [share, 0.0, 0.0], [0.0; 4]);
    }
    // blocks are anchored at the middle of the frame; a picture of their averages
    let cells = |len: u32| ((len as f32 * 0.5 / block).ceil() * 2.0).max(2.0);
    let (nx, ny) = (cells(w), cells(h));
    let mut src = [a.clone(), b.clone()];
    let mut scale = 1.0;
    let mut linear = 0;
    // few taps per block are enough on a picture that is small enough
    while block / scale > 12.0 {
        for (i, t) in src.iter_mut().enumerate() {
            if (i == 0 && share >= 1.0) || (i == 1 && share <= 0.0) {
                continue;
            }
            *t = if linear == 0 {
                let u0 = [[0.0; 4]; 4];
                c.pass(&M, "tr_light").modes(&[1, 0]).ins(&[t, t]).u(&u0).at(w.div_ceil(4), h.div_ceil(4), fmt::RGBA16F)?
            } else {
                blur::down2(c, t)?
            };
        }
        scale *= if linear == 0 { 4.0 } else { 2.0 };
        linear = 1;
    }
    let u = [[block / scale, w as f32 / scale, h as f32 / scale, share], [nx, ny, 0.0, 0.0], [0.0; 4], [0.0; 4]];
    let cells = c.pass(&M, "tr_cells").modes(&[linear, 0]).ins(&[&src[0], &src[1]]).u(&u).at(nx as u32, ny as u32, fmt::RGBA16F)?;
    let u = [[block, w as f32, h as f32, 0.0], [nx, ny, 0.0, 0.0], [0.0; 4], [0.0; 4]];
    c.pass(&M, "tr_mosaic").ins(&[&cells]).u(&u).out(a)
}
fn glitch(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, p: f32, course: &Course) -> Result<Tex> {
    let amount = v.pct("amount");
    let tick = ((course.secs * 15.0).floor() + course.seed as f64 * 4096.0).rem_euclid((1 << 22) as f64) as u32;
    let u = [[p, c.px, 46.0, 0.0], [f32::from_bits(tick), 0.0, 0.0, 0.0]];
    let m = c.pass(&M, "tr_blocks").ins(&[a, b]).u(&u).like(a)?;
    let k = (PI * p).sin();
    let out = stylize::shatter(c, &m, (0.25 + 0.75 * amount) * k, 46.0, 26.0 * k, 0.35 * amount * k, tick)?;
    if !pn_color::is_hdr(c.space) {
        return Ok(out);
    }
    // what is added to code values is light of any height there: white is the end of it
    let white = c.code_color([1.0; 4]);
    c.pass(&M, "tr_limit").ins(&[&out, &m]).u(&[[0.0; 4], [0.0; 4], [0.0; 4], white]).out(a)
}
/// Where light that a transition adds comes to an end, in units of white: just above it, and half a stop higher where the display can show that.
fn highest(c: &Ctx) -> f32 {
    if pn_color::is_hdr(c.space) { (c.env.plan.peak / HDR_WHITE_NITS as f32).clamp(1.0, 2.5) } else { 1.15 }
}
fn light_leak(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    let aspect = a.width() as f32 / a.height() as f32;
    let u = [
        [course.at(), v.pct("amount"), course.seed, aspect],
        c.linear_color(v.v("color")),
        [highest(c), 4.0 / a.height() as f32, 0.0, 0.0],
    ];
    let light = c.pass(&M, "tr_leak_light").u(&u).at(a.width().div_ceil(4) + 1, a.height().div_ceil(4) + 1, fmt::RGBA16F)?;
    c.pass(&M, "tr_leak").ins(&[a, b, &light]).u(&u).out(a)
}
fn film_burn(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    let frame = (course.secs * 24.0).floor() as i64 + ((course.seed as i64) << 20);
    let flicker = 0.55 + 0.45 * (hash64(&frame.to_le_bytes(), 17) % 1000) as f32 / 1000.0;
    let aspect = a.width() as f32 / a.height() as f32;
    let u = [[course.at(), 0.35 + 0.65 * v.pct("amount"), course.seed, aspect], [flicker, highest(c), 2.0 / a.height() as f32, 0.0]];
    let heat = c.pass(&M, "tr_burn_heat").u(&u).at(a.width().div_ceil(2) + 1, a.height().div_ceil(2) + 1, fmt::R32F)?;
    c.pass(&M, "tr_burn").ins(&[a, b, &heat]).u(&u).out(a)
}
/// The motion between two pictures at a time, and how far it can be believed (near by, and around).
struct Follow {
    mid: Tex,
    near: Tex,
    wide: Tex,
}
fn follow(c: &mut Ctx, a: &Tex, b: &Tex, t: f32, faces: Option<[[f32; 4]; 2]>) -> Result<Follow> {
    let (w, h) = (a.width(), a.height());
    let (bw, bh) = flow::base_size(w, h);
    let mut bases = vec![];
    for t in [a, b] {
        bases.push(flow::luma(c, t, bw, bh, [0.0, 0.0, 1.0, 1.0], [0.2126, 0.7152, 0.0722, 1.0])?)
    }
    let p = flow::pyramids(c, bases)?;
    let (pa, pb) = (&p[0], &p[1]);
    let [ab, ba] = flow::both_ways(c, pa, pb, faces)?;
    let mid = flow::at_time(c, &pa[0], &pb[0], &ab, &ba, t)?;
    let u = [[t, 0.0, w as f32, h as f32], [0.0; 4], [0.0; 4], [0.0; 4]];
    let trust = c.pass(&M, "tr_trust").ins(&[&mid, &ab, &ba, &pa[0], &pb[0]]).u(&u).at(bw, bh, Fmt::RG16Float)?;
    let near = blur::gaussian(c, &trust, bh as f32 * 0.012, bh as f32 * 0.012)?;
    let (wide, _) = blur::gaussian_low(c, &trust, bh as f32 * 0.25)?;
    Ok(Follow { mid, near, wide })
}
fn morph(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, t: f32) -> Result<Tex> {
    // a face is the same face on both sides, however far apart they are
    let faces = [v.v("face_a"), v.v("face_b")];
    let f = follow(c, a, b, t, Some(faces).filter(|f| f.iter().all(|f| f[2] > 0.0 && f[3] > 0.0)))?;
    let u = [[t, 0.0, a.width() as f32, a.height() as f32], [0.0; 4], [0.0; 4], [0.0; 4]];
    c.pass(&M, "tr_morph").ins(&[a, b, &f.mid, &f.near, &f.wide]).u(&u).out(a)
}
/// The share of the picture that a smooth cut from `a` to `b` (as the plan shows them) carries along; the rest dissolves.
pub fn followed(plan: &Plan, a: &pn_media::Image, b: &pn_media::Image) -> Result<f32> {
    let q = &gpu().background;
    let up = |i: &pn_media::Image| {
        let px: Vec<f32> = i.px.iter().flatten().copied().collect();
        q.texture_from(i.w, i.h, fmt::RGBA32F, bytemuck::cast_slice(&px))
    };
    let (a, b) = (up(a), up(b));
    let mut cmd = q.cmd("smooth cut");
    let none = |_: &Need| None;
    let env = Env { plan, frames: &none, q, below: None };
    let c = &mut Ctx::new(&mut cmd, &env, plan.t, plan.out);
    let f = follow(c, &a, &b, 0.5, None)?;
    let (w, h) = (64u32, 36u32);
    let t = c.pass(&M, "tr_share").ins(&[&f.near, &f.wide]).u(&[[0.0f32; 4]]).at(w, h, fmt::R32F)?;
    let out = q.buffer((w * h * 4) as usize);
    cmd.copy_to_buffer(&t, &out);
    cmd.commit().wait()?;
    let v = out.read::<f32>(0, (w * h) as usize);
    Ok(v.iter().sum::<f32>() / v.len() as f32)
}
