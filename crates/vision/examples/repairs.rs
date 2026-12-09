//! Places of photos that are repaired, to look at: `repairs OUT PHOTO RADIUS X,Y X,Y...` removes what a stroke is over (WHOLE=1: all of it), `repairs OUT PHOTO eyes` finds red eyes.
use pn_vision::frames::Picture;
use pn_vision::heal::{self, Around, How, Spot};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let img = pn_media::preview(std::path::Path::new(&a[1]), pn_vision::mask::PHOTO).unwrap();
    let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    let p = Picture::from_rgb(img.w, img.h, &rgb);
    let (w, h) = (p.w as usize, p.h as usize);
    let mut out = rgb.clone();
    if a[2] == "eyes" {
        for (q, r) in heal::red_eyes(&p).unwrap() {
            println!("{q:?} {r}");
            let (cx, cy, r) = (q[0] * w as f32, q[1] * h as f32, r * h as f32);
            for i in 0..w * h {
                let d = ((i % w) as f32 + 0.5 - cx).hypot((i / w) as f32 + 0.5 - cy);
                if (d - r).abs() < 0.7 { out[i * 3..i * 3 + 3].copy_from_slice(&[0, 255, 0]) }
            }
        }
        return std::fs::write(&a[0], pn_vision::synth::png(w, h, &out)).unwrap();
    }
    let points = a[3..].iter().map(|q| { let (x, y) = q.split_once(',').unwrap(); [x.parse().unwrap(), y.parse().unwrap()] }).collect();
    let mut s = Spot { how: How::Remove, points, radius: a[2].parse().unwrap(), soft: 0.3, amount: 1.0, ..Default::default() };
    let t = std::time::Instant::now();
    let people = heal::people(&p).unwrap();
    println!("people {} ms", t.elapsed().as_millis());
    let thing = heal::thing(&p, &s, Some(&people)).unwrap();
    println!("thing {:?}, {} ms", thing.as_ref().map(|t| t.under), t.elapsed().as_millis());
    let all = thing.filter(|t| t.under > 0.5 || std::env::var("WHOLE").is_ok());
    let left = heal::rest(&p, &s, Some(&people).filter(|m| all.is_some() && heal::over(m, &s)));
    s.whole = all.is_some() || left.is_some();
    let (f, off, _) = heal::of_stroke(&p, &s, &Around { not: &[], people: Some(&people), sky: None, thing: all.as_ref(), left: left.as_ref(), was: None }, 1).unwrap();
    println!("share {:.4} off {off:.3}, {} ms; whole {} left {}", f.share(), t.elapsed().as_millis(), all.is_some(), left.is_some());
    let (ways, light, part) = (f.ways(), f.light(), f.part.max(1) as f32);
    let cell = [(f.area[2] - f.area[0]) * w as f32 / f.w as f32, (f.area[3] - f.area[1]) * h as f32 / f.h as f32];
    for y in (f.area[1] * h as f32) as usize..((f.area[3] * h as f32) as usize).min(h) {
        for x in (f.area[0] * w as f32) as usize..((f.area[2] * w as f32) as usize).min(w) {
            let (i, j) = (((x as f32 - f.area[0] * w as f32) / cell[0]) as usize, ((y as f32 - f.area[1] * h as f32) / cell[1]) as usize);
            let k = j.min(f.h as usize - 1) * f.w as usize + i.min(f.w as usize - 1);
            if let Some(v) = ways[k] {
                let (u, q) = ((x as f32 + v[0] as f32 / part * cell[0]).clamp(0.0, w as f32 - 1.0) as usize, (y as f32 + v[1] as f32 / part * cell[1]).clamp(0.0, h as f32 - 1.0) as usize);
                (0..3).for_each(|c| out[(y * w + x) * 3 + c] = (rgb[(q * w + u) * 3 + c] as f32 * (light.get(k).map_or(0.0, |l| l[c]) / 2.2).exp()).min(255.0) as u8)
            }
        }
    }
    std::fs::write(&a[0], pn_vision::synth::png(w, h, &out)).unwrap()
}
