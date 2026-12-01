//! What an automatic value comes to: the one place that the renderer, the commands and the panels ask, so that the number on the screen is the number
//! in use.
use crate::*;
use pn_media::Image;
use pn_model::found_light::{FoundLight, MEASURED};

/// Where an effect stands.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// In the stack of the clip.
    Effect(Id),
    /// In the grade of the clip.
    Node(Id),
}
/// An automatic value, in the units of its parameter, and what it was found from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Automatic {
    pub value: f32,
    /// Brightest light the clip holds, 1 = diffuse white. 1 for pictures of a display.
    pub headroom: f32,
    /// It is what was measured of the clip where the effect stands, not a share of what its kind of footage can hold.
    pub measured: bool,
    /// What was measured is of something that the clip does not show any more there.
    pub stale: bool,
}
/// What a measured effect is limited to: the threshold from the light of its clip.
pub(crate) fn found(f: &Effect) -> Option<f32> {
    f.light.filter(|_| MEASURED.contains(&f.kind.as_str())).map(|l| l.threshold())
}
/// The light that is "bright" in a picture that holds light up to `headroom`: what 1 is in a picture for a display.
pub fn white(headroom: f32) -> f32 {
    headroom.powf(0.73)
}
/// Space in which the effect at `at` of `l` works: the light of the scene up to the first effect that paints, then the finished picture.
fn space_of(plan: &Plan, l: &Layer, at: At) -> ColorSpace {
    let st = plan.stages(l);
    let At::Effect(id) = at else { return st.node };
    let whole = st.out == OutStage::None && (l.pipeline.look.is_empty() || l.media.is_none());
    let first = l.clip.fx.iter().position(|f| f.enabled && fx::paints(&f.kind)).unwrap_or(usize::MAX);
    let mine = l.clip.fx.iter().position(|f| f.id == id).unwrap_or(0);
    if whole || mine > first { plan.out } else { st.node }
}
/// The value of parameter `d` (of `schema`, not set) of the effect at `at` of a clip, at timeline time `t`. None: not automatic, or not a clip that
/// is shown.
pub fn automatic(p: &ProjectRef, seq: &SequenceRef, clip: Id, at: At, d: &ParamDef, t: Time) -> Option<Automatic> {
    if !d.auto {
        return None;
    }
    let c = seq.clip(clip)?;
    // the clip alone: tracks that are muted or soloed away show their effects too
    let one = Sequence {
        video: vec![Arc::new(Track { clips: vec![c.clone()], ..Default::default() })],
        subs: vec![],
        audio: vec![],
        ..(**seq).clone()
    };
    let one = Arc::new(one);
    let last = (c.end() - seq.rate.frame_dur()).max(c.start);
    let plan = Plan::build(p, &one, t.clamp(c.start, last), &RenderOpts::new(64, 36));
    let mut found = None;
    plan.visit(&mut |pl, l| {
        if l.clip.id == clip && found.is_none() {
            let f = match at {
                At::Effect(id) => Some(id),
                At::Node(_) => None,
            };
            found = Some(fx::headroom(pl, l, space_of(pl, l, at), fx::finished(l, f)))
        }
    });
    let headroom = found?;
    // the effect may count in numbers of a display, as in older files
    let scene = match at {
        At::Effect(id) => c.fx.iter().find(|f| f.id == id).map(|f| (f.kind.as_str(), &f.params)),
        At::Node(id) => c.grade.as_ref().and_then(|g| g.node(id)).map(|n| (n.fx.as_str(), &n.params)),
    }
    .and_then(|(k, set)| schemas::video_fx(k).map(|s| set.float(s, "scene_light", c.local_time(t)) > 0.5 || s.def("scene_light").is_none()))
    .unwrap_or(true);
    let headroom = if scene { headroom } else { 1.0 };
    let usual = d.def[0] * white(headroom);
    let f = match at {
        At::Effect(id) => c.fx.iter().find(|f| f.id == id),
        At::Node(_) => None,
    };
    let least = f.filter(|_| scene).and_then(self::found).filter(|l| *l < usual);
    let stale = least.is_some() && f.is_some_and(|f| f.light.is_some_and(|l| l.of != FoundLight::of(p, c, f.id)));
    Some(Automatic { value: least.unwrap_or(usual), headroom, measured: least.is_some(), stale })
}

