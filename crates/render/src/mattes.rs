//! Windows that are the outline of a person or thing: masks, read ahead of the playhead, and their frames laid over the picture the way the
//! picture itself is (transform, distortion, stabilisation). The program of a grade then reads them like any other window.
use crate::grade::Compiled;
use crate::layer::{Prepared, Src};
use crate::*;
pub use pn_vision::mask::piece;
use pn_vision::mask::{Mask, MaskTrack, is_open};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

/// Masks one program can read.
pub const MAX: usize = 4;
/// First texture slot of the shader.
pub(crate) const SLOT: usize = 32;
/// Mask files and unpacked frames kept in memory.
const FILES: usize = 16;
const FRAMES: usize = 48;
/// Frames unpacked ahead.
const AHEAD: i64 = 4;

/// A window that wants a mask.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub outline: Option<Outline>,
    /// Width of the edge, frame heights.
    pub soft: f32,
    /// Index into `Compiled::wins`.
    pub win: usize,
}
struct File {
    modified: SystemTime,
    used: u64,
    what: Result<Arc<Track>, String>,
}
/// A mask file that was read; the number is never given twice.
pub(crate) struct Track {
    id: u64,
    masks: MaskTrack,
}
#[derive(Default)]
struct Store {
    files: HashMap<std::path::PathBuf, File>,
    /// By track and frame.
    frames: HashMap<(u64, i64), (u64, Arc<Mask>)>,
    /// Frame that was asked for last, by track.
    last: HashMap<u64, i64>,
    clock: u64,
}
static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
static READING: AtomicBool = AtomicBool::new(false);
/// Reading ahead has ended, whichever way.
struct Done;
impl Drop for Done {
    fn drop(&mut self) {
        READING.store(false, Ordering::Release)
    }
}
fn store() -> parking_lot::MutexGuard<'static, Store> {
    STORE.get_or_init(Default::default).lock()
}

