//! Compositions: graphs of nodes that make one picture (docs/design/compositing.md). A plan evaluates the graph into values (`build`, `ir`), the
//! renderer runs them: pixel operations fused into kernels (`gen`), filters, coverage (`raster`), keys (`keyer`), layers and effects of the rest
//! of the renderer.
mod build;
mod cache;
pub mod crypto;
mod deep;
mod disk;
mod flow;
mod gen_;
pub(crate) mod ir;
mod keyer;
pub(crate) mod outline;
mod cloud;
pub mod particles;
pub(crate) mod raster;
pub(crate) mod shapes;

use crate::compose::Renderer;
use crate::fx::{Ctx, blur};
use crate::layer::Prepared;
use crate::*;
pub(crate) use build::For;
pub use cache::{purge, size as kept};
pub use disk::{clear as clear_disk, finish as finish_disk, size as kept_on_disk};
use gen_::{Program, Step};
use ir::*;

/// What the compiler is given of the program of a custom node (`pixel_code`).
pub fn code_source(p: &pn_model::pixel_code::Program) -> String {
    gen_::custom_source(p)
}
/// Has the kernel of a program of a custom node made in a process of its own, as it would be made for a picture (`pn_gpu::apart`).
pub fn code_check(p: &pn_model::pixel_code::Program, limits: pn_gpu::apart::Limits) -> std::result::Result<pn_gpu::apart::Took, pn_gpu::apart::Refused> {
    pn_gpu::apart::compile(&code_source(p), &["cx_main".to_string()], limits)
}
/// Makes it here, before it is asked for. A person has reviewed it (or wrote it here), and it was compiled apart before.
pub fn code_compile(p: &pn_model::pixel_code::Program) -> Result<()> {
    gen_::custom(p).map(drop)
}

