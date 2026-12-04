//! SVT-AV1 (BSD-3-Clause-Clear with the AOM patent licence), compiled from the source that was published: what `shim.c` offers of it. `pn_media` has the safe side.
use std::ffi::c_void;

/// See `shim.c`.
#[repr(C)]
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub preset: i32,
    pub width: i32,
    pub height: i32,
    pub rate_num: i32,
    pub rate_den: i32,
    pub bits: i32,
    pub primaries: i32,
    pub transfer: i32,
    pub matrix: i32,
    pub full: i32,
    pub key_every: i32,
    pub bitrate: i32,
    pub quantizer: i32,
    pub constant: i32,
    pub b_frames: i32,
    pub threads: i32,
    pub display: [u16; 8],
    pub master_max: u32,
    pub master_min: u32,
    pub max_cll: u16,
    pub max_fall: u16,
}
unsafe extern "C" {
    pub fn pn_svt_open(s: *const Settings, why: *mut i32) -> *mut c_void;
    pub fn pn_svt_header(e: *mut c_void, to: *mut u8, room: usize, n: *mut usize) -> i32;
    pub fn pn_svt_send(e: *mut c_void, y: *const u8, u: *const u8, v: *const u8, y_stride: u32, c_stride: u32, pts: i64) -> i32;
    pub fn pn_svt_unit(e: *mut c_void, done: i32, data: *mut *const u8, n: *mut usize, pts: *mut i64, key: *mut i32) -> i32;
    pub fn pn_svt_close(e: *mut c_void);
}
