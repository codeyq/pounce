//! Effects of a display picture on HDR outputs.
//!
//! Those that give every tone a new one (tint, invert, posterize, edges) see the picture as an SDR timeline shows it, and what they make of it is shown as an
//! SDR picture is: its white at the project's reference white (BT.2408), whatever the output. So the one rule for light above diffuse white is that of the SDR
//! rendering: its shoulder brings it below white, and nothing that is painted is brighter than white. An effect in part (its mix, the amount of a tint) fades
//! from the HDR picture to that.
//!
//! The others, and those on pictures of which no SDR version can be made (behind a LUT made for the output, in a grade), see the HDR picture in light relative
//! to reference white and the code of an SDR display. Those that paint tones answer white and darker, light above it goes past them.
use super::*;
use crate::compose::Picture;
use crate::layer::Prepared;

pub(super) static M: Module = Module::new("fx.paint", &[include_str!("paint.metal")]);

/// `Some(tone)`: the effect is a recipe for code values of a display picture. `tone`: 0 it works on light above white as on any other, 1 and 2: it answers
/// white and darker and light above white goes past it, each channel by itself, or by brightness.
pub(super) fn recipe(kind: &str) -> Option<i32> {
    match kind {
        "tint" | "split_tone" => Some(2),
        "invert" | "posterize" | "threshold" | "emboss" | "pencil" | "watercolor" | "abstraction" | "halftone" | "dither" => Some(1),
        "mosaic" | "scanlines" | "edge_detect" | "vhs" | "jpeg_damage" => Some(0),
        _ => None,
    }
}
/// The picture as the recipe sees it; `c` works in that space until `back`.
pub(super) fn onto_display(c: &mut Ctx, t: &Tex, tone: i32) -> Result<Tex> {
    let out = pass(c, "pt_in", tone, &[t], t)?;
    c.set_space(space("rec709"));
    Ok(out)
}
pub(super) fn back(c: &mut Ctx, from: ColorSpace, shown: &Tex, orig: &Tex, tone: i32) -> Result<Tex> {
    c.set_space(from);
    pass(c, "pt_out", tone, &[shown, orig], orig)
}
fn pass(c: &mut Ctx, kernel: &'static str, tone: i32, ins: &[&Tex], like: &Tex) -> Result<Tex> {
    let white = c.env.plan.white_gain(space("rec709")) as f32;
    c.pass(&M, kernel).consts(&[(0, Const::Int(tone))]).ins(ins).u(&[[white, 0.0, 0.0, 0.0]]).like(like)
}

