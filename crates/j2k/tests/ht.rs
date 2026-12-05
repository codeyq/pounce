//! HTJ2K (T.814): streams that OpenJPH makes, decoded here as OpenJPH and OpenJPEG decode them; streams made here, decoded by them.
mod common;
#[path = "common/picture.rs"]
mod picture;
use pn_j2k::*;
use std::path::Path;

fn comps(i: &Image) -> Vec<Vec<i32>> {
    i.components.iter().map(|c| c.data.clone()).collect()
}

/// Streams of HTJ2K kept by OpenJPEG for its own tests: exactly what OpenJPEG decodes when reversible, within one code value when not.
#[test]
fn streams_of_others() {
    let Some(dir) = common::conformance() else { return };
    if !common::have("opj_decompress") {
        return;
    }
    let work = common::scratch("htc");
    for name in ["Bretagne1_ht.j2k", "byte.jph", "byte_causal.jhc"] {
        let d = std::fs::read(dir.join(name)).unwrap();
        let (cs, _) = jp2::codestream(&d).expect("a codestream");
        let x = info(cs).unwrap();
        assert!(x.ht, "{name} is HTJ2K");
        let f = work.join(format!("{name}.j2k"));
        std::fs::write(&f, cs).unwrap();
        for reduce in 0..=x.levels.min(1) {
            let img = decode(cs, &Options { reduce }).unwrap();
            let r = common::opj_decode(&f, &common::wants(&img), reduce).unwrap();
            let far = common::largest(&comps(&img), &r);
            assert!(far <= if x.reversible { 0 } else { 1 }, "{name} reduced {reduce}: {far}");
        }
    }
    common::clean(&work);
}

/// Every option of ojph_compress: reversible and not, levels, code-blocks, progressions, precincts, tiles, tile-parts, sampling, depths, signs.
#[test]
fn streams_of_openjph() {
    if !common::have("ojph_compress") {
        return;
    }
    let work = common::scratch("ojph");
    let pics = [
        ("grey8", picture::make(91, 57, 1, 8, false, (1, 1), 21)),
        ("grey12", picture::make(64, 70, 1, 12, false, (1, 1), 22)),
        ("yuv422-10", picture::make(80, 45, 3, 10, false, (2, 1), 23)),
        ("yuv420-8", picture::make(66, 50, 3, 8, false, (2, 2), 24)),
        ("yuv444-16", picture::make(48, 40, 3, 16, false, (1, 1), 25)),
        // (signed samples: ojph_compress does not read a .yuv of them as they are written; they are tested as this encoder makes them, below)
    ];
    let options: &[(&str, &str)] = &[
        ("plain", "-reversible true"),
        ("lossy", "-reversible false -qstep 0.004"),
        ("coarse", "-reversible false -qstep 0.05"),
        ("levels", "-reversible true -num_decomps 2 -block_size {16,32}"),
        ("lrcp", "-reversible true -prog_order LRCP -precincts {32,32},{16,16}"),
        ("rlcp", "-reversible true -prog_order RLCP"),
        ("pcrl", "-reversible true -prog_order PCRL -precincts {64,64},{32,32}"),
        ("cprl", "-reversible false -qstep 0.01 -prog_order CPRL"),
        ("tiles", "-reversible true -tile_size {33,25} -num_decomps 3 -tileparts R -tlm_marker true"),
        ("offsets", "-reversible true -image_offset {3,5} -tile_offset {1,2} -tile_size {32,32} -num_decomps 2"),
        ("blocks", "-reversible true -block_size {8,128} -num_decomps 1"),
    ];
    let mut n = 0;
    for (pn, m) in &pics {
        let src = work.join(format!("{pn}.yuv"));
        common::write_yuv(&src, &m.components(), m.planes[0].3);
        let w = m.wants();
        let bits = vec![m.planes[0].3.to_string(); w.len()].join(",");
        let signs = vec![if m.planes[0].4 { "true" } else { "false" }; w.len()].join(",");
        let down: Vec<String> = m.planes.iter().map(|p| format!("{{{},{}}}", p.1, p.2)).collect();
        let dims = format!("{{{},{}}}", m.width, m.height);
        let nc = w.len().to_string();
        for (on, o) in options {
            let out = work.join(format!("{pn}-{on}.j2c"));
            let down = down.join(",");
            let mut a: Vec<&str> = vec![
                "-i",
                src.to_str().unwrap(),
                "-o",
                out.to_str().unwrap(),
                "-dims",
                &dims,
                "-num_comps",
                &nc,
                "-signed",
                &signs,
                "-bit_depth",
                &bits,
                "-downsamp",
                &down,
            ];
            a.extend(o.split_whitespace());
            if let Err(e) = common::run("ojph_compress", &a) {
                println!("{pn} {on}: ojph_compress refused it: {}", e.lines().next().unwrap_or(""));
                continue;
            }
            let d = std::fs::read(&out).unwrap();
            let x = info(&d).unwrap();
            assert!(x.ht);
            let img = decode(&d, &Options::default()).unwrap_or_else(|e| panic!("{pn} {on}: {e}"));
            let ours = comps(&img);
            let r = common::ojph_decode(&out, &w).unwrap();
            let far = common::largest(&ours, &r);
            if far > 1 {
                println!(
                    "{pn} {on}: ours vs original {}, OpenJPH vs original {}; first values ours {:?} OpenJPH {:?} original {:?}",
                    common::largest(&ours, &m.components()),
                    common::largest(&r, &m.components()),
                    &ours[0][..4],
                    &r[0][..4],
                    &m.components()[0][..4]
                );
            }
            assert!(far <= if x.reversible { 0 } else { 1 }, "{pn} {on}: {far} apart from OpenJPH");
            if x.reversible {
                assert_eq!(common::largest(&ours, &m.components()), 0, "{pn} {on}: not the picture");
            }
            n += 1;
        }
    }
    common::clean(&work);
    println!("{n} streams");
    assert!(n >= 55, "only {n} streams");
}

