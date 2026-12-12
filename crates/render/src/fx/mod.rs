//! Effects, transitions, generators and neighbourhood operations. Everything is recorded as compute passes over premultiplied pictures.
use crate::*;

mod art;
mod bands;
mod bend;
pub(crate) mod blur;
mod blurs;
mod color;
mod ctx;
pub(crate) mod depth;
mod develop;
mod distort;
pub(crate) mod enlarge;
mod face;
mod face_age;
mod style;
mod fields;
mod fill;
mod flare;
mod film;
pub(crate) mod first;
mod fringe;
pub(crate) mod flow;
mod generators;
mod html;
pub(crate) mod key;
mod light;
mod motion;
mod optics;
pub use optics::reflections_of;
mod matte;
pub mod ml;
pub(crate) mod nr;
#[doc(hidden)]
pub use nr::film_pair;
mod ofx;
pub(crate) mod paint;
pub(crate) mod photo;
pub mod plug;
mod recover;
mod relief;
mod relight;
pub(crate) mod repair;
pub(crate) use ofx::span as told;
pub use fill::covered;
pub use repair::{good_beside, without_good};
mod restore;
mod retouch;
mod sky;
pub(crate) mod spatial;
mod stylize;
mod surface;
mod tape;
mod time;
mod tones;
mod trans_move;
mod trans_wipe;
mod transitions;
pub(crate) use ctx::*;
pub(crate) use develop::developed;
pub(crate) use fields::progressive;
pub(crate) use generators::generator;
pub(crate) use color::unrendered;
pub use distort::pinned;
pub(crate) use distort::square_to_quad;
pub(crate) use matte::filled;
pub use generators::{bars_space, COLOR_CHECKER, color_checker_patches, lab_to_rgb, timer_text};
pub use transitions::followed;
pub(crate) use transitions::{Sides, transition};

static UTIL: Module = Module::new("fx.util", &[include_str!("util.metal")]);

/// Compile all effect shaders ahead of first use.
pub(crate) fn warm() -> Result<()> {
    let modules = [
        &UTIL,
        &art::M,
        &bands::M,
        &bend::M,
        &blur::M,
        &blurs::M,
        &color::M,
        &depth::M,
        &develop::M,
        &distort::M,
        &enlarge::M,
        &face::M,
        &face_age::M,
        &style::M,
        &fields::M,
        fill::WARM,
        &film::M,
        &flare::M,
        &fringe::M,
        &flow::M,
        &generators::M,
        &key::M,
        &light::M,
        &matte::M,
        &motion::M,
        &nr::M,
        &paint::M,
        &photo::M,
        &recover::M,
        &relief::M,
        &relight::M,
        &repair::M,
        &restore::M,
        &sky::M,
        &spatial::M,
        &stylize::M,
        &surface::M,
        &tape::M,
        &time::M,
        &tones::M,
        &trans_move::M,
        &trans_wipe::M,
        &transitions::M,
    ];
    crate::resample::warm()?;
    crate::comp::warm()?;
    modules.into_iter().try_for_each(|m| m.lib().map(|_| ()))
}
/// Opaque grey 1×1 for unbound 2D slots.
pub fn dummy2() -> Tex {
    static T: pn_gpu::Kept<Tex> = pn_gpu::Kept::new();
    T.get_or_init(|| gpu().main.texture_from(1, 1, fmt::RGBA8, &[128, 128, 128, 255])).clone()
}
/// What a frame is cleared to, one pixel of it: no need to draw and copy a frame of nothing.
pub(crate) fn plain(c: [f64; 4]) -> Tex {
    static T: pn_gpu::Kept<[Tex; 2]> = pn_gpu::Kept::new();
    let of = |a: f32| gpu().main.texture_from(1, 1, fmt::RGBA16F, bytemuck::cast_slice(&[0.0, 0.0, 0.0, a].map(half::f16::from_f32)));
    debug_assert!(c[..3] == [0.0; 3] && (c[3] == 0.0 || c[3] == 1.0));
    T.get_or_init(|| [of(0.0), of(1.0)])[(c[3] > 0.5) as usize].clone()
}
/// Unbound writable slots.
pub(crate) fn dummy_write() -> Tex {
    static T: pn_gpu::Kept<Tex> = pn_gpu::Kept::new();
    T.get_or_init(|| gpu().main.texture(1, 1, fmt::RGBA16F)).clone()
}
pub fn offline(_q: &Queue) -> Tex {
    static T: pn_gpu::Kept<Tex> = pn_gpu::Kept::new();
    T.get_or_init(|| gpu().main.texture_from(1, 1, fmt::RGBA8, &[120, 24, 24, 255])).clone()
}

