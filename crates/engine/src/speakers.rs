//! Sets of loudspeakers of this Mac (`audio_monitor`): which device and channels, how loud and how late each one is; which of them is in use, and the reference
//! level of the room. One file of the library; none of it is in a project, a meter or a render.
use parking_lot::Mutex;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Speakers {
    pub name: String,
    /// Identifier of an output device; "": the one that is chosen in the settings.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub device: String,
    /// Channels of the device (from 1 on) for left and right; none: those of the settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<[u32; 2]>,
    /// dB and milliseconds, left and right.
    pub trim: [f32; 2],
    pub delay: [f32; 2],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Room {
    pub sets: Vec<Speakers>,
    /// Name of the one in use; "": as the settings say.
    pub used: String,
    /// The level that "reference" brings the room to, dB.
    pub reference: f32,
}
impl Default for Room {
    fn default() -> Room {
        Room { sets: vec![], used: String::new(), reference: -6.0 }
    }
}
impl Room {
    pub fn find(&self, name: &str) -> Option<&Speakers> {
        self.sets.iter().find(|s| s.name == name.trim())
    }
    pub fn in_use(&self) -> Option<&Speakers> {
        self.find(&self.used).filter(|_| !self.used.is_empty())
    }
    /// Values out of a file that cannot be.
    fn sane(mut self) -> Room {
        self.sets.retain(|s| !s.name.trim().is_empty() && s.trim.iter().chain(&s.delay).all(|v| v.is_finite()));
        if !self.reference.is_finite() {
            self.reference = Room::default().reference
        }
        self
    }
}
fn file() -> PathBuf {
    support_dir().join("Speakers.json")
}
fn read(f: &Path) -> Result<Room> {
    let d = match std::fs::read(f) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Room::default()),
        Err(e) => return Err(e.into()),
    };
    ensure!(d.len() < 1 << 20, "{} is too large to be the sets of loudspeakers", f.display());
    Ok(serde_json::from_slice::<Room>(&d).with_context(|| format!("{} does not hold sets of loudspeakers", f.display()))?.sane())
}
static KEPT: Mutex<Option<(PathBuf, Arc<Room>)>> = Mutex::new(None);
/// What is kept on this Mac. A file that cannot be read is said where it would be changed (`change`); here there is nothing then.
pub fn room() -> Arc<Room> {
    let f = file();
    let mut g = KEPT.lock();
    if let Some((at, r)) = g.as_ref()
        && *at == f
    {
        return r.clone();
    }
    let r = Arc::new(read(&f).unwrap_or_else(|e| {
        logw!("sound", "{e:#}");
        Room::default()
    }));
    *g = Some((f, r.clone()));
    r
}
/// Changes it, and the file.
pub fn change<R>(f: impl FnOnce(&mut Room) -> Result<R>) -> Result<(R, Arc<Room>)> {
    let path = file();
    let mut g = KEPT.lock();
    let mut now = read(&path)?;
    let r = f(&mut now)?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?
    }
    write_atomic(&path, &serde_json::to_vec_pretty(&now)?)?;
    let now = Arc::new(now);
    *g = Some((path, now.clone()));
    Ok((r, now))
}
