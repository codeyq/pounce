//! Opus in packets of every length that there is, of one or of many in one sound, against another decoder, sample by sample; encoders of AV1 and VP9 that are opened
//! at once, and left with pictures in hand .
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};

/// The packets of a stream in Ogg as ffmpeg writes it (RFC 3533), without its two headers; the first header.
fn packets(p: &Path) -> (Vec<u8>, Vec<Vec<u8>>) {
    let d = std::fs::read(p).unwrap();
    let (mut at, mut cur, mut out) = (0, vec![], vec![]);
    while d.len() >= at + 27 && &d[at..at + 4] == b"OggS" {
        let n = d[at + 26] as usize;
        let mut k = at + 27 + n;
        for l in &d[at + 27..at + 27 + n] {
            cur.extend_from_slice(&d[k..k + *l as usize]);
            k += *l as usize;
            if *l < 255 {
                out.push(std::mem::take(&mut cur))
            }
        }
        at = k
    }
    let head = out.remove(0);
    out.remove(0);
    (head, out)
}
/// Frames of 48 kHz (RFC 6716, 3.1), reckoned by itself here.
fn one(toc: u8) -> usize {
    let c = (toc >> 3) as usize;
    match c {
        0..12 => [480, 960, 1920, 2880][c % 4],
        12..16 => [480, 960][c % 2],
        _ => [120, 240, 480, 960][c % 4],
    }
}
fn long(p: &[u8]) -> usize {
    one(p[0]) * match p[0] & 3 { 0 => 1, 1 | 2 => 2, _ => (p[1] & 63) as usize }
}
/// Packets of one frame put together as they come, `n` to a packet (RFC 6716, 3.2.5, code 3 with lengths of their own), where they are of one kind.
fn together(p: &[Vec<u8>], mut n: impl FnMut() -> usize) -> Vec<Vec<u8>> {
    let (mut out, mut i) = (vec![], 0);
    while i < p.len() {
        let want = n();
        let mut m = 1;
        while m < want && i + m < p.len() && p[i + m][0] == p[i][0] && (m + 1) * one(p[i][0]) <= 5760 {
            m += 1
        }
        let size = |n: usize| if n < 252 { vec![n as u8] } else { vec![252 + (n & 3) as u8, ((n - 252 - (n & 3)) / 4) as u8] };
        let g = &p[i..i + m];
        i += m;
        out.push(if m == 1 { g[0].clone() } else {
            let mut q = vec![g[0][0] | 3, 0x80 | m as u8];
            g[..m - 1].iter().for_each(|x| q.extend(size(x.len() - 1)));
            g.iter().for_each(|x| q.extend_from_slice(&x[1..]));
            q
        })
    }
    out
}
fn crc(d: &[u8]) -> u32 {
    d.iter().fold(0u32, |c, b| (0..8).fold(c ^ (*b as u32) << 24, |c, _| if c >> 31 == 1 { c << 1 ^ 0x04c1_1db7 } else { c << 1 }))
}
/// Ogg with a packet to a page.
fn ogg(head: &[u8], p: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![];
    let mut granule = 0u64;
    let tags = b"OpusTags\x01\0\0\0x\0\0\0\0".to_vec();
    for (i, d) in [&head.to_vec(), &tags].into_iter().chain(p).enumerate() {
        if i > 1 {
            granule += long(d) as u64
        }
        let mut g = b"OggS\0".to_vec();
        g.push(if i == 0 { 2 } else if i + 1 == p.len() + 2 { 4 } else { 0 });
        g.extend(granule.to_le_bytes());
        g.extend(7u32.to_le_bytes());
        g.extend((i as u32).to_le_bytes());
        g.extend([0; 4]);
        g.push((d.len() / 255 + 1) as u8);
        g.extend(vec![255; d.len() / 255]);
        g.push((d.len() % 255) as u8);
        g.extend(d);
        let c = crc(&g);
        g[22..26].copy_from_slice(&c.to_le_bytes());
        out.extend(g)
    }
    out
}
/// Matroska: one cluster of simple blocks at their times in milliseconds.
fn mka(head: &[u8], p: &[Vec<u8>], laced: bool) -> Vec<u8> {
    let el = |id: &[u8], d: &[u8]| [id, &(0x1000_0000u32 | d.len() as u32).to_be_bytes(), d].concat();
    let num = |id: &[u8], n: u64| el(id, &n.to_be_bytes());
    let skip = u16::from_le_bytes([head[10], head[11]]) as u64;
    let audio = [el(&[0xb5], &48000f64.to_be_bytes()), num(&[0x9f], head[9] as u64)].concat();
    let track = [num(&[0xd7], 1), num(&[0x73, 0xc5], 1), num(&[0x83], 2), el(&[0x86], b"A_OPUS"), el(&[0x63, 0xa2], head), num(&[0x56, 0xaa], skip * 1_000_000 / 48), num(&[0x56, 0xbb], 80_000_000), el(&[0xe1], &audio)].concat();
    let mut out = [
        el(&[0x1a, 0x45, 0xdf, 0xa3], &[num(&[0x42, 0x86], 1), num(&[0x42, 0xf7], 1), num(&[0x42, 0xf2], 4), num(&[0x42, 0xf3], 8), el(&[0x42, 0x82], b"matroska"), num(&[0x42, 0x87], 4), num(&[0x42, 0x85], 2)].concat()),
    ].concat();
    let mut seg = [el(&[0x15, 0x49, 0xa9, 0x66], &[num(&[0x2a, 0xd7, 0xb1], 1_000_000), el(&[0x4d, 0x80], b"t"), el(&[0x57, 0x41], b"t")].concat()), el(&[0x16, 0x54, 0xae, 0x6b], &el(&[0xae], &track))].concat();
    let (mut at, mut i) = (0usize, 0);
    while i < p.len() {
        let begin = at / 48;
        let mut c = num(&[0xe7], begin as u64);
        while i < p.len() && at / 48 < begin + 5000 {
            // (laced by Xiph's way: two packets in a block, the length of the first before them)
            let two = laced && i + 1 < p.len() && i % 3 == 0;
            let mut b = vec![0x81];
            b.extend(((at / 48 - begin) as u16).to_be_bytes());
            b.push(if two { 0x82 } else { 0x80 });
            if two {
                b.push(1);
                b.extend(vec![255; p[i].len() / 255]);
                b.push((p[i].len() % 255) as u8);
            }
            for d in &p[i..i + 1 + two as usize] {
                b.extend(d);
                at += long(d);
                i += 1
            }
            c.extend(el(&[0xa3], &b))
        }
        seg.extend(el(&[0x1f, 0x43, 0xb6, 0x75], &c))
    }
    out.extend(el(&[0x18, 0x53, 0x80, 0x67], &seg));
    out
}
fn heard(p: &Path) -> std::result::Result<(usize, Vec<f32>), String> {
    let a = open_audio(p, 0, 48000).map_err(|e| format!("{e:#}"))?;
    a.wait_ready(a.frames()).map_err(|e| format!("{e:#}"))?;
    let mut v = vec![0.; a.frames() as usize * a.channels() as usize];
    a.read(0, &mut v);
    Ok((a.channels() as usize, v))
}
fn judged(p: &Path) -> Vec<f32> {
    run("ffmpeg", &["-v", "error", "-c:a", "libopus", "-i", p.to_str().unwrap(), "-f", "f32le", "-c:a", "pcm_f32le", "-"]).as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}