/// What the numbers of a graph mean.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Light {
    /// Linear.
    pub space: ColorSpace,
    /// How the picture comes in and goes out: the encoding of the stage the graph works at.
    pub code: ColorSpace,
    /// Light of the scene: rendered for the display afterwards.
    pub scene: bool,
    /// Light at which the camera of the picture clips.
    pub clip: Option<f64>,
}
/// Brightest light a swatch stands for: a 250th below display white, and far from what blurs and soft edges cannot carry.
const SWATCH_MAX: f64 = 16.0;
impl Light {
    pub(crate) fn new(code: ColorSpace, scene: bool, clip: Option<f64>) -> Light {
        Light { space: ColorSpace { tf: Transfer::Linear, ..code }, code, scene, clip }
    }
    /// Straight light of a colour that looks like a swatch.
    pub(crate) fn swatch(&self, plan: &Plan, c: [f32; 4]) -> [f32; 4] {
        let enc = |s: ColorSpace| titles::Encoding { expands: plan.expands(space("srgb")).filter(|_| is_hdr(s)), ..titles::Encoding::new(s, plan.project.color.paper_white, plan.peak) }.swatch(c);
        if !self.scene {
            let v = enc(self.code);
            let l = [0, 1, 2].map(|i| self.code.tf.decode(v[i] as f64) as f32);
            return [l[0], l[1], l[2], c[3]];
        }
        // scene light whose rendering is that colour
        let display = if plan.scene_out() { ColorSpace { tf: Transfer::Gamma24, ..space("rec709") } } else { plan.out };
        let r = match plan.scene_out() {
            true => Rendering { peak: 100.0, ..plan.rendering() },
            false => plan.rendering(),
        };
        let p = r.params(self.space.gamut, display).clip(self.clip);
        let lin = Gamut::Rec709.to(display.gamut).apply([0, 1, 2].map(|i| Transfer::Srgb.decode(c[i] as f64)));
        let white = if is_hdr(display) { plan.project.color.paper_white as f64 / p.peak } else { 1.0 };
        let want = lin.map(|x| (x * white).clamp(0.0, 1.0));
        let l = if p.drt == Drt::None { p.to_display.inverse().apply(lin) } else { unrender(&p, want) };
        let top = l.iter().cloned().fold(0.0, f64::max);
        let k = if top > SWATCH_MAX { SWATCH_MAX / top } else { 1.0 };
        [(l[0] * k) as f32, (l[1] * k) as f32, (l[2] * k) as f32, c[3]]
    }
}
/// Light that `p` renders as `want` (display light, 1 = peak), as close as it can.
fn unrender(p: &DrtParams, want: [f64; 3]) -> [f64; 3] {
    type Kept = Mutex<HashMap<u64, [f64; 3]>>;
    static KEEP: OnceLock<Kept> = OnceLock::new();
    let text = format!("{want:?} {:?} {} {:?} {:?}", p.to_display.0, p.peak, p.drt, p.ts);
    let key = hash64(text.as_bytes(), 1);
    let keep = KEEP.get_or_init(Default::default);
    if let Some(v) = keep.lock().get(&key) {
        return *v;
    }
    let back = p.to_display.inverse();
    let inv = |x: f64| p.ts.inv(x * p.peak).clamp(0.0, 200.0);
    let mut d = want.map(inv);
    let mut best = (f64::MAX, back.apply(d));
    if let Some(l) = p.unrender(want) {
        return l;
    }
    for _ in 0..60 {
        let v = back.apply(d);
        let e = p.render(v);
        let err = (0..3).map(|c| (e[c] - want[c]).abs()).fold(0.0, f64::max);
        if err < best.0 {
            best = (err, v)
        }
        if err < 1e-5 {
            break;
        }
        for c in 0..3 {
            let r = (inv(want[c]) + 1e-4) / (inv(e[c]) + 1e-4);
            d[c] = (d[c] * r.clamp(0.25, 4.0).powf(0.7) + if d[c] <= 0.0 { 1e-5 } else { 0.0 }).min(400.0)
        }
    }
    let mut k = keep.lock();
    if k.len() > 4096 {
        k.clear()
    }
    k.insert(key, best.1);
    best.1
}
/// A graph evaluated for one moment.
#[derive(Clone)]
pub struct CompPlan {
    pub name: String,
    pub(crate) ir: Ir,
    pub(crate) out: Vid,
    pub space: Light,
    pub warnings: Vec<String>,
    pub(crate) fx: Option<Id>,
    /// Values whose pictures are kept on disk.
    pub(crate) disk: HashSet<Vid>,
    /// What its values are made for beside what they are: size, colours, output, quality. What is kept for one is not handed to another.
    pub(crate) made_for: u64,
}
impl std::fmt::Debug for CompPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "CompPlan({}, {} values, {} layers)", self.name, self.ir.vals.len(), self.ir.layers.len())
    }
}
impl CompPlan {
    /// The values in words (tests).
    pub fn dump(&self) -> Vec<String> {
        let one = |v: &Val| match &v.op {
            Op::Layer(i) => format!("layer {:?}", self.ir.layers[*i].placed.is_some()),
            Op::Px(p) => p.name.to_string(),
            Op::Xform(x) => format!("xform {:?} {:?}", x.filter, x.maps[0].0.map(|v| (v * 1000.0).round() / 1000.0)),
            Op::Blur(..) => "blur".into(),
            Op::Fx(e, _) => e.kind.clone(),
            Op::Empty => "empty".into(),
            _ => "other".into(),
        };
        self.ir
            .vals
            .iter()
            .enumerate()
            .map(|(i, v)| format!("{i}: {} of {:?} in {:?}{}", one(v), v.ins, v.rod, if i == self.out { " <- out" } else { "" }))
            .collect()
    }
    /// Everything in it that can change a pixel, for whoever keeps pictures (the identity of a plan); its layers (`layers`) and files (`files`)
    /// are asked for beside it. Without `moment` only what has to be done for it: graphs that say the same cost about the same.
    /// Taken apart field by field, without `..`: what is added does not compile until somebody has decided here.
    pub fn write(&self, moment: bool, out: &mut Vec<u8>) {
        let CompPlan { name: _, ir, out: at, space, warnings: _, fx, disk: _ /* (where a picture is kept, not what it is) */, made_for: _ /* (the plan says it) */ } = self;
        let Light { space, code, scene, clip } = space;
        out.extend(format!("{space:?} {code:?} {scene} {:?} {at} {fx:?}", clip.map(f64::to_bits)).as_bytes());
        let Ir { vals, layers, echoes, index: _ } = ir;
        out.extend([vals.len() as u64, layers.len() as u64, echoes.len() as u64].iter().flat_map(|n| n.to_le_bytes()));
        for v in vals {
            let Val { op, ins, u, mono, rod, hash: _ } = v;
            op.write(moment, out);
            out.push(*mono as u8);
            out.extend((ins.len() as u64).to_le_bytes());
            ins.iter().for_each(|i| out.extend((*i as u64).to_le_bytes()));
            if moment {
                out.extend((u.len() as u64).to_le_bytes());
                u.iter().flatten().for_each(|x| out.extend(x.to_bits().to_le_bytes()));
                rod.0.iter().for_each(|x| out.extend(x.to_bits().to_le_bytes()))
            }
        }
        for l in layers {
            let Source { layer: _, shown, data, placed, hash: _ } = l;
            out.push(*shown as u8 | (placed.is_some() as u8) << 1 | (*data as u8) << 2);
            if moment {
                placed.iter().flat_map(|m| m.0).for_each(|x| out.extend(x.to_bits().to_le_bytes()))
            }
        }
    }
    /// Files that nodes name (LUTs): a picture made of them is another one when they change.
    pub fn files(&self) -> Vec<String> {
        let mut v: Vec<String> = vec![];
        for x in &self.ir.vals {
            match &x.op {
                Op::Grade(g, _) => v.extend(g.nodes.iter().map(|n| n.lut.clone())),
                Op::Fx(f, _) => v.extend(schemas::video_fx(&f.kind).into_iter().flat_map(|s| s.defs).filter(|d| d.ty == ParamType::Str).map(|d| f.params.text(d.id).to_string())),
                Op::Crypto(p) => v.push(p.path.clone()),
                Op::Space(j) => v.extend(j.files.iter().cloned()),
                _ => {}
            }
        }
        v.retain(|f| !f.is_empty());
        v.sort();
        v.dedup();
        v
    }
    /// An OpenFX plug-in draws in it.
    pub fn openfx(&self) -> bool {
        self.ir.vals.iter().any(|v| matches!(&v.op, Op::Fx(f, _) if f.kind.starts_with(pn_model::plugins::OFX)))
    }
    /// Layers whose pictures it needs.
    pub fn layers(&self) -> impl Iterator<Item = &Arc<Layer>> {
        self.ir.layers.iter().map(|s| &s.layer).chain(&self.ir.echoes)
    }
    pub fn values(&self) -> usize {
        self.ir.vals.len()
    }
}
impl Plan {
    /// HDR video on an HDR output says itself how bright it is: it is converted, not rendered.
    pub(crate) fn video(&self, s: ColorSpace) -> bool {
        is_hdr(s) && is_hdr(self.out)
    }
    /// The light of a composition on a clip: scene light when anything in it is.
    pub(crate) fn comp_light(&self, g: &Comp) -> Light {
        let mut cameras = vec![];
        g.visit(&mut |n| {
            if let Some(m) = self.project.media.get(&n.media).filter(|_| n.kind == "media") {
                let s = space(m.color_space());
                if s.scene_referred() && !self.video(s) {
                    cameras.push(s.tf.sensor_clip().map(|c| c * (m.exposure as f64).exp2()))
                }
            }
        });
        let is = match g.light {
            CompLight::Scene => true,
            CompLight::Display => false,
            CompLight::Auto => !cameras.is_empty(),
        };
        if is {
            let s = ColorSpace { tf: Transfer::Linear, ..self.working };
            // white is where the camera clips, as on its clips; of several, where the last one does
            let clip = cameras.iter().flatten().copied().reduce(f64::max).filter(|_| cameras.iter().all(Option::is_some));
            Light { space: s, code: s, scene: true, clip }
        } else {
            Light::new(self.out, false, None)
        }
    }
    /// The light an effect's composition works in: that of the picture at its place in the stack.
    pub(crate) fn fx_light(&self, l: &Layer, f: &Effect) -> Light {
        let st = self.stages(l);
        let whole = st.out == OutStage::None && (l.pipeline.look.is_empty() || l.media.is_none());
        let painted = l.clip.fx.iter().take_while(|x| x.id != f.id).any(|x| x.enabled && fx::paints(&x.kind));
        let code = if whole || painted { self.out } else { st.node };
        let gain = l.media.as_ref().map_or(1.0, |m| (m.exposure as f64).exp2());
        let clip = l.src_space.tf.sensor_clip().filter(|_| l.media.is_some()).map(|c| c * gain);
        Light::new(code, code.scene_referred() && code != self.out, clip)
    }
}

