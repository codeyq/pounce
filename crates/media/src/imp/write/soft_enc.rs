//! AV1 and VP9 on the processor: SVT-AV1 and the encoder of libvpx, behind what the writer knows of an encoder.
use super::mux::full;
use super::through::{Atoms, Packet};
use super::writer::Machine;
use crate::{NewPixelBuffer, PixelBuffer, VideoCodec, WriterSettings};
use parking_lot::Mutex;
use pn_base::*;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Where the units go.
pub trait Feed: Send + Sync {
    fn came(&self, p: Packet);
}
/// A picture: luma and the two colours at half the size, without gaps, one byte a sample at 8 bits and two beyond.
#[derive(Default)]
struct Planes {
    p: [Vec<u8>; 3],
    /// Samples of a line of luma and of colours.
    w: u32,
    c: u32,
}
trait Codec: Send {
    /// None: there are no more.
    fn send(&mut self, p: Option<&Planes>, frame: i64) -> Result<()>;
    /// A unit that is there (number of the picture, does it stand alone, bytes); `done`: no more pictures come, and it is waited for.
    fn unit(&mut self, done: bool) -> Result<Option<(i64, bool, Vec<u8>)>>;
    /// Asked for the end once more, it gives the next ones.
    fn again(&self) -> bool {
        false
    }
}
pub struct Soft {
    st: Mutex<(Box<dyn Codec>, Planes)>,
    out: Arc<dyn Feed>,
    atoms: Atoms,
    size: (u32, u32),
    format: u32,
}
impl Soft {
    pub fn new(s: &WriterSettings, out: Arc<dyn Feed>) -> Result<Soft> {
        ensure!(s.width.is_multiple_of(2) && s.height.is_multiple_of(2), "{} x {} is odd", s.width, s.height);
        let (codec, atoms): (Box<dyn Codec>, _) = if s.codec.is_av1() {
            let (c, head) = Svt::new(s)?;
            (Box::new(c), vec![("av1C".to_string(), pn_demux::av1_config(&head).context("the sequence header of the AV1 encoder is not understood")?)])
        } else {
            (Box::new(Vpx::new(s)?), vec![("vpcC".to_string(), vpcc(s))])
        };
        Ok(Soft { st: Mutex::new((codec, Planes::default())), out, atoms: Arc::new(atoms), size: (s.width, s.height), format: super::encoder::input_format(s) })
    }
    fn gather(&self, c: &mut dyn Codec, done: bool) -> Result<usize> {
        let mut n = 0;
        while let Some((frame, sync, data)) = c.unit(done)? {
            n += 1;
            self.out.came(Packet { frame, sync, data, atoms: self.atoms.clone() });
        }
        Ok(n)
    }
}
impl Machine for Soft {
    fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
        PixelBuffer::new(self.size.0, self.size.1, self.format)
    }
    fn encode(&self, frame: i64, pb: &PixelBuffer, _pts: i64, _unit: i64, _scale: i64) -> Result<()> {
        ensure!((pb.width(), pb.height()) == self.size && pb.planes() == 2, "a picture of another size or form");
        let mut g = self.st.lock();
        let (codec, planes) = &mut *g;
        apart(pb, planes)?;
        codec.send(Some(planes), frame)?;
        self.gather(&mut **codec, false)?;
        Ok(())
    }
    fn complete(&self) -> Result<()> {
        let mut g = self.st.lock();
        let codec = &mut *g.0;
        codec.send(None, 0)?;
        while self.gather(codec, true)? > 0 && codec.again() {
            codec.send(None, 0)?;
        }
        Ok(())
    }
}
/// The planes of a picture whose colours lie side by side, and whose codes of 10 bits lie at the upper end of 16.
fn apart(pb: &PixelBuffer, o: &mut Planes) -> Result<()> {
    let (w, h) = (pb.width() as usize, pb.height() as usize);
    let deep = if matches!(&pb.format().to_be_bytes(), b"x420" | b"xf20") { 2 } else { 1 };
    (o.w, o.c) = (w as u32, w as u32 / 2);
    o.p[0].resize(w * h * deep, 0);
    let [luma, u, v] = &mut o.p;
    u.resize(w * h / 4 * deep, 0);
    v.resize(w * h / 4 * deep, 0);
    let threads = if w * h > 1 << 20 { 4 } else { 1 };
    let low = |v: [u8; 2]| (u16::from_le_bytes(v) >> 6).to_le_bytes();
    pb.map_read(0, |d, row| {
        let part = h.div_ceil(threads);
        std::thread::scope(|s| {
            for (k, out) in luma.chunks_mut(part * w * deep).enumerate() {
                s.spawn(move || {
                    for (y, out) in out.chunks_exact_mut(w * deep).enumerate() {
                        let from = &d[(k * part + y) * row..][..w * deep];
                        match deep {
                            1 => out.copy_from_slice(from),
                            _ => out.as_chunks_mut::<2>().0.iter_mut().zip(from.as_chunks::<2>().0).for_each(|(o, v)| *o = low(*v)),
                        }
                    }
                });
            }
        })
    })?;
    pb.map_read(1, |d, row| {
        let (c, part) = (w / 2 * deep, (h / 2).div_ceil(threads));
        std::thread::scope(|s| {
            for (k, (u, v)) in u.chunks_mut(part * c).zip(v.chunks_mut(part * c)).enumerate() {
                s.spawn(move || {
                    for (y, (u, v)) in u.chunks_exact_mut(c).zip(v.chunks_exact_mut(c)).enumerate() {
                        let from = &d[(k * part + y) * row..][..c * 2];
                        match deep {
                            1 => from.as_chunks::<2>().0.iter().zip(u.iter_mut().zip(v)).for_each(|(f, (u, v))| (*u, *v) = (f[0], f[1])),
                            _ => from.as_chunks::<4>().0.iter().zip(u.as_chunks_mut::<2>().0.iter_mut().zip(v.as_chunks_mut::<2>().0)).for_each(|(f, (u, v))| (*u, *v) = (low([f[0], f[1]]), low([f[2], f[3]]))),
                        }
                    }
                });
            }
        })
    })?;
    Ok(())
}
/// VP Codec ISO Media File Format Binding 1.0: VPCodecConfigurationBox, behind version and flags.
fn vpcc(s: &WriterSettings) -> Vec<u8> {
    let ten = s.codec == VideoCodec::Vp9Ten;
    // (level: the lowest that takes the picture and its rate, by luma samples of a picture and a second)
    let (size, rate) = (s.width as u64 * s.height as u64, (s.width as u64 * s.height as u64) as f64 * s.rate.fps());
    const LEVELS: [(u8, u64, f64); 14] = [
        (10, 36_864, 829_440.0), (11, 73_728, 2_764_800.0), (20, 122_880, 4_608_000.0), (21, 245_760, 9_216_000.0), (30, 552_960, 20_736_000.0), (31, 983_040, 36_864_000.0), (40, 2_228_224, 83_558_400.0),
        (41, 2_228_224, 160_432_128.0), (50, 8_912_896, 311_951_360.0), (51, 8_912_896, 588_251_136.0), (52, 8_912_896, 1_176_502_272.0), (60, 35_651_584, 1_176_502_272.0), (61, 35_651_584, 2_353_004_544.0), (62, 35_651_584, 4_706_009_088.0),
    ];
    let level = LEVELS.iter().find(|l| size <= l.1 && rate <= l.2).map_or(62, |l| l.0);
    let all = full(b"vpcC", 1, 0, [if ten { 2 } else { 0 }, level, if ten { 10 } else { 8 } << 4 | 1 << 1 | s.full_range as u8, s.primaries as u8, s.transfer as u8, s.matrix as u8, 0, 0]);
    all[8..].to_vec()
}
/// Encoders of the processor have all of its threads but two: the pictures are rendered meanwhile, and somebody works.
fn threads() -> i32 {
    (std::thread::available_parallelism().map_or(4, |n| n.get()) as i32 - 2).max(1)
}
/// Frames between key frames; 0: every frame is one.
fn key_every(s: &WriterSettings) -> i32 {
    match (s.all_intra, s.gop_secs > 0.0) {
        (true, _) => 0,
        (_, true) => ((s.gop_secs as f64 * s.rate.fps()).round() as i32).max(1),
        // (as the codec likes it)
        _ => (s.rate.fps() * 5.0).round() as i32,
    }
}

