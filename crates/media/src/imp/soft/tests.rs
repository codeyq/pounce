//! Conformance streams of AOM (https://storage.googleapis.com/aom-test-data) and of libvpx (https://storage.googleapis.com/downloads.webmproject.org/test_data/libvpx),
//! in `target/scratch/vec/av1v` and `vp9` (`POUNCE_VECTORS` says where else), every sample of every picture; and streams that were hurt.
use super::*;
use std::path::{Path, PathBuf};

fn vectors(dir: &str) -> Vec<PathBuf> {
    let root = std::env::var_os("POUNCE_VECTORS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vec"));
    let mut v: Vec<PathBuf> = std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.retain(|p| p.extension().is_some_and(|e| e == "md5") && p.with_extension("").exists());
    // (a picture of 19200 pixels: Pounce has 16384 a side)
    v.retain(|p| !p.to_string_lossy().contains("13-largescaling"));
    v.sort();
    v
}
/// RFC 1321.
pub fn md5(d: &[u8]) -> String {
    let mut s: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let k: Vec<u32> = (1..=64).map(|i| ((i as f64).sin().abs() * 4_294_967_296.0) as u32).collect();
    const R: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let mut tail = d[d.len() / 64 * 64..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend((d.len() as u64 * 8).to_le_bytes());
    for block in d.chunks_exact(64).chain(tail.chunks_exact(64)) {
        let m: Vec<u32> = block.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
        let [mut a, mut b, mut c, mut e] = s;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => (b & c | !b & e, i),
                1 => (e & b | !e & c, (5 * i + 1) % 16),
                2 => (b ^ c ^ e, (3 * i + 5) % 16),
                _ => (c ^ (b | !e), 7 * i % 16),
            };
            let t = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]);
            (a, e, c, b) = (e, c, b, b.wrapping_add(t.rotate_left(R[i / 16][i % 4])));
        }
        for (s, v) in s.iter_mut().zip([a, b, c, e]) {
            *s = s.wrapping_add(v);
        }
    }
    s.iter().flat_map(|v| v.to_le_bytes()).map(|b| format!("{b:02x}")).collect()
}
#[test]
fn md5_is_md5() {
    assert_eq!(md5(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"), "57edf4a22be3c955ac49da2e2107b67a");
}
/// The samples of a file, its codec and size: IVF, or what the demuxer reads.
pub fn samples(p: &Path) -> (String, (u32, u32), Vec<Vec<u8>>) {
    let d = std::fs::read(p).unwrap();
    if d.starts_with(b"DKIF") {
        let (mut at, mut v) = (u16::from_le_bytes([d[6], d[7]]) as usize, vec![]);
        while at + 12 <= d.len() {
            let n = u32::from_le_bytes(d[at..at + 4].try_into().unwrap()) as usize;
            v.push(d[at + 12..(at + 12 + n).min(d.len())].to_vec());
            at += 12 + n;
        }
        let codec = if &d[8..12] == b"AV01" { "av1" } else { "vp9" };
        return (codec.into(), (u16::from_le_bytes([d[12], d[13]]) as u32, u16::from_le_bytes([d[14], d[15]]) as u32), v);
    }
    let c = pn_demux::open(p).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap().clone();
    let v = t.video.as_ref().unwrap();
    (t.codec.clone(), (v.coded_w, v.coded_h), t.samples.iter().map(|s| c.read_sample(&t, s).unwrap()).collect())
}
/// Every picture in order, as a player asks for them. (Pictures that a decoder in the program gives.)
pub fn pictures(codec: &str, size: (u32, u32), samples: &[Vec<u8>], threads: usize) -> Vec<(u32, Picture)> {
    let mut s = Stream::new(codec, size, threads, None).unwrap();
    let mut o = vec![];
    for (n, d) in samples.iter().enumerate() {
        let _ = s.feed(n as u32, d);
        o.extend(s.came_out());
    }
    while s.drain() {
        o.extend(s.came_out());
    }
    o
}
fn conform(dir: &str, least: usize) {
    let v = vectors(dir);
    if v.len() < least {
        return pn_base::skips::missing("conformance streams");
    }
    let bad = parking_lot::Mutex::new(vec![]);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let frames = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for k in 0..4 {
            let (v, bad, next, frames) = (&v, &bad, &next, &frames);
            sc.spawn(move || {
                while let Some(m) = v.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let p = m.with_extension("");
                    let name = p.file_name().unwrap().to_string_lossy().to_string();
                    let want = std::fs::read_to_string(m).unwrap();
                    let (codec, size, s) = samples(&p);
                    // (the threads vary from file to file: 1, 3, 8 and 14)
                    let o = pictures(&codec, size, &s, [1, 3, 8, 14][(k + name.len()) % 4]);
                    frames.fetch_add(o.len(), std::sync::atomic::Ordering::Relaxed);
                    let lines: Vec<&str> = want.lines().filter_map(|l| l.split_whitespace().next()).collect();
                    let ok = if lines.len() == 1 && o.len() != 1 {
                        let all: Vec<u8> = o.iter().flat_map(|p| p.1.raw_grey()).collect();
                        md5(&all) == lines[0]
                    } else {
                        lines.len() == o.len() && o.iter().zip(&lines).all(|(p, l)| md5(&p.1.raw_grey()) == *l)
                    };
                    if !ok {
                        let first = o.iter().zip(&lines).position(|(p, l)| md5(&p.1.raw_grey()) != *l);
                        bad.lock().push(format!("{name}: {} pictures, {} lines, first wrong {first:?}", o.len(), lines.len()));
                    }
                }
            });
        }
    });
    let bad = bad.into_inner();
    println!("{} streams of {dir}, {} pictures", v.len(), frames.into_inner());
    assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), v.len(), bad.join("\n"));
}
impl Picture {
    /// A picture without colours as the reference decoder writes it: grey planes behind it.
    fn raw_grey(&self) -> Vec<u8> {
        let mut d = self.raw();
        if self.cut == Cut::Mono {
            let n = (self.width as usize).div_ceil(2) * (self.height as usize).div_ceil(2) * 2;
            if self.bits == 8 { d.extend(vec![128u8; n]) } else { d.extend((0..n).flat_map(|_| (1u16 << (self.bits - 1)).to_le_bytes())) }
        }
        d
    }
}
#[test]
fn conformance_av1() {
    // (tests of what the process has in memory, and of who answers in time, run without it)
    let _alone = crate::imp::movie::ALONE.lock();
    conform("av1v", 200)
}
#[test]
fn conformance_vp9() {
    // (tests of what the process has in memory, and of who answers in time, run without it)
    let _alone = crate::imp::movie::ALONE.lock();
    conform("vp9", 200)
}
/// Streams whose bits were changed, cut, doubled and exchanged, and noise: no panic, no standing still, and no more memory than pictures of 8K take.
#[test]
fn mutations() {
    // (tests of what the process has in memory, and of who answers in time, run without it)
    let _alone = crate::imp::movie::ALONE.lock();
    let mut files: Vec<PathBuf> = vectors("av1v").into_iter().chain(vectors("vp9")).map(|p| p.with_extension("")).collect();
    files.retain(|p| p.metadata().is_ok_and(|m| m.len() < 60_000));
    if files.len() < 100 {
        return pn_base::skips::missing("conformance streams");
    }
    let rounds: usize = std::env::var("POUNCE_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    let mut below = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as usize % n.max(1)
    };
    // (who stands still is told by name)
    let at = Arc::new(parking_lot::Mutex::new((String::new(), std::time::Instant::now())));
    let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watch = {
        let (at, over) = (at.clone(), over.clone());
        std::thread::spawn(move || {
            while !over.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(200));
                let g = at.lock();
                if g.1.elapsed().as_secs() > 240 {
                    eprintln!("{} stands still", g.0);
                    std::process::exit(99);
                }
            }
        })
    };
    let (mut whole, mut refused) = (0, 0);
    for round in 0..rounds {
        let p = &files[below(files.len())];
        let (codec, size, mut s) = samples(p);
        s.truncate(10);
        let how = below(8);
        *at.lock() = (format!("{round}: {} by {how}", p.display()), std::time::Instant::now());
        for _ in 0..1 + below(4) {
            let k = below(s.len());
            let n = s[k].len();
            match how {
                0 | 1 => {
                    for _ in 0..1 + below(6) {
                        let (i, b) = (below(n), below(8));
                        if let Some(v) = s[k].get_mut(i) {
                            *v ^= 1 << b;
                        }
                    }
                }
                2 => s[k].truncate(below(n)),
                3 => (0..below(24)).for_each(|_| s[k].push(below(256) as u8)),
                // (the headers)
                4 => (0..n.min(24)).for_each(|i| if below(4) == 0 { s[k][i] = below(256) as u8 }),
                5 => {
                    let j = below(s.len());
                    s.swap(k, j);
                }
                6 => {
                    let j = below(s.len());
                    let other = s[j].clone();
                    let cut = below(other.len());
                    s[k].splice(..cut.min(n), other[..cut].iter().copied());
                }
                _ => s[k] = (0..below(400)).map(|_| below(256) as u8).collect(),
            }
        }
        let o = pictures(&codec, size, &s, [1, 2, 6, 14][round % 4]);
        for (_, p) in &o {
            assert!(p.width as u64 * p.height as u64 <= ROOM, "{}x{}", p.width, p.height);
        }
        // what comes of it can be shown
        if let Some((_, p)) = o.last() {
            p.write(4).unwrap();
        }
        whole += o.len();
        refused += s.len().saturating_sub(o.len());
    }
    over.store(true, std::sync::atomic::Ordering::Relaxed);
    watch.join().unwrap();
    println!("{rounds} rounds: {whole} pictures came, {refused} did not");
    assert!(whole > 100 && refused > 100, "{whole} {refused}");
}
#[test]
fn sizes_and_numbers_of_pictures_are_read() {
    // profile 0, a key frame of 352 x 288, shown
    let key = |w: u32, h: u32| {
        let mut b = vec![0x82u8, 0x49, 0x83, 0x42];
        // color_space 0 and range 0, then 16 bits each
        let v = (((w - 1) as u64) << 16 | (h - 1) as u64) << 4;
        b.extend(v.to_be_bytes()[3..].iter());
        b
    };
    assert_eq!(vp9_pixels(&key(352, 288)), Some(352 * 288));
    assert_eq!(vp9_pixels(&key(16384, 16384)), Some(1 << 28));
    let mut s = Stream::new("vp9", (352, 288), 1, None).unwrap();
    assert!(s.feed(0, &key(16384, 16384)).unwrap_err().to_string().contains("larger"));
    for n in 0..9 {
        assert_eq!(vp9_pixels(&key(352, 288)[..n]), None, "{n}");
    }
    // a superframe of three, of which one is shown, and one that says show_existing_frame
    let (hidden, shown, again) = ([0x80u8, 0, 0, 0], [0x82u8, 0, 0, 0], [0x88u8]);
    assert_eq!((vp9_shown(&hidden), vp9_shown(&shown), vp9_shown(&again)), (0, 1, 1));
    let all = [&hidden[..], &shown, &again, &[0xc2, 4, 4, 1, 0xc2]].concat();
    assert_eq!(vp9_shown(&all), 2);
    for n in 0..all.len() {
        let _ = vp9_shown(&all[..n]);
    }
    let _ = vp9_shown(&[0xc2, 255, 255, 255, 0xc2]);
}
