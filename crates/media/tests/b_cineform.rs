//! CineForm through the media layer: MOV and AVI, 4:2:2 at 10 bits, RGB and RGBA at 12, groups of two, at full and at half size; what a clip says
//! of itself; damage that is said. The clips are the codec's reference vectors (`crates/cineform/tests/vectors`), rewrapped by ffmpeg, and clips
//! that ffmpeg's encoder makes.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};

fn vector(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../cineform/tests/vectors").join(format!("{name}.mov"))
}
/// The clip in the container `ext` ("mov" as it is, or rewrapped by ffmpeg).
fn wrapped(name: &str, ext: &str) -> Option<PathBuf> {
    if ext == "mov" {
        return Some(vector(name));
    }
    let src = vector(name);
    make(&format!("cineform-{name}.{ext}"), |p| {
        run("ffmpeg", &["-v", "error", "-y", "-i", src.to_str().unwrap(), "-c", "copy", p]);
    })
}
/// The samples of the clip's video track, in order.
fn samples(p: &Path) -> Vec<Vec<u8>> {
    let c = pn_demux::open(&vector(p.file_stem().unwrap().to_str().unwrap().trim_start_matches("cineform-"))).unwrap();
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
    t.samples.iter().map(|s| c.read_sample(t, s).unwrap()).collect()
}
/// What the codec gives for picture `i` of a clip whose samples are `s`: the second picture of a group comes from the sample before.
fn picture(s: &[Vec<u8>], i: usize, half: bool) -> pn_cineform::Picture {
    if pn_cineform::is_second(&s[i]) {
        pn_cineform::decode_group(&s[i - 1], half, 4).unwrap().swap_remove(1)
    } else {
        pn_cineform::decode(&s[i], half, 4).unwrap()
    }
}
fn plane16(f: &VideoFrame, plane: usize, samples: usize, rows: usize) -> Vec<u16> {
    let mut v = vec![];
    f.pb.map_read(plane, |d, row| {
        for y in 0..rows {
            v.extend(d[y * row..][..samples * 2].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)));
        }
    })
    .unwrap();
    v
}
/// The frame holds the picture as it is: 4:2:2 in the high ten bits of 16 (`x422`), RGB(A) of 12 bits scaled to 16 (`l64r`).
fn same(f: &VideoFrame, p: &pn_cineform::Picture, what: &str) {
    let (w, h) = (p.width as usize, p.height as usize);
    assert_eq!((f.pb.width() as usize, f.pb.height() as usize), (w, h), "{what}: size");
    match p.kind {
        pn_cineform::Kind::Yuv422 => {
            assert_eq!(pn_gpu::fourcc_str(f.pb.format()), "x422", "{what}");
            let luma = plane16(f, 0, w, h);
            assert_eq!(luma, p.planes[0].data.iter().map(|v| v << 6).collect::<Vec<_>>(), "{what}: luma");
            let c = plane16(f, 1, w, h);
            let (cb, cr): (Vec<u16>, Vec<u16>) =
                (c.iter().step_by(2).map(|v| v >> 6).collect(), c.iter().skip(1).step_by(2).map(|v| v >> 6).collect());
            assert_eq!((cb, cr), (p.planes[1].data.clone(), p.planes[2].data.clone()), "{what}: colours");
        }
        _ => {
            assert_eq!(pn_gpu::fourcc_str(f.pb.format()), "l64r", "{what}");
            let got = plane16(f, 0, w * 4, h);
            let max = (1u32 << p.bits) - 1;
            for k in 0..w * h {
                for c in 0..4 {
                    let want = p.planes.get(c).map_or(65535, |pl| ((pl.data[k] as u32 * 65535 + max / 2) / max) as u16);
                    assert_eq!(got[k * 4 + c], want, "{what}: sample {k} of {c}");
                }
            }
        }
    }
}

