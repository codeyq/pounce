//! CoreText / CoreGraphics FFI: fonts, shaping, glyph and path rasterization, text segmentation.
//! The only `unsafe` of the text and icon code lives here.
#![allow(unsafe_code)]
use objc2_core_foundation::*;
use objc2_core_graphics::*;
use objc2_core_text::*;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::ptr::{NonNull, null, null_mut};
use std::sync::Mutex;

/// A concrete CTFont.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Face(CFRetained<CTFont>);
// SAFETY: CTFont is immutable and documented as thread-safe.
unsafe impl Send for Face {}
unsafe impl Sync for Face {}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Family {
    /// SF Pro (system UI font) with PingFang / emoji fallback.
    #[default]
    Ui,
    /// SF Mono.
    Mono,
    /// SF Pro Rounded.
    Rounded,
    /// An installed family, by its name (the browser of fonts).
    Named(&'static str),
}
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub cap: f32,
    pub xh: f32,
}

type FaceKey = (Family, u32, u16, bool, bool);
static FACES: Mutex<Vec<(FaceKey, Face)>> = Mutex::new(vec![]);
thread_local! { static FACES_MADE: Cell<usize> = const { Cell::new(0) }; }
/// How many fonts this thread had the system make (a fifth of a millisecond each, the first ones more).
pub fn faces_made() -> usize {
    FACES_MADE.get()
}
/// `Face::system`, one for all threads: fonts that were made ahead are there.
pub fn face(family: Family, size: f32, weight: u16, tab: bool, colon: bool) -> Face {
    let key = (family, size.to_bits(), weight, tab, colon);
    let faces = || FACES.lock().unwrap_or_else(|e| e.into_inner());
    let there = faces().iter().find(|x| x.0 == key).map(|x| x.1.clone());
    if let Some(f) = there {
        return f;
    }
    let f = Face::system(family, size, weight, tab, colon);
    let mut v = faces();
    // (a window asks for some dozens; what is asked for in every size is made as it was)
    if v.len() < 128 {
        v.push((key, f.clone()))
    }
    f
}
impl Face {
    /// `weight` is the CSS-style 100..900 value, `tab` selects tabular figures, `colon` the vertically centered time colon.
    pub fn system(family: Family, size: f32, weight: u16, tab: bool, colon: bool) -> Face {
        FACES_MADE.set(FACES_MADE.get() + 1);
        use objc2_app_kit::{
            NSFont, NSFontWeightBlack, NSFontWeightBold, NSFontWeightHeavy, NSFontWeightLight, NSFontWeightMedium, NSFontWeightRegular,
            NSFontWeightSemibold,
        };
        // SAFETY: constant statics exported by AppKit.
        let w = unsafe {
            match weight {
                0..=349 => NSFontWeightLight,
                350..=449 => NSFontWeightRegular,
                450..=549 => NSFontWeightMedium,
                550..=649 => NSFontWeightSemibold,
                650..=749 => NSFontWeightBold,
                750..=849 => NSFontWeightHeavy,
                _ => NSFontWeightBlack,
            }
        };
        let s = size as f64;
        let ns = match family {
            Family::Mono => NSFont::monospacedSystemFontOfSize_weight(s, w),
            _ => NSFont::systemFontOfSize_weight(s, w),
        };
        let ns = if family == Family::Rounded { rounded(&ns, s).unwrap_or(ns) } else { ns };
        // SAFETY: NSFont and CTFont are toll-free bridged; retaining through the CF pointer is valid.
        let ct = unsafe { CFRetained::retain(NonNull::from(&*ns).cast::<CTFont>()) };
        let ct = match family {
            Family::Named(n) => {
                let n = CFString::from_str(n);
                // SAFETY: a dictionary with a constant key and a string, as documented.
                unsafe {
                    let a = CFDictionary::<CFString, CFType>::from_slices(&[kCTFontFamilyNameAttribute], &[n.as_ref() as &CFType]);
                    CTFont::with_font_descriptor(&CTFontDescriptor::with_attributes(a.as_opaque()), s, std::ptr::null())
                }
            }
            _ => ct,
        };
        // Han glyphs always come from PingFang SC in the matching weight, whatever the user's language order is.
        let han = CFString::from_str(match weight {
            0..=449 => "PingFangSC-Regular",
            450..=549 => "PingFangSC-Medium",
            _ => "PingFangSC-Semibold",
        });
        // SAFETY: attribute keys are constants exported by CoreText and every value has the documented type.
        unsafe {
            let cascade = CFArray::from_retained_objects(&[CTFontDescriptor::with_name_and_size(&han, 0.0)]);
            let mut feats = vec![];
            let mut add = |ty: i32, sel: i32| {
                let (t, v) = (CFNumber::new_i32(ty), CFNumber::new_i32(sel));
                feats.push(CFDictionary::<CFString, CFType>::from_slices(
                    &[kCTFontFeatureTypeIdentifierKey, kCTFontFeatureSelectorIdentifierKey],
                    &[t.as_ref(), v.as_ref()],
                ));
            };
            if tab {
                add(6, 0);
            }
            if colon {
                add(35, 6);
            }
            let feats = CFArray::from_retained_objects(&feats);
            let attrs = CFDictionary::<CFString, CFType>::from_slices(
                &[kCTFontCascadeListAttribute, kCTFontFeatureSettingsAttribute],
                &[cascade.as_ref(), feats.as_ref()],
            );
            let desc = CTFontDescriptor::with_attributes(attrs.as_opaque());
            Face(ct.copy_with_attributes(0.0, null(), Some(&desc)))
        }
    }
    pub fn metrics(&self) -> Metrics {
        // SAFETY: simple getters on a valid font.
        unsafe {
            Metrics {
                ascent: self.0.ascent() as f32,
                descent: self.0.descent() as f32,
                leading: self.0.leading() as f32,
                cap: self.0.cap_height() as f32,
                xh: self.0.x_height() as f32,
            }
        }
    }
    pub fn is_color(&self) -> bool {
        // SAFETY: simple getter.
        unsafe { self.0.symbolic_traits() }.contains(CTFontSymbolicTraits::TraitColorGlyphs)
    }
    pub fn name(&self) -> String {
        // SAFETY: simple getter.
        unsafe { self.0.post_script_name() }.to_string()
    }
}
fn rounded(f: &objc2_app_kit::NSFont, size: f64) -> Option<objc2::rc::Retained<objc2_app_kit::NSFont>> {
    use objc2_app_kit::{NSFont, NSFontDescriptorSystemDesignRounded};
    // SAFETY: constant static exported by AppKit.
    let d = f.fontDescriptor().fontDescriptorWithDesign(unsafe { NSFontDescriptorSystemDesignRounded })?;
    NSFont::fontWithDescriptor_size(&d, size)
}

