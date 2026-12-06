//! The picture that a camera made, as the light of a scene that Pounce's rendering makes into that picture: what is done to light then does the same to it as to the
//! photo that is developed (`AS_LIGHT`).
use super::image::{Depth, Picture};
use crate::{Image, PixelBuffer};
use pn_base::*;
use pn_color::Lut;
use rayon::prelude::*;
use std::sync::LazyLock;

/// Colours across a side of the table.
const N: usize = 33;
static TABLE: LazyLock<Lut> = LazyLock::new(|| {
    let f = pn_color::shown::as_light();
    let k = |i: usize| i as f32 / (N - 1) as f32;
    let mut table = vec![[0f32; 3]; N * N * N];
    // (threads of its own: one of the pool that waits for a part of this takes other work up meanwhile, which may wait for the table itself)
    std::thread::scope(|s| {
        for (j, part) in table.chunks_mut(N * N * N.div_ceil(8)).enumerate() {
            let f = &f;
            s.spawn(move || part.iter_mut().enumerate().for_each(|(i, o)| { let i = i + j * N * N * N.div_ceil(8); *o = f([k(i % N), k(i / N % N), k(i / N / N)]) }));
        }
    });
    Lut { title: "as light".into(), n: N, table, ..Default::default() }
});
/// The same for the GPU.
pub fn buffer(p: Picture) -> Result<PixelBuffer> {
    let one = |v: f32| (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
    match p.deep(&|c: [u8; 3]| TABLE.sample(c.map(|v| v as f32 / 255.0)).map(one))? {
        Some(b) => Ok(b),
        None => Picture::of(of(p.into_image()), Depth::U16).buffer(),
    }
}
/// Codes of sRGB become those of DaVinci Intermediate.
pub fn of(mut i: Image) -> Image {
    i.px.par_chunks_mut(1 << 14).for_each(|c| c.iter_mut().for_each(|p| *p = { let v = TABLE.sample([p[0], p[1], p[2]]); [v[0], v[1], v[2], p[3]] }));
    i.color_space = "davinci-intermediate".into();
    i
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What the GPU gets is the same picture, to a step of sixteen bits.
    #[test]
    fn the_same_for_the_gpu() {
        let dir = std::env::temp_dir().join(format!("pounce-light-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (p, w, h) = (dir.join("a.png"), 61u32, 40u32);
        let px = (0..w * h).map(|i| [(i % w) as f32 / 60.0, (i / w) as f32 / 39.0, ((i * 7) % 11) as f32 / 10.0, 1.0]).collect();
        crate::save_image(&p, &Image { w, h, px, color_space: "srgb".into() }, crate::ImageFormat::Png8, 1.0).unwrap();
        let want = of(Picture::open(&p).unwrap().into_image());
        let b = buffer(Picture::open(&p).unwrap()).unwrap();
        for (i, q) in want.px.iter().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let got: [u8; 8] = b.map_read(0, |d, bpr| d[y as usize * bpr + x as usize * 8..][..8].try_into().unwrap()).unwrap();
            let got = got.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) as f32 / 65535.0).collect::<Vec<_>>();
            assert!((0..4).all(|c| (got[c] - q[c].clamp(0.0, 1.0)).abs() < 2e-5), "{x} {y}: {got:?} instead of {q:?}");
        }
        std::fs::remove_file(&p).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
