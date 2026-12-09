//! Pictures of nodes, kept while a frame stands still: what noise reduction, effects, detail and the clean-up of a key made of the nodes before them.
//! An edit further down the graph (or of the display rendering) then does not make them again. Nothing is kept of a frame that is seen once, so
//! playback and exports cost nothing.
//!
//! A picture is found again only when everything that decides it is the same, byte for byte: the source frame and how it is laid out, the nodes up
//! to there with their curves, windows and LUTs, the work itself, the moment, the size and the quality. What depends on more than that (other
//! frames, files, masks) is not kept at all.
use crate::compose::Renderer;
use crate::grade::{Compiled, Graph, SOURCE, Stage, Val, Vid, Work};
use crate::layer::*;
use crate::*;
use parking_lot::Mutex;
use std::collections::{HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Weak;

/// What decides a picture.
#[derive(Clone)]
pub(crate) struct Key {
    /// (not held: a frame that is gone is decoded anew, as another one; its address stays taken as long as this is here)
    frame: Weak<pn_media::VideoFrame>,
    second: Option<Weak<pn_media::VideoFrame>>,
    texs: Vec<Tex>,
    bytes: Arc<Vec<u8>>,
}
impl Key {
    fn same(&self, o: &Key) -> bool {
        self.frame.ptr_eq(&o.frame)
            && match (&self.second, &o.second) {
                (Some(a), Some(b)) => a.ptr_eq(b),
                (None, None) => true,
                _ => false,
            }
            && self.texs.len() == o.texs.len()
            && self.texs.iter().zip(&o.texs).all(|(a, b)| a.ptr_eq(b))
            && self.bytes == o.bytes
    }
}
struct Kept {
    key: Key,
    tex: Tex,
    used: u64,
}
#[derive(Default)]
struct State {
    clock: u64,
    kept: Vec<Kept>,
    /// Frames that were rendered lately (with how they are laid out): one that comes again stands still.
    seen: VecDeque<u64>,
}
#[derive(Default)]
pub(crate) struct NodeCache(Mutex<State>);
/// Pictures, and bytes of them.
const MOST: usize = 12;
const BYTES: u64 = 512 << 20;
const SEEN: usize = 16;

fn bytes_of(t: &Tex) -> u64 {
    let per = if t.format() == fmt::R16F { 2 } else if t.format() == fmt::RGBA32F { 16 } else { 8 };
    t.width() as u64 * t.height() as u64 * per
}
impl NodeCache {
    pub(crate) fn global() -> &'static NodeCache {
        static C: std::sync::OnceLock<NodeCache> = std::sync::OnceLock::new();
        C.get_or_init(Default::default)
    }
    fn get(&self, k: &Key) -> Option<Tex> {
        let mut s = self.0.lock();
        s.clock += 1;
        let now = s.clock;
        let hit = s.kept.iter_mut().find(|x| x.key.same(k))?;
        hit.used = now;
        Some(hit.tex.clone())
    }
    /// A picture that the GPU has finished.
    fn put(&self, key: Key, tex: Tex) {
        let mut s = self.0.lock();
        s.clock += 1;
        let used = s.clock;
        if s.kept.iter().any(|x| x.key.same(&key)) {
            return;
        }
        s.kept.push(Kept { key, tex, used });
        while s.kept.len() > MOST || s.kept.iter().map(|k| bytes_of(&k.tex)).sum::<u64>() > BYTES {
            let Some(i) = (0..s.kept.len()).min_by_key(|i| s.kept[*i].used) else { break };
            s.kept.swap_remove(i);
        }
    }
    /// The frame was rendered before; it is remembered now.
    fn again(&self, source: u64) -> bool {
        let mut s = self.0.lock();
        let had = s.seen.contains(&source);
        if !had {
            if s.seen.len() >= SEEN {
                s.seen.pop_front();
            }
            s.seen.push_back(source);
        }
        had
    }
    /// Forgets everything (a project is closed, memory is short).
    pub(crate) fn purge(&self) {
        *self.0.lock() = State::default()
    }
}
/// One frame of one layer, as its graph begins with it.
pub(crate) struct Memo {
    base: Key,
    again: bool,
}
impl Memo {
    /// None: nothing of this layer is kept.
    pub(crate) fn of(env: &Env, l: &Layer, p: &Prepared, set: &Setup, comp: &Compiled) -> Option<Memo> {
        let Src::Yuv(frame) = &p.src else { return None };
        // what is made of several frames, or of files that may change under their name
        if p.between.is_some() || p.steady.get().is_some_and(|s| s.is_some()) || !set.steady.is_empty() || !set.settled || !comp.matte_files.is_empty() {
            return None;
        }
        let plan = env.plan;
        let mut b: Vec<u8> = bytemuck::bytes_of(&set.u).to_vec();
        let text = format!(
            "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            (set.kind, set.taps, set.bits, set.scissor, set.alpha),
            set.path,
            set.reduce,
            (p.sw.to_bits(), p.sh.to_bits(), p.linear.is_some(), p.reading.is_some()),
            p.second.as_ref().map(|s| s.1.to_bits()),
            plan.opts,
            plan.stages(l).node,
            plan.out,
            plan.rendering(),
            (plan.seq.width, plan.seq.height, plan.seq.rate),
            (l.local_t, l.seq_t),
            l.src_space,
            (l.clip.id, l.clip.stream),
            l.media.as_ref().map(|m| (m.id, m.exposure.to_bits())),
        );
        b.extend(text.bytes());
        networks::versions(&plan.project).iter().for_each(|n| b.extend(n.to_le_bytes()));
        let mut h = std::hash::DefaultHasher::new();
        (Arc::as_ptr(frame) as usize, &b).hash(&mut h);
        let texs: Vec<Tex> = set.cam.iter().cloned().collect();
        let again = NodeCache::global().again(h.finish());
        Some(Memo { base: Key { frame: Arc::downgrade(frame), second: p.second.as_ref().map(|s| Arc::downgrade(&s.0)), texs, bytes: Arc::new(b) }, again })
    }
    /// The key of a value of the graph; None: it depends on more than is in it.
    fn key(&self, comp: &Compiled, graph: &Graph, v: Vid) -> Option<Key> {
        let mut seen = HashSet::new();
        let mut todo = vec![v];
        let mut vals: Vec<Vid> = vec![];
        while let Some(x) = todo.pop() {
            if !seen.insert(x) {
                continue;
            }
            vals.push(x);
            match &graph.vals[x] {
                Val::Source => {}
                Val::Op(o) => todo.extend(o.src.iter().copied().chain(o.key)),
                Val::Work(w, s) => {
                    if !kept(w) {
                        return None;
                    }
                    todo.push(*s)
                }
            }
        }
        vals.sort_unstable();
        let last = vals.iter().filter_map(|x| if let Val::Op(o) = &graph.vals[*x] { Some(o.node as usize) } else { None }).max();
        let mut b = (*self.base.bytes).clone();
        for x in &vals {
            b.extend(format!("{x} {:?}", graph.vals[*x]).bytes())
        }
        b.extend(format!("{v}").bytes());
        let mut texs = self.base.texs.clone();
        if let Some(n) = last {
            let m = comp.marks.get(n)?;
            b.extend_from_slice(bytemuck::cast_slice(comp.nodes.get(..=n)?));
            b.extend_from_slice(bytemuck::cast_slice(comp.curves.get(..m[0])?));
            b.extend_from_slice(bytemuck::cast_slice(comp.wins.get(..m[1])?));
            b.extend_from_slice(bytemuck::cast_slice(comp.pts.get(..m[2])?));
            texs.extend(comp.luts.get(..m[3])?.iter().cloned());
        }
        Some(Key { texs, bytes: Arc::new(b), ..self.base.clone() })
    }
    /// What is there already of the works of these stages.
    pub(crate) fn found(&self, comp: &Compiled, graph: &Graph, stages: &[&Stage]) -> Vec<(Vid, Tex)> {
        let works = stages.iter().flat_map(|s| s.works.iter().copied());
        works.filter_map(|v| Some((v, NodeCache::global().get(&self.key(comp, graph, v)?)?))).collect()
    }
    /// Keeps the picture of a work, as soon as the GPU has made it and if the frame stands still.
    pub(crate) fn keep(&self, cmd: &mut Cmd, comp: &Compiled, graph: &Graph, v: Vid, t: &Tex) {
        if !self.again {
            return;
        }
        let Some(k) = self.key(comp, graph, v) else { return };
        let t = t.clone();
        cmd.on_done(move |g| {
            if g.ok {
                NodeCache::global().put(k, t)
            }
        });
    }
}
/// The work of a node that depends on nothing but its input, its parameters and the moment.
fn kept(w: &Work) -> bool {
    match w {
        Work::Denoise(sp) => !sp.temporal(),
        Work::Detail(_) | Work::Matte(_) | Work::KeyBlur(_) | Work::Around(..) | Work::Calm | Work::Size(..) | Work::Keep => true,
        // a picture of its own
        Work::External(..) => false,
        // effects of files, of compositions, of plug-ins (which may be others by then) and of neighbouring frames are made every time
        Work::Fx(f) => {
            let Some(s) = schemas::video_fx(&f.kind) else { return false };
            let files = s.defs.iter().any(|d| d.ty == ParamType::Str && !f.params.text(d.id).is_empty());
            f.comp == 0 && f.masks.is_empty() && !files && s.flags & schemas::fx_flags::TEMPORAL == 0 && f.kind != "chroma_key" && !f.kind.starts_with(pn_model::plug::PLUG) && !f.kind.starts_with(pn_model::plugins::OFX)
        }
    }
}
/// Which programs have to run, and which works, when some of the works are there: from the end backwards, what nobody reads is not made.
pub(crate) fn needed(graph: &Graph, stages: &[&Stage], there: &HashSet<Vid>, alpha: bool) -> (Vec<bool>, HashSet<Vid>) {
    let mut need: HashSet<Vid> = HashSet::new();
    let (mut run, mut works) = (vec![false; stages.len()], HashSet::new());
    for (i, s) in stages.iter().enumerate().rev() {
        // the last one is the picture
        run[i] = i + 1 == stages.len() || s.stores.iter().any(|x| need.contains(&x.1));
        if run[i] {
            need.extend(&s.loads);
            if alpha {
                need.insert(SOURCE);
            }
        }
        for w in s.works.iter().rev() {
            if !need.contains(w) || there.contains(w) {
                continue;
            }
            works.insert(*w);
            if let Val::Work(_, src) = &graph.vals[*w] {
                need.insert(*src);
            }
            if alpha {
                need.insert(SOURCE);
            }
        }
    }
    (run, works)
}
impl Renderer {
    /// Forgets the pictures of nodes.
    pub fn forget_nodes() {
        NodeCache::global().purge()
    }
}