#[derive(Copy, Clone, Debug)]
pub struct RawGlyph {
    pub gid: u16,
    pub x: f32,
    pub y: f32,
}
pub struct RawRun {
    pub font: Face,
    pub glyphs: Vec<RawGlyph>,
}
pub struct RawLine {
    pub width: f32,
    pub runs: Vec<RawRun>,
}

/// Font, language and tracking as CoreText takes them: made once, not for every text.
struct Style {
    font: Face,
    tracking: f32,
    lang: String,
    dict: CFRetained<CFDictionary<CFString, CFType>>,
}
thread_local! {
    static STYLES: RefCell<Vec<Style>> = const { RefCell::new(vec![]) };
    static STYLES_MADE: Cell<usize> = const { Cell::new(0) };
}
/// How often a style was put together on this thread.
pub fn styles_made() -> usize {
    STYLES_MADE.get()
}
fn style(font: &Face, tracking: f32, lang: &str) -> CFRetained<CFDictionary<CFString, CFType>> {
    STYLES.with_borrow_mut(|v| {
        let same = |s: &Style| std::ptr::eq(&*s.font.0, &*font.0) && s.tracking == tracking && s.lang == lang;
        if let Some(i) = v.iter().rposition(same) {
            return v[i].dict.clone();
        }
        STYLES_MADE.set(STYLES_MADE.get() + 1);
        // (fonts of the interface are a few dozens; pictures of letters in every size are asked for once)
        if v.len() >= 64 {
            v.drain(..32);
        }
        let (l, t) = (CFString::from_str(lang), CFNumber::new_f64(tracking as f64));
        // SAFETY: constant attribute keys exported by CoreText.
        let (kf, kl, kt) = unsafe { (kCTFontAttributeName, kCTLanguageAttributeName, kCTTrackingAttributeName) };
        let (cf, cl, ct): (&CFType, &CFType, &CFType) = (font.0.as_ref(), l.as_ref(), t.as_ref());
        let dict = if tracking != 0.0 {
            CFDictionary::<CFString, CFType>::from_slices(&[kf, kl, kt], &[cf, cl, ct])
        } else {
            CFDictionary::<CFString, CFType>::from_slices(&[kf, kl], &[cf, cl])
        };
        v.push(Style { font: font.clone(), tracking, lang: lang.into(), dict: dict.clone() });
        dict
    })
}
fn attributed(text: &str, font: &Face, tracking: f32, lang: &str) -> CFRetained<CFAttributedString> {
    let s = CFString::from_str(text);
    let dict = style(font, tracking, lang);
    // SAFETY: the dictionary holds exactly the value types CoreText documents for these keys.
    unsafe { CFAttributedString::new(None, Some(&s), Some(dict.as_opaque())) }.expect("CFAttributedString")
}
fn ct_line(text: &str, font: &Face, tracking: f32, lang: &str) -> CFRetained<CTLine> {
    // SAFETY: valid attributed string.
    unsafe { CTLine::with_attributed_string(&attributed(text, font, tracking, lang)) }
}
/// Shape one line (no wrapping, hard line breaks must already be removed).
pub fn shape(text: &str, font: &Face, tracking: f32, lang: &str) -> RawLine {
    let line = ct_line(text, font, tracking, lang);
    // SAFETY: the line and the runs obtained from it are valid; buffers are sized from glyph_count.
    unsafe {
        let width = line.typographic_bounds(null_mut(), null_mut(), null_mut()) as f32;
        let runs = line.glyph_runs();
        let n = runs.len();
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let p = runs.as_opaque().value_at_index(i as CFIndex) as *const CTRun;
            let run = &*p;
            let c = run.glyph_count() as usize;
            if c == 0 {
                continue;
            }
            let all = CFRange { location: 0, length: 0 };
            // (as they lie in the run, where they do)
            let (gp, pp) = (run.glyphs_ptr(), run.positions_ptr());
            let (mut g, mut pos) = (vec![], vec![]);
            let g: &[u16] = if gp.is_null() {
                g = vec![0u16; c];
                run.glyphs(all, NonNull::new_unchecked(g.as_mut_ptr()));
                &g
            } else {
                std::slice::from_raw_parts(gp, c)
            };
            let pos: &[CGPoint] = if pp.is_null() {
                pos = vec![CGPoint { x: 0.0, y: 0.0 }; c];
                run.positions(all, NonNull::new_unchecked(pos.as_mut_ptr()));
                &pos
            } else {
                std::slice::from_raw_parts(pp, c)
            };
            let attrs = run.attributes();
            let fp = attrs.value((kCTFontAttributeName as *const CFString).cast()) as *const CTFont;
            let f = if fp.is_null() { font.clone() } else { Face(CFRetained::retain(NonNull::new_unchecked(fp as *mut CTFont))) };
            out.push(RawRun {
                font: f,
                glyphs: g.iter().zip(pos).map(|(g, p)| RawGlyph { gid: *g, x: p.x as f32, y: p.y as f32 }).collect(),
            });
        }
        RawLine { width, runs: out }
    }
}
/// Byte offset of every UTF-16 unit boundary (length = utf16 length + 1).
pub fn utf16_map(s: &str) -> Vec<u32> {
    let mut v = Vec::with_capacity(s.len() + 1);
    for (i, c) in s.char_indices() {
        v.push(i as u32);
        if c.len_utf16() == 2 {
            v.push(i as u32);
        }
    }
    v.push(s.len() as u32);
    v
}
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}
/// UTF-16 offset of a byte offset.
pub fn utf16_of(s: &str, byte: usize) -> usize {
    s[..byte.min(s.len())].chars().map(char::len_utf16).sum()
}
/// Byte offset of a UTF-16 offset (clamped).
pub fn byte_of_utf16(s: &str, u: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= u {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}
/// Caret x for every grapheme boundary: (byte offset, x).
pub fn carets(text: &str, font: &Face, tracking: f32, lang: &str) -> Vec<(usize, f32)> {
    let line = ct_line(text, font, tracking, lang);
    let mut out = vec![];
    let mut u = 0usize;
    let mut last = 0usize;
    for b in graphemes(text) {
        u += text[last..b].chars().map(char::len_utf16).sum::<usize>();
        last = b;
        // SAFETY: index within the line's string range.
        let x = unsafe { line.offset_for_string_index(u as CFIndex, null_mut()) };
        out.push((b, x as f32));
    }
    out
}
/// Break a paragraph into lines no wider than `width`: byte ranges (including trailing spaces).
pub fn wrap(text: &str, font: &Face, tracking: f32, lang: &str, width: f32) -> Vec<Range<usize>> {
    if text.is_empty() {
        return std::iter::once(0..0).collect();
    }
    let a = attributed(text, font, tracking, lang);
    let map = utf16_map(text);
    let n = map.len() - 1;
    let mut out = vec![];
    let mut s = 0usize;
    // SAFETY: valid attributed string; start index stays inside the string.
    unsafe {
        let ts = CTTypesetter::with_attributed_string(&a);
        while s < n {
            let c = (ts.suggest_line_break(s as CFIndex, width.max(1.0) as f64) as usize).max(1);
            let e = (s + c).min(n);
            out.push(map[s] as usize..map[e] as usize);
            s = e;
        }
    }
    out
}
/// Grapheme cluster boundaries as byte offsets, including 0 and len.
pub fn graphemes(text: &str) -> Vec<usize> {
    if text.is_ascii() && !text.contains('\r') {
        return (0..=text.len()).collect();
    }
    let s = CFString::from_str(text);
    let map = utf16_map(text);
    let n = map.len() - 1;
    let mut out = vec![0];
    let mut i = 0usize;
    while i < n {
        // SAFETY: index within the string.
        let r = unsafe { s.range_of_composed_characters_at_index(i as CFIndex) };
        let e = ((r.location + r.length) as usize).clamp(i + 1, n);
        out.push(map[e] as usize);
        i = e;
    }
    out
}
/// Word segmentation (ICU dictionary based for CJK): consecutive byte ranges covering the text, flagged true for real words.
pub fn words(text: &str) -> Vec<(Range<usize>, bool)> {
    if text.is_empty() {
        return vec![];
    }
    let s = CFString::from_str(text);
    let map = utf16_map(text);
    let n = map.len() - 1;
    let mut out: Vec<(Range<usize>, bool)> = vec![];
    // SAFETY: valid string and range, default locale.
    let Some(t) = (unsafe {
        CFStringTokenizer::new(
            None,
            Some(&s),
            CFRange { location: 0, length: n as CFIndex },
            kCFStringTokenizerUnitWord,
            CFLocale::current().as_deref(),
        )
    }) else {
        return vec![(0..text.len(), true)];
    };
    let mut at = 0usize;
    while t.advance_to_next_token() != CFStringTokenizerTokenType(0) {
        let r = t.current_token_range();
        let (a, b) = (r.location.max(0) as usize, (r.location + r.length).max(0) as usize);
        let (a, b) = (a.min(n), b.min(n));
        if a > at {
            out.push((map[at] as usize..map[a] as usize, false));
        }
        if b > a {
            out.push((map[a] as usize..map[b] as usize, true));
        }
        at = b.max(at);
    }
    if at < n {
        out.push((map[at] as usize..text.len(), false));
    }
    out
}

/// Latin transcription without diacritics ("分割" → "fen ge").
pub fn to_latin(text: &str) -> String {
    let s = CFMutableString::new_copy(None, 0, Some(&CFString::from_str(text)));
    let Some(s) = s else { return text.into() };
    // SAFETY: valid mutable string; the transform identifiers are constants exported by CoreFoundation; a null range means the whole string.
    unsafe {
        CFMutableString::transform(Some(&s), null_mut(), kCFStringTransformMandarinLatin, false);
        CFMutableString::transform(Some(&s), null_mut(), kCFStringTransformStripDiacritics, false);
    }
    s.to_string()
}

// ------------------------------------------------------------------ rasterization
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    /// Offset of the bitmap's left/top edge from the (integer) pen position in device pixels, y down.
    pub left: i32,
    pub top: i32,
    /// 1 byte per pixel coverage, or RGBA8 premultiplied.
    pub data: Vec<u8>,
    pub color: bool,
}
fn bitmap_context(data: &mut [u8], w: usize, h: usize, color: Option<&CGColorSpace>) -> Option<CFRetained<CGContext>> {
    let (bpp, info) = if color.is_some() { (4, CGImageAlphaInfo::PremultipliedLast.0) } else { (1, CGImageAlphaInfo::None.0) };
    assert!(data.len() >= w * h * bpp);
    let gray = CGColorSpace::new_device_gray();
    let cs = match color {
        Some(c) => Some(c),
        None => gray.as_deref(),
    };
    // SAFETY: data is valid for w*h*bpp bytes and outlives the context (both are local to the callers below).
    unsafe { CGBitmapContextCreate(data.as_mut_ptr().cast(), w, h, 8, w * bpp, cs, info) }
}
/// Color space of color bitmaps (emoji): the UI draws in sRGB when headless and Display P3 on screen.
fn color_space(p3: bool) -> Option<CFRetained<CGColorSpace>> {
    // SAFETY: constant names exported by CoreGraphics.
    CGColorSpace::with_name(Some(unsafe { if p3 { kCGColorSpaceDisplayP3 } else { kCGColorSpaceSRGB } }))
}
/// CoreGraphics adapts stem weight to the luminance of the text color in four steps (measured on macOS 15..27): the bucket of a color.
pub fn lum_bucket(lum: f32) -> u8 {
    if lum < 0.39 {
        0
    } else if lum < 0.65 {
        1
    } else if lum < 0.81 {
        2
    } else {
        3
    }
}
/// Rasterize one glyph at `scale` device pixels per point with a horizontal subpixel offset in device pixels,
/// for text in luminance bucket `lum` (see `lum_bucket`). The coverage equals what AppKit draws.
pub fn raster(font: &Face, gid: u16, scale: f32, sub: f32, lum: u8, p3: bool) -> Option<Bitmap> {
    let (bg, fg) = match lum {
        0 => (1.0, 0.0),
        1 => (0.0, 0.5),
        2 => (0.0, 0.72),
        _ => (0.0, 1.0),
    };
    let mut r = CGRect::default();
    let mut g = gid;
    // SAFETY: one glyph, one output rect.
    unsafe { font.0.bounding_rects_for_glyphs(CTFontOrientation::Default, NonNull::from(&mut g), &mut r, 1) };
    if r.size.width <= 0.0 || r.size.height <= 0.0 {
        return None;
    }
    let s = scale as f64;
    let color = font.is_color();
    let pad = if color { 1.0 } else { 2.0 };
    let x0 = (r.origin.x * s + sub as f64 - pad).floor() as i32;
    let x1 = ((r.origin.x + r.size.width) * s + sub as f64 + pad).ceil() as i32;
    let y0 = (r.origin.y * s - pad).floor() as i32;
    let y1 = ((r.origin.y + r.size.height) * s + pad).ceil() as i32;
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    if w == 0 || h == 0 || w > 2048 || h > 2048 {
        return None;
    }
    let mut data = vec![0u8; w * h * if color { 4 } else { 1 }];
    {
        let cs = color_space(p3);
        let ctx = bitmap_context(&mut data, w, h, if color { cs.as_deref() } else { None })?;
        let c = Some(&*ctx);
        if !color {
            CGContext::set_gray_fill_color(c, bg, 1.0);
            CGContext::fill_rect(c, CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: w as f64, height: h as f64 } });
            CGContext::set_gray_fill_color(c, fg, 1.0);
        }
        CGContext::set_should_antialias(c, true);
        CGContext::set_allows_font_smoothing(c, true);
        CGContext::set_should_smooth_fonts(c, true);
        CGContext::set_allows_font_subpixel_positioning(c, true);
        CGContext::set_should_subpixel_position_fonts(c, true);
        CGContext::set_allows_font_subpixel_quantization(c, false);
        CGContext::set_should_subpixel_quantize_fonts(c, false);
        CGContext::translate_ctm(c, sub as f64 - x0 as f64, -y0 as f64);
        CGContext::scale_ctm(c, s, s);
        let mut p = CGPoint { x: 0.0, y: 0.0 };
        // SAFETY: one glyph and one position; the context is valid.
        unsafe { font.0.draw_glyphs(NonNull::from(&mut g), NonNull::from(&mut p), 1, &ctx) };
        CGContext::flush(c);
    }
    if !color {
        match lum {
            0 => data.iter_mut().for_each(|b| *b = 255 - *b),
            1 | 2 => data.iter_mut().for_each(|b| *b = (*b as f32 / fg as f32 + 0.5).min(255.0) as u8),
            _ => {}
        }
    }
    Some(Bitmap { w: w as u32, h: h as u32, left: x0, top: -y1, data, color })
}

