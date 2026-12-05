//! The decoder against an open reference decoder: OpenJPEG (opj_decompress) agrees within one code value; where the stream is reversible, both give
//! the picture that was coded exactly.
mod common;
#[path = "common/picture.rs"]
mod picture;
use common::Want;
use pn_j2k::*;
use std::path::Path;

fn ours(d: &[u8], reduce: u8) -> pn_j2k::Image {
    decode(d, &Options { reduce }).unwrap_or_else(|e| panic!("{e}"))
}
fn comps(i: &Image) -> Vec<Vec<i32>> {
    i.components.iter().map(|c| c.data.clone()).collect()
}

/// T.803 streams of profiles 0 and 1: within one code value of OpenJPEG at full, half and quarter size; reversible ones exactly.
#[test]
fn conformance_streams() {
    let Some(dir) = common::conformance() else { return };
    if !common::have("opj_decompress") {
        return;
    }
    let mut seen = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let f = e.unwrap().path();
        if f.extension().is_none_or(|x| x != "j2k") || !f.file_name().unwrap().to_string_lossy().starts_with('p') {
            continue;
        }
        let d = std::fs::read(&f).unwrap();
        let x = info(&d).unwrap();
        let work = common::scratch("conf");
        let copy = work.join(f.file_name().unwrap());
        std::fs::copy(&f, &copy).unwrap();
        for reduce in 0..=x.levels.min(2) {
            let img = ours(&d, reduce);
            let Ok(r) = common::opj_decode(&copy, &common::wants(&img), reduce) else {
                // (OpenJPEG refuses p1_06 at a quarter of its size: tiles of 4 samples)
                println!("{}: reduced {reduce}: opj_decompress refuses it", f.display());
                continue;
            };
            let far = common::largest(&comps(&img), &r);
            let most = if x.reversible && reduce == 0 { 0 } else { 1 };
            assert!(far <= most, "{}: reduced {reduce}: {far} apart", f.display());
        }
        common::clean(&work);
        seen += 1;
    }
    assert_eq!(seen, 19);
}

/// A raw file of a made picture, as opj_compress reads it (`-F`): components one after the other, big-endian above 8 bits.
fn raw(m: &picture::Made, f: &Path) -> String {
    let mut d = vec![];
    for p in &m.planes {
        for v in &p.0 {
            if p.3 <= 8 {
                d.push(*v as u8);
            } else {
                d.extend_from_slice(&(*v as u16).to_be_bytes());
            }
        }
    }
    std::fs::write(f, d).unwrap();
    let subs: Vec<String> = m.planes.iter().map(|p| format!("{}x{}", p.1, p.2)).collect();
    let f = format!("{},{},{},{},{}", m.width, m.height, m.planes.len(), m.planes[0].3, if m.planes[0].4 { "s" } else { "u" });
    // (opj_compress 2.5.4 takes sampling only with 8 bits)
    if m.planes.iter().all(|p| (p.1, p.2) == (1, 1)) { f } else { format!("{f}@{}", subs.join(":")) }
}

/// Streams that OpenJPEG makes with every option it has: what Part 1 allows of progressions, precincts, tiles and offsets, layers, the styles of
/// code-blocks, ROI, POC, tile-parts, markers.
#[test]
fn every_option_of_openjpeg() {
    if !common::have("opj_compress") {
        return;
    }
    let work = common::scratch("options");
    let pics = [
        ("rgb8", picture::make(97, 61, 3, 8, false, (1, 1), 11)),
        ("grey12", picture::make(80, 75, 1, 12, false, (1, 1), 12)),
        ("signed16", picture::make(64, 48, 1, 16, true, (1, 1), 13)),
        // (four components: opj_decompress makes RGB of three whose colours are subsampled)
        ("yuva420", picture::make(66, 50, 4, 8, false, (2, 2), 14)),
        ("rgb12", picture::make(45, 37, 3, 12, false, (1, 1), 15)),
    ];
    let options: &[(&str, &str)] = &[
        ("plain", ""),
        ("irreversible", "-I -r 8"),
        ("rlcp", "-p RLCP -c [32,32],[16,16] -b 16,32"),
        ("rpcl", "-p RPCL -c [64,64],[32,32],[16,16]"),
        ("pcrl", "-p PCRL -t 37,29 -n 3"),
        ("cprl", "-p CPRL -SOP -EPH -r 30,10,1"),
        ("offsets", "-d 5,7 -t 31,23 -T 3,2 -n 3"),
        ("styles", "-M 63 -r 20,4,1"),
        ("bypass", "-M 1 -I -r 12"),
        ("levels", "-n 1 -b 8,8"),
        ("small blocks", "-b 4,4 -c [8,8],[4,4] -n 3"),
        ("roi", "-ROI c=0,U=3"),
        ("poc", "-POC T1=0,0,1,3,4,CPRL/T1=0,0,1,6,4,LRCP"),
        ("parts", "-TP R -TLM -PLT"),
        ("layers", "-r 50,20,8,2 -p LRCP"),
    ];
    let mut n = 0;
    for (pn, m) in &pics {
        let input = work.join(format!("{pn}.raw"));
        let f = raw(m, &input);
        for (on, o) in options {
            let out = work.join(format!("{pn}-{on}.j2k"));
            let mut a: Vec<&str> = vec!["-i", input.to_str().unwrap(), "-o", out.to_str().unwrap(), "-F", &f];
            a.extend(o.split_whitespace());
            // (OpenJPEG does not do everything with everything: what it refuses is not a test)
            if let Err(e) = common::run("opj_compress", &a) {
                println!(
                    "{pn} {on}: opj_compress refused it: {}",
                    e.lines().filter(|l| l.contains("ERROR") || l.contains("nable")).collect::<Vec<_>>().join(" ")
                );
                continue;
            }
            let d = std::fs::read(&out).unwrap();
            let x = info(&d).unwrap();
            let img = ours(&d, 0);
            let w = common::wants(&img);
            // (with -POC, OpenJPEG 2.5.4 does not code the picture it is given: its decoder and this one agree on what it did code)
            let lossless = x.reversible && !o.contains("-r ") && !o.contains("-ROI") && !o.contains("-POC");
            if lossless {
                assert_eq!(common::largest(&comps(&img), &m.components()), 0, "{pn} {on}: not the picture");
            }
            let refd = if w.len() == 3 && w[1].dx > 1 { common::ffmpeg_decode(&out, &w) } else { common::opj_decode(&out, &w, 0) }.unwrap();
            let far = common::largest(&comps(&img), &refd);
            // (OpenJPEG synthesizes the high bands of 9/7 with 1.625732422 for 2/K, dwt.c "BUG_WEIRD_TWO_INVK": 3e-5 off, 2 code values at 16 bits)
            let most = if lossless {
                0
            } else if m.planes[0].3 > 12 {
                2
            } else {
                1
            };
            assert!(far <= most, "{pn} {on}: {far} apart from the reference");
            if x.levels >= 1 && !(w.len() == 3 && w[1].dx > 1) {
                let half = ours(&d, 1);
                let r = common::opj_decode(&out, &common::wants(&half), 1).unwrap();
                assert!(common::largest(&comps(&half), &r) <= 1, "{pn} {on}: half size apart");
            }
            n += 1;
        }
    }
    common::clean(&work);
    println!("{n} streams");
    assert!(n >= 74, "only {n} streams were made");
}

