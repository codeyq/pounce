//! What macOS itself makes of the pictures of a movie (vr-immersive): a headset goes by that. Read by AVFoundation and CoreMedia as a player reads it; keys that only later
//! systems know are asked for by name, so that an older one says nothing of them.
use super::cf::*;
use crate::*;
use objc2_av_foundation::AVURLAsset;
use objc2_core_foundation::*;
use objc2_core_media::CMFormatDescription;
use objc2_foundation::{NSString, NSURL};
use serde_json::{Map, Value, json};

/// What is said of projection, eyes and lenses (CMFormatDescription.h: kCMFormatDescriptionExtension_…, without those words).
const KEYS: [&str; 10] = ["ProjectionKind", "ViewPackingKind", "HasLeftStereoEyeView", "HasRightStereoEyeView", "HasEyeViewsReversed", "HeroEye", "StereoCameraBaseline", "HorizontalDisparityAdjustment", "HorizontalFieldOfView", "CameraCalibrationDataLensCollection"];
fn said(v: &CFType, deep: u8) -> Value {
    if let Some(s) = v.downcast_ref::<CFString>() {
        return json!(s.to_string());
    }
    if let Some(b) = v.downcast_ref::<CFBoolean>() {
        return json!(b.as_bool());
    }
    if let Some(n) = v.downcast_ref::<CFNumber>() {
        return n.as_i64().filter(|i| n.as_f64() == Some(*i as f64)).map_or_else(|| json!(n.as_f64()), |i| json!(i));
    }
    // (matrices are floats of 32 bits)
    if let Some(d) = v.downcast_ref::<CFData>() {
        let b = d.to_vec();
        return if b.len() % 4 == 0 && b.len() <= 256 { json!(b.as_chunks::<4>().0.iter().map(|x| f32::from_ne_bytes(*x)).collect::<Vec<_>>()) } else { json!(format!("{} bytes", b.len())) };
    }
    if deep == 0 {
        return Value::Null;
    }
    if let Some(a) = v.downcast_ref::<CFArray>() {
        // SAFETY: an array of a format description holds objects of Core Foundation.
        let a: &CFArray<CFType> = unsafe { a.cast_unchecked() };
        return a.iter().take(64).map(|x| said(&x, deep - 1)).collect();
    }
    if let Some(d) = v.downcast_ref::<CFDictionary>() {
        let d = typed(d);
        let (k, v) = d.to_vecs();
        return k.iter().zip(&v).take(64).map(|(k, v)| (k.to_string(), said(v, deep - 1))).collect::<Map<_, _>>().into();
    }
    Value::Null
}
fn of(d: &CMFormatDescription) -> Map<String, Value> {
    // SAFETY: a plain getter; what it answers belongs to the description.
    let Some(e) = (unsafe { d.extensions() }) else { return Map::new() };
    let e = typed(&e);
    KEYS.iter().filter_map(|k| e.get(&cfstr(k)).map(|v| (k.to_string(), said(&v, 4)))).collect()
}
/// What macOS says of the first picture track of a file: names as it has them. Empty: nothing, it is a flat picture.
pub fn read_by_system(path: &Path) -> Result<Map<String, Value>> {
    let text = path.to_str().context("path is not UTF-8")?;
    pn_gpu::autorelease(|| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(text));
        // SAFETY: plain object construction and getters; the descriptions of a picture track are CMFormatDescriptions.
        unsafe {
            let a = AVURLAsset::URLAssetWithURL_options(&url, None);
            #[allow(deprecated)]
            let all = a.tracks();
            let t = all.iter().find(|t| t.mediaType().to_string() == "vide").context("macOS finds no pictures in it")?;
            let f = t.formatDescriptions();
            let d = f.firstObject().context("macOS finds no pictures in it")?;
            let d: &CMFormatDescription = &*(objc2::rc::Retained::as_ptr(&d) as *const CMFormatDescription);
            Ok(of(d))
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_demux::around::{equirect, eyes};
    fn boxed(t: &[u8; 4], d: &[u8]) -> Vec<u8> {
        [&(d.len() as u32 + 8).to_be_bytes()[..], t, d].concat()
    }
    /// What macOS makes of a sample entry of a movie with these boxes at its end.
    fn read(boxes: &[u8]) -> Map<String, Value> {
        // (ISO/IEC 14496-12, 12.1.3: a picture of 4096 x 4096)
        let mut e = vec![0u8; 78];
        e[7] = 1;
        (e[24], e[26], e[29], e[33], e[41], e[75]) = (16, 16, 72, 72, 1, 24);
        e[76..78].fill(255);
        let e = boxed(b"avc1", &[&e, boxes].concat());
        let mut out: *const CMFormatDescription = std::ptr::null();
        // SAFETY: the bytes of a whole sample entry, and room for the answer; create rule.
        let r = unsafe { objc2_core_media::CMVideoFormatDescriptionCreateFromBigEndianImageDescriptionData(None, NonNull::new(e.as_ptr() as *mut u8).unwrap(), e.len(), 0, Some(&cfstr("ISOFamily")), NonNull::from(&mut out)) };
        assert_eq!(r, 0);
        let d = unsafe { CFRetained::from_raw(NonNull::new(out as *mut CMFormatDescription).unwrap()) };
        of(&d)
    }
    use std::ptr::NonNull;
    /// macOS reads what Pounce writes: which part of everything around it is, and how the eyes lie.
    #[test]
    fn the_system_reads_what_is_written() {
        let of = |m: &Map<String, Value>| ["ProjectionKind", "ViewPackingKind"].map(|k| m.get(k).and_then(Value::as_str).unwrap_or("").to_string()).into_iter().chain([(m.get("HasLeftStereoEyeView") == Some(&json!(true)) && m.get("HasRightStereoEyeView") == Some(&json!(true))).to_string()]).collect::<Vec<_>>();
        for (half, layout, want) in [(true, 0, ["HalfEquirectangular", "", "false"]), (false, 0, ["Equirectangular", "", "false"]), (true, 2, ["HalfEquirectangular", "SideBySide", "true"]), (false, 1, ["Equirectangular", "OverUnder", "true"])] {
            assert_eq!(of(&read(&equirect(half, layout))), want, "{half} {layout}");
        }
        // one picture of each eye, all around
        let s = pn_model::around::Stereo { baseline: 64_000, field_of_view: 180_000, disparity: 200, hero: 1 };
        let m = read(&[equirect(true, 0), eyes(&s)].concat());
        assert_eq!(of(&m), ["HalfEquirectangular", "", "true"]);
        assert_eq!((&m["StereoCameraBaseline"], &m["HorizontalDisparityAdjustment"], &m["HeroEye"], &m["HorizontalFieldOfView"]), (&json!(64_000), &json!(200), &json!("Left"), &json!(180_000)));
        // a flat one says nothing, and a lens is named where the system knows it (macOS 26)
        assert!(read(&[]).is_empty());
        let lens = read(&boxed(b"vexu", &boxed(b"proj", &boxed(b"prji", b"\0\0\0\0prim"))));
        assert!(lens.is_empty() || lens["ProjectionKind"] == "ParametricImmersive", "{lens:?}");
    }
}
