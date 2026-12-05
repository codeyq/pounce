//! JPEG 2000 and HTJ2K that Pounce decodes itself (pn-j2k): pictures of MXF tracks (SMPTE ST 422) and files of codestreams (J2C, J2K, JPH, JHC,
//! JP2). Their codes are given as they are: X'Y'Z' of digital cinema (SMPTE ST 428-1) is the space "dcdm" of its clip, which the colour
//! management reads as any other.
use super::track::VTrack;
use crate::*;

/// Is this the start of a codestream or of a JP2/JPH file?
pub fn is_j2k(head: &[u8]) -> bool {
    head.starts_with(&[0xff, 0x4f, 0xff, 0x51]) || head.starts_with(&[0, 0, 0, 12, b'j', b'P', b' ', b' ', 13, 10, 0x87, 10])
}
/// What the components are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rgb,
    Ycc,
    Xyz,
    Grey,
}
/// What the components of a picture are: what a JP2 file says (`colour`, its enumerated colour space, T.800 Table I.10: 16 sRGB, 17 grey,
/// 18 sYCC); without it XYZ in the profiles of cinema (`cinema`: where nothing else says what the colours are), YCbCr when colours are
/// subsampled, RGB otherwise.
pub fn kind_of(x: &pn_j2k::Info, colour: Option<u32>, cinema: bool) -> Kind {
    let c = &x.components;
    match colour {
        Some(17) => return Kind::Grey,
        Some(18) if !x.mct => return Kind::Ycc,
        Some(16) => return Kind::Rgb,
        _ => {}
    }
    if cinema && is_cinema(x) && c.len() >= 3 {
        return Kind::Xyz;
    }
    if c.len() < 3 {
        Kind::Grey
    } else if c[1].dx > 1 || c[1].dy > 1 {
        Kind::Ycc
    } else {
        Kind::Rgb
    }
}

/// A codestream of the profiles of digital cinema (Rsiz 3 to 7, T.800 Table A.10), whose pictures are X'Y'Z'.
pub fn is_cinema(x: &pn_j2k::Info) -> bool {
    (3..=7).contains(&(x.rsiz & !0x4000))
}

/// Rows of a picture shared out over the cores: `f(first row, rows)`.
fn rows(p: &mut [u8], row: usize, h: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16).min(h.max(1));
    let each = h.div_ceil(n).max(1);
    let end = (h * row).min(p.len());
    std::thread::scope(|s| {
        for (k, part) in p[..end].chunks_mut(each * row).enumerate() {
            let f = &f;
            s.spawn(move || f(k * each, part));
        }
    });
}
/// The samples of a component as codes from 0 (signed ones about the middle), and where each column takes its sample (sampled every dx).
struct Plane<'a> {
    d: &'a [i32],
    w: usize,
    dy: usize,
    off: i32,
}
impl<'a> Plane<'a> {
    fn of(c: &'a pn_j2k::Component) -> Plane<'a> {
        Plane { d: &c.data, w: c.width as usize, dy: c.dy.max(1) as usize, off: if c.signed { 1 << (c.bits - 1) } else { 0 } }
    }
    #[inline(always)]
    fn row(&self, y: usize) -> &'a [i32] {
        let r = (y / self.dy).min(self.d.len() / self.w.max(1) - 1);
        &self.d[r * self.w..(r + 1) * self.w]
    }
}

