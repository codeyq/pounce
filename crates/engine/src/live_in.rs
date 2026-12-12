//! A live input that is graded (color-live): the pictures of a camera or a capture stick are the pictures of a clip as long as it goes on, through its grade and
//! every view of the viewer; they can be held, and the moment can be kept as a still on the timeline with the same grade. Its sound can be heard.
//!
//! The clip has a still of the first moment as its file, which is what it shows when the input has ended. While it goes on the frame server gives the
//! input in its place, and the render knows that the file is another one with every picture: nothing of it is kept. A picture is RGB of 16 bits as soon
//! as it comes (Rec. ITU-R BT.709, video levels; the colours of two lines and columns shared): a still that is kept of it is a 16-bit file of the same
//! codes, and is drawn as it was.
use crate::capture::{FakeEye, Fakes};
use crate::frames::FrameServer;
use crate::playback::Playback;
use crate::sound::Sound;
use parking_lot::Mutex;
use pn_audio::record::{Recorder, Source as Input};
use pn_base::{Context, FrameRate, Result, Time, bail, ensure};
use pn_media::capture::{OnPicture, Picture};
use pn_media::{FrameRef, Image, ImageFormat, PixelBuffer, Priority, VideoSource};
use pn_model::VideoStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

/// The pictures of the input as those of a file.
#[derive(Default)]
struct Source {
    info: std::sync::OnceLock<VideoStream>,
    /// The picture, and its RGB.
    now: Mutex<Option<(FrameRef, Arc<Vec<[f32; 4]>>)>>,
}
impl VideoSource for Source {
    fn info(&self) -> &VideoStream {
        static NONE: std::sync::OnceLock<VideoStream> = std::sync::OnceLock::new();
        self.info.get().unwrap_or_else(|| NONE.get_or_init(VideoStream::default))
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
        self.now.lock().as_ref().map(|x| x.0.clone())
    }
    fn get(&self, i: i64) -> Result<FrameRef> {
        self.try_get(i).context("no picture of the input yet")
    }
    fn request(&self, i: i64, _: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>) {
        done(self.get(i))
    }
    fn hint(&self, _: u64, _: i64, _: i32, _: u32, _: u32) {}
    fn is_hardware(&self) -> bool {
        false
    }
}
enum Eye {
    Real(#[allow(dead_code, reason = "held: it ends when it goes")] pn_media::capture::Stream),
    Fake(Arc<FakeEye>),
    Card(pn_media::card::Listening),
}
impl Eye {
    /// Why no more pictures come, where that is known.
    fn ended(&self) -> Option<String> {
        match self {
            Eye::Card(c) => c.card().ended(),
            _ => None,
        }
    }
}
impl Drop for Eye {
    fn drop(&mut self) {
        if let Eye::Fake(f) = self {
            f.close()
        }
    }
}
struct On {
    source: String,
    path: PathBuf,
    src: Arc<Source>,
    frozen: Arc<AtomicBool>,
    pictures: Arc<AtomicU64>,
    _eye: Eye,
    ear: Option<Recorder>,
    since: Instant,
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Status {
    pub source: String,
    pub path: String,
    pub frozen: bool,
    pub heard: bool,
    pub pictures: u64,
    pub seconds: u64,
    /// Why no more pictures come; empty: they do.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ended: String,
}
type Told = Mutex<Option<Arc<dyn Fn() + Send + Sync>>>;
pub struct LiveIn {
    frames: Arc<FrameServer>,
    play: [Arc<Playback>; 2],
    sound: Arc<Sound>,
    on: Mutex<Option<On>>,
    told: Told,
}
/// RGB of a picture of 4:2:0 (BT.709, video levels; each colour sample for two lines and columns), from 0 to 1.
pub fn rgb(pb: &PixelBuffer) -> Result<Vec<[f32; 4]>> {
    let (w, h) = (pb.width() as usize, pb.height() as usize);
    ensure!(pb.planes() == 2 && matches!(&pb.format().to_be_bytes(), b"420v"), "pictures of 4:2:0 with 8 bits are taken");
    let mut y = vec![0u8; w * h];
    let mut c = vec![0u8; w.div_ceil(2) * 2 * h.div_ceil(2)];
    pb.map_read(0, |d, row| (0..h).for_each(|r| y[r * w..(r + 1) * w].copy_from_slice(&d[r * row..r * row + w])))?;
    let cw = w.div_ceil(2) * 2;
    pb.map_read(1, |d, row| (0..h.div_ceil(2)).for_each(|r| c[r * cw..(r + 1) * cw].copy_from_slice(&d[r * row..r * row + cw])))?;
    // (Rec. ITU-R BT.709-6, table 3, items 3.2 and 3.3: E'R = E'Y + 1.5748 E'CR, E'B = E'Y + 1.8556 E'CB; 8 bits: Y' 16 to 235, C 16 to 240)
    let (kr, kb) = (0.2126f32, 0.0722f32);
    let mut out = vec![[0.0f32; 4]; w * h];
    for (i, o) in out.iter_mut().enumerate() {
        let (r, x) = (i / w, i % w);
        let yy = (y[i] as f32 - 16.0) / 219.0;
        let at = (r / 2) * cw + (x / 2) * 2;
        let (cb, cr) = ((c[at] as f32 - 128.0) / 224.0, (c[at + 1] as f32 - 128.0) / 224.0);
        let red = yy + 2.0 * (1.0 - kr) * cr;
        let blue = yy + 2.0 * (1.0 - kb) * cb;
        let green = (yy - kr * red - kb * blue) / (1.0 - kr - kb);
        // (a 16-bit file holds 0 to 1: what is beyond is as it is kept)
        *o = [red.clamp(0.0, 1.0), green.clamp(0.0, 1.0), blue.clamp(0.0, 1.0), 1.0];
    }
    Ok(out)
}
/// The picture as a 16-bit file of it is read (`Depth::U16` of stills: the same codes, the same texture).
fn of_rgb(w: u32, h: u32, px: &[[f32; 4]]) -> Result<PixelBuffer> {
    let mut b = PixelBuffer::new(w, h, pn_gpu::fourcc(b"l64r"))?;
    b.map_write(0, |d, row| {
        for (r, line) in px.chunks(w as usize).enumerate() {
            let to = &mut d[r * row..r * row + w as usize * 8];
            for (o, p) in to.chunks_exact_mut(8).zip(line) {
                for k in 0..4 {
                    o[2 * k..2 * k + 2].copy_from_slice(&((p[k].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16).to_le_bytes())
                }
            }
        }
    })?;
    Ok(b.freeze())
}
impl LiveIn {
    pub fn new(frames: Arc<FrameServer>, play: [Arc<Playback>; 2], sound: Arc<Sound>) -> LiveIn {
        LiveIn { frames, play, sound, on: Mutex::default(), told: Told::default() }
    }
    /// Called when an input is opened or closed, or its sound.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.told.lock() = Some(Arc::new(f))
    }
    fn changed(&self) {
        let f = self.told.lock().clone();
        if let Some(f) = f {
            f()
        }
    }
    pub fn status(&self) -> Option<Status> {
        self.on.lock().as_ref().map(|o| Status {
            source: o.source.clone(),
            path: o.path.to_string_lossy().into(),
            frozen: o.frozen.load(Acquire),
            heard: o.ear.is_some(),
            pictures: o.pictures.load(Relaxed),
            seconds: o.since.elapsed().as_secs(),
            ended: o._eye.ended().unwrap_or_default(),
        })
    }
    /// Opens `source` ("camera:…": a camera or a capture stick; of `fakes` where they are given) and writes its first picture into `poster`, a file that
    /// is not there. From then on the pictures of that file are those of the input.
    pub fn start(&self, source: &str, fakes: Option<&Fakes>, poster: &Path) -> Result<()> {
        ensure!(self.on.lock().is_none(), "a live input is graded already: end it first");
        ensure!(!poster.exists(), "{} is there already", poster.display());
        let (src, frozen, pictures): (Arc<Source>, Arc<AtomicBool>, Arc<AtomicU64>) = Default::default();
        let (s2, z2, n2, plays, p2) = (src.clone(), frozen.clone(), pictures.clone(), self.play.clone(), poster.to_path_buf());
        let on: OnPicture = Arc::new(move |p: Picture| {
            if z2.load(Acquire) {
                return;
            }
            let Ok(px) = rgb(&p.pixels) else { return };
            let (w, h) = (p.pixels.width(), p.pixels.height());
            let px = Arc::new(px);
            let Some(f) = of_rgb(w, h, &px).ok().and_then(|b| pn_media::live::frame_of(b, 0).ok()) else { return };
            let _ = s2.info.set(VideoStream { width: w, height: h, coded_w: w, coded_h: h, par: 1.0, rate: FrameRate::new(30, 1), frames: 1, duration: Time::SECOND * 86_400, ..Default::default() });
            // (a picture of another size than the first is not one of this clip)
            if s2.info().width != w || s2.info().height != h {
                return;
            }
            let mut now = s2.now.lock();
            // (it was held while this one was made ready: no other comes after that)
            if z2.load(Acquire) {
                return;
            }
            *now = Some((Arc::new(f), px));
            let n = n2.fetch_add(1, AcqRel) + 1;
            // the render knows that it is another picture, and the viewer draws it
            pn_render::identity::live(&p2, Some(n));
            drop(now);
            plays.iter().for_each(|p| p.invalidate())
        });
        let eye = match fakes {
            _ if source.starts_with(pn_media::card::PREFIX) => Eye::Card(pn_media::card::open(source, None)?.listen(on)),
            Some(f) => {
                let e = f.eyes.iter().find(|e| e.seen.id == source).with_context(|| format!("{source} is not there"))?.clone();
                e.attach(on);
                Eye::Fake(e)
            }
            None if source.starts_with("camera:") => Eye::Real(pn_media::capture::camera(source, on)?),
            None => bail!("a camera or a capture stick: camera:<id> (capture op=devices)"),
        };
        let end = Instant::now() + Duration::from_secs(8);
        let px = loop {
            if let Some(x) = src.now.lock().as_ref().map(|x| x.1.clone()) {
                break x;
            }
            if let Some(w) = eye.ended() {
                bail!("{source}: {w}")
            }
            ensure!(Instant::now() < end, "no picture came from {source}");
            std::thread::sleep(Duration::from_millis(5))
        };
        let i = src.info().clone();
        save(poster, i.width, i.height, &px)?;
        self.frames.set_live(Some((poster.to_string_lossy().into_owned(), src.clone())));
        *self.on.lock() = Some(On { source: source.into(), path: poster.to_path_buf(), src, frozen, pictures, _eye: eye, ear: None, since: Instant::now() });
        self.changed();
        Ok(())
    }
    /// Holds the picture that is there, or lets them come again.
    pub fn freeze(&self, on: bool) -> Result<()> {
        let g = self.on.lock();
        let o = g.as_ref().context("no live input is graded")?;
        let _now = o.src.now.lock();
        o.frozen.store(on, Release);
        Ok(())
    }
    /// Writes the picture that is there into `to` (16-bit TIFF), as it is graded: what the clip of the input shows with a grade, a clip of this file shows
    /// with the same grade.
    pub fn keep(&self, to: &Path) -> Result<()> {
        let px = {
            let g = self.on.lock();
            let o = g.as_ref().context("no live input is graded")?;
            let i = o.src.info().clone();
            (i.width, i.height, o.src.now.lock().as_ref().map(|x| x.1.clone()).context("no picture")?)
        };
        save(to, px.0, px.1, &px.2)
    }
    /// The sound of an input is heard (`device`: the identifier of the one that the person named; of `fakes` where they are given), or not any more. None
    /// that was not named is opened: not the system's microphone, nor any other.
    pub fn hear(&self, device: Option<&str>, fakes: Option<&Fakes>) -> Result<()> {
        let mut g = self.on.lock();
        let o = g.as_mut().context("no live input is graded")?;
        let Some(d) = device else {
            o.ear = None;
            if let Some(p) = self.sound.opened() {
                p.listen().set_input(0.0)
            }
            drop(g);
            self.changed();
            return Ok(());
        };
        let d = d.trim();
        ensure!(!d.is_empty(), "name the input that is heard: device=<identifier> (audio_record op=devices). Nothing was opened");
        let player = self.sound.player().context("there is no sound output")?;
        let src = match fakes {
            Some(f) => Input::Fake(f.microphone.clone().context("there is no microphone")?),
            None => Input::Uid(d.into()),
        };
        o.ear = Some(Recorder::open(&src, player.listen().clone())?);
        player.listen().set_input(1.0);
        drop(g);
        self.changed();
        Ok(())
    }
    /// It ends: the clip shows the first picture again.
    pub fn stop(&self) -> bool {
        let Some(o) = self.on.lock().take() else { return false };
        // no picture comes after this: one being made ready is waited for, any later one finds it held (else it would call the file live again)
        {
            let _now = o.src.now.lock();
            o.frozen.store(true, Release);
        }
        self.frames.set_live(None);
        pn_render::identity::live(&o.path, None);
        if o.ear.is_some()
            && let Some(p) = self.sound.opened()
        {
            p.listen().set_input(0.0)
        }
        drop(o);
        self.play.iter().for_each(|p| p.invalidate());
        self.changed();
        true
    }
}
/// A new file, never over one that is there.
fn save(to: &Path, w: u32, h: u32, px: &[[f32; 4]]) -> Result<()> {
    let img = Image { w, h, px: px.to_vec(), color_space: "rec709-g24".into() };
    let b = pn_media::encode_image(&img, ImageFormat::Tiff16, 1.0)?;
    pn_base::output::write_output(to, &b, pn_base::output::Taken::Fail).map(drop)
}
