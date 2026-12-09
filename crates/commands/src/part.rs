//! Parts of a picture: what reaches a node, what it makes, its key. Rendered by the engine itself from a project whose graph ends early, so a
//! part can never disagree with the picture. Used by the desk (histograms, eyedropper, thumbnails) and by automatic balance.
use pn_base::*;
use pn_color::{ColorSpace, Gamut, Mat3, space};
use pn_engine::Engine;
use pn_model::*;
use pn_render::{Item, Plan, Quality, RenderOpts};
use std::sync::Arc;

// ------------------------------------------------------------------ graphs that end early
/// The graph up to the input of `node`. A neutral node stands at the end when that is the source, so that the source is in node space.
pub fn graph_input(g: &Grade, node: Id) -> Grade {
    // (of a compound node or a layer what comes out of its graph; inside them 0 is what goes in)
    let node = pn_model::edit::compound::comes_out(g, node);
    let mut g = pn_model::edit::compound::flat(g).into_owned();
    let input = g.node(node).and_then(|n| n.inputs.first().copied()).unwrap_or(0);
    if input != 0 {
        g.output = input;
    } else {
        let id = g.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        g.nodes.push(Node { id, ..Default::default() });
        g.output = id;
    }
    g
}
/// The graph up to the curves of `node`: its primaries without what comes after them.
pub fn graph_curve(g: &Grade, node: Id) -> Grade {
    let node = pn_model::edit::compound::comes_out(g, node);
    let mut g = pn_model::edit::compound::flat(g).into_owned();
    g.output = node;
    if let Some(n) = g.node_mut(node) {
        n.enabled = true;
        n.curves = Curves::default();
        n.shapes.clear();
        n.warp.clear();
        n.windows.clear();
        n.lut.clear();
        n.key_in = 0;
        for id in ["saturation", "color_boost", "hue", "soft_low", "soft_high", "qual_on", "key_gain", "key_offset", "key_invert", "key_blur", "mix", "matte", "curve_shape"] {
            n.params.reset(id)
        }
    }
    g
}
/// The graph up to the output of `node`.
pub fn graph_output(g: &Grade, node: Id) -> Grade {
    pn_model::edit::compound::ending(g, node)
}
/// The key of `node` as a picture: black where it has no effect, white where it has all of it.
pub fn graph_key(g: &Grade, node: Id) -> Grade {
    let node = pn_model::edit::compound::comes_out(g, node);
    let mut g = pn_model::edit::compound::flat(g).into_owned();
    let id = g.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
    let s = schemas::node();
    let mut black = Node { id, ..Default::default() };
    let _ = black.params.set(s, "gain", [0.0, 0.0, 0.0, 1.0], None);
    let mut white = Node { id: id + 1, inputs: vec![id], key_in: node, ..Default::default() };
    let _ = white.params.set(s, "offset", [1.0, 1.0, 1.0, 0.0], None);
    if let Some(n) = g.node_mut(node) {
        n.enabled = true;
        n.params.reset("mix");
    }
    g.nodes.extend([black, white]);
    g.output = id + 1;
    g
}