// ------------------------------------------------------------------ running
/// Where a value lies: its picture and the frame pixels it covers.
#[derive(Clone)]
struct Pic {
    tex: Tex,
    rect: [i32; 4],
}
struct Run<'a, 'e> {
    r: &'a Renderer,
    env: &'a Env<'e>,
    plan: &'a CompPlan,
    l: &'a Layer,
    input: Option<&'a Tex>,
    /// Of a transition: the picture behind it.
    after: Option<&'a Tex>,
    want: Vec<Option<Area>>,
    pics: HashMap<Vid, Pic>,
    info: &'a mut RenderInfo,
    roots: HashSet<Vid>,
    kept: Vec<(u64, Pic, cache::Made)>,
    /// The frames each loader shows; None: one is not there.
    frames: HashMap<usize, Option<Vec<FrameRef>>>,
}
fn frame_rect(env: &Env) -> [i32; 4] {
    [0, 0, env.plan.opts.w as i32, env.plan.opts.h as i32]
}
/// The part of the frame that is wanted of compositions (`RenderOpts::roi`), in whole pixels.
fn part(env: &Env) -> Area {
    let frame = Area::of_pixels(frame_rect(env));
    let Some([x, y, w, h]) = env.plan.opts.roi else { return frame };
    let (fw, fh) = (frame.0[2], frame.0[3]);
    let a = Area::new((x as f64 * fw).floor(), (y as f64 * fh).floor(), ((x + w) as f64 * fw).ceil(), ((y + h) as f64 * fh).ceil()).cut(&frame);
    if a.is_empty() { frame } else { a }
}
impl Renderer {
    /// The picture of a graph over the whole frame, premultiplied, in the encoding of its `Light`.
    pub(crate) fn comp(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        plan: &CompPlan,
        l: &Layer,
        input: Option<&Tex>,
        info: &mut RenderInfo,
    ) -> Result<Tex> {
        self.comp_of(cmd, env, plan, l, [input, None], info)
    }
    /// The same of two pictures: a transition.
    pub(crate) fn comp_of(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        plan: &CompPlan,
        l: &Layer,
        [input, after]: [Option<&Tex>; 2],
        info: &mut RenderInfo,
    ) -> Result<Tex> {
        let _p = perf::scope("comp.encode");
        for w in &plan.warnings {
            info.warn("comp", format!("{}: {w}", plan.name))
        }
        networks::told(&env.plan.project, plan.ir.vals.iter().flat_map(|v| match &v.op {
            Op::Fx(f, _) => vec![networks::by_effect(&f.kind, &f.params)],
            Op::Grade(g, _) => g.nodes.iter().map(networks::by_node).collect(),
            _ => vec![],
        }), info);
        let (w, h) = (env.plan.opts.w as f64, env.plan.opts.h as f64);
        let frame = Area::new(0.0, 0.0, w, h);
        let want = plan.ir.regions(plan.out, frame, part(env), 1.0);
        let before = std::mem::replace(&mut info.complete, true);
        let interpreted = std::mem::take(&mut info.interpreted);
        let mut run = Run {
            r: self,
            env,
            plan,
            l,
            input,
            after,
            want,
            pics: HashMap::new(),
            info,
            roots: HashSet::new(),
            kept: vec![],
            frames: HashMap::new(),
        };
        run.plan_roots();
        let mut todo: Vec<Vid> = run.roots.iter().copied().collect();
        todo.sort_unstable();
        for v in todo {
            run.value(cmd, v)?
        }
        let out = run.whole(cmd, plan.out)?;
        // what lacks a frame or an effect is not what its name says, and what the interpreter drew is not, bit for bit, what is drawn a moment later
        if run.info.complete && run.info.undrawn.is_empty() && run.info.interpreted == 0 {
            let kept = std::mem::take(&mut run.kept);
            if !kept.is_empty() {
                cmd.on_done(move |t| {
                    if t.ok {
                        kept.into_iter().for_each(|(k, p, f)| cache::put(k, p.tex, p.rect, f))
                    }
                })
            }
        }
        info.complete &= before;
        info.interpreted += interpreted;
        Ok(out)
    }
}
impl Run<'_, '_> {
    fn val(&self, v: Vid) -> &Val {
        &self.plan.ir.vals[v]
    }
    fn inline(&self, v: Vid) -> bool {
        match &self.val(v).op {
            Op::Xform(x) => x.maps.len() <= 16,
            op => op.inline(),
        }
    }
    /// Values that are kept as pictures: what other than pixel operations make or read, what several kernels read, and the output.
    fn plan_roots(&mut self) {
        let kept: Vec<Vid> = self.plan.disk.iter().copied().filter(|v| self.want[*v].is_some()).collect();
        let needed: Vec<Vid> = (0..self.plan.ir.vals.len()).filter(|v| self.want[*v].is_some()).collect();
        let mut roots: HashSet<Vid> = HashSet::from([self.plan.out]);
        roots.extend(kept);
        for v in &needed {
            let x = self.val(*v);
            if !self.inline(*v) {
                roots.insert(*v);
                roots.extend(&x.ins)
            } else if matches!(x.op, Op::Xform(_)) {
                roots.extend(&x.ins)
            }
        }
        // constants and empty values are never worth a picture
        let trivial =
            |v: Vid| matches!(&self.val(v).op, Op::Empty) || matches!(&self.val(v).op, Op::Px(p) if self.val(v).ins.is_empty() && !p.pos);
        // read by more than one kernel
        loop {
            let mut readers: HashMap<Vid, HashSet<Vid>> = HashMap::new();
            let mut sizes: HashMap<Vid, (usize, HashSet<Vid>)> = HashMap::new();
            for root in &roots {
                if !self.inline(*root) {
                    continue;
                }
                let (mut seen, mut todo, mut leaves) = (HashSet::new(), vec![*root], HashSet::new());
                while let Some(v) = todo.pop() {
                    if !seen.insert(v) {
                        continue;
                    }
                    if v != *root {
                        readers.entry(v).or_default().insert(*root);
                        if roots.contains(&v) {
                            leaves.insert(v);
                            continue;
                        }
                    }
                    match &self.val(v).op {
                        Op::Xform(_) => {
                            leaves.insert(self.val(v).ins[0]);
                        }
                        _ => todo.extend(&self.val(v).ins),
                    }
                }
                sizes.insert(*root, (seen.len(), leaves));
            }
            let mut more: Vec<Vid> =
                readers.iter().filter(|(v, r)| r.len() > 1 && !roots.contains(v) && !trivial(**v)).map(|x| *x.0).collect();
            // kernels that got too big are cut at their largest part
            for (root, (n, leaves)) in &sizes {
                if *n > gen_::MAX_OPS || leaves.len() > gen_::MAX_LEAVES {
                    let weight = |v: Vid| -> usize {
                        let (mut seen, mut todo) = (HashSet::new(), vec![v]);
                        while let Some(x) = todo.pop() {
                            if seen.insert(x) && !roots.contains(&x) {
                                todo.extend(&self.val(x).ins)
                            }
                        }
                        seen.len()
                    };
                    let mut part = *root;
                    // down the heavy side until about half of it is left
                    while let Some(next) = self
                        .val(part)
                        .ins
                        .iter()
                        .copied()
                        .filter(|i| !roots.contains(i) && self.inline(*i) && !trivial(*i))
                        .max_by_key(|i| (weight(*i), *i))
                    {
                        part = next;
                        if weight(part) * 2 <= *n {
                            break;
                        }
                    }
                    if part != *root {
                        more.push(part)
                    }
                }
            }
            if more.is_empty() {
                break;
            }
            roots.extend(more)
        }
        roots.retain(|v| self.want[*v].is_some() && !(trivial(*v) && *v != self.plan.out));
        self.roots = roots;
    }
    fn rect(&self, v: Vid) -> [i32; 4] {
        // what looks around itself is made with what it looks at, or the rim of what is wanted would be that of a picture that ends there
        let reach = match &self.val(v).op {
            Op::Blur(x, y) => Some([(*x as f64 * 4.0).ceil() + 2.0, (*y as f64 * 4.0).ceil() + 2.0]),
            Op::Grow(r) => Some([r.abs() as f64 + 2.0; 2]),
            _ => None,
        };
        if let Some([x, y]) = reach {
            let f = frame_rect(self.env);
            let (w, h) = (f[2] as f64, f[3] as f64);
            let want = if v == self.plan.out { part(self.env) } else { self.want[v].unwrap_or(Area::EMPTY) };
            return want.grown(x, y).cut(&Area::new(-w, -h, w * 2.0, h * 2.0)).pixels();
        }
        // (it has pixels of its own)
        if let Op::Deep(f) = &self.val(v).op {
            return [0, 0, f.w as i32, f.h as i32];
        }
        if self.val(v).op.whole() {
            let frame = Area::of_pixels(frame_rect(self.env));
            return self.plan.ir.drawn(v, self.want[v].unwrap_or(frame), frame).pixels();
        }
        if v == self.plan.out {
            return part(self.env).pixels();
        }
        self.want[v].unwrap_or(Area::EMPTY).pixels()
    }
    /// The decoded frames a value is made of, in the order of its loaders.
    fn shown(&mut self, v: Vid) -> Option<Vec<FrameRef>> {
        let (mut seen, mut todo, mut layers) = (HashSet::new(), vec![v], vec![]);
        while let Some(v) = todo.pop() {
            if seen.insert(v) {
                if let Op::Layer(i) = self.val(v).op {
                    layers.push(i)
                }
                todo.extend(&self.val(v).ins)
            }
        }
        layers.sort_unstable();
        layers.dedup();
        let env = self.env;
        let mut out = vec![];
        for i in layers {
            let plan = self.plan;
            let of = self.frames.entry(i).or_insert_with(|| {
                let l = &plan.ir.layers[i].layer;
                let mut needs = vec![];
                // (which of them it is made of is part of what it is)
                if let Some(f) = l.sharp.and_then(|x| env.plan.wishes.get(x.wish)).and_then(|w| env.frames.frame(w)) {
                    return Some(vec![f]);
                }
                if let Content::Frame { need, blend } = &l.content {
                    needs.push(*need);
                    needs.extend(blend.map(|b| b.0))
                }
                needs.extend(l.near.iter().map(|n| n.1));
                for w in &l.woven {
                    needs.push(w.need);
                    needs.extend(w.near.into_iter().flat_map(|n| [n.0, n.1]))
                }
                needs.iter().map(|n| env.frames.frame(&env.plan.needs[*n])).collect()
            });
            out.extend(of.as_ref()?.iter().cloned())
        }
        Some(out)
    }
    fn value(&mut self, cmd: &mut Cmd, v: Vid) -> Result<()> {
        let rect = self.rect(v);
        if rect[2] <= 0 || rect[3] <= 0 {
            return Ok(());
        }
        let key = self.val(v).hash.map(|h| hash64(bytemuck::cast_slice(&rect), hash64(&self.plan.made_for.to_le_bytes(), h)));
        let from = key.and_then(|_| self.shown(v));
        let key = key.filter(|_| from.is_some());
        if let Some((tex, rect)) = key.zip(from.as_deref()).and_then(|(k, f)| cache::get(k, f)) {
            cmd.keep(tex.clone());
            self.pics.insert(v, Pic { tex, rect });
            return Ok(());
        }
        // a picture that is kept on disk: what it was made of is in its name
        let file = self.plan.disk.contains(&v).then(|| key.and_then(|k| disk::name(k, from.as_deref().unwrap_or_default(), self.plan, v))).flatten();
        if let Some(tex) = file.and_then(|n| disk::get(n, rect, self.env.q)) {
            self.info.from_disk += 1;
            self.pics.insert(v, Pic { tex, rect });
            return Ok(());
        }
        let x = self.val(v).clone();
        let mono = x.mono;
        let f = if mono { fmt::R16F } else { fmt::RGBA16F };
        let tex = match &x.op {
            Op::Px(_) | Op::Empty => self.program(cmd, v, rect, f)?,
            Op::Xform(_) if self.inline(v) => self.program(cmd, v, rect, f)?,
            Op::Xform(_) => self.program(cmd, v, rect, f)?,
            Op::Layer(i) => self.layer(cmd, *i)?,
            Op::Input(e) => self.input(cmd, *e)?,
            Op::Blur(sx, sy) => {
                let t = self.over(cmd, x.ins[0], rect, true)?;
                let mut c = Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space);
                blur::gaussian_edge(&mut c, &t, *sx, *sy, blur::Edge::Transparent)?
            }
            Op::Grow(r) => {
                let t = self.over(cmd, x.ins[0], rect, true)?;
                keyer::grow(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), &t, *r)?
            }
            Op::Raster(j) => raster::draw(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), j, rect)?,
            Op::Particles(c) => {
                let pictures = x.ins.iter().map(|i| self.whole(cmd, *i)).collect::<Result<Vec<_>>>()?;
                cloud::draw(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), c, rect, &pictures)?
            }
            Op::Space(j) => {
                let pictures = x.ins.iter().map(|i| self.whole(cmd, *i)).collect::<Result<Vec<_>>>()?;
                crate::three::draw(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), j, rect, &pictures)?
            }
            Op::Fill => {
                let t = self.over(cmd, x.ins[0], rect, false)?;
                fx::filled(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), t)?
            }
            Op::Key(u) => {
                let mut next = x.ins.iter().skip(1).copied();
                let mut at = |run: &mut Self, cmd: &mut Cmd, on: f32| -> Result<Option<Tex>> {
                    if on < 0.5 {
                        return Ok(None);
                    }
                    let Some(v) = next.next() else { return Ok(None) };
                    run.over(cmd, v, rect, false).map(Some)
                };
                let image = self.over(cmd, x.ins[0], rect, false)?;
                let plate = at(self, cmd, u.has[0])?;
                let core = at(self, cmd, u.has[1])?;
                let garbage = at(self, cmd, u.has[2])?;
                let background = at(self, cmd, u.has[3])?;
                let i = keyer::Inputs {
                    image: &image,
                    plate: plate.as_ref(),
                    core: core.as_ref(),
                    garbage: garbage.as_ref(),
                    background: background.as_ref(),
                };
                keyer::key(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), u, &i)?
            }
            Op::Wand(w) => {
                let t = self.over(cmd, x.ins[0], rect, false)?;
                keyer::wand(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), w, &t)?
            }
            Op::Plate(u) => {
                let image = self.over(cmd, x.ins[0], rect, false)?;
                let garbage = match x.ins.get(1) {
                    Some(g) => Some(self.over(cmd, *g, rect, false)?),
                    None => None,
                };
                keyer::plate_picture(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), u, &image, garbage.as_ref())?
            }
            Op::Fx(e, t) => {
                let input = self.over(cmd, x.ins[0], rect, false)?;
                let l = Layer { local_t: *t, ..Layer::flat(self.env.plan) };
                fx::apply(self.r, cmd, self.env, &l, e, &input, self.plan.space.space, Some(vec![]), None, self.info).unwrap_or_else(|err| {
                    self.info.warn("comp", format!("{}: {err:#}", e.kind));
                    input
                })
            }
            Op::Grade(g, t) => self.grades(cmd, x.ins[0], g, *t, rect)?,
            Op::Kern(k) => self.kern(cmd, &x, k, rect, f)?,
            Op::Deep(f) => {
                let pictures = x.ins.iter().map(|i| self.whole(cmd, *i)).collect::<Result<Vec<_>>>()?;
                deep::drawn(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), f, &pictures)?
            }
            Op::Flow(j) => {
                let pictures = x.ins.iter().map(|i| self.whole(cmd, *i)).collect::<Result<Vec<_>>>()?;
                flow::run(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), j, &pictures)?
            }
            Op::Crypto(p) => match crypto::mask(p, rect, frame_rect(self.env), self.env.q) {
                Ok(t) => t,
                Err(e) => {
                    self.info.warn("comp", format!("{}: {e:#}", p.path));
                    self.program(cmd, v, rect, f)?
                }
            },
        };
        self.info.passes += 1;
        self.info.nodes_made += self.plan.disk.contains(&v) as u32;
        if let Some(n) = file {
            if self.info.interpreted == 0 {
                disk::put(cmd, n, &tex, rect, self.env.q)
            }
        } else if self.plan.disk.contains(&v) && key.is_none() {
            self.info.warn("comp", "a node is not kept on disk: it shows the picture of the clip it is an effect of, or a file that can change unseen".into())
        }
        if let Some(k) = key.filter(|_| !matches!(x.op, Op::Input(_)) && cache::worth(key.unwrap_or(0))) {
            self.kept.push((k, Pic { tex: tex.clone(), rect }, cache::made_of(from.as_deref().unwrap_or_default())))
        }
        self.pics.insert(v, Pic { tex, rect });
        Ok(())
    }
    /// A kernel with its pictures as they lie, each with its place.
    fn kern(&mut self, cmd: &mut Cmd, x: &Val, k: &Kern, rect: [i32; 4], f: Fmt) -> Result<Tex> {
        let row = |r: [i32; 4]| r.map(|v| v as f32);
        let mut u = vec![row(rect)];
        let mut ins = vec![];
        let want = Area::of_pixels(rect);
        for i in &x.ins {
            let pic = match self.pics.get(i).cloned() {
                Some(p) => p,
                // a constant, or nothing: where it is looked at
                None => {
                    let r = k.reach.unwrap_or(0.0);
                    let at = if k.reach.is_some() { want.grown(r, r).pixels() } else { frame_rect(self.env) };
                    Pic { tex: self.over(cmd, *i, at, false)?, rect: at }
                }
            };
            let rod = self.val(*i).rod;
            u.push(row(pic.rect));
            u.push(if k.frame { row(frame_rect(self.env)) } else { rod.0.map(|v| v.clamp(-1e6, 1e6) as f32) });
            ins.push(pic)
        }
        let out = self.env.q.texture(rect[2] as u32, rect[3] as u32, f);
        if let Some(code) = &k.code {
            let Ok(p) = &**code else { bail!("a program that is not sound") };
            u.extend(&x.u);
            let t: Vec<Tex> = ins.into_iter().map(|p| p.tex).collect();
            dispatch(cmd, &gen_::custom(p)?, "comp.custom", &out, &t, &u, &[]);
            return Ok(out);
        }
        let lib = gen_::nodes()?;
        if k.name == "kn_disc" {
            // sums along the rows of all that is looked at, then the discs
            let r = k.reach.unwrap_or(0.0).ceil() as i32 + 1;
            let at = [rect[0] - r, rect[1] - r, rect[2] + 2 * r, rect[3] + 2 * r];
            let pso = gpu().compute_pipeline(&lib, "kn_rows", &[])?;
            let head = [row(at), u[1], u[2]];
            let (fold, sum) = (gpu().compute_pipeline(&lib, "kn_fold", &[])?, gpu().compute_pipeline(&lib, "kn_sum", &[])?);
            let mut summed = |rows: i32| {
                let t = self.env.q.texture(at[2] as u32, (at[3] + rows - 1) as u32 / rows as u32, fmt::RGBA32F);
                let mut from = ins[0].tex.clone();
                if rows > 1 {
                    from = self.env.q.texture(t.width(), t.height(), fmt::RGBA32F);
                    dispatch(cmd, &fold, "comp.fold", &from, &[ins[0].tex.clone()], &head, &[k.lits[1], rows])
                }
                cmd.compute("comp.rows", |e| {
                    e.pipeline(if rows > 1 { &sum } else { &pso });
                    e.tex(0, &t);
                    e.tex(4, &from);
                    if rows == 1 {
                        e.data(0, &head);
                        e.data(2, &[k.lits[1], 0, 0, 0, 0, 0, 0, 0])
                    }
                    e.dispatch(1, t.height() as usize)
                });
                t
            };
            // rows of a large disc together: some thirty chords of it; where the radius is another at every pixel both
            let rows = (x.u[0][0] / 16.0).ceil().max(1.0) as i32;
            let many = summed(rows);
            let sums = if rows > 1 && k.lits[0] != 0 { summed(1) } else { many.clone() };
            let (m, lies) = match ins.get(1) {
                Some(p) => (p.tex.clone(), row(p.rect)),
                None => (fx::dummy2(), [0.0; 4]),
            };
            let nums = [row(rect), row(at), x.u[0], lies];
            dispatch(cmd, &gpu().compute_pipeline(&lib, "kn_disc", &[])?, "comp.disc", &out, &[sums, m, many], &nums, &[k.lits[0], rows]);
            self.info.passes += 1;
            return Ok(out);
        }
        u.extend(&x.u);
        let t: Vec<Tex> = ins.into_iter().map(|p| p.tex).collect();
        if k.name.starts_with("kn_rank") {
            // in tiles of 16 x 16 or 8 x 8 pixels that lie as far apart as their places
            let tile: usize = if k.name == "kn_rank" { 16 } else { 8 };
            let pso = gpu().compute_pipeline(&lib, k.name, &[])?;
            ensure!(pso.max >= tile * tile, "a rank does not fit into a tile");
            let st = (x.u[0][2] as usize).max(1);
            let groups = |n: u32| (n as usize).div_ceil(tile * st) * st;
            let mut l = k.lits.clone();
            l.resize(8, 0);
            cmd.compute("comp.rank", |e| {
                e.pipeline(&pso);
                e.tex(0, &out);
                e.tex(4, &t[0]);
                e.data(0, &u);
                e.data(2, &l);
                e.dispatch_groups(groups(out.width()), groups(out.height()), tile, tile)
            });
            return Ok(out);
        }
        let lits = if k.lits.is_empty() { vec![0] } else { k.lits.clone() };
        dispatch(cmd, &gpu().compute_pipeline(&lib, k.name, &[])?, "comp.kernel", &out, &t, &u, &lits);
        Ok(out)
    }
    /// A value over exactly this region (what lies outside of where it is kept is zero). `pad`: filters may look one pixel further.
    fn over(&mut self, cmd: &mut Cmd, v: Vid, rect: [i32; 4], _pad: bool) -> Result<Tex> {
        if let Some(p) = self.pics.get(&v).filter(|p| p.rect == rect) {
            return Ok(p.tex.clone());
        }
        let f = if self.val(v).mono { fmt::R16F } else { fmt::RGBA16F };
        let mut u = vec![[rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32]];
        let tex = match self.pics.get(&v).cloned() {
            Some(p) => {
                u.push(offset(rect, p.rect));
                let t = self.env.q.texture(rect[2] as u32, rect[3] as u32, f);
                dispatch(cmd, &gpu().compute_pipeline(&gen_::single()?, "one_copy", &[])?, "comp.copy", &t, &[p.tex], &u, &[]);
                self.info.passes += 1;
                t
            }
            // a constant, or nothing
            None => self.program(cmd, v, rect, f)?,
        };
        Ok(tex)
    }
    fn whole(&mut self, cmd: &mut Cmd, v: Vid) -> Result<Tex> {
        let rect = frame_rect(self.env);
        self.over(cmd, v, rect, false)
    }
    fn layer(&mut self, cmd: &mut Cmd, i: usize) -> Result<Tex> {
        let s = self.plan.ir.layers[i].clone();
        let (plan, l) = (self.env.plan, &*s.layer);
        let light = self.plan.space;
        if s.data {
            let Some(pic) = self.r.layer_unshown(cmd, self.env, l, self.info)? else { return fx::solid(&mut Ctx::new(cmd, self.env, self.l.local_t, light.space), [0.0; 4]) };
            return Ok(pic);
        }
        let nothing = |run: &Self, cmd: &mut Cmd| fx::solid(&mut Ctx::new(cmd, run.env, run.l.local_t, light.space), [0.0; 4]);
        if !s.shown {
            let Some(pic) = self.r.layer_unshown(cmd, self.env, l, self.info)? else { return nothing(self, cmd) };
            let node = plan.stages(l).node;
            return self.decoded(cmd, &pic, node);
        }
        let Some(tex) = self.r.layer_alone(cmd, self.env, l, self.info)? else { return nothing(self, cmd) };
        if !light.scene && light.code == plan.out {
            return self.decoded(cmd, &tex, plan.out);
        }
        // as the output stage of the clip would show it
        let mut c = Ctx::new(cmd, self.env, self.l.local_t, light.space);
        let t = fx::unrendered(&mut c, self.l, &tex)?;
        self.info.passes += 1;
        Ok(t)
    }
    fn input(&mut self, cmd: &mut Cmd, echo: Option<usize>) -> Result<Tex> {
        let code = self.plan.space.code;
        let tex = match echo {
            None => self.input.cloned(),
            Some(AFTER) => self.after.cloned(),
            Some(i) => {
                let l = self.plan.ir.echoes[i].clone();
                let fx = self.plan.fx.unwrap_or(0);
                self.r.layer_before(cmd, self.env, &l, fx, self.info)?
            }
        };
        match tex {
            Some(t) => self.decoded(cmd, &t, code),
            None => fx::solid(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), [0.0; 4]),
        }
    }
    /// Premultiplied code values of `from` -> light of the graph.
    fn decoded(&mut self, cmd: &mut Cmd, t: &Tex, from: ColorSpace) -> Result<Tex> {
        let out = self.env.q.texture(t.width(), t.height(), fmt::RGBA16F);
        let (rows, kind) = decode_rows(from, self.plan.space.space);
        let mut u = vec![[0.0, 0.0, t.width() as f32, t.height() as f32], [0.0; 4]];
        u.extend(rows);
        dispatch(cmd, &gpu().compute_pipeline(&gen_::nodes()?, "kn_decode", &[])?, "comp.decode", &out, std::slice::from_ref(t), &u, &[kind]);
        self.info.passes += 1;
        Ok(out)
    }
    /// A grading node over a region. What grades makes pictures of the size of the frame: what is larger is made of several, which overlap where the
    /// grade looks around itself.
    fn grades(&mut self, cmd: &mut Cmd, v: Vid, g: &Arc<Grade>, t: Time, rect: [i32; 4]) -> Result<Tex> {
        let f = frame_rect(self.env);
        if rect == f {
            let input = self.whole(cmd, v)?;
            return self.grade(cmd, input, g, t);
        }
        let around = |id: &str| schemas::node().def(id).is_some_and(|d| ["detail", "nr", "qualifier", "key", "window"].contains(&d.group));
        let wide = g.nodes.iter().any(|n| n.params.iter().any(|x| around(&x.id)));
        let edge = |n: i32| if wide { n / 4 } else { 0 };
        let (mx, my) = (edge(f[2]), edge(f[3]));
        let (sx, sy) = ((f[2] - 2 * mx).max(1), (f[3] - 2 * my).max(1));
        let out = self.env.q.texture(rect[2] as u32, rect[3] as u32, fmt::RGBA16F);
        let from = |at: i32, step: i32| at.div_euclid(step);
        for j in from(rect[1], sy)..=from(rect[1] + rect[3] - 1, sy) {
            for i in from(rect[0], sx)..=from(rect[0] + rect[2] - 1, sx) {
                let tile = [i * sx - mx, j * sy - my, f[2], f[3]];
                let input = self.over(cmd, v, tile, false)?;
                let done = self.grade(cmd, input, g, t)?;
                // its inner part, into its place
                let at = [(rect[0] - tile[0]) as f32, (rect[1] - tile[1]) as f32, 0.0, 0.0];
                let u = vec![[0.0; 4], at, [mx as f32, my as f32, (mx + sx) as f32, (my + sy) as f32]];
                dispatch(cmd, &gpu().compute_pipeline(&gen_::single()?, "one_tile", &[])?, "comp.tile", &out, &[done], &u, &[]);
                self.info.passes += 1
            }
        }
        Ok(out)
    }
    /// A grading node over one frame: through the working space and back.
    fn grade(&mut self, cmd: &mut Cmd, input: Tex, g: &Arc<Grade>, t: Time) -> Result<Tex> {
        let plan = self.env.plan;
        let light = self.plan.space;
        let working = if light.scene { plan.working } else { light.code };
        let (w, h) = (input.width(), input.height());
        let code = self.env.q.texture(w, h, fmt::RGBA16F);
        // into the gamut of the working space, then its curve
        let (rows, _) = decode_rows(light.space, ColorSpace { tf: Transfer::Linear, ..working });
        let mid = self.env.q.texture(w, h, fmt::RGBA16F);
        let mut u = vec![[0.0, 0.0, w as f32, h as f32], [0.0; 4]];
        u.extend(rows);
        dispatch(cmd, &gpu().compute_pipeline(&gen_::nodes()?, "kn_decode", &[])?, "comp.grade", &mid, &[input], &u, &[0]);
        let (rows, kind) = encode_rows(working);
        let mut u = vec![[0.0, 0.0, w as f32, h as f32], [0.0; 4]];
        u.extend(rows);
        dispatch(cmd, &gpu().compute_pipeline(&gen_::nodes()?, "kn_encode", &[])?, "comp.grade", &code, &[mid], &u, &[kind]);
        let l = Layer {
            grade: Some(g.clone()),
            local_t: t,
            src_space: working,
            stages: Some(Stages { node: working, convert: false, out: OutStage::None }),
            ..Layer::flat(plan)
        };
        let tex = self.r.graded(cmd, self.env, &l, Prepared::picture(plan, code), self.info)?;
        self.info.passes += 3;
        self.decoded(cmd, &tex, working)
    }
    /// The kernel of a value: everything up to what is kept as a picture.
    fn program(&mut self, cmd: &mut Cmd, v: Vid, rect: [i32; 4], f: Fmt) -> Result<Tex> {
        let mut b = Fuse {
            steps: vec![],
            rows: vec![],
            u: vec![[rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32]],
            leaves: vec![],
            at: HashMap::new(),
        };
        self.fuse(cmd, &mut b, v, v, rect)?;
        let p = Program { steps: b.steps, leaves: b.leaves.len(), rows: b.rows };
        let out = self.env.q.texture(rect[2] as u32, rect[3] as u32, f);
        let exact = self.env.plan.opts.exact;
        match gen_::kernel(&p, exact) {
            Some(k) => {
                dispatch(cmd, &k, "comp.kernel", &out, &b.leaves, &b.u, &[]);
                self.info.jit = true
            }
            None => {
                self.info.interpreted += 1;
                one_by_one(cmd, self.env.q, &p, &b.leaves, &b.u, rect, &out)?
            }
        }
        Ok(out)
    }
    fn fuse(&mut self, cmd: &mut Cmd, b: &mut Fuse, v: Vid, root: Vid, rect: [i32; 4]) -> Result<usize> {
        if let Some(i) = b.at.get(&v) {
            return Ok(*i);
        }
        let x = self.val(v).clone();
        let step = if let Some(p) = self.pics.get(&v).filter(|_| v != root) {
            b.rows.push(b.u.len());
            b.u.push(offset(rect, p.rect));
            let leaf = b.leaf(&p.tex);
            Step::Read(leaf)
        } else {
            match &x.op {
                Op::Xform(f) => {
                    let Some(p) = self.pics.get(&x.ins[0]).cloned() else {
                        // what moves is empty or one colour
                        return self.fuse(cmd, b, x.ins[0], root, rect);
                    };
                    let (tex, taps) = self.reduced(cmd, f, &p, rect)?;
                    let leaf = b.leaf(&tex);
                    b.rows.push(b.u.len());
                    b.u.push([p.rect[0] as f32, p.rect[1] as f32, p.rect[2] as f32, p.rect[3] as f32]);
                    let rod = self.val(x.ins[0]).rod.cut(&Area::new(0.0, 0.0, 1e6, 1e6));
                    let frame = frame_rect(self.env);
                    let d = if rod.0[2] >= 1e6 || rod.is_empty() { Area::of_pixels(frame).0 } else { rod.0 };
                    b.u.push(d.map(|v| v as f32));
                    for m in &f.maps {
                        let k = m.0;
                        b.u.extend([
                            [k[0] as f32, k[1] as f32, k[2] as f32, 0.0],
                            [k[3] as f32, k[4] as f32, k[5] as f32, 0.0],
                            [k[6] as f32, k[7] as f32, k[8] as f32, 0.0],
                        ])
                    }
                    Step::Sample(leaf, f.edge, f.filter, f.maps.len(), taps)
                }
                Op::Px(p) => {
                    let mut ins = vec![];
                    for i in &x.ins {
                        ins.push(self.fuse(cmd, b, *i, root, rect)?)
                    }
                    b.rows.push(b.u.len());
                    b.u.extend(&x.u);
                    Step::Px(*p, ins)
                }
                _ => {
                    // a part that was not wanted anywhere: nothing
                    b.rows.push(b.u.len());
                    Step::Zero
                }
            }
        };
        b.steps.push(step);
        b.at.insert(v, b.steps.len() - 1);
        Ok(b.steps.len() - 1)
    }
    /// A picture small enough for few samples per pixel, and how many (per axis) those are.
    fn reduced(&mut self, cmd: &mut Cmd, f: &Xf, p: &Pic, rect: [i32; 4]) -> Result<(Tex, usize)> {
        // input pixels per output pixel in the middle of the region
        let c = [rect[0] as f64 + rect[2] as f64 * 0.5, rect[1] as f64 + rect[3] as f64 * 0.5];
        let at = |x: f64, y: f64| {
            let q = f.maps[0].apply([x, y, 1.0]);
            [q[0] / q[2], q[1] / q[2]]
        };
        let (o, dx, dy) = (at(c[0], c[1]), at(c[0] + 1.0, c[1]), at(c[0], c[1] + 1.0));
        let s = (dx[0] - o[0]).hypot(dx[1] - o[1]).max((dy[0] - o[0]).hypot(dy[1] - o[1]));
        let s = if s.is_finite() { s } else { 1.0 };
        if f.filter == 3 || s <= 1.05 {
            return Ok((p.tex.clone(), 1));
        }
        let (mut t, mut s) = (p.tex.clone(), s);
        while s > 5.0 && t.width() > 4 && t.height() > 4 {
            t = blur::down2(&mut Ctx::new(cmd, self.env, self.l.local_t, self.plan.space.space), &t)?;
            s *= 0.5
        }
        Ok((t, (s.ceil() as usize).clamp(2, 6)))
    }
}
/// The same without a kernel, to the bit: every step as a pass. What one hands to the next is as exact as in the kernel.
fn one_by_one(cmd: &mut Cmd, q: &Queue, p: &Program, leaves: &[Tex], u: &[Row], rect: [i32; 4], out: &Tex) -> Result<()> {
    let lib = gen_::single()?;
    let last = p.steps.len() - 1;
    // a picture that nobody reads any more is drawn over by the next step: what a frame holds is what is read at one time, not one for every step
    let mut until = vec![0; p.steps.len()];
    for (i, s) in p.steps.iter().enumerate() {
        if let Step::Px(_, ins) = s {
            ins.iter().for_each(|k| until[*k] = i)
        }
    }
    let (mut done, mut free): (Vec<Option<Tex>>, Vec<Tex>) = (vec![], vec![]);
    for (i, (s, row)) in p.steps.iter().zip(&p.rows).enumerate() {
        let t = match free.pop() {
            _ if i == last => out.clone(),
            Some(t) => t,
            None => q.texture(rect[2] as u32, rect[3] as u32, fmt::RGBA32F),
        };
        let head = u[0];
        let lits = |l: &[i32]| {
            let mut l = l.to_vec();
            l.resize(8, 0);
            l[7] = (i != last) as i32;
            l
        };
        match s {
            Step::Zero => {
                let k = gpu().compute_pipeline(&lib, "one_px_color", &[])?;
                dispatch(cmd, &k, "comp.zero", &t, &[], &[head, [0.0; 4]], &lits(&[]))
            }
            Step::Read(l) => {
                let k = gpu().compute_pipeline(&lib, "one_px_finite", &[])?;
                let k = if i == last { k } else { gpu().compute_pipeline(&lib, "one_copy", &[])? };
                dispatch(cmd, &k, "comp.read", &t, &[leaves[*l].clone()], &[head, u[*row]], &lits(&[]))
            }
            Step::Sample(l, edge, filt, n, taps) => {
                let k = gpu().compute_pipeline(&lib, "one_xf", &[])?;
                let mut x = vec![head];
                x.extend(&u[*row..*row + 2 + 3 * n]);
                dispatch(cmd, &k, "comp.sample", &t, &[leaves[*l].clone()], &x, &lits(&[*edge, *filt, *n as i32, *taps as i32]))
            }
            Step::Px(px, ins) => {
                let Some(d) = gen_::def(px.name) else { bail!("no operation {}", px.name) };
                let k = gpu().compute_pipeline(&lib, &format!("one_{}", px.name), &[])?;
                let mut x = vec![head];
                x.extend(std::iter::repeat_n([0.0f32; 4], d.1));
                x.extend(&u[*row..(*row + 8).min(u.len())]);
                let ins: Vec<Tex> = ins.iter().filter_map(|i| done[*i].clone()).collect();
                dispatch(cmd, &k, "comp.single", &t, &ins, &x, &lits(&px.lits))
            }
        }
        done.push(Some(t));
        free.extend(done.iter_mut().zip(&until).take(i).filter(|x| *x.1 <= i).filter_map(|x| x.0.take()))
    }
    Ok(())
}
struct Fuse {
    steps: Vec<Step>,
    rows: Vec<usize>,
    u: Vec<Row>,
    leaves: Vec<Tex>,
    at: HashMap<Vid, usize>,
}
impl Fuse {
    fn leaf(&mut self, t: &Tex) -> usize {
        if let Some(i) = self.leaves.iter().position(|x| x.ptr_eq(t)) {
            return i;
        }
        self.leaves.push(t.clone());
        self.leaves.len() - 1
    }
}
/// Pixel of the output region -> pixel of a picture.
fn offset(out: [i32; 4], pic: [i32; 4]) -> Row {
    [(out[0] - pic[0]) as f32, (out[1] - pic[1]) as f32, 0.0, 0.0]
}
fn tf_rows(t: Transfer) -> (Vec<Row>, i32) {
    let tf: Tf = t.into();
    let raw: [f32; 12] = bytemuck::cast(tf);
    (raw.as_chunks::<4>().0.to_vec(), tf.kind as i32)
}
fn decode_rows(from: ColorSpace, to: ColorSpace) -> (Vec<Row>, i32) {
    let (mut rows, kind) = tf_rows(from.tf);
    let m = if from.gamut == to.gamut { Mat3::ID } else { from.gamut.to(to.gamut) };
    rows.extend((0..3).map(|i| m.row(i)).map(|r| [r[0] as f32, r[1] as f32, r[2] as f32, 0.0]));
    (rows, kind)
}
pub(crate) fn encode_rows(to: ColorSpace) -> (Vec<Row>, i32) {
    tf_rows(to.tf)
}
fn dispatch(cmd: &mut Cmd, k: &ComputePso, label: &str, out: &Tex, ins: &[Tex], u: &[Row], lits: &[i32]) {
    cmd.compute(label, |e| {
        e.pipeline(k);
        e.tex(0, out);
        for (i, t) in ins.iter().enumerate() {
            e.tex(4 + i, t)
        }
        e.data(0, u);
        let mut l = lits.to_vec();
        l.resize(8, 0);
        e.data(2, &l);
        e.dispatch(out.width() as usize, out.height() as usize);
    });
}
/// The picture of a composition that is an effect.
pub(crate) fn apply(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, input: &Tex, info: &mut RenderInfo) -> Result<Tex> {
    let Some((_, plan)) = l.comps.iter().find(|c| c.0 == f.id) else { bail!("its composition is not in the project") };
    r.comp(cmd, env, plan, l, Some(input), info)
}
/// Where an effect works: the outlines it is limited to, as a picture of the frame. They lie on the picture of their clip; `lies` is where that is in the
/// frame (its own width for as many lines as the frame has, and the way from its own pixels to those of the frame).
pub(crate) fn effect_mask(c: &mut Ctx, f: &Effect, lies: Option<(f64, Mat3)>) -> Result<Option<Tex>> {
    if f.masks.iter().all(|m| m.off) {
        return Ok(None);
    }
    let (w, h) = c.size();
    let size = [lies.as_ref().map_or(w as f64, |l| l.0), h as f64];
    let s = schemas::window();
    let p = fx::P::new(s, &f.mask_params, c.t);
    let mid = f.outlines_middle(c.t).map_or([0.0; 2], |m| [m[0] as f64 * size[0], m[1] as f64 * size[1]]);
    let (d, k, r) = (p.v("track_pos"), p.f("track_scale") as f64, p.rad("track_rotation") as f64);
    let tr = |x: f64, y: f64| Mat3([1., 0., x, 0., 1., y, 0., 0., 1.]);
    let m = tr(mid[0] + d[0] as f64 * size[0], mid[1] + d[1] as f64 * size[1])
        .mul(&Mat3([r.cos() * k, -r.sin() * k, 0., r.sin() * k, r.cos() * k, 0., 0., 0., 1.]))
        .mul(&tr(-mid[0], -mid[1]));
    let mut px = h as f64 / 1080.0;
    let m = match lies {
        Some((_, to)) => {
            // soft bands are as wide as they are on the picture
            let at = |x: f64, y: f64| {
                let q = to.apply([mid[0] + x, mid[1] + y, 1.0]);
                [q[0] / q[2], q[1] / q[2]]
            };
            let (o, a, b) = (at(0.0, 0.0), at(0.5, 0.0), at(0.0, 0.5));
            px *= (4.0 * ((a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]))).abs().sqrt();
            to.mul(&m)
        }
        None => m,
    };
    let mut ir = Ir::default();
    let out = build::outlines(&mut ir, &f.masks, c.t, size, px * k, &m, (0.0, 0.0, false));
    let rect = [0, 0, w as i32, h as i32];
    // a chain of coverages: drawn one after the other
    let mut pics: HashMap<Vid, Tex> = HashMap::new();
    let lib = gen_::single()?;
    for v in 0..=out {
        let x = &ir.vals[v];
        let t = match &x.op {
            Op::Raster(j) => raster::draw(c, j, rect)?,
            Op::Px(p) => {
                let Some(d) = gen_::def(p.name) else { continue };
                let out = c.tex(w, h, fmt::R16F);
                let mut u = vec![[0.0, 0.0, w as f32, h as f32]];
                u.extend(std::iter::repeat_n([0.0f32; 4], d.1));
                u.extend(&x.u);
                u.resize(u.len() + 8, [0.0; 4]);
                let ins: Vec<Tex> = x.ins.iter().filter_map(|i| pics.get(i).cloned()).collect();
                dispatch(c.cmd, &gpu().compute_pipeline(&lib, &format!("one_{}", p.name), &[])?, "fx.mask", &out, &ins, &u, &p.lits);
                out
            }
            _ => continue,
        };
        pics.insert(v, t);
    }
    Ok(pics.remove(&out))
}
pub(crate) fn warm() -> Result<()> {
    gen_::single()?;
    gen_::nodes()?;
    keyer::M.lib()?;
    raster::M.lib().map(|_| ())
}

#[cfg(test)]
mod tests;
