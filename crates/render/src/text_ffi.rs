//! CoreText and CoreGraphics FFI behind titles and scope labels. All `unsafe` of those modules lives in this file.
use crate::titles_area::Seg;
use objc2_core_foundation::*;
use objc2_core_graphics::*;
use objc2_core_text::*;
use std::collections::HashMap;
use std::ops::Range;
use std::ptr::{NonNull, null, null_mut};
use std::sync::{Arc, OnceLock};

// ------------------------------------------------------------------ fonts
/// A concrete CTFont at a point size.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Face(CFRetained<CTFont>);
// SAFETY: CTFont is immutable and documented as thread-safe.
unsafe impl Send for Face {}
unsafe impl Sync for Face {}

/// An axis of a variable font.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    /// Four letters, e.g. `wght`.
    pub tag: String,
    pub min: f32,
    pub max: f32,
    pub def: f32,
}
/// Vertical metrics in points at the face's size.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub ascent: f32,
    pub descent: f32,
    pub cap: f32,
    pub xh: f32,
}

const WEIGHTS: [(f64, f64); 9] =
    [(100., -0.8), (200., -0.6), (300., -0.4), (400., 0.0), (500., 0.23), (600., 0.3), (700., 0.4), (800., 0.56), (900., 0.62)];
fn lerp_table(x: f64, f: impl Fn(&(f64, f64)) -> (f64, f64)) -> f64 {
    let i = WEIGHTS.partition_point(|w| f(w).0 <= x).clamp(1, WEIGHTS.len() - 1);
    let (a, b) = (f(&WEIGHTS[i - 1]), f(&WEIGHTS[i]));
    a.1 + (b.1 - a.1) * ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
}
/// CSS weight 100..900 → CoreText weight trait.
pub fn ct_weight(css: f64) -> f64 {
    lerp_table(css, |w| *w)
}
pub fn css_weight(ct: f64) -> f64 {
    lerp_table(ct, |w| (w.1, w.0))
}

/// System designs reachable by a friendly family name: (design trait, width trait).
fn system_alias(name: &str) -> Option<(&'static str, f64)> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "" | "system" | "system-ui" | "sf pro" | "sf pro text" | "sf pro display" | "san francisco" | ".applesystemuifont" => ("", 0.0),
        "sf pro expanded" => ("", 0.2),
        "sf pro condensed" => ("", -0.2),
        "sf pro compressed" => ("", -0.3),
        "sf pro rounded" | "sf rounded" => ("NSCTFontUIFontDesignRounded", 0.0),
        "sf mono" => ("NSCTFontUIFontDesignMonospaced", 0.0),
        "new york" => ("NSCTFontUIFontDesignSerif", 0.0),
        _ => return None,
    })
}
/// Names of the system designs, in menu order.
pub const SYSTEM_FAMILIES: [&str; 7] =
    ["SF Pro", "SF Pro Rounded", "SF Pro Expanded", "SF Pro Condensed", "SF Pro Compressed", "SF Mono", "New York"];