/// A project that renders part of a graph of one owner.
#[derive(Clone)]
pub struct Part {
    pub project: ProjectRef,
    pub seq: SequenceRef,
    pub t: Time,
    /// Only this clip is rendered.
    pub only: Option<Id>,
    pub space: ColorSpace,
    /// Linear light of the space to linear Rec.709.
    pub to_key: Mat3,
    /// It is a picture that was made for a display, not light.
    pub made: bool,
}
fn space_id(sp: ColorSpace) -> Option<&'static str> {
    pn_color::space_def(sp).map(|d| d.id)
}
/// Replaces a graph and shows it alone. `values`: the result stays in node space (no display rendering).
pub fn part(p: &ProjectRef, seq: &SequenceRef, owner: Id, t: Time, node: Id, values: bool, f: impl Fn(&Grade) -> Grade) -> Option<Part> {
    let mut q = Project::clone(p);
    let mut out = Part { project: p.clone(), seq: seq.clone(), t, only: None, space: space(&p.color_of(seq).output), to_key: Mat3::ID, made: true };
    if owner == seq.id {
        let s = q.seq_mut(owner).ok()?;
        s.grade = Some(Arc::new(f(&s.grade.clone().unwrap_or_default())));
    } else if let Some(c) = seq.clip(owner) {
        let (below, nested) = (c.kind == ClipKind::Adjustment, c.is_nested());
        let pre = p.groups.iter().find(|g| g.id == c.group && c.group != 0).and_then(|g| g.pre.clone());
        out.only = (!below).then_some(owner);
        {
            let s = q.seq_mut(seq.id).ok()?;
            if below {
                // everything above the adjustment clip is hidden
                let i = s.video.iter().position(|t| t.index_of(owner).is_some())?;
                for tr in &mut s.video[i + 1..] {
                    Arc::make_mut(tr).muted = true;
                }
            }
            let c = s.clip_mut(owner)?;
            c.enabled = true;
            c.fx.clear();
            (c.head, c.tail) = (None, None);
            c.set_fade_in(Time::ZERO);
            c.set_fade_out(Time::ZERO);
            c.video.reset("opacity");
            c.video.reset("blend");
            let own = f(&c.grade.clone().unwrap_or_default());
            // what its group does before is part of what reaches its nodes; what it does after is not in this part
            c.group = 0;
            c.grade = Some(Arc::new(match &pre {
                Some(g) => pn_model::edit::chain(g, &own),
                None => own,
            }));
        }
        // the space its nodes work in, from the plan such a picture is made with
        let graded = Arc::new(q.clone());
        let plan = Plan::build(&graded, graded.seq(seq.id)?, t, &RenderOpts { only: out.only, ..RenderOpts::new(64, 36) });
        let layer = plan.items.iter().rev().find_map(|i| match i {
            Item::Layer(l) if l.clip.id == owner => Some(l),
            _ => None,
        });
        out.space = plan.stages(layer?).node;
        out.made = layer.is_some_and(|l| plan.made(l));
        if values && !below && !nested {
            let id = space_id(out.space)?;
            (q.color.working, q.color.output, q.color.drt) = (id.into(), id.into(), "none".into());
            {
                let s = q.seq_mut(seq.id).ok()?;
                s.output.clear();
                s.peak_nits = None;
            }
            q.color.defaults.look.clear();
            q.camera_rules.iter_mut().for_each(|r| r.pipeline.look.clear());
            if let Some(m) = q.media.get_mut(&c.media) {
                if !m.pipeline.look.is_empty() {
                    Arc::make_mut(m).pipeline.look.clear();
                }
            }
            if let Some(g) = q.seq_mut(seq.id).ok()?.clip_mut(owner)?.grade.as_mut() {
                Arc::make_mut(g).pipeline = ColorPipeline { mode: PipelineMode::Managed, ..Default::default() };
            }
        }
    } else {
        let g = q.groups.iter_mut().find(|g| g.id == owner)?;
        let after = g.post.as_ref().is_some_and(|x| x.node(node).is_some());
        let slot = if after { &mut g.post } else { &mut g.pre };
        *slot = Some(Arc::new(f(&slot.clone().unwrap_or_default())));
    }
    out.to_key = out.space.gamut.to(Gamut::Rec709);
    let q = Arc::new(q);
    out.seq = q.seq(seq.id)?.clone();
    out.project = q;
    Some(out)
}
thread_local! {
    static ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What is looked at once in `together`, until all of it is done.
    static LATER: std::cell::RefCell<Option<Vec<pn_render::Need>>> = const { std::cell::RefCell::new(None) };
}
/// What is looked at in there is looked at once: the pictures of a thousand photos would drive those out of the memory that somebody is looking at.
pub(crate) fn once<R>(f: impl FnOnce() -> R) -> R {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            ONCE.set(self.0)
        }
    }
    let _back = Back(ONCE.replace(true));
    f()
}
/// The same for what is looked at several times in there: it stays until all of it is done.
pub(crate) fn together<R>(e: &Engine, f: impl FnOnce() -> R) -> R {
    if !ONCE.get() {
        return f();
    }
    struct Back<'a>(&'a Engine, Option<Vec<pn_render::Need>>);
    impl Drop for Back<'_> {
        fn drop(&mut self) {
            let had = LATER.replace(self.1.take()).unwrap_or_default();
            had.iter().for_each(|n| self.0.frames.forget(n))
        }
    }
    let _back = Back(e, LATER.replace(Some(vec![])));
    f()
}
impl Part {
    pub fn opts(&self, w: u32, h: u32) -> RenderOpts {
        RenderOpts { only: self.only, hide_subtitles: true, quality: Quality::Normal, ..RenderOpts::new(w, h) }
    }
    /// Pixels of the result (blocking; background threads only).
    pub fn pixels(&self, e: &Engine, w: u32, h: u32) -> Result<Vec<[f32; 3]>> {
        let p = self.looked_at(e, w, h, |plan| e.picture(plan))?;
        p.whole()?;
        Ok(p.image.px.iter().map(|p| [p[0], p[1], p[2]]).collect())
    }
    /// The same for who needs some rows at a time: the number of the first one, and their pixels.
    pub fn rows(&self, e: &Engine, w: u32, h: u32, take: &mut dyn FnMut(usize, &[[f32; 4]])) -> Result<()> {
        let (info, lacks) = self.looked_at(e, w, h, |plan| e.picture_rows(plan, pn_gpu::fmt::RGBA16F, [0, 0, w, h], take))?;
        ensure!(lacks.is_empty(), "{}", lacks[0].text);
        pn_engine::drawn(&info)
    }
    fn looked_at<R>(&self, e: &Engine, w: u32, h: u32, f: impl FnOnce(&Plan) -> Result<R>) -> Result<R> {
        let plan = Plan::build(&self.project, &self.seq, self.seq.rate.snap_down(self.t), &self.opts(w, h));
        let new: Vec<_> = plan.needs.iter().filter(|n| ONCE.get() && !e.frames.at_hand(n)).cloned().collect();
        let r = f(&plan);
        match LATER.with_borrow_mut(|l| l.as_mut().map(|l| l.extend(new.iter().cloned()))) {
            Some(()) => {}
            None => new.iter().for_each(|n| e.frames.forget(n)),
        }
        r
    }
}
/// Largest even size of the timeline's shape inside `w`×`h`.
pub fn fit(seq: &Sequence, w: u32, h: u32) -> (u32, u32) {
    let k = (w as f64 / seq.width.max(1) as f64).min(h as f64 / seq.height.max(1) as f64);
    (((seq.width as f64 * k / 2.0).round() as u32 * 2).max(2), ((seq.height as f64 * k / 2.0).round() as u32 * 2).max(2))
}
