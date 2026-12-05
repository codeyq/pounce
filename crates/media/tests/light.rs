//! Light that is written as a photograph is the same light when it is developed.
use half::f16;
use pn_media::{Dng, Image, Light};
use pn_model::Develop;

/// Patches: each row is four stops, the last row is coloured. `top`: the brightest.
fn patches(w: usize, h: usize, top: f32) -> Light {
    let px = (0..w * h).map(|i| {
        let (x, y) = (i % w * 8 / w, i / w * 8 / h);
        let v = top * 2f32.powf(-((y * 8 + x) as f32) / 4.0);
        let c = if y % 2 == 1 { [1.0, 0.35, 0.2] } else if x % 2 == 1 { [0.3, 0.6, 1.0] } else { [1.0; 3] };
        c.map(|c| f16::from_f32(v * c))
    });
    Light { w, h, px: px.collect(), full: 1.0, kelvin: 6504.0, tint: 0.0 }
}
fn off(l: &Light, b: &Light) -> f32 {
    let mut most = 0f32;
    for y in 0..8 {
        for x in 0..8 {
            let (x, y) = ((x * 2 + 1) * l.w / 16, (y * 2 + 1) * l.h / 16);
            let (p, q) = (l.at(x, y), b.at(x, y));
            for k in 0..3 {
                most = most.max((q[k] - p[k]).abs() / p[k].max(1e-3))
            }
        }
    }
    most
}
#[test]
fn light_is_the_same_light_developed() {
    let dir = std::env::temp_dir().join(format!("pounce-light-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let preview = Image { w: 60, h: 40, px: vec![[0.5, 0.5, 0.5, 1.0]; 2400], color_space: "srgb".into() };
    // (sizes that are no whole number of tiles; a light that is no daylight; brighter than white)
    for (i, (w, h, top, kelvin, tint, p)) in [(520, 392, 1.0, 6504.0, 0.0, None), (1200, 800, 24.0, 3200.0, -14.0, Some(preview.clone())), (1200, 801, 0.4, 5200.0, 8.0, Some(preview))].into_iter().enumerate() {
        let l = Light { kelvin, tint, ..patches(w, h, top) };
        let f = dir.join(format!("{i}.dng"));
        std::fs::write(&f, pn_media::dng(&l, &Dng { what: "a test".into(), preview: p, ..Default::default() }).unwrap()).unwrap();
        let b = pn_media::light(&f, &Develop::default()).unwrap();
        assert_eq!((b.w, b.h), (w, h));
        let most = off(&l, &b);
        println!("{i}: {most:.4} off, {} K {} ({kelvin} {tint})", b.kelvin, b.tint);
        assert!(most < 0.003, "{i}: {most}");
        assert!((b.kelvin / kelvin - 1.0).abs() < 0.01 && (b.tint - tint).abs() < 1.0, "{i}: {} K, {}", b.kelvin, b.tint);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
