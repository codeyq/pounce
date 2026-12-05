//! Who decodes what on this Mac: the hardware, the system, a media extension that somebody installed, or Pounce itself.
use super::cf::*;
use super::{format, vt};
use crate::*;
use objc2_core_foundation::CFDictionary;
use objc2_video_toolbox::*;
use std::ptr::NonNull;

/// Codecs that are asked for: (name, how the system calls it, a picture format it makes, can a session be opened without a stream).
const CODECS: &[(&str, &[u8; 4], &[u8; 4], bool)] = &[
    ("H.264", b"avc1", b"420v", false),
    ("H.265", b"hvc1", b"x420", false),
    ("ProRes 422", b"apcn", b"sv22", true),
    ("ProRes 4444", b"ap4h", b"sv44", true),
    ("ProRes RAW", b"aprn", b"bp16", true),
    ("AV1", b"av01", b"420v", false),
    ("VP9", b"vp09", b"420v", false),
    ("MPEG-2", b"mp2v", b"420v", true),
    ("Motion JPEG", b"jpeg", b"420v", true),
    ("DNxHD / DNxHR", b"AVdn", b"422v", true),
    // (what it is in frames the system's decoder of H.264 takes; its fields are what is asked for here)
    ("AVC-Intra 100", b"ai15", b"x422", true),
    // (in MXF its pictures are MPEG-2 as they are)
    ("XDCAM HD422", b"mp2v", b"422v", true),
    ("DVCPRO HD", b"dvhp", b"422v", true),
    ("CineForm", b"CFHD", b"x422", true),
    ("JPEG 2000 / HTJ2K", b"mjp2", b"l64r", true),
    ("Blackmagic RAW", b"brhq", b"bp16", true),
    ("Nikon N-RAW", b"nraw", b"bp16", true),
];
pub fn list() -> Vec<DecoderInfo> {
    vt::register_supplemental();
    vt::register_professional();
    CODECS.iter().map(|c| one(c)).collect()
}
fn one(c: &(&'static str, &'static [u8; 4], &'static [u8; 4], bool)) -> DecoderInfo {
    let (name, code, pixels, opens) = *c;
    let code = pn_gpu::fourcc(code);
    let mut o = DecoderInfo { codec: name, fourcc: pn_gpu::fourcc_str(code), by: "none", extension: String::new(), note: String::new() };
    if name == "CineForm" || name.starts_with("JPEG 2000") {
        // (Pounce decodes it itself, whatever else is installed: `intra::halves`)
        o.by = "Pounce";
        return o;
    }
    let fd = match format::describe(code, 1920, 1080, &[], false) {
        Ok(fd) => fd,
        Err(e) => {
            o.note = format!("{e:#}");
            return o;
        }
    };
    let mut p: *const CFDictionary = std::ptr::null();
    // SAFETY: valid format description and out pointer.
    let r = unsafe { VTCopyVideoDecoderExtensionProperties(&fd, NonNull::from(&mut p)) };
    if let Some(d) = own(p as *mut CFDictionary).filter(|_| r == 0) {
        let d = typed(&d);
        // SAFETY: constant keys.
        let words = unsafe { [kVTExtensionProperties_ExtensionNameKey, kVTExtensionProperties_ContainingBundleNameKey, kVTExtensionProperties_ExtensionIdentifierKey] };
        let words: Vec<String> = words.iter().filter_map(|k| get_str(d, k)).filter(|s| !s.is_empty()).collect();
        (o.by, o.extension) = ("extension", words.join(" · "));
        return o;
    }
    // the status that says that an extension is there and switched off
    if r == -17697 {
        o.note = "a media extension for it is installed but switched off (System Settings, General, Login Items & Extensions)".into();
    }
    if vt::hardware_supported(code) {
        o.by = "hardware";
        return o;
    }
    if opens {
        o.by = if system_decodes(&fd, pn_gpu::fourcc(pixels)) { "system" } else { o.by };
    } else {
        // these need a stream to be opened; all Macs that Pounce runs on decode them in software at least
        o.by = if matches!(name, "AV1" | "VP9") { "none" } else { "system" };
    }
    if o.by == "none" && ["DNx", "AVC-Intra", "AV1", "VP9"].iter().any(|n| name.starts_with(n)) {
        o.by = "Pounce";
    }
    if o.by == "none" && o.note.is_empty() {
        o.note = "no decoder; a media extension or Apple's Pro Video Formats may add one".into();
    }
    o
}
/// A decoder for DNx that came with Apple's Pro Video Formats or an extension.
pub fn system_has_dnx() -> bool {
    vt::register_professional();
    format::describe(pn_gpu::fourcc(b"AVdn"), 1920, 1080, &[], false).is_ok_and(|fd| system_decodes(&fd, pn_gpu::fourcc(b"422v")))
}
fn system_decodes(fd: &objc2_core_media::CMFormatDescription, pixels: u32) -> bool {
    let attrs = pn_gpu::pixel_attributes(pixels, None);
    let mut out: *mut VTDecompressionSession = std::ptr::null_mut();
    // SAFETY: all references are valid for the call; no callback record: the session decodes nothing.
    let r = unsafe { VTDecompressionSession::create(None, fd, None, Some(attrs.as_opaque()), std::ptr::null(), NonNull::from(&mut out)) };
    match own(out) {
        Some(s) if r == 0 => {
            // SAFETY: a session nothing was sent to.
            unsafe { s.invalidate() };
            true
        }
        _ => false,
    }
}
