//! Pictures inside of a picture that are kept (`play-render-cache`): what a track, a clip, a clip up to one of its effects, or the grade of a clip up to one
//! of its nodes makes. What comes after it can be changed, and is drawn on the kept one. A part is a plan of its own, so it is found by everything it is
//! made of (`identity`) like a whole picture: what lies behind it, above it or beside it is not in its key, and nothing that has changed is ever found.
//!
//! Who keeps them is asked while a plan is built (`RenderOpts::parts`); a plan of nobody who keeps any is built as ever. Parts are in half floats as the pictures
//! between effects are, those of nodes in the 32 bits that nodes of a render have. The picture that effects of the light of a scene begin with is in half floats: a
//! last bit that is rounded otherwise there is many steps in the dark channel of a saturated colour of a wide space, and the rest of a grade that is drawn apart
//! rounds otherwise. So a node is kept where no such effect comes behind it, else the effect is. A clip whose nodes are kept is drawn in several passes: the picture can be
//! the last bit away from that of one pass. Parts are for who looks, never for renders.
use crate::compose::Renderer;
use crate::identity::Key;
use crate::layer::Prepared;
use crate::*;

/// What of a timeline is kept by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartOf {
    Track(Id),
    Clip(Id),
    /// A clip with its effects up to this one.
    Fx(Id),
    /// The picture of a node in the grade of a clip (clip, node).
    Node(Id, Id),
}
/// A picture that is kept.
pub trait Kept: Send + Sync + std::fmt::Debug {
    fn tex(&self, cmd: &mut Cmd, q: &Queue) -> Result<Tex>;
}
/// Who keeps parts.
pub trait Parts: Send + Sync + std::fmt::Debug {
    /// Asked for everything of every plan: cheap.
    fn wants(&self, of: PartOf) -> bool;
    /// None: it is not there (it is drawn as ever).
    fn find(&self, part: Part) -> Option<Arc<dyn Kept>>;
}
/// A part of a plan: what it is called, and how it is made.
#[derive(Clone, Debug)]
pub struct Part {
    pub of: PartOf,
    pub key: Key,
    /// No file it is made of has changed lately (`Identity::rested`).
    pub rested: bool,
    pub plan: Plan,
}
/// A kept picture as the content of a layer.
#[derive(Clone, Debug)]
pub struct Held {
    pub pic: Arc<dyn Kept>,
    pub key: Key,
    /// It is as it is seen; else in the light of the node space, before the output stage.
    pub shown: bool,
}
impl Part {
    /// What it is called now, with a look at every file, and whether they have rested (`Plan::identity_now`).
    pub fn now(&self) -> Option<(Key, bool)> {
        self.plan.identity_now().ok().map(|i| (named(self.of, i.key), i.rested))
    }
}
fn named(of: PartOf, k: Key) -> Key {
    let what = match of {
        PartOf::Track(_) | PartOf::Clip(_) => 1u64,
        PartOf::Fx(_) => 2,
        PartOf::Node(..) => 3,
    };
    let b = [what, k.0[0], k.0[1]].map(u64::to_le_bytes).concat();
    Key([hash64(&b, 0x7061_7274), hash64(&b, 0x7061_7273)])
}
/// After the effects of a stack its picture is as it is seen (`Renderer::stacked`).
fn shown_after(plan: &Plan, l: &Layer, fx: &[Effect]) -> bool {
    let whole = plan.stages(l).out == OutStage::None && (l.pipeline.look.is_empty() || l.media.is_none());
    let on: Vec<&Effect> = fx.iter().filter(|f| f.enabled).collect();
    whole || on.first().is_none_or(|f| fx::paints(&f.kind)) || on.iter().any(|f| fx::paints(&f.kind))
}
/// What is said where a node cannot be kept by itself.
pub const BEHIND: &str = "effects of the clip come behind it: what is drawn on its picture would not be what is drawn without it. Keep the effect, or the clip";
/// No effect works on the graded picture before it is made for a display.
fn exact_behind(plan: &Plan, l: &Layer) -> bool {
    let whole = plan.stages(l).out == OutStage::None && (l.pipeline.look.is_empty() || l.media.is_none());
    whole || l.clip.fx.iter().find(|f| f.enabled).is_none_or(|f| fx::paints(&f.kind))
}
impl Plan {
    /// Nodes of the grade of a clip can be kept by themselves (`BEHIND`).
    pub fn keeps_nodes(&self, clip: Id) -> bool {
        let seq = self.seq.clone();
        let Some((tr, c)) = seq.video.iter().find_map(|t| Some((t, t.clips.iter().find(|c| c.id == clip)?))) else { return false };
        let mut p = self.inside(c.start);
        p.layer_whole(tr, c, c.start, 0, None).is_none_or(|l| exact_behind(self, &l))
    }
    /// A picture inside of this one: what is on it is seen alone, on nothing.
    fn inside(&self, t: Time) -> Plan {
        let seq = Arc::new(Sequence { grade: None, fx: vec![], sizing: ParamSet::default(), ..(*self.seq).clone() });
        let mut p = Plan { seq, t, ends: None, items: vec![], texts: usize::MAX, needs: vec![], wishes: vec![], ..self.clone() };
        (p.opts.transparent, p.opts.parts) = (true, None);
        p
    }
    /// Something that works on what `tr` shows, or on the timeline, wants the picture of an SDR timeline: one that is kept as it is seen here is no help.
    fn seen_otherwise(&self, tr: &TrackRef, t: Time) -> bool {
        use crate::fx::paint::asks_for_sdr;
        if !crate::fx::paint::hdr_out(self) {
            return false;
        }
        let adjusts = |c: &ClipRef| c.kind == ClipKind::Adjustment && asks_for_sdr(self, &c.fx);
        // (those beside a cut lie in a transition of it)
        let near = |x: &TrackRef| x.at(t).map_or(0..0, |(i, _)| i.saturating_sub(1)..(i + 2).min(x.clips.len()));
        asks_for_sdr(self, &self.seq.fx) || asks_for_sdr(self, &tr.fx) || self.seq.video.iter().any(|x| x.clips[near(x)].iter().any(adjusts))
    }
    fn part(self, of: PartOf, by: &dyn Parts) -> Option<(Arc<dyn Kept>, Key)> {
        let id = self.identity().ok()?;
        let key = named(of, id.key);
        by.find(Part { of, key, rested: id.rested, plan: self }).map(|k| (k, key))
    }
    fn held(&self, of: &Layer, (pic, key): (Arc<dyn Kept>, Key), shown: bool) -> Layer {
        let rest = if shown { Stages { node: self.out, convert: false, out: OutStage::None } } else { Stages { convert: false, ..self.stages(of) } };
        let c = &of.clip;
        let clip = Clip { video: ParamSet::default(), fx: vec![], grade: None, stabilization: None, group: 0, input: Default::default(), ..Clip::clone(c) };
        Layer {
            clip: Arc::new(clip),
            content: Content::Kept(Held { pic, key, shown }),
            seq_t: of.seq_t,
            local_t: of.local_t,
            opacity: of.opacity,
            blend: of.blend,
            graded: of.graded,
            stages: Some(rest),
            media: of.media.clone().filter(|_| !shown),
            pipeline: if shown { ColorPipeline::default() } else { of.pipeline.clone() },
            src_space: if shown { self.out } else { of.src_space },
            notes: of.notes.clone(),
            ..Layer::flat(self)
        }
    }
    /// What a track shows, where that is kept.
    pub(crate) fn kept_track(&mut self, tr: &TrackRef, t: Time) -> Option<Layer> {
        let by = self.opts.parts.clone().filter(|b| b.wants(PartOf::Track(tr.id)))?;
        // (its own effects are in it)
        if self.seen_otherwise(&Arc::new(Track { fx: vec![], ..Track::clone(tr) }), t) {
            return None;
        }
        let mut p = self.inside(t);
        p.track(tr, t, 0);
        let [i] = &mut p.items[..] else { return None };
        // what changes the picture below it has none here
        let mut blend = 0;
        let mut take = |l: &mut Layer| {
            let alone = !matches!(l.content, Content::Adjustment) && !fx::needs_below(l) && l.blend < layer::STENCIL;
            blend = std::mem::take(&mut l.blend);
            alone
        };
        let alone = match i {
            Item::Layer(l) => take(l),
            Item::Transition { a, b, .. } => a.iter_mut().chain(b).all(take),
        };
        if !alone {
            return None;
        }
        let mut l = Layer::flat(self);
        l.blend = blend;
        let k = p.part(PartOf::Track(tr.id), &*by)?;
        Some(self.held(&l, k, true))
    }
    /// A clip of which something is kept.
    pub(crate) fn kept_layer(&mut self, tr: &TrackRef, c: &ClipRef, t: Time) -> Option<Layer> {
        let by = self.opts.parts.clone()?;
        let fxs: Vec<Id> = c.fx.iter().filter(|f| f.enabled && by.wants(PartOf::Fx(f.id))).map(|f| f.id).collect();
        let nodes: Vec<Id> = c.grade.iter().flat_map(|g| &g.nodes).filter(|n| n.enabled && by.wants(PartOf::Node(c.id, n.id))).map(|n| n.id).collect();
        let otherwise = self.seen_otherwise(tr, t);
        let whole = by.wants(PartOf::Clip(c.id)) && !otherwise;
        if !whole && fxs.is_empty() && nodes.is_empty() {
            return None;
        }
        let empty = self.inside(t);
        let mut p = empty.clone();
        let l = p.layer_whole(tr, c, t, 0, None)?;
        if matches!(l.content, Content::Adjustment | Content::Offline) || fx::needs_below(&l) || l.blend >= layer::STENCIL {
            return None;
        }
        // (how much of it is seen, and how it lies on what is below, is not in it)
        let alone = |x: Layer| {
            let mut clip = Clip::clone(&x.clip);
            ["opacity", "blend", "fade_curve"].iter().for_each(|k| clip.video.reset(k));
            Layer { opacity: 1.0, blend: 0, clip: Arc::new(clip), ..x }
        };
        let with = |x: Layer, needs: &Plan| Plan { items: vec![Item::Layer(alone(x))], ..needs.clone() };
        if whole && let Some(k) = with(l.clone(), &p).part(PartOf::Clip(c.id), &*by) {
            return Some(self.held(&l, k, true));
        }
        // the last one of its effects that is there: what comes before it is in it
        for f in fxs.into_iter().rev() {
            let Some(n) = l.clip.fx.iter().position(|x| x.id == f) else { continue };
            let (done, rest) = l.clip.fx.split_at(n + 1);
            let around = !fx::temporal_offsets(rest, l.local_t, self.seq.rate, &|k| Some(k as i64), false).is_empty();
            if around || !l.comps.is_empty() || rest.iter().any(|f| f.enabled && (f.comp != 0 || !f.masks.is_empty() || !fx::goes_by(f, l.local_t).is_empty() || fx::reach(f, l.local_t) != 0)) {
                continue;
            }
            // (its neighbours are looked at as far as this effect)
            let cut = |x: &Layer| Layer { clip: Arc::new(Clip { fx: x.clip.fx[..(n + 1).min(x.clip.fx.len())].to_vec(), ..Clip::clone(&x.clip) }), ..x.clone() };
            let part = Layer { echoes: l.echoes.iter().map(|(k, e)| (*k, Arc::new(cut(e)))).collect(), ..cut(&l) };
            let shown = shown_after(self, &l, done);
            if shown && (otherwise || crate::fx::paint::asks_for_sdr(self, rest)) {
                continue;
            }
            if let Some(k) = with(part, &p).part(PartOf::Fx(f), &*by) {
                let mut x = self.held(&l, k, shown);
                Arc::make_mut(&mut x.clip).fx = rest.to_vec();
                return Some(x);
            }
        }
        // the picture of a node: the rest of the grade goes on from there
        let g = l.grade.clone()?;
        let order: Vec<Id> = grade::topo(&g).iter().map(|n| n.id).collect();
        let mut nodes: Vec<Id> = nodes.into_iter().filter(|n| order.contains(n) && exact_behind(self, &l)).collect();
        nodes.sort_by_key(|n| std::cmp::Reverse(order.iter().position(|x| x == n)));
        for n in nodes {
            let part = Layer { clip: Arc::new(Clip { fx: vec![], ..Clip::clone(&l.clip) }), grade: Some(Arc::new(up_to(&g, n))), echoes: vec![], comps: vec![], ..l.clone() };
            if let Some((pic, key)) = with(part, &p).part(PartOf::Node(c.id, n), &*by) {
                let mut x = self.layer_whole(tr, c, t, 0, None)?;
                x.kept_node = Some((n, Held { pic, key, shown: false }));
                return Some(x);
            }
        }
        None
    }
}
/// The part of a grade that leads to a node, with that as its output.
fn up_to(g: &Grade, n: Id) -> Grade {
    let (mut seen, mut todo) = (HashSet::new(), vec![n]);
    while let Some(i) = todo.pop() {
        if i != 0 && seen.insert(i) {
            todo.extend(g.node(i).iter().flat_map(|n| n.inputs.iter().copied().chain([n.key_in])))
        }
    }
    Grade { nodes: g.nodes.iter().filter(|x| seen.contains(&x.id)).cloned().collect(), output: n, ..g.clone() }
}
impl Renderer {
    /// Draws a part, in the size of its plan: in half floats, a node in floats.
    pub fn part(&self, cmd: &mut Cmd, part: &Part, frames: &dyn Frames, q: &Queue) -> Result<(Tex, RenderInfo)> {
        let plan = &part.plan;
        if matches!(part.of, PartOf::Track(_) | PartOf::Clip(_)) {
            let tex = q.texture(plan.opts.w, plan.opts.h, fmt::RGBA16F);
            let info = self.render(cmd, plan, frames, &tex, q)?;
            return Ok((tex, info));
        }
        let [Item::Layer(l)] = &plan.items[..] else { bail!("a part of one layer") };
        let env = Env { plan, frames, q, below: None };
        let mut info = RenderInfo { complete: true, layers: 1, ..Default::default() };
        let pic = match part.of {
            PartOf::Node(_, n) => self.node_picture(cmd, &env, l, n, &mut info)?,
            _ => self.processed(cmd, &env, l, usize::MAX, &mut info)?.map(|p| p.tex),
        };
        for n in &plan.needs {
            let f = frames.frame(n);
            if f.as_ref().is_none_or(|f| f.concealed) {
                info.lacks.push(Lack { clip: n.clip, media: n.media, t: n.t, concealed: f.as_ref().map(|f| f.index) })
            }
            if let Some(f) = f {
                cmd.keep(f)
            }
        }
        Ok((pic.context("there is nothing to see")?, info))
    }
    /// A kept picture as what a layer shows.
    pub(crate) fn held(&self, cmd: &mut Cmd, plan: &Plan, h: &Held, q: &Queue) -> Result<Prepared> {
        let t = h.pic.tex(cmd, q)?;
        ensure!((t.width(), t.height()) == (plan.opts.w, plan.opts.h), "a kept part of another size");
        Ok(Prepared::picture(plan, t))
    }
}
