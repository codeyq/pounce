//! Final Cut Pro 7 XML (xmeml 5), the XML Premiere and Resolve exchange. Facts that the old documentation leaves open follow what those
//! applications write: the center of Basic Motion is in units of the unscaled media, keyframes and markers count in the frames of `in`, and
//! `in`/`out` of a retimed clip are frames of its retimed length.
mod links;
mod params;
mod read;
mod shape;
mod span;
mod write;
pub(crate) use read::read;
pub(crate) use write::write;

use crate::xml::Element;
use pn_base::*;

/// Premiere's clock: 254 016 000 000 ticks per second, 360 per flick.
const TICKS: i128 = 360;

fn rate_element(r: FrameRate) -> Element {
    Element::new("rate")
        .with(Element::leaf("timebase", r.nominal()))
        .with(Element::leaf("ntsc", if r.is_ntsc() { "TRUE" } else { "FALSE" }))
}
/// Whether the format can name the rate: a whole number, optionally slowed by 1000/1001.
fn can_name(r: FrameRate) -> bool {
    read_rate(&rate_element(r)) == Some(r)
}
/// The rate in a `rate` element.
fn read_rate(e: &Element) -> Option<FrameRate> {
    let base = e.integer("timebase").filter(|b| (1..=1000).contains(b))? as i32;
    Some(if e.flag("ntsc") == Some(true) { FrameRate::new(base * 1000, 1001) } else { FrameRate::new(base, 1) })
}
/// Sizes that motion parameters relate to.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Frame {
    media: (f64, f64),
    /// Scale of the media at zoom 1; 100 % in the format is one media pixel per timeline pixel.
    scale: f64,
}
impl Frame {
    /// `mode`: the clip's scaling (fit, fill, stretch, none).
    fn new(seq: (u32, u32), media: Option<(u32, u32)>, mode: i32) -> Frame {
        let seq = (seq.0.max(1) as f64, seq.1.max(1) as f64);
        let media = media.filter(|m| m.0 > 0 && m.1 > 0).map_or(seq, |m| (m.0 as f64, m.1 as f64));
        let (kx, ky) = (seq.0 / media.0, seq.1 / media.1);
        let scale = match mode {
            1 => kx.max(ky),
            3 => 1.0,
            _ => kx.min(ky),
        };
        Frame { media, scale }
    }
    /// Size of the media at zoom 1.
    fn layer(&self) -> (f64, f64) {
        (self.media.0 * self.scale, self.media.1 * self.scale)
    }
}
/// Blend modes both sides have.
const BLENDS: [(&str, &str); 11] = [
    ("normal", "normal"),
    ("add", "add"),
    ("subtract", "subtract"),
    ("multiply", "multiply"),
    ("screen", "screen"),
    ("overlay", "overlay"),
    ("soft_light", "softlight"),
    ("hard_light", "hardlight"),
    ("darken", "darken"),
    ("lighten", "lighten"),
    ("difference", "difference"),
];
