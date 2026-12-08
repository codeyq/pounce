//! Outputs of video cards (hw-video-io): plug-ins with the small C interface of `include/pounce_video_out.h`. Nothing of any maker is in Pounce. A plug-in lies in a folder of
//! the library, is used after the person has allowed exactly that file, and runs in a helper process (`host`): pictures and sound cross in shared memory.
use crate::allowed::OUTPUTS;
use crate::ofx::link::Link;
use crate::*;
use pn_gpu::{Fmt, Shared};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

mod abi;
pub mod host;

/// How long a plug-in may take to say which devices there are, to open one, to take a frame.
const ASK: Duration = Duration::from_secs(5);
const WRITE: Duration = Duration::from_secs(2);
/// Frames that lie in the memory of an output at once: one is written, one is shown, one waits.
pub const SLOTS: usize = 3;
/// Samples of one frame of sound, at most (a frame of 10 a second).
const SAMPLES: usize = 4800;
pub const CHANNELS: u32 = 2;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fields {
    Progressive,
    UpperFirst,
    LowerFirst,
    /// A progressive picture that is carried as two fields.
    Segmented,
}
impl Fields {
    pub const ALL: [Fields; 4] = [Fields::Progressive, Fields::UpperFirst, Fields::LowerFirst, Fields::Segmented];
    /// The two fields of a frame are two moments.
    pub fn two(self) -> bool {
        matches!(self, Fields::UpperFirst | Fields::LowerFirst)
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    pub fields: Fields,
}
impl Mode {
    /// As people call it: 1080p25, 1080i50 (fields), 1080psf23.98, 4096x2160p24.
    pub fn name(&self) -> String {
        let usual = [(1920, 1080), (1280, 720), (3840, 2160), (7680, 4320), (720, 576), (720, 486), (720, 480)].contains(&(self.width, self.height));
        let size = if usual { self.height.to_string() } else { format!("{}x{}", self.width, self.height) };
        let k = if self.fields.two() { 2 } else { 1 };
        let letter = if self.fields.two() { "i" } else if self.fields == Fields::Segmented { "psf" } else { "p" };
        let hz = (self.rate.num * k) as f64 / self.rate.den as f64;
        let rate = format!("{hz:.2}");
        format!("{size}{letter}{}", rate.trim_end_matches('0').trim_end_matches('.'))
    }
    /// Height of a pixel to its width, turned round (SMPTE RP 187 by way of 4:3 in 702 and 711 samples: 576 lines 59:54, 486 and 480 lines 10:11).
    pub fn pixel(&self) -> f64 {
        match (self.width, self.height) {
            (720, 576) => 59.0 / 54.0,
            (720, 486 | 480) => 10.0 / 11.0,
            _ => 1.0,
        }
    }
    /// Standard definition has the matrix of BT.601.
    pub fn sd(&self) -> bool {
        self.width == 720 && self.height <= 576
    }
    /// Moments a second: fields where they are two, else frames.
    pub fn moments(&self) -> FrameRate {
        FrameRate::new(self.rate.num * if self.fields.two() { 2 } else { 1 }, self.rate.den)
    }
    /// Bytes of a row of v210: 48 pixels in 128 bytes.
    pub fn row_bytes(&self) -> usize {
        self.width.div_ceil(48) as usize * 128
    }
    fn fine(&self) -> bool {
        let size = |v: u32| (16..=8192).contains(&v);
        size(self.width) && size(self.height) && self.width % 2 == 0 && self.rate.num > 0 && self.rate.den > 0 && (10.0..=240.0).contains(&self.rate.fps())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Device {
    /// The plug-in it belongs to.
    #[serde(default)]
    pub plugin: String,
    pub id: String,
    pub name: String,
    pub modes: Vec<Mode>,
    pub channels: u32,
    pub pq: bool,
    pub hlg: bool,
}
impl Device {
    /// As a command names it: no two plug-ins have the same.
    pub fn key(&self) -> String {
        format!("{}/{}", crate::allowed::name(&self.plugin), self.id)
    }
}
pub use crate::allowed::Plugin;
pub fn folder() -> PathBuf {
    OUTPUTS.folder()
}
/// The libraries of the folder, by name.
pub fn plugins() -> Vec<Plugin> {
    OUTPUTS.plugins()
}
/// The person says that this file, as it is now, may be run or may not.
pub fn allow(file: &str, yes: bool) -> Result<Plugin> {
    OUTPUTS.allow(file, yes)
}
fn start(file: &str) -> Result<Link> {
    Ok(OUTPUTS.start(file, ASK)?.0)
}
fn devices_of(l: &mut Link, file: &str) -> Result<Vec<Device>> {
    let v = l.ask(&json!({"op": "devices"}), &[], ASK)?;
    let mut all: Vec<Device> = serde_json::from_value(v["devices"].clone()).context("what the plug-in says of its devices")?;
    for d in &mut all {
        d.plugin = file.into();
        d.name = plain::name(&d.name, 80);
        d.modes.retain(Mode::fine)
    }
    all.retain(|d| !d.id.is_empty() && d.id.len() <= 200 && !d.modes.is_empty());
    Ok(all)
}
/// The devices of the plug-ins that are allowed; what one cannot say, with its name. Each is asked in a helper of its own.
pub fn devices() -> (Vec<Device>, Vec<(String, String)>) {
    let (mut all, mut not) = (vec![], vec![]);
    for p in plugins().into_iter().filter(|p| p.allowed) {
        match start(&p.file).and_then(|mut l| devices_of(&mut l, &p.file)) {
            Ok(d) => all.extend(d),
            Err(e) => not.push((p.file, format!("{e:#}"))),
        }
    }
    (all, not)
}
/// What goes along with a frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub number: u64,
    /// Samples of sound, of each channel.
    pub samples: u32,
    /// ITU-T H.273.
    pub primaries: u32,
    pub transfer: u32,
    pub matrix: u32,
    pub full_range: bool,
    /// Red, green, blue, white; luminance, highest and lowest; MaxCLL, MaxFALL.
    pub mastering: [f32; 8],
    pub luminance: [f32; 2],
    pub light: [f32; 2],
    /// Hours, minutes, seconds, frames.
    pub timecode: Option<[i32; 4]>,
    pub drop_frame: bool,
}
/// Where the frames of an output lie while they are made and written.
pub struct Memory {
    shared: Arc<Shared>,
    mode: Mode,
    picture: usize,
    slot: usize,
}
fn pages(n: usize) -> usize {
    n.div_ceil(16384) * 16384
}
impl Memory {
    fn sizes(m: &Mode) -> (usize, usize) {
        let picture = pages(m.row_bytes() * m.height as usize);
        (picture, picture + pages(SAMPLES * CHANNELS as usize * 4))
    }
    fn new(mode: Mode) -> Result<Memory> {
        let (picture, slot) = Memory::sizes(&mode);
        Ok(Memory { shared: Shared::new(slot * SLOTS)?, mode, picture, slot })
    }
    /// The picture of a slot: words of v210.
    pub fn texture(&self, slot: usize) -> Result<Tex> {
        let words = (self.mode.row_bytes() / 4) as u32;
        ensure!(slot < SLOTS && Shared::row_bytes(words, Fmt::R32Uint) == self.mode.row_bytes(), "rows of {} bytes", self.mode.row_bytes());
        self.shared.texture(slot * self.slot, words, self.mode.height, Fmt::R32Uint)
    }
    /// The sound of a slot, channels interleaved; how many samples of each there were room for.
    pub fn sound(&self, slot: usize, x: &[[i32; CHANNELS as usize]]) -> u32 {
        let n = x.len().min(SAMPLES);
        let b: Vec<u8> = x[..n].iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        self.shared.copy_in(slot * self.slot + self.picture, &b);
        n as u32
    }
}
/// An output that is open.
pub struct Card {
    link: Link,
    pub device: Device,
    pub mode: Mode,
    pub channels: u32,
    pub memory: Arc<Memory>,
}
impl Card {
    pub fn open(d: &Device, mode: Mode) -> Result<Card> {
        ensure!(d.modes.contains(&mode), "{} has no format {}", d.name, mode.name());
        let mut link = start(&d.plugin)?;
        let memory = Memory::new(mode)?;
        let channels = d.channels.min(CHANNELS);
        // (a plug-in knows its devices after it was asked for them)
        ensure!(devices_of(&mut link, &d.plugin)?.iter().any(|x| x.id == d.id), "the device {} was taken away", d.name);
        link.ask(&json!({"op": "open", "id": d.id, "mode": mode, "channels": channels, "bytes": memory.shared.len()}), &[memory.shared.fd()], ASK).with_context(|| d.name.clone())?;
        Ok(Card { link, device: d.clone(), mode, channels, memory: Arc::new(memory) })
    }
    /// The frame of a slot goes out; it returns when the device has taken it. Whether the device had to show one before it for longer.
    pub fn write(&mut self, slot: usize, t: &Told) -> Result<bool> {
        let mut v = serde_json::to_value(t)?;
        (v["op"], v["slot"]) = (json!("write"), json!(slot));
        Ok(self.link.ask(&v, &[], WRITE)?["late"] == true)
    }
    /// Closed by the plug-in; a helper that does not answer is ended.
    pub fn close(mut self) {
        let _: Result<Value> = self.link.ask(&json!({"op": "close"}), &[], WRITE);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_have_the_names_that_people_give_them() {
        let m = |width, height, num, den, fields| Mode { width, height, rate: FrameRate::new(num, den), fields }.name();
        assert_eq!(m(1920, 1080, 25, 1, Fields::Progressive), "1080p25");
        assert_eq!(m(1920, 1080, 25, 1, Fields::UpperFirst), "1080i50");
        assert_eq!(m(1920, 1080, 30000, 1001, Fields::UpperFirst), "1080i59.94");
        assert_eq!(m(1920, 1080, 24000, 1001, Fields::Segmented), "1080psf23.98");
        assert_eq!(m(4096, 2160, 24, 1, Fields::Progressive), "4096x2160p24");
        assert_eq!(m(720, 486, 30000, 1001, Fields::LowerFirst), "486i59.94");
        assert_eq!(m(1280, 720, 60, 1, Fields::Progressive), "720p60");
        assert_eq!(Mode { width: 1920, height: 1080, rate: FrameRate::new(25, 1), fields: Fields::Progressive }.row_bytes(), 5120);
        assert_eq!(Mode { width: 1280, height: 720, rate: FrameRate::new(25, 1), fields: Fields::Progressive }.row_bytes(), 3456);
    }
}
