//! Pictures against what GoPro's SDK decodes of the same samples (`tests/vectors/README.md`): every sample within one code value at 10 bits, at full
//! and at half size; half size against the full picture made smaller.
use std::path::Path;

fn samples(name: &str) -> Vec<Vec<u8>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors").join(format!("{name}.mov"));
    let c = pn_demux::open(&path).expect("vector");
    let t = c.nth(pn_demux::Kind::Video, 0).expect("video track");
    assert_eq!(t.codec, "cineform");
    t.samples.iter().map(|s| c.read_sample(t, s).expect("sample")).collect()
}

fn reference(name: &str, size: &str) -> Vec<u16> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors").join(format!("{name}.{size}.ref"));
    std::fs::read(path).expect("reference").as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect()
}

/// (largest difference at 10 bits, samples that differ at all), leaving out the bottom row of alpha (see the README).
fn compare(p: &pn_cineform::Picture, r: &[u16]) -> (u16, usize) {
    let all: usize = p.planes.iter().map(|x| x.data.len()).sum();
    assert_eq!(all, r.len(), "{}x{} {:?}: samples", p.width, p.height, p.kind);
    let (mut most, mut differ, mut at) = (0, 0, 0);
    for (k, plane) in p.planes.iter().enumerate() {
        for (i, &v) in plane.data.iter().enumerate() {
            let bottom_alpha = k == 3 && i / plane.width == plane.height - 1;
            let w = r[at + i];
            if !bottom_alpha && v != w {
                differ += 1;
                most = most.max((v >> (p.bits - 10)).abs_diff(w >> (p.bits - 10)));
            }
        }
        at += plane.data.len();
    }
    (most, differ)
}

fn check(name: &str, kind: pn_cineform::Kind, size: (u32, u32)) {
    let s = samples(name);
    let info = pn_cineform::info(&s[0]).expect("info");
    assert_eq!((info.width, info.height, info.kind), (size.0, size.1, kind), "{name}");
    for (half, which) in [(false, "full"), (true, "half")] {
        let p = pn_cineform::decode(&s[0], half, 4).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (most, differ) = compare(&p, &reference(name, which));
        println!("{name} {which}: {differ} samples differ, by at most {most} at 10 bits");
        assert!(most <= 1, "{name} {which}: {differ} samples differ, by up to {most} at 10 bits");
    }
}

#[test]
fn sdk_422_10_bit() {
    check("sdk422", pn_cineform::Kind::Yuv422, (192, 108));
}
/// Interlaced: the last level holds the two fields (their sum and difference), its bands with difference coding and codebook 18.
#[test]
fn sdk_422_10_bit_interlaced() {
    check("sdk422i", pn_cineform::Kind::Yuv422, (160, 96));
    assert!(pn_cineform::info(&samples("sdk422i")[0]).expect("info").interlaced);
}
/// Interlaced with tables of peaks (fields far apart: values beyond 250 times the quantisation are kept beside the band). Every sample as the SDK
/// decodes it but those of the 4 × 2 corner at the top left of each plane: there the SDK's decoder of such a band writes zeros past its end into the
/// first values of the next band (its output there depends on the order of its threads).
#[test]
fn sdk_422_10_bit_interlaced_with_peaks() {
    let s = samples("sdk422p");
    let p = pn_cineform::decode(&s[0], false, 4).expect("decode");
    let r = reference("sdk422p", "full");
    let (mut at, mut most, mut differ) = (0, 0, 0);
    for plane in &p.planes {
        for (i, &v) in plane.data.iter().enumerate() {
            let (x, y) = (i % plane.width, i / plane.width);
            if (x >= 4 || y >= 2) && v != r[at + i] {
                differ += 1;
                most = most.max(v.abs_diff(r[at + i]));
            }
        }
        at += plane.data.len();
    }
    println!("sdk422p full: {differ} samples differ, by at most {most} at 10 bits");
    assert!(most <= 1, "sdk422p: {differ} samples differ, by up to {most}");
}
#[test]
fn ffmpeg_422_10_bit() {
    check("ff422", pn_cineform::Kind::Yuv422, (192, 108));
}
#[test]
fn sdk_444_12_bit() {
    check("sdk444", pn_cineform::Kind::Rgb444, (128, 72));
}
#[test]
fn sdk_4444_12_bit() {
    check("sdk4444", pn_cineform::Kind::Rgba4444, (128, 72));
}
#[test]
fn ffmpeg_4444_12_bit() {
    check("ff4444", pn_cineform::Kind::Rgba4444, (128, 72));
}

