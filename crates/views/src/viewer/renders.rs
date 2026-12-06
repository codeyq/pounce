//! Pictures besides the one that plays: the reference of a comparison, trim frames, the thumbnail of a target that is not on screen. One
//! background thread renders the newest wish of every slot; what nobody wishes any more is dropped, not finished (E-6).
use parking_lot::{Condvar, Mutex};
use pn_base::*;
use pn_engine::Engine;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::scopes::Source as Shot;
use pn_render::{Plan, Quality, RenderOpts, Renderer};
use pn_ui::prelude::Waker;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Weak};

#[derive(Clone)]
pub enum Want {
    /// A timeline at a time.
    Frame { project: ProjectRef, seq: Id, t: Time, w: u32, h: u32, only: Option<Id>, ungraded: bool, key: Option<(Id, Id)>, draft: bool },
    /// A part of a frame that is made in this size: left, top, width, height in its pixels.
    Part { project: ProjectRef, seq: Id, t: Time, w: u32, h: u32, at: [u32; 4] },
    /// What a node of a composition makes, in the clip that shows it; a part of the frame alone (bits of 0..1).
    Node { project: ProjectRef, seq: Id, t: Time, w: u32, h: u32, clip: Id, fx: Option<Id>, comp: Id, node: Id, roi: Option<[u32; 4]>, draft: bool },
    /// A picture file (grabbed still); its space when the file does not say.
    File { path: PathBuf, space: String, peak: f32, sizing: ParamSet, frame: (u32, u32) },
}
impl PartialEq for Want {
    fn eq(&self, o: &Want) -> bool {
        match (self, o) {
            (
                Want::Frame { project, seq, t, w, h, only, ungraded, key, draft },
                Want::Frame { project: p2, seq: s2, t: t2, w: w2, h: h2, only: o2, ungraded: u2, key: k2, draft: d2 },
            ) => Arc::ptr_eq(project, p2) && (seq, t, w, h, only, ungraded, key, draft) == (s2, t2, w2, h2, o2, u2, k2, d2),
            (Want::Node { project, seq, t, w, h, clip, fx, comp, node, roi, draft }, Want::Node { project: p2, seq: s2, t: t2, w: w2, h: h2, clip: c2, fx: f2, comp: g2, node: n2, roi: r2, draft: d2 }) => {
                Arc::ptr_eq(project, p2) && (seq, t, w, h, clip, fx, comp, node, roi, draft) == (s2, t2, w2, h2, c2, f2, g2, n2, r2, d2)
            }
            (Want::Part { project, seq, t, w, h, at }, Want::Part { project: p2, seq: s2, t: t2, w: w2, h: h2, at: a2 }) => Arc::ptr_eq(project, p2) && (seq, t, w, h, at) == (s2, t2, w2, h2, a2),
            (Want::File { path, space, peak, sizing, frame }, Want::File { path: p2, space: s2, peak: k2, sizing: z2, frame: f2 }) => (path, space, peak, sizing, frame) == (p2, s2, k2, z2, f2),
            _ => false,
        }
    }
}
/// A finished picture and what was wished for.
pub struct Done {
    pub want: Want,
    /// None: it could not be made.
    pub shot: Option<Shot>,
    /// Something was missing (offline media).
    pub complete: bool,
}
impl Done {
    pub fn t(&self) -> Option<Time> {
        if let Want::Frame { t, .. } | Want::Part { t, .. } | Want::Node { t, .. } = &self.want { Some(*t) } else { None }
    }
}
#[derive(Default)]
struct Slot {
    want: Option<Want>,
    /// Number of the wish, and of the one being made or made.
    asked: u64,
    taken: u64,
    done: Option<Arc<Done>>,
    used: u64,
}
#[derive(Default)]
struct Inner {
    slots: HashMap<u32, Slot>,
    tick: u64,
    running: bool,
    quit: bool,
}
pub struct Renders {
    engine: Arc<Engine>,
    m: Arc<(Mutex<Inner>, Condvar)>,
    wake: Waker,
}
impl Renders {
    pub fn new(engine: Arc<Engine>, wake: Waker) -> Renders {
        Renders { engine, m: Arc::default(), wake }
    }
    /// The newest finished picture of `slot`, and whether it is what `want` asks for. Call every frame while it is needed.
    pub fn get(&self, slot: u32, want: Want) -> (Option<Arc<Done>>, bool) {
        let mut g = self.m.0.lock();
        g.tick += 1;
        let tick = g.tick;
        let s = g.slots.entry(slot).or_default();
        s.used = tick;
        let fresh = s.done.as_ref().is_some_and(|d| d.want == want);
        let out = s.done.clone();
        if !fresh && s.want.as_ref() != Some(&want) {
            s.want = Some(want);
            s.asked += 1;
            if !g.running {
                g.running = true;
                let (m, engine, wake) = (Arc::downgrade(&self.m), self.engine.clone(), self.wake.clone());
                sys::spawn("pounce.viewer", sys::Qos::UserInitiated, move || run(m, engine, wake));
            }
            self.m.1.notify_one();
        }
        (out, fresh)
    }
    /// Forget a slot (frees its picture).
    pub fn clear(&self, slot: u32) {
        self.m.0.lock().slots.remove(&slot);
    }
}
impl Drop for Renders {
    fn drop(&mut self) {
        self.m.0.lock().quit = true;
        self.m.1.notify_all();
    }
}
fn run(m: Weak<(Mutex<Inner>, Condvar)>, engine: Arc<Engine>, wake: Waker) {
    loop {
        let Some(m) = m.upgrade() else { return };
        let (slot, n, want) = {
            let mut g = m.0.lock();
            loop {
                if g.quit {
                    return;
                }
                // most recently asked first
                let next = g.slots.iter().filter(|(_, s)| s.asked > s.taken).max_by_key(|(_, s)| s.used).map(|(k, _)| *k);
                if let Some(k) = next {
                    if let Some(s) = g.slots.get_mut(&k) {
                        s.taken = s.asked;
                        if let Some(w) = s.want.clone() {
                            break (k, s.asked, w);
                        }
                    }
                } else {
                    m.1.wait_for(&mut g, std::time::Duration::from_secs(5));
                }
            }
        };
        let done = crate::viewer::guard("viewer.render", || pn_gpu::autorelease(|| make(&engine, &want))).unwrap_or_else(|| Err(anyhow!("internal error")));
        let (shot, complete) = match done {
            Ok((s, c)) => (Some(s), c),
            Err(e) => {
                logw!("viewer", "{e:#}");
                (None, false)
            }
        };
        let mut g = m.0.lock();
        if let Some(s) = g.slots.get_mut(&slot) {
            if n + 8 >= s.asked {
                s.done = Some(Arc::new(Done { want, shot, complete }));
            }
        }
        drop(g);
        wake.wake();
    }
}
fn make(e: &Engine, w: &Want) -> Result<(Shot, bool)> {
    match w {
        Want::Frame { project, seq, t, w, h, only, ungraded, key, draft } => {
            let s = project.seq(*seq).context("the timeline is gone")?;
            let o = RenderOpts { only: *only, bypass_grades: *ungraded, bypass_fx: *ungraded, key: *key, quality: if *draft { Quality::Draft } else { Quality::Normal }, ..RenderOpts::new((*w).max(16), (*h).max(16)) };
            let plan = Plan::build(project, s, s.rate.snap_down((*t).max(Time::ZERO)), &o);
            let set = e.frames.collect(&plan);
            let look = e.frames.lookup(&set);
            let q = &gpu().background;
            let tex = q.texture(o.w, o.h, fmt::RGBA16F);
            let mut cmd = q.cmd("viewer.shot");
            let info = Renderer::global().render(&mut cmd, &plan, &look, &tex, q)?;
            cmd.commit().wait()?;
            Ok((Shot { tex, space: plan.out, rendering: plan.rendering() }, info.complete))
        }
        Want::Part { project, seq, t, w, h, at } => {
            let s = project.seq(*seq).context("the timeline is gone")?;
            let o = RenderOpts::new((*w).max(16), (*h).max(16));
            let plan = Plan::build(project, s, s.rate.snap_down((*t).max(Time::ZERO)), &o);
            let set = e.frames.collect(&plan);
            let look = e.frames.lookup(&set);
            let q = &gpu().background;
            // (the frame may take half a gigabyte: it goes as soon as its part is there)
            let (all, part) = (q.texture(o.w, o.h, fmt::RGBA16F), q.texture(at[2].max(1), at[3].max(1), fmt::RGBA16F));
            let mut cmd = q.cmd("viewer.part");
            let info = Renderer::global().render(&mut cmd, &plan, &look, &all, q)?;
            cmd.copy_part(&all, [at[0], at[1]], &part);
            cmd.commit().wait()?;
            Ok((Shot { tex: part, space: plan.out, rendering: plan.rendering() }, info.complete))
        }
        Want::Node { project, seq, t, w, h, clip, fx, comp, node, roi, draft } => {
            let q = Arc::new(pn_model::edit::at_comp_node(project, *seq, *clip, *fx, *comp, *node)?);
            let s = q.seq(*seq).context("the timeline is gone")?;
            let roi = roi.map(|r| r.map(f32::from_bits));
            let o = RenderOpts { only: Some(*clip), roi, transparent: true, quality: if *draft { Quality::Draft } else { Quality::Normal }, ..RenderOpts::new((*w).max(16), (*h).max(16)) };
            let plan = Plan::build(&q, s, s.rate.snap_down((*t).max(Time::ZERO)), &o);
            let set = e.frames.collect(&plan);
            let look = e.frames.lookup(&set);
            let q = &gpu().background;
            let tex = q.texture(o.w, o.h, fmt::RGBA16F);
            let mut cmd = q.cmd("viewer.node");
            let info = Renderer::global().render(&mut cmd, &plan, &look, &tex, q)?;
            cmd.commit().wait()?;
            Ok((Shot { tex, space: plan.out, rendering: plan.rendering() }, info.complete))
        }
        Want::File { path, space, peak, sizing, frame } => {
            let img = pn_media::load_image(path).with_context(|| format!("cannot read {}", path.display()))?;
            ensure!(img.w > 0 && img.h > 0, "{} is empty", path.display());
            let half: Vec<[half::f16; 4]> = img.px.iter().map(|p| p.map(half::f16::from_f32)).collect();
            let tex = gpu().background.texture_from(img.w, img.h, fmt::RGBA16F, bytemuck::cast_slice(&half));
            let tex = pn_render::sizing::referenced(sizing, &tex, *frame, &gpu().background)?.unwrap_or(tex);
            let id = if pn_color::find_space(&img.color_space).is_some() { img.color_space.as_str() } else { space };
            let rendering = pn_render::Rendering { drt: pn_color::Drt::None, peak: *peak, ..Default::default() };
            Ok((Shot { tex, space: pn_color::space(id), rendering }, true))
        }
    }
}
