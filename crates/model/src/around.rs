//! Pictures of everything around, and of two eyes.
use crate::model::*;
use pn_base::{Id, Time};
use serde::{Deserialize, Serialize};

/// How both eyes of a spatial recording lie.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stereo {
    /// Micrometres between the middles of the lenses; 0 = not said.
    pub baseline: u32,
    /// Horizontal field of view in thousandths of a degree; 0 = not said.
    pub field_of_view: u32,
    /// Shift of both pictures against each other, in ten thousandths of their width.
    pub disparity: i32,
    /// The eye that a flat picture shows: 1 the left, 2 the right one, 0 = not said.
    pub hero: u8,
}
/// The recording of the right eye that goes with one of the left eye: two cameras of a rig, or two files of one camera.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct RightEye {
    pub media: Id,
    /// Its picture of a moment of the left one lies so much later in it (earlier where it is less than nothing).
    #[serde(skip_serializing_if = "crate::model::dflt")]
    pub offset: Time,
}
/// What a picture shows of everything around.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Around {
    /// As the file says.
    #[default]
    Auto,
    /// It is a picture.
    Flat,
    Equirect,
    HalfEquirect,
    /// A circle of a lens that sees the same angle at every distance from its middle (equidistant), or two of them side by side when the picture is
    /// twice as wide as high (VR180 cameras of two lenses: the left eye at the left).
    Fisheye,
}
/// How the eyes of a picture of everything around lie in it, side by side or above each other.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Eyes {
    #[default]
    One,
    /// The left eye above, or below.
    TopBottom,
    BottomTop,
    /// The left eye at the left, or at the right.
    LeftRight,
    RightLeft,
}
/// What a picture of everything around is, as its file says it (the Spherical Video RFCs of Google, V1 and V2; Matroska's Projection, RFC 9559).
#[derive(Clone, Debug, PartialEq)]
pub struct Sphere {
    /// equirect, cubemap, mesh, fisheye, ...
    pub kind: String,
    pub eyes: Eyes,
    /// What of the whole sphere its picture holds: shares of it taken away at the top, bottom, left and right (`equi` of V2).
    pub cut: [f64; 4],
    /// How the picture is turned against the world: yaw counter-clockwise about the up vector, then pitch counter-clockwise about the right vector, then
    /// roll clockwise about the forward vector (`prhd` of V2), degrees.
    pub pose: [f64; 3],
    /// Of a fisheye: degrees that its circle sees across, a circle as large as its picture (or its half) is high and wide.
    pub lens: f64,
}
impl Default for Sphere {
    fn default() -> Self {
        Sphere { kind: "equirect".into(), eyes: Eyes::One, cut: [0.0; 4], pose: [0.0; 3], lens: 0.0 }
    }
}
const EYES: [(Eyes, &str); 4] = [(Eyes::TopBottom, "top_bottom"), (Eyes::BottomTop, "bottom_top"), (Eyes::LeftRight, "left_right"), (Eyes::RightLeft, "right_left")];
impl Sphere {
    /// "equirect", "half_equirect", or "equirect eyes=top_bottom cut=0,0,0.25,0.25 pose=90,0,0"; None: no picture of everything around.
    pub fn parse(s: &str) -> Option<Sphere> {
        let mut w = s.split_whitespace();
        let mut o = match w.next()? {
            "half_equirect" => Sphere { cut: [0.0, 0.0, 0.25, 0.25], ..Default::default() },
            "fisheye" => Sphere { kind: "fisheye".into(), lens: 180.0, ..Default::default() },
            k => Sphere { kind: k.into(), ..Default::default() },
        };
        let nums = |v: &str| -> Vec<f64> { v.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).filter(|x| x.is_finite()).collect() };
        for x in w {
            match x.split_once('=') {
                Some(("eyes", v)) => o.eyes = EYES.iter().find(|e| e.1 == v).map_or(Eyes::One, |e| e.0),
                Some(("cut", v)) => {
                    if let Ok(c) = <[f64; 4]>::try_from(nums(v)) {
                        o.cut = c.map(|x| x.clamp(0.0, 1.0))
                    }
                }
                Some(("pose", v)) => {
                    if let Ok(p) = <[f64; 3]>::try_from(nums(v)) {
                        o.pose = p
                    }
                }
                Some(("fov", v)) if o.kind == "fisheye" => {
                    if let Ok([f]) = <[f64; 1]>::try_from(nums(v)) {
                        o.lens = f.clamp(60.0, 360.0)
                    }
                }
                _ => {}
            }
        }
        Some(o)
    }
    /// As `parse` reads it: the plain names where they are enough.
    pub fn text(&self) -> String {
        let plain = self.eyes == Eyes::One && self.pose == [0.0; 3];
        if plain && self.kind == "equirect" && self.cut == [0.0; 4] {
            return "equirect".into();
        }
        if plain && self.kind == "equirect" && self.cut == [0.0, 0.0, 0.25, 0.25] {
            return "half_equirect".into();
        }
        let mut s = self.kind.clone();
        if let Some(e) = EYES.iter().find(|e| e.0 == self.eyes) {
            s += &format!(" eyes={}", e.1)
        }
        if self.cut != [0.0; 4] {
            s += &format!(" cut={}", self.cut.map(|x| format!("{:.6}", x).trim_end_matches('0').trim_end_matches('.').to_string()).join(","))
        }
        if self.pose != [0.0; 3] {
            s += &format!(" pose={}", self.pose.map(|x| format!("{:.4}", if x == 0.0 { 0.0 } else { x }).trim_end_matches('0').trim_end_matches('.').to_string()).join(","))
        }
        if self.kind == "fisheye" && self.lens != 180.0 {
            s += &format!(" fov={}", format!("{:.2}", self.lens).trim_end_matches('0').trim_end_matches('.'))
        }
        s
    }
    /// Pounce draws it: an equirectangular picture of all of it or of a part, of one eye or of both, turned as it may be.
    pub fn drawn(&self) -> bool {
        self.kind == "equirect" && self.cut[0] + self.cut[1] < 0.999 && self.cut[2] + self.cut[3] < 0.999 || self.kind == "fisheye" && self.lens > 0.0
    }
    /// Degrees from left to right.
    pub fn degrees(&self) -> f64 {
        if self.kind == "fisheye" {
            return self.lens.min(360.0);
        }
        360.0 * (1.0 - self.cut[2] - self.cut[3])
    }
    /// In words, as far as it is more than one whole picture of one eye: "" for that.
    pub fn told(&self) -> String {
        let mut v: Vec<String> = vec![];
        match self.eyes {
            Eyes::One => {}
            Eyes::TopBottom | Eyes::BottomTop => v.push("both eyes above each other (top-bottom): one eye is shown, the left one in a timeline of both".into()),
            Eyes::LeftRight | Eyes::RightLeft => v.push("both eyes side by side: one eye is shown, the left one in a timeline of both".into()),
        }
        let deg = |x: f64| (x * 10.0).round() / 10.0;
        if self.cut != [0.0; 4] && self.cut != [0.0, 0.0, 0.25, 0.25] {
            v.push(format!("a part of everything around: {} degrees across, {} from top to bottom", deg(self.degrees()), deg(180.0 * (1.0 - self.cut[0] - self.cut[1]))));
        }
        if self.pose != [0.0; 3] {
            v.push(format!("a pose: turned by {} degrees of yaw, {} of pitch, {} of roll against the world, and drawn so", deg(self.pose[0]), deg(self.pose[1]), deg(self.pose[2])));
        }
        if !self.drawn() {
            v.push(format!("a projection that is not drawn here ({}): it is shown as a flat picture", self.kind));
        }
        v.join("; ")
    }
}
/// Effects that are drawn about places of the frame (a middle, the paper under it, the light of what lies below) and have a step at the seam of a picture of
/// everything around, as it was measured (`judge14_around`, every_effect_goes_round): they are told where they are used.
pub const SEAM: &[&str] = &["zoom_blur", "watercolor", "chroma_key"];
/// Streams of pictures from here on are the recorded depth: this plus the number of its track.
pub const DEPTH: u32 = 1 << 16;
impl Around {
    pub const NAMES: &[&str] = &["auto", "flat", "equirect", "half_equirect", "fisheye"];
}
impl MediaItem {
    /// How much of everything around its picture shows: degrees from left to right, 0 = it is a picture.
    pub fn around(&self, stream: u32) -> f64 {
        self.sphere(stream).map_or(0.0, |s| s.degrees())
    }
    /// What its picture is of everything around, as far as it is drawn; None: it is a picture.
    pub fn sphere(&self, stream: u32) -> Option<Sphere> {
        match self.decode.around {
            Around::Flat => None,
            Around::Equirect => Some(Sphere::default()),
            Around::HalfEquirect => Sphere::parse("half_equirect"),
            Around::Fisheye => {
                let v = self.info.video.get(stream as usize)?;
                let two = v.width as f64 >= v.height as f64 * 1.8;
                let fov = if self.decode.fisheye_fov == 0 { 180.0 } else { self.decode.fisheye_fov as f64 / 10.0 };
                Some(Sphere { kind: "fisheye".into(), eyes: if two { Eyes::LeftRight } else { Eyes::One }, lens: fov, ..Default::default() })
            }
            Around::Auto => Sphere::parse(&self.info.video.get(stream as usize)?.projection).filter(Sphere::drawn),
        }
    }
    /// What its file says of everything around that is more than one whole picture of one eye, in words; "" for nothing.
    pub fn sphere_told(&self, stream: u32) -> String {
        self.info.video.get(stream as usize).and_then(|v| Sphere::parse(&v.projection)).map_or(String::new(), |s| s.told())
    }
    /// The track that says how near everything is, recorded beside the pictures (Cinematic takes): its number, and whether more is farther away.
    pub fn depth_track(&self) -> Option<(u32, bool)> {
        let t = self.info.tracks.iter().find(|t| matches!(&t.role[..], "disparity" | "depth") && matches!(&t.codec[..], "hevc" | "h264"))?;
        Some((t.track, t.role == "depth"))
    }
    /// Pictures of everything around, whole, whose timeline is one too.
    pub fn whole_around(&self) -> bool {
        self.sphere(0).is_some_and(|s| s.degrees() >= 359.9 && s.cut[0] + s.cut[1] < 1e-6)
    }
    /// Both eyes can be had: of its file, or of it and the recording of the right eye that goes with it.
    pub fn both_eyes(&self, stream: u32) -> bool {
        self.info.video.get(stream as usize).is_some_and(|v| v.spatial) || self.decode.right_eye.is_some() && self.info.has_video()
    }
    /// Its file has both eyes (MV-HEVC).
    pub fn spatial(&self, stream: u32) -> bool {
        self.info.video.get(stream as usize).is_some_and(|v| v.spatial)
    }
}
/// Pictures that a new timeline is made of (multicam): it shows everything around when all of them are whole ones of it, and it has the shape of one.
pub fn all_around(items: &[std::sync::Arc<MediaItem>], (w, h): (u32, u32)) -> bool {
    let pictures: Vec<_> = items.iter().filter(|m| m.info.has_video()).collect();
    !pictures.is_empty() && w == 2 * h && pictures.iter().all(|m| m.whole_around())
}
/// ... and has both eyes where all of its pictures have them.
pub fn all_eyes(items: &[std::sync::Arc<MediaItem>]) -> bool {
    let pictures: Vec<_> = items.iter().filter(|m| m.info.has_video()).collect();
    !pictures.is_empty() && pictures.iter().all(|m| m.both_eyes(0))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn said_and_read() {
        for t in ["equirect", "half_equirect", "equirect eyes=top_bottom", "equirect cut=0.25,0.25,0,0", "equirect eyes=left_right cut=0,0,0.25,0.25 pose=90,-10,2.5", "cubemap"] {
            assert_eq!(Sphere::parse(t).unwrap().text(), t);
        }
        assert_eq!(Sphere::parse("half_equirect").unwrap().degrees(), 180.0);
        assert!(!Sphere::parse("mesh").unwrap().drawn() && Sphere::parse("equirect").unwrap().told().is_empty());
        assert!(Sphere::parse("").is_none());
        let f = Sphere::parse("fisheye eyes=left_right fov=190").unwrap();
        assert!(f.drawn() && f.degrees() == 190.0 && f.eyes == Eyes::LeftRight && f.text() == "fisheye eyes=left_right fov=190");
        assert_eq!(Sphere::parse("fisheye").unwrap().text(), "fisheye");
    }
}