/// Where the mask of an outline is (of the piece with the first frame, when it has no end).
pub fn place(o: &Outline, m: &MediaItem, stream: u32) -> std::path::PathBuf {
    pn_vision::mask::file(m.info.fingerprint, stream, &piece(o, 0))
}
/// The mask of an outline in a media stream, read once and again when its file has changed.
pub(crate) fn track(o: &Outline, media: u64, stream: u32) -> Result<Arc<Track>> {
    let file = pn_vision::mask::file(media, stream, o);
    let Some(modified) = std::fs::metadata(&file).and_then(|m| m.modified()).ok() else {
        bail!("the mask has to be made again (mask op=object)")
    };
    {
        let mut s = store();
        s.clock += 1;
        let now = s.clock;
        if let Some(f) = s.files.get_mut(&file).filter(|f| f.modified == modified) {
            f.used = now;
            return f.what.clone().map_err(|e| anyhow!("{e}"));
        }
    }
    let what = MaskTrack::load(&file, media);
    let mut s = store();
    s.clock += 1;
    let used = s.clock;
    let what = what.map(|masks| Arc::new(Track { id: used, masks })).map_err(|e| format!("{e:#}"));
    s.files.insert(file, File { modified, used, what: what.clone() });
    if s.files.len() > FILES {
        if let Some(old) = s.files.iter().min_by_key(|f| f.1.used).map(|f| f.0.clone()) {
            s.files.remove(&old);
        }
    }
    what.map_err(|e| anyhow!("{e}"))
}
/// Reads the next piece of an outline, when there is one and nobody is reading.
fn ahead(o: Outline, media: u64, stream: u32) {
    let known = |f: &std::path::Path| store().files.contains_key(f);
    if known(&pn_vision::mask::file(media, stream, &o)) || READING.swap(true, Ordering::AcqRel) {
        return;
    }
    sys::spawn("pounce.mattes", sys::Qos::Utility, move || {
        let _done = Done;
        let _ = track(&o, media, stream);
    });
}
/// One frame, unpacked; the next ones are unpacked in the background. None: nothing is there.
fn frame(t: &Arc<Track>, i: i64) -> Option<Arc<Mask>> {
    let id = t.id;
    let (hit, dir) = {
        let mut s = store();
        s.clock += 1;
        let now = s.clock;
        let before = s.last.insert(id, i).unwrap_or(i - 1);
        if s.last.len() > 4 * FILES {
            s.last.clear();
        }
        let hit = s.frames.get_mut(&(id, i)).map(|f| {
            f.0 = now;
            f.1.clone()
        });
        (hit, if i < before { -1 } else { 1 })
    };
    let m = match hit {
        Some(m) => Some(m),
        None => t.masks.get(i).map(|m| keep(id, i, m)),
    };
    let next: Vec<i64> =
        (1..=AHEAD).map(|k| i + dir * k).filter(|k| t.masks.covers(*k) && !store().frames.contains_key(&(id, *k))).collect();
    if !next.is_empty() && !READING.swap(true, Ordering::AcqRel) {
        let t = t.clone();
        sys::spawn("pounce.mattes", sys::Qos::Utility, move || {
            let _done = Done;
            for k in next {
                if let Some(m) = t.masks.get(k) {
                    keep(id, k, m);
                }
            }
        });
    }
    m
}
fn keep(id: u64, i: i64, m: Mask) -> Arc<Mask> {
    let m = Arc::new(m);
    let mut s = store();
    let now = s.clock;
    s.frames.insert((id, i), (now, m.clone()));
    if s.frames.len() > FRAMES {
        if let Some(old) = s.frames.iter().min_by_key(|f| f.1.0).map(|f| *f.0) {
            s.frames.remove(&old);
        }
    }
    m
}
/// Says what is missing with every picture, and writes it to the log once.
fn complain(text: String, info: &mut RenderInfo) {
    static SAID: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();
    let mut said = SAID.get_or_init(Default::default).lock();
    if said.len() > 1000 {
        said.clear();
    }
    if said.insert(hash64(text.as_bytes(), 0)) {
        logw!("mask", "{text}");
    }
    info.warnings.push(text);
}
/// Source frame a prepared layer shows, the nearer one when it is between two.
fn shown(p: &Prepared) -> Option<i64> {
    match &p.src {
        Src::Yuv(f) => Some(match &p.second {
            Some((g, mix)) if *mix > 0.5 => g.index,
            _ => f.index,
        }),
        Src::Rgba { .. } => p.between.map(|(a, b, mix)| if mix > 0.5 { b } else { a }),
        Src::Dst => None,
    }
}
impl Renderer {
    /// Makes the masks of a compiled grade. A mask that cannot be had covers nothing, and says so.
    pub(crate) fn mattes(
        &self,
        cmd: &mut Cmd,
        env: &Env,
        l: &Layer,
        p: &Prepared,
        comp: &mut Compiled,
        info: &mut RenderInfo,
    ) -> Result<()> {
        let list = std::mem::take(&mut comp.matte_files);
        comp.mattes.clear();
        for r in &list {
            match self.matte(cmd, env, l, p, r) {
                Ok(t) => {
                    info.passes += 1;
                    comp.mattes.push(t)
                }
                Err(e) => {
                    complain(format!("outline window: {e:#}"), info);
                    if let Some(w) = comp.wins.get_mut(r.win) {
                        w.r[2] = 0.0;
                    }
                    comp.mattes.push(fx::dummy2())
                }
            }
        }
        comp.matte_files = list;
        Ok(())
    }
    fn matte(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: &Prepared, r: &Request) -> Result<Tex> {
        let m = l.media.as_ref().context("a mask belongs to the picture of a clip; there is none here")?;
        let i = shown(p).context("a mask belongs to the picture of a clip; there is none here")?;
        let whole = r.outline.as_ref().context("no subject was chosen")?;
        let o = &piece(whole, i);
        let t = track(o, m.info.fingerprint, l.clip.stream)?;
        if is_open(whole) && o.last - i < 2 * AHEAD {
            ahead(piece(whole, o.last + 1), m.info.fingerprint, l.clip.stream)
        }
        ensure!(
            (o.first..=o.last).contains(&i),
            "the mask covers frames {} to {}, not {i}; make it for the longer clip (mask op=object)",
            o.first,
            o.last
        );
        let o = &env.plan.opts;
        // where the subject is not seen there is nothing
        let mask = frame(&t, i).unwrap_or_else(|| Arc::new(Mask::empty(8, 8)));
        let tex = env.q.texture_from(mask.w, mask.h, fmt::R8, &mask.v);
        let out = env.q.texture(o.w, o.h, fmt::R16F);
        let set = self.setup(env.plan, l, p, o.w, o.h).context("not visible")?;
        let pso = gpu().compute_pipeline(&self.ext_lib()?, "matte_cs", &set.constants(0))?;
        cmd.compute("matte", |e| {
            e.pipeline(&pso);
            e.data(0, &[set.u]);
            e.data(7, if set.steady.is_empty() { bytemuck::cast_slice(&[0f32; 12]) } else { &set.steady });
            e.tex(0, &tex);
            e.tex(24, &out);
            e.dispatch(o.w as usize, o.h as usize);
        });
        if r.soft <= 0.0 {
            return Ok(out);
        }
        // most of a gaussian step is as wide as the edge
        let sigma = r.soft * 0.25 * o.h as f32;
        fx::blur::gaussian(&mut fx::Ctx::new(cmd, env, l.local_t, env.plan.stages(l).node), &out, sigma, sigma)
    }
}