/// Path element on an arbitrary grid.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Seg {
    M(f32, f32),
    L(f32, f32),
    Q(f32, f32, f32, f32),
    C(f32, f32, f32, f32, f32, f32),
    Z,
}
/// One paint layer of a path: filled (non-zero) or stroked with `width` grid units, round caps and joins.
#[derive(Clone, Debug)]
pub struct PathLayer {
    pub fill: bool,
    pub width: f32,
    pub segs: Vec<Seg>,
}
/// Coverage of `layers` drawn into a w×h pixel box, mapping grid (gx, gy, gw, gh) to the box, y down.
pub fn raster_path(layers: &[PathLayer], grid: [f32; 4], w: u32, h: u32) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    let mut data = vec![0u8; wu * hu];
    if wu == 0 || hu == 0 {
        return data;
    }
    {
        let Some(ctx) = bitmap_context(&mut data, wu, hu, None) else { return data };
        let c = Some(&*ctx);
        CGContext::set_should_antialias(c, true);
        // Flip to y-down, then grid → pixels.
        CGContext::translate_ctm(c, 0.0, h as f64);
        CGContext::scale_ctm(c, w as f64 / grid[2] as f64, -(h as f64) / grid[3] as f64);
        CGContext::translate_ctm(c, -grid[0] as f64, -grid[1] as f64);
        CGContext::set_gray_fill_color(c, 1.0, 1.0);
        CGContext::set_gray_stroke_color(c, 1.0, 1.0);
        CGContext::set_line_cap(c, CGLineCap::Round);
        CGContext::set_line_join(c, CGLineJoin::Round);
        for l in layers {
            CGContext::begin_path(c);
            for s in &l.segs {
                match *s {
                    Seg::M(x, y) => CGContext::move_to_point(c, x as f64, y as f64),
                    Seg::L(x, y) => CGContext::add_line_to_point(c, x as f64, y as f64),
                    Seg::Q(a, b, x, y) => CGContext::add_quad_curve_to_point(c, a as f64, b as f64, x as f64, y as f64),
                    Seg::C(a, b, d, e, x, y) => {
                        CGContext::add_curve_to_point(c, a as f64, b as f64, d as f64, e as f64, x as f64, y as f64)
                    }
                    Seg::Z => CGContext::close_path(c),
                }
            }
            if l.fill {
                CGContext::fill_path(c);
            } else {
                CGContext::set_line_width(c, l.width as f64);
                CGContext::stroke_path(c);
            }
        }
        CGContext::flush(c);
    }
    data
}

