//! Still images through ImageIO, with pixel data read in its native precision; DPX and EXR writing is our own.
use super::cf::*;
use super::{cineon, dpx, exr, icc};
use crate::*;
use half::f16;
use objc2_core_foundation::*;
use objc2_core_graphics::*;
use objc2_image_io::*;
use std::borrow::Cow;
use std::ffi::c_void;
use std::ptr::NonNull;

unsafe extern "C-unwind" {
    pub fn CGBitmapContextCreate(
        data: *mut c_void,
        w: usize,
        h: usize,
        bits: usize,
        bytes_per_row: usize,
        space: Option<&CGColorSpace>,
        info: u32,
    ) -> Option<NonNull<CGContext>>;
}
/// "pounce.color_space=<id>" in the image description keeps ids that no color profile can express.
const TAG: &str = "pounce.color_space=";
pub const MAX_PIXELS: usize = 1 << 29;
const FLOAT: u32 = CGImageComponentInfo::Float.0;
const LE16: u32 = CGImageByteOrderInfo::Order16Little.0;
const BE16: u32 = CGImageByteOrderInfo::Order16Big.0;
const LE32: u32 = CGImageByteOrderInfo::Order32Little.0;
const BE32: u32 = CGImageByteOrderInfo::Order32Big.0;

fn named(name: &CFString) -> Option<CFRetained<CGColorSpace>> {
    CGColorSpace::with_name(Some(name))
}
/// Color space to embed for a registry id; None = leave untagged (camera log and other spaces without a profile).
fn color_space_for(id: &str) -> Option<CFRetained<CGColorSpace>> {
    system_space(id).or_else(|| {
        let p = cfdata(&icc::profile(pn_color::find_space(id).map_or(id, |d| d.id))?);
        // SAFETY: the data outlives the call.
        unsafe { CGColorSpace::with_icc_data(Some(p.as_ref())) }
    })
}
/// A space the system knows by name.
fn system_space(id: &str) -> Option<CFRetained<CGColorSpace>> {
    // SAFETY: constant names exported by CoreGraphics.
    unsafe {
        match pn_color::find_space(id).map_or(id, |d| d.id) {
            "srgb" => named(kCGColorSpaceSRGB),
            "display-p3" => named(kCGColorSpaceDisplayP3),
            "adobe-rgb" => named(kCGColorSpaceAdobeRGB1998),
            "pq" => named(kCGColorSpaceITUR_2100_PQ),
            "hlg" => named(kCGColorSpaceITUR_2100_HLG),
            "p3d65-pq" => named(kCGColorSpaceDisplayP3_PQ),
            "acescg" => named(kCGColorSpaceACESCGLinear),
            _ => None,
        }
    }
}
/// Registry id of an embedded color space; None = unknown to the registry.
fn identify(cs: &CGColorSpace) -> Option<&'static str> {
    if let Some(p) = CGColorSpace::icc_data(Some(cs)) {
        if let Some(id) = icc::identify(&p.to_vec()) {
            return Some(id);
        }
    }
    let name = CGColorSpace::name(Some(cs))?;
    // SAFETY: constant names exported by CoreGraphics.
    unsafe {
        let table: [(&CFString, &'static str); 24] = [
            (kCGColorSpaceSRGB, "srgb"),
            (kCGColorSpaceExtendedSRGB, "srgb"),
            (kCGColorSpaceGenericGrayGamma2_2, "srgb"),
            (kCGColorSpaceExtendedGray, "srgb"),
            (kCGColorSpaceDisplayP3, "display-p3"),
            (kCGColorSpaceExtendedDisplayP3, "display-p3"),
            (kCGColorSpaceAdobeRGB1998, "adobe-rgb"),
            (kCGColorSpaceLinearSRGB, "linear-rec709"),
            (kCGColorSpaceExtendedLinearSRGB, "linear-rec709"),
            (kCGColorSpaceLinearGray, "linear-rec709"),
            (kCGColorSpaceExtendedLinearGray, "linear-rec709"),
            (kCGColorSpaceLinearITUR_2020, "linear-rec2020"),
            (kCGColorSpaceExtendedLinearITUR_2020, "linear-rec2020"),
            (kCGColorSpaceLinearDisplayP3, "linear-p3d65"),
            (kCGColorSpaceExtendedLinearDisplayP3, "linear-p3d65"),
            (kCGColorSpaceACESCGLinear, "acescg"),
            // the curve in its profile is the camera's, and the system shows its codes with gamma 2.4 all the same (tests/profiles_709.rs): finished pictures
            (kCGColorSpaceITUR_709, "rec709"),
            (kCGColorSpaceITUR_2020, "rec2020"),
            (kCGColorSpaceExtendedITUR_2020, "rec2020"),
            (kCGColorSpaceITUR_2100_PQ, "pq"),
            (kCGColorSpaceITUR_2100_HLG, "hlg"),
            (kCGColorSpaceDisplayP3_PQ, "p3d65-pq"),
            (kCGColorSpaceDCIP3, "p3d65-g26"),
            (kCGColorSpaceCoreMedia709, "rec709"),
        ];
        table.iter().find(|t| *t.0 == *name).map(|t| t.1)
    }
}

