//! The little of CoreFoundation that the other files here need.
use std::ffi::{CString, c_char, c_void};

pub type Ref = *const c_void;
unsafe extern "C" {
    fn CFStringCreateWithCString(a: Ref, s: *const c_char, encoding: u32) -> Ref;
    fn CFStringGetCString(s: Ref, buf: *mut c_char, n: isize, encoding: u32) -> bool;
    fn CFGetTypeID(x: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(n: Ref, kind: isize, out: *mut c_void) -> bool;
    fn CFNumberCreate(a: Ref, kind: isize, value: *const c_void) -> Ref;
    fn CFRelease(x: Ref);
    fn CFRetain(x: Ref) -> Ref;
    fn CFDataCreate(a: Ref, bytes: *const u8, n: isize) -> Ref;
    fn CFDataGetLength(d: Ref) -> isize;
    fn CFDataGetBytePtr(d: Ref) -> *const u8;
    fn CFDictionaryCreate(a: Ref, keys: *const Ref, values: *const Ref, n: isize, k: Ref, v: Ref) -> Ref;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFDictionaryGetValue(d: Ref, key: Ref) -> Ref;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(a: Ref) -> isize;
    fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
    fn CFRunLoopGetCurrent() -> Ref;
    fn CFRunLoopRunInMode(mode: Ref, seconds: f64, after_one: bool) -> i32;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    pub static kCFRunLoopDefaultMode: Ref;
}
const UTF8: u32 = 0x0800_0100;
/// Something of CoreFoundation that is ours to let go of.
pub struct Own(pub Ref);
impl Drop for Own {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: it is ours, once.
            unsafe { CFRelease(self.0) }
        }
    }
}
// SAFETY: what is kept in these is immutable or made for several threads.
unsafe impl Send for Own {}
// SAFETY: as above.
unsafe impl Sync for Own {}
impl Own {
    /// `x` is somebody else's: kept as well.
    ///
    /// # Safety
    /// `x` is an object of CoreFoundation.
    pub unsafe fn keep(x: Ref) -> Own {
        // SAFETY: as the caller says.
        Own(unsafe { CFRetain(x) })
    }
}
pub fn string(s: &str) -> Own {
    let c = CString::new(s.replace('\0', "")).unwrap_or_default();
    // SAFETY: a valid C string.
    Own(unsafe { CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), UTF8) })
}
pub fn number(n: i64) -> Own {
    // SAFETY: 4 = a signed number of 64 bits.
    Own(unsafe { CFNumberCreate(std::ptr::null(), 4, (&raw const n).cast()) })
}
pub fn data(b: &[u8]) -> Own {
    // SAFETY: the pointer comes with its length.
    Own(unsafe { CFDataCreate(std::ptr::null(), b.as_ptr(), b.len() as isize) })
}
/// The bytes of a CFData.
pub fn bytes(x: Ref) -> Vec<u8> {
    if x.is_null() {
        return vec![];
    }
    // SAFETY: the bytes are there as long as the object, and copied here.
    unsafe { std::slice::from_raw_parts(CFDataGetBytePtr(x), CFDataGetLength(x).max(0) as usize).to_vec() }
}
pub fn dictionary(pairs: &[(Ref, Ref)]) -> Own {
    let (k, v): (Vec<Ref>, Vec<Ref>) = pairs.iter().copied().unzip();
    // SAFETY: as many keys as values, all of them objects of CoreFoundation, which the dictionary keeps.
    Own(unsafe {
        CFDictionaryCreate(
            std::ptr::null(),
            k.as_ptr(),
            v.as_ptr(),
            k.len() as isize,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        )
    })
}
/// What a list holds, if it is one; it stays the list's.
pub fn list(x: Ref) -> Vec<Ref> {
    // SAFETY: its type is asked first; indices below the number.
    unsafe {
        if x.is_null() || CFGetTypeID(x) != CFArrayGetTypeID() {
            return vec![];
        }
        (0..CFArrayGetCount(x)).map(|i| CFArrayGetValueAtIndex(x, i)).collect()
    }
}
/// What a dictionary has under a name, if it is one (null otherwise); it stays the dictionary's.
pub fn entry(x: Ref, key: &str) -> Ref {
    let k = string(key);
    // SAFETY: its type is asked first.
    unsafe { if x.is_null() || CFGetTypeID(x) != CFDictionaryGetTypeID() { std::ptr::null() } else { CFDictionaryGetValue(x, k.0) } }
}
/// Text, if it is one.
pub fn text(x: Ref) -> Option<String> {
    if x.is_null() {
        return None;
    }
    let mut b = [0 as c_char; 1024];
    // SAFETY: its type is asked first; the buffer comes with its length.
    unsafe {
        if CFGetTypeID(x) != CFStringGetTypeID() || !CFStringGetCString(x, b.as_mut_ptr(), b.len() as isize, UTF8) {
            return None;
        }
        Some(std::ffi::CStr::from_ptr(b.as_ptr()).to_string_lossy().into_owned())
    }
}
/// A whole number, if it is one.
pub fn whole(x: Ref) -> Option<i64> {
    let mut n = 0i64;
    // SAFETY: its type is asked first.
    (!x.is_null() && unsafe { CFGetTypeID(x) == CFNumberGetTypeID() && CFNumberGetValue(x, 4, (&raw mut n).cast()) }).then_some(n)
}
/// The run loop of this thread.
pub fn run_loop() -> Ref {
    // SAFETY: no arguments.
    unsafe { CFRunLoopGetCurrent() }
}
/// Runs it for a while; false: there is nothing that it could wait for.
pub fn run_for(seconds: f64) -> bool {
    // SAFETY: the mode is the system's; 1 = finished.
    unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, seconds, false) != 1 }
}
