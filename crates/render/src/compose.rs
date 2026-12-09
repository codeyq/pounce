//! The renderer: prepares what layers need, then composites them in as few passes as possible.
use crate::layer::*;
use crate::*;

pub struct Renderer {
    base: Lib,
    ext: OnceLock<Lib>,
    pub(crate) jit: Arc<crate::jit::Jit>,
}
/// `ext`: with the extended op set and the compute stages of multi-pass grades.
/// Bounds of filters that ring, shared by the layer shader and the effects.
pub(crate) const BOUND: &str = include_str!("shaders/bound.metal");
pub(crate) fn layer_source(program: Option<&str>, ext: bool) -> String {
    let body = include_str!("shaders/layer.metal").replace("//@@XFORM@@", include_str!("shaders/xform.metal")).replace("//@@OCIO@@", include_str!("shaders/ocio.metal"));
    let body = body.replace("//@@GRADE@@", program.unwrap_or(""));
    format!("{}{}\n{BOUND}\n{body}", if ext { "#define EXT_OPS 1\n" } else { "" }, pn_color::MSL)
}
/// When two neighbouring frames are shown, by themselves.
struct Decoded<'a>(&'a FrameRef, &'a FrameRef);
impl FrameTimes for Decoded<'_> {
    fn count(&self) -> i64 {
        i64::MAX
    }
    fn at(&self, _: Time) -> i64 {
        self.0.index
    }
    fn start(&self, frame: i64) -> Time {
        match frame {
            i if i == self.0.index => self.0.pts,
            i if i == self.1.index => self.1.pts,
            _ => self.0.pts + self.0.dur,
        }
    }
}
/// A layer alone, in its node space or (`shown`) in the output space.
pub(crate) struct Picture {
    pub tex: Tex,
    pub shown: bool,
}
/// How two pictures are mixed.
#[derive(Copy, Clone)]
struct How<'a> {
    tr: &'a Transition,
    progress: f32,
    matte: Option<&'a Tex>,
    seed: Id,
    /// It is a composition.
    comp: Option<&'a crate::comp::CompPlan>,
}
#[allow(clippy::large_enum_variant)] // one lives at a time
enum Draw<'a> {
    Layer(&'a Layer, Prepared, Program),
    /// A picture of the whole frame; `rest` says what is left to do with it.
    Tex {
        tex: Tex,
        rest: Layer,
        opacity: f32,
        blend: u32,
    },
    /// Adjustment layer that needs a copy of what is below.
    Snapshot(&'a Layer),
}

impl Renderer {
    pub fn global() -> &'static Renderer {
        static R: OnceLock<Renderer> = OnceLock::new();
        R.get_or_init(|| Renderer::new().expect("renderer"))
    }
    pub fn new() -> Result<Renderer> {
        Ok(Renderer { base: gpu().compile("layer", &layer_source(None, false))?, ext: OnceLock::new(), jit: Arc::default() })
    }
    pub(crate) fn lib(&self) -> &Lib {
        &self.base
    }
    pub(crate) fn ext_lib(&self) -> Result<Lib> {
        if let Some(l) = self.ext.get() {
            return Ok(l.clone());
        }
        let l = gpu().compile("layer.ext", &layer_source(None, true))?;
        Ok(self.ext.get_or_init(|| l).clone())
    }
    /// Render into `target` (RGBA16F/RGBA32F/BGR10A2, display-encoded output space, premultiplied). Target is cleared first.
    pub fn render(&self, cmd: &mut Cmd, plan: &Plan, frames: &dyn Frames, target: &Tex, q: &Queue) -> Result<RenderInfo> {
        let _p = perf::scope("render.encode");
        if let Some(two) = &plan.pair {
            return crate::eyes::render(self, cmd, plan, two, frames, target, q);
        }
        // (a legal range that reaches beyond black and white is in the codes that are written)
        target.set_beyond(plan.reaches_beyond());
        let env = Env { plan, frames, q, below: None };
        let mut info = RenderInfo { complete: true, ..Default::default() };
        let timeline = of_timeline(plan);
        let staged = timeline.as_ref().is_some_and(|l| self.staged(plan, l));
        // a run of draws shares one pass; adjustment layers that look at their surroundings cut it
        let mut clear = Some(if plan.opts.transparent { [0.0; 4] } else { [0.0, 0.0, 0.0, 1.0] });
        let mut run: Vec<LayerDraw> = vec![];
        let sized = sizing::output_of(&plan.seq, plan.t).filter(|_| plan.opts.only.is_none() || plan.opts.key.is_some());
        // the subtitles on a picture that is sized, when the timeline has a grade: they have it too
        let mut texts: Option<Tex> = None;
        for (i, it) in plan.items.iter().enumerate() {
            if let (Some(o), true) = (&sized, i == plan.texts) {
                self.finish(cmd, &env, timeline.as_ref().filter(|_| !staged), &mut run, target, &mut clear, &mut info)?;
                if let Some(l) = timeline.as_ref().filter(|_| staged) {
                    self.adjust(cmd, &env, l, target, &mut info)?
                }
                self.sized(cmd, &env, o, target, &mut info)?;
                if timeline.is_some() {
                    texts = Some(q.drawn(target.width(), target.height(), fmt::RGBA16F));
                    clear = Some([0.0; 4]);
                }
            }
            let whole = target;
            let target = texts.as_ref().unwrap_or(whole);
            // layers that mix in their background get a copy of what has been composited so far
            let mut below = None;
            let wanted = match it {
                Item::Layer(l) => fx::needs_below(l),
                Item::Transition { a, b, .. } => a.iter().chain(b).any(fx::needs_below),
            };
            if wanted && run.is_empty()
                && let Some(c) = clear
            {
                // (nothing is there yet)
                below = Some(fx::plain(c))
            } else if wanted {
                flush(cmd, &mut run, target, &mut clear, &mut info);
                let t = q.drawn(target.width(), target.height(), target.format());
                cmd.copy(target, &t);
                below = Some(t);
            }
            let env = Env { below: below.as_ref(), ..env };
            // all that the frame shows: no picture of its own then that is drawn into the frame
            let alone = plan.items.len() == 1 && timeline.is_none() && sized.is_none() && target.format() == fmt::RGBA16F && target.writable();
            let alone = alone && (target.width(), target.height()) == (plan.opts.w, plan.opts.h);
            let frame = alone.then(|| (target.clone(), !plan.opts.transparent));
            let d = match it {
                Item::Layer(l) => self.draw(cmd, &env, l, frame, &mut info)?,
                Item::Transition { tr, progress, a, b, matte, seed } => {
                    let matte = match matte {
                        Some(l) => self.layer_alone(cmd, &env, l, &mut info)?,
                        None => None,
                    };
                    let comp = [b, a].into_iter().flatten().flat_map(|l| &l.comps).find(|c| c.0 == 0).map(|c| &*c.1);
                    let how = How { tr, progress: *progress, matte: matte.as_ref(), seed: *seed, comp };
                    if a.iter().chain(b).any(|l| matches!(l.content, Content::Adjustment)) {
                        flush(cmd, &mut run, target, &mut clear, &mut info);
                        self.adjustment_transition(cmd, &env, how, [a, b], target, &mut info)?;
                        continue;
                    }
                    Some(self.transition(cmd, &env, how, [a, b], frame, &mut info)?)
                }
            };
            match d {
                None => {}
                // it has been drawn
                Some(Draw::Tex { tex, .. }) if tex.ptr_eq(target) => clear = None,
                Some(Draw::Snapshot(l)) => {
                    flush(cmd, &mut run, target, &mut clear, &mut info);
                    self.adjust(cmd, &env, l, target, &mut info)?;
                }
                Some(d) => run.extend(self.encoded(plan, d, plan.frame_of(target), target.format(), &mut info)?),
            }
        }
        if let Some(t) = &texts {
            // their picture with the grade of the timeline, on the one that has it
            flush(cmd, &mut run, t, &mut clear, &mut info);
            if let Some(l) = &timeline {
                let p = Prepared::picture(plan, t.clone());
                let program = self.program(cmd, &env, l, &p, &mut info)?;
                let d = self.layer_draw(plan, l, &p, program, target, (1.0, 0), &mut info)?;
                cmd.render("subtitles", &[Target::keep(target)], |e| d.iter().for_each(|d| d.encode(e)));
                info.passes += 1;
            }
        } else if sized.is_some() && plan.texts < plan.items.len() {
            // subtitles alone were left
            flush(cmd, &mut run, target, &mut clear, &mut info);
        } else {
            self.finish(cmd, &env, timeline.as_ref().filter(|_| !staged), &mut run, target, &mut clear, &mut info)?;
            if let Some(l) = timeline.as_ref().filter(|_| staged) {
                self.adjust(cmd, &env, l, target, &mut info)?
            }
            if let Some(o) = &sized {
                self.sized(cmd, &env, o, target, &mut info)?
            }
        }
        if plan.ends.is_some() {
            ends::draw(cmd, plan, target)?;
            info.passes += 1
        }
        if let Some(w) = plan.window {
            crate::eyes::window(cmd, plan, target, q, w)?;
            info.passes += 1
        }
        told(cmd, plan, frames, &mut info);
        Ok(info)
    }
    /// All but the last pass of a frame, where that is one pass that begins with an empty frame, and nothing looks at what it draws: it is drawn some rows at a time then as well
    /// as whole (`LastPass`). None: it takes the whole frame, and nothing was drawn.
    pub(crate) fn before_last(&self, cmd: &mut Cmd, plan: &Plan, frames: &dyn Frames, format: Fmt, q: &Queue) -> Result<Option<(LastPass, RenderInfo)>> {
        let o = &plan.opts;
        let one = plan.pair.is_none() && plan.window.is_none() && plan.ends.is_none() && o.cut.is_none() && of_timeline(plan).is_none() && sizing::output_of(&plan.seq, plan.t).is_none();
        let plain = |i: &Item| matches!(i, Item::Layer(l) if !matches!(l.content, Content::Adjustment) && !fx::needs_below(l));
        if !one || !plan.items.iter().all(plain) {
            return Ok(None);
        }
        let _p = perf::scope("render.encode");
        let env = Env { plan, frames, q, below: None };
        let mut info = RenderInfo { complete: true, ..Default::default() };
        let mut draws = vec![];
        for it in &plan.items {
            let Item::Layer(l) = it else { continue };
            if let Some(d) = self.draw(cmd, &env, l, None, &mut info)? {
                draws.extend(self.encoded(plan, d, (o.w, o.h), format, &mut info)?)
            }
        }
        told(cmd, plan, frames, &mut info);
        info.passes += 1;
        Ok(Some((LastPass { draws, clear: if o.transparent { [0.0; 4] } else { [0.0, 0.0, 0.0, 1.0] } }, info)))
    }
    /// What has accumulated, with the grade of the timeline where that is one draw more.
    #[allow(clippy::too_many_arguments)]
    fn finish(&self, cmd: &mut Cmd, env: &Env, grade: Option<&Layer>, run: &mut Vec<LayerDraw>, target: &Tex, clear: &mut Option<[f64; 4]>, info: &mut RenderInfo) -> Result<()> {
        if let Some(l) = grade {
            let (plan, dst) = (env.plan, Prepared::dst(env.plan));
            let mut c = self.compile(plan, l, info);
            self.mattes(cmd, env, l, &dst, &mut c, info)?;
            run.extend(self.layer_draw(plan, l, &dst, Program::Fused(c), target, (1.0, 0), info)?)
        }
        flush(cmd, run, target, clear, info);
        Ok(())
    }
    /// A finished picture with the transform of a clip, alone in the frame.
    fn placed(&self, cmd: &mut Cmd, env: &Env, moved: &Clip, pic: &Tex, target: &Tex, info: &mut RenderInfo) -> Result<()> {
        let plan = env.plan;
        let l = Layer { clip: Arc::new(moved.clone()), ..Layer::flat(plan) };
        let p = self.resampled(cmd, env, &l, Prepared::picture(plan, pic.clone()), info)?;
        let d = self.layer_draw(plan, &l, &p, Program::none(), target, (1.0, 0), info)?;
        let empty = if plan.opts.transparent { [0.0; 4] } else { [0.0, 0.0, 0.0, 1.0] };
        cmd.render("output sizing", &[Target::clear(target, empty)], |e| d.iter().for_each(|d| d.encode(e)));
        info.passes += 1;
        Ok(())
    }
    /// The same without a timeline around it.
    pub(crate) fn place(&self, cmd: &mut Cmd, plan: &Plan, clip: &Clip, pic: &Tex, target: &Tex, q: &Queue) -> Result<()> {
        let none = |_: &Need| None;
        let env = Env { plan, frames: &none, q, below: None };
        self.placed(cmd, &env, clip, pic, target, &mut RenderInfo { complete: true, ..Default::default() })
    }
    /// The output sizing of the timeline: the finished picture where it is moved to, and what of the frame is blank.
    fn sized(&self, cmd: &mut Cmd, env: &Env, o: &sizing::Output, target: &Tex, info: &mut RenderInfo) -> Result<()> {
        let plan = env.plan;
        let (w, h) = (target.width(), target.height());
        if o.moves {
            let tmp = env.q.drawn(w, h, target.format());
            cmd.copy(target, &tmp);
            self.placed(cmd, env, &o.clip, &tmp, target, info)?;
        }
        // black, also where there would be nothing
        let (fw, fh) = (plan.seq.width.max(1) as f32, plan.seq.height.max(1) as f32);
        let [l, r, t, b] = o.blank;
        let bars = [(0.0, 0.0, l, fh), (fw - r, 0.0, r, fh), (0.0, 0.0, fw, t), (0.0, fh - b, fw, b)];
        let mut draws = vec![];
        for (x, y, bw, bh) in bars.into_iter().filter(|b| b.2 > 0.0 && b.3 > 0.0) {
            let mut c = Clip::default();
            let s = schemas::clip_video();
            c.video.set_f(s, "fit", 3.0)?;
            c.video.set(s, "position", [x + bw * 0.5 - fw * 0.5, y + bh * 0.5 - fh * 0.5, 0.0, 0.0], None)?;
            let l = Layer { clip: Arc::new(c), ..Layer::flat(plan) };
            let black = Prepared::rgba(fx::plain([0.0, 0.0, 0.0, 1.0]), true, true, bw as f64, bh as f64);
            draws.extend(self.layer_draw(plan, &l, &black, Program::none(), target, (1.0, 0), info)?)
        }
        if !draws.is_empty() {
            cmd.render("blanking", &[Target::keep(target)], |e| draws.iter().for_each(|d| d.encode(e)));
            info.passes += 1;
        }
        Ok(())
    }
    /// Runs the passes a layer needs before compositing.
    /// `frame`: what the layer is drawn into and whether that is opaque, when there is nothing else in it. The picture is that texture then, where the
    /// last pass could write into it.
    fn draw<'a>(&self, cmd: &mut Cmd, env: &Env, l: &'a Layer, frame: Option<(Tex, bool)>, info: &mut RenderInfo) -> Result<Option<Draw<'a>>> {
        let fx = l.clip.fx.iter().any(|f| f.enabled);
        let moves = |l: &Layer| layer::elsewhere(env.plan, l, env.plan.opts.w, env.plan.opts.h);
        if matches!(l.content, Content::Adjustment) && (fx || self.staged(env.plan, l) || moves(l)) {
            return Ok(Some(Draw::Snapshot(l)));
        }
        if fx {
            let frame = frame.filter(|_| l.opacity == 1.0 && l.blend == 0);
            let Some(pic) = self.processed_into(cmd, env, l, usize::MAX, frame, info)? else { return Ok(None) };
            let rest = if pic.shown { Layer::flat(env.plan) } else { Layer::unshown(env.plan, l) };
            return Ok(Some(Draw::Tex { tex: pic.tex, rest, opacity: l.opacity, blend: l.blend }));
        }
        let Some(p) = self.prepare(cmd, env, l, info)? else { return Ok(None) };
        let program = self.program(cmd, env, l, &p, info)?;
        Ok(Some(Draw::Layer(l, p, program)))
    }
    /// What goes into the compositing pass. None: nothing (visible).
    fn encoded(&self, plan: &Plan, d: Draw, size: (u32, u32), format: Fmt, info: &mut RenderInfo) -> Result<Option<LayerDraw>> {
        match d {
            Draw::Layer(l, p, program) => self.layer_draw_in(plan, l, &p, program, size, format, (l.opacity, l.blend), info),
            Draw::Tex { tex, rest, opacity, blend } => {
                self.layer_draw_in(plan, &rest, &Prepared::picture(plan, tex), Program::none(), size, format, (opacity, blend), info)
            }
            Draw::Snapshot(_) => Ok(None),
        }
    }
    fn transition<'a>(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        how: How,
        sides: [&Option<Layer>; 2],
        frame: Option<(Tex, bool)>,
        info: &mut RenderInfo,
    ) -> Result<Draw<'a>> {
        let mut pics = [None, None];
        for (l, t) in sides.into_iter().zip(&mut pics) {
            let Some(l) = l else { continue };
            if let Some(x) = self.layer_alone(cmd, env, l, info)? {
                *t = Some(fx::with_opacity(&mut fx::Ctx::new(cmd, env, env.plan.t, env.plan.out), &x, l.opacity)?)
            }
        }
        let blend = sides[1].as_ref().or(sides[0].as_ref()).map_or(0, |l| l.blend);
        self.mixed(cmd, env, how, &pics, frame.filter(|_| blend == 0), info).map(|tex| Draw::Tex {
            tex,
            rest: Layer::flat(env.plan),
            opacity: 1.0,
            blend,
        })
    }
    fn mixed(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        How { tr, progress, matte, seed, comp }: How,
        pics: &[Option<Tex>; 2],
        frame: Option<(Tex, bool)>,
        info: &mut RenderInfo,
    ) -> Result<Tex> {
        info.passes += 1;
        // (its ends are its pictures, as of every transition)
        if let Some(g) = comp.filter(|_| progress > 0.0 && progress < 1.0) {
            return self.comp_of(cmd, env, g, &Layer::flat(env.plan), [pics[0].as_ref(), pics[1].as_ref()], info);
        }
        let was = cmd.overlap(true);
        let out = fx::transition(cmd, env, tr, progress, fx::Sides { a: pics[0].as_ref(), b: pics[1].as_ref(), matte, seed }, frame, info);
        cmd.overlap(was);
        out
    }
    /// A transition from or to an adjustment clip. What such a clip shows is the picture below it, so each side is all there is so far with that
    /// side's clip on it (or nothing but what is below), and the result replaces the picture.
    fn adjustment_transition(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        how: How,
        sides: [&Option<Layer>; 2],
        target: &Tex,
        info: &mut RenderInfo,
    ) -> Result<()> {
        let (plan, flat) = (env.plan, Layer::flat(env.plan));
        let below = env.q.drawn(target.width(), target.height(), target.format());
        cmd.copy(target, &below);
        let mut pics = [None, None];
        for (l, pic) in sides.into_iter().zip(&mut pics) {
            let t = env.q.drawn(target.width(), target.height(), fmt::RGBA16F);
            let base = self.layer_draw(plan, &flat, &Prepared::picture(plan, below.clone()), Program::none(), &t, (1.0, 0), info)?;
            cmd.render("transition side", &[Target::clear(&t, [0.0; 4])], |e| base.iter().for_each(|d| d.encode(e)));
            info.passes += 1;
            if let Some(l) = l {
                match self.draw(cmd, &Env { below: Some(&below), ..*env }, l, None, info)? {
                    None => {}
                    Some(Draw::Snapshot(l)) => self.adjust(cmd, env, l, &t, info)?,
                    Some(d) => {
                        let d = self.encoded(plan, d, plan.frame_of(&t), t.format(), info)?;
                        cmd.render("transition side", &[Target::keep(&t)], |e| d.iter().for_each(|d| d.encode(e)));
                        info.passes += 1
                    }
                }
            }
            *pic = Some(t);
        }
        let tex = self.mixed(cmd, env, how, &pics, None, info)?;
        let d = self.layer_draw(plan, &flat, &Prepared::picture(plan, tex), Program::none(), target, (1.0, 0), info)?;
        cmd.render("transition", &[Target::clear(target, [0.0; 4])], |e| d.iter().for_each(|d| d.encode(e)));
        info.passes += 1;
        Ok(())
    }
    /// Adjustment layer with neighbourhood work or a transform: snapshot what is below, move it, process it, write the result back through the layer's
    /// coverage.
    fn adjust(&self, cmd: &mut Cmd, env: &Env, l: &Layer, target: &Tex, info: &mut RenderInfo) -> Result<()> {
        let plan = env.plan;
        let (w, h) = (target.width(), target.height());
        let tmp = env.q.drawn(w, h, target.format());
        cmd.copy(target, &tmp);
        let moved = if layer::elsewhere(plan, l, w, h) { Some(self.moved(cmd, env, l, &tmp, info)?) } else { None };
        let below = moved.as_ref().map_or(tmp, |m| m.0.clone());
        let clip = Arc::new(Clip { fx: l.clip.fx.clone(), id: l.clip.id, ..Clip::default() });
        let flat = Layer { clip, seq_t: l.seq_t, local_t: l.local_t, grade: l.grade.clone(), graded: l.graded, comps: l.comps.clone(), mattes: l.mattes.clone(), ..Layer::flat(plan) };
        let tex = match self.painted_below(cmd, env, &flat, &below, info)? {
            Some(t) => t,
            None => self.stacked(cmd, env, &flat, Prepared::picture(plan, below), usize::MAX, info)?.tex,
        };
        let (at, kind, tex) = match moved {
            Some((m, c)) => (&Layer::flat(plan), kind::MOVED, vec![tex, m, c]),
            None => (l, kind::SNAP, vec![tex]),
        };
        let Some(set) = self.setup(plan, at, &Prepared::dst(plan), w, h) else { return Ok(()) };
        let d = self.drawable(plan, Setup { kind, tex, ..set }, Program::none(), l.opacity, l.blend, target.format(), info)?;
        cmd.render("adjustment", &[Target::keep(target)], |e| d.encode(e));
        info.passes += 1;
        Ok(())
    }
    /// What is below where an adjustment clip moves it, and how much of every point of the frame it covers there: where the two differ it is clear, and
    /// what was there does not show through.
    fn moved(&self, cmd: &mut Cmd, env: &Env, l: &Layer, below: &Tex, info: &mut RenderInfo) -> Result<(Tex, Tex)> {
        let plan = env.plan;
        let clip = Arc::new(Clip { fx: vec![], grade: None, ..Clip::clone(&l.clip) });
        let rest = Layer { clip, seq_t: l.seq_t, local_t: l.local_t, ..Layer::flat(plan) };
        let white = env.q.drawn(below.width(), below.height(), fmt::RGBA16F);
        cmd.render("adjustment", &[Target::clear(&white, [1.0; 4])], |_| {});
        let mut one = |from: &Tex| -> Result<Tex> {
            let t = env.q.drawn(below.width(), below.height(), fmt::RGBA16F);
            let p = self.resampled(cmd, env, &rest, Prepared::picture(plan, from.clone()), info)?;
            let d = self.layer_draw(plan, &rest, &p, Program::none(), &t, (1.0, 0), info)?;
            cmd.render("adjustment", &[Target::clear(&t, [0.0; 4])], |e| d.iter().for_each(|d| d.encode(e)));
            info.passes += 1;
            Ok(t)
        };
        Ok((one(below)?, one(&white)?))
    }
    pub(crate) fn staged(&self, plan: &Plan, l: &Layer) -> bool {
        let Some(g) = l.grade.as_ref().filter(|_| grades_on(plan)) else { return false };
        // large graphs may not fit one program
        l.kept_node.is_some() || grade::may_be_staged(g, l.graded.1) || (g.nodes.len() > 12 && self.compile(plan, l, &mut RenderInfo::default()).graph.is_some())
    }
    /// On its way to the last pass a frame is in pictures of its own: it has effects, or a grade that looks around itself.
    pub(crate) fn works_in_pictures(&self, plan: &Plan) -> bool {
        plan.items.iter().any(|i| match i {
            Item::Layer(l) => l.clip.fx.iter().any(|f| f.enabled) || self.staged(plan, l),
            Item::Transition { .. } => true,
        })
    }
    /// A layer with the first `upto` effects of its stack. None: nothing to show (yet), or an adjustment layer.
    pub(crate) fn processed(&self, cmd: &mut Cmd, env: &Env, l: &Layer, upto: usize, info: &mut RenderInfo) -> Result<Option<Picture>> {
        self.processed_into(cmd, env, l, upto, None, info)
    }
    fn processed_into(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        l: &Layer,
        upto: usize,
        frame: Option<(Tex, bool)>,
        info: &mut RenderInfo,
    ) -> Result<Option<Picture>> {
        if matches!(l.content, Content::Adjustment) {
            return Ok(None);
        }
        if let Some(pic) = self.painted(cmd, env, l, upto, info)? {
            return Ok(Some(pic));
        }
        let Some(p) = self.prepare(cmd, env, l, info)? else { return Ok(None) };
        self.stacked_into(cmd, env, l, p, upto, frame, info).map(Some)
    }
    /// The same for a layer that is prepared. Effects work on the light of the scene, before the output stage, so that they do the same
    /// whatever the output is; from the first one that paints in colours of the display on, they work on the finished picture.
    pub(crate) fn stacked(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: Prepared, upto: usize, info: &mut RenderInfo) -> Result<Picture> {
        self.stacked_into(cmd, env, l, p, upto, None, info)
    }
    #[allow(clippy::too_many_arguments)]
    fn stacked_into(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        l: &Layer,
        p: Prepared,
        upto: usize,
        frame: Option<(Tex, bool)>,
        info: &mut RenderInfo,
    ) -> Result<Picture> {
        let (plan, st) = (env.plan, env.plan.stages(l));
        // in which light an effect works depends on the whole stack, also when only a part of it is wanted
        let list: Vec<(bool, &Effect)> = l.clip.fx.iter().enumerate().filter(|(_, f)| f.enabled).map(|(i, f)| (i < upto, f)).collect();
        let whole = st.out == OutStage::None && (l.pipeline.look.is_empty() || l.media.is_none());
        let n = list.iter().position(|f| fx::paints(&f.1.kind)).unwrap_or(list.len());
        let (light, paint) = list.split_at(if whole { 0 } else { n });
        let shown = light.is_empty();
        let (light, paint): (Vec<_>, Vec<_>) = (light.iter().filter(|f| f.0).collect(), paint.iter().filter(|f| f.0).collect());
        let mut pic = Picture { tex: self.layer_texture(cmd, env, l, p, shown, info)?, shown };
        let mut run = |cmd: &mut Cmd, tex: &mut Tex, f: &Effect, space| match fx::apply(self, cmd, env, l, f, tex, space, None, None, info) {
            Ok(t) => *tex = t,
            Err(e) => info.warn("fx", format!("{}: {e:#}", f.kind)),
        };
        light.iter().for_each(|f| run(cmd, &mut pic.tex, f.1, st.node));
        if light.iter().any(|f| fx::shows_mask(f.1, l.local_t)) {
            pic = self.as_mask(cmd, env, pic, info)?
        }
        if !paint.is_empty() {
            pic = self.show(cmd, env, Layer::unshown(plan, l), pic, info)?;
            let mut run = |cmd: &mut Cmd, f: &Effect, frame| match fx::apply(self, cmd, env, l, f, &pic.tex, plan.out, None, frame, info) {
                Ok(t) => pic.tex = t,
                Err(e) => info.warn("fx", format!("{}: {e:#}", f.kind)),
            };
            let last = paint.len() - 1;
            paint.iter().enumerate().for_each(|(i, f)| run(cmd, f.1, frame.clone().filter(|_| i == last)))
        }
        Ok(pic)
    }
    /// A mask is shown as it is.
    pub(crate) fn as_mask(&self, cmd: &mut Cmd, env: &Env, pic: Picture, info: &mut RenderInfo) -> Result<Picture> {
        let grey = space("rec709");
        let out = if env.plan.out == grey { OutStage::None } else { OutStage::Convert };
        let mask = Layer { src_space: grey, stages: Some(Stages { node: grey, convert: false, out }), ..Layer::flat(env.plan) };
        self.show(cmd, env, mask, pic, info)
    }
    /// Through the output stage (`rest`) unless it has been.
    pub(crate) fn show(&self, cmd: &mut Cmd, env: &Env, rest: Layer, pic: Picture, info: &mut RenderInfo) -> Result<Picture> {
        if pic.shown {
            return Ok(pic);
        }
        let plan = env.plan;
        cmd.room();
        let (w, h) = plan.size();
        let tex = env.q.drawn(w, h, fmt::RGBA16F);
        let d = self.layer_draw(plan, &rest, &Prepared::picture(plan, pic.tex), Program::none(), &tex, (1.0, 0), info)?;
        cmd.render("output stage", &[Target::clear(&tex, [0.0; 4])], |e| d.iter().for_each(|d| d.encode(e)));
        info.passes += 1;
        Ok(Picture { tex, shown: true })
    }
    /// A layer with only the effects that precede effect `before` in its stack (neighbouring frames of temporal effects).
    pub(crate) fn layer_before(&self, cmd: &mut Cmd, env: &Env, l: &Layer, before: Id, info: &mut RenderInfo) -> Result<Option<Tex>> {
        let n = l.clip.fx.iter().position(|f| f.id == before).unwrap_or(l.clip.fx.len());
        Ok(self.processed(cmd, env, l, n, info)?.map(|p| p.tex))
    }
    /// A layer with its grade, transform and effects on transparent background (transition sides, echoes). None: nothing to show.
    pub(crate) fn layer_alone(&self, cmd: &mut Cmd, env: &Env, l: &Layer, info: &mut RenderInfo) -> Result<Option<Tex>> {
        let Some(pic) = self.processed(cmd, env, l, usize::MAX, info)? else { return Ok(None) };
        Ok(Some(self.show(cmd, env, Layer::unshown(env.plan, l), pic, info)?.tex))
    }
    /// A layer in the light of its node space, over the whole frame. None: nothing to show.
    pub(crate) fn layer_unshown(&self, cmd: &mut Cmd, env: &Env, l: &Layer, info: &mut RenderInfo) -> Result<Option<Tex>> {
        match self.prepare(cmd, env, l, info)? {
            Some(p) => self.layer_texture(cmd, env, l, p, false, info).map(Some),
            None => Ok(None),
        }
    }
    /// A prepared picture through the grade of `l`.
    pub(crate) fn graded(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: Prepared, info: &mut RenderInfo) -> Result<Tex> {
        self.layer_texture(cmd, env, l, p, false, info)
    }
    /// Graded + transformed layer alone on transparent background, output size; `shown`: with its output stage.
    fn layer_texture(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: Prepared, shown: bool, info: &mut RenderInfo) -> Result<Tex> {
        let plan = env.plan;
        let program = self.program(cmd, env, l, &p, info)?;
        cmd.room();
        let (w, h) = plan.size();
        let tex = env.q.drawn(w, h, fmt::RGBA16F);
        let d = match self.setup(plan, l, &p, plan.opts.w, plan.opts.h) {
            Some(mut set) => {
                if !shown {
                    set.unshown()
                }
                Some(self.drawable(plan, set, program, 1.0, 0, tex.format(), info)?)
            }
            None => None,
        };
        cmd.render("layer", &[Target::clear(&tex, [0.0; 4])], |e| d.iter().for_each(|d| d.encode(e)));
        info.passes += 1;
        Ok(tex)
    }
    pub(crate) fn prepared(&self, cmd: &mut Cmd, env: &Env, l: &Layer, info: &mut RenderInfo) -> Result<Option<Prepared>> {
        self.prepare(cmd, env, l, info)
    }
    /// Source pixels of a layer. None: nothing to show (yet).
    fn prepare(&self, cmd: &mut Cmd, env: &Env, l: &Layer, info: &mut RenderInfo) -> Result<Option<Prepared>> {
        l.notes.iter().for_each(|n| info.warn("links", n.clone()));
        match self.source(cmd, env, l, info)? {
            Some(p) => self.resampled(cmd, env, l, p, info).map(Some),
            None => Ok(None),
        }
    }
    fn source(&self, cmd: &mut Cmd, env: &Env, l: &Layer, info: &mut RenderInfo) -> Result<Option<Prepared>> {
        let (plan, q) = (env.plan, env.q);
        Ok(Some(match &l.content {
            Content::Frame { need, blend } => {
                let p = self.prepare_frame(cmd, env, l, *need, *blend, info)?;
                return match (p, fx::enlarge::asked(&l.clip, l.local_t)) {
                    (Some(p), Some(a)) => self.larger(cmd, env, l, p, *need, &a, info).map(Some),
                    (p, _) => Ok(p),
                };
            }
            Content::Title => titles::render(cmd, q, l, plan, self.lies_flat(plan, l))?,
            Content::Generator => Prepared::picture(plan, fx::generator(cmd, env, l, info)?),
            Content::Nested(p) => {
                let tex = p.target(q, fmt::RGBA16F);
                let mut sub = self.render(cmd, p, env.frames, &tex, q)?;
                info.complete &= sub.complete;
                info.passes += sub.passes;
                info.jit |= sub.jit;
                info.interpreted += sub.interpreted;
                info.warnings.append(&mut sub.warnings);
                info.undrawn.append(&mut sub.undrawn);
                info.lacks.append(&mut sub.lacks);
                Prepared::picture(p, tex)
            }
            Content::Adjustment => Prepared::dst(plan),
            Content::Kept(h) => self.held(cmd, plan, h, q)?,
            Content::Comp(c) => Prepared::picture(plan, self.comp(cmd, env, c, l, None, info)?),
            Content::Offline => Prepared::rgba(fx::offline(q), false, true, 16.0, 9.0),
        }))
    }
    /// A picture of the whole frame is drawn pixel on pixel, so that the parts of it where there is nothing need not be drawn at all.
    fn lies_flat(&self, plan: &Plan, l: &Layer) -> bool {
        let (s, v, t) = (schemas::clip_video(), &l.clip.video, l.local_t);
        let moved = layer::elsewhere(plan, l, plan.opts.w, plan.opts.h) || v.get(s, cv::CROP, t) != [0.0; 4] || sizing::Sizing::input(&l.clip, t).is_some();
        // (a stencil cuts where there is nothing of it, a grade of several passes looks around)
        !moved && v.i(s, cv::FILTER, t) == 0 && l.blend < STENCIL && !self.staged(plan, l)
    }
    pub(crate) fn prepare_frame(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        l: &Layer,
        need: usize,
        blend: Option<(usize, f32)>,
        info: &mut RenderInfo,
    ) -> Result<Option<Prepared>> {
        let Some(f) = self.frame(cmd, env, l, need, info)? else { return Ok(None) };
        let video = l.media.as_ref().and_then(|m| m.info.video.get(l.clip.stream as usize).or(m.info.video.first()));
        let (w, h) = match video {
            Some(v) if v.width > 0 => (v.width as f64, v.height as f64),
            _ => (f.crop[2] as f64, f.crop[3] as f64),
        };
        let mut p = Prepared::frame(f.clone(), w, h);
        let Some((other, mix)) = blend else { return Ok(Some(p)) };
        let Some(g) = self.frame(cmd, env, l, other, info)? else { return Ok(Some(p)) };
        let later = |n: usize| l.woven.iter().any(|w| w.need == n && w.later);
        if (g.index == f.index && later(need) == later(other)) || g.layout != f.layout {
            return Ok(Some(p));
        }
        // frames know best how far apart they are
        let mix = match l.woven.is_empty() && g.pts != f.pts {
            true => {
                let n = &env.plan.needs[need];
                let shown = Shown { t: n.t, held: Held::No, speed: n.speed };
                shown.mix(&Decoded(&f, &g)).weight as f32
            }
            false => mix,
        };
        if mix < 0.01 {
            return Ok(Some(p));
        }
        if mix > 0.99 {
            return Ok(Some(Prepared::frame(g, w, h)));
        }
        if l.clip.retime == RetimeMode::Ml {
            match fx::ml::between(self, env, l, (need, other), &f, mix, w, h, info) {
                Ok(fx::ml::Got::Here(tex)) => return Ok(Some(Prepared { between: Some((f.index, g.index, mix)), ..Prepared::rgba(tex, false, true, w, h) })),
                Ok(fx::ml::Got::Soon) => {}
                Ok(fx::ml::Got::None(why)) => info.warn("retime", format!("machine learning: {why}; optical flow instead")),
                Err(e) => info.warn("retime", format!("machine learning: {e:#}; optical flow instead")),
            }
        }
        if matches!(l.clip.retime, RetimeMode::OpticalFlow | RetimeMode::Ml) {
            match fx::flow::interpolate(self, cmd, env, l, &f, &g, mix, w, h) {
                Ok(Some(tex)) => {
                    let opaque = env.frames.frame(&env.plan.needs[need]).is_some_and(|f| fx::ml::opaque(&f));
                    return Ok(Some(Prepared { between: Some((f.index, g.index, mix)), ..Prepared::rgba(tex, false, opaque, w, h) }));
                }
                Ok(None) => {}
                Err(e) => info.warn("render", format!("optical flow: {e:#}")),
            }
        }
        p.second = Some((g, mix));
        Ok(Some(p))
    }
    /// A source frame of a layer; of interlaced material the field to show as a whole picture. None: not decoded yet.
    pub(crate) fn frame(&self, cmd: &mut Cmd, env: &Env, l: &Layer, need: usize, info: &mut RenderInfo) -> Result<Option<FrameRef>> {
        let fetch = |n: usize| env.frames.frame(&env.plan.needs[n]);
        // a vector graphic at the size it is seen at
        if let Some(x) = l.sharp.filter(|_| matches!(l.content, Content::Frame { need: n, .. } if n == need)) {
            let name = || l.media.as_ref().map_or("a vector graphic", |m| m.name.as_str()).to_string();
            if x.short {
                info.warn("vector", format!("'{}' is seen larger than it can be drawn: its edges are soft", name()))
            }
            if let Some(w) = env.plan.wishes.get(x.wish) {
                if let Some(f) = env.frames.frame(w) {
                    return Ok(Some(f));
                }
                if !env.plan.hurried() {
                    info.warn("vector", format!("'{}' could not be drawn at the size it is seen at: its edges are soft", name()))
                }
            }
        }
        let Some(f) = fetch(need) else {
            info.complete = false;
            return Ok(None);
        };
        // what a sensor saw becomes a picture first
        let f = if matches!(f.layout, Layout::Bayer { .. }) {
            info.passes += 1;
            fx::developed(cmd, env, l, &f)?
        } else {
            f
        };
        let Some(w) = l.woven.iter().find(|w| w.need == need) else { return Ok(Some(f)) };
        let mut near = None;
        if let Some((a, b)) = w.near {
            match (fetch(a), fetch(b)) {
                // at the ends of the media the neighbour is the frame itself
                (Some(a), Some(b)) => near = (a.index != f.index && b.index != f.index).then_some((a, b)),
                _ => info.complete = false,
            }
        }
        info.passes += 1;
        fx::progressive(cmd, env, l, &f, w, near).map(Some)
    }
    /// Node program of a layer: fused into the draw, or evaluated in passes up to its last segment.
    fn program(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: &Prepared, info: &mut RenderInfo) -> Result<Program> {
        let mut c = self.compile(env.plan, l, info);
        self.mattes(cmd, env, l, p, &mut c, info)?;
        if c.graph.is_none() {
            return Ok(Program::Fused(c));
        }
        Ok(self.stage(cmd, env, l, p, c, info)?.map_or(Program::none(), Program::Staged))
    }
    /// A picture over the whole of `target`, as the result of a transition is drawn.
    pub(crate) fn draw_flat(&self, cmd: &mut Cmd, plan: &Plan, tex: &Tex, target: &Tex, info: &mut RenderInfo) -> Result<()> {
        let (flat, pic) = (Layer::flat(plan), Prepared::picture(plan, tex.clone()));
        let d = self.layer_draw(plan, &flat, &pic, Program::none(), target, (1.0, 0), info)?;
        cmd.render("first use", &[Target::overwrite(target)], |e| d.iter().for_each(|d| d.encode(e)));
        Ok(())
    }
    /// Target size of `target`; `look` = (opacity, blend mode). None: nothing visible.
    fn layer_draw(
        &self,
        plan: &Plan,
        l: &Layer,
        p: &Prepared,
        program: Program,
        target: &Tex,
        look: (f32, u32),
        info: &mut RenderInfo,
    ) -> Result<Option<LayerDraw>> {
        self.layer_draw_in(plan, l, p, program, plan.frame_of(target), target.format(), look, info)
    }
    /// The same into a target of this size and format.
    #[allow(clippy::too_many_arguments)]
    fn layer_draw_in(
        &self,
        plan: &Plan,
        l: &Layer,
        p: &Prepared,
        program: Program,
        (w, h): (u32, u32),
        format: Fmt,
        look: (f32, u32),
        info: &mut RenderInfo,
    ) -> Result<Option<LayerDraw>> {
        let set = match self.setup(plan, l, p, w, h) {
            // a stencil cuts everywhere, also where (and when) there is nothing of it
            Some(set) if look.1 >= STENCIL => Some(Setup { scissor: [0, 0, w, h], ..set }),
            None if look.1 >= STENCIL => {
                return self.drawable(plan, Setup::nowhere(w, h), Program::none(), look.0, look.1, format, info).map(Some);
            }
            set => set,
        };
        let Some(set) = set else { return Ok(None) };
        self.drawable(plan, set, program, look.0, look.1, format, info).map(Some)
    }
    pub(crate) fn compile(&self, plan: &Plan, l: &Layer, info: &mut RenderInfo) -> grade::Compiled {
        let Some(g) = l.grade.as_ref().filter(|_| grades_on(plan)) else { return Default::default() };
        let aspect = plan.seq.width as f32 / plan.seq.height.max(1) as f32;
        let key = plan.opts.key.filter(|k| k.0 == l.clip.id || k.0 == l.graded.0).map(|k| k.1);
        let keep = l.kept_node.as_ref().map(|k| k.0);
        let env = grade::Env { space: plan.stages(l).node, aspect, shown: plan.rendering(), key, keep, white: plan.white_of(l), full: plan.full_of(l), above: plan.above(l).is_some_and(|a| a > 0.0), picture: plan.under(l) };
        let mut c = crate::grade_cache::GradeCache::global().compile(g, l.graded.1, &env, luts::LutStore::global());
        info.warnings.append(&mut c.warnings);
        c
    }
}
/// The last pass of a frame (`Renderer::before_last`).
pub(crate) struct LastPass {
    draws: Vec<LayerDraw>,
    clear: [f64; 4],
}
impl LastPass {
    /// Draws the rows of the frame from this one on, an even one, as many as the target has.
    pub fn draw(&self, cmd: &mut Cmd, first: u32, target: &Tex) {
        cmd.render("composite", &[Target::clear(target, self.clear)], |e| {
            pn_base::fault::point("render.pass");
            self.draws.iter().for_each(|d| d.encode_rows(e, first, target.height()))
        })
    }
}
/// What a frame that was drawn lacks; what it was made of stays until the GPU has drawn it.
fn told(cmd: &mut Cmd, plan: &Plan, frames: &dyn Frames, info: &mut RenderInfo) {
    for n in &plan.needs {
        let f = frames.frame(n);
        if f.as_ref().is_none_or(|f| f.concealed) {
            info.lacks.push(Lack { clip: n.clip, media: n.media, t: n.t, concealed: f.as_ref().map(|f| f.index) })
        }
        if let Some(f) = f {
            cmd.keep(f)
        }
    }
    info.layers = plan.items.len() as u32;
    info.jit &= info.interpreted == 0
}
/// What is drawn over everything with the grade of the timeline.
pub(crate) fn of_timeline(plan: &Plan) -> Option<Layer> {
    plan
        .seq
        .grade
        .as_ref()
        .filter(|_| grades_on(plan) && plan.opts.key.is_none_or(|k| k.0 == 0))
        .map(|g| Layer { grade: Some(crate::groups::of_timeline(g)), ..Layer::flat(plan) })
}
fn grades_on(plan: &Plan) -> bool {
    !plan.opts.bypass_grades && !plan.opts.raw
}
/// Draws what has accumulated; the first pass of a frame clears the target.
fn flush(cmd: &mut Cmd, run: &mut Vec<LayerDraw>, target: &Tex, clear: &mut Option<[f64; 4]>, info: &mut RenderInfo) {
    if run.is_empty() && clear.is_none() {
        return;
    }
    let t = match clear.take() {
        Some(c) => Target::clear(target, c),
        None => Target::keep(target),
    };
    cmd.room();
    cmd.render("composite", &[t], |e| {
        pn_base::fault::point("render.pass");
        run.drain(..).for_each(|d| d.encode(e))
    });
    info.passes += 1;
}
