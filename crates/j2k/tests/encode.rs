//! The encoder: what it makes is decoded by this crate and by OpenJPEG to the picture it was given (reversible), or near it (irreversible).
mod common;
#[path = "common/picture.rs"]
mod picture;
use pn_j2k::*;

fn ours(d: &[u8]) -> Vec<Vec<i32>> {
    decode(d, &Options::default()).expect("decodes").components.into_iter().map(|c| c.data).collect()
}
fn theirs(d: &[u8], name: &str, m: &picture::Made) -> Vec<Vec<i32>> {
    let dir = common::scratch(name);
    let f = dir.join("x.j2k");
    std::fs::write(&f, d).unwrap();
    let w = m.wants();
    // (opj_decompress makes RGB of three components whose colours are subsampled: ffmpeg's decoder is asked then)
    let r = if w.len() == 3 && w[1].dx > 1 {
        common::ffmpeg_decode(&f, &w).expect("ffmpeg decodes it")
    } else {
        common::opj_decode(&f, &w, 0).expect("OpenJPEG decodes it")
    };
    common::clean(&dir);
    r
}

/// The first sample where two pictures differ: (component, index, one, other).
fn first_apart(a: &[Vec<i32>], b: &[Vec<i32>]) -> Option<(usize, usize, i32, i32)> {
    for (c, (x, y)) in a.iter().zip(b).enumerate() {
        if x.len() != y.len() {
            return Some((c, usize::MAX, x.len() as i32, y.len() as i32));
        }
        if let Some(i) = x.iter().zip(y).position(|(p, q)| p != q) {
            return Some((c, i, x[i], y[i]));
        }
    }
    (a.len() != b.len()).then_some((usize::MAX, 0, 0, 0))
}

#[test]
fn reversible_is_exact() {
    let cases: Vec<(&str, picture::Made, Settings)> = vec![
        ("grey8", picture::make(67, 45, 1, 8, false, (1, 1), 1), Settings::default()),
        ("rgb12", picture::make(130, 77, 3, 12, false, (1, 1), 2), Settings { levels: 3, block: (5, 4), ..Settings::default() }),
        ("rgb16", picture::make(64, 64, 3, 16, false, (1, 1), 3), Settings { levels: 4, ..Settings::default() }),
        ("signed10", picture::make(40, 33, 1, 10, true, (1, 1), 4), Settings::default()),
        (
            "yuv422",
            picture::make(96, 54, 3, 10, false, (2, 1), 5),
            Settings { mct: false, order: 2, precincts: vec![(4, 4), (5, 5)], ..Settings::default() },
        ),
        (
            "yuv420",
            picture::make(81, 47, 3, 8, false, (2, 2), 6),
            Settings { mct: false, order: 3, tile: Some((32, 32)), ..Settings::default() },
        ),
        (
            "cprl",
            picture::make(100, 100, 4, 12, false, (1, 1), 7),
            Settings {
                order: 4,
                precincts: vec![(5, 5), (6, 6)],
                tile_parts: TileParts::ByComponent,
                tlm: true,
                sop: true,
                eph: true,
                ..Settings::default()
            },
        ),
        (
            "rlcp",
            picture::make(55, 31, 3, 9, false, (1, 1), 8),
            Settings { order: 1, levels: 6, tile_parts: TileParts::ByResolution, ..Settings::default() },
        ),
    ];
    for (name, m, s) in cases {
        let d = encode(&m.picture(), &s).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(first_apart(&ours(&d), &m.components()), None, "{name}: ours");
        assert_eq!(first_apart(&theirs(&d, name, &m), &m.components()), None, "{name}: OpenJPEG or ffmpeg");
        println!("{name}: {} bytes", d.len());
    }
}

#[test]
fn irreversible_is_near() {
    let m = picture::make(256, 160, 3, 12, false, (1, 1), 9);
    for (step, derived) in [(0.5f32, false), (2.0, false), (8.0, false), (2.0, true)] {
        let s = Settings { reversible: false, step, derived, ..Settings::default() };
        let d = encode(&m.picture(), &s).unwrap();
        let (a, b) = (ours(&d), theirs(&d, "irrev", &m));
        let far = common::largest(&a, &b);
        let p = picture::psnr(&a, &m.components(), 12);
        println!("step {step}{}: {} bytes, {p:.2} dB, OpenJPEG apart by {far}", if derived { " derived" } else { "" }, d.len());
        assert!(far <= 1, "step {step}: ours and OpenJPEG {far} apart");
        assert!(p > 60.0 - 6.0 * step.log2() as f64 - 3.0, "step {step}: {p} dB");
    }
}