// ------------------------------------------------------------------ decoding
pub struct Source {
    s: CFRetained<CGImageSource>,
    props: CFRetained<Dict>,
}
impl Source {
    pub fn open(path: &Path) -> Result<Source> {
        ensure!(path.is_file(), "cannot open {}", path.display());
        let u = url(path)?;
        let own = super::tga::of_file(path);
        // SAFETY: constant keys; valid URL, data and options.
        let s = unsafe {
            match &own {
                Some(d) => {
                    let kind = cfstr("com.truevision.tga-image");
                    let o = dict(&[(kCGImageSourceShouldCache, cfbool(false)), (kCGImageSourceTypeIdentifierHint, kind.as_ref())]);
                    CGImageSource::with_data(&cfdata(d), Some(untyped(&o)))
                }
                None => {
                    let o = dict(&[(kCGImageSourceShouldCache, cfbool(false))]);
                    CGImageSource::with_url(&u, Some(untyped(&o)))
                }
            }
        };
        let s = s.with_context(|| format!("{} is not a readable image", path.display()))?;
        // SAFETY: plain queries on a valid source.
        let props = unsafe { if s.count() == 0 { None } else { s.properties_at_index(0, None) } };
        let props = props.with_context(|| format!("{} is not a readable image", path.display()))?;
        // SAFETY: ImageIO property dictionaries hold CFString keys.
        Ok(Source { s, props: unsafe { CFRetained::cast_unchecked(props) } })
    }
    /// Stored size (before orientation).
    pub fn size(&self) -> (u32, u32) {
        // SAFETY: constant keys.
        unsafe {
            (
                get_i64(&self.props, kCGImagePropertyPixelWidth).unwrap_or(0) as u32,
                get_i64(&self.props, kCGImagePropertyPixelHeight).unwrap_or(0) as u32,
            )
        }
    }
    /// EXIF orientation 1..8.
    pub fn orientation(&self) -> u32 {
        // SAFETY: constant key.
        unsafe { get_i64(&self.props, kCGImagePropertyOrientation) }.filter(|o| (1..=8).contains(o)).unwrap_or(1) as u32
    }
    pub fn depth(&self) -> u8 {
        // SAFETY: constant key.
        unsafe { get_i64(&self.props, kCGImagePropertyDepth) }.unwrap_or(8).clamp(1, 32) as u8
    }
    pub fn has_alpha(&self) -> bool {
        // SAFETY: constant key.
        unsafe { self.props.get(kCGImagePropertyHasAlpha) }.and_then(|v| as_bool(&v)).unwrap_or(false)
    }
    pub fn kind(&self) -> String {
        // SAFETY: plain query.
        unsafe { self.s.r#type() }.map(|t| t.to_string()).unwrap_or_default()
    }
    fn profile_name(&self) -> Option<String> {
        // SAFETY: constant key.
        unsafe { get_str(&self.props, kCGImagePropertyProfileName) }
    }
    /// Color space id stored by `save_image`.
    fn tagged_space(&self) -> Option<String> {
        // SAFETY: constant keys.
        let text = unsafe {
            [
                (kCGImagePropertyTIFFDictionary, kCGImagePropertyTIFFImageDescription),
                (kCGImagePropertyPNGDictionary, kCGImagePropertyPNGDescription),
                (kCGImagePropertyIPTCDictionary, kCGImagePropertyIPTCCaptionAbstract),
                // (where the description is a person's)
                (kCGImagePropertyTIFFDictionary, kCGImagePropertyTIFFSoftware),
                (kCGImagePropertyPNGDictionary, kCGImagePropertyPNGSoftware),
            ]
            .iter()
            .find_map(|(d, k)| sub(&self.props, d).and_then(|d| get_str(&d, k)).filter(|s| s.contains(TAG)))
        }?;
        let id = text.split(TAG).nth(1)?.split(|c: char| c.is_whitespace() || c == ';').next()?;
        pn_color::find_space(id).map(|d| d.id.to_string())
    }
    pub fn image(&self) -> Result<CFRetained<CGImage>> {
        // SAFETY: constant keys; index 0 exists.
        let i = unsafe {
            let o = dict(&[(kCGImageSourceShouldCache, cfbool(false)), (kCGImageSourceShouldAllowFloat, cfbool(true))]);
            self.s.image_at_index(0, Some(untyped(&o)))
        };
        i.context("the image data is damaged")
    }
    /// One picture of an animation, put together with those before it.
    pub fn picture(&self, i: usize) -> Result<Picture> {
        // SAFETY: constant keys; the index is checked by the system.
        let img = unsafe {
            let o = dict(&[(kCGImageSourceShouldCache, cfbool(false)), (kCGImageSourceShouldAllowFloat, cfbool(true))]);
            self.s.image_at_index(i, Some(untyped(&o)))
        };
        let img = img.context("the image data is damaged")?;
        Picture::decode(&img, self.tagged_space().as_deref(), self.profile_name().as_deref(), false, self.orientation())
    }
    /// Upright reduced picture with the color space it is stored in.
    pub fn thumbnail(&self, max: u32) -> Result<CFRetained<CGImage>> {
        self.small(max, false)
    }
    /// `stored`: the preview that a camera put into the file does, where there is one.
    fn small(&self, max: u32, stored: bool) -> Result<CFRetained<CGImage>> {
        let n = cfnum32(max.max(1) as i32);
        // SAFETY: constant keys; index 0 exists.
        let i = unsafe {
            let o = dict(&[
                (if stored { kCGImageSourceCreateThumbnailFromImageIfAbsent } else { kCGImageSourceCreateThumbnailFromImageAlways }, cfbool(true)),
                (kCGImageSourceCreateThumbnailWithTransform, cfbool(true)),
                (kCGImageSourceThumbnailMaxPixelSize, n.as_ref()),
                (kCGImageSourceShouldCache, cfbool(false)),
            ]);
            self.s.thumbnail_at_index(0, Some(untyped(&o)))
        };
        i.context("the image data is damaged")
    }
}
/// Stored precision of a picture.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Depth {
    U8,
    U16,
    Float,
}
enum Pix {
    Raw(Raw),
    Rgba(Vec<[f32; 4]>),
}
/// One decoded picture, upright, straight alpha, in its own color space.
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub space: String,
    pub depth: Depth,
    /// Stored size and EXIF orientation.
    sw: usize,
    sh: usize,
    orientation: u32,
    pix: Pix,
}
impl Picture {
    pub fn open(path: &Path) -> Result<Picture> {
        Picture::open_as(path, &Decode::default())
    }
    pub fn open_as(path: &Path, d: &Decode) -> Result<Picture> {
        if super::raw::is_raw(path) {
            let i = super::raw::with(path, &d.raw, false, |r| r.image(&d.raw))?;
            return Ok(Picture::of(i, if d.raw.space == pn_model::RawSpace::Linear { Depth::Float } else { Depth::U16 }));
        }
        if super::vector::is_vector(path) {
            return Ok(Picture::of(super::vector::Vector::open(path, d.part)?.image(d.long_side)?, Depth::U16));
        }
        if d.part > 0 && super::layers::is_layered(path) {
            return super::layers::picture(path, d.part);
        }
        let f = super::track::File::open(path)?;
        ensure!(f.len > 0, "the file is empty");
        let head = f.read(0, f.len.min(1 << 16) as usize)?;
        if cineon::is_cineon(head.bytes()) {
            return Ok(Picture::of(cineon::read(&pn_base::bounded::read(path, pn_base::bounded::PICTURE)?)?, Depth::U16));
        }
        if dpx::is_dpx(head.bytes()) {
            return Ok(Picture::of(dpx::read(&pn_base::bounded::read(path, pn_base::bounded::PICTURE)?)?, Depth::U16));
        }
        if exr::is_exr(head.bytes()) {
            let e = exr::header(head.bytes()).unwrap_or_default();
            return super::exr_read::picture(path, d.part, exr_space(&e));
        }
        if super::j2c::is_j2k(head.bytes()) {
            let i = super::j2c::image(&pn_base::bounded::read(path, pn_base::bounded::PICTURE)?)?;
            return Ok(Picture::of(i, Depth::U16));
        }
        let s = Source::open(path)?;
        let space = s.tagged_space();
        if super::layers::is_layered(path) {
            if let Some((f, depth, srgb)) = super::layers::flat(path)? {
                if srgb {
                    // (its grey by the tone curve of its profile)
                    let o = s.orientation();
                    let (w, h) = (f.width, f.height);
                    let (uw, uh) = if o >= 5 { (h, w) } else { (w, h) };
                    return Ok(Picture { w: uw, h: uh, space: "srgb".into(), depth, sw: w as usize, sh: h as usize, orientation: o, pix: Pix::Rgba(f.px) });
                }
                return Self::flattened(f, depth, &s);
            }
        }
        Self::decode(&*s.image()?, space.as_deref(), s.profile_name().as_deref(), false, s.orientation())
    }
    /// The flattened picture of a document, in the space that the system knows of it.
    fn flattened(f: pn_image::psd::Pixels, depth: Depth, s: &Source) -> Result<Picture> {
        let (w, h) = (f.width, f.height);
        ensure!((w as usize).checked_mul(h as usize).is_some_and(|n| n <= MAX_PIXELS), "image size {w}x{h} is not supported");
        let i = s.image()?;
        let cs = CGImage::color_space(Some(&i));
        let (space, profile) = (s.tagged_space(), s.profile_name());
        let id = space.as_deref().or_else(|| cs.as_ref().and_then(|s| identify(s))).or_else(|| profile.as_deref().and_then(by_profile_name));
        let o = s.orientation();
        let Some(id) = id else {
            // a profile the registry does not know: converted as every picture that has one
            let img = Image { w, h, px: f.px, color_space: String::new() };
            return Self::decode(&*cg_image_in(&img, 16, true, cs.filter(|c| CGColorSpace::model(Some(c)) == CGColorSpaceModel::RGB))?, None, None, false, o);
        };
        let (uw, uh) = if o >= 5 { (h, w) } else { (w, h) };
        Ok(Picture { w: uw, h: uh, space: id.into(), depth, sw: w as usize, sh: h as usize, orientation: o, pix: Pix::Rgba(f.px) })
    }
    pub fn of(i: Image, depth: Depth) -> Picture {
        Picture { w: i.w, h: i.h, space: i.color_space, depth, sw: i.w as usize, sh: i.h as usize, orientation: 1, pix: Pix::Rgba(i.px) }
    }
    /// `space`: what the stored values are known to mean; None = whatever the embedded profile says. `associated`: alpha is premultiplied
    /// even though ImageIO does not say so (EXR).
    fn decode(i: &CGImage, space: Option<&str>, profile_name: Option<&str>, associated: bool, orientation: u32) -> Result<Picture> {
        let c = Some(i);
        let (w, h) = (CGImage::width(c), CGImage::height(c));
        ensure!(w > 0 && h > 0 && w.checked_mul(h).is_some_and(|n| n <= MAX_PIXELS), "image size {w}x{h} is not supported");
        let cs = CGImage::color_space(c);
        let id = space.or_else(|| cs.as_ref().and_then(|s| identify(s))).or_else(|| profile_name.and_then(by_profile_name));
        let float = CGImage::bitmap_info(c).0 & FLOAT != 0;
        let depth = if float {
            Depth::Float
        } else if CGImage::bits_per_component(c) > 8 {
            Depth::U16
        } else {
            Depth::U8
        };
        let (uw, uh) = if orientation >= 5 { (h, w) } else { (w, h) };
        let made =
            |pix, space: &str, depth| Picture { w: uw as u32, h: uh as u32, space: space.into(), depth, sw: w, sh: h, orientation, pix };
        if let (Some(id), Some(r)) = (id, Raw::new(i, associated)) {
            return Ok(made(Pix::Raw(r), id, depth));
        }
        ensure!(space.is_none(), "this pixel layout is not supported");
        // unusual layout, CMYK/indexed, or a profile the registry does not know: CoreGraphics converts, in float and without clipping
        // into what `facts` says of it: sRGB, with numbers below 0 and above 1 where a colour lies outside of it
        let wide = cs.as_ref().is_some_and(|s| s.is_wide_gamut_rgb());
        // SAFETY: constant name exported by CoreGraphics.
        let px = draw(i, w, h, &*named(unsafe { kCGColorSpaceExtendedSRGB }).context("no color space")?)?;
        Ok(made(Pix::Rgba(px), "srgb", if wide { Depth::Float } else { Depth::U16 }))
    }
    /// Upright pixel.
    fn px(&self, x: usize, y: usize) -> [f32; 4] {
        let (w, h) = (self.sw, self.sh);
        let (sx, sy) = match self.orientation {
            2 => (w - 1 - x, y),
            3 => (w - 1 - x, h - 1 - y),
            4 => (x, h - 1 - y),
            5 => (y, x),
            6 => (y, h - 1 - x),
            7 => (w - 1 - y, h - 1 - x),
            8 => (w - 1 - y, x),
            _ => (x, y),
        };
        match &self.pix {
            Pix::Raw(r) => r.px(sx, sy),
            Pix::Rgba(v) => v[sy * w + sx],
        }
    }
    pub fn into_image(self) -> Image {
        let (w, h) = (self.w as usize, self.h as usize);
        if let (1, Pix::Rgba(px)) = (self.orientation, &self.pix) {
            return Image { w: self.w, h: self.h, px: px.clone(), color_space: self.space };
        }
        let mut px = vec![[0f32; 4]; w * h];
        bands(&mut px, w, |y0, b| {
            for (y, row) in b.chunks_mut(w).enumerate() {
                for (x, p) in row.iter_mut().enumerate() {
                    *p = self.px(x, y0 + y)
                }
            }
        });
        Image { w: self.w, h: self.h, px, color_space: self.space }
    }
    /// GPU buffer in the smallest format that keeps the precision: BGRA8, RGBA16 or RGBA half float.
    pub fn buffer(&self) -> Result<PixelBuffer> {
        self.buffer_inside((self.w, self.h))
    }
    /// The same in the middle of a larger picture, which is empty around it (smaller by a whole number where the GPU cannot hold it).
    pub fn buffer_inside(&self, (w, h): (u32, u32)) -> Result<PixelBuffer> {
        ensure!(self.w <= 16384 && self.h <= 16384, "{}x{} is larger than the 16384 pixels per side the GPU supports", self.w, self.h);
        let less = w.max(h).div_ceil(16384).max(1);
        let (ow, oh) = (w.div_ceil(less), h.div_ceil(less));
        let (left, top) = ((w.saturating_sub(self.w) / 2) as usize, (h.saturating_sub(self.h) / 2) as usize);
        let less = less as usize;
        let at = |x: usize, y: usize| -> [f32; 4] {
            if less == 1 && left == 0 && top == 0 && (w, h) == (self.w, self.h) {
                return self.px(x, y);
            }
            let mut sum = [0f32; 4];
            for (x, y) in (0..less * less).map(|i| (x * less + i % less, y * less + i / less)) {
                let (Some(x), Some(y)) = (x.checked_sub(left).filter(|x| *x < self.w as usize), y.checked_sub(top).filter(|y| *y < self.h as usize)) else { continue };
                let p = self.px(x, y);
                (0..4).for_each(|c| sum[c] += p[c])
            }
            sum.map(|v| v / (less * less) as f32)
        };
        let (fmt, size) = match self.depth {
            Depth::U8 => (b"BGRA", 4),
            Depth::U16 => (b"l64r", 8),
            Depth::Float => (b"RGhA", 8),
        };
        let mut pb = PixelBuffer::new(ow, oh, pn_gpu::fourcc(fmt))?;
        let w = ow as usize;
        pb.map_write(0, |d, bpr| {
            bands(d, bpr, |y0, b| {
                for (y, row) in b.chunks_mut(bpr).enumerate() {
                    if row.len() < w * size {
                        continue;
                    }
                    for (x, o) in row[..w * size].chunks_exact_mut(size).enumerate() {
                        let p = at(x, y0 + y);
                        match self.depth {
                            Depth::U8 => {
                                let q = |v: f32| (v.clamp(0., 1.) * 255. + 0.5) as u8;
                                o.copy_from_slice(&[q(p[2]), q(p[1]), q(p[0]), q(p[3])])
                            }
                            Depth::U16 => {
                                for (o, v) in o.as_chunks_mut::<2>().0.iter_mut().zip(p) {
                                    *o = ((v.clamp(0., 1.) * 65535. + 0.5) as u16).to_le_bytes()
                                }
                            }
                            Depth::Float => {
                                for (o, v) in o.as_chunks_mut::<2>().0.iter_mut().zip(p) {
                                    *o = f16::from_f32(v).to_le_bytes()
                                }
                            }
                        }
                    }
                }
            })
        })?;
        Ok(pb.freeze())
    }
}
/// As OpenEXR was read by the system's reader (measurements).
#[cfg(test)]
pub(super) fn through_the_system(path: &Path) -> Result<PixelBuffer> {
    let s = Source::open(path)?;
    Picture::decode(&*s.image()?, Some("linear-rec709"), None, true, s.orientation())?.buffer()
}
pub(super) fn exr_space(e: &exr::Header) -> String {
    e.color_space
        .clone()
        .filter(|id| pn_color::find_space(id).is_some())
        .or_else(|| e.chromaticities.and_then(|c| icc::linear_from_chromaticities(&c)).map(str::to_string))
        .unwrap_or_else(|| "linear-rec709".into())
}
fn by_profile_name(n: &str) -> Option<&'static str> {
    Some(match n {
        "sRGB IEC61966-2.1" => "srgb",
        "Display P3" => "display-p3",
        "Adobe RGB (1998)" => "adobe-rgb",
        _ => return None,
    })
}
/// What is said of a picture that is read by its profile `n`. "HDTV" is what the system gives frames of movies with the tags of BT.709: they have the codes of
/// their movie and are read like it.
fn because(n: &str, cs: &CGColorSpace) -> String {
    // SAFETY: a constant name exported by CoreGraphics.
    let frame = CGColorSpace::name(Some(cs)).is_some_and(|x| unsafe { *kCGColorSpaceCoreMedia709 == *x });
    let more = if frame { ": a frame of a BT.709 movie, with the codes of that movie and read like it (macOS itself shows this profile with gamma 1.961)" } else { "" };
    format!("color profile {n}{more}")
}
/// Draw into a float bitmap in the given color space.
fn draw(i: &CGImage, w: usize, h: usize, cs: &CGColorSpace) -> Result<Vec<[f32; 4]>> {
    let mut px = vec![[0f32; 4]; w * h];
    let info = CGImageAlphaInfo::PremultipliedLast.0 | FLOAT | LE32;
    // SAFETY: px holds exactly w*h RGBA float pixels and outlives the context.
    let ctx = unsafe { CGBitmapContextCreate(px.as_mut_ptr().cast(), w, h, 32, w * 16, Some(cs), info).map(|c| CFRetained::from_raw(c)) };
    let ctx = ctx.context("cannot create a drawing context")?;
    CGContext::set_blend_mode(Some(&ctx), CGBlendMode::Copy);
    CGContext::draw_image(
        Some(&ctx),
        CGRect { origin: CGPoint { x: 0., y: 0. }, size: CGSize { width: w as f64, height: h as f64 } },
        Some(i),
    );
    drop(ctx);
    for p in px.iter_mut() {
        if p[3] > 0. && p[3] < 1. {
            for c in 0..3 {
                p[c] /= p[3]
            }
        }
    }
    Ok(px)
}
/// Direct view of decoded pixels for interleaved 8/16-bit integer, 10-bit packed and 16/32-bit float layouts.
struct Raw {
    data: CFRetained<CFData>,
    w: usize,
    h: usize,
    bpr: usize,
    /// Components per pixel and bytes per component; 0 bytes = x2r10g10b10 words.
    n: usize,
    size: usize,
    float: bool,
    le: bool,
    swap32: bool,
    gray: bool,
    color_at: usize,
    alpha_at: Option<usize>,
    premultiplied: bool,
}
// SAFETY: the CFData is immutable and only read.
unsafe impl Sync for Raw {}
impl Raw {
    fn new(i: &CGImage, associated: bool) -> Option<Raw> {
        let c = Some(i);
        let (w, h) = (CGImage::width(c), CGImage::height(c));
        let (bpc, bpp, bpr) = (CGImage::bits_per_component(c), CGImage::bits_per_pixel(c), CGImage::bytes_per_row(c));
        let info = CGImage::bitmap_info(c);
        let gray = match CGImage::color_space(c).map(|s| CGColorSpace::model(Some(&s)))? {
            CGColorSpaceModel::RGB => false,
            CGColorSpaceModel::Monochrome => true,
            _ => return None,
        };
        if !CGImage::decode(c).is_null() {
            return None;
        }
        let order = info.0 & CGBitmapInfo::ByteOrderInfoMask.0;
        let alpha = CGImage::alpha_info(c);
        let packing = info.0 & CGBitmapInfo::PixelFormatInfoMask.0;
        let float = info.0 & FLOAT != 0;
        let mut r = Raw {
            data: CGDataProvider::data(CGImage::data_provider(c).as_deref())?,
            w,
            h,
            bpr,
            n: 1,
            size: 0,
            float,
            le: order == LE32,
            swap32: false,
            gray,
            color_at: 0,
            alpha_at: None,
            premultiplied: false,
        };
        if packing == CGImagePixelFormatInfo::RGB101010.0 {
            return (bpp == 32 && alpha == CGImageAlphaInfo::NoneSkipFirst && matches!(order, LE32 | BE32 | 0) && r.fits(4)).then_some(r);
        }
        if packing != CGImagePixelFormatInfo::Packed.0 || !matches!((bpc, float), (8, false) | (16, _) | (32, true)) || bpp % bpc != 0 {
            return None;
        }
        (r.n, r.size) = (bpp / bpc, bpc / 8);
        let color = if gray { 1 } else { 3 };
        (r.alpha_at, r.color_at, r.premultiplied) = match alpha {
            CGImageAlphaInfo::None | CGImageAlphaInfo::NoneSkipLast => (None, 0, false),
            CGImageAlphaInfo::NoneSkipFirst => (None, 1, false),
            CGImageAlphaInfo::Last => (Some(color), 0, associated),
            CGImageAlphaInfo::PremultipliedLast => (Some(color), 0, true),
            CGImageAlphaInfo::First => (Some(0), 1, associated),
            CGImageAlphaInfo::PremultipliedFirst => (Some(0), 1, true),
            _ => return None,
        };
        if r.n < r.color_at + color || r.alpha_at.is_some_and(|a| a >= r.n) {
            return None;
        }
        match (bpc, order) {
            (8, LE32) => r.swap32 = r.n == 4,
            (8, 0 | BE32) => {}
            (16, LE16) | (32, LE32) => r.le = true,
            (16, 0 | BE16) | (32, 0 | BE32) => r.le = false,
            _ => return None,
        }
        let px = r.n * r.size;
        r.fits(px).then_some(r)
    }
    fn fits(&self, pixel: usize) -> bool {
        self.w > 0 && self.h > 0 && self.bpr >= self.w * pixel && self.data.len() >= self.bpr * (self.h - 1) + self.w * pixel
    }
    /// Straight-alpha RGBA of one stored pixel.
    fn px(&self, x: usize, y: usize) -> [f32; 4] {
        // SAFETY: the CFData is immutable for the life of self.
        let d = unsafe { self.data.as_bytes_unchecked() };
        let row = &d[y * self.bpr..];
        if self.size == 0 {
            let b = [row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]];
            let v = if self.le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) };
            let c = |s: u32| (v >> s & 0x3ff) as f32 / 1023.;
            return [c(20), c(10), c(0), 1.];
        }
        let get = |k: usize| -> f32 {
            let o = (x * self.n + if self.swap32 { 3 - k } else { k }) * self.size;
            match (self.size, self.float) {
                (1, _) => row[o] as f32 / 255.,
                (2, false) => {
                    let b = [row[o], row[o + 1]];
                    (if self.le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }) as f32 / 65535.
                }
                (2, true) => {
                    let b = [row[o], row[o + 1]];
                    (if self.le { f16::from_le_bytes(b) } else { f16::from_be_bytes(b) }).to_f32()
                }
                _ => {
                    let b = [row[o], row[o + 1], row[o + 2], row[o + 3]];
                    if self.le { f32::from_le_bytes(b) } else { f32::from_be_bytes(b) }
                }
            }
        };
        let mut p = [0., 0., 0., 1.];
        for (j, v) in p.iter_mut().take(3).enumerate() {
            *v = get(self.color_at + if self.gray { 0 } else { j })
        }
        if let Some(a) = self.alpha_at {
            let a = get(a);
            p[3] = a;
            if self.premultiplied && a > 0. {
                for v in p.iter_mut().take(3) {
                    *v /= a
                }
            }
        }
        p
    }
}
/// Run f over bands of rows on several threads: f(first row, band).
pub fn bands<T: Send>(v: &mut [T], row: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let h = v.len() / row.max(1);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8).min(h.max(1));
    let each = h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (k, part) in v.chunks_mut(each * row).enumerate() {
            let f = &f;
            s.spawn(move || f(k * each, part));
        }
    });
}
/// A JPEG picture in memory as BGRA8, values as stored.
pub fn jpeg(data: &[u8]) -> Result<PixelBuffer> {
    // SAFETY: ImageIO copies what it needs while the data object lives.
    let image = unsafe { CGImageSource::with_data(&cfdata(data), None).and_then(|s| s.image_at_index(0, None)) };
    Picture::decode(&*image.context("damaged JPEG picture")?, Some("srgb"), None, false, 1)?.buffer()
}
/// A picture in memory, values as they are stored, whatever profile says otherwise; none of more than `most` pixels (a small file may be a large picture).
pub fn stored(data: &[u8], most: usize) -> Result<Image> {
    // SAFETY: ImageIO copies what it needs while the data object lives.
    let image = unsafe { CGImageSource::with_data(&cfdata(data), None).and_then(|s| s.image_at_index(0, None)) };
    let image = image.context("a damaged picture, or of a kind that is not read")?;
    let (w, h) = (CGImage::width(Some(&image)), CGImage::height(Some(&image)));
    ensure!(w.checked_mul(h).is_some_and(|n| n <= most), "image size {w}x{h} is not supported");
    Ok(Picture::decode(&image, Some("srgb"), None, false, 1).or_else(|_| Picture::decode(&image, None, None, false, 1))?.into_image())
}
pub fn load(path: &Path) -> Result<Image> {
    let _p = perf::scope("media.load_image");
    Ok(Picture::open(path).with_context(|| format!("loading {}", path.display()))?.into_image())
}
/// What an import needs to know about an image file, without decoding its pixels.
pub struct Facts {
    pub w: u32,
    pub h: u32,
    pub bits: u8,
    pub alpha: bool,
    pub kind: String,
    pub space: String,
    pub reason: String,
    pub rate: Option<FrameRate>,
    pub meta: std::collections::BTreeMap<String, String>,
    /// Camera RAW.
    pub raw: bool,
}
pub fn facts(path: &Path) -> Result<Facts> {
    facts_as(path, &Decode::default())
}
/// The same of a picture of a run (`run`): a DNG that says that it is of a film is one of a sensor.
pub fn facts_in(path: &Path, d: &Decode, run: bool) -> Result<Facts> {
    if run && super::cdng::is_film(path) && let Some(f) = super::cdng::frame(&pn_base::bounded::read(path, pn_base::bounded::PICTURE)?)? {
        let mut meta: std::collections::BTreeMap<String, String> = f.meta.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        if let Some(t) = f.timecode.and_then(|t| super::stamp::of_bytes(t, f.rate)) {
            meta.insert("timecode".into(), t);
        }
        if f.kelvin > 0.0 {
            meta.insert("raw.kelvin".into(), format!("{:.0}", f.kelvin));
        }
        meta.insert("raw.compression".into(), if f.lossless { "lossless" } else { "none" }.into());
        return Ok(Facts {
            w: f.crop[2] as u32,
            h: f.crop[3] as u32,
            bits: f.bits,
            alpha: false,
            kind: super::cdng::KIND.into(),
            space: d.raw.space_id(),
            reason: "camera RAW, developed into this space".into(),
            rate: f.rate,
            meta,
            raw: true,
        });
    }
    facts_as(path, d)
}
pub fn facts_as(path: &Path, d: &Decode) -> Result<Facts> {
    if super::raw::is_raw(path) {
        return raw_facts(path, d);
    }
    if super::vector::is_vector(path) {
        return vector_facts(path, d);
    }
    let mut f = plain_facts(path, d.part)?;
    if super::layers::is_layered(path) {
        super::layers::facts(path, d, &mut f)?
    }
    Ok(f)
}
fn vector_facts(path: &Path, d: &Decode) -> Result<Facts> {
    let v = super::vector::Vector::open(path, d.part)?;
    let mut meta = std::collections::BTreeMap::new();
    if v.pages > 1 {
        meta.insert("pages".into(), v.pages.to_string());
    }
    Ok(Facts {
        w: (v.w.round() as u32).max(1),
        h: (v.h.round() as u32).max(1),
        bits: 16,
        alpha: true,
        kind: if file_ext(&path.to_string_lossy()) == "svg" { "SVG" } else { "PDF" }.into(),
        space: v.space().into(),
        reason: "drawn by the system".into(),
        rate: None,
        meta,
        raw: false,
    })
}
/// The sensitivity that a photograph says it was shot with.
pub(super) fn iso(path: &Path) -> Option<f32> {
    let m = Source::open(path).ok()?.camera();
    m.get("iso")?.parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 1.0)
}
/// The focal length of a photograph in lengths of its longer side, as its file says it.
pub fn focal(path: &Path) -> Option<f64> {
    let s = Source::open(path).ok()?;
    // SAFETY: constant keys.
    let (e, w) = unsafe { (sub(&s.props, kCGImagePropertyExifDictionary)?, get_f64(&s.props, kCGImagePropertyPixelWidth)?) };
    let h = unsafe { get_f64(&s.props, kCGImagePropertyPixelHeight)? };
    let (long, short) = (w.max(h), w.min(h).max(1.0));
    // SAFETY: constant keys.
    let of = unsafe {
        match get_f64(&e, kCGImagePropertyExifFocalLenIn35mmFilm).filter(|f| *f > 0.0) {
            // as wide as a frame with the same diagonal
            Some(f) => f / (36f64.hypot(24.0) * long / long.hypot(short)),
            None => {
                let unit = [(2.0, 25.4), (3.0, 10.0), (4.0, 1.0)].into_iter().find(|u| Some(u.0) == get_f64(&e, kCGImagePropertyExifFocalPlaneResolutionUnit)).map_or(25.4, |u| u.1);
                get_f64(&e, kCGImagePropertyExifFocalLength)? / (long / get_f64(&e, kCGImagePropertyExifFocalPlaneXResolution).filter(|r| *r > 0.0)? * unit)
            }
        }
    };
    (0.2..40.0).contains(&of).then_some(of)
}
/// Size and white balance from the engine that develops it, the rest from the file.
fn raw_facts(path: &Path, d: &Decode) -> Result<Facts> {
    let r = super::raw::known(path)?;
    let (w, h) = (r.w, r.h);
    let s = Source::open(path)?;
    let mut meta = s.camera();
    meta.insert("raw.kelvin".into(), format!("{:.0}", r.kelvin));
    meta.insert("raw.tint".into(), format!("{:.1}", r.tint));
    meta.insert("raw.engine".into(), r.engine.clone());
    meta.insert("raw.lens".into(), if r.lens { "yes" } else { "no" }.into());
    Ok(Facts {
        w,
        h,
        bits: s.depth().max(12),
        alpha: false,
        kind: "RAW".into(),
        space: d.raw.space_id(),
        reason: "camera RAW, developed into this space".into(),
        rate: None,
        meta,
        raw: true,
    })
}
fn plain_facts(path: &Path, part: u16) -> Result<Facts> {
    let f = super::track::File::open(path)?;
    ensure!(f.len > 0, "the file is empty");
    let head = f.read(0, f.len.min(1 << 16) as usize)?;
    if cineon::is_cineon(head.bytes()) {
        let i = cineon::info(head.bytes())?;
        let mut meta = std::collections::BTreeMap::new();
        for (k, v) in [("date", &i.date), ("device", &i.device), ("slate", &i.slate)] {
            if !v.is_empty() {
                meta.insert(k.to_string(), v.clone());
            }
        }
        let (w, h) = i.way.shown(i.w, i.h);
        return Ok(Facts {
            w,
            h,
            bits: 10,
            alpha: false,
            kind: "Cineon".into(),
            space: cineon::SPACE.into(),
            reason: "Cineon files hold film log".into(),
            rate: (i.rate > 0.).then(|| FrameRate::from_f64(i.rate as f64)).flatten(),
            meta,
            raw: false,
        });
    }
    if dpx::is_dpx(head.bytes()) {
        let i = dpx::info(head.bytes())?;
        let space = dpx::color_space(&i);
        let rate = (i.rate > 0.).then(|| FrameRate::from_f64(i.rate as f64)).flatten();
        let mut meta = std::collections::BTreeMap::new();
        if let Some(t) = i.timecode.and_then(|v| super::stamp::of_digits(v, rate)) {
            meta.insert("timecode".to_string(), t);
        }
        for (k, v) in [("encoder", &i.creator), ("date", &i.date), ("device", &i.device), ("slate", &i.slate)] {
            if !v.is_empty() {
                meta.insert(k.to_string(), v.clone());
            }
        }
        let (w, h) = i.way.shown(i.w, i.h);
        return Ok(Facts {
            w,
            h,
            bits: i.bits,
            alpha: i.components == 4,
            kind: "DPX".into(),
            space,
            reason: format!("DPX transfer characteristic {}", i.transfer),
            rate,
            meta,
            raw: false,
        });
    }
    if super::j2c::is_j2k(head.bytes()) {
        let (w, h, bits, alpha, kind, space, reason) = super::j2c::facts(head.bytes())?;
        return Ok(Facts { w, h, bits, alpha, kind, space: space.into(), reason, rate: None, meta: Default::default(), raw: false });
    }
    if exr::is_exr(head.bytes()) {
            let e = exr::header(head.bytes()).unwrap_or_default();
        let rate = e.rate.and_then(|r| (r.0 > 0 && r.1 > 0).then(|| FrameRate::from_f64(r.0 as f64 / r.1 as f64)).flatten());
        let mut meta = std::collections::BTreeMap::new();
        if let Some(t) = e.timecode.and_then(|v| super::stamp::unpack(v, rate)) {
            meta.insert("timecode".into(), t);
        }
        let mut f = Facts { w: 0, h: 0, bits: 16, alpha: false, kind: "OpenEXR".into(), space: exr_space(&e), reason: "OpenEXR header".into(), rate, meta, raw: false };
        super::exr_read::facts(path, part, &mut f)?;
        return Ok(f);
    }
    let s = Source::open(path)?;
    let (w, h) = s.size();
    ensure!(w > 0 && h > 0, "{} has no picture", path.display());
    let (w, h) = if s.orientation() >= 5 { (h, w) } else { (w, h) };
    let (space, reason) = match (s.tagged_space(), s.profile_name()) {
        (Some(t), _) => (t, "written by Pounce".into()),
        (_, Some(n)) => match by_profile_name(&n) {
            Some(id) => (id.to_string(), format!("color profile {n}")),
            None => match s.image().ok().and_then(|i| CGImage::color_space(Some(&i))).and_then(|c| Some((identify(&c)?, because(&n, &c)))) {
                Some((id, why)) => (id.to_string(), why),
                None => ("srgb".into(), format!("unknown color profile {n}, converted")),
            },
        },
        _ => ("srgb".into(), "untagged image".into()),
    };
    let kind = s.kind();
    let kind = match kind.as_str() {
        "public.png" => "PNG",
        "public.jpeg" => "JPEG",
        "public.tiff" => "TIFF",
        "public.heic" | "public.heif" => "HEIC",
        k if k.contains("raw-image") => "RAW",
        k => k.rsplit('.').next().unwrap_or(k),
    }
    .to_string();
    Ok(Facts { w, h, bits: s.depth(), alpha: s.has_alpha(), kind, space, reason, rate: None, meta: s.camera(), raw: false })
}
impl Source {
    /// What a person wrote into it, beside what its camera did.
    fn written(&self) -> std::collections::BTreeMap<String, String> {
        let mut m = std::collections::BTreeMap::new();
        // SAFETY: constant keys.
        unsafe {
            if let Some(i) = sub(&self.props, kCGImagePropertyIPTCDictionary) {
                let words = |k: &CFString| i.get(k).map(|v| match v.downcast_ref::<CFArray>() {
                    Some(a) => (&*(a as *const CFArray as *const CFArray<CFType>)).iter().filter_map(|x| as_string(&x)).collect::<Vec<_>>().join(", "),
                    None => as_string(&v).unwrap_or_default(),
                });
                for (k, n) in [("keywords", kCGImagePropertyIPTCKeywords), ("artist", kCGImagePropertyIPTCByline), ("copyright", kCGImagePropertyIPTCCopyrightNotice), ("title", kCGImagePropertyIPTCObjectName), ("caption", kCGImagePropertyIPTCCaptionAbstract)] {
                    if let Some(w) = words(n).filter(|w| !w.is_empty()) {
                        m.insert(k.to_string(), w);
                    }
                }
                if let Some(r) = get_f64(&i, kCGImagePropertyIPTCStarRating) {
                    m.insert("rating".into(), format!("{r}"));
                }
            }
            if let Some(g) = sub(&self.props, kCGImagePropertyGPSDictionary) {
                if let (Some(a), Some(b)) = (get_f64(&g, kCGImagePropertyGPSLatitude), get_f64(&g, kCGImagePropertyGPSLongitude)) {
                    let sign = |k: &CFString, c: &str| if get_str(&g, k).is_some_and(|s| s == c) { -1.0 } else { 1.0 };
                    m.insert("gps".into(), format!("{:+.4}{:+.4}/", a * sign(kCGImagePropertyGPSLatitudeRef, "S"), b * sign(kCGImagePropertyGPSLongitudeRef, "W")));
                }
            }
        }
        m
    }
    /// EXIF in the vocabulary movies use.
    fn camera(&self) -> std::collections::BTreeMap<String, String> {
        let mut m = std::collections::BTreeMap::new();
        let mut put = |k: &str, v: Option<String>| {
            if let Some(v) = v.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
                m.insert(k.to_string(), v);
            }
        };
        // SAFETY: constant keys.
        unsafe {
            if let Some(t) = sub(&self.props, kCGImagePropertyTIFFDictionary) {
                put("camera.make", get_str(&t, kCGImagePropertyTIFFMake));
                put("camera.model", get_str(&t, kCGImagePropertyTIFFModel));
                put("encoder", get_str(&t, kCGImagePropertyTIFFSoftware).map(|s| s.split_once(&format!("; {TAG}")).map_or(s.clone(), |x| x.0.to_string())));
            }
            if let Some(e) = sub(&self.props, kCGImagePropertyExifDictionary) {
                put("date", get_str(&e, kCGImagePropertyExifDateTimeOriginal));
                put("lens", get_str(&e, kCGImagePropertyExifLensModel));
                put("iso", e.get(kCGImagePropertyExifISOSpeedRatings).and_then(|v| numbers(&v).first().map(|n| format!("{n}"))));
                put(
                    "shutter",
                    get_f64(&e, kCGImagePropertyExifExposureTime)
                        .map(|t| if t < 1. && t > 0. { format!("1/{:.0}", 1. / t) } else { format!("{t}") }),
                );
                put("aperture", get_f64(&e, kCGImagePropertyExifFNumber).map(|n| format!("f/{n}")));
                put("focal_length", get_f64(&e, kCGImagePropertyExifFocalLength).map(|n| format!("{n} mm")));
            }
        }
        m
    }
}
/// What a photograph shows, as fast as the file allows: the preview of the camera, upright, no side longer than `max`. Not what it is developed into.
pub fn preview(path: &Path, max: u32) -> Result<Image> {
    let s = Source::open(path)?;
    // of a JPEG it is small and may have other borders; its picture itself is read at a fraction of its size
    Ok(Picture::decode(&*s.small(max, super::raw::is_raw(path))?, None, None, false, 1)?.into_image())
}
/// The picture that a camera made of its RAW data and stored, in sRGB (`AS_SHOWN`). A file whose preview is none of it (small, or of another shape) has none.
pub fn as_shown(path: &Path) -> Result<Picture> {
    // (a JPEG is read at a half, a quarter: the larger one takes as long again)
    let s = Source::open(path)?;
    let i = s.small(1400, true)?;
    let p = Picture::decode(&i, None, None, false, 1)?;
    // (what the file says of its size is there at once; the engine takes 50 ms to say it)
    let (w, h) = match s.size() {
        (w, h) if w.max(h) > p.w.max(p.h) => if s.orientation() >= 5 { (h, w) } else { (w, h) },
        _ => { let k = super::raw::known(path)?; (k.w, k.h) }
    };
    let shape = (p.w as f64 / p.h as f64) / (w as f64 / h as f64);
    ensure!(p.w.max(p.h) >= 640 && (shape - 1.0).abs() < 0.02, "{}: its preview is {}x{}", path.display(), p.w, p.h);
    if p.space == "srgb" {
        return Ok(p);
    }
    // SAFETY: constant name exported by CoreGraphics.
    let px = draw(&i, p.w as usize, p.h as usize, &*named(unsafe { kCGColorSpaceExtendedSRGB }).context("no color space")?)?;
    Ok(Picture::of(Image { w: p.w, h: p.h, px, color_space: "srgb".into() }, Depth::U16))
}
/// Upright BGRA8 reduction of an image file, composited over black.
pub fn thumbnail(path: &Path, max_w: u32, max_h: u32, d: &Decode) -> Result<(u32, u32, Vec<u8>)> {
    let (img, w, h);
    if super::raw::is_raw(path) && d.raw.reduce == crate::AS_SHOWN {
        img = as_shown(path)?.into_image();
        (w, h) = super::convert::fit(img.w as f64, img.h as f64, max_w, max_h);
    } else if super::raw::is_raw(path) {
        (img, (w, h)) = super::raw::with(path, &d.raw, false, |r| {
            let (w, h) = super::convert::fit(r.w as f64, r.h as f64, max_w, max_h);
            let reduce = (r.w / w.max(1)).clamp(1, 16) as u8;
            Ok((r.image(&pn_model::Develop { reduce, ..d.raw })?, (w, h)))
        })?;
    } else if super::lottie::is_lottie(path) {
        img = super::lottie::Film::open(path, d.part)?.poster((max_w.max(max_h) * 2).clamp(64, 2048) as u16)?;
        (w, h) = super::convert::fit(img.w as f64, img.h as f64, max_w, max_h);
    } else if super::vector::is_vector(path) || d.part > 0 || super::layers::is_layered(path) || super::exr_read::is_file(path) {
        let long_side = if super::vector::is_vector(path) { (max_w.max(max_h) * 2).clamp(64, 2048) as u16 } else { 0 };
        img = Picture::open_as(path, &Decode { long_side, ..*d })?.into_image();
        (w, h) = super::convert::fit(img.w as f64, img.h as f64, max_w, max_h);
    } else if let Ok(s) = Source::open(path) {
        let (sw, sh) = s.size();
        let (sw, sh) = if s.orientation() >= 5 { (sh, sw) } else { (sw, sh) };
        (w, h) = super::convert::fit(sw.max(1) as f64, sh.max(1) as f64, max_w, max_h);
        img = Picture::decode(&*s.thumbnail(w.max(h))?, None, None, false, 1)?.into_image();
    } else {
        img = load(path)?;
        (w, h) = super::convert::fit(img.w as f64, img.h as f64, max_w, max_h);
    }
    let linear = pn_color::find_space(&img.color_space).is_some_and(|d| d.space.tf == pn_color::Transfer::Linear);
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h as usize {
        for x in 0..w as usize {
            // box average of the source footprint
            let (x0, x1) = (x * img.w as usize / w as usize, ((x + 1) * img.w as usize).div_ceil(w as usize).min(img.w as usize));
            let (y0, y1) = (y * img.h as usize / h as usize, ((y + 1) * img.h as usize).div_ceil(h as usize).min(img.h as usize));
            let mut s = [0f32; 3];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let p = img.px[sy * img.w as usize + sx];
                    for c in 0..3 {
                        s[c] += p[c] * p[3]
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)).max(1) as f32;
            let q = |v: f32| {
                let v = (v / n).clamp(0., 1.);
                ((if linear { pn_color::Transfer::Srgb.encode(v as f64) as f32 } else { v }) * 255. + 0.5) as u8
            };
            out.extend([q(s[2]), q(s[1]), q(s[0]), 255]);
        }
    }
    Ok((w, h, out))
}

