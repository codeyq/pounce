//! Pictures that need others: decoded one after the other they equal those that ffmpeg makes of the same stream, sample by sample.
mod common;
use common::*;

fn check(s: &Spec, n: usize) {
    let d = encode(s, n);
    let (i, ours, reports) = stream(&d, 4);
    let theirs = reference(s.name, &d, s.pix);
    assert!(reports.iter().all(|r| r.exact()), "{}: {reports:?}", s.name);
    assert_eq!(ours.len() * ours[0].len(), theirs.len(), "{}: {} pictures", s.name, ours.len());
    for (k, (a, b)) in ours.iter().zip(theirs.chunks(ours[0].len())).enumerate() {
        if let Some(x) = difference(&i, a, b) {
            panic!("{}, picture {k}: {x}", s.name);
        }
    }
    println!("exact: {} {i:?} {} pictures", s.name, ours.len());
}
fn run(specs: &[Spec], n: usize) {
    if !have_ffmpeg() {
        return;
    }
    let only = std::env::var("ONLY").ok();
    let mut bad = vec![];
    for s in specs.iter().filter(|s| only.as_deref().is_none_or(|o| s.name == o)) {
        if std::panic::catch_unwind(|| check(s, n)).is_err() {
            bad.push(s.name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
const PLAIN: &str = "testsrc2";
const NOISE: &str = "testsrc2|noise=alls=20:allf=t";
const ZOOM: &str = "mandelbrot";
const LACED: &str = "testsrc2|noise=alls=8:allf=t,tinterlace=mode=interleave_top,setfield=tff";
const fn s(name: &'static str, source: &'static str, w: u32, h: u32, pix: &'static str, args: &'static str) -> Spec {
    Spec { name, source, size: (w, h), pix, args }
}
#[test]
fn frames() {
    run(
        &[
            s("pv", PLAIN, 320, 192, "yuv420p", "-aud 1 -g 30 -bf 0 -qp 26 -x264-params cabac=0:no-deblock=1:8x8dct=0:weightp=0:ref=1:partitions=none"),
            s("pv2", NOISE, 320, 192, "yuv420p", "-aud 1 -g 30 -bf 0 -qp 26 -x264-params cabac=0:no-deblock=1:weightp=0:ref=4:partitions=all"),
            s("pd", NOISE, 320, 192, "yuv420p", "-aud 1 -g 30 -bf 0 -qp 30 -x264-params cabac=0:weightp=0:ref=4:partitions=all"),
            s("pc", NOISE, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 0 -qp 30 -x264-params weightp=0:ref=3:partitions=all"),
            s("pw", "testsrc2|fade=in:0:20", 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 0 -qp 28 -x264-params weightp=2:ref=3"),
            s("bv", NOISE, 320, 192, "yuv420p", "-aud 1 -g 30 -bf 2 -qp 28 -x264-params cabac=0:weightb=0:direct=spatial:b-pyramid=none"),
            s("bc", NOISE, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 2 -qp 28 -x264-params weightb=0:direct=spatial:b-pyramid=none"),
            s("bt", NOISE, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 3 -qp 30 -x264-params weightb=0:direct=temporal:b-pyramid=normal:ref=4"),
            s("bw", ZOOM, 640, 360, "yuv422p10le", "-aud 1 -g 30 -bf 3 -qp 30 -x264-params weightb=1:direct=auto:b-pyramid=normal:ref=4:partitions=all:me=umh:subme=9:trellis=2"),
            // cabac_init_idc 1 and 2
            s("c1", NOISE, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 2 -qp 26 -x264-params cabac-idc=1:ref=3:partitions=all:b-pyramid=normal"),
            s("c2", NOISE, 320, 192, "yuv420p10le", "-aud 1 -g 30 -bf 2 -qp 22 -x264-params cabac-idc=2:ref=3:partitions=all:b-pyramid=normal"),
            s("pq", ZOOM, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 1 -qp 24 -x264-params cqm=jvt"),
            s("ci", "testsrc2|noise=alls=70:allf=t", 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 2 -qp 40 -x264-params constrained-intra=1:partitions=all"),
            s("cv", "testsrc2|noise=alls=100:allf=t+u", 320, 192, "yuv420p", "-aud 1 -g 30 -bf 0 -qp 38 -x264-params constrained-intra=1:cabac=0:8x8dct=1"),
            s("bi", ZOOM, 640, 360, "yuv420p10le", "-aud 1 -g 12 -bf 2 -qp 34 -x264-params constrained-intra=1:weightb=1:slices=4"),
        ],
        30,
    );
}
#[test]
fn frames_of_both_kinds() {
    run(
        &[
            s("mp", LACED, 320, 192, "yuv420p", "-aud 1 -g 30 -bf 0 -qp 26 -flags +ildct+ilme -x264-params tff=1:cabac=0:no-deblock=1:8x8dct=0:weightp=0:ref=1:partitions=none"),
            s("mp2", LACED, 320, 192, "yuv420p", "-aud 1 -g 30 -bf 0 -qp 26 -flags +ildct+ilme -x264-params tff=1:cabac=0:no-deblock=1:weightp=0:ref=3:partitions=all"),
            s("mpd", LACED, 320, 192, "yuv420p", "-aud 1 -g 30 -bf 0 -qp 30 -flags +ildct+ilme -x264-params tff=1:cabac=0:weightp=0:ref=3"),
            s("mpc", LACED, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 0 -qp 30 -flags +ildct+ilme -x264-params tff=1:weightp=0:ref=3"),
            s("mbs", LACED, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 2 -qp 30 -flags +ildct+ilme -x264-params tff=1:weightb=0:direct=spatial"),
            s("mbv", LACED, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 2 -qp 30 -flags +ildct+ilme -x264-params tff=1:cabac=0:weightb=0:direct=spatial"),
            s("mbt", LACED, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 2 -qp 30 -flags +ildct+ilme -x264-params tff=1:weightb=0:direct=temporal"),
            s("mc1", LACED, 320, 192, "yuv422p10le", "-aud 1 -g 30 -bf 2 -qp 26 -flags +ildct+ilme -x264-params tff=1:cabac-idc=1:ref=3:partitions=all"),
            s("mc2", LACED, 320, 192, "yuv420p10le", "-aud 1 -g 30 -bf 2 -qp 22 -flags +ildct+ilme -x264-params tff=1:cabac-idc=2:ref=3:partitions=all"),
            s("mbw", LACED, 640, 360, "yuv422p10le", "-aud 1 -g 30 -bf 3 -qp 32 -flags +ildct+ilme -x264-params bff=1:weightb=1:direct=auto:b-pyramid=normal:ref=4:partitions=all:me=umh:subme=8"),
            s("mlong", LACED, 1920, 1080, "yuv422p10le", "-aud 1 -g 12 -bf 2 -crf 20 -preset veryfast -flags +ildct+ilme -x264-params tff=1:slices=8"),
        ],
        24,
    );
}

/// Streams that no encoder of this Mac writes: pictures whose fields are coded apart, alone and among frames. Three streams of x264 of one order of pictures
/// (one of frames, MBAFF or not; two of half the height, of which the pictures become the upper and the lower fields) are put into one, under the headers
/// that this needs. The coefficients of the fields lie elsewhere than where they were meant to: what comes is no good picture, but every reader must get
/// the same, and the vectors, lists, direct blocks and filters of fields and frames meet in every way.
mod woven {
    use super::common::write::{Bits, unit};
    use super::common::*;
    pub struct In(Vec<bool>, usize);
    impl In {
        pub fn new(nal: &[u8]) -> In {
            let (mut raw, mut zeros) = (vec![], 0);
            for &b in &nal[1..] {
                if zeros >= 2 && b == 3 {
                    zeros = 0;
                    continue;
                }
                raw.push(b);
                zeros = if b == 0 { zeros + 1 } else { 0 };
            }
            let mut bits: Vec<bool> = raw.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1)).collect();
            while bits.pop() == Some(false) {}
            In(bits, 0)
        }
        fn u(&mut self, n: u32) -> u32 {
            (0..n).fold(0, |v, _| {
                self.1 += 1;
                v << 1 | u32::from(self.0[self.1 - 1])
            })
        }
        fn ue(&mut self) -> u32 {
            let mut n = 0;
            while self.u(1) == 0 {
                n += 1;
            }
            (1 << n) - 1 + self.u(n)
        }
        fn se(&mut self) -> i32 {
            let v = self.ue() as i32;
            if v & 1 == 1 { (v + 1) / 2 } else { -(v / 2) }
        }
        fn rest(&mut self, o: &mut Bits) {
            while self.1 < self.0.len() {
                o.u(1, u32::from(self.0[self.1]));
                self.1 += 1;
            }
        }
    }
    /// What a reader of slices has to know.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Known {
        num: u32,
        poc: u32,
        poc_type: u32,
        frames_only: bool,
        present: bool,
        active: [u32; 2],
        qp: i32,
        weighted: u32,
    }
    pub fn known(sps: &[u8], pps: &[u8]) -> Known {
        let mut k = Known::default();
        let mut i = In::new(sps);
        let profile = i.u(8);
        i.u(16);
        i.ue();
        if profile >= 100 {
            for _ in 0..3 {
                i.ue();
            }
            assert_eq!(i.u(2), 0, "flat");
        }
        k.num = i.ue() + 4;
        k.poc_type = i.ue();
        if k.poc_type == 0 {
            k.poc = i.ue() + 4;
        }
        i.ue();
        i.u(1);
        i.ue();
        i.ue();
        k.frames_only = i.u(1) == 1;
        let mut i = In::new(pps);
        i.ue();
        i.ue();
        assert_eq!(i.u(1), 0, "CAVLC");
        k.present = i.u(1) == 1;
        assert_eq!(i.ue(), 0);
        k.active = [i.ue() + 1, i.ue() + 1];
        k.weighted = i.u(1);
        assert_eq!(i.u(2), 0, "no weights");
        k.qp = 26 + i.se();
        k
    }
    pub struct Slice {
        first: u32,
        kind: u32,
        num: u32,
        idr: bool,
        idr_id: u32,
        lsb: u32,
        bottom: i32,
        spatial: bool,
        active: [u32; 2],
        modify: [Vec<(u32, u32)>; 2],
        qp: i32,
        rest: In,
        pub head: u8,
    }
    pub fn read(n: &[u8], k: &Known) -> Slice {
        let mut i = In::new(n);
        let mut s = Slice { first: i.ue(), kind: i.ue() % 5, num: 0, idr: n[0] & 31 == 5, idr_id: 0, lsb: 0, bottom: 0, spatial: false, active: k.active, modify: [vec![], vec![]], qp: 0, rest: In(vec![], 0), head: n[0] };
        i.ue();
        s.num = i.u(k.num);
        if !k.frames_only {
            assert_eq!(i.u(1), 0);
        }
        if s.idr {
            s.idr_id = i.ue();
        }
        if k.poc_type == 0 {
            s.lsb = i.u(k.poc);
            if k.present {
                s.bottom = i.se();
            }
        }
        s.spatial = s.kind == 1 && i.u(1) == 1;
        let lists = [1, 2, 0][s.kind as usize];
        if lists > 0 {
            if i.u(1) == 1 {
                (0..lists).for_each(|x| s.active[x] = i.ue() + 1);
            }
            for x in 0..lists {
                if i.u(1) == 1 {
                    loop {
                        let op = i.ue();
                        if op == 3 {
                            break;
                        }
                        s.modify[x].push((op, i.ue()));
                    }
                }
            }
            assert!(s.kind != 0 || k.weighted == 0);
        }
        if n[0] >> 5 & 3 != 0 {
            if s.idr {
                i.u(2);
            } else {
                assert_eq!(i.u(1), 0, "nothing is managed");
            }
        }
        s.qp = k.qp + i.se();
        s.rest = i;
        s
    }
    /// The slice again, of a frame or of a field (the lower one, the second one).
    pub fn write(s: &mut Slice, k: &Known, field: Option<(bool, bool)>, temporal: bool) -> Vec<u8> {
        let mut o = Bits::default();
        let idr = s.idr && !field.is_some_and(|f| f.1);
        o.ue(s.first).ue(s.kind + 5).ue(0).u(k.num, s.num & ((1 << k.num) - 1));
        o.u(1, u32::from(field.is_some()));
        if let Some((low, _)) = field {
            o.u(1, u32::from(low));
        }
        if idr {
            o.ue(s.idr_id);
        }
        if k.poc_type == 0 {
            o.u(k.poc, (s.lsb + u32::from(field.is_some_and(|f| f.1))) & ((1 << k.poc) - 1));
            if k.present && field.is_none() {
                o.se(s.bottom);
            }
        }
        if s.kind == 1 {
            o.u(1, u32::from(s.spatial && !temporal));
        }
        let lists = [1, 2, 0][s.kind as usize];
        if lists > 0 {
            o.u(1, 1);
            (0..lists).for_each(|x| drop_it(o.ue(s.active[x] - 1)));
            for x in 0..lists {
                o.u(1, u32::from(!s.modify[x].is_empty()));
                if !s.modify[x].is_empty() {
                    s.modify[x].iter().for_each(|m| drop_it(o.ue(m.0).ue(m.1)));
                    o.ue(3);
                }
            }
        }
        let used = s.head >> 5 & 3 != 0;
        if used {
            if idr { o.u(2, 0) } else { o.u(1, 0) };
        }
        o.se(s.qp - k.qp);
        s.rest.rest(&mut o);
        unit(s.head & 0x60 | if idr { 5 } else { 1 }, &o.close())
    }
    fn drop_it(_: &mut Bits) {}
    /// `fields(n)`: is picture n (in the order of the stream) one of fields?
    pub fn weave(frames: &[u8], upper: &[u8], lower: &[u8], fields: impl Fn(usize) -> bool, lower_first: bool, temporal: bool) -> Vec<u8> {
        let sets = |d: &[u8]| {
            let u = units(d);
            let of = |t: u8| u.iter().find(|n| n[0] & 31 == t).unwrap().to_vec();
            (of(7), of(8))
        };
        let (sps, pps) = sets(frames);
        let k = known(&sps, &pps);
        assert!(!k.frames_only);
        let (ku, kl) = (sets(upper), sets(lower));
        let (ku, kl) = (known(&ku.0, &ku.1), known(&kl.0, &kl.1));
        let (f, a, b) = (pictures(frames), pictures(upper), pictures(lower));
        assert!(f.len() == a.len() && a.len() == b.len());
        let mut o = vec![];
        let slices = |p: &[&[u8]], k: &Known| -> Vec<Slice> { p.iter().filter(|n| matches!(n[0] & 31, 1 | 5)).map(|n| read(n, k)).collect() };
        for n in 0..f.len() {
            let whole = slices(&f[n], &k);
            o.extend(unit(9, &[0xf0]));
            if whole[0].idr {
                o.extend([0, 0, 0, 1]);
                o.extend(&sps);
                o.extend([0, 0, 0, 1]);
                o.extend(&pps);
            }
            if fields(n) {
                let mut both = [(false, &a[n], &ku), (true, &b[n], &kl)];
                if lower_first {
                    both.reverse();
                }
                for (second, (low, p, kp)) in both.into_iter().enumerate() {
                    for mut s in slices(p, kp) {
                        // (its order is that of the frames)
                        assert_eq!((s.kind, s.num), (whole[0].kind, whole[0].num), "picture {n}");
                        (s.lsb, s.idr_id) = (whole[0].lsb, whole[0].idr_id);
                        o.extend(write(&mut s, &k, Some((low, second == 1)), temporal));
                    }
                }
            } else {
                for mut s in whole {
                    o.extend(write(&mut s, &k, None, temporal));
                }
            }
        }
        o
    }
}
fn weave(name: &str, chroma: &str, adaptive: bool, extra: &str, fields: impl Fn(usize) -> bool, lower_first: bool, temporal: bool) {
    let n = 14;
    let common = format!("-aud 1 -g 24 -qp 28 -sc_threshold 0 -profile:v {} {extra}", if chroma == "yuv420p" { "high" } else { "high422" });
    let x = "cabac=0:b-adapt=0:scenecut=0:b-pyramid=none:weightp=0:weightb=0:8x8dct=1:rc-lookahead=0:mbtree=0:keyint=24:min-keyint=24";
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let spec = |source: &'static str, h: u32, more: &str| Spec { name: "weave", source, size: (256, h), pix: leak(chroma.into()), args: leak(format!("{common} -x264-params {x}{more}")) };
    // (what is interlaced is told by the encoder only if it is MBAFF; else it is a frame of an interlaced stream)
    let frames = encode(&spec(if adaptive { LACED } else { NOISE }, 192, match (adaptive, lower_first) {
        (true, false) => ":tff=1:direct=spatial",
        (true, true) => ":bff=1:direct=spatial",
        _ => ":fake-interlaced=1:direct=spatial",
    }), n);
    let upper = encode(&spec(NOISE, 96, ":direct=spatial"), n);
    let lower = encode(&spec("testsrc2|hflip,noise=alls=20:allf=t", 96, ":direct=spatial"), n);
    let d = woven::weave(&frames, &upper, &lower, fields, lower_first, temporal);
    let (i, ours, reports) = stream(&d, 3);
    let theirs = reference(name, &d, chroma);
    assert!(reports.iter().all(|r| r.exact()), "{name}: {reports:?}");
    assert_eq!(ours.len() * ours[0].len(), theirs.len(), "{name}: {} pictures", ours.len());
    for (k, (a, b)) in ours.iter().zip(theirs.chunks(ours[0].len())).enumerate() {
        if let Some(x) = difference(&i, a, b) {
            panic!("{name}, picture {k}: {x}");
        }
    }
    println!("exact: {name} {i:?}");
}
#[test]
fn fields_coded_apart() {
    if !have_ffmpeg() {
        return;
    }
    let only = std::env::var("ONLY").ok();
    let mut bad = vec![];
    let ways: [(&str, fn(usize) -> bool); 4] = [("all", |_| true), ("turns", |n| n % 2 == 1), ("thirds", |n| n / 3 % 2 == 0), ("frames", |_| false)];
    for chroma in ["yuv420p", "yuv422p10le"] {
        for (kind, adaptive) in [("plain", false), ("adaptive", true)] {
            for (what, extra, temporal) in [("p", "-bf 0 -refs 1", false), ("p3", "-bf 0 -refs 3", false), ("bs", "-bf 2 -refs 1", false), ("bt", "-bf 2 -refs 2", true)] {
                for (n, (how, fields)) in ways.into_iter().enumerate() {
                    // (which field is first changes what lies beside direct blocks: with B, in turns)
                    let lower_first = what.starts_with('b') && (n + usize::from(chroma == "yuv420p")) % 2 == 1;
                    let name = format!("{chroma}-{kind}-{what}-{how}-{}", if lower_first { "lower" } else { "upper" });
                    if only.as_deref().is_some_and(|o| o != name) {
                        continue;
                    }
                    if std::panic::catch_unwind(|| weave(&name, chroma, adaptive, extra, fields, lower_first, temporal)).is_err() {
                        bad.push(name);
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Every kind of partition (tables 7-13, 7-14, 7-17, 7-18), which the encoder of this Mac uses in part: three pictures written bit by bit, one of plain samples, one
/// of P and one of B whose macroblocks take every kind by turns, with vectors as they come.
#[test]
fn every_kind_of_partition() {
    use tables::{B_SUB_TYPES, B_TYPES, P_SUB_TYPES, P_TYPES, Uses};
    use write::{Bits, unit};
    if !have_ffmpeg() {
        return;
    }
    let (mw, mh) = (8usize, 12usize);
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    // 10 bits of 4:2:0, frames, order of type 0 with 4 bits, two references
    let mut sps = Bits::default();
    sps.u(8, 110).u(8, 0).u(8, 40).ue(0).ue(1).ue(2).ue(2).u(2, 0).ue(0).ue(0).ue(0).ue(2).u(1, 0).ue(mw as u32 - 1).ue(mh as u32 - 1).u(1, 1).u(1, 1).u(1, 0).u(1, 0);
    let mut pps = Bits::default();
    pps.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).se(0).se(0).se(0).u(3, 0b100);
    let mut d = [unit(9, &[0x10]), unit(0x67, &sps.close()), unit(0x68, &pps.close())].concat();
    let mut s = Bits::default();
    s.ue(0).ue(7).ue(0).u(4, 0).ue(0).u(4, 0).u(2, 0).se(0).ue(1);
    for _ in 0..mw * mh {
        s.ue(25);
        s.align(false);
        for _ in 0..384 {
            s.u(10, 300 + rng.below(400) as u32);
        }
    }
    d.extend(unit(0x65, &s.close()));
    fn vectors(s: &mut Bits, rng: &mut Rng, n: usize) {
        for _ in 0..2 * n {
            s.se(rng.below(25) as i32 - 12);
        }
    }
    let mut seen = [[0; 23]; 2];
    let mut subs = [[0; 13]; 2];
    for b in [false, true] {
        d.extend(unit(9, &[if b { 0x50 } else { 0x30 }]));
        let mut s = Bits::default();
        // (the second one in the stream is shown last)
        s.ue(0).ue(if b { 6 } else { 5 }).ue(0).u(4, if b { 2 } else { 1 }).u(4, if b { 4 } else { 8 });
        if b {
            s.u(1, 1);
        }
        s.u(1, 0).u(if b { 2 } else { 1 }, 0);
        if !b {
            s.u(1, 0);
        }
        // (filtered)
        s.se(8).ue(0).se(0).se(0);
        for a in 0..mw * mh {
            let kinds = if b { 23 } else { 5 };
            let t = if a % 3 == 0 { [3, 22][usize::from(b)] } else { a % kinds };
            seen[usize::from(b)][t] += 1;
            s.ue(0).ue(t as u32);
            if t == 22 || (!b && t >= 3) {
                let table: &[(usize, usize, Uses)] = if b { &B_SUB_TYPES } else { &P_SUB_TYPES };
                let four: [usize; 4] = std::array::from_fn(|_| rng.below(table.len()));
                for k in four {
                    subs[usize::from(b)][k] += 1;
                    s.ue(k as u32);
                }
                for list in 0..2 {
                    for k in four.into_iter().filter(|k| table[*k].2[list]) {
                        vectors(&mut s, &mut rng, 64 / (table[k].0 * table[k].1));
                    }
                }
            } else if t > 0 || !b {
                let (w, h, first, second) = if b { B_TYPES[t - 1] } else { P_TYPES[t] };
                for list in 0..2 {
                    let parts = [first, second];
                    vectors(&mut s, &mut rng, parts.iter().take(256 / (w * h)).filter(|p| p[list]).count());
                }
            }
            // no coefficients
            s.ue(0);
        }
        d.extend(unit(if b { 0x01 } else { 0x41 }, &s.close()));
    }
    assert!(seen[0][..5].iter().chain(&seen[1]).chain(&subs[0][..4]).chain(&subs[1]).all(|n| *n > 0), "{seen:?} {subs:?}");
    let (i, ours, reports) = stream(&d, 2);
    assert!(reports.iter().all(|r| r.exact()), "{reports:?}");
    let theirs = reference("partitions", &d, "yuv420p10le");
    assert_eq!((ours.len(), ours.len() * ours[0].len()), (3, theirs.len()));
    for (k, (a, b)) in ours.iter().zip(theirs.chunks(ours[0].len())).enumerate() {
        if let Some(x) = difference(&i, a, b) {
            panic!("picture {k}: {x}");
        }
    }
}
/// What is kept and how lists are made of it: numbers that wrap, pictures that are not kept, commands 1 to 6 for what is kept (long terms among them), lists that
/// are modified, orders of type 0, 1 and 2. Streams written bit by bit, whose pictures show which one each entry of their list is.
#[test]
fn what_is_kept() {
    use write::{Bits, unit};
    if !have_ffmpeg() {
        return;
    }
    const KEPT: usize = 4;
    for (seed, order) in (0..12u64).flat_map(|s| [(s, 0u32), (s, 1), (s, 2)]) {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d ^ (seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ order as u64);
        let mut sps = Bits::default();
        sps.u(8, 110).u(8, 0).u(8, 40).ue(0).ue(1).ue(2).ue(2).u(2, 0).ue(0).ue(order);
        match order {
            // 8 bits; steps of 2 and 4, and one more where it is not kept
            0 => _ = sps.ue(4),
            1 => _ = sps.u(1, 1).se(1).se(0).ue(2).se(2).se(4),
            _ => {}
        }
        sps.ue(KEPT as u32).u(1, 0).ue(1).ue(1).u(1, 1).u(1, 1).u(1, 0).u(1, 0);
        let mut pps = Bits::default();
        pps.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).se(0).se(0).se(0).u(3, 0b100);
        let sets = [unit(0x67, &sps.close()), unit(0x68, &pps.close())].concat();
        // numbers of those for short use, the newest last; places for long use; how many of these there may be
        let (mut short, mut long, mut room): (Vec<i32>, Vec<u32>, u32) = (vec![], vec![], 0);
        let (mut num, mut shown, mut d, mut used) = (0i32, 0u32, vec![], [0; 7]);
        // pictures behind which the order counts anew
        let mut anew = vec![];
        let mut after_one_not_kept = false;
        for n in 0..40 {
            let idr = n == 0;
            let kept = idr || after_one_not_kept || rng.below(4) > 0;
            after_one_not_kept = !kept;
            let mut s = Bits::default();
            s.ue(0).ue(if idr { 7 } else { 5 }).ue(0).u(4, num as u32 & 15);
            if idr {
                s.ue(0);
            }
            if order == 0 {
                s.u(8, shown & 255);
            }
            shown += 2;
            let wrap = |f: i32| if f > num & 15 { f - 16 } else { f };
            let mut entries: Vec<Result<i32, u32>> = vec![];
            if !idr {
                // the list as it is at first: short use by falling number, long use by rising place
                let mut a: Vec<i32> = short.iter().map(|f| wrap(*f)).collect();
                a.sort_by_key(|x| -x);
                let mut b = long.clone();
                b.sort_unstable();
                entries = a.into_iter().map(Ok).chain(b.into_iter().map(Err)).collect();
                s.u(1, 1).ue(entries.len() as u32 - 1);
                // some of them to the front
                if rng.below(2) == 0 {
                    s.u(1, 1);
                    let mut pred = num & 15;
                    for _ in 0..1 + rng.below(entries.len()) {
                        match entries[rng.below(entries.len())] {
                            Ok(f) => {
                                // (the difference modulo 16, upwards or downwards)
                                let down = (pred - f).rem_euclid(16);
                                let (op, by) = if rng.below(2) == 0 { (0, if down == 0 { 16 } else { down }) } else { (1, if down == 0 { 16 } else { 16 - down }) };
                                s.ue(op).ue(by as u32 - 1);
                                pred = f.rem_euclid(16);
                            }
                            Err(i) => _ = s.ue(2).ue(i),
                        }
                    }
                    s.ue(3);
                } else {
                    s.u(1, 0);
                }
            }
            let mut cleared = false;
            if kept && idr {
                s.u(2, 0);
                (short, long, room) = (vec![0], vec![], 0);
            } else if kept {
                let full = short.len() + long.len() >= KEPT;
                // the sliding window needs one for short use to go
                let commands = rng.below(2) == 0 || (full && short.is_empty());
                s.u(1, u32::from(commands));
                let cur = num & 15;
                let mut own = None;
                if commands {
                    let mut say = |s: &mut Bits, op: usize, a: Option<u32>, b: Option<u32>| {
                        used[op] += 1;
                        s.ue(op as u32);
                        [a, b].into_iter().flatten().for_each(|x| _ = s.ue(x));
                    };
                    if rng.below(9) == 0 {
                        say(&mut s, 5, None, None);
                        (short, long, room) = (vec![], vec![], 0);
                        cleared = true;
                    } else {
                        if rng.below(3) == 0 {
                            room = rng.below(3) as u32 + 1;
                            say(&mut s, 4, Some(room), None);
                            long.retain(|i| *i < room);
                        }
                        if room > 0 && !short.is_empty() && rng.below(2) == 0 {
                            let f = short.remove(rng.below(short.len()));
                            let i = rng.below(room as usize) as u32;
                            say(&mut s, 3, Some((cur - wrap(f) - 1) as u32), Some(i));
                            long.retain(|x| *x != i);
                            long.push(i);
                        }
                        if room > 0 && rng.below(3) == 0 {
                            let i = rng.below(room as usize) as u32;
                            own = Some(i);
                        }
                        let stays = |long: &Vec<u32>| long.iter().filter(|x| Some(**x) != own).count();
                        while short.len() + stays(&long) >= KEPT {
                            if !short.is_empty() && (stays(&long) == 0 || rng.below(2) == 0) {
                                let f = short.remove(rng.below(short.len()));
                                say(&mut s, 1, Some((cur - wrap(f) - 1) as u32), None);
                            } else {
                                let k = long.iter().position(|x| Some(*x) != own).unwrap();
                                say(&mut s, 2, Some(long.remove(k)), None);
                            }
                        }
                        if let Some(i) = own {
                            say(&mut s, 6, Some(i), None);
                            long.retain(|x| *x != i);
                            long.push(i);
                        }
                    }
                    s.ue(0);
                } else if full {
                    let oldest = short.iter().map(|f| wrap(*f)).min().unwrap();
                    short.retain(|f| wrap(*f) != oldest);
                }
                if own.is_none() {
                    short.push(if cleared { 0 } else { cur });
                }
            }
            s.se(0).ue(1);
            for mb in 0..4 {
                if !idr {
                    s.ue(0);
                }
                if idr || mb == n % 4 {
                    s.ue(if idr { 25 } else { 30 });
                    s.align(false);
                    let v = rng.below(800) as u32;
                    (0..384).for_each(|k| _ = s.u(10, v + (k * 7 % 32)));
                    continue;
                }
                let i = rng.below(entries.len()) as u32;
                s.ue(0);
                match entries.len() {
                    1 => {}
                    2 => _ = s.u(1, 1 - i),
                    _ => _ = s.ue(i),
                }
                s.se(rng.below(9) as i32 - 4).se(rng.below(9) as i32 - 4).ue(0);
            }
            d.extend(unit(9, &[if idr { 0x10 } else { 0x30 }]));
            if idr {
                d.extend(&sets);
            }
            d.extend(unit(if idr { 0x65 } else if kept { 0x41 } else { 0x01 }, &s.close()));
            if cleared {
                (num, shown) = (0, 2);
            }
            anew.push(idr || cleared);
            if kept {
                num += 1;
            }
        }
        let pictures = pictures(&d);
        let mut stream = pn_avc::Stream::new(pn_avc::Sets::default());
        let mut last = 0;
        let ours: Vec<Vec<u8>> = pictures
            .iter()
            .enumerate()
            .map(|(n, p)| {
                let x = stream.decode(p, (32, 32), 1).unwrap_or_else(|e| panic!("{seed}/{order}, picture {n}: {e}"));
                assert!(x.report.exact(), "{seed}/{order}, picture {n}: {:?}", x.report);
                // (all are shown as they come)
                assert!(x.begins || x.order > last, "{seed}/{order}, picture {n}: {} after {last}", x.order);
                last = if anew[n] { 0 } else { x.order };
                laid_out(&x.info(), |out| x.write(out)).unwrap()
            })
            .collect();
        let theirs = reference(&format!("kept-{seed}-{order}"), &d, "yuv420p10le");
        assert_eq!(ours.len() * ours[0].len(), theirs.len(), "{seed}/{order}: {:?}", used);
        let i = pn_avc::Info { width: 32, height: 32, bits: 10, chroma: 420, fields: false };
        for (n, (a, b)) in ours.iter().zip(theirs.chunks(ours[0].len())).enumerate() {
            if let Some(x) = difference(&i, a, b) {
                panic!("{seed}/{order}, picture {n}: {x} ({used:?})");
            }
        }
        println!("exact: {seed}/{order}, commands {used:?}");
    }
}
