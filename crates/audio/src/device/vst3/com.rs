//! The interfaces of VST 3 as the SDK declares them: `pluginterfaces` of the VST 3 SDK 3.8.1 (MIT, Steinberg Media Technologies GmbH;
//! the notice is in tools/third_party.py). Interface ids from their DECLARE_CLASS_IID lines, byte order of INLINE_UID where COM_COMPATIBLE
//! is 0 (macOS, base/funknown.h); results of base/funknown.h; the layouts of the structures are those that clang gives the headers on this
//! Mac (measured, and asserted below). Methods are in the order of their declarations: interfaces have no destructors in their tables.
use std::ffi::c_void;

pub type Tuid = [u8; 16];
pub type Res = i32;
pub const OK: Res = 0;
pub const FALSE: Res = 1;
pub const NO_INTERFACE: Res = -1;
pub const INVALID: Res = 2;

const fn uid(a: u32, b: u32, c: u32, d: u32) -> Tuid {
    let (a, b, c, d) = (a.to_be_bytes(), b.to_be_bytes(), c.to_be_bytes(), d.to_be_bytes());
    [a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3], c[0], c[1], c[2], c[3], d[0], d[1], d[2], d[3]]
}
pub const FUNKNOWN: Tuid = uid(0x00000000, 0x00000000, 0xC0000000, 0x00000046);
pub const PLUGIN_FACTORY2: Tuid = uid(0x0007B650, 0xF24B4C0B, 0xA464EDB9, 0xF00B2ABB);
pub const PLUGIN_FACTORY3: Tuid = uid(0x4555A2AB, 0xC1234E57, 0x9B122910, 0x36878931);
pub const COMPONENT: Tuid = uid(0xE831FF31, 0xF2D54301, 0x928EBBEE, 0x25697802);
pub const AUDIO_PROCESSOR: Tuid = uid(0x42043F99, 0xB7DA453C, 0xA569E79D, 0x9AAEC33D);
pub const EDIT_CONTROLLER: Tuid = uid(0xDCD7BBE3, 0x7742448D, 0xA874AACC, 0x979C759E);
pub const CONNECTION_POINT: Tuid = uid(0x70A4156F, 0x6E6E4026, 0x989148BF, 0xAA60D8D1);
pub const UNIT_INFO: Tuid = uid(0x3D4BD6B5, 0x913A4FD2, 0xA886E768, 0xA5EB92C1);
pub const PLUG_FRAME: Tuid = uid(0x367FAF01, 0xAFA94693, 0x8D4DA2A0, 0xED0882A3);
pub const BSTREAM: Tuid = uid(0xC3BF6EA2, 0x30994752, 0x9B6BF990, 0x1EE33E9B);
pub const COMPONENT_HANDLER: Tuid = uid(0x93A0BEA3, 0x0BD045DB, 0x8E890B0C, 0xC1E46AC6);
pub const HOST_APPLICATION: Tuid = uid(0x58E595CC, 0xDB2D4969, 0x8B6AAF8C, 0x36A664E5);
pub const MESSAGE: Tuid = uid(0x936F033B, 0xC6C047DB, 0xBB0882F8, 0x13C1E613);
pub const ATTRIBUTE_LIST: Tuid = uid(0x1E5F0AEB, 0xCC7F4533, 0xA2544011, 0x38AD5EE4);
pub const PARAMETER_CHANGES: Tuid = uid(0xA4779663, 0x0BB64A56, 0xB44384A8, 0x466FEB9D);
pub const PARAM_VALUE_QUEUE: Tuid = uid(0x01263A18, 0xED074F6F, 0x98C9D356, 0x4686F9BA);
pub const EVENT_LIST: Tuid = uid(0x3A2C4214, 0x346349FE, 0xB2C4F397, 0xB9695A44);

