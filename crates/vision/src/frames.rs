//! Frame access: working-size pictures of any frame range of a source, decoded, reduced on the GPU and read back in batches.
use crate::image::{Gray, Pyramid};
use pn_base::*;
use pn_color::{ColorSpace, Drt, DrtParams, Transfer};
use pn_gpu::{Buf, Cmd, ComputePso, Fence, Lib, PixelBuffer, Samp, Tex, autorelease, fourcc, gpu};
use pn_media::{Ask, FrameColor, FrameRef, Layout, Priority, Ticket, VideoFrame, VideoSource};
use pn_model::MediaItem;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Progress and cancellation of a long job. Both are called on the thread that started the job.
#[derive(Copy, Clone)]
pub struct Ctl<'a> {
    /// 0..1
    pub progress: &'a dyn Fn(f64),
    pub cancelled: &'a dyn Fn() -> bool,
}
impl Ctl<'_> {
    /// Nobody watches, nobody cancels.
    pub const NONE: Ctl<'static> = Ctl { progress: &|_| {}, cancelled: &|| false };
    pub fn check(&self) -> Result<()> {
        ensure!(!(self.cancelled)(), "cancelled");
        Ok(())
    }
}

/// How colors leave the decoder.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum View {
    /// Code values of the source (camera raw: linear light, as developed).
    Code,
    /// What a viewer would see: the source space rendered to sRGB. Detectors expect this.
    Display(ColorSpace),
}
/// Pictures to produce per frame. Sizes are the longest side in pixels; pictures are upright, square-pixel and never enlarged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Want {
    /// (longest side, pyramid levels)
    pub luma: Option<(u32, usize)>,
    /// BGRA8.
    pub picture: Option<(u32, View)>,
    /// Half-float RGBA, not clamped.
    pub pixels: Option<(u32, View)>,
}
impl Want {
    pub fn luma(max: u32, levels: usize) -> Want {
        Want { luma: Some((max, levels)), ..Default::default() }
    }
    pub fn picture(max: u32, v: View) -> Want {
        Want { picture: Some((max, v)), ..Default::default() }
    }
    pub fn pixels(max: u32, v: View) -> Want {
        Want { pixels: Some((max, v)), ..Default::default() }
    }
}
/// Which frames, in which order: `first`, then towards `last` (inclusive) in steps; backwards when last < first.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub first: i64,
    pub last: i64,
    pub step: u32,
}
impl Order {
    pub fn all(src: &dyn VideoSource) -> Order {
        Order { first: 0, last: src.frame_count() - 1, step: 1 }
    }
    pub fn new(first: i64, last: i64) -> Order {
        Order { first, last, step: 1 }
    }
    pub fn every(self, step: u32) -> Order {
        Order { step: step.max(1), ..self }
    }
    fn dir(&self) -> i64 {
        if self.last < self.first { -1 } else { 1 }
    }
    pub fn len(&self) -> usize {
        ((self.last - self.first).abs() / self.step.max(1) as i64 + 1) as usize
    }
    pub fn is_empty(&self) -> bool {
        false
    }
    fn at(&self, k: usize) -> i64 {
        self.first + self.dir() * k as i64 * self.step.max(1) as i64
    }
}
/// BGRA8 picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}
impl Picture {
    pub fn from_rgb(w: u32, h: u32, rgb: &[u8]) -> Picture {
        Picture { w, h, bgra: rgb.as_chunks::<3>().0.iter().flat_map(|c| [c[2], c[1], c[0], 255]).collect() }
    }
    pub fn rgb(&self) -> Vec<u8> {
        self.bgra.as_chunks::<4>().0.iter().flat_map(|c| [c[2], c[1], c[0]]).collect()
    }
    /// Part of the picture, pixels clamped to the border.
    pub fn crop(&self, b: &crate::geom::Box2) -> Picture {
        let (x0, y0) = ((b.x * self.w as f32).floor() as i64, (b.y * self.h as f32).floor() as i64);
        let (w, h) = ((b.w * self.w as f32).ceil().max(1.0) as u32, (b.h * self.h as f32).ceil().max(1.0) as u32);
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as i64 {
            let row = (y0 + y).clamp(0, self.h as i64 - 1) as usize * self.w as usize;
            for x in 0..w as i64 {
                let o = (row + (x0 + x).clamp(0, self.w as i64 - 1) as usize) * 4;
                bgra.extend_from_slice(&self.bgra[o..o + 4]);
            }
        }
        Picture { w, h, bgra }
    }
    /// The same no larger than this along its longer side: each point is the mean of those that it stands for.
    pub fn shrunk(self, max: u32) -> Picture {
        let (w, h) = fit_size(self.w, self.h, max);
        if (w, h) == (self.w, self.h) {
            return self;
        }
        let part = |i: u32, n: u32, of: u32| { let a = (i as u64 * of as u64 / n as u64) as usize; (a, ((i as u64 + 1) * of as u64 / n as u64) as usize) };
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let (y0, y1) = part(y, h, self.h);
            for x in 0..w {
                let (x0, x1) = part(x, w, self.w);
                let mut sum = [0u32; 4];
                for r in y0..y1.max(y0 + 1) {
                    let o = (r * self.w as usize + x0) * 4;
                    for c in self.bgra[o..o + (x1 - x0).max(1) * 4].as_chunks::<4>().0 {
                        (0..4).for_each(|k| sum[k] += c[k] as u32)
                    }
                }
                let n = ((y1 - y0).max(1) * (x1 - x0).max(1)) as u32;
                bgra.extend(sum.map(|v| ((v + n / 2) / n) as u8))
            }
        }
        Picture { w, h, bgra }
    }
    /// Shared buffer for the system frameworks.
    pub(crate) fn buffer(&self) -> Result<PixelBuffer> {
        ensure!(self.w > 0 && self.h > 0 && self.bgra.len() == (self.w * self.h * 4) as usize, "picture size mismatch");
        let mut pb = PixelBuffer::new(self.w, self.h, fourcc(b"BGRA"))?;
        let line = self.w as usize * 4;
        pb.map_write(0, |d, bpr| {
            for (o, i) in d.chunks_mut(bpr).zip(self.bgra.chunks(line)) {
                o[..line].copy_from_slice(i);
            }
        })?;
        Ok(pb.freeze())
    }
    pub fn luma(&self) -> Gray {
        let px = self
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| ((c[0] as f32 * 0.0722 + c[1] as f32 * 0.7152 + c[2] as f32 * 0.2126) * 257.0).round() as u16)
            .collect();
        Gray::new(self.w as usize, self.h as usize, px)
    }
}
/// RGB picture for measurements.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub px: Vec<[f32; 3]>,
}
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub index: i64,
    pub pts: Time,
    pub luma: Option<Arc<Pyramid>>,
    pub picture: Option<Picture>,
    pub pixels: Option<Pixels>,
    /// Not what was shot: the data is damaged and something stands in.
    pub concealed: bool,
}

