//! Outside programs that are installed on the reference Mac (OpenJPEG's opj_compress and opj_decompress, OpenJPH's ojph_compress and
//! ojph_expand), what they make of an input measured from outside; and the scratch folder of the tests.
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/j2k").join(format!("{name}.{}", std::process::id()));
    std::fs::create_dir_all(&d).expect("scratch directory");
    d
}
/// The folder of the T.803 codestreams (and the HTJ2K streams beside them), or None where it is not there: the test then says so and passes over
/// them (they are not part of every copy of the sources).
pub fn conformance() -> Option<PathBuf> {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance");
    if d.join("COPYRIGHT").is_file() {
        Some(d)
    } else {
        pn_base::skips::missing("the folder tests/conformance (codestreams of ITU-T T.803)");
        None
    }
}
/// Removes a folder that `scratch` made, by its path.
pub fn clean(d: &Path) {
    if d.to_string_lossy().contains("/target/scratch/j2k/") {
        let _ = std::fs::remove_dir_all(d);
    }
}
pub fn have(tool: &str) -> bool {
    let ok = Command::new(tool).arg("-h").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok();
    if !ok {
        println!("skipped: no {tool}");
    }
    ok
}
/// Runs a program and waits at most a minute for it.
pub fn run(tool: &str, args: &[&str]) -> Result<(), String> {
    let mut c = Command::new(tool).args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let t = Instant::now();
    loop {
        if let Some(s) = c.try_wait().map_err(|e| e.to_string())? {
            let o = c.wait_with_output().map_err(|e| e.to_string())?;
            return if s.success() {
                Ok(())
            } else {
                Err(format!("{tool} {args:?}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
            };
        }
        if t.elapsed() > Duration::from_secs(60) {
            let _ = c.kill();
            let _ = c.wait();
            return Err(format!("{tool} {args:?} did not end in a minute"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// What a component is: its size, depth, sign, sampling.
#[derive(Clone, Copy, Debug)]
pub struct Want {
    pub w: usize,
    pub h: usize,
    pub bits: u8,
    pub signed: bool,
    pub dx: u8,
    pub dy: u8,
}
pub fn wants(img: &pn_j2k::Image) -> Vec<Want> {
    img.components
        .iter()
        .map(|c| Want { w: c.width as usize, h: c.height as usize, bits: c.bits, signed: c.signed, dx: c.dx, dy: c.dy })
        .collect()
}
/// The components that opj_decompress makes of a codestream. It writes every component at the size of the picture (sample by sample
/// repeated): the samples of the component are taken back out of that.
pub fn opj_decode(file: &Path, want: &[Want], reduce: u8) -> Result<Vec<Vec<i32>>, String> {
    let out = file.with_extension(format!("r{reduce}.pgx"));
    let r = reduce.to_string();
    let mut a = vec!["-i", file.to_str().unwrap(), "-o", out.to_str().unwrap(), "-quiet"];
    if reduce > 0 {
        a.extend(["-r", &r]);
    }
    run("opj_decompress", &a)?;
    let mut comps = vec![];
    for (i, w) in want.iter().enumerate() {
        let p = file.with_extension(format!("r{reduce}_{i}.pgx"));
        let d = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let _ = std::fs::remove_file(&p);
        let end = d.iter().position(|b| *b == b'\n').ok_or("no PGX header")?;
        let head = String::from_utf8_lossy(&d[..end]).to_string();
        let f: Vec<&str> = head.split_whitespace().collect();
        let (big, signed, bits) = (f[1] == "ML", f[2] == "-", f[3].parse::<u32>().map_err(|e| e.to_string())?);
        let (fw, fh) = (f[4].parse::<usize>().map_err(|e| e.to_string())?, f[5].parse::<usize>().map_err(|e| e.to_string())?);
        let b = if bits <= 8 {
            1
        } else if bits <= 16 {
            2
        } else {
            4
        };
        let body = &d[end + 1..];
        let all: Vec<i32> = body
            .chunks(b)
            .take(fw * fh)
            .map(|c| {
                let u = match b {
                    1 => c[0] as u32,
                    2 if big => u16::from_be_bytes([c[0], c[1]]) as u32,
                    2 => u16::from_le_bytes([c[0], c[1]]) as u32,
                    _ if big => u32::from_be_bytes([c[0], c[1], c[2], c[3]]),
                    _ => u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                };
                if signed && bits < 32 { ((u << (32 - bits)) as i32) >> (32 - bits) } else { u as i32 }
            })
            .collect();
        if (fw, fh) == (w.w, w.h) {
            comps.push(all);
        } else {
            // repeated: every dx-th of every dy-th row
            let (sx, sy) = (fw / w.w.max(1), fh / w.h.max(1));
            if sx * w.w != fw && fw.div_ceil(w.dx as usize) != w.w {
                return Err(format!("component {i}: {fw} x {fh} for {} x {}", w.w, w.h));
            }
            let (sx, sy) = (if sx * w.w == fw { sx } else { w.dx as usize }, if sy * w.h == fh { sy } else { w.dy as usize });
            comps.push((0..w.h).flat_map(|y| (0..w.w).map(move |x| (y * sy, x * sx))).map(|(y, x)| all[y * fw + x]).collect());
        }
    }
    Ok(comps)
}
/// Samples of components one after the other: a byte each up to 8 bits, two (little or big endian) above.
pub fn raw(d: &[u8], sizes: &[(usize, u8, bool)], big: bool) -> Result<Vec<Vec<i32>>, String> {
    let mut at = 0;
    let mut out = vec![];
    for &(n, bits, signed) in sizes {
        let b = if bits <= 8 { 1 } else { 2 };
        let s = d.get(at..at + n * b).ok_or(format!("{} bytes, fewer than the components need", d.len()))?;
        at += n * b;
        out.push(
            s.chunks(b)
                .map(|c| {
                    let u = if b == 1 {
                        c[0] as u32
                    } else if big {
                        u16::from_be_bytes([c[0], c[1]]) as u32
                    } else {
                        u16::from_le_bytes([c[0], c[1]]) as u32
                    };
                    if signed {
                        // (the programs write the low `bits` of a signed sample)
                        let sh = 32 - bits as u32;
                        ((u << sh) as i32) >> sh
                    } else {
                        u as i32
                    }
                })
                .collect(),
        );
    }
    Ok(out)
}
/// Largest difference of two sets of components.
pub fn largest(a: &[Vec<i32>], b: &[Vec<i32>]) -> i64 {
    a.iter()
        .zip(b)
        .map(
            |(x, y)| {
                if x.len() != y.len() { i64::MAX } else { x.iter().zip(y).map(|(p, q)| (*p as i64 - *q as i64).abs()).max().unwrap_or(0) }
            },
        )
        .max()
        .unwrap_or(0)
}
/// The components that ffmpeg's decoder makes of a codestream (used where opj_decompress turns three components that are subsampled into RGB).
pub fn ffmpeg_decode(file: &Path, want: &[Want]) -> Result<Vec<Vec<i32>>, String> {
    let bits = want[0].bits;
    let sub = match (want.len(), want.get(1).map(|w| (w.dx, w.dy))) {
        (1, _) => "gray",
        (_, Some((2, 1))) => "yuv422p",
        (_, Some((2, 2))) => "yuv420p",
        _ => "yuv444p",
    };
    let fmt = match (sub, bits) {
        ("gray", 8) => "gray".to_string(),
        ("gray", b) => format!("gray{b}le"),
        (s, 8) => s.to_string(),
        (s, b) => format!("{s}{b}le"),
    };
    let out = file.with_extension("ff.raw");
    run(
        "ffmpeg",
        &[
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-i",
            file.to_str().unwrap(),
            "-f",
            "rawvideo",
            "-pix_fmt",
            &fmt,
            out.to_str().unwrap(),
        ],
    )?;
    let d = std::fs::read(&out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&out);
    let sizes: Vec<(usize, u8, bool)> = want.iter().map(|w| (w.w * w.h, w.bits, w.signed)).collect();
    raw(&d, &sizes, false)
}
/// Planar samples as OpenJPH reads and writes `.yuv`: a byte each up to 8 bits, two little-endian above.
pub fn write_yuv(f: &Path, comps: &[Vec<i32>], bits: u8) {
    let mut d = vec![];
    for c in comps {
        for v in c {
            if bits <= 8 {
                d.push(*v as u8);
            } else {
                d.extend_from_slice(&(*v as u16).to_le_bytes());
            }
        }
    }
    std::fs::write(f, d).unwrap();
}
/// What ojph_expand makes of a codestream (three components with the colour transform come as a PPM: it writes no `.yuv` of them).
pub fn ojph_decode(file: &Path, want: &[Want]) -> Result<Vec<Vec<i32>>, String> {
    let d = std::fs::read(file).map_err(|e| e.to_string())?;
    if want.len() == 3 && pn_j2k::info(&d).is_ok_and(|x| x.mct) {
        let out = file.with_extension("ojph.ppm");
        run("ojph_expand", &["-i", file.to_str().unwrap(), "-o", out.to_str().unwrap()])?;
        let p = std::fs::read(&out).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&out);
        // P6, width, height, maxval, one white space, then samples (two bytes, big-endian, above 255)
        let mut fields = 0;
        let mut at = 0;
        while fields < 4 {
            while p[at].is_ascii_whitespace() {
                at += 1;
            }
            while !p[at].is_ascii_whitespace() {
                at += 1;
            }
            fields += 1;
        }
        at += 1;
        let b = if want[0].bits > 8 { 2 } else { 1 };
        let n = want[0].w * want[0].h;
        let mut c: Vec<Vec<i32>> = (0..3).map(|_| Vec::with_capacity(n)).collect();
        for i in 0..n * 3 {
            let s = &p[at + i * b..at + i * b + b];
            c[i % 3].push(if b == 1 { s[0] as i32 } else { u16::from_be_bytes([s[0], s[1]]) as i32 });
        }
        return Ok(c);
    }
    let out = file.with_extension("ojph.yuv");
    run("ojph_expand", &["-i", file.to_str().unwrap(), "-o", out.to_str().unwrap()])?;
    let d = std::fs::read(&out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&out);
    let sizes: Vec<(usize, u8, bool)> = want.iter().map(|w| (w.w * w.h, w.bits, w.signed)).collect();
    raw(&d, &sizes, false)
}
