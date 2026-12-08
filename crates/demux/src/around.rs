//! What a file says about pictures of everything around and of two eyes.
//!
//! `st3d`, `sv3d` (svhd, proj: prhd, equi): Google, "Spherical Video V2 RFC". `uuid` ffcc8263-f855-4a93-8814-587a02521fdd with RDF: "Spherical Video RFC"
//! (V1). `vexu` (eyes: stri, hero, cams: blin, cmfy: dadj; proj: prji; pack: pkin), `hfov`: Apple, "Apple HEVC Stereo Video Interoperability Profile" and
//! "QuickTime and ISO Base Media File Formats and Spatial and Immersive Media".
use crate::bytes::*;
use crate::isobmff::{Boxes, child};
use crate::VideoDesc;
use pn_model::around::{Eyes, Sphere};

/// What was said of it so far: what is said next goes on from there.
fn said(v: &VideoDesc) -> Sphere {
    Sphere::parse(&v.projection).unwrap_or(Sphere { kind: "flat".into(), ..Default::default() })
}
/// 16.16 degrees.
fn degrees(d: &[u8], at: usize) -> f64 {
    be32(d, at) as i32 as f64 / 65536.0
}
/// Eyes by `stereo_mode` of `st3d` (V2): 1 top-bottom, 2 left-right, 4 right-left.
fn st3d(mode: u8) -> Eyes {
    match mode {
        1 => Eyes::TopBottom,
        2 => Eyes::LeftRight,
        4 => Eyes::RightLeft,
        _ => Eyes::One,
    }
}
/// The projection of a picture of Matroska (RFC 9559, 5.1.4.1.28.40 ff.: ProjectionType, ProjectionPrivate and the pose of Video; StereoMode): as the
/// boxes of V2 say it. Yaw and roll turn the other way there. None: it says nothing of it.
pub fn matroska(kind: u64, private: &[u8], pose: [f64; 3], stereo: u64) -> Option<String> {
    let eyes = match stereo {
        1 => Eyes::LeftRight,
        11 => Eyes::RightLeft,
        3 => Eyes::TopBottom,
        2 => Eyes::BottomTop,
        _ => Eyes::One,
    };
    let kind = match kind {
        1 => "equirect",
        2 => "cubemap",
        3 => "mesh",
        _ if eyes != Eyes::One => "flat",
        _ => return None,
    };
    let mut s = Sphere { kind: kind.into(), eyes, pose: [-pose[0], pose[1], -pose[2]], ..Default::default() };
    // the content of an `equi` box: version and flags, then the bounds
    if kind == "equirect" && private.len() >= 20 {
        s.cut = [4, 8, 12, 16].map(|at| be32(private, at) as f64 / 4_294_967_296.0);
    }
    Some(s.text())
}

