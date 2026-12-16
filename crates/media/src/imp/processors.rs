//! RAW processors of the system (VideoToolbox: VTRAWProcessingSession.h, VTRAWProcessingProperties.h, VTUtilities.h; macOS 15). The decoder of a camera's RAW
//! gives what the sensor saw; a processor makes pictures of it, by settings of its own. A media extension of the camera's maker brings one, installed with the
//! maker's application; the system may have one of its own. Pounce develops ProRes RAW itself unless the processor is chosen (`RawProcessor::System`).
use super::cf::*;
use super::{decoders, format, vt};
use crate::*;
use block2::RcBlock;
use objc2_core_foundation::*;
use objc2_core_media::CMFormatDescription;
use objc2_core_video::*;
use objc2_video_toolbox::*;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::Arc;

/// Who makes pictures of the RAW of a format on this Mac.
#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    /// A media extension: its name, the application that brought it, its identifier.
    Extension(String),
    /// One is installed and switched off.
    Off,
    /// The system's own.
    System,
    Nobody,
}
impl Who {
    /// extension, off, system or none.
    pub fn by(&self) -> &'static str {
        match self {
            Who::Extension(_) => "extension",
            Who::Off => "off",
            Who::System => "system",
            Who::Nobody => "none",
        }
    }
}
/// Who processes the RAW of what a format description describes.
pub fn who(fd: &CMFormatDescription) -> Who {
    vt::register_professional();
    let mut p: *const CFDictionary = std::ptr::null();
    // SAFETY: valid format description and out pointer; a dictionary that comes is +1.
    let r = unsafe { VTCopyRAWProcessorExtensionProperties(fd, NonNull::from(&mut p)) };
    if let Some(d) = own(p as *mut CFDictionary).filter(|_| r == 0) {
        return Who::Extension(decoders::extension_words(&d));
    }
    if r == decoders::SWITCHED_OFF {
        return Who::Off;
    }
    // (one that is no extension: whether the system has one is known by opening it)
    if session(fd, None).is_ok() { Who::System } else { Who::Nobody }
}
/// The same by the codec type alone, as the system finds its processors; asked once a process, as extensions are registered once.
pub fn who_of(code: u32) -> Who {
    static KNOWN: Mutex<Option<HashMap<u32, Who>>> = Mutex::new(None);
    if let Some(w) = KNOWN.lock().get_or_insert_default().get(&code) {
        return w.clone();
    }
    let w = format::describe(code, 1920, 1080, &[], false).map_or(Who::Nobody, |fd| who(&fd));
    KNOWN.lock().get_or_insert_default().insert(code, w.clone());
    w
}
/// Formats whose decoders give what the sensor saw: those of the decoders that are asked for, which give a mosaic.
pub fn list() -> Vec<ProcessorInfo> {
    decoders::CODECS
        .iter()
        .filter(|c| c.2 == b"bp16")
        .map(|&(name, code, _, _)| {
            let w = who_of(pn_gpu::fourcc(code));
            let note = match &w {
                Who::Off => decoders::OFF.to_string(),
                Who::Nobody => format!("no RAW processor: {}", WHERE_FROM),
                _ => String::new(),
            };
            ProcessorInfo {
                format: name,
                fourcc: pn_gpu::fourcc_str(pn_gpu::fourcc(code)),
                by: w.by(),
                extension: if let Who::Extension(e) = &w { e.clone() } else { String::new() },
                pounce: name == "ProRes RAW",
                note,
            }
        })
        .collect()
}
/// Where a processor comes from.
pub const WHERE_FROM: &str = "the media extension of the camera's maker brings one, installed with the maker's application";