/// Every interface begins with these.
#[repr(C)]
pub struct Unknown {
    pub query: unsafe extern "C" fn(*mut c_void, *const Tuid, *mut *mut c_void) -> Res,
    pub add_ref: unsafe extern "C" fn(*mut c_void) -> u32,
    pub release: unsafe extern "C" fn(*mut c_void) -> u32,
}
#[repr(C)]
pub struct PluginBase {
    pub u: Unknown,
    pub initialize: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
    pub terminate: unsafe extern "C" fn(*mut c_void) -> Res,
}
#[repr(C)]
pub struct Factory {
    pub u: Unknown,
    pub factory_info: unsafe extern "C" fn(*mut c_void, *mut FactoryInfo) -> Res,
    pub count: unsafe extern "C" fn(*mut c_void) -> i32,
    pub class_info: unsafe extern "C" fn(*mut c_void, i32, *mut ClassInfo) -> Res,
    pub create: unsafe extern "C" fn(*mut c_void, *const Tuid, *const Tuid, *mut *mut c_void) -> Res,
}
#[repr(C)]
pub struct Factory2 {
    pub f: Factory,
    pub class_info2: unsafe extern "C" fn(*mut c_void, i32, *mut ClassInfo2) -> Res,
}
#[repr(C)]
pub struct Factory3 {
    pub f: Factory2,
    pub class_info_unicode: unsafe extern "C" fn(*mut c_void, i32, *mut c_void) -> Res,
    pub set_host_context: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
}
#[repr(C)]
pub struct Component {
    pub b: PluginBase,
    pub controller_class: unsafe extern "C" fn(*mut c_void, *mut Tuid) -> Res,
    pub set_io_mode: unsafe extern "C" fn(*mut c_void, i32) -> Res,
    pub bus_count: unsafe extern "C" fn(*mut c_void, i32, i32) -> i32,
    pub bus_info: unsafe extern "C" fn(*mut c_void, i32, i32, i32, *mut BusInfo) -> Res,
    pub routing_info: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> Res,
    pub activate_bus: unsafe extern "C" fn(*mut c_void, i32, i32, i32, u8) -> Res,
    pub set_active: unsafe extern "C" fn(*mut c_void, u8) -> Res,
    pub set_state: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
    pub get_state: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
}
#[repr(C)]
pub struct AudioProcessor {
    pub u: Unknown,
    pub set_arrangements: unsafe extern "C" fn(*mut c_void, *mut u64, i32, *mut u64, i32) -> Res,
    pub arrangement: unsafe extern "C" fn(*mut c_void, i32, i32, *mut u64) -> Res,
    pub can_sample_size: unsafe extern "C" fn(*mut c_void, i32) -> Res,
    pub latency: unsafe extern "C" fn(*mut c_void) -> u32,
    pub setup: unsafe extern "C" fn(*mut c_void, *mut ProcessSetup) -> Res,
    pub set_processing: unsafe extern "C" fn(*mut c_void, u8) -> Res,
    pub process: unsafe extern "C" fn(*mut c_void, *mut ProcessData) -> Res,
    pub tail: unsafe extern "C" fn(*mut c_void) -> u32,
}
#[repr(C)]
pub struct EditController {
    pub b: PluginBase,
    pub set_component_state: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
    pub set_state: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
    pub get_state: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
    pub param_count: unsafe extern "C" fn(*mut c_void) -> i32,
    pub param_info: unsafe extern "C" fn(*mut c_void, i32, *mut ParameterInfo) -> Res,
    pub string_by_value: unsafe extern "C" fn(*mut c_void, u32, f64, *mut [u16; 128]) -> Res,
    pub value_by_string: unsafe extern "C" fn(*mut c_void, u32, *const u16, *mut f64) -> Res,
    pub to_plain: unsafe extern "C" fn(*mut c_void, u32, f64) -> f64,
    pub to_normalized: unsafe extern "C" fn(*mut c_void, u32, f64) -> f64,
    pub get_normalized: unsafe extern "C" fn(*mut c_void, u32) -> f64,
    pub set_normalized: unsafe extern "C" fn(*mut c_void, u32, f64) -> Res,
    pub set_handler: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
    pub create_view: unsafe extern "C" fn(*mut c_void, *const u8) -> *mut c_void,
}
#[repr(C)]
pub struct ConnectionPoint {
    pub u: Unknown,
    pub connect: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
    pub disconnect: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
    pub notify: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
}
#[repr(C)]
pub struct UnitInfoVt {
    pub u: Unknown,
    pub unit_count: unsafe extern "C" fn(*mut c_void) -> i32,
    pub unit_info: unsafe extern "C" fn(*mut c_void, i32, *mut UnitInfo) -> Res,
    pub list_count: unsafe extern "C" fn(*mut c_void) -> i32,
    pub list_info: unsafe extern "C" fn(*mut c_void, i32, *mut ProgramListInfo) -> Res,
    pub program_name: unsafe extern "C" fn(*mut c_void, i32, i32, *mut [u16; 128]) -> Res,
}
#[repr(C)]
pub struct PlugView {
    pub u: Unknown,
    pub supported: unsafe extern "C" fn(*mut c_void, *const u8) -> Res,
    pub attached: unsafe extern "C" fn(*mut c_void, *mut c_void, *const u8) -> Res,
    pub removed: unsafe extern "C" fn(*mut c_void) -> Res,
    pub on_wheel: unsafe extern "C" fn(*mut c_void, f32) -> Res,
    pub key_down: unsafe extern "C" fn(*mut c_void, u16, i16, i16) -> Res,
    pub key_up: unsafe extern "C" fn(*mut c_void, u16, i16, i16) -> Res,
    pub get_size: unsafe extern "C" fn(*mut c_void, *mut ViewRect) -> Res,
    pub on_size: unsafe extern "C" fn(*mut c_void, *mut ViewRect) -> Res,
    pub on_focus: unsafe extern "C" fn(*mut c_void, u8) -> Res,
    pub set_frame: unsafe extern "C" fn(*mut c_void, *mut c_void) -> Res,
    pub can_resize: unsafe extern "C" fn(*mut c_void) -> Res,
    pub check_size: unsafe extern "C" fn(*mut c_void, *mut ViewRect) -> Res,
}

