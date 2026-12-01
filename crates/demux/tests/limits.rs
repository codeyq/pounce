//! Files that are long, cut into parts for reading, unfinished or beside files of the same name.
mod common;
#[path = "common/bmff.rs"]
mod bmff;
use bmff::*;
use common::*;
use pn_demux::*;
use std::path::PathBuf;

fn write(name: &str, b: &[u8]) -> PathBuf {
    let d = common::dir().join("limits");
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(name);
    std::fs::write(&p, b).unwrap();
    p
}
// ------------------------------------------------------------------ Matroska
fn el(id: &[u8], d: &[u8]) -> Vec<u8> { cat(&[id, &(1u64 << 56 | d.len() as u64).to_be_bytes(), d]) }
/// One PCM track of 16 bits at 1 kHz with these clusters (elements after the time code).
fn mkv(name: &str, codec: &str, clusters: impl Iterator<Item = (u32, Vec<u8>)>) -> PathBuf {
    let sound = el(&[0xe1], &cat(&[&el(&[0xb5], &1000f64.to_be_bytes()), &el(&[0x9f], &[1]), &el(&[0x62, 0x64], &[16])]));
    let track = el(&[0xae], &cat(&[&el(&[0xd7], &[1]), &el(&[0x83], &[2]), &el(&[0x86], codec.as_bytes()), &sound]));
    let mut body = cat(&[&el(&[0x15, 0x49, 0xa9, 0x66], &el(&[0x2a, 0xd7, 0xb1], &1_000_000u32.to_be_bytes())), &el(&[0x16, 0x54, 0xae, 0x6b], &track)]);
    clusters.for_each(|(t, b)| body.extend(el(&[0x1f, 0x43, 0xb6, 0x75], &cat(&[&el(&[0xe7], &t.to_be_bytes()), &b]))));
    write(name, &cat(&[&el(&[0x1a, 0x45, 0xdf, 0xa3], &el(&[0x42, 0x82], b"matroska")), &el(&[0x18, 0x53, 0x80, 0x67], &body)]))
}
/// Every block of a long recording is there, however the work is divided.
#[test]
fn long_matroska() {
    const N: usize = 4_400_000;
    let block = |k: u16| cat(&[&[0xa3, 0x86, 0x81], &k.to_be_bytes(), &[0x80, 1, 0]]);
    let blocks: Vec<u8> = (0..1000).flat_map(block).collect();
    let p = mkv("long.mkv", "A_PCM/INT/LIT", (0..N as u32 / 1000).map(|c| (c * 1000, blocks.clone())));
    let c = open(&p).unwrap();
    let t = &c.tracks[0];
    assert_eq!((t.samples.len(), t.duration.secs(), c.meta.get("truncated")), (N, 4400.0, None));
    assert!(t.samples.windows(2).all(|w| w[1].pts == w[0].pts + w[0].dur as i64));
    std::fs::remove_file(p).unwrap();
}
/// Block headers with sizes of many laces are longer than a small window.
#[test]
fn laced_matroska() {
    // Xiph: 255 sizes of 2000 = 7 bytes of 255 and one of 215 each
    let sizes: Vec<u8> = (0..255).flat_map(|_| [255, 255, 255, 255, 255, 255, 255, 215]).collect();
    let data = cat(&[&[0x81, 0, 0, 0x80 | 2, 255], &sizes, &vec![0x55; 256 * 2000]]);
    // in a simple block, and in a group
    let p = mkv("laced.mkv", "A_AC3", [(0, el(&[0xa3], &data)), (1000, el(&[0xa0], &el(&[0xa1], &data)))].into_iter());
    let t = &open(&p).unwrap().tracks[0];
    assert!(t.samples.len() == 512 && t.samples.iter().all(|s| s.size == 2000), "{}", t.samples.len());
}
// ------------------------------------------------------------------ transport streams
struct Ts {
    out: Vec<u8>,
    cc: u8,
}
impl Ts {
    /// With the tables of one program: one stream of this type at PID 0x111.
    fn new(ty: u8) -> Ts {
        let mut t = Ts { out: vec![], cc: 0 };
        let pat = [0, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xe1, 0x00];
        let pmt = [2, 0xb0, 18, 0, 1, 0xc1, 0, 0, 0xe1, 0x11, 0xf0, 0, ty, 0xe1, 0x11, 0xf0, 0];
        for (pid, s) in [(0u16, &pat[..]), (0x100, &pmt[..])] {
            let mut d = cat(&[&[0], s, &[0; 4]]);
            d.resize(184, 0xff);
            t.out.extend(cat(&[&[0x47, 0x40 | (pid >> 8) as u8, pid as u8, 0x10], &d]));
        }
        t
    }
    fn pes(&mut self, pts: u64, es: &[u8], id: u8) {
        let stamp = [2 << 4 | (pts >> 29 & 14) as u8 | 1, (pts >> 22) as u8, (pts >> 14) as u8 & 254 | 1, (pts >> 7) as u8, (pts << 1) as u8 & 254 | 1];
        let d = cat(&[&[0, 0, 1, id, 0, 0, 0x80, 0x80, 5], &stamp, es]);
        for (i, p) in d.chunks(184).enumerate() {
            let start = if i == 0 { 0x41 } else { 1 };
            match 184 - p.len() {
                0 => self.out.extend([0x47, start, 0x11, 0x10 | self.cc]),
                n => {
                    self.out.extend([0x47, start, 0x11, 0x30 | self.cc, n as u8 - 1]);
                    self.out.extend((1..n).map(|k| if k == 1 { 0 } else { 0xff }));
                }
            }
            self.out.extend(p);
            self.cc = (self.cc + 1) & 15;
        }
    }
}
/// Pictures of two fields that fall on both sides of a seam of the scan, in GOPs that are longer than a part.
#[test]
fn field_pairs_at_seams() {
    let sps = {
        let mut w = W::default();
        w.u(8, 0x67).u(8, 77).u(8, 0).u(8, 40).ue(0).ue(4).ue(0).ue(4).ue(4).u(1, 0).ue(119).ue(33).u(1, 0).u(1, 0).u(1, 1).u(1, 0).u(1, 0);
        w.nal()
    };
    let pps = {
        let mut w = W::default();
        w.u(8, 0x68).ue(0).ue(0).u(1, 0).u(1, 0).ue(0).ue(0).ue(0).u(1, 0).u(2, 0).ue(0).ue(0).ue(0).u(1, 0).u(1, 0).u(1, 0);
        w.nal()
    };
    // key frames, where non-reference pairs share the frame number of what follows, and packets per field
    for (name, gop, refs, size) in [("paff.ts", 10u32, true, 18_000usize), ("paff_long.ts", 400, true, 18_000), ("paff_b.ts", 10, false, 18_000), ("paff_odd.ts", 10, true, 17_777)] {
        let mut t = Ts::new(0x1b);
        for i in 0..1002u32 {
            let (frame, bottom) = (i / 2, i % 2);
            let key = frame % gop == 0;
            let num = if refs { frame % gop } else { (frame % gop).div_ceil(3) };
            let mut w = W::default();
            w.u(8, if key && bottom == 0 { 0x65 } else { 0x41 }).ue(0).ue(if key { 7 } else { 5 }).ue(0).u(8, num as u64 & 255).u(1, 1).u(1, bottom as u64);
            let slice = w.nal();
            let sets = if key && bottom == 0 { cat(&[&[0, 0, 0, 1], &sps, &[0, 0, 0, 1], &pps]) } else { vec![] };
            let mut au = cat(&[&[0, 0, 0, 1, 9, 0xf0], &sets, &[0, 0, 0, 1], &slice]);
            au.resize(size, 0x55);
            t.pes(90_000 + i as u64 * 1800, &au, 0xe0);
        }
        assert!(t.out.len() > 80_000 * 188, "one part only");
        let c = open(&write(name, &t.out)).unwrap();
        let v = c.nth(Kind::Video, 0).unwrap();
        let odd = v.samples.iter().filter(|s| s.size as usize != 2 * size).count();
        assert_eq!((v.samples.len(), odd), (501, 0), "{name}");
        assert!(v.samples.windows(2).all(|w| w[1].pts - w[0].pts == 3600), "{name}");
        std::fs::remove_file(dir().join("limits").join(name)).unwrap();
    }
}
/// Sound whose frames do not begin where packets do.
#[test]
fn audio_frames_at_seams() {
    let frame = |i: u32| {
        let n = 371 + (i * 7919 % 97) as usize;
        // one thing in every frame that looks like the header of a short one
        let mut f: Vec<u8> = (0..n).map(|k| ((i as usize * 31 + k * 7) % 251) as u8).collect();
        f[100 + (i as usize * 13) % 250..][..7].copy_from_slice(&[0xff, 0xf1, 0x50, 0x80, 0x10, 0x1f, 0xfc]);
        f[..7].copy_from_slice(&[0xff, 0xf1, 0x50, 0x80 | (n >> 11) as u8, (n >> 3) as u8, (n << 5) as u8 | 0x1f, 0xfc]);
        f
    };
    const N: u32 = 48_000;
    let mut es = vec![];
    let mut want: Vec<u32> = vec![];
    for i in 0..N {
        let f = frame(i);
        want.push(f.len() as u32 - 7);
        es.extend(f);
    }
    let mut t = Ts::new(0x0f);
    for (k, p) in es.chunks(1017).enumerate() {
        t.pes(90_000 + k as u64 * 4000, p, 0xc0);
    }
    assert!(t.out.len() > 2 * 80_000 * 188 / 2);
    let p = write("adts.ts", &t.out);
    let c = open(&p).unwrap();
    let a = c.nth(Kind::Audio, 0).unwrap();
    let got: Vec<u32> = a.samples.iter().map(|s| s.size).collect();
    let at = got.iter().zip(&want).position(|(a, b)| a != b);
    assert!(got == want, "{} of {} frames, differs at {at:?}", got.len(), want.len());
    for i in [0, N / 4, N / 2, N - 1] {
        assert_eq!(c.read_sample(a, &a.samples[i as usize]).unwrap(), frame(i)[7..]);
    }
    std::fs::remove_file(p).unwrap();
}
/// Teletext and other private data beside the sound is no stream, and costs none of it.
#[test]
fn teletext_is_ignored() {
    let frame = |i: u32| {
        let n = 371 + (i * 7919 % 97) as usize;
        let mut f: Vec<u8> = (0..n).map(|k| ((i as usize * 31 + k * 7) % 251) as u8).collect();
        f[..7].copy_from_slice(&[0xff, 0xf1, 0x4c, 0x80 | (n >> 11) as u8, (n >> 3) as u8, (n << 5) as u8 | 0x1f, 0xfc]);
        f
    };
    let sound = |t: &mut Ts| (0..400u32).for_each(|i| t.pes(90_000 + i as u64 * 1920, &frame(i), 0xc0));
    let mut plain = Ts::new(0x0f);
    sound(&mut plain);
    let want = open(&write("plain.ts", &plain.out)).unwrap();
    // a program of sound (0x111) and teletext (0x120, descriptor 56h), DVB subtitles (0x121, 59h), and data of nobody
    let mut t = Ts::new(0x0f);
    let mut pmt = vec![2, 0xb0, 0, 0, 1, 0xc1, 0, 0, 0xe1, 0x11, 0xf0, 0, 0x0f, 0xe1, 0x11, 0xf0, 0];
    for (pid, d) in [(0x120u16, &[0x56u8, 5, b'd', b'e', b'u', 9, 0][..]), (0x121, &[0x59, 8, b'd', b'e', b'u', 0x10, 0, 1, 0, 1]), (0x122, &[])] {
        pmt.extend([6, 0xe0 | (pid >> 8) as u8, pid as u8, 0xf0, d.len() as u8]);
        pmt.extend(d);
    }
    pmt[2] = (pmt.len() - 3 + 4) as u8;
    let mut d = cat(&[&[0], &pmt, &[0; 4]]);
    d.resize(184, 0xff);
    t.out[192..376].copy_from_slice(&d);
    // a packet of theirs after each packet of sound, with words in it that look like sound
    let one = Ts::new(0x0f);
    let mut body = t.out.clone();
    for p in plain.out[one.out.len()..].chunks(188) {
        body.extend(p);
        for pid in [0x120u16, 0x121, 0x122] {
            let mut x = vec![0x47, 0x40 | (pid >> 8) as u8, pid as u8, 0x10, 0, 0, 1, 0xbd, 0, 178, 0x84, 0x80, 0x24];
            x.extend([0x21, 0, 1, 0, 1]);
            x.extend(std::iter::repeat_n(0xff, 31));
            x.extend([0x10, 2, 44, 0xff, 0xf1, 0x50, 0x80, 0x10, 0x1f, 0xfc]);
            x.resize(188, 0x2c);
            body.extend(x);
        }
    }
    let c = open(&write("teletext.ts", &body)).unwrap();
    let kinds: Vec<Kind> = c.tracks.iter().map(|t| t.kind).collect();
    assert_eq!(kinds, [Kind::Audio]);
    let (a, w) = (c.nth(Kind::Audio, 0).unwrap(), want.nth(Kind::Audio, 0).unwrap());
    assert_eq!((a.samples.len(), a.duration, a.codec.as_str()), (400, w.duration, "aac"));
    for i in [0usize, 1, 199, 399] {
        assert_eq!(c.read_sample(a, &a.samples[i]).unwrap(), frame(i as u32)[7..], "{i}");
        assert_eq!((a.samples[i].pts, a.samples[i].dur), (w.samples[i].pts, w.samples[i].dur));
    }
    let i = probe(&write("teletext.ts", &body)).unwrap();
    assert_eq!((i.video.len(), i.audio.len()), (0, 1));
}
// ------------------------------------------------------------------ sound files
/// Without a header that tells the length it is counted: constant and variable bit rate, tags and damage around it.
#[test]
fn mp3_without_a_header() {
    if !have_ffmpeg() {
        return;
    }
    for (name, rate, q) in [("plain_cbr.mp3", 44100, "-b:a 128k"), ("plain_vbr.mp3", 48000, "-q:a 4"), ("plain_low.mp3", 22050, "-b:a 32k")] {
        let args = format!("-f lavfi -i aevalsrc=exprs=0.1*sin(2000*t*(1+t)):s={rate}:d=10.9 -ac 1 -c:a libmp3lame {q} -write_xing 0 -id3v2_version 0");
        let p = make(name, &args).unwrap();
        let n = packets(&ffprobe(&p).unwrap(), 0).len() as i64;
        let per = if rate < 32000 { 576 } else { 1152 };
        let b = std::fs::read(&p).unwrap();
        let mut tag = b"TAGtitle".to_vec();
        tag.resize(128, 0);
        let ape = cat(&[b"APETAGEX", &[0xd0, 7, 0, 0], &[200, 0, 0, 0], &[0; 12], &[7; 200]]);
        let cut = b.len() - 10;
        // ID3 in the middle: two files put together
        let id3 = cat(&[b"ID3\x04\0\0", &[0, 0, 8, 0], &[0xff; 1024]]);
        for (what, d, n) in [("", b.clone(), n), ("id3v1", cat(&[&b, &tag]), n), ("ape", cat(&[&b, &ape, &tag]), n), ("cut", b[..cut].to_vec(), n - 1), ("twice", cat(&[&b, &id3, &b]), 2 * n)] {
            let c = open(&write(&format!("{what}{name}"), &d)).unwrap();
            assert_eq!(c.duration, pn_base::Time::from_scale(n * per, rate), "{name} {what}");
        }
    }
}
/// FLAC that was written to a pipe does not know its length.
#[test]
fn flac_without_a_length() {
    if !have_ffmpeg() {
        return;
    }
    for (name, args) in [("len.flac", "-ar 44100"), ("len96.flac", "-ar 96000 -sample_fmt s32"), ("len_odd.flac", "-ar 44100 -frame_size 1000")] {
        let p = make(name, &format!("-f lavfi -i aevalsrc=exprs=0.1*sin(2000*t)|0.2*sin(900*t):d=7.3 {args}")).unwrap();
        let full = open(&p).unwrap().duration;
        let mut b = std::fs::read(&p).unwrap();
        b[21] &= 0xf0;
        b[22..26].fill(0);
        assert!(full.secs() > 7.0);
        assert_eq!(open(&write(name, &b)).unwrap().duration, full, "{name}");
    }
}
// ------------------------------------------------------------------ MXF
/// Clip-wrapped sound in two partitions.
#[test]
fn mxf_sound_in_parts() {
    if !have_ffmpeg() {
        return;
    }
    let p = make("clip.mxf", "-f lavfi -i aevalsrc=exprs=0.1*sin(2000*t):s=48000:d=4 -c:a pcm_s16le -ac 1 -f mxf_opatom").unwrap();
    let b = std::fs::read(&p).unwrap();
    let whole = open(&p).unwrap();
    let key = [6, 14, 0x2b, 0x34, 1, 2, 1, 1, 0x0d, 1, 3, 1];
    let at = b.windows(12).position(|w| w == key).unwrap();
    let pack = b.windows(14).enumerate().filter(|(i, w)| *i < at && w[..7] == [6, 14, 0x2b, 0x34, 2, 5, 1] && w[8..13] == [0x0d, 1, 2, 1, 1] && w[13] == 3).map(|x| x.0).last().unwrap();
    let ber = |n: usize| cat(&[&[0x87], &(n as u64).to_be_bytes()[1..]]);
    let head = if b[at + 16] & 0x80 == 0 { 17 } else { 17 + (b[at + 16] & 0x7f) as usize };
    let n = b[at + 17..at + head].iter().fold(0usize, |a, x| a << 8 | *x as usize);
    let data = &b[at + head..at + head + n];
    let k = n / 3 / 2 * 2;
    // the pack of the second partition says where its sound belongs
    let plen = if b[pack + 16] & 0x80 == 0 { 17 + b[pack + 16] as usize } else { let m = (b[pack + 16] & 0x7f) as usize; 17 + m + b[pack + 17..pack + 17 + m].iter().fold(0usize, |a, x| a << 8 | *x as usize) };
    let value = plen - { let m = b[pack + 16]; if m & 0x80 == 0 { m as usize } else { b[pack + 17..pack + 17 + (m & 0x7f) as usize].iter().fold(0usize, |a, x| a << 8 | *x as usize) } };
    let mut second = b[pack..pack + plen].to_vec();
    let first_len = at + 16 + 8 + k;
    second[value + 8..value + 16].copy_from_slice(&(first_len as u64).to_be_bytes());
    second[value + 52..value + 60].copy_from_slice(&(k as u64).to_be_bytes());
    // the footer has the index; the list of partitions is wrong now
    let footer = &b[at + head + n..b.len() - u32::from_be_bytes(*b.last_chunk().unwrap()) as usize];
    let file = cat(&[&b[..at + 16], &ber(k), &data[..k], &second, &b[at..at + 16], &ber(n - k), &data[k..], footer]);
    let c = open(&write("parts.mxf", &file)).unwrap();
    let (a, w) = (c.nth(Kind::Audio, 0).unwrap(), whole.nth(Kind::Audio, 0).unwrap());
    let sound = |c: &Container, t: &Track| t.samples.iter().flat_map(|s| c.read_sample(t, s).unwrap()).collect::<Vec<u8>>();
    assert_eq!(sound(&whole, w).len(), n);
    assert!(sound(&c, a) == data, "{} of {n} bytes", sound(&c, a).len());
    assert_eq!(a.duration, w.duration);
    assert!(a.samples.windows(2).all(|w| w[1].pts == w[0].pts + w[0].dur as i64));
}
// ------------------------------------------------------------------ files of the same name
/// Only the subtitles and documents that cameras write say something about the camera.
#[test]
fn neighbours_of_a_movie() {
    let movie = file(b"qt  ", &[], &moov(24, 100, &[video(visual(b"apch", 1920, 1080, &[]), 24, 1, 12, 64, 1920, 1080)], &[]), &[]);
    let with = |name: &str, side: &str, text: &str| {
        let d = common::dir().join("limits").join(format!("{name}-{}", side.trim_start_matches('.')));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("film.mov"), &movie).unwrap();
        std::fs::write(d.join(format!("film{side}")), text).unwrap();
        probe(&d.join("film.mov")).unwrap()
    };
    let make = |i: &pn_model::MediaInfo| i.meta.get("camera.make").cloned().unwrap_or_default();
    let cue = |t: &str| format!("1\n00:00:01,000 --> 00:00:02,000\n{t}\n\n2\n00:00:03,000 --> 00:00:04,000\nGood morning\n");
    for (name, t) in [("sdh", "[door opens]"), ("music", "[music: loud]\nLet's go: now"), ("note", "[iso: 100]"), ("time", "[Scene 4: 12:30]")] {
        let i = with(name, ".srt", &cue(t));
        assert!(make(&i).is_empty() && !i.color_reason.contains("DJI"), "{name}: {} {}", make(&i), i.color_reason);
    }
    for (name, t) in [("mini", "<font size=\"28\">SrtCnt : 1, DiffTime : 16ms\n2023-10-01 10:00:00.000\n[iso : 100] [shutter : 1/1250.0] [fnum : 170] [color_md : default] [rel_alt: 1.000 abs_alt: 100.0]</font>"), ("old", "[iso: 100] [shutter: 1/1250.0] [fnum: 2.8] [latitude: 22.5] [longitude: 114.0]")] {
        assert_eq!(make(&with(name, ".SRT", &cue(t))), "DJI", "{name}");
    }
    let i = with("edit", ".xml", "<?xml version=\"1.0\"?><xmeml version=\"5\"><sequence><name>film</name><Manufacturer>Nobody</Manufacturer></sequence></xmeml>");
    assert!(make(&i).is_empty() && !i.meta.contains_key("x.sony.sidecar"), "{:?}", i.meta);
    let i = with("notes", ".xml", "<notes><LensName>none</LensName></notes>");
    assert!(!i.meta.contains_key("lens"), "{:?}", i.meta);
    let i = with("p2", ".xml", "<P2Main><ClipContent><Manufacturer>Panasonic</Manufacturer><ModelName>AG-CX350</ModelName></ClipContent></P2Main>");
    assert_eq!(make(&i), "Panasonic");
}
