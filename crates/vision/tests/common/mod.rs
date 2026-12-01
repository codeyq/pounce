//! Test support: a source whose frames are made on demand, without any codec.
#![allow(dead_code)]
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::{NewPixelBuffer, PixelBuffer, fourcc};
use pn_media::*;
use pn_model::VideoStream;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

type Paint = Box<dyn Fn(i64, &mut NewPixelBuffer) + Send + Sync>;
/// Frames painted by a closure into buffers of any decoder format.
pub struct Reel {
    pub info: VideoStream,
    frames: i64,
    format: [u8; 4],
    layout: Layout,
    color: FrameColor,
    stored: (u32, u32),
    paint: Paint,
    /// Every n-th request is refused as "cancelled" the first time (0 = never).
    pub refuse_every: u32,
    /// Frames whose data is damaged: black stands in for them.
    pub damaged: Vec<i64>,
    refused: Mutex<BTreeSet<i64>>,
    pub served: AtomicU32,
}
impl Reel {
    /// Biplanar 8-bit 4:2:0 whose luma plane is `f(frame, x, y)` in code values 0..255.
    pub fn luma8(w: u32, h: u32, frames: i64, f: impl Fn(i64, usize, usize) -> u8 + Send + Sync + 'static) -> Reel {
        let paint: Paint = Box::new(move |i, pb| {
            pb.map_write(0, |d, bpr| {
                for y in 0..h as usize {
                    for x in 0..w as usize {
                        d[y * bpr + x] = f(i, x, y);
                    }
                }
            })
            .unwrap();
            pb.map_write(1, |d, _| d.fill(128)).unwrap();
        });
        Reel::new(w, h, frames, *b"420v", Layout::BiPlanar { chroma_w: 2, chroma_h: 2, bits: 8 }, paint)
    }
    /// Packed RGB whose pixels are `f(frame, x, y)`.
    pub fn bgra(w: u32, h: u32, frames: i64, f: impl Fn(i64, usize, usize) -> [u8; 3] + Send + Sync + 'static) -> Reel {
        let paint: Paint = Box::new(move |i, pb| {
            pb.map_write(0, |d, bpr| {
                for y in 0..h as usize {
                    for x in 0..w as usize {
                        let c = f(i, x, y);
                        d[y * bpr + x * 4..y * bpr + x * 4 + 4].copy_from_slice(&[c[2], c[1], c[0], 255]);
                    }
                }
            })
            .unwrap();
        });
        Reel::new(w, h, frames, *b"BGRA", Layout::Rgba, paint)
    }
    fn new(w: u32, h: u32, frames: i64, format: [u8; 4], layout: Layout, paint: Paint) -> Reel {
        let rate = FrameRate::new(30, 1);
        let info = VideoStream {
            codec: "test".into(),
            width: w,
            height: h,
            coded_w: w,
            coded_h: h,
            par: 1.0,
            rate,
            frames,
            duration: rate.from_frame(frames),
            bit_depth: 8,
            ..Default::default()
        };
        Reel {
            info,
            frames,
            format,
            layout,
            color: FrameColor::default(),
            stored: (w, h),
            paint,
            refuse_every: 0,
            damaged: vec![],
            refused: Mutex::default(),
            served: AtomicU32::new(0),
        }
    }
    /// Displayed rotated clockwise by `degrees` (the stored picture keeps its orientation).
    pub fn rotated(mut self, degrees: u16) -> Reel {
        self.info.rotation = degrees;
        if degrees % 180 == 90 {
            (self.info.width, self.info.height) = (self.stored.1, self.stored.0);
        }
        self
    }
    pub fn damaged(mut self, frames: &[i64]) -> Reel {
        self.damaged = frames.to_vec();
        self
    }
    pub fn refusing(mut self, every: u32) -> Reel {
        self.refuse_every = every;
        self
    }
    pub fn shared(self) -> Arc<dyn VideoSource> {
        Arc::new(self)
    }
    fn make(&self, i: i64) -> Result<FrameRef> {
        ensure!((0..self.frames).contains(&i), "frame {i} is outside 0..{}", self.frames);
        self.served.fetch_add(1, Relaxed);
        let mut pb = PixelBuffer::new(self.stored.0, self.stored.1, fourcc(&self.format))?;
        let concealed = self.damaged.contains(&i);
        match concealed {
            true => (0..pb.planes().max(1)).try_for_each(|k| pb.map_write(k, |d, _| d.fill(if k == 0 { 16 } else { 128 })))?,
            false => (self.paint)(i, &mut pb),
        }
        let pb = pb.freeze();
        let code = fourcc(&self.format);
        let n = pb.planes().max(1);
        let planes = (0..n).map(|k| pb.texture(k, PixelBuffer::plane_format(code, k).unwrap())).collect::<Result<Vec<_>>>()?;
        let (w, h) = (self.stored.0 as f32, self.stored.1 as f32);
        let t = self.info.rate.from_frame(i);
        Ok(Arc::new(VideoFrame {
            pb,
            index: i,
            pts: t,
            dur: self.info.rate.frame_dur(),
            crop: [0.0, 0.0, w, h],
            layout: self.layout,
            color: self.color,
            planes,
            concealed,
        }))
    }
}
impl VideoSource for Reel {
    fn info(&self) -> &VideoStream {
        &self.info
    }
    fn frame_count(&self) -> i64 {
        self.frames
    }
    fn frame_at(&self, t: Time) -> i64 {
        self.info.rate.to_frame(t).clamp(0, self.frames - 1)
    }
    fn frame_pts(&self, i: i64) -> Time {
        self.info.rate.from_frame(i)
    }
    fn try_get(&self, _: i64) -> Option<FrameRef> {
        None
    }
    fn get(&self, i: i64) -> Result<FrameRef> {
        self.make(i)
    }
    fn request(&self, i: i64, _: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>) {
        if self.refuse_every > 0 && i % self.refuse_every as i64 == 0 && self.refused.lock().insert(i) {
            return done(Err(anyhow!("cancelled: superseded by a newer request")));
        }
        done(self.make(i));
    }
    fn hint(&self, _: u64, _: i64, _: i32, _: u32, _: u32) {}
    fn is_hardware(&self) -> bool {
        false
    }
}
