//! Nodes of deep pictures and of depth (comp-deep; a part of `build`): deep pictures are made on the processor as the graph is evaluated (`comp::deep`); their
//! flat picture is made on the GPU, with the flat pictures that colour them. Occlusion, fog and mattes of places are kernels of pictures.
use super::*;
use crate::comp::deep::{self as dp, D};
use pn_model::comp_kinds::Kind;

/// Flat pictures that colour the samples of one deep picture at the most.
pub(super) const COLOURS: usize = 4;

impl<'a> Build<'a, '_> {
    fn deep_in(&self, k: &Key, n: &CompNode, port: usize) -> Option<Arc<D>> {
        (n.input(port) != 0).then(|| self.deeps.get(&(k.0, n.input(port), k.2)).cloned()).flatten()
    }
    /// The deep picture that a node makes at a time.
    pub(super) fn deep_at(&self, scope: usize, id: Id, t: Time) -> Option<Arc<D>> {
        self.deeps.get(&(scope, id, t)).cloned()
    }
    pub(super) fn deeps_of(&mut self, k: &Key, n: &'a CompNode, kind: &Kind, p: &P, mask: Option<Vid>) -> Option<Vid> {
        let t = k.2;
        let keep = |b: &mut Self, d: Option<Arc<D>>| -> Vid {
            if let Some(d) = d {
                b.deeps.insert(*k, d);
            }
            b.empty()
        };
        Some(match kind.id {
            "deep.read" => {
                let path = p.text("path").trim();
                if path.is_empty() {
                    return Some(self.empty());
                }
                // frames of a sequence: their number at the first frame of the composition, and on
                let file = if path.contains('#') { pn_model::comp_io::frame_path(path, p.i("first") as i64 + (t.0 as f64 / self.step.0.max(1) as f64).round() as i64) } else { path.to_string() };
                match dp::read(&file, self.of.space.space.gamut) {
                    Ok(d) => keep(self, Some(d)),
                    Err(e) => {
                        self.warn(format!("{}: {e:#}", n.title()));
                        self.empty()
                    }
                }
            }
            "deep.merge" => {
                let d = match (self.deep_in(k, n, 0), self.deep_in(k, n, 1)) {
                    (Some(a), Some(b)) => Some(Arc::new(dp::merge(&a, &b, self.w, self.h))),
                    (a, b) => a.or(b),
                };
                keep(self, d)
            }
            "deep.holdout" => {
                let d = match (self.deep_in(k, n, 0), self.deep_in(k, n, 1)) {
                    (Some(a), Some(b)) => Some(Arc::new(dp::holdout(&a, &b, self.w, self.h))),
                    (a, _) => a,
                };
                keep(self, d)
            }
            "deep.recolor" => {
                let Some(d) = self.deep_in(k, n, 0) else { return Some(self.empty()) };
                if n.input(1) == 0 {
                    return Some(keep(self, Some(d)));
                }
                // which picture it is, among those that colour what is made of it, is said where that is made flat (`deep.to_image`)
                let v = self.image(k, n, 1);
                let of = match self.deep_colours.iter().position(|x| *x == v) {
                    Some(i) => i,
                    None => {
                        self.deep_colours.push(v);
                        self.deep_colours.len() - 1
                    }
                };
                keep(self, Some(Arc::new(dp::recolor(&d, of as u32 + 1, self.w, self.h))))
            }
            "deep.transform" => {
                let Some(d) = self.deep_in(k, n, 0) else { return Some(self.empty()) };
                let o = p.v("offset");
                let k = self.px / dp::fit(&d, self.w, self.h).k;
                let (dx, dy) = (o[0] as f64 * k, o[1] as f64 * k);
                let (zs, zo) = (p.f("z_scale"), p.f("z_offset"));
                if dx == 0.0 && dy == 0.0 && zs == 1.0 && zo == 0.0 {
                    return Some(keep(self, Some(d)));
                }
                keep(self, Some(Arc::new(dp::transform(&d, dx as f32, dy as f32, zs, zo))))
            }
            "deep.to_image" => {
                let Some(d) = self.deep_in(k, n, 0) else { return Some(self.empty()) };
                let d = dp::drawable(&d, self.w, self.h, pn_gpu::MAX_SIDE as usize);
                let fit = dp::fit(&d, self.w, self.h);
                let mut f = dp::flat(&d, self.w, self.h);
                // the pictures that colour it, in the order the samples name them
                let used: Vec<u32> = {
                    let mut v: Vec<u32> = f.samples.iter().flat_map(|s| (0..dp::REFS).map(move |r| s[5 + r * 4] as u32)).filter(|x| *x != 0).collect();
                    v.sort_unstable();
                    v.dedup();
                    v
                };
                if used.len() > COLOURS {
                    self.warn(format!("{}: more than {COLOURS} pictures colour it; the others are black", n.title()))
                }
                let ins: Vec<Vid> = used.iter().take(COLOURS).filter_map(|i| self.deep_colours.get(*i as usize - 1).copied()).collect();
                // (the samples name their pictures by their place among the inputs of this value)
                for s in &mut f.samples {
                    for r in 0..dp::REFS {
                        let of = s[5 + r * 4] as u32;
                        s[5 + r * 4] = used.iter().take(COLOURS).position(|x| *x == of).map_or(0.0, |i| i as f32 + 1.0)
                    }
                }
                let rod = Area::new(0.0, 0.0, d.w as f64, d.h as f64);
                let v = self.ir.push(Op::Deep(Arc::new(f)), &ins, &[], false, rod);
                // on the frame, however large that is drawn
                self.xform(v, &[Mat3([fit.k, 0.0, fit.x, 0.0, fit.k, fit.y, 0.0, 0.0, 1.0])], 0, 0)
            }
            // what it is made of is looked at by whoever draws it (`space`)
            "deep.to_points" => self.empty(),
            "channel.ao" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let r = p.f("radius") as f64 * self.px;
                if r < 0.5 || p.pct("strength") <= 0.0 && p.i("output") == 0 {
                    return Some(a);
                }
                let e = self.edges(a, p, r + 2.0);
                let u = [[r as f32, p.f("range").max(1e-9), p.pct("strength"), p.i("output") as f32], { let l = self.luma(); [l[0], l[1], l[2], 0.0] }];
                let v = self.kern("kn_ao", &[a, b], &u, &[p.i("source")], Some(r + 2.0), &e);
                self.limited(a, v, mask)
            }
            "channel.fog" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let fog = self.swatch(p.v("color"));
                let u = [[p.f("near"), p.f("density"), 0.0, 0.0], fog, { let l = self.luma(); [l[0], l[1], l[2], 0.0] }];
                let v = self.px(Px::new("px_fog").lit(&[p.i("source")]), &[a, b], &u, false, self.ir.rod(a));
                self.limited(a, v, mask)
            }
            "channel.position" => {
                let a = self.image(k, n, 0);
                let below = self.mask(k, n, 1);
                let (c, s) = (p.v("center"), p.v("size"));
                let u = [[c[0], c[1], c[2], 0.0], [s[0], s[1], s[2], 0.0], [p.pct("softness"), 0.0, 0.0, 0.0]];
                let v = self.px(Px::new("px_position").lit(&[p.i("shape"), p.on("invert") as i32]), &[a], &u, true, if p.on("invert") { Area::ALL } else { self.ir.rod(a) });
                self.combine(below, v, p.i("combine"))
            }
            _ => return None,
        })
    }
}