// ------------------------------------------------------------------ native reference (tests and tuning only)
/// Draws `text` exactly like CoreText clients do (CTLineDraw into an opaque sRGB bitmap): RGBA8 rows, for comparisons with our renderer.
pub fn native_reference(
    text: &str,
    font: &Face,
    scale: f32,
    w: u32,
    h: u32,
    baseline: f32,
    x: f32,
    bg: [f32; 3],
    fg: [f32; 3],
    smooth: bool,
) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    let mut data = vec![0u8; wu * hu * 4];
    {
        let cs = color_space(false);
        // SAFETY: data is valid for w*h*4 bytes and outlives the context.
        let Some(ctx) = (unsafe {
            CGBitmapContextCreate(data.as_mut_ptr().cast(), wu, hu, 8, wu * 4, cs.as_deref(), CGImageAlphaInfo::NoneSkipLast.0)
        }) else {
            return data;
        };
        let c = Some(&*ctx);
        CGContext::set_rgb_fill_color(c, bg[0] as f64, bg[1] as f64, bg[2] as f64, 1.0);
        CGContext::fill_rect(c, CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: w as f64, height: h as f64 } });
        CGContext::set_rgb_fill_color(c, fg[0] as f64, fg[1] as f64, fg[2] as f64, 1.0);
        CGContext::set_allows_font_smoothing(c, smooth);
        CGContext::set_should_smooth_fonts(c, smooth);
        CGContext::scale_ctm(c, scale as f64, scale as f64);
        CGContext::set_text_position(c, x as f64, (h as f32 / scale - baseline) as f64);
        let line = {
            let s = CFString::from_str(text);
            let yes = CFBoolean::new(true);
            // SAFETY: constant attribute keys exported by CoreText; values have the documented types.
            unsafe {
                let d = CFDictionary::<CFString, CFType>::from_slices(
                    &[kCTFontAttributeName, kCTForegroundColorFromContextAttributeName],
                    &[font.0.as_ref() as &CFType, yes.as_ref()],
                );
                let a = CFAttributedString::new(None, Some(&s), Some(d.as_opaque())).expect("CFAttributedString");
                CTLine::with_attributed_string(&a)
            }
        };
        // SAFETY: valid line and context.
        unsafe { line.draw(&ctx) };
        CGContext::flush(c);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The glyphs of a run as CoreText copies them out, for comparison.
    fn copied(text: &str, font: &Face, tracking: f32, lang: &str) -> Vec<(u16, f32, f32)> {
        let line = ct_line(text, font, tracking, lang);
        // SAFETY: as in `shape`.
        unsafe {
            let runs = line.glyph_runs();
            let mut out = vec![];
            for i in 0..runs.len() {
                let run = &*(runs.as_opaque().value_at_index(i as CFIndex) as *const CTRun);
                let c = run.glyph_count() as usize;
                let (mut g, mut p) = (vec![0u16; c.max(1)], vec![CGPoint { x: 0.0, y: 0.0 }; c.max(1)]);
                let all = CFRange { location: 0, length: 0 };
                run.glyphs(all, NonNull::new_unchecked(g.as_mut_ptr()));
                run.positions(all, NonNull::new_unchecked(p.as_mut_ptr()));
                out.extend((0..c).map(|k| (g[k], p[k].x as f32, p[k].y as f32)));
            }
            out
        }
    }
    /// What a text is shaped with is put together once for a font and its tracking; the glyphs are those that CoreText copies out.
    #[test]
    fn a_style_is_made_once() {
        let fonts = [
            Face::system(Family::Ui, 12.0, 400, false, false),
            Face::system(Family::Ui, 11.0, 600, true, true),
            Face::system(Family::Mono, 12.0, 400, false, false),
            Face::system(Family::Rounded, 14.0, 500, false, false),
        ];
        let before = styles_made();
        for round in 0..3 {
            for f in &fonts {
                for tracking in [0.0, 0.4] {
                    for text in ["AVATAR To Wo fi ffl", "敏捷的棕色狐狸 brown 狐", "01:23:45:12", "🌄 sun 🌅 é́ عربى", "i", " "]
                    {
                        let (a, b) = (shape(text, f, tracking, "zh-Hans"), copied(text, f, tracking, "zh-Hans"));
                        let a: Vec<(u16, f32, f32)> = a.runs.iter().flat_map(|r| &r.glyphs).map(|g| (g.gid, g.x, g.y)).collect();
                        assert_eq!(a, b, "{text} {tracking} {round}");
                        assert!(!a.is_empty());
                    }
                }
            }
        }
        assert_eq!(styles_made() - before, fonts.len() * 2);
        // another language is another one
        shape("x", &fonts[0], 0.0, "en");
        assert_eq!(styles_made() - before, fonts.len() * 2 + 1);
    }
}
