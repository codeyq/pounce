//! Procedural cinematic scenes.
use crate::engine::*;
use crate::math::*;
use pn_base::*;

mod alpine;
pub mod chart;
mod city;
mod desert;
mod dunes;
mod fall;
mod forest;
mod highway;
mod night;
mod ocean;
mod portrait;
mod ridge;
mod still;
mod terrace;

/// Catalogue entry.
#[derive(Copy, Clone, Debug, serde::Serialize)]
pub struct SceneInfo { pub id: &'static str, pub title: &'static str, pub motion: &'static str, pub audio: &'static str, pub spp: u32, pub gain_ev: f32, pub vignette: f32, pub bloom: f32, /* analogue gain relative to base ISO (noise) */ pub iso_gain: f32, /* linear RGB gain: the operator's white balance for this scene */ pub wb: [f32; 3] }
const fn info(id: &'static str, title: &'static str, motion: &'static str, audio: &'static str, spp: u32, gain_ev: f32) -> SceneInfo { SceneInfo { id, title, motion, audio, spp, gain_ev, vignette: 0.10, bloom: 0.02, iso_gain: 1.0, wb: [1.0; 3] } }
pub const SCENES: &[SceneInfo] = &[
    SceneInfo { bloom: 0.035, wb: [1.10, 0.95, 1.06], ..info("ocean_golden", "Open ocean, golden hour", "boat drift, gentle roll", "ocean", 12, 0.5) },
    info("alpine_lake", "Alpine lake at sunrise", "drone push-in", "birds", 12, 2.6),
    info("cloud_ridge", "Snowy ridges above a sea of clouds", "locked-off motorised pan, 40x time-lapse", "wind", 10, 2.3),
    info("dunes", "Sand sea with a walker on the crest", "drone lateral track", "wind", 12, 2.6),
    info("desert_road", "Straight desert highway and buttes", "low drone, forward", "wind", 12, 1.5),
    info("milky_way", "Milky way and tent above the lake", "slider, 60x time-lapse", "night", 16, 1.5),
    info("aurora", "Aurora over a snowy fjord", "gimbal, slow drift", "night", 16, 1.0),
    SceneInfo { bloom: 0.05, iso_gain: 6.0, ..info("city_neon", "Rainy neon street", "gimbal slide, shallow focus", "city", 40, 0.0) },
    SceneInfo { bloom: 0.05, iso_gain: 4.0, ..info("highway_dusk", "Highway drive at dusk", "car mount, forward", "car", 12, 0.5) },
    info("still_life", "Still life in window light", "slider, dust in the light", "room", 10, 1.4),
    info("portrait", "Studio portrait, sculpted subject", "hand-held, slow turn of the head", "room", 10, 0.6),
    info("forest_path", "Misty forest path with light shafts", "walking gimbal", "forest", 12, 0.0),
    info("rice_terraces", "Flooded rice terraces at sunrise", "drone arc", "village", 10, 2.0),
    info("waterfall", "Silky waterfall in a mossy gorge", "slider, slow push", "water", 10, 1.1),
    info("chart", "Colour chart, grey ramp and resolution target", "hand-held, locked framing", "room", 32, 0.0),
];
pub fn find(id: &str) -> Result<&'static SceneInfo> { SCENES.iter().find(|s| s.id == id).with_context(|| format!("unknown scene '{id}' (have: {})", SCENES.iter().map(|s| s.id).collect::<Vec<_>>().join(", "))) }
pub fn make(id: &str, seed: u32) -> Result<Box<dyn Scene>> {
    Ok(match id {
        "ocean_golden" => Box::new(ocean::OceanScene::new(seed)),
        "alpine_lake" => Box::new(alpine::Alpine::new(seed)),
        "milky_way" => Box::new(night::Night::new(seed, 0)),
        "aurora" => Box::new(night::Night::new(seed, 1)),
        "cloud_ridge" => Box::new(ridge::Ridge::new(seed)),
        "dunes" => Box::new(dunes::Dunes::new(seed)),
        "desert_road" => Box::new(desert::Desert::new(seed)),
        "city_neon" => Box::new(city::City::new(seed)),
        "highway_dusk" => Box::new(highway::Highway::new(seed)),
        "still_life" => Box::new(still::Still::new(seed)),
        "portrait" => Box::new(portrait::Portrait::new(seed)),
        "forest_path" => Box::new(forest::Forest::new(seed)),
        "rice_terraces" => Box::new(terrace::Terraces::new(seed)),
        "waterfall" => Box::new(fall::Fall::new(seed)),
        "chart" => Box::new(chart::Chart::new(seed)),
        _ => bail!("unknown scene '{id}'"),
    })
}
#[allow(unused)]
fn _v() -> V3 { v3(0., 0., 0.) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "compiles every scene shader (about 10 s of GPU compiler); run with --ignored after editing shaders"]
    fn every_scene_compiles_and_has_a_pose() {
        if !pn_gpu::available() { return }
        let g = Gfx::new(1.0).unwrap();
        for s in SCENES {
            let sc = make(s.id, 1).unwrap();
            g.lib(sc.shaders(), &["integrator"]).unwrap_or_else(|e| panic!("{}: {e:#}", s.id));
            let (a, b) = (sc.pose(0.0, 6.0), sc.pose(5.9, 6.0));
            assert!(a.focal > 8.0 && (len(a.fwd) - 1.0).abs() < 1e-3 && len(sub(a.pos, b.pos)) < 400.0, "{}", s.id);
        }
    }
    #[test]
    #[ignore = "renders on the GPU"]
    fn chart_grey_is_exact() {
        if !pn_gpu::available() { return }
        let g = Gfx::new(1.0).unwrap();
        let mut sc = make("chart", 1).unwrap();
        let o = RenderOpts { w: 960, h: 540, spp: 64, ..Default::default() };
        let (t, _) = g.render(sc.as_mut(), 0.0, &o).unwrap();
        let px = g.read(&t).unwrap();
        // the neutral 5 patch (index 21, 19.4 % reflectance) reads its reflectance in linear light within lighting fall-off
        let uv = sc.pose(0.0, 8.0).project(chart::patch_points()[21], 960, 540);
        let (cx, cy) = ((uv[0] * 960.0) as usize, (uv[1] * 540.0) as usize);
        let mut s = 0.0;
        for y in cy - 4..cy + 4 { for x in cx - 4..cx + 4 { s += px[y * 960 + x][1] / 64.0 } }
        let r = chart::checker_rec2020()[21][1] as f32;
        assert!((s / r - 1.0).abs() < 0.12, "{s} vs {r}");
    }
}
