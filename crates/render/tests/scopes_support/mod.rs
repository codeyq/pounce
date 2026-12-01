//! Synthetic pictures and contact sheets shared by the scope and viewer tests.
#![allow(dead_code)]
use half::f16;
use pn_color::{Drt, space};
use pn_gpu::*;
use pn_render::scopes::Source;
use pn_render::text_ffi::{Canvas, Face};
use pn_render::*;

pub fn source(tex: Tex, id: &str) -> Source {
    Source { tex, space: space(id), rendering: rendering(1000.0) }
}
pub fn rendering(peak: f32) -> Rendering {
    Rendering { drt: Drt::Pounce, peak, ..Default::default() }
}
pub fn tex16(w: u32, h: u32, f: impl Fn(u32, u32) -> [f32; 3]) -> Tex {
    let px: Vec<[f16; 4]> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let c = f(x, y);
            [c[0], c[1], c[2], 1.0].map(f16::from_f32)
        })
        .collect();
    gpu().main.texture_from(w, h, fmt::RGBA16F, bytemuck::cast_slice(&px))
}
pub fn tex10(w: u32, h: u32, f: impl Fn(u32, u32) -> [f32; 3]) -> Tex {
    let px: Vec<u32> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let c = f(x, y).map(|v| (v.clamp(0.0, 1.0) * 1023.0).round() as u32);
            3 << 30 | c[0] << 20 | c[1] << 10 | c[2]
        })
        .collect();
    gpu().main.texture_from(w, h, fmt::BGR10A2, bytemuck::cast_slice(&px))
}

/// Landscape with sky, sun, hills, a face, saturated objects and grain (display encoded).
pub fn picture(u: f32, v: f32) -> [f32; 3] {
    let n = |x: f32, y: f32| ((x * 12.9898 + y * 78.233).sin() * 43758.547).fract().abs();
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0));
    let mut c = mix([0.20, 0.38, 0.72], [0.78, 0.84, 0.92], v * 1.7);
    let sun = ((u - 0.76) * 1.78).hypot(v - 0.2);
    c = mix(c, [1.0, 0.98, 0.86], (-sun * sun * 60.0).exp() * 1.2);
    let ridge = |s: f32, o: f32| 0.46 + 0.10 * (u * s + o).sin() + 0.05 * (u * s * 2.3 + o).cos() + 0.008 * n((u * 200.0).floor(), o);
    for (k, (s, o, d, col)) in
        [(4.0, 0.4, 0.0, [0.40, 0.48, 0.56]), (6.5, 2.0, 0.13, [0.24, 0.36, 0.22]), (10.0, 4.2, 0.28, [0.10, 0.16, 0.07])]
            .into_iter()
            .enumerate()
    {
        let r = ridge(s, o) + d;
        if v > r {
            let shade = 1.0 - 0.55 * ((v - r) * 2.5).min(1.0) + 0.16 * (n((u * 90.0).floor(), (v * 60.0).floor() + k as f32) - 0.5);
            c = col.map(|x| x * shade);
        }
    }
    let (fx, fy) = ((u - 0.22) * 1.78, v - 0.58);
    let face = (fx / 0.12).hypot(fy / 0.17);
    if face < 1.0 {
        let l = 0.62 + 0.5 * (-fx * 3.2 - fy * 1.5) - 0.18 * face;
        c = [0.93 * l, 0.69 * l, 0.56 * l].map(|x| x.max(0.02));
    }
    for (x, y, col) in [
        (0.45, 0.78, [0.82, 0.10, 0.09]),
        (0.56, 0.82, [0.95, 0.72, 0.05]),
        (0.67, 0.80, [0.06, 0.42, 0.75]),
        (0.87, 0.84, [0.55, 0.12, 0.55]),
    ] {
        let d = ((u - x) * 1.78).hypot(v - y) / 0.055;
        if d < 1.0 {
            let l = 1.15 - 0.75 * d * d;
            c = col.map(|k: f32| k * l);
        }
    }
    let g = (n(u * 913.0, v * 577.0) - 0.5) * 0.02;
    let chroma = [n(u * 311.0, v * 757.0) - 0.5, n(u * 523.0, v * 419.0) - 0.5, n(u * 653.0, v * 277.0) - 0.5];
    let tex = 1.0 + 0.10 * (n((u * 130.0).floor(), (v * 90.0).floor()) - 0.5);
    [0, 1, 2].map(|i| (c[i] * tex + g + 0.035 * chroma[i] * c[i].max(0.08).sqrt()).clamp(0.0, 1.0))
}
pub fn bars(u: f32, v: f32) -> [f32; 3] {
    let i = (u * 7.0) as usize;
    let a = if v < 0.67 { 0.75 } else { 1.0 };
    if v > 0.82 {
        return [u; 3];
    }
    [[a, a, a], [a, a, 0.], [0., a, a], [0., a, 0.], [a, 0., a], [a, 0., 0.], [0., 0., a]][i.min(6)]
}
pub fn sheet(path: &std::path::Path, cells: &[(String, pn_media::Image)], cols: u32) {
    let (cw, ch) = cells.iter().fold((0, 0), |a, c| (a.0.max(c.1.w), a.1.max(c.1.h)));
    let rows = (cells.len() as u32).div_ceil(cols);
    let mut c = Canvas::new(cols * (cw + 8) + 8, rows * (ch + 28) + 8, [0.14, 0.14, 0.15, 1.0]);
    let face = Face::ui(500, 12.0);
    for (i, (_, im)) in cells.iter().enumerate() {
        let px: Vec<u8> = im.px.iter().flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        c.blit((8 + (i as u32 % cols) * (cw + 8)) as i32, (28 + (i as u32 / cols) * (ch + 28)) as i32, im.w, im.h, &px);
    }
    c.draw(|p| {
        for (i, (l, _)) in cells.iter().enumerate() {
            p.text(
                l,
                10.0 + (i as u32 % cols) as f32 * (cw + 8) as f32,
                20.0 + (i as u32 / cols) as f32 * (ch + 28) as f32,
                &face,
                [0.8, 0.8, 0.82, 1.0],
                0.0,
            );
        }
    });
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, pn_media::encode_image(&c.image(), pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
}
pub fn show(t: &Tex) -> pn_media::Image {
    read_image(&gpu().main, t, "srgb").unwrap()
}
