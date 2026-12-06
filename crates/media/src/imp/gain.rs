//! Light above white beside a picture that is made for SDR: gain maps (ISO 21496-1). Read and written by ImageIO.
use super::cf::*;
use super::image::{Depth, Picture, Source, draw};
use crate::*;
use objc2_core_foundation::*;
use objc2_core_graphics::*;
use objc2_image_io::*;
use rayon::prelude::*;

/// Added to the light of both pictures before they are divided: a map is finite at black.
const OFFSET: f32 = 1.0 / 64.0;
/// What a picture has above white: how many stops more light each colour has, as codes from `least` to `most`; blue first, four bytes to a pixel.
pub struct Gain {
    w: u32,
    h: u32,
    px: Vec<u8>,
    least: f32,
    most: f32,
    /// Stops above white that the brightest light lies at.
    headroom: f32,
}
impl Gain {
    /// `sdr`, `hdr`: one picture as light (1 = white) in the primaries of the file, both of the same size. None: nothing of it lies above white.
    pub fn of(w: u32, h: u32, sdr: &[[f32; 3]], hdr: &[[f32; 3]]) -> Option<Gain> {
        let top = hdr.par_iter().map(|p| p[0].max(p[1]).max(p[2])).reduce(|| 0.0, f32::max);
        if top <= 1.01 || sdr.len() != hdr.len() || hdr.len() != w as usize * h as usize {
            return None;
        }
        let stops = |s: f32, h: f32| ((h.max(0.0) + OFFSET) / (s.max(0.0) + OFFSET)).log2();
        let (least, most) = sdr
            .par_iter()
            .zip(hdr)
            .map(|(s, h)| (0..3).fold((0f32, 0f32), |(lo, hi), c| { let g = stops(s[c], h[c]); (lo.min(g), hi.max(g)) }))
            .reduce(|| (0.0, 0.0), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let k = 255.0 / (most - least).max(1e-6);
        let px = sdr.par_iter().zip(hdr).flat_map_iter(|(s, h)| { let c = |i: usize| ((stops(s[i], h[i]) - least) * k + 0.5) as u8; [c(2), c(1), c(0), 255] }).collect();
        Some(Gain { w, h, px, least, most, headroom: top.log2() })
    }
    /// What ImageIO is told of it: its pixels, their form, and how they are meant.
    pub(super) fn info(&self, space: Option<&CGColorSpace>) -> Option<CFRetained<Dict>> {
        let one = format!(
            "<rdf:li rdf:parseType=\"Resource\"><HDRToneMap:GainMapMin>{:.6}</HDRToneMap:GainMapMin><HDRToneMap:GainMapMax>{:.6}</HDRToneMap:GainMapMax><HDRToneMap:Gamma>1.000000</HDRToneMap:Gamma><HDRToneMap:BaseOffset>{OFFSET:.6}</HDRToneMap:BaseOffset><HDRToneMap:AlternateOffset>{OFFSET:.6}</HDRToneMap:AlternateOffset></rdf:li>",
            self.least, self.most
        );
        let says = format!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:HDRToneMap=\"http://ns.apple.com/HDRToneMap/1.0/\"><HDRToneMap:Version>1</HDRToneMap:Version><HDRToneMap:BaseHeadroom>0.000000</HDRToneMap:BaseHeadroom><HDRToneMap:AlternateHeadroom>{:.6}</HDRToneMap:AlternateHeadroom><HDRToneMap:ChannelMetadata><rdf:Seq>{one}{one}{one}</rdf:Seq></HDRToneMap:ChannelMetadata><HDRToneMap:BaseColorIsWorkingColor>True</HDRToneMap:BaseColorIsWorkingColor></rdf:Description></rdf:RDF></x:xmpmeta>",
            self.headroom
        );
        // SAFETY: constant keys; everything is retained by the dictionaries that it lies in.
        unsafe {
            let meta = CGImageMetadata::from_xmp_data(&cfdata(says.as_bytes()))?;
            let form = cfnum(u32::from_be_bytes(*b"BGRA") as i64);
            let (w, h, row) = (cfnum(self.w as i64), cfnum(self.h as i64), cfnum(self.w as i64 * 4));
            let is = dict(&[(kCGImagePropertyPixelFormat, form.as_ref()), (kCGImagePropertyWidth, w.as_ref()), (kCGImagePropertyHeight, h.as_ref()), (kCGImagePropertyBytesPerRow, row.as_ref())]);
            let data = cfdata(&self.px);
            let mut all: Vec<(&CFString, &CFType)> = vec![(kCGImageAuxiliaryDataInfoData, data.as_ref()), (kCGImageAuxiliaryDataInfoDataDescription, is.as_ref()), (kCGImageAuxiliaryDataInfoMetadata, meta.as_ref())];
            if let Some(s) = space {
                all.push((kCGImageAuxiliaryDataInfoColorSpace, s.as_ref()))
            }
            Some(dict(&all))
        }
    }
}
impl Source {
    /// Its file has a map of the light above white.
    pub(super) fn has_gain(&self) -> bool {
        let kinds = || {
            // SAFETY: a query on a valid source without options; constant keys.
            let all = unsafe { self.source().properties(None)? };
            let files = unsafe { sub(typed(&all), kCGImagePropertyFileContentsDictionary)? };
            let list = |d: &Dict, k: &CFString| -> Option<Vec<CFRetained<Dict>>> {
                let a = d.get(k)?.downcast::<CFArray>().ok()?;
                // SAFETY: elements are CF objects; each is checked to be a dictionary, whose keys are strings (see `typed`).
                let a = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(a) };
                Some(a.iter().filter_map(|x| x.downcast::<CFDictionary>().ok()).map(|d| unsafe { CFRetained::cast_unchecked::<Dict>(d) }).collect())
            };
            // SAFETY: constant keys.
            let (images, of, kind) = unsafe { (kCGImagePropertyImages, kCGImagePropertyAuxiliaryData, kCGImagePropertyAuxiliaryDataType) };
            Some(list(&files, images)?.first().and_then(|i| list(i, of))?.iter().filter_map(|a| get_str(a, kind)).any(|k| k.ends_with("GainMap")))
        };
        kinds().unwrap_or(false)
    }
    /// The picture with that light: in its own space, with codes above 1.
    pub(super) fn with_gain(&self) -> Result<Picture> {
        // SAFETY: constant keys; index 0 exists.
        let i = unsafe {
            let o = dict(&[(kCGImageSourceShouldCache, cfbool(false)), (kCGImageSourceDecodeRequest, kCGImageSourceDecodeToHDR.as_ref())]);
            self.source().image_at_index(0, Some(untyped(&o)))
        };
        let i = i.context("the image data is damaged")?;
        let plain = self.image()?;
        let (id, own) = self.space_of(&plain);
        let space = own.and_then(|s| s.extended()).context("no color space")?;
        let (w, h) = (CGImage::width(Some(&i)), CGImage::height(Some(&i)));
        ensure!(w > 0 && h > 0 && w.checked_mul(h).is_some_and(|n| n <= super::image::MAX_PIXELS), "image size {w}x{h} is not supported");
        Ok(Picture::stored(w, h, self.orientation(), id, Depth::Float, draw(&i, w, h, &space)?))
    }
}
