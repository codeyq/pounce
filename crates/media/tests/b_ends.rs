//! Sound ends where it ends (fmt-audio-basic): whatever a stream or its container says about what fills up the last packet is read, and what is heard
//! begins and ends with the sound that was encoded. Every fixture is made here, with software encoders.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};

const RATE: usize = 48_000;
/// Not a whole number of packets of any codec.
const N: usize = 4 * RATE + 777;
/// Noise and clicks: every sample is recognizable.
fn sound() -> Vec<f32> {
    let mut x = 7u32;
    (0..N)
        .flat_map(|t| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let n = (x >> 16) as f32 / 65_536.0 - 0.5;
            let s = (t as f32 * 0.031 + (t as f32 * 0.0009).sin() * 14.0).sin() * 0.25 + n * 0.08;
            let v = if t % 9_000 == 1500 { 0.8 } else { s };
            [v, v * 0.5]
        })
        .collect()
}
fn source() -> Option<PathBuf> {
    make("b_ends.f32", |o| std::fs::write(o, bytemuck::cast_slice(&sound())).unwrap())
}
fn encode(name: &str, args: &[&str]) -> Option<PathBuf> {
    let src = source()?;
    make(name, |o| {
        let mut a = vec!["-v", "error", "-y", "-threads", "4", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i", src.to_str().unwrap()];
        a.extend(args);
        a.push(o);
        drop(run("ffmpeg", &a));
    })
}
fn heard(p: &Path) -> Vec<f32> {
    let a = open_audio(p, 0, RATE as u32).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    a.wait_ready(a.frames()).unwrap();
    let mut v = vec![0f32; a.frames() as usize * a.channels() as usize];
    a.read(0, &mut v);
    v
}
/// The sound is all there and nothing else, and it begins where it began.
fn exact(p: &Path, frames: usize, what: &str) {
    lies(p, frames, what, 0)
}
/// `late`: how far its encoder moves it, as the system's own decoder says too.
fn lies(p: &Path, frames: usize, what: &str, late: i64) {
    let got = heard(p);
    assert_eq!(got.len() / 2, frames, "{what}: frames");
    assert!((probe(p).unwrap().audio[0].duration.secs() - frames as f64 / RATE as f64).abs() < 1e-6, "{what}: its length");
    let want = sound();
    let cost = |d: i64| (30_000..42_000i64).map(|i| (got[(i + d) as usize * 2] - want[i as usize * 2]).powi(2) as f64).sum::<f64>();
    let best = (-3000..=3000i64).min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap();
    assert_eq!(best, late, "{what}: it is late by that many");
    let loud: f64 = (30_000..42_000).map(|i: usize| want[i * 2].powi(2) as f64).sum();
    assert!(cost(best) < loud * 0.12, "{what}: {} of {loud}", cost(best));
}
fn find(b: &[u8], what: &[u8]) -> usize {
    b.windows(what.len()).position(|w| w == what).unwrap_or_else(|| panic!("no {}", String::from_utf8_lossy(what)))
}
fn bx(t: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], t, body].concat()
}
/// Puts boxes at the end of the movie box, which is the last one of the file.
fn into_moov(b: &[u8], new: &[u8]) -> Vec<u8> {
    let at = find(b, b"moov") - 4;
    let n = u32::from_be_bytes(b[at..at + 4].try_into().unwrap());
    assert_eq!(at + n as usize, b.len(), "the movie box is the last one");
    [&b[..at], &(n + new.len() as u32).to_be_bytes(), &b[at + 4..], new].concat()
}
#[test]
fn every_stream_ends_where_it_says() {
    home();
    let out = dir().join("out").join(format!("{}-ends", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    // edit lists, LAME tags, CodecDelay with DiscardPadding, the packets of lossless sound themselves
    for (name, args) in [
        ("b_ends.m4a", &["-c:a", "aac", "-b:a", "320k"][..]),
        ("b_ends.mov", &["-c:a", "aac", "-b:a", "320k"]),
        ("b_ends_cbr.mp3", &["-c:a", "libmp3lame", "-b:a", "320k"]),
        ("b_ends_vbr.mp3", &["-c:a", "libmp3lame", "-q:a", "0"]),
        ("b_ends.mka", &["-c:a", "libopus", "-b:a", "320k"]),
        ("b_ends.webm", &["-c:a", "libopus", "-b:a", "320k"]),
        ("b_ends_o.mp4", &["-c:a", "libopus", "-b:a", "320k"]),
        ("b_ends_alac.m4a", &["-c:a", "alac", "-sample_fmt", "s16p"]),
        ("b_ends_alac.mov", &["-c:a", "alac", "-sample_fmt", "s32p"]),
        ("b_ends_alac.mkv", &["-c:a", "alac", "-sample_fmt", "s16p"]),
        ("b_ends_alac.caf", &["-c:a", "alac", "-sample_fmt", "s16p"]),
        ("b_ends_flac.mkv", &["-c:a", "flac", "-sample_fmt", "s16"]),
        ("b_ends_flac.mp4", &["-c:a", "flac", "-sample_fmt", "s16"]),
        ("b_ends.flac", &["-c:a", "flac", "-sample_fmt", "s16"]),
    ] {
        let Some(p) = encode(name, args) else { return };
        exact(&p, N, name);
    }
    // of macOS: tables of CAF, iTunSMPB
    let wav = encode("b_ends.wav", &["-c:a", "pcm_s16le"]).unwrap();
    for (name, args) in [
        ("b_ends_ap.caf", &["-f", "caff", "-d", "aac", "-b", "320000"][..]),
        ("b_ends_ap.m4a", &["-f", "m4af", "-d", "aac", "-b", "320000"]),
        ("b_ends_ap_alac.caf", &["-f", "caff", "-d", "alac"]),
        ("b_ends_ap_alac.m4a", &["-f", "m4af", "-d", "alac"]),
    ] {
        let p = make(name, |o| drop(run("afconvert", &[args, &[wav.to_str().unwrap(), o]].concat()))).unwrap();
        exact(&p, N, name);
    }
    let p = make("b_ends_ap_o.caf", |o| drop(run("afconvert", &["-f", "caff", "-d", "opus", "-b", "256000", wav.to_str().unwrap(), o]))).unwrap();
    lies(&p, N, "b_ends_ap_o.caf", -11);
    // AAC in MP4 without an edit list, with what iTunes writes in its place
    let b = std::fs::read(encode("b_ends.m4a", &[]).unwrap()).unwrap();
    let mut x = b.clone();
    let e = find(&x, b"edts");
    x[e..e + 4].copy_from_slice(b"free");
    let f = out.join("bare.m4a");
    std::fs::write(&f, &x).unwrap();
    let whole = heard(&f).len() / 2;
    assert!(whole > N + 1000, "without a word about it all of its packets are heard: {whole}");
    let smpb = format!(" 00000000 {:08X} {:08X} {:016X} 00000000 00000000 00000000 00000000 00000000 00000000 00000000 00000000", 1024, whole - 1024 - N, N);
    let data = |kind: u32, t: &[u8]| bx(b"data", &[&kind.to_be_bytes()[..], &[0; 4], t].concat());
    let item = bx(b"----", &[bx(b"mean", &[&[0; 4][..], b"com.apple.iTunes"].concat()), bx(b"name", &[&[0; 4][..], b"iTunSMPB"].concat()), data(1, smpb.as_bytes())].concat());
    let hdlr = bx(b"hdlr", &[&[0u8; 8][..], b"mdir", b"appl", &[0; 9]].concat());
    // (what ffmpeg wrote there goes)
    let mut y = x.clone();
    if let Some(u) = y.windows(4).position(|w| w == b"udta") {
        y[u..u + 4].copy_from_slice(b"free");
    }
    let y = into_moov(&y, &bx(b"udta", &bx(b"meta", &[&[0u8; 4][..], &hdlr, &bx(b"ilst", &item)].concat())));
    let f = out.join("itunes.m4a");
    std::fs::write(&f, &y).unwrap();
    exact(&f, N, "iTunSMPB without an edit list");
    // lossless sound whose table says whole packets: the last packet says how much of it there is
    for name in ["b_ends_alac.m4a", "b_ends_alac.mov", "b_ends_flac.mp4"] {
        let b = std::fs::read(encode(name, &[]).unwrap()).unwrap();
        let mut x = b.clone();
        let s = find(&x, b"stts");
        let n = u32::from_be_bytes(x[s + 8..s + 12].try_into().unwrap());
        assert_eq!(n, 2, "{name}: whole packets and one that is shorter");
        let per = x[s + 16..s + 20].to_vec();
        x[s + 24..s + 28].copy_from_slice(&per);
        if let Some(e) = x.windows(4).position(|w| w == b"edts") {
            x[e..e + 4].copy_from_slice(b"free");
        }
        let f = out.join(format!("whole-{name}"));
        std::fs::write(&f, &x).unwrap();
        exact(&f, N, &format!("{name} with a table of whole packets"));
    }
    // AAC in Matroska with what is left out at its end
    let adts = std::fs::read(encode("b_ends.aac", &["-c:a", "aac", "-b:a", "320k", "-f", "adts"]).unwrap()).unwrap();
    let mut packets = vec![];
    let mut at = 0;
    while at + 7 <= adts.len() {
        let n = (adts[at + 3] as usize & 3) << 11 | (adts[at + 4] as usize) << 3 | adts[at + 5] as usize >> 5;
        packets.push(&adts[at + 7..at + n]);
        at += n;
    }
    let el = |id: &[u8], b: &[u8]| [id, &[0x08 | (b.len() >> 32) as u8], &(b.len() as u32).to_be_bytes(), b].concat();
    let un = |v: u64| v.to_be_bytes().to_vec();
    let delay = 1024u64 * 1_000_000_000 / RATE as u64;
    let left = (packets.len() * 1024 - 1024 - N) as u64 * 1_000_000_000 / RATE as u64;
    let head = el(&[0x1a, 0x45, 0xdf, 0xa3], &[el(&[0x42, 0x82], b"matroska"), el(&[0x42, 0x87], &[4]), el(&[0x42, 0x85], &[2])].concat());
    let info = el(&[0x15, 0x49, 0xa9, 0x66], &el(&[0x2a, 0xd7, 0xb1], &un(1_000_000)));
    let audio = el(&[0xe1], &[el(&[0xb5], &48_000f64.to_be_bytes()), el(&[0x9f], &[2])].concat());
    let track = el(&[0xae], &[el(&[0xd7], &[1]), el(&[0x73, 0xc5], &[1]), el(&[0x83], &[2]), el(&[0x86], b"A_AAC"), el(&[0x63, 0xa2], &[0x11, 0x90]), el(&[0x56, 0xaa], &un(delay)), audio].concat());
    let tracks = el(&[0x16, 0x54, 0xae, 0x6b], &track);
    let mut clusters = vec![];
    for (c, v) in packets.chunks(40).enumerate() {
        let t0 = (c * 40 * 1024 * 1000 / RATE) as u64;
        let mut body = el(&[0xe7], &un(t0));
        for (k, p) in v.iter().enumerate() {
            let n = c * 40 + k;
            let rel = ((n * 1024 * 1000 / RATE) as u64 - t0) as i16;
            let block = |flags: u8| [&[0x81][..], &rel.to_be_bytes(), &[flags], p].concat();
            body.extend(if n + 1 == packets.len() { el(&[0xa0], &[el(&[0xa1], &block(0)), el(&[0x75, 0xa2], &un(left))].concat()) } else { el(&[0xa3], &block(0x80)) });
        }
        clusters.push(el(&[0x1f, 0x43, 0xb6, 0x75], &body));
    }
    let f = out.join("padded.mka");
    std::fs::write(&f, [head, el(&[0x18, 0x53, 0x80, 0x67], &[vec![info, tracks], clusters].concat().concat())].concat()).unwrap();
    exact(&f, N, "AAC in Matroska with DiscardPadding");
    // more than a packet holds is not believed
    let mut x = std::fs::read(&f).unwrap();
    let p = x.windows(2).rposition(|w| w == [0x75, 0xa2]).unwrap();
    x[p + 7..p + 15].copy_from_slice(&u64::MAX.to_be_bytes());
    std::fs::write(&f, &x).unwrap();
    assert!(heard(&f).len() / 2 >= N, "a padding below zero is at the beginning");
    x[p + 7..p + 15].copy_from_slice(&(1u64 << 50).to_be_bytes());
    std::fs::write(&f, &x).unwrap();
    assert!(heard(&f).len() / 2 + 1024 >= N, "no more than the last packet is left out");
    std::fs::remove_dir_all(&out).unwrap();
}