// ------------------------------------------------------------------ encoding
fn cg_image(img: &Image, bits: usize, alpha: bool) -> Result<CFRetained<CGImage>> {
    cg_image_in(img, bits, alpha, color_space_for(&img.color_space))
}
fn cg_image_in(img: &Image, bits: usize, alpha: bool, cs: Option<CFRetained<CGColorSpace>>) -> Result<CFRetained<CGImage>> {
    ensure!(img.px.len() == img.w as usize * img.h as usize, "image is empty");
    let mut r = Rows::of(img.w as usize, img.h as usize, bits, alpha)?;
    r.put(0, &img.px);
    r.image(cs)
}
/// A picture as its file has it, written while its rows come: in floats a photo of 60 megapixels is a gigabyte.
pub struct Rows {
    data: CFRetained<CFMutableData>,
    w: usize,
    h: usize,
    bits: usize,
    alpha: bool,
}
impl Rows {
    fn of(w: usize, h: usize, bits: usize, alpha: bool) -> Result<Rows> {
        ensure!(w > 0 && h > 0, "image is empty");
        let r = Rows { data: CFMutableData::new(None, 0).context("out of memory")?, w, h, bits, alpha };
        CFMutableData::set_length(Some(&r.data), (r.row() * h) as CFIndex);
        ensure!(r.data.length() as usize == r.row() * h, "out of memory");
        Ok(r)
    }
    /// An opaque picture for a file of this kind. None: files of this kind are made of floats.
    pub fn new(w: u32, h: u32, f: ImageFormat) -> Result<Option<Rows>> {
        kind(f).map(|(_, bits, _)| Rows::of(w as usize, h as usize, bits, false)).transpose()
    }
    fn parts(&self) -> usize {
        if self.alpha { 4 } else { 3 }
    }
    fn row(&self) -> usize {
        self.w * self.parts() * self.bits / 8
    }
    /// Rows from this one on.
    pub fn put(&mut self, from: usize, px: &[[f32; 4]]) {
        let (w, n, row, bits, alpha) = (self.w, self.parts(), self.row(), self.bits, self.alpha);
        // SAFETY: the data object holds so many bytes, and is seen by nobody else as long as this is.
        let bytes = unsafe { std::slice::from_raw_parts_mut(CFMutableData::mutable_byte_ptr(Some(&self.data)), row * self.h) };
        bands(&mut bytes[from * row..][..px.len() / w * row], row, |first, part| {
            for (y, out) in part.chunks_exact_mut(row).enumerate().map(|(i, r)| (first + i, r)) {
                let px = &px[y * w..(y + 1) * w];
                if bits == 8 {
                    // pictures have more than 256 levels; what is a level stays one
                    let noise = pn_color::dither::Row::of(from + y);
                    for (x, (p, o)) in px.iter().zip(out.chunks_exact_mut(n)).enumerate() {
                        let k = if alpha { 1.0 } else { p[3] };
                        (0..3).for_each(|c| o[c] = noise.quantize(p[c] * k, 255., x, c) as u8);
                        if alpha {
                            o[3] = (p[3].clamp(0., 1.) * 255. + 0.5) as u8
                        }
                    }
                    continue;
                }
                for (p, o) in px.iter().zip(out.chunks_exact_mut(n * 2)) {
                    for c in 0..n {
                        let x = if !alpha { p[c] * p[3] } else { p[c] };
                        o[c * 2..c * 2 + 2].copy_from_slice(&((x.clamp(0., 1.) * 65535. + 0.5) as u16).to_le_bytes())
                    }
                }
            }
        });
    }
    fn image(self, cs: Option<CFRetained<CGColorSpace>>) -> Result<CFRetained<CGImage>> {
        let info = (if self.alpha { CGImageAlphaInfo::Last.0 } else { CGImageAlphaInfo::None.0 }) | if self.bits == 16 { LE16 } else { 0 };
        let cs = cs.or_else(CGColorSpace::new_device_rgb);
        let provider = CGDataProvider::with_cf_data(Some(&self.data)).context("image data")?;
        // SAFETY: the provider owns exactly h rows of w*n components.
        let i = unsafe {
            CGImage::new(
                self.w,
                self.h,
                self.bits,
                self.bits * self.parts(),
                self.row(),
                cs.as_deref(),
                CGBitmapInfo(info),
                Some(&provider),
                std::ptr::null(),
                false,
                CGColorRenderingIntent::RenderingIntentDefault,
            )
        };
        i.context("cannot create the image")
    }
    /// The file of it.
    pub fn encode(self, space: &str, f: ImageFormat, quality: f32, said: Option<&Said>) -> Result<Vec<u8>> {
        let _p = perf::scope("media.encode_image");
        let _encoder = (f == ImageFormat::Heic).then(super::write::encoder::exclusive).transpose()?;
        file_of(&*self.image(color_space_for(space))?, space, f, quality, said)
    }
}
/// How the system calls a kind of file, the bits that it is given, and whether it has transparency. None: it is written here.
fn kind(f: ImageFormat) -> Option<(&'static str, usize, bool)> {
    Some(match f {
        ImageFormat::Png8 => ("public.png", 8, true),
        ImageFormat::Png16 => ("public.png", 16, true),
        ImageFormat::Jpeg => ("public.jpeg", 8, false),
        // HEIC carries 10 bits; give the encoder 16-bit input
        ImageFormat::Heic => ("public.heic", 16, true),
        ImageFormat::Tiff8 => ("public.tiff", 8, true),
        ImageFormat::Tiff16 => ("public.tiff", 16, true),
        _ => return None,
    })
}
pub fn encode(img: &Image, f: ImageFormat, quality: f32) -> Result<Vec<u8>> {
    encode_as(img, f, quality, false)
}
pub fn encode_said(img: Image, f: ImageFormat, quality: f32, said: Option<&Said>) -> Result<Vec<u8>> {
    encode_with(Cow::Owned(img), f, quality, false, said)
}
/// `alpha`: a channel of transparency also where everything is opaque.
pub fn encode_as(img: &Image, f: ImageFormat, quality: f32, alpha: bool) -> Result<Vec<u8>> {
    encode_with(Cow::Borrowed(img), f, quality, alpha, None)
}
/// The parts of `said` that the file of the picture has: (the dictionary that they are in, name, value).
fn said_of(said: &Said) -> Vec<(&'static CFString, Vec<(CFRetained<CFString>, CFRetained<CFType>)>)> {
    let from = said.from.as_ref().and_then(|p| Source::open(p).ok());
    let text = |s: &str| -> CFRetained<CFType> { CFRetained::from(&*cfstr(s)) };
    let list = |v: &[String]| -> CFRetained<CFType> { let v: Vec<CFRetained<CFString>> = v.iter().map(|k| cfstr(k)).collect(); CFRetained::from(CFArray::from_retained_objects(&v).as_opaque()) };
    // SAFETY: constant keys.
    let (exif, tiff, gps, iptc) = unsafe { (kCGImagePropertyExifDictionary, kCGImagePropertyTIFFDictionary, kCGImagePropertyGPSDictionary, kCGImagePropertyIPTCDictionary) };
    let own = |d: &'static CFString, keep: &dyn Fn(&str) -> bool| -> Vec<(CFRetained<CFString>, CFRetained<CFType>)> {
        let Some(x) = from.as_ref().and_then(|s| sub(&s.props, d)) else { return vec![] };
        let (k, v) = x.to_vecs();
        k.into_iter().zip(v).filter(|(k, _)| keep(&k.to_string())).collect()
    };
    let mut out = vec![];
    // what is about the pixels of the file it is from, or that only its maker reads, stays there
    out.push((exif, own(exif, &|k| !k.starts_with("Pixel") && k != "MakerNote" && k != "ColorSpace" && !k.starts_with("ComponentsConfiguration"))));
    let mut t = own(tiff, &|k| matches!(k, "Make" | "Model" | "DateTime" | "Artist" | "Copyright"));
    if said.place {
        out.push((gps, own(gps, &|_| true)))
    }
    let mut i: Vec<(CFRetained<CFString>, CFRetained<CFType>)> = vec![];
    let set = |v: &mut Vec<(CFRetained<CFString>, CFRetained<CFType>)>, k: &CFString, x: CFRetained<CFType>| {
        v.retain(|(a, _)| **a != *k);
        v.push((CFRetained::from(k), x))
    };
    // SAFETY: constant keys.
    unsafe {
        if !said.artist.is_empty() {
            set(&mut t, kCGImagePropertyTIFFArtist, text(&said.artist));
            set(&mut i, kCGImagePropertyIPTCByline, list(std::slice::from_ref(&said.artist)))
        }
        if !said.copyright.is_empty() {
            set(&mut t, kCGImagePropertyTIFFCopyright, text(&said.copyright));
            set(&mut i, kCGImagePropertyIPTCCopyrightNotice, text(&said.copyright))
        }
        if !said.title.is_empty() {
            set(&mut i, kCGImagePropertyIPTCObjectName, text(&said.title))
        }
        if !said.caption.is_empty() {
            set(&mut i, kCGImagePropertyIPTCCaptionAbstract, text(&said.caption))
        }
        if !said.keywords.is_empty() {
            set(&mut i, kCGImagePropertyIPTCKeywords, list(&said.keywords))
        }
        if let Some(r) = said.rating.filter(|r| *r != 0) {
            set(&mut i, kCGImagePropertyIPTCStarRating, CFRetained::from(&*cfnum(r as i64)))
        }
    }
    out.push((tiff, t));
    out.push((iptc, i));
    out.retain(|(_, v)| !v.is_empty());
    out
}
fn encode_with(img: Cow<Image>, f: ImageFormat, quality: f32, alpha: bool, said: Option<&Said>) -> Result<Vec<u8>> {
    let _p = perf::scope("media.encode_image");
    let alpha = alpha || img.px.iter().any(|p| p[3] < 1.0);
    let Some((_, bits, may)) = kind(f) else {
        return match f {
            ImageFormat::Dpx10 => dpx::write(&img, 10),
            ImageFormat::Dpx12 => dpx::write(&img, 12),
            ImageFormat::Dpx16 => dpx::write(&img, 16),
            ImageFormat::Cineon => cineon::write(&img),
            ImageFormat::J2c | ImageFormat::Htj2k => super::j2c::write(&img, alpha, 0, f == ImageFormat::Htj2k),
            _ => exr::write(&img, alpha, Default::default()),
        };
    };
    let _encoder = (f == ImageFormat::Heic).then(super::write::encoder::exclusive).transpose()?;
    let i = cg_image(&img, bits, alpha && may)?;
    let space = img.color_space.clone();
    drop(img);
    file_of(&i, &space, f, quality, said)
}
fn file_of(i: &CGImage, space: &str, f: ImageFormat, quality: f32, said: Option<&Said>) -> Result<Vec<u8>> {
    let uti = kind(f).context("no kind of file")?.0;
    let q = cfnumf(quality.clamp(0., 1.) as f64);
    // what a person says of a picture is its description; the colour space is then beside the name of the program
    let tag = match said {
        None => format!("{TAG}{space}"),
        Some(s) => s.caption.clone(),
    };
    let soft = if said.is_some() { format!("Pounce; {TAG}{space}") } else { "Pounce".into() };
    let described = !tag.is_empty();
    let (tag, soft) = (cfstr(&tag), cfstr(&soft));
    let lzw = cfnum32(5);
    let out = CFMutableData::new(None, 0).context("out of memory")?;
    // SAFETY: constant keys; all values are valid CF objects that outlive the calls.
    let ok = unsafe {
        let told = said.map(said_of).unwrap_or_default();
        let mut tiff: Vec<(&CFString, &CFType)> = vec![(kCGImagePropertyTIFFSoftware, soft.as_ref())];
        if described {
            tiff.push((kCGImagePropertyTIFFImageDescription, tag.as_ref()))
        }
        if matches!(f, ImageFormat::Tiff8 | ImageFormat::Tiff16) {
            tiff.push((kCGImagePropertyTIFFCompression, lzw.as_ref()))
        }
        let others: Vec<(&CFString, CFRetained<Dict>)> =
            told.iter().filter(|(d, _)| **d != *kCGImagePropertyTIFFDictionary).map(|(d, v)| (*d, dict(&v.iter().map(|(k, v)| (&**k, &**v)).collect::<Vec<_>>()))).collect();
        tiff.extend(told.iter().filter(|(d, _)| **d == *kCGImagePropertyTIFFDictionary).flat_map(|(_, v)| v.iter().map(|(k, v)| (&**k, &**v))));
        let tiff = dict(&tiff);
        let mut png: Vec<(&CFString, &CFType)> = vec![];
        if described {
            png.push((kCGImagePropertyPNGDescription, tag.as_ref()))
        }
        if said.is_some() {
            png.push((kCGImagePropertyPNGSoftware, soft.as_ref()))
        }
        let png = dict(&png);
        let mut p: Vec<(&CFString, &CFType)> = vec![];
        if matches!(f, ImageFormat::Jpeg | ImageFormat::Heic) {
            p.push((kCGImageDestinationLossyCompressionQuality, q.as_ref()))
        }
        if matches!(f, ImageFormat::Png8 | ImageFormat::Png16) {
            p.push((kCGImagePropertyPNGDictionary, png.as_ref()))
        } else {
            p.push((kCGImagePropertyTIFFDictionary, tiff.as_ref()))
        }
        if said.is_some() && matches!(f, ImageFormat::Png8 | ImageFormat::Png16) {
            p.push((kCGImagePropertyTIFFDictionary, tiff.as_ref()))
        }
        p.extend(others.iter().map(|(k, d)| (*k, d.as_ref())));
        let props = dict(&p);
        let dst = CGImageDestination::with_data(&out, &cfstr(uti), 1, None).with_context(|| format!("this Mac cannot write {uti}"))?;
        dst.add_image(i, Some(untyped(&props)));
        dst.finalize()
    };
    ensure!(ok && !out.is_empty(), "encoding the image failed");
    Ok(if system_space(space).is_some() { out.to_vec() } else { icc::undated(out.to_vec(), space) })
}
/// What people say of a picture, as it stands in its file.
pub fn xmp(path: &Path) -> Result<Vec<u8>> {
    let s = Source::open(path)?;
    // SAFETY: queries on a valid source, without options.
    let d = unsafe { s.s.metadata_at_index(0, None).and_then(|m| m.xmp_data(None)) };
    let d = d.with_context(|| format!("{} is not a readable image", path.display()))?.to_vec();
    // (the space of the colours, in pictures that Pounce wrote without anything else)
    Ok(match String::from_utf8(d) {
        Ok(t) if t.contains(TAG) => t.split_inclusive('\n').map(|l| l.split_once(TAG).map_or(l.to_string(), |(a, b)| a.to_string() + b.find('<').map_or("", |i| &b[i..]))).collect::<String>().into_bytes(),
        Ok(t) => t.into_bytes(),
        Err(e) => e.into_bytes(),
    })
}
/// What a picture file says of itself: its camera, and what a person wrote into it.
pub fn says(path: &Path) -> Result<std::collections::BTreeMap<String, String>> {
    let s = Source::open(path)?;
    let mut m = s.camera();
    m.extend(s.written());
    Ok(m)
}
pub fn save(path: &Path, img: &Image, f: ImageFormat, quality: f32) -> Result<()> {
    write_atomic(path, &encode(img, f, quality)?)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A picture inside of a larger one that the GPU cannot hold is made smaller, whole and in the middle; one that it can is as it was, pixel by pixel.
    #[test]
    fn a_picture_inside_of_another() {
        let dir = std::env::temp_dir().join(format!("pounce-inside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.png");
        let (w, h) = (6u32, 4u32);
        let px = (0..w * h).map(|i| [(i % w) as f32 / 10.0 + 0.2, (i / w) as f32 / 10.0 + 0.2, 1.0, 1.0]).collect();
        save(&p, &Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap();
        let pic = Picture::open(&p).unwrap();
        let read = |b: &PixelBuffer, x: u32, y: u32| b.map_read(0, |d, bpr| <[u8; 4]>::try_from(&d[y as usize * bpr + x as usize * 4..][..4]).unwrap()).unwrap();
        let own = pic.buffer().unwrap();
        assert_eq!((own.width() as u32, own.height() as u32), (w, h));
        let (b, (bw, bh)) = (pic.buffer_inside((10, 9)).unwrap(), (10, 9));
        assert_eq!((b.width() as u32, b.height() as u32), (bw, bh));
        for (x, y) in (0..bw).flat_map(|x| (0..bh).map(move |y| (x, y))) {
            // (9 - 4) / 2 rows above it
            let inside = (2..8).contains(&x) && (2..6).contains(&y);
            assert_eq!(read(&b, x, y), if inside { read(&own, x - 2, y - 2) } else { [0; 4] }, "{x} {y}");
        }
        // 20000 x 4 is held as 10000 x 2
        let b = pic.buffer_inside((20000, 4)).unwrap();
        assert_eq!((b.width(), b.height()), (10000, 2));
        assert!(read(&b, 4900, 0) == [0; 4] && read(&b, 5100, 0) == [0; 4] && read(&b, 5000, 0)[3] == 255, "{:?}", read(&b, 5000, 0));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
