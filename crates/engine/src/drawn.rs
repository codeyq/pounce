//! What is drawn on markers, as a picture of any size: lines with round ends and joins, their edges a pixel wide, in front of nothing.
use pn_base::*;
use pn_model::Drawing;

/// Straight RGBA, 8 bits, row by row from the top.
pub struct Raster {
    pub w: u32,
    pub h: u32,
    pub px: Vec<[u8; 4]>,
}
/// Every shape over the ones before it.
pub fn raster(shapes: &[Drawing], w: u32, h: u32) -> Raster {
    let mut out: Vec<[f32; 4]> = vec![[0.0; 4]; (w * h) as usize];
    let mut cover: Vec<f32> = vec![0.0; (w * h) as usize];
    for s in shapes {
        let r = (s.stroke(h as f32) * 0.5).max(0.5);
        let (mut x0, mut y0, mut x1, mut y1) = (w as i64, h as i64, -1i64, -1i64);
        for l in s.lines(w as f32, h as f32) {
            for seg in l.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                let reach = r + 1.0;
                let lo = |p: f32, q: f32| (p.min(q) - reach).floor().max(0.0) as i64;
                let hi = |p: f32, q: f32, n: u32| ((p.max(q) + reach).ceil() as i64).min(n as i64 - 1);
                let (sx, sy, ex, ey) = (lo(a[0], b[0]), lo(a[1], b[1]), hi(a[0], b[0], w), hi(a[1], b[1], h));
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx * dx + dy * dy;
                for y in sy..=ey {
                    for x in sx..=ex {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let k = if len > 0.0 { (((px - a[0]) * dx + (py - a[1]) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
                        let d = (px - a[0] - k * dx).hypot(py - a[1] - k * dy);
                        let c = (r + 0.5 - d).clamp(0.0, 1.0);
                        let at = &mut cover[(y * w as i64 + x) as usize];
                        // (joints are no darker than the line)
                        *at = at.max(c);
                    }
                }
                (x0, y0, x1, y1) = (x0.min(sx), y0.min(sy), x1.max(ex), y1.max(ey));
            }
        }
        let rgb = s.rgb();
        for y in y0..=y1 {
            for x in x0..=x1 {
                let i = (y * w as i64 + x) as usize;
                let c = std::mem::take(&mut cover[i]);
                if c > 0.0 {
                    let o = &mut out[i];
                    let a = c + o[3] * (1.0 - c);
                    for k in 0..3 {
                        o[k] = (rgb[k] * c + o[k] * o[3] * (1.0 - c)) / a
                    }
                    o[3] = a
                }
            }
        }
    }
    Raster { w, h, px: out.into_iter().map(|p| p.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8)).collect() }
}
/// The picture as a file of the scratch folder, named by what is in it.
pub fn file(shapes: &[Drawing], w: u32, h: u32) -> Result<std::path::PathBuf> {
    // (1: how it is drawn)
    let key = hash64(format!("1 {w}x{h} {}", serde_json::to_string(shapes)?).as_bytes(), 0x5ca1e);
    let dir = std::env::temp_dir().join("pounce-drawn");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{key:016x}.png"));
    if !path.exists() {
        let r = raster(shapes, w, h);
        let image = pn_media::Image { w, h, px: r.px.iter().map(|p| p.map(|x| x as f32 / 255.0)).collect(), color_space: "srgb".into() };
        let tmp = dir.join(format!("{key:016x}-{}.tmp", std::process::id()));
        std::fs::write(&tmp, pn_media::encode_image(&image, pn_media::ImageFormat::Png8, 1.0)?)?;
        std::fs::rename(&tmp, &path)?;
    }
    Ok(path)
}
