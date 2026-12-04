//! dav1d (BSD-2-Clause, VideoLAN and the dav1d authors), compiled from the source that was published: what `shim.c` offers of it. `pn_media` has the safe side.
use std::ffi::{c_int, c_void};

/// A picture: planes of `stride[0]` and `stride[1]` bytes a line, samples of one byte up to 8 bits and of two beyond.
#[repr(C)]
#[derive(Clone, Debug)]
pub struct PnPicture {
    pub plane: [*const u8; 3],
    pub stride: [usize; 2],
    pub tag: i64,
    pub width: u32,
    pub height: u32,
    pub bits: u32,
    /// 0: no colours, 1: 4:2:0, 2: 4:2:2, 3: 4:4:4.
    pub layout: u32,
    pub matrix: u32,
    pub full: u32,
    /// 0: not said, 1: left, 2: top left.
    pub siting: u32,
}
unsafe extern "C" {
    pub fn pn_dav1d_open(threads: u32, limit: u32) -> *mut c_void;
    pub safe fn pn_dav1d_delay(threads: u32) -> u32;
    pub fn pn_dav1d_push(d: *mut c_void) -> c_int;
    pub fn pn_dav1d_send(d: *mut c_void, data: *const u8, n: usize, tag: i64) -> c_int;
    pub fn pn_dav1d_get(d: *mut c_void, out: *mut *mut c_void) -> c_int;
    pub fn pn_dav1d_describe(p: *const c_void, o: *mut PnPicture);
    pub fn pn_dav1d_unref(p: *mut c_void);
    pub fn pn_dav1d_close(d: *mut c_void);
}
