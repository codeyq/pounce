//! CoreFoundation / CoreMedia glue: dictionaries, numbers, time conversion, error text. Every `unsafe` here is a leaf call.
use objc2_core_foundation::*;
use objc2_core_media::{CMFormatDescription, CMTime, CMTimeFlags};
use objc2_video_toolbox::{VTSession, VTSessionCopyProperty, VTSessionSetProperty};
use pn_base::*;
use std::ffi::c_void;
use std::ptr::NonNull;

pub type Dict = CFDictionary<CFString, CFType>;
pub fn dict(items: &[(&CFString, &CFType)]) -> CFRetained<Dict> {
    let (k, v): (Vec<&CFString>, Vec<&CFType>) = items.iter().copied().unzip();
    CFDictionary::from_slices(&k, &v)
}
pub fn cfstr(s: &str) -> CFRetained<CFString> {
    CFString::from_str(s)
}
pub fn cfbool(b: bool) -> &'static CFType {
    CFBoolean::new(b).as_ref()
}
pub fn cfnum(v: i64) -> CFRetained<CFNumber> {
    CFNumber::new_i64(v)
}
pub fn cfnum32(v: i32) -> CFRetained<CFNumber> {
    CFNumber::new_i32(v)
}
pub fn cfnumf(v: f64) -> CFRetained<CFNumber> {
    CFNumber::new_f64(v)
}
pub fn cfdata(b: &[u8]) -> CFRetained<CFData> {
    CFData::from_bytes(b)
}
pub fn url(p: &std::path::Path) -> Result<CFRetained<CFURL>> {
    CFURL::from_file_path(p).with_context(|| format!("bad path {}", p.display()))
}

pub fn as_f64(v: &CFType) -> Option<f64> {
    v.downcast_ref::<CFNumber>().and_then(|n| n.as_f64())
}
pub fn as_i64(v: &CFType) -> Option<i64> {
    v.downcast_ref::<CFNumber>().and_then(|n| n.as_i64())
}
pub fn as_bool(v: &CFType) -> Option<bool> {
    v.downcast_ref::<CFBoolean>().map(|b| b.as_bool()).or_else(|| as_i64(v).map(|n| n != 0))
}
pub fn as_string(v: &CFType) -> Option<String> {
    v.downcast_ref::<CFString>().map(|s| s.to_string())
}
/// View of an untyped property dictionary (all ImageIO/CoreMedia dictionaries have CFString keys and CFType values).
pub fn typed(d: &CFDictionary) -> &Dict {
    // SAFETY: the dictionaries passed here come from Apple APIs documented to hold CFString keys and CF objects.
    unsafe { &*(d as *const CFDictionary as *const Dict) }
}
pub fn untyped(d: &Dict) -> &CFDictionary {
    d.as_opaque()
}
pub fn sub(d: &Dict, key: &CFString) -> Option<CFRetained<Dict>> {
    let v = d.get(key)?;
    let v = v.downcast::<CFDictionary>().ok()?;
    // SAFETY: see `typed`.
    Some(unsafe { CFRetained::cast_unchecked::<Dict>(v) })
}
pub fn get_f64(d: &Dict, key: &CFString) -> Option<f64> {
    d.get(key).and_then(|v| as_f64(&v))
}
pub fn get_i64(d: &Dict, key: &CFString) -> Option<i64> {
    d.get(key).and_then(|v| as_i64(&v))
}
pub fn get_str(d: &Dict, key: &CFString) -> Option<String> {
    d.get(key).and_then(|v| as_string(&v))
}
/// Homogeneous CFArray of numbers.
pub fn numbers(v: &CFType) -> Vec<f64> {
    let Some(a) = v.downcast_ref::<CFArray>() else { return vec![] };
    // SAFETY: elements are CF objects; each is checked to be a number.
    let a = unsafe { &*(a as *const CFArray as *const CFArray<CFType>) };
    a.iter().filter_map(|x| as_f64(&x)).collect()
}

/// Immutable CF object that may cross threads.
pub struct Shared<T: ?Sized>(pub CFRetained<T>);
// SAFETY: only used for immutable CF/CM objects (format descriptions, dictionaries after construction), whose retain counts are atomic.
unsafe impl<T: ?Sized> Send for Shared<T> {}
unsafe impl<T: ?Sized> Sync for Shared<T> {}
impl<T: Type> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(self.0.clone())
    }
}
impl<T: ?Sized> std::ops::Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
pub type FormatDesc = Shared<CMFormatDescription>;