fn traits_dict(weight: f64, italic: bool, width: f64, design: &str) -> CFRetained<CFDictionary<CFString, CFType>> {
    let (w, s, x) = (CFNumber::new_f64(weight), CFNumber::new_i32(CTFontSymbolicTraits::TraitItalic.0 as i32), CFNumber::new_f64(width));
    let (dk, dv) = (CFString::from_static_str("NSCTFontUIFontDesignTrait"), CFString::from_str(design));
    // SAFETY: constant keys exported by CoreText.
    let (kw, ks, kx) = unsafe { (kCTFontWeightTrait, kCTFontSymbolicTrait, kCTFontWidthTrait) };
    let mut keys: Vec<&CFString> = vec![kw];
    let mut vals: Vec<&CFType> = vec![w.as_ref()];
    if italic {
        keys.push(ks);
        vals.push(s.as_ref());
    }
    if width != 0.0 {
        keys.push(kx);
        vals.push(x.as_ref());
    }
    if !design.is_empty() {
        keys.push(&dk);
        vals.push(dv.as_ref());
    }
    CFDictionary::from_slices(&keys, &vals)
}
fn mandatory(key: &CFString) -> Option<CFRetained<CFSet>> {
    let mut v = [key as *const CFString as *const std::ffi::c_void];
    // SAFETY: one valid CFString, CFType callbacks retain it.
    unsafe { CFSet::new(None, v.as_mut_ptr(), 1, &kCFTypeSetCallBacks) }
}
impl Face {
    fn system(design: &str, width: f64, weight: f64, italic: bool, size: f64) -> Face {
        // SAFETY: plain CoreText object creation; dictionaries hold the documented value types.
        unsafe {
            let base = CTFont::new_ui_font_for_language(CTFontUIFontType::System, size, None)
                .unwrap_or_else(|| CTFont::with_name(&CFString::from_static_str("Helvetica"), size, null()));
            let t = traits_dict(weight, false, width, design);
            let a = CFDictionary::<CFString, CFType>::from_slices(&[kCTFontTraitsAttribute], &[t.as_ref() as &CFType]);
            let f = CTFont::with_font_descriptor(&base.font_descriptor().copy_with_attributes(a.as_opaque()), size, null());
            if italic
                && let Some(i) =
                    f.copy_with_symbolic_traits(0.0, null(), CTFontSymbolicTraits::TraitItalic, CTFontSymbolicTraits::TraitItalic)
            {
                return Face(i);
            }
            Face(f)
        }
    }
    fn family(name: &str, weight: f64, italic: bool, size: f64) -> Option<Face> {
        let n = CFString::from_str(name);
        let t = traits_dict(weight, italic, 0.0, "");
        // SAFETY: plain CoreText object creation; dictionaries hold the documented value types.
        unsafe {
            let a = CFDictionary::<CFString, CFType>::from_slices(
                &[kCTFontFamilyNameAttribute, kCTFontTraitsAttribute],
                &[n.as_ref() as &CFType, t.as_ref()],
            );
            let d = CTFontDescriptor::with_attributes(a.as_opaque())
                .matching_font_descriptor(mandatory(kCTFontFamilyNameAttribute).as_deref())?;
            Some(Face(CTFont::with_font_descriptor(&d, size, null())))
        }
    }
    fn post_script(name: &str, size: f64) -> Option<Face> {
        let n = CFString::from_str(name);
        // SAFETY: plain CoreText object creation.
        unsafe {
            let d = CTFontDescriptor::with_name_and_size(&n, size).matching_font_descriptor(mandatory(kCTFontNameAttribute).as_deref())?;
            let f = Face(CTFont::with_font_descriptor(&d, size, null()));
            f.name().eq_ignore_ascii_case(name).then_some(f)
        }
    }
    fn full_name(name: &str, size: f64) -> Option<Face> {
        // SAFETY: plain CoreText object creation and getters.
        unsafe {
            let f = CTFont::with_name(&CFString::from_str(name), size, null());
            let hit = [f.full_name().to_string(), f.display_name().to_string(), f.family_name().to_string()]
                .iter()
                .any(|n| n.eq_ignore_ascii_case(name));
            hit.then_some(Face(f))
        }
    }
    /// `name`: family, PostScript or full name (any localization); empty or unknown names give the system font. PostScript and full names pick
    /// that exact face, family names the face closest to `weight` (CSS 100..900). The flag tells whether `name` was found.
    pub fn resolve(name: &str, weight: u16, italic: bool, size: f32) -> (Face, bool) {
        let (w, s) = (ct_weight(weight as f64), size as f64);
        if let Some((design, width)) = system_alias(name) {
            return (Face::system(design, width, w, italic, s), true);
        }
        let name = name.trim();
        let hit = Face::family(name, w, italic, s)
            .map(|f| f.at_weight(weight))
            .or_else(|| Face::post_script(name, s))
            .or_else(|| {
                families().iter().find(|f| f.local == name).and_then(|f| Face::family(&f.name, w, italic, s)).map(|f| f.at_weight(weight))
            })
            .or_else(|| Face::full_name(name, s));
        let found = hit.is_some();
        (hit.unwrap_or_else(|| Face::system("", 0.0, w, italic, s)), found)
    }
    /// A variable font at exactly this weight; the instance the family gave is only the nearest one.
    fn at_weight(self, weight: u16) -> Face {
        if (self.weight() - weight as f64).abs() < 1.0 {
            return self;
        }
        self.with_axes(&[("wght".into(), weight as f32)])
    }
    /// The system font (labels, legends).
    pub fn ui(weight: u16, size: f32) -> Face {
        Face::system("", 0.0, ct_weight(weight as f64), false, size as f64)
    }
    pub fn size(&self) -> f32 {
        // SAFETY: simple getter.
        unsafe { self.0.size() as f32 }
    }
    fn with_descriptor(&self, d: &CTFontDescriptor) -> Face {
        // SAFETY: plain CoreText object creation.
        Face(unsafe { self.0.copy_with_attributes(self.0.size(), null(), Some(d)) })
    }
    /// Design axes of a variable font.
    pub fn axes(&self) -> Vec<Axis> {
        let mut out = vec![];
        // SAFETY: the axes are dictionaries from CFString keys to CFNumber (a name is CFString); every value is type-checked before use.
        unsafe {
            let Some(list) = self.0.variation_axes() else { return out };
            for i in 0..list.count() {
                let Some(d) = (*(list.value_at_index(i) as *const CFType)).downcast_ref::<CFDictionary>() else { continue };
                let num = |k: &CFString| {
                    let p = d.value((k as *const CFString).cast()) as *const CFType;
                    if p.is_null() { None } else { (*p).downcast_ref::<CFNumber>().and_then(|n| n.as_f64()) }
                };
                let Some(id) = num(kCTFontVariationAxisIdentifierKey) else { continue };
                let (min, max, def) = (
                    num(kCTFontVariationAxisMinimumValueKey),
                    num(kCTFontVariationAxisMaximumValueKey),
                    num(kCTFontVariationAxisDefaultValueKey),
                );
                let tag = (id as u32).to_be_bytes();
                out.push(Axis {
                    tag: tag.iter().map(|b| *b as char).collect(),
                    min: min.unwrap_or(0.0) as f32,
                    max: max.unwrap_or(0.0) as f32,
                    def: def.unwrap_or(0.0) as f32,
                })
            }
        }
        out
    }
    fn is_variable(&self) -> bool {
        // SAFETY: simple getter.
        unsafe { self.0.variation() }.is_some()
    }
    /// The same font at other places of its axes; axes it does not have are left out, values are limited to its range.
    pub fn with_axes(&self, set: &[(String, f32)]) -> Face {
        let have = if set.is_empty() { vec![] } else { self.axes() };
        let at: Vec<(u32, f64)> = set
            .iter()
            .filter_map(|(t, v)| {
                let a = have.iter().find(|a| a.tag == *t)?;
                let b: [u8; 4] = t.as_bytes().try_into().ok()?;
                Some((u32::from_be_bytes(b), v.clamp(a.min, a.max) as f64))
            })
            .collect();
        if at.is_empty() {
            return self.clone();
        }
        // SAFETY: the variation dictionary maps CFNumber identifiers to CFNumber values; merged with what the font has.
        unsafe {
            let mut all: Vec<(u32, f64)> = vec![];
            for a in &have {
                let b: [u8; 4] = match a.tag.as_bytes().try_into() {
                    Ok(b) => b,
                    Err(_) => continue,
                };
                let id = u32::from_be_bytes(b);
                if let Some(v) = at.iter().find(|x| x.0 == id).map(|x| x.1).or_else(|| self.axis_value(id)) {
                    all.push((id, v))
                }
            }
            let keys: Vec<CFRetained<CFNumber>> = all.iter().map(|x| CFNumber::new_i64(x.0 as i64)).collect();
            let vals: Vec<CFRetained<CFNumber>> = all.iter().map(|x| CFNumber::new_f64(x.1)).collect();
            let k: Vec<&CFNumber> = keys.iter().map(|k| &**k).collect();
            let v: Vec<&CFNumber> = vals.iter().map(|v| &**v).collect();
            let d = CFDictionary::<CFNumber, CFNumber>::from_slices(&k, &v);
            let a = CFDictionary::<CFString, CFType>::from_slices(&[kCTFontVariationAttribute], &[d.as_opaque().as_ref() as &CFType]);
            self.with_descriptor(&CTFontDescriptor::with_attributes(a.as_opaque()))
        }
    }
    /// Where it stands on one of its axes, as CoreText says.
    pub fn place(&self, tag: &str) -> Option<f32> {
        let b: [u8; 4] = tag.as_bytes().try_into().ok()?;
        self.axis_value(u32::from_be_bytes(b)).map(|v| v as f32)
    }
    fn axis_value(&self, id: u32) -> Option<f64> {
        // SAFETY: the variation dictionary maps CFNumber to CFNumber.
        unsafe {
            let d = self.0.variation()?;
            let k = CFNumber::new_i64(id as i64);
            let p = d.value((&*k as *const CFNumber).cast()) as *const CFType;
            if p.is_null() { None } else { (*p).downcast_ref::<CFNumber>().and_then(|n| n.as_f64()) }
        }
    }
    /// The same font with OpenType features switched.
    pub fn with_features(&self, set: &[(String, i32)]) -> Face {
        if set.is_empty() {
            return self.clone();
        }
        // SAFETY: feature settings are an array of dictionaries with a tag (CFString) and a value (CFNumber), as documented.
        unsafe {
            let dicts: Vec<CFRetained<CFDictionary<CFString, CFType>>> = set
                .iter()
                .map(|(t, v)| {
                    let (t, v) = (CFString::from_str(t), CFNumber::new_i32(*v));
                    CFDictionary::<CFString, CFType>::from_slices(
                        &[kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue],
                        &[t.as_ref() as &CFType, v.as_ref()],
                    )
                })
                .collect();
            let refs: Vec<&CFDictionary> = dicts.iter().map(|d| d.as_opaque()).collect();
            let list = CFArray::<CFDictionary>::from_objects(&refs);
            let a =
                CFDictionary::<CFString, CFType>::from_slices(&[kCTFontFeatureSettingsAttribute], &[list.as_opaque().as_ref() as &CFType]);
            self.with_descriptor(&CTFontDescriptor::with_attributes(a.as_opaque()))
        }
    }
    /// Vertical text: how far down the next glyph stands.
    pub fn vertical_advances(&self, gids: &[u16]) -> Vec<f32> {
        if gids.is_empty() {
            return vec![];
        }
        let mut a = vec![CGSize::default(); gids.len()];
        // SAFETY: both buffers hold gids.len() elements; CoreText only reads the glyphs.
        unsafe {
            self.0.advances_for_glyphs(
                CTFontOrientation::Vertical,
                NonNull::new_unchecked(gids.as_ptr() as *mut u16),
                a.as_mut_ptr(),
                gids.len() as CFIndex,
            )
        };
        a.iter().map(|a| a.width as f32).collect()
    }
    /// Vertical text: the place of a glyph's origin relative to the middle of the column and the top of its cell, x right, y up.
    pub fn vertical_origins(&self, gids: &[u16]) -> Vec<[f32; 2]> {
        if gids.is_empty() {
            return vec![];
        }
        let mut t = vec![CGSize::default(); gids.len()];
        // SAFETY: both buffers hold gids.len() elements; CoreText only reads the glyphs.
        unsafe {
            self.0.vertical_translations_for_glyphs(
                NonNull::new_unchecked(gids.as_ptr() as *mut u16),
                NonNull::new_unchecked(t.as_mut_ptr()),
                gids.len() as CFIndex,
            )
        };
        t.iter().map(|t| [t.width as f32, t.height as f32]).collect()
    }
    /// No font has the character: its box with the question mark.
    /// The outline of a glyph, y up.
    pub(crate) fn glyph_outline(&self, gid: u16) -> Vec<Seg> {
        // SAFETY: a valid font, no transform.
        unsafe { self.0.path_for_glyph(gid, std::ptr::null()) }.map_or(vec![], |p| segments(&p))
    }
    /// The same without lines that cross: what overlaps is one.
    pub(crate) fn glyph_area(&self, gid: u16) -> Vec<Seg> {
        // SAFETY: a valid font, no transform.
        let Some(p) = (unsafe { self.0.path_for_glyph(gid, std::ptr::null()) }) else { return vec![] };
        segments(&CGPath::new_copy_by_normalizing(Some(&p), false).unwrap_or(p))
    }
    pub fn is_last_resort(&self) -> bool {
        self.name() == "LastResort"
    }
    pub fn metrics(&self) -> Metrics {
        // SAFETY: simple getters.
        unsafe {
            Metrics {
                ascent: self.0.ascent() as f32,
                descent: self.0.descent() as f32,
                cap: self.0.cap_height() as f32,
                xh: self.0.x_height() as f32,
            }
        }
    }
    fn traits(&self) -> CTFontSymbolicTraits {
        // SAFETY: simple getter.
        unsafe { self.0.symbolic_traits() }
    }
    pub fn is_color(&self) -> bool {
        self.traits().contains(CTFontSymbolicTraits::TraitColorGlyphs)
    }
    pub fn is_italic(&self) -> bool {
        self.traits().contains(CTFontSymbolicTraits::TraitItalic)
    }
    /// Weight of the face on the CSS scale.
    pub fn weight(&self) -> f64 {
        // SAFETY: the traits dictionary maps CFString keys to CFNumber values.
        unsafe {
            let t = self.0.traits();
            let p = t.value((kCTFontWeightTrait as *const CFString).cast()) as *const CFNumber;
            css_weight(if p.is_null() { 0.0 } else { (*p).as_f64().unwrap_or(0.0) })
        }
    }
    /// Tables of its file (ISO/IEC 14496-22), those that there are of what is asked for.
    pub fn tables(&self, tags: &[&[u8; 4]]) -> Vec<([u8; 4], Vec<u8>)> {
        // SAFETY: copies a table of an immutable font.
        let one = |t: &[u8; 4]| unsafe { self.0.table(u32::from_be_bytes(*t), CTFontTableOptions::NoOptions) }.map(|d| d.to_vec());
        tags.iter().filter_map(|t| Some((**t, one(t)?))).collect()
    }
    /// PostScript name.
    pub fn name(&self) -> String {
        // SAFETY: simple getter.
        unsafe { self.0.post_script_name() }.to_string()
    }
    pub fn family_name(&self) -> String {
        // SAFETY: simple getter.
        unsafe { self.0.family_name() }.to_string()
    }
    /// The face the cascade picks for `s`.
    pub fn fallback(&self, s: &str, lang: &str) -> Face {
        let (cf, l) = (CFString::from_str(s), CFString::from_str(lang));
        let n = cf.length();
        // SAFETY: range covers the string.
        Face(unsafe { self.0.for_string_with_language(&cf, CFRange { location: 0, length: n }, Some(&l)) })
    }
    /// `ink` of glyphs that are slanted as they are drawn (`GlyphStyle::skew`): of their outlines, not of their boxes.
    pub fn ink_leaning(&self, gids: &[u16], skew: f32) -> Vec<[f32; 4]> {
        if skew == 0.0 {
            return self.ink(gids);
        }
        let m = CGAffineTransform { a: 1.0, b: 0.0, c: skew as f64, d: 1.0, tx: 0.0, ty: 0.0 };
        gids.iter()
            .map(|g| {
                // SAFETY: valid font and transform pointer.
                let Some(path) = (unsafe { self.0.path_for_glyph(*g, &m) }) else { return [0.0; 4] };
                let r = CGPath::path_bounding_box(Some(&path));
                if r.size.width <= 0.0 || !r.origin.x.is_finite() {
                    return [0.0; 4];
                }
                [r.origin.x, r.origin.y, r.origin.x + r.size.width, r.origin.y + r.size.height].map(|v| v as f32)
            })
            .collect()
    }
    /// Ink boxes (x0, y0, x1, y1), y up, in points relative to the glyph origin.
    pub fn ink(&self, gids: &[u16]) -> Vec<[f32; 4]> {
        if gids.is_empty() {
            return vec![];
        }
        let mut r = vec![CGRect::default(); gids.len()];
        // SAFETY: both buffers hold gids.len() elements; CoreText only reads the glyphs.
        unsafe {
            // the fonts of vertical runs would answer for columns otherwise
            self.0.bounding_rects_for_glyphs(
                CTFontOrientation::Horizontal,
                NonNull::new_unchecked(gids.as_ptr() as *mut u16),
                r.as_mut_ptr(),
                gids.len() as CFIndex,
            )
        };
        r.iter()
            .map(|r| {
                if r.size.width <= 0.0 || !r.origin.x.is_finite() {
                    [0.0; 4]
                } else {
                    [r.origin.x, r.origin.y, r.origin.x + r.size.width, r.origin.y + r.size.height].map(|v| v as f32)
                }
            })
            .collect()
    }
}