// ------------------------------------------------------------------ the session
fn session(fd: &CMFormatDescription, format: Option<u32>) -> std::result::Result<CFRetained<VTRAWProcessingSession>, i32> {
    vt::register_professional();
    let attrs = format.map(|f| pn_gpu::pixel_attributes(f, None));
    let mut out: *mut VTRAWProcessingSession = std::ptr::null_mut();
    // SAFETY: valid format description, attributes and out pointer; the session that comes is +1.
    let r = unsafe { VTRAWProcessingSession::create(None, fd, attrs.as_deref().map(|a| a.as_opaque()), None, NonNull::from(&mut out)) };
    match own(out) {
        Some(s) if r == 0 => Ok(s),
        _ => Err(if r == 0 { -12907 } else { r }),
    }
}
/// A RAW processor of the system for one format description: what the decoder gave in, pictures of RGB out.
pub struct Processor {
    s: CFRetained<VTRAWProcessingSession>,
    pub who: Who,
    /// One frame at a time: the system says nothing of sessions that are used on several threads at once.
    one: Mutex<()>,
}
// SAFETY: the session is a CF object whose calls are made one at a time (`one`); its retain count is atomic.
unsafe impl Send for Processor {}
unsafe impl Sync for Processor {}
impl Processor {
    /// `format`: the pixel format of the pictures it makes.
    pub fn open(fd: &CMFormatDescription, format: u32) -> Result<Processor> {
        let who = who(fd);
        let s = session(fd, Some(format)).map_err(|r| AnyError::from(vt::Status(r)).context(refusal(&who)))?;
        Ok(Processor { s, who, one: Mutex::new(()) })
    }
    /// What can be set, as the processor says.
    pub fn parameters(&self) -> Result<Vec<Parameter>> {
        let _g = self.one.lock();
        let mut a: *const CFArray = std::ptr::null();
        // SAFETY: valid session and out pointer; the array that comes is +1.
        let r = unsafe { self.s.copy_processing_parameters(NonNull::from(&mut a)) };
        check(r, "the RAW processor does not say what can be set")?;
        Ok(own(a as *mut CFArray).map(|a| parameters(&a)).unwrap_or_default())
    }
    /// Sets parameters by their keys; all or none, and only what the processor says it has, in its ranges.
    pub fn set(&self, values: &[(String, f64)]) -> Result<()> {
        let all = self.parameters()?;
        checked(&all, values)?;
        let keys: Vec<CFRetained<CFString>> = values.iter().map(|v| cfstr(&v.0)).collect();
        let nums: Vec<CFRetained<CFType>> = values
            .iter()
            .map(|(k, v)| match find(&all, k).map(|p| p.kind) {
                Some("boolean") => CFRetained::from(cfbool(*v != 0.0)),
                Some("float") => cfnumf(*v).into(),
                _ => cfnum(v.round() as i64).into(),
            })
            .collect();
        let items: Vec<(&CFString, &CFType)> = keys.iter().zip(&nums).map(|(k, v)| (&**k, &**v)).collect();
        let d = dict(&items);
        let _g = self.one.lock();
        // SAFETY: valid session and dictionary of the keys and kinds that the processor said.
        check(unsafe { self.s.set_processing_parameters(untyped(&d)) }, "the RAW processor does not take these settings")
    }
    /// The colours of what it makes, as H.273 code points (primaries, transfer, matrix); None where it does not say them.
    pub fn colors(&self) -> Option<[u16; 3]> {
        // SAFETY: a constant key exported by VideoToolbox.
        let v = vt_get(self.s.as_ref(), unsafe { kVTRAWProcessingPropertyKey_OutputColorAttachments }?)?;
        let d = v.downcast::<CFDictionary>().ok()?;
        let d = typed(&d);
        // SAFETY: constant keys exported by CoreVideo.
        let (p, t, m) = unsafe { (kCVImageBufferColorPrimariesKey, kCVImageBufferTransferFunctionKey, kCVImageBufferYCbCrMatrixKey) };
        let code = |k: &CFString, f: extern "C-unwind" fn(Option<&CFString>) -> i32| d.get(k).and_then(|v| v.downcast::<CFString>().ok()).map(|s| f(Some(&s)) as u16);
        Some([code(p, CVColorPrimariesGetIntegerCodePointForString)?, code(t, CVTransferFunctionGetIntegerCodePointForString)?, code(m, CVYCbCrMatrixGetIntegerCodePointForString).unwrap_or(0)])
    }
    /// One picture: what the decoder gave, made into what this processor makes of it.
    pub fn process(&self, pb: &PixelBuffer) -> Result<PixelBuffer> {
        type Got = Arc<Mutex<Option<(i32, Option<CFRetained<CVPixelBuffer>>)>>>;
        let got: Got = Arc::default();
        let into = got.clone();
        let done = RcBlock::new(move |status: i32, out: *mut CVPixelBuffer| {
            // SAFETY: a buffer the processor finished, valid for the call; our own reference is taken.
            let out = NonNull::new(out).map(|p| unsafe { CFRetained::retain(p) });
            *into.lock() = Some((status, out));
        });
        let _g = self.one.lock();
        // SAFETY: valid session and buffer; the block is copied by the processor and called once.
        let r = unsafe { self.s.process_frame(pb.cf(), None, RcBlock::as_ptr(&done)) };
        check(r, "the RAW processor does not take the picture")?;
        // SAFETY: valid session; every picture given is processed before it returns.
        check(unsafe { self.s.complete_frames() }, "the RAW processor did not finish the picture")?;
        let (status, out) = got.lock().take().context("the RAW processor gave nothing back")?;
        check(status, "the RAW processor failed on the picture")?;
        // SAFETY: the processor is done with it; nobody writes it any more.
        Ok(unsafe { PixelBuffer::from_cf(out.context("the RAW processor gave no picture")?) })
    }
}
impl Drop for Processor {
    fn drop(&mut self) {
        // SAFETY: a session that nothing is processed by any more (`process` waits for its pictures).
        unsafe { self.s.invalidate() }
    }
}
/// What is said where a RAW processor is wanted and not there.
pub fn refusal(who: &Who) -> String {
    match who {
        Who::Off => format!("the RAW processor of macOS for it is switched off: {}", decoders::OFF),
        _ => format!("this Mac has no RAW processor for it: {WHERE_FROM}"),
    }
}

