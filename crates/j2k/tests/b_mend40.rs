//! HTJ2K of pictures that reach the ends of their range everywhere, as another program reads it. It refuses a magnitude whose exponent is one above the bit-planes of its sub-band, which
//! T.814 allows (7.3.2 Table 1, 7.6): there is none of these.
use std::process::Command;

fn rnd(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}
#[test]
fn pictures_of_black_and_full_colours_are_read_by_another_program() {
    let (mut s, mut bad, mut n) = (88_172_645_463_325_252u64, vec![], 0);
    let f = std::env::temp_dir().join(format!("b-mend40-{}.j2c", std::process::id()));
    for k in 0..24u32 {
        let (w, h, coarse) = (1 + (rnd(&mut s) % 80) as u32, 1 + (rnd(&mut s) % 60) as u32, 1 + (rnd(&mut s) % 6) as u32);
        for bits in [8u8, 16] {
            let across = w.div_ceil(coarse);
            let cells: Vec<[i32; 3]> = (0..across * h.div_ceil(coarse)).map(|_| [0; 3].map(|_| if rnd(&mut s) & 1 == 0 { 0 } else { (1 << bits) - 1 })).collect();
            let planes: Vec<Vec<i32>> = (0..3).map(|c| (0..w * h).map(|i| cells[((i / w / coarse) * across + i % w / coarse) as usize][c]).collect()).collect();
            for (mct, reversible) in [(true, true), (false, true), (true, false)] {
                let pic = pn_j2k::Picture { width: w, height: h, planes: planes.iter().map(|d| pn_j2k::Plane { data: d, dx: 1, dy: 1, bits, signed: false }).collect() };
                let set = pn_j2k::Settings { levels: 1 + (k % 5) as u8, ht: true, rsiz: 0x4000, mct, reversible, ..Default::default() };
                std::fs::write(&f, pn_j2k::encode(&pic, &set).unwrap()).unwrap();
                let Ok(o) = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&f).args(["-f", "null", "-"]).output() else { return eprintln!("SKIPPED: no ffmpeg") };
                n += 1;
                if !o.stderr.is_empty() {
                    bad.push(format!("{w} x {h} of {bits} bits, colour transform {mct}, reversible {reversible}: {}", String::from_utf8_lossy(&o.stderr).trim()))
                }
            }
        }
    }
    std::fs::remove_file(&f).ok();
    assert!(bad.is_empty(), "{} of {n}: {bad:#?}", bad.len());
}