/// The output is a picture for an HDR display.
pub(crate) fn hdr_out(plan: &Plan) -> bool {
    pn_color::is_hdr(plan.out)
}
/// On this output one of these effects, where it works, sees the picture that an SDR timeline shows of the same: a picture that is there for this output alone
/// is not what it asks for.
pub(crate) fn asks_for_sdr(plan: &Plan, fx: &[Effect]) -> bool {
    hdr_out(plan) && fx.iter().any(|f| f.enabled && matches!(recipe(&f.kind), Some(1 | 2)) || f.enabled && f.kind == "edge_detect")
}
/// How much of the picture an effect that gives every tone a new one replaces. None: it is none of those, or does nothing.
fn tones(f: &Effect, t: Time) -> Option<f32> {
    const OUTLINE: i32 = 1;
    let p = P::new(schemas::video_fx(&f.kind)?, &f.params, t);
    let part = match f.kind.as_str() {
        "tint" => p.pct("amount"),
        "split_tone" if p.pct("strength") > 0.0 => 1.0,
        "invert" | "posterize" | "threshold" | "emboss" | "pencil" | "watercolor" | "abstraction" | "halftone" => 1.0,
        "dither" => p.pct("strength"),
        // lines over the picture leave it what it is
        "edge_detect" if p.i("style") != OUTLINE => 1.0,
        _ => return None,
    };
    Some((part * p.pct("mix")).min(1.0)).filter(|a| *a > 0.0)
}
/// The last of the first `upto` effects of a layer that can see the picture of an SDR timeline: its place and how much it replaces.
fn last(env: &Env, l: &Layer, upto: usize) -> Option<(usize, f32)> {
    let plan = env.plan;
    let coded = plan.opts.raw || l.pipeline.mode == PipelineMode::Bypass || plan.opts.key.is_some_and(|k| k.0 == l.clip.id);
    if !hdr_out(plan) || coded || (env.below.is_some() && needs_below(l)) {
        return None;
    }
    // LUTs and transforms on the finished picture are made for the codes of this output
    let coded = |f: &Effect| matches!(f.kind.as_str(), "lut" | "color_space_transform" | "ocio");
    let on = l.clip.fx.iter().enumerate().take(upto).filter(|(_, f)| f.enabled);
    on.take_while(|(_, f)| !coded(f)).filter_map(|(i, f)| Some((i, tones(f, l.local_t)?))).last()
}
/// The clip with its effect `i` at full strength.
fn whole(clip: &Arc<Clip>, i: usize, a: f32) -> Arc<Clip> {
    if a >= 1.0 {
        return clip.clone();
    }
    let mut c = (**clip).clone();
    let f = &mut c.fx[i];
    for id in ["amount", "mix"] {
        f.params.reset(id)
    }
    Arc::new(c)
}
/// The same moment on an SDR timeline, with these layers.
fn sdr(p: &Plan, items: Vec<Item>) -> Plan {
    let opts = RenderOpts { output: Some("rec709".into()), peak_nits: None, ..p.opts.clone() };
    let (project, seq, needs) = (p.project.clone(), p.seq.clone(), p.needs.clone());
    Plan { project, seq, opts, out: space("rec709"), peak: 100.0, items, needs, wishes: p.wishes.clone(), over: p.over.clone(), pair: None, ..*p }
}
fn sdr_layer(l: &Layer) -> Layer {
    let content = match &l.content {
        Content::Nested(p) => Content::Nested(Box::new(sdr(p, p.items.iter().map(sdr_item).collect()))),
        c => c.clone(),
    };
    Layer { content, echoes: l.echoes.iter().map(|(k, e)| (*k, Arc::new(sdr_layer(e)))).collect(), ..l.clone() }
}
fn sdr_item(i: &Item) -> Item {
    match i {
        Item::Layer(l) => Item::Layer(sdr_layer(l)),
        // (the picture that drives a wipe is read in its own code values, whatever the output)
        Item::Transition { tr, progress, a, b, matte, seed } => {
            Item::Transition { tr: tr.clone(), progress: *progress, a: a.as_ref().map(sdr_layer), b: b.as_ref().map(sdr_layer), matte: matte.clone(), seed: *seed }
        }
    }
}
impl Renderer {
    /// A layer with the first `upto` effects of its stack, of which one paints the tones of an SDR picture. None: none does, or nothing to show (yet).
    pub(crate) fn painted(&self, cmd: &mut Cmd, env: &Env, l: &Layer, upto: usize, info: &mut RenderInfo) -> Result<Option<Picture>> {
        let Some((i, a)) = last(env, l, upto) else { return Ok(None) };
        let plan = sdr(env.plan, vec![]);
        let small = Layer { clip: whole(&l.clip, i, a), ..sdr_layer(l) };
        let Some(pic) = self.processed(cmd, &Env { plan: &plan, below: None, ..*env }, &small, i + 1, info)? else { return Ok(None) };
        let before = |cmd: &mut Cmd, info: &mut RenderInfo| match self.processed(cmd, env, l, i, info)? {
            Some(p) => Ok(Some(self.show(cmd, env, Layer::unshown(env.plan, l), p, info)?.tex)),
            None => Ok(None),
        };
        self.painted_on(cmd, env, l, (i, a), upto, pic.tex, &before, info).map(Some)
    }
    /// What an adjustment layer with such an effect makes of what is below it. None: it has none.
    pub(crate) fn painted_below(&self, cmd: &mut Cmd, env: &Env, l: &Layer, below: &Tex, info: &mut RenderInfo) -> Result<Option<Tex>> {
        let Some((i, a)) = last(env, l, usize::MAX) else { return Ok(None) };
        let is = |x: &Option<Layer>| x.as_ref().is_some_and(|x| x.clip.id == l.clip.id);
        let here = env.plan.items.iter().position(|it| match it {
            Item::Layer(x) => x.clip.id == l.clip.id,
            Item::Transition { a, b, .. } => is(a) || is(b),
        });
        // the grade of the timeline has no layers below it but all of them
        let Some(here) = here.filter(|_| l.clip.id != 0) else { return Ok(None) };
        let items = env.plan.items[..here].iter().map(sdr_item).collect();
        let mut plan = sdr(env.plan, items);
        plan.seq = Arc::new(Sequence { grade: None, ..(*plan.seq).clone() });
        let tex = env.q.texture(below.width(), below.height(), fmt::RGBA16F);
        let mut sub = self.render(cmd, &plan, env.frames, &tex, env.q)?;
        info.complete &= sub.complete;
        info.passes += sub.passes;
        info.jit |= sub.jit;
        info.interpreted += sub.interpreted;
        info.warnings.append(&mut sub.warnings);
        info.undrawn.append(&mut sub.undrawn);
        let small = Layer { clip: whole(&l.clip, i, a), src_space: plan.out, ..l.clone() };
        let pic = self.stacked(cmd, &Env { plan: &plan, below: None, ..*env }, &small, Prepared::picture(&plan, tex), i + 1, info)?;
        let before = |cmd: &mut Cmd, info: &mut RenderInfo| {
            self.stacked(cmd, env, l, Prepared::picture(env.plan, below.clone()), i, info).map(|p| Some(p.tex))
        };
        self.painted_on(cmd, env, l, (i, a), usize::MAX, pic.tex, &before, info).map(|p| Some(p.tex))
    }
    /// The SDR picture `pic` that effect `i` has painted on the HDR output, in the part `a` over the picture `before` it, and the effects after it.
    #[allow(clippy::too_many_arguments)]
    fn painted_on(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        l: &Layer,
        (i, a): (usize, f32),
        upto: usize,
        pic: Tex,
        before: &dyn Fn(&mut Cmd, &mut RenderInfo) -> Result<Option<Tex>>,
        info: &mut RenderInfo,
    ) -> Result<Picture> {
        let node = space("rec709");
        let as_sdr = Stages { node, convert: false, out: OutStage::Convert };
        let rest = Layer { src_space: node, stages: Some(as_sdr), ..Layer::flat(env.plan) };
        let mut pic = self.show(cmd, env, rest, Picture { tex: pic, shown: false }, info)?;
        if a < 1.0
            && let Some(p) = before(cmd, info)?
        {
            let mut c = Ctx::new(cmd, env, l.local_t, env.plan.out);
            pic.tex = c.pass(&UTIL, "ut_mix").ins(&[&p, &pic.tex]).u(&[[a, 0.0, 0.0, 0.0]]).like(&p)?
        }
        for f in l.clip.fx.iter().take(upto).skip(i + 1).filter(|f| f.enabled) {
            match apply(self, cmd, env, l, f, &pic.tex, env.plan.out, None, None, info) {
                Ok(t) => pic.tex = t,
                Err(e) => info.warn("fx", format!("{}: {e:#}", f.kind)),
            }
        }
        Ok(pic)
    }
}