// ------------------------------------------------------------------ font catalogue
#[derive(Clone, Debug, PartialEq)]
pub struct FaceInfo {
    /// PostScript name.
    pub name: String,
    /// "Semibold Italic" and its localized form.
    pub style: String,
    pub style_local: String,
    /// CSS 100..900.
    pub weight: u16,
    pub italic: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    /// Canonical family name (what the `font` parameter stores).
    pub name: String,
    /// Name in the user's language, e.g. "苹方-简".
    pub local: String,
    /// Sorted by weight, upright before italic.
    pub faces: Vec<FaceInfo>,
    pub mono: bool,
    /// Covers Chinese, Japanese or Korean.
    pub cjk: bool,
    /// One of the built-in system designs.
    pub system: bool,
}
impl Family {
    /// Distinct weights that have a real face.
    pub fn weights(&self) -> Vec<u16> {
        let mut w: Vec<u16> = self.faces.iter().map(|f| f.weight).collect();
        w.sort_unstable();
        w.dedup();
        w
    }
}
fn cf_string(v: Option<CFRetained<CFType>>) -> String {
    v.and_then(|v| v.downcast_ref::<CFString>().map(|s| s.to_string())).unwrap_or_default()
}
fn list_families() -> Vec<Family> {
    let mut map: HashMap<String, Family> = HashMap::new();
    let system = |n: &str| Family {
        name: n.into(),
        local: if n == "SF Pro" { "SF Pro (System)".into() } else { n.into() },
        faces: [
            (100, "Ultralight"),
            (200, "Thin"),
            (300, "Light"),
            (400, "Regular"),
            (500, "Medium"),
            (600, "Semibold"),
            (700, "Bold"),
            (800, "Heavy"),
            (900, "Black"),
        ]
        .into_iter()
        .filter(|(w, _)| *w >= 300 && *w <= 800 || n != "SF Mono")
        .map(|(w, s)| FaceInfo { name: String::new(), style: s.into(), style_local: s.into(), weight: w, italic: false })
        .collect(),
        mono: n == "SF Mono",
        cjk: true,
        system: true,
    };
    // SAFETY: descriptors come from CoreText; every attribute is type-checked through downcast_ref before use.
    unsafe {
        let Some(list) = CTFontCollection::from_available_fonts(None).matching_font_descriptors() else {
            return SYSTEM_FAMILIES.iter().map(|n| system(n)).collect();
        };
        for i in 0..list.len() {
            let d = &*(list.as_opaque().value_at_index(i as CFIndex) as *const CTFontDescriptor);
            let name = cf_string(d.attribute(kCTFontFamilyNameAttribute));
            if name.is_empty() || name.starts_with('.') || name == "LastResort" {
                continue;
            }
            let (mut weight, mut sym) = (0.0, 0u32);
            if let Some(t) = d.attribute(kCTFontTraitsAttribute)
                && let Some(t) = t.downcast_ref::<CFDictionary>()
            {
                let num = |k: &CFString| {
                    let p = t.value((k as *const CFString).cast()) as *const CFType;
                    if p.is_null() { None } else { (*p).downcast_ref::<CFNumber>() }
                };
                weight = num(kCTFontWeightTrait).and_then(|n| n.as_f64()).unwrap_or(0.0);
                sym = num(kCTFontSymbolicTrait).and_then(|n| n.as_i64()).unwrap_or(0) as u32;
            }
            let sym = CTFontSymbolicTraits(sym);
            let face = FaceInfo {
                name: cf_string(d.attribute(kCTFontNameAttribute)),
                style: cf_string(d.attribute(kCTFontStyleNameAttribute)),
                style_local: cf_string(d.localized_attribute(kCTFontStyleNameAttribute, null_mut())),
                weight: ((css_weight(weight) / 100.0).round() * 100.0) as u16,
                italic: sym.contains(CTFontSymbolicTraits::TraitItalic),
            };
            let f = map.entry(name.clone()).or_insert_with(|| {
                let local = cf_string(d.localized_attribute(kCTFontFamilyNameAttribute, null_mut()));
                // Han "中", kana "あ", Hangul "한"
                let cjk = d.attribute(kCTFontCharacterSetAttribute).is_some_and(|c| {
                    c.downcast_ref::<CFCharacterSet>()
                        .is_some_and(|c| [0x4e2d, 0x3042, 0xd55c].iter().any(|u| c.is_long_character_member(*u)))
                });
                Family {
                    local: if local.is_empty() { name.clone() } else { local },
                    name,
                    faces: vec![],
                    mono: sym.contains(CTFontSymbolicTraits::TraitMonoSpace),
                    cjk,
                    system: false,
                }
            });
            f.faces.push(face);
        }
    }
    let mut v: Vec<Family> = map.into_values().filter(|f| !SYSTEM_FAMILIES.contains(&f.name.as_str())).collect();
    for f in &mut v {
        f.faces.sort_by(|a, b| (a.weight, a.italic, &a.name).cmp(&(b.weight, b.italic, &b.name)));
    }
    v.sort_by_cached_key(|f| f.name.to_lowercase());
    SYSTEM_FAMILIES.iter().map(|n| system(n)).chain(v).collect()
}
/// Installed families: the system designs first, then alphabetical. Enumerated once per process.
pub fn families() -> Arc<Vec<Family>> {
    static F: OnceLock<Arc<Vec<Family>>> = OnceLock::new();
    F.get_or_init(|| Arc::new(list_families())).clone()
}

