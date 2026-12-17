//! Windows that are the outline of a person or thing: masks, read ahead of the playhead, and their frames laid over the picture the way the
//! picture itself is (transform, distortion, stabilisation). The program of a grade then reads them like any other window.
use crate::grade::Compiled;
use crate::layer::{Prepared, Src};
use crate::*;
pub use pn_vision::mask::{depth, piece};
use pn_vision::mask::{Mask, MaskTrack, along, away, is_open};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

/// Masks one program can read.
pub const MAX: usize = 8;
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
    /// What is done to it before that; None: nothing.
    pub(crate) fine: Option<fx::spatial::Finesse>,
    /// What was mended by hand.
    pub paint: Vec<Arc<MaskStroke>>,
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
    pn_vision::mask::file(m.pictured(), stream, &piece(o.in_photo(m.id).as_deref().unwrap_or(o), 0))
}
/// What an effect of a clip goes by, as it is looked for in that clip: in a photo as a photo, and in the way in which somebody had it made again (`Clip::way`; a surface is followed anew by its corners).
pub(crate) fn of_clip(o: Outline, c: &Clip, m: Option<&MediaItem>) -> Outline {
    let o = fx::depth::in_photo(o, m);
    if o.of == OutlineOf::Surface { o } else { Outline { way: c.way, ..o } }
}
/// What the effects of a clip go by and that is found in its recording (how near things are, the sky, faces, a surface, who or what is there): of its effects,
/// and of effects that are nodes (of its own grade or its group's). Whatever the moment. Depth that was recorded has not to be found.
pub fn wanted(p: &Project, c: &Clip) -> Vec<Outline> {
    let recorded = p.media.get(&c.media).is_some_and(|m| m.depth_track().is_some());
    let mut v: Vec<Outline> = vec![];
    let mut add = |kind: &str, set: &ParamSet| {
        let Some(s) = schemas::video_fx(kind) else { return };
        let keyed = ["focus", "what"].into_iter().filter_map(|k| set.keys(k)).flat_map(|k| k.iter().map(|k| k.t).collect::<Vec<_>>());
        for t in std::iter::once(Time::ZERO).chain(keyed) {
            for o in fx::found_in(kind, &fx::P::new(s, set, t)).into_iter().map(|o| of_clip(o, c, p.media.get(&c.media).map(|m| &**m))) {
                if !v.contains(&o) && !(recorded && o.of == OutlineOf::Depth) {
                    v.push(o)
                }
            }
        }
    };
    let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    c.fx.iter().chain(group.iter().flat_map(|g| &g.fx)).for_each(|f| add(&f.kind, &f.params));
    for g in c.grade.iter().chain(group.iter().flat_map(|g| g.pre.iter().chain(&g.post))) {
        g.nodes.iter().filter(|n| n.kind == NodeType::Fx).for_each(|n| add(&n.fx, &n.params))
    }
    v
}
/// Something of a clip goes by how near things are, which has to be guessed.
pub fn by_depth(p: &Project, c: &Clip) -> bool {
    wanted(p, c).iter().any(|o| o.of == OutlineOf::Depth)
}
/// The mask of an outline in a media stream, read once and again when its file has changed.
pub(crate) fn track(o: &Outline, media: u64, stream: u32) -> Result<Arc<Track>> {
    let file = pn_vision::mask::file(media, stream, o);
    let Some(modified) = std::fs::metadata(&file).and_then(|m| m.modified()).ok() else {
        match o.of {
            OutlineOf::Depth => bail!("how near things are has not been guessed yet (mask op=make)"),
            OutlineOf::Sky => bail!("the sky has not been found yet (mask op=make)"),
            OutlineOf::Faces => bail!("the faces have not been found yet (mask op=make)"),
            OutlineOf::Surface => bail!("the surface has not been followed yet (mask op=make)"),
            _ => {}
        }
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
/// Middle of a mask and its size (the root of what it covers), 0..1.
fn lies(m: &Mask) -> Option<([f32; 2], f32)> {
    let (mut s, mut x, mut y) = (0f64, 0f64, 0f64);
    for (i, v) in m.v.iter().enumerate().filter(|v| *v.1 >= 128) {
        s += *v as f64;
        x += *v as f64 * (i as u32 % m.w) as f64;
        y += *v as f64 * (i as u32 / m.w) as f64;
    }
    (s > 0.0).then(|| ([((x / s + 0.5) / m.w as f64) as f32, ((y / s + 0.5) / m.h as f64) as f32], ((s / 255.0) / (m.w * m.h) as f64).sqrt() as f32))
}
/// A mask with the strokes of frame `i` over it. In another frame than its own a stroke lies where the mask went, and is as much larger as that became.
/// `t`: what the mask is of; without one it is made by hand alone.
fn painted(t: Option<&Arc<Track>>, m: &Arc<Mask>, i: i64, strokes: &[&Arc<MaskStroke>], (pw, ph): (u32, u32)) -> Mask {
    let mut out = Mask::clone(m);
    if out.w < 64 {
        // nothing was found here: what is added by hand is all there is
        let long = pw.max(ph).max(1) as f32;
        let k = if t.is_none() { (pn_vision::mask::PHOTO as f32 / long).min(1.0) } else { 960.0 / long };
        out = Mask::empty(((pw as f32 * k).round() as u32).clamp(1, 4096), ((ph as f32 * k).round() as u32).clamp(1, 4096))
    }
    let (w, h) = (out.w as f32, out.h as f32);
    let here = lies(m);
    let mut far: Vec<f32> = vec![];
    for s in strokes.iter().filter(|s| !s.points.is_empty()) {
        let then = t.filter(|_| s.frame != i).and_then(|t| frame(t, s.frame).and_then(|x| lies(&x)));
        let (from, to, k) = match (then, here) {
            (Some(a), Some(b)) => (a.0, b.0, (b.1 / a.1).clamp(0.25, 4.0)),
            _ => ([0.0; 2], [0.0; 2], 1.0),
        };
        let p: Vec<[f32; 2]> = s.points.iter().map(|p| [(to[0] + (p[0] - from[0]) * k) * w, (to[1] + (p[1] - from[1]) * k) * h]).collect();
        let r = (s.radius * k * h).max(0.5);
        // a soft rim, at least as wide as a pixel
        let rim = (r * s.soft).max(1.0);
        // rows and columns that places reach
        let span = |p: &[[f32; 2]], c: usize, most: u32| {
            let edge = |f: fn(f32, f32) -> f32, d: f32| p.iter().map(|p| p[c]).fold(p[0][c], f) + d;
            (edge(f32::min, -r - 1.0).floor().clamp(0.0, most as f32) as usize, edge(f32::max, r + 1.0).ceil().clamp(0.0, most as f32) as usize)
        };
        let ((x0, x1), (y0, y1)) = (span(&p, 0, out.w), span(&p, 1, out.h));
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        // how far every place is from the stroke, piece by piece
        let wide = x1 - x0;
        far.clear();
        far.resize(wide * (y1 - y0), f32::MAX);
        let one = [p[0], p[0]];
        // (where it was pressed less it is as if it were farther away)
        let less = |i: usize| s.press.get(i).map_or(0.0, |k| r * (1.0 - k));
        // (it stopped at the edges of the picture that it was painted in)
        let kept = pn_vision::mask::Kept::read(&s.kept).filter(|_| s.frame == i);
        let pressed = !s.press.is_empty();
        for (n, s) in p.windows(2).chain((p.len() == 1).then_some(&one[..])).enumerate() {
            let ((a, b), (c, d)) = (span(s, 0, out.w), span(s, 1, out.h));
            let (l0, l1) = if pressed { (less(n), less((n + 1).min(p.len() - 1))) } else { (0.0, 0.0) };
            for y in c..d {
                for x in a..b {
                    let v = &mut far[(y - y0) * wide + x - x0];
                    let q = [x as f32 + 0.5, y as f32 + 0.5];
                    let d = away(q, s[0], s[1]);
                    *v = v.min(if pressed { d + l0 + (l1 - l0) * along(q, s[0], s[1]) } else { d })
                }
            }
        }
        for (n, d) in far.iter().enumerate().filter(|d| *d.1 < r + 1.0) {
            let c = ((r - d) / rim + if rim <= 1.0 { 0.5 } else { 0.0 }).clamp(0.0, 1.0);
            let c = c * s.flow * kept.as_ref().map_or(1.0, |k| k.at([(x0 + n % wide) as f32 / w + 0.5 / w, (y0 + n / wide) as f32 / h + 0.5 / h]));
            let v = &mut out.v[(y0 + n / wide) * out.w as usize + x0 + n % wide];
            let was = *v as f32;
            *v = (was + (if s.erase { 0.0 } else { 255.0 } - was) * c).round() as u8
        }
    }
    out
}
/// Painted masks that were shown last: a photo is drawn again with every move of a slider, its strokes are as they were.
fn painted_once(key: u64, make: impl FnOnce() -> Mask) -> Arc<Mask> {
    static LAST: Mutex<Vec<(u64, Arc<Mask>)>> = Mutex::new(vec![]);
    if let Some(m) = LAST.lock().iter().find(|x| x.0 == key).map(|x| x.1.clone()) {
        return m;
    }
    let m = Arc::new(make());
    let mut v = LAST.lock();
    v.insert(0, (key, m.clone()));
    v.truncate(8);
    m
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
    /// What lays a mask over the frame depends on how the picture lies (a lens, a stabilisation) and on nothing else of a layer.
    fn matte_pso(&self, bits: u32) -> Result<ComputePso> {
        use crate::layer::bit;
        let c = [0, 1, 2, 3, 4, 5].map(|i| (i, Const::Uint(0))).into_iter().chain([(6, Const::Uint(bits & (bit::DISTORT | bit::STEADY | bit::TURNED)))]);
        gpu().compute_pipeline(&self.ext_lib()?, "matte_cs", &c.collect::<Vec<_>>())
    }
    /// The usual one, ahead of its first use.
    pub(crate) fn warm_mattes(&self) -> Result<()> {
        self.matte_pso(0).map(|_| ())
    }
    /// How near everything in the picture of a layer is, over the frame, 1 what is nearest: the guess of its recording. None: there is none, which is said.
    pub(crate) fn depth(&self, cmd: &mut Cmd, env: &Env, l: &Layer, info: &mut RenderInfo) -> Result<Option<Tex>> {
        self.laid(cmd, env, l, pn_vision::mask::depth(), "depth", info)
    }
    /// What was found in the recording of a layer, over the frame (R16F). None: it is not there, which is said.
    pub(crate) fn laid(&self, cmd: &mut Cmd, env: &Env, l: &Layer, o: Outline, name: &str, info: &mut RenderInfo) -> Result<Option<Tex>> {
        let p = match l.content {
            // (of two that are mixed the one that is more to be seen)
            Content::Frame { need, blend } => {
                let n = blend.filter(|b| b.1 > 0.5).map_or(need, |b| b.0);
                match self.prepare_frame(cmd, env, l, n, None, info)? {
                    Some(p) => p,
                    None => return Ok(None),
                }
            }
            _ => {
                complain(if name == "depth" { "depth: it is guessed of a recording; what is shown here is none".into() } else { format!("{name}: it is found in a recording; what is shown here is none") }, info);
                return Ok(None);
            }
        };
        if let Some((n, far)) = l.deep.filter(|_| o.of == OutlineOf::Depth) {
            let Some(f) = env.frames.frame(&env.plan.needs[n]) else {
                info.complete = false;
                return Ok(None);
            };
            return match self.recorded_depth(cmd, env, l, &p, &f, far) {
                Ok(t) => Ok(Some(t)),
                Err(e) => {
                    complain(format!("depth: {e:#}"), info);
                    Ok(None)
                }
            };
        }
        let o = if o.of == OutlineOf::Surface { o } else { Outline { way: l.clip.way, ..o } };
        let r = Request { outline: Some(o), soft: 0.0, fine: None, paint: vec![], win: 0 };
        match self.matte(cmd, env, l, &p, &r) {
            Ok(t) => Ok(Some(t)),
            Err(e) => {
                // (of a window it is made by hand; what an effect goes by is found with the rest of it)
                let e = format!("{e:#}").replace("the mask has to be made again (mask op=object)", "who and what is in the picture has not been found yet (mask op=make)");
                complain(format!("{name}: {e}"), info);
                Ok(None)
            }
        }
    }
    /// The depth that was recorded beside a picture, as it lies over the frame: 1 is nearest. It is turned as the picture is.
    fn recorded_depth(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: &Prepared, f: &pn_media::FrameRef, far: bool) -> Result<Tex> {
        let t = f.planes.first().context("no picture")?;
        ensure!(matches!(f.layout, Layout::BiPlanar { .. }), "the recorded depth is no plain picture");
        // brightness of 8 bits, or of ten in the upper bits of sixteen
        let (black, span) = if f.color.full_range { (0.0, 1.0) } else { (16.0 / 255.0, 219.0 / 255.0) };
        let turn = crate::layer::orientation_of(l, p);
        let (w, h) = (f.crop[2].max(1.0), f.crop[3].max(1.0));
        let (uw, uh) = if turn & 1 == 1 { (h, w) } else { (w, h) };
        let rows = [[black, 1.0 / span, far as u8 as f32, turn as f32], [f.crop[0], f.crop[1], w, h]];
        let near = fx::depth::nearness(&mut fx::Ctx::new(cmd, env, l.local_t, env.plan.stages(l).node), t, rows, uw as u32, uh as u32)?;
        self.over_frame(cmd, env, l, p, &near)
    }
    /// A map of a picture, as it lies over the frame.
    fn over_frame(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: &Prepared, tex: &Tex) -> Result<Tex> {
        let o = &env.plan.opts;
        let out = env.q.texture(o.w, o.h, fmt::R16F);
        let mut set = self.setup(env.plan, l, p, o.w, o.h).context("not visible")?;
        // (a program reads them by places of the frame: all of it, also where a part is drawn)
        (set.u.stay_soft[2], set.u.stay_soft[3]) = (0.0, 0.0);
        let pso = self.matte_pso(set.bits)?;
        cmd.compute("matte", |e| {
            e.pipeline(&pso);
            e.data(0, &[set.u]);
            e.data(7, if set.steady.is_empty() { bytemuck::cast_slice(&[0f32; 12]) } else { &set.steady });
            e.tex(0, tex);
            e.tex(24, &out);
            e.dispatch(o.w as usize, o.h as usize);
        });
        Ok(out)
    }
    /// Numbers that were found in the recording of a layer for the frame that it shows (or the two that it lies between, and how far). Some((what, None)): there are
    /// none for that frame. None: they are not there, which is said.
    pub(crate) fn numbers(&self, env: &Env, l: &Layer, o: &Outline, name: &str, info: &mut RenderInfo) -> Option<Vec<(f32, Option<Arc<Mask>>)>> {
        let Content::Frame { need, blend } = l.content else {
            complain(format!("{name}: it is found in a recording; what is shown here is none"), info);
            return None;
        };
        let m = l.media.as_ref()?;
        let o = &if o.of == OutlineOf::Surface { o.clone() } else { Outline { way: l.clip.way, ..o.clone() } };
        let mut list = vec![(need, 1.0)];
        if let Some((b, k)) = blend {
            list = vec![(need, 1.0 - k), (b, k)]
        }
        let mut out = vec![];
        for (n, k) in list.into_iter().filter(|x| x.1 > 0.01) {
            let Some(f) = env.frames.frame(&env.plan.needs[n]) else {
                info.complete = false;
                return None;
            };
            let of = || -> Result<Option<Arc<Mask>>> {
                let piece = piece(o, f.index);
                let t = track(&piece, m.pictured(), l.clip.stream)?;
                ensure!((piece.first..=piece.last).contains(&f.index), "what was found covers frames {} to {}, not {}: make it again for the longer clip (mask op=make)", piece.first, piece.last, f.index);
                Ok(frame(&t, f.index))
            };
            match of() {
                Ok(x) => out.push((k, x)),
                Err(e) => {
                    complain(format!("{name}: {e:#}"), info);
                    return None;
                }
            }
        }
        Some(out)
    }
    fn matte(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: &Prepared, r: &Request) -> Result<Tex> {
        let m = l.media.as_ref().context("a mask belongs to the picture of a clip; there is none here")?;
        let i = shown(p).context("a mask belongs to the picture of a clip; there is none here")?;
        let paint: Vec<&Arc<MaskStroke>> = r.paint.iter().filter(|s| (s.first..=s.last).contains(&i) && (s.media == 0 || s.media == m.id)).collect();
        // who is meant is not in this photo: nothing is there, and nothing is missing
        let whole = r.outline.as_ref().map(|o| o.in_photo(m.id));
        let (t, mut mask) = match whole.as_ref().map(Option::as_deref) {
            Some(None) => (None, Arc::new(Mask::empty(8, 8))),
            Some(Some(whole)) => {
                let o = &piece(whole, i);
                let t = track(o, m.pictured(), l.clip.stream)?;
                if is_open(whole) && o.last - i < 2 * AHEAD {
                    ahead(piece(whole, o.last + 1), m.pictured(), l.clip.stream)
                }
                ensure!(
                    (o.first..=o.last).contains(&i),
                    "the mask covers frames {} to {}, not {i}; make it for the longer clip (mask op=object)",
                    o.first,
                    o.last
                );
                // where the subject is not seen there is nothing
                let mask = frame(&t, i).unwrap_or_else(|| Arc::new(Mask::empty(8, 8)));
                (Some(t), mask)
            }
            // made by a brush alone, here or in another picture
            None => {
                ensure!(!r.paint.is_empty(), "no subject was chosen");
                (None, Arc::new(Mask::empty(8, 8)))
            }
        };
        if !paint.is_empty() {
            let size = m.info.video.get(l.clip.stream as usize).or(m.info.video.first()).map_or((1920, 1080), |v| (v.width.max(1), v.height.max(1)));
            let mut key = hash64(&[t.as_ref().map_or(0, |t| t.id), m.id, i as u64, size.0 as u64, size.1 as u64].map(u64::to_le_bytes).concat(), 7);
            for s in &paint {
                key = hash64(s.kept.as_bytes(), hash64(bytemuck::cast_slice(&s.press), key));
                key = hash64(bytemuck::cast_slice(&s.points), hash64(&[s.erase as u64, s.radius.to_bits() as u64, s.soft.to_bits() as u64, s.flow.to_bits() as u64, s.frame as u64].map(u64::to_le_bytes).concat(), key))
            }
            mask = painted_once(key, || painted(t.as_ref(), &mask, i, &paint, size))
        }
        let tex = env.q.texture_from(mask.w, mask.h, fmt::R8, &mask.v);
        let out = self.over_frame(cmd, env, l, p, &tex)?;
        let out = match &r.fine {
            Some(f) => fx::spatial::matte(&mut fx::Ctx::new(cmd, env, l.local_t, env.plan.stages(l).node), &out, f)?,
            None => out,
        };
        if r.soft <= 0.0 {
            return Ok(out);
        }
        // most of a gaussian step is as wide as the edge
        let sigma = r.soft * 0.25 * env.plan.opts.h as f32;
        fx::blur::gaussian(&mut fx::Ctx::new(cmd, env, l.local_t, env.plan.stages(l).node), &out, sigma, sigma)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A stroke is as wide at each place as it was pressed there (ui-touch); where nothing is said of it, all of it everywhere.
    #[test]
    fn a_stroke_is_as_wide_as_it_was_pressed() {
        let none = Arc::new(Mask::empty(8, 8));
        let line = |press: Vec<f32>| {
            let s = Arc::new(MaskStroke { radius: 0.1, soft: 0.0, points: vec![[0.2, 0.5], [0.5, 0.5], [0.8, 0.5]], press, last: 9, ..Default::default() });
            let m = painted(None, &none, 0, &[&s], (400, 200));
            // how many rows are covered at a share of the width
            move |x: f32| (0..m.h).filter(|y| m.v[(y * m.w + (x * m.w as f32) as u32) as usize] >= 128).count() as f32 / m.h as f32
        };
        let (full, pressed, dot) = (line(vec![]), line(vec![0.25, 0.5, 1.0]), line(vec![1.0, 1.0, 1.0]));
        for x in [0.2, 0.35, 0.5, 0.8] {
            assert!((full(x) - 0.2).abs() < 0.02 && (dot(x) - full(x)).abs() < 1e-6, "{x}: {} {}", full(x), dot(x));
        }
        // half of it, and twice half of it
        let of = |n: usize| {
            let s = Arc::new(MaskStroke { radius: 0.1, soft: 0.0, flow: 0.5, points: vec![[0.2, 0.5], [0.8, 0.5]], last: 9, ..Default::default() });
            let m = painted(None, &none, 0, &vec![&s; n], (400, 200));
            m.v[(m.h / 2 * m.w + m.w / 2) as usize]
        };
        assert_eq!((of(1), of(2)), (128, 192));
        for (x, w) in [(0.2, 0.05), (0.35, 0.075), (0.5, 0.1), (0.65, 0.15), (0.8, 0.2)] {
            assert!((pressed(x) - w).abs() < 0.021, "{x}: {} and not {w}", pressed(x));
        }
    }
}
