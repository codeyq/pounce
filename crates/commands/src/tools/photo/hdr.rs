//! Photographs on an HDR display: how much of their light above white it gets. It is part of how a photo is shown, as its look is: those of a set have the same. What an SDR
//! display and print get stays as it is; a file has both (`above`).
use super::white::units;
use super::*;
use pn_media::Gain;

pub(super) fn is(k: &str) -> bool {
    k == "hdr"
}
/// In which space HDR photographs are drawn: light of up to 10 000 nits, 203 of them white, in the colours of good displays.
pub const SPACE: &str = "p3d65-pq";
/// How much of its light above white a photo shows, 0 to 200 %. One whose file has a map of it shows it by itself.
pub fn now(c: &Clip, m: &MediaItem) -> f32 {
    m.above_white(c.grade.as_deref()) * 100.0
}
/// A LUT makes its picture of light (a camera profile from a file, a film stock), and that ends at white: there is nothing above it.
pub fn ends(c: &Clip) -> bool {
    c.grade.as_ref().is_some_and(|g| g.pipeline.mode == pn_model::PipelineMode::Lut && !g.pipeline.lut.is_empty())
}
pub(super) fn put(p: &mut Project, list: &[Photo], alone: bool, v: &serde_json::Map<String, Value>) -> Result<()> {
    let Some(x) = v.get("hdr") else { return Ok(()) };
    for (s, c) in units(p, list, alone).into_iter().flat_map(|u| u.photos) {
        let Some(m) = p.media.get(&c.media).cloned() else { continue };
        let was = p.seq(s.id).and_then(|s| s.clip(c.id)).map_or(0.0, |c| now(c, &m));
        let to = match values::from("hdr", x, was as f64, (0.0, 200.0))? {
            Value::Null => None,
            Value::Bool(b) => Some(b as u8 as f32),
            x => {
                let n = x.as_f64().or_else(|| x.as_str()?.trim().parse().ok()).with_context(|| format!("hdr: {x} is no number"))?;
                ensure!((0.0..=200.0).contains(&n), "hdr {n} is outside of 0..200");
                Some(n as f32 / 100.0)
            }
        };
        let to = to.filter(|t| *t != m.above_white(None));
        if to.is_some() || c.grade.as_ref().is_some_and(|g| g.pipeline.hdr.is_some()) {
            ed::mutate_grade(p, s.id, c.id, |g| { g.pipeline.hdr = to; Ok(()) })?
        }
    }
    Ok(())
}
/// The way of a photo into the map of what lies above white in it: half as wide and high as its file.
pub(super) struct Half(Smaller, [u32; 2]);
impl Half {
    /// `of`: the size that it is drawn at; `to`: that of its file.
    pub fn new(of: [u32; 2], to: [u32; 2], space: &str) -> Half {
        let to = to.map(|n| n.div_ceil(2));
        Half(Smaller::new(of, to, space), to)
    }
    pub fn put(&mut self, from: usize, px: &[[f32; 4]]) {
        self.0.put(from, px)
    }
    /// Its light in the colours of a space; 1 is white.
    fn light(self, to: pn_color::Gamut) -> Vec<[f32; 3]> {
        use rayon::prelude::*;
        let i = self.0.done();
        let of = pn_color::space(&i.color_space);
        let m = of.gamut.to(to);
        i.px.par_iter().map(|p| m.apply([0, 1, 2].map(|c| of.tf.decode(p[c] as f64))).map(|v| v as f32)).collect()
    }
}
/// What lies above white in a photo, beside the picture `sdr` of it. None: nothing does.
pub(super) fn above(sdr: Half, hdr: Half) -> Option<Gain> {
    let ([w, h], to) = (sdr.1, pn_color::space(&sdr.0.space).gamut);
    Gain::of(w, h, &sdr.light(to), &hdr.light(to))
}
/// The colour space of a file: AVIF names few, and an HDR photo is one there.
pub(super) fn written(format: &str, space: Option<&'static str>, hdr: f32) -> Option<&'static str> {
    space.or_else(|| (format == "avif").then_some(if hdr > 0.0 { "pq" } else { "display-p3" }))
}
/// The space in which a photo is drawn that is written in this one: HLG is made of PQ, whose light is that of the display.
pub(super) fn drawn(space: Option<&'static str>) -> Option<&'static str> {
    if space == Some("hlg") { Some("pq") } else { space }
}
/// Pictures of PQ as HLG for the display that it is made for (BT.2100, BT.2408).
pub(super) fn hlg(px: &[[f32; 4]]) -> Vec<[f32; 4]> {
    use rayon::prelude::*;
    let luma = pn_color::Gamut::Rec2020.luma();
    px.par_iter()
        .map(|p| {
            let nits = [0, 1, 2].map(|c| pn_color::pq_to_nits(p[c] as f64).min(pn_color::HLG_PEAK));
            let e = pn_color::hlg_scene(nits, pn_color::HLG_PEAK, luma);
            let most = e.iter().fold(1.0, |a: f64, b| a.max(*b));
            let v = e.map(|x| pn_color::hlg_oetf(x / most) as f32);
            [v[0], v[1], v[2], p[3]]
        })
        .collect()
}