/// Every vector in MOV and in AVI: what the clip says, and every frame at full and at half size as the codec decodes it.
#[test]
fn mov_and_avi_as_the_codec_decodes_them() {
    home();
    if !have_ffmpeg() {
        pn_base::skips::missing("ffmpeg");
        return;
    }
    let vectors = [
        ("sdk422", (192, 108), 10, 422, false, 2),
        ("ff422", (192, 108), 10, 422, false, 1),
        ("sdk444", (128, 72), 12, 0, false, 1),
        ("sdk4444", (128, 72), 12, 0, true, 1),
        ("ff4444", (128, 72), 12, 0, true, 1),
        ("sdk422g2", (160, 96), 10, 422, false, 4),
        ("sdk422i", (160, 96), 10, 422, false, 2),
    ];
    for (name, (w, h), bits, chroma, alpha, frames) in vectors {
        for ext in ["mov", "avi"] {
            let Some(f) = wrapped(name, ext) else { continue };
            let what = format!("{name}.{ext}");
            let m = probe(&f).unwrap_or_else(|e| panic!("{what}: {e:#}"));
            let v = &m.video[0];
            assert_eq!((v.codec.as_str(), v.width, v.height, v.frames), ("cineform", w, h, frames), "{what}");
            assert_eq!((v.bit_depth, v.chroma, v.alpha), (bits, chroma, alpha), "{what}");
            assert!(v.profile.starts_with("CineForm"), "{what}: {}", v.profile);
            assert_eq!(v.profile.contains("groups of two"), name.ends_with("g2"), "{what}: {}", v.profile);
            assert_eq!(v.interlaced, name.ends_with('i'), "{what}: interlaced");
            let s = samples(&f);
            let full = open_video(&f, 0, OpenOptions::default()).unwrap();
            // (out of order: a second picture of a group asks for the group before it)
            for i in (0..frames as usize).rev() {
                let fr = full.get(i as i64).unwrap_or_else(|e| panic!("{what} frame {i}: {e:#}"));
                assert!(!fr.concealed, "{what} {i}");
                same(&fr, &picture(&s, i, false), &format!("{what} frame {i}"));
            }
            let half = open_video(&f, 0, OpenOptions { downscale: 2, ..OpenOptions::default() }).unwrap();
            for i in 0..frames as usize {
                let fr = half.get(i as i64).unwrap();
                assert_eq!((fr.pb.width(), fr.pb.height()), (w.div_ceil(2), h.div_ceil(2)), "{what}: half size");
                same(&fr, &picture(&s, i, true), &format!("{what} frame {i} at half size"));
            }
        }
    }
}

/// Clips of ffmpeg's encoder at a size that is no multiple of 32, in both containers: as ffmpeg decodes them, within 3 code values at 10 bits (ffmpeg
/// leaves out the offset that the SDK adds to the lowpass band; the SDK is the reference of `crates/cineform/tests/vectors.rs`).
#[test]
fn ffmpeg_clips_as_ffmpeg_decodes_them() {
    home();
    if !have_ffmpeg() {
        pn_base::skips::missing("ffmpeg");
        return;
    }
    for (pix, ext) in [("yuv422p10le", "mov"), ("yuv422p10le", "avi"), ("gbrp12le", "mov"), ("gbrap12le", "avi")] {
        let name = format!("cineform-ff-{pix}.{ext}");
        // (its encoder takes widths of 16; at 224 the chroma bands are 14 and 28 wide, whose rows lie 16 and 32 apart)
        let (w, h) = (224usize, 128usize);
        let Some(f) = make(&name, |p| {
            let v = format!("{},noise=alls=6:allf=t", source(w as u32, h as u32, "25", 3));
            run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &v, "-pix_fmt", pix, "-c:v", "cfhd", p]);
        }) else {
            continue;
        };
        let reference = run("ffmpeg", &["-v", "error", "-i", f.to_str().unwrap(), "-f", "rawvideo", "-pix_fmt", pix, "-"]);
        let src = open_video(&f, 0, OpenOptions::default()).unwrap();
        let rgb = pix.starts_with("gbr");
        let planes = if pix == "gbrap12le" { 4 } else { 3 };
        let per = if rgb { w * h * planes * 2 } else { w * h * 4 };
        let (mut most, mut sum, mut n) = (0u32, 0i64, 0i64);
        for (i, r) in reference.chunks_exact(per).enumerate() {
            let fr = src.get(i as i64).unwrap();
            let r: Vec<i32> = r.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c) as i32).collect();
            let mut cmp = |a: i32, b: i32, bits: u32| {
                let d = (a >> (bits - 10)) - (b >> (bits - 10));
                most = most.max(d.unsigned_abs());
                sum += d as i64;
                n += 1;
            };
            if rgb {
                let got = plane16(&fr, 0, w * 4, h);
                // ffmpeg's planes: G, B, R, A
                for k in 0..w * h {
                    for (c, plane) in [(0, 2), (1, 0), (2, 1), (3, 3)].into_iter().take(planes) {
                        cmp(((got[k * 4 + c] as u32 * 4095 + 32767) / 65535) as i32, r[plane * w * h + k], 12);
                    }
                }
            } else {
                let luma = plane16(&fr, 0, w, h);
                let c = plane16(&fr, 1, w, h);
                for k in 0..w * h {
                    cmp((luma[k] >> 6) as i32, r[k], 10);
                }
                for k in 0..w * h / 2 {
                    cmp((c[2 * k] >> 6) as i32, r[w * h + k], 10);
                    cmp((c[2 * k + 1] >> 6) as i32, r[w * h * 3 / 2 + k], 10);
                }
            }
        }
        println!(
            "{name}: against ffmpeg's decoder at most {most} at 10 bits, on average {:+.3} over {n} samples",
            sum as f64 / n.max(1) as f64
        );
        assert!(n > 0 && most <= 3, "{name}: {most} code values from ffmpeg's decoder");
    }
}