/// What the encoder makes with HT code-blocks is decoded by OpenJPH and OpenJPEG: the picture itself when reversible, near ours when not.
#[test]
fn ht_streams_made_here() {
    if !common::have("ojph_expand") {
        return;
    }
    let work = common::scratch("htenc");
    let cases: Vec<(&str, picture::Made, Settings)> = vec![
        ("grey8", picture::make(67, 45, 1, 8, false, (1, 1), 31), Settings { ht: true, rsiz: 0x4000, ..Settings::default() }),
        ("signed12", picture::make(50, 30, 1, 12, true, (1, 1), 26), Settings { ht: true, rsiz: 0x4000, levels: 3, ..Settings::default() }),
        ("rgb12", picture::make(130, 77, 3, 12, false, (1, 1), 32), Settings { ht: true, rsiz: 0x4000, order: 2, ..Settings::default() }),
        ("rgb16", picture::make(64, 64, 3, 16, false, (1, 1), 33), Settings { ht: true, rsiz: 0x4000, levels: 3, ..Settings::default() }),
        (
            "yuv422",
            picture::make(96, 54, 3, 10, false, (2, 1), 34),
            Settings { ht: true, rsiz: 0x4000, mct: false, order: 4, precincts: vec![(5, 5), (6, 6)], ..Settings::default() },
        ),
        (
            "lossy",
            picture::make(160, 90, 3, 12, false, (1, 1), 35),
            Settings { ht: true, rsiz: 0x4000, reversible: false, step: 1.0, ..Settings::default() },
        ),
        (
            "budget",
            picture::make(160, 90, 3, 12, false, (1, 1), 36),
            Settings { ht: true, rsiz: 0x4000, reversible: false, step: 0.5, budget: Some(9000), ..Settings::default() },
        ),
    ];
    for (name, m, s) in cases {
        let d = encode(&m.picture(), &s).unwrap_or_else(|e| panic!("{name}: {e}"));
        if let Some(b) = s.budget {
            assert!(d.len() <= b, "{name}: {} bytes", d.len());
            // the allocation of HT is near that of Part 1 at the same bytes (a bit-plane a block, where Part 1 has three passes: 47.9 for 50.8 dB here)
            let p1 = encode(&m.picture(), &Settings { ht: false, rsiz: 0, ..s.clone() }).unwrap();
            let q = |d: &[u8]| picture::psnr(&comps(&decode(d, &Options::default()).unwrap()), &m.components(), 12);
            let (a, b) = (q(&d), q(&p1));
            assert!(a > b - 3.5, "{name}: HT {a:.2} dB, Part 1 {b:.2} dB");
        }
        let ours = comps(&decode(&d, &Options::default()).unwrap());
        let f = work.join(format!("{name}.j2c"));
        std::fs::write(&f, &d).unwrap();
        let w = m.wants();
        let r = common::ojph_decode(&f, &w).unwrap_or_else(|e| panic!("{name}: {e}"));
        let o = if w.len() == 3 && w[1].dx > 1 { common::ffmpeg_decode(&f, &w) } else { common::opj_decode(&f, &w, 0) }
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        if s.reversible {
            assert_eq!(common::largest(&ours, &m.components()), 0, "{name}: ours");
            // (ojph_expand writes a .yuv of signed samples with what is below 0 as 0: OpenJPEG is asked for them)
            if !m.planes[0].4 {
                assert_eq!(common::largest(&r, &m.components()), 0, "{name}: OpenJPH");
            }
            assert_eq!(common::largest(&o, &m.components()), 0, "{name}: OpenJPEG or ffmpeg");
        } else {
            assert!(common::largest(&ours, &r) <= 1, "{name}: OpenJPH {}", common::largest(&ours, &r));
            assert!(common::largest(&ours, &o) <= 1, "{name}: OpenJPEG {}", common::largest(&ours, &o));
            println!("{name}: {} bytes, {:.2} dB", d.len(), picture::psnr(&ours, &m.components(), 12));
        }
    }
    common::clean(&work);
}
