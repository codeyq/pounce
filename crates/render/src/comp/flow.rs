//! Optical flow of compositions (comp-flow): motion between pictures of the graph by the estimator of `fx::flow` (coarse to fine inverse search
//! on patches, Kroeger, Timofte, Dai, Van Gool: "Fast Optical Flow using Dense Inverse Search", ECCV 2016), and what is made along it.
use crate::fx::{Ctx, Module, flow as fl};
use crate::*;
use pn_model::{FlowQuality, FlowRange};

static M: Module = Module::new("comp.flow", &[include_str!("flow.metal")]);

/// What is made of the pictures of a value of flow (`Op::Flow`); all of them are of the whole frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum What {
    /// rg: the motion of the first picture to the second, in frame pixels times `scale`; b: how sure it is (0 to 1); a: 1.
    Vectors { scale: [f32; 2] },
    /// The moment `at` between the first picture (0) and the second (1).
    Tween { at: f32 },
    /// The first picture, and the others brought to it along their motion: weighted by how far away they are (`w`, the first's first), by whether
    /// the place is seen in them, and where `noise` (codes) is more than nothing by how alike they look. `channels`: 0 all, 1 colour, 2 alpha.
    Gather { w: Vec<f32>, noise: f32, channels: i32 },
    /// The first picture moved as the second (the plate now) lies to the last (the plate at the reference): along the motion from each plate to the next one,
    /// chained (frames of the plate between now and the reference, in that order).
    Follow,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Job {
    pub what: What,
    pub range: FlowRange,
    pub quality: FlowQuality,
}
impl Job {
    /// For the identity of pictures: all of it.
    pub fn write(&self, h: &mut Vec<u8>) {
        h.extend(format!("{self:?}").as_bytes())
    }
}
/// Pairs of pictures whose motion is wanted.
fn pairs(j: &Job, n: usize) -> Vec<(usize, usize)> {
    match &j.what {
        What::Vectors { .. } | What::Tween { .. } => vec![(0, 1)],
        What::Gather { .. } => (1..n).map(|k| (0, k)).collect(),
        What::Follow => (1..n.saturating_sub(1)).map(|k| (k, k + 1)).collect(),
    }
}
pub(super) fn run(c: &mut Ctx, j: &Job, pics: &[Tex]) -> Result<Tex> {
    let want = pairs(j, pics.len());
    ensure!(want.iter().all(|(a, b)| *a < pics.len() && *b < pics.len()), "optical flow without its pictures");
    let (w, h) = (pics[0].width(), pics[0].height());
    let (bw, bh) = fl::size_for(w, h, j.quality);
    let used: Vec<usize> = {
        let mut v: Vec<usize> = want.iter().flat_map(|(a, b)| [*a, *b]).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let rgba = fmt::RGBA16F;
    c.overlap(|c| -> Result<Tex> {
        let lumas = used.iter().map(|i| c.pass(&M, "cf_luma").ins(&[&pics[*i]]).at(bw, bh, fmt::R16F)).collect::<Result<Vec<_>>>()?;
        let pyr = fl::pyramids(c, lumas)?;
        let of = |i: usize| &pyr[used.iter().position(|u| *u == i).unwrap_or(0)];
        let mut list: Vec<fl::Pair> = vec![];
        for (a, b) in &want {
            list.push((of(*a).as_slice(), of(*b).as_slice(), None));
            // (a chain looks one way)
            if j.what != What::Follow {
                list.push((of(*b).as_slice(), of(*a).as_slice(), None));
            }
        }
        let flows = fl::estimate_in(c, &list, j.range)?;
        let base = |i: usize| of(i)[0].clone();
        match &j.what {
            What::Vectors { scale } => {
                let u = [[scale[0] * w as f32 / bw as f32, scale[1] * h as f32 / bh as f32, 0.0, 0.0]];
                c.pass(&M, "cf_vectors").ins(&[&flows[0], &flows[1], &base(0), &base(1)]).u(&u).at(w, h, rgba)
            }
            What::Tween { at } => {
                let mid = fl::at_time(c, &base(0), &base(1), &flows[0], &flows[1], *at)?;
                let ins = [&pics[0], &pics[1], &mid, &flows[0], &flows[1], &base(0), &base(1)];
                c.pass(&M, "cf_tween").ins(&ins).u(&[[*at, 0.0, 0.0, 0.0]]).at(w, h, rgba)
            }
            What::Gather { w: weights, noise, channels } => {
                let (mut s, mut sw) = (c.tex(w, h, fmt::RGBA32F), c.tex(w, h, fmt::R32F));
                c.pass(&M, "cf_first").ins(&[&pics[0]]).u(&[[weights[0], 0.0, 0.0, 0.0]]).into(&[&s, &sw])?;
                for k in 1..pics.len() {
                    let (s2, w2) = (c.tex(w, h, fmt::RGBA32F), c.tex(w, h, fmt::R32F));
                    let (f, r) = (&flows[2 * (k - 1)], &flows[2 * (k - 1) + 1]);
                    let ins = [&s, &sw, &pics[0], &pics[k], f, r, &base(0), &base(k)];
                    c.pass(&M, "cf_add").ins(&ins).u(&[[weights.get(k).copied().unwrap_or(0.0), *noise, 0.0, 0.0]]).into(&[&s2, &w2])?;
                    (s, sw) = (s2, w2)
                }
                c.pass(&M, "cf_end").ins(&[&s, &sw, &pics[0]]).u(&[[*channels as f32, 0.0, 0.0, 0.0]]).at(w, h, rgba)
            }
            What::Follow => {
                // where a place of now lies at the reference: from plate to plate, each step from where the steps before it led
                let mut to = flows[0].clone();
                for f in &flows[1..] {
                    to = c.pass(&M, "cf_chain").ins(&[&to, f]).like(&to)?
                }
                c.pass(&M, "cf_follow").ins(&[&pics[0], &to]).at(w, h, rgba)
            }
        }
    })
}