// ------------------------------------------------------------------ text analysis
/// Byte offset of every UTF-16 unit boundary (length = UTF-16 length + 1).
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
/// Grapheme cluster boundaries as UTF-16 offsets, including 0 and the length.
pub fn graphemes(s: &str) -> Vec<usize> {
    let cf = CFString::from_str(s);
    let n = cf.length() as usize;
    let mut out = vec![0];
    let mut i = 0;
    while i < n {
        // SAFETY: index inside the string.
        let r = unsafe { cf.range_of_composed_characters_at_index(i as CFIndex) };
        i = ((r.location + r.length).max(0) as usize).clamp(i + 1, n);
        out.push(i);
    }
    out
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Unit {
    /// Dictionary words (gaps are punctuation and spaces).
    Word,
    /// Phrase-level line break segments, kinsoku included.
    LineBreak,
}
/// Tokens as UTF-16 ranges.
pub fn tokens(s: &str, unit: Unit, lang: &str) -> Vec<Range<usize>> {
    let cf = CFString::from_str(s);
    let n = cf.length();
    if n == 0 {
        return vec![];
    }
    let l = CFString::from_str(lang);
    let loc = CFLocale::new(None, Some(&l));
    let u = match unit {
        Unit::Word => kCFStringTokenizerUnitWord,
        Unit::LineBreak => kCFStringTokenizerUnitLineBreak,
    };
    // SAFETY: valid string, full range and locale.
    let Some(t) = (unsafe { CFStringTokenizer::new(None, Some(&cf), CFRange { location: 0, length: n }, u, loc.as_deref()) }) else {
        return vec![];
    };
    let mut out = vec![];
    while t.advance_to_next_token() != CFStringTokenizerTokenType(0) {
        let r = t.current_token_range();
        if r.location < 0 || r.length <= 0 || r.location + r.length > n {
            break;
        }
        out.push(r.location as usize..(r.location + r.length) as usize);
    }
    out
}
/// Words as UTF-16 ranges with how they are said, in Latin letters.
pub fn transcriptions(s: &str, lang: &str) -> Vec<(Range<usize>, String)> {
    let cf = CFString::from_str(s);
    let n = cf.length();
    let l = CFString::from_str(lang);
    let loc = CFLocale::new(None, Some(&l));
    let u = kCFStringTokenizerUnitWordBoundary | kCFStringTokenizerAttributeLatinTranscription;
    // SAFETY: valid string, full range and locale.
    let Some(t) = (unsafe { CFStringTokenizer::new(None, Some(&cf), CFRange { location: 0, length: n }, u, loc.as_deref()) }) else {
        return vec![];
    };
    let mut out = vec![];
    while t.advance_to_next_token() != CFStringTokenizerTokenType(0) {
        let r = t.current_token_range();
        if r.location < 0 || r.length <= 0 || r.location + r.length > n {
            break;
        }
        let said = cf_string(t.current_token_attribute(kCFStringTokenizerAttributeLatinTranscription));
        out.push((r.location as usize..(r.location + r.length) as usize, said));
    }
    out
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Letters {
    /// Han characters to pinyin with tones.
    Pinyin,
    /// Latin letters to hiragana.
    Hiragana,
    /// Without marks on the letters.
    Plain,
}
/// The same text in other letters.
pub fn rewrite(s: &str, to: Letters) -> String {
    // SAFETY: constant names exported by CoreFoundation; the string is ours and mutable.
    unsafe {
        let id = match to {
            Letters::Pinyin => kCFStringTransformMandarinLatin,
            Letters::Hiragana => kCFStringTransformLatinHiragana,
            Letters::Plain => kCFStringTransformStripDiacritics,
        };
        let Some(m) = CFMutableString::new_copy(None, 0, Some(&CFString::from_str(s))) else { return s.into() };
        if CFMutableString::transform(Some(&m), null_mut(), id, false) { m.to_string() } else { s.into() }
    }
}
/// BCP-47 guess of the dominant language ("" = unknown).
pub fn language(s: &str) -> String {
    let cf = CFString::from_str(s);
    CFStringTokenizer::best_string_language(&cf, CFRange { location: 0, length: cf.length() }).map(|l| l.to_string()).unwrap_or_default()
}

// ------------------------------------------------------------------ shaping
#[derive(Copy, Clone, Debug)]
pub struct RawGlyph {
    pub gid: u16,
    pub x: f32,
    pub y: f32,
    pub adv: f32,
    /// UTF-16 index of the character that spawned the glyph.
    pub idx: u32,
}
pub struct RawRun {
    pub face: Face,
    pub rtl: bool,
    pub glyphs: Vec<RawGlyph>,
}
pub struct RawLine {
    pub runs: Vec<RawRun>,
    pub width: f32,
}
/// A paragraph ready to be cut into shaped lines.
pub struct Typeset {
    ts: CFRetained<CTTypesetter>,
    pub len16: usize,
}
impl Typeset {
    /// `spans` override the face of UTF-16 ranges.
    pub fn new(text: &str, base: &Face, spans: &[(Range<usize>, Face)], lang: &str, ligatures: bool) -> Typeset {
        Typeset::with_vertical(text, base, spans, lang, ligatures, &[])
    }
    /// `vertical`: UTF-16 ranges that take the forms of vertical text (。「」ー).
    pub fn with_vertical(
        text: &str,
        base: &Face,
        spans: &[(Range<usize>, Face)],
        lang: &str,
        ligatures: bool,
        vertical: &[Range<usize>],
    ) -> Typeset {
        let s = CFString::from_str(text);
        let n = s.length();
        let all = CFRange { location: 0, length: n };
        let (l, lig) = (CFString::from_str(lang), CFNumber::new_i32(0));
        // SAFETY: attribute keys are CoreText constants paired with the documented value types; ranges are inside the string.
        unsafe {
            let a = CFMutableAttributedString::new(None, 0).expect("attributed string");
            let m = Some(&*a);
            CFMutableAttributedString::replace_string(m, CFRange { location: 0, length: 0 }, Some(&s));
            CFMutableAttributedString::set_attribute(m, all, Some(kCTFontAttributeName), Some(base.0.as_ref()));
            if !lang.is_empty() {
                CFMutableAttributedString::set_attribute(m, all, Some(kCTLanguageAttributeName), Some(l.as_ref()));
            }
            // what CoreText draws itself (`reference_line`) takes the colour of its context
            CFMutableAttributedString::set_attribute(
                m,
                all,
                Some(kCTForegroundColorFromContextAttributeName),
                Some(CFBoolean::new(true).as_ref()),
            );
            if !ligatures {
                CFMutableAttributedString::set_attribute(m, all, Some(kCTLigatureAttributeName), Some(lig.as_ref()));
            }
            for (r, f) in spans {
                let (a, b) = (r.start.min(n as usize), r.end.min(n as usize));
                if b > a {
                    CFMutableAttributedString::set_attribute(
                        m,
                        CFRange { location: a as CFIndex, length: (b - a) as CFIndex },
                        Some(kCTFontAttributeName),
                        Some(f.0.as_ref()),
                    );
                }
            }
            for r in vertical {
                let (a, b) = (r.start.min(n as usize), r.end.min(n as usize));
                if b > a {
                    let yes = CFBoolean::new(true);
                    let at = CFRange { location: a as CFIndex, length: (b - a) as CFIndex };
                    CFMutableAttributedString::set_attribute(m, at, Some(kCTVerticalFormsAttributeName), Some(yes.as_ref()));
                }
            }
            Typeset { ts: CTTypesetter::with_attributed_string(&a), len16: n as usize }
        }
    }
    /// Shape a UTF-16 range as one line.
    pub fn line(&self, r: Range<usize>) -> RawLine {
        let (a, b) = (r.start.min(self.len16), r.end.min(self.len16));
        if b <= a {
            return RawLine { runs: vec![], width: 0.0 };
        }
        // SAFETY: the range is inside the typesetter's string; run buffers are sized from glyph_count; pointers from CFArray/attributes are valid
        // while `line` lives.
        unsafe {
            let line = self.ts.line(CFRange { location: a as CFIndex, length: (b - a) as CFIndex });
            let width = line.typographic_bounds(null_mut(), null_mut(), null_mut()) as f32;
            let runs = line.glyph_runs();
            let mut out = Vec::with_capacity(runs.len());
            for i in 0..runs.len() {
                let run = &*(runs.as_opaque().value_at_index(i as CFIndex) as *const CTRun);
                let c = run.glyph_count().max(0) as usize;
                if c == 0 {
                    continue;
                }
                let all = CFRange { location: 0, length: 0 };
                let mut g = vec![0u16; c];
                let mut pos = vec![CGPoint::default(); c];
                let mut adv = vec![CGSize::default(); c];
                let mut idx = vec![0 as CFIndex; c];
                run.glyphs(all, NonNull::new_unchecked(g.as_mut_ptr()));
                run.positions(all, NonNull::new_unchecked(pos.as_mut_ptr()));
                run.advances(all, NonNull::new_unchecked(adv.as_mut_ptr()));
                run.string_indices(all, NonNull::new_unchecked(idx.as_mut_ptr()));
                let attrs = run.attributes();
                let fp = attrs.value((kCTFontAttributeName as *const CFString).cast()) as *mut CTFont;
                let Some(fp) = NonNull::new(fp) else { continue };
                let glyphs = (0..c)
                    .map(|k| RawGlyph { gid: g[k], x: pos[k].x as f32, y: pos[k].y as f32, adv: adv[k].width as f32, idx: idx[k] as u32 })
                    .collect();
                out.push(RawRun { face: Face(CFRetained::retain(fp)), rtl: run.status().contains(CTRunStatus::RightToLeft), glyphs });
            }
            RawLine { runs: out, width }
        }
    }
}

// ------------------------------------------------------------------ glyph rasterization
/// How a glyph is drawn into its mask.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GlyphStyle {
    /// Mask texels per point.
    pub scale: f32,
    /// Horizontal shear (synthetic italic).
    pub skew: f32,
    /// Outline growth in points (synthetic bold).
    pub bold: f32,
    /// Reach of up to three strokes outside of the glyph, in points, growing; 0 = none.
    pub strokes: [f32; 3],
    /// Empty texels around the ink.
    pub pad: u32,
    /// Turned clockwise about its origin.
    pub turn: bool,
    /// Place of the origin inside of its texel, x right, y down.
    pub phase: [f32; 2],
    /// Grown outlines are drawn this many times larger and averaged.
    pub samples: u32,
}
impl GlyphStyle {
    pub fn plain(scale: f32) -> GlyphStyle {
        GlyphStyle { scale, skew: 0.0, bold: 0.0, strokes: [0.0; 3], pad: 2, turn: false, phase: [0.0; 2], samples: 1 }
    }
    /// Number of strokes that are there.
    pub fn stroked(&self) -> usize {
        self.strokes.iter().take_while(|s| **s > 0.0).count()
    }
}
/// Coverage masks of one glyph. `left`/`top` place texel (0, 0) relative to the glyph origin in texels, y down.
#[derive(Clone, Debug, Default)]
pub struct Mask {
    pub w: u32,
    pub h: u32,
    pub left: i32,
    pub top: i32,
    pub fill: Vec<u8>,
    /// Glyph grown by the reach of each stroke.
    pub outer: Vec<Vec<u8>>,
    /// Straight from a color font: RGBA8 premultiplied sRGB.
    pub rgba: Vec<u8>,
}
const MAX_MASK: usize = 8192;
/// The outline of a path.
fn segments(path: &CGPath) -> Vec<Seg> {
    unsafe extern "C-unwind" fn add(info: *mut std::ffi::c_void, e: NonNull<CGPathElement>) {
        // SAFETY: `info` is the vector below, which lives through the call; an element has the points of its kind.
        unsafe {
            let out = &mut *(info as *mut Vec<Seg>);
            let e = e.as_ref();
            let p = |i: usize| {
                let p = e.points.add(i).as_ref();
                [p.x, p.y]
            };
            out.push(match e.r#type {
                CGPathElementType::MoveToPoint => Seg::Move(p(0)),
                CGPathElementType::AddLineToPoint => Seg::Line(p(0)),
                CGPathElementType::AddQuadCurveToPoint => Seg::Quad(p(0), p(1)),
                CGPathElementType::AddCurveToPoint => Seg::Cubic(p(0), p(1), p(2)),
                _ => Seg::Close,
            })
        }
    }
    let mut out: Vec<Seg> = vec![];
    // SAFETY: the function takes the vector and keeps nothing.
    unsafe { CGPath::apply(Some(path), (&mut out as *mut Vec<Seg>).cast(), Some(add)) };
    out
}
fn gray_context(data: &mut [u8], w: usize, h: usize) -> Option<CFRetained<CGContext>> {
    assert!(data.len() >= w * h);
    let cs = CGColorSpace::new_device_gray();
    // SAFETY: data holds w*h bytes and outlives the context, which never leaves the calling function.
    unsafe { CGBitmapContextCreate(data.as_mut_ptr().cast(), w, h, 8, w, cs.as_deref(), CGImageAlphaInfo::None.0) }
}
fn srgb() -> Option<CFRetained<CGColorSpace>> {
    // SAFETY: constant name exported by CoreGraphics.
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
}
fn rgba_context(data: &mut [u8], w: usize, h: usize) -> Option<CFRetained<CGContext>> {
    assert!(data.len() >= w * h * 4);
    let cs = srgb();
    // SAFETY: data holds w*h*4 bytes and outlives the context, which never leaves the calling function.
    unsafe { CGBitmapContextCreate(data.as_mut_ptr().cast(), w, h, 8, w * 4, cs.as_deref(), CGImageAlphaInfo::PremultipliedLast.0) }
}
/// The outline of a glyph as it is drawn, and the box of its mask.
struct Outline {
    path: CFRetained<CGPath>,
    /// Its parts lie over each other.
    parts: bool,
    /// Texels per point, place of the origin, box (y up).
    s: f64,
    at: [f64; 2],
    x0: f64,
    y0: f64,
    y1: f64,
    w: usize,
    h: usize,
}
impl Outline {
    fn new(face: &Face, gid: u16, st: &GlyphStyle) -> Option<Outline> {
        let s = st.scale as f64;
        let mut m = CGAffineTransform { a: 1.0, b: 0.0, c: st.skew as f64, d: 1.0, tx: 0.0, ty: 0.0 };
        if st.turn {
            // (x, y) → (y, -x), y up
            m = CGAffineTransform { a: m.b, b: -m.a, c: m.d, d: -m.c, tx: 0.0, ty: 0.0 };
        }
        let (fx, fy) = (st.phase[0] as f64, -st.phase[1] as f64);
        // SAFETY: valid font and transform pointer.
        let path = unsafe { face.0.path_for_glyph(gid, &m) }?;
        let b = CGPath::path_bounding_box(Some(&path));
        if !b.origin.x.is_finite() || b.size.width <= 0.0 && b.size.height <= 0.0 {
            return None;
        }
        let far = st.strokes[..st.stroked()].iter().copied().fold(0.0, f32::max);
        let grow = (st.bold + far) as f64 * s + st.pad as f64;
        let (x0, x1) = ((b.origin.x * s + fx - grow).floor(), ((b.origin.x + b.size.width) * s + fx + grow).ceil());
        let (y0, y1) = ((b.origin.y * s + fy - grow).floor(), ((b.origin.y + b.size.height) * s + fy + grow).ceil());
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        (w > 0 && h > 0 && w <= MAX_MASK && h <= MAX_MASK).then_some(Outline { path, parts: face.is_variable(), s, at: [fx, fy], x0, y0, y1, w, h })
    }
    /// Filled, and grown by this many points, by CoreGraphics, `n` times larger and averaged.
    fn drawn(&self, grow_pt: f64, n: usize) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        let mut data = vec![0u8; w * h * n * n];
        let ctx = gray_context(&mut data, w * n, h * n)?;
        let c = Some(&*ctx);
        CGContext::set_should_antialias(c, true);
        CGContext::scale_ctm(c, n as f64, n as f64);
        CGContext::translate_ctm(c, self.at[0] - self.x0, self.at[1] - self.y0);
        CGContext::scale_ctm(c, self.s, self.s);
        CGContext::set_gray_fill_color(c, 1.0, 1.0);
        CGContext::begin_path(c);
        CGContext::add_path(c, Some(&self.path));
        if grow_pt > 0.0 {
            CGContext::set_gray_stroke_color(c, 1.0, 1.0);
            CGContext::set_line_width(c, 2.0 * grow_pt);
            CGContext::set_line_join(c, CGLineJoin::Round);
            CGContext::set_line_cap(c, CGLineCap::Round);
            CGContext::draw_path(c, CGPathDrawingMode::FillStroke);
        } else {
            CGContext::fill_path(c);
        }
        CGContext::flush(c);
        drop(ctx);
        if n == 1 {
            return Some(data);
        }
        let mut out = vec![0u8; w * h];
        for (y, o) in out.chunks_mut(w).enumerate() {
            for (x, o) in o.iter_mut().enumerate() {
                let sum: u32 = (0..n).map(|j| data[(y * n + j) * w * n + x * n..][..n].iter().map(|v| *v as u32).sum::<u32>()).sum();
                *o = ((sum + (n * n / 2) as u32) / (n * n) as u32) as u8
            }
        }
        Some(out)
    }
    /// The area of every texel that lies inside.
    fn filled(&self) -> Vec<u8> {
        let at = |p: [f64; 2]| [p[0] * self.s + self.at[0] - self.x0, self.y1 - (p[1] * self.s + self.at[1])];
        let path = segments(&self.path);
        if self.parts { crate::titles_area::unite(&path, self.w, self.h, at) } else { crate::titles_area::fill(&path, self.w, self.h, at) }
    }
    fn mask(&self, fill: Vec<u8>, outer: Vec<Vec<u8>>) -> Mask {
        Mask { w: self.w as u32, h: self.h as u32, left: self.x0 as i32, top: -self.y1 as i32, fill, outer, rgba: vec![] }
    }
}
/// None for glyphs without ink.
pub fn raster_glyph(face: &Face, gid: u16, st: &GlyphStyle) -> Option<Mask> {
    if face.is_color() {
        return raster_color(face, gid, st);
    }
    let o = Outline::new(face, gid, st)?;
    // lines are averaged from larger ones as far as memory allows
    let n = st.samples.clamp(1, 8) as usize;
    let n = if o.w * o.h * n * n > 64 << 20 { 1 } else { n };
    let fill = if st.bold > 0.0 { o.drawn(st.bold as f64, n)? } else { o.filled() };
    let outer = st.strokes[..st.stroked()].iter().map(|w| o.drawn((st.bold + w) as f64, n)).collect::<Option<Vec<_>>>()?;
    Some(o.mask(fill, outer))
}
/// The same without strokes as CoreGraphics draws CoreText's outline, `n` times larger and averaged. For tests.
pub fn reference_glyph(face: &Face, gid: u16, st: &GlyphStyle, n: usize) -> Option<Mask> {
    let o = Outline::new(face, gid, st)?;
    Some(o.mask(o.drawn(0.0, n)?, vec![]))
}
fn raster_color(face: &Face, gid: u16, st: &GlyphStyle) -> Option<Mask> {
    let s = st.scale as f64;
    let (fx, fy) = (st.phase[0] as f64, -st.phase[1] as f64);
    let mut r = CGRect::default();
    let mut g = gid;
    // SAFETY: one glyph, one rect.
    unsafe { face.0.bounding_rects_for_glyphs(CTFontOrientation::Horizontal, NonNull::from(&mut g), &mut r, 1) };
    if r.size.width <= 0.0 || r.size.height <= 0.0 {
        return None;
    }
    let far = st.strokes[..st.stroked()].iter().copied().fold(0.0, f32::max);
    let grow = far as f64 * s + st.pad as f64 + 1.0;
    let (x0, x1) = ((r.origin.x * s + fx - grow).floor(), ((r.origin.x + r.size.width) * s + fx + grow).ceil());
    let (y0, y1) = ((r.origin.y * s + fy - grow).floor(), ((r.origin.y + r.size.height) * s + fy + grow).ceil());
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    if w == 0 || h == 0 || w > MAX_MASK || h > MAX_MASK {
        return None;
    }
    let mut data = vec![0u8; w * h * 4];
    {
        let ctx = rgba_context(&mut data, w, h)?;
        let c = Some(&*ctx);
        CGContext::set_interpolation_quality(c, CGInterpolationQuality::High);
        CGContext::translate_ctm(c, fx - x0, fy - y0);
        CGContext::scale_ctm(c, s, s);
        let mut p = CGPoint::default();
        // SAFETY: one glyph and one position; the context is valid.
        unsafe { face.0.draw_glyphs(NonNull::from(&mut g), NonNull::from(&mut p), 1, &ctx) };
        CGContext::flush(c);
    }
    let fill: Vec<u8> = data.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    let outer = st.strokes[..st.stroked()].iter().map(|r| dilate(&fill, w, h, r * st.scale)).collect();
    Some(Mask { w: w as u32, h: h as u32, left: x0 as i32, top: -y1 as i32, fill, outer, rgba: data })
}
/// What CoreText says about a line, drawn by CoreGraphics: white on black, no font smoothing, whole subpixel positions. `outlines`: the paths of
/// the glyphs, else the glyphs as CoreText draws them (whose curves are coarser). For tests.
/// `at`: place of the line's origin in pixels, y down; `scale`: pixels per point.
pub fn reference_line(text: &str, face: &Face, lang: &str, at: [f64; 2], scale: f64, (w, h): (usize, usize), outlines: bool) -> Vec<u8> {
    let mut data = vec![0u8; w * h];
    let raw = Typeset::new(text, face, &[], lang, true);
    let Some(ctx) = gray_context(&mut data, w, h) else { return data };
    let c = Some(&*ctx);
    CGContext::set_should_antialias(c, true);
    CGContext::set_allows_font_smoothing(c, false);
    CGContext::set_should_smooth_fonts(c, false);
    CGContext::set_allows_font_subpixel_positioning(c, true);
    CGContext::set_should_subpixel_position_fonts(c, true);
    CGContext::set_allows_font_subpixel_quantization(c, false);
    CGContext::set_should_subpixel_quantize_fonts(c, false);
    CGContext::set_gray_fill_color(c, 1.0, 1.0);
    CGContext::translate_ctm(c, at[0], h as f64 - at[1]);
    CGContext::scale_ctm(c, scale, scale);
    if outlines {
        for r in &raw.line(0..raw.len16).runs {
            for g in &r.glyphs {
                let m = CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: g.x as f64, ty: g.y as f64 };
                // SAFETY: valid font and transform pointer.
                let Some(path) = (unsafe { r.face.0.path_for_glyph(g.gid, &m) }) else { continue };
                CGContext::begin_path(c);
                CGContext::add_path(c, Some(&path));
                CGContext::fill_path(c);
            }
        }
    } else {
        // SAFETY: the typesetter and the context are valid.
        unsafe { raw.ts.line(CFRange { location: 0, length: raw.len16 as CFIndex }).draw(&ctx) };
    }
    CGContext::flush(c);
    drop(ctx);
    data
}
/// Coverage grown by `r` texels (exact Euclidean distance transform, used for color glyphs that have no outline).
pub(crate) fn dilate(a: &[u8], w: usize, h: usize, r: f32) -> Vec<u8> {
    const INF: f32 = 1e12;
    fn edt(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
        let n = f.len();
        let (mut k, mut first) = (0usize, 0usize);
        while first < n && f[first] >= INF {
            first += 1;
        }
        if first == n {
            d.fill(INF);
            return;
        }
        v[0] = first;
        z[0] = -INF;
        z[1] = INF;
        for q in first + 1..n {
            if f[q] >= INF {
                continue;
            }
            loop {
                let p = v[k];
                let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2 * (q - p)) as f32;
                if s <= z[k] && k > 0 {
                    k -= 1;
                    continue;
                }
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = INF;
                break;
            }
        }
        k = 0;
        for q in 0..n {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let dx = q as f32 - v[k] as f32;
            d[q] = dx * dx + f[v[k]];
        }
    }
    // seed: distance of the half-covered contour inside each texel
    let mut g: Vec<f32> = a
        .iter()
        .map(|&c| {
            if c >= 128 {
                0.0
            } else if c > 0 {
                (0.5 - c as f32 / 255.0).powi(2)
            } else {
                INF
            }
        })
        .collect();
    let m = w.max(h);
    let (mut line, mut out, mut v, mut z) = (vec![0f32; m], vec![0f32; m], vec![0usize; m], vec![0f32; m + 1]);
    for x in 0..w {
        for y in 0..h {
            line[y] = g[y * w + x];
        }
        edt(&line[..h], &mut out[..h], &mut v, &mut z);
        for y in 0..h {
            g[y * w + x] = out[y];
        }
    }
    for y in 0..h {
        edt(&g[y * w..(y + 1) * w], &mut out[..w], &mut v, &mut z);
        g[y * w..(y + 1) * w].copy_from_slice(&out[..w]);
    }
    g.iter().zip(a).map(|(d, c)| ((r + 0.5 - d.sqrt()).clamp(0.0, 1.0) * 255.0).round().max(*c as f32) as u8).collect()
}

