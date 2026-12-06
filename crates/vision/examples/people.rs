//! Who is who in a set of photos: `people OUT PHOTO...` writes each photo with everybody in a colour, the same person in the same one.
use pn_vision::frames::Picture;
use pn_vision::mask::{Mask, figure, who};

const COLOURS: [[f32; 3]; 12] = [[255.0, 40.0, 40.0], [40.0, 255.0, 40.0], [60.0, 90.0, 255.0], [255.0, 230.0, 0.0], [255.0, 0.0, 255.0], [0.0, 255.0, 255.0], [255.0, 140.0, 0.0], [150.0, 0.0, 255.0], [120.0, 70.0, 20.0], [255.0, 255.0, 255.0], [0.0, 110.0, 60.0], [255.0, 150.0, 200.0]];
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    std::fs::create_dir_all(&a[0]).unwrap();
    let mut all: Vec<(String, Picture, Vec<Mask>)> = vec![];
    let mut set = vec![];
    for f in &a[1..] {
        let img = pn_media::preview(std::path::Path::new(f), 3072).unwrap();
        let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        let p = Picture::from_rgb(img.w, img.h, &rgb);
        let t = std::time::Instant::now();
        let each = figure::each(&p).unwrap();
        for (f, m) in &each {
            println!("SIZE {:.3} head {} seen {:.4} area {:.3} {:.3} {:.3} {:.3}", f.unit, f.head.is_some(), m.area(), f.area.x, f.area.y, f.area.w, f.area.h)
        }
        let masks: Vec<Mask> = each.into_iter().map(|x| x.1).collect();
        let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().to_string();
        println!("{name} {}x{} {} people, {} ms", p.w, p.h, masks.len(), t.elapsed().as_millis());
        set.push(who::everybody(&p, None).unwrap().0);
        let k = (p.w.max(p.h) / 1000).max(1);
        let (w, h) = (p.w / k, p.h / k);
        let small = |v: &dyn Fn(usize) -> Vec<u8>| (0..w * h).flat_map(|i| v(((i / w) * k * p.w + (i % w) * k) as usize)).collect::<Vec<u8>>();
        let s = Picture { w, h, bgra: small(&|o| p.bgra[o * 4..o * 4 + 4].to_vec()) };
        all.push((name, s, masks.iter().map(|m| Mask { w, h, v: small(&|o| vec![m.v[o]]) }).collect()))
    }
    for ((name, p, masks), ids) in all.iter().zip(who::same(&set)) {
        let mut out = p.rgb();
        for (m, id) in masks.iter().zip(&ids) {
            for (i, v) in m.v.iter().enumerate() {
                let a = *v as f32 / 255.0 * 0.55;
                (0..3).for_each(|c| out[i * 3 + c] = (out[i * 3 + c] as f32 * (1.0 - a) + COLOURS[id % 12][c] * a) as u8)
            }
            let b = m.bounds().unwrap_or_default();
            println!("WHO {name} {id} {:.3} {:.3} {:.3} {:.3} area {:.4}", b.x + b.w * 0.5, b.y + b.h * 0.5, b.w, b.h, m.area())
        }
        std::fs::write(format!("{}/{name}.png", a[0]), pn_vision::synth::png(p.w as usize, p.h as usize, &out)).unwrap()
    }
}
