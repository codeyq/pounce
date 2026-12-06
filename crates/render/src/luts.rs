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

/// Stands between the path of a camera profile and the light of the photo that it is for: it has another table for every light.
const LIGHT: char = '\u{1f}';
/// What the store calls a LUT of a recording: a camera profile by the temperature that the recording has, in steps of 10 mired.
pub fn for_light<'a>(id: &'a str, m: Option<&pn_model::MediaItem>) -> std::borrow::Cow<'a, str> {
    if id.starts_with("builtin:") || !pn_color::dcp::is(id) {
        return id.into();
    }
    let says = |m: &pn_model::MediaItem| match m.decode.raw.kelvin {
        0 => m.info.meta.get("raw.kelvin").and_then(|k| k.parse::<f64>().ok()).filter(|k| *k >= 1000.0),
        k => Some(k as f64),
    };
    let mired = 1e5 / m.and_then(says).unwrap_or(pn_color::dcp::KELVIN);
    format!("{id}{LIGHT}{}", mired.round() as u32 * 10).into()
}
/// The file behind a name of the store.
fn file_of(id: &str) -> &Path {
    Path::new(id.split(LIGHT).next().unwrap_or(id))
}
struct Entry {
    lut: Arc<Lut>,
    tex: Tex,
    /// What the file was before it was read (`identity::held_by`).
    file: u64,
}
/// What is known of a place.
struct Slot {
    of: Result<Entry, String>,
    /// `LutStore::asked` when it was looked at.
    asked: u64,
}
#[derive(Default)]
pub struct LutStore {
    m: Mutex<HashMap<String, Slot>>,
    dummy: pn_gpu::Kept<Tex>,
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
            None => match id.split_once(LIGHT) {
                Some((p, mired)) => pn_color::dcp::table(Path::new(p), 1e6 / mired.parse::<f64>().unwrap_or(180.0).max(1.0)),
                None => Lut::load(Path::new(id)),
            },
        }
    }
    /// The next picture is of what the files hold then: somebody asked for it, and was perhaps told that they changed.
    pub fn look_again(&self) {
        self.asked.fetch_add(1, Ordering::Relaxed);
    }
    fn with<R>(&self, id: &str, f: impl FnOnce(&Entry) -> R) -> Result<R> {
        let file = !id.starts_with("builtin:");
        // (a render goes on with what it has)
        let held = crate::held::now().filter(|_| file);
        if let Some(x) = held.as_ref().and_then(|h| h.luts.lock().get(id).cloned()) {
            let (lut, tex) = x.map_err(|e| anyhow!("{e}"))?;
            return Ok(f(&Entry { lut, tex, file: 0 }));
        }
        let asked = self.asked.load(Ordering::Relaxed);
        let mut m = self.m.lock();
        let many = m.len() >= 10000;
        let stale = match m.get_mut(id) {
            None => true,
            Some(_) if !file => false,
            Some(s) => {
                let again = s.asked != asked;
                match &s.of {
                    Ok(e) => {
                        s.asked = asked;
                        match crate::identity::held_by(file_of(id), again) {
                            // one that went away is not shown as it was, but in a render that began with it
                            0 => self.held.load(Ordering::Acquire) == 0,
                            now => now != e.file,
                        }
                    }
                    Err(_) => file_of(id).exists() && !many && (again || rand_retry()),
                }
            }
        };
        if stale {
            // reading a file takes long: nobody else waits for it
            drop(m);
            // (what the folder said before it was read: one that is written to meanwhile is read again)
            let stamp = if file { crate::identity::held_by(file_of(id), true) } else { 0 };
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
            m.insert(id.into(), Slot { of, asked });
        }
        if let (Some(h), Some(s)) = (&held, m.get(id)) {
            let of = s.of.as_ref().map(|e| (e.lut.clone(), e.tex.clone())).map_err(Clone::clone);
            if let Ok(e) = &s.of {
                h.name_as(file_of(id), e.file)
            }
            h.luts.lock().entry(id.into()).or_insert(of);
        }
        match m.get(id).map(|s| &s.of) {
            Some(Ok(e)) => Ok(f(e)),
            Some(Err(e)) => bail!("{e}"),
            None => bail!("LUT missing"),
        }
    }
    /// The GPU was made anew: so are the textures of what was read.
    pub(crate) fn renew(&self) {
        for s in self.m.lock().values_mut() {
            if let Ok(e) = &mut s.of {
                let (size, texels) = e.lut.texels();
                e.tex = gpu().main.texture3d(size, &texels)
            }
        }
    }
    /// What `lut3` in color.metal samples; the same texture for everybody.
    pub fn texture(&self, id: &str) -> Result<Tex> {
        self.with(id, |e| e.tex.clone())
    }
    /// The same for who cannot wait for a file: read in the background the first time (`wake` then), None until it is there. An error is one that a
    /// file has; it is looked at again when the file changes.
    pub fn soon(&'static self, id: &str, wake: impl FnOnce() + Send + 'static) -> Option<Result<Tex>> {
        /// Being read now, and when somebody began to last.
        static READ: Mutex<Option<HashMap<String, (bool, Instant)>>> = Mutex::new(None);
        if id.starts_with("builtin:") {
            return Some(self.texture(id));
        }
        let now = self.m.lock().get(id).map(|s| s.of.as_ref().map(|e| e.tex.clone()).map_err(|e| anyhow!("{e}")));
        let mut r = READ.lock();
        let r = r.get_or_insert_default();
        if r.get(id).is_none_or(|x| !x.0 && x.1.elapsed().as_secs_f32() > 1.0) {
            r.insert(id.into(), (true, Instant::now()));
            let (id, had) = (id.to_string(), now.is_some());
            std::thread::spawn(move || {
                let _ = self.texture(&id);
                READ.lock().get_or_insert_default().insert(id, (false, Instant::now()));
                if !had {
                    wake()
                }
            });
        }
        now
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