/// Effects that paint in colours chosen for the display, or are recipes for its code values: they work on the finished picture.
pub(crate) fn paints(kind: &str) -> bool {
    matches!(kind, "background_fill" | "border" | "drop_shadow" | "edge_detect" | "invert" | "posterize" | "tint" | "lut" | "color_space_transform" | "ocio" | "split_tone" | "threshold" | "inner_shadow" | "bevel")
        || matches!(kind, "emboss" | "pencil" | "watercolor" | "abstraction" | "halftone" | "dither")
        || kind.starts_with(pn_model::plug::PLUG) && plug::paints(kind)
}
/// The second picture of such an effect is a mask: what is in its file, whatever the output is.
pub(crate) fn second_is_data(kind: &str) -> bool {
    pn_media::ofx::seen(kind, pn_model::plug::Kind::Effect).plugin.is_none_or(|p| p.data)
}
/// What is drawn changes from moment to moment though nothing of the effect does.
pub(crate) fn animates(f: &Effect) -> bool {
    // (what a plug-in of another maker draws may change with time alone)
    if f.kind.starts_with(pn_model::plugins::OFX) {
        return true;
    }
    let Some(s) = schemas::video_fx(&f.kind) else { return true };
    let is = |id: &str| f.params.float(s, id, Time::ZERO) > 0.0;
    match f.kind.as_str() {
        "light_rays" => is("shimmer"),
        "haze" => is("turbulence") && is("speed"),
        _ => s.flags & schemas::fx_flags::ANIMATES != 0,
    }
}
/// What an effect goes by that is found in the recording of its clip.
pub(crate) fn goes_by(f: &Effect, t: Time) -> Vec<Outline> {
    if !f.enabled || !FOUND.contains(&f.kind.as_str()) {
        return vec![];
    }
    schemas::video_fx(&f.kind).map_or(vec![], |s| found_in(&f.kind, &P::new(s, &f.params, t)))
}
/// Effects that may go by something that is found.
const FOUND: &[&str] = &["depth", "focus", "haze", "lens_blur", "sky", "face", "relight", "remove", "surface", "face_age"];
pub(crate) fn found_in(kind: &str, p: &P) -> Vec<Outline> {
    use pn_vision::mask;
    let who = |i: i32| match i {
        1 => Some(mask::open(OutlineOf::People, WHO)),
        2 => Some(mask::open(OutlineOf::Objects, WHO)),
        _ => None,
    };
    match kind {
        "sky" => vec![mask::sky()],
        "face" | "face_age" => vec![mask::faces()],
        "remove" => who(p.i("what")).into_iter().collect(),
        "relight" => std::iter::once(mask::depth()).chain(who(if p.i("what") == 0 { 2 } else { p.i("what") })).collect(),
        "surface" => surface::followed(p).into_iter().collect(),
        _ if depth::on_subject(kind, p) => vec![mask::depth(), depth::subject(false)],
        _ if depth::wanted(kind, p) => vec![mask::depth()],
        _ => vec![],
    }
}
/// Longest side of the masks of people and things that effects go by.
pub(crate) const WHO: u32 = 960;
/// Pixels of the frame for a place (0..1) of the picture of a layer.
pub(crate) fn onto_frame(env: &Env, l: &Layer) -> impl Fn([f32; 2]) -> [f32; 2] + use<> {
    let (w, h) = (env.plan.opts.w as f64, env.plan.opts.h as f64);
    let of = outlined(env, l);
    move |p| match &of {
        Some((wide, m)) => {
            let q = m.apply([p[0] as f64 * wide, p[1] as f64 * h, 1.0]);
            [(q[0] / q[2]) as f32, (q[1] / q[2]) as f32]
        }
        None => [(p[0] as f64 * w) as f32, (p[1] as f64 * h) as f32],
    }
}
/// The effect replaces the picture by a mask of it.
pub(crate) fn shows_mask(f: &Effect, t: Time) -> bool {
    let Some(s) = schemas::video_fx(&f.kind) else { return false };
    match f.kind.as_str() {
        "chroma_key" | "luma_key" | "matte_tools" => P::new(s, &f.params, t).i("view") == matte::VIEW_MATTE,
        "beauty" => P::new(s, &f.params, t).on("show_mask"),
        "depth" => P::new(s, &f.params, t).i("view") == 0,
        "relight" => P::new(s, &f.params, t).i("view") == 2,
        "dust" | "dead_pixels" | "remove" | "sky" | "face" | "face_age" => P::new(s, &f.params, t).on("show_mask"),
        _ => false,
    }
}
/// What an effect does is the same wherever the picture lies, so that it keeps what lies outside of the frame: how far around itself it looks
/// (px of a 1080-line frame). None: it is one of the frame (its middle, its edges, its size).
pub(crate) fn domain(f: &Effect, t: Time) -> Option<f32> {
    let s = schemas::video_fx(&f.kind).filter(|s| s.flags & schemas::fx_flags::ANYWHERE != 0)?;
    if s.flags & schemas::fx_flags::PIXELWISE != 0 {
        return Some(0.0);
    }
    let p = P::new(s, &f.params, t);
    // a tilted lens lies in the frame
    if f.kind == "lens_blur" && p.i("focus") > 0 {
        return None;
    }
    // the light of what lies below is that of the frame
    if f.kind == "chroma_key" && p.pct("light_wrap") > 0.0 {
        return None;
    }
    // three times what its lengths are called after: a Gaussian of it is nothing any more there
    let lengths: f32 = s.defs.iter().filter(|d| d.unit == "px@1080").map(|d| p.v(d.id).iter().map(|x| x.abs()).fold(0.0, f32::max)).sum();
    Some(16.0 + 3.0 * lengths + if f.kind == "clarity" { 300.0 } else { 0.0 })
}
/// Frames on each side an effect looks at.
pub(crate) fn reach(f: &Effect, t: Time) -> i32 {
    let Some(s) = schemas::video_fx(&f.kind).filter(|s| f.enabled && s.flags & schemas::fx_flags::TEMPORAL != 0) else { return 0 };
    let p = P::new(s, &f.params, t);
    match f.kind.as_str() {
        _ if p.f("mix") <= 0.0 => 0,
        "noise_reduction" if p.f("t_luma") > 0.0 || p.f("t_chroma") > 0.0 => p.i("frames"),
        "flicker_removal" if p.f("strength") > 0.0 => p.i("frames"),
        "vector_blur" if p.f("shutter") > 0.0 => 1,
        "motion_deblur" if p.f("amount") > 0.0 => 1,
        "style_transfer" if p.f("stability") > 0.0 => style::AROUND,
        _ => 0,
    }
}
/// The one frame an effect compares with, as an offset in frames of the timeline: where it is locked to a reference.
fn reference(f: &Effect, t: Time, rate: FrameRate) -> Option<i32> {
    let s = schemas::video_fx(&f.kind).filter(|_| f.enabled && f.kind == "flicker_removal")?;
    let p = P::new(s, &f.params, t);
    (p.on("lock") && p.f("strength") > 0.0 && p.f("mix") > 0.0)
        .then(|| (rate.to_frame_round(Time::from_secs(p.f("reference") as f64)) - rate.to_frame_round(t)).clamp(-1_000_000, 1_000_000) as i32)
}
/// Timeline frame offsets at which temporal effects need the layer again.
pub(crate) fn temporal_offsets(fx: &[Effect], t: Time, rate: FrameRate, shows: &dyn Fn(i32) -> Option<i64>, beside: bool) -> Vec<i32> {
    let n = fx.iter().filter(|f| reference(f, t, rate).is_none()).map(|f| reach(f, t)).max().unwrap_or(0);
    let mut v: Vec<i32> = (1..=n).flat_map(|k| [-k, k]).collect();
    for k in fx.iter().filter_map(|f| reference(f, t, rate)).chain(fx.iter().flat_map(|f| time::moments(f, t, rate).into_iter().chain(repair::moments(f, t, rate, shows, beside)))) {
        if k != 0 && !v.contains(&k) {
            v.push(k)
        }
    }
    v
}
/// Does any effect of the stack mix in what the layer is composited over?
pub(crate) fn needs_below(l: &Layer) -> bool {
    l.clip.fx.iter().any(|f| {
        f.enabled && f.kind == "chroma_key" && schemas::video_fx(&f.kind).is_some_and(|s| f.params.float(s, "light_wrap", l.local_t) > 0.0)
    })
}
/// The picture an effect (or a node, None) of `l` sees is one of the timeline, not of a camera: what adjustment and compound clips show, and everything
/// behind an effect that paints.
pub(crate) fn finished(l: &Layer, f: Option<Id>) -> bool {
    let place = |f: Id| l.clip.fx.iter().position(|x| x.id == f);
    let painted = |f: Id| l.clip.fx.iter().position(|x| x.enabled && paints(&x.kind)).zip(place(f)).is_some_and(|(first, mine)| mine > first);
    matches!(l.content, Content::Adjustment | Content::Nested(_) | Content::Kept(parts::Held { shown: true, .. })) || f.is_some_and(painted)
}
/// Brightest light the pictures an effect sees hold, in units of diffuse white. Pictures made for a display (footage or the finished picture) hold
/// nothing above white; camera footage what its sensor clips at, wherever the media's exposure moves it.
pub(crate) fn headroom(plan: &Plan, l: &Layer, space: ColorSpace, finished: bool) -> f32 {
    // a finished picture in HLG holds what its code can say, whatever it was made from
    if finished && space.tf == Transfer::Hlg {
        return Transfer::Hlg.sensor_clip().unwrap_or(1.0) as f32;
    }
    let t = l.src_space.tf;
    // a picture for an HDR display holds what that display shows
    if pn_color::is_hdr(space) && !space.scene_referred() {
        return (plan.peak / pn_color::HDR_WHITE_NITS as f32).clamp(1.0, 8.0);
    }
    if !space.scene_referred() || (!t.scene_referred() && t != Transfer::Pq) {
        return 1.0;
    }
    let clip = match t {
        // 1000 nits over a reference white of 203
        Transfer::Pq => 4.9,
        _ => t.sensor_clip().unwrap_or(12.0),
    };
    let gain = l.media.as_ref().map_or(1.0, |m| (m.exposure as f64).exp2());
    (clip * gain).clamp(1.0, 32.0) as f32
}
/// Where the picture of a clip lies in the frame, for outlines that lie on it: its width for as many lines as the frame has, and the way from such pixels
/// of its own to those of the frame. None: it fills the frame as it is.
fn outlined(env: &Env, l: &Layer) -> Option<(f64, Mat3)> {
    if matches!(l.content, Content::Adjustment) {
        return None;
    }
    let (w, h) = (env.plan.opts.w, env.plan.opts.h);
    let (sw, sh) = fill::source_size(env.plan, l);
    let g = geometry(&l.clip, l.local_t, sw, sh, &env.plan.seq, w, h);
    // what the stabilisation takes out of the picture it takes out of where its outlines are
    let steady = match l.content {
        Content::Frame { need, .. } if l.clip.stabilization.is_some() => {
            let f = env.plan.needs.get(need).and_then(|n| env.frames.frame(n));
            f.map(|f| crate::steady::to_source(&l.clip, l.media.as_deref(), l.local_t, f.index)).filter(|m| *m != Mat3::ID)
        }
        _ => None,
    };
    let wide = h as f64 * sw / sh.max(1e-9);
    let own = Mat3::diag(wide, h as f64, 1.0);
    let sized = crate::sizing::to_picture(&l.clip, l.local_t, &env.plan.seq, sw, sh).unwrap_or(Mat3::ID);
    let inv = own.mul(&steady.unwrap_or(Mat3::ID)).mul(&sized).mul(&g.inv);
    let lies = inv.inverse();
    let same = [[0.0, 0.0], [w as f64, 0.0], [0.0, h as f64], [w as f64, h as f64]].iter().all(|p| {
        let q = lies.apply([p[0], p[1], 1.0]);
        (q[0] / q[2] - p[0]).hypot(q[1] / q[2] - p[1]) < 1e-3
    });
    (!same && (0..9).all(|i| lies.0[i].is_finite())).then_some((wide, lies))
}
/// Run one video effect on a premultiplied picture encoded in `space`. `near`: what a node's effect compares with; a clip's effect finds that itself.
/// `frame`: as of `transition`.
pub(crate) fn apply(
    r: &Renderer,
    cmd: &mut Cmd,
    env: &Env,
    l: &Layer,
    f: &Effect,
    input: &Tex,
    space: ColorSpace,
    near: Option<Vec<(i32, Tex)>>,
    frame: Option<(Tex, bool)>,
    info: &mut RenderInfo,
) -> Result<Tex> {
    let counts = P::new(schemas::window(), &f.mask_params, l.local_t).f("opacity");
    if f.kind == "mask" {
        // what lies outside of its outlines is not there
        let mix = P::new(schemas::video_fx(&f.kind).context("unknown effect")?, &f.params, l.local_t).pct("mix");
        let mut c = Ctx::new(cmd, env, l.local_t, space);
        return match if mix > 0.0 { crate::comp::effect_mask(&mut c, f, outlined(env, l))? } else { None } {
            Some(m) => c.pass(&UTIL, "ut_cut").ins(&[input, &m]).u(&[[mix, counts, 0.0, 0.0]]).like(input),
            None => Ok(input.clone()),
        };
    }
    // what does not depend on each other runs beside each other: two blurs, a blur and a measurement
    let was = cmd.overlap(true);
    let around = endless(env, f, l.local_t, input);
    if around.is_none() && env.plan.seq.sphere && pn_model::around::SEAM.contains(&f.kind.as_str()) {
        info.warn("fx", format!("{}: it is drawn about places of the frame, not of everything around: in a 360 timeline it ends at the seam behind", f.kind))
    }
    let out = match around {
        None => unlimited(r, cmd, env, l, f, input, space, near, frame.filter(|_| f.masks.is_empty()), info),
        // in a picture of everything around an effect looks over its borders
        Some((x, y)) => (|| {
            let at = [[x as f32, y as f32, 0.0, 0.0]];
            let wide = Ctx::new(cmd, env, l.local_t, space).pass(&UTIL, "ut_around").ins(&[input]).u(&at).at(input.width() + 2 * x, input.height() + 2 * y, input.format())?;
            let out = unlimited(r, cmd, env, l, f, &wide, space, near, None, info)?;
            if out.ptr_eq(&wide) {
                return Ok(input.clone());
            }
            Ctx::new(cmd, env, l.local_t, space).pass(&UTIL, "ut_within").ins(&[&out]).u(&at).like(input)
        })(),
    };
    cmd.overlap(was);
    let out = out?;
    // (rays that come from the outlines go beyond them)
    // (a patch and what is removed lie in them by themselves, a sky goes along with them)
    if f.masks.is_empty() || out.ptr_eq(input) || rays_of_outlines(f, l.local_t) || matches!(f.kind.as_str(), "patch" | "remove" | "sky") {
        return Ok(out);
    }
    let mut c = Ctx::new(cmd, env, l.local_t, space);
    let lies = outlined(env, l);
    match crate::comp::effect_mask(&mut c, f, lies)? {
        Some(m) => c.pass(&UTIL, "ut_mask").ins(&[input, &out, &m]).u(&[[0.0, counts, 0.0, 0.0]]).like(input),
        None => Ok(out),
    }
}
/// How far beyond the borders of a picture of everything around an effect looks, in pixels. None: the picture is another one, or the effect one of the frame.
fn endless(env: &Env, f: &Effect, t: Time, input: &Tex) -> Option<(u32, u32)> {
    if !env.plan.seq.sphere || (input.width(), input.height()) != (env.plan.opts.w, env.plan.opts.h) {
        return None;
    }
    let far = domain(f, t).filter(|r| *r > 0.0)? * env.plan.opts.h as f32 / 1080.0;
    let n = |most: u32| (far.ceil() as u32 + 2).min(most / 2);
    Some((n(input.width()), n(input.height())))
}
/// Of a picture of everything around: what is done to it as it would be done to one that goes on beyond its left and right borders as it goes on round
/// the other side, `x` pixels on each. `ins`: the picture and what goes along with it, all of the size of the frame. None: it is none of everything around.
pub(crate) fn round<F>(c: &mut Ctx, ins: &[&Tex], x: u32, f: F) -> Result<Option<Tex>>
where
    F: FnOnce(&mut Ctx, &[Tex]) -> Result<Tex>,
{
    let o = &c.env.plan.opts;
    if !c.env.plan.seq.sphere || x == 0 || ins.iter().any(|t| (t.width(), t.height()) != (o.w, o.h)) {
        return Ok(None);
    }
    let x = x.min(o.w / 2);
    let at = [[x as f32, 0.0, 0.0, 0.0]];
    let wide: Vec<Tex> = ins.iter().map(|t| c.pass(&UTIL, "ut_around").ins(&[t]).u(&at).at(t.width() + 2 * x, t.height(), t.format())).collect::<Result<_>>()?;
    let out = f(c, &wide)?;
    c.pass(&UTIL, "ut_within").ins(&[&out]).u(&at).at(ins[0].width(), ins[0].height(), out.format()).map(Some)
}
fn rays_of_outlines(f: &Effect, t: Time) -> bool {
    f.kind == "light_rays" && schemas::video_fx(&f.kind).is_some_and(|s| P::new(s, &f.params, t).i("source") == 2)
}
#[allow(clippy::too_many_arguments)]
fn unlimited(
    r: &Renderer,
    cmd: &mut Cmd,
    env: &Env,
    l: &Layer,
    f: &Effect,
    input: &Tex,
    space: ColorSpace,
    near: Option<Vec<(i32, Tex)>>,
    frame: Option<(Tex, bool)>,
    info: &mut RenderInfo,
) -> Result<Tex> {
    if f.kind == "comp" {
        return crate::comp::apply(r, cmd, env, l, f, input, info);
    }
    if f.kind.starts_with(pn_model::plugins::OFX) {
        return ofx::run(r, cmd, env, l, f, input, space, near.is_some(), info);
    }
    // (a plug-in that is not here or was not reviewed leaves the picture as it is)
    let plugged = match f.kind.starts_with(pn_model::plug::PLUG) {
        true => match plug::known(&f.kind, env.plan.opts.live, info) {
            Some(p) => Some(p),
            None => return Ok(input.clone()),
        },
        false => None,
    };
    let s = schemas::video_fx(&f.kind).context("unknown effect")?;
    let p = P::new(s, &f.params, l.local_t);
    let mix = p.pct("mix");
    if mix <= 0.0 {
        return Ok(input.clone());
    }
    let node = near.is_some();
    let depth = match depth::wanted(&f.kind, &p) {
        true => match r.depth(cmd, env, l, info)? {
            Some(d) => Some(d),
            // (what is missing is said)
            None => return Ok(input.clone()),
        },
        false => None,
    };
    let who = match depth::on_subject(&f.kind, &p) {
        true => {
            let o = depth::in_photo(depth::subject(false), l.media.as_deref());
            let exact = o == depth::subject(true);
            match r.laid(cmd, env, l, o, "focus", info)? {
                Some(m) => Some((m, exact)),
                None => return Ok(input.clone()),
            }
        }
        false => None,
    };
    if time::KINDS.contains(&f.kind.as_str()) {
        if node {
            info.warn("fx", format!("{}: other moments are for an effect of the clip; a node has none", f.kind));
            return Ok(input.clone());
        }
        let out = time::run(r, cmd, env, l, f, input, space, info)?;
        if mix >= 1.0 || out.ptr_eq(input) {
            return Ok(out);
        }
        return Ctx::new(cmd, env, l.local_t, space).pass(&UTIL, "ut_mix").ins(&[input, &out]).u(&[[mix, 0.0, 0.0, 0.0]]).like(input);
    }
    // (it mixes by itself: what is not of a face stays what it was, to the bit)
    if f.kind == "face_age" {
        return face_age::run(r, cmd, env, l, &p, input, space, info, mix.min(1.0));
    }
    if repair::KINDS.contains(&f.kind.as_str()) || matches!(f.kind.as_str(), "sky" | "face" | "relight" | "surface") {
        let out = match f.kind.as_str() {
            k if repair::KINDS.contains(&k) => {
                if node {
                    info.warn("fx", format!("{}: other moments are for an effect of the clip; a node has none", f.kind));
                    return Ok(input.clone());
                }
                repair::run(r, cmd, env, l, f, input, space, info)?
            }
            "sky" => sky::run(r, cmd, env, l, f, &p, input, space, info)?,
            "face" => face::run(r, cmd, env, l, &p, input, space, info)?,
            "relight" => relight::run(r, cmd, env, l, &p, input, space, info)?,
            _ => surface::run(r, cmd, env, l, f, &p, input, space, info)?,
        };
        if mix >= 1.0 || out.ptr_eq(input) {
            return Ok(out);
        }
        return Ctx::new(cmd, env, l.local_t, space).pass(&UTIL, "ut_mix").ins(&[input, &out]).u(&[[mix, 0.0, 0.0, 0.0]]).like(input);
    }
    // neighbouring frames are rendered before this effect records its own passes
    let near = match f.kind.as_str() {
        _ if near.is_some() => near.unwrap_or_default(),
        "noise_reduction" | "style_transfer" => echoes(r, cmd, env, l, f, reach(f, l.local_t), info)?,
        "vector_blur" | "motion_deblur" => {
            let mut v = echoes(r, cmd, env, l, f, reach(f, l.local_t), info)?;
            // at the ends of a recording, and where a frame stands for several, one of the neighbours is the frame itself: the other one says how it moves
            let shown = |x: &Layer| match x.content {
                Content::Frame { need, .. } => env.plan.needs.get(need).and_then(|n| env.frames.frame(n)).map(|f| f.index),
                _ => None,
            };
            let own = shown(l);
            let same: Vec<i32> = l.echoes.iter().filter(|e| own.is_some() && shown(&e.1) == own).map(|e| e.0).collect();
            if same.len() == 1 {
                v.retain(|x| x.0 != same[0])
            }
            v
        }
        "flicker_removal" => {
            let small = Plan::resized(env.plan, 320);
            let mut v = vec![];
            if let Some(t) = r.layer_before(cmd, &Env { plan: &small, ..*env }, l, f.id, info)? {
                v.push((0, t));
                let e = &Env { plan: &small, ..*env };
                match reference(f, l.local_t, env.plan.seq.rate) {
                    // the frame itself is the reference: there is nothing to do
                    Some(0) => {}
                    Some(k) => {
                        for (o, x) in l.echoes.iter().filter(|x| x.0 == k) {
                            v.extend(r.layer_before(cmd, e, x, f.id, info)?.map(|t| (*o, t)))
                        }
                    }
                    None => v.extend(echoes(r, cmd, e, l, f, reach(f, l.local_t), info)?),
                }
            }
            v
        }
        _ => vec![],
    };
    let mut c = Ctx::new(cmd, env, l.local_t, space);
    c.headroom = headroom(env.plan, l, space, finished(l, Some(f.id)));
    c.found = crate::automatic::found(f);
    // a recipe for the code values of a display picture works on one of a display, whatever HDR output it is for
    let tone = paint::recipe(&f.kind).filter(|_| pn_color::is_hdr(space) && paint::hdr_out(env.plan));
    let shown = match tone {
        Some(tone) => Some(paint::onto_display(&mut c, input, tone)?),
        None => None,
    };
    c.frame = frame.filter(|_| mix >= 1.0 && tone.is_none());
    let (c, t) = (&mut c, shown.as_ref().unwrap_or(input));
    let out = match f.kind.as_str() {
        "gaussian_blur" => blurs::gaussian(c, &p, t)?,
        "box_blur" => blurs::boxed(c, &p, t)?,
        "directional_blur" => blurs::directional(c, &p, t)?,
        "radial_blur" => blurs::radial(c, &p, t)?,
        "zoom_blur" => blurs::zoom(c, &p, t)?,
        "lens_blur" => match &depth {
            Some(d) => depth::lens_blur(c, &p, t, d)?,
            None => blurs::lens_blur(c, &p, t)?,
        },
        "tilt_shift" => blurs::tilt_shift(c, &p, t)?,
        "soft_focus" => blurs::soft_focus(c, &p, t)?,
        "sharpen" => blurs::sharpen(c, &p, t)?,
        "unsharp_mask" => blurs::unsharp_mask(c, &p, t)?,
        "glow" => light::glow(c, &p, t)?,
        "halation" => light::halation(c, &p, t)?,
        "light_rays" => {
            let of = if p.i("source") == 2 { crate::comp::effect_mask(c, f, outlined(env, l))? } else { None };
            light::light_rays(c, &p, t, of.as_ref())?
        }
        "sky_gradient" => light::sky_gradient(c, &p, t)?,
        "film_grain" => film::film_grain(c, &p, t)?,
        "vignette" => film::vignette(c, &p, t)?,
        "film_look" => film::film_look(c, &p, t)?,
        "old_film" => film::old_film(c, &p, t)?,
        "chromatic_aberration" => distort::chromatic_aberration(c, &p, t)?,
        "lens_distortion" => distort::lens_distortion(c, &p, t)?,
        "corner_pin" => distort::corner_pin(c, &p, t)?,
        "camera_shake" => distort::camera_shake(c, &p, t)?,
        "warp" => distort::warp(c, &p, t)?,
        "mirror" => distort::mirror(c, &p, t)?,
        "kaleidoscope" => distort::kaleidoscope(c, &p, t)?,
        "mosaic" => stylize::mosaic(c, &p, t)?,
        "edge_detect" => stylize::edge_detect(c, &p, t)?,
        "posterize" => stylize::posterize(c, &p, t)?,
        "invert" => stylize::invert(c, &p, t)?,
        "tint" => stylize::tint(c, &p, t)?,
        "glitch" => stylize::glitch(c, &p, t)?,
        "scanlines" => stylize::scanlines(c, &p, t)?,
        "chroma_key" => {
            let below = match env.below {
                Some(b) if c.space != env.plan.out && p.pct("light_wrap") > 0.0 => Some(color::unrendered(c, l, b)?),
                b => b.cloned(),
            };
            matte::chroma_key(c, &p, t, below.as_ref(), info)?
        }
        "luma_key" => matte::luma_key(c, &p, t)?,
        "shape_mask" => matte::shape_mask(c, &p, t)?,
        "drop_shadow" => matte::drop_shadow(c, &p, t)?,
        "border" => matte::border(c, &p, t)?,
        "background_fill" => fill::background(c, l, &p, t)?,
        "deband" => restore::deband(c, &p, t)?,
        // (what keeps to the edges of things: `method`, photographs)
        "dehaze" if p.i("method") == 1 => photo::dehaze(c, &p, t)?,
        "clarity" if p.i("method") == 1 => photo::clarity(c, &p, t)?,
        "dehaze" => restore::dehaze(c, &p, t)?,
        "noise_reduction" => c.overlap(|c| restore::noise_reduction(c, &p, t, &near))?,
        "vector_blur" => c.overlap(|c| motion::vector_blur(c, &p, t, &near))?,
        "style_transfer" => style::run(c, &p, t, &near, info)?,
        "flicker_removal" => {
            if node && p.on("lock") {
                info.warn("fx", "flicker_removal: a reference frame is for an effect of the clip; a node compares with the frames around it".into())
            }
            restore::flicker_removal(c, &p, t, &near, p.on("lock") && !node)?
        }
        "beauty" => restore::beauty(c, &p, t)?,
        "color_space_transform" => color::transform(c, &p, t, info)?,
        "lut" => color::lut(c, &p, t)?,
        "ocio" => color::ocio(c, &p, t)?,
        "gamut_compress" => color::gamut_compress(c, &p, t)?,
        "split_tone" => tones::split_tone(c, &p, t)?,
        "negative" => tones::negative(c, &p, t)?,
        "monochrome" => tones::monochrome(c, &p, t)?,
        "color_compress" => tones::color_compress(c, &p, t)?,
        "threshold" => tones::threshold(c, &p, t)?,
        "clarity" => bands::clarity(c, &p, t)?,
        "diffusion" => bands::diffusion(c, &p, t)?,
        "vhs" => tape::vhs(c, &p, t)?,
        "jpeg_damage" => tape::jpeg_damage(c, &p, t)?,
        "lens_flare" => flare::lens_flare(c, &p, t)?,
        "optics_diffraction" => optics::diffraction(c, &p, t)?,
        "optics_reflections" => optics::reflections(c, &p, t)?,
        "inner_shadow" => relief::inner_shadow(c, &p, t)?,
        "bevel" => relief::bevel(c, &p, t)?,
        "matte_tools" => relief::matte_tools(c, &p, t)?,
        "chromatic_correction" => fringe::chromatic_correction(c, &p, t)?,
        "depth" => depth::depth(c, &p, t, depth.as_ref().context("depth")?)?,
        "focus" => depth::focus(c, &p, t, depth.as_ref().context("depth")?, who.as_ref().map(|w| (&w.0, w.1)))?,
        "haze" => depth::haze(c, &p, t, depth.as_ref().context("depth")?)?,
        "emboss" => art::emboss(c, &p, t)?,
        "prism" => art::prism(c, &p, t)?,
        "pencil" => art::pencil(c, &p, t)?,
        "watercolor" => art::watercolor(c, &p, t)?,
        "abstraction" => art::abstraction(c, &p, t)?,
        "halftone" => art::halftone(c, &p, t)?,
        "dither" => art::dither(c, &p, t)?,
        "pin_warp" => bend::pin_warp(c, &p, t)?,
        "curve_warp" => bend::curve_warp(c, &p, t)?,
        "detail_recovery" => {
            networks::told(&env.plan.project, [networks::by_effect(&f.kind, &f.params)], info);
            recover::detail(c, &p, t)?
        }
        "dead_pixels" => repair::dead_pixels(c, l, &p, t)?,
        "patch" => repair::patch(c, l, f, &p, t, info)?,
        "retouch" => retouch::run(c, l, &p, t)?,
        "motion_deblur" => c.overlap(|c| recover::motion(c, &p, t, &near))?,
        _ => match &plugged {
            Some(x) => {
                let when = plug::When { secs: c.secs(), frame: c.frame_index() as f32, ..Default::default() };
                match plug::run(c, &p, x, &[t], when, info)? {
                    Some(t) => t,
                    None => return Ok(input.clone()),
                }
            }
            None => bail!("not implemented"),
        },
    };
    let out = match (tone, &shown) {
        (Some(tone), Some(s)) if !out.ptr_eq(s) => paint::back(c, space, &out, input, tone)?,
        (Some(_), _) => input.clone(),
        _ => out,
    };
    if mix >= 1.0 || out.ptr_eq(input) {
        return Ok(out);
    }
    c.pass(&UTIL, "ut_mix").ins(&[input, &out]).u(&[[mix, 0.0, 0.0, 0.0]]).like(input)
}
/// The layer at neighbouring timeline frames as effect `f` would see it.
fn echoes(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, reach: i32, info: &mut RenderInfo) -> Result<Vec<(i32, Tex)>> {
    let mut out = vec![];
    for (k, e) in l.echoes.iter().filter(|(k, _)| k.abs() <= reach) {
        if let Some(t) = r.layer_before(cmd, env, e, f.id, info)? {
            out.push((*k, t))
        }
    }
    Ok(out)
}
/// Straight picture -> premultiplied by the source alpha (alpha 1 when there is none).
pub(crate) fn premultiply(c: &mut Ctx, t: &Tex, weights: Option<&Tex>) -> Result<Tex> {
    c.pass(&UTIL, "ut_premul").ins(&[t, weights.unwrap_or(t)]).u(&[[weights.is_some() as u8 as f32, 0.0, 0.0, 0.0]]).like(t)
}
/// Back to straight; the new alpha channel is coverage relative to the source.
pub(crate) fn unpremultiply(c: &mut Ctx, t: &Tex, weights: Option<&Tex>) -> Result<Tex> {
    c.pass(&UTIL, "ut_unpremul").ins(&[t, weights.unwrap_or(t)]).u(&[[weights.is_some() as u8 as f32, 0.0, 0.0, 0.0]]).like(t)
}
/// The alpha of a picture by itself, as it is.
pub(crate) fn alpha_of(c: &mut Ctx, t: &Tex) -> Result<Tex> {
    c.pass(&UTIL, "ut_alpha").ins(&[t]).at(t.width(), t.height(), fmt::R32F)
}
/// One channel of a picture over the whole frame, as a key (`pn_model::mattes::CHANNELS`).
pub(crate) fn channel(c: &mut Ctx, t: &Tex, channel: i32) -> Result<Tex> {
    let (w, h) = c.size();
    c.pass(&UTIL, "ut_channel").modes(&[channel]).ins(&[t]).at(w, h, fmt::R16F)
}
pub(crate) fn with_opacity(c: &mut Ctx, t: &Tex, o: f32) -> Result<Tex> {
    if o >= 1.0 {
        return Ok(t.clone());
    }
    c.pass(&UTIL, "ut_scale").ins(&[t]).u(&[[o, 0.0, 0.0, 0.0]]).like(t)
}
/// Frame-sized picture of one premultiplied colour.
pub(crate) fn solid(c: &mut Ctx, v: [f32; 4]) -> Result<Tex> {
    let (w, h) = c.size();
    c.pass(&UTIL, "ut_solid").u(&[v]).at(w, h, fmt::RGBA16F)
}
