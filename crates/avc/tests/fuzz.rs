//! Hostile and damaged pictures: no panic, no hang, nothing written beside the picture. `FUZZ_N` overrides the number of mutations.
mod common;
use common::*;
use pn_avc::*;
use std::time::Instant;

fn count(n: usize) -> usize {
    std::env::var("FUZZ_N").ok().and_then(|s| s.parse().ok()).unwrap_or(n)
}
const SIZE: (u32, u32) = (96, 64);
/// One picture of each kind: written here (needs no encoder), and by x264 where there is one.
fn bases() -> Vec<Vec<u8>> {
    let mut v = vec![];
    for (bits, chroma, cabac, apart) in [(10, 422, false, true), (10, 422, true, true), (10, 420, true, false), (8, 420, false, false)] {
        let k = write::Kind { w: SIZE.0 as usize, h: SIZE.1 as usize, bits, chroma, cabac, apart, top_first: true };
        v.push(k.picture(0, |a| a % 2 == 1, |p, x, y| (x * 5 + y * 3 + p) as u32 & 255));
    }
    if have_ffmpeg() {
        for (pix, args) in [
            ("yuv422p10le", "-aud 1 -qp 20 -flags +ildct -x264-params tff=1:slices=2"),
            ("yuv422p10le", "-aud 1 -qp 20 -flags +ildct -x264-params tff=1:cabac=0"),
            ("yuv420p", "-aud 1 -qp 30 -x264-params cabac=0"),
            ("yuv420p10le", "-aud 1 -qp 30 -x264-params cqm=jvt"),
        ] {
            v.push(encode(&Spec { name: "fuzz", source: "testsrc2|noise=alls=30:allf=t", size: SIZE, pix, args }, 1));
        }
    }
    v
}
/// Decodes if the headers let it. Panics on violations.
fn attempt(d: &[u8], what: &str) -> Option<Report> {
    let t = Instant::now();
    let n = units(d);
    let n: Vec<&[u8]> = n.into_iter().filter(|n| !n.is_empty()).collect();
    let mut sets = Sets::default();
    let r = sets.take(&n).ok().and_then(|()| {
        let i = sets.info(&n).ok()?;
        // the caller's memory is of the size that its container says
        let i = Info { width: SIZE.0, height: SIZE.1, ..i };
        planar(&sets, &n, &i, 2).ok().map(|x| x.1)
    });
    assert!(t.elapsed().as_secs_f64() < 5.0, "{what}: {:?}", t.elapsed());
    r
}
#[test]
fn mutations() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let bases = bases();
    for b in &bases {
        assert_eq!(attempt(b, "as it is"), Some(Report::default()));
    }
    let (mut whole, mut damaged) = (0, 0);
    for k in 0..count(6000) {
        let mut d = bases[k % bases.len()].clone();
        match rng.below(4) {
            // bits anywhere, mostly in the headers
            0 | 1 => {
                for _ in 0..1 + rng.below(6) {
                    let n = if rng.below(3) == 0 { d.len() } else { d.len().min(90) };
                    let i = rng.below(n);
                    d[i] ^= 1 << rng.below(8);
                }
            }
            // a run of something else
            2 => {
                let at = rng.below(d.len());
                let n = rng.below(40).min(d.len() - at);
                let v = [0, 0xff, 0x80, rng.next() as u8][rng.below(4)];
                d[at..at + n].fill(v);
            }
            _ => d.truncate(rng.below(d.len())),
        }
        match attempt(&d, &format!("mutation {k}")) {
            Some(r) if r.exact() => whole += 1,
            Some(_) => damaged += 1,
            None => {}
        }
    }
    println!("{whole} without a mark, {damaged} marked");
    assert!(damaged > 200);
}
/// Pictures that need others, one after the other: the same, and what is missing is in the report.
#[test]
fn streams() {
    if !have_ffmpeg() {
        return;
    }
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut bases = vec![];
    for (pix, args) in [
        ("yuv422p10le", "-aud 1 -g 9 -bf 2 -qp 26 -flags +ildct+ilme -x264-params tff=1:direct=temporal:slices=2"),
        ("yuv422p10le", "-aud 1 -g 9 -bf 2 -qp 26 -flags +ildct+ilme -x264-params tff=1:cabac=0:direct=spatial:ref=4"),
        ("yuv420p", "-aud 1 -g 9 -bf 1 -qp 30 -x264-params weightp=2:b-pyramid=normal"),
    ] {
        bases.push(encode(&Spec { name: "fuzz-s", source: "testsrc2|noise=alls=20:allf=t,tinterlace=mode=interleave_top,setfield=tff", size: SIZE, pix, args }, 10));
    }
    let play = |d: &[u8], what: &str| -> Option<Vec<Report>> {
        let t = Instant::now();
        let all = pictures(d);
        let mut sets = Sets::default();
        sets.take(all.first()?).ok()?;
        let mut s = Stream::new(sets.clone());
        let mut o = vec![];
        for p in &all {
            let Ok(x) = s.decode(p, SIZE, 2) else {
                o.push(Report { damaged: 1, ..Report::default() });
                continue;
            };
            laid_out(&Info { width: SIZE.0, height: SIZE.1, ..x.info() }, |out| x.write(out)).unwrap();
            o.push(x.report);
        }
        assert!(t.elapsed().as_secs_f64() < 10.0, "{what}: {:?}", t.elapsed());
        Some(o)
    };
    let join = |u: Vec<&[u8]>| -> Vec<u8> { u.into_iter().flat_map(|n| [&[0, 0, 1][..], n].concat()).collect() };
    for b in &bases {
        let r = play(b, "as it is").unwrap();
        assert!(r.len() == 10 && r.iter().all(Report::exact), "{r:?}");
        // begun in the middle: what is lacking is said until a picture stands alone
        let p = pictures(b);
        let mut u: Vec<&[u8]> = p[0].iter().filter(|n| matches!(n[0] & 31, 7..=9)).copied().collect();
        u.extend(p[3].iter().filter(|n| n[0] & 31 != 9));
        u.extend(p[4..].iter().flatten());
        let r = play(&join(u), "from the middle").unwrap();
        assert!(r[0].lacking && r.len() == 7 && !r[6].lacking, "{r:?}");
    }
    let (mut whole, mut marked) = (0, 0);
    for k in 0..count(900) {
        let mut d = bases[k % bases.len()].clone();
        for _ in 0..1 + rng.below(8) {
            let i = rng.below(d.len());
            match rng.below(3) {
                0 => d[i] ^= 1 << rng.below(8),
                1 => d[i] = rng.next() as u8,
                _ => {
                    let n = rng.below(30).min(d.len() - i);
                    d[i..i + n].fill(0);
                }
            }
        }
        if rng.below(5) == 0 {
            d.truncate(rng.below(d.len()));
        }
        match play(&d, &format!("stream {k}")) {
            Some(r) if r.iter().all(Report::exact) => whole += 1,
            Some(_) => marked += 1,
            None => {}
        }
    }
    println!("{whole} streams without a mark, {marked} with");
    assert!(marked > 100);
}
/// Random bits behind good headers: the arithmetic decoder and the code books see everything.
#[test]
fn noise_behind_headers() {
    let mut rng = Rng(77);
    let bases = bases();
    for k in 0..count(1500) {
        let mut d = bases[k % bases.len()].clone();
        let Some(at) = d.windows(4).rposition(|w| w[..3] == [0, 0, 1] && matches!(w[3] & 31, 1 | 5)) else { continue };
        for b in &mut d[at + 8..] {
            *b = rng.next() as u8 | 4;
        }
        attempt(&d, &format!("noise {k}"));
    }
}
/// What the headers claim is not taken: a size costs nothing, nor do slices without data.
#[test]
fn sizes_that_lie() {
    let k = write::Kind { w: 16384, h: 64, bits: 10, chroma: 422, cabac: false, apart: true, top_first: true };
    let big = k.picture(0, |_| false, |_, _, _| 5);
    assert!(attempt(&big, "wide").is_none());
    let k = write::Kind { w: SIZE.0 as usize, h: SIZE.1 as usize, bits: 10, chroma: 422, cabac: false, apart: true, top_first: true };
    let one = k.picture(0, |_| false, |_, _, _| 5);
    let n = units(&one);
    let mut many: Vec<&[u8]> = n[..n.len() - 1].to_vec();
    let empty = &n[n.len() - 2][..12];
    many.extend(std::iter::repeat_n(empty, 100_000));
    let mut sets = Sets::default();
    sets.take(&many).unwrap();
    let i = sets.info(&many).unwrap();
    assert_eq!(planar(&sets, &many, &i, 2).map(|x| x.1), Err(Error::Damaged("too many slices")));
    // the second field is missing
    let mut p = n[..n.len() - 1].to_vec();
    let (v, r) = planar(&sets, &p, &i, 2).unwrap();
    assert!(r.one_field && r.missing == 0 && r.damaged == 0, "{r:?}");
    assert!(v.chunks(2).all(|s| s == [5, 0]), "its lines stand in");
    // a picture twice
    p.push(p[p.len() - 1]);
    let r = planar(&sets, &p, &i, 2).unwrap().1;
    assert!(r.damaged == 1, "{r:?}");
    // a slice that needs others, where nothing is there
    let b: Vec<u8> = write::unit(0x41, &{
        let mut b = write::Bits::default();
        b.ue(0).ue(5).ue(0).u(4, 0).u(1, 0).u(4, 0).u(1, 0).u(1, 0).u(1, 0).se(0).ue(1).ue(0);
        b.close()
    });
    let b = &units(&b)[0];
    assert_eq!(planar(&sets, &[b], &i, 2).map(|x| x.1), Err(Error::NotIntra));
    assert_eq!(sets.info(&[]), Err(Error::NoPicture));
    let mut s = Stream::new(sets.clone());
    assert!(s.decode(&[b], SIZE, 1).is_ok_and(|p| p.report.lacking));
    // sizes are not taken from the stream here either
    let n = units(&big);
    let mut sets = Sets::default();
    sets.take(&n).unwrap();
    assert!(Stream::new(sets).decode(&n, SIZE, 1).is_err());
}
/// Headers of slices whose commands never end, or are more than there are entries: damage, at once.
#[test]
fn headers_that_go_on() {
    use write::{Bits, unit};
    let mut sps = Bits::default();
    sps.u(8, 110).u(8, 0).u(8, 40).ue(0).ue(1).ue(2).ue(2).u(2, 0).ue(0).ue(0).ue(0).ue(2).u(1, 0).ue(1).ue(0).u(1, 1).u(1, 1).u(1, 0).u(1, 0);
    let mut pps = Bits::default();
    pps.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).se(0).se(0).se(0).u(3, 0b100);
    let sets = [unit(0x67, &sps.close()), unit(0x68, &pps.close())].concat();
    // a slice of P with one entry, up to what is done with its list
    let begin = || {
        let mut s = Bits::default();
        s.ue(0).ue(5).ue(0).u(4, 1).u(4, 2).u(1, 0);
        s
    };
    let decode = |s: Bits| {
        let d = [&sets[..], &unit(0x41, &s.close())].concat();
        let t = Instant::now();
        let r = Stream::new(Sets::default()).decode(&units(&d), (32, 16), 1).map(|p| p.report);
        assert!(t.elapsed().as_secs_f64() < 2.0);
        r
    };
    let damaged = Err(Error::Damaged("the header of a slice"));
    // one command, then what is kept, the qp, the filter, and a macroblock that is skipped
    let whole = |n: usize| {
        let mut s = begin();
        s.u(1, 1);
        (0..n).for_each(|_| assert!(s.ue(0).ue(0).len() > 0));
        s.ue(3).u(1, 0).se(0).ue(1).ue(2);
        s
    };
    assert!(decode(whole(1)).is_ok_and(|r| r.lacking));
    assert_eq!(decode(whole(2)), damaged);
    // it ends among the commands of the list, and among those for what is kept
    let mut s = begin();
    s.u(1, 1);
    assert_eq!(decode(s), damaged);
    let mut s = begin();
    s.u(1, 0).u(1, 1).ue(1).ue(0);
    assert_eq!(decode(s), damaged);
}