/// A decoded picture as a pixel buffer the renderer takes: RGB, X'Y'Z' and grey as 16 bits (`l64r`), YCbCr as it is sampled (bi-planar, 8 or
/// 16 bits).
pub fn buffer(img: &pn_j2k::Image, kind: Kind) -> Result<NewPixelBuffer> {
    let c = &img.components;
    ensure!(!c.is_empty() && c.iter().all(|p| p.width > 0 && p.height > 0), "a picture without samples");
    let (w, h) = (c[0].width as usize, c[0].height as usize);
    // for every column of the picture, the column of each component
    let cols: Vec<Vec<usize>> = c.iter().map(|p| (0..w).map(|x| (x / p.dx.max(1) as usize).min(p.width as usize - 1)).collect()).collect();
    let planes: Vec<Plane> = c.iter().map(Plane::of).collect();
    match kind {
        Kind::Rgb | Kind::Xyz | Kind::Grey => {
            let grey = kind == Kind::Grey || c.len() < 3;
            let alpha = if grey { (c.len() == 2).then_some(1) } else { (c.len() >= 4).then_some(3) };
            // codes to 16 bits, by table (of more than 16 bits the highest 16: a file may say 31)
            let over: Vec<u32> = c.iter().map(|p| (p.bits as u32).saturating_sub(16)).collect();
            let tables: Vec<Vec<u16>> = c
                .iter()
                .map(|p| {
                    let max = (1u32 << p.bits.min(16)) - 1;
                    (0..=max).map(|v| (v as f64 * 65535.0 / max as f64).round() as u16).collect()
                })
                .collect();
            let pick: Vec<usize> = if grey { vec![0, 0, 0] } else { vec![0, 1, 2] };
            let mut pb = PixelBuffer::new(w as u32, h as u32, pn_gpu::fourcc(b"l64r"))?;
            pb.map_write(0, |p, row| {
                rows(p, row, h, |y0, part| {
                    for (i, line) in part.chunks_mut(row).enumerate() {
                        let y = y0 + i;
                        if y >= h {
                            break;
                        }
                        let src: Vec<&[i32]> = planes.iter().map(|q| q.row(y)).collect();
                        let at = |k: usize, x: usize| -> u16 {
                            let t = &tables[k];
                            t[((src[k][cols[k][x]] + planes[k].off).max(0) as usize >> over[k]).min(t.len() - 1)]
                        };
                        for (x, px) in line[..w * 8].as_chunks_mut::<8>().0.iter_mut().enumerate() {
                            let v = [at(pick[0], x), at(pick[1], x), at(pick[2], x), alpha.map_or(u16::MAX, |k| at(k, x))];
                            for (j, v) in v.iter().enumerate() {
                                px[j * 2..j * 2 + 2].copy_from_slice(&v.to_le_bytes());
                            }
                        }
                    }
                })
            })?;
            Ok(pb)
        }
        Kind::Ycc => {
            ensure!(c.len() >= 3, "YCbCr of {} components", c.len());
            let bits = c[0].bits;
            let (sx, sy) = (c[1].dx.max(1), c[1].dy.max(1));
            // 4:2:0 of more than 10 bits goes as 4:2:2 of 16 (its rows of colour twice)
            let code: &[u8; 4] = match (bits, sx, sy) {
                (0..=8, 2, 2) => b"420v",
                (0..=8, 2, _) => b"422v",
                (0..=8, _, _) => b"444v",
                (9..=10, 2, 2) => b"x420",
                (_, 2, _) => b"sv22",
                _ => b"sv44",
            };
            let (cw, ch) = match code {
                b"422v" | b"sv22" => (2, 1),
                b"420v" | b"x420" => (2, 2),
                _ => (1, 1),
            };
            let wide = bits > 8;
            // (to the top of 8 or 16 bits)
            let (up, down) = ((if wide { 16 } else { 8u32 }).saturating_sub(bits as u32), (bits as u32).saturating_sub(16));
            let mut pb = PixelBuffer::new(w as u32, h as u32, pn_gpu::fourcc(code))?;
            pb.map_write_all(|planes_out| -> Result<()> {
                let [luma, chroma] = planes_out else { bail!("the buffer has other planes") };
                let code_of = |k: usize, v: i32| ((v + planes[k].off).max(0) as u32) >> down << up;
                rows(luma.0, luma.1, h, |y0, part| {
                    for (i, line) in part.chunks_mut(luma.1).enumerate() {
                        let y = y0 + i;
                        if y >= h {
                            break;
                        }
                        let src = planes[0].row(y);
                        if wide {
                            for (x, d) in line[..w * 2].as_chunks_mut::<2>().0.iter_mut().enumerate() {
                                d.copy_from_slice(&(code_of(0, src[x]) as u16).to_le_bytes());
                            }
                        } else {
                            for (x, d) in line[..w].iter_mut().enumerate() {
                                *d = code_of(0, src[x]) as u8;
                            }
                        }
                    }
                });
                let (rw, rh) = (w.div_ceil(cw), h.div_ceil(ch));
                rows(chroma.0, chroma.1, rh, |y0, part| {
                    for (i, line) in part.chunks_mut(chroma.1).enumerate() {
                        let y = y0 + i;
                        if y >= rh {
                            break;
                        }
                        let (b, r) = (planes[1].row(y * ch), planes[2].row(y * ch));
                        for x in 0..rw {
                            let (cb, cr) = (code_of(1, b[cols[1][x * cw]]), code_of(2, r[cols[2][x * cw]]));
                            if wide {
                                line[x * 4..x * 4 + 2].copy_from_slice(&(cb as u16).to_le_bytes());
                                line[x * 4 + 2..x * 4 + 4].copy_from_slice(&(cr as u16).to_le_bytes());
                            } else {
                                line[x * 2] = cb as u8;
                                line[x * 2 + 1] = cr as u8;
                            }
                        }
                    }
                });
                Ok(())
            })??;
            Ok(pb)
        }
    }
}

