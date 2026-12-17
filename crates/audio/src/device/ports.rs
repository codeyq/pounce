//! Output devices as the player sees them: those of the Mac, or virtual ones, which are made, plugged in and pulled out by hand and make no sound.
use super::{Callback, DeviceInfo, Output, Watch};
use parking_lot::{Mutex, RwLock};
use pn_base::{Context, Result};
use std::sync::{Arc, OnceLock, Weak};

/// How a device is opened.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Setup {
    /// None: the default one of the system.
    pub uid: Option<String>,
    pub rate: u32,
    /// Frames per callback, 0: as many as the device has by itself.
    pub buffer: u32,
    /// Channels of the device (from 1 on) that left and right go to; [0, 0]: its own pair for stereo.
    pub pair: [u32; 2],
}
/// A device that runs. It stops when it is dropped.
pub trait Running: Send {
    fn info(&self) -> &DeviceInfo;
    /// The device is still there.
    fn alive(&self) -> bool;
    /// It is the default output of the system.
    fn is_default(&self) -> bool;
}
pub type Notify = Box<dyn Fn() + Send + Sync>;
pub trait Hardware: Send + Sync {
    /// Output devices, default first.
    fn devices(&self) -> Vec<DeviceInfo>;
    fn open(&self, s: &Setup, f: Callback) -> Result<Box<dyn Running>>;
    /// Calls back whenever devices come or go or another one is the default, until what is returned is dropped.
    fn watch(&self, f: Notify) -> Box<dyn Send + Sync>;
}
/// What a player has its devices from.
#[derive(Clone)]
pub struct Ports(pub Arc<dyn Hardware>);
impl std::fmt::Debug for Ports {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Ports")
    }
}
impl Default for Ports {
    fn default() -> Ports {
        let v = made().read().clone();
        Ports(v.map_or_else(|| Arc::new(Core) as Arc<dyn Hardware>, |v| Arc::new(v)))
    }
}
impl From<Arc<Virtual>> for Ports {
    fn from(v: Arc<Virtual>) -> Ports {
        Ports(Arc::new(v))
    }
}
fn made() -> &'static RwLock<Option<Arc<Virtual>>> {
    static M: OnceLock<RwLock<Option<Arc<Virtual>>>> = OnceLock::new();
    M.get_or_init(Default::default)
}
/// From now on this process has these devices and none of the Mac.
pub fn pretend(v: Arc<Virtual>) {
    *made().write() = Some(v)
}
/// It has those of the Mac again (a measurement with virtual ones is over).
pub fn pretend_no_more() {
    *made().write() = None
}
/// This process has virtual devices only.
pub fn pretended() -> bool {
    made().read().is_some()
}
/// Which source (0 left, 1 right, -1 none) each channel of a device gets: a pair that it has not is its own pair.
pub fn channel_map(channels: u32, own: [u32; 2], pair: [u32; 2]) -> Vec<i32> {
    let mut map = vec![-1; channels as usize];
    for (src, ch) in pair_of(channels, own, pair).iter().enumerate() {
        if let Some(m) = map.get_mut((*ch as usize).wrapping_sub(1)) {
            *m = src as i32
        }
    }
    map
}
/// The pair that sounds.
pub fn pair_of(channels: u32, own: [u32; 2], pair: [u32; 2]) -> [u32; 2] {
    let fits = |p: [u32; 2]| p[0] != p[1] && p.iter().all(|c| (1..=channels).contains(c));
    if fits(pair) { pair } else if fits(own) { own } else { [1, 2] }
}

/// The devices of the Mac.
pub struct Core;
impl Running for Output {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn alive(&self) -> bool {
        Output::alive(self)
    }
    fn is_default(&self) -> bool {
        Output::is_default(self)
    }
}
impl Hardware for Core {
    fn devices(&self) -> Vec<DeviceInfo> {
        super::devices()
    }
    fn open(&self, s: &Setup, f: Callback) -> Result<Box<dyn Running>> {
        let o = Output::open(s, f)?;
        o.start()?;
        Ok(Box::new(o))
    }
    fn watch(&self, f: Notify) -> Box<dyn Send + Sync> {
        Box::new(Watch::new(f))
    }
}