// ------------------------------------------------------------------ parameters
/// A setting of a processor, as it says it (kVTRAWProcessingParameter_*).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Parameter {
    pub key: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// boolean, integer, float, list or group.
    pub kind: &'static str,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// As the file says, as the camera had it, neutral, and now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neutral: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<f64>,
    /// Of a list: (the number that is set, its label).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<(i64, String)>,
    /// Of a group: what is in it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub group: Vec<Parameter>,
}
fn dicts(a: &CFArray) -> Vec<CFRetained<Dict>> {
    // SAFETY: elements are CF objects; each is checked to be a dictionary.
    let a = unsafe { &*(a as *const CFArray as *const CFArray<CFType>) };
    a.iter().filter_map(|x| x.downcast::<CFDictionary>().ok()).map(|d| typed(&d).retain()).collect()
}
/// The parameters of an array of dictionaries, as VTRAWProcessingSessionCopyProcessingParameters gives them.
pub fn parameters(a: &CFArray) -> Vec<Parameter> {
    dicts(a).iter().filter_map(|d| parameter(d)).collect()
}
fn parameter(d: &Dict) -> Option<Parameter> {
    // SAFETY: constant keys exported by VideoToolbox.
    let k = unsafe {
        (
            kVTRAWProcessingParameter_Key,
            kVTRAWProcessingParameter_Name,
            kVTRAWProcessingParameter_Description,
            kVTRAWProcessingParameter_Enabled,
            kVTRAWProcessingParameter_ValueType,
            kVTRAWProcessingParameter_MinimumValue,
            kVTRAWProcessingParameter_MaximumValue,
            kVTRAWProcessingParameter_InitialValue,
            kVTRAWProcessingParameter_CameraValue,
            kVTRAWProcessingParameter_NeutralValue,
            kVTRAWProcessingParameter_CurrentValue,
            kVTRAWProcessingParameter_ListArray,
            kVTRAWProcessingParameter_SubGroup,
        )
    };
    // SAFETY: constant keys exported by VideoToolbox.
    let kinds = unsafe {
        [
            (kVTRAWProcessingParameterValueType_Boolean, "boolean"),
            (kVTRAWProcessingParameterValueType_Integer, "integer"),
            (kVTRAWProcessingParameterValueType_Float, "float"),
            (kVTRAWProcessingParameterValueType_List, "list"),
            (kVTRAWProcessingParameterValueType_SubGroup, "group"),
        ]
    };
    let kind = d.get(k.4).and_then(|v| v.downcast::<CFString>().ok())?;
    let kind = kinds.iter().find(|x| *x.0 == *kind)?.1;
    let num = |key: &CFString| d.get(key).and_then(|v| as_f64(&v).or_else(|| as_bool(&v).map(|b| b as u8 as f64)));
    let array = |key: &CFString| d.get(key).and_then(|v| v.downcast::<CFArray>().ok());
    // SAFETY: constant keys exported by VideoToolbox.
    let (label, id) = unsafe { (kVTRAWProcessingParameterListElement_Label, kVTRAWProcessingParameterListElement_ListElementID) };
    let choices = array(k.11).map(|a| dicts(&a).iter().filter_map(|e| Some((get_i64(e, id)?, get_str(e, label).unwrap_or_default()))).collect()).unwrap_or_default();
    Some(Parameter {
        key: get_str(d, k.0).filter(|s| !s.is_empty() || kind == "group").unwrap_or_default(),
        name: get_str(d, k.1).unwrap_or_default(),
        description: get_str(d, k.2).unwrap_or_default(),
        kind,
        enabled: d.get(k.3).and_then(|v| as_bool(&v)).unwrap_or(true),
        min: num(k.5),
        max: num(k.6),
        initial: num(k.7),
        camera: num(k.8),
        neutral: num(k.9),
        current: num(k.10),
        choices,
        group: array(k.12).map(|a| parameters(&a)).unwrap_or_default(),
    })
}
fn find<'a>(all: &'a [Parameter], key: &str) -> Option<&'a Parameter> {
    all.iter().find_map(|p| if p.kind == "group" { find(&p.group, key) } else { (p.key == key).then_some(p) })
}
/// What a processor would refuse (VTRAWProcessingSessionSetProcessingParameters: kVTParameterErr, and nothing set), said before it is asked.
pub fn checked(all: &[Parameter], values: &[(String, f64)]) -> Result<()> {
    for (key, v) in values {
        let Some(p) = find(all, key) else {
            let mut keys = vec![];
            fn each<'a>(all: &'a [Parameter], keys: &mut Vec<&'a str>) {
                for p in all {
                    if p.kind == "group" { each(&p.group, keys) } else { keys.push(&p.key) }
                }
            }
            each(all, &mut keys);
            bail!("the RAW processor has no setting '{key}'; it has {}", if keys.is_empty() { "none".to_string() } else { keys.join(", ") })
        };
        ensure!(p.enabled, "'{}' of the RAW processor cannot be changed now", p.name);
        ensure!(v.is_finite(), "'{}' of the RAW processor is a number", p.name);
        match p.kind {
            "boolean" => ensure!(*v == 0.0 || *v == 1.0, "'{}' of the RAW processor is on (1) or off (0), not {v}", p.name),
            "list" => ensure!(p.choices.iter().any(|c| c.0 as f64 == *v), "'{}' of the RAW processor is one of {}, not {v}", p.name, p.choices.iter().map(|c| format!("{} ({})", c.0, c.1)).collect::<Vec<_>>().join(", ")),
            "integer" | "float" => {
                ensure!(p.kind == "float" || v.fract() == 0.0, "'{}' of the RAW processor is a whole number, not {v}", p.name);
                let (lo, hi) = (p.min.unwrap_or(f64::NEG_INFINITY), p.max.unwrap_or(f64::INFINITY));
                ensure!((lo..=hi).contains(v), "'{}' of the RAW processor goes from {lo} to {hi}, not {v}", p.name)
            }
            _ => bail!("'{}' of the RAW processor is a group, not a setting", p.name),
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ of a file
/// The format description of the first video track of a file, where the system decodes it.
pub fn track_format(path: &Path) -> Result<FormatDesc> {
    let c = pn_demux::open(path)?;
    let t = c.tracks.iter().find(|t| t.video.is_some()).context("no picture")?;
    let first = c.read_sample(t, t.samples.first().context("no picture")?)?;
    Ok(format::track_format(t, &first)?.0)
}

/// The processors of the runs of a track, where they are chosen; a movie that is no RAW has none. Refused where one is chosen and not there.
pub fn of_runs(t: &super::track::VTrack, chosen: pn_model::RawProcessor) -> Result<Vec<Option<Processor>>> {
    if chosen == pn_model::RawProcessor::Pounce || !t.info.raw {
        return Ok(vec![]);
    }
    t.runs.iter().map(|r| Processor::open(&r.fd, MADE).map(Some)).collect()
}
/// The colour space of the registry that pictures of these H.273 code points (ITU-T H.273, Tables 2 and 3: primaries, transfer) are in; None: none
/// that Pounce has.
pub fn space_of(primaries: u16, transfer: u16) -> Option<&'static str> {
    Some(match (primaries, transfer) {
        (9, 8) => "linear-rec2020",
        (1, 8) => "linear-rec709",
        (12, 16) => "p3d65-pq",
        (_, 16) => "pq",
        (_, 18) => "hlg",
        (12, 13) => "display-p3",
        (_, 13) => "srgb",
        (9, 1 | 6 | 14 | 15) => "rec2020",
        (1, 1 | 6 | 14) => "rec709",
        _ => return None,
    })
}
/// The pixel format that processors are asked for: half floats of RGBA, which the renderer samples as they are.
pub const MADE: u32 = pn_gpu::fourcc(b"RGhA");
pub fn processing(path: &Path) -> Result<crate::Processing> {
    let fd = track_format(path)?;
    let p = Processor::open(&fd, MADE)?;
    let (space, space_reason) = match p.colors() {
        Some([pr, tf, _]) => match space_of(pr, tf) {
            Some(s) => (s.to_string(), format!("the RAW processor says that it makes primaries {pr} and transfer {tf} (H.273)")),
            None => ("rec709".to_string(), format!("the RAW processor makes primaries {pr} and transfer {tf} (H.273), which Pounce has no space of: Rec.709 assumed")),
        },
        None => ("rec709".to_string(), "the RAW processor does not say what colours it makes: Rec.709 assumed".to_string()),
    };
    let (by, extension) = match &p.who {
        Who::Extension(e) => ("extension", e.clone()),
        _ => ("system", String::new()),
    };
    Ok(crate::Processing { by, extension, space, space_reason, parameters: p.parameters().unwrap_or_default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What a processor says of its settings, as the header describes it, is read as it is; and what it would refuse is refused before it is asked.
    #[test]
    fn parameters_are_read_and_held_to_their_ranges() {
        // SAFETY: constant keys exported by VideoToolbox.
        let k = unsafe {
            (
                kVTRAWProcessingParameter_Key,
                kVTRAWProcessingParameter_Name,
                kVTRAWProcessingParameter_ValueType,
                kVTRAWProcessingParameter_MinimumValue,
                kVTRAWProcessingParameter_MaximumValue,
                kVTRAWProcessingParameter_CurrentValue,
                kVTRAWProcessingParameter_ListArray,
                kVTRAWProcessingParameter_SubGroup,
                kVTRAWProcessingParameter_Enabled,
            )
        };
        // SAFETY: constant keys exported by VideoToolbox.
        let t = unsafe { (kVTRAWProcessingParameterValueType_Float, kVTRAWProcessingParameterValueType_List, kVTRAWProcessingParameterValueType_SubGroup, kVTRAWProcessingParameterValueType_Boolean) };
        // SAFETY: as above.
        let (label, id) = unsafe { (kVTRAWProcessingParameterListElement_Label, kVTRAWProcessingParameterListElement_ListElementID) };
        let s = |v: &str| CFRetained::<CFType>::from(cfstr(v));
        let n = |v: f64| CFRetained::<CFType>::from(cfnumf(v));
        let d = |items: Vec<(&CFString, CFRetained<CFType>)>| {
            let i: Vec<(&CFString, &CFType)> = items.iter().map(|(k, v)| (*k, &**v)).collect();
            let x = dict(&i);
            let r: &CFType = x.as_ref();
            CFRetained::<CFType>::from(r)
        };
        let arr = |v: Vec<CFRetained<CFType>>| {
            let x = CFArray::from_retained_objects(&v);
            let r: &CFType = x.as_ref();
            CFRetained::<CFType>::from(r)
        };
        let exposure = d(vec![(k.0, s("Exposure")), (k.1, s("Exposure")), (k.2, CFRetained::<CFType>::from(t.0)), (k.3, n(-4.0)), (k.4, n(4.0)), (k.5, n(0.5))]);
        let looks = d(vec![(k.0, s("Look")), (k.1, s("Look")), (k.2, CFRetained::<CFType>::from(t.1)), (k.6, arr(vec![d(vec![(id, n(1.0)), (label, s("Film"))]), d(vec![(id, n(2.0)), (label, s("Video"))])]))]);
        let off = d(vec![(k.0, s("Denoise")), (k.1, s("Denoise")), (k.2, CFRetained::<CFType>::from(t.3)), (k.8, CFRetained::<CFType>::from(cfbool(false)))]);
        let group = d(vec![(k.0, s("")), (k.1, s("Colour")), (k.2, CFRetained::<CFType>::from(t.2)), (k.7, arr(vec![looks]))]);
        let all = arr(vec![exposure, group, off]);
        let ps = parameters(all.downcast_ref::<CFArray>().unwrap());
        assert_eq!(ps.iter().map(|p| (p.key.as_str(), p.kind)).collect::<Vec<_>>(), [("Exposure", "float"), ("", "group"), ("Denoise", "boolean")]);
        assert_eq!((ps[0].min, ps[0].max, ps[0].current), (Some(-4.0), Some(4.0), Some(0.5)));
        assert_eq!(ps[1].group[0].choices, [(1, "Film".to_string()), (2, "Video".to_string())]);
        assert!(!ps[2].enabled);
        let set = |k: &str, v: f64| checked(&ps, &[(k.to_string(), v)]).map_err(|e| e.to_string());
        assert_eq!((set("Exposure", 1.5), set("Look", 2.0)), (Ok(()), Ok(())));
        assert_eq!(set("Exposure", 5.0), Err("'Exposure' of the RAW processor goes from -4 to 4, not 5".into()));
        assert_eq!(set("Look", 3.0), Err("'Look' of the RAW processor is one of 1 (Film), 2 (Video), not 3".into()));
        assert_eq!(set("Tint", 1.0), Err("the RAW processor has no setting 'Tint'; it has Exposure, Look, Denoise".into()));
        assert_eq!(set("Denoise", 1.0), Err("'Denoise' of the RAW processor cannot be changed now".into()));
    }
    /// What this Mac has: every format that is asked for says who processes it, and where nobody does, where one comes from.
    #[test]
    fn every_raw_format_says_who_processes_it() {
        let l = list();
        assert!(l.iter().any(|p| p.format == "ProRes RAW" && p.pounce), "{l:?}");
        for p in &l {
            assert!(["extension", "off", "system", "none"].contains(&p.by), "{p:?}");
            assert_eq!(p.by == "extension", !p.extension.is_empty(), "{p:?}");
            assert_eq!(p.by == "none", p.note.contains(WHERE_FROM), "{p:?}");
        }
        eprintln!("{l:#?}");
    }
    /// A processor that is not there is refused, and the refusal says where one comes from.
    #[test]
    fn an_absent_processor_is_refused_with_where_one_comes_from() {
        let fd = format::describe(pn_gpu::fourcc(b"aprn"), 1920, 1080, &[], false).unwrap();
        let w = who(&fd);
        if matches!(w, Who::Extension(_) | Who::System) {
            // (this Mac has one: what it is called is said instead)
            let p = Processor::open(&fd, pn_gpu::fourcc(b"RGhA")).unwrap();
            return eprintln!("ProRes RAW is processed by {:?}, with {:?}", p.who, p.parameters());
        }
        let e = Processor::open(&fd, pn_gpu::fourcc(b"RGhA")).err().map(|e| format!("{e:#}")).unwrap();
        assert!(e.starts_with(&refusal(&w)) && e.contains("installed with the maker's application"), "{e}");
    }
}
