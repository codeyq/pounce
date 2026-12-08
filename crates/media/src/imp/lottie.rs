//! Lottie animations (.json, .lottie) as clips with transparency: what `pn_image::lottie` says is drawn by the system at the size that is wanted. Nothing in a file is
//! run, fetched or opened besides pictures that lie in its own folder (or its own archive).
use super::image::CGBitmapContextCreate;
use super::stills::Pictures;
use super::track::FileId;
use super::format;
use crate::*;
use pn_base::zip;
use objc2::rc::autoreleasepool;
use objc2_core_foundation::*;
use objc2_core_graphics::*;
use objc2_core_text::*;
use objc2_image_io::*;
use parking_lot::Mutex;
use pn_image::lottie::{self, Animation, Blend, Draw, MaskMode, Mat, MatteMode, Overrides, Paint, Path as Outline, Pen, TextDraw};
use std::collections::HashMap;
use std::path::PathBuf;

/// Pictures of one animation, pixels of one of them, and of all of them.
const MAX_PICTURES: usize = 256;
const MAX_PICTURE: usize = 64 << 20;
/// Canvases that masks and mattes of one frame take.
const MAX_CANVASES: u32 = 512;
/// Bytes that are looked at of a .json file to see what it is.
const HEAD: usize = 1 << 16;

