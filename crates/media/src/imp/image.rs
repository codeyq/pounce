//! Still images through ImageIO, with pixel data read in its native precision; DPX and EXR writing is our own.
use super::cf::*;
use super::gain::Gain;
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
pub(super) const FLOAT: u32 = CGImageComponentInfo::Float.0;
const LE16: u32 = CGImageByteOrderInfo::Order16Little.0;
const BE16: u32 = CGImageByteOrderInfo::Order16Big.0;
pub(super) const LE32: u32 = CGImageByteOrderInfo::Order32Little.0;
const BE32: u32 = CGImageByteOrderInfo::Order32Big.0;

fn named(name: &CFString) -> Option<CFRetained<CGColorSpace>> {
    CGColorSpace::with_name(Some(name))
}
/// Color space to embed for a registry id; None = leave untagged (camera log and other spaces without a profile).
pub(super) fn color_space_for(id: &str) -> Option<CFRetained<CGColorSpace>> {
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
    pub(super) fn source(&self) -> &CGImageSource {
        &self.s
    }
    /// The space of the values of a picture of it, by its id and as the system has it. One that the registry does not know is converted to sRGB.
    pub(super) fn space_of(&self, i: &CGImage) -> (String, Option<CFRetained<CGColorSpace>>) {
        let cs = CGImage::color_space(Some(i));
        let id = self.tagged_space().or_else(|| cs.as_ref().and_then(|s| identify(s)).map(str::to_string)).or_else(|| self.profile_name().as_deref().and_then(by_profile_name).map(str::to_string));
        let id = id.unwrap_or_else(|| "srgb".into());
        let own = color_space_for(&id);
        (id, own)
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
impl Pix {
    /// Where red, green and blue are in a pixel of so many bytes, where each is one byte and nothing is transparent.
    fn plain(&self) -> Option<[usize; 3]> {
        let Pix::Raw(r) = self else { return None };
        let at = |j: usize| { let k = r.color_at + if r.gray { 0 } else { j }; if r.swap32 { 3 - k } else { k } };
        (r.size == 1 && !r.float && r.alpha_at.is_none()).then(|| [0, 1, 2].map(at))
    }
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
        if d.gain && s.has_gain() {
            return s.with_gain();
        }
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
    /// A picture as it lies in its file.
    pub(super) fn stored(w: usize, h: usize, orientation: u32, space: String, depth: Depth, px: Vec<[f32; 4]>) -> Picture {
        let (uw, uh) = if orientation >= 5 { (h, w) } else { (w, h) };
        Picture { w: uw as u32, h: uh as u32, space, depth, sw: w, sh: h, orientation, pix: Pix::Rgba(px) }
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
    /// Where an upright pixel is stored.
    fn stored_at(&self, x: usize, y: usize) -> (usize, usize) {
        let (w, h) = (self.sw, self.sh);
        match self.orientation {
            2 => (w - 1 - x, y),
            3 => (w - 1 - x, h - 1 - y),
            4 => (x, h - 1 - y),
            5 => (y, x),
            6 => (y, h - 1 - x),
            7 => (w - 1 - y, h - 1 - x),
            8 => (w - 1 - y, x),
            _ => (x, y),
        }
    }
    /// Upright pixel.
    fn px(&self, x: usize, y: usize) -> [f32; 4] {
        let (w, (sx, sy)) = (self.sw, self.stored_at(x, y));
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
    /// A picture of eight bits without transparency is written into a buffer of its size, each of its colours as `f` makes it. False: it is of another kind.
    fn plain<const N: usize>(&self, pb: &mut pn_gpu::NewPixelBuffer, f: &(impl Fn(&mut [u8; N], [u8; 3]) + Sync)) -> Result<bool> {
        let (Pix::Raw(r), Some(at)) = (&self.pix, self.pix.plain()) else { return Ok(false) };
        let w = self.w as usize;
        pb.map_write(0, |d, bpr| {
            // SAFETY: the CFData is immutable for the life of self; `Raw::new` made sure that it holds all rows.
            let from = unsafe { r.data.as_bytes_unchecked() };
            bands(d, bpr, |y0, b| {
                for (y, row) in b.chunks_mut(bpr).enumerate().filter(|(y, row)| row.len() >= w * N && y0 + y < self.h as usize) {
                    // (one step to the right is the same step everywhere in it)
                    let place = |x: usize| { let (sx, sy) = self.stored_at(x, y0 + y); sy * r.bpr + sx * r.n };
                    let (mut p, step) = (place(0) as isize, if w > 1 { place(1) as isize - place(0) as isize } else { 0 });
                    for o in row[..w * N].as_chunks_mut::<N>().0 {
                        let q = &from[p as usize..][..r.n];
                        f(o, at.map(|i| q[i]));
                        p += step
                    }
                }
            })
        })?;
        Ok(true)
    }
    /// The same, sixteen bits deep.
    pub fn deep(&self, f: &(impl Fn([u8; 3]) -> [u16; 3] + Sync)) -> Result<Option<PixelBuffer>> {
        ensure!(self.w <= 16384 && self.h <= 16384, "{}x{} is larger than the 16384 pixels per side the GPU supports", self.w, self.h);
        let mut pb = PixelBuffer::new(self.w, self.h, pn_gpu::fourcc(b"l64r"))?;
        let there = self.plain(&mut pb, &|o: &mut [u8; 8], c| {
            let [r, g, b] = f(c).map(u16::to_le_bytes);
            *o = [r[0], r[1], g[0], g[1], b[0], b[1], 255, 255]
        })?;
        Ok(there.then(|| pb.freeze()))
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
        // (eight bits without transparency, as a camera stores its pictures, are what they are)
        if (ow, oh) == (self.w, self.h) && (w, h) == (ow, oh) && self.plain(&mut pb, &|o: &mut [u8; 4], [r, g, b]| *o = [b, g, r, 255])? {
            return Ok(pb.freeze());
        }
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
pub(super) fn draw(i: &CGImage, w: usize, h: usize, cs: &CGColorSpace) -> Result<Vec<[f32; 4]>> {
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
/// Bytes of a picture that one thread makes.
const SMALL: usize = 2 << 20;
/// Run f over bands of rows on several threads: f(first row, band).
pub fn bands<T: Send>(v: &mut [T], row: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let h = v.len() / row.max(1);
    // (a small one is done before eight threads have begun; on a full processor each of them may come late)
    if size_of_val(v) <= SMALL {
        return f(0, v);
    }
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
    let data = &*super::jpegs::whole(data);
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
    meta.insert(pn_model::RAW_FULL.into(), format!("{:.3}", r.full));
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
    let mut meta = s.camera();
    if matches!(kind.as_str(), "JPEG" | "HEIC") && s.has_gain() {
        meta.insert(pn_model::decode::GAIN_MAP.into(), "yes".into());
    }
    Ok(Facts { w, h, bits: s.depth(), alpha: s.has_alpha(), kind, space, reason, rate: None, meta, raw: false })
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
        }
        if let Some([a, b]) = self.place() {
            m.insert("gps".into(), format!("{a:+.4}{b:+.4}/"));
        }
        m
    }
    /// Where it was taken, as its camera (or a program since) wrote it: latitude and longitude in degrees, south and west below 0.
    fn place(&self) -> Option<[f64; 2]> {
        // SAFETY: constant keys.
        unsafe {
            let g = sub(&self.props, kCGImagePropertyGPSDictionary)?;
            let (a, b) = (get_f64(&g, kCGImagePropertyGPSLatitude)?, get_f64(&g, kCGImagePropertyGPSLongitude)?);
            let sign = |k: &CFString, c: &str| if get_str(&g, k).is_some_and(|s| s == c) { -1.0 } else { 1.0 };
            Some([a * sign(kCGImagePropertyGPSLatitudeRef, "S"), b * sign(kCGImagePropertyGPSLongitudeRef, "W")]).filter(|p| pn_model::place_of(&pn_model::place_text(*p)).is_some())
        }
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
                // (the time zone of its clock, "+08:00", of cameras since 2016)
                put("date.zone", get_str(&e, kCGImagePropertyExifOffsetTimeOriginal));
                put("lens", get_str(&e, kCGImagePropertyExifLensModel));
                put("camera.serial", get_str(&e, kCGImagePropertyExifBodySerialNumber));
                put("iso", e.get(kCGImagePropertyExifISOSpeedRatings).and_then(|v| numbers(&v).first().map(|n| format!("{n}"))));
                put("shutter", get_f64(&e, kCGImagePropertyExifExposureTime).map(exposed));
                put("aperture", get_f64(&e, kCGImagePropertyExifFNumber).map(|n| format!("f/{}", plain(n, 2))));
                put("focal_length", get_f64(&e, kCGImagePropertyExifFocalLength).map(|n| format!("{} mm", plain(n, 2))));
            }
        }
        // where it was taken is what the file says, as of a film (`pn_model::MediaItem::located`); a place that is told is kept apart from it
        put("gps", self.place().map(pn_model::place_text));
        m
    }
}
/// A number as people say it: 19.35, where a file says 19.350000381513386.
pub(super) fn plain(v: f64, digits: usize) -> String {
    let s = format!("{v:.digits$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}
/// For how long a photo was exposed: 1/250, 1/2.5, 0.8 s. Photos of a group are evened by it: a third of a stop is kept.
pub(super) fn exposed(t: f64) -> String {
    match 1.0 / t {
        _ if !(t > 0.0 && t.is_finite()) => String::new(),
        n if n > 2.5 => format!("1/{}", plain(n, (n < 10.0) as usize)),
        _ => format!("{} s", plain(t, 2)),
    }
}
/// What a photograph shows, as fast as the file allows: the preview of the camera, upright, no side longer than `max`. Not what it is developed into.
pub fn preview(path: &Path, max: u32) -> Result<Image> {
    let s = Source::open(path)?;
    // of a JPEG it is small and may have other borders; its picture itself is read at a fraction of its size
    Ok(Picture::decode(&*s.small(max, super::raw::is_raw(path))?, None, None, false, 1)?.into_image())
}
/// The same for a small picture among many, where nothing is measured: from a smaller one of those that the camera stored, in a third of the time.
pub fn small_preview(path: &Path, max: u32) -> Result<Image> {
    match beside(path, max) {
        Some(p) => Ok(p.into_image()),
        None => preview(path, max),
    }
}
/// When a photo was taken: of camera RAW in a twentieth of the time that the system takes to say all there is to say of it.
pub fn taken(path: &Path) -> Option<String> {
    let f = super::track::File::open(path).ok().filter(|_| super::raw::is_raw(path));
    f.and_then(|f| pn_image::stored::pictures(f.len, &mut |at, b| f.read_into(at, b).is_ok())?.taken).or_else(|| says(path).ok()?.remove("date"))
}
/// The smallest JPEG beside the RAW data that is as large as `max`, reduced to it, and how it is to be turned. The directories of the file say where it is: the system looks at
/// all of the file first, and takes the largest one. None: there is none.
fn stored_beside(path: &Path, max: u32) -> Option<(CFRetained<CGImage>, u32)> {
    if !super::raw::is_raw(path) {
        return None;
    }
    let f = super::track::File::open(path).ok()?;
    let p = pn_image::stored::pictures(f.len, &mut |at, b| f.read_into(at, b).is_ok())?;
    let j = p.for_side(max)?;
    let d = f.read(j.at, j.len as usize).ok()?;
    // SAFETY: constant keys; ImageIO copies what it needs while the data object lives; index 0 exists where there is a picture.
    let i = unsafe {
        let s = CGImageSource::with_data(&cfdata(d.bytes()), Some(untyped(&dict(&[(kCGImageSourceShouldCache, cfbool(false))]))))?;
        let n = cfnum32(max.max(1) as i32);
        let o = dict(&[
            (kCGImageSourceCreateThumbnailFromImageAlways, cfbool(true)),
            (kCGImageSourceCreateThumbnailWithTransform, cfbool(p.orientation == 0)),
            (kCGImageSourceThumbnailMaxPixelSize, n.as_ref()),
            (kCGImageSourceShouldCache, cfbool(false)),
        ]);
        s.thumbnail_at_index(0, Some(untyped(&o)))?
    };
    Some((i, p.orientation.max(1) as u32))
}
fn beside(path: &Path, max: u32) -> Option<Picture> {
    let (i, turned) = stored_beside(path, max)?;
    Picture::decode(&i, None, None, false, turned).ok()
}
/// The smallest JPEG beside the RAW data that has `least` pixels on its longer side, read at the half, the quarter or the eighth of its size that still has them: the system does
/// that in a third of the time that it takes to make another size of it.
fn shown_at(path: &Path, least: u32) -> Option<Picture> {
    let f = super::track::File::open(path).ok().filter(|_| super::raw::is_raw(path))?;
    let p = pn_image::stored::pictures(f.len, &mut |at, b| f.read_into(at, b).is_ok())?;
    let j = p.for_side(least)?;
    let part = [8u32, 4, 2].into_iter().find(|k| j.w.max(j.h) / k >= least).unwrap_or(1);
    let d = f.read(j.at, j.len as usize).ok()?;
    // SAFETY: constant keys; ImageIO copies what it needs while the data object lives; index 0 exists where there is a picture.
    let (i, says) = unsafe {
        let s = CGImageSource::with_data(&cfdata(d.bytes()), Some(untyped(&dict(&[(kCGImageSourceShouldCache, cfbool(false))]))))?;
        let n = cfnum32(part as i32);
        let o = dict(&[(kCGImageSourceSubsampleFactor, n.as_ref()), (kCGImageSourceShouldCache, cfbool(false)), (kCGImageSourceShouldCacheImmediately, cfbool(true))]);
        let own = || {
            let d: CFRetained<Dict> = CFRetained::cast_unchecked(s.properties_at_index(0, None)?);
            get_i64(&d, kCGImagePropertyOrientation)
        };
        let says = if p.orientation == 0 { own() } else { Some(p.orientation as i64) };
        (s.image_at_index(0, Some(untyped(&o)))?, says)
    };
    let p = Picture::decode(&i, None, None, false, says.filter(|o| (1..=8).contains(o)).unwrap_or(1) as u32).ok()?;
    if p.space == "srgb" {
        return Some(p);
    }
    // SAFETY: constant name exported by CoreGraphics.
    let px = draw(&i, p.sw, p.sh, &*named(unsafe { kCGColorSpaceExtendedSRGB })?).ok()?;
    Some(Picture { space: "srgb".into(), depth: Depth::U16, pix: Pix::Rgba(px), ..p })
}
/// `as_shown` for a window: only of a file that has it larger than that.
pub fn as_shown_large(path: &Path) -> Result<Picture> {
    shown_at(path, 1700).filter(|p| p.w.max(p.h) >= 1700).with_context(|| format!("{} has no large preview", path.display()))
}
/// The picture that a camera made of its RAW data and stored, in sRGB (`AS_SHOWN`). A file whose preview is none of it (small, or of another shape) has none. `size`: of the photo.
pub fn as_shown(path: &Path, size: Option<(u32, u32)>) -> Result<Picture> {
    let (w, h) = match size {
        Some(s) => s,
        None => { let k = super::raw::known(path)?; (k.w, k.h) }
    };
    let of_it = |p: &Picture| p.w.max(p.h) >= 640 && ((p.w as f64 / p.h as f64) / (w as f64 / h.max(1) as f64) - 1.0).abs() < 0.02;
    if let Some(p) = shown_at(path, 900).filter(of_it) {
        return Ok(p);
    }
    let p = shown_by_the_system(path)?;
    ensure!(of_it(&p), "{}: its preview is {}x{}", path.display(), p.w, p.h);
    Ok(p)
}
/// What the system takes for the preview of a photo.
fn shown_by_the_system(path: &Path) -> Result<Picture> {
    let i = Source::open(path)?.small(1400, true)?;
    let p = Picture::decode(&i, None, None, false, 1)?;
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
    if super::raw::is_raw(path) && d.raw.reduce >= crate::STANDS_IN {
        let shown = match beside(path, max_w.max(max_h)).filter(|p| p.space == "srgb") {
            Some(p) => p.into_image(),
            None => as_shown(path, None)?.into_image(),
        };
        img = if matches!(d.raw.reduce, crate::AS_LIGHT | crate::AS_LIGHT_LARGE) { super::as_light::of(shown) } else { shown };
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
/// A picture as the system draws it, sixteen bits deep.
pub(super) fn upright(img: &Image) -> Result<CFRetained<CGImage>> {
    cg_image(img, 16, false)
}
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
    data: super::pages::Pages,
    w: usize,
    h: usize,
    bits: usize,
    alpha: bool,
}
impl Rows {
    fn of(w: usize, h: usize, bits: usize, alpha: bool) -> Result<Rows> {
        ensure!(w > 0 && h > 0, "image is empty");
        let row = w * if alpha { 4 } else { 3 } * bits / 8;
        Ok(Rows { data: super::pages::Pages::new(row * h)?, w, h, bits, alpha })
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
    /// Bytes of its pixels.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.data.len()
    }
    /// Rows from this one on.
    pub fn put(&mut self, from: usize, px: &[[f32; 4]]) {
        let (w, n, row, bits, alpha) = (self.w, self.parts(), self.row(), self.bits, self.alpha);
        bands(&mut self.data[from * row..][..px.len() / w * row], row, |first, part| {
            for (y, out) in part.chunks_exact_mut(row).enumerate().map(|(i, r)| (first + i, r)) {
                let px = &px[y * w..(y + 1) * w];
                // (by the vector unit where it is there, the same bytes; the rest one at a time)
                #[cfg(target_arch = "aarch64")]
                let done = if bits == 8 { super::quick::bytes8(px, out, alpha, from + y) } else { super::quick::bytes16(px, out, alpha) };
                #[cfg(not(target_arch = "aarch64"))]
                let done = 0;
                put_plain(&px[done..], &mut out[done * n * bits / 8..], n, bits, alpha, from + y, done);
            }
        });
    }
    fn image(self, cs: Option<CFRetained<CGColorSpace>>) -> Result<CFRetained<CGImage>> {
        let info = (if self.alpha { CGImageAlphaInfo::Last.0 } else { CGImageAlphaInfo::None.0 }) | if self.bits == 16 { LE16 } else { 0 };
        let cs = cs.or_else(CGColorSpace::new_device_rgb);
        let (bits, parts, row) = (self.bits, self.parts(), self.row());
        let provider = CGDataProvider::with_cf_data(Some(&*self.data.cf()?)).context("image data")?;
        // SAFETY: the provider owns exactly h rows of w*n components.
        let i = unsafe {
            CGImage::new(
                self.w,
                self.h,
                bits,
                bits * parts,
                row,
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
    /// The file of it. (A TIFF of 60 megapixels has 360 MB: it is there once, when its pixels are gone.)
    pub fn encode(self, space: &str, f: ImageFormat, quality: f32, said: Option<&Said>, gain: Option<&Gain>) -> Result<Bytes> {
        let _p = perf::scope("media.encode_image");
        let _encoder = (f == ImageFormat::Heic).then(super::write::encoder::exclusive).transpose()?;
        let out = pn_gpu::autorelease(|| written(&*self.image(color_space_for(space))?, space, f, quality, said, gain))?;
        Ok(ended(out, space, f, true))
    }
}
/// The bytes of a file: as the system wrote them, or others.
pub struct Bytes(Held);
enum Held {
    Written(CFRetained<CFMutableData>),
    Own(Vec<u8>),
    /// So many of them.
    Pages(super::pages::Pages, usize),
}
// SAFETY: data that nobody changes any more, of one owner; Core Foundation counts references to it from any thread.
unsafe impl Send for Bytes {}
impl Bytes {
    pub fn into_vec(self) -> Vec<u8> {
        match self.0 {
            Held::Own(v) => v,
            _ => self.to_vec(),
        }
    }
}
impl From<Vec<u8>> for Bytes {
    fn from(v: Vec<u8>) -> Bytes {
        Bytes(Held::Own(v))
    }
}
impl std::ops::Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match &self.0 {
            // SAFETY: nobody changes it as long as it is borrowed (nobody else has it).
            Held::Written(d) => unsafe { d.as_bytes_unchecked() },
            Held::Own(v) => v,
            Held::Pages(p, n) => &p[..*n],
        }
    }
}
/// Pixels of row `y` from `x0` on as `Rows` has them, one at a time: `n` components of `bits` bits, the colours weighed by transparency where it has none.
pub(super) fn put_plain(px: &[[f32; 4]], out: &mut [u8], n: usize, bits: usize, alpha: bool, y: usize, x0: usize) {
    if bits == 8 {
        // pictures have more than 256 levels; what is a level stays one
        let noise = pn_color::dither::Row::of(y);
        for (x, (p, o)) in px.iter().zip(out.chunks_exact_mut(n)).enumerate() {
            let k = if alpha { 1.0 } else { p[3] };
            (0..3).for_each(|c| o[c] = noise.quantize(p[c] * k, 255., x0 + x, c) as u8);
            if alpha {
                o[3] = (p[3].clamp(0., 1.) * 255. + 0.5) as u8
            }
        }
        return;
    }
    for (p, o) in px.iter().zip(out.chunks_exact_mut(n * 2)) {
        for c in 0..n {
            let x = if !alpha { p[c] * p[3] } else { p[c] };
            o[c * 2..c * 2 + 2].copy_from_slice(&((x.clamp(0., 1.) * 65535. + 0.5) as u16).to_le_bytes())
        }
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
pub fn encode_said(img: Image, f: ImageFormat, quality: f32, said: Option<&Said>, gain: Option<&Gain>) -> Result<Vec<u8>> {
    encode_with(Cow::Owned(img), f, quality, false, said, gain)
}
/// `alpha`: a channel of transparency also where everything is opaque.
pub fn encode_as(img: &Image, f: ImageFormat, quality: f32, alpha: bool) -> Result<Vec<u8>> {
    encode_with(Cow::Borrowed(img), f, quality, alpha, None, None)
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
    match said.at.filter(|_| said.place) {
        // SAFETY: constant keys.
        Some([a, o]) => out.push((gps, unsafe {
            [(kCGImagePropertyGPSLatitude, CFRetained::from(&*cfnumf(a.abs()))), (kCGImagePropertyGPSLatitudeRef, text(if a < 0.0 { "S" } else { "N" })), (kCGImagePropertyGPSLongitude, CFRetained::from(&*cfnumf(o.abs()))), (kCGImagePropertyGPSLongitudeRef, text(if o < 0.0 { "W" } else { "E" }))]
                .into_iter()
                .map(|(k, v)| (CFRetained::from(k), v))
                .collect()
        })),
        None if said.place => out.push((gps, own(gps, &|_| true))),
        None => {}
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
fn encode_with(img: Cow<Image>, f: ImageFormat, quality: f32, alpha: bool, said: Option<&Said>, gain: Option<&Gain>) -> Result<Vec<u8>> {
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
    file_of(&i, &space, f, quality, said, gain)
}
fn file_of(i: &CGImage, space: &str, f: ImageFormat, quality: f32, said: Option<&Said>, gain: Option<&Gain>) -> Result<Vec<u8>> {
    file_as(i, space, f, quality, said, gain, true)
}
/// `pack`: a TIFF is compressed here, by LZW with the predictor and on several threads; the system writes it without compression (its LZW has no predictor, takes one thread, and makes
/// files of 16 bits larger than they are without).
fn file_as(i: &CGImage, space: &str, f: ImageFormat, quality: f32, said: Option<&Said>, gain: Option<&Gain>, pack: bool) -> Result<Vec<u8>> {
    Ok(ended(written(i, space, f, quality, said, gain)?, space, f, pack).into_vec())
}
/// The file as the system writes it.
fn written(i: &CGImage, space: &str, f: ImageFormat, quality: f32, said: Option<&Said>, gain: Option<&Gain>) -> Result<CFRetained<CFMutableData>> {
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
    let plain = cfnum32(1);
    let tiff_file = matches!(f, ImageFormat::Tiff8 | ImageFormat::Tiff16);
    let out = super::pages::growing()?;
    // SAFETY: constant keys; all values are valid CF objects that outlive the calls.
    let ok = unsafe {
        let told = said.map(said_of).unwrap_or_default();
        let mut tiff: Vec<(&CFString, &CFType)> = vec![(kCGImagePropertyTIFFSoftware, soft.as_ref())];
        if described {
            tiff.push((kCGImagePropertyTIFFImageDescription, tag.as_ref()))
        }
        if tiff_file {
            tiff.push((kCGImagePropertyTIFFCompression, plain.as_ref()))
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
        if let Some(g) = gain.filter(|_| matches!(f, ImageFormat::Jpeg | ImageFormat::Heic)).and_then(|g| g.info(CGImage::color_space(Some(i)).as_deref())) {
            dst.add_auxiliary_data_info(kCGImageAuxiliaryDataTypeISOGainMap, untyped(&g))
        }
        dst.finalize()
    };
    ensure!(ok && !out.is_empty(), "encoding the image failed");
    Ok(out)
}
/// What is left to do to it, which is nothing most of the time: it is not copied then.
fn ended(out: CFRetained<CFMutableData>, space: &str, f: ImageFormat, pack: bool) -> Bytes {
    let mut out = Bytes(Held::Written(out));
    if pack && matches!(f, ImageFormat::Tiff8 | ImageFormat::Tiff16) {
        let _p = perf::scope("media.pack_tiff");
        // (what would not be smaller stays as it is)
        if let Some((packed, n)) = pn_image::tiff_pack::lzw_predicted_in(&out, |n| super::pages::Pages::new(n).ok()) {
            out = Bytes(Held::Pages(packed, n))
        }
    }
    if system_space(space).is_some() { out } else { icc::undated(out.into_vec(), space).into() }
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
    #[test]
    fn exposures_are_said_as_people_say_them() {
        for (t, want) in [(1.0 / 8000.0, "1/8000"), (0.004, "1/250"), (1.0 / 60.1, "1/60"), (0.125, "1/8"), (1.0 / 3.0, "1/3"), (0.3, "1/3.3"), (0.4, "0.4 s"), (1.0 / 1.3, "0.77 s"), (0.8, "0.8 s"), (1.3, "1.3 s"), (30.0, "30 s"), (0.0, ""), (f64::NAN, ""), (f64::INFINITY, "")] {
            assert_eq!(super::exposed(t), want, "{t}");
        }
        assert_eq!([super::plain(19.350000381513386, 2), super::plain(50.0, 2), super::plain(2.799999952316284, 2)], ["19.35", "50", "2.8"]);
    }
    use super::*;
    /// When a photo was taken is what the system says.
    #[test]
    fn when_photos_were_taken() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| super::super::raw::is_raw(f)) {
            let file = super::super::track::File::open(&f).unwrap();
            let own = pn_image::stored::pictures(file.len, &mut |at, b| file.read_into(at, b).is_ok()).and_then(|p| p.taken);
            assert_eq!((own.as_ref(), own.is_some()), (says(&f).unwrap().get("date"), true), "{}", f.display());
        }
    }
    /// A small preview of a photo shows what its preview does: as large, upright, and not a pixel beside it (nothing that is shifted by one is as near).
    #[test]
    fn small_previews() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
        let mut v: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| super::super::raw::is_raw(f)).collect();
        v.sort();
        if v.is_empty() {
            return println!("no camera RAW files: media/photos");
        }
        for (f, side) in v.iter().flat_map(|f| [324u32, 640, 1200].map(|s| (f, s))) {
            let (a, b) = (preview(f, side).unwrap(), beside(f, side).map(Picture::into_image).unwrap_or_else(|| panic!("{}: no preview was found", f.display())));
            assert!(a.w.abs_diff(b.w) <= 1 && a.h.abs_diff(b.h) <= 1 && a.color_space == b.color_space, "{}: {}x{} {} and {}x{} {}", f.display(), a.w, a.h, a.color_space, b.w, b.h, b.color_space);
            let off = |dx: i64, dy: i64| -> f32 {
                let (w, h) = (a.w.min(b.w) as i64, a.h.min(b.h) as i64);
                let at = |i: &Image, x: i64, y: i64| i.px[(y * i.w as i64 + x) as usize];
                let sum: f32 = (2..h - 2).flat_map(|y| (2..w - 2).map(move |x| (x, y))).map(|(x, y)| { let (p, q) = (at(&a, x, y), at(&b, x + dx, y + dy)); (0..3).map(|c| (p[c] - q[c]).abs()).sum::<f32>() }).sum();
                sum / (3 * (w - 4) * (h - 4)) as f32 * 255.0
            };
            let here = off(0, 0);
            // (fine detail of a file that is read at another fraction of its size)
            assert!(here < 8.0 && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|d| off(d.0, d.1) > here), "{} at {side}: {here:.2} steps of 8 bits apart", f.display());
        }
    }
    /// What stands in for a photo, in a small window and in a large one, is what the system takes for its preview: upright, in the same colours.
    #[test]
    fn large_ones_that_stand_in() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
        let v: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| super::super::raw::is_raw(f)).collect();
        let mut large = 0;
        for f in &v {
            let a = shown_by_the_system(f).unwrap().into_image();
            let mean = |i: &Image, x0: u32, y0: u32| -> [f32; 3] {
                // a tenth of the picture, whatever its size
                let cut = |k: u32, n: u32| (k * n / 10)..((k + 1) * n / 10);
                let (mut s, mut n) = ([0.0; 3], 0.0);
                for (x, y) in cut(y0, i.h).flat_map(|y| cut(x0, i.w).map(move |x| (x, y))) {
                    (0..3).for_each(|c| s[c] += i.px[(y * i.w + x) as usize][c]);
                    n += 1.0
                }
                s.map(|v| v / n)
            };
            for (b, least) in [(as_shown(f, None), 640), (as_shown_large(f), 1700)] {
                let Ok(b) = b else { continue };
                let b = b.into_image();
                assert!(b.w.max(b.h) >= least && (a.w > a.h) == (b.w > b.h), "{}: {}x{} and {}x{}", f.display(), a.w, a.h, b.w, b.h);
                for (x, y) in (0..100).map(|k| (k % 10, k / 10)) {
                    let (p, q) = (mean(&a, x, y), mean(&b, x, y));
                    assert!((0..3).all(|c| (p[c] - q[c]).abs() < 0.03), "{} at {x} {y}: {p:?} and {q:?}", f.display());
                }
                large += 1
            }
        }
        assert!(large + 1 >= 2 * v.len(), "{large} of {}", 2 * v.len());
    }
    /// A small picture that stands in for a photo as light is light (it was the picture itself, and what was changed of it was seen with far too much contrast until the
    /// photo was developed).
    #[test]
    fn small_ones_stand_in_as_light() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| super::super::raw::is_raw(f)) {
            let of = |reduce: u8| thumbnail(&f, 160, 160, &Decode { raw: pn_model::Develop { reduce, ..Default::default() }, ..Default::default() }).unwrap();
            let ((w, h, shown), (_, _, light)) = (of(crate::AS_SHOWN), of(crate::AS_LIGHT));
            let px = shown.as_chunks::<4>().0.iter().map(|c| [c[2], c[1], c[0], 255].map(|v| v as f32 / 255.0)).collect();
            let want = super::super::as_light::of(Image { w, h, px, color_space: "srgb".into() });
            let off = light.as_chunks::<4>().0.iter().zip(&want.px).map(|(a, b)| (a[1] as f32 / 255.0 - b[1]).abs()).sum::<f32>() / want.px.len() as f32;
            assert!(off < 0.02, "{}: {off}", f.display());
        }
    }
    /// Pictures of eight bits that are taken over as they are: each pixel is the one that was worked out, however they are turned.
    #[test]
    fn plain_pictures_are_what_they_are() {
        let dir = std::env::temp_dir().join(format!("pounce-plain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.jpg");
        let (w, h) = (37u32, 22u32);
        let px = (0..w * h).map(|i| [(i % w) as f32 / 40.0, (i / w) as f32 / 30.0, ((i * 7) % 11) as f32 / 11.0, 1.0]).collect();
        save(&p, &Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
        let s = Source::open(&p).unwrap();
        let i = s.image().unwrap();
        for o in 1..=8 {
            let pic = Picture::decode(&i, None, None, false, o).unwrap();
            assert!(pic.pix.plain().is_some());
            let b = pic.buffer().unwrap();
            assert_eq!((b.width(), b.height()), if o >= 5 { (h, w) } else { (w, h) });
            for (x, y) in (0..b.width()).flat_map(|x| (0..b.height()).map(move |y| (x, y))) {
                let got = b.map_read(0, |d, bpr| <[u8; 4]>::try_from(&d[y as usize * bpr + x as usize * 4..][..4]).unwrap()).unwrap();
                let q = pic.px(x as usize, y as usize).map(|v| (v * 255.0 + 0.5) as u8);
                assert_eq!(got, [q[2], q[1], q[0], q[3]], "turned {o}: {x} {y}");
            }
        }
        std::fs::remove_file(&p).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
    /// A TIFF is the file that the system writes without compression, with every value it has (profile, EXIF, IPTC, XMP), and smaller: LZW with the predictor, read
    /// back by the system to the same pixels. (The system's own LZW made files of 16 bits larger than without compression.)
    #[test]
    fn tiff_files_are_smaller_and_the_same() {
        let dir = std::env::temp_dir().join(format!("pounce-tiff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos")).into_iter().flatten().flatten().map(|e| e.path()).find(|p| file_ext(&p.to_string_lossy()) == "nef");
        let said = Said { from: raw.clone(), place: false, at: None, title: "A title".into(), caption: "What it shows".into(), artist: "Somebody".into(), copyright: "CC0".into(), keywords: vec!["one".into(), "two".into()], rating: Some(4) };
        let (w, h) = (1203u32, 611u32);
        let mut x = 7u64;
        // smooth, with noise in the lowest bits as photographs have; a part half transparent
        let px: Vec<[f32; 4]> = (0..w * h)
            .map(|i| {
                let (a, b) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                std::array::from_fn(|c| {
                    x = x.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(1442695040888963407);
                    if c == 3 { if a < 0.1 && b < 0.1 { 0.5 } else { 1.0 } } else { (0.1 + 0.6 * a * (c as f32 + 1.0) / 3.0 + 0.2 * b + ((x >> 40) % 64) as f32 / 65535.0).min(1.0) }
                })
            })
            .collect();
        for (f, bits, alpha, space) in [(ImageFormat::Tiff16, 16, false, "srgb"), (ImageFormat::Tiff8, 8, false, "srgb"), (ImageFormat::Tiff16, 16, true, "davinci-intermediate")] {
            let img = Image { w, h, px: px.iter().map(|p| if alpha { *p } else { [p[0], p[1], p[2], 1.0] }).collect(), color_space: space.into() };
            let cg = cg_image(&img, bits, alpha).unwrap();
            let plain = file_as(&cg, space, f, 1.0, Some(&said), None, false).unwrap();
            let packed = file_of(&cg, space, f, 1.0, Some(&said), None).unwrap();
            let what = format!("{f:?} {space} alpha {alpha}");
            assert!(packed.len() < plain.len() * 9 / 10, "{what}: {} bytes, {} without compression", packed.len(), plain.len());
            let (a, b) = (dir.join("plain.tif"), dir.join("packed.tif"));
            std::fs::write(&a, &plain).unwrap();
            std::fs::write(&b, &packed).unwrap();
            assert_eq!(says(&a).unwrap(), says(&b).unwrap(), "{what}");
            assert!(raw.is_none() || says(&b).unwrap().contains_key("camera.model"), "{what}: {:?}", says(&b).unwrap());
            // (what the system says of the file in XMP names its compression: LZW, as it was when the system compressed it)
            let (x, y) = (String::from_utf8_lossy(&xmp(&a).unwrap()).to_string(), String::from_utf8_lossy(&xmp(&b).unwrap()).to_string());
            let other: Vec<_> = x.lines().zip(y.lines()).filter(|(p, q)| p != q).collect();
            assert!(x.lines().count() == y.lines().count() && other == [("         <tiff:Compression>1</tiff:Compression>", "         <tiff:Compression>5</tiff:Compression>")], "{what}: {other:#?}");
            assert!(y.contains("Somebody") && y.contains("two"), "{what}: {y}");
            let icc = |p: &std::path::Path| CGImage::color_space(Some(&Source::open(p).unwrap().image().unwrap())).and_then(|c| CGColorSpace::icc_data(Some(&c))).map(|d| d.to_vec());
            assert!(icc(&a).is_some() && icc(&a) == icc(&b), "{what}: another profile");
            let (pa, pb) = (load(&a).unwrap(), load(&b).unwrap());
            assert!((pa.w, pa.h) == (w, h) && pa.px == pb.px, "{what}: other pixels");
            let off = pa.px.iter().zip(&img.px).map(|(p, q)| (0..4).map(|c| (p[c] - q[c]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
            assert!(off < if bits == 8 { 1.0 / 255.0 } else { 0.51 / 65535.0 }, "{what}: {off}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// A place that was told goes into the file in place of the one of the file it is from, south and west as they are written; without `place` none does.
    #[test]
    fn a_place_that_was_told_is_written() {
        let img = Image { w: 64, h: 48, px: vec![[0.4, 0.5, 0.6, 1.0]; 64 * 48], color_space: "srgb".into() };
        let dir = std::env::temp_dir().join(format!("pounce-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (place, want) in [(true, Some("-33.8568-70.2153/")), (false, None)] {
            let said = Said { place, at: Some([-33.856784, -70.215297]), ..Default::default() };
            let f = dir.join(format!("{place}.jpg"));
            std::fs::write(&f, encode_said(img.clone(), ImageFormat::Jpeg, 0.9, Some(&said), None).unwrap()).unwrap();
            let got = says(&f).unwrap().get("gps").cloned();
            assert_eq!(got.as_deref(), want);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// The rows of a file are the bytes of one pixel at a time, of 8 and 16 bits, with transparency and without, also of values that are no number, endless, below
    /// black and beyond white; and they take a fraction of the instructions (the vector unit, `quick`).
    #[cfg(target_arch = "aarch64")]
    #[test]
    fn rows_are_put_as_one_pixel_at_a_time() {
        let v = super::super::quick::tests::hard();
        let (w, h) = (1001usize, 7usize);
        let px: Vec<[f32; 4]> = (0..w * h).map(|i| std::array::from_fn(|c| if c == 3 && i % 3 != 0 { 1.0 } else { v[(i * 4 + c) % v.len()] })).collect();
        for (bits, alpha) in [(8, false), (8, true), (16, false), (16, true)] {
            let (n, mut r) = (if alpha { 4 } else { 3 }, Rows::of(w, h, bits, alpha).unwrap());
            let row = w * n * bits / 8;
            let mut want = vec![0u8; row * h];
            let plain = |want: &mut [u8]| (0..h).for_each(|y| put_plain(&px[y * w..(y + 1) * w], &mut want[y * row..(y + 1) * row], n, bits, alpha, y, 0));
            plain(&mut want);
            r.put(0, &px);
            assert!(r.data[..row * h] == want[..], "{bits} bits, alpha {alpha}");
            let (one, quick) = (super::super::quick::tests::cost(|| plain(&mut want)), super::super::quick::tests::cost(|| r.put(0, &px)));
            println!("{bits} bits, alpha {alpha}: {quick} instructions, one at a time {one}");
            assert!(one == 0 || quick * 3 < one, "{bits} bits, alpha {alpha}: {quick} instructions, one at a time {one}");
        }
    }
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
