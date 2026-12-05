//! OpenFX plug-ins (`pn_media::ofx`) as effects, transitions and generators: the pictures go into memory that the plug-in's helper sees, in the space that the
//! plug-in asked for and with their rows turned over; the helper renders; what comes back is converted to the space that Pounce works in. A plug-in that is
//! blocked, missing, crashes or hangs leaves the picture as it was (a transition dissolves, a generator is empty), and the render says why. Nothing of this
//! runs for others.
use super::ctx::{Ctx, Module, P};
use crate::grade;
use crate::uniforms::XformU;
use crate::*;
use pn_media::ofx::{self, Kind};

static M: Module = Module::new("fx.ofx", &[include_str!("../shaders/xform.metal"), include_str!("../shaders/ocio.metal"), include_str!("ofx.metal")]);

fn tables(x: &Option<grade::Xform>) -> (XformU, Vec<[f32; 4]>) {
    match x {
        Some((u, a)) => (*u, a.as_ref().map_or(vec![[0f32; 4]], |a| a.rows().to_vec())),
        None => (<XformU as bytemuck::Zeroable>::zeroed(), vec![[0f32; 4]]),
    }
}
/// Turns the rows of `t` over into `out`, converting them (None: as they are).
fn turn(c: &mut Ctx, t: &Tex, out: &Tex, x: Option<grade::Xform>) -> Result<()> {
    let (u, tables) = tables(&x);
    c.pass(&M, "ofx_turn").modes(&[x.is_some() as i32]).ins(&[t]).params(&[u]).data(&tables).into(&[out])
}
/// The same on the way back, with what a plug-in says of its alpha. `made`: the picture that it was made of. Counts in `odd` what is no number.
fn back(c: &mut Ctx, t: &Tex, out: &Tex, x: Option<grade::Xform>, alpha: ofx::Alpha, made: Option<&Tex>, odd: &Buf) -> Result<()> {
    let (u, tables) = tables(&x);
    c.pass(&M, "ofx_back").modes(&[x.is_some() as i32, alpha as i32, made.is_some() as i32]).ins(&[t, made.unwrap_or(t)]).params(&[u]).data(&tables).bufs(&[odd]).into(&[out])
}
/// What is drawn by a plug-in.
pub(super) struct Of<'a> {
    /// Whose it is: an effect, the clip that is generated, the clip that a transition stands at.
    pub id: u64,
    pub kind: Kind,
    pub name: &'a str,
    pub params: &'a ParamSet,
    /// Where in what it stands on, in the time that its keyframes are at; where that begins there, and how long it is.
    pub t: Time,
    pub from: Time,
    pub dur: Time,
    pub progress: f32,
}
/// Where what a plug-in is on begins, in the time of its keyframes, and how long it is (all of a track or a timeline is as long as that). Pictures are called by it.
pub(crate) fn span(plan: &Plan, l: &Layer) -> (Time, Time) {
    let all = l.clip.id != 0 && (l.clip.id == plan.seq.id || plan.seq.video.iter().any(|t| t.id == l.clip.id));
    (l.clip.key_origin, if all { plan.seq.duration() } else { l.clip.dur })
}
/// A picture that a plug-in is given, the space it is in, and whether it is data and no colour.
pub(super) struct In<'a>(pub &'a Tex, pub ColorSpace, pub bool);