/// By its name, and what stands in it.
pub fn is_lottie(p: &Path) -> bool {
    match file_ext(&p.to_string_lossy()).as_str() {
        "lottie" => true,
        "json" => known(p),
        _ => false,
    }
}
/// What a .json file was found to be, as long as it is the same file.
fn known(p: &Path) -> bool {
    type Seen = HashMap<PathBuf, (u64, Option<std::time::SystemTime>, bool)>;
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let Ok(m) = std::fs::metadata(p) else { return false };
    let (n, t) = (m.len(), m.modified().ok());
    if let Some(x) = SEEN.lock().as_ref().and_then(|s| s.get(p)).filter(|x| (x.0, x.1) == (n, t)) {
        return x.2;
    }
    let is = m.is_file() && n <= lottie::MAX_BYTES as u64 && head(p).is_some_and(|h| Animation::may_be(&h));
    let mut g = SEEN.lock();
    let s = g.get_or_insert_with(HashMap::new);
    if s.len() > 4096 {
        s.clear()
    }
    s.insert(p.into(), (n, t, is));
    is
}
fn head(p: &Path) -> Option<Vec<u8>> {
    pn_base::bounded::head(p, HEAD).ok()
}
/// Pictures that an animation shows and that lie beside its file; and those that do not, as it calls them. (One that is an archive has its own in it.)
pub fn pictures(p: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let Some(film) = Some(p).filter(|p| is_lottie(p)).and_then(|p| Film::open(p, 1).ok()).filter(|f| f.zip.is_none()) else { return (vec![], vec![]) };
    let Some((dir, home)) = p.parent().and_then(|d| Some((d, std::fs::canonicalize(d).ok()?))) else { return (vec![], vec![]) };
    let (mut there, mut gone) = (vec![], vec![]);
    for f in film.a.files() {
        // (as `load` finds them)
        match lottie::beside(f).map(|n| dir.join(n)).filter(|x| std::fs::canonicalize(x).is_ok_and(|r| r.is_file() && r.starts_with(&home))) {
            Some(x) => there.push(x),
            None => gone.push(f.to_string()),
        }
    }
    there.sort();
    there.dedup();
    (there, gone)
}
/// An animation and the pictures it shows.
pub struct Film {
    pub a: Animation,
    path: PathBuf,
    zip: Option<Vec<u8>>,
    images: Mutex<HashMap<String, Option<Shown>>>,
    /// How many there are in the file.
    pub parts: usize,
}
#[derive(Clone)]
struct Shown(CFRetained<CGImage>);
// SAFETY: images are immutable, and reference counted atomically.
unsafe impl Send for Shown {}
impl Film {
    /// `part`: which animation of a .lottie file, 1 = the first.
    pub fn open(path: &Path, part: u16) -> Result<Film> {
        let bytes = pn_base::bounded::read(path, lottie::MAX_BYTES as u64).with_context(|| format!("cannot open {}", path.display()))?;
        let (json, zip, parts) = if bytes.starts_with(b"PK") {
            // dotLottie: manifest.json, animations/<id>.json (version 2: a/<id>.json)
            let m = zip::read(&bytes, "manifest.json", 1 << 20).with_context(|| format!("{} is no .lottie file", path.display()))?;
            let m: serde_json::Value = serde_json::from_slice(&m).with_context(|| format!("the manifest of {} cannot be read", path.display()))?;
            let ids: Vec<&str> = m["animations"].as_array().into_iter().flatten().filter_map(|a| a["id"].as_str()).filter(|i| !i.contains(['/', '\\'])).take(1000).collect();
            let n = part.max(1) as usize;
            ensure!(!ids.is_empty(), "{} holds no animation", path.display());
            ensure!(n <= ids.len(), "{} has {} animations, not {n}", path.display(), ids.len());
            let id = ids[n - 1];
            let json = ["animations", "a"].iter().find_map(|d| zip::read(&bytes, &format!("{d}/{id}.json"), lottie::MAX_BYTES).ok());
            let json = json.with_context(|| format!("the animation '{id}' of {} cannot be read", path.display()))?;
            let n = ids.len();
            (json, Some(bytes), n)
        } else {
            ensure!(part <= 1, "{} has 1 animation, not {part}", path.display());
            (bytes, None, 1)
        };
        let a = Animation::read(&json).map_err(|e| anyhow!("{}: {e}", path.display()))?;
        Ok(Film { a, path: path.into(), zip, images: Mutex::default(), parts })
    }
    pub fn rate(&self) -> FrameRate {
        FrameRate::from_f64(self.a.rate).unwrap_or(FrameRate::new(30, 1))
    }
    pub fn stream(&self) -> VideoStream {
        let rate = self.rate();
        let n = self.a.frames();
        VideoStream {
            codec: "image".into(),
            profile: "Lottie 16-bit".into(),
            fourcc: "Lottie".into(),
            width: (self.a.w.round() as u32).max(1),
            height: (self.a.h.round() as u32).max(1),
            coded_w: (self.a.w.round() as u32).max(1),
            coded_h: (self.a.h.round() as u32).max(1),
            par: 1.0,
            rate,
            frames: n,
            duration: rate.from_frame(n),
            bit_depth: 16,
            alpha: true,
            intra_only: true,
            ..Default::default()
        }
    }
    /// What can be overridden, as JSON; what is not drawn.
    pub fn meta(&self) -> std::collections::BTreeMap<String, String> {
        let mut m = std::collections::BTreeMap::new();
        let slots: Vec<serde_json::Value> =
            self.a.slots().iter().map(|s| serde_json::json!({"id": s.id, "name": s.name, "kind": if s.kind == lottie::SlotKind::Text { "text" } else { "color" }, "value": s.value})).collect();
        if !slots.is_empty() {
            m.insert("lottie.slots".into(), serde_json::Value::from(slots).to_string());
        }
        if !self.a.left_out.is_empty() {
            m.insert("lottie.left_out".into(), self.a.left_out.join(", "));
        }
        if self.parts > 1 {
            m.insert("pages".into(), self.parts.to_string());
        }
        m
    }
    /// Pixels of the picture: `long_side`, 0 = its own size.
    pub fn size(&self, long_side: u16) -> (u32, u32) {
        let k = if long_side > 0 { long_side as f64 / self.a.w.max(self.a.h) } else { 1.0 };
        (((self.a.w * k).round() as u32).max(1), ((self.a.h * k).round() as u32).max(1))
    }
    fn picture(&self, id: &str) -> Option<Shown> {
        let mut g = self.images.lock();
        if let Some(i) = g.get(id) {
            return i.clone();
        }
        if g.len() >= MAX_PICTURES {
            return None;
        }
        let i = self.load(id);
        g.insert(id.to_string(), i.clone());
        i
    }
    fn load(&self, id: &str) -> Option<Shown> {
        let asset = self.a.image(id)?;
        let bytes = match (&asset.data, &self.zip) {
            (Some(d), _) => d.clone(),
            (None, Some(z)) => {
                let f = lottie::beside(&asset.file)?;
                let name = f.rsplit('/').next()?.to_string();
                [f, format!("images/{name}"), format!("i/{name}")].iter().find_map(|f| zip::read(z, f, MAX_PICTURE).ok())?
            }
            (None, None) => {
                let dir = std::fs::canonicalize(self.path.parent()?).ok()?;
                // (a link that leads out of the folder is none of its pictures)
                let f = std::fs::canonicalize(dir.join(lottie::beside(&asset.file)?)).ok()?;
                if !f.starts_with(&dir) {
                    return None;
                }
                pn_base::bounded::read(&f, MAX_PICTURE as u64).ok()?
            }
        };
        let d = CFData::from_bytes(&bytes);
        // SAFETY: the data is ours and outlives the source; no options.
        let s = unsafe { CGImageSource::with_data(&d, None) }?;
        // SAFETY: the first picture, no options.
        let i = unsafe { CGImageSource::image_at_index(&s, 0, None) }?;
        (CGImage::width(Some(&i)) * CGImage::height(Some(&i)) <= 1 << 27).then_some(Shown(i))
    }
    /// Straight 16-bit RGBA of a part x, y, w, h of a frame that is `all` pixels large.
    pub fn draw(&self, frame: f64, over: &Overrides, all: [u32; 2], [x, y, w, h]: [u32; 4]) -> Result<Vec<u16>> {
        ensure!(w <= View::MOST && h <= View::MOST, "{w} x {h} is larger than {} pixels a side", View::MOST);
        let f = self.a.frame(frame, over);
        if f.cut {
            logw!("media", "{}: frame {frame} has more in it than is drawn", self.path.display())
        }
        autoreleasepool(|_| {
            let mut c = Canvas::new(w, h)?;
            let k = Mat::scaled(all[0] as f64 / self.a.w, all[1] as f64 / self.a.h).then(&Mat::moved(-(x as f64), -(y as f64)));
            let mut p = Painter { film: self, left: MAX_CANVASES, w, h };
            // nothing is seen outside of the animation
            let edge = Outline::rect([self.a.w / 2.0, self.a.h / 2.0], [self.a.w, self.a.h], 0.0);
            clip(c.ctx(), &[edge], &k, false);
            p.items(&mut c, &f.items, &k)?;
            let mut px = c.done();
            for p in px.as_chunks_mut::<4>().0 {
                let a = p[3] as u32;
                if a > 0 && a < 65535 {
                    (0..3).for_each(|c| p[c] = ((p[c] as u32 * 65535 + a / 2) / a).min(65535) as u16)
                }
            }
            Ok(px)
        })
    }
    /// A small picture for lists: the middle of it, which the beginning mostly is not.
    pub fn poster(&self, long_side: u16) -> Result<Image> {
        let (w, h) = self.size(long_side);
        let px = self.draw((self.a.frames() / 2) as f64, &Overrides::new(), [w, h], [0, 0, w, h])?;
        Ok(Image { w, h, px: px.as_chunks::<4>().0.iter().map(|p| p.map(|v| v as f32 / 65535.0)).collect(), color_space: "srgb".into() })
    }
}
// ------------------------------------------------------------------ drawing
/// Premultiplied 16-bit sRGB; the first row is the top one.
struct Canvas {
    // (it draws into `px`, and goes before it)
    ctx: Option<CFRetained<CGContext>>,
    px: Vec<u16>,
    w: u32,
    h: u32,
}
impl Canvas {
    fn new(w: u32, h: u32) -> Result<Canvas> {
        let (wu, hu) = (w as usize, h as usize);
        let mut px = vec![0u16; wu * hu * 4];
        let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order16Little.0;
        // SAFETY: px holds exactly w*h pixels of 8 bytes, is not moved out of its allocation and outlives the context, which is ours.
        let ctx = unsafe { CGBitmapContextCreate(px.as_mut_ptr().cast(), wu, hu, 16, wu * 8, Some(&*srgb()?), info).map(|c| CFRetained::from_raw(c)) };
        let ctx = ctx.context("cannot create a drawing context")?;
        // (the system counts from below)
        CGContext::translate_ctm(Some(&ctx), 0.0, h as f64);
        CGContext::scale_ctm(Some(&ctx), 1.0, -1.0);
        CGContext::set_should_smooth_fonts(Some(&ctx), false);
        Ok(Canvas { ctx: Some(ctx), px, w, h })
    }
    fn ctx(&self) -> Option<&CGContext> {
        self.ctx.as_deref()
    }
    fn done(mut self) -> Vec<u16> {
        self.ctx = None;
        std::mem::take(&mut self.px)
    }
    /// As a picture that is drawn elsewhere.
    fn image(mut self) -> Result<CFRetained<CGImage>> {
        self.ctx = None;
        picture(std::mem::take(&mut self.px), self.w, self.h)
    }
}
fn srgb() -> Result<CFRetained<CGColorSpace>> {
    // SAFETY: constant name.
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).context("no colour space")
}
fn affine(m: &Mat) -> CGAffineTransform {
    let m = &m.0;
    CGAffineTransform { a: m[0], b: m[1], c: m[2], d: m[3], tx: m[4], ty: m[5] }
}
fn rect(w: f64, h: f64) -> CGRect {
    CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: w, height: h } }
}
/// Outlines as the path of a context, through a matrix.
fn trace(c: Option<&CGContext>, paths: &[Outline], m: &Mat) {
    CGContext::begin_path(c);
    for p in paths {
        let segs = p.segs();
        let Some(first) = p.nodes.first() else { continue };
        let a = m.at(first.p);
        CGContext::move_to_point(c, a[0], a[1]);
        for s in &segs {
            let [_, x, y, z] = s.map(|q| m.at(q));
            CGContext::add_curve_to_point(c, x[0], x[1], y[0], y[1], z[0], z[1])
        }
        if p.closed {
            CGContext::close_path(c)
        }
    }
}
fn clip(c: Option<&CGContext>, paths: &[Outline], m: &Mat, even_odd: bool) {
    trace(c, paths, m);
    if even_odd { CGContext::eo_clip(c) } else { CGContext::clip(c) }
}
fn color(c: [f64; 4]) -> CFRetained<CGColor> {
    CGColor::new_srgb(c[0], c[1], c[2], c[3])
}
fn blend(b: Blend) -> CGBlendMode {
    match b {
        Blend::Normal => CGBlendMode::Normal,
        Blend::Multiply => CGBlendMode::Multiply,
        Blend::Screen => CGBlendMode::Screen,
        Blend::Overlay => CGBlendMode::Overlay,
        Blend::Darken => CGBlendMode::Darken,
        Blend::Lighten => CGBlendMode::Lighten,
        Blend::ColorDodge => CGBlendMode::ColorDodge,
        Blend::ColorBurn => CGBlendMode::ColorBurn,
        Blend::HardLight => CGBlendMode::HardLight,
        Blend::SoftLight => CGBlendMode::SoftLight,
        Blend::Difference => CGBlendMode::Difference,
        Blend::Exclusion => CGBlendMode::Exclusion,
        Blend::Hue => CGBlendMode::Hue,
        Blend::Saturation => CGBlendMode::Saturation,
        Blend::Color => CGBlendMode::Color,
        Blend::Luminosity => CGBlendMode::Luminosity,
        Blend::Add => CGBlendMode::PlusLighter,
    }
}
struct Painter<'a> {
    film: &'a Film,
    left: u32,
    w: u32,
    h: u32,
}
impl Painter<'_> {
    fn canvas(&mut self) -> Result<Canvas> {
        ensure!(self.left > 0, "a frame has more masks and mattes than are drawn");
        self.left -= 1;
        Canvas::new(self.w, self.h)
    }
    fn items(&mut self, c: &mut Canvas, items: &[Draw], k: &Mat) -> Result<()> {
        for d in items {
            match d {
                Draw::Fill { paths, even_odd, paint, m, blend: b } => self.filled(c.ctx(), paths, *even_odd, paint, &m.then(k), *b),
                Draw::Stroke { paths, pen, paint, m, blend: b } => self.stroked(c.ctx(), paths, pen, paint, &m.then(k), *b),
                Draw::Text { text, m } => written(c.ctx(), text, &m.then(k)),
                Draw::Image { id, m, size } => {
                    if let Some(i) = self.film.picture(id) {
                        let (w, h) = if size[0] > 0.0 && size[1] > 0.0 { (size[0], size[1]) } else { (CGImage::width(Some(&i.0)) as f64, CGImage::height(Some(&i.0)) as f64) };
                        let x = c.ctx();
                        CGContext::save_g_state(x);
                        CGContext::concat_ctm(x, affine(&m.then(k)));
                        CGContext::translate_ctm(x, 0.0, h);
                        CGContext::scale_ctm(x, 1.0, -1.0);
                        CGContext::set_interpolation_quality(x, CGInterpolationQuality::High);
                        CGContext::draw_image(x, rect(w, h), Some(&i.0));
                        CGContext::restore_g_state(x)
                    }
                }
                Draw::Group(g) => self.group(c, g, k)?,
            }
        }
        Ok(())
    }
    fn group(&mut self, c: &mut Canvas, g: &pn_image::lottie::Group, k: &Mat) -> Result<()> {
        if g.opacity <= 0.0 || g.items.is_empty() {
            return Ok(());
        }
        if g.masks.is_empty() && g.matte.is_none() {
            CGContext::save_g_state(c.ctx());
            if let Some(p) = &g.clip {
                clip(c.ctx(), std::slice::from_ref(p), k, false)
            }
            let together = g.opacity < 1.0 || g.blend != Blend::Normal;
            if together {
                CGContext::set_alpha(c.ctx(), g.opacity);
                CGContext::set_blend_mode(c.ctx(), blend(g.blend));
                // SAFETY: no options; it is ended below.
                unsafe { CGContext::begin_transparency_layer(c.ctx(), None) }
            }
            let r = self.items(c, &g.items, k);
            if together {
                CGContext::end_transparency_layer(c.ctx())
            }
            CGContext::restore_g_state(c.ctx());
            return r;
        }
        // put together by itself, and as much of it as masks and the matte leave
        let mut own = self.canvas()?;
        if let Some(p) = &g.clip {
            clip(own.ctx(), std::slice::from_ref(p), k, false)
        }
        self.items(&mut own, &g.items, k)?;
        let mut cover: Option<Vec<u16>> = None;
        for (n, (mode, inverted, opacity, paths)) in g.masks.iter().enumerate() {
            let m = self.canvas()?;
            trace(m.ctx(), paths, k);
            CGContext::set_fill_color_with_color(m.ctx(), Some(&color([1.0; 4])));
            CGContext::fill_path(m.ctx());
            let px = m.done();
            let one = |i: usize| {
                let a = px[i * 4 + 3] as f64 / 65535.0;
                (if *inverted { 1.0 - a } else { a }) * opacity
            };
            let count = self.w as usize * self.h as usize;
            // (what is taken away first is taken away from everything)
            let before = if n == 0 && matches!(mode, MaskMode::Add | MaskMode::Lighten | MaskMode::Difference) { 0 } else { 65535 };
            let v = cover.get_or_insert_with(|| vec![before; count]);
            for (i, v) in v.iter_mut().enumerate() {
                let (a, b) = (*v as f64 / 65535.0, one(i));
                let r = match mode {
                    MaskMode::Add => a + b - a * b,
                    MaskMode::Subtract => a * (1.0 - b),
                    MaskMode::Intersect => a * b,
                    MaskMode::Lighten => a.max(b),
                    MaskMode::Darken => a.min(b),
                    MaskMode::Difference => (a - b).abs(),
                };
                *v = (r * 65535.0).round().clamp(0.0, 65535.0) as u16
            }
        }
        if let Some((mode, items)) = &g.matte {
            let mut m = self.canvas()?;
            self.items(&mut m, items, k)?;
            let px = m.done();
            let v = cover.get_or_insert_with(|| vec![65535; self.w as usize * self.h as usize]);
            for (v, p) in v.iter_mut().zip(px.as_chunks::<4>().0) {
                // luminance of Rec. 709 of the codes (SVG 2, mask-type: luminance, of sRGB)
                let luma = || (p[0] as f64 * 0.2125 + p[1] as f64 * 0.7154 + p[2] as f64 * 0.0721) / 65535.0;
                let a = match mode {
                    MatteMode::Alpha => p[3] as f64 / 65535.0,
                    MatteMode::AlphaInverted => 1.0 - p[3] as f64 / 65535.0,
                    MatteMode::Luma => luma(),
                    MatteMode::LumaInverted => 1.0 - luma(),
                };
                *v = (*v as f64 * a).round().clamp(0.0, 65535.0) as u16
            }
        }
        if let Some(v) = cover {
            // (nothing is drawn into it any more)
            own.ctx = None;
            for (p, v) in own.px.as_chunks_mut::<4>().0.iter_mut().zip(v) {
                p.iter_mut().for_each(|x| *x = ((*x as u32 * v as u32 + 32767) / 65535) as u16)
            }
        }
        let i = own.image()?;
        let x = c.ctx();
        CGContext::save_g_state(x);
        CGContext::set_alpha(x, g.opacity);
        CGContext::set_blend_mode(x, blend(g.blend));
        CGContext::set_interpolation_quality(x, CGInterpolationQuality::None);
        CGContext::translate_ctm(x, 0.0, self.h as f64);
        CGContext::scale_ctm(x, 1.0, -1.0);
        CGContext::draw_image(x, rect(self.w as f64, self.h as f64), Some(&i));
        CGContext::restore_g_state(x);
        Ok(())
    }
    fn filled(&self, c: Option<&CGContext>, paths: &[Outline], even_odd: bool, paint: &Paint, m: &Mat, b: Blend) {
        CGContext::save_g_state(c);
        CGContext::set_blend_mode(c, blend(b));
        match paint {
            Paint::Color(x) => {
                trace(c, paths, m);
                CGContext::set_fill_color_with_color(c, Some(&color(*x)));
                if even_odd { CGContext::eo_fill_path(c) } else { CGContext::fill_path(c) }
            }
            g => {
                clip(c, paths, m, even_odd);
                self.gradient(c, g, m)
            }
        }
        CGContext::restore_g_state(c)
    }
    fn stroked(&self, c: Option<&CGContext>, paths: &[Outline], pen: &Pen, paint: &Paint, m: &Mat, b: Blend) {
        CGContext::save_g_state(c);
        CGContext::set_blend_mode(c, blend(b));
        CGContext::concat_ctm(c, affine(m));
        trace(c, paths, &Mat::ONE);
        CGContext::set_line_width(c, pen.width);
        CGContext::set_line_cap(c, match pen.cap { 1 => CGLineCap::Butt, 3 => CGLineCap::Square, _ => CGLineCap::Round });
        CGContext::set_line_join(c, match pen.join { 1 => CGLineJoin::Miter, 3 => CGLineJoin::Bevel, _ => CGLineJoin::Round });
        CGContext::set_miter_limit(c, pen.miter);
        if !pen.dash.is_empty() {
            // (an odd number of lengths goes on with dashes and gaps exchanged, which the system does by itself)
            let d: Vec<f64> = pen.dash.clone();
            // SAFETY: as many lengths as are said; they are copied.
            unsafe { CGContext::set_line_dash(c, pen.phase, d.as_ptr(), d.len()) }
        }
        match paint {
            Paint::Color(x) => {
                CGContext::set_stroke_color_with_color(c, Some(&color(*x)));
                CGContext::stroke_path(c)
            }
            g => {
                // (a path stays where it is when the space that it was drawn in is left)
                CGContext::replace_path_with_stroked_path(c);
                CGContext::restore_g_state(c);
                CGContext::save_g_state(c);
                CGContext::set_blend_mode(c, blend(b));
                CGContext::clip(c);
                self.gradient(c, g, m)
            }
        }
        CGContext::restore_g_state(c)
    }
    /// Over everything that is not clipped away: pixels of ours (the system draws them in steps that lie beside where they should).
    fn gradient(&self, c: Option<&CGContext>, g: &Paint, m: &Mat) {
        let b = CGContext::clip_bounding_box(c);
        let (x0, y0) = (b.origin.x.floor().clamp(0.0, self.w as f64), b.origin.y.floor().clamp(0.0, self.h as f64));
        let (x1, y1) = ((b.origin.x + b.size.width).ceil().clamp(0.0, self.w as f64), (b.origin.y + b.size.height).ceil().clamp(0.0, self.h as f64));
        if !(x1 > x0 && y1 > y0) {
            return;
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let Some(px) = lottie::ramp(g, m, [x0 as u32, y0 as u32], [w, h]) else { return };
        let Ok(i) = picture(px, w, h) else { return };
        CGContext::set_interpolation_quality(c, CGInterpolationQuality::None);
        CGContext::translate_ctm(c, x0, y1);
        CGContext::scale_ctm(c, 1.0, -1.0);
        CGContext::draw_image(c, rect(w as f64, h as f64), Some(&i))
    }
}
/// Premultiplied pixels of 16 bits in sRGB.
fn picture(px: Vec<u16>, w: u32, h: u32) -> Result<CFRetained<CGImage>> {
    let bytes: Vec<u8> = px.into_iter().flat_map(u16::to_le_bytes).collect();
    let d = CFData::from_bytes(&bytes);
    let p = CGDataProvider::with_cf_data(Some(&d)).context("no picture")?;
    let info = CGBitmapInfo(CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order16Little.0);
    // SAFETY: the provider holds w*h pixels of 8 bytes; no decode array.
    let i = unsafe { CGImage::new(w as usize, h as usize, 16, 64, w as usize * 8, Some(&*srgb()?), info, Some(&p), std::ptr::null(), false, CGColorRenderingIntent::RenderingIntentDefault) };
    i.context("no picture")
}
fn font(t: &TextDraw) -> CFRetained<CTFont> {
    let size = t.doc.size.max(0.01);
    let family = if t.family.is_empty() { "Helvetica" } else { &t.family };
    let (n, s) = (CFString::from_str(family), CFString::from_str(&t.style));
    // SAFETY: plain CoreText object creation; dictionaries hold the documented value types.
    unsafe {
        let a = if t.style.is_empty() {
            CFDictionary::<CFString, CFType>::from_slices(&[kCTFontFamilyNameAttribute], &[n.as_ref() as &CFType])
        } else {
            CFDictionary::<CFString, CFType>::from_slices(&[kCTFontFamilyNameAttribute, kCTFontStyleNameAttribute], &[n.as_ref() as &CFType, s.as_ref()])
        };
        CTFont::with_font_descriptor(&CTFontDescriptor::with_attributes(a.as_opaque()), size, std::ptr::null())
    }
}
/// A text in its own space: the first line stands on the origin, or in its box.
fn written(c: Option<&CGContext>, t: &TextDraw, m: &Mat) {
    let Some(ctx) = c else { return };
    let d = &t.doc;
    let f = font(t);
    let number = |x: f64| CFNumber::new_f64(x);
    // (letters take the colour of the context; what has colours of its own keeps them)
    let line = |s: &str, stroke: bool| -> Option<CFRetained<CTLine>> {
        let text = CFString::from_str(s);
        let track = number(d.tracking / 1000.0 * d.size);
        let yes = CFBoolean::new(true);
        let width = number(d.stroke.map_or(0.0, |s| s.1) / d.size.max(0.01) * 100.0);
        // SAFETY: constant keys and the documented value types.
        unsafe {
            let mut keys: Vec<&CFString> = vec![kCTFontAttributeName, kCTForegroundColorFromContextAttributeName];
            let mut vals: Vec<&CFType> = vec![f.as_ref(), yes.as_ref()];
            if d.tracking != 0.0 {
                keys.push(kCTTrackingAttributeName);
                vals.push(track.as_ref())
            }
            if stroke {
                keys.push(kCTStrokeWidthAttributeName);
                vals.push(width.as_ref())
            }
            let a = CFDictionary::<CFString, CFType>::from_slices(&keys, &vals);
            let s = CFAttributedString::new(None, Some(&text), Some(a.as_opaque()))?;
            Some(CTLine::with_attributed_string(&s))
        }
    };
    let wide = |l: &CTLine| {
        // SAFETY: no pointers are given to be written to.
        unsafe { l.typographic_bounds(std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) }
    };
    // lines: as they are written, and in a box as they fit
    let mut lines: Vec<String> = vec![];
    for s in d.text.split('\n').take(2000) {
        match d.size_box {
            Some([w, _]) if w > 0.0 => lines.extend(wrapped(s, w, &|x| line(x, false).map_or(0.0, |l| wide(&l)))),
            _ => lines.push(s.into()),
        }
    }
    CGContext::save_g_state(c);
    CGContext::concat_ctm(c, affine(m));
    let (x0, w, y0) = match d.size_box {
        // SAFETY: plain metric of a font.
        Some([w, _]) => (d.place[0], w, d.place[1] + unsafe { f.ascent() }),
        None => (0.0, 0.0, 0.0),
    };
    let put = |s: &str, n: usize, stroke: bool| {
        let Some(l) = line(s, stroke) else { return };
        let x = x0
            + match d.justify {
                1 => w - wide(&l),
                2 => (w - wide(&l)) / 2.0,
                _ => 0.0,
            };
        CGContext::set_text_matrix(c, CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: -1.0, tx: 0.0, ty: 0.0 });
        CGContext::set_text_position(c, x, y0 + n as f64 * d.line - d.shift);
        // SAFETY: a valid line and context.
        unsafe { l.draw(ctx) }
    };
    let fill = || {
        if let Some(x) = d.fill {
            CGContext::set_fill_color_with_color(c, Some(&color(x)));
            lines.iter().enumerate().for_each(|(n, s)| put(s, n, false))
        }
    };
    let stroke = || {
        if let Some((x, _)) = d.stroke {
            CGContext::set_stroke_color_with_color(c, Some(&color(x)));
            CGContext::set_line_join(c, CGLineJoin::Round);
            lines.iter().enumerate().for_each(|(n, s)| put(s, n, true))
        }
    };
    if d.stroke_over {
        fill();
        stroke()
    } else {
        stroke();
        fill()
    }
    CGContext::restore_g_state(c)
}
/// Words as they fit; where there are none (Han, kana) letters.
fn wrapped(s: &str, w: f64, wide: &dyn Fn(&str) -> f64) -> Vec<String> {
    let (mut out, mut now) = (vec![], String::new());
    let mut parts: Vec<String> = vec![];
    for c in s.chars() {
        let free = |c: char| c == ' ' || matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFD);
        // (what closes goes with what is before it)
        let closes = "、。，．！？；：）」』】》’”,.!?;:)".contains(c);
        match parts.last_mut() {
            Some(p) if closes || !free(c) && !p.ends_with(|x| free(x) && x != ' ') && !p.ends_with(' ') => p.push(c),
            Some(p) if c == ' ' => p.push(c),
            _ => parts.push(c.to_string()),
        }
    }
    for p in parts {
        if !now.is_empty() && wide((now.clone() + &p).trim_end()) > w {
            out.push(std::mem::take(&mut now).trim_end().to_string())
        }
        now.push_str(&p)
    }
    out.push(now.trim_end().to_string());
    out
}

