//! The binary interface of OpenFX 1.5 (image effects): the structs and names that a plug-in and its host share. Written after the headers of the
//! OpenFX association (`include/ofxCore.h`, `ofxProperty.h`, `ofxImageEffect.h`, `ofxParam.h`, `ofxMemory.h`, `ofxMultiThread.h`,
//! `ofxMessage.h`, `ofxInteract.h`, `ofxDrawSuite.h`, `ofxGPURender.h`, `ofxColour.h` of OFX_Release_1.5.1), BSD-3-Clause, copyright OpenFX and
//! contributors to the OpenFX project (the notice is in tools/third_party.py). Names are those of the headers without their `kOfx`.
#![allow(non_camel_case_types, non_upper_case_globals, dead_code)]
use std::ffi::{c_char, c_double, c_int, c_uint, c_void};

pub type OfxStatus = c_int;
pub type OfxTime = c_double;
pub type Handle = *mut c_void;
pub type PropHandle = *mut c_void;

#[repr(C)]
pub struct OfxHost {
    pub host: PropHandle,
    pub fetch_suite: unsafe extern "C" fn(host: PropHandle, name: *const c_char, version: c_int) -> *const c_void,
}
pub type Entry = unsafe extern "C" fn(action: *const c_char, handle: *const c_void, in_args: PropHandle, out_args: PropHandle) -> OfxStatus;
#[repr(C)]
pub struct OfxPlugin {
    pub plugin_api: *const c_char,
    pub api_version: c_int,
    pub plugin_identifier: *const c_char,
    pub version_major: c_uint,
    pub version_minor: c_uint,
    pub set_host: Option<unsafe extern "C" fn(host: *mut OfxHost)>,
    pub main_entry: Option<Entry>,
}
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct OfxRectD {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct OfxPointD {
    pub x: f64,
    pub y: f64,
}
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct OfxRGBAColourF {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}
#[repr(C)]
pub struct OfxRangeD {
    pub min: f64,
    pub max: f64,
}
#[repr(C)]
pub struct OfxBytes {
    pub data: *const u8,
    pub length: usize,
}

// ------------------------------------------------------------------ status
pub const StatOK: OfxStatus = 0;
pub const StatFailed: OfxStatus = 1;
pub const StatErrFatal: OfxStatus = 2;
pub const StatErrUnknown: OfxStatus = 3;
pub const StatErrMissingHostFeature: OfxStatus = 4;
pub const StatErrUnsupported: OfxStatus = 5;
pub const StatErrExists: OfxStatus = 6;
pub const StatErrFormat: OfxStatus = 7;
pub const StatErrMemory: OfxStatus = 8;
pub const StatErrBadHandle: OfxStatus = 9;
pub const StatErrBadIndex: OfxStatus = 10;
pub const StatErrValue: OfxStatus = 11;
pub const StatReplyYes: OfxStatus = 12;
pub const StatReplyNo: OfxStatus = 13;
pub const StatReplyDefault: OfxStatus = 14;
pub const StatErrImageFormat: OfxStatus = 1000;

// ------------------------------------------------------------------ suites
#[repr(C)]
pub struct PropertySuiteV1 {
    pub set_pointer: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *mut c_void) -> OfxStatus,
    pub set_string: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *const c_char) -> OfxStatus,
    pub set_double: unsafe extern "C" fn(PropHandle, *const c_char, c_int, c_double) -> OfxStatus,
    pub set_int: unsafe extern "C" fn(PropHandle, *const c_char, c_int, c_int) -> OfxStatus,
    pub set_pointer_n: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *const *mut c_void) -> OfxStatus,
    pub set_string_n: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *const *const c_char) -> OfxStatus,
    pub set_double_n: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *const c_double) -> OfxStatus,
    pub set_int_n: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *const c_int) -> OfxStatus,
    pub get_pointer: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *mut *mut c_void) -> OfxStatus,
    pub get_string: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *mut *mut c_char) -> OfxStatus,
    pub get_double: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *mut c_double) -> OfxStatus,
    pub get_int: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *mut c_int) -> OfxStatus,
    pub get_pointer_n: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *mut *mut c_void) -> OfxStatus,
    pub get_string_n: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *mut *mut c_char) -> OfxStatus,
    pub get_double_n: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *mut c_double) -> OfxStatus,
    pub get_int_n: unsafe extern "C" fn(PropHandle, *const c_char, c_int, *mut c_int) -> OfxStatus,
    pub reset: unsafe extern "C" fn(PropHandle, *const c_char) -> OfxStatus,
    pub get_dimension: unsafe extern "C" fn(PropHandle, *const c_char, *mut c_int) -> OfxStatus,
}
#[repr(C)]
pub struct ImageEffectSuiteV1 {
    pub get_property_set: unsafe extern "C" fn(Handle, *mut PropHandle) -> OfxStatus,
    pub get_param_set: unsafe extern "C" fn(Handle, *mut Handle) -> OfxStatus,
    pub clip_define: unsafe extern "C" fn(Handle, *const c_char, *mut PropHandle) -> OfxStatus,
    pub clip_get_handle: unsafe extern "C" fn(Handle, *const c_char, *mut Handle, *mut PropHandle) -> OfxStatus,
    pub clip_get_property_set: unsafe extern "C" fn(Handle, *mut PropHandle) -> OfxStatus,
    pub clip_get_image: unsafe extern "C" fn(Handle, OfxTime, *const OfxRectD, *mut PropHandle) -> OfxStatus,
    pub clip_release_image: unsafe extern "C" fn(PropHandle) -> OfxStatus,
    pub clip_get_region_of_definition: unsafe extern "C" fn(Handle, OfxTime, *mut OfxRectD) -> OfxStatus,
    pub abort: unsafe extern "C" fn(Handle) -> c_int,
    pub image_memory_alloc: unsafe extern "C" fn(Handle, usize, *mut Handle) -> OfxStatus,
    pub image_memory_free: unsafe extern "C" fn(Handle) -> OfxStatus,
    pub image_memory_lock: unsafe extern "C" fn(Handle, *mut *mut c_void) -> OfxStatus,
    pub image_memory_unlock: unsafe extern "C" fn(Handle) -> OfxStatus,
}
#[repr(C)]
pub struct ParameterSuiteV1 {
    pub param_define: unsafe extern "C" fn(Handle, *const c_char, *const c_char, *mut PropHandle) -> OfxStatus,
    pub param_get_handle: unsafe extern "C" fn(Handle, *const c_char, *mut Handle, *mut PropHandle) -> OfxStatus,
    pub param_set_get_property_set: unsafe extern "C" fn(Handle, *mut PropHandle) -> OfxStatus,
    pub param_get_property_set: unsafe extern "C" fn(Handle, *mut PropHandle) -> OfxStatus,
    pub param_get_value: unsafe extern "C" fn(Handle, ...) -> OfxStatus,
    pub param_get_value_at_time: unsafe extern "C" fn(Handle, OfxTime, ...) -> OfxStatus,
    pub param_get_derivative: unsafe extern "C" fn(Handle, OfxTime, ...) -> OfxStatus,
    pub param_get_integral: unsafe extern "C" fn(Handle, OfxTime, OfxTime, ...) -> OfxStatus,
    pub param_set_value: unsafe extern "C" fn(Handle, ...) -> OfxStatus,
    pub param_set_value_at_time: unsafe extern "C" fn(Handle, OfxTime, ...) -> OfxStatus,
    pub param_get_num_keys: unsafe extern "C" fn(Handle, *mut c_uint) -> OfxStatus,
    pub param_get_key_time: unsafe extern "C" fn(Handle, c_uint, *mut OfxTime) -> OfxStatus,
    pub param_get_key_index: unsafe extern "C" fn(Handle, OfxTime, c_int, *mut c_int) -> OfxStatus,
    pub param_delete_key: unsafe extern "C" fn(Handle, OfxTime) -> OfxStatus,
    pub param_delete_all_keys: unsafe extern "C" fn(Handle) -> OfxStatus,
    pub param_copy: unsafe extern "C" fn(Handle, Handle, OfxTime, *const OfxRangeD) -> OfxStatus,
    pub param_edit_begin: unsafe extern "C" fn(Handle, *const c_char) -> OfxStatus,
    pub param_edit_end: unsafe extern "C" fn(Handle) -> OfxStatus,
}
#[repr(C)]
pub struct MemorySuiteV1 {
    pub alloc: unsafe extern "C" fn(Handle, usize, *mut *mut c_void) -> OfxStatus,
    pub free: unsafe extern "C" fn(*mut c_void) -> OfxStatus,
}
pub type ThreadFunction = unsafe extern "C" fn(c_uint, c_uint, *mut c_void);
#[repr(C)]
pub struct MultiThreadSuiteV1 {
    pub multi_thread: unsafe extern "C" fn(ThreadFunction, c_uint, *mut c_void) -> OfxStatus,
    pub num_cpus: unsafe extern "C" fn(*mut c_uint) -> OfxStatus,
    pub index: unsafe extern "C" fn(*mut c_uint) -> OfxStatus,
    pub is_spawned: unsafe extern "C" fn() -> c_int,
    pub mutex_create: unsafe extern "C" fn(*mut Handle, c_int) -> OfxStatus,
    pub mutex_destroy: unsafe extern "C" fn(Handle) -> OfxStatus,
    pub mutex_lock: unsafe extern "C" fn(Handle) -> OfxStatus,
    pub mutex_unlock: unsafe extern "C" fn(Handle) -> OfxStatus,
    pub mutex_try_lock: unsafe extern "C" fn(Handle) -> OfxStatus,
}
#[repr(C)]
pub struct MessageSuiteV2 {
    pub message: unsafe extern "C" fn(Handle, *const c_char, *const c_char, *const c_char, ...) -> OfxStatus,
    pub set_persistent: unsafe extern "C" fn(Handle, *const c_char, *const c_char, *const c_char, ...) -> OfxStatus,
    pub clear_persistent: unsafe extern "C" fn(Handle) -> OfxStatus,
}
#[repr(C)]
pub struct InteractSuiteV1 {
    pub swap_buffers: unsafe extern "C" fn(Handle) -> OfxStatus,
    pub redraw: unsafe extern "C" fn(Handle) -> OfxStatus,
    pub get_property_set: unsafe extern "C" fn(Handle, *mut PropHandle) -> OfxStatus,
}
#[repr(C)]
pub struct DrawSuiteV1 {
    pub get_colour: unsafe extern "C" fn(Handle, c_int, *mut OfxRGBAColourF) -> OfxStatus,
    pub set_colour: unsafe extern "C" fn(Handle, *const OfxRGBAColourF) -> OfxStatus,
    pub set_line_width: unsafe extern "C" fn(Handle, f32) -> OfxStatus,
    pub set_line_stipple: unsafe extern "C" fn(Handle, c_int) -> OfxStatus,
    pub draw: unsafe extern "C" fn(Handle, c_int, *const OfxPointD, c_int) -> OfxStatus,
    pub draw_text: unsafe extern "C" fn(Handle, *const c_char, *const OfxPointD, c_int) -> OfxStatus,
}

