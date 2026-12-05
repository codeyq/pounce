//! Streams that another program made (ffmpeg, from outside) of known pictures: every sample comes back as it was (lossless), in every version,
//! coder, colour space, depth and slicing.
use super::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/ffv1");
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
/// The source as raw planes and the same as FFV1 in Matroska; None without ffmpeg.
fn make(name: &str, pix: &str, args: &[&str]) -> Option<(Vec<u8>, PathBuf)> {
    let d = dir();
    let (raw, mkv) = (d.join(format!("{name}.raw")), d.join(format!("{name}.mkv")));
    let src = ["-f", "lavfi", "-i", "testsrc2=size=96x54:rate=25,trim=end_frame=3,noise=alls=20:allf=t"];
    let ok = |a: &[&str], out: &Path| {
        Command::new("ffmpeg").args(["-v", "error", "-y"]).args(a).args(["-threads", "1"]).arg(out).status().is_ok_and(|s| s.success())
    };
    if !mkv.exists() && !ok(&[&src[..], &["-pix_fmt", pix, "-c:v", "ffv1"], args].concat(), &mkv) {
        return None;
    }
    // (RGB is compared with what that program decodes: its ways from the source to planes and to packed pixels, which the coder may ask for, round differently)
    let rgb = ["-i", mkv.to_str()?];
    if !raw.exists() && !ok(&[if pix.starts_with("gb") { &rgb } else { &src[..] }, &["-pix_fmt", pix, "-f", "rawvideo"]].concat(), &raw) {
        return None;
    }
    Some((std::fs::read(&raw).ok()?, mkv))
}
/// Every frame of the file, decoded, in the layout of ffmpeg's raw planes (16 bits little endian beyond 8).
fn decoded(mkv: &Path) -> Vec<u8> {
    let c = pn_demux::open(mkv).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    assert_eq!(t.codec, "ffv1");
    let v = t.video.as_ref().unwrap();
    let record = t.atoms.iter().find(|a| a.0 == "glbl").map(|a| a.1.clone());
    let mut d = Decoder::new(v.coded_w, v.coded_h, record.as_deref()).unwrap();
    let r = pn_demux::Reader::open(mkv).unwrap();
    let mut out = vec![];
    for s in t.samples.iter() {
        let mut b = vec![0u8; s.size as usize];
        r.read_at(s.offset, &mut b).unwrap();
        let p = d.decode(&b).unwrap();
        // ffmpeg's planar RGB is G, B, R
        let order: Vec<usize> =
            if p.rgb { [1, 2, 0].into_iter().chain(3..p.planes.len()).collect() } else { (0..p.planes.len()).collect() };
        for i in order {
            for x in &p.planes[i] {
                if p.bits > 8 { out.extend(x.to_le_bytes()) } else { out.push(*x as u8) }
            }
        }
    }
    out
}

#[test]
fn every_kind_is_lossless() {
    let cases: &[(&str, &str, &[&str])] = &[
        ("v3_range_420", "yuv420p", &["-level", "3", "-coder", "1", "-slices", "4", "-slicecrc", "1", "-g", "1"]),
        ("v3_table_422_10", "yuv422p10le", &["-level", "3", "-coder", "2", "-slices", "6", "-g", "1"]),
        ("v3_golomb_444", "yuv444p", &["-level", "3", "-coder", "0", "-slices", "4", "-g", "1"]),
        ("v1_golomb_420", "yuv420p", &["-level", "1", "-coder", "0", "-g", "1"]),
        ("v1_range_gray", "gray", &["-level", "1", "-coder", "1", "-g", "1"]),
        ("v0_golomb", "yuv420p", &["-level", "0", "-coder", "0", "-g", "1"]),
        ("v3_rgb", "gbrp", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "1"]),
        ("v3_rgb10", "gbrp10le", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "1"]),
        ("v3_yuva", "yuva420p", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "1"]),
        ("v3_gop", "yuv420p", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "3"]),
        ("v1_gop", "yuv420p", &["-level", "1", "-coder", "1", "-g", "3"]),
        ("v3_12", "yuv420p12le", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "1"]),
        ("v3_16", "yuv444p16le", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "1"]),
        ("v3_16_golomb", "yuv422p16le", &["-level", "3", "-coder", "0", "-slices", "4", "-g", "1"]),
        ("v1_gray16", "gray16le", &["-level", "1", "-coder", "1", "-g", "1"]),
        ("v3_rgb12", "gbrp12le", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "1"]),
        // (what ffmpeg makes when nobody asks for anything is coded with Golomb Rice up to 8 bits, RGB too)
        ("plain_rgb", "gbrp", &[]),
        ("plain_rgba", "gbrap", &[]),
        ("plain_yuva", "yuva444p", &[]),
        ("v3_golomb_rgb_gop", "gbrp", &["-level", "3", "-coder", "0", "-slices", "9", "-g", "3"]),
        ("v3_golomb_rgb_large", "gbrp", &["-level", "3", "-coder", "0", "-context", "1", "-slices", "4", "-g", "1"]),
        ("v1_golomb_rgb", "gbrp", &["-level", "1", "-coder", "0", "-g", "1"]),
        ("v0_golomb_rgb", "gbrp", &["-level", "0", "-coder", "0", "-g", "1"]),
        ("v3_rgba16", "gbrap16le", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "1"]),
        ("v3_rgba10", "gbrap10le", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "1"]),
        ("v3_rgb16", "gbrp16le", &["-level", "3", "-coder", "1", "-slices", "4", "-g", "1"]),
        ("v3_yuva_golomb", "yuva422p", &["-level", "3", "-coder", "0", "-slices", "4", "-g", "1"]),
    ];
    let (mut done, mut wrong) = (0, vec![]);
    for (name, pix, args) in cases {
        let Some((raw, mkv)) = make(name, pix, args) else { continue };
        let got = decoded(&mkv);
        let first = got.iter().zip(&raw).position(|(a, b)| a != b);
        if got.len() != raw.len() || first.is_some() {
            wrong.push(format!("{name}: {} bytes for {}, the first sample that differs is byte {first:?}", got.len(), raw.len()));
        }
        done += 1;
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    if done == 0 {
        pn_base::skips::missing("ffmpeg");
    }
}
#[test]
fn damage_is_said() {
    assert!(Decoder::new(0, 10, None).is_err());
    let mut d = Decoder::new(16, 16, None).unwrap();
    assert!(d.decode(&[]).is_err());
    // a record whose parity is wrong
    assert!(configuration(&[1, 2, 3, 4, 5, 6, 7, 8]).is_err());
    // a slice with parity (4.9.3) of which one byte is another: said, not shown
    let Some((_, mkv)) = make("v3_range_420", "yuv420p", &["-level", "3", "-coder", "1", "-slices", "4", "-slicecrc", "1", "-g", "1"])
    else {
        return pn_base::skips::missing("ffmpeg");
    };
    let c = pn_demux::open(&mkv).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    let record = t.atoms.iter().find(|a| a.0 == "glbl").map(|a| a.1.clone());
    let v = t.video.as_ref().unwrap();
    let mut d = Decoder::new(v.coded_w, v.coded_h, record.as_deref()).unwrap();
    let s = &t.samples[0];
    let mut b = vec![0u8; s.size as usize];
    pn_demux::Reader::open(&mkv).unwrap().read_at(s.offset, &mut b).unwrap();
    assert!(d.decode(&b).is_ok());
    let n = b.len() / 3;
    b[n] ^= 0x10;
    assert!(matches!(d.decode(&b), Err(Error::Damaged(w)) if w.contains("parity")));
}
