//! The whole table of fmt-audio-basic (QA): every container and codec of its definition at every rate from 8 to 384 kHz and every depth that it has,
//! against what ffmpeg reads of the same file (lossless) and against the sound that was encoded (AAC, MP3). Fixtures are made here, without hardware.
mod common;
use common::*;
use pn_media::*;
use std::path::Path;

/// Noise with an impulse, whose place is looked for; 32 bits, so that every depth has something in its low bits.
fn sound(n: usize, ch: usize) -> Vec<i32> {
    let mut x = 0x2545_f491u32;
    (0..n * ch)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            if i / ch == n / 3 { i32::MAX / 2 } else { (x as i32) / 8 }
        })
        .collect()
}
/// Band-limited sound for lossy codecs, the same at every rate in samples.
fn tones(n: usize, ch: usize) -> Vec<i32> {
    let mut x = 77u32;
    let mut y = 0f64;
    (0..n * ch)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            y = y * 0.7 + ((x >> 16) as f64 / 65_536.0 - 0.5) * 0.3;
            let t = (i / ch) as f64;
            (((t * 0.05 + (t * 0.0011).sin() * 9.0).sin() * 0.2 + y * 0.5) * i32::MAX as f64) as i32
        })
        .collect()
}
fn encode(name: &str, pcm: &[i32], rate: usize, ch: usize, args: &[&str]) -> std::path::PathBuf {
    let raw = dir().join(format!("{name}.s32"));
    std::fs::write(&raw, bytemuck::cast_slice(pcm)).unwrap();
    let out = dir().join(name);
    let (r, c) = (rate.to_string(), ch.to_string());
    let mut a = vec!["-v", "error", "-y", "-threads", "2", "-f", "s32le", "-ar", &r, "-ac", &c, "-i", raw.to_str().unwrap()];
    a.extend(args);
    a.push(out.to_str().unwrap());
    drop(run("ffmpeg", &a));
    std::fs::remove_file(&raw).unwrap();
    out
}
fn heard(p: &Path, rate: usize) -> (Vec<f32>, usize) {
    let a = open_audio(p, 0, rate as u32).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    a.wait_ready(a.frames()).unwrap();
    let ch = a.channels() as usize;
    let mut v = vec![0f32; a.frames() as usize * ch];
    a.read(0, &mut v);
    // from anywhere the same
    for at in [0usize, 1, 777, v.len() / ch / 2, v.len() / ch - 501] {
        let mut w = vec![0f32; 500 * ch];
        a.read(at as i64, &mut w);
        assert_eq!(w, &v[at * ch..at * ch + 500 * ch], "{} at {at}", p.display());
    }
    (v, ch)
}
#[test]
fn every_depth_at_every_rate_is_exact() {
    if !have_ffmpeg() {
        return;
    }
    home();
    let rates = [8000, 11025, 22050, 44100, 48000, 96000, 192000, 384000];
    let kinds: [(&str, &str, &[&str], u32); 22] = [
        ("wav", "u8", &["-c:a", "pcm_u8"], 8),
        ("wav", "s16", &["-c:a", "pcm_s16le"], 16),
        ("wav", "s24", &["-c:a", "pcm_s24le"], 24),
        ("wav", "s32", &["-c:a", "pcm_s32le"], 32),
        ("wav", "f32", &["-c:a", "pcm_f32le"], 32),
        ("wav", "f64", &["-c:a", "pcm_f64le"], 64),
        ("wav", "bwf", &["-c:a", "pcm_s24le", "-write_bext", "1", "-metadata", "time_reference=1000"], 24),
        ("aiff", "s8", &["-c:a", "pcm_s8"], 8),
        ("aiff", "s16", &["-c:a", "pcm_s16be"], 16),
        ("aiff", "s24", &["-c:a", "pcm_s24be"], 24),
        ("aiff", "s32", &["-c:a", "pcm_s32be"], 32),
        ("aiff", "f32", &["-c:a", "pcm_f32be"], 32),
        ("aiff", "f64", &["-c:a", "pcm_f64be"], 64),
        ("aiff", "sowt", &["-c:a", "pcm_s16le"], 16),
        ("caf", "s16", &["-c:a", "pcm_s16le"], 16),
        ("caf", "s24", &["-c:a", "pcm_s24be"], 24),
        ("caf", "s32", &["-c:a", "pcm_s32le"], 32),
        ("caf", "f32", &["-c:a", "pcm_f32le"], 32),
        ("m4a", "alac16", &["-c:a", "alac", "-sample_fmt", "s16p"], 16),
        ("m4a", "alac24", &["-c:a", "alac", "-sample_fmt", "s32p"], 24),
        ("flac", "f16", &["-c:a", "flac", "-sample_fmt", "s16"], 16),
        ("flac", "f24", &["-c:a", "flac", "-sample_fmt", "s32"], 24),
    ];
    let (mut bad, mut n) = (vec![], 0);
    for rate in rates {
        for (ext, kind, args, _) in kinds {
            for ch in [1usize, 2] {
                let name = format!("{}-j_{kind}_{rate}_{ch}.{ext}", std::process::id());
                let frames = rate / 5 + 333;
                let p = encode(&name, &sound(frames, ch), rate, ch, args);
                if std::fs::metadata(&p).is_ok_and(|m| m.len() == 0) || !p.exists() {
                    continue;
                }
                let want: Vec<f32> = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-f", "f32le", "-"]).as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
                if want.len() != frames * ch {
                    eprintln!("{name}: ffmpeg itself reads {} of {}", want.len() / ch, frames);
                    continue;
                }
                let probed = probe(&p).map(|i| (i.audio[0].sample_rate, i.audio[0].channels));
                let (got, c) = match std::panic::catch_unwind(|| heard(&p, rate)) {
                    Ok(v) => v,
                    Err(_) => {
                        bad.push(format!("{name}: not read"));
                        continue;
                    }
                };
                n += 1;
                if c != ch || got.len() != want.len() {
                    bad.push(format!("{name}: {} frames of {} channels, {} of {ch} are there; probe {probed:?}", got.len() / c.max(1), c, frames));
                } else {
                    let off = got.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
                    if off > 1e-7 {
                        bad.push(format!("{name}: off by {off}"));
                    }
                }
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    eprintln!("{n} files");
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
    assert!(n > 300, "{n} files were compared");
}
/// AAC and MP3 (and Opus, which has one rate) at every rate that they have: as long as what was encoded, and in its place to the sample.
#[test]
fn lossy_sound_lies_where_it_lay_at_every_rate() {
    if !have_ffmpeg() {
        return;
    }
    home();
    let mut bad = vec![];
    let mut n = 0;
    for (ext, args, rates) in [
        ("m4a", &["-c:a", "aac", "-b:a", "192k"][..], &[8000usize, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 64000, 88200, 96000][..]),
        ("mp3", &["-c:a", "libmp3lame", "-q:a", "0"], &[8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000]),
        ("mp3", &["-c:a", "libmp3lame", "-b:a", "128k"], &[8000, 16000, 22050, 32000, 44100, 48000]),
        ("adts.aac", &["-c:a", "aac", "-b:a", "192k"], &[44100, 48000]),
    ] {
        for &rate in rates {
            for ch in [1usize, 2] {
                let name = format!("{}-jl_{}_{rate}_{ch}.{ext}", std::process::id(), args[3].replace(['k', '-'], ""));
                let frames = rate * 2 + 1234;
                let src = tones(frames, ch);
                let p = encode(&name, &src, rate, ch, args);
                let (got, c) = match std::panic::catch_unwind(|| heard(&p, rate)) {
                    Ok(v) => v,
                    Err(_) => {
                        bad.push(format!("{name}: not read"));
                        continue;
                    }
                };
                n += 1;
                assert_eq!(c, ch, "{name}");
                let m = 20_000.min(frames - 6000);
                let score = |d: i64| -> f64 {
                    (3000..3000 + m as i64).map(|i| src[i as usize * ch] as f64 * got.get(((i + d) * ch as i64) as usize).copied().unwrap_or(0.0) as f64).sum()
                };
                let best = (-2900..=2900i64).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap();
                // (raw ADTS says nothing of its priming)
                if ext != "adts.aac" && (best != 0 || got.len() / ch != frames) {
                    bad.push(format!("{name}: {best} late, {} of {frames} frames", got.len() / ch));
                } else if ext == "adts.aac" {
                    eprintln!("{name}: {best} late, {} of {frames}", got.len() / ch);
                }
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    eprintln!("{n} files");
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
}
/// What ffmpeg decodes of a file, all of it: the same filters, so the same samples where it lies in the same place.
fn decoded(p: &Path) -> Vec<f32> {
    run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:a", "-f", "f32le", "-"]).as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}
/// `got` is `want` from frame `late` on (what is not there is silence); the farthest apart from `from` on.
fn apart(got: &[f32], want: &[f32], ch: usize, late: usize, from: usize) -> f32 {
    got.iter().enumerate().skip(from * ch).map(|(i, g)| (g - want.get(i + late * ch).copied().unwrap_or(0.0)).abs()).fold(0.0, f32::max)
}
/// MP3 in every wrapping: with and without what LAME says of its ends, with tags before and behind, of constant and variable rate, of two encoders, put
/// together, cut off, in films.
#[test]
fn mp3_is_the_same_samples_in_every_wrapping() {
    if !have_ffmpeg() {
        return;
    }
    home();
    let me = std::process::id();
    let out = |name: &str, d: &[u8]| {
        let p = dir().join(format!("{me}-jm_{name}"));
        std::fs::write(&p, d).unwrap();
        p
    };
    let (mut bad, mut films) = (vec![], vec![]);
    let mut n = 0;
    let mut check = |p: &Path, (rate, ch, frames): (usize, usize, usize), want: &[f32], late: usize, says: &str| {
        n += 1;
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let (got, c) = match std::panic::catch_unwind(|| heard(p, rate)) {
            Ok(v) => v,
            Err(_) => return bad.push(format!("{name}: not read")),
        };
        let i = probe(p).unwrap();
        let (told, said) = (i.audio[0].duration.to_scale(rate as i64), i.meta.get("sound.priming").cloned().unwrap_or_default());
        let off = apart(&got, want, ch, late, 0);
        if c != ch || got.len() != frames * ch || told != frames as i64 || off > 1e-4 || said != says {
            bad.push(format!("{name}: {} of {frames} frames, {told} told, {off} off, '{said}' for '{says}'", got.len() / c));
        }
        let _ = std::fs::remove_file(p);
    };
    for rate in [8000usize, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000] {
        for ch in [1usize, 2] {
            let per = if rate < 32000 { 576 } else { 1152 };
            // (of 24 kHz and this length ffmpeg writes 38 samples less of filling than there are)
            let frames = rate + if rate == 24000 { 977 } else { 777 };
            let src = tones(frames, ch);
            let file = |kind: &str, args: &[&str]| encode(&format!("{me}-jm_{kind}_{rate}_{ch}.{}", if args.contains(&"avi") { "avi" } else { args.last().unwrap().split('|').next_back().unwrap() }), &src, rate, ch, &args[..args.len() - 1]);
            for (kind, args) in [
                ("cbr", &["-c:a", "libmp3lame", "-b:a", "64k", "mp3"][..]),
                ("vbr", &["-c:a", "libmp3lame", "-q:a", "4", "mp3"]),
                ("abr", &["-c:a", "libmp3lame", "-abr", "1", "-b:a", "56k", "-write_id3v1", "1", "-metadata", "title=a title", "mp3"]),
            ] {
                let p = file(kind, args);
                let mut want = decoded(&p);
                // (ffmpeg gives some of the filling where little of it is in the last frame)
                assert!((frames..frames + per).contains(&(want.len() / ch)), "{kind} {rate} {ch}: ffmpeg {}", want.len() / ch);
                want.truncate(frames * ch);
                let b = std::fs::read(&p).unwrap();
                let k = b.windows(4).position(|w| w == b"Info" || w == b"Xing").unwrap();
                let at = (0..k).rev().find(|i| b[*i] == 0xff && b[*i + 1] & 0xe0 == 0xe0).unwrap();
                let dp = u32::from_be_bytes([0, b[k + 141], b[k + 142], b[k + 143]]);
                let says = format!("decoder 529, encoder {} and {}", dp >> 12, dp & 0xfff);
                assert_eq!(dp >> 12, 576);
                // a picture of 200 KB in front, APE and ID3v1 behind
                let mut x = b"ID3\x04\0\0".to_vec();
                let pic = 200_000u32;
                x.extend([(pic >> 21) as u8 & 127, (pic >> 14) as u8 & 127, (pic >> 7) as u8 & 127, pic as u8 & 127]);
                x.resize(10 + pic as usize, 0xff);
                x.extend(&b[at..]);
                x.extend(b"APETAGEX\xd0\x07\0\0\xc8\0\0\0");
                x.extend([0xff; 212]);
                let mut v1 = b"TAGtitle".to_vec();
                v1.resize(128, 0);
                x.extend(&v1);
                check(&out(&format!("tags_{kind}_{rate}_{ch}.mp3"), &x), (rate, ch, frames), &want, 0, &says);
                // without the header: the decoder's part is known, the encoder's is not
                let size = {
                    let mut e = at + 4;
                    while !(b[e] == 0xff && b[e + 1] == b[at + 1] && b[e + 2] & 0x0c == b[at + 2] & 0x0c && (b[e + 3] >> 6 == 3) == (ch == 1)) {
                        e += 1
                    }
                    e
                };
                let bare = out(&format!("bare_{kind}_{rate}_{ch}.mp3"), &b[size..]);
                let all = decoded(&bare);
                let packets = (frames + 576).div_ceil(per) + 1;
                assert!(all.len() / ch % per == 0 && all.len() / ch >= (packets - 1) * per, "{kind} {rate} {ch}: {}", all.len() / ch);
                let whole = all.len() / ch;
                check(&bare, (rate, ch, whole), &all, 529, "decoder 529, encoder unknown");
                // a header that is of another file: cut off in the middle, or another behind it
                let cut = out(&format!("cut_{kind}_{rate}_{ch}.mp3"), &b[..b.len() * 2 / 3]);
                let have = {
                    // whole frames that are left, the header's own not among them
                    let o = run("ffprobe", &["-v", "error", "-count_packets", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", cut.to_str().unwrap()]);
                    String::from_utf8_lossy(&o).trim().parse::<usize>().unwrap()
                };
                let short = decoded(&cut);
                let mut got = have * per - 576;
                // (ffmpeg gives the beginning of the last frame, we only what is whole)
                let i = probe(&cut).unwrap().audio[0].duration.to_scale(rate as i64) as usize;
                assert!(i == got || i == got - per, "{kind} {rate} {ch}: {i} of {got}");
                got = i;
                let m = got - 529 - per;
                let (h, _) = heard(&cut, rate);
                let off = apart(&h[..m * ch], &short, ch, 0, 0);
                assert!(h.len() == got * ch && off < 1e-4, "cut {kind} {rate} {ch}: {off}, {} of {got}", h.len() / ch);
                let _ = std::fs::remove_file(&cut);
                // frames that make no sense: silence of their length, and what comes behind them is in its place
                let mut x = b.clone();
                let mid = b.len() / 2;
                let hd = |e: usize| b[e] == 0xff && b[e + 1] == b[at + 1] && b[e + 2] & 0x0c == b[at + 2] & 0x0c && (b[e + 3] >> 6 == 3) == (ch == 1);
                let heads: Vec<usize> = (mid..mid + 4000).filter(|e| hd(*e)).take(4).collect();
                for e in heads[0] + 4..heads[2] {
                    if !heads.iter().any(|h| (*h..*h + 4).contains(&e)) {
                        x[e] = (e * 151 % 251) as u8
                    }
                }
                let noisy = out(&format!("noisy_{kind}_{rate}_{ch}.mp3"), &x);
                let (h, _) = heard(&noisy, rate);
                let from = frames - 2 * per;
                let off = apart(&h[..(frames - 200) * ch], &want, ch, 0, from);
                eprintln!("noisy_{kind}_{rate}_{ch}: {off}");
                assert!(h.len() == frames * ch && off < 1e-4, "noisy {kind} {rate} {ch}: {off}");
                let _ = std::fs::remove_file(&noisy);
                let twice = out(&format!("twice_{kind}_{rate}_{ch}.mp3"), &[&b[..], &b[..]].concat());
                let (h, _) = heard(&twice, rate);
                let two = probe(&twice).unwrap().audio[0].duration.to_scale(rate as i64) as usize;
                assert!(two >= 2 * frames && two < 2 * frames + 5 * 1152, "{two} of {frames}");
                let off = apart(&h[..(frames - 200) * ch], &want, ch, 0, 0);
                assert!(h.len() == two * ch && off < 1e-4, "twice {kind} {rate} {ch}: {off}");
                let _ = std::fs::remove_file(&twice);
                check(&p, (rate, ch, frames), &want, 0, &says);
            }
            // in films and other containers
            for (kind, args) in [("mov", &["-c:a", "libmp3lame", "-q:a", "3", "mov"][..]), ("mp4", &["-c:a", "libmp3lame", "-b:a", "64k", "mp4"]), ("mkv", &["-c:a", "libmp3lame", "-q:a", "3", "mkv"]), ("avi", &["-c:a", "libmp3lame", "-b:a", "64k", "avi"])] {
                let name = format!("{me}-jm_in_{kind}_{rate}_{ch}.{kind}");
                let Ok(p) = std::panic::catch_unwind(|| encode(&name, &src, rate, ch, &args[..args.len() - 1])) else {
                    eprintln!("{name}: ffmpeg does not write it");
                    continue;
                };
                let want = decoded(&p);
                let (got, c) = heard(&p, rate);
                // an AVI says nothing of what comes before the sound: what the decoder adds is taken off, as in a bare file
                // (ffmpeg's own of Matroska begins with what CodecDelay takes off)
                let late = match kind {
                    "avi" => 529,
                    "mkv" => 1105,
                    _ => 0,
                };
                let m = frames.min(got.len() / ch) - 600;
                let off = apart(&got[..m * ch], &want, ch, late, 0);
                let len = got.len() / ch;
                eprintln!("{name}: {len} of {frames}, ffmpeg {}, off {off}", want.len() / ch);
                if c != ch || off > 1e-4 || len < frames || (kind == "mov" || kind == "mp4") && len != frames {
                    films.push(format!("{name}: {len} of {frames}, ffmpeg {}, {off} off", want.len() / ch));
                }
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    bad.extend(films);
    eprintln!("{n} files");
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}
