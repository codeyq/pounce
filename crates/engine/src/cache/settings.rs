//! What is kept, where, and how much of it: one file beside the other settings, shared by the application, the CLI and agents.
use pn_base::*;
use pn_model::Sequence;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Nothing is rendered ahead, and nothing from disk is shown.
    Off,
    /// What cannot be drawn as fast as it plays, and the ranges that were chosen.
    #[default]
    Smart,
    /// Only the ranges that were chosen.
    Manual,
}
/// Size of kept pictures.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    /// The smallest of the others that the viewer does not enlarge.
    #[default]
    Auto,
    Full,
    Half,
    Quarter,
}
impl Scale {
    pub fn divisor(self, seq: &Sequence, view: (u32, u32)) -> u32 {
        match self {
            Scale::Full => 1,
            Scale::Half => 2,
            Scale::Quarter => 4,
            Scale::Auto if view.0 == 0 || view.1 == 0 => {
                if seq.width.max(seq.height) > 2560 {
                    2
                } else {
                    1
                }
            }
            Scale::Auto => [4, 2].into_iter().find(|d| seq.width.div_ceil(*d) >= view.0 && seq.height.div_ceil(*d) >= view.1).unwrap_or(1),
        }
    }
    pub fn size(self, seq: &Sequence, view: (u32, u32)) -> (u32, u32) {
        let d = self.divisor(seq, view);
        (seq.width.div_ceil(d).max(16), seq.height.div_ceil(d).max(16))
    }
}
/// How kept pictures are written: the fewer bits, the smaller they are. What is played again from memory is whole in any of them.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    /// Half floats, bit for bit what rendering gives.
    #[default]
    #[serde(rename = "half_float")]
    HalfFloat,
    /// No value is farther from that than half a step of 10 bits.
    #[serde(rename = "10_bit")]
    Ten,
    /// Nor than half a step of 8 bits.
    #[serde(rename = "8_bit")]
    Eight,
}
impl Format {
    /// Last bits of a half that are left out.
    pub fn shift(self) -> u32 {
        match self {
            Format::HalfFloat => 0,
            Format::Ten => 1,
            Format::Eight => 3,
        }
    }
}
/// Frames [from, to).
pub type Range = [i64; 2];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub scale: Scale,
    pub format: Format,
    /// Render without a power supply too.
    pub on_battery: bool,
    /// Media that is hard to play on this Mac gets proxies by itself.
    pub auto_proxies: bool,
    /// How small playback decodes, by project: 1, 2, 4 (only codecs that can).
    pub decode: BTreeMap<String, u8>,
    /// What was not used for so many days is thrown away; 0: never.
    pub days: u32,
    /// "" = beside the other caches.
    pub folder: String,
    /// Ranges that were chosen: project, timeline, frames.
    pub ranges: BTreeMap<String, BTreeMap<u64, Vec<Range>>>,
    /// Parts that are kept by themselves (`pn_render::parts`): project, timeline.
    pub parts: BTreeMap<String, BTreeMap<u64, std::collections::BTreeSet<pn_render::parts::PartOf>>>,
    /// Of the application's settings (cache_gb, memory_gb), not of this file; 0 = automatic.
    #[serde(skip)]
    pub limit_bytes: u64,
    #[serde(skip)]
    pub memory_bytes: u64,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: Mode::Smart,
            scale: Scale::Auto,
            format: Format::HalfFloat,
            on_battery: false,
            auto_proxies: false,
            decode: BTreeMap::new(),
            days: 30,
            folder: String::new(),
            ranges: BTreeMap::new(),
            parts: BTreeMap::new(),
            limit_bytes: 0,
            memory_bytes: 0,
        }
    }
}
/// What the volume always keeps free: a twentieth of it, but not more than this.
const RESERVE: u64 = 20 << 30;
impl Settings {
    fn file() -> PathBuf {
        support_dir().join("Cache.json")
    }
    pub fn load() -> Settings {
        let mut s: Settings = std::fs::read(Self::file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).map_err(|e| logw!("cache", "{}: {e}", Self::file().display())).ok())
            .unwrap_or_default();
        // the size is a setting of the application
        let app: serde_json::Value =
            std::fs::read(support_dir().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        s.limit_bytes = app["cache_gb"].as_f64().map_or(0, |g| (g.clamp(1.0, 10_000.0) * 1e9) as u64);
        s
    }
    pub fn save(&self) -> Result<()> {
        write_atomic(&Self::file(), &serde_json::to_vec_pretty(self)?)
    }
    pub fn check(&self) -> Result<()> {
        if !self.folder.is_empty() {
            let d = abs_path(&self.folder);
            ensure!(d.is_dir(), "{} is not a folder", d.display());
        }
        Ok(())
    }
    /// The folder of this Mac.
    pub fn dir(&self) -> PathBuf {
        if self.folder.is_empty() { cache_dir().join("pictures") } else { abs_path(&self.folder).join("Pounce Pictures") }
    }
    pub fn limit(&self) -> u64 {
        if self.limit_bytes > 0 { self.limit_bytes } else { 100_000_000_000 }
    }
    /// What stays free on the volume of a folder of kept pictures.
    pub fn reserve(&self, dir: &Path) -> u64 {
        // a small volume keeps less
        let free = sys::free_space(dir).unwrap_or(RESERVE * 20);
        RESERVE.min(free / 10 + (1 << 30))
    }
    pub fn memory(&self) -> u64 {
        if self.memory_bytes > 0 { self.memory_bytes } else { super::ram::automatic() }
    }
    pub fn ranges_of(&self, project: &str, seq: u64) -> &[Range] {
        self.ranges.get(project).and_then(|p| p.get(&seq)).map_or(&[], Vec::as_slice)
    }
    /// Parts of a timeline that are kept by themselves, or not any more.
    pub fn keep(&mut self, project: &str, seq: u64, of: &[pn_render::parts::PartOf], on: bool) {
        let v = self.parts.entry(project.into()).or_default().entry(seq).or_default();
        for x in of {
            if on {
                v.insert(*x);
            } else {
                v.remove(x);
            }
        }
        if v.is_empty()
            && let Some(p) = self.parts.get_mut(project)
        {
            p.remove(&seq);
            if p.is_empty() {
                self.parts.remove(project);
            }
        }
    }
    pub fn parts_of(&self, project: &str, seq: u64) -> Option<&std::collections::BTreeSet<pn_render::parts::PartOf>> {
        self.parts.get(project)?.get(&seq)
    }
    /// Adds (or takes away) frames; what touches becomes one range.
    pub fn mark(&mut self, project: &str, seq: u64, r: Range, on: bool) {
        let v = self.ranges.entry(project.into()).or_default().entry(seq).or_default();
        if on {
            v.push(r);
            v.sort_unstable();
            let mut out: Vec<Range> = vec![];
            for x in v.drain(..) {
                match out.last_mut() {
                    Some(l) if x[0] <= l[1] => l[1] = l[1].max(x[1]),
                    _ => out.push(x),
                }
            }
            *v = out;
        } else {
            *v = v.iter().flat_map(|x| [[x[0], x[1].min(r[0])], [x[0].max(r[1]), x[1]]]).filter(|x| x[1] > x[0]).collect();
        }
        if v.is_empty()
            && let Some(p) = self.ranges.get_mut(project)
        {
            p.remove(&seq);
            if p.is_empty() {
                self.ranges.remove(project);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes() {
        let uhd = Sequence { width: 3840, height: 2160, ..Default::default() };
        let of = |s: Scale, v| s.size(&uhd, v);
        assert_eq!(of(Scale::Auto, (1512, 850)), (1920, 1080));
        assert_eq!(of(Scale::Auto, (1920, 1080)), (1920, 1080));
        assert_eq!(of(Scale::Auto, (1921, 1080)), (3840, 2160));
        assert_eq!(of(Scale::Auto, (800, 450)), (960, 540));
        assert_eq!(of(Scale::Auto, (0, 0)), (1920, 1080));
        assert_eq!(
            (of(Scale::Full, (1, 1)), of(Scale::Half, (1, 1)), of(Scale::Quarter, (9999, 1))),
            ((3840, 2160), (1920, 1080), (960, 540))
        );
        let odd = Sequence { width: 1079, height: 1919, ..Default::default() };
        assert_eq!(Scale::Half.size(&odd, (0, 0)), (540, 960));
    }
    #[test]
    fn ranges() {
        let mut s = Settings::default();
        s.mark("p", 1, [10, 20], true);
        s.mark("p", 1, [30, 40], true);
        s.mark("p", 1, [20, 25], true);
        assert_eq!(s.ranges_of("p", 1), [[10, 25], [30, 40]]);
        s.mark("p", 1, [15, 35], false);
        assert_eq!(s.ranges_of("p", 1), [[10, 15], [35, 40]]);
        assert!(s.ranges_of("p", 2).is_empty() && s.ranges_of("q", 1).is_empty());
        s.mark("p", 1, [0, 100], false);
        assert!(s.ranges.is_empty());
        let s: Settings = serde_json::from_str(r#"{"mode":"manual","later":1}"#).unwrap();
        assert_eq!((s.mode, s.scale), (Mode::Manual, Scale::Auto));
    }
}
