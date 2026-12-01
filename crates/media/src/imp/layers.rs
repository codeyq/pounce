//! Layers of Photoshop documents as pictures on the whole canvas.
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
    matches!(file_ext(&p.to_string_lossy()).as_str(), "psd" | "psb")
}
fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| anyhow!(MediaError::new(Fault::Unreadable, format!("{}: {e}", path.display()))))
}
fn parse<'a>(path: &Path, d: &'a [u8]) -> Result<Psd<'a>> {
    Psd::open(d).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("{}: {e}", path.display()))))
}
/// The flattened picture, as it was painted (straight alpha), in the space of the document; None: the system has to read it.
pub fn flat(path: &Path) -> Result<Option<(pn_image::psd::Pixels, Depth)>> {
    let d = read(path)?;
    // a document whose layers cannot be read still has its flattened picture
    let Ok(p) = parse(path, &d) else { return Ok(None) };
    let depth = match p.depth {
        8 => Depth::U8,
        16 => Depth::U16,
        _ => Depth::Float,
    };
    Ok(p.flat().ok().flatten().map(|f| (f, depth)))
}
/// Layers with pixels, by their place in the document.
fn painted(p: &Psd) -> Vec<usize> {
    (0..p.layers.len()).filter(|i| p.layers[*i].width > 0 && p.layers[*i].height > 0 && !p.layers[*i].adjustment).collect()
}
pub fn list(path: &Path) -> Result<Vec<LayerInfo>> {
    if super::exr_read::is_file(path) {
        return super::exr_read::list(path);
    }
    if !is_layered(path) {
        return Ok(vec![]);
    }
    let d = read(path)?;
    let p = parse(path, &d)?;
    let info = |i: usize| {
        let l = &p.layers[i];
        LayerInfo { name: l.name.clone(), groups: l.groups.clone(), visible: l.visible, opacity: l.opacity as f32 / 2.55, blend: l.blend.clone(), channels: vec![], compression: String::new(), deep: false }
    };
    Ok(painted(&p).into_iter().map(info).collect())
}
fn layer<'a>(path: &Path, p: &'a Psd, part: u16) -> Result<&'a pn_image::psd::Layer> {
    let all = painted(p);
    let i = all.get(part as usize - 1).with_context(|| format!("{} has {} layers with pixels, not {part}", path.display(), all.len()))?;
    Ok(&p.layers[*i])
}
/// What the facts of the flattened picture do not say.
pub fn facts(path: &Path, d: &Decode, f: &mut Facts) -> Result<()> {
    f.kind = "PSD".into();
    let data = read(path)?;
    // the flattened picture can be had without its layers
    let Ok(p) = parse(path, &data) else {
        ensure!(d.part == 0, "the layers of {} cannot be read", path.display());
        return Ok(());
    };
    f.meta.insert("layers".into(), painted(&p).len().to_string());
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
    let x = p.pixels(l, &inflate).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("layer '{}' of {}: {e}", l.name, path.display()))))?;
    let mut px = vec![[0f32; 4]; w * h];
    for (y, row) in x.px.chunks_exact((x.width as usize).max(1)).enumerate() {
        let cy = l.top as i64 + y as i64;
        if !(0..h as i64).contains(&cy) {
            continue;
        }
        let from = (-(l.left as i64)).clamp(0, row.len() as i64) as usize;
        let to = (w as i64 - l.left as i64).clamp(from as i64, row.len() as i64) as usize;
        if from < to {
            let at = cy as usize * w + (l.left as i64 + from as i64) as usize;
            px[at..at + (to - from)].copy_from_slice(&row[from..to]);
        }
    }
    let space = super::image::facts_as(path, &Decode { part, ..Default::default() })?.space;
    let depth = match p.depth {
        8 => Depth::U8,
        16 => Depth::U16,
        _ => Depth::Float,
    };
    Ok(Picture::of(Image { w: p.width, h: p.height, px, color_space: space }, depth))
}
