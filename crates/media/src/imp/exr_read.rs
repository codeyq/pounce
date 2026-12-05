//! OpenEXR files as pictures: `pn_image::exr`, any layer of any part, the display window.
use super::image::{Depth, Facts, Picture};
use super::layers::inflate;
use crate::*;
use pn_image::exr::{Exr, Layer};

/// The first deep part of a file (comp-deep).
pub fn deep(path: &Path) -> Result<pn_image::exr::Deep> {
    let d = read(path)?;
    let x = parse(path, &d)?;
    let pi = x.parts.iter().position(|p| p.deep).with_context(|| format!("{} has no deep part", path.display()))?;
    let mut deep = x.deep(pi, &inflate).map_err(|e| damaged(path, e))?;
    // the light that it names, as of a flat file
    deep.space = super::image::exr_space(&super::exr::header(&d).unwrap_or_default());
    Ok(deep)
}
pub fn is_file(p: &Path) -> bool {
    file_ext(&p.to_string_lossy()) == "exr"
}
fn read(path: &Path) -> Result<Vec<u8>> {
    pn_base::bounded::read(path, pn_base::bounded::PICTURE).map_err(|e| anyhow!(MediaError::new(Fault::Unreadable, format!("{}: {e}", path.display()))))
}
fn damaged(path: &Path, e: impl std::fmt::Display) -> AnyError {
    anyhow!(MediaError::new(Fault::Damaged, format!("{}: {e}", path.display())))
}
fn parse<'a>(path: &Path, d: &'a [u8]) -> Result<Exr<'a>> {
    Exr::open(d).map_err(|e| damaged(path, e))
}
/// Layer 0 is that which stands for the file, the first of the list.
fn layer(path: &Path, x: &Exr, part: u16) -> Result<Layer> {
    let mut all = x.layers();
    ensure!(!all.is_empty(), "{} has no channels that make a picture", path.display());
    let i = (part as usize).saturating_sub(1);
    ensure!(i < all.len(), "{} has {} layers, not {part}", path.display(), all.len());
    Ok(all.swap_remove(i))
}
pub fn list(path: &Path) -> Result<Vec<LayerInfo>> {
    let d = read(path)?;
    let x = parse(path, &d)?;
    let info = |l: Layer| {
        let p = &x.parts[l.part];
        LayerInfo { name: l.name, groups: vec![], visible: true, opacity: 100.0, blend: String::new(), channels: l.channels, compression: p.compression.name().into(), deep: p.deep, clipped: false, adjusted: false, isolated: vec![], kept: vec![], lost: vec![] }
    };
    Ok(x.layers().into_iter().map(info).collect())
}
pub fn facts(path: &Path, part: u16, f: &mut Facts) -> Result<()> {
    let d = read(path)?;
    let x = parse(path, &d)?;
    let all = x.layers().len();
    let l = layer(path, &x, part)?;
    let p = &x.parts[l.part];
    (f.w, f.h) = (p.display.width() as u32, p.display.height() as u32);
    f.alpha = l.channels.len() != 1 && l.channels.iter().any(|c| c.eq_ignore_ascii_case("a") || c.eq_ignore_ascii_case("alpha"));
    f.bits = if p.channels.iter().any(|c| c.kind != pn_image::exr::Kind::Half) { 32 } else { 16 };
    if all > 1 {
        f.meta.insert("layers".into(), all.to_string());
    }
    if !l.name.is_empty() {
        f.meta.insert("layer".into(), l.name.clone());
    }
    if p.data != p.display {
        f.meta.insert("data_window".into(), format!("{}, {} to {}, {}", p.data.x0, p.data.y0, p.data.x1, p.data.y1));
    }
    f.meta.insert("compression".into(), p.compression.name().into());
    ensure!(!p.deep, "{}: deep pictures are not read; write it flat", path.display());
    Ok(())
}
/// The picture as the GPU takes it, where it is of halves: they go there as they are. None: another kind of file, or of a size that `fits` does not
/// take; `picture` reads it.
pub fn buffer(path: &Path, part: u16, fits: &dyn Fn((u32, u32)) -> bool) -> Result<Option<PixelBuffer>> {
    let d = read(path)?;
    if !pn_image::exr::is_exr(&d) {
        return Ok(None);
    }
    let x = parse(path, &d)?;
    let l = layer(path, &x, part)?;
    let (w, h) = (x.parts[l.part].display.width(), x.parts[l.part].display.height());
    if w > 16384 || h > 16384 || !fits((w as u32, h as u32)) {
        return Ok(None);
    }
    let mut pb = PixelBuffer::new(w as u32, h as u32, pn_gpu::fourcc(b"RGhA"))?;
    let done = pb.map_write(0, |o, row| x.halves(&l, o, row, &inflate))?.map_err(|e| damaged(path, e))?;
    Ok(done.then(|| pb.freeze()))
}
/// A layer, straight alpha, in a space.
pub fn picture(path: &Path, part: u16, space: String) -> Result<Picture> {
    let d = read(path)?;
    let x = parse(path, &d)?;
    let l = layer(path, &x, part)?;
    let (w, h) = (x.parts[l.part].display.width(), x.parts[l.part].display.height());
    ensure!(w <= 16384 && h <= 16384, "{w}x{h} is larger than the 16384 pixels per side the GPU supports");
    let mut p = x.pixels(&l, &inflate).map_err(|e| if l.name.is_empty() { damaged(path, e) } else { damaged(path, format!("layer '{}': {e}", l.name)) })?;
    if p.alpha {
        for c in &mut p.px {
            if c[3] != 0.0 && c[3] != 1.0 {
                (0..3).for_each(|i| c[i] /= c[3]);
            }
        }
    }
    Ok(Picture::of(Image { w: p.width, h: p.height, px: p.px, color_space: space }, Depth::Float))
}
#[cfg(test)]
#[path = "../../tests/common/exr.rs"]
mod written;
#[cfg(test)]
mod tests {
    use super::*;
    /// (wall, processor) milliseconds, the middle of some runs.
    fn cost(n: usize, mut f: impl FnMut()) -> (f64, f64) {
        let cpu = || {
            // SAFETY: a plain structure that the call fills.
            let u: libc::rusage = unsafe {
                let mut u = std::mem::zeroed();
                libc::getrusage(libc::RUSAGE_SELF, &mut u);
                u
            };
            let ms = |t: libc::timeval| t.tv_sec as f64 * 1000.0 + t.tv_usec as f64 / 1000.0;
            ms(u.ru_utime) + ms(u.ru_stime)
        };
        let mut v: Vec<(f64, f64)> = (0..n)
            .map(|_| {
                let (t, c) = (std::time::Instant::now(), cpu());
                f();
                (t.elapsed().as_secs_f64() * 1000.0, cpu() - c)
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        let w = v[n / 2].0;
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        (w, v[n / 2].1)
    }
    use super::written::{self as exr, Part, ch};
    fn bytes(b: &PixelBuffer) -> Vec<u8> {
        let (w, h) = (b.width() as usize, b.height() as usize);
        b.map_read(0, |d, row| (0..h).flat_map(|y| d[y * row..y * row + w * 8].to_vec()).collect()).unwrap()
    }
    /// The short way gives what the long one gives, bit for bit: with and without alpha, every mode, data windows of any place, other channels beside the
    /// colours; what is of another kind goes the long way.
    #[test]
    fn halves_are_what_floats_are() {
        let dir = std::env::temp_dir().join(format!("pounce-exr-halves-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x.exr");
        let value = |c: &str, x: i32, y: i32| {
            let n = ((x.wrapping_mul(7919) ^ y.wrapping_mul(104_729) ^ c.bytes().map(i32::from).sum::<i32>() * 31) & 0xffff) as f32 / 65536.0;
            match c { "A" => [0.0, 0.25, 1.0, 0.7][(x.div_euclid(9) + y.div_euclid(5)).rem_euclid(4) as usize], "Z" => 50.0 + n, _ => n * 3.0 - 0.4 }
        };
        let mut short = 0;
        for compression in 0..10u8 {
            for alpha in [false, true] {
                for (data, display) in [([0, 0, 96, 70], [0, 0, 96, 70]), ([-16, -8, 130, 91], [0, 0, 63, 47]), ([10, 12, 40, 33], [0, 0, 63, 47]), ([-40, 20, 10, 90], [-20, 0, 43, 47]), ([200, 200, 260, 290], [0, 0, 63, 47]), ([0, 0, 63, 30], [0, 0, 63, 47]), ([0, 0, 0, 0], [0, 0, 0, 0])] {
                    for (more, tiles, kind) in [(false, None, 1u32), (true, None, 1), (false, Some((32u32, 16u32)), 1), (false, None, 2)] {
                        let mut c = vec![ch("R", kind), ch("G", kind), ch("B", kind)];
                        if alpha {
                            c.push(ch("A", kind));
                        }
                        if more {
                            c.extend([ch("Z", 2), ch("aa.q", 1), exr::Ch { s: 2, ..ch("Half", 1) }]);
                        }
                        let what = format!("{compression} {alpha} {data:?} {display:?} {more} {tiles:?} {kind}");
                        std::fs::write(&f, exr::file(&[Part { data, display, tiles, ..Part::new(1, 1, compression, c, value) }], compression % 2 == 0, &crate::zlib)).unwrap();
                        let long = bytes(&picture(&f, 0, "linear-rec709".into()).unwrap_or_else(|e| panic!("{what}: {e:#}")).buffer().unwrap());
                        match buffer(&f, 0, &|_| true).unwrap_or_else(|e| panic!("{what}: {e:#}")) {
                            Some(b) => {
                                short += 1;
                                assert!(bytes(&b) == long, "{what}");
                                assert!(tiles.is_none() && kind == 1, "{what}");
                            }
                            None => assert!(tiles.is_some() || kind != 1, "{what}: the long way"),
                        }
                    }
                }
            }
        }
        assert_eq!(short, 10 * 2 * 7 * 2);
        // a size that is not taken, and a file that is cut short
        assert!(buffer(&f, 0, &|_| false).unwrap().is_none());
        std::fs::write(&f, exr::file(&[Part::new(90, 80, 3, vec![ch("R", 1), ch("G", 1), ch("B", 1)], value)], false, &crate::zlib)).unwrap();
        let whole = std::fs::read(&f).unwrap();
        assert!(buffer(&f, 0, &|_| true).unwrap().is_some());
        for k in 1..60 {
            std::fs::write(&f, &whole[..whole.len() * k / 60]).unwrap();
            let e = match buffer(&f, 0, &|_| true) { Err(e) => format!("{e:#}"), Ok(b) => panic!("{k} of 60 gave {}", b.is_some()) };
            assert!(e.contains("x.exr"), "{e}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// A 4K picture of this reader and of the system's, which read OpenEXR before it. Says numbers (a measurement, run by hand).
    #[test]
    #[ignore = "a measurement"]
    fn both_readers() {
        let dir = std::env::temp_dir().join(format!("pounce-exr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (3840u32, 2160u32);
        let px: Vec<[f32; 4]> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let n = (x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77)).wrapping_mul(0x2c1b_3c6d) >> 22;
                let v = (x as f32 * 0.004).sin() * 0.2 + (y as f32 * 0.003).cos() * 0.2 + 0.5 + n as f32 * 2e-5;
                [v, v * 0.8 + 0.05, v * 0.5 + 0.1, 1.0]
            })
            .collect();
        let img = Image { w, h, px, color_space: "linear-rec709".into() };
        for (name, compression, float) in [("none half", ExrCompression::None, false), ("zip half", ExrCompression::Zip, false), ("piz half", ExrCompression::Piz, false), ("dwaa half", ExrCompression::Dwaa, false), ("zip float", ExrCompression::Zip, true)] {
            let p = dir.join(format!("{}.exr", name.replace(' ', "-")));
            std::fs::write(&p, encode_exr(&img, false, crate::Exr { compression, float }).unwrap()).unwrap();
            let d = std::fs::read(&p).unwrap();
            let x = Exr::open(&d).unwrap();
            let l = &x.layers()[0];
            let unpack = cost(7, || drop(x.pixels(l, &inflate).unwrap()));
            let floats = cost(7, || drop(picture(&p, 0, "linear-rec709".into()).unwrap().buffer().unwrap()));
            let mine = cost(7, || match buffer(&p, 0, &|_| true).unwrap() {
                Some(b) => drop(b),
                None => drop(picture(&p, 0, "linear-rec709".into()).unwrap().buffer().unwrap()),
            });
            let system = match super::super::image::through_the_system(&p) {
                Ok(_) => cost(7, || drop(super::super::image::through_the_system(&p).unwrap())),
                Err(e) => {
                    println!("{name}: the system's reader says {e:#}");
                    (0.0, 0.0)
                }
            };
            println!("{name}: {:.1} MB; numbers {:.0} ms (processor {:.0}), through floats {:.0} ({:.0}), a buffer {:.0} ({:.0}); the system's reader {:.0} ({:.0})", d.len() as f64 / 1e6, unpack.0, unpack.1, floats.0, floats.1, mine.0, mine.1, system.0, system.1);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
