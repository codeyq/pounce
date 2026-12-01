//! Pictures with a profile of video: finished pictures, like the movies they are of. The system's profiles "Rec. ITU-R BT.709-5" and "BT.2020-1" have the
//! curve of a camera, and the system shows their codes with gamma 2.4 all the same; "HDTV" is what it gives the frames of movies. Files are made here, byte
//! by byte (PNG with code points or a profile, TIFF with a profile).
mod common;
use common::*;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::*;
use pn_media::*;
use std::path::{Path, PathBuf};

const W: usize = 8;
const H: usize = 4;
/// Codes of 16 bits: greys from 0 to 1 and colours.
fn codes() -> Vec<[u16; 3]> {
    (0..W * H)
        .map(|i| match i {
            0..=16 => [(i * 65535 / 16) as u16; 3],
            _ => [(i * 7919 % 65536) as u16, (i * 104_729 % 65536) as u16, (i * 1_299_709 % 65536) as u16],
        })
        .collect()
}
fn crc(d: &[u8]) -> u32 {
    !d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ c >> 1 } else { c >> 1 }))
}
fn chunk(name: &[u8; 4], d: &[u8]) -> Vec<u8> {
    let body = [name.as_slice(), d].concat();
    [(d.len() as u32).to_be_bytes().to_vec(), body.clone(), crc(&body).to_be_bytes().to_vec()].concat()
}
/// A zlib stream of one block that is not compressed (RFC 1950, 1951).
fn stored(d: &[u8]) -> Vec<u8> {
    let (mut a, mut b) = (1u32, 0u32);
    for x in d {
        a = (a + *x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let n = d.len() as u16;
    [vec![0x78, 0x01, 0x01], n.to_le_bytes().to_vec(), (!n).to_le_bytes().to_vec(), d.to_vec(), (b << 16 | a).to_be_bytes().to_vec()].concat()
}
/// `colour`: the chunk that says what the codes are.
fn png(colour: Vec<u8>) -> Vec<u8> {
    let head = [(W as u32).to_be_bytes().as_slice(), &(H as u32).to_be_bytes(), &[16, 2, 0, 0, 0]].concat();
    let rows: Vec<u8> = codes().chunks(W).flat_map(|r| std::iter::once(0).chain(r.iter().flatten().flat_map(|v| v.to_be_bytes())).collect::<Vec<u8>>()).collect();
    [b"\x89PNG\r\n\x1a\n".to_vec(), chunk(b"IHDR", &head), colour, chunk(b"IDAT", &stored(&rows)), chunk(b"IEND", &[])].concat()
}
/// Primaries, transfer, no matrix, full range (PNG, third edition).
fn points(primaries: u8, transfer: u8) -> Vec<u8> {
    chunk(b"cICP", &[primaries, transfer, 0, 1])
}
fn profiled(icc: &[u8]) -> Vec<u8> {
    chunk(b"iCCP", &[b"profile\0\0".to_vec(), stored(icc)].concat())
}
/// TIFF 6.0: one strip of RGB, 16 bits, and the profile (tag 34675).
fn tiff(icc: &[u8]) -> Vec<u8> {
    let px: Vec<u8> = codes().iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    let (at_px, at_bits) = (8u32, 8 + px.len() as u32);
    let at_icc = at_bits + 6;
    let pad = icc.len() as u32 % 2;
    let at_dir = at_icc + icc.len() as u32 + pad;
    let e = |tag: u16, kind: u16, n: u32, v: u32| [tag.to_le_bytes().to_vec(), kind.to_le_bytes().to_vec(), n.to_le_bytes().to_vec(), v.to_le_bytes().to_vec()].concat();
    let dir = [
        e(256, 4, 1, W as u32),
        e(257, 4, 1, H as u32),
        e(258, 3, 3, at_bits),
        e(259, 3, 1, 1),
        e(262, 3, 1, 2),
        e(273, 4, 1, at_px),
        e(277, 3, 1, 3),
        e(278, 4, 1, H as u32),
        e(279, 4, 1, px.len() as u32),
        e(34675, 7, icc.len() as u32, at_icc),
    ];
    [b"II\x2a\0".to_vec(), at_dir.to_le_bytes().to_vec(), px, [16u16; 3].iter().flat_map(|v| v.to_le_bytes()).collect(), icc.to_vec(), vec![0; pad as usize], (dir.len() as u16).to_le_bytes().to_vec(), dir.concat(), vec![0; 4]].concat()
}
fn put(name: &str, d: &[u8]) -> PathBuf {
    home();
    let dir = dir().join("out");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!("{}-{name}", std::process::id()));
    std::fs::write(&p, d).unwrap();
    p
}
fn system(name: &str) -> Vec<u8> {
    std::fs::read(Path::new("/System/Library/ColorSync/Profiles").join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}
fn named(name: &objc2_core_foundation::CFString) -> CFRetained<CGColorSpace> {
    CGColorSpace::with_name(Some(name)).unwrap()
}
/// The profile of the frames of movies, as the system writes it into files.
fn hdtv() -> Vec<u8> {
    // SAFETY: a constant name exported by CoreGraphics.
    let s = named(unsafe { kCGColorSpaceCoreMedia709 });
    CGColorSpace::icc_data(Some(&s)).unwrap().to_vec()
}
/// Space, reason, and the codes as they are in the file.
fn read(p: &Path) -> (String, String) {
    let info = probe(p).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    let img = load_image(p).unwrap();
    assert_eq!((img.w as usize, img.h as usize, &img.color_space), (W, H, &info.color_space), "{}", p.display());
    for (i, (a, b)) in img.px.iter().zip(codes()).enumerate() {
        for k in 0..3 {
            assert!((a[k] * 65535.0 - b[k] as f32).abs() < 0.01, "{}: {i}.{k} is {}, in the file {}", p.display(), a[k] * 65535.0, b[k]);
        }
    }
    std::fs::remove_file(p).unwrap();
    (info.color_space, info.color_reason)
}
#[test]
fn pictures_with_the_colours_of_video_are_finished() {
    let (r709, r2020) = (system("ITU-709.icc"), system("ITU-2020.icc"));
    let mut wrong = vec![];
    for (name, file, space, said) in [
        // what ffmpeg writes of a movie with the tags of BT.709
        ("cicp-709.png", png(points(1, 1)), "rec709", "BT.709"),
        ("icc-709.png", png(profiled(&r709)), "rec709", "BT.709"),
        ("icc-709.tif", tiff(&r709), "rec709", "BT.709"),
        ("cicp-2020.png", png(points(9, 14)), "rec2020", "BT.2020"),
        ("icc-2020.png", png(profiled(&r2020)), "rec2020", "BT.2020"),
        ("icc-2020.tif", tiff(&r2020), "rec2020", "BT.2020"),
        // a frame of a movie: read like the movie, and that the system shows it otherwise is said
        ("hdtv.png", png(profiled(&hdtv())), "rec709", "gamma 1.961"),
        ("hdtv.tif", tiff(&hdtv()), "rec709", "gamma 1.961"),
        // and nothing else of it: code points of sRGB, no words at all
        ("cicp-srgb.png", png(points(1, 13)), "srgb", "sRGB"),
        ("none.png", png(vec![]), "srgb", ""),
    ] {
        let (got, why) = read(&put(name, &file));
        if !(got == space && why.contains(said) && (said == "gamma 1.961") == why.contains("1.961")) {
            wrong.push(format!("{name}: {got} ({why})"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
/// What Pounce itself wrote in the space of a camera's curve is that space again, and the finished ones are the finished ones.
#[test]
fn what_pounce_writes_comes_back() {
    for space in ["rec709", "rec709-scene", "rec2020"] {
        for (f, ext) in [(ImageFormat::Png16, "png"), (ImageFormat::Tiff16, "tif"), (ImageFormat::Jpeg, "jpg")] {
            home();
            let p = dir().join("out").join(format!("{}-own-{space}.{ext}", std::process::id()));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            save_image(&p, &Image { w: 8, h: 8, px: vec![[0.5, 0.25, 0.75, 1.0]; 64], color_space: space.into() }, f, 1.0).unwrap();
            assert_eq!((probe(&p).unwrap().color_space.as_str(), load_image(&p).unwrap().color_space.as_str()), (space, space), "{f:?}");
            std::fs::remove_file(&p).unwrap();
        }
    }
}
/// Why 2.4: what the system itself makes of the codes, against the powers.
#[test]
fn the_system_shows_them_with_gamma_2_4() {
    // SAFETY: constant names exported by CoreGraphics.
    let (linear, r709, r2020, frames) = unsafe { (named(kCGColorSpaceExtendedLinearSRGB), named(kCGColorSpaceITUR_709), named(kCGColorSpaceITUR_2020), named(kCGColorSpaceCoreMedia709)) };
    let file = |n: &str| {
        let d = objc2_core_foundation::CFData::from_bytes(&system(n));
        // SAFETY: the data outlives the call.
        unsafe { CGColorSpace::with_icc_data(Some(d.as_ref())) }.unwrap()
    };
    let light = |s: &CGColorSpace, v: f64| -> f64 {
        let c = [v, v, v, 1.0];
        // SAFETY: four components, as many as the space has with its alpha; the colour lives as long as it is read.
        unsafe {
            let c = CGColor::new(Some(s), c.as_ptr()).unwrap();
            let c = CGColor::new_copy_by_matching_to_color_space(Some(&linear), CGColorRenderingIntent::RenderingIntentRelativeColorimetric, Some(&c), None).unwrap();
            *CGColor::components(Some(&c)).add(1)
        }
    };
    for (what, s, gamma) in [("709 by name", r709, 2.4), ("709 by its file", file("ITU-709.icc"), 2.4), ("2020 by name", r2020, 2.4), ("2020 by its file", file("ITU-2020.icc"), 2.4), ("frames of movies", frames, 1.961)] {
        for v in [0.1f64, 0.25, 0.5, 0.75, 1.0] {
            let got = light(&s, v);
            assert!((got - v.powf(gamma)).abs() < 1e-3, "{what}: code {v} is {got:.4}, with gamma {gamma} {:.4}", v.powf(gamma));
        }
    }
}