/// How far two sounds are from each other, as a share of how loud they are, where both are: they lie in one place.
fn apart(want: &[f32], got: &[f32]) -> f64 {
    let (mut d, mut s) = (0.0, 1e-12);
    for (a, b) in want.iter().zip(got) {
        d += (*a as f64 - *b as f64).powi(2);
        s += (*a as f64).powi(2)
    }
    (d / s).sqrt()
}
/// What two decoders are apart where speech and music are coded together (-46 dB); of either alone it is nothing (-76 dB).
const OFF: f64 = 0.006;
/// A file against the other decoder, or what is wrong.
fn check(p: &Path, want: &[f32], ch: usize, off: f64, bad: &mut Vec<String>) {
    let name = p.file_name().unwrap().to_string_lossy().to_string();
    // (what a run of before has decoded of it is kept in a cache: each run reads a file of its own)
    let mine = p.with_file_name(format!("{}-{name}", std::process::id()));
    std::fs::copy(p, &mine).unwrap();
    let heard = heard(&mine);
    std::fs::remove_file(&mine).unwrap();
    match heard {
        Err(e) => bad.push(format!("{name}: {e}")),
        Ok((c, _)) if c != ch => bad.push(format!("{name}: {c} channels")),
        Ok((_, got)) => {
            let a = apart(want, &got);
            // (what Matroska says of the end is in milliseconds; of MP4 the other one leaves what fills the last packet up)
            let longer = if name.ends_with(".mp4") { 5760 } else { 384 };
            if a > off || got.len() > want.len() + 384 * ch || got.len() + longer * ch < want.len() {
                bad.push(format!("{name}: {a:.5} apart, {} frames of {}", got.len() / ch, want.len() / ch))
            }
        }
    }
}
fn encoded(layout: &str, ms: &str, app: &str, rate: &str, ext: &str) -> Option<PathBuf> {
    let n = match layout { "mono" => 1, "stereo" => 2, _ => 6 };
    let src = format!("aevalsrc=exprs={}:s=48000:d=1.7:channel_layout={layout},lowpass=f=3000", vec!["random(0)*0.6-0.3"; n].join("|"));
    make(&format!("b12_opus_{}_{}_{app}_{rate}.{ext}", layout.replace('.', ""), ms.replace('.', "-")), |o| {
        drop(run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-c:a", "libopus", "-b:a", rate, "-frame_duration", ms, "-application", app, o]))
    })
}
/// Every length that an encoder makes, of every kind of coding (speech of 10k, both of 24k, music of 128k), in three containers.
#[test]
fn packets_of_every_length() {
    home();
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    let mut bad = vec![];
    let mut seen = 0;
    for (layout, n) in [("mono", 1), ("stereo", 2), ("5.1", 6)] {
        for ms in ["2.5", "5", "10", "20", "40", "60", "80", "100", "120"] {
            for (app, rate) in [("audio", "128k"), ("voip", "24k"), ("voip", "10k")] {
                for ext in ["opus", "webm", "mp4"] {
                    // (the encoder of ffmpeg has speech from 10 ms on; what 5.1 needs is more)
                    if app == "voip" && (["2.5", "5"].contains(&ms) || n == 6) || ext == "mp4" && n == 6 {
                        continue;
                    }
                    let Some(p) = encoded(layout, ms, app, rate, ext) else { continue };
                    seen += 1;
                    check(&p, &judged(&p), n, OFF, &mut bad)
                }
            }
        }
    }
    assert!(bad.is_empty() && seen > 120, "{seen}, {} {bad:#?}", bad.len());
}
/// Sounds whose packets are of many lengths, and of many kinds one after the other.
#[test]
fn packets_of_many_lengths() {
    home();
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    let d = dir().join("out").join(format!("{}-b12", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let of = |ms: &str, app: &str, rate: &str| packets(&encoded("stereo", ms, app, rate, "opus").unwrap());
    let mut k = 0x2545_f491u32;
    let mut any = || {
        k ^= k << 13;
        k ^= k >> 17;
        k ^= k << 5;
        [1, 2, 3, 5, 6, 12, 48][k as usize % 7]
    };
    let (head, a) = of("20", "audio", "128k");
    let mut files: Vec<(String, Vec<Vec<u8>>)> = vec![];
    files.push(("grown".into(), together(&a, &mut any)));
    files.push(("small".into(), together(&of("2.5", "audio", "128k").1, &mut any)));
    files.push(("speech".into(), together(&of("10", "voip", "10k").1, &mut any)));
    files.push(("both".into(), together(&of("10", "voip", "24k").1, &mut any)));
    // ten packets of 20 ms, then shorter and longer ones of other kinds, and back
    let mut all = a[..10].to_vec();
    for (ms, app, rate) in [("60", "voip", "10k"), ("2.5", "audio", "128k"), ("40", "voip", "10k"), ("10", "voip", "24k"), ("120", "audio", "128k"), ("5", "audio", "128k")] {
        all.extend(of(ms, app, rate).1.into_iter().take(40))
    }
    all.extend(a[10..].to_vec());
    files.push(("kinds".into(), all));
    let mut bad = vec![];
    for (name, p) in files {
        let o = d.join(format!("{name}.opus"));
        std::fs::write(&o, ogg(&head, &p)).unwrap();
        let want = judged(&o);
        let lengths: std::collections::BTreeSet<usize> = p.iter().map(|x| long(x)).collect();
        assert!(lengths.len() > 2, "{name}: {lengths:?}");
        check(&o, &want, 2, OFF, &mut bad);
        for laced in [false, true] {
            let m = d.join(format!("{name}{}.mka", if laced { "-laced" } else { "" }));
            std::fs::write(&m, mka(&head, &p, laced)).unwrap();
            check(&m, &want, 2, OFF, &mut bad)
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The same of Apple's own files, whose packets are of one length that the file says.
#[test]
fn files_of_the_system() {
    home();
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    let wav = make("b12_noise.wav", |o| drop(run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "aevalsrc=exprs=random(0)*0.6-0.3|random(1)*0.6-0.3:s=48000:d=1.7:channel_layout=stereo,lowpass=f=3000", o]))).unwrap();
    let mut bad = vec![];
    for n in [120, 240, 480, 960, 1920, 2880] {
        let p = make(&format!("b12_opus_{n}.caf"), |o| drop(run("afconvert", &[wav.to_str().unwrap(), "-f", "caff", "-d", &format!("opus@48000#{n}"), "-b", "256000", o]))).unwrap();
        let want = make(&format!("b12_opus_{n}.wav"), |o| drop(run("afconvert", &[p.to_str().unwrap(), "-f", "WAVE", "-d", "LEF32@48000", o]))).unwrap();
        let (_, want) = heard(&want).unwrap();
        check(&p, &want, 2, OFF, &mut bad)
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ encoders
fn left(codec: VideoCodec, w: u32, h: u32, how: usize) -> WriterSettings {
    // (as many kinds of order as it has: both ways, forwards alone, every picture by itself)
    WriterSettings { codec, width: w, height: h, rate: pn_base::FrameRate::new(25, 1), quality: 0.6, gop_secs: 1.0, primaries: 1, transfer: 1, matrix: 1, audio: AudioCodec::None, replace: true, b_frames: how % 3 == 0, all_intra: how % 3 == 2, ..Default::default() }
}
fn grey(w: &dyn MovieWriter, n: i64) -> PixelBuffer {
    let mut pb = w.pixel_buffer().unwrap();
    for plane in 0..2 {
        // (nothing is like anything: it has to work)
        let mut x = 0x9e37_79b9u32.wrapping_mul(n as u32 + 1) | 1;
        pb.map_write(plane, |d, _| {
            d.iter_mut().for_each(|b| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                *b = (x >> 24) as u8
            })
        })
        .unwrap();
    }
    pb.freeze()
}
/// Runs a part of this test in a process of its own: a fall of a thread of the encoder, or one that waits for ever, is a red test and not the end of all.
fn apart_from(test: &str, secs: u64) -> bool {
    if std::env::var("B12_APART").is_ok_and(|t| t == test) {
        return false;
    }
    let mut c = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", test, "--nocapture", "--include-ignored"]).env("B12_APART", test).stdout(std::process::Stdio::null()).spawn().unwrap();
    let t = std::time::Instant::now();
    loop {
        if let Some(s) = c.try_wait().unwrap() {
            assert!(s.success(), "{test}: {s} after {:.1?}", t.elapsed());
            return true;
        }
        if t.elapsed().as_secs() > secs {
            let _ = std::process::Command::new("kill").args(["-TERM", &c.id().to_string()]).status();
            let _ = c.wait();
            panic!("{test} is not back after {secs} s");
        }
        std::thread::sleep(std::time::Duration::from_millis(50))
    }
}
/// Encoders of other sizes have other numbers of threads: many that are opened at the same moment are each whole, and those that are written to their end have every
/// picture.
#[test]
fn encoders_that_are_opened_at_once() {
    home();
    if apart_from("encoders_that_are_opened_at_once", 420) {
        return;
    }
    let d = dir().join("out").join(format!("{}-b12-once", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    const SIZES: [(u32, u32); 6] = [(64, 64), (640, 360), (322, 182), (1280, 720), (130, 74), (182, 322)];
    let at = std::sync::Barrier::new(SIZES.len());
    let t0 = std::time::Instant::now();
    std::thread::scope(|s| {
        for (k, (w, h)) in SIZES.into_iter().enumerate() {
            let (d, at) = (&d, &at);
            s.spawn(move || {
                for round in 0..12 {
                    let codec = [VideoCodec::Av1, VideoCodec::Av1, VideoCodec::Av1Ten][(round + k) % 3];
                    let p = d.join(format!("{k}-{round}.mp4"));
                    at.wait();
                    let mut x = create_writer(&p, &left(codec, w, h, round)).unwrap();
                    let whole = (round + k) % 4 == 0;
                    let n = if whole { 12 } else { [1, 5, 9, 23][(round * 5 + k) % 4] };
                    for i in 0..n {
                        let pb = grey(&*x, i);
                        x.append_video(i, pb).unwrap()
                    }
                    if whole {
                        x.finish().unwrap();
                        let frames = probe(&p).unwrap().video[0].frames;
                        assert_eq!(frames, n, "{w} x {h}, round {round}")
                    } else {
                        let t = std::time::Instant::now();
                        drop(x);
                        // (a third of a minute where several end behind)
                        assert!(t.elapsed().as_secs() < 40, "{w} x {h}, round {round}: left after {:?}", t.elapsed());
                        assert!(!p.exists(), "{}", p.display())
                    }
                }
            });
        }
    });
    println!("{:?}", t0.elapsed());
    std::fs::remove_dir_all(&d).unwrap();
}
/// One that is left with many pictures in hand ends behind: whoever left it goes on at once, whatever the machine does, and the next one is whole.
#[test]
fn an_encoder_that_is_left_is_not_waited_for() {
    home();
    if apart_from("an_encoder_that_is_left_is_not_waited_for", 420) {
        return;
    }
    let d = dir().join("out").join(format!("{}-b12-left", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for (i, codec) in [VideoCodec::Av1Ten, VideoCodec::Vp9, VideoCodec::Av1].into_iter().enumerate() {
        let mut x = create_writer(&d.join(format!("{i}.mp4")), &WriterSettings { multi_pass: true, quality: 0.9, ..left(codec, 1920, 1080, 0) }).unwrap();
        for n in 0..40 {
            let pb = grey(&*x, n);
            x.append_video(n, pb).unwrap()
        }
        let t = std::time::Instant::now();
        drop(x);
        let left = t.elapsed();
        let p = d.join(format!("next-{i}.mp4"));
        let mut x = create_writer(&p, &self::left(codec, 64, 64, 0)).unwrap();
        for n in 0..5 {
            let pb = grey(&*x, n);
            x.append_video(n, pb).unwrap()
        }
        x.finish().unwrap();
        assert_eq!(probe(&p).unwrap().video[0].frames, 5);
        println!("{codec:?}: left after {left:?}");
        // (two seconds, and what a machine that is busy takes to say so)
        assert!(left.as_secs_f64() < 4.5, "{codec:?}: {left:?}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