// ------------------------------------------------------------------ reading
const BATCH: usize = 4;
/// Frames decoded ahead.
const WINDOW: usize = 12;

/// Delivers the frames of `order` one after the other to `each` (on the calling thread) until it returns false, while decoding and reduction
/// run ahead. Frames whose data is damaged (a neighbour stands in for them) are left out: what is measured is what was shot.
pub fn read(src: &Arc<dyn VideoSource>, order: Order, want: &Want, ctl: &Ctl, mut each: impl FnMut(Frame) -> Result<bool>) -> Result<()> {
    read_all(src, order, want, ctl, |f| if f.concealed { Ok(true) } else { each(f) })
}
/// The same with every frame, for work that keeps count; `Frame::concealed` tells which ones are not what was shot.
pub fn read_all(
    src: &Arc<dyn VideoSource>,
    order: Order,
    want: &Want,
    ctl: &Ctl,
    mut each: impl FnMut(Frame) -> Result<bool>,
) -> Result<()> {
    let n = src.frame_count();
    ensure!(n > 0, "the source has no frames");
    ensure!((0..n).contains(&order.first) && (0..n).contains(&order.last), "frames {}..{} are outside 0..{n}", order.first, order.last);
    let total = order.len();
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let (tx, rx) = crossbeam_channel::bounded::<Result<Frame>>(6);
        let (decoded, pictures) = crossbeam_channel::bounded::<Result<Vec<FrameRef>>>(1);
        let (stop, want) = (&stop, &want);
        s.spawn(move || {
            sys::set_thread_qos(sys::Qos::UserInitiated);
            if let Err(e) = decode(src, order, stop, &decoded) {
                let _ = decoded.send(Err(e));
            }
        });
        s.spawn(move || {
            sys::set_thread_qos(sys::Qos::UserInitiated);
            if let Err(e) = reduce(src.as_ref(), want, stop, pictures, &tx) {
                let _ = tx.send(Err(e));
            }
        });
        let mut done = 0;
        let r = (|| -> Result<()> {
            while done < total {
                ctl.check()?;
                let f = match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(f) => f?,
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
                    Err(_) => bail!("frame reader stopped"),
                };
                done += 1;
                let go = each(f)?;
                (ctl.progress)(done as f64 / total as f64);
                if !go {
                    break;
                }
            }
            Ok(())
        })();
        stop.store(true, Relaxed);
        drop(rx);
        r
    })
}
/// One frame.
pub fn grab(src: &Arc<dyn VideoSource>, i: i64, want: &Want) -> Result<Frame> {
    let f = src.get(i)?;
    autorelease(|| {
        let mut cmd = gpu().background.cmd("vision.grab");
        let job = encode(&mut cmd, src.as_ref(), &f, want)?;
        cmd.commit().wait()?;
        Ok(job.collect())
    })
}
/// The frames of `order`, as frames that must be had: never dropped for what somebody looks at meanwhile, and never in its way.
fn decode(
    src: &Arc<dyn VideoSource>,
    order: Order,
    stop: &AtomicBool,
    out: &crossbeam_channel::Sender<Result<Vec<FrameRef>>>,
) -> Result<()> {
    // ids far away from clip ids, which name the playback streams
    static NEXT: AtomicU64 = AtomicU64::new(0x5649_5300_0000_0000);
    struct Ahead<'a>(&'a dyn VideoSource, u64);
    impl Drop for Ahead<'_> {
        fn drop(&mut self) {
            self.0.hint_as(Priority::Background, self.1, 0, 0, 0, 1)
        }
    }
    let ahead = Ahead(src.as_ref(), NEXT.fetch_add(1, Relaxed));
    let ask = Ask { prio: Priority::Background, limit: PATIENCE, stop: Some(&|| stop.load(Relaxed)) };
    let total = order.len();
    for from in (0..total).step_by(BATCH) {
        let now: Vec<i64> = (from..(from + BATCH).min(total)).map(|k| order.at(k)).collect();
        src.hint_as(Priority::Background, ahead.1, now[0], order.dir() as i32, WINDOW as u32, order.step.max(1));
        let list: Vec<(Arc<dyn VideoSource>, i64)> = now.iter().map(|i| (src.clone(), *i)).collect();
        let mut frames = vec![];
        for (i, r) in now.iter().zip(pn_media::need(&list, &ask)) {
            if stop.load(Relaxed) {
                return Ok(());
            }
            frames.push(r.with_context(|| format!("frame {i}"))?)
        }
        if out.send(Ok(frames)).is_err() {
            return Ok(());
        }
    }
    Ok(())
}
/// What a batch of frames may take: a disk that has to wake up, a machine that is busy.
const PATIENCE: Duration = Duration::from_secs(60);
fn reduce(
    src: &dyn VideoSource,
    want: &Want,
    stop: &AtomicBool,
    frames: crossbeam_channel::Receiver<Result<Vec<FrameRef>>>,
    out: &crossbeam_channel::Sender<Result<Frame>>,
) -> Result<()> {
    let mut flying: std::collections::VecDeque<(Vec<Job>, Fence)> = Default::default();
    let deliver = |(jobs, fence): (Vec<Job>, Fence)| -> Result<bool> {
        fence.wait()?;
        Ok(jobs.into_iter().all(|j| out.send(Ok(j.collect())).is_ok()))
    };
    let mut end = Ok(());
    for batch in frames {
        if stop.load(Relaxed) {
            return Ok(());
        }
        let batch = match batch {
            Ok(b) => b,
            // after everything before it
            Err(e) => {
                end = Err(e);
                break;
            }
        };
        flying.push_back(autorelease(|| -> Result<(Vec<Job>, Fence)> {
            let mut cmd = gpu().background.cmd("vision.frames");
            let jobs = batch.iter().map(|f| encode(&mut cmd, src, f, want)).collect::<Result<Vec<_>>>()?;
            Ok((jobs, cmd.commit()))
        })?);
        if flying.len() > 1 && !deliver(flying.pop_front().unwrap())? {
            return Ok(());
        }
    }
    for b in flying {
        if !deliver(b)? {
            return Ok(());
        }
    }
    end
}