/// The size that a sample says its picture has.
pub fn size(d: &[u8]) -> Option<(u32, u32)> {
    let x = pn_j2k::info(pn_j2k::jp2::codestream(d)?.0).ok()?;
    Some((x.width, x.height))
}
/// A picture of an MXF track (or of any container) of JPEG 2000.
pub fn frame(t: &VTrack, i: i64, sample: u32, d: &[u8], reduce: u8) -> Result<(VideoFrame, Option<Fault>)> {
    let wrong = |e: pn_j2k::Error| {
        let fault = if matches!(e, pn_j2k::Error::Unsupported(_)) { Fault::Decoder } else { Fault::Damaged };
        anyhow!(MediaError::new(fault, format!("frame {i} of {}: {e}", t.path.display())))
    };
    let (cs, colour) = pn_j2k::jp2::codestream(d).ok_or_else(|| wrong(pn_j2k::Error::Damaged("no codestream".into())))?;
    let x = pn_j2k::info(cs).map_err(wrong)?;
    // (one wrong bit in a header says another depth: such a frame has other colours)
    if x.components.len() >= 3 && x.components[..3].iter().any(|c| c.bits != x.components[0].bits) {
        return Err(wrong(pn_j2k::Error::Damaged("components of several depths".into())));
    }
    let desc = &t.desc;
    // (the colours are what the descriptor says, or by the profile where it says nothing: `codec::apply_j2k` and `detect`)
    let kind = if desc.tags.primaries == 10 && x.components.len() >= 3 {
        Kind::Xyz
    } else if x.components.len() >= 3 && x.components[1].dx == 1 && x.components[1].dy == 1 && desc.chroma == 444 && !x.mct {
        Kind::Ycc
    } else {
        kind_of(&x, colour, false)
    };
    // RGB and XYZ of one tile: the wavelets and what follows them on the GPU (j2c_gpu)
    let on_gpu = match matches!(kind, Kind::Rgb | Kind::Xyz) {
        true => match pn_j2k::coefficients(cs, &pn_j2k::Options { reduce }).map_err(wrong)? {
            Some(co) => super::j2c_gpu::buffer(&co, kind)?.map(|pb| (pb, co.damaged)),
            None => None,
        },
        false => None,
    };
    let (pb, damaged) = match on_gpu {
        Some(v) => v,
        None => {
            let img = pn_j2k::decode(cs, &pn_j2k::Options { reduce }).map_err(wrong)?;
            (buffer(&img, kind)?, img.damaged)
        }
    };
    let run = &t.runs[t.run_of(sample)];
    let mut f = run.proto.frame(pb.freeze(), i, t.pts(i), t.dur(i))?;
    if kind == Kind::Ycc {
        f.color.full_range = desc.tags.full_range;
    }
    let bad = damaged > 0;
    if bad {
        logw!("media", "frame {i} of {}: {damaged} damaged tiles", t.path.display());
    }
    f.concealed = bad;
    Ok((f, bad.then_some(Fault::Damaged)))
}