/// Who decodes CineForm: Pounce, as the list of decoders says.
#[test]
fn pounce_decodes_it() {
    let d = decoders().into_iter().find(|d| d.codec == "CineForm").expect("CineForm in the list");
    assert_eq!(d.by, "Pounce");
}

/// A damaged sample: its frame is an error that says it is damaged and which frame, the others are decoded.
#[test]
fn damage_is_said() {
    home();
    let f = dir().join(format!("cineform-damaged.{}.mov", std::process::id()));
    let mut d = std::fs::read(vector("sdk422")).unwrap();
    let s = samples(&vector("sdk422"));
    // the middle of the second sample, by where it is in the file
    let at = d.windows(64).position(|w| w == &s[1][s[1].len() / 2..s[1].len() / 2 + 64]).unwrap();
    for b in &mut d[at..at + 4096] {
        *b = 0xff;
    }
    std::fs::write(&f, &d).unwrap();
    let src = open_video(&f, 0, OpenOptions::default()).unwrap();
    assert!(src.get(0).is_ok(), "the first frame is whole");
    let Err(e) = src.get(1) else { panic!("the damaged frame is decoded") };
    let words = format!("{e:#}");
    assert!(words.contains("CineForm") && words.contains("frame 1"), "{words}");
    let _ = std::fs::remove_file(&f);
}

/// Speed: a UHD clip of 4:2:2 at 10 bits (ffmpeg's encoder, quality film1, 3.7 MB a picture) decoded through the media layer, at full and at half size;
/// pictures a second with the load of the machine beside them. Measured (`--ignored`).
#[test]
#[ignore]
fn uhd_at_full_and_half_size() {
    home();
    let Some(f) = make("cineform-uhd422.mov", |p| {
        let v = "testsrc2=s=3840x2160:r=24,noise=alls=3:allf=t,format=yuv422p10le";
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", v, "-frames:v", "24", "-c:v", "cfhd", "-quality", "film1", p]);
    }) else {
        return;
    };
    let load = || {
        String::from_utf8_lossy(&std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().unwrap().stdout)
            .trim()
            .to_string()
    };
    for (downscale, limit) in [(1u8, 12.0), (2, 30.0)] {
        let src = open_video(&f, 0, OpenOptions { downscale, ..OpenOptions::default() }).unwrap();
        let n = src.frame_count();
        // (once: what was decoded may be kept, and a second pass would read it from memory)
        let t = std::time::Instant::now();
        for i in 0..n {
            let fr = src.get(i).unwrap();
            assert_eq!(fr.pb.width(), 3840 / downscale as u32);
        }
        let fps = n as f64 / t.elapsed().as_secs_f64();
        println!("UHD 4:2:2 at 1/{downscale}: {fps:.1} pictures a second, load {}", load());
        assert!(fps >= limit, "UHD at 1/{downscale}: {fps:.1} pictures a second, at least {limit}");
    }
}