/// Extension of the sample entry that everything above knows.
pub fn entry(t: &[u8; 4], d: &[u8], v: &mut VideoDesc) {
    match t {
        b"vexu" => vexu(d, v),
        b"hfov" if d.len() >= 4 => v.stereo.get_or_insert_default().field_of_view = be32(d, 0),
        b"st3d" if d.len() >= 5 => {
            let mut s = said(v);
            s.eyes = st3d(d[4]);
            v.projection = s.text()
        }
        b"sv3d" => {
            if let Some(p) = child(d, b"proj") {
                let mut s = said(v);
                if let Some(h) = child(p, b"prhd").filter(|h| h.len() >= 16) {
                    s.pose = [degrees(h, 4), degrees(h, 8), degrees(h, 12)];
                }
                // what is cut off at the top, the bottom, the left and the right, of 2^32
                if let Some(e) = child(p, b"equi").filter(|e| e.len() >= 20) {
                    (s.kind, s.cut) = ("equirect".into(), [4, 8, 12, 16].map(|at| be32(e, at) as f64 / 4_294_967_296.0));
                } else if child(p, b"cbmp").is_some() {
                    s.kind = "cubemap".into()
                } else if child(p, b"mshp").is_some() {
                    s.kind = "mesh".into()
                } else {
                    s.kind = "unknown".into()
                }
                v.projection = s.text()
            }
        }
        _ => {}
    }
}
fn vexu(d: &[u8], v: &mut VideoDesc) {
    // both eyes in one picture, beside or above each other: not one of each
    let packed = child(d, b"pack").and_then(|p| child(p, b"pkin")).and_then(|p| p.get(4..8));
    let mut reversed = false;
    if let Some(e) = child(d, b"eyes") {
        // stereo view information: its bits for the left and the right one
        let stri = child(e, b"stri").and_then(|s| s.get(4)).copied().unwrap_or(0);
        v.spatial |= stri & 3 == 3 && packed.is_none();
        reversed = stri & 8 != 0;
        // the first layer is the right eye
        v.crossed = stri & 8 != 0;
        let s = v.stereo.get_or_insert_default();
        if let Some(h) = child(e, b"hero").and_then(|h| h.get(4)).filter(|h| **h <= 2) {
            s.hero = *h
        }
        if let Some(b) = child(e, b"cams").and_then(|c| child(c, b"blin")).filter(|b| b.len() >= 8) {
            s.baseline = be32(b, 4)
        }
        if let Some(b) = child(e, b"cmfy").and_then(|c| child(c, b"dadj")).filter(|b| b.len() >= 8) {
            s.disparity = (be32(b, 4) as i32).clamp(-10_000, 10_000)
        }
    }
    if let Some(p) = child(d, b"proj").and_then(|p| child(p, b"prji")) {
        let mut s = said(v);
        match p.get(4..8) {
            Some(b"equi") if s.kind != "equirect" => s.kind = "equirect".into(),
            Some(b"hequ") => (s.kind, s.cut) = ("equirect".into(), [0.0, 0.0, 0.25, 0.25]),
            // (what a lens saw, by the numbers of that lens; an equidistant circle of no angle that is said)
            Some(b"prim") => s.kind = "parametric".into(),
            Some(b"fish") => s.kind = "lens".into(),
            _ => {}
        }
        if s.kind != "flat" {
            v.projection = s.text()
        }
    }
    let eyes = match packed {
        Some(b"side") => if reversed { Eyes::RightLeft } else { Eyes::LeftRight },
        Some(b"over") => if reversed { Eyes::BottomTop } else { Eyes::TopBottom },
        _ => return,
    };
    let mut s = said(v);
    s.eyes = eyes;
    v.projection = s.text()
}
const SPHERICAL: [u8; 16] = [0xff, 0xcc, 0x82, 0x63, 0xf8, 0x55, 0x4a, 0x93, 0x88, 0x14, 0x58, 0x7a, 0x02, 0x52, 0x1f, 0xdd];
/// A `uuid` box of a track.
pub fn uuid(d: &[u8], projection: &mut String) {
    if let Some(x) = d.strip_prefix(&SPHERICAL) {
        let s = String::from_utf8_lossy(&x[..x.len().min(1 << 16)]);
        let says = |k: &str| crate::vendor::xml_text(&s, k).map(str::to_ascii_lowercase);
        if says("Spherical").as_deref() != Some("true") {
            return;
        }
        let kind = says("ProjectionType").unwrap_or_else(|| "equirectangular".into());
        let mut o = Sphere { kind: if kind == "equirectangular" { "equirect".into() } else { kind.replace(|c: char| !c.is_ascii_alphanumeric(), "_") }, ..Default::default() };
        o.eyes = match says("StereoMode").as_deref() {
            Some("top-bottom") => Eyes::TopBottom,
            Some("left-right") => Eyes::LeftRight,
            _ => Eyes::One,
        };
        let n = |k: &str| says(k).and_then(|x| x.trim().parse::<f64>().ok()).filter(|x| x.is_finite());
        if let (Some(w), Some(h), Some(fw), Some(fh)) = (n("CroppedAreaImageWidthPixels"), n("CroppedAreaImageHeightPixels"), n("FullPanoWidthPixels"), n("FullPanoHeightPixels")) {
            let (l, t) = (n("CroppedAreaLeftPixels").unwrap_or(0.0), n("CroppedAreaTopPixels").unwrap_or(0.0));
            if fw > 0.0 && fh > 0.0 && w > 0.0 && h > 0.0 {
                o.cut = [t / fh, 1.0 - (t + h) / fh, l / fw, 1.0 - (l + w) / fw].map(|x| x.clamp(0.0, 1.0));
            }
        }
        // a heading of the compass is clockwise; the horizon turns counter-clockwise with the roll
        o.pose = [-n("PoseHeadingDegrees").unwrap_or(0.0), n("PosePitchDegrees").unwrap_or(0.0), n("PoseRollDegrees").unwrap_or(0.0)];
        *projection = o.text()
    }
}
fn boxed(t: &[u8; 4], d: &[u8]) -> Vec<u8> {
    [&(d.len() as u32 + 8).to_be_bytes()[..], t, d].concat()
}
fn full(t: &[u8; 4], d: &[u8]) -> Vec<u8> {
    boxed(t, &[&[0; 4][..], d].concat())
}
/// What a file that shows everything around says of it: extensions of the sample entry (both of the ways above).
/// `half`: the half in front (VR180), of which a quarter is taken away at the left and at the right (`equi` bounds of V2, 0.32 fixed point; `hequ` of Apple's
/// projection). `layout`: `st3d` stereo mode, 0 one picture, 1 the left eye above, 2 the left eye at the left.
pub fn equirect(half: bool, layout: u8) -> Vec<u8> {
    let svhd = full(b"svhd", b"Pounce\0");
    let prhd = full(b"prhd", &[0; 12]);
    let side: u32 = if half { 1 << 30 } else { 0 };
    let equi = full(b"equi", &[[0u8; 8].as_slice(), &side.to_be_bytes(), &side.to_be_bytes()].concat());
    let sv3d = boxed(b"sv3d", &[svhd, boxed(b"proj", &[prhd, equi].concat())].concat());
    let proj = boxed(b"proj", &full(b"prji", if half { b"hequ" } else { b"equi" }));
    // (both eyes in one picture are said to be there, and how they are packed)
    let both = if layout == 0 { vec![] } else { [boxed(b"eyes", &full(b"stri", &[3])), boxed(b"pack", &full(b"pkin", if layout == 1 { b"over" } else { b"side" }))].concat() };
    [full(b"st3d", &[layout.min(2)]), sv3d, boxed(b"vexu", &[proj, both].concat())].concat()
}
/// And as a box of the track, for readers of the first version.
pub fn equirect_uuid() -> Vec<u8> {
    let x = "<?xml version=\"1.0\"?><rdf:SphericalVideo\nxmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"\nxmlns:GSpherical=\"http://ns.google.com/videos/1.0/spherical/\"><GSpherical:Spherical>true</GSpherical:Spherical><GSpherical:Stitched>true</GSpherical:Stitched><GSpherical:StitchingSoftware>Pounce</GSpherical:StitchingSoftware><GSpherical:ProjectionType>equirectangular</GSpherical:ProjectionType></rdf:SphericalVideo>";
    boxed(b"uuid", &[&SPHERICAL[..], x.as_bytes()].concat())
}
/// What a file of both eyes says of them.
pub fn eyes(s: &pn_model::around::Stereo) -> Vec<u8> {
    let mut e = vec![full(b"stri", &[3]), full(b"hero", &[if s.hero == 2 { 2 } else { 1 }])];
    if s.baseline > 0 {
        e.push(boxed(b"cams", &full(b"blin", &s.baseline.to_be_bytes())))
    }
    e.push(boxed(b"cmfy", &full(b"dadj", &s.disparity.to_be_bytes())));
    let mut o = boxed(b"vexu", &boxed(b"eyes", &e.concat()));
    if s.field_of_view > 0 {
        o.extend(boxed(b"hfov", &s.field_of_view.to_be_bytes()))
    }
    o
}
/// Boxes of a track that say how its picture is meant.
pub fn track(d: &[u8], projection: &mut String) {
    Boxes(d).take(64).filter(|b| b.t == *b"uuid").for_each(|b| uuid(b.d, projection))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_written_is_read() {
        let mut v = VideoDesc::default();
        Boxes(&equirect(false, 0)).for_each(|b| entry(&b.t, b.d, &mut v));
        assert_eq!(v.projection, "equirect");
        let mut p = String::new();
        track(&equirect_uuid(), &mut p);
        assert_eq!(p, "equirect");
        let s = pn_model::around::Stereo { baseline: 19_240, field_of_view: 63_400, disparity: 250, hero: 2 };
        let mut v = VideoDesc::default();
        Boxes(&eyes(&s)).for_each(|b| entry(&b.t, b.d, &mut v));
        assert_eq!((v.spatial, v.stereo), (true, Some(s)));
        // half of everything, as Google says it
        let equi = full(b"equi", &[0u32, 0, 1 << 30, 1 << 30].iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<_>>());
        let mut v = VideoDesc::default();
        entry(b"sv3d", &boxed(b"proj", &equi), &mut v);
        assert_eq!(v.projection, "half_equirect");
        // both eyes in one picture, as Apple says it, alone and beside the words of Google; and one of each, all around
        for (half, layout, want) in [(true, 2, "equirect eyes=left_right cut=0,0,0.25,0.25"), (true, 1, "equirect eyes=top_bottom cut=0,0,0.25,0.25"), (false, 1, "equirect eyes=top_bottom"), (false, 2, "equirect eyes=left_right")] {
            let all = equirect(half, layout);
            for only in [false, true] {
                let mut v = VideoDesc::default();
                Boxes(&all).filter(|b| !only || b.t == *b"vexu").for_each(|b| entry(&b.t, b.d, &mut v));
                assert_eq!((&*v.projection, v.spatial), (want, false), "{half} {layout} {only}");
            }
        }
        let mut v = VideoDesc::default();
        [equirect(true, 0), eyes(&s)].iter().for_each(|x| Boxes(x).for_each(|b| entry(&b.t, b.d, &mut v)));
        assert_eq!((&*v.projection, v.spatial), ("half_equirect", true));
        // the pictures of a lens are named, and are none of everything around
        let mut v = VideoDesc::default();
        entry(b"vexu", &boxed(b"proj", &full(b"prji", b"prim")), &mut v);
        assert_eq!((&*v.projection, Sphere::parse(&v.projection).map(|s| s.drawn())), ("parametric", Some(false)));
        // both eyes beside each other, a pose, a band; and the same said by Matroska
        let mut v = VideoDesc::default();
        entry(b"st3d", &[0, 0, 0, 0, 2], &mut v);
        let prhd = full(b"prhd", &[90i32 << 16, -(5 << 16), 0].iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<_>>());
        let band = full(b"equi", &[1u32 << 30, 1 << 30, 0, 0].iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<_>>());
        entry(b"sv3d", &boxed(b"proj", &[prhd, band.clone()].concat()), &mut v);
        assert_eq!(v.projection, "equirect eyes=left_right cut=0.25,0.25,0,0 pose=90,-5,0");
        assert_eq!(matroska(1, &band[8..], [-90.0, -5.0, 0.0], 1).unwrap(), v.projection);
        assert_eq!(matroska(0, &[], [0.0; 3], 0), None);
    }
}