// ------------------------------------------------------------------ names
pub const ImageEffectPluginApi: &str = "OfxImageEffectPluginAPI";
pub const PropertySuite: &str = "OfxPropertySuite";
pub const ImageEffectSuite: &str = "OfxImageEffectSuite";
pub const ParameterSuite: &str = "OfxParameterSuite";
pub const MemorySuite: &str = "OfxMemorySuite";
pub const MultiThreadSuite: &str = "OfxMultiThreadSuite";
pub const MessageSuite: &str = "OfxMessageSuite";
pub const InteractSuite: &str = "OfxInteractSuite";
pub const DrawSuite: &str = "OfxDrawSuite";

pub const ActionLoad: &str = "OfxActionLoad";
pub const ActionDescribe: &str = "OfxActionDescribe";
pub const ActionUnload: &str = "OfxActionUnload";
pub const ActionCreateInstance: &str = "OfxActionCreateInstance";
pub const ActionDestroyInstance: &str = "OfxActionDestroyInstance";
pub const ActionInstanceChanged: &str = "OfxActionInstanceChanged";
pub const ActionBeginInstanceChanged: &str = "OfxActionBeginInstanceChanged";
pub const ActionEndInstanceChanged: &str = "OfxActionEndInstanceChanged";
pub const ImageEffectActionDescribeInContext: &str = "OfxImageEffectActionDescribeInContext";
pub const ImageEffectActionGetClipPreferences: &str = "OfxImageEffectActionGetClipPreferences";
pub const ImageEffectActionGetOutputColourspace: &str = "OfxImageEffectActionGetOutputColourspace";
pub const ImageEffectActionIsIdentity: &str = "OfxImageEffectActionIsIdentity";
pub const ImageEffectActionRender: &str = "OfxImageEffectActionRender";
pub const ImageEffectActionBeginSequenceRender: &str = "OfxImageEffectActionBeginSequenceRender";
pub const ImageEffectActionEndSequenceRender: &str = "OfxImageEffectActionEndSequenceRender";
pub const ImageEffectActionGetRegionOfDefinition: &str = "OfxImageEffectActionGetRegionOfDefinition";
pub const InteractActionDraw: &str = "OfxInteractActionDraw";
pub const InteractActionPenMotion: &str = "OfxInteractActionPenMotion";
pub const InteractActionPenDown: &str = "OfxInteractActionPenDown";
pub const InteractActionPenUp: &str = "OfxInteractActionPenUp";

