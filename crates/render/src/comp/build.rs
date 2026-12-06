//! From a graph at a moment to values (`ir`): parameters are evaluated, time nodes ask for other times, transforms concatenate, frames are asked for.
use super::ir::*;
use super::keyer::KeyU;
use super::outline::{self, Cap, Join, Line, P as Pt, Stroke};
use super::raster::{Job, Part};
use super::shapes::Geo;
use super::{CompPlan, Light};
use crate::fx::P;
use crate::*;
use pn_model::comp_kinds::PortType;
use pn_model::links::{Eval, User};
use pn_model::vector::{ShapeOp, VShape};
use std::borrow::Cow;

#[path = "more.rs"]
mod more;
#[path = "stream.rs"]
mod stream;
#[path = "space.rs"]
mod space;
#[path = "flow_nodes.rs"]
mod flow_nodes;
#[path = "deep_nodes.rs"]
mod deep_nodes;

/// A node of a graph inside of the composition (0) or of one of its groups, at a time.
type Key = (usize, Id, Time);
/// A graph and the group that holds it.
struct Scope<'a> {
    graph: &'a Comp,
    parent: Option<(usize, &'a CompNode)>,
}
/// What a composition is made for.
pub(crate) struct For<'a> {
    pub clip: &'a ClipRef,
    /// The effect it is, None: the picture of the clip.
    pub fx: Option<&'a Effect>,
    pub seq_t: Time,
    pub depth: u32,
    pub space: Light,
    /// For an effect that looks at other frames: no further looking around.
    pub echo: bool,
    /// It is a transition: its inputs are the picture before and the one after.
    pub sides: bool,
}
struct Build<'a, 'p> {
    plan: &'p mut Plan,
    of: &'a For<'a>,
    tr: &'a TrackRef,
    eval: Option<Eval<'a>>,
    comp: &'a Comp,
    user: User<'a>,
    scopes: Vec<Scope<'a>>,
    memo: HashMap<Key, Vid>,
    /// What shape nodes make.
    geo: HashMap<Key, Arc<Geo>>,
    ir: Ir,
    warnings: Vec<String>,
    /// Frame size, px per px@1080.
    w: f64,
    h: f64,
    px: f64,
    frame: Area,
    /// Comp time of one frame of the timeline.
    step: Time,
    /// Everything that changes what is drawn besides the graph.
    seed: u64,
    echo_at: Vec<Time>,
    /// Values of nodes whose pictures are kept on disk.
    disk: HashSet<Vid>,
    /// What deep nodes make (`deep_nodes`), and the pictures that colour their samples.
    deeps: HashMap<Key, Arc<super::deep::D>>,
    deep_colours: Vec<Vid>,
    /// What there is beside frames that are repaired (`flow_nodes`).
    repairs: HashMap<Key, Option<[flow_nodes::Side; 2]>>,
}
/// The same object for equal grades: what is baked for a grade (curves, LUTs, shaders) is kept by its object.
fn shared(g: Grade) -> Arc<Grade> {
    static KEPT: Mutex<Vec<Arc<Grade>>> = Mutex::new(Vec::new());
    let mut k = KEPT.lock();
    if let Some(i) = k.iter().rposition(|x| **x == g) {
        let x = k.remove(i);
        k.push(x.clone());
        return x;
    }
    let x = Arc::new(g);
    k.push(x.clone());
    if k.len() > 64 {
        k.remove(0);
    }
    x
}
/// Nodes evaluated for one picture; time nodes multiply what is above them.
const MAX_MADE: usize = 4096;