// ------------------------------------------------------------------ tables the host implements
#[repr(C)]
pub struct StreamVt {
    pub u: Unknown,
    pub read: unsafe extern "C" fn(*mut c_void, *mut c_void, i32, *mut i32) -> Res,
    pub write: unsafe extern "C" fn(*mut c_void, *mut c_void, i32, *mut i32) -> Res,
    pub seek: unsafe extern "C" fn(*mut c_void, i64, i32, *mut i64) -> Res,
    pub tell: unsafe extern "C" fn(*mut c_void, *mut i64) -> Res,
}
#[repr(C)]
pub struct HandlerVt {
    pub u: Unknown,
    pub begin: unsafe extern "C" fn(*mut c_void, u32) -> Res,
    pub perform: unsafe extern "C" fn(*mut c_void, u32, f64) -> Res,
    pub end: unsafe extern "C" fn(*mut c_void, u32) -> Res,
    pub restart: unsafe extern "C" fn(*mut c_void, i32) -> Res,
}
#[repr(C)]
pub struct HostVt {
    pub u: Unknown,
    pub name: unsafe extern "C" fn(*mut c_void, *mut [u16; 128]) -> Res,
    pub create: unsafe extern "C" fn(*mut c_void, *const Tuid, *const Tuid, *mut *mut c_void) -> Res,
}
#[repr(C)]
pub struct MessageVt {
    pub u: Unknown,
    pub id: unsafe extern "C" fn(*mut c_void) -> *const u8,
    pub set_id: unsafe extern "C" fn(*mut c_void, *const u8),
    pub attributes: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
}
#[repr(C)]
pub struct AttributesVt {
    pub u: Unknown,
    pub set_int: unsafe extern "C" fn(*mut c_void, *const u8, i64) -> Res,
    pub get_int: unsafe extern "C" fn(*mut c_void, *const u8, *mut i64) -> Res,
    pub set_float: unsafe extern "C" fn(*mut c_void, *const u8, f64) -> Res,
    pub get_float: unsafe extern "C" fn(*mut c_void, *const u8, *mut f64) -> Res,
    pub set_string: unsafe extern "C" fn(*mut c_void, *const u8, *const u16) -> Res,
    pub get_string: unsafe extern "C" fn(*mut c_void, *const u8, *mut u16, u32) -> Res,
    pub set_binary: unsafe extern "C" fn(*mut c_void, *const u8, *const c_void, u32) -> Res,
    pub get_binary: unsafe extern "C" fn(*mut c_void, *const u8, *mut *const c_void, *mut u32) -> Res,
}
#[repr(C)]
pub struct ChangesVt {
    pub u: Unknown,
    pub count: unsafe extern "C" fn(*mut c_void) -> i32,
    pub data: unsafe extern "C" fn(*mut c_void, i32) -> *mut c_void,
    pub add: unsafe extern "C" fn(*mut c_void, *const u32, *mut i32) -> *mut c_void,
}
#[repr(C)]
pub struct QueueVt {
    pub u: Unknown,
    pub id: unsafe extern "C" fn(*mut c_void) -> u32,
    pub count: unsafe extern "C" fn(*mut c_void) -> i32,
    pub point: unsafe extern "C" fn(*mut c_void, i32, *mut i32, *mut f64) -> Res,
    pub add: unsafe extern "C" fn(*mut c_void, i32, f64, *mut i32) -> Res,
}
#[repr(C)]
pub struct EventsVt {
    pub u: Unknown,
    pub count: unsafe extern "C" fn(*mut c_void) -> i32,
    pub get: unsafe extern "C" fn(*mut c_void, i32, *mut Event) -> Res,
    pub add: unsafe extern "C" fn(*mut c_void, *mut Event) -> Res,
}
#[repr(C)]
pub struct FrameVt {
    pub u: Unknown,
    pub resize: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut ViewRect) -> Res,
}

