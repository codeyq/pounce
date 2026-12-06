//! Frame processors of the system (`pn_vision::apple::processor`) for pictures of clips: between two frames (clip-ai-interpolation), larger (clip-upscale). What this
//! Mac has is asked when it is wanted; where it has none, what Pounce does itself stands there, and that is said.
//!
//! A processor reads finished pictures, so what it needs is drawn by commands of their own and waited for. The player never waits: it shows the fallback.
use super::*;
use pn_gpu::{PixelBuffer, fourcc};
use pn_vision::apple::processor::{self, Processor};
use std::collections::VecDeque;

/// What came of it.
pub(crate) enum Got {
    Here(Tex),
    /// The processor gets ready behind the viewer: what Pounce does itself until then.
    Soon,
    /// Why there is none.
    None(String),
}
/// Frames of a layer and what they are read by: what a processor is given is drawn by this alone, and what it made of it is found by this.
struct Of {
    layer: Layer,
    /// As they were decoded: of fields the ones beside them too.
    frames: Vec<FrameRef>,
    key: crate::identity::Key,
}
impl Of {
    /// None: one of them is not decoded yet.
    fn new(env: &Env, l: &Layer, needs: &[usize]) -> Option<Of> {
        let mut all = needs.to_vec();
        l.woven.iter().filter(|w| needs.contains(&w.need)).filter_map(|w| w.near).for_each(|(a, b)| all.extend([a, b]));
        let frames = all.iter().map(|n| env.frames.frame(&env.plan.needs[*n])).collect::<Option<Vec<_>>>()?;
        let layer = l.read(env.plan, needs);
        let key = crate::identity::of_frames(env.plan, &layer, &all);
        Some(Of { layer, frames, key })
    }
    /// Nothing can be seen through it. (What a sensor saw is developed into another kind of picture.)
    fn opaque(&self) -> bool {
        self.frames.iter().all(opaque)
    }
    /// With what is asked of the processor besides.
    fn key(&self, p: Processor, more: &[u64]) -> (u64, u64) {
        let mut b: Vec<u8> = format!("{} {}", of_this_mac(p), self.key).into_bytes();
        // (which frames they really are: one stands in for another while its own is not there)
        self.frames.iter().for_each(|f| b.extend((Arc::as_ptr(f) as *const u8 as usize).to_le_bytes()));
        more.iter().for_each(|m| b.extend(m.to_le_bytes()));
        (hash64(&b, 21), hash64(&b, 22))
    }
}
/// A picture that was made. The frames are held so that their addresses stay theirs.
struct Kept {
    key: (u64, u64),
    _of: Vec<FrameRef>,
    tex: Tex,
}
static KEPT: parking_lot::Mutex<VecDeque<Kept>> = parking_lot::Mutex::new(VecDeque::new());
const MANY: usize = 6;
const BYTES: u64 = 1 << 30;

