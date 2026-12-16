//! The picture that reaches a node, in the space its tools work in: histograms behind curves and strips, exact values for the eyedropper, keys
//! and node thumbnails. Everything is rendered by the engine itself from a project whose graph ends early, so it can never disagree with the
//! picture; nothing here runs on the interface thread.
use super::target::Level;
use crate::bg::Bg;
use crate::session::Session;
use pn_base::*;
use pn_color::ColorSpace;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::Ui;
use std::sync::Arc;

/// Bins of the histograms.
pub const BINS: usize = 256;
#[derive(Clone)]
pub struct Hist {
    /// Values at the curve stage: luma, red, green, blue.
    pub curve: [Vec<f32>; 4],
    /// Values of keys: hue, saturation, luma, red, green, blue.
    pub key: [Vec<f32>; 6],
    /// Brightness in stops around mid grey, −8 to 8.
    pub stops: Vec<f32>,
}
pub use pn_commands::key_pick::{KeyColor, LUMA, SIDE, Source, key_color, luma, mean, rgb_to_hsv, source};
pub struct NodeInput {
    pub space: ColorSpace,
    /// Code value of scene mid grey.
    pub mid: f32,
    pub w: usize,
    pub h: usize,
    /// At the input of the node: what the eyedropper picks from.
    src: Arc<Source>,
    /// Where the node's curves work, when its primaries change anything.
    curve: Option<Vec<[f32; 3]>>,
    pub hist: Hist,
}
impl NodeInput {
    /// Node input at a place in the frame (fractions), averaged over a square.
    pub fn at(&self, u: f32, v: f32, r: usize) -> [f32; 3] {
        let c = self.src.mean(u, v, r);
        [c[0], c[1], c[2]]
    }
    /// Value that enters the node's curves there.
    pub fn curve_at(&self, u: f32, v: f32, r: usize) -> [f32; 3] {
        match &self.curve {
            Some(c) => mean(c, (self.w, self.h), u, v, r),
            None => self.at(u, v, r),
        }
    }
    pub fn key_at(&self, u: f32, v: f32, r: usize) -> KeyColor {
        self.key(self.at(u, v, r))
    }
    pub fn key(&self, c: [f32; 3]) -> KeyColor {
        // (what curves of hue see of a photo)
        if self.src.seen.is_some() { pn_commands::key_pick::key_bright(self.space, &self.src.to_key, c) } else { key_color(self.space, &self.src.to_key, c) }
    }
}

pub use pn_commands::part::{Part, fit, graph_curve, graph_input, graph_key, graph_output, part};