// ------------------------------------------------------------------ structures
#[repr(C)]
pub struct FactoryInfo {
    pub vendor: [u8; 64],
    pub url: [u8; 256],
    pub email: [u8; 128],
    pub flags: i32,
}
#[repr(C)]
pub struct ClassInfo {
    pub cid: Tuid,
    pub cardinality: i32,
    pub category: [u8; 32],
    pub name: [u8; 64],
}
#[repr(C)]
pub struct ClassInfo2 {
    pub cid: Tuid,
    pub cardinality: i32,
    pub category: [u8; 32],
    pub name: [u8; 64],
    pub flags: u32,
    pub sub: [u8; 128],
    pub vendor: [u8; 64],
    pub version: [u8; 64],
    pub sdk: [u8; 64],
}
#[repr(C)]
pub struct BusInfo {
    pub media: i32,
    pub direction: i32,
    pub channels: i32,
    pub name: [u16; 128],
    pub kind: i32,
    pub flags: u32,
}
#[repr(C)]
pub struct ParameterInfo {
    pub id: u32,
    pub title: [u16; 128],
    pub short: [u16; 128],
    pub units: [u16; 128],
    pub steps: i32,
    pub default: f64,
    pub unit: i32,
    pub flags: i32,
}
pub const CAN_AUTOMATE: i32 = 1;
pub const READ_ONLY: i32 = 1 << 1;
pub const IS_LIST: i32 = 1 << 3;
pub const HIDDEN: i32 = 1 << 4;
pub const PROGRAM_CHANGE: i32 = 1 << 15;
pub const BYPASS: i32 = 1 << 16;
#[repr(C)]
pub struct ProcessSetup {
    pub mode: i32,
    pub sample_size: i32,
    pub max_block: i32,
    pub rate: f64,
}
#[repr(C)]
pub struct AudioBusBuffers {
    pub channels: i32,
    pub silence: u64,
    pub buffers: *mut *mut f32,
}
#[repr(C)]
pub struct ProcessData {
    pub mode: i32,
    pub sample_size: i32,
    pub frames: i32,
    pub inputs_n: i32,
    pub outputs_n: i32,
    pub inputs: *mut AudioBusBuffers,
    pub outputs: *mut AudioBusBuffers,
    pub changes_in: *mut c_void,
    pub changes_out: *mut c_void,
    pub events_in: *mut c_void,
    pub events_out: *mut c_void,
    pub context: *mut ProcessContext,
}
#[repr(C)]
#[derive(Default)]
pub struct ProcessContext {
    pub state: u32,
    pub rate: f64,
    pub project_samples: i64,
    pub system_time: i64,
    pub continuous_samples: i64,
    pub project_music: f64,
    pub bar_music: f64,
    pub cycle_start: f64,
    pub cycle_end: f64,
    pub tempo: f64,
    pub sig_num: i32,
    pub sig_den: i32,
    pub chord: [u8; 4],
    pub smpte_subframes: i32,
    pub frame_rate: [u32; 2],
    pub to_next_clock: i32,
}
pub const PLAYING: u32 = 1 << 1;
pub const TEMPO_VALID: u32 = 1 << 10;
pub const TIME_SIG_VALID: u32 = 1 << 13;
pub const CONT_TIME_VALID: u32 = 1 << 17;
pub const PROJECT_MUSIC_VALID: u32 = 1 << 9;
/// `Event` with its union as the bytes of a note on (the largest member is 24 bytes, aligned to 8).
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct Event {
    pub bus: i32,
    pub offset: i32,
    pub ppq: f64,
    pub flags: u16,
    pub kind: u16,
    /// (of eight bytes, so that it begins at 24 as the union does)
    pub body: [u64; 3],
}
pub const NOTE_ON: u16 = 0;
pub const NOTE_OFF: u16 = 1;
#[repr(C)]
pub struct ProgramListInfo {
    pub id: i32,
    pub name: [u16; 128],
    pub count: i32,
}
#[repr(C)]
pub struct UnitInfo {
    pub id: i32,
    pub parent: i32,
    pub name: [u16; 128],
    pub program_list: i32,
}
#[repr(C)]
#[derive(Copy, Clone, Default, Debug, PartialEq)]
pub struct ViewRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
pub const AUDIO: i32 = 0;
pub const EVENTS: i32 = 1;
pub const INPUT: i32 = 0;
/// Kind of a bus that is a side chain.
pub const AUX: i32 = 1;
pub const OUTPUT: i32 = 1;
pub const STEREO: u64 = 0x3;
pub const MONO: u64 = 1 << 19;
pub const LATENCY_CHANGED: i32 = 1 << 3;
pub const VALUES_CHANGED: i32 = 1 << 2;
pub const REALTIME: i32 = 0;
pub const SAMPLE32: i32 = 0;

