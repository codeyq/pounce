//! Grades with neighbourhood work: the node graph is evaluated in fused compute passes into node-space images, image works (noise reduction,
//! blur, effects, matte clean-up) run between them, and the last fused program is left for the compositing pass.
use crate::compose::Renderer;
use crate::grade::{Compiled, Graph, SOURCE, Stage, Val, Vid, Work};
use crate::jit::Code;
use crate::layer::*;
use crate::node_cache::Memo;
use crate::*;
use std::collections::HashSet;

/// A value at a distance of so many source frames, and the source alpha there.
type At = (i32, Tex, Option<Tex>);
/// Node graph results waiting for the last program segment.
pub(crate) struct Staged {
    pub comp: Compiled,
    pub stage: Stage,
    /// Images the last program loads, by slot.
    pub imgs: Vec<Tex>,
    /// 1 + slot of the image carrying source alpha, 0 = opaque; and it carries nothing else.
    pub alpha_slot: u32,
    pub alpha_alone: bool,
}
/// One evaluation of (part of) a node graph for one source frame.
struct Eval<'a> {
    env: &'a Env<'a>,
    l: &'a Layer,
    p: &'a Prepared,
    set: Setup,
    comp: &'a Compiled,
    graph: &'a Graph,
    imgs: HashMap<Vid, Tex>,
    /// Neighbour frames may be used (they are themselves evaluated without).
    temporal: bool,
    /// What is kept of this frame, and the works that have to be done.
    memo: Option<&'a Memo>,
    works: Option<&'a HashSet<Vid>>,
}
impl Eval<'_> {
    fn img(&self, v: Vid) -> Result<Tex> {
        self.imgs.get(&v).cloned().context("missing node image")
    }
    /// Images bound to a program, by slot.
    fn loads(&self, s: &Stage) -> Result<Vec<Tex>> {
        s.loads.iter().map(|v| self.img(*v)).collect()
    }
}
/// How far an image work looks around a pixel, in those of a frame `h` high (`k`: of one of the timeline).
pub(crate) fn looks(w: &Work, k: f32, h: u32) -> f32 {
    match w {
        Work::Detail(sp) | Work::Denoise(sp) => fx::spatial::reach(sp, k, h),
        Work::Matte(m) => 16.0 + 3.0 * k * (m.blur + m.grow.abs() + m.denoise.min(100.0) * 0.06),
        Work::KeyBlur(r) => 16.0 + 1.5 * r * k,
        Work::Around(light, colour) => fx::photo::reach(*light, *colour, h),
        Work::Calm => fx::photo::calm_reach(h),
        _ => 0.0,
    }
}
impl Renderer {
    /// Runs the passes of a grade that needs several, all but its last program. None: nothing visible.
    pub(crate) fn stage(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        l: &Layer,
        p: &Prepared,
        comp: Compiled,
        info: &mut RenderInfo,
    ) -> Result<Option<Staged>> {
        let Some(graph) = &comp.graph else { return Ok(None) };
        let Some(set) = self.setup(env.plan, l, p, env.plan.opts.w, env.plan.opts.h) else { return Ok(None) };
        let alpha = set.alpha;
        networks::told(&env.plan.project, graph.vals.iter().map(|v| match v {
            Val::Work(Work::Denoise(s), _) if s.nr_net > 0.0 => Some(pn_vision::nets::For::FilmNoise),
            Val::Work(Work::Fx(f), _) => networks::by_effect(&f.kind, &f.params),
            _ => None,
        }), info);
        let Some(mut stages) = graph.schedule(&[graph.out], true, alpha) else {
            info.warn("grade", format!("node graph is too complex ({} values)", graph.vals.len()));
            return Ok(None);
        };
        // (of a photo for a file nothing is kept: neither for the next time, nor what no later stage needs)
        let thrifty = cmd.is_thrifty();
        // (works that weigh what they see by its alpha read it with the source)
        let weighed = graph.vals.iter().any(|v| matches!(v, Val::Work(Work::Detail(_) | Work::Fx(_) | Work::Size(..), _)));
        let mut alpha_alone = false;
        let memo = if thrifty { None } else { Memo::of(env, l, p, &set, &comp) };
        // pictures of nodes that did not change; what only led to them is not made
        let all: Vec<&Stage> = stages.iter().collect();
        let mut found = memo.as_ref().map(|m| m.found(&comp, graph, &all)).unwrap_or_default();
        // (a kept one is read for its place, or not at all)
        if let Some((_, h)) = &l.kept_node
            && let Some(v) = graph.vals.iter().position(|v| matches!(v, Val::Work(Work::Keep, _)))
        {
            found.retain(|f| f.0 != v);
            found.push((v, h.pic.tex(cmd, env.q)?))
        }
        let (run, works) = crate::node_cache::needed(graph, &all, &found.iter().map(|f| f.0).collect(), alpha);
        info.kept += found.len() as u32;
        let mut last = stages.pop().context("empty schedule")?;
        let works = (!found.is_empty()).then_some(&works);
        let mut ev = Eval { env, l, p, set, comp: &comp, graph, imgs: found.into_iter().collect(), temporal: true, memo: memo.as_ref(), works };
        for (i, s) in stages.iter().enumerate() {
            self.works(cmd, &mut ev, s, info)?;
            if run[i] || works.is_none() {
                self.program_pass(cmd, &mut ev, s, i == 0, info)?;
            }
            if thrifty {
                let rest = || stages[i + 1..].iter().chain([&last]);
                let later = graph.read_by(rest(), alpha);
                ev.imgs.retain(|v, _| later.contains(v));
                // where nothing else of the source is read any more its alpha goes on alone: a quarter of the picture
                if alpha && !alpha_alone && !weighed && !graph.read_by(rest(), false).contains(&SOURCE) && let Some(t) = ev.imgs.remove(&SOURCE) {
                    let mut c = fx::Ctx::new(cmd, env, l.local_t, env.plan.stages(l).node);
                    ev.imgs.insert(SOURCE, fx::alpha_of(&mut c, &t)?);
                    alpha_alone = true
                }
            }
        }
        self.works(cmd, &mut ev, &last, info)?;
        // source alpha travels with the source image
        let mut alpha_slot = 0;
        if alpha {
            let i = last.loads.iter().position(|v| *v == SOURCE).unwrap_or_else(|| {
                last.loads.push(SOURCE);
                last.loads.len() - 1
            });
            ensure!(i < grade::MAX_IMGS, "node graph needs too many images");
            alpha_slot = i as u32 + 1;
        }
        let imgs = ev.loads(&last)?;
        drop(ev);
        cmd.room();
        Ok(Some(Staged { comp, stage: last, imgs, alpha_slot, alpha_alone }))
    }
    /// The picture of a node alone, in the light of the node space, as the programs behind it load it. None: nothing visible.
    pub(crate) fn node_picture(&self, cmd: &mut Cmd, env: &Env, l: &Layer, node: Id, info: &mut RenderInfo) -> Result<Option<Tex>> {
        let Some(p) = self.prepared(cmd, env, l, info)? else { return Ok(None) };
        let Some(g) = l.grade.as_ref() else { bail!("no grade") };
        let (plan, o) = (env.plan, &env.plan.opts);
        let aspect = plan.seq.width as f32 / plan.seq.height.max(1) as f32;
        let ge = grade::Env { space: plan.stages(l).node, aspect, shown: plan.rendering(), key: None, keep: Some(node), white: plan.white_of(l), full: plan.full_of(l), above: plan.above(l).is_some_and(|a| a > 0.0), picture: plan.under(l) };
        let mut comp = grade::compile_env(g, l.graded.1, &ge, luts::LutStore::global());
        info.warnings.append(&mut comp.warnings);
        self.mattes(cmd, env, l, &p, &mut comp, info)?;
        let Some(set) = self.setup(plan, l, &p, o.w, o.h) else { return Ok(None) };
        let graph = comp.graph.take().context("the node does nothing: nothing of it can be kept")?;
        let v = graph.vals.iter().position(|v| matches!(v, Val::Work(Work::Keep, _))).context("the node does nothing: nothing of it can be kept")?;
        let Some(stages) = graph.schedule(&[v], false, set.alpha) else { bail!("the grade is too complex to keep a node of it") };
        let mut ev = Eval { env, l, p: &p, set, comp: &comp, graph: &graph, imgs: HashMap::new(), temporal: true, memo: None, works: None };
        for (i, s) in stages.iter().enumerate() {
            self.works(cmd, &mut ev, s, info)?;
            self.program_pass(cmd, &mut ev, s, i == 0, info)?;
        }
        ev.img(v).map(Some)
    }
    /// One fused segment: evaluates its ops for every pixel and stores the registers later stages need.
    fn program_pass(&self, cmd: &mut Cmd, ev: &mut Eval, s: &Stage, first: bool, info: &mut RenderInfo) -> Result<()> {
        if s.stores.is_empty() {
            return Ok(());
        }
        cmd.room();
        let (o, (w, h)) = (&ev.env.plan.opts, ev.env.plan.size());
        // log code values near white keep only 11 bits in half floats; final renders do not accept that
        let rgba = if o.quality == Quality::High { fmt::RGBA32F } else { fmt::RGBA16F };
        let outs: Vec<Tex> = s.stores.iter().map(|(_, _, mono)| ev.env.q.texture(w, h, if *mono { fmt::R16F } else { rgba })).collect();
        let stores: Vec<u32> = s.stores.iter().map(|(r, _, mono)| r | (*mono as u32) << 8).collect();
        let mut set = ev.set.clone();
        set.bits &= !(bit::NODES | bit::IDENTITY);
        if !s.ops.is_empty() {
            set.bits |= bit::NODES
        }
        if !first {
            set.bits &= !(bit::CONVERT | bit::SECOND | bit::MOTION | bit::DISTORT | bit::STEADY | bit::TURNED);
            (set.kind, set.tex) = (kind::NODE, vec![]);
        }
        set.out_kind = 0;
        set.u.flags[3] = s.ops.len() as u32;
        let alpha = s.stores.iter().position(|(_, v, _)| *v == SOURCE && first).map_or(0, |i| i as u32 + 1);
        set.u.ext2 = [set.u.ext2[0], stores.len() as u32, 0, alpha];
        for (i, r) in stores.iter().enumerate() {
            set.u.stores[i / 4][i % 4] = *r
        }
        let sig = if s.ops.is_empty() { 0 } else { s.sig() ^ 0x0c57_0000_0000_0000 };
        let constants = set.constants(0);
        let shapes = ev.comp.shapes(&s.ops);
        let code = Code { sig, ops: &s.ops, shapes: &shapes, stores: &stores, ext: true };
        let make = move |lib: &Lib| gpu().compute_pipeline(lib, "stage_cs", &constants);
        let pso = self.pipeline_of(code, variant("stage_cs", &constants, 0), o.exact, info, make)?;
        let (loads, unused) = (ev.loads(s)?, fx::dummy_write());
        cmd.compute("grade.stage", |e| {
            e.pipeline(&pso);
            e.data(0, &[set.u]);
            bind_program(ev.comp, &s.ops, &set, |i, d| e.data(i, d));
            bind_textures(&set, ev.comp, &loads, true, |i, t| e.tex(i, t));
            for i in 0..grade::MAX_STORES {
                e.tex(24 + i, outs.get(i).unwrap_or(&unused))
            }
            e.dispatch(w as usize, h as usize);
        });
        info.passes += 1;
        ev.imgs.extend(s.stores.iter().map(|x| x.1).zip(outs));
        Ok(())
    }
    /// Image works that precede a stage's program.
    fn works(&self, cmd: &mut Cmd, ev: &mut Eval, s: &Stage, info: &mut RenderInfo) -> Result<()> {
        for v in &s.works {
            let Val::Work(w, src) = &ev.graph.vals[*v] else { continue };
            if ev.imgs.contains_key(v) || ev.works.is_some_and(|w| !w.contains(v)) {
                continue;
            }
            let input = ev.img(*src)?;
            let near = match w {
                Work::Denoise(sp) if ev.temporal && sp.temporal() => {
                    self.neighbours(cmd, ev, *src, sp.looks(), info)?.into_iter().map(|(k, t, _)| (k, t)).collect()
                }
                Work::Fx(f) => self.compared(cmd, ev, *src, f, info)?,
                _ => vec![],
            };
            let weights = ev.imgs.get(&SOURCE).filter(|_| ev.set.alpha).cloned();
            let weights = weights.as_ref();
            let mut c = fx::Ctx::new(cmd, ev.env, ev.l.local_t, ev.env.plan.stages(ev.l).node);
            // (who does not wait for the network has another picture)
            if let Work::Denoise(s) = w
                && near.is_empty()
                && !(s.nr_net > 0.0 && ev.env.plan.hurried())
            {
                c.whole = Some(fx::nr::whole(ev.env.plan, ev.l, *v, s))
            }
            // of everything around: over its left and right borders, as far as it looks
            let reach = looks(w, c.k, ev.env.plan.opts.h);
            let around = match w {
                Work::Denoise(sp) if near.is_empty() => fx::round(&mut c, &[&input], reach.ceil() as u32, |c, t| c.overlap(|c| fx::spatial::denoise(c, sp, &t[0], &[])))?,
                Work::Detail(sp) => match weights {
                    Some(wt) => fx::round(&mut c, &[&input, wt], reach.ceil() as u32, |c, t| fx::spatial::detail(c, sp, &t[0], Some(&t[1])))?,
                    None => fx::round(&mut c, &[&input], reach.ceil() as u32, |c, t| fx::spatial::detail(c, sp, &t[0], None))?,
                },
                Work::Matte(m) => fx::round(&mut c, &[&input], reach.ceil() as u32, |c, t| fx::spatial::matte(c, &t[0], m))?,
                Work::KeyBlur(r) => fx::round(&mut c, &[&input], reach.ceil() as u32, |c, t| fx::spatial::key_blur(c, &t[0], *r))?,
                _ => None,
            };
            let out = match w {
                _ if around.is_some() => around.unwrap_or(input),
                Work::Denoise(sp) => c.overlap(|c| fx::spatial::denoise(c, sp, &input, &near))?,
                Work::Detail(sp) => fx::spatial::detail(&mut c, sp, &input, weights)?,
                Work::Matte(m) => fx::spatial::matte(&mut c, &input, m)?,
                Work::KeyBlur(r) => fx::spatial::key_blur(&mut c, &input, *r)?,
                Work::Size(x, key) => fx::spatial::sized(&mut c, x, &input, weights, *key)?,
                Work::Around(light, colour) => fx::photo::around(&mut c, &input, *light, *colour)?,
                Work::Calm => fx::photo::calm(&mut c, &input)?,
                Work::Keep => input,
                Work::External(n, channel) => self.external(cmd, ev.env, ev.l, *n, *channel, info)?,
                Work::Fx(f) => {
                    // effects see premultiplied pictures; a node's key channel is not alpha
                    let pre = fx::premultiply(&mut c, &input, weights)?;
                    let space = c.space;
                    let r = fx::apply(self, cmd, ev.env, ev.l, f, &pre, space, Some(near), None, info).unwrap_or_else(|e| {
                        info.warn("fx", format!("{}: {e:#}", f.kind));
                        pre
                    });
                    fx::unpremultiply(&mut fx::Ctx::new(cmd, ev.env, ev.l.local_t, space), &r, weights)?
                }
            };
            // (what the interpreter drew is not kept: it is not, bit for bit, what the node's own code draws a moment later)
            if let Some(m) = ev.memo.filter(|_| info.interpreted == 0) {
                m.keep(cmd, ev.comp, ev.graph, *v, &out);
            }
            ev.imgs.insert(*v, out);
        }
        Ok(())
    }
    /// The key that another medium is. Where it is not there, nothing is in the key.
    fn external(&self, cmd: &mut Cmd, env: &Env, l: &Layer, node: Id, channel: i32, info: &mut RenderInfo) -> Result<Tex> {
        let pic = match l.mattes.iter().find(|m| m.0 == node) {
            Some((_, m)) => self.layer_alone(cmd, env, m, info)?,
            None => {
                if !l.notes.iter().any(|n| n == pn_model::mattes::BEYOND) {
                    info.warn("grade", "an external matte is not there: its node keys nothing".into());
                }
                None
            }
        };
        let mut c = fx::Ctx::new(cmd, env, l.local_t, env.plan.stages(l).node);
        fx::channel(&mut c, &pic.unwrap_or_else(|| fx::plain([0.0; 4])), channel)
    }
    /// What the effect of a node compares its input with: neighbouring frames, or small pictures of them and of this one.
    fn compared(&self, cmd: &mut Cmd, ev: &Eval, v: Vid, f: &Effect, info: &mut RenderInfo) -> Result<Vec<(i32, Tex)>> {
        let n = fx::reach(f, ev.l.local_t);
        if n == 0 || !ev.temporal {
            return Ok(vec![]);
        }
        let Content::Frame { need, .. } = ev.l.content else {
            info.warn("fx", format!("{}: a node sees neighbouring frames of media clips only; use it as an effect of the clip", f.kind));
            return Ok(vec![]);
        };
        let (small, env);
        let mut ev = Eval { set: ev.set.clone(), imgs: HashMap::new(), memo: None, works: None, ..*ev };
        let mut list = vec![];
        if f.kind == "flicker_removal" {
            small = Plan::resized(ev.env.plan, 320);
            env = Env { plan: &small, ..*ev.env };
            ev.env = &env;
            list.extend(self.value_at(cmd, &ev, v, 0, need, info)?)
        }
        list.extend(self.neighbours(cmd, &ev, v, n, info)?);
        let space = ev.env.plan.stages(ev.l).node;
        let mut pre = vec![];
        for (k, t, weights) in list {
            pre.push((k, fx::premultiply(&mut fx::Ctx::new(cmd, ev.env, ev.l.local_t, space), &t, weights.as_ref())?))
        }
        Ok(pre)
    }
    /// Value `v` for neighbouring source frames and their source alpha.
    fn neighbours(&self, cmd: &mut Cmd, ev: &Eval, v: Vid, frames: i32, info: &mut RenderInfo) -> Result<Vec<At>> {
        let mut out = vec![];
        // at the ends of the media there are fewer
        let mut seen = vec![if let Src::Yuv(f) = &ev.p.src { f.index } else { i64::MIN }];
        for (off, need) in ev.l.near.iter().filter(|(o, _)| o.abs() <= frames) {
            let Some(f) = ev.env.frames.frame(&ev.env.plan.needs[*need]) else {
                info.complete = false;
                continue;
            };
            if !seen.contains(&f.index) {
                seen.push(f.index);
                out.extend(self.value_at(cmd, ev, v, *off, *need, info)?)
            }
        }
        Ok(out)
    }
    /// Value `v` for another source frame: the same part of the graph evaluated for it (its own noise reduction stays spatial).
    fn value_at(&self, cmd: &mut Cmd, ev: &Eval, v: Vid, off: i32, need: usize, info: &mut RenderInfo) -> Result<Option<At>> {
        let plan = ev.env.plan;
        let Some(stages) = ev.graph.schedule(&[v], false, ev.set.alpha) else { return Ok(None) };
        let Some(f) = self.frame(cmd, ev.env, ev.l, need, info)? else { return Ok(None) };
        let p = self.resampled(cmd, ev.env, ev.l, Prepared::frame(f, ev.p.sw, ev.p.sh), info)?;
        let Some(set) = self.setup(plan, ev.l, &p, plan.opts.w, plan.opts.h) else { return Ok(None) };
        let own = match ev.comp.matte_files.is_empty() {
            true => None,
            // its masks are those of its own frame
            false => {
                let mut c = ev.comp.clone();
                self.mattes(cmd, ev.env, ev.l, &p, &mut c, info)?;
                Some(c)
            }
        };
        let mut n = Eval { p: &p, set, comp: own.as_ref().unwrap_or(ev.comp), imgs: HashMap::new(), temporal: false, memo: None, works: None, ..*ev };
        for (i, s) in stages.iter().enumerate() {
            self.works(cmd, &mut n, s, info)?;
            self.program_pass(cmd, &mut n, s, i == 0, info)?;
        }
        let weights = n.imgs.get(&SOURCE).filter(|_| n.set.alpha).cloned();
        Ok(Some((off, n.img(v)?, weights)))
    }
    /// Motion-compensated frame between `a` and `b` (see `fx::flow`), upright at the size of `out`. `flows`: at the new time, a to b, b to a.
    pub(crate) fn warp_frames(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        l: &Layer,
        (a, b, mix): (&FrameRef, &FrameRef, f32),
        flows: [&Tex; 3],
        out: &Tex,
    ) -> Result<()> {
        // only the source binding matters here
        let p = Prepared { second: Some((b.clone(), mix)), ..Prepared::frame(a.clone(), a.crop[2] as f64, a.crop[3] as f64) };
        let clip = Arc::new(Clip { stream: l.clip.stream, ..Clip::default() });
        let flat = Layer { clip, media: l.media.clone(), src_space: l.src_space, ..Layer::flat(env.plan) };
        let Some(mut set) = self.setup(env.plan, &flat, &p, env.plan.opts.w, env.plan.opts.h) else { return Ok(()) };
        (set.u.ext[2], set.u.ext[3]) = (a.crop[2], a.crop[3]); // raster size, before orientation
        let pso = gpu().compute_pipeline(&self.ext_lib()?, "warp_cs", &set.constants(0))?;
        cmd.compute("warp_frames", |e| {
            e.pipeline(&pso);
            e.data(0, &[set.u]);
            bind_textures(&set, &Compiled::default(), &[], false, |i, t| {
                if i < 8 {
                    e.tex(i, t)
                }
            });
            for (i, f) in flows.iter().enumerate() {
                e.tex(8 + i, f)
            }
            e.tex(24, out);
            e.dispatch(out.width() as usize, out.height() as usize);
        });
        Ok(())
    }
}
