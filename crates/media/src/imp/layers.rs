//! Layers of Photoshop documents, and of TIFF files with such layers, as pictures on the whole canvas.
use super::image::{Depth, Facts, Picture};
use crate::*;
use pn_image::psd::Psd;
use std::ffi::c_void;

#[link(name = "compression")]
unsafe extern "C" {
    fn compression_decode_buffer(dst: *mut u8, dst_size: usize, src: *const u8, src_size: usize, scratch: *mut c_void, algorithm: i32) -> usize;
}
const COMPRESSION_ZLIB: i32 = 0x205;
/// A zlib stream of exactly `n` bytes.
pub(super) fn inflate(d: &[u8], n: usize) -> Option<Vec<u8>> {
    let body = d.get(2..)?;
    // one byte more than there may be
    let mut v = vec![0u8; n.checked_add(1)?];
    // SAFETY: both buffers are valid for the given lengths; a null scratch buffer is allowed.
    let got = unsafe { compression_decode_buffer(v.as_mut_ptr(), v.len(), body.as_ptr(), body.len(), std::ptr::null_mut(), COMPRESSION_ZLIB) };
    v.truncate(got);
    (got == n).then_some(v)
}
pub fn is_layered(p: &Path) -> bool {
    match file_ext(&p.to_string_lossy()).as_str() {
        "psd" | "psb" => true,
        "tif" | "tiff" => layered_tiff(p),
        _ => false,
    }
}
/// The tags of a TIFF file may lie anywhere in it; those of its first picture say whether it has layers.
fn layered_tiff(p: &Path) -> bool {
    use std::os::unix::fs::FileExt;
    let Ok((f, _)) = pn_base::bounded::open(p) else { return false };
    let mut h = [0u8; 8];
    if f.read_exact_at(&mut h, 0).is_err() {
        return false;
    }
    let (at, le) = match &h[..4] {
        [b'I', b'I', 42, 0] => (u32::from_le_bytes([h[4], h[5], h[6], h[7]]), true),
        [b'M', b'M', 0, 42] => (u32::from_be_bytes([h[4], h[5], h[6], h[7]]), false),
        _ => return false,
    };
    let mut n = [0u8; 2];
    if f.read_exact_at(&mut n, at as u64).is_err() {
        return false;
    }
    let n = if le { u16::from_le_bytes(n) } else { u16::from_be_bytes(n) }.min(512) as usize;
    let mut tags = vec![0u8; n * 12];
    f.read_exact_at(&mut tags, at as u64 + 2).is_ok() && tags.chunks_exact(12).any(|t| if le { u16::from_le_bytes([t[0], t[1]]) } else { u16::from_be_bytes([t[0], t[1]]) } == 37724)
}
fn read(path: &Path) -> Result<Vec<u8>> {
    pn_base::bounded::read(path, pn_base::bounded::PICTURE).map_err(|e| anyhow!(MediaError::new(Fault::Unreadable, format!("{}: {e}", path.display()))))
}
fn parse<'a>(path: &Path, d: &'a [u8]) -> Result<Psd<'a>> {
    let open = if pn_image::psd::is_psd(d) { Psd::open(d) } else { Psd::open_tiff(d) };
    open.map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("{}: {e}", path.display()))))
}
/// The flattened picture, as it was painted (straight alpha), in the space of the document (true: in sRGB, its grey turned by its profile); None: the system
/// has to read it.
pub fn flat(path: &Path) -> Result<Option<(pn_image::psd::Pixels, Depth, bool)>> {
    let d = read(path)?;
    // a document whose layers cannot be read still has its flattened picture
    let Ok(p) = parse(path, &d) else { return Ok(None) };
    let depth = match p.depth {
        8 => Depth::U8,
        16 => Depth::U16,
        _ => Depth::Float,
    };
    // saved without its flattened picture (what is there is white, or a placeholder): drawn from its layers
    let srgb = p.grey_as_srgb();
    if !p.merged && !p.layers.is_empty() && matches!(p.mode, 1 | 3 | 8) {
        return Ok(p.compose(&inflate).ok().map(|(f, _)| (f, depth, srgb)));
    }
    Ok(p.flat().ok().flatten().map(|f| (f, depth, srgb)))
}
/// Layers that are drawn, by their place in the document.
fn painted(p: &Psd) -> Vec<usize> {
    p.parts()
}
/// A Photoshop document in grey that is drawn by the tone curve of its profile: read as far as its image resources (64 MB at most).
pub fn grey_by_profile(path: &Path) -> bool {
    use std::io::Read;
    let Ok((f, len)) = pn_base::bounded::open(path) else { return false };
    let mut d = vec![];
    let mut f = f.take(len.min(64 << 20));
    // (the header, then each section as long as the one before says)
    while let Some(n) = pn_image::psd::head_len(&d).filter(|n| *n > d.len()) {
        if f.by_ref().take((n - d.len()) as u64).read_to_end(&mut d).is_err() || d.len() < n {
            return false;
        }
    }
    pn_image::psd::grey_by_profile(&d)
}
pub fn list(path: &Path) -> Result<Vec<LayerInfo>> {
    listed(path, false)
}
/// As layers of a timeline: whether a mode is mixed into the colours is known by what lies below.
pub fn kept(path: &Path) -> Result<Vec<LayerInfo>> {
    listed(path, true)
}
fn listed(path: &Path, whole: bool) -> Result<Vec<LayerInfo>> {
    if super::exr_read::is_file(path) {
        return super::exr_read::list(path);
    }
    if !is_layered(path) {
        return Ok(vec![]);
    }
    let d = read(path)?;
    let p = parse(path, &d)?;
    let kept = p.kept();
    let info = |(n, (i, s)): (usize, &(usize, pn_image::psd::Said))| -> Result<LayerInfo> {
        let l = &p.layers[*i];
        // (what it is mixed by may be in its colours, where it lies over nothing; one that cannot be drawn cannot be a layer of a timeline either)
        let s = &if whole {
            p.kept_picture(n as u16 + 1, &inflate).map_err(|e| anyhow!(MediaError::new(Fault::Decoder, format!("layer '{}' of {}: {e}", l.name, pn_base::file_name(&path.to_string_lossy())))))?.1
        } else {
            s.clone()
        };
        Ok(LayerInfo {
            name: l.name.clone(),
            groups: l.groups.clone(),
            visible: l.visible,
            opacity: s.opacity * 100.0,
            blend: s.blend.clone(),
            channels: vec![],
            compression: String::new(),
            deep: false,
            clipped: l.clipped,
            adjusted: false,
            isolated: vec![],
            kept: s.kept.clone(),
            lost: s.lost.clone(),
        })
    };
    kept.layers.iter().enumerate().map(info).collect()
}
/// Of a picture of `w` x `h` of the document, the layers as a timeline puts them over each other: where each shows in the pixels that `d` marks as beyond `far`
/// (`pn_image::psd::Psd::blame`).
pub fn blame(path: &Path, w: u32, h: u32, d: &[f32], far: f32) -> Result<(Vec<(u32, f32, u32)>, u32)> {
    let data = read(path)?;
    let p = parse(path, &data)?;
    p.blame(w, h, d, far, &inflate).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("{}: {e}", path.display()))))
}
fn layer<'a>(path: &Path, p: &'a Psd, part: u16) -> Result<&'a pn_image::psd::Layer> {
    let all = painted(p);
    let i = all.get(part as usize - 1).with_context(|| format!("{} has {} layers with pixels, not {part}", path.display(), all.len()))?;
    Ok(&p.layers[*i])
}
/// What the facts of the flattened picture do not say.
pub fn facts(path: &Path, d: &Decode, f: &mut Facts) -> Result<()> {
    f.kind = if matches!(file_ext(&path.to_string_lossy()).as_str(), "tif" | "tiff") { "TIFF" } else { "PSD" }.into();
    let data = read(path)?;
    // the flattened picture can be had without its layers
    let Ok(p) = parse(path, &data) else {
        ensure!(d.part == 0, "the layers of {} cannot be read", path.display());
        return Ok(());
    };
    f.meta.insert("layers".into(), painted(&p).len().to_string());
    if !p.merged && d.part == 0 {
        // what is not drawn of a document that is drawn from its layers
        f.meta.insert("layers.composite".into(), "drawn from its layers: it was saved without its flattened picture".into());
        if let Ok((_, said)) = p.compose(&inflate) {
            if !said.is_empty() {
                f.meta.insert("layers.left_out".into(), said.join(", "));
            }
        }
    }
    if d.part > 0 {
        let l = layer(path, &p, d.part)?;
        f.alpha = true;
        f.meta.insert("layer".into(), l.name.clone());
        f.meta.insert("layer.blend".into(), l.blend.trim().into());
        f.meta.insert("layer.opacity".into(), format!("{:.0}", l.opacity as f32 / 2.55));
        if !l.visible {
            f.meta.insert("layer.hidden".into(), "yes".into());
        }
        if !l.groups.is_empty() {
            f.meta.insert("layer.groups".into(), l.groups.join(" / "));
        }
        if p.depth == 32 && !pn_color::find_space(&f.space).is_some_and(|s| s.space.tf == pn_color::Transfer::Linear) {
            (f.space, f.reason) = ("linear-rec709".into(), "32 bits a channel are linear light".into());
        }
    }
    Ok(())
}
/// A layer on the canvas, straight alpha, its mask applied; its opacity and blend mode are for whoever composites it.
pub fn picture(path: &Path, part: u16) -> Result<Picture> {
    let d = read(path)?;
    let p = parse(path, &d)?;
    let l = layer(path, &p, part)?;
    let (w, h) = (p.width as usize, p.height as usize);
    ensure!(w <= 16384 && h <= 16384, "{w}x{h} is larger than the 16384 pixels per side the GPU supports");
    // with its masks and fill, and with what its clipping group and the adjustments in it make of it
    let (x, _) = p.kept_picture(part, &inflate).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("layer '{}' of {}: {e}", l.name, path.display()))))?;
    let px = x.px;
    let space = if p.grey_as_srgb() { "srgb".into() } else { super::image::facts_as(path, &Decode { part, ..Default::default() })?.space };
    let depth = match p.depth {
        8 => Depth::U8,
        16 => Depth::U16,
        _ => Depth::Float,
    };
    Ok(Picture::of(Image { w: p.width, h: p.height, px, color_space: space }, depth))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A document in grey with a profile is told by its beginning: also with colour mode data before its resources, and not when the file is cut short in them.
    #[test]
    fn grey_by_profile_reads_the_beginning() {
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b-mend23/media");
        std::fs::create_dir_all(&d).unwrap();
        let mut icc = vec![0u8; 128];
        icc[16..20].copy_from_slice(b"GRAY");
        icc.extend(1u32.to_be_bytes());
        icc.extend(b"kTRC");
        icc.extend(144u32.to_be_bytes());
        icc.extend(14u32.to_be_bytes());
        icc.extend(b"curv\0\0\0\0\0\0\0\x01\x02\x33");
        for (n, data, cut, want) in [("a", 0, 0, true), ("b", 768, 0, true), ("c", 768, 9, false)] {
            let f = d.join(format!("{n}.psd"));
            let mut b = pn_image::psd::make::head(1, 8, data, Some(&icc));
            b.truncate(b.len() - cut);
            // (what lies behind the resources is not read)
            b.extend(vec![7u8; if cut == 0 { 1 << 16 } else { 0 }]);
            std::fs::write(&f, &b).unwrap();
            assert_eq!(grey_by_profile(&f), want, "{n}");
        }
        assert!(!grey_by_profile(&d.join("none.psd")) && !grey_by_profile(&d));
    }
    /// Documents of others (tests of psd-tools, MIT; target/scratch/j14/psd/data, not in the repository): drawn from their layers against their flattened
    /// pictures; and the layers as a timeline puts them over each other, against the same.
    #[test]
    #[ignore]
    fn documents_of_others() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/j14/psd/data");
        let Ok(list) = std::fs::read_dir(&dir) else { return };
        let mut names: Vec<_> = list.flatten().map(|e| e.path()).collect();
        names.sort();
        let only = std::env::var("PSD_ONLY").unwrap_or_default();
        let lab = |c: [f32; 4]| {
            let l = [0, 1, 2].map(|k| { let v = (c[k] * c[3] + 0.0 * (1.0 - c[3])).clamp(0.0, 1.0) as f64; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
            let x = (0.4124564 * l[0] + 0.3575761 * l[1] + 0.1804375 * l[2]) / 0.95047;
            let y = 0.2126729 * l[0] + 0.7151522 * l[1] + 0.0721750 * l[2];
            let z = (0.0193339 * l[0] + 0.1191920 * l[1] + 0.9503041 * l[2]) / 1.08883;
            let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
            [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
        };
        let de = |a: [f32; 4], b: [f32; 4]| { let (p, q) = (lab(a), lab(b)); ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt() };
        for p in names {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if !only.is_empty() && !name.contains(&only) {
                continue;
            }
            let Ok(d) = std::fs::read(&p) else { continue };
            let Ok(doc) = parse(&p, &d) else { continue };
            if !matches!(doc.mode, 1 | 3) || doc.width * doc.height > 4_000_000 {
                continue;
            }
            let flat = doc.flat().ok().flatten();
            let mine = doc.compose(&inflate);
            // the layers one over the other, normal or by their mode, as a timeline does it over nothing
            let mut split = vec![[0f32; 4]; (doc.width * doc.height) as usize];
            let kept = doc.kept();
            for n in 0..kept.layers.len() {
                let Ok((x, s)) = doc.kept_picture(n as u16 + 1, &inflate) else { continue };
                if !doc.layers[kept.layers[n].0].visible {
                    continue;
                }
                for (b, c) in split.iter_mut().zip(&x.px) {
                    let a = c[3] * s.opacity;
                    if a <= 0.0 {
                        continue;
                    }
                    let m = pn_image::psd::kept::blend(&s.blend, [b[0], b[1], b[2]], [c[0], c[1], c[2]]);
                    // (a timeline has black below)
                    let m = if s.blend == "norm" { [c[0], c[1], c[2]] } else { m };
                    for k in 0..3 {
                        b[k] = b[k] * (1.0 - a) + m[k] * a
                    }
                    b[3] = 1.0
                }
            }
            let flat = if doc.merged { flat } else { mine.as_ref().ok().map(|m| m.0.clone()) };
            let Some(flat) = flat else { println!("{name}: no flattened picture: {:?}", mine.as_ref().map(|m| m.1.clone()).map_err(|e| e.to_string())); continue };
            // (a flattened picture of one colour, or without any alpha where it has one, is a placeholder of somebody)
            if doc.merged && (flat.px.iter().all(|p| *p == flat.px[0]) || flat.px.iter().all(|p| p[3] == 0.0)) {
                println!("{name}: a placeholder");
                continue;
            }
            let stat = |v: &[[f32; 4]]| {
                let d: Vec<f64> = v.iter().zip(&flat.px).map(|(a, b)| de(*a, *b)).collect();
                (d.iter().sum::<f64>() / d.len().max(1) as f64, d.iter().fold(0.0f64, |a, b| a.max(*b)), d.iter().filter(|x| **x > 1.0).count() as f64 / d.len().max(1) as f64)
            };
            let over_black: Vec<[f32; 4]> = flat.px.iter().map(|c| [c[0], c[1], c[2], c[3]]).collect();
            let _ = over_black;
            match &mine {
                Ok((m, said)) => {
                    if std::env::var("PSD_PX").is_ok() {
                        for k in [0usize, m.px.len() / 3, m.px.len() / 2, m.px.len() - 1] {
                            println!("  {k}: mine {:?} flat {:?} split {:?}", m.px[k], flat.px[k], split[k]);
                        }
                        for (i, l) in doc.layers.iter().enumerate() {
                            println!("  layer {i} '{}' {} op {} fill {} vis {} clip {} rect {},{} {}x{} within {:?} adj {:?} content {:?} vec {}", l.name, l.blend, l.opacity, l.more.fill, l.visible, l.clipped, l.left, l.top, l.width, l.height, l.within, l.more.adjust.as_ref().map(|a| String::from_utf8_lossy(&a.0).to_string()), l.more.content.is_some(), l.more.vector.is_some());
                        }
                        for g in &doc.groups { println!("  group '{}' {} op {} vis {}", g.name, g.blend, g.opacity, g.visible) }
                    }
                    let a = stat(&m.px);
                    let b = stat(&split);
                    println!("{name}: drawn {:.2} mean {:.1} most {:.1}% | split {:.2} mean {:.1} most {:.1}% | {}", a.0, a.1, a.2 * 100.0, b.0, b.1, b.2 * 100.0, said.join(", "))
                }
                Err(e) => println!("{name}: {e}"),
            }
        }
    }
}
