//! Animated pictures: GIF, APNG and WebP of our own, HEIC sequences through the system.
use crate::imp::cf::*;
use crate::*;
use objc2_core_foundation::*;
use objc2_core_graphics::*;
use objc2_image_io::*;
use pn_base::output::{Output, Taken};
use pn_image::{apng, gif, palette, webp};
use std::io::BufWriter;
use std::path::PathBuf;

type Out = BufWriter<Output>;
/// The formats that are written here, into whatever takes bytes.
enum Coder<W: std::io::Write + std::io::Seek> {
    Gif(gif::Encoder<W>),
    Apng(apng::Encoder<W>),
    Webp(webp::Encoder<W>),
}
impl<W: std::io::Write + std::io::Seek> Coder<W> {
    /// None: a format of the system.
    fn new(out: W, s: &AnimationSettings) -> Result<Option<Coder<W>>> {
        let (w, h) = (s.width, s.height);
        Ok(Some(match s.format {
            AnimationKind::Gif => {
                let dither = match s.dither {
                    0 => palette::Dither::Diffusion,
                    1 => palette::Dither::Ordered,
                    _ => palette::Dither::None,
                };
                let o = gif::Options { colors: s.colors as usize, dither, plays: s.plays.min(u16::MAX as u32) as u16 };
                Coder::Gif(gif::Encoder::new(out, w as u16, h as u16, s.alpha, o)?)
            }
            AnimationKind::Apng => Coder::Apng(apng::Encoder::new(out, w, h, s.alpha, s.plays, (s.rate.num, s.rate.den), Box::new(crate::imp::exr::zlib_always))?),
            AnimationKind::Webp => Coder::Webp(webp::Encoder::new(out, w, h, s.alpha, s.plays.min(u16::MAX as u32) as u16)?),
            AnimationKind::Heics => return Ok(None),
        }))
    }
    fn add(&mut self, rgba: &[u8], n: i64, r: FrameRate) -> Result<()> {
        match self {
            Coder::Gif(e) => e.add(rgba, gif::delay(n, r.num, r.den))?,
            Coder::Apng(e) => e.add(rgba)?,
            Coder::Webp(e) => e.add(rgba, webp::delay(n, r.num, r.den))?,
        }
        Ok(())
    }
    fn finish(self) -> Result<W> {
        Ok(match self {
            Coder::Gif(e) => e.finish()?,
            Coder::Apng(e) => e.finish()?,
            Coder::Webp(e) => e.finish()?,
        })
    }
}
/// `add` in order, then `finish`; dropped before that, nothing stays.
enum Kind {
    Own(Coder<Out>),
    Heics { images: Vec<CFRetained<CGImage>>, out: Output, quality: f32 },
}
/// Bytes of an animation of these pictures (straight sRGB RGBA, 8 bits), made in memory. None: the hardware would have to code it.
pub fn animation_size(s: &AnimationSettings, pictures: &[&[u8]]) -> Result<Option<u64>> {
    let Some(mut c) = Coder::new(std::io::Cursor::new(vec![]), s)? else { return Ok(None) };
    for (n, p) in pictures.iter().enumerate() {
        c.add(p, n as i64, s.rate)?;
    }
    Ok(Some(c.finish()?.into_inner().len() as u64))
}
pub struct Animation {
    kind: Kind,
    s: AnimationSettings,
    n: i64,
}
// SAFETY: CGImage is immutable and reference counted atomically.
unsafe impl Send for Animation {}
impl Animation {
    pub fn create(path: &Path, s: &AnimationSettings) -> Result<Animation> {
        ensure!(s.width > 0 && s.height > 0 && s.width <= 16383 && s.height <= 16383, "animations have 1 to 16383 pixels a side, not {} x {}", s.width, s.height);
        ensure!(s.rate.num > 0 && s.rate.den > 0, "bad frame rate");
        let taken = match (s.replace, s.only) {
            (false, _) => Taken::Number,
            (true, None) => Taken::Replace,
            (true, Some(was)) => Taken::Only(was),
        };
        let out = Output::create(path, taken)?;
        let kind = match s.format {
            AnimationKind::Heics => Kind::Heics { images: vec![], out, quality: s.quality },
            _ => Kind::Own(Coder::new(BufWriter::new(out), s)?.context("a format of the system")?),
        };
        Ok(Animation { kind, s: s.clone(), n: 0 })
    }
    /// The next picture: straight sRGB RGBA, 8 bits.
    pub fn add(&mut self, rgba: &[u8]) -> Result<()> {
        match &mut self.kind {
            Kind::Own(c) => c.add(rgba, self.n, self.s.rate)?,
            Kind::Heics { images, .. } => images.push(cg_image(rgba, self.s.width as usize, self.s.height as usize, self.s.alpha)?),
        }
        self.n += 1;
        Ok(())
    }
    /// Size of the file, and the name it got.
    pub fn finish(self) -> Result<(u64, PathBuf)> {
        ensure!(self.n > 0, "an animation needs a picture");
        let out = match self.kind {
            Kind::Own(c) => c.finish()?.into_inner().map_err(|e| e.into_error())?,
            Kind::Heics { images, out, quality } => {
                let d = heics(&images, &self.s, quality)?;
                out.write_all_at(&d, 0)?;
                out
            }
        };
        let path = out.commit()?;
        Ok((std::fs::metadata(&path)?.len(), path))
    }
}
fn cg_image(rgba: &[u8], w: usize, h: usize, alpha: bool) -> Result<CFRetained<CGImage>> {
    ensure!(rgba.len() == w * h * 4, "a picture has another size than the animation");
    let provider = CGDataProvider::with_cf_data(Some(&cfdata(rgba))).context("image data")?;
    // SAFETY: constant name.
    let cs = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
    let info = if alpha { CGImageAlphaInfo::Last } else { CGImageAlphaInfo::NoneSkipLast };
    // SAFETY: the provider owns h rows of w RGBA pixels.
    let i = unsafe {
        CGImage::new(w, h, 8, 32, w * 4, cs.as_deref(), CGBitmapInfo(info.0), Some(&provider), std::ptr::null(), false, CGColorRenderingIntent::RenderingIntentDefault)
    };
    i.context("cannot create the image")
}
fn heics(images: &[CFRetained<CGImage>], s: &AnimationSettings, quality: f32) -> Result<Vec<u8>> {
    // it is encoded by the hardware
    let _turn = super::encoder::exclusive()?;
    let out = CFMutableData::new(None, 0).context("out of memory")?;
    let (loops, delay, q) = (cfnum(s.plays as i64), cfnumf(s.rate.den as f64 / s.rate.num as f64), cfnumf(quality.clamp(0.0, 1.0) as f64));
    // SAFETY: constant keys; all values are valid CF objects that outlive the calls.
    let ok = unsafe {
        let dst = CGImageDestination::with_data(&out, &cfstr("public.heics"), images.len(), None).context("this Mac cannot write HEIC sequences")?;
        let all = dict(&[(kCGImagePropertyHEICSLoopCount, loops.as_ref())]);
        let all = dict(&[(kCGImagePropertyHEICSDictionary, all.as_ref())]);
        dst.set_properties(Some(untyped(&all)));
        let one = dict(&[(kCGImagePropertyHEICSDelayTime, delay.as_ref())]);
        let one = dict(&[(kCGImagePropertyHEICSDictionary, one.as_ref()), (kCGImageDestinationLossyCompressionQuality, q.as_ref())]);
        for i in images {
            dst.add_image(i, Some(untyped(&one)));
        }
        dst.finalize()
    };
    ensure!(ok && !out.is_empty(), "encoding the HEIC sequence failed");
    Ok(out.to_vec())
}
