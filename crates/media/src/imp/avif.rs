//! Pictures as AVIF: one AV1 picture of ten bits in the boxes of HEIF (ISO/IEC 23008-12, AV1 Image File Format 1.1), its colours named as ITU-T H.273 does.
use super::write::mux::{bx, full};
use crate::*;

/// Primaries, transfer, matrix of a space (ITU-T H.273, tables 2 to 4), and how its luma is made.
fn named(id: &str) -> Option<([u16; 3], [f32; 3])> {
    const BT709: [f32; 3] = [0.2126, 0.7152, 0.0722];
    const BT2020: [f32; 3] = [0.2627, 0.6780, 0.0593];
    Some(match pn_color::find_space(id)?.id {
        "srgb" => ([1, 13, 1], BT709),
        "display-p3" => ([12, 13, 1], BT709),
        "pq" => ([9, 16, 9], BT2020),
        "hlg" => ([9, 18, 9], BT2020),
        "p3d65-pq" => ([12, 16, 9], BT2020),
        _ => return None,
    })
}
/// Codes of ten bits, full range, two bytes each: luma, and the two colours at half the size (between two rows, beside the left column of two: 4:2:0 as AV1 calls "vertical").
fn planes(img: &Image, w: usize, h: usize, k: [f32; 3]) -> [Vec<u8>; 3] {
    let (iw, ih) = (img.w as usize, img.h as usize);
    let at = |x: usize, y: usize| -> [f32; 3] { let p = img.px[y.min(ih - 1) * iw + x.min(iw - 1)]; [p[0], p[1], p[2]].map(|v| v.clamp(0.0, 1.0)) };
    let luma = |p: [f32; 3]| p[0] * k[0] + p[1] * k[1] + p[2] * k[2];
    let code = |v: f32| ((v * 1023.0 + 0.5).clamp(0.0, 1023.0) as u16).to_le_bytes();
    let mut y = vec![0u8; w * h * 2];
    super::image::bands(&mut y, w * 2, |from, b| {
        for (row, out) in b.chunks_exact_mut(w * 2).enumerate() {
            out.as_chunks_mut::<2>().0.iter_mut().enumerate().for_each(|(x, o)| *o = code(luma(at(x, from + row))))
        }
    });
    let colour = |c: usize, scale: f32| {
        let mut v = vec![0u8; w * h / 2];
        super::image::bands(&mut v, w, |from, b| {
            for (row, out) in b.chunks_exact_mut(w).enumerate() {
                for (x, o) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                    let mut s = 0.0;
                    for (dy, (dx, m)) in [(0, (0usize, 0.5f32)), (0, (1, 0.25)), (1, (0, 0.5)), (1, (1, 0.25))] {
                        let p = at(x * 2 + dx, (from + row) * 2 + dy);
                        s += m * (p[c] - luma(p));
                        if dx == 1 {
                            let p = at((x * 2).saturating_sub(1), (from + row) * 2 + dy);
                            s += m * (p[c] - luma(p))
                        }
                    }
                    *o = code(s * 0.5 / scale + 512.0 / 1023.0)
                }
            }
        });
        v
    };
    let (u, v) = (colour(2, 2.0 * (1.0 - k[2])), colour(0, 2.0 * (1.0 - k[0])));
    [y, u, v]
}
pub fn encode(img: &Image, quality: f32) -> Result<Vec<u8>> {
    let _p = perf::scope("media.encode_image");
    let (cicp, k) = named(&img.color_space).with_context(|| format!("AVIF has no name for '{}': srgb, display-p3, pq, hlg", img.color_space))?;
    ensure!(img.w > 0 && img.h > 0 && img.px.len() == img.w as usize * img.h as usize, "image is empty");
    // (the encoder takes even sizes from 64 on: what is too much is cut off by the file)
    let (w, h) = (img.w.next_multiple_of(2).max(64), img.h.next_multiple_of(2).max(64));
    let s = WriterSettings { codec: VideoCodec::Av1Ten, width: w, height: h, quality: 0.5 + 0.5 * quality.clamp(0.0, 1.0), bitrate: 0, all_intra: true, primaries: cicp[0], transfer: cicp[1], matrix: cicp[2], full_range: true, ..Default::default() };
    let (says, data) = super::write::soft_enc::still(&s, planes(img, w as usize, h as usize, k))?;
    let b32 = |v: &[u32]| v.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
    let b16 = |v: &[u16]| v.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
    let mut props = vec![
        full(b"ispe", 0, 0, b32(&[w, h])),
        full(b"pixi", 0, 0, [3, 10, 10, 10]),
        bx(b"av1C", &says),
        bx(b"colr", [&b"nclx"[..], &b16(&cicp), &[0x80]].concat()),
    ];
    // (essential: whoever does not know it must not show the picture)
    let mut of = vec![1u8, 2, 0x83, 4];
    if (w, h) != (img.w, img.h) {
        let off = |all: u32, n: u32| [(n as i32 - all as i32) as u32, 2];
        props.push(bx(b"clap", b32(&[[img.w, 1], [img.h, 1], off(w, img.w), off(h, img.h)].concat())));
        of.push(0x85)
    }
    let ipma = full(b"ipma", 0, 0, [&b32(&[1])[..], &b16(&[1]), &[of.len() as u8], &of].concat());
    let meta = |at: u32| {
        let hdlr = full(b"hdlr", 0, 0, [&[0u8; 4][..], b"pict", &[0; 13]].concat());
        let iloc = full(b"iloc", 0, 0, [&[0x44u8, 0][..], &b16(&[1, 1, 0, 1]), &b32(&[at, data.len() as u32])].concat());
        let infe = full(b"infe", 2, 0, [&b16(&[1, 0])[..], b"av01", &[0]].concat());
        let iinf = full(b"iinf", 0, 0, [&b16(&[1])[..], &infe].concat());
        let iprp = bx(b"iprp", [bx(b"ipco", props.concat()), ipma.clone()].concat());
        full(b"meta", 0, 0, [hdlr, full(b"pitm", 0, 0, b16(&[1])), iloc, iinf, iprp].concat())
    };
    let ftyp = bx(b"ftyp", b"avif\0\0\0\0avifmif1miafMA1A");
    let at = (ftyp.len() + meta(0).len() + 8) as u32;
    Ok([ftyp, meta(at), bx(b"mdat", &data)].concat())
}