/// A string of the SDK's fixed buffers.
pub fn text8(b: &[u8]) -> String {
    let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..n]).trim().to_string()
}
pub fn text16(b: &[u16]) -> String {
    let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n]).trim().to_string()
}
/// Class ids as they are written in effect ids: the sixteen bytes in order, as hexadecimal.
pub fn hex(t: &Tuid) -> String {
    t.iter().map(|b| format!("{b:02X}")).collect()
}
pub fn unhex(s: &str) -> Option<Tuid> {
    let b = s.as_bytes();
    if b.len() != 32 {
        return None;
    }
    let mut t = [0u8; 16];
    for (i, v) in t.iter_mut().enumerate() {
        *v = u8::from_str_radix(std::str::from_utf8(&b[2 * i..2 * i + 2]).ok()?, 16).ok()?;
    }
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of, size_of};
    /// What clang made of the headers (target/scratch/vst3/tools/layout.cpp, SDK 3.8.1, arm64).
    #[test]
    fn layouts_are_those_of_the_headers() {
        assert_eq!((size_of::<FactoryInfo>(), offset_of!(FactoryInfo, flags)), (452, 448));
        assert_eq!((size_of::<ClassInfo>(), offset_of!(ClassInfo, name)), (116, 52));
        assert_eq!(
            (
                size_of::<ClassInfo2>(),
                offset_of!(ClassInfo2, flags),
                offset_of!(ClassInfo2, sub),
                offset_of!(ClassInfo2, vendor),
                offset_of!(ClassInfo2, sdk)
            ),
            (440, 116, 120, 248, 376)
        );
        assert_eq!((size_of::<BusInfo>(), offset_of!(BusInfo, name), offset_of!(BusInfo, kind)), (276, 12, 268));
        assert_eq!(
            (
                size_of::<ParameterInfo>(),
                offset_of!(ParameterInfo, steps),
                offset_of!(ParameterInfo, default),
                offset_of!(ParameterInfo, flags)
            ),
            (792, 772, 776, 788)
        );
        assert_eq!((size_of::<ProcessSetup>(), offset_of!(ProcessSetup, rate)), (24, 16));
        assert_eq!((size_of::<AudioBusBuffers>(), offset_of!(AudioBusBuffers, buffers)), (24, 16));
        assert_eq!(
            (
                size_of::<ProcessData>(),
                offset_of!(ProcessData, inputs),
                offset_of!(ProcessData, events_in),
                offset_of!(ProcessData, context)
            ),
            (80, 24, 56, 72)
        );
        assert_eq!(
            (
                size_of::<ProcessContext>(),
                offset_of!(ProcessContext, tempo),
                offset_of!(ProcessContext, chord),
                offset_of!(ProcessContext, frame_rate),
                offset_of!(ProcessContext, to_next_clock)
            ),
            (112, 72, 88, 96, 104)
        );
        assert_eq!(
            (size_of::<Event>(), align_of::<Event>(), offset_of!(Event, ppq), offset_of!(Event, kind), offset_of!(Event, body)),
            (48, 8, 8, 18, 24)
        );
        assert_eq!(
            (size_of::<ProgramListInfo>(), size_of::<UnitInfo>(), offset_of!(UnitInfo, program_list), size_of::<ViewRect>()),
            (264, 268, 264, 16)
        );
    }
    #[test]
    fn ids_are_written_as_the_sdk_writes_them() {
        assert_eq!(hex(&COMPONENT), "E831FF31F2D54301928EBBEE25697802");
        assert_eq!(unhex(&hex(&PARAM_VALUE_QUEUE)), Some(PARAM_VALUE_QUEUE));
        assert!(unhex("E831FF31F2D54301928EBBEE2569780").is_none() && unhex("X831FF31F2D54301928EBBEE25697802").is_none());
    }
}