/// Devices that are not there: whoever made them says which there are, and asks the one that runs for its sound.
#[derive(Default)]
pub struct Virtual {
    st: Mutex<State>,
}
#[derive(Default)]
struct State {
    devices: Vec<DeviceInfo>,
    running: Option<Open>,
    opened: u64,
    watchers: Vec<Weak<Notify>>,
}
struct Open {
    id: u64,
    setup: Setup,
    info: DeviceInfo,
    f: Callback,
}
impl Virtual {
    pub fn new() -> Arc<Virtual> {
        Arc::default()
    }
    /// A device as they are.
    pub fn device(uid: &str, channels: u32) -> DeviceInfo {
        DeviceInfo { uid: uid.into(), name: format!("{uid} (virtual)"), channels, rate: 48000.0, is_default: false, latency: 0.0, stereo: [1, 2], buffers: [64, 4096] }
    }
    /// The first one is the default until another one is.
    pub fn plug(&self, mut d: DeviceInfo) {
        let mut s = self.st.lock();
        d.is_default = s.devices.is_empty();
        s.devices.retain(|x| x.uid != d.uid);
        s.devices.push(d);
        drop(s);
        self.tell()
    }
    /// A device that is pulled out asks for no more sound.
    pub fn unplug(&self, uid: &str) {
        let mut s = self.st.lock();
        s.devices.retain(|d| d.uid != uid);
        if let Some(d) = s.devices.first_mut().filter(|d| !d.is_default) {
            d.is_default = true
        }
        if s.devices.len() > 1 {
            let i = s.devices.iter().position(|d| d.is_default).unwrap_or(0);
            s.devices.swap(0, i);
            s.devices.iter_mut().enumerate().for_each(|(i, d)| d.is_default = i == 0)
        }
        drop(s);
        self.tell()
    }
    pub fn make_default(&self, uid: &str) {
        let mut s = self.st.lock();
        s.devices.iter_mut().for_each(|d| d.is_default = d.uid == uid);
        s.devices.sort_by_key(|d| !d.is_default);
        drop(s);
        self.tell()
    }
    fn tell(&self) {
        let w: Vec<_> = self.st.lock().watchers.iter().filter_map(Weak::upgrade).collect();
        w.iter().for_each(|f| f())
    }
    /// How the device that runs was opened, and how often one was.
    pub fn running(&self) -> Option<(Setup, u64)> {
        let s = self.st.lock();
        s.running.as_ref().map(|o| (o.setup.clone(), s.opened))
    }
    /// Channels of the device that runs.
    pub fn channels(&self) -> u32 {
        self.st.lock().running.as_ref().map_or(0, |o| o.info.channels)
    }
    /// The next frames of the device that runs, interleaved over its channels, heard from `host_ns` on; None: none runs, or it was pulled out.
    pub fn pump(&self, frames: usize, host_ns: u64) -> Option<Vec<f32>> {
        let mut s = self.st.lock();
        let s = &mut *s;
        let o = s.running.as_mut().filter(|o| s.devices.iter().any(|d| d.uid == o.info.uid))?;
        let mut two = vec![0f32; frames * 2];
        (o.f)(&mut two, host_ns + (o.info.latency * 1e9) as u64);
        let n = o.info.channels.max(1) as usize;
        if n < 2 {
            return Some(two.chunks(2).map(|f| 0.5 * (f[0] + f[1])).collect());
        }
        let map = channel_map(o.info.channels, o.info.stereo, o.setup.pair);
        let mut out = vec![0f32; frames * n];
        for (f, t) in out.chunks_mut(n).zip(two.chunks(2)) {
            for (x, m) in f.iter_mut().zip(&map) {
                *x = t.get(*m as usize).copied().unwrap_or(0.0)
            }
        }
        Some(out)
    }
    fn is(&self, uid: &str, f: impl Fn(&DeviceInfo) -> bool) -> bool {
        self.st.lock().devices.iter().any(|d| d.uid == uid && f(d))
    }
}
struct Plugged {
    hw: Arc<Virtual>,
    id: u64,
    info: DeviceInfo,
}
impl Running for Plugged {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn alive(&self) -> bool {
        self.hw.is(&self.info.uid, |_| true)
    }
    fn is_default(&self) -> bool {
        self.hw.is(&self.info.uid, |d| d.is_default)
    }
}
impl Drop for Plugged {
    fn drop(&mut self) {
        let mut s = self.hw.st.lock();
        if s.running.as_ref().is_some_and(|o| o.id == self.id) {
            s.running = None
        }
    }
}
impl Hardware for Arc<Virtual> {
    fn devices(&self) -> Vec<DeviceInfo> {
        let mut v = self.st.lock().devices.clone();
        v.sort_by_key(|d| !d.is_default);
        v
    }
    fn open(&self, setup: &Setup, f: Callback) -> Result<Box<dyn Running>> {
        let mut s = self.st.lock();
        let info = s.devices.iter().find(|d| setup.uid.as_ref().map_or(d.is_default, |u| d.uid == *u)).cloned();
        let info = info.with_context(|| format!("audio output device {} is not available", setup.uid.as_deref().unwrap_or("(default)")))?;
        s.opened += 1;
        let id = s.opened;
        s.running = Some(Open { id, setup: setup.clone(), info: info.clone(), f });
        Ok(Box::new(Plugged { hw: self.clone(), id, info }))
    }
    fn watch(&self, f: Notify) -> Box<dyn Send + Sync> {
        let f = Arc::new(f);
        let mut s = self.st.lock();
        s.watchers.retain(|w| w.strong_count() > 0);
        s.watchers.push(Arc::downgrade(&f));
        Box::new(f)
    }
}
