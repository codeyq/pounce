//! Camera emulation profiles: gamut/transfer, sampling, data level, tags, container conventions and sensor behaviour.
use pn_base::*;
use pn_color::*;
use serde::Serialize;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec { Hevc420, Hevc422, Hevc8, H264, H264Intra422, ProresHq }
impl Codec {
    pub fn bits(self) -> u32 { match self { Codec::H264 | Codec::Hevc8 => 8, _ => 10 } }
    /// chroma subsampling (w, h)
    pub fn sub(self) -> (u32, u32) { match self { Codec::Hevc420 | Codec::Hevc8 | Codec::H264 => (2, 2), _ => (2, 1) } }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Audio { None, Aac, Pcm16be, Pcm24le }
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Vendor { Nikon, Sony, DjiHandheld, DjiDrone, Apple, Generic }
#[derive(Clone, Debug, Serialize)]
pub struct Profile {
    pub id: &'static str, pub name: &'static str, pub make: &'static str, pub model: &'static str, pub vendor: Vendor,
    /// pn-color registry id of the encoded signal.
    pub space: &'static str,
    pub codec: Codec, pub ext: &'static str, pub audio: Audio,
    /// Coded data level; also what the bitstream VUI says.
    pub full: bool,
    /// H.273 tags written to the stream (2 = unspecified) and the matrix actually used.
    pub primaries: u16, pub transfer: u16, pub matrix_tag: u16, pub matrix: u16,
    /// Keep the container colr box.
    pub colr: bool,
    pub mbps: u32, pub gop: f32,
    /// Highest scene-linear value before the sensor clips.
    pub clip: f64,
    /// shot-noise variance slope and read-noise sigma (linear) at base ISO
    pub shot: f32, pub read: f32, pub chroma_noise: f32, pub iso: u32,
    pub sharp: f32,
}
const fn p(id: &'static str, name: &'static str, make: &'static str, model: &'static str, vendor: Vendor, space: &'static str, codec: Codec, ext: &'static str, audio: Audio) -> Profile {
    Profile { id, name, make, model, vendor, space, codec, ext, audio, full: false, primaries: 1, transfer: 1, matrix_tag: 1, matrix: 1, colr: true, mbps: 100, gop: 0.5, clip: 12.0, shot: 2.6e-5, read: 7.0e-4, chroma_noise: 0.35, iso: 800, sharp: 0.0 }
}
pub fn profiles() -> Vec<Profile> {
    use Codec::*;
    use Vendor::*;
    vec![
        Profile { full: true, primaries: 9, transfer: 14, matrix_tag: 9, matrix: 9, mbps: 190, clip: 13.0, ..p("zf_nlog", "Nikon Z f N-Log H.265 10-bit", "NIKON CORPORATION", "NIKON Z f", Nikon, "nlog", Hevc420, "MOV", Audio::Pcm24le) },
        Profile { primaries: 9, transfer: 18, matrix_tag: 9, matrix: 9, mbps: 190, clip: 3.77, ..p("zf_hlg", "Nikon Z f HLG H.265 10-bit", "NIKON CORPORATION", "NIKON Z f", Nikon, "hlg", Hevc420, "MOV", Audio::Pcm24le) },
        Profile { full: true, primaries: 2, transfer: 2, matrix_tag: 2, colr: false, mbps: 200, clip: 20.0, read: 6.0e-4, ..p("a7rv_slog3", "Sony A7R V S-Log3 XAVC HS 4:2:2 10-bit", "Sony", "ILCE-7RM5", Sony, "slog3-sgamut3cine", Hevc422, "MP4", Audio::Pcm16be) },
        Profile { full: true, primaries: 2, transfer: 2, matrix_tag: 1, colr: false, mbps: 240, gop: 0.0, clip: 20.0, read: 6.0e-4, ..p("a7rv_slog3_i", "Sony A7R V S-Log3 XAVC S-I H.264 4:2:2 10-bit intra", "Sony", "ILCE-7RM5", Sony, "slog3-sgamut3cine", H264Intra422, "MP4", Audio::Pcm16be) },
        Profile { full: true, primaries: 2, transfer: 2, matrix_tag: 2, colr: false, mbps: 200, clip: 20.0, read: 8.0e-4, ..p("a7rv_slog3_8k", "Sony A7R V S-Log3 XAVC HS 8K 4:2:0 10-bit", "Sony", "ILCE-7RM5", Sony, "slog3-sgamut3cine", Hevc420, "MP4", Audio::Pcm16be) },
        Profile { mbps: 150, clip: 9.0, shot: 4.5e-5, read: 1.0e-3, chroma_noise: 0.5, iso: 400, ..p("pocket4_dlog", "DJI Osmo Pocket 4 D-Log", "DJI", "Osmo Pocket 4", DjiHandheld, "dlog-dgamut", Hevc420, "MP4", Audio::Aac) },
        Profile { mbps: 150, clip: 7.0, shot: 6.0e-5, read: 1.3e-3, chroma_noise: 0.55, iso: 100, ..p("mini4pro_dlogm", "DJI Mini 4 Pro D-Log M", "DJI", "Mini 4 Pro", DjiDrone, "dlogm", Hevc420, "MP4", Audio::None) },
        Profile { mbps: 110, clip: 4.0, shot: 6.0e-5, read: 1.3e-3, iso: 100, ..p("mini4pro_709", "DJI Mini 4 Pro Normal H.264 8-bit", "DJI", "Mini 4 Pro", DjiDrone, "rec709", H264, "MP4", Audio::None) },
        Profile { primaries: 9, transfer: 2, matrix_tag: 9, matrix: 9, mbps: 884, gop: 0.0, clip: 11.0, shot: 5.0e-5, read: 9.0e-4, chroma_noise: 0.45, iso: 1000, ..p("iphone_applelog", "iPhone Apple Log ProRes 422 HQ", "Apple", "iPhone 17 Pro", Apple, "applelog", ProresHq, "MOV", Audio::Pcm24le) },
        Profile { mbps: 24, clip: 4.0, shot: 5.0e-5, read: 9.0e-4, iso: 64, ..p("iphone_hevc", "iPhone HEVC 8-bit SDR (variable frame rate)", "Apple", "iPhone 17 Pro", Apple, "rec709", Hevc8, "MOV", Audio::Aac) },
        Profile { mbps: 24, clip: 4.0, shot: 3.0e-5, ..p("hd_1080i", "HD camcorder 1080i H.264 8-bit", "", "", Generic, "rec709", H264, "mp4", Audio::Aac) },
        Profile { mbps: 30, ..p("pattern_hevc10", "Pattern HEVC 10-bit", "", "", Generic, "rec709", Hevc420, "mp4", Audio::Aac) },
        Profile { mbps: 220, gop: 0.0, ..p("pattern_prores", "Pattern ProRes 422 HQ", "", "", Generic, "rec709", ProresHq, "mov", Audio::Pcm24le) },
        Profile { mbps: 60, clip: 4.0, shot: 3.0e-5, ..p("rec709_h264", "Rec.709 H.264 8-bit", "", "", Generic, "rec709", H264, "mp4", Audio::Aac) },
    ]
}
pub fn profile(id: &str) -> Result<Profile> { profiles().into_iter().find(|p| p.id == id).with_context(|| format!("unknown camera '{id}' (have: {})", profiles().iter().map(|p| p.id).collect::<Vec<_>>().join(", "))) }
impl Profile {
    pub fn color(&self) -> ColorSpace { space(self.space) }
    /// Average bit rate for a size and frame rate, following the cameras' menus.
    pub fn bitrate(&self, w: u32, h: u32, fps: f64) -> u64 {
        let px = w as f64 * h as f64 / (3840.0 * 2160.0);
        let m = match (self.vendor, self.codec) {
            (Vendor::Nikon, _) => if fps > 100.0 { 190.0 * 2.83 } else if fps > 40.0 { 340.0 } else { 190.0 },
            (Vendor::Sony, Codec::Hevc420) if px > 2.0 => return 200_000_000,
            (Vendor::Sony, Codec::Hevc422) => if fps > 40.0 { 200.0 } else { 100.0 },
            (Vendor::Sony, _) => if fps > 40.0 { 600.0 } else if fps > 24.5 { 300.0 } else { 240.0 },
            (Vendor::DjiHandheld, _) | (Vendor::DjiDrone, _) => if fps > 40.0 { 150.0 } else { 90.0 },
            _ => self.mbps as f64,
        };
        (m * 1e6 * px.powf(0.75)) as u64
    }
    /// Expected 10-bit (or 8-bit) luma code of a neutral scene-linear value.
    pub fn neutral_code(&self, x: f64) -> f64 {
        let v = self.color().tf.encode(x);
        let max = ((1u32 << self.codec.bits()) - 1) as f64;
        let s = (1u32 << (self.codec.bits() - 8)) as f64;
        if self.full { v * max } else { (16.0 + 219.0 * v) * s }
    }
    /// True when the profile bakes a display rendering (no log).
    pub fn display(&self) -> bool { !self.color().scene_referred() }
}
/// Rec.2020 -> Rec.2020 gain for a white-balance error: positive mired = warmer image, positive tint = greener.
pub fn wb_matrix(mired: f64, tint: f64) -> Mat3 {
    if mired == 0.0 && tint == 0.0 { return Mat3::ID }
    let t = 1e6 / (1e6 / 6504.0 + mired);
    let w = cct_xy(t);
    let base = cct_xy(6504.0);
    let w = (D65.0 + w.0 - base.0, D65.1 + w.1 - base.1 + tint * 0.001);
    let m = Gamut::Rec2020.to_xyz();
    let a = m.inverse().mul(&bradford(D65, w)).mul(&m);
    // keep luminance of neutral unchanged
    let y = Gamut::Rec2020.luma();
    let n = a.apply([1.0; 3]);
    let k = 1.0 / (n[0] * y[0] + n[1] * y[1] + n[2] * y[2]);
    Mat3::diag(k, k, k).mul(&a)
}