// ------------------------------------------------------------------ histograms
fn bins(it: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut h = vec![0u32; BINS];
    for v in it {
        if v.is_finite() {
            h[((v * BINS as f32) as i32).clamp(0, BINS as i32 - 1) as usize] += 1;
        }
    }
    // square roots, scaled to the 99th percentile of the inner bins: clipped ends do not flatten the rest
    let mut inner: Vec<u32> = h[1..BINS - 1].to_vec();
    inner.sort_unstable();
    let top = (inner[inner.len() * 99 / 100].max(1) as f32).sqrt();
    h.iter().map(|c| ((*c as f32).sqrt() / top).min(1.0)).collect()
}
fn analyse(src: Arc<Source>, curve: Option<Vec<[f32; 3]>>) -> NodeInput {
    let px: Vec<[f32; 3]> = src.px.iter().map(|c| [c[0], c[1], c[2]]).collect();
    let keys: Vec<KeyColor> = px.iter().map(|c| key_color(src.space, &src.to_key, *c)).collect();
    let cv = curve.as_ref().unwrap_or(&px);
    let hist = Hist {
        curve: [bins(cv.iter().map(|c| luma(*c))), bins(cv.iter().map(|c| c[0])), bins(cv.iter().map(|c| c[1])), bins(cv.iter().map(|c| c[2]))],
        key: [
            bins(keys.iter().filter(|k| k.s > 0.03).map(|k| k.h)),
            bins(keys.iter().map(|k| k.s)),
            bins(keys.iter().map(|k| k.l)),
            bins(keys.iter().map(|k| k.rgb[0])),
            bins(keys.iter().map(|k| k.rgb[1])),
            bins(keys.iter().map(|k| k.rgb[2])),
        ],
        stops: bins(px.iter().step_by(2).map(|c| {
            let l = luma(c.map(|v| src.space.tf.decode(v as f64) as f32));
            ((l.max(1e-6) / 0.18).log2() - super::zones::SPAN[0]) / (super::zones::SPAN[1] - super::zones::SPAN[0])
        })),
    };
    NodeInput { space: src.space, mid: src.space.mid_grey() as f32, w: src.w, h: src.h, src, curve, hist }
}
/// Histogram and values of one node, kept up to date in the background.
pub struct Input {
    bg: Bg<u8, Arc<NodeInput>>,
    stamp: u64,
    key: Option<(ProjectRef, Id, Id, Time)>,
    last: Option<(Id, Id, Arc<NodeInput>)>,
}
impl Default for Input {
    fn default() -> Self {
        Input { bg: Bg::new("pounce.desk", 1, 4), stamp: 0, key: None, last: None }
    }
}
impl Input {
    /// What reaches the target node at the playhead. Call every frame while a tool needs it; the result may be one change old.
    pub fn get(&mut self, ui: &Ui, s: &Session) -> Option<Arc<NodeInput>> {
        // (a test that has it come late)
        if pn_base::fault::take("desk.input.late") {
            ui.waker().wake();
            return None;
        }
        let (owner, node) = s.target_node()?;
        let seq = s.seq()?.clone();
        self.bg.hold(s.f.playing);
        let t = match seq.clip(owner) {
            Some(c) if !c.contains(s.f.t) => c.start + c.dur / 2,
            _ => s.f.t,
        };
        let same = self.key.as_ref().is_some_and(|(p, o, n, at)| Arc::ptr_eq(p, &s.f.p) && (*o, *n, *at) == (owner, node, t));
        if !same {
            self.stamp += 1;
            self.key = Some((s.f.p.clone(), owner, node, t));
        }
        // the graph of a set is seen in the photo that is chosen
        let photo = s.target_clip().filter(|c| seq.album && c.group == owner).map(|c| c.id);
        if s.level() != Level::Clip && s.level() != Level::Timeline && photo.is_none() {
            return None;
        }
        let (engine, p) = (s.app.engine.clone(), s.f.p.clone());
        let (v, _) = self.bg.get(&0, self.stamp, &ui.waker(), move || match photo {
            Some(c) => {
                let p = of_one(&p, seq.id, c)?;
                let seq = p.seq(seq.id).context("album")?.clone();
                let t = seq.clip(c).map_or(t, |c| c.start + c.dur / 2);
                node_input(&engine, &p, &seq, c, node, t).map(Arc::new)
            }
            None => node_input(&engine, &p, &seq, owner, node, t).map(Arc::new),
        });
        match v {
            Some(v) => {
                self.last = Some((owner, node, v.clone()));
                Some(v)
            }
            None => self.last.as_ref().filter(|l| (l.0, l.1) == (owner, node)).map(|l| l.2.clone()),
        }
    }
    pub fn idle(&self) -> bool {
        self.bg.idle()
    }
}
/// Blocking version, for background threads, tests and tools.
/// A photo of a set with all that is done to it as its own grade.
fn of_one(p: &ProjectRef, seq: Id, clip: Id) -> Result<ProjectRef> {
    let c = p.seq(seq).and_then(|s| s.clip(clip)).context("photo")?.clone();
    let g = pn_model::edit::effective_grade(p, &c);
    let mut q = Project::clone(p);
    let c = q.clip_mut(seq, clip)?;
    (c.group, c.grade) = (0, g);
    Ok(Arc::new(q))
}
pub fn node_input(e: &Engine, p: &ProjectRef, seq: &SequenceRef, owner: Id, node: Id, t: Time) -> Result<NodeInput> {
    let (w, h) = fit(seq, SIDE, SIDE);
    // (a pick from this picture finds it made)
    let src = source(e, p, seq, owner, node, t)?;
    let b = part(p, seq, owner, t, node, true, |g| graph_curve(g, node)).context("no picture")?;
    let same = |c: &Vec<[f32; 3]>| c.iter().zip(&src.px).all(|(a, b)| a[..] == b[..3]);
    let curve = if node == 0 { None } else { b.pixels(e, w, h).ok().filter(|c| !same(c)) };
    Ok(analyse(src, curve))
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_color::{Gamut, SPACES};
    #[test]
    fn hsv_is_the_shaders() {
        for (c, h) in [([1.0, 0.0, 0.0], 0.0), ([1.0, 1.0, 0.0], 1.0 / 6.0), ([0.0, 1.0, 0.0], 1.0 / 3.0), ([0.0, 0.0, 1.0], 2.0 / 3.0), ([1.0, 0.0, 1.0], 5.0 / 6.0)] {
            let v = rgb_to_hsv(c);
            assert!((v[0] - h).abs() < 1e-6 && (v[1] - 1.0).abs() < 1e-6, "{c:?} {v:?}");
        }
        assert_eq!(rgb_to_hsv([0.4; 3])[1], 0.0);
    }
    #[test]
    fn neutral_keeps_no_saturation_in_every_space() {
        for d in SPACES {
            // (equal values are the white of every space but that of a cinema's X'Y'Z': there it is D65 as well, and D65 is not equal)
            let grey = if d.id == "dcdm" { [0.95046f32, 1.0, 1.08906].map(|c| 0.45 * c.powf(1.0 / 2.6)) } else { [0.45; 3] };
            let k = key_color(d.space, &d.space.gamut.to(Gamut::Rec709), grey);
            assert!(k.s < 0.02, "{} {k:?}", d.id);
        }
    }
    #[test]
    fn early_ends() {
        let g = Grade { nodes: vec![Node { id: 1, ..Default::default() }, Node { id: 2, inputs: vec![1], ..Default::default() }], output: 2, ..Default::default() };
        assert_eq!(graph_input(&g, 2).output, 1);
        let s = graph_input(&g, 1);
        assert_eq!((s.output, s.node(s.output).unwrap().inputs.clone()), (3, vec![0]), "a neutral node reads the source");
        let k = graph_key(&g, 2);
        assert_eq!(k.node(k.output).unwrap().key_in, 2);
        assert!(pn_model::edit::topo_order(&k).is_some());
        let h = bins((0..1000).map(|i| i as f32 / 1000.0));
        assert!(h.len() == BINS && h.iter().all(|x| (0.0..=1.0).contains(x)));
    }
}