/// A still of a file of a codestream, as floats (its codes: RGB, X'Y'Z', or YCbCr made RGB), and its colour space.
pub fn image(data: &[u8]) -> Result<Image> {
    let (cs, colour) = pn_j2k::jp2::codestream(data).context("no JPEG 2000 codestream")?;
    let x = pn_j2k::info(cs).map_err(|e| anyhow!("{e}"))?;
    ensure!(x.width as usize * x.height as usize <= super::image::MAX_PIXELS, "image size {}x{} is not supported", x.width, x.height);
    let img = pn_j2k::decode(cs, &pn_j2k::Options::default()).map_err(|e| anyhow!("{e}"))?;
    ensure!(img.damaged == 0, "{} of its tiles are damaged", img.damaged);
    let kind = kind_of(&x, colour, true);
    let c = &img.components;
    let (w, h) = (c[0].width as usize, c[0].height as usize);
    let val = |k: usize, x: usize, y: usize| -> f32 {
        let p = &c[k];
        let (xx, yy) = ((x / p.dx as usize).min(p.width as usize - 1), (y / p.dy as usize).min(p.height as usize - 1));
        let v = p.data[yy * p.width as usize + xx] + if p.signed { 1 << (p.bits - 1) } else { 0 };
        v as f32 / ((1u64 << p.bits) - 1) as f32
    };
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            px.push(match kind {
                Kind::Grey => {
                    let v = val(0, x, y);
                    [v, v, v, if c.len() == 2 { val(1, x, y) } else { 1.0 }]
                }
                Kind::Rgb | Kind::Xyz => [val(0, x, y), val(1, x, y), val(2, x, y), if c.len() >= 4 { val(3, x, y) } else { 1.0 }],
                Kind::Ycc => {
                    // (sYCC of JP2: the matrix of BT.601, full range; T.800 Annex I)
                    let (l, b, r) = (val(0, x, y), val(1, x, y) - 0.5, val(2, x, y) - 0.5);
                    [l + 1.402 * r, l - 0.344_136 * b - 0.714_136 * r, l + 1.772 * b, 1.0]
                }
            });
        }
    }
    Ok(Image { w: w as u32, h: h as u32, px, color_space: heard(cs).unwrap_or(space(kind)).into() })
}
/// The colour space that the pictures of a kind are in.
pub fn space(kind: Kind) -> &'static str {
    if kind == Kind::Xyz { "dcdm" } else { "srgb" }
}
/// What an import needs to know of a file of a codestream: size, depth, alpha, its kind in words, its space and why.
pub fn facts(head: &[u8]) -> Result<(u32, u32, u8, bool, String, &'static str, String)> {
    let (cs, colour) = pn_j2k::jp2::codestream(head).context("no JPEG 2000 codestream")?;
    let x = pn_j2k::info(cs).map_err(|e| anyhow!("{e}"))?;
    let kind = kind_of(&x, colour, true);
    let alpha = x.components.len() == 4 || x.components.len() == 2;
    if let Some(s) = heard(cs) {
        return Ok((x.width, x.height, x.components[0].bits, alpha, x.profile(), s, "written by Pounce".into()));
    }
    let why = match kind {
        Kind::Xyz => "a profile of digital cinema: X'Y'Z' of SMPTE ST 428-1".to_string(),
        _ if colour.is_some() => format!("the colour space of its JP2 header ({})", colour.unwrap_or(0)),
        _ => "a codestream says nothing of its colours: sRGB assumed".to_string(),
    };
    Ok((x.width, x.height, x.components[0].bits, alpha, x.profile(), space(kind), why))
}

/// A still as a codestream (RGB, or RGBA with `alpha`) of 8, 10, 12 or 16 bits (0: 12): reversible, what has as many bits comes back exactly.
pub fn write(img: &Image, alpha: bool, bits: u8, ht: bool) -> Result<Vec<u8>> {
    let bits = if bits == 0 { 12 } else { bits };
    ensure!(matches!(bits, 8 | 10 | 12 | 16), "JPEG 2000 is written in 8, 10, 12 or 16 bits, not {bits}");
    let max = ((1u32 << bits) - 1) as f32;
    let n = (img.w * img.h) as usize;
    ensure!(n > 0 && img.px.len() == n, "a picture of {} pixels for {} × {}", img.px.len(), img.w, img.h);
    let comps = if alpha { 4 } else { 3 };
    let planes: Vec<Vec<i32>> =
        (0..comps).map(|c| img.px.iter().map(|p| (p[c].clamp(0.0, 1.0) * max).round() as i32).collect()).collect();
    let mut levels = 5u8;
    while levels > 0 && (img.w >> levels < 4 || img.h >> levels < 4) {
        levels -= 1;
    }
    let pic = pn_j2k::Picture {
        width: img.w,
        height: img.h,
        planes: planes.iter().map(|d| pn_j2k::Plane { data: d, dx: 1, dy: 1, bits, signed: false }).collect(),
    };
    let cs = pn_j2k::encode(&pic, &pn_j2k::Settings { levels, ht, rsiz: if ht { 0x4000 } else { 0 }, ..Default::default() }).map_err(|e| anyhow!("{e}"))?;
    said(cs, &img.color_space)
}
/// A codestream says nothing of its colours but in a comment (COM, T.800 A.9.2: Rcom 1, Latin text), which Pounce reads.
const SPACE: &str = "pounce.color_space=";
fn said(cs: Vec<u8>, space: &str) -> Result<Vec<u8>> {
    let text = format!("{SPACE}{space}");
    if space.is_empty() || !text.is_ascii() {
        return Ok(cs);
    }
    let at = pn_j2k::header::read_main(&cs).map_err(|e| anyhow!("{e}"))?.start;
    let com = [&[0xff, 0x64][..], &(text.len() as u16 + 4).to_be_bytes(), &[0, 1], text.as_bytes()].concat();
    Ok([&cs[..at], &com, &cs[at..]].concat())
}
/// What such a comment says, if it is a space that there is.
fn heard(cs: &[u8]) -> Option<&'static str> {
    let h = pn_j2k::header::read_main(cs).ok()?;
    h.comments.iter().find_map(|c| pn_color::find_space(c.strip_prefix(SPACE)?).map(|s| s.id))
}