// ------------------------------------------------------------------ AV1
struct Svt(*mut c_void);
// SAFETY: one thread at a time uses it, which `&mut self` makes sure of; its own threads are its own.
unsafe impl Send for Svt {}
impl Svt {
    fn new(s: &WriterSettings) -> Result<(Svt, Vec<u8>)> {
        let size = s.width as u64 * s.height as u64;
        // (0 the best and slowest, 13 the fastest)
        let preset = match (s.multi_pass, size) {
            (true, 0..=2_100_000) => 5,
            (true, _) => 7,
            (_, 0..=2_100_000) => 8,
            _ => 10,
        };
        let mut c = pn_svtav1::Settings {
            preset,
            width: s.width as i32,
            height: s.height as i32,
            rate_num: s.rate.num as i32,
            rate_den: s.rate.den as i32,
            bits: if s.codec == VideoCodec::Av1Ten { 10 } else { 8 },
            primaries: s.primaries as i32,
            transfer: s.transfer as i32,
            matrix: s.matrix as i32,
            full: s.full_range as i32,
            key_every: key_every(s),
            bitrate: s.bitrate.min(100_000_000) as i32,
            // 12 at the best, 55 at the worst
            // (where every picture stands alone none of them is given more than the others, as key frames are)
            quantizer: ((55.0 - 43.0 * s.quality.clamp(0.0, 1.0)) * if s.all_intra { 0.6 } else { 1.0 }).round().max(1.0) as i32,
            constant: s.constant as i32,
            b_frames: s.b_frames as i32,
            threads: threads(),
            ..Default::default()
        };
        if s.transfer == 16 {
            if s.master_max > 0.0 {
                let p = s.master_display.primaries();
                let all = [p[0], p[1], p[2], [0.3127, 0.3290]];
                for (i, v) in all.iter().flatten().enumerate() {
                    c.display[i] = (v * 65536.0).round() as u16;
                }
                (c.master_max, c.master_min) = ((s.master_max as f64 * 256.0).round() as u32, (s.master_min as f64 * 16384.0).round() as u32);
            }
            (c.max_cll, c.max_fall) = (s.max_cll.round().clamp(0.0, 65535.0) as u16, s.max_fall.round().clamp(0.0, 65535.0) as u16);
        }
        let mut why = 0;
        // SAFETY: a plain structure of the form that `shim.c` has; null when it cannot be had.
        let e = unsafe { pn_svtav1::pn_svt_open(&c, &mut why) };
        ensure!(!e.is_null(), "the AV1 encoder does not take these settings ({} x {} at {}, error {why:#x})", s.width, s.height, s.rate);
        let me = Svt(e);
        let (mut head, mut n) = (vec![0u8; 1024], 0);
        // SAFETY: valid encoder, buffer of the size that is told.
        let r = unsafe { pn_svtav1::pn_svt_header(me.0, head.as_mut_ptr(), head.len(), &mut n) };
        ensure!(r == 0 && n <= head.len(), "the AV1 encoder gives no sequence header");
        head.truncate(n);
        Ok((me, head))
    }
}
impl Codec for Svt {
    fn send(&mut self, planes: Option<&Planes>, frame: i64) -> Result<()> {
        // SAFETY: valid encoder; planes of the size that it was opened with, which it copies.
        let r = unsafe {
            match planes {
                Some(Planes { p, w, c }) => pn_svtav1::pn_svt_send(self.0, p[0].as_ptr(), p[1].as_ptr(), p[2].as_ptr(), *w, *c, frame),
                None => pn_svtav1::pn_svt_send(self.0, std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, 0, 0),
            }
        };
        ensure!(r == 0, "the AV1 encoder failed");
        Ok(())
    }
    fn unit(&mut self, done: bool) -> Result<Option<(i64, bool, Vec<u8>)>> {
        let (mut d, mut n, mut pts, mut key) = (std::ptr::null(), 0, 0, 0);
        // SAFETY: valid encoder and out pointers.
        match unsafe { pn_svtav1::pn_svt_unit(self.0, done as i32, &mut d, &mut n, &mut pts, &mut key) } {
            0 => {
                // SAFETY: valid until the next call, and copied here.
                let d = unsafe { std::slice::from_raw_parts(d, n) };
                // (a file has no temporal delimiters: AV1 Codec ISO Media File Format Binding, 2.4)
                let d = d.strip_prefix(&[0x12, 0]).unwrap_or(d);
                Ok(Some((pts, key != 0, d.to_vec())))
            }
            1 | 2 => Ok(None),
            e => bail!("the AV1 encoder failed ({e})"),
        }
    }
}
/// One AV1 picture by itself (planes of 4:2:0 as `Planes` has them, ten bits deep): what its file says of it (av1C), and its data.
pub fn still(s: &WriterSettings, p: [Vec<u8>; 3]) -> Result<(Vec<u8>, Vec<u8>)> {
    let (mut e, head) = Svt::new(s)?;
    let says = pn_demux::av1_config(&head).context("the sequence header of the AV1 encoder is not understood")?;
    e.send(Some(&Planes { p, w: s.width, c: s.width / 2 }), 0)?;
    e.send(None, 0)?;
    let (_, _, data) = e.unit(true)?.context("the AV1 encoder failed")?;
    Ok((says, data))
}
/// Encoders that are ending, and how long one is waited for: it encodes what it has in hand first and cannot be told to stop. Then it goes on ending behind, and whoever
/// rendered goes on as well; where several do, their memory is worth a longer wait.
static ENDING: AtomicUsize = AtomicUsize::new(0);
const PATIENCE: Duration = Duration::from_secs(2);
const BEHIND: usize = 2;
impl Drop for Svt {
    fn drop(&mut self) {
        struct Last(*mut c_void);
        // SAFETY: nobody else has it any more, and any thread may use it.
        unsafe impl Send for Last {}
        impl Last {
            fn close(self) {
                // SAFETY: opened once, closed once: whoever has this closes it, and nobody has it twice.
                unsafe { pn_svtav1::pn_svt_close(self.0) };
                ENDING.fetch_sub(1, Ordering::AcqRel);
            }
        }
        let all = ENDING.fetch_add(1, Ordering::AcqRel);
        let last = Arc::new(Mutex::new(Some(Last(self.0))));
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let mine = last.clone();
        let close = move || {
            if let Some(l) = mine.lock().take() {
                l.close()
            }
            drop(done)
        };
        if std::thread::Builder::new().name("pn.svt.close".into()).spawn(close).is_err() {
            if let Some(l) = last.lock().take() {
                l.close()
            }
            return;
        }
        // (it says nothing, and is gone when it has ended)
        if wait.recv_timeout(if all >= BEHIND { PATIENCE * 15 } else { PATIENCE }) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            logw!("media", "an AV1 encoder that was stopped still encodes what it has in hand; it ends behind")
        }
    }
}
// ------------------------------------------------------------------ VP9
/// (bytes of a sample)
/// VP9 of this moment: every picture is coded before the next one comes, on the processor alone (the hardware encoder is not touched).
pub struct Live {
    e: Vpx,
    planes: Planes,
    size: (u32, u32),
    /// Time of the picture before.
    last: i64,
}
impl Live {
    /// Times are milliseconds.
    pub fn new(width: u32, height: u32, bits: u64) -> Result<Live> {
        ensure!(width.is_multiple_of(2) && height.is_multiple_of(2) && width > 0 && height > 0, "{width} x {height} is odd");
        let c = pn_vpx::Settings {
            // (9 is the fastest)
            speed: 8,
            width: width as i32,
            height: height as i32,
            rate_num: 1000,
            rate_den: 1,
            bits: 8,
            matrix: 1,
            kilobits: (bits / 1000) as i32,
            constant: 1,
            // (it leaves most of the Mac to the picture that is worked on)
            threads: 4,
            live: 1,
            ..Default::default()
        };
        let mut why = 0;
        // SAFETY: as of `Vpx::new`.
        let e = unsafe { pn_vpx::pn_vpx_open(&c, &mut why) };
        ensure!(!e.is_null(), "the VP9 encoder of the stream does not take {width} x {height} (error {why})");
        Ok(Live { e: Vpx(e, 1), planes: Planes::default(), size: (width, height), last: -1 })
    }
    /// A picture (4:2:0 of 8 bits): does it stand alone, and its bytes. None: the encoder has left it out to keep the rate. `n`: its time, which grows.
    pub fn encode(&mut self, n: i64, pb: &PixelBuffer, key: bool) -> Result<Option<(bool, Vec<u8>)>> {
        ensure!((pb.width(), pb.height()) == self.size && pb.planes() == 2 && n > self.last, "a picture of another size or form");
        apart(pb, &mut self.planes)?;
        let Planes { p, w, c } = &self.planes;
        let lasts = (n - self.last).clamp(1, 1000) as i32;
        let key = key || self.last < 0;
        // SAFETY: valid encoder; planes of the size that it was opened with, which it copies.
        let r = unsafe { pn_vpx::pn_vpx_live(self.e.0, p[0].as_ptr(), p[1].as_ptr(), p[2].as_ptr(), *w as i32, *c as i32, n, lasts, key as i32) };
        ensure!(r == 0, "the VP9 encoder failed ({r})");
        self.last = n;
        Ok(self.e.unit(false)?.map(|(_, key, d)| (key, d)))
    }
}
struct Vpx(*mut c_void, i32);
// SAFETY: as of `Svt`.
unsafe impl Send for Vpx {}
impl Vpx {
    fn new(s: &WriterSettings) -> Result<Vpx> {
        let size = s.width as u64 * s.height as u64;
        let c = pn_vpx::Settings {
            speed: match (s.multi_pass, size) {
                (true, 0..=2_100_000) => 2,
                (true, _) => 3,
                // (from 5 on it has threads for columns of tiles alone, of which there are few)
                _ => 4,
            },
            width: s.width as i32,
            height: s.height as i32,
            rate_num: s.rate.num as i32,
            rate_den: s.rate.den as i32,
            bits: if s.codec == VideoCodec::Vp9Ten { 10 } else { 8 },
            matrix: s.matrix as i32,
            full: s.full_range as i32,
            key_every: key_every(s),
            kilobits: (s.bitrate / 1000).min(i32::MAX as u64) as i32,
            // 14 at the best, 54 at the worst
            quantizer: (54.0 - 40.0 * s.quality.clamp(0.0, 1.0)).round() as i32,
            constant: s.constant as i32,
            b_frames: s.b_frames as i32,
            threads: threads(),
            live: 0,
        };
        let mut why = 0;
        // SAFETY: a plain structure of the form that `shim.c` has; null when it cannot be had.
        let e = unsafe { pn_vpx::pn_vpx_open(&c, &mut why) };
        ensure!(!e.is_null(), "the VP9 encoder does not take these settings ({} x {} at {}, error {why})", s.width, s.height, s.rate);
        Ok(Vpx(e, if c.bits > 8 { 2 } else { 1 }))
    }
}
impl Codec for Vpx {
    fn send(&mut self, planes: Option<&Planes>, frame: i64) -> Result<()> {
        // SAFETY: valid encoder; planes of the size that it was opened with, which it copies.
        let r = unsafe {
            match planes {
                Some(Planes { p, w, c }) => {
                    pn_vpx::pn_vpx_send(self.0, p[0].as_ptr(), p[1].as_ptr(), p[2].as_ptr(), *w as i32 * self.1, *c as i32 * self.1, frame)
                }
                None => pn_vpx::pn_vpx_send(self.0, std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, 0, 0),
            }
        };
        ensure!(r == 0, "the VP9 encoder failed ({r})");
        Ok(())
    }
    fn again(&self) -> bool {
        true
    }
    fn unit(&mut self, _done: bool) -> Result<Option<(i64, bool, Vec<u8>)>> {
        let (mut d, mut n, mut pts, mut key) = (std::ptr::null(), 0, 0, 0);
        // SAFETY: valid encoder and out pointers.
        if unsafe { pn_vpx::pn_vpx_unit(self.0, &mut d, &mut n, &mut pts, &mut key) } != 0 {
            return Ok(None);
        }
        // SAFETY: valid until the next call, and copied here.
        Ok(Some((pts, key != 0, unsafe { std::slice::from_raw_parts(d, n) }.to_vec())))
    }
}
impl Drop for Vpx {
    fn drop(&mut self) {
        // SAFETY: opened once, closed once.
        unsafe { pn_vpx::pn_vpx_close(self.0) }
    }
}
