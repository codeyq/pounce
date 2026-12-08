//! b-mend64, fmt-mpeg2-dv: field pictures of MPEG-2 that are predicted from two fields at once ("dual prime"), which the system's decoder draws black in lower fields. The pictures
//! are made by hand (Rec. ITU-T H.262): columns of one brightness each, the same in both fields, so that one of the two fields is as good as both.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

const W: usize = 352;
const H: usize = 288;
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
        s.bytes().filter(|b| *b != b' ').for_each(|b| self.put(1, (b == b'1') as u32))
    }
    fn start(&mut self, code: u8) {
        self.1 = 0;
        self.0.extend([0, 0, 1, code])
    }
    fn mean(&mut self, step: i32, luma: bool) {
        const L: [&str; 9] = ["100", "00", "01", "101", "110", "1110", "11110", "111110", "1111110"];
        const C: [&str; 9] = ["00", "01", "10", "110", "1110", "11110", "111110", "1111110", "11111110"];
        let n = 32 - step.unsigned_abs().leading_zeros();
        self.word(if luma { L } else { C }[n as usize]);
        self.put(n, if step < 0 { step + (1 << n) - 1 } else { step } as u32);
        self.word("10")
    }
}
/// How the squares of a predicted field are made: of two fields, or of the one of their own parity.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Two,
    One,
}
/// One field. Every sixth frame stands by itself; of the others every square has a vector, some a difference, some a step of the quantiser.
fn field(b: &mut Bits, frame: usize, top: bool, second: bool, of: Of, vlc: bool) {
    let own = frame.is_multiple_of(6);
    if own && !second {
        b.start(0xb3);
        [(12, W as u32), (12, H as u32), (4, 2), (4, 3), (18, 10_000), (1, 1), (10, 100), (3, 0)].iter().for_each(|x| b.put(x.0, x.1));
        b.start(0xb5);
        [(4, 1), (8, 0x48), (1, 0), (2, 1), (4, 0), (12, 0), (1, 1), (8, 0), (1, 0), (7, 0)].iter().for_each(|x| b.put(x.0, x.1));
        b.start(0xb8);
        [(12, 0), (1, 1), (12, frame as u32), (1, 1), (1, 0)].iter().for_each(|x| b.put(x.0, x.1));
    }
    let intra = own;
    b.start(0);
    [(10, frame as u32 % 6), (3, if intra { 1 } else { 2 }), (16, 0xffff)].iter().for_each(|x| b.put(x.0, x.1));
    if !intra {
        b.put(4, 7)
    }
    b.put(1, 0);
    b.start(0xb5);
    b.put(4, 8);
    [if intra { 15 } else { 2 }, if intra { 15 } else { 1 }, 15, 15].iter().for_each(|f| b.put(4, *f));
    b.put(2, 0);
    b.put(2, if top { 1 } else { 2 });
    // (top_field_first, frame_pred_frame_dct, concealment, q_scale_type; intra_vlc_format; the rest)
    b.put(4, 0);
    b.put(1, vlc as u32);
    b.put(5, 0);
    for row in 0..H / 32 {
        b.start(row as u8 + 1);
        b.put(6, 8 << 1);
        let mut before = [128; 3];
        let mut was = 0;
        for x in 0..W / 16 {
            b.word("1");
            if intra {
                b.word("1");
                for (block, plane) in [0, 0, 0, 0, 1, 2].into_iter().enumerate() {
                    let want = if plane == 0 { 60 + 6 * x as i32 } else { 128 };
                    if vlc {
                        // (Table B.15: the end of a block is 0110)
                        let step = want - before[plane];
                        b.mean(step, block < 4);
                        let (n, d) = (b.0.len(), b.1);
                        // (what `mean` ends with is the end of Table B.14: written over)
                        take_back(b, 2, n, d);
                        b.word("0110")
                    } else {
                        b.mean(want - before[plane], block < 4)
                    }
                    before[plane] = want
                }
                continue;
            }
            let (coded, quant) = (x % 3 == 0, x % 6 == 0);
            b.word(match (coded, quant) {
                (true, true) => "00010",
                (true, false) => "1",
                _ => "001",
            });
            b.word(if of == Of::Two { "11" } else { "01" });
            if quant {
                b.put(5, 8)
            }
            if of == Of::One {
                b.put(1, !top as u32)
            }
            // across: here and there two half samples to the right and back again (f_code 2: one bit more behind a code); down: none
            let to = if x % 5 == 2 { 2 } else { 0 };
            b.word(match to - was {
                0 => "1",
                2 => "010 1",
                _ => "011 1",
            });
            was = to;
            if of == Of::Two {
                b.word(if x % 4 == 1 && x + 1 < W / 16 { "10" } else { "0" })
            }
            b.word("1");
            // (the other field lies half a line lower or higher: neither may look beyond the picture)
            if of == Of::Two {
                b.word(if top { "10" } else { "11" })
            }
            if coded {
                // (all four of luma: one step up or down, and the end)
                b.word("111");
                (0..4).for_each(|_| b.word(if frame % 2 == 0 { "10 10" } else { "11 10" }))
            }
        }
    }
}
/// The last `k` bits are none.
fn take_back(b: &mut Bits, k: u32, n: usize, d: u32) {
    let bits = (if d == 0 { n as u32 * 8 } else { (n as u32 - 1) * 8 + d }) - k;
    b.0.truncate(bits.div_ceil(8) as usize);
    b.1 = bits % 8;
    if b.1 != 0 && let Some(l) = b.0.last_mut() {
        *l &= !(0xff >> b.1)
    }
}
fn dir() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_mend64_fields");
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn film(name: &str, top_first: bool, of: Of, vlc: bool) -> PathBuf {
    let mut b = Bits::default();
    for n in 0..12 {
        field(&mut b, n, top_first, false, of, vlc);
        field(&mut b, n, !top_first, true, of, vlc);
    }
    b.start(0xb7);
    let (raw, ts) = (dir().join(format!("{name}.m2v")), dir().join(format!("{name}.ts")));
    std::fs::write(&raw, &b.0).unwrap();
    let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-nostdin", "-y", "-fflags", "+genpts", "-r", "25", "-f", "mpegvideo", "-i"]).arg(&raw).args(["-c", "copy"]).arg(&ts).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    ts
}
fn theirs(p: &Path, n: usize) -> Vec<Vec<u8>> {
    let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-nostdin", "-i"]).arg(p).args(["-map", "0:v:0", "-f", "rawvideo", "-vf", "extractplanes=y", "-"]).output().unwrap();
    assert!(o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
    o.stdout.chunks_exact(n).map(<[u8]>::to_vec).collect()
}
#[test]
fn squares_of_two_fields_are_no_black_ones() {
    if !have_ffmpeg() {
        return pn_base::skips::missing("FFmpeg");
    }
    home();
    for (name, top_first, of, vlc) in [("lower", false, Of::Two, false), ("upper", true, Of::Two, false), ("vlc", false, Of::Two, true), ("one", false, Of::One, false)] {
        let p = film(name, top_first, of, vlc);
        let t = theirs(&p, W * H);
        let i = probe(&p).unwrap();
        assert_eq!(not_exact(&i).is_some(), of == Of::Two, "{name}: {:?}", i.meta);
        assert!(t.len() >= 11 && i.video[0].interlaced, "{name}: {} frames", t.len());
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        for (n, t) in t.iter().enumerate().take(11) {
            let f = s.get(n as i64).unwrap();
            let far = f.pb.map_read(0, |d, row| (0..H).flat_map(|y| (0..W).map(move |x| d[y * row + x].abs_diff(t[y * W + x]))).max().unwrap()).unwrap();
            // (at the edges of columns the two fields differ where the vector of the second goes half a sample further)
            assert!(far <= if of == Of::Two { 9 } else { 1 }, "{name}, frame {n}: {far} codes off");
        }
    }
}
/// fate-suite.ffmpeg.org's recording (`PN_REAL`, or target/scratch/real/files): it was up to 200 squares of 1620 that were up to 112 codes off.
#[test]
fn a_broadcast_is_nearly_what_it_was() {
    let folder = std::env::var_os("PN_REAL").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/real/files"));
    let p = folder.join("mpeg2_mpeg2_field_encoding.ts");
    if !have_ffmpeg() || !p.is_file() {
        return pn_base::skips::missing("FFmpeg and its mpeg2_field_encoding.ts");
    }
    home();
    let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "quiet", "-i"]).arg(&p).args(["-map", "0:v:0", "-f", "rawvideo", "-vf", "extractplanes=y", "-"]).output().unwrap().stdout;
    let t: Vec<&[u8]> = o.chunks_exact(720 * 576).collect();
    assert!(not_exact(&probe(&p).unwrap()).is_some(), "it is said");
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    for (n, t) in t.iter().enumerate().take(t.len() - 2) {
        let f = s.get(n as i64).unwrap();
        let own: Vec<u8> = f.pb.map_read(0, |d, row| (0..576).flat_map(|y| d[y * row..][..720].to_vec()).collect()).unwrap();
        let square = |k: usize| (0..256).map(|i| (k / 45 * 16 + i / 16) * 720 + k % 45 * 16 + i % 16).map(|i| own[i].abs_diff(t[i]) as f64).sum::<f64>() / 256.0;
        let l: Vec<f64> = (0..1620).map(square).collect();
        let (bad, far, mean) = (l.iter().filter(|m| **m > 8.0).count(), l.iter().copied().fold(0.0, f64::max), l.iter().sum::<f64>() / 1620.0);
        assert!(bad <= 2 && far < 20.0 && mean < 0.5, "frame {n}: {bad} squares more than 8 codes off, the farthest {far:.1}; {mean:.3} on average");
    }
}