/// What is cut short or damaged is an error or a picture marked damaged, never a panic or a hang.
#[test]
fn damage_is_said() {
    let m = picture::make(64, 64, 3, 8, false, (1, 1), 16);
    let d = encode(&m.picture(), &Settings { tile: Some((32, 32)), ..Settings::default() }).unwrap();
    for cut in [10, 60, 150, d.len() / 2, d.len() - 3] {
        if let Ok(i) = decode(&d[..cut], &Options::default()) {
            assert!(i.damaged > 0, "cut at {cut}: whole");
        }
    }
    let mut s = 99u64;
    for _ in 0..300 {
        let mut x = d.clone();
        for _ in 0..4 {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let i = (s >> 33) as usize % x.len();
            x[i] = (s >> 20) as u8;
        }
        let _ = decode(&x, &Options::default());
    }
    let _ = Want { w: 0, h: 0, bits: 0, signed: false, dx: 1, dy: 1 };
}

/// A packet header whose last byte is 0xFF is followed by a stuffed byte that is not of the body (T.800 B.10.1). One code-block, one packet: 64 × 64
/// of 8 bits, the first `n` samples noise of 128 codes, the rest grey; its header ends on the low eight bits of a length of 255 (or 2303) bytes,
/// so that its last byte is 0xFF, then its stuffed 0x00 (seen in the stream with EPH, where the header ends before 0xFF 0x92). With and without
/// EPH the picture comes back exactly, here and in OpenJPEG.
#[test]
fn a_header_that_ends_on_ff() {
    let work = common::scratch("stuffed");
    for n in [250usize, 2468] {
        let mut s = 1442695040888963407u64;
        let data: Vec<i32> = (0..64 * 64)
            .map(|i| {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                if i < n { 64 + ((s >> 33) % 128) as i32 } else { 128 }
            })
            .collect();
        let pic = Picture { width: 64, height: 64, planes: vec![Plane { data: &data, dx: 1, dy: 1, bits: 8, signed: false }] };
        for eph in [true, false] {
            let d = encode(&pic, &Settings { levels: 0, block: (6, 6), mct: false, eph, ..Settings::default() }).unwrap();
            if eph {
                let sod = d.windows(2).position(|w| w == [0xff, 0x93]).unwrap() + 2;
                let end = sod + d[sod..].windows(2).position(|w| w == [0xff, 0x92]).unwrap();
                let body = d.len() - 2 - (end + 2);
                assert!(d[end - 2..end] == [0xff, 0] && body % 256 == 255, "{n}: the header {:02x?} and {body} bytes", &d[sod..end]);
            }
            let got = ours(&d, 0);
            assert_eq!(got.components[0].data, data, "{n}, EPH {eph}");
            if common::have("opj_decompress") {
                let f = work.join(format!("{n}-{eph}.j2k"));
                std::fs::write(&f, &d).unwrap();
                assert_eq!(common::opj_decode(&f, &common::wants(&got), 0).unwrap(), vec![data.clone()], "{n}, EPH {eph}: OpenJPEG");
            }
        }
    }
    common::clean(&work);
}
