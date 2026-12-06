//! The VP9 encoder of libvpx (BSD-3-Clause, the WebM project), compiled from the source that was published: what `shim.c` offers of it. `pn_media` has the safe side.
use std::ffi::c_void;

/// See `shim.c`.
#[repr(C)]
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub speed: i32,
    pub width: i32,
    pub height: i32,
    pub rate_num: i32,
    pub rate_den: i32,
    pub bits: i32,
    pub matrix: i32,
    pub full: i32,
    pub key_every: i32,
    pub kilobits: i32,
    pub quantizer: i32,
    pub constant: i32,
    pub b_frames: i32,
    pub threads: i32,
    pub live: i32,
}
unsafe extern "C" {
    pub fn pn_vpx_open(s: *const Settings, why: *mut i32) -> *mut c_void;
    pub fn pn_vpx_send(e: *mut c_void, y: *const u8, u: *const u8, v: *const u8, y_stride: i32, c_stride: i32, pts: i64) -> i32;
    pub fn pn_vpx_live(e: *mut c_void, y: *const u8, u: *const u8, v: *const u8, y_stride: i32, c_stride: i32, pts: i64, lasts: i32, key: i32) -> i32;
    pub fn pn_vpx_unit(e: *mut c_void, data: *mut *const u8, n: *mut usize, pts: *mut i64, key: *mut i32) -> i32;
    pub fn pn_vpx_close(e: *mut c_void);
}
