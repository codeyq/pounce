//! Delivered presets of picture effects: an effect with other values. `id` is "effect/name"; what they do is in `crates/render/tests/b_fx_presets.rs`.

pub struct FxPreset {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    /// Values by id; what is not there is as the effect has it.
    pub values: &'static [(&'static str, f32)],
}
impl FxPreset {
    pub fn fx(&self) -> &'static str {
        self.id.split_once('/').map_or(self.id, |x| x.0)
    }
}
const fn preset(id: &'static str, en: &'static str, zh: &'static str, values: &'static [(&'static str, f32)]) -> FxPreset {
    FxPreset { id, en, zh, values }
}
// grains: finer and less of it on slow stock, in the shadows on pushed stock; negatives hide theirs in the highlights, reversal film hardly does
pub const FX_PRESETS: &[FxPreset] = &[
    preset("film_grain/daylight_50", "Daylight Negative 50", "日光负片 50", &[("amount", 14.), ("size", 0.9), ("softness", 30.), ("saturation", 22.), ("shadows", 60.), ("midtones", 100.), ("highlights", 38.)]),
    preset("film_grain/portrait_160", "Portrait Negative 160", "人像负片 160", &[("amount", 19.), ("size", 1.1), ("softness", 45.), ("saturation", 25.), ("shadows", 70.), ("midtones", 100.), ("highlights", 45.)]),
    preset("film_grain/daylight_250", "Daylight Negative 250", "日光负片 250", &[("amount", 25.), ("size", 1.3), ("softness", 35.), ("saturation", 28.), ("shadows", 80.), ("midtones", 100.), ("highlights", 48.)]),
    preset("film_grain/tungsten_500", "Tungsten Negative 500", "灯光负片 500", &[("amount", 34.), ("size", 1.6), ("softness", 32.), ("saturation", 34.), ("shadows", 100.), ("midtones", 95.), ("highlights", 52.)]),
    preset("film_grain/pushed_1000", "Pushed to 1000", "迫冲至 1000", &[("amount", 52.), ("size", 2.0), ("softness", 18.), ("saturation", 42.), ("shadows", 100.), ("midtones", 100.), ("highlights", 68.)]),
    preset("film_grain/reversal_100", "Reversal 100", "反转片 100", &[("amount", 18.), ("size", 1.0), ("softness", 15.), ("saturation", 18.), ("shadows", 100.), ("midtones", 85.), ("highlights", 75.)]),
    preset("film_grain/mono_100", "Black and White 100", "黑白 100", &[("amount", 22.), ("size", 1.1), ("softness", 15.), ("saturation", 0.), ("shadows", 70.), ("midtones", 100.), ("highlights", 50.)]),
    preset("film_grain/mono_400", "Black and White 400", "黑白 400", &[("amount", 42.), ("size", 1.8), ("softness", 10.), ("saturation", 0.), ("shadows", 85.), ("midtones", 100.), ("highlights", 65.)]),
    preset("film_grain/small_gauge", "Small Gauge", "小规格胶片", &[("amount", 62.), ("size", 3.4), ("softness", 40.), ("saturation", 40.), ("shadows", 100.), ("midtones", 100.), ("highlights", 80.)]),
    // (stock: 0 neutral print, 1 warm print, 2 cool print, 3 negative, 4 reversal, 5 silver left in, 6 faded, 7 black and white)
    preset("film_look/evening", "Evening Print", "黄昏拷贝", &[("stock", 1.), ("strength", 85.), ("saturation", -6.), ("density", 30.), ("split", 18.), ("halation", 25.), ("grain", 18.), ("bloom", 12.), ("vignette", 10.)]),
    preset("film_look/winter", "Winter Print", "冬日拷贝", &[("stock", 2.), ("strength", 80.), ("saturation", -14.), ("density", 15.), ("halation", 10.), ("grain", 14.), ("vignette", 8.)]),
    preset("film_look/night_street", "Night Street", "夜街", &[("stock", 0.), ("strength", 90.), ("contrast", 8.), ("density", 35.), ("split", 30.), ("halation", 55.), ("grain", 30.), ("bloom", 22.)]),
    preset("film_look/slide", "Slide", "幻灯片", &[("stock", 4.), ("strength", 90.), ("density", 40.), ("halation", 8.), ("grain", 10.), ("vignette", 14.)]),
    preset("film_look/silver", "Silver Left In", "留银", &[("stock", 5.), ("strength", 85.), ("halation", 12.), ("grain", 34.), ("vignette", 16.)]),
    preset("film_look/album", "Old Album", "旧相册", &[("stock", 6.), ("strength", 80.), ("fade", 22.), ("saturation", -10.), ("halation", 20.), ("grain", 22.), ("bloom", 14.), ("vignette", 20.)]),
    preset("film_look/projector", "Home Projector", "家庭放映", &[("stock", 1.), ("strength", 90.), ("fade", 14.), ("halation", 30.), ("grain", 55.), ("bloom", 16.), ("flicker", 35.), ("weave", 40.), ("vignette", 45.)]),
    preset("film_look/newsreel", "Newsreel", "新闻短片", &[("stock", 7.), ("strength", 95.), ("contrast", 12.), ("halation", 15.), ("grain", 60.), ("flicker", 25.), ("weave", 30.), ("vignette", 25.)]),
    // apertures: straight blades of still lenses, rounded ones of lenses for film, a star filter is many long spikes
    preset("optics_diffraction/six_blades", "Six Blades", "六叶光圈", &[("blades", 6.), ("roundness", 0.), ("size", 3.), ("reach", 300.)]),
    preset("optics_diffraction/five_blades", "Five Blades", "五叶光圈", &[("blades", 5.), ("roundness", 0.), ("size", 3.), ("reach", 260.)]),
    preset("optics_diffraction/nine_rounded", "Nine Rounded Blades", "九片圆形叶片", &[("blades", 9.), ("roundness", 60.), ("size", 4.), ("reach", 200.)]),
    preset("optics_diffraction/star", "Star", "星芒", &[("blades", 8.), ("roundness", 0.), ("size", 2.), ("reach", 700.), ("amount", 300.)]),
    preset("optics_reflections/spherical", "Spherical Lens", "球面镜头", &[("lens", 0.), ("amount", 100.)]),
    preset("optics_reflections/anamorphic", "Anamorphic Lens", "变形镜头", &[("lens", 1.), ("amount", 120.)]),
    preset("optics_reflections/vintage", "Uncoated Lens", "无镀膜镜头", &[("lens", 2.), ("amount", 200.), ("size", 140.)]),
];
pub fn fx_preset(id: &str) -> Option<&'static FxPreset> {
    FX_PRESETS.iter().find(|p| p.id == id)
}
