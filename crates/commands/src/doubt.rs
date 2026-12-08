//! Recordings whose input colour space is a guess (G-60): what else it may be, and which others are in the same doubt. `color_manage(op=input)` settles it, for one or
//! (`alike`) for all of them.
use pn_base::Id;
use pn_color::SpaceDef;
use pn_model::{MediaItem, Project};

/// Below this the Inspector calls what was recognised uncertain.
pub const UNSURE: f32 = 0.75;

/// Something was recognised, and it is uncertain.
pub fn guessed(m: &MediaItem) -> bool {
    m.info.has_video() && !m.info.is_still() && m.info.color_confidence > 0.0 && m.info.color_confidence < UNSURE
}
/// Its input colour space is a guess that nobody has looked at.
pub fn unsure(m: &MediaItem) -> bool {
    guessed(m) && m.color_space_override.is_empty()
}
fn said<'a>(m: &'a MediaItem, tag: &str) -> &'a str {
    m.info.meta.get(tag).map_or("", |s| s.trim())
}
/// The spaces that it is likely to be in: first the one that was recognised.
pub fn likely(m: &MediaItem) -> Vec<&'static SpaceDef> {
    pn_color::likely(said(m, "camera.make"), said(m, "camera.model"), &m.info.color_space)
}
/// Other recordings of the same camera that were recognised as the same, as uncertain as `m` is or was before it was settled.
pub fn alike(p: &Project, m: &MediaItem) -> Vec<Id> {
    let of = |m: &'_ MediaItem| [said(m, "camera.make"), said(m, "camera.model"), &m.info.color_space].map(str::to_lowercase);
    let mine = of(m);
    if !guessed(m) || mine[1].is_empty() {
        return vec![];
    }
    p.media.values().filter(|x| x.id != m.id && unsure(x) && of(x) == mine).map(|x| x.id).collect()
}