/// The picture that a plug-in makes of others, in `space`. None: it is not drawn, and why is said.
pub(super) fn drawn(c: &mut Ctx, of: &Of, ins: &[In], space: ColorSpace, info: &mut RenderInfo) -> Option<Tex> {
    let id = of.name.trim_start_matches(pn_model::plugins::OFX);
    let seen = ofx::seen(of.name, of.kind);
    let why = match (&seen.not, &seen.plugin) {
        (None, Some(_)) => None,
        (Some(ofx::Not::Allowed(w)), _) => Some(format!("is blocked: {w}; openfx(op=allow, id={id}) tries it again")),
        (Some(ofx::Not::Usable(w)), _) => Some(format!("cannot be used: {w}")),
        _ => Some("is not on this Mac, or nobody has looked at it (openfx op=list looks at the folders)".into()),
    };
    if let Some(w) = why {
        left_out(info, format!("the OpenFX plug-in {id} {w}"));
        return None;
    }
    let plugin = seen.plugin?;
    match made(c, of, &plugin, ins, space, info) {
        Ok(t) => Some(t),
        Err(e) => {
            // (a crash or a hang has blocked it)
            let then = if ofx::blocked(id).is_some() { format!("; it is blocked now (openfx op=allow, id={id})") } else { String::new() };
            left_out(info, format!("the OpenFX plug-in {id} left the picture as it was: {e:#}{then}"));
            None
        }
    }
}
fn made(c: &mut Ctx, of: &Of, plugin: &Arc<ofx::Plugin>, ins: &[In], space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let seq = &c.env.plan.seq;
    let rate = seq.rate.fps();
    let how = ofx::Opened { w: seq.width.max(1), h: seq.height.max(1), rate, frames: of.dur.secs() * rate, working: space, second: of.kind == Kind::Effect && ins.len() > 1 };
    let whose = ofx::Whose::new(&c.env.plan.project.uuid, of.id, of.kind, of.name, &how);
    // (the time of a plug-in begins with what it stands on)
    let frame = (of.t - of.from).secs() * rate;
    for (param, choice) in plugin.unknown(of.params) {
        info.warn("ofx", format!("{}: '{choice}' is no choice of {param} any more, its default is used", plugin.id))
    }
    ofx::with(&whose, None, || ofx::Instance::open(&*ofx::now(plugin)?, how, frame, of.params), |i| drawn_by(c, i, of, frame, ins, space, info))
}
fn drawn_by(c: &mut Ctx, i: &mut ofx::Instance, of: &Of, frame: f64, ins: &[In], space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let env = c.env;
    let (w, h) = ins.first().map_or(c.size(), |i| (i.0.width(), i.0.height()));
    let (rate, ph) = (env.plan.seq.rate.fps(), env.plan.seq.height.max(1));
    i.lasts((of.dur.secs() * rate).round(), of.from.secs() * rate);
    i.works_in(space)?;
    // (it may ask for other pictures when its parameters are others)
    i.hear(frame, of.params)?;
    if let Some(s) = &i.unknown {
        bail!("it gives its picture in {s}, a colour space that Pounce does not have: choose another one among its parameters")
    }
    let (src, dst) = i.pictures(w, h)?;
    ensure!(src.len() == ins.len(), "it has {} pictures and is given {}", src.len(), ins.len());
    let r = env.plan.rendering();
    for (x, t) in ins.iter().zip(&src) {
        let to = if x.2 { x.1 } else { i.source.as_ref().map_or(space, |s| s.1) };
        turn(c, x.0, t, grade::xform(x.1, to, 0, false, r))?
    }
    if !ins.is_empty() {
        // the helper reads what the GPU has written: that is done first
        std::mem::replace(c.cmd, env.q.cmd("ofx.in")).commit().wait()?;
    }
    let done = i.render(frame, of.params, h as f64 / ph as f64, of.progress as f64)?;
    let id = i.plugin.id.clone();
    // (what it writes into a log is for nobody)
    for m in done.messages.iter().filter(|m| !m.starts_with("log: ")).chain(Some(&done.persistent).filter(|m| !m.is_empty())) {
        info.warn("ofx", format!("{id}: {m}"))
    }
    let out = c.tex(w, h, ins.first().map_or(fmt::RGBA16F, |i| i.0.format()));
    // (a picture of two that is left as it is came in the space that it was given in)
    let (from, its, alpha) = match done.identity {
        Some(0) => return Ok(ins[0].0.clone()),
        Some(n) => (src.get(n).unwrap_or(&dst), &i.source, ofx::Alpha::In),
        None => (&dst, &i.output, i.alpha),
    };
    let odd = env.q.buffer(4);
    odd.fill_zero();
    back(c, from, &out, its.as_ref().and_then(|s| grade::xform(s.1, space, 0, false, r)), alpha, ins.first().map(|i| i.0), &odd)?;
    // (the next frame of this effect writes the same memory)
    std::mem::replace(c.cmd, env.q.cmd("ofx.out")).commit().wait()?;
    let n = odd.read::<u32>(0, 1)[0];
    if n > 0 {
        let there = if ins.is_empty() { "they are clear" } else { "the picture is as it was there" };
        info.warn("ofx", format!("{id}: {n} pixels are no number, {there}"))
    }
    Ok(out)
}
/// The picture of a clip that is generated by a plug-in.
pub(super) fn generated(c: &mut Ctx, l: &Layer, info: &mut RenderInfo) -> Option<Tex> {
    let (from, dur) = span(c.env.plan, l);
    let of = Of { id: l.clip.id, kind: Kind::Generator, name: &l.clip.generator, params: &l.clip.gen_params, t: l.local_t, from, dur, progress: 0.0 };
    drawn(c, &of, &[], l.src_space, info)
}
/// What is shown goes on without it, what is delivered does not (`RenderInfo::undrawn`).
fn left_out(info: &mut RenderInfo, words: String) {
    info.undrawn.push(words.clone());
    info.warn("ofx", words)
}
/// Renders effect `f` on `input`; `node`: it stands in a grade or in a composition. The picture as it was where it is not drawn.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, input: &Tex, space: ColorSpace, node: bool, info: &mut RenderInfo) -> Result<Tex> {
    let mix = schemas::video_fx(&f.kind).map_or(1.0, |s| P::new(s, &f.params, l.local_t).pct("mix"));
    if mix <= 0.0 {
        return Ok(input.clone());
    }
    let mut ins = vec![In(input, space, false)];
    let other;
    if let Some((clip, optional, data)) = ofx::seen(&f.kind, Kind::Effect).plugin.as_ref().and_then(|p| p.second().map(|s| (s.0.to_string(), s.1, p.data))) {
        // beside the picture of its clip, in the same light
        other = match l.mattes.iter().find(|m| m.0 == f.id) {
            Some((_, m)) if data || space == env.plan.out => r.layer_alone(cmd, env, m, info)?.map(|t| (t, env.plan.out)),
            Some((_, m)) => r.layer_unshown(cmd, env, m, info)?.map(|t| (t, env.plan.stages(m).node)),
            None => None,
        };
        match &other {
            Some((t, s)) => ins.push(In(t, *s, data)),
            None if optional => {}
            None => {
                let id = f.kind.trim_start_matches(pn_model::plugins::OFX);
                left_out(info, format!("the OpenFX plug-in {id} has no second picture here ({clip}): choose one, {} = media:<id>; effects of clips have one", pn_model::plugins::SECOND));
                return Ok(input.clone());
            }
        }
    }
    let mut c = Ctx::new(cmd, env, l.local_t, space);
    // (nodes are numbered in their graph)
    let id = if node { hash64(&l.clip.id.to_le_bytes(), f.id) } else { f.id };
    let (from, dur) = span(env.plan, l);
    let of = Of { id, kind: Kind::Effect, name: &f.kind, params: &f.params, t: l.local_t, from, dur, progress: 0.0 };
    let Some(out) = drawn(&mut c, &of, &ins, space, info) else { return Ok(input.clone()) };
    if mix >= 1.0 || out.ptr_eq(input) {
        return Ok(out);
    }
    c.pass(&super::UTIL, "ut_mix").ins(&[input, &out]).u(&[[mix, 0.0, 0.0, 0.0]]).like(input)
}