// ------------------------------------------------------------------ as a clip
pub struct Moving {
    path: PathBuf,
    file: FileId,
    film: Film,
    info: VideoStream,
    over: Overrides,
    long_side: u16,
    view: View,
}
impl Moving {
    pub fn new(path: &Path, d: &Decode, view: View) -> Result<Moving> {
        let film = Film::open(path, d.part)?;
        let info = film.stream();
        Ok(Moving { path: path.into(), file: FileId::of_alone(path)?, film, info, over: d.over.map(), long_side: d.long_side, view })
    }
}
impl Pictures for Moving {
    fn info(&self) -> &VideoStream {
        &self.info
    }
    fn count(&self) -> i64 {
        self.info.frames
    }
    fn at(&self, t: Time) -> i64 {
        self.info.rate.to_frame(t).clamp(0, self.info.frames - 1)
    }
    fn pts(&self, i: i64) -> Time {
        self.info.rate.from_frame(i)
    }
    fn unchanged(&self) -> Result<()> {
        ensure!(FileId::of_alone(&self.path)? == self.file, "{} was exchanged or changed since it was opened", self.path.display());
        Ok(())
    }
    fn decode(&self, i: i64) -> Result<(VideoFrame, Option<Fault>)> {
        self.unchanged()?;
        let (all, part) = match self.view.long {
            0 => {
                let (w, h) = self.film.size(self.long_side);
                ([w, h], [0, 0, w, h])
            }
            _ => self.view.pixels(self.film.a.w, self.film.a.h),
        };
        let px = self.film.draw(i as f64, &self.over, all, part).with_context(|| format!("frame {i} of {}", self.path.display()))?;
        let [x, y, w, h] = part;
        let mut pb = PixelBuffer::new(w, h, pn_gpu::fourcc(b"l64r"))?;
        pb.map_write(0, |d, row| {
            for (o, r) in d.chunks_mut(row).zip(px.chunks_exact(w as usize * 4)) {
                for (o, v) in o.as_chunks_mut::<2>().0.iter_mut().zip(r) {
                    *o = v.to_le_bytes()
                }
            }
        })?;
        let pb = pb.freeze();
        let planes = format::planes(&pb)?;
        let crop = [-(x as f32), -(y as f32), all[0] as f32, all[1] as f32];
        let crop = if self.view.long > 0 { crop } else { [0., 0., w as f32, h as f32] };
        let color = FrameColor { matrix: 0, full_range: true, siting: 1, ..Default::default() };
        Ok((VideoFrame { index: i, pts: self.pts(i), dur: self.pts(i + 1) - self.pts(i), crop, layout: Layout::Rgba, color, planes, pb, concealed: false }, None))
    }
}