/// The picture that the effect `f` of a clip sees at the moment of the plan (premultiplied codes), and their space. Nothing where the clip does not stand
/// alone (in a transition) or has no picture of its own (adjustment clips).
pub fn picture_before(q: &Queue, plan: &Plan, frames: &dyn Frames, clip: Id, f: Id) -> Result<Option<(Image, ColorSpace)>> {
    let of = |it: &Item| matches!(it, Item::Layer(l) if l.clip.id == clip && !matches!(l.content, Content::Adjustment));
    let Some(Item::Layer(l)) = plan.items.iter().find(|i| of(i)) else { return Ok(None) };
    let space = space_of(plan, l, At::Effect(f));
    let env = Env { plan, frames, q, below: None };
    let mut info = RenderInfo { complete: true, ..Default::default() };
    let mut cmd = q.cmd("light");
    let t = Renderer::global().layer_before(&mut cmd, &env, l, f, &mut info)?;
    cmd.commit().wait()?;
    let Some(t) = t.filter(|_| info.complete) else { return Ok(None) };
    Ok(Some((read_image(q, &t, "rec709")?, space)))
}
/// The light that the effect `f` of a clip sees: the brightest component of every point that is there, 1 = diffuse white.
pub fn light_before(q: &Queue, plan: &Plan, frames: &dyn Frames, clip: Id, f: Id) -> Result<Vec<f32>> {
    let Some((i, space)) = picture_before(q, plan, frames, clip, f)? else { return Ok(vec![]) };
    let light = |p: &[f32; 4]| p[..3].iter().map(|v| space.tf.decode((v / p[3]) as f64)).fold(0.0, f64::max) as f32;
    Ok(i.px.iter().filter(|p| p[3] > 0.5).map(light).filter(|v| v.is_finite()).collect())
}
/// How many moments of a clip are looked at.
pub const MOMENTS: i64 = 9;
/// The light of a clip where its effect `f` stands: the 99.5th percentile over moments of the whole clip. `frames`: the pictures that a plan needs.
pub fn measure(p: &ProjectRef, seq: &SequenceRef, clip: Id, f: Id, mut look: impl FnMut(&Plan) -> Result<Vec<f32>>) -> Result<Option<FoundLight>> {
    let Some(c) = seq.clip(clip) else { return Ok(None) };
    let n = seq.rate.to_frame_round(c.dur).max(1);
    let h = 180u32;
    let w = (h as f64 * seq.width.max(1) as f64 / seq.height.max(1) as f64).round().max(16.0) as u32;
    // the clip alone: what lies over it, and its transitions, are not its light
    let one = Arc::new(Sequence {
        video: vec![Arc::new(Track { clips: vec![Arc::new(Clip { head: None, tail: None, fade_in: Time::ZERO, fade_out: Time::ZERO, ..(**c).clone() })], ..Default::default() })],
        subs: vec![],
        audio: vec![],
        fx: vec![],
        grade: None,
        ..(**seq).clone()
    });
    let mut all: Vec<f32> = vec![];
    for k in 0..MOMENTS.min(n) {
        let at = c.start + seq.rate.from_frame((2 * k + 1) * n / (2 * MOMENTS.min(n)));
        let plan = Plan::build(p, &one, at, &RenderOpts { exact: true, only: Some(clip), ..RenderOpts::new(w, h) });
        all.extend(look(&plan)?)
    }
    if all.is_empty() {
        return Ok(None);
    }
    let i = ((all.len() - 1) as f64 * 0.995).round() as usize;
    let (_, v, _) = all.select_nth_unstable_by(i, f32::total_cmp);
    Ok(Some(FoundLight { light: v.clamp(0.0, 1e4), of: FoundLight::of(p, c, f) }))
}