fn kept(key: (u64, u64)) -> Option<Tex> {
    KEPT.lock().iter().find(|k| k.key == key).map(|k| k.tex.clone())
}
fn keep(key: (u64, u64), of: Of, tex: &Tex) {
    MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut g = KEPT.lock();
    g.push_back(Kept { key, _of: of.frames, tex: tex.clone() });
    while g.len() > MANY || g.len() > 1 && g.iter().map(|k| k.tex.width() as u64 * k.tex.height() as u64 * 8).sum::<u64>() > BYTES {
        g.pop_front();
    }
}
/// Lets go of everything that was kept.
pub fn forget() {
    KEPT.lock().clear()
}
static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// For tests: how many pictures processors have made.
#[doc(hidden)]
pub fn made() -> u64 {
    MADE.load(std::sync::atomic::Ordering::Relaxed)
}
/// Sizes for which a processor has answered: the first picture of a size takes seconds (its model is loaded), and the viewer does not wait for that.
static WARM: parking_lot::Mutex<Vec<(Processor, u32, u32)>> = parking_lot::Mutex::new(vec![]);
/// The processor can be asked now. None: the viewer shows what Pounce does itself until it is.
fn ready(env: &Env, p: Processor, w: u32, h: u32, info: &mut RenderInfo) -> bool {
    if !env.plan.opts.live || WARM.lock().contains(&(p, w, h)) {
        return true;
    }
    info.complete = false;
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::{AcqRel, Release};
    if !BUSY.swap(true, AcqRel) {
        sys::spawn("pounce.processor.warm", sys::Qos::Utility, move || {
            let of = || -> Result<PixelBuffer> { Ok(PixelBuffer::new(w, h, fourcc(b"RGhA"))?.freeze()) };
            let r = (|| -> Result<()> {
                match p {
                    Processor::Between => {
                        let (fw, fh) = processor::flow_size(w, h)?;
                        let flow = || -> Result<PixelBuffer> { Ok(PixelBuffer::new(fw, fh, MOTION)?.freeze()) };
                        processor::between(&processor::Pair { a: of()?, b: of()?, there: flow()?, back: flow()? }, &[0.5]).map(|_| ())
                    }
                    Processor::Enlarge => processor::enlarge(&of()?).map(|_| ()),
                }
            })();
            if let Err(e) = r {
                logw!("processor", "{e:#}")
            }
            // (whatever came of it: the next picture is told why there is none)
            WARM.lock().push((p, w, h));
            BUSY.store(false, Release)
        });
    }
    false
}
const MOTION: u32 = fourcc(b"2C0h");
/// Size at which a picture of `w` x `h` is worked on: what the recording holds (a proxy less), and no more than the output can show.
fn size(env: &Env, f: &FrameRef, w: f64, h: f64, most: f64) -> (u32, u32) {
    let k = ((f.crop[2] as f64 * f.crop[3] as f64) / (w * h).max(1.0)).sqrt().min(1.0);
    let (mut ow, mut oh) = ((w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32);
    while (ow as f64) > env.plan.opts.w as f64 * most && (oh as f64) > env.plan.opts.h as f64 * most {
        (ow, oh) = (ow.div_ceil(2), oh.div_ceil(2))
    }
    (ow, oh)
}
/// A frame as it is, upright, straight code values, for a processor: drawn and finished.
fn upright(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &FrameRef, w: u32, h: u32) -> Result<pn_gpu::NewPixelBuffer> {
    let b = PixelBuffer::new(w, h, fourcc(b"RGhA"))?;
    still(r, cmd, env, l, f, &b.texture(0, fmt::RGBA16F)?)?;
    Ok(b)
}
/// The same into a texture.
pub(crate) fn still(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &FrameRef, out: &Tex) -> Result<()> {
    static ZERO: pn_gpu::Kept<Tex> = pn_gpu::Kept::new();
    let zero = ZERO.get_or_init(|| gpu().main.texture_from(1, 1, Fmt::RG32Float, &[0; 8]));
    r.warp_frames(cmd, env, l, (f, f, 0.0), [zero, zero, zero], out)
}
pub(crate) fn opaque(f: &FrameRef) -> bool {
    matches!(f.layout, Layout::BiPlanar { .. } | Layout::Bayer { .. })
}
/// The picture between two frames (`need` and `other`; `a`: the first one as it is shown).
#[allow(clippy::too_many_arguments)]
pub(crate) fn between(r: &Renderer, env: &Env, l: &Layer, (need, other): (usize, usize), a: &FrameRef, mix: f32, w: f64, h: f64, info: &mut RenderInfo) -> Result<Got> {
    if env.plan.hurried() {
        return Ok(Got::Soon);
    }
    let Some(of) = Of::new(env, l, &[need, other]) else { return Ok(Got::Soon) };
    if !of.opaque() {
        return Ok(Got::None("the processor has no transparency".into()));
    }
    let (ow, oh) = size(env, a, w, h, 1.5);
    if ow < 64 || oh < 64 {
        return Ok(Got::None(format!("pictures of {ow} x {oh} are too small for it")));
    }
    if let Some(why) = processor::why_not(Processor::Between, ow, oh) {
        return Ok(Got::None(why));
    }
    let k = of.key(Processor::Between, &[mix.to_bits() as u64, ow as u64, oh as u64]);
    if let Some(t) = kept(k) {
        return Ok(Got::Here(t));
    }
    if !ready(env, Processor::Between, ow, oh, info) {
        return Ok(Got::Soon);
    }
    let l = &of.layer;
    let mut cmd = env.q.cmd("for the processor");
    let (mut pics, mut frames) = (vec![], vec![]);
    for n in [need, other] {
        let Some(f) = r.frame(&mut cmd, env, l, n, info)? else { return Ok(Got::Soon) };
        pics.push(upright(r, &mut cmd, env, l, &f, ow, oh)?);
        frames.push(f)
    }
    let (fw, fh) = processor::flow_size(ow, oh)?;
    let motion = [PixelBuffer::new(fw, fh, MOTION)?, PixelBuffer::new(fw, fh, MOTION)?];
    let (ta, tb) = (pics[0].texture(0, fmt::RGBA16F)?, pics[1].texture(0, fmt::RGBA16F)?);
    let (m0, m1) = (motion[0].texture(0, Fmt::RG16Float)?, motion[1].texture(0, Fmt::RG16Float)?);
    let mid = flow::handed(&mut Ctx::new(&mut cmd, env, l.local_t, l.src_space), &ta, &tb, l.clip.flow, (fw, fh), [&m0, &m1], mix)?;
    drop((ta, tb, m0, m1));
    // what optical flow makes of it, for where both frames show the same thing
    let flowed = flow::interpolate(r, &mut cmd, env, l, &frames[0], &frames[1], mix, ow as f64, oh as f64)?;
    cmd.commit().wait()?;
    let mut p = pics.into_iter().chain(motion).map(|p| p.freeze());
    let mut next = || p.next().context("no picture");
    let pair = processor::Pair { a: next()?, b: next()?, there: next()?, back: next()? };
    let out = processor::between(&pair, &[mix])?.pop().context("no picture")?;
    let mut cmd = env.q.cmd("from the processor");
    let (ta, tb, made) = (pair.a.texture(0, fmt::RGBA16F)?, pair.b.texture(0, fmt::RGBA16F)?, out.texture(0, fmt::RGBA16F)?);
    let mut c = Ctx::new(&mut cmd, env, l.local_t, l.src_space);
    let t = match flowed.filter(|f| f.width() == ow && f.height() == oh) {
        Some(f) => flow::joined(&mut c, (&ta, &tb), &made, &mid, &f, mix)?,
        None => enlarge::copied(&mut c, &made)?,
    };
    cmd.commit().wait()?;
    keep(k, of, &t);
    Ok(Got::Here(t))
}
/// The processor takes pictures of at most this size; larger ones go through it in tiles that overlap by so much.
const TILE: (u32, u32) = (1920, 1080);
const LAP: u32 = 32;
/// Where tiles of a side begin.
fn tiles(n: u32, tile: u32) -> Vec<u32> {
    if n <= tile {
        return vec![0];
    }
    let step = tile - 2 * LAP;
    let mut v: Vec<u32> = (0..).map(|i| i * step).take_while(|x| x + tile < n).collect();
    v.push(n - tile);
    v
}
/// A frame of a clip enlarged by the model of the system: by 4, and from there to what is asked for. Tile by tile where it is too large for it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn enlarged(r: &Renderer, env: &Env, l: &Layer, mixed: bool, need: usize, (w, h): (u32, u32), a: &enlarge::Ask, info: &mut RenderInfo) -> Result<Got> {
    if env.plan.hurried() {
        return Ok(Got::Soon);
    }
    if mixed {
        return Ok(Got::None("it works on frames of the recording, not on those between them".into()));
    }
    let (tw, th) = (w.min(TILE.0), h.min(TILE.1));
    if tw < 96 || th < 96 {
        return Ok(Got::None(format!("pictures of {w} x {h} are too small for it")));
    }
    if let Some(why) = processor::why_not(Processor::Enlarge, tw, th) {
        return Ok(Got::None(why));
    }
    let Some(of) = Of::new(env, l, &[need]) else { return Ok(Got::Soon) };
    let enlarge::Ask { k: by, system: _, sharp, noise } = *a;
    let k = of.key(Processor::Enlarge, &[w as u64, h as u64, by as u64, sharp.to_bits() as u64, noise.to_bits() as u64]);
    if let Some(t) = kept(k) {
        return Ok(Got::Here(t));
    }
    if !ready(env, Processor::Enlarge, tw, th, info) {
        return Ok(Got::Soon);
    }
    let l = &of.layer;
    let mut cmd = env.q.cmd("for the processor");
    let Some(f) = r.frame(&mut cmd, env, l, need, info)? else { return Ok(Got::Soon) };
    let whole = env.q.texture(w, h, fmt::RGBA16F);
    still(r, &mut cmd, env, l, &f, &whole)?;
    let whole = enlarge::cleaned(&mut Ctx::new(&mut cmd, env, l.local_t, l.src_space), &whole, a)?;
    // the tiles of it
    let mut parts = vec![];
    for y in tiles(h, th) {
        for x in tiles(w, tw) {
            let b = PixelBuffer::new(tw, th, fourcc(b"RGhA"))?;
            let t = b.texture(0, fmt::RGBA16F)?;
            Ctx::new(&mut cmd, env, l.local_t, l.src_space).pass(&enlarge::M, "en_cut").ins(&[&whole]).u(&[[x as f32, y as f32, 0.0, 0.0]]).into(&[&t])?;
            parts.push((x, y, b))
        }
    }
    cmd.commit().wait()?;
    let n = processor::ENLARGES;
    let out = env.q.texture(w * a.k, h * a.k, fmt::RGBA16F);
    let f = n as f32 / a.k as f32;
    for (x, y, b) in parts {
        let big = processor::enlarge(&b.freeze())?;
        let big = big.texture(0, fmt::RGBA16F)?;
        // the half of an overlap is each one's
        let edge = |at: u32, len: u32, all: u32| (if at == 0 { 0 } else { at + LAP }, if at + len >= all { all } else { at + len - LAP });
        let ((x0, x1), (y0, y1)) = (edge(x, tw, w), edge(y, th, h));
        let k = a.k as f32;
        let u = [[(x * n) as f32, (y * n) as f32, f, 0.0], [x0 as f32 * k, y0 as f32 * k, x1 as f32 * k, y1 as f32 * k]];
        let mut cmd = env.q.cmd("from the processor");
        let mut c = Ctx::new(&mut cmd, env, l.local_t, l.src_space);
        c.pass(&enlarge::M, "en_tile").ins(&[&big]).u(&u).dispatch(&[&out], ((x1 - x0) * a.k) as usize, ((y1 - y0) * a.k) as usize)?;
        cmd.commit().wait()?;
    }
    let mut cmd = env.q.cmd("from the processor");
    let mut c = Ctx::new(&mut cmd, env, l.local_t, l.src_space);
    let out = enlarge::with_model(&mut c, &out, &whole, a)?;
    cmd.commit().wait()?;
    keep(k, of, &out);
    Ok(Got::Here(out))
}

/// What its pictures depend on besides what it sees (part of their key): the system, its algorithm, and whether it is there at all.
pub(crate) fn of_this_mac(p: Processor) -> String {
    match processor::why_not(p, 640, 360) {
        None => format!("{p:?} {}", processor::version(p)),
        Some(_) => format!("{p:?} none"),
    }
}
