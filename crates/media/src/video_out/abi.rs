//! The binary interface of `include/pounce_video_out.h`, field by field.
use std::ffi::{c_char, c_void};

pub const VERSION: u32 = 1;
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub rate_num: u32,
    pub rate_den: u32,
    pub fields: u32,
}
#[repr(C)]
pub struct Device {
    pub id: *const c_char,
    pub name: *const c_char,
    pub modes: *const Mode,
    pub mode_count: u32,
    pub channels: u32,
    pub hdr: u32,
}
#[repr(C)]
pub struct Frame {
    pub size: u32,
    pub row_bytes: u32,
    pub number: u64,
    pub pixels: *const u8,
    pub sound: *const i32,
    pub sound_frames: u32,
    pub sound_channels: u32,
    pub primaries: u32,
    pub transfer: u32,
    pub matrix: u32,
    pub full_range: u32,
    pub mastering: [f32; 8],
    pub max_luminance: f32,
    pub min_luminance: f32,
    pub max_cll: f32,
    pub max_fall: f32,
    pub timecode: [i32; 4],
    pub drop_frame: u32,
}
#[repr(C)]
pub struct Plugin {
    pub version: u32,
    pub devices: Option<unsafe extern "C" fn(*mut *const Device) -> u32>,
    pub open: Option<unsafe extern "C" fn(*const c_char, *const Mode, u32, *mut c_char, usize) -> *mut c_void>,
    pub write: Option<unsafe extern "C" fn(*mut c_void, *const Frame, *mut c_char, usize) -> i32>,
    pub close: Option<unsafe extern "C" fn(*mut c_void)>,
}
pub type Entry = unsafe extern "C" fn(u32) -> *const Plugin;
const _: () = assert!(size_of::<Device>() == 40 && size_of::<Frame>() == 128 && size_of::<Plugin>() == 40);