// ------------------------------------------------------------------ GPU reduction
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct P {
    crop: [f32; 4],
    range: [f32; 4],
    m: [[f32; 4]; 3],
    gain: [f32; 4],
    levels: [f32; 4],
    out: [u32; 2],
    kind: u32,
    turns: u32,
    mirror: u32,
    premultiplied: u32,
    taps: u32,
    pattern: u32,
    lut: u32,
    offset: u32,
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct H {
    from: [u32; 2],
    to: [u32; 2],
    src: u32,
    dst: u32,
}
struct Shaders {
    luma: ComputePso,
    half: ComputePso,
    bgra: ComputePso,
    rgba: ComputePso,
}
fn shaders() -> Result<&'static Shaders> {
    static S: pn_gpu::Kept<std::result::Result<Shaders, String>> = pn_gpu::Kept::new();
    S.get_or_init(|| {
        (|| -> Result<Shaders> {
            let lib: Lib = gpu().compile("vision.frames", include_str!("shaders/frames.metal"))?;
            let p = |n: &str| gpu().compute_pipeline(&lib, n, &[]);
            Ok(Shaders { luma: p("luma")?, half: p("half_size")?, bgra: p("bgra")?, rgba: p("rgba")? })
        })()
        .map_err(|e| format!("{e:#}"))
    })
    .as_ref()
    .map_err(|e| anyhow!("{e}"))
}
/// (luma scale, luma offset, chroma scale, chroma offset) turning sampled values into Y in 0..1 and C in -0.5..0.5.
fn range(bits: u8, full: bool) -> [f32; 4] {
    let n = bits.clamp(8, 16) as f64;
    let code = if bits <= 8 { 255. } else { 65535. / 2f64.powf(16. - n) };
    let v = if full {
        let m = 2f64.powf(n) - 1.;
        [code / m, 0., code / m, -2f64.powf(n - 1.) / m]
    } else {
        let s = 2f64.powf(n - 8.);
        [code / (219. * s), -16. / 219., code / (224. * s), -128. / 224.]
    };
    v.map(|x| x as f32)
}
/// Rows of the (Y, Cb, Cr) -> RGB matrix for an H.273 matrix code.
fn ycc(matrix: u16) -> [[f32; 4]; 3] {
    let (kr, kb): (f64, f64) = match matrix {
        5 | 6 => (0.299, 0.114),
        7 => (0.212, 0.087),
        9 | 10 => (0.2627, 0.0593),
        _ => (0.2126, 0.0722),
    };
    let kg = 1. - kr - kb;
    [[1., 0., 2. * (1. - kr), 0.], [1., -2. * kb * (1. - kb) / kg, -2. * kr * (1. - kr) / kg, 0.], [1., 2. * (1. - kb), 0., 0.]]
        .map(|r| r.map(|x| x as f32))
}
/// Working size of a w x h picture whose longest side may be `max`.
pub fn fit_size(w: u32, h: u32, max: u32) -> (u32, u32) {
    let s = (max.max(16) as f64 / w.max(h).max(1) as f64).min(1.0);
    (((w as f64 * s).round() as u32).max(1), ((h as f64 * s).round() as u32).max(1))
}
/// Camera code values -> sRGB as a table; cached per color space.
fn view_table(s: ColorSpace) -> Tex {
    static T: pn_gpu::Kept<Mutex<HashMap<ColorSpace, Tex>>> = pn_gpu::Kept::new();
    let mut g = T.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    g.entry(s)
        .or_insert_with(|| {
            const N: usize = 33;
            let srgb = ColorSpace { gamut: pn_color::Gamut::Rec709, tf: Transfer::Srgb };
            let drt = if s.scene_referred() || s.tf == Transfer::Pq { Drt::Pounce } else { Drt::None };
            let d = DrtParams::new(drt, s.gamut, srgb, 100.0);
            let log = |u: f64| if u <= 0.155251141552511 { (u - 0.0729055341958355) / 10.5402377416545 } else { (u * 17.52 - 9.72).exp2() };
            let mut t = Vec::with_capacity(N * N * N);
            for b in 0..N {
                for g in 0..N {
                    for r in 0..N {
                        let u = [r, g, b].map(|v| v as f64 / (N - 1) as f64);
                        let lin = if s.tf == Transfer::Linear { u.map(log) } else { u.map(|v| s.tf.decode(v)) };
                        let o = d.apply(lin);
                        t.push([o[0] as f32, o[1] as f32, o[2] as f32, 1.0]);
                    }
                }
            }
            gpu().background.texture3d([N as u32; 3], &t)
        })
        .clone()
}
struct LumaJob {
    buf: Buf,
    /// (w, h, first element) per level
    levels: Vec<(u32, u32, u32)>,
}
/// Pictures of one frame on their way back from the GPU.
struct Job {
    index: i64,
    pts: Time,
    luma: Option<LumaJob>,
    picture: Option<(Buf, u32, u32)>,
    pixels: Option<(Buf, u32, u32)>,
    concealed: bool,
}
impl Job {
    /// The GPU must be done.
    fn collect(self) -> Frame {
        let luma = self.luma.map(|l| {
            let levels = l
                .levels
                .iter()
                .map(|(w, h, o)| Gray::new(*w as usize, *h as usize, l.buf.read::<u16>(*o as usize * 2, (w * h) as usize)))
                .collect();
            Arc::new(Pyramid { levels })
        });
        let picture = self.picture.map(|(b, w, h)| Picture { w, h, bgra: b.read::<u8>(0, (w * h * 4) as usize) });
        let pixels = self.pixels.map(|(b, w, h)| Pixels {
            w,
            h,
            px: b.read::<[half::f16; 4]>(0, (w * h) as usize).into_iter().map(|p| [p[0].to_f32(), p[1].to_f32(), p[2].to_f32()]).collect(),
        });
        Frame { index: self.index, pts: self.pts, luma, picture, pixels, concealed: self.concealed }
    }
}
fn encode(cmd: &mut Cmd, src: &dyn VideoSource, f: &VideoFrame, want: &Want) -> Result<Job> {
    let sh = shaders()?;
    let q = &gpu().background;
    let info = src.info();
    let turns = (info.rotation / 90 % 4) as u32;
    let par = if info.par > 0.0 { info.par } else { 1.0 };
    // upright display size; the container's size is trusted only when it has one
    let (dw, dh) = ((f.crop[2] as f64 * par).round().max(1.0) as u32, f.crop[3].max(1.0) as u32);
    let (dw, dh) = if turns % 2 == 1 { (dh, dw) } else { (dw, dh) };
    let mut base = P {
        crop: f.crop,
        range: range(8, true),
        m: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        gain: f.color.raw_gain,
        levels: [f.color.raw_levels[0], f.color.raw_levels[1], 0., 0.],
        out: [0; 2],
        kind: 2,
        turns,
        mirror: info.mirrored as u32,
        premultiplied: f.color.premultiplied as u32,
        taps: 1,
        pattern: 0,
        lut: 0,
        offset: 0,
    };
    match f.layout {
        Layout::BiPlanar { bits, .. } | Layout::BiPlanarAlpha { bits, .. } => {
            base.kind = matches!(f.layout, Layout::BiPlanarAlpha { .. }) as u32;
            base.range = range(bits, f.color.full_range);
            base.m = ycc(f.color.matrix);
        }
        Layout::Rgba => {}
        Layout::Bayer { pattern } => {
            base.kind = 3;
            base.pattern = pattern as u32;
            let m = f.color.raw_matrix;
            base.m = [[m[0], m[1], m[2], 0.], [m[3], m[4], m[5], 0.], [m[6], m[7], m[8], 0.]];
        }
    }
    let sized = |max: u32, mut p: P| {
        let (w, h) = fit_size(dw, dh, max);
        let shrink = dw.max(dh) as f32 / w.max(h) as f32;
        // a bilinear sample already averages two pixels exactly at even ratios
        let even = (shrink * 0.5).round();
        p.taps = (if even >= 1.0 && (shrink - even * 2.0).abs() < 0.01 { even } else { shrink.ceil() } as u32).clamp(1, 8);
        p.out = [w, h];
        p
    };
    let plane = |i: usize| f.planes.get(i).unwrap_or(&f.planes[0]);
    let luma = want.luma.map(|(max, levels)| {
        let p = sized(max, base);
        let mut list = vec![(p.out[0], p.out[1], 0u32)];
        while list.len() < levels.max(1) && list.last().is_some_and(|l| l.0 >= 32 && l.1 >= 32) {
            let l = *list.last().unwrap();
            list.push((l.0 / 2, l.1 / 2, l.2 + l.0 * l.1));
        }
        let len = list.last().map(|l| l.2 + l.0 * l.1).unwrap_or(0) as usize;
        let buf = q.buffer(len * 2);
        cmd.compute("vision.luma", |e| {
            e.pipeline(&sh.luma);
            e.tex(0, plane(0));
            e.sampler(0, Samp::Linear);
            e.data(0, &[p]);
            e.buf(1, &buf);
            e.dispatch(p.out[0] as usize, p.out[1] as usize);
            e.pipeline(&sh.half);
            e.buf(0, &buf);
            for w in list.windows(2) {
                e.data(1, &[H { from: [w[0].0, w[0].1], to: [w[1].0, w[1].1], src: w[0].2, dst: w[1].2 }]);
                e.dispatch(w[1].0 as usize, w[1].1 as usize);
            }
        });
        LumaJob { buf, levels: list }
    });
    let mut color = |max: u32, v: View, pso: &ComputePso, bytes: usize| {
        let mut p = sized(max, base);
        let table = match v {
            View::Code => None,
            View::Display(s) => {
                p.lut = if s.tf == Transfer::Linear { 2 } else { 1 };
                Some(view_table(s))
            }
        };
        let buf = q.buffer((p.out[0] * p.out[1]) as usize * bytes);
        cmd.compute("vision.color", |e| {
            e.pipeline(pso);
            e.tex(0, plane(0));
            e.tex(1, plane(1));
            if let Some(t) = &table {
                e.tex(2, t);
            }
            e.sampler(0, Samp::Linear);
            e.data(0, &[p]);
            e.buf(1, &buf);
            e.dispatch(p.out[0] as usize, p.out[1] as usize);
        });
        (buf, p.out[0], p.out[1])
    };
    let picture = want.picture.map(|(max, v)| color(max, v, &sh.bgra, 4));
    let pixels = want.pixels.map(|(max, v)| color(max, v, &sh.rgba, 8));
    cmd.keep(f.pb.clone());
    Ok(Job { index: f.index, pts: f.pts, luma, picture, pixels, concealed: f.concealed })
}
/// The source of a media item as the renderer shows it: with the data range, the turn and the shape of the pixels that a person chose. Detectors and statistics
/// see what the viewer shows.
pub fn of_media(src: Arc<dyn VideoSource>, m: &MediaItem) -> Arc<dyn VideoSource> {
    let (turn, par) = (m.decode.turn % 360, m.decode.aspect());
    let info = (turn != 0 || par.is_some()).then(|| {
        let mut i = src.info().clone();
        // (the file's own shape is that of the upright picture; its pixels are wide along the rows that lie in it)
        if let Some(par) = par.filter(|p| *p > 0.0) {
            let own = if i.par > 0.0 { i.par } else { 1.0 };
            let wide = |n: u32| ((n as f64 * par / own).round() as u32).max(1);
            if i.rotation % 180 == 90 { i.height = wide(i.height) } else { i.width = wide(i.width) }
            i.par = par
        }
        if turn % 180 == 90 {
            (i.width, i.height) = (i.height, i.width)
        }
        i.rotation = (i.rotation + turn) % 360;
        i
    });
    match (m.full_range(), info) {
        (None, None) => src,
        (full, info) => Arc::new(Dressed { src, full, info }),
    }
}
struct Dressed {
    src: Arc<dyn VideoSource>,
    full: Option<bool>,
    info: Option<pn_model::VideoStream>,
}
fn ranged(f: FrameRef, full: Option<bool>) -> FrameRef {
    let Some(full) = full.filter(|r| f.color.full_range != *r) else { return f };
    Arc::new(VideoFrame {
        pb: f.pb.clone(),
        index: f.index,
        pts: f.pts,
        dur: f.dur,
        crop: f.crop,
        layout: f.layout,
        color: FrameColor { full_range: full, ..f.color },
        planes: f.planes.clone(),
        concealed: f.concealed,
    })
}
/// A picture that is there already (a photo that was read and lightened), as a recording of one frame: for what looks at recordings.
struct Still {
    info: pn_model::VideoStream,
    p: Picture,
}
pub fn still(p: Picture) -> Arc<dyn VideoSource> {
    let rate = FrameRate::new(1, 1);
    let info = pn_model::VideoStream { codec: "still".into(), width: p.w, height: p.h, coded_w: p.w, coded_h: p.h, par: 1.0, rate, frames: 1, duration: rate.from_frame(1), bit_depth: 8, ..Default::default() };
    Arc::new(Still { info, p })
}
impl VideoSource for Still {
    fn info(&self) -> &pn_model::VideoStream {
        &self.info
    }
    fn frame_count(&self) -> i64 {
        1
    }
    fn frame_at(&self, _: Time) -> i64 {
        0
    }
    fn frame_pts(&self, _: i64) -> Time {
        Time::ZERO
    }
    fn try_get(&self, _: i64) -> Option<FrameRef> {
        None
    }
    fn get(&self, i: i64) -> Result<FrameRef> {
        ensure!(i == 0, "no picture");
        let pb = self.p.buffer()?;
        let planes = vec![pb.texture(0, PixelBuffer::plane_format(fourcc(b"BGRA"), 0).context("no picture")?)?];
        let dur = self.info.rate.frame_dur();
        Ok(Arc::new(VideoFrame { pb, index: 0, pts: Time::ZERO, dur, crop: [0.0, 0.0, self.p.w as f32, self.p.h as f32], layout: Layout::Rgba, color: FrameColor::default(), planes, concealed: false }))
    }
    fn request(&self, i: i64, _: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>) {
        done(self.get(i))
    }
    fn hint(&self, _: u64, _: i64, _: i32, _: u32, _: u32) {}
    fn is_hardware(&self) -> bool {
        false
    }
}
impl VideoSource for Dressed {
    fn info(&self) -> &pn_model::VideoStream {
        self.info.as_ref().unwrap_or_else(|| self.src.info())
    }
    fn frame_count(&self) -> i64 {
        self.src.frame_count()
    }
    fn frame_at(&self, t: Time) -> i64 {
        self.src.frame_at(t)
    }
    fn frame_pts(&self, i: i64) -> Time {
        self.src.frame_pts(i)
    }
    fn try_get(&self, i: i64) -> Option<FrameRef> {
        self.src.try_get(i).map(|f| ranged(f, self.full))
    }
    fn try_get_near(&self, i: i64, max_dist: i64) -> Option<FrameRef> {
        self.src.try_get_near(i, max_dist).map(|f| ranged(f, self.full))
    }
    fn get(&self, i: i64) -> Result<FrameRef> {
        self.src.get(i).map(|f| ranged(f, self.full))
    }
    fn want(&self, i: i64, prio: Priority, t: Ticket) {
        let full = self.full;
        self.src.want(i, prio, t.map(move |f| ranged(f, full)))
    }
    fn request(&self, i: i64, prio: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>) {
        let full = self.full;
        self.src.request(i, prio, Box::new(move |r| done(r.map(|f| ranged(f, full)))))
    }
    fn hint(&self, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.src.hint(stream, next, dir, ahead, step)
    }
    fn hint_as(&self, prio: Priority, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.src.hint_as(prio, stream, next, dir, ahead, step)
    }
    fn unchanged(&self) -> Result<()> {
        self.src.unchanged()
    }
    fn damage(&self) -> Vec<pn_media::Damage> {
        self.src.damage()
    }
    fn is_hardware(&self) -> bool {
        self.src.is_hardware()
    }
}
/// Upright square-pixel size of a source.
pub fn display_size(src: &dyn VideoSource) -> (u32, u32) {
    let i = src.info();
    (i.width.max(1), i.height.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orders() {
        let o = Order::new(10, 3).every(3);
        assert_eq!((0..o.len()).map(|k| o.at(k)).collect::<Vec<_>>(), vec![10, 7, 4]);
        assert_eq!(Order::new(5, 5).len(), 1);
        assert_eq!(fit_size(3840, 2160, 1920), (1920, 1080));
        assert_eq!(fit_size(640, 480, 1920), (640, 480));
    }
    #[test]
    fn crops_clamp() {
        let p = Picture::from_rgb(2, 2, &[10, 11, 12, 20, 21, 22, 30, 31, 32, 40, 41, 42]);
        let c = p.crop(&crate::geom::Box2::new(0.5, 0.5, 1.0, 1.0));
        assert_eq!((c.w, c.h, c.rgb()[0], c.rgb()[9]), (2, 2, 40, 40));
        assert_eq!(p.rgb()[3..6], [20, 21, 22]);
    }
}
