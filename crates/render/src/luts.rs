//! LUT textures by path or "builtin:<id>", cached and reloaded when the file changes.
use parking_lot::Mutex;
use pn_base::*;
use pn_color::Lut;
use pn_gpu::{Tex, gpu};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

struct Entry {
    lut: Arc<Lut>,
    tex: Tex,
    file: Option<pn_media::Stamp>,
}
/// What is known of a place.
struct Slot {
    of: Result<Entry, String>,
    checked: Instant,
    /// `LutStore::asked` when it was looked at.
    asked: u64,
}
#[derive(Default)]
pub struct LutStore {
    m: Mutex<HashMap<String, Slot>>,
    dummy: OnceLock<Tex>,
    asked: AtomicU64,
    held: AtomicUsize,
}
/// What was read stays, also of a file that goes away, until this is dropped.
pub struct Held(&'static LutStore);
impl Drop for Held {
    fn drop(&mut self) {
        self.0.held.fetch_sub(1, Ordering::AcqRel);
    }
}
impl LutStore {
    pub fn global() -> &'static LutStore {
        static S: OnceLock<LutStore> = OnceLock::new();
        S.get_or_init(LutStore::default)
    }
    /// For a render: it ends with the LUTs that it began with, whatever becomes of their files meanwhile.
    pub fn hold(&'static self) -> Held {
        self.held.fetch_add(1, Ordering::AcqRel);
        Held(self)
    }
    fn load(id: &str) -> Result<Lut> {
        match id.strip_prefix("builtin:") {
            Some(b) => pn_color::looks::builtin(b).with_context(|| format!("no built-in LUT '{b}'")),
            None => Lut::load(Path::new(id)),
        }
    }
    /// The next picture is of what the files hold then: somebody asked for it, and was perhaps told that they changed.
    pub fn look_again(&self) {
        self.asked.fetch_add(1, Ordering::Relaxed);
    }
    fn with<R>(&self, id: &str, f: impl FnOnce(&Entry) -> R) -> Result<R> {
        let file = !id.starts_with("builtin:");
        let asked = self.asked.load(Ordering::Relaxed);
        let mut m = self.m.lock();
        let many = m.len() >= 10000;
        let stale = match m.get_mut(id) {
            None => true,
            Some(_) if !file => false,
            Some(s) => {
                let again = s.asked != asked;
                match &s.of {
                    Ok(e) if again || s.checked.elapsed().as_secs_f32() > 1.0 => {
                        (s.checked, s.asked) = (Instant::now(), asked);
                        match pn_media::stamp(Path::new(id)) {
                            Ok(now) => Some(now) != e.file,
                            // one that went away is not shown as it was, but in a render that began with it
                            Err(_) => self.held.load(Ordering::Acquire) == 0,
                        }
                    }
                    Ok(_) => false,
                    Err(_) => Path::new(id).exists() && !many && (again || rand_retry()),
                }
            }
        };
        if stale {
            // reading a file takes long: nobody else waits for it
            drop(m);
            // (what the folder said before it was read: one that is written to meanwhile is read again)
            let stamp = if file { pn_media::stamp(Path::new(id)).ok() } else { None };
            let of = Self::load(id)
                .map(|l| {
                    let (size, texels) = l.texels();
                    Entry { tex: gpu().main.texture3d(size, &texels), lut: Arc::new(l), file: stamp }
                })
                .map_err(|e| format!("{e:#}"));
            if let Err(e) = &of {
                logw!("lut", "{id}: {e}")
            }
            m = self.m.lock();
            m.insert(id.into(), Slot { of, checked: Instant::now(), asked });
        }
        match m.get(id).map(|s| &s.of) {
            Some(Ok(e)) => Ok(f(e)),
            Some(Err(e)) => bail!("{e}"),
            None => bail!("LUT missing"),
        }
    }
    /// What `lut3` in color.metal samples; the same texture for everybody.
    pub fn texture(&self, id: &str) -> Result<Tex> {
        self.with(id, |e| e.tex.clone())
    }
    pub fn lut(&self, id: &str) -> Result<Arc<Lut>> {
        self.with(id, |e| e.lut.clone())
    }
    /// Identity 2³ used for unbound slots.
    pub fn dummy(&self) -> Tex {
        self.dummy.get_or_init(|| gpu().main.texture3d([2; 3], &Lut::identity(2).rgba())).clone()
    }
}
fn rand_retry() -> bool {
    static T: Mutex<Option<Instant>> = Mutex::new(None);
    let mut t = T.lock();
    if t.is_none_or(|x| x.elapsed().as_secs() >= 2) {
        *t = Some(Instant::now());
        true
    } else {
        false
    }
}
