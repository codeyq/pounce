//! Slots for decoders of camera RAW that are not Pounce's own (fmt-other-raw, fmt-braw, fmt-arriraw, fmt-canon-raw, fmt-xocn). Each of these formats is decoded by its
//! maker's software alone, which is not in Pounce. Whoever has the right to it puts an `Adapter` into a slot (`add`): it says what a recording is and hands out
//! what the sensor saw, frame by frame. Everything behind that is the same for all of them: the mosaic is developed by the renderer, by the same settings as every
//! RAW (`pn_model::Develop`: ISO, exposure, white balance, tint, highlights, gamut and curve), per project, medium and clip.
//!
//! An empty slot is said for what it is: what the recording is, that there is no decoder for it, and what its maker's own program makes of it that Pounce opens.
use crate::*;
use parking_lot::RwLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A format that has a place for a decoder.
#[derive(Debug, PartialEq)]
pub struct Slot {
    /// `VideoStream::codec` of its recordings.
    pub id: &'static str,
    pub name: &'static str,
    /// Endings of its files. One that lies in a container of others (MXF) has none: it is known by what the container says.
    pub exts: &'static [&'static str],
    /// What to bring instead.
    pub instead: &'static str,
}
pub const SLOTS: [Slot; 6] = [
    Slot { id: "braw", name: "Blackmagic RAW", exts: &["braw"], instead: "proxies of the camera, or ProRes made by the player of its maker" },
    Slot { id: "arriraw", name: "ARRIRAW", exts: &["ari", "arx"], instead: "ProRes in LogC, of the camera or made by the program of its maker" },
    Slot { id: "canon_raw", name: "Cinema RAW Light", exts: &["crm"], instead: "XF-AVC or XF-HEVC in Canon Log of the camera, or ProRes made by the program of its maker" },
    Slot { id: "xocn", name: "X-OCN", exts: &[], instead: "XAVC in S-Log3 of the camera, or ProRes made by the program of its maker" },
    Slot { id: "varicam_raw", name: "VariCam RAW", exts: &["vrw"], instead: "CinemaDNG, ProRes or DPX made by the program of its maker" },
    Slot { id: "phantom_cine", name: "Phantom Cine", exts: &["cine"], instead: "CinemaDNG, ProRes or DPX made by the program of its maker" },
];
pub fn slot(id: &str) -> Option<&'static Slot> {
    SLOTS.iter().find(|s| s.id == id)
}
/// The slot of a file, by its name.
pub fn slot_of(path: &Path) -> Option<&'static Slot> {
    let e = file_ext(&path.to_string_lossy());
    SLOTS.iter().find(|s| s.exts.contains(&e.as_str()))
}
impl Slot {
    /// What is said where no decoder is in it.
    pub fn missing(&self, file: &str) -> String {
        format!("{file} is {}, for which there is no decoder here: a media extension of macOS that decodes it can be installed; or bring {}", self.name, self.instead)
    }
}
/// What a decoder says of a recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Sensor {
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    pub frames: i64,
    pub start_tc: Option<i64>,
    /// Make and model, as the recording says it.
    pub camera: String,
    pub reel: String,
    pub iso: u32,
    /// 0 RGGB, 1 GRBG, 2 GBRG, 3 BGGR.
    pub pattern: u8,
    /// Codes of black and of the most light.
    pub levels: [u16; 2],
    /// Gains of red, green and blue for the light that it was balanced for, and of all of them, so that 1 is a white of 100 %.
    pub gain: [f32; 4],
    /// Balanced camera RGB to linear Rec.2020, row by row.
    pub matrix: [f32; 9],
    /// The light that it was balanced for.
    pub kelvin: f32,
}
impl Sensor {
    /// What a decoder says can be. (It is somebody else's: nothing that it says is taken on trust.)
    pub fn check(&self) -> Result<()> {
        let size = |v: u32| (2..=16384).contains(&v);
        let odd = [
            (!size(self.width) || !size(self.height), "size"),
            (self.rate.num <= 0 || self.rate.den <= 0 || !(0.1..=10_000.0).contains(&self.rate.fps()), "rate"),
            (!(1..=100_000_000).contains(&self.frames), "length"),
            (self.pattern > 3, "mosaic"),
            (self.levels[0] >= self.levels[1], "levels"),
            (!self.gain.iter().all(|g| g.is_finite() && *g > 0.0 && *g < 1e4) || !self.matrix.iter().all(|m| m.is_finite() && m.abs() < 1e4) || !(0.0..=100_000.0).contains(&self.kelvin), "colour"),
        ];
        if let Some((_, what)) = odd.iter().find(|x| x.0) {
            bail!("the decoder says what no recording can be ({what})")
        }
        Ok(())
    }
}
/// A decoder for a slot.
pub trait Adapter: Send + Sync {
    /// One of `SLOTS`, or a format of its own.
    fn slot(&self) -> &'static Slot;
    /// Whose it is, as it is shown.
    fn name(&self) -> &str;
    /// The file is of its format. (It is asked for files with the endings of its slot, and for MXF.)
    fn opens(&self, path: &Path) -> bool;
    fn sensor(&self, path: &Path) -> Result<Sensor>;
    /// What the sensor saw in a frame: width x height codes, row by row. It may be asked for several at a time.
    fn frame(&self, path: &Path, i: i64, to: &mut [u16]) -> Result<()>;
}
static ADDED: RwLock<Vec<Arc<dyn Adapter>>> = RwLock::new(vec![]);
/// How many there are: where there is none, no file is asked about.
static COUNT: AtomicUsize = AtomicUsize::new(0);
/// Puts a decoder into its slot, in the place of the one that is there.
pub fn add(a: Arc<dyn Adapter>) {
    let mut v = ADDED.write();
    v.retain(|x| x.slot().id != a.slot().id);
    v.push(a);
    COUNT.store(v.len(), Ordering::Release)
}
/// Empties a slot.
pub fn remove(id: &str) {
    let mut v = ADDED.write();
    v.retain(|x| x.slot().id != id);
    COUNT.store(v.len(), Ordering::Release)
}
/// The decoder for a file.
pub(crate) fn of(path: &Path) -> Option<Arc<dyn Adapter>> {
    if COUNT.load(Ordering::Acquire) == 0 {
        return None;
    }
    let e = file_ext(&path.to_string_lossy());
    let all: Vec<Arc<dyn Adapter>> = ADDED.read().clone();
    all.into_iter().find(|a| (a.slot().exts.contains(&e.as_str()) || e == "mxf") && a.opens(path))
}
/// Files with this ending are opened by a decoder that was added.
pub fn takes(path: &Path) -> bool {
    COUNT.load(Ordering::Acquire) > 0 && ADDED.read().iter().any(|a| a.slot().exts.contains(&file_ext(&path.to_string_lossy()).as_str()))
}
/// Every slot and whose decoder is in it.
pub fn list() -> Vec<(&'static Slot, Option<String>)> {
    let v = ADDED.read();
    let of = |s: &Slot| v.iter().find(|a| a.slot().id == s.id).map(|a| a.name().to_string());
    let own = v.iter().map(|a| a.slot()).filter(|s| slot(s.id).is_none());
    SLOTS.iter().chain(own).map(|s| (s, of(s))).collect()
}
