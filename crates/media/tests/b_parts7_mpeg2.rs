//! b-parts7, fmt-mpeg2-dv: MPEG-2 whose pictures are fields, two to a frame. No encoder here makes such: the pictures are made by hand (Rec. ITU-T H.262: every block one brightness,
//! which takes Tables B.2, B.3, B.12 and B.13 alone), and laid into a transport stream as broadcasters do, a field in a packet of its own.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};

const W: usize = 352;
const H: usize = 288;
const N: usize = 12;
#[derive(Default)]
struct Bits(Vec<u8>, u32);
impl Bits {
    fn put(&mut self, n: u32, v: u32) {
        for k in (0..n).rev() {
            if self.1 == 0 {
                self.0.push(0)
            }
            *self.0.last_mut().unwrap() |= ((v >> k & 1) as u8) << (7 - self.1);
            self.1 = (self.1 + 1) % 8
        }
    }
    fn word(&mut self, s: &str) {
        s.bytes().for_each(|b| self.put(1, (b == b'1') as u32))
    }
    /// A start code, at a whole byte.
    fn start(&mut self, code: u8) {
        self.1 = 0;
        self.0.extend([0, 0, 1, code])
    }
    /// The step of a block's mean from that before it, and no more of the block.
    fn mean(&mut self, step: i32, luma: bool) {
        const L: [&str; 9] = ["100", "00", "01", "101", "110", "1110", "11110", "111110", "1111110"];
        const C: [&str; 9] = ["00", "01", "10", "110", "1110", "11110", "111110", "1111110", "11111110"];
        let n = 32 - step.unsigned_abs().leading_zeros();
        self.word(if luma { L } else { C }[n as usize]);
        self.put(n, if step < 0 { step + (1 << n) - 1 } else { step } as u32);
        self.word("10")
    }
}
/// What a field of a frame shows, in its 22 by 9 macroblocks.
fn shown(frame: usize, top: bool, x: usize) -> i32 {
    let y = 40 + 12 * frame as i32 + 2 * x as i32;
    if top { y } else { 255 - y }
}
/// One field; with what begins a sequence where it is the first.
fn field(frame: usize, top: bool, second: bool) -> Vec<u8> {
    let mut b = Bits::default();
    let own = frame.is_multiple_of(6) && !second;
    if own {
        b.start(0xb3);
        [(12, W as u32), (12, H as u32), (4, 2), (4, 3), (18, 10_000), (1, 1), (10, 100), (3, 0)].iter().for_each(|x| b.put(x.0, x.1));
        b.start(0xb5);
        [(4, 1), (8, 0x48), (1, 0), (2, 1), (4, 0), (12, 0), (1, 1), (8, 0), (1, 0), (7, 0)].iter().for_each(|x| b.put(x.0, x.1));
        b.start(0xb8);
        [(12, 0), (1, 1), (12, frame as u32), (1, 1), (1, 0)].iter().for_each(|x| b.put(x.0, x.1));
    }
    b.start(0);
    [(10, frame as u32 % 6), (3, if own { 1 } else { 2 }), (16, 0xffff)].iter().for_each(|x| b.put(x.0, x.1));
    if !own {
        b.put(4, 7)
    }
    b.put(1, 0);
    b.start(0xb5);
    b.put(4, 8);
    [if own { 15 } else { 1 }, if own { 15 } else { 1 }, 15, 15].iter().for_each(|f| b.put(4, *f));
    [(2, 0), (2, if top { 1 } else { 2 }), (10, 0)].iter().for_each(|x| b.put(x.0, x.1));
    for row in 0..H / 32 {
        b.start(row as u8 + 1);
        b.put(6, 8 << 1);
        let mut before = [128; 3];
        for x in 0..W / 16 {
            b.word("1");
            b.word(if own { "1" } else { "00011" });
            for (block, plane) in [0, 0, 0, 0, 1, 2].into_iter().enumerate() {
                let want = if plane == 0 { shown(frame, top, x) } else { 128 };
                b.mean(want - before[plane], block < 4);
                before[plane] = want
            }
        }
    }
    b.0
}
fn crc(d: &[u8]) -> u32 {
    d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ (*b as u32) << 24, |c, _| if c >> 31 == 1 { c << 1 ^ 0x04c1_1db7 } else { c << 1 }))
}
/// A transport stream of packets of pictures, each with its time in ticks of 90 kHz.
fn stream(p: &Path, packets: &[(Vec<u8>, i64)]) {
    timed(p, &packets.iter().map(|x| (x.0.clone(), Some(x.1))).collect::<Vec<_>>())
}
fn timed(p: &Path, packets: &[(Vec<u8>, Option<i64>)]) {
    let (mut out, mut counts) = (vec![], [0u8; 0x200]);
    let mut lay = |pid: u16, data: &[u8], clock: Option<i64>| {
        let (mut at, mut first) = (0, true);
        while at < data.len() {
            let mut extra = match clock.filter(|_| first) {
                Some(c) => [&[0x10][..], &(((c as u64) << 15 | 0x7e00) << 16).to_be_bytes()[..6]].concat(),
                None => vec![],
            };
            let mut room = 184 - if extra.is_empty() { 0 } else { extra.len() + 1 };
            let left = data.len() - at;
            let mut lone = false;
            if left < room {
                // (filled up: one byte that says how many, one of flags, the rest)
                let more = room - left;
                if extra.is_empty() {
                    lone = more == 1;
                    if more > 1 {
                        extra.push(0);
                        extra.extend(vec![0xff; more - 2])
                    }
                } else {
                    extra.extend(vec![0xff; more])
                }
                room = left
            }
            let has = lone || !extra.is_empty();
            let n = counts[pid as usize];
            counts[pid as usize] = (n + 1) & 15;
            out.extend([0x47, (first as u8) << 6 | (pid >> 8) as u8, pid as u8, if has { 0x30 } else { 0x10 } | n]);
            if has {
                out.push(extra.len() as u8);
                out.extend(&extra)
            }
            out.extend(&data[at..at + room]);
            assert_eq!(out.len() % 188, 0);
            at += room;
            first = false
        }
    };
    let table = |body: &[u8]| {
        let mut t = body.to_vec();
        t.extend(crc(body).to_be_bytes());
        let mut s = vec![0];
        s.extend(t);
        s.resize(184, 0xff);
        s
    };
    lay(0, &table(&[0, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xe1, 0x00]), None);
    lay(0x100, &table(&[2, 0xb0, 18, 0, 1, 0xc1, 0, 0, 0xe1, 0x01, 0xf0, 0, 2, 0xe1, 0x01, 0xf0, 0]), None);
    for (d, t) in packets {
        let Some(t) = t.map(|t| t as u64 + 90_000) else {
            lay(0x101, &[&[0, 0, 1, 0xe0, 0, 0, 0x80, 0, 0][..], d].concat(), None);
            continue;
        };
        let stamp = [0x21 | (t >> 29 & 14) as u8, (t >> 22) as u8, (t >> 14) as u8 | 1, (t >> 7) as u8, (t << 1) as u8 | 1];
        lay(0x101, &[&[0, 0, 1, 0xe0, 0, 0, 0x80, 0x80, 5][..], &stamp, d].concat(), Some(t as i64 - 9000))
    }
    std::fs::write(p, out).unwrap()
}
fn out(name: &str) -> PathBuf {
    home();
    let d = dir().join("out");
    std::fs::create_dir_all(&d).unwrap();
    d.join(format!("{}-bp7-{name}", std::process::id()))
}
/// Every frame has its two fields, its lines in their places.
fn looked_at(p: &Path, top_first: bool, what: &str) {
    let i = probe(p).unwrap();
    let v = &i.video[0];
    assert_eq!((v.codec.as_str(), v.width, v.height, v.frames, v.rate.fps()), ("mpeg2", W as u32 * 12 / 11, H as u32, N as i64, 25.0), "{what}: {v:?}");
    let s = open_video(p, 0, OpenOptions::default()).unwrap();
    for n in 0..N {
        let f = s.get(n as i64).unwrap_or_else(|e| panic!("{what}, frame {n}: {e}"));
        assert!(!f.concealed, "{what}, frame {n} is told damaged");
        let far = f.pb.map_read(0, |d, row| (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).map(|(x, y)| (d[y * row + x] as i32 - shown(n, y % 2 == 0, x / 16)).abs()).max().unwrap()).unwrap();
        assert!(far <= 1, "{what}, frame {n}: {far} off")
    }
    assert!(v.interlaced && v.top_field_first == top_first, "{what}: {v:?}")
}
#[test]
fn fields_of_mpeg2_are_frames() {
    for top_first in [true, false] {
        let order = [top_first, !top_first];
        let name = if top_first { "the upper first" } else { "the lower first" };
        let p = out("fields.ts");
        let each: Vec<(Vec<u8>, i64)> = (0..N).flat_map(|n| (0..2).map(move |k| (field(n, order[k], k == 1), (n as i64 * 2 + k as i64) * 1800))).collect();
        stream(&p, &each);
        if have_ffmpeg() {
            // (what is made is what FFmpeg reads so too)
            let o = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-pix_fmt", "gray", "-f", "rawvideo", "-vf", "extractplanes=y", "-"]);
            assert_eq!(o.len(), N * W * H, "{name}");
            let far = o.iter().enumerate().map(|(k, v)| (*v as i32 - shown(k / (W * H), (k / W) % H % 2 == 0, k % W / 16)).abs()).max().unwrap();
            assert!(far <= 1, "{name}: FFmpeg reads it {far} off")
        }
        looked_at(&p, top_first, &format!("{name}, a field in a packet"));
        let whole: Vec<(Vec<u8>, i64)> = each.chunks(2).map(|f| ([&f[0].0[..], &f[1].0].concat(), f[0].1)).collect();
        stream(&p, &whole);
        looked_at(&p, top_first, &format!("{name}, a frame in a packet"));
        let many: Vec<(Vec<u8>, i64)> = each.chunks(6).map(|f| (f.iter().flat_map(|f| f.0.clone()).collect(), f[0].1)).collect();
        stream(&p, &many);
        looked_at(&p, top_first, &format!("{name}, three frames in a packet"));
        // pieces of 150 bytes, of which those that begin a field have its time
        let pieces: Vec<(Vec<u8>, Option<i64>)> = each.iter().flat_map(|f| f.0.chunks(150).enumerate().map(|(k, d)| (d.to_vec(), Some(f.1).filter(|_| k == 0))).collect::<Vec<_>>()).collect();
        assert!(pieces.len() > 3 * each.len());
        timed(&p, &pieces);
        looked_at(&p, top_first, &format!("{name}, a field in several packets"));
        if have_ffmpeg() {
            stream(&p, &each);
            for ext in ["mkv", "mpg", "mov"] {
                let q = out(&format!("fields.{ext}"));
                run("ffmpeg", &["-v", "error", "-y", "-i", p.to_str().unwrap(), "-c", "copy", q.to_str().unwrap()]);
                looked_at(&q, top_first, &format!("{name}, {ext}"));
                std::fs::remove_file(&q).unwrap()
            }
        }
        std::fs::remove_file(&p).unwrap()
    }
}
/// A broadcast of fields (fate-suite.ffmpeg.org's mpeg2_field_encoding.ts, in `PN_REAL` or target/scratch/real/files of this tree): as many frames as FFmpeg shows, in their places.
#[test]
fn a_broadcast_of_fields() {
    let folder = std::env::var_os("PN_REAL").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/real/files"));
    let p = folder.join("mpeg2_mpeg2_field_encoding.ts");
    if !have_ffmpeg() || !p.is_file() {
        return pn_base::skips::missing("FFmpeg and its mpeg2_field_encoding.ts");
    }
    home();
    let v = probe(&p).unwrap().video.remove(0);
    let o = std::process::Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "quiet", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-f", "rawvideo", "-vf", "extractplanes=y", "-"]).output().unwrap().stdout;
    let theirs: Vec<&[u8]> = o.chunks_exact(720 * 576).collect();
    println!("{} frames of {}x{}, {} of FFmpeg's, {:?} {}", v.frames, v.width, v.height, theirs.len(), v.rate, v.top_field_first);
    assert!((v.frames - theirs.len() as i64).abs() <= 1 && v.rate.fps() == 25.0 && v.interlaced);
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    // (the last is cut)
    for (n, t) in theirs.iter().enumerate().take(theirs.len() - 2) {
        let f = s.get(n as i64).unwrap();
        let mean = f.pb.map_read(0, |d, row| (0..576).map(|y| d[y * row..][..720].iter().zip(&t[y * 720..]).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>()).sum::<u64>()).unwrap() as f64 / (720. * 576.);
        // (the first of each group as FFmpeg shows it; in those that are made of others the system's decoder draws some squares of one field wrong, more from one to the next)
        let most = if n.is_multiple_of(12) { 0.2 } else { 4.0 };
        assert!(mean < most && !f.concealed, "frame {n}: {mean:.2} apart on average, {}", f.concealed)
    }
}
