//! Parts of people in photos, to look at: `faces OUT PHOTO...` writes the head in each photo with every part in red.
#[path = "../tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
use common::Reel;
use pn_color::space;
use pn_vision::frames::*;
use pn_vision::mask::*;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    std::fs::create_dir_all(&a[0]).unwrap();
    let only = std::env::var("ONLY").unwrap_or_default();
    for f in &a[1..] {
        let img = pn_media::preview(std::path::Path::new(f), PHOTO).unwrap();
        let rgb: Vec<[u8; 3]> = img.px.iter().map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        let (w, h) = (img.w, img.h);
        let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().to_string();
        let p = Picture::from_rgb(w, h, rgb.as_flattened());
        // around the largest face, or all of it
        let face = pn_vision::apple::faces(&p, false, false).unwrap().into_iter().map(|f| f.bounds).max_by(|a, b| a.h.total_cmp(&b.h));
        let px = rgb.clone();
        let src = Reel::bgra(w, h, 1, move |_, x, y| px[y * w as usize + x]).shared();
        for (of, n, wide) in [(Subject::FaceSkin, "face", false), (Subject::Skin, "skin", true), (Subject::Hair, "hair", false), (Subject::Clothes, "clothes", true), (Subject::Lips, "lips", false), (Subject::Teeth, "teeth", false), (Subject::Brows, "brows", false), (Subject::Eyes, "eyes", false)] {
            if !only.is_empty() && !only.split(',').any(|o| o == n) {
                continue;
            }
            let t = std::time::Instant::now();
            let o = SegmentOptions { subject: of, size: PHOTO, ..Default::default() };
            let m = segment(&src, 7, 0, 0, 0, View::Display(space("srgb")), &o, &Ctl::NONE).unwrap();
            let ms: Vec<Mask> = m.iter().filter_map(|t| t.get(0)).collect();
            println!("{name} {n}: {} masks, {} ms", ms.len(), t.elapsed().as_millis());
            let area = face.filter(|_| !wide).map_or([0.0, 0.0, 1.0, 1.0], |b| [(b.x - b.w * 0.45).max(0.0), (b.y - b.h * 0.8).max(0.0), (b.x + b.w * 1.45).min(1.0), (b.y + b.h * 1.5).min(1.0)]);
            let (aw, ah) = ((area[2] - area[0]) * w as f32, (area[3] - area[1]) * h as f32);
            let k = (900.0 / aw.max(ah)).min(1.0);
            let (ow, oh) = ((aw * k) as usize, (ah * k) as usize);
            let out: Vec<u8> = (0..ow * oh)
                .flat_map(|i| {
                    let q = [area[0] + (area[2] - area[0]) * ((i % ow) as f32 + 0.5) / ow as f32, area[1] + (area[3] - area[1]) * ((i / ow) as f32 + 0.5) / oh as f32];
                    let c = rgb[(q[1] * h as f32) as usize * w as usize + (q[0] * w as f32) as usize];
                    let a = ms.iter().map(|m| m.at(q)).fold(0.0, f32::max);
                    // a mask is bright green on grey
                    let g = c[0] as f32 * 0.3 + c[1] as f32 * 0.6 + c[2] as f32 * 0.1;
                    [g * (1.0 - a * 0.7), g * (1.0 - a * 0.7) + 200.0 * a * 0.7, g * (1.0 - a * 0.7) + 60.0 * a * 0.7].map(|v| v.min(255.0) as u8)
                })
                .collect();
            std::fs::write(format!("{}/{name}-{n}.png", a[0]), pn_vision::synth::png(ow, oh, &out)).unwrap()
        }
    }
}