/// Takes ownership of a +1 pointer returned through an out parameter.
pub fn own<T: Type>(p: *mut T) -> Option<CFRetained<T>> {
    // SAFETY: callers pass out-parameters of Create-rule functions.
    NonNull::new(p).map(|p| unsafe { CFRetained::from_raw(p) })
}

// ------------------------------------------------------------------ errors
pub fn os_err(status: i32) -> String {
    let name = match status {
        -12900 => "property not supported",
        -12902 => "parameter error",
        -12903 => "session was invalidated",
        -12904 => "allocation failed",
        -12905 => "pixel transfer not supported",
        -12906 => "no decoder for this codec; a media extension or Apple's Pro Video Formats may add one",
        -12907 => "could not create the codec instance",
        -12908 => "no encoder for this codec",
        -12909 => "corrupt data",
        -12910 => "unsupported data format",
        -12911 => "decoder malfunction",
        -12912 => "encoder malfunction",
        -12913 => "decoder not available now",
        -12915 => "encoder not available now",
        -12916 => "format change not supported",
        -17690 => "decoder removed",
        -17691 => "session malfunction",
        -17694 => "reference frame missing",
        -17695 => "decoder callback messaging error",
        -17696 => "unknown decoder error",
        _ => "",
    };
    let b = (status as u32).to_be_bytes();
    let cc =
        if b.iter().all(|c| c.is_ascii_graphic() || *c == b' ') { format!(" '{}'", String::from_utf8_lossy(&b)) } else { String::new() };
    if name.is_empty() { format!("error {status}{cc}") } else { format!("{name} ({status})") }
}
pub fn check(status: i32, what: &str) -> Result<()> {
    if status == 0 { Ok(()) } else { bail!("{what}: {}", os_err(status)) }
}

// ------------------------------------------------------------------ time
pub fn cmtime(value: i64, scale: i32) -> CMTime {
    CMTime { value, timescale: scale, flags: CMTimeFlags::Valid, epoch: 0 }
}
pub fn cm_invalid() -> CMTime {
    CMTime { value: 0, timescale: 0, flags: CMTimeFlags(0), epoch: 0 }
}
/// Exact: flicks fit a 32-bit timescale.
pub fn to_cm(t: Time) -> CMTime {
    cmtime(t.0, FLICKS as i32)
}
pub fn from_cm(t: CMTime) -> Option<Time> {
    let (v, s, f) = (t.value, t.timescale, t.flags);
    (f.0 & 0x1d == 1 && s > 0).then(|| Time::from_scale(v, s as i64))
}

// ------------------------------------------------------------------ VideoToolbox properties
pub fn vt_set(s: &VTSession, key: &CFString, v: &CFType) -> i32 {
    // SAFETY: valid session, key and CF value.
    unsafe { VTSessionSetProperty(s, key, Some(v)) }
}
pub fn vt_get(s: &VTSession, key: &CFString) -> Option<CFRetained<CFType>> {
    let mut out: *mut CFType = std::ptr::null_mut();
    // SAFETY: out receives a +1 CF object on success.
    let r = unsafe { VTSessionCopyProperty(s, key, None, (&raw mut out).cast::<c_void>()) };
    if r != 0 {
        return None;
    }
    own(out)
}
pub fn vt_get_bool(s: &VTSession, key: &CFString) -> Option<bool> {
    vt_get(s, key).and_then(|v| as_bool(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_round_trip() {
        for t in [0, 1, -5, FLICKS, 123_456_789_012, 7 * 3600 * FLICKS] {
            assert_eq!(from_cm(to_cm(Time(t))), Some(Time(t)))
        }
        assert_eq!(from_cm(cmtime(1001, 30000)), Some(FrameRate::new(30000, 1001).frame_dur()));
        assert_eq!(from_cm(cm_invalid()), None);
        assert!(os_err(-12909).contains("corrupt"));
        assert!(os_err(i32::from_be_bytes(*b"fmt?")).contains("'fmt?'"));
    }
    #[test]
    fn dictionaries() {
        let (k, v) = (cfstr("a"), cfnum(7));
        let inner = dict(&[(&k, v.as_ref())]);
        let o = dict(&[(&cfstr("x"), inner.as_ref()), (&cfstr("s"), cfstr("str").as_ref()), (&cfstr("f"), cfnumf(0.5).as_ref())]);
        assert_eq!(get_i64(&sub(&o, &cfstr("x")).unwrap(), &k), Some(7));
        assert_eq!(get_str(&o, &cfstr("s")).as_deref(), Some("str"));
        assert_eq!(get_f64(&o, &cfstr("f")), Some(0.5));
        assert_eq!(get_f64(&o, &cfstr("nope")), None);
    }
}
