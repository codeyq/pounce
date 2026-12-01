//! Opening must be lazy and fast: 100 GB sparse file, 2 h of 60 fps video with B-frames, AAC and PCM audio.
mod common;
#[path = "common/bmff.rs"]
mod bmff;
use bmff::*;
use std::os::unix::fs::FileExt;

fn big(path: &std::path::Path, hours: u32) {
    let n = 60 * 3600 * hours;
    let gop = 60;
    let per = (100u64 << 30) / n as u64;
    let avcc = bx(b"avcC", &[&[1, 0x64, 0, 0x33, 0xff, 0xe0, 0]]);
    let mut v = T { id: 1, handler: *b"vide", ts: 60000, dur: n * 1001, entry: visual(b"avc1", 3840, 2160, &[&avcc]), stts: vec![(n, 1001)], w: 3840, h: 2160, elst: vec![(0, 2002)], ..Default::default() };
    v.ctts = (0..n).map(|i| (1, if i % 4 == 0 { 5005 } else { [2002, 0, 1001][(i % 4) as usize - 1] })).collect();
    v.sizes = (0..n).map(|i| if i % gop == 0 { 900_000 } else { 100_000 + i % 1000 }).collect();
    v.stsc = vec![[1, 1, 1]];
    v.chunks = (0..n as u64).map(|i| 1 << 20 | (i * per + (2 << 20))).collect();
    v.stss = Some((0..n).step_by(gop as usize).map(|i| i + 1).collect());
    let np = 3600 * hours * 48000 / 1024;
    let mut a = T { id: 2, handler: *b"soun", ts: 48000, dur: np * 1024, entry: sound(b"mp4a", 2, 16, 48000, &[]), stts: vec![(np, 1024)], ..Default::default() };
    a.sizes = vec![700; np as usize];
    a.stsc = vec![[1, 47, 1]];
    a.chunks = (0..np as u64 / 47 + 1).map(|i| (4 << 20) + i * 50000 * 47).collect();
    let nf = 3600 * hours * 48000;
    let mut p = T { id: 3, handler: *b"soun", ts: 48000, dur: nf, entry: sound(b"twos", 2, 16, 48000, &[]), stts: vec![(nf, 1)], uniform: 4, count: nf, ..Default::default() };
    p.stsc = vec![[1, 24000, 1]];
    p.chunks = (0..nf as u64 / 24000).map(|i| (9 << 20) + i * 1_000_000).collect();
    let mv = moov(60000, n * 1001, &[v, a, p], &[]);
    let f = std::fs::File::create(path).unwrap();
    let head = ftyp(b"isom");
    f.write_all_at(&head, 0).unwrap();
    let mdat_at = head.len() as u64;
    let mdat_len = (100u64 << 30) + (64 << 20);
    f.write_all_at(&cat(&[&u32s(&[1]), b"mdat", &mdat_len.to_be_bytes()]), mdat_at).unwrap();
    f.set_len(mdat_at + mdat_len).unwrap();
    f.write_all_at(&mv, mdat_at + mdat_len).unwrap();
}
#[test]
fn hundred_gigabytes() {
    let p = common::dir().join("big100g.mp4");
    big(&p, 2);
    // thread time, best of a few runs: other work on the machine is not what is measured
    fn best<T>(mut f: impl FnMut() -> T) -> (T, f64) {
        (0..7).map(|_| { let t = common::cpu(); let v = f(); (v, (common::cpu() - t) * 1e3) }).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
    }
    let (c, open) = best(|| pn_demux::open(&p).unwrap());
    let v = c.nth(pn_demux::Kind::Video, 0).unwrap();
    assert_eq!(v.samples.len(), 432_000);
    let (ix, index) = best(|| pn_demux::frame_index(v));
    assert_eq!((ix.frames.len(), ix.rate, ix.vfr, ix.syncs.len()), (432_000, pn_base::FrameRate::new(60000, 1001), false, 7200));
    assert_eq!(c.nth(pn_demux::Kind::Audio, 1).unwrap().samples.len(), 14400);
    let probe = best(|| pn_demux::probe(&p).unwrap()).1;
    eprintln!("100 GB / 2 h: open {open:.1} ms, frame_index {index:.1} ms, probe {probe:.1} ms");
    let limit = if cfg!(debug_assertions) { 400. } else { 60. };
    assert!(open + index < limit, "open {open:.1} ms + index {index:.1} ms");
    std::fs::remove_file(&p).unwrap();
}
