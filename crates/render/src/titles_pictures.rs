//! Pictures between the letters of a title (`TextRun::image`): as high as the letters of their place, as wide as they are then. They are cells of the text like
//! emoji, so that strokes, shadows, animations and encodings treat them so.
use crate::text_ffi::{GlyphStyle, Mask};
use crate::*;
use pn_color::{Gamut, Transfer};

/// Bottom and top of a picture over the baseline, in ems.
pub(super) const FOOT: f32 = -0.12;
pub(super) const HEAD: f32 = 0.88;
/// Larger pictures are kept smaller: no title is drawn that large.
const MOST: u32 = 2048;

/// Straight linear light of sRGB, premultiplied.
pub(crate) struct Picture {
    w: u32,
    h: u32,
    px: Vec<[f32; 4]>,
    /// Its file is not there, or holds no picture: a frame stands for it.
    pub lost: bool,
}
impl Picture {
    /// Width for a height of 1.
    pub fn aspect(&self) -> f32 {
        (self.w as f32 / self.h.max(1) as f32).clamp(0.02, 50.0)
    }
    fn read(path: &str) -> Option<Picture> {
        let i = pn_media::load_image(std::path::Path::new(path)).ok().filter(|i| i.w > 0 && i.h > 0)?;
        let cs = space(if i.color_space.is_empty() { "srgb" } else { &i.color_space });
        let m = cs.gamut.to(Gamut::Rec709);
        let light = |p: &[f32; 4]| -> [f32; 4] {
            let l = m.apply([0, 1, 2].map(|k| cs.tf.decode(p[k] as f64)));
            let a = p[3].clamp(0.0, 1.0);
            [l[0].clamp(0.0, 1.0) as f32 * a, l[1].clamp(0.0, 1.0) as f32 * a, l[2].clamp(0.0, 1.0) as f32 * a, a]
        };
        let p = Picture { w: i.w, h: i.h, px: i.px.iter().map(light).collect(), lost: false };
        let k = (i.w.max(i.h) as f32 / MOST as f32).max(1.0);
        if k > 1.0 {
            let (w, h) = (((i.w as f32 / k).round() as u32).max(1), ((i.h as f32 / k).round() as u32).max(1));
            return Some(Picture { w, h, px: p.resized(w, h), lost: false });
        }
        Some(p)
    }
    fn lost() -> Picture {
        const N: i32 = 32;
        let px = (0..N * N).map(|i| {
            let (x, y) = (i % N, i / N);
            let on = x < 2 || y < 2 || x >= N - 2 || y >= N - 2 || (x - y).abs() < 2 || (x + y - N + 1).abs() < 2;
            if on { [0.3, 0.3, 0.3, 1.0] } else { [0.0; 4] }
        });
        Picture { w: N as u32, h: N as u32, px: px.collect(), lost: true }
    }
    /// The mean of what every pixel of the other size covers, or between pixels where it is larger.
    fn resized(&self, w: u32, h: u32) -> Vec<[f32; 4]> {
        // rows and columns by themselves: shares of the source pixels of every target pixel
        let shares = |n: u32, m: u32| -> Vec<Vec<(usize, f32)>> {
            let k = n as f64 / m as f64;
            (0..m)
                .map(|i| {
                    let (mid, r) = ((i as f64 + 0.5) * k, 0.5 * k.max(1.0));
                    if k < 1.0 {
                        let x = mid - 0.5;
                        let (a, f) = (x.floor(), x - x.floor());
                        let at = |v: f64| v.clamp(0.0, n as f64 - 1.0) as usize;
                        return vec![(at(a), (1.0 - f) as f32), (at(a + 1.0), f as f32)];
                    }
                    let (a, b) = (mid - r, mid + r);
                    let mut v: Vec<(usize, f32)> = (a.floor().max(0.0) as usize..(b.ceil() as usize).min(n as usize)).map(|j| (j, ((b.min(j as f64 + 1.0) - a.max(j as f64)).max(0.0) / (b - a)) as f32)).collect();
                    v.retain(|x| x.1 > 0.0);
                    v
                })
                .collect()
        };
        let (sx, sy) = (shares(self.w, w), shares(self.h, h));
        let sum = |v: &mut dyn Iterator<Item = ([f32; 4], f32)>| v.fold([0f32; 4], |a, (p, k)| std::array::from_fn(|c| a[c] + p[c] * k));
        let rows: Vec<[f32; 4]> = (0..self.h as usize).flat_map(|y| sx.iter().map(move |s| (y, s)).collect::<Vec<_>>()).map(|(y, s)| sum(&mut s.iter().map(|(x, k)| (self.px[y * self.w as usize + x], *k)))).collect();
        sy.iter().flat_map(|s| (0..w as usize).map(move |x| (s, x))).map(|(s, x)| sum(&mut s.iter().map(|(y, k)| (rows[y * w as usize + x], *k)))).collect()
    }
    /// The mask of the picture, `em` points high: what `raster_glyph` makes of an emoji.
    pub fn mask(&self, em: f32, st: &GlyphStyle) -> Option<Mask> {
        let s = st.scale;
        let (w, h) = (em * self.aspect() * s, em * s);
        let (fx, fy) = (st.phase[0], -st.phase[1]);
        let far = st.strokes[..st.stroked()].iter().copied().fold(0.0, f32::max);
        let grow = far * s + st.pad as f32 + 1.0;
        // box in texels, y up
        let (bx, by) = (fx, FOOT * em * s + fy);
        let (x0, x1) = ((bx - grow).floor(), (bx + w + grow).ceil());
        let (y0, y1) = ((by - grow).floor(), (by + h + grow).ceil());
        let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
        if w < 0.5 || h < 0.5 || cw > 8192 || ch > 8192 {
            return None;
        }
        // whole texels for the picture itself, so that its edges are as sharp as they can be
        let (pw, ph) = ((w.round() as u32).max(1), (h.round() as u32).max(1));
        let small = self.resized(pw, ph);
        let (ox, oy) = ((bx - x0).round() as usize, (y1 - by - h).round() as usize);
        let mut rgba = vec![0u8; cw * ch * 4];
        for y in 0..ph as usize {
            for x in 0..pw as usize {
                if ox + x >= cw || oy + y >= ch {
                    continue;
                }
                let p = small[y * pw as usize + x];
                let a = p[3].clamp(0.0, 1.0);
                let at = ((oy + y) * cw + ox + x) * 4;
                for c in 0..3 {
                    let code = if a > 1e-4 { Transfer::Srgb.encode((p[c] / a).clamp(0.0, 1.0) as f64) as f32 * a } else { 0.0 };
                    rgba[at + c] = (code * 255.0).round() as u8
                }
                rgba[at + 3] = (a * 255.0).round() as u8
            }
        }
        let fill: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        let outer = st.strokes[..st.stroked()].iter().map(|r| crate::text_ffi::dilate(&fill, cw, ch, r * st.scale)).collect();
        Some(Mask { w: cw as u32, h: ch as u32, left: x0 as i32, top: -y1 as i32, fill, outer, rgba })
    }
}
/// Names the file as it lies there now; for a render, as it was when it was first asked for.
pub(super) fn stamp(path: &str) -> u64 {
    if crate::held::now().is_some() { held(path).0 } else { stamp_now(path) }
}
fn stamp_now(path: &str) -> u64 {
    let m = std::fs::metadata(path).ok();
    let t = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
    hash64(&[t.to_le_bytes(), m.map_or(0, |m| m.len()).to_le_bytes()].concat(), hash64(path.as_bytes(), 11))
}
/// The picture of a file; one that is not there is a frame.
pub(super) fn get(path: &str) -> Arc<Picture> {
    held(path).1
}
/// The name and the picture, and for a render the same ones whenever it asks.
fn held(path: &str) -> (u64, Arc<Picture>) {
    let Some(h) = crate::held::now() else { return now(path) };
    if let Some(x) = h.pictures.lock().get(path) {
        return x.clone();
    }
    let x = now(path);
    h.name(std::path::Path::new(path));
    h.pictures.lock().entry(path.into()).or_insert(x).clone()
}
fn now(path: &str) -> (u64, Arc<Picture>) {
    static KEPT: OnceLock<Mutex<Vec<(u64, Arc<Picture>)>>> = OnceLock::new();
    const MANY: usize = 32;
    let key = stamp_now(path);
    let kept = KEPT.get_or_init(Default::default);
    if let Some(p) = kept.lock().iter().find(|k| k.0 == key) {
        return (key, p.1.clone());
    }
    let p = Arc::new(Picture::read(path).unwrap_or_else(|| {
        logw!("titles", "no picture can be read from {path}");
        Picture::lost()
    }));
    // (one that is being written is not kept as what it is not)
    if stamp_now(path) != key {
        return (key, p);
    }
    let mut k = kept.lock();
    if k.len() >= MANY {
        k.remove(0);
    }
    k.push((key, p.clone()));
    (key, p)
}
/// Pictures that a title has, held from here on by a render: their names say what it draws.
pub(crate) fn hold<'a>(paths: impl Iterator<Item = &'a std::path::PathBuf>) {
    let Some(h) = crate::held::now() else { return };
    for p in paths.filter_map(|p| p.to_str()).filter(|p| !h.pictures.lock().contains_key(*p)) {
        held(p);
    }
}
/// Width for a height of 1 of the picture in a file; None: there is none.
pub fn aspect_of(path: &str) -> Option<f32> {
    let p = get(path);
    (!p.lost).then(|| p.aspect())
}