// ------------------------------------------------------------------ canvas (labels, legends)
/// RGBA8 premultiplied sRGB image with vector and text drawing, y down.
#[derive(Clone)]
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}
pub struct Pen {
    ctx: CFRetained<CGContext>,
}
impl Canvas {
    pub fn new(w: u32, h: u32, bg: [f32; 4]) -> Canvas {
        let p = [bg[0] * bg[3], bg[1] * bg[3], bg[2] * bg[3], bg[3]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        Canvas { w: w.max(1), h: h.max(1), px: p.repeat((w.max(1) * h.max(1)) as usize) }
    }
    /// Copy premultiplied RGBA8 rows to (x, y), clipped.
    pub fn blit(&mut self, x: i32, y: i32, w: u32, h: u32, src: &[u8]) {
        assert!(src.len() >= (w * h * 4) as usize);
        for r in 0..h as i32 {
            let dy = y + r;
            if dy < 0 || dy >= self.h as i32 {
                continue;
            }
            let (a, b) = (x.max(0), (x + w as i32).min(self.w as i32));
            if b <= a {
                continue;
            }
            let (d, s, n) =
                ((dy as usize * self.w as usize + a as usize) * 4, (r as usize * w as usize + (a - x) as usize) * 4, (b - a) as usize * 4);
            self.px[d..d + n].copy_from_slice(&src[s..s + n]);
        }
    }
    pub fn draw(&mut self, f: impl FnOnce(&Pen)) {
        let (w, h) = (self.w as usize, self.h as usize);
        let Some(ctx) = rgba_context(&mut self.px, w, h) else { return };
        let c = Some(&*ctx);
        CGContext::translate_ctm(c, 0.0, h as f64);
        CGContext::scale_ctm(c, 1.0, -1.0);
        CGContext::set_should_antialias(c, true);
        // plain coverage: no stem darkening, so labels look the same on every background
        CGContext::set_allows_font_smoothing(c, false);
        CGContext::set_should_smooth_fonts(c, false);
        let p = Pen { ctx };
        f(&p);
        CGContext::flush(Some(&p.ctx));
    }
    /// Straight-alpha sRGB image.
    pub fn image(&self) -> pn_media::Image {
        let px = self.px.as_chunks::<4>().0.iter().map(|p| {
            let a = p[3] as f32 / 255.0;
            let c = |i: usize| if p[3] == 0 { 0.0 } else { (p[i] as f32 / 255.0 / a).min(1.0) };
            [c(0), c(1), c(2), a]
        });
        pn_media::Image { w: self.w, h: self.h, px: px.collect(), color_space: "srgb".into() }
    }
}
impl Pen {
    fn color(&self, c: [f32; 4]) {
        let x = Some(&*self.ctx);
        let [r, g, b, a] = c.map(|v| v as f64);
        CGContext::set_rgb_fill_color(x, r, g, b, a);
        CGContext::set_rgb_stroke_color(x, r, g, b, a);
    }
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) {
        self.color(c);
        CGContext::fill_rect(
            Some(&self.ctx),
            CGRect { origin: CGPoint { x: x as f64, y: y as f64 }, size: CGSize { width: w as f64, height: h as f64 } },
        );
    }
    pub fn line(&self, a: [f32; 2], b: [f32; 2], width: f32, c: [f32; 4]) {
        self.poly(&[a, b], false, width, c)
    }
    /// Stroke a polyline; `width` ≤ 0 fills the polygon.
    pub fn poly(&self, pts: &[[f32; 2]], closed: bool, width: f32, c: [f32; 4]) {
        self.poly_dashed(pts, closed, width, None, c)
    }
    pub fn poly_dashed(&self, pts: &[[f32; 2]], closed: bool, width: f32, dash: Option<[f32; 2]>, c: [f32; 4]) {
        if pts.len() < 2 {
            return;
        }
        self.color(c);
        let x = Some(&*self.ctx);
        CGContext::begin_path(x);
        for (i, p) in pts.iter().enumerate() {
            if i == 0 {
                CGContext::move_to_point(x, p[0] as f64, p[1] as f64)
            } else {
                CGContext::add_line_to_point(x, p[0] as f64, p[1] as f64)
            }
        }
        if closed {
            CGContext::close_path(x);
        }
        if width > 0.0 {
            CGContext::set_line_width(x, width as f64);
            CGContext::set_line_join(x, CGLineJoin::Round);
            let d = dash.unwrap_or_default().map(|v| v as f64);
            // SAFETY: the dash array holds the stated number of elements.
            unsafe { CGContext::set_line_dash(x, 0.0, d.as_ptr(), if dash.is_some() { 2 } else { 0 }) };
            CGContext::stroke_path(x);
        } else {
            CGContext::fill_path(x);
        }
    }
    pub fn ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, width: f32, c: [f32; 4]) {
        self.color(c);
        let r = CGRect {
            origin: CGPoint { x: (cx - rx) as f64, y: (cy - ry) as f64 },
            size: CGSize { width: 2.0 * rx as f64, height: 2.0 * ry as f64 },
        };
        let x = Some(&*self.ctx);
        if width > 0.0 {
            CGContext::set_line_width(x, width as f64);
            CGContext::stroke_ellipse_in_rect(x, r);
        } else {
            CGContext::fill_ellipse_in_rect(x, r);
        }
    }
    /// Draws one line of text with its baseline at y; `align` 0 = left, 0.5 = centre, 1 = right of x. Returns the width.
    pub fn text(&self, s: &str, x: f32, y: f32, face: &Face, c: [f32; 4], align: f32) -> f32 {
        let raw = Typeset::new(s, face, &[], "", true);
        let line = raw.line(0..raw.len16);
        self.color(c);
        let k = Some(&*self.ctx);
        let ox = x - line.width * align;
        for r in &line.runs {
            let g: Vec<u16> = r.glyphs.iter().map(|g| g.gid).collect();
            let p: Vec<CGPoint> = r.glyphs.iter().map(|g| CGPoint { x: g.x as f64, y: g.y as f64 }).collect();
            CGContext::save_g_state(k);
            CGContext::translate_ctm(k, ox as f64, y as f64);
            CGContext::scale_ctm(k, 1.0, -1.0);
            CGContext::set_text_matrix(k, CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 });
            // SAFETY: glyph and position buffers have equal, non-zero length; the context is valid.
            unsafe {
                r.face.0.draw_glyphs(
                    NonNull::new_unchecked(g.as_ptr() as *mut u16),
                    NonNull::new_unchecked(p.as_ptr() as *mut CGPoint),
                    g.len(),
                    &self.ctx,
                )
            };
            CGContext::restore_g_state(k);
        }
        line.width
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_fonts() {
        let name = |n: &str, w, i| Face::resolve(n, w, i, 20.0).0.name();
        assert!(name("", 600, false).contains("SFNS"));
        assert_eq!(name("Helvetica Neue", 700, true), "HelveticaNeue-BoldItalic");
        assert_eq!(name("HelveticaNeue-Light", 700, false), "HelveticaNeue-Light");
        assert_eq!(name("Menlo", 400, false), "Menlo-Regular");
        let (f, found) = Face::resolve("No Such Font", 400, false, 20.0);
        assert!(f.name().contains("SFNS") && !found);
        let f = Face::ui(400, 40.0);
        assert!(f.fallback("中", "zh-Hans").name().contains("PingFang"));
        assert!((css_weight(ct_weight(450.0)) - 450.0).abs() < 1e-6);
    }
    #[test]
    fn catalogue() {
        let f = families();
        assert_eq!(f[0].name, "SF Pro");
        let m = f.iter().find(|f| f.name == "Menlo").unwrap();
        assert!(m.mono && !m.cjk && m.weights().contains(&700));
        let s = f.iter().find(|f| f.name == "Songti SC").unwrap();
        assert!(s.cjk && s.faces.len() >= 3);
    }
    #[test]
    fn dilation_is_euclidean() {
        let (w, h) = (41, 41);
        let mut a = vec![0u8; w * h];
        a[20 * w + 20] = 255;
        let d = dilate(&a, w, h, 8.0);
        for y in 0..h {
            for x in 0..w {
                let r = ((x as f32 - 20.0).powi(2) + (y as f32 - 20.0).powi(2)).sqrt();
                let want = ((8.5 - r).clamp(0.0, 1.0) * 255.0).round();
                assert!((d[y * w + x] as f32 - want).abs() <= 1.0, "{x} {y} {} {want}", d[y * w + x]);
            }
        }
    }
    #[test]
    fn raster_covers_outline() {
        let f = Face::resolve("Helvetica Neue", 400, false, 50.0).0;
        let t = Typeset::new("H", &f, &[], "", true).line(0..1);
        let g = t.runs[0].glyphs[0].gid;
        let st = GlyphStyle { strokes: [3.0, 5.0, 0.0], ..GlyphStyle::plain(2.0) };
        let m = raster_glyph(&f, g, &st).unwrap();
        let ink = f.ink(&[g])[0];
        // total coverage of the stroke-grown mask exceeds the fill, and ink height matches the outline
        let rows: Vec<usize> =
            (0..m.h as usize).filter(|y| m.fill[y * m.w as usize..(y + 1) * m.w as usize].iter().any(|v| *v > 127)).collect();
        assert!((rows.len() as f32 - (ink[3] - ink[1]) * 2.0).abs() <= 2.0);
        assert_eq!(m.outer.len(), 2);
        for (o, f) in [(&m.outer[0], &m.fill), (&m.outer[1], &m.outer[0])] {
            assert!(o.iter().map(|v| *v as u64).sum::<u64>() > f.iter().map(|v| *v as u64).sum::<u64>());
            assert!(o.iter().zip(f).all(|(o, f)| *o >= f.saturating_sub(1)));
        }
        // lying on its side: the same ink, turned clockwise
        let t = raster_glyph(&f, g, &GlyphStyle { turn: true, ..GlyphStyle::plain(2.0) }).unwrap();
        let p = raster_glyph(&f, g, &GlyphStyle::plain(2.0)).unwrap();
        assert_eq!((t.w, t.h), (p.h, p.w));
        assert!(t.top >= 0 || t.top + t.h as i32 > t.h as i32 / 2, "it hangs below its origin: {}", t.top);
    }
}
