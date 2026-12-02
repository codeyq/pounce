//! The middle about which the outlines of an effect are turned and enlarged together, where tracking (or a hand) has done that.
use crate::model::*;
use crate::params::{Interp, Keyframe};
use crate::schemas;
use pn_base::*;

impl Effect {
    /// The middle of all the points of its outlines.
    fn middle_of_points(&self, t: Time) -> Option<[f32; 2]> {
        let (mut sum, mut n) = ([0.0f32; 2], 0.0f32);
        for p in self.masks.iter().filter(|m| !m.off).flat_map(|m| m.at(t)) {
            sum = [sum[0] + p.p[0], sum[1] + p.p[1]];
            n += 1.0;
        }
        (n > 0.0).then(|| [sum[0] / n, sum[1] / n])
    }
    /// The middle about which its outlines are turned and enlarged, 0..1: the one that was kept (`keep_outlines`), else that of their points. None: it has
    /// no outline.
    pub fn outlines_middle(&self, t: Time) -> Option<[f32; 2]> {
        let own = self.middle_of_points(t)?;
        if self.mask_params.is_default("center") {
            return Some(own);
        }
        let c = self.mask_params.value(schemas::window(), "center", t);
        Some([c[0], c[1]])
    }
    /// Before one of its outlines changes: where they are turned or enlarged, the middle of that stays what it is, so that the others stay where they are.
    pub fn keep_outlines(&mut self) -> Result<()> {
        let s = schemas::window();
        let p = &self.mask_params;
        let moved = |id: &str, rest: f32| p.animated(id) || (p.float(s, id, Time::ZERO) - rest).abs() > 1e-6;
        if !p.is_default("center") || !(moved("track_scale", 1.0) || moved("track_rotation", 0.0)) {
            return Ok(());
        }
        // (of outlines that change by themselves at each of their states)
        let mut at: Vec<Time> = self.masks.iter().filter(|m| !m.off && m.animated()).flat_map(|m| m.states.iter().map(|x| x.t)).collect();
        at.sort();
        at.dedup();
        let of = |t: Time| self.middle_of_points(t).map(|m| [m[0], m[1], 0.0, 0.0]);
        if at.is_empty() {
            if let Some(m) = of(Time::ZERO) {
                self.mask_params.set(s, "center", m, None)?
            }
            return Ok(());
        }
        let keys: Vec<Keyframe> = at.into_iter().filter_map(|t| Some(Keyframe::vec(t, of(t)?).with(Interp::Linear))).collect();
        self.mask_params.set_keys(s, "center", keys)
    }
}