pub const ContextFilter: &str = "OfxImageEffectContextFilter";
pub const ContextGeneral: &str = "OfxImageEffectContextGeneral";
pub const ContextGenerator: &str = "OfxImageEffectContextGenerator";
pub const ContextTransition: &str = "OfxImageEffectContextTransition";
pub const OutputClip: &str = "Output";
pub const SourceClip: &str = "Source";
pub const SourceFromClip: &str = "SourceFrom";
pub const SourceToClip: &str = "SourceTo";
/// The parameter of every transition that says how far it is: the host's.
pub const TransitionParam: &str = "Transition";

pub const BitDepthFloat: &str = "OfxBitDepthFloat";
pub const BitDepthHalf: &str = "OfxBitDepthHalf";
pub const BitDepthShort: &str = "OfxBitDepthShort";
pub const BitDepthByte: &str = "OfxBitDepthByte";
pub const ComponentRGBA: &str = "OfxImageComponentRGBA";
pub const PreMultiplied: &str = "OfxImageAlphaPremultiplied";
pub const FieldNone: &str = "OfxFieldNone";

pub const ParamTypeInteger: &str = "OfxParamTypeInteger";
pub const ParamTypeDouble: &str = "OfxParamTypeDouble";
pub const ParamTypeBoolean: &str = "OfxParamTypeBoolean";
pub const ParamTypeChoice: &str = "OfxParamTypeChoice";
pub const ParamTypeStrChoice: &str = "OfxParamTypeStrChoice";
pub const ParamTypeRGBA: &str = "OfxParamTypeRGBA";
pub const ParamTypeRGB: &str = "OfxParamTypeRGB";
pub const ParamTypeDouble2D: &str = "OfxParamTypeDouble2D";
pub const ParamTypeInteger2D: &str = "OfxParamTypeInteger2D";
pub const ParamTypeDouble3D: &str = "OfxParamTypeDouble3D";
pub const ParamTypeInteger3D: &str = "OfxParamTypeInteger3D";
pub const ParamTypeString: &str = "OfxParamTypeString";
pub const ParamTypeCustom: &str = "OfxParamTypeCustom";
pub const ParamTypeBytes: &str = "OfxParamTypeBytes";
pub const ParamTypeGroup: &str = "OfxParamTypeGroup";
pub const ParamTypePage: &str = "OfxParamTypePage";
pub const ParamTypePushButton: &str = "OfxParamTypePushButton";

/// Colour management (ofxColour.h).
pub const ColourManagementNone: &str = "OfxImageEffectColourManagementNone";
pub const ColourManagementBasic: &str = "OfxImageEffectColourManagementBasic";
pub const ColourManagementCore: &str = "OfxImageEffectColourManagementCore";
pub const ColourManagementFull: &str = "OfxImageEffectColourManagementFull";
pub const ColourManagementOCIO: &str = "OfxImageEffectColourManagementOCIO";
pub const ConfigIdentifier: &str = "ofx-native-v1.5_aces-v1.3_ocio-v2.3";

/// Draw suite primitives (ofxDrawSuite.h, `OfxDrawPrimitive`).
pub const DrawLines: c_int = 0;
pub const DrawLineStrip: c_int = 1;
pub const DrawLineLoop: c_int = 2;
pub const DrawRectangle: c_int = 3;
pub const DrawPolygon: c_int = 4;
pub const DrawEllipse: c_int = 5;