#[test]
fn a_budget_is_kept() {
    let m = picture::make(320, 200, 3, 12, false, (1, 1), 10);
    let mut last = 0.0;
    for budget in [4_000usize, 12_000, 40_000] {
        let s = Settings { reversible: false, step: 0.5, budget: Some(budget), ..Settings::default() };
        let d = encode(&m.picture(), &s).unwrap();
        let a = ours(&d);
        let p = picture::psnr(&a, &m.components(), 12);
        println!("budget {budget}: {} bytes, {p:.2} dB", d.len());
        assert!(d.len() <= budget && d.len() > budget * 9 / 10, "{} bytes for {budget}", d.len());
        assert!(p > last, "more bytes, no better");
        last = p;
        assert!(common::largest(&a, &theirs(&d, "budget", &m)) <= 1);
    }
}

/// The shift of the RGN marker segment of the main header (A.6.3).
fn rgn_shift(d: &[u8]) -> Option<u8> {
    let mut at = 2;
    while at + 4 <= d.len() {
        let (m, l) = (u16::from_be_bytes([d[at], d[at + 1]]), u16::from_be_bytes([d[at + 2], d[at + 3]]) as usize);
        match m {
            0xff5e => return Some(d[at + 2 + l - 1]),
            0xff90 => return None,
            _ => at += 2 + l,
        }
    }
    None
}
/// A region of interest (Maxshift, T.800 Annex H): its shift is the least that H-6 allows, the bit-planes of the largest coefficient outside of the
/// region, so that such a coefficient has its top bit on the plane just below the shift, where H.1 still says that it is not of the region. Reversible,
/// the picture comes back exactly: what is of the region and what is not are told apart as H.1 says. Within a budget the region comes first.
#[test]
fn a_region_of_interest() {
    let cases: Vec<(&str, picture::Made, Settings)> = vec![
        (
            "roi-grey8",
            picture::make(64, 48, 1, 8, false, (1, 1), 31),
            Settings { levels: 3, roi: Some(Roi { component: 0, rect: [16, 12, 40, 30] }), ..Settings::default() },
        ),
        (
            "roi-rgb12",
            picture::make(97, 61, 3, 12, false, (1, 1), 32),
            Settings { levels: 4, block: (4, 4), roi: Some(Roi { component: 0, rect: [0, 0, 50, 61] }), ..Settings::default() },
        ),
        (
            "roi-tiles",
            picture::make(80, 80, 3, 10, false, (1, 1), 33),
            Settings {
                levels: 2,
                mct: false,
                tile: Some((48, 48)),
                roi: Some(Roi { component: 2, rect: [30, 30, 70, 60] }),
                ..Settings::default()
            },
        ),
    ];
    for (name, m, s) in cases {
        let d = encode(&m.picture(), &s).unwrap_or_else(|e| panic!("{name}: {e}"));
        let shift = rgn_shift(&d).unwrap_or_else(|| panic!("{name}: no RGN"));
        println!("{name}: shift {shift}, {} bytes", d.len());
        assert!(shift >= 8, "{name}: shift {shift}");
        assert_eq!(first_apart(&ours(&d), &m.components()), None, "{name}: ours");
        if common::have("opj_decompress") {
            // (OpenJPEG 2.5.4 takes coefficients of the plane below the shift for the region: it gives another picture)
            println!("{name}: OpenJPEG first apart at {:?}", first_apart(&theirs(&d, name, &m), &m.components()));
        }
    }
    // within a budget the region is coded first: it is nearer to the picture than the rest
    let m = picture::make(96, 96, 1, 8, false, (1, 1), 34);
    let r = [24u32, 24, 72, 72];
    let s = Settings {
        reversible: false,
        step: 16.0,
        levels: 3,
        budget: Some(1200),
        roi: Some(Roi { component: 0, rect: r }),
        ..Settings::default()
    };
    let d = encode(&m.picture(), &s).unwrap();
    let got = ours(&d);
    let (mut inside, mut outside) = ((0.0f64, 0), (0.0f64, 0));
    for (k, (a, b)) in got[0].iter().zip(&m.components()[0]).enumerate() {
        let (x, y) = ((k % 96) as u32, (k / 96) as u32);
        let e = ((a - b) as f64).powi(2);
        let at = if (r[0]..r[2]).contains(&x) && (r[1]..r[3]).contains(&y) { &mut inside } else { &mut outside };
        (at.0, at.1) = (at.0 + e, at.1 + 1);
    }
    let (i, o) = (inside.0 / inside.1 as f64, outside.0 / outside.1 as f64);
    println!("within {} bytes: squared error {i:.2} in the region, {o:.2} outside", d.len());
    assert!(d.len() <= 1200 && i * 4.0 < o, "{i} in the region, {o} outside");
}