/// A group of two pictures: both of the second group, the first from the sample of the group, the second from the sample that only stands for it.
#[test]
fn sdk_422_groups_of_two() {
    let s = samples("sdk422g2");
    assert_eq!(s.len(), 4);
    assert!(pn_cineform::is_second(&s[1]) && pn_cineform::is_second(&s[3]) && !pn_cineform::is_second(&s[2]));
    let info = pn_cineform::info(&s[2]).expect("info");
    assert!(info.group, "a group");
    assert!(pn_cineform::info(&s[3]).is_err(), "the second sample is no picture by itself");
    for (half, which) in [(false, "full"), (true, "half")] {
        let both = pn_cineform::decode_group(&s[2], half, 4).expect("group");
        assert_eq!(both.len(), 2);
        assert_eq!(pn_cineform::decode(&s[2], half, 4).expect("first"), both[0], "decode gives the first picture of the group");
        for (k, p) in both.iter().enumerate() {
            let (most, differ) = compare(p, &reference("sdk422g2", &format!("{}.{which}", k + 2)));
            println!("sdk422g2 picture {} {which}: {differ} samples differ, by at most {most} at 10 bits", k + 2);
            assert!(most <= 1, "sdk422g2 picture {} {which}: {differ} samples differ, by up to {most}", k + 2);
        }
    }
}

/// Every picture decodes the same whatever the number of threads.
#[test]
fn threads_do_not_matter() {
    for name in ["sdk422", "sdk4444"] {
        for s in samples(name) {
            let one = pn_cineform::decode(&s, false, 1).expect("one thread");
            for n in [2, 3, 8] {
                assert_eq!(pn_cineform::decode(&s, false, n).expect("threads"), one, "{name} with {n} threads");
            }
        }
    }
}

/// Half size is the full picture made half as large: the mean of every 2×2 block, within 1 code value at the decoder's own depth (the wavelet's
/// lowpass is that mean; the inverse of the last level rounds each output on its own).
#[test]
fn half_size_is_the_full_picture_made_smaller() {
    for (name, k) in
        [("sdk422", 0), ("ff422", 0), ("sdk444", 0), ("sdk4444", 0), ("ff4444", 0), ("sdk422g2", 0), ("sdk422g2", 1), ("sdk422i", 0)]
    {
        let s = samples(name);
        let full = pn_cineform::decode_group(&s[0], false, 4).expect("full").swap_remove(k);
        let half = pn_cineform::decode_group(&s[0], true, 4).expect("half").swap_remove(k);
        assert_eq!((half.width, half.height), (full.width.div_ceil(2), full.height.div_ceil(2)), "{name}");
        let (mut most, mut sum, mut n) = (0u32, 0i64, 0i64);
        for (f, h) in full.planes.iter().zip(&half.planes) {
            for y in 0..h.height.min(f.height / 2) {
                for x in 0..h.width.min(f.width / 2) {
                    let at = |dx: usize, dy: usize| f.data[(2 * y + dy) * f.width + 2 * x + dx] as i32;
                    let mean = (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) >> 2;
                    // (what is clamped at black or white is not the mean of what was coded)
                    if [at(0, 0), at(1, 0), at(0, 1), at(1, 1)].iter().any(|v| *v == 0 || *v == (1 << full.bits) - 1) {
                        continue;
                    }
                    let d = h.data[y * h.width + x] as i32 - mean;
                    most = most.max(d.unsigned_abs());
                    sum += d as i64;
                    n += 1;
                }
            }
        }
        println!(
            "{name} picture {k}: half size against the 2×2 mean of full size: at most {most}, on average {:+.3} over {n} samples",
            sum as f64 / n as f64
        );
        assert!(most <= 1, "{name}: half size is {most} code values from the full picture made smaller");
        assert!(n > 1000, "{name}: too few samples compared");
    }
}