impl Plan {
    /// The graph of composition `comp` as `of` shows it now. None: there is no such composition.
    pub(crate) fn comp(&mut self, tr: &TrackRef, comp: Id, of: &For) -> Option<CompPlan> {
        let project = self.project.clone();
        let seq = self.seq.clone();
        let g = project.comps.get(&comp)?;
        Some(self.graphed(tr, &project, &seq, g, of, None))
    }
    /// A title whose letters are bodies: as the graph that it stands for.
    pub(crate) fn title_body(&mut self, tr: &TrackRef, of: &For, params: &ParamSet) -> CompPlan {
        let (project, seq) = (self.project.clone(), self.seq.clone());
        let g = Comp { name: "3D".into(), nodes: vec![CompNode { params: params.clone(), ..CompNode::new(1, "3d.text") }], ..Default::default() };
        self.graphed(tr, &project, &seq, &g, of, Some(params))
    }
    /// The camera of a node (of one, or of what is drawn with one) at a moment.
    pub(crate) fn comp_camera(&mut self, tr: &TrackRef, comp: Id, node: Id, of: &For) -> Option<pn_three::Camera> {
        let (project, seq) = (self.project.clone(), self.seq.clone());
        let g = project.comps.get(&comp)?;
        let path = g.path_to(node)?;
        let user = User::new(&project, of.clip, None, comp, of.seq_t);
        let eval = (pn_model::links::comp_linked(g) || !of.clip.gen_params.is_empty() || path.len() > 1).then(|| Eval::of_comp(&project, &seq, user));
        let size = (self.opts.w as f64, self.opts.h as f64);
        let step = self.seq.rate.frame_dur();
        let mut b = self.builder(tr, &seq, g, of, eval, user, 0, size, step);
        let mut scope = 0;
        for id in &path[..path.len().saturating_sub(1)] {
            let n = b.scopes[scope].graph.node(*id)?;
            scope = b.enter(scope, n)?
        }
        b.camera_of(scope, node, user.ct)
    }
    /// What the scene of a node is at a moment, for a file of it (comp op=export_3d).
    pub(crate) fn comp_scene(&mut self, tr: &TrackRef, comp: Id, node: Id, of: &For) -> Option<crate::three::Seen> {
        let (project, seq) = (self.project.clone(), self.seq.clone());
        let g = project.comps.get(&comp)?;
        let path = g.path_to(node)?;
        let user = User::new(&project, of.clip, None, comp, of.seq_t);
        let eval = (pn_model::links::comp_linked(g) || !of.clip.gen_params.is_empty() || path.len() > 1).then(|| Eval::of_comp(&project, &seq, user));
        let size = (self.opts.w as f64, self.opts.h as f64);
        let step = self.seq.rate.frame_dur();
        let mut b = self.builder(tr, &seq, g, of, eval, user, 0, size, step);
        let mut scope = 0;
        for id in &path[..path.len().saturating_sub(1)] {
            let n = b.scopes[scope].graph.node(*id)?;
            scope = b.enter(scope, n)?
        }
        b.scene_of(scope, node, user.ct)
    }
    fn builder<'a, 'p>(&'p mut self, tr: &'a TrackRef, seq: &Sequence, g: &'a Comp, of: &'a For<'a>, eval: Option<Eval<'a>>, user: User<'a>, seed: u64, (w, h): (f64, f64), step: Time) -> Build<'a, 'p> {
        let _ = seq;
        Build {
            plan: self,
            of,
            tr,
            eval,
            comp: g,
            user,
            scopes: vec![Scope { graph: g, parent: None }],
            memo: HashMap::new(),
            geo: HashMap::new(),
            ir: Ir::default(),
            warnings: vec![],
            w,
            h,
            px: h / 1080.0,
            frame: Area::new(0.0, 0.0, w, h),
            step,
            seed,
            echo_at: vec![],
            disk: HashSet::new(),
            deeps: HashMap::new(),
            deep_colours: vec![],
            repairs: HashMap::new(),
        }
    }
    /// `title`: the title that the graph's only node is.
    fn graphed(&mut self, tr: &TrackRef, project: &Project, seq: &Sequence, g: &Comp, of: &For, title: Option<&ParamSet>) -> CompPlan {
        let comp = g.id;
        let user = User::new(project, of.clip, of.fx.map(|f| f.id), comp, of.seq_t);
        let given = match of.fx {
            Some(f) => &f.params,
            None => &of.clip.gen_params,
        };
        let published = g.published.iter().any(|x| given.find(&x.id).is_some()) || given.has_links();
        let inner = g.all_nodes().iter().any(|n| n.inner.is_some() && !n.params.is_empty());
        let eval = (title.is_none() && (published || inner || pn_model::links::comp_linked(g))).then(|| Eval::of_comp(project, seq, user));
        let (w, h) = (self.opts.w as f64, self.opts.h as f64);
        let fd = self.seq.rate.frame_dur();
        let step = if user.speed.abs() < 1e-9 { fd } else { fd.mul_f64(user.speed.abs()) };
        let c = &self.project.color;
        let text = format!(
            "{} {} {} {:?} {:?} {} {:?}",
            self.opts.w,
            self.opts.h,
            self.opts.proxy,
            // (all of it: whatever is chosen there may be of the picture)
            c.rendered(),
            self.out,
            self.peak,
            (of.space.space, of.space.scene, self.opts.quality)
        );
        let seed = hash64(text.as_bytes(), 0x736565);
        let seed = networks::versions(&self.project).iter().fold(seed, |h, n| hash64(&n.to_le_bytes(), h));
        let mut b = self.builder(tr, seq, g, of, eval, user, seed, (w, h), step);
        let mut out = match title {
            Some(p) => b.titled(p, user.ct),
            None => b.run(0, g.output, user.ct),
        };
        // no output: the effect changes nothing
        if g.output == 0 && of.fx.is_some() {
            out = b.input(user.ct)
        }
        // what is looked at alone (a mask, a shape, a thing in space): as a picture of it
        if let Some(v) = b.looked_at_alone(0, g.output, user.ct) {
            out = v
        }
        if let Some(g) = b.geo.get(&(0, g.output, user.ct)).cloned() {
            out = b.covered(&g, 0.0)
        }
        if b.ir.vals[out].mono {
            out = b.seen(out)
        }
        if of.space.code.tf != Transfer::Linear {
            out = b.coded(out)
        }
        let mut warnings = std::mem::take(&mut b.warnings);
        if let Some(e) = &b.eval {
            warnings.extend(e.problems())
        }
        let ir = std::mem::take(&mut b.ir);
        let disk = std::mem::take(&mut b.disk);
        CompPlan { name: g.name.clone(), ir, out, space: of.space, warnings, fx: of.fx.map(|f| f.id), disk, made_for: seed }
    }
}
impl<'a> Build<'a, '_> {
    // -------------------------------------------------------------- walking the graph
    fn node(&self, k: &Key) -> Option<&'a CompNode> {
        self.scopes[k.0].graph.node(k.1)
    }
    /// The value of a node, after everything it needs. An explicit stack: graphs may be long.
    fn run(&mut self, scope: usize, id: Id, t: Time) -> Vid {
        if id == 0 {
            return self.empty();
        }
        let root = (scope, id, t);
        let mut stack = vec![root];
        // whose inputs are being made
        let mut open: HashSet<Key> = HashSet::new();
        while let Some(k) = stack.last().copied() {
            if self.memo.contains_key(&k) {
                stack.pop();
                continue;
            }
            if self.memo.len() >= MAX_MADE {
                self.warn(format!("the graph evaluates more than {MAX_MADE} nodes for one picture: some are left out"));
                let e = self.empty();
                for k in stack {
                    self.memo.insert(k, e);
                }
                return e;
            }
            let Some(n) = self.node(&k) else {
                let e = self.empty();
                self.memo.insert(k, e);
                continue;
            };
            let needs = self.needs(&k, n);
            let missing: Vec<Key> = needs.into_iter().filter(|d| !self.memo.contains_key(d)).collect();
            if missing.is_empty() {
                let v = self.make(&k, n);
                if n.keep {
                    self.disk.insert(v);
                }
                self.memo.insert(k, v);
                open.remove(&k);
                stack.pop();
            } else if missing.iter().any(|d| open.contains(d)) {
                // a circle in a damaged graph
                let e = self.empty();
                self.memo.insert(k, e);
            } else {
                open.insert(k);
                stack.extend(missing)
            }
        }
        self.memo.get(&root).copied().unwrap_or(0)
    }
    fn warn(&mut self, s: String) {
        if !self.warnings.contains(&s) && self.warnings.len() < 32 {
            self.warnings.push(s)
        }
    }
    /// The inner graph of a group as a scope.
    fn enter(&mut self, scope: usize, n: &'a CompNode) -> Option<usize> {
        if let Some(i) = self.scopes.iter().position(|s| s.parent.is_some_and(|(p, g)| p == scope && g.id == n.id)) {
            return Some(i);
        }
        let graph = n.inner.as_deref()?;
        self.scopes.push(Scope { graph, parent: Some((scope, n)) });
        Some(self.scopes.len() - 1)
    }
    /// Which input a node hands on when it does nothing itself.
    fn through(n: &CompNode) -> Id {
        let Some(k) = n.info() else { return n.inputs.iter().copied().find(|i| *i != 0).unwrap_or(0) };
        // a merge without its foreground is its background
        k.ports.iter().position(|p| p.ty == k.out).map_or(0, |i| n.input(i))
    }
    /// Other times a time node asks for.
    fn times(&self, n: &CompNode, p: &ParamSet, t: Time) -> Vec<Time> {
        let Some(s) = n.schema() else { return vec![t] };
        let x = P::new(s, p, t);
        if let Some(v) = self.shown_time(n, &x, t) {
            return v;
        }
        match n.kind.as_str() {
            "time.offset" => vec![t + self.step.mul_f64(x.f("frames") as f64)],
            "time.speed" => {
                let a = Time::from_secs(x.f("around") as f64);
                vec![a + (t - a).mul_f64(x.f("speed") as f64)]
            }
            "time.freeze" => vec![Time::from_secs(x.f("at") as f64)],
            "time.echo" => (0..x.i("count").clamp(1, 16)).map(|i| t + self.step.mul_f64(x.f("step") as f64 * i as f64)).collect(),
            _ => vec![t],
        }
    }
    fn needs(&mut self, k: &Key, n: &'a CompNode) -> Vec<Key> {
        let (scope, _, t) = *k;
        let here = |id: Id| (id != 0).then_some((scope, id, t));
        if !n.enabled || n.info().is_none() {
            return here(Build::through(n)).into_iter().collect();
        }
        if n.kind == "input" {
            // the port of the group around it
            return match self.scopes[scope].parent {
                Some((p, g)) => Some(g.input(n.stream as usize)).filter(|i| *i != 0).map(|i| (p, i, t)).into_iter().collect(),
                None => vec![],
            };
        }
        if n.kind == "group" {
            return match self.enter(scope, n) {
                Some(s) if self.scopes[s].graph.output != 0 => vec![(s, self.scopes[s].graph.output, t)],
                _ => vec![],
            };
        }
        if n.kind.starts_with("time.") || n.kind.starts_with("flow.") || n.kind == "shape.replicate" {
            let p = self.params(n, t).into_owned();
            if n.kind == "flow.repair" {
                return self.repair_asked(k, n, p.text("frames")).into_iter().filter(|x| n.input(x.0) != 0).map(|(port, t)| (scope, n.input(port), t)).collect();
            }
            if let Some(v) = self.asked(n, &p, t) {
                return v.into_iter().filter(|x| n.input(x.0) != 0).map(|(port, t)| (scope, n.input(port), t)).collect();
            }
            let mut v: Vec<Key> = here(n.input(1)).into_iter().collect();
            if n.input(0) != 0 {
                v.extend(self.times(n, &p, t).into_iter().map(|x| (scope, n.input(0), x)))
            }
            return v;
        }
        n.inputs.iter().filter_map(|i| here(*i)).collect()
    }
    /// The parameters of a node at a time: links, published values of groups and users resolved.
    fn params(&self, n: &'a CompNode, t: Time) -> Cow<'a, ParamSet> {
        match self.eval.as_ref().and_then(|e| e.node(self.comp.id, n, t, self.step)) {
            Some(p) => Cow::Owned(p),
            None => Cow::Borrowed(&n.params),
        }
    }
    fn got(&self, k: &Key, n: &CompNode, port: usize) -> Option<Vid> {
        let id = n.input(port);
        if id == 0 { None } else { self.memo.get(&(k.0, id, k.2)).copied() }
    }
    fn image(&mut self, k: &Key, n: &CompNode, port: usize) -> Vid {
        match self.got(k, n, port) {
            Some(v) => v,
            None => self.empty(),
        }
    }
    /// What a mask port gets: a mask, or the alpha of an image.
    fn mask(&mut self, k: &Key, n: &CompNode, port: usize) -> Option<Vid> {
        if let Some(g) = self.geo.get(&(k.0, n.input(port), k.2)).filter(|_| n.input(port) != 0).cloned() {
            return Some(self.covered(&g, 0.0));
        }
        let v = self.got(k, n, port)?;
        Some(self.as_mask(v))
    }
    fn as_mask(&mut self, v: Vid) -> Vid {
        if self.ir.vals[v].mono {
            return v;
        }
        self.px(Px::plain("px_a2m"), &[v], &[], true, self.ir.rod(v))
    }
    // -------------------------------------------------------------- values
    fn empty(&mut self) -> Vid {
        self.ir.push(Op::Empty, &[], &[], false, Area::EMPTY)
    }
    fn px(&mut self, p: Px, ins: &[Vid], u: &[Row], mono: bool, rod: Area) -> Vid {
        self.ir.push(Op::Px(p), ins, u, mono, rod)
    }
    fn blur(&mut self, v: Vid, s: f64) -> Vid {
        if s < 0.05 {
            return v;
        }
        let (mono, rod) = (self.ir.vals[v].mono, self.ir.rod(v).grown(s * 4.0 + 1.0, s * 4.0 + 1.0));
        self.ir.push(Op::Blur(s as f32, s as f32), &[v], &[], mono, rod)
    }
    fn grow(&mut self, v: Vid, r: f64) -> Vid {
        if r.abs() < 0.02 {
            return v;
        }
        let rod = self.ir.rod(v).grown(r.max(0.0) + 1.0, r.max(0.0) + 1.0);
        self.ir.push(Op::Grow(r as f32), &[v], &[], true, rod)
    }
    /// `r` where the mask is, `a` elsewhere.
    fn limited(&mut self, a: Vid, r: Vid, m: Option<Vid>) -> Vid {
        let Some(m) = m else { return r };
        if a == r {
            return a;
        }
        let rod = self.ir.rod(a).union(&self.ir.rod(r).cut(&self.ir.rod(m)));
        let mono = self.ir.vals[a].mono && self.ir.vals[r].mono;
        self.px(Px::plain("px_mix"), &[a, r, m], &[], mono, rod)
    }
    fn combine(&mut self, below: Option<Vid>, v: Vid, op: i32) -> Vid {
        let Some(a) = below else { return v };
        if op == 4 {
            return v;
        }
        let (ra, rv) = (self.ir.rod(a), self.ir.rod(v));
        let rod = match op {
            1 => ra,
            2 => ra.cut(&rv),
            _ => ra.union(&rv),
        };
        self.px(Px::plain("px_combine").lit(&[op]), &[a, v], &[], true, rod)
    }
    /// Invert and opacity of a mask.
    fn scaled_mask(&mut self, v: Vid, opacity: f32, invert: bool) -> Vid {
        if opacity >= 1.0 && !invert {
            return v;
        }
        let rod = if invert { Area::ALL } else { self.ir.rod(v) };
        self.px(Px::new("px_mscale"), &[v], &[[opacity, invert as u8 as f32, 0.0, 0.0]], true, rod)
    }
    /// Through a homography of frame pixels (forward). What was placed before is placed once, with both.
    fn xform(&mut self, v: Vid, maps: &[Mat3], edge: i32, filter: i32) -> Vid {
        let one = maps.len() == 1;
        let m = maps[0];
        // a picture that is made nothing of is not there (and has no way back)
        let flat = |m: &Mat3| {
            let a = &m.0;
            let det = a[0] * (a[4] * a[8] - a[5] * a[7]) - a[1] * (a[3] * a[8] - a[5] * a[6]) + a[2] * (a[3] * a[7] - a[4] * a[6]);
            det.is_nan() || det.abs() < 1e-12
        };
        if edge == 0 && maps.iter().all(flat) {
            return self.empty();
        }
        if one && near_identity(&m, self.w.max(self.h)) && edge == 0 {
            return v;
        }
        let val = self.ir.vals[v].clone();
        if matches!(val.op, Op::Empty) {
            return v;
        }
        if one && edge == 0 {
            match &val.op {
                Op::Layer(i) => {
                    if let Some(x) = self.placed(*i, &m, filter) {
                        return x;
                    }
                }
                Op::Raster(j) => {
                    if let Some(j) = j.mapped(&m) {
                        let rod = j.area;
                        return self.ir.push(Op::Raster(Arc::new(j)), &[], &[], true, rod);
                    }
                }
                // one filtering for a chain
                Op::Xform(f) if f.maps.len() == 1 && f.edge == 0 && f.filter == filter => {
                    let inner = f.maps[0].inverse();
                    return self.xform(val.ins[0], &[m.mul(&inner)], edge, filter);
                }
                // what is done to the colour of a picture before or after it moves is the same
                Op::Px(p) if !p.pos && val.ins.len() == 1 && !val.mono && commutes(p.name) => {
                    let x = self.xform(val.ins[0], maps, edge, filter);
                    let rod = self.ir.rod(x);
                    return self.px(*p, &[x], &val.u, false, rod);
                }
                _ => {}
            }
        }
        let mut rod = Area::EMPTY;
        for m in maps {
            rod = rod.union(&val.rod.mapped(m).unwrap_or(Area::ALL))
        }
        if edge != 0 {
            rod = Area::ALL
        }
        let away = Mat3([0.0, 0.0, -1e7, 0.0, 0.0, -1e7, 0.0, 0.0, 1.0]);
        let inv = maps.iter().map(|m| if edge == 0 && flat(m) { away } else { m.inverse() }).collect();
        self.ir.push(Op::Xform(Xf { maps: inv, edge, filter }), &[v], &[], val.mono, rod.grown(1.0, 1.0))
    }
    /// A layer drawn at another place instead of its picture moved: only for what the transform of a clip can say.
    fn placed(&mut self, i: usize, m: &Mat3, filter: i32) -> Option<Vid> {
        let src = self.ir.layers[i].clone();
        if !matches!(src.layer.content, Content::Frame { .. } | Content::Nested(_) | Content::Title) {
            return None;
        }
        let all = m.mul(&src.placed.unwrap_or(Mat3::ID));
        let k = all.0.map(|x| x / all.0[8]);
        if k[6].abs() * self.w > 1e-6 || k[7].abs() * self.h > 1e-6 {
            return None;
        }
        // rotation after scale
        let (cx, cy) = ((k[0], k[3]), (k[1], k[4]));
        let (sx, sy) = (cx.0.hypot(cx.1), cy.0.hypot(cy.1));
        if sx < 1e-6 || sy < 1e-6 || (cx.0 * cy.0 + cx.1 * cy.1).abs() > 1e-6 * sx * sy {
            return None;
        }
        let sy = if cx.0 * cy.1 - cx.1 * cy.0 < 0.0 { -sy } else { sy };
        // positions are timeline pixels from the middle
        let q = self.plan.seq.height as f64 / self.h;
        if ((self.plan.seq.width as f64 / self.w) / q - 1.0).abs() > 1e-3 {
            return None;
        }
        let at = all.apply([self.w * 0.5, self.h * 0.5, 1.0]);
        let mut clip = Clip::clone(&src.layer.clip);
        let s = schemas::clip_video();
        clip.video = ParamSet::default();
        let ok =
            clip.video.set(s, "position", [((at[0] - self.w * 0.5) * q) as f32, ((at[1] - self.h * 0.5) * q) as f32, 0., 0.], None).is_ok()
                && clip.video.set(s, "zoom", [sx as f32, sy as f32, 0., 0.], None).is_ok()
                && clip.video.set_f(s, "rotation", cx.1.atan2(cx.0).to_degrees() as f32).is_ok();
        if !ok || sx > 100.0 || sy.abs() > 100.0 {
            return None;
        }
        let _ = clip.video.set_f(s, "filter", [0.0, 1.0, 2.0, 4.0][filter.clamp(0, 3) as usize]);
        let sharp = self.plan.sharp(&src.layer, &clip);
        let layer = Arc::new(Layer { clip: Arc::new(clip), sharp, ..Layer::clone(&src.layer) });
        let hash = src.hash.map(|h| hash64(bytemuck::cast_slice(&all.0), h ^ filter as u64));
        let rod = self.frame.mapped(&all)?.grown(1.0, 1.0);
        Some(self.layer(Source { layer, shown: src.shown, data: src.data, placed: Some(all), hash }, rod))
    }
    fn layer(&mut self, s: Source, rod: Area) -> Vid {
        self.ir.layers.push(s);
        self.ir.push(Op::Layer(self.ir.layers.len() - 1), &[], &[], false, rod)
    }
    /// A picture of a transition.
    fn side(&mut self, stream: u32) -> Vid {
        match stream {
            0 => self.ir.push(Op::Input(None), &[], &[], false, self.frame),
            1 => self.ir.push(Op::Input(Some(AFTER)), &[], &[], false, self.frame),
            _ => self.empty(),
        }
    }
    /// The picture the effect works on, at a time.
    fn input(&mut self, t: Time) -> Vid {
        if self.of.fx.is_none() {
            return self.empty();
        }
        let Some(tl) = self.input_time(t) else { return self.ir.push(Op::Input(None), &[], &[], false, self.frame) };
        let i = match self.echo_at.iter().position(|x| *x == tl) {
            Some(i) => i,
            None => {
                let Some(l) = self.plan.layer_at(self.tr, self.of.clip, tl, self.of.depth, true, None) else { return self.empty() };
                self.ir.echoes.push(Arc::new(l));
                self.echo_at.push(tl);
                self.echo_at.len() - 1
            }
        };
        self.ir.push(Op::Input(Some(i)), &[], &[], false, self.frame)
    }
    /// The time of the timeline whose picture of the clip a moment of the composition shows; None: that of now.
    fn input_time(&self, t: Time) -> Option<Time> {
        if t == self.user.ct || self.of.echo {
            return None;
        }
        let dt = if self.user.speed.abs() < 1e-9 { Time::ZERO } else { (t - self.user.ct).mul_f64(1.0 / self.user.speed) };
        // whole frames of the timeline
        let rate = self.plan.seq.rate;
        let n = rate.to_frame_round(dt);
        let tl = self.of.seq_t + rate.from_frame(n.abs()) * n.signum();
        (n != 0 && tl >= Time::ZERO).then_some(tl)
    }
    /// Which frame of its source the clip shows then.
    fn input_frame(&self, t: Time) -> Option<i64> {
        crate::fx::repair::source_frame(&self.plan.project, &self.plan.seq, self.of.clip, self.input_time(t).unwrap_or(self.of.seq_t))
    }
    /// A swatch as light of the composition, premultiplied.
    fn swatch(&self, c: [f32; 4]) -> Row {
        let l = self.of.space.swatch(self.plan, c);
        [l[0] * l[3], l[1] * l[3], l[2] * l[3], l[3]]
    }
    fn luma(&self) -> [f32; 3] {
        self.of.space.space.gamut.luma().map(|x| x as f32)
    }
    fn luma_row(&self) -> Row {
        let l = self.luma();
        [l[0], l[1], l[2], 0.0]
    }
    // -------------------------------------------------------------- loaders
    fn media(&mut self, n: &CompNode, p: &P, t: Time) -> Vid {
        let Some(m) = self.plan.project.media.get(&n.media).cloned() else {
            if n.media != 0 {
                self.warn(format!("{}: its media is not in the project", n.title()))
            }
            return self.empty();
        };
        let Some(at) = load_time(n, p, t, media_end(&m, n.stream)) else { return self.empty() };
        let clip = Clip { kind: ClipKind::Media, media: m.id, stream: n.stream, ..self.still_clip(at) };
        let Some(mut l) = self.plan.layer_at(self.tr, &Arc::new(clip), Time::ZERO, self.of.depth, true, None) else { return self.empty() };
        if matches!(l.content, Content::Offline) {
            self.warn(format!("{}: '{}' is offline", n.title(), m.name))
        }
        let data = p.on("data");
        let shown = !data && !(self.of.space.scene && l.src_space.scene_referred() && !self.plan.video(l.src_space));
        if data {
            l.pipeline = ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() }
        } else if !shown {
            // the light of the camera, whatever its clips are shown through
            l.pipeline = ColorPipeline { mode: PipelineMode::Managed, ..Default::default() }
        }
        let shown_at = match l.content {
            Content::Frame { need, blend } => {
                Some((self.plan.needs[need].t, format!("{} {:?}", self.plan.needs[need].path, blend.map(|b| b.1))))
            }
            _ => None,
        };
        let file = |t: &str| !t.is_empty() && !t.starts_with("builtin:");
        let by_files = file(&l.pipeline.lut) || file(&l.pipeline.look);
        let hash = shown_at.filter(|_| !by_files).map(|(t, path)| {
            let text =
                // (and how the file is read: the frame that the decoder hands out is the same one whatever is chosen)
                format!("{path} {} {} {} {:?} {:?} {shown} {} {:?}", n.stream, t.0, m.color_space(), m.full_range(), l.pipeline, m.exposure, m.decode)
                    + if data { " data" } else { "" };
            hash64(text.as_bytes(), self.seed)
        });
        let v = self.layer(Source { layer: Arc::new(l), shown, data, placed: None, hash }, self.frame);
        if p.on("opaque") { self.px(Px::plain("px_opaque"), &[v], &[], false, self.frame) } else { v }
    }
    /// A clip that shows one moment of its source.
    fn still_clip(&self, at: Time) -> Clip {
        Clip { id: self.of.clip.id, src_in: at, dur: self.plan.seq.rate.frame_dur(), freeze: true, ..Default::default() }
    }
    fn timeline(&mut self, n: &CompNode, p: &P, t: Time) -> Vid {
        let Some(s) = self.plan.project.seq(n.sequence).cloned() else {
            if n.sequence != 0 {
                self.warn(format!("{}: its timeline is not in the project", n.title()))
            }
            return self.empty();
        };
        let Some(at) = load_time(n, p, t, Some(s.duration()).filter(|d| d.0 > 0)) else { return self.empty() };
        let clip = Clip { kind: ClipKind::Compound, sequence: s.id, ..self.still_clip(at) };
        match self.plan.layer_at(self.tr, &Arc::new(clip), Time::ZERO, self.of.depth, true, None) {
            Some(l) => {
                let v = self.layer(Source { layer: Arc::new(l), shown: true, data: false, placed: None, hash: None }, self.frame);
                if p.on("opaque") { self.px(Px::plain("px_opaque"), &[v], &[], false, self.frame) } else { v }
            }
            None => {
                self.warn(format!("{}: timelines lie inside each other too deep", n.title()));
                self.empty()
            }
        }
    }
    /// A title or a generated picture.
    fn drawn(&mut self, clip: Clip, content: Content, t: Time, hash: Option<u64>) -> Vid {
        let layer =
            Layer { clip: Arc::new(clip), content, seq_t: self.of.seq_t, local_t: t, src_space: space("rec709"), ..Layer::flat(self.plan) };
        self.layer(Source { layer: Arc::new(layer), shown: true, data: false, placed: None, hash }, self.frame)
    }
    // -------------------------------------------------------------- nodes
    fn make(&mut self, k: &Key, n: &'a CompNode) -> Vid {
        let t = k.2;
        let Some(kind) = n.info() else {
            self.warn(format!("{}: this version does not know nodes of type '{}'; its input is handed through", n.title(), n.kind));
            return self.handed(k, n);
        };
        if !n.enabled {
            return self.handed(k, n);
        }
        if n.kind == "input" {
            return match self.scopes[k.0].parent {
                Some((p, g)) => {
                    let id = g.input(n.stream as usize);
                    match self.memo.get(&(p, id, t)) {
                        Some(v) if id != 0 => *v,
                        _ => self.empty(),
                    }
                }
                None if self.of.sides => self.side(n.stream),
                None => self.input(t),
            };
        }
        if n.kind == "group" {
            let inner = self.enter(k.0, n).map(|s| (s, self.scopes[s].graph.output, t));
            if let Some(g) = inner.and_then(|k| self.geo.get(&k).cloned()) {
                return self.covered(&g, 0.0);
            }
            return match inner.and_then(|k| self.memo.get(&k).copied()) {
                Some(v) => v,
                None => self.empty(),
            };
        }
        let set = self.params(n, t).into_owned();
        let p = P::new(if n.kind == "custom" { n.schema().unwrap_or(kind.schema) } else { kind.schema }, &set, t);
        let mask = kind.mask_port().filter(|_| kind.out == PortType::Image).and_then(|i| self.mask(k, n, i));
        match kind.id {
            "media" => self.media(n, &p, t),
            "timeline" => self.timeline(n, &p, t),
            "color" => {
                let c = self.swatch(p.v("color"));
                self.px(Px::new("px_color"), &[], &[c], false, Area::ALL)
            }
            "gradient" => {
                let u = [self.swatch(p.v("color_a")), self.swatch(p.v("color_b")), self.two_points(&p, "from", "to")];
                self.px(Px::at("px_gradient").lit(&[p.i("type")]), &[], &u, false, Area::ALL)
            }
            "noise" => {
                let z = (p.f("speed") as f64 * t.secs()).rem_euclid(65536.0) as f32;
                let u = [
                    self.swatch(p.v("color_a")),
                    self.swatch(p.v("color_b")),
                    [1.0 / (p.f("scale") * self.px as f32).max(0.5), z, 0.35 + 2.4 * p.pct("contrast"), p.f("seed")],
                    [self.w as f32 * 0.5, self.h as f32 * 0.5, 0.0, 0.0],
                ];
                self.px(Px::at("px_noise").lit(&[p.i("octaves").clamp(1, 8)]), &[], &u, false, Area::ALL)
            }
            "gen" => {
                let id = n.kind.trim_start_matches("gen.").to_string();
                let moves = kind.schema.flags & schemas::fx_flags::ANIMATES != 0 || set.any_animated();
                // (counters run over the clip that uses the composition)
                let (from, long) = self.of.clip.life_run();
                let at = (t.0, (self.of.seq_t - from).0, long.0);
                let text = format!("{id} {} {:?}", serde_json::to_string(&set).unwrap_or_default(), if moves { at } else { (0, 0, 0) });
                let hash = hash64(text.as_bytes(), self.seed);
                let clip =
                    Clip { kind: ClipKind::Generator, generator: id, gen_params: set.clone(), start: from, dur: long, ..Default::default() };
                self.drawn(clip, Content::Generator, t, Some(hash))
            }
            "text" => {
                let below = self.image(k, n, 0);
                // its animation runs over the clip that uses the composition
                let moves = set.any_animated() || ["anim_in", "anim_out", "roll"].iter().any(|i| set.float(kind.schema, i, t) > 0.5);
                let (from, long) = self.of.clip.life_run();
                let text = format!("{} {:?} {:?}", serde_json::to_string(&set).unwrap_or_default(), n.runs, if moves { (t.0, (self.of.seq_t - from).0, long.0) } else { (0, 0, 0) });
                let hash = hash64(text.as_bytes(), self.seed);
                let clip = Clip {
                    kind: ClipKind::Title,
                    gen_params: set.clone(),
                    runs: n.runs.clone(),
                    start: from,
                    dur: long,
                    ..Default::default()
                };
                if titles::body::is_body(&set) {
                    let p = titles::with_runs(&set, &clip).into_owned();
                    let v = self.titled(&p, t);
                    return self.over(below, v, mask);
                }
                let v = self.drawn(clip, Content::Title, t, Some(hash));
                self.over(below, v, mask)
            }
            "shape" => {
                let below = self.image(k, n, 0);
                let v = self.shape(n, &p);
                self.over(below, v, mask)
            }
            "merge" => {
                let bg = self.image(k, n, 0);
                let fg = self.image(k, n, 1);
                let c = p.v("center");
                let place =
                    |p: &P, at: [f32; 4]| place_matrix(self.w, self.h, at, p.v("scale"), p.rad("rotation") as f64, [0.5, 0.5], [false; 2]);
                let m = place(&p, c);
                let fg = self.xform(fg, &[m], p.i("edge"), 0);
                let u = [p.pct("opacity"), p.f("additive"), p.f("burn_in"), p.f("gain")];
                let r = self.merge(bg, fg, p.i("operator"), p.i("blend"), p.i("mix_in"), u);
                self.limited(bg, r, mask)
            }
            "multi_merge" => {
                let bg = self.image(k, n, 0);
                let mut r = bg;
                for i in 0..8 {
                    let Some(fg) = self.got(k, n, i + 2) else { continue };
                    let u = [p.pct(&format!("opacity{}", i + 1)), 1.0, 0.0, 1.0];
                    if u[0] > 0.0 {
                        r = self.merge(r, fg, p.i("operator"), p.i(&format!("blend{}", i + 1)), p.i("mix_in"), u)
                    }
                }
                self.limited(bg, r, mask)
            }
            "control" => self.image(k, n, 0),
            "dissolve" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let x = p.pct("amount");
                if x <= 0.0 || (x >= 1.0 && mask.is_none()) {
                    return if x <= 0.0 { a } else { b };
                }
                let rod = self.ir.rod(a).union(&self.ir.rod(b));
                let r = self.px(Px::new("px_dissolve"), &[a, b], &[[x, 0.0, 0.0, 0.0]], false, rod);
                self.limited(a, r, mask)
            }
            "alpha.set" => {
                let a = self.image(k, n, 0);
                let Some(m) = self.mask(k, n, 1) else { return a };
                let u = [p.f("invert"), p.f("multiply"), 0.0, 0.0];
                let r = self.px(
                    Px::new("px_alpha").lit(&[p.i("op")]),
                    &[a, m],
                    &[u],
                    false,
                    self.ir.rod(a).union(&if p.i("op") == 2 { self.ir.rod(m) } else { Area::EMPTY }),
                );
                self.limited(a, r, mask)
            }
            "alpha.multiply" | "alpha.divide" => {
                let a = self.image(k, n, 0);
                let name = if kind.id == "alpha.multiply" { "px_mul" } else { "px_div" };
                let r = self.px(Px::plain(name), &[a], &[], false, self.ir.rod(a));
                self.limited(a, r, mask)
            }
            "channels" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let lits = [p.i("op"), p.i("red"), p.i("green"), p.i("blue"), p.i("alpha")];
                let rod = if lits[1..].contains(&11) { Area::ALL } else { self.ir.rod(a).union(&self.ir.rod(b)) };
                let r = self.px(Px::new("px_channels").lit(&lits), &[a, b], &[self.luma_row()], false, rod);
                self.limited(a, r, mask)
            }
            "transform" => {
                let a = self.image(k, n, 0);
                let blur = p.f("motion_blur") as f64;
                let maps: Vec<Mat3> = if blur > 0.0 && set.any_animated() {
                    let shots = 12;
                    let at = |i: i32| t + self.step.mul_f64(blur * ((i as f64 + 0.5) / shots as f64 - 0.5));
                    (0..shots).map(|i| self.transform(&P::new(kind.schema, &set, at(i)), &set, at(i))).collect()
                } else {
                    vec![self.transform(&p, &set, t)]
                };
                let maps = if maps.windows(2).all(|w| w[0] == w[1]) { vec![maps[0]] } else { maps };
                let r = self.xform(a, &maps, p.i("edge"), p.i("filter"));
                self.limited(a, r, mask)
            }
            "corner_pin" | "plane" => {
                let a = self.image(k, n, 0);
                let back = p.i("mode") == 1;
                let at = |p: &P| -> Option<Mat3> {
                    let m = corners(self.w, self.h, p)?;
                    Some(if back { m.inverse() } else { m })
                };
                let blur = if kind.id == "plane" { p.f("motion_blur") as f64 } else { 0.0 };
                let shots = if blur > 0.0 && set.any_animated() { 12 } else { 1 };
                let maps: Vec<Mat3> = (0..shots)
                    .filter_map(|i| {
                        let x = if shots == 1 { t } else { t + self.step.mul_f64(blur * ((i as f64 + 0.5) / shots as f64 - 0.5)) };
                        at(&P::new(kind.schema, &set, x))
                    })
                    .collect();
                if maps.is_empty() {
                    self.warn(format!("{}: its corners lie on a line", n.title()));
                    return self.empty();
                }
                let r = self.xform(a, &maps, p.i("edge"), p.i("filter"));
                self.limited(a, r, mask)
            }
            "crop" => {
                let a = self.image(k, n, 0);
                let (x0, x1, y0, y1) = (
                    p.f("left") as f64 * self.w,
                    (1.0 - p.f("right") as f64) * self.w,
                    p.f("top") as f64 * self.h,
                    (1.0 - p.f("bottom") as f64) * self.h,
                );
                if x0 <= 0.0 && y0 <= 0.0 && x1 >= self.w && y1 >= self.h && p.f("softness") <= 0.0 {
                    return a;
                }
                let u = [[x0 as f32, y0 as f32, x1 as f32, y1 as f32], [p.f("softness") * self.px as f32, 0., 0., 0.]];
                let rod = self.ir.rod(a).cut(&Area::new(x0, y0, x1.max(x0), y1.max(y0)).grown(1.0, 1.0));
                let r = self.px(Px::at("px_crop"), &[a], &u, false, rod);
                self.limited(a, r, mask)
            }
            "resize" => {
                let a = self.image(k, n, 0);
                let s = p.v("size");
                let z = resized([self.w / self.px, self.h / self.px], [s[0] as f64, s[1] as f64], p.i("how"));
                let m = place_matrix(self.w, self.h, [0.5, 0.5, 0.0, 0.0], [z[0] as f32, z[1] as f32, 0.0, 0.0], 0.0, [0.5, 0.5], [false; 2]);
                let r = self.xform(a, &[m], p.i("edge"), p.i("filter"));
                self.limited(a, r, mask)
            }
            "letterbox" => {
                let a = self.image(k, n, 0);
                let (want, have) = (p.f("aspect") as f64, self.w / self.h);
                let (w, h) = if want > have { (self.w, self.w / want) } else { (self.h * want, self.h) };
                let (x, y) = ((self.w - w) * 0.5, (self.h - h) * 0.5);
                // whole pixels: bars have sharp edges
                let r = [x, y, x + w, y + h].map(|v| v.round() as f32);
                let c = self.swatch(p.v("color"));
                let rod = self.ir.rod(a).union(&self.frame);
                let r = self.px(Px::at("px_letterbox"), &[a], &[r, c], false, rod);
                self.limited(a, r, mask)
            }
            "gain" => {
                let a = self.image(k, n, 0);
                let r = self.gain(a, &p);
                self.limited(a, r, mask)
            }
            "matrix" => {
                let a = self.image(k, n, 0);
                let rows = [p.v("red"), p.v("green"), p.v("blue")];
                if rows == [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]] {
                    return a;
                }
                let rod = if p.on("divide") || rows.iter().all(|r| r[3] == 0.0) { self.ir.rod(a) } else { Area::ALL };
                let r = self.px(Px::new("px_matrix").lit(&[p.on("divide") as i32]), &[a], &rows, false, rod);
                self.limited(a, r, mask)
            }
            "log" => {
                let a = self.image(k, n, 0);
                let r = self.px(Px::plain("px_log").lit(&[p.i("to")]), &[a], &[], false, self.ir.rod(a));
                self.limited(a, r, mask)
            }
            "gamut" => {
                let a = self.image(k, n, 0);
                let of = |i: i32| gamut(i).unwrap_or(self.of.space.space.gamut);
                let (from, to) = (of(p.i("from")), of(p.i("to")));
                if from == to {
                    return a;
                }
                let m = from.to(to);
                let rows = [0, 1, 2].map(|r| {
                    let v = m.row(r);
                    [v[0] as f32, v[1] as f32, v[2] as f32, 0.0]
                });
                let r = self.px(Px::new("px_matrix").lit(&[0]), &[a], &rows, false, self.ir.rod(a));
                self.limited(a, r, mask)
            }
            "grade" => {
                let a = self.image(k, n, 0);
                if n.lut.is_empty() && n.curves == pn_model::Curves::default() && schemas::node().defs.iter().all(|d| !set.animated(d.id) && set.is_default(d.id)) {
                    return a;
                }
                let node = Node {
                    id: n.id,
                    inputs: vec![0],
                    params: set.clone(),
                    curves: n.curves.clone(),
                    lut: n.lut.clone(),
                    lut_mix: n.lut_mix,
                    ..Default::default()
                };
                let g = Grade { nodes: vec![node], output: n.id, ..Default::default() };
                let r = self.ir.push(Op::Grade(shared(g), t), &[a], &[], false, self.ir.rod(a));
                self.limited(a, r, mask)
            }
            "fx" => {
                let a = self.image(k, n, 0);
                let f = Effect { params: set.clone(), ..Effect::new(n.id, n.kind.trim_start_matches("fx.")) };
                // (what it keeps of the domain it makes wider: light around it, a shadow; what is of the frame alone is nothing outside)
                let reach = crate::fx::domain(&f, t).map(|r| r as f64 * self.px);
                let rod = reach.map_or(self.frame, |r| self.ir.rod(a).grown(r, r).union(&self.frame));
                let r = self.ir.push(Op::Fx(Arc::new(f), t), &[a], &[], false, rod);
                self.limited(a, r, mask)
            }
            "mask.ellipse" | "mask.rect" => {
                let below = self.mask(k, n, 0);
                let v = self.mask_shape(kind.id == "mask.rect", &p);
                let v = self.scaled_mask(v, p.pct("opacity"), p.on("invert"));
                self.combine(below, v, p.i("combine"))
            }
            "mask.path" => {
                let below = self.mask(k, n, 0);
                // without an outline it limits nothing
                let v = match n.shapes.iter().all(|s| s.off) {
                    true => self.px(Px::new("px_one"), &[], &[[1.0, 0.0, 0.0, 0.0]], true, Area::ALL),
                    false => {
                        let spline = p.i("curve") == 1;
                        self.mask_path(&n.shapes, &p, t, spline)
                    }
                };
                let v = self.scaled_mask(v, p.pct("opacity"), p.on("invert"));
                self.combine(below, v, p.i("combine"))
            }
            "mask.paint" => {
                let below = self.mask(k, n, 0);
                let v = self.mask_paint(&n.shapes, &p, t);
                let v = self.scaled_mask(v, p.pct("opacity"), p.on("invert"));
                self.combine(below, v, p.i("combine"))
            }
            "mask.wand" => {
                let a = self.image(k, n, 0);
                let below = self.mask(k, n, 1);
                let at = p.v("point");
                let w = super::keyer::Wand {
                    at: [(at[0] as f64 * self.w).clamp(0.0, self.w - 1.0) as f32, (at[1] as f64 * self.h).clamp(0.0, self.h - 1.0) as f32],
                    tolerance: p.f("tolerance"),
                    softness: p.f("softness"),
                    connected: p.on("contiguous"),
                };
                let v = self.ir.push(Op::Wand(w), &[a], &[], true, self.frame);
                let v = self.grow(v, p.f("expand") as f64 * self.px);
                let v = self.blur(v, p.f("blur") as f64 * self.px * 0.5);
                let v = self.scaled_mask(v, p.pct("opacity"), p.on("invert"));
                self.combine(below, v, p.i("combine"))
            }
            "mask.gradient" => {
                let below = self.mask(k, n, 0);
                let u = self.two_points(&p, "from", "to");
                let v = self.px(Px::at("px_ramp"), &[], &[u], true, Area::ALL);
                let v = self.scaled_mask(v, 1.0, p.on("invert"));
                self.combine(below, v, p.i("combine"))
            }
            "mask.range" => {
                let a = self.image(k, n, 0);
                let below = self.mask(k, n, 1);
                let l = self.luma();
                let u = [[l[0], l[1], l[2], p.f("invert")], [p.f("low"), p.f("high"), p.f("low_soft"), p.f("high_soft")]];
                let zero = p.f("low") > 0.0 && !p.on("invert");
                let rod = if zero { self.ir.rod(a) } else { Area::ALL };
                let v = self.px(Px::new("px_range").lit(&[p.i("channel")]), &[a], &u, true, rod);
                self.combine(below, v, p.i("combine"))
            }
            "mask.channel" => {
                let a = self.image(k, n, 0);
                let below = self.mask(k, n, 1);
                let l = self.luma();
                let rod = if p.on("invert") { Area::ALL } else { self.ir.rod(a) };
                let v = self.px(Px::new("px_channel").lit(&[p.i("channel")]), &[a], &[[l[0], l[1], l[2], p.f("invert")]], true, rod);
                self.combine(below, v, p.i("combine"))
            }
            "mask.combine" => {
                let mut r: Option<Vid> = None;
                for i in 0..4 {
                    if let Some(v) = self.mask(k, n, i) {
                        r = Some(match r {
                            None => v,
                            Some(_) => self.combine(r, v, p.i("combine")),
                        })
                    }
                }
                let v = match r {
                    Some(v) => v,
                    None => self.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY),
                };
                self.scaled_mask(v, 1.0, p.on("invert"))
            }
            "key.screen" => {
                let a = self.image(k, n, 0);
                let mut ins = vec![a];
                let mut u = self.key_u(&p);
                // ports that are there, in order: has = plate, core, garbage, background
                for (slot, port) in [1usize, 2, 3, 4].into_iter().enumerate() {
                    let v = if port == 1 || port == 4 { self.got(k, n, port) } else { self.mask(k, n, port) };
                    if let Some(v) = v {
                        u.has[slot] = 1.0;
                        ins.push(v)
                    }
                }
                let r = self.ir.push(Op::Key(Box::new(u)), &ins, &[], false, self.ir.rod(a));
                let r = if (1..=3).contains(&p.i("view")) { self.seen(r) } else { r };
                self.limited(a, r, mask)
            }
            "plate" => {
                let a = self.image(k, n, 0);
                let mut u = self.key_u(&p);
                u.d = [0.0; 4];
                let mut ins = vec![a];
                if let Some(g) = self.mask(k, n, 1) {
                    u.has[2] = 1.0;
                    ins.push(g)
                }
                self.ir.push(Op::Plate(Box::new(u)), &ins, &[], false, self.frame)
            }
            "key.luma" => {
                let a = self.image(k, n, 0);
                let l = self.luma();
                let u = [[l[0], l[1], l[2], p.f("invert")], [p.f("low"), p.f("high"), p.f("low_soft"), p.f("high_soft")]];
                let r = match self.looked_at(a, &p) {
                    Some(b) => {
                        let m = self.px(Px::new("px_key_luma").lit(&[1]), &[b], &u, true, Area::ALL);
                        self.with_matte(a, m, &p)
                    }
                    None => self.px(Px::new("px_key_luma").lit(&[p.i("view")]), &[a], &u, false, self.view_rod(a, &p)),
                };
                let r = self.key_out(r, &p);
                self.limited(a, r, mask)
            }
            "key.chroma" => {
                let a = self.image(k, n, 0);
                let c = self.of.space.swatch(self.plan, p.v("color"));
                let l = self.luma();
                let y = c[0] * l[0] + c[1] * l[1] + c[2] * l[2];
                let d = [c[0] - y, c[1] - y, c[2] - y];
                let u = [
                    [d[0], d[1], d[2], d[0] * d[0] + d[1] * d[1] + d[2] * d[2]],
                    [p.pct("tolerance"), p.pct("softness"), p.pct("despill"), p.f("invert")],
                    [l[0], l[1], l[2], y],
                ];
                let r = match self.looked_at(a, &p) {
                    Some(b) => {
                        let m = self.px(Px::new("px_key_chroma").lit(&[1]), &[b], &u, true, Area::ALL);
                        // the spill of the picture itself
                        let clean = self.px(Px::new("px_key_chroma").lit(&[2]), &[a], &u, false, self.ir.rod(a));
                        self.with_matte(clean, m, &p)
                    }
                    None => self.px(Px::new("px_key_chroma").lit(&[p.i("view")]), &[a], &u, false, self.view_rod(a, &p)),
                };
                let r = self.key_out(r, &p);
                self.limited(a, r, mask)
            }
            "key.volume" => {
                let a = self.image(k, n, 0);
                let c = self.of.space.swatch(self.plan, p.v("color"));
                let lg = |x: f32| x.signum() * (1.0 + 64.0 * x.abs()).log2() * 0.1;
                let r = p.v("radius");
                let u = [[lg(c[0]), lg(c[1]), lg(c[2]), 0.0], [r[0], r[1], p.pct("softness"), p.f("invert")], self.luma_row()];
                let mut v = match self.looked_at(a, &p) {
                    Some(b) => {
                        let m = self.px(Px::new("px_key_volume").lit(&[1]), &[b], &u, true, Area::ALL);
                        self.with_matte(a, m, &p)
                    }
                    None => self.px(Px::new("px_key_volume").lit(&[p.i("view")]), &[a], &u, false, self.view_rod(a, &p)),
                };
                v = self.key_out(v, &p);
                if p.pct("despill") > 0.0 && p.i("view") == 0 {
                    v = self.despill(v, c, p.pct("despill"), 0, [0.5, 0.5, 0.5, 1.0], 0.0)
                }
                self.limited(a, v, mask)
            }
            "key.difference" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let u = [p.f("low"), p.f("high"), p.f("shadows"), p.f("invert")];
                let r = match self.looked_at(a, &p) {
                    Some(x) => {
                        // the plate as the picture: grain is in both
                        let y = self.looked_at(b, &p).unwrap_or(b);
                        let m = self.px(Px::new("px_key_diff").lit(&[1]), &[x, y], &[u], true, Area::ALL);
                        self.with_matte(a, m, &p)
                    }
                    None => self.px(Px::new("px_key_diff").lit(&[p.i("view")]), &[a, b], &[u], false, self.view_rod(a, &p)),
                };
                let r = self.key_out(r, &p);
                self.limited(a, r, mask)
            }
            "key.ultra" => {
                let a = self.image(k, n, 0);
                let c = self.of.space.swatch(self.plan, p.v("color"));
                let l = self.luma();
                let y = c[0] * l[0] + c[1] * l[1] + c[2] * l[2];
                let d = [c[0] - y, c[1] - y, c[2] - y];
                let u = [
                    [d[0], d[1], d[2], d[0] * d[0] + d[1] * d[1] + d[2] * d[2]],
                    [p.f("low"), p.f("high"), p.pct("tolerance"), 0.0],
                    [p.pct("shadows"), p.pct("highlights"), 0.0, 0.0],
                    [l[0], l[1], l[2], y],
                ];
                let seen = self.looked_at(a, &p).unwrap_or(a);
                let mut m = self.px(Px::new("px_key_ultra"), &[seen], &u, true, self.ir.rod(seen));
                m = self.grow(m, -p.f("choke") as f64 * self.px);
                m = self.blur(m, p.f("soften") as f64 * self.px * 0.5);
                let (z, mid) = (p.f("contrast").max(1.0), p.f("middle"));
                // steeper about the middle
                let lv = [mid - 0.5 / z, mid + 0.5 / z, 1.0, p.f("invert")];
                let lv = if z <= 1.0 { [0.0, 1.0, 1.0, p.f("invert")] } else { lv };
                if lv != [0.0, 1.0, 1.0, 0.0] {
                    m = self.px(Px::new("px_mlevel"), &[m], &[lv], true, if p.on("invert") { Area::ALL } else { self.ir.rod(m) })
                }
                let mut r = self.with_matte(a, m, &p);
                r = self.key_out(r, &p);
                if p.i("view") == 0 {
                    r = self.despill(r, c, p.pct("despill"), 0, [0.5, 0.5, 0.5, 1.0], p.pct("spill_light"))
                }
                self.limited(a, r, mask)
            }
            "matte" => {
                let a = self.image(k, n, 0);
                let r = self.matte(k, n, &p, a);
                self.limited(a, r, mask)
            }
            "despill" => {
                let a = self.image(k, n, 0);
                let c = self.of.space.swatch(self.plan, p.v("screen"));
                let r = self.despill(a, c, p.pct("amount"), p.i("by"), p.v("replace"), p.pct("light"));
                self.limited(a, r, mask)
            }
            "light_wrap" => {
                let a = self.image(k, n, 0);
                let Some(b) = self.got(k, n, 1) else { return a };
                let m = self.as_mask(a);
                let soft = self.blur(m, p.f("radius") as f64 * self.px * 0.5);
                let back = self.blur(b, p.f("blur") as f64 * self.px * 0.5);
                let u = [[p.pct("amount"), 0.0, 0.0, 0.0]];
                let r = self.px(Px::new("px_wrap").lit(&[p.on("plus") as i32]), &[a, m, soft, back], &u, false, self.ir.rod(a));
                self.limited(a, r, mask)
            }
            "edge" => {
                let a = self.image(k, n, 0);
                let u = [[p.pct("amount"), p.f("solid"), 0.0, 0.0]];
                let s = self.px(Px::new("px_solid"), &[a], &u, false, self.ir.rod(a));
                let s = self.blur(s, (p.f("radius") as f64 * self.px * 0.25).max(0.0));
                let f = self.ir.push(Op::Fill, &[s], &[], false, self.frame.union(&self.ir.rod(a)));
                let r = self.px(Px::new("px_edge"), &[a, f], &u, false, self.ir.rod(a));
                self.limited(a, r, mask)
            }
            "time" | "time.offset" | "time.speed" | "time.freeze" => {
                let at = self.times(n, &set, t).first().copied().unwrap_or(t);
                let r = self.at_time(k, n, at);
                let now = if mask.is_some() { self.at_time(k, n, t) } else { r };
                self.limited(now, r, mask)
            }
            "time.echo" => {
                let list: Vec<Vid> = self.times(n, &set, t).into_iter().map(|x| self.at_time(k, n, x)).collect();
                let r = self.echo(&list, &p);
                let first = list.first().copied().unwrap_or(r);
                self.limited(first, r, mask)
            }
            other => {
                if let Some(v) = self.flows(k, n, &kind, &p, mask) {
                    return v;
                }
                if let Some(v) = self.deeps_of(k, n, &kind, &p, mask) {
                    return v;
                }
                // (what a saver writes is what comes into it: `comp op=write`)
                if other == "saver" {
                    return self.image(k, n, 0);
                }
                if let Some(v) = self.more(k, n, &kind, &p, &set, mask) {
                    return v;
                }
                self.warn(format!("{}: nodes of type '{other}' are not drawn yet; its input is handed through", n.title()));
                self.handed(k, n)
            }
        }
    }
    fn handed(&mut self, k: &Key, n: &CompNode) -> Vid {
        let id = Build::through(n);
        match self.memo.get(&(k.0, id, k.2)) {
            Some(v) if id != 0 => *v,
            _ if n.out() == PortType::Mask => self.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY),
            _ => self.empty(),
        }
    }
    fn at_time(&mut self, k: &Key, n: &CompNode, t: Time) -> Vid {
        match self.memo.get(&(k.0, n.input(0), t)) {
            Some(v) if n.input(0) != 0 => *v,
            _ => self.empty(),
        }
    }
    /// A matte as a picture: white where it is solid, its number as the code of the display (as close as a power of it comes in scene light).
    fn seen(&mut self, m: Vid) -> Vid {
        let l = &self.of.space;
        let (white, half) = if l.scene {
            (l.swatch(self.plan, [1.0; 4]), l.swatch(self.plan, [0.5, 0.5, 0.5, 1.0])[1])
        } else {
            ([1.0; 4], l.code.tf.decode(l.code.tf.encode(1.0) * 0.5) as f32)
        };
        let g = (half / white[1].max(1e-6)).clamp(1e-4, 0.99).log2() / -1.0;
        self.px(Px::new("px_view"), &[m], &[[white[0], white[1], white[2], g]], false, Area::ALL)
    }
    /// What a keyer looks at instead of the picture, where it is to be blurred before.
    fn looked_at(&mut self, a: Vid, p: &P) -> Option<Vid> {
        let r = p.f("pre_blur") as f64 * self.px * 0.5;
        (r >= 0.05).then(|| self.blur(a, r))
    }
    /// A picture with a matte that was made apart from it; the matte itself where that is shown.
    fn with_matte(&mut self, a: Vid, m: Vid, p: &P) -> Vid {
        if p.i("view") == 1 {
            return m;
        }
        self.px(Px::new("px_alpha").lit(&[1]), &[a, m], &[[0.0, 1.0, 0.0, 0.0]], false, self.ir.rod(a))
    }
    /// The result of a keyer, or its matte.
    fn key_out(&mut self, v: Vid, p: &P) -> Vid {
        if p.i("view") == 1 { self.seen(v) } else { v }
    }
    fn view_rod(&self, a: Vid, p: &P) -> Area {
        if p.i("view") == 1 { Area::ALL } else { self.ir.rod(a) }
    }
    fn two_points(&self, p: &P, a: &str, b: &str) -> Row {
        let (a, b) = (p.v(a), p.v(b));
        [a[0] * self.w as f32, a[1] * self.h as f32, b[0] * self.w as f32, b[1] * self.h as f32]
    }
    fn over(&mut self, below: Vid, v: Vid, mask: Option<Vid>) -> Vid {
        if matches!(self.ir.vals[below].op, Op::Empty) && mask.is_none() {
            return v;
        }
        let r = self.merge(below, v, 0, 0, 0, [1.0, 1.0, 0.0, 1.0]);
        self.limited(below, r, mask)
    }
    /// Made of swatches only: no loader, no input.
    fn graphic(&self, v: Vid) -> bool {
        let x = &self.ir.vals[v];
        match &x.op {
            Op::Input(_) | Op::Key(_) | Op::Plate(_) => false,
            Op::Layer(i) => matches!(self.ir.layers[*i].layer.content, Content::Title | Content::Generator),
            Op::Px(p) if p.name == "px_mix" => self.graphic(x.ins[1]),
            _ => x.ins.iter().all(|i| self.graphic(*i)),
        }
    }
    /// `mix`: auto, light, log, codes (those of the light of the graph: of the display it is what the timeline mixes). White graphics are far brighter than diffuse white in scene light: their edges are mixed as on a display.
    fn merge(&mut self, b: Vid, f: Vid, op: i32, blend: i32, mix: i32, u: Row) -> Vid {
        let log = match mix {
            0 => (self.of.space.scene && self.graphic(f)) as i32,
            m => (m == 2) as i32,
        };
        let (rb, rf) = (self.ir.rod(b), self.ir.rod(f));
        let (no_b, no_f) = (matches!(self.ir.vals[b].op, Op::Empty), matches!(self.ir.vals[f].op, Op::Empty));
        // what needs no pixel work
        if no_f && matches!(op, 0 | 3 | 4 | 5 | 6 | 8 | 9 | 10) {
            return b;
        }
        if no_b && blend == 0 && u == [1.0, 1.0, 0.0, 1.0] && matches!(op, 0 | 2 | 4 | 5 | 6 | 9 | 10) {
            return f;
        }
        let rod = match op {
            1 | 2 => rf,
            3 | 8 => rb,
            7 => rb.cut(&rf),
            _ => rb.union(&rf),
        };
        if mix == 3 && self.of.space.code.tf != Transfer::Linear {
            let (b, f) = (self.coded(b), self.coded(f));
            let r = self.px(Px::new("px_merge").lit(&[op, blend, 0]), &[b, f], &[u], false, rod);
            let (rows, kind) = super::decode_rows(self.of.space.code, self.of.space.space);
            return self.px(Px::new("px_decode").lit(&[kind]), &[r], &rows, false, rod);
        }
        self.px(Px::new("px_merge").lit(&[op, blend, log]), &[b, f], &[u], false, rod)
    }
    /// In the codes of the light of the graph: of what was made of codes those themselves.
    fn coded(&mut self, v: Vid) -> Vid {
        if matches!(&self.ir.vals[v].op, Op::Px(p) if p.name == "px_decode") {
            return self.ir.vals[v].ins[0];
        }
        let (rows, kind) = super::encode_rows(self.of.space.code);
        let rod = self.ir.rod(v);
        self.px(Px::new("px_encode").lit(&[kind]), &[v], &rows, false, rod)
    }
    fn gain(&mut self, a: Vid, p: &P) -> Vid {
        let master = |v: [f32; 4], mul: bool| -> Row {
            let m = v[3];
            if mul { [v[0] * m, v[1] * m, v[2] * m, m] } else { [v[0] + m, v[1] + m, v[2] + m, m] }
        };
        let e = p.f("exposure").exp2();
        let g = master(p.v("gain"), true);
        let gm = master(p.v("gamma"), true);
        let u = [
            [g[0] * e, g[1] * e, g[2] * e, if p.on("alpha") { p.v("gain")[3] } else { 1.0 }],
            master(p.v("lift"), false),
            [1.0 / gm[0], 1.0 / gm[1], 1.0 / gm[2], 1.0 / gm[3]],
            master(p.v("offset"), false),
            [p.f("contrast"), p.f("pivot"), p.f("saturation"), 0.0],
            self.luma_row(),
        ];
        let plain = u[0] == [1.0; 4] && u[1] == [0.0; 4] && u[2] == [1.0; 4] && u[3] == [0.0; 4] && u[4][0] == 1.0 && u[4][2] == 1.0;
        if plain {
            return a;
        }
        // light that is added to what is not there
        let adds = !p.on("divide") && (u[1] != [0.0; 4] || u[3] != [0.0; 4]) || p.on("alpha") && (u[1][3] != 0.0 || u[3][3] != 0.0);
        let rod = if adds { Area::ALL } else { self.ir.rod(a) };
        self.px(Px::new("px_gain").lit(&[p.on("divide") as i32, p.on("alpha") as i32]), &[a], &u, false, rod)
    }
    fn hot(&self, c: [f32; 4]) -> [f32; 4] {
        let i = (0..3).max_by(|a, b| c[*a].total_cmp(&c[*b])).unwrap_or(1);
        std::array::from_fn(|k| (k == i) as u8 as f32)
    }
    fn replacement(&self, c: [f32; 4]) -> Row {
        let s = self.of.space.swatch(self.plan, c);
        let l = self.luma();
        let y = (s[0] * l[0] + s[1] * l[1] + s[2] * l[2]).max(1e-5);
        [s[0] / y, s[1] / y, s[2] / y, 0.0]
    }
    fn despill(&mut self, a: Vid, screen: [f32; 4], amount: f32, by: i32, replace: [f32; 4], light: f32) -> Vid {
        if amount <= 0.0 {
            return a;
        }
        let h = self.hot(screen);
        let r = self.replacement(replace);
        let u = [[h[0], h[1], h[2], amount], [r[0], r[1], r[2], light], self.luma_row()];
        self.px(Px::new("px_despill").lit(&[by]), &[a], &u, false, self.ir.rod(a))
    }
    fn key_u(&self, p: &P) -> KeyU {
        let c = self.of.space.swatch(self.plan, p.v("screen"));
        let h = self.hot(c);
        let mut u =
            KeyU { screen: [c[0], c[1], c[2], 1.0], hot: [h[0], h[1], h[2], 0.0], luma: self.luma_row(), ..bytemuck::Zeroable::zeroed() };
        u.a = [0.25, 1.0, 0.0, 0.0];
        u.b = [0.0, 1.0, 0.0, 1.0];
        u.e[1] = self.px as f32;
        if p.has("noise") {
            u.a = [p.pct("noise"), p.f("density"), p.pct("shadows"), p.f("invert")];
            u.b = [p.f("clip_black"), p.f("clip_white"), p.f("core_low"), p.f("core_high")];
            u.c = [p.pct("despill"), p.f("despill_by"), p.pct("spill_light"), p.pct("wrap")];
            u.replace = self.replacement(p.v("spill_color"));
            let k = self.px as f32;
            u.d = [p.f("core_shrink") * k, p.f("core_soft") * k, p.f("wrap_radius") * k, p.f("view")];
            u.e[0] = p.f("core");
            u.e[2] = p.f("pre_blur") * k * 0.5;
        }
        u
    }
    fn matte(&mut self, k: &Key, n: &CompNode, p: &P, a: Vid) -> Vid {
        let l = self.luma();
        let mut m = self.px(Px::new("px_channel").lit(&[p.i("source")]), &[a], &[[l[0], l[1], l[2], 0.0]], true, self.ir.rod(a));
        if let Some(g) = self.mask(k, n, 1) {
            let op = p.i("combine");
            m = if op == 4 { g } else { self.combine(Some(m), g, op) };
            // without a word about it, a connected matte replaces
        }
        m = self.grow(m, p.f("grow") as f64 * self.px);
        m = self.blur(m, p.f("blur") as f64 * self.px * 0.5);
        let u = [p.f("low"), p.f("high"), 1.0 / p.f("gamma").max(1e-3), p.f("invert")];
        if u != [0.0, 1.0, 1.0, 0.0] {
            let rod = if p.on("invert") || p.f("low") < 0.0 { Area::ALL } else { self.ir.rod(m) };
            m = self.px(Px::new("px_mlevel"), &[m], &[u], true, rod)
        }
        if let Some(c) = self.mask(k, n, 2).filter(|_| p.on("core")) {
            let rod = self.ir.rod(m).union(&self.ir.rod(c));
            m = self.px(Px::plain("px_max"), &[m, c], &[], true, rod)
        }
        if p.i("view") == 1 {
            return self.seen(m);
        }
        self.px(Px::new("px_alpha").lit(&[0]), &[a, m], &[[0.0, p.f("multiply"), 0.0, 0.0]], false, self.ir.rod(a).union(&self.ir.rod(m)))
    }
    fn echo(&mut self, list: &[Vid], p: &P) -> Vid {
        let Some((first, rest)) = list.split_first() else { return self.empty() };
        let decay = 1.0 - p.pct("decay");
        let mode = p.i("mode");
        let w: Vec<f32> = (0..list.len()).map(|i| decay.powi(i as i32)).collect();
        let sum: f32 = w.iter().sum();
        let mut acc = *first;
        match mode {
            // a weighted mean, each step mixes the next one in
            0 => {
                let mut total = w[0];
                for (v, w) in rest.iter().zip(&w[1..]) {
                    if *w <= 0.0 || sum <= 0.0 {
                        continue;
                    }
                    let k = w / (total + w);
                    total += w;
                    let rod = self.ir.rod(acc).union(&self.ir.rod(*v));
                    acc = self.px(Px::new("px_dissolve"), &[acc, *v], &[[k, 0.0, 0.0, 0.0]], false, rod)
                }
            }
            _ => {
                for (v, w) in rest.iter().zip(&w[1..]) {
                    let u = [*w; 4];
                    let x = if *w >= 1.0 { *v } else { self.px(Px::new("px_scale"), &[*v], &[u], false, self.ir.rod(*v)) };
                    let rod = self.ir.rod(acc).union(&self.ir.rod(x));
                    acc = match mode {
                        // what is now lies on top, or below
                        1 => self.merge(x, acc, 0, 0, 0, [1.0, 1.0, 0.0, 1.0]),
                        2 => self.merge(acc, x, 0, 0, 0, [1.0, 1.0, 0.0, 1.0]),
                        3 => self.px(Px::plain("px_lighter"), &[acc, x], &[], false, rod),
                        _ => self.merge(acc, x, 6, 0, 0, [1.0, 1.0, 0.0, 1.0]),
                    }
                }
            }
        }
        acc
    }
    // -------------------------------------------------------------- geometry
    fn transform(&self, p: &P, set: &ParamSet, t: Time) -> Mat3 {
        let mut turn = p.rad("rotation") as f64;
        if p.on("orient") {
            if let Some(d) = pn_model::curves::direction_of(set, "center", t) {
                turn += (d[1] as f64 * self.h).atan2(d[0] as f64 * self.w)
            }
        }
        let pv = p.v("pivot");
        place_matrix(self.w, self.h, p.v("center"), p.v("scale"), turn, [pv[0] as f64, pv[1] as f64], [p.on("flip_h"), p.on("flip_v")])
    }
    /// Tracking offset, scale and rotation about `c` (frame pixels).
    fn tracked(&self, p: &P, c: Pt) -> Mat3 {
        let (d, s, r) = (p.v("track_pos"), p.f("track_scale") as f64, p.rad("track_rotation") as f64);
        let tr = |x: f64, y: f64| Mat3([1., 0., x, 0., 1., y, 0., 0., 1.]);
        let turn = Mat3([r.cos() * s, -r.sin() * s, 0., r.sin() * s, r.cos() * s, 0., 0., 0., 1.]);
        tr(c[0] + d[0] as f64 * self.w, c[1] + d[1] as f64 * self.h).mul(&turn).mul(&tr(-c[0], -c[1]))
    }
    fn mask_shape(&mut self, rect: bool, p: &P) -> Vid {
        let (c, s) = (p.v("center"), p.v("size"));
        let c0 = [c[0] as f64 * self.w, c[1] as f64 * self.h];
        let m = self.tracked(p, c0);
        let c1 = m.apply([c0[0], c0[1], 1.0]);
        let k = p.f("track_scale") as f64;
        let (hx, hy) = (s[0] as f64 * self.w * k, s[1] as f64 * self.h * k);
        let a = (p.rad("rotation") + p.rad("track_rotation")) as f64;
        let soft = p.f("softness") as f64 * self.px * k;
        let radius = (p.f("radius") as f64 * self.px * k).min(hx).min(hy);
        let u = [[c1[0] as f32, c1[1] as f32, hx as f32, hy as f32], [a.cos() as f32, a.sin() as f32, soft as f32, radius as f32]];
        let (ex, ey) = ((hx * a.cos()).abs() + (hy * a.sin()).abs(), (hx * a.sin()).abs() + (hy * a.cos()).abs());
        let rod = Area::new(c1[0] - ex, c1[1] - ey, c1[0] + ex, c1[1] + ey).grown(soft * 0.5 + 1.0, soft * 0.5 + 1.0);
        if hx <= 0.0 || hy <= 0.0 {
            return self.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY);
        }
        self.px(Px::at(if rect { "px_rect" } else { "px_ellipse" }), &[], &u, true, rod)
    }
    /// Outlines of one node, each joined to those before it.
    fn mask_path(&mut self, shapes: &[Arc<VShape>], p: &P, t: Time, spline: bool) -> Vid {
        let (soft, expand) = (p.f("softness") as f64 * self.px, p.f("expand") as f64 * self.px);
        // they are tracked about the middle of all of them
        let mut mid = [0.0, 0.0];
        let mut n = 0.0;
        for q in shapes.iter().filter(|s| !s.off).flat_map(|s| s.at(t)) {
            mid = [mid[0] + q.p[0] as f64, mid[1] + q.p[1] as f64];
            n += 1.0
        }
        let mid = [mid[0] / f64::max(n, 1.0) * self.w, mid[1] / f64::max(n, 1.0) * self.h];
        let m = self.tracked(p, mid);
        outlines(&mut self.ir, shapes, t, [self.w, self.h], self.px * p.f("track_scale") as f64, &m, (soft, expand, spline))
    }
    /// Strokes of a round brush, each joined to those before it.
    fn mask_paint(&mut self, shapes: &[Arc<VShape>], p: &P, t: Time) -> Vid {
        let k = p.f("track_scale") as f64;
        let r = p.f("width") as f64 * self.px * k * 0.5;
        let soft = r * p.f("softness") as f64;
        let on = || shapes.iter().filter(|s| !s.off);
        let all: Vec<pn_model::vector::VPoint> = on().flat_map(|s| s.at(t)).collect();
        if all.is_empty() || r <= 0.0 {
            return self.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY);
        }
        let n = all.len() as f64;
        let mid = [0, 1].map(|c| all.iter().map(|q| q.p[c] as f64).sum::<f64>() / n);
        let m = self.tracked(p, [mid[0] * self.w, mid[1] * self.h]);
        let (w, h) = (self.w, self.h);
        let map = |q: Pt| {
            let r = m.apply([q[0] * w, q[1] * h, 1.0]);
            [r[0] / r[2], r[1] / r[2]]
        };
        let mut acc: Option<Vid> = None;
        for s in on() {
            let mut l = outline::line(&s.at(t), s.open, &map, self.px, 0.08);
            if l.pts.len() == 1 {
                l.pts.push(l.pts[0])
            }
            l.feather = vec![[r, soft]; l.pts.len()];
            let j = Job::strokes(vec![l], s.opacity);
            let rod = j.area;
            let v = self.ir.push(Op::Raster(Arc::new(j)), &[], &[], true, rod);
            // an eraser takes away from what is painted so far, and from nothing where nothing is
            acc = match (acc, s.op) {
                (None, ShapeOp::Subtract | ShapeOp::Intersect) => None,
                (None, _) => Some(v),
                (Some(a), op) => Some(self.combine(Some(a), v, op as i32)),
            }
        }
        match acc {
            Some(v) => v,
            None => self.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY),
        }
    }
    fn shape(&mut self, n: &CompNode, p: &P) -> Vid {
        let k = self.px;
        let t = p.time();
        let (c, s) = (p.v("center"), p.v("size"));
        let (w, h) = (s[0] as f64 * k, s[1] as f64 * k);
        let tol = 0.03;
        let radius = p.f("radius") as f64 * k;
        let kind = p.i("type");
        let mut lines: Vec<Line> = match kind {
            0 => vec![Line::closed(outline::rectangle(w, h, radius, tol))],
            1 => vec![Line::closed(outline::ellipse(w, h, tol))],
            2 => vec![Line::closed(outline::rounded(&outline::star(w, h, p.i("sides").max(3) as usize, 1.0, true), radius, tol))],
            3 => vec![Line::closed(outline::rounded(
                &outline::star(w, h, p.i("sides").max(3) as usize, p.pct("inner") as f64, false),
                radius,
                tol,
            ))],
            4 | 5 => vec![Line { pts: vec![[-w * 0.5, 0.0], [w * 0.5, 0.0]], ..Default::default() }],
            _ => vec![],
        };
        let path = kind == 6;
        let at = if path { [0.0, 0.0] } else { [c[0] as f64 * self.w, c[1] as f64 * self.h] };
        if path {
            // the outlines of the node are drawn where they are
            for o in n.shapes.iter().filter(|o| !o.off) {
                let (fw, fh) = (self.w, self.h);
                let mut l = outline::line(&o.at(t), o.open, &|q| [q[0] * fw, q[1] * fh], k, tol);
                l.feather.clear();
                lines.push(l)
            }
        }
        // place of the shape in the frame
        let r = p.rad("rotation") as f64;
        let scale = p.f("scale") as f64;
        let tr = |x: f64, y: f64| Mat3([1., 0., x, 0., 1., y, 0., 0., 1.]);
        let turn = |a: f64, s: f64| Mat3([a.cos() * s, -a.sin() * s, 0., a.sin() * s, a.cos() * s, 0., 0., 0., 1.]);
        let pivot = if path { [c[0] as f64 * self.w, c[1] as f64 * self.h] } else { [0.0, 0.0] };
        let own = match path {
            true => tr(pivot[0], pivot[1]).mul(&turn(r, scale)).mul(&tr(-pivot[0], -pivot[1])),
            false => tr(at[0], at[1]).mul(&turn(r, scale)),
        };
        let center = [c[0] as f64 * self.w, c[1] as f64 * self.h];
        let own = self.tracked(p, center).mul(&own);
        // trim first: dashes and caps belong to what is left
        let (a, b, o) = (p.pct("trim_start") as f64, p.pct("trim_end") as f64, p.pct("trim_offset") as f64);
        let trimmed: Vec<Line> = lines.iter().filter_map(|l| l.trimmed(a, b, o)).collect();
        let line_kind = kind == 4 || kind == 5;
        let fills = p.on("fill") && !line_kind;
        let strokes = p.on("stroke") || line_kind;
        let st = Stroke {
            width: p.f("stroke_width") as f64 * k,
            join: [Join::Miter, Join::Round, Join::Bevel][p.i("join").clamp(0, 2) as usize],
            cap: [Cap::Butt, Cap::Round, Cap::Square][p.i("cap").clamp(0, 2) as usize],
            miter: p.f("miter") as f64,
        };
        let side = p.i("stroke_side");
        let (dash, gap, doff) = (p.f("dash") as f64 * k, p.f("gap") as f64 * k, p.f("dash_offset") as f64 * k);
        let mut pieces: Vec<Vec<Pt>> = vec![];
        let mut heads: Vec<Vec<Pt>> = vec![];
        if strokes && st.width > 0.0 {
            let st = Stroke { width: if side == 0 || line_kind { st.width } else { st.width * 2.0 }, ..st };
            for l in &trimmed {
                let list = if dash > 0.0 { l.dashed(dash, gap, doff) } else { vec![l.clone()] };
                list.iter().for_each(|l| pieces.extend(outline::stroke(l, &st, tol)))
            }
            if kind == 5 {
                for l in trimmed.iter().filter(|l| l.pts.len() > 1) {
                    heads.extend(arrow_heads(l, p.f("head") as f64 * k, p.i("heads")))
                }
            }
        }
        // copies
        let copies = p.i("repeat").clamp(1, 256);
        let (ro, rr, rs, rl) = (p.v("repeat_offset"), p.rad("repeat_rotation") as f64, p.f("repeat_scale") as f64, p.pct("repeat_opacity"));
        let rc = p.v("repeat_center");
        let rc = [rc[0] as f64 * self.w, rc[1] as f64 * self.h];
        let places: Vec<(Mat3, f32)> = (0..copies)
            .map(|i| {
                let x = i as f64;
                let m = tr(ro[0] as f64 * k * x, ro[1] as f64 * k * x)
                    .mul(&tr(rc[0], rc[1]))
                    .mul(&turn(rr * x, rs.powf(x)))
                    .mul(&tr(-rc[0], -rc[1]));
                let o = if copies > 1 { 1.0 + (rl - 1.0) * i as f32 / (copies - 1) as f32 } else { 1.0 };
                (m.mul(&own), o)
            })
            .collect();
        let soft = p.f("softness") as f64 * k;
        let job = |polys: &[Line], even_odd: bool| -> Job {
            let flat = places.iter().all(|x| x.1 == 1.0);
            let moved = |m: &Mat3| -> Vec<Line> {
                polys
                    .iter()
                    .map(|l| Line {
                        pts: l.pts.iter().map(|q| m.apply([q[0], q[1], 1.0])).map(|q| [q[0], q[1]]).collect(),
                        closed: true,
                        feather: vec![],
                    })
                    .collect()
            };
            let parts = if flat && !even_odd {
                vec![Part { lines: places.iter().flat_map(|x| moved(&x.0)).collect(), weight: 1.0 }]
            } else {
                places.iter().rev().map(|x| Part { lines: moved(&x.0), weight: x.1 }).collect()
            };
            Job::new(parts, even_odd, soft, 0.0, false)
        };
        let raster = |b: &mut Self, j: Job| {
            let rod = j.area;
            b.ir.push(Op::Raster(Arc::new(j)), &[], &[], true, rod)
        };
        let opacity = p.pct("opacity");
        let mut out = self.empty();
        let even = p.on("even_odd");
        let body = |lines: &[Line]| -> Vec<Line> {
            lines.iter().filter(|l| l.pts.len() > 2).map(|l| Line { closed: true, ..l.clone() }).collect()
        };
        // trimming cuts the stroke; the fill is that of the piece that is left
        let solid = if path { self.shape_boolean(n, t, &own, soft) } else { None };
        let fill_cover = if fills || (strokes && side != 0 && !line_kind) {
            Some(match solid {
                Some(v) if copies == 1 && a <= 0.0 && b >= 1.0 => v,
                _ => {
                    let j = job(&body(&trimmed), even);
                    raster(self, j)
                }
            })
        } else {
            None
        };
        if let Some(v) = fill_cover.filter(|_| fills) {
            out = self.painted(v, p, "fill", opacity)
        }
        if !pieces.is_empty() || !heads.is_empty() {
            let polys: Vec<Line> = pieces.into_iter().chain(heads).map(Line::closed).collect();
            let j = job(&polys, false);
            let mut v = raster(self, j);
            if let Some(f) = fill_cover.filter(|_| side != 0 && !line_kind) {
                v = self.combine(Some(v), f, if side == 1 { 2 } else { 1 })
            }
            let s = self.painted(v, p, "stroke", opacity);
            out = self.merge(out, s, 0, 0, 0, [1.0, 1.0, 0.0, 1.0])
        }
        out
    }
    /// Outlines with operations between them: their joined coverage.
    fn shape_boolean(&mut self, n: &CompNode, t: Time, own: &Mat3, soft: f64) -> Option<Vid> {
        let list: Vec<&Arc<VShape>> = n.shapes.iter().filter(|s| !s.off && !s.open).collect();
        if list.len() < 2 || list.iter().skip(1).all(|s| s.op == ShapeOp::Add) && list.iter().all(|s| !s.invert && s.opacity == 1.0) {
            return None;
        }
        Some(outlines(&mut self.ir, &n.shapes, t, [self.w, self.h], self.px, own, (soft, 0.0, false)))
    }
    /// Coverage with a colour: a fill may be a gradient.
    fn painted(&mut self, cover: Vid, p: &P, what: &str, opacity: f32) -> Vid {
        let name = |s: &str| format!("{what}_{s}");
        let o = opacity * p.pct(&name("opacity"));
        let rod = self.ir.rod(cover);
        let c = self.swatch(p.v(&name("color")));
        let type_ = if what == "fill" { p.i("fill_type") } else { 0 };
        let paint = if type_ == 0 {
            self.px(Px::new("px_color"), &[], &[c.map(|x| x * o)], false, Area::ALL)
        } else {
            let d = self.swatch(p.v("fill_color_b"));
            let u = [c.map(|x| x * o), d.map(|x| x * o), self.two_points(p, "fill_from", "fill_to")];
            self.px(Px::at("px_gradient").lit(&[type_ - 1]), &[], &u, false, Area::ALL)
        };
        self.px(Px::new("px_alpha").lit(&[1]), &[paint, cover], &[[0.0, 1.0, 0.0, 0.0]], false, rod)
    }
}
/// The joined coverage of outlines; `k`: px per px@1080 (feathers), `m`: where frame pixels go.
#[allow(clippy::too_many_arguments)]
/// The size a picture of the frame gets: 0 = as it is, or as the other direction asks.
fn resized(frame: [f64; 2], want: [f64; 2], how: i32) -> [f64; 2] {
    let z = [0, 1].map(|i| (want[i] > 0.0).then(|| want[i] / frame[i].max(1e-6)));
    match (z, how) {
        ([None, None], _) => [1.0; 2],
        ([Some(x), None] | [None, Some(x)], _) => [x; 2],
        ([Some(x), Some(y)], 0) => [x, y],
        ([Some(x), Some(y)], 1) => [x.min(y); 2],
        ([Some(x), Some(y)], _) => [x.max(y); 2],
    }
}
/// In the order of `comp_kinds::GAMUTS`; None: that of the composition.
fn gamut(i: i32) -> Option<Gamut> {
    use Gamut::*;
    const ALL: [Gamut; 16] = [Rec709, Rec2020, P3D65, P3Dci, Ap0, Ap1, AdobeRgb, SGamut3, SGamut3Cine, VGamut, DGamut, Awg3, Awg4, CinemaGamut, DavinciWide, RedWide];
    ALL.get((i - 1).max(-1) as usize).copied()
}
/// `look`: softness, expansion (px), and whether the points are those of a uniform cubic B-spline.
pub(crate) fn outlines(ir: &mut Ir, shapes: &[Arc<VShape>], t: Time, size: [f64; 2], k: f64, m: &Mat3, look: (f64, f64, bool)) -> Vid {
    let (soft, expand, spline) = look;
    let mut acc: Option<Vid> = None;
    let mut open: Option<(Vec<Line>, f32)> = None;
    let map = |q: Pt| {
        let r = m.apply([q[0] * size[0], q[1] * size[1], 1.0]);
        [r[0] / r[2], r[1] / r[2]]
    };
    let cover = |ir: &mut Ir, lines: Vec<Line>, weight: f32, invert: bool, wider: f64| {
        let j = Job::new(vec![Part { lines, weight }], false, soft, expand + wider, invert);
        let rod = j.area;
        ir.push(Op::Raster(Arc::new(j)), &[], &[], true, rod)
    };
    let join = |ir: &mut Ir, acc: Option<Vid>, v: Vid, op: ShapeOp| -> Vid {
        let Some(a) = acc else {
            return if op == ShapeOp::Subtract || op == ShapeOp::Intersect {
                // the first one works on the whole frame
                let all = ir.push(Op::Px(Px::new("px_one")), &[], &[[1.0, 0., 0., 0.]], true, Area::ALL);
                let rod = if op == ShapeOp::Subtract { Area::ALL } else { ir.rod(v) };
                ir.push(Op::Px(Px::plain("px_combine").lit(&[op as i32])), &[all, v], &[], true, rod)
            } else {
                v
            };
        };
        let (ra, rv) = (ir.rod(a), ir.rod(v));
        let rod = match op {
            ShapeOp::Subtract => ra,
            ShapeOp::Intersect => ra.cut(&rv),
            _ => ra.union(&rv),
        };
        ir.push(Op::Px(Px::plain("px_combine").lit(&[op as i32])), &[a, v], &[], true, rod)
    };
    for s in shapes.iter().filter(|s| !s.off && !s.open) {
        let pts = s.at(t);
        let pts = if spline { pn_model::vector::b_spline(&pts, false) } else { pts };
        let l = outline::line(&pts, false, &map, k, 0.03);
        let wider = s.expand_at(t) as f64 * k;
        // neighbours that are simply added are drawn together
        if s.op == ShapeOp::Add && !s.invert && s.opacity == 1.0 && l.feather.is_empty() && wider == 0.0 {
            match &mut open {
                Some((v, _)) => v.push(l),
                None => open = Some((vec![l], 1.0)),
            }
            continue;
        }
        if let Some((v, w)) = open.take() {
            let x = cover(ir, v, w, false, 0.0);
            acc = Some(join(ir, acc, x, ShapeOp::Add))
        }
        let x = cover(ir, vec![l], s.opacity, s.invert, wider);
        acc = Some(join(ir, acc, x, s.op))
    }
    if let Some((v, w)) = open {
        let x = cover(ir, v, w, false, 0.0);
        acc = Some(join(ir, acc, x, ShapeOp::Add))
    }
    acc.unwrap_or_else(|| ir.push(Op::Px(Px::new("px_one")), &[], &[[0.0; 4]], true, Area::EMPTY))
}
fn arrow_heads(l: &Line, size: f64, which: i32) -> Vec<Vec<Pt>> {
    let n = l.pts.len();
    let head = |tip: Pt, from: Pt| -> Vec<Pt> {
        let d = outline::sub(tip, from);
        let d = outline::mul(d, 1.0 / outline::len(d).max(1e-9));
        let v = [-d[1], d[0]];
        let base = outline::sub(tip, outline::mul(d, size * 0.5));
        let tip = outline::add(tip, outline::mul(d, size * 0.5));
        let mut p = vec![tip, outline::add(base, outline::mul(v, size * 0.55)), outline::sub(base, outline::mul(v, size * 0.55))];
        let area: f64 = (0..3).map(|i| (p[i], p[(i + 1) % 3])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum();
        if area < 0.0 {
            p.reverse()
        }
        p
    };
    let mut out = vec![];
    if which != 1 {
        out.push(head(l.pts[n - 1], l.pts[n - 2]))
    }
    if which != 0 {
        out.push(head(l.pts[0], l.pts[1]))
    }
    out
}
/// Pixel operations that give the same before and after a filtering: linear ones.
fn commutes(name: &str) -> bool {
    matches!(name, "px_scale" | "px_opaque")
}
fn near_identity(m: &Mat3, size: f64) -> bool {
    let k = m.0.map(|x| x / m.0[8]);
    let id = Mat3::ID.0;
    (0..9).all(|i| (k[i] - id[i]).abs() * if i % 3 == 2 { 1.0 } else { size } * if i >= 6 { size } else { 1.0 } < 1e-3)
}
/// Frame pixels -> frame pixels: scaled and turned about `pivot`, which then lies at `center` (both 0..1 of the frame).
fn place_matrix(w: f64, h: f64, center: [f32; 4], scale: [f32; 4], turn: f64, pivot: [f64; 2], flip: [bool; 2]) -> Mat3 {
    let tr = |x: f64, y: f64| Mat3([1., 0., x, 0., 1., y, 0., 0., 1.]);
    let (sx, sy) = (scale[0] as f64 * if flip[0] { -1.0 } else { 1.0 }, scale[1] as f64 * if flip[1] { -1.0 } else { 1.0 });
    let (c, s) = (turn.cos(), turn.sin());
    // center is where the middle of the picture goes when the pivot is its middle
    let (px, py) = (pivot[0] * w, pivot[1] * h);
    let (cx, cy) = (center[0] as f64 * w + px - 0.5 * w, center[1] as f64 * h + py - 0.5 * h);
    tr(cx, cy).mul(&Mat3([c * sx, -s * sy, 0., s * sx, c * sy, 0., 0., 0., 1.])).mul(&tr(-px, -py))
}
/// Where the four corners of the frame go. None: they lie on a line.
fn corners(w: f64, h: f64, p: &P) -> Option<Mat3> {
    let q = ["top_left", "top_right", "bottom_left", "bottom_right"].map(|k| {
        let v = p.v(k);
        [v[0] as f64 * w, v[1] as f64 * h]
    });
    let m = fx::square_to_quad(q)?;
    let m = m.mul(&Mat3::diag(1.0 / w, 1.0 / h, 1.0));
    let det = {
        let a = &m.0;
        a[0] * (a[4] * a[8] - a[5] * a[7]) - a[1] * (a[3] * a[8] - a[5] * a[6]) + a[2] * (a[3] * a[7] - a[4] * a[6])
    };
    (det.abs() > 1e-9).then_some(m)
}
/// Time in a source that a loader shows; None: nothing.
/// How long a recording is; None: it has no end.
fn media_end(m: &MediaItem, stream: u32) -> Option<Time> {
    let v = m.info.video.get(stream as usize).or(m.info.video.first()).filter(|_| !m.info.is_still())?;
    Some(if v.duration.0 > 0 { v.duration } else { v.rate.from_frame(v.frames) }).filter(|d| d.0 > 0)
}
fn load_time(n: &CompNode, p: &P, t: Time, end: Option<Time>) -> Option<Time> {
    let speed = p.f("speed") as f64;
    let mut at = n.src_in + Time::from_secs(p.f("start") as f64) + t.mul_f64(speed);
    // speeds are single floats: what they round does not lead to the frame before, and backwards, where the moment just before counts, not to the next
    let rounded = if p.f("start") != 0.0 || speed.fract() != 0.0 { Time(FLICKS / 200_000) + t.abs().mul_f64(2e-7) } else { Time::ZERO };
    if speed < 0.0 {
        at -= Time(1) + rounded
    } else {
        at += rounded
    }
    let Some(end) = end else { return Some(at.max(Time::ZERO)) };
    let inside = at >= Time::ZERO && at < end;
    Some(match p.i("ends") {
        _ if inside => at,
        1 => return None,
        2 => Time(at.0.rem_euclid(end.0)),
        3 => {
            let x = at.0.rem_euclid(end.0 * 2);
            Time(if x < end.0 { x } else { end.0 * 2 - 1 - x })
        }
        _ => at.clamp(Time::ZERO, end - Time(1)),
    })
}
