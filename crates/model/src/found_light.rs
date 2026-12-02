//! Light of a clip where an effect of light stands, as it was measured (`fx` op=measure): what its threshold is when nobody set it.
use crate::*;
use pn_base::*;
use serde::{Deserialize, Serialize};

/// Effects whose automatic threshold comes from it.
pub const MEASURED: [&str; 3] = ["glow", "halation", "light_rays"];
/// The threshold is this share of it.
pub const SHARE: f32 = 0.75;
/// Where the light of a clip was measured, light of less than this (1 = diffuse white) makes less of a glow, a halo, a ray: what is bright in a dark picture
/// is not a light. It is told beside the number that was measured.
pub const DIM: f32 = 0.2;
/// Nothing is brighter.
const MOST: f32 = 1e4;

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FoundLight {
    /// 99.5th percentile, over the points of the whole clip, of their brightest component: 1 = diffuse white.
    pub light: f32,
    /// What it was measured of (`FoundLight::of`). Another one now: the clip shows something else there.
    pub of: u32,
}
impl FoundLight {
    pub fn is_sound(&self) -> bool {
        self.light.is_finite() && (0.0..=MOST).contains(&self.light)
    }
    pub fn threshold(&self) -> f32 {
        SHARE * self.light
    }
    /// Names what the effect `f` of a clip sees: what the clip shows, and all that is done to it before the effect.
    pub fn of(p: &Project, c: &Clip, f: Id) -> u32 {
        let m = p.media.get(&c.media);
        let media = m.map(|m| (&m.path, &m.info.color_space, &m.color_space_override, m.range_override, m.exposure, &m.pipeline, &m.decode));
        let shows = (c.kind, c.media, c.sequence, c.comp, c.stream, &c.input, c.angle, c.dur, c.src_in, c.speed, c.reverse, c.freeze);
        let how = (c.retime, &c.remap, c.key_origin, &c.video, &c.stabilization, &c.generator, &c.gen_params);
        let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group).map(|g| (&g.pre, &g.post));
        let before: Vec<_> = c.fx.iter().take_while(|x| x.id != f).map(|x| (&x.kind, x.enabled, &x.params, x.comp, &x.masks, &x.mask_params)).collect();
        let text = serde_json::to_vec(&(shows, how, media, c.own_grade(), group, before, &p.color.rendered())).unwrap_or_default();
        let h = hash64(&text, 0);
        (h ^ (h >> 32)) as u32
    }
}
