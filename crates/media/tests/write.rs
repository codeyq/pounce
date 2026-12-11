//! Movie writing: every codec and container, exact timing, color tags, timecode, audio alignment, failure behaviour.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::{Path, PathBuf};

fn out(name: &str) -> PathBuf {
    home();
    let d = dir().join("out");
    std::fs::create_dir_all(&d).unwrap();
    d.join(format!("{}-{name}", std::process::id()))
}
fn leftovers(p: &Path) -> usize {
    let n = p.file_name().unwrap().to_string_lossy().into_owned();
    std::fs::read_dir(p.parent().unwrap())
        .unwrap()
        .filter(|e| {
            let f = e.as_ref().unwrap().file_name().to_string_lossy().into_owned();
            f.contains(&n) && f.contains(".part")
        })
        .count()
}
/// Luma 0..1 of the test picture: burned-in number over a moving ramp.
fn luma(n: i64, x: usize, y: usize, w: usize, h: usize) -> f64 {
    if y < h / 4 {
        let (bw, bh) = (w / (BITS + 2), h / 8);
        if x < bw || x >= bw * (BITS + 1) || y >= bh * 2 {
            return 0.;
        }
        let bit = n >> (x / bw - 1) & 1 == 1;
        return if bit == (y < bh) { 1. } else { 0. };
    }
    let v = (x as f64 * 2. + y as f64 + n as f64 * 8.) / (w as f64 * 2.);
    let v = v - v.floor();
    0.1 + 0.8 * if v < 0.5 { v * 2. } else { 2. - v * 2. }
}
fn fill(pb: &mut NewPixelBuffer, n: i64) {
    let f = pb.format().to_be_bytes();
    let wide = !matches!(&f, b"420v" | b"420f");
    let full = matches!(&f, b"420f" | b"xf20" | b"xf22" | b"xf44");
    for p in 0..pb.planes() {
        let (w, h) = pb.plane_size(p);
        let (pw, ph) = (pb.width() as usize, pb.height() as usize);
        pb.map_write(p, |d, bpr| {
            for y in 0..h as usize {
                let row = &mut d[y * bpr..];
                for x in 0..w as usize {
                    let put = |row: &mut [u8], i: usize, code8: f64| {
                        if wide {
                            row[i * 2..i * 2 + 2].copy_from_slice(&(((code8 * 4.).round() as u16) << 6).to_le_bytes())
                        } else {
                            row[i] = code8.round() as u8
                        }
                    };
                    if p == 0 {
                        let v = luma(n, x, y, pw, ph);
                        put(row, x, if full { v * 255. } else { 16. + v * 219. })
                    } else {
                        put(row, x * 2, 128. + 60. * (x as f64 / w as f64 - 0.5));
                        put(row, x * 2 + 1, 128. + 60. * (y as f64 / h as f64 - 0.5))
                    }
                }
            }
        })
        .unwrap();
    }
}
fn settings(codec: VideoCodec) -> WriterSettings {
    WriterSettings {
        // the tests write their files again and again
        replace: true,
        codec,
        width: 640,
        height: 360,
        rate: FrameRate::new(30000, 1001),
        bitrate: if codec.is_prores() { 0 } else { 8_000_000 },
        audio: AudioCodec::None,
        ..Default::default()
    }
}
/// Test signal: a click every second plus a quiet ramp, so that a shift by one sample is visible.
fn tone(rate: u32, ch: usize, frames: usize) -> Vec<f32> {
    let mut r = Rng(5);
    let noise: Vec<f32> = (0..frames).map(|_| (r.below(20001) as f32 / 10000. - 1.) * 0.02).collect();
    (0..frames * ch)
        .map(|i| {
            let (t, c) = (i / ch, i % ch);
            let s = (t as f32 * 0.02 * (c as f32 + 1.)).sin() * 0.2 + noise[t];
            if t % rate as usize == 1000 + c { 0.9 } else { s }
        })
        .collect()
}
fn write(p: &Path, s: &WriterSettings, frames: &[i64]) -> u64 {
    let mut w = create_writer(p, s).unwrap_or_else(|e| panic!("{e:#}"));
    let (rate, ch) = (s.audio_rate, s.audio_channels as usize);
    let total = (frames.last().unwrap() + 1) as f64 / s.rate.fps();
    let samples = if s.audio == AudioCodec::None { vec![] } else { tone(rate, ch, (total * rate as f64).round() as usize) };
    let mut sent = 0;
    for n in frames {
        let mut pb = w.pixel_buffer().unwrap();
        fill(&mut pb, *n);
        w.append_video(*n, pb.freeze()).unwrap_or_else(|e| panic!("{e:#}"));
        // audio in uneven pieces, a little behind
        let to = ((*n as f64 / s.rate.fps() * rate as f64) as usize * ch).min(samples.len());
        if to > sent && *n % 3 == 0 {
            w.append_audio(&samples[sent..to]).unwrap();
            sent = to
        }
    }
    if sent < samples.len() {
        w.append_audio(&samples[sent..]).unwrap()
    }
    let size = w.finish().unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(std::fs::metadata(p).unwrap().len(), size);
    assert_eq!(leftovers(p), 0);
    size
}
fn verify_video(p: &Path, s: &WriterSettings, frames: &[i64], min_psnr: f64) {
    let name = p.file_name().unwrap().to_string_lossy().into_owned();
    let v = open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
    assert_eq!(v.frame_count(), frames.len() as i64, "{name}");
    for (i, n) in frames.iter().enumerate() {
        let f = v.get(i as i64).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!(number(&f), Some(*n), "{name}: frame {i}");
        assert_eq!(f.pts, s.rate.from_frame(*n) - s.rate.from_frame(frames[0]), "{name}: frame {i}");
        if i % 7 == 0 {
            let bits = match f.layout {
                Layout::BiPlanar { bits, .. } | Layout::BiPlanarAlpha { bits, .. } => bits as u32,
                l => panic!("{l:?}"),
            };
            let full = f.color.full_range;
            let e =
                f.pb.map_read(0, |d, bpr| {
                    let (w, h) = (f.pb.width() as usize, f.pb.height() as usize);
                    let mut e = 0.;
                    for y in 0..h {
                        for x in 0..w {
                            let c8 = if bits == 8 {
                                d[y * bpr + x] as f64
                            } else {
                                (u16::from_le_bytes([d[y * bpr + x * 2], d[y * bpr + x * 2 + 1]])) as f64 / 256.
                            };
                            let v = if full { c8 / if bits == 8 { 255. } else { 255.75 } } else { (c8 - 16.) / 219. };
                            e += (v - luma(*n, x, y, w, h)).powi(2)
                        }
                    }
                    e / (w * h) as f64
                })
                .unwrap();
            let psnr = -10. * e.max(1e-12).log10();
            assert!(psnr > min_psnr, "{name}: frame {i} {psnr:.1} dB");
        }
    }
    let r = reference(p);
    assert_eq!(r, frames, "{name}: ffmpeg order");
    let info = v.info();
    assert_eq!(info.rate, s.rate, "{name}");
}
/// (box type) of every top-level box.
fn boxes(p: &Path) -> Vec<String> {
    let d = std::fs::read(p).unwrap();
    let (mut o, mut v) = (0usize, vec![]);
    while o + 8 <= d.len() {
        let n = u32::from_be_bytes(d[o..o + 4].try_into().unwrap()) as usize;
        v.push(String::from_utf8_lossy(&d[o + 4..o + 8]).into_owned());
        o += if n == 1 { u64::from_be_bytes(d[o + 8..o + 16].try_into().unwrap()) as usize } else { n };
    }
    assert_eq!(o, d.len());
    v
}
fn field(p: &Path, stream: &str, key: &str) -> String {
    ffprobe(p, &["-select_streams", stream, "-show_entries", &format!("stream={key}"), "-of", "default=nw=1:nk=1"])
}
#[test]
fn every_codec() {
    let _turn = encoder();
    if !have_ffmpeg() {
        return;
    }
    use VideoCodec::*;
    let frames: Vec<i64> = (0..45).collect();
    for (codec, exts, name, fmt, psnr) in [
        (H264, &["mp4", "mov"][..], "h264", "yuv420p", 34.),
        (Hevc, &["mp4", "mov"], "hevc", "yuv420p", 34.),
        (Hevc10, &["mp4", "mov"], "hevc", "yuv420p10le", 34.),
        (Hevc42210, &["mov"], "hevc", "yuv422p10le", 34.),
        (Prores422Proxy, &["mov"], "prores", "yuv422p10le", 34.),
        (Prores422Lt, &["mov"], "prores", "yuv422p10le", 38.),
        (Prores422, &["mov"], "prores", "yuv422p10le", 40.),
        (Prores422Hq, &["mov"], "prores", "yuv422p10le", 42.),
        (Prores4444, &["mov"], "prores", "yuv444p12le", 42.),
        (Prores4444Xq, &["mov"], "prores", "yuv444p12le", 42.),
    ] {
        for ext in exts {
            let p = out(&format!("{codec:?}.{ext}"));
            let s = WriterSettings { gop_secs: 0.5, ..settings(codec) };
            write(&p, &s, &frames);
            verify_video(&p, &s, &frames, psnr);
            assert_eq!(field(&p, "v:0", "codec_name"), name);
            assert!(field(&p, "v:0", "pix_fmt").starts_with(&fmt[..7]), "{codec:?}: {}", field(&p, "v:0", "pix_fmt"));
            for (k, v) in [
                ("color_primaries", "bt709"),
                ("color_transfer", "bt709"),
                ("color_space", "bt709"),
                ("r_frame_rate", "30000/1001"),
                ("avg_frame_rate", "30000/1001"),
                ("nb_frames", "45"),
                ("start_pts", "0"),
            ] {
                assert_eq!(field(&p, "v:0", k), v, "{codec:?}.{ext} {k}")
            }
            if !codec.is_prores() {
                assert_eq!(field(&p, "v:0", "color_range"), "tv", "{codec:?}.{ext}")
            }
            // header in front of the media data
            let b = boxes(&p);
            assert!(b.iter().position(|x| x == "moov") < b.iter().position(|x| x == "mdat"), "{b:?}");
            std::fs::remove_file(&p).unwrap();
        }
    }
}
#[test]
fn gops_and_intra() {
    let _turn = encoder();
    if !have_ffmpeg() {
        return;
    }
    let frames: Vec<i64> = (0..60).collect();
    for codec in [VideoCodec::H264, VideoCodec::Hevc10] {
        for (intra, b) in [(true, false), (false, true), (false, false)] {
            let p = out(&format!("gop-{codec:?}-{intra}-{b}.mp4"));
            let s = WriterSettings { gop_secs: 1.0, all_intra: intra, b_frames: b, rate: FrameRate::new(24, 1), ..settings(codec) };
            write(&p, &s, &frames);
            verify_video(&p, &s, &frames, 32.);
            let flags = ffprobe(&p, &["-select_streams", "v:0", "-show_entries", "packet=flags,pts,dts", "-of", "csv=p=0"]);
            let keys: Vec<usize> = flags.lines().enumerate().filter(|l| l.1.contains('K')).map(|l| l.0).collect();
            if intra {
                assert_eq!(keys.len(), 60)
            } else {
                assert!((3..=4).contains(&keys.len()) && keys[0] == 0 && keys.windows(2).all(|k| k[1] - k[0] <= 24), "{keys:?}")
            }
            // decode times increase strictly and never exceed presentation times
            let t: Vec<(i64, i64)> = flags
                .lines()
                .map(|l| {
                    let mut f = l.split(',');
                    (f.next().unwrap().parse().unwrap(), f.next().unwrap().parse().unwrap())
                })
                .collect();
            assert!(t.windows(2).all(|w| w[1].1 > w[0].1) && t.iter().all(|x| x.1 <= x.0), "{codec:?}");
            assert_eq!(
                t.iter().any(|x| x.0 != x.1) && t.windows(2).any(|w| w[1].0 < w[0].0),
                b && !intra,
                "{codec:?} intra {intra} b {b}: reordering"
            );
            std::fs::remove_file(&p).unwrap();
        }
    }
}
#[test]
fn hdr10_tags() {
    let _turn = encoder();
    if !have_ffmpeg() {
        return;
    }
    let frames: Vec<i64> = (0..12).collect();
    for (ext, codec) in [("mp4", VideoCodec::Hevc10), ("mov", VideoCodec::Hevc10), ("mov", VideoCodec::Hevc42210)] {
        let p = out(&format!("hdr-{codec:?}.{ext}"));
        let s = WriterSettings {
            primaries: 9,
            transfer: 16,
            matrix: 9,
            master_max: 1000.,
            master_min: 0.005,
            max_cll: 1000.,
            max_fall: 400.,
            ..settings(codec)
        };
        let mut w = create_writer(&p, &s).unwrap();
        for n in &frames {
            let mut pb = w.pixel_buffer().unwrap();
            fill(&mut pb, *n);
            w.append_video(*n, pb.freeze()).unwrap()
        }
        // what was measured takes the place of what was assumed
        w.set_light(987., 321.).unwrap();
        w.finish().unwrap();
        verify_video(&p, &s, &frames, 32.);
        for (k, v) in [("color_primaries", "bt2020"), ("color_transfer", "smpte2084"), ("color_space", "bt2020nc")] {
            assert_eq!(field(&p, "v:0", k), v)
        }
        let side = ffprobe(&p, &["-select_streams", "v:0", "-show_entries", "stream_side_data", "-of", "default"]);
        for want in [
            "max_content=987",
            "max_average=321",
            "max_luminance=10000000/10000",
            "min_luminance=50/10000",
            "red_x=34000/50000",
            "white_point_y=16450/50000",
        ] {
            assert!(side.contains(want), "{ext}: {want} missing in\n{side}")
        }
        // the bitstream carries it too
        let sei = ffprobe(
            &p,
            &["-select_streams", "v:0", "-read_intervals", "%+#1", "-show_frames", "-show_entries", "frame_side_data", "-of", "default"],
        );
        assert!(sei.contains("max_content=987") && sei.contains("red_x=34000/50000"), "{sei}");
        std::fs::remove_file(&p).unwrap();
    }
    let p = out("hlg.mov");
    let s = WriterSettings { primaries: 9, transfer: 18, matrix: 9, ..settings(VideoCodec::Prores422Hq) };
    write(&p, &s, &frames);
    for (k, v) in [("color_primaries", "bt2020"), ("color_transfer", "arib-std-b67"), ("color_space", "bt2020nc")] {
        assert_eq!(field(&p, "v:0", k), v)
    }
    std::fs::remove_file(&p).unwrap();
}
#[test]
fn full_range() {
    let _turn = encoder();
    if !have_ffmpeg() {
        return;
    }
    let frames: Vec<i64> = (0..20).collect();
    for (codec, ext) in
        [(VideoCodec::H264, "mp4"), (VideoCodec::Hevc10, "mp4"), (VideoCodec::Hevc10, "mov"), (VideoCodec::Hevc42210, "mov")]
    {
        let p = out(&format!("full-{codec:?}.{ext}"));
        let s = WriterSettings { full_range: true, ..settings(codec) };
        write(&p, &s, &frames);
        assert_eq!(field(&p, "v:0", "color_range"), "pc", "{codec:?}");
        verify_video(&p, &s, &frames, 32.);
        let v = open_video(&p, 0, OpenOptions::default()).unwrap();
        assert!(v.get(0).unwrap().color.full_range);
        std::fs::remove_file(&p).unwrap();
    }
}
#[test]
fn timing_gaps_and_rates() {
    let _turn = encoder();
    if !have_ffmpeg() {
        return;
    }
    for rate in [(24000, 1001), (25, 1), (60000, 1001), (120, 1)] {
        let p = out(&format!("rate-{}-{}.mp4", rate.0, rate.1));
        let s = WriterSettings { rate: FrameRate::new(rate.0, rate.1), ..settings(VideoCodec::H264) };
        let frames: Vec<i64> = (0..30).collect();
        write(&p, &s, &frames);
        verify_video(&p, &s, &frames, 30.);
        assert_eq!(field(&p, "v:0", "r_frame_rate"), format!("{}/{}", rate.0, rate.1));
        std::fs::remove_file(&p).unwrap();
    }
    // dropped frames keep their time; a late start is an empty edit
    for (name, frames) in [("gap", vec![0i64, 1, 2, 10, 11, 12, 30]), ("late", vec![5i64, 6, 7, 8])] {
        let p = out(&format!("{name}.mov"));
        let s = settings(VideoCodec::Prores422);
        write(&p, &s, &frames);
        verify_video(&p, &s, &frames, 36.);
        // players see where the picture starts and ends
        let get = |k: &str| -> f64 { ffprobe(&p, &["-show_entries", &format!("format={k}"), "-of", "default=nw=1:nk=1"]).parse().unwrap() };
        let (a, b) = (get("start_time"), get("start_time") + get("duration"));
        assert!(
            (a - s.rate.from_frame(frames[0]).secs()).abs() < 1e-3
                && (b - s.rate.from_frame(frames.last().unwrap() + 1).secs()).abs() < 1e-3,
            "{name}: {a}..{b}"
        );
        std::fs::remove_file(&p).unwrap();
    }
}
#[test]
fn a_movie_says_which_picture_its_photo_is() {
    use pn_media::moving_photo::{PAIR, STILL};
    let _turn = encoder();
    let p = out("moving-photo.mov");
    let s = WriterSettings { metadata: vec![(PAIR.into(), "2E04FF65-7958-283F-CAA9-037075C5FB35".into()), (STILL.into(), "0.2".into())], ..settings(VideoCodec::H264) };
    write(&p, &s, &(0..10).collect::<Vec<_>>());
    let b = std::fs::read(&p).unwrap();
    let at = |what: &[u8]| b.windows(what.len()).filter(|w| *w == what).count();
    // the pair is said of the movie; the moment in a track of its own, and nowhere else
    assert_eq!((at(b"2E04FF65-7958-283F-CAA9-037075C5FB35"), at(PAIR.as_bytes()), at(STILL.as_bytes()), at(b"mebx")), (1, 1, 1, 1));
    assert_eq!(probe(&p).unwrap().video[0].frames, 10);
    std::fs::remove_file(&p).unwrap();
}
#[test]
fn timecode_and_metadata() {
    let _turn = encoder();
    if !have_ffmpeg() {
        return;
    }
    let frames: Vec<i64> = (0..10).collect();
    for (ext, codec) in [("mov", VideoCodec::Prores422), ("mov", VideoCodec::Hevc10), ("mp4", VideoCodec::H264)] {
        for (rate, drop, frame, want) in [
            ((30000, 1001), true, 107892, "01:00:00;00"),
            ((25, 1), false, 90000 + 37, "01:00:01:12"),
            ((24000, 1001), false, 86400, "01:00:00:00"),
            ((60000, 1001), true, 215784, "01:00:00;00"),
        ] {
            let p = out(&format!("tc-{codec:?}-{}-{drop}.{ext}", rate.0));
            let s = WriterSettings {
                rate: FrameRate::new(rate.0, rate.1),
                start_timecode: Some(frame),
                drop_frame: drop,
                metadata: vec![("title".into(), "Läufer 跑者".into()), ("com.apple.quicktime.software".into(), "Pounce 1.0".into())],
                ..settings(codec)
            };
            write(&p, &s, &frames);
            let tags = ffprobe(&p, &["-show_entries", "format_tags:stream_tags", "-of", "default=nw=1"]);
            assert!(tags.contains(&format!("TAG:timecode={want}")), "{ext} {rate:?}:\n{tags}");
            assert!(tags.contains("Läufer 跑者") && tags.contains("Pounce 1.0"), "{tags}");
            let m = probe(&p).unwrap();
            assert_eq!((m.start_tc, m.drop_frame, m.tc_rate), (Some(frame), drop, Some(s.rate)), "{ext} {rate:?}");
            assert_eq!(m.video[0].frames, 10);
            std::fs::remove_file(&p).unwrap();
        }
    }
}
/// Decoded audio as ffmpeg presents it.
fn audio(p: &Path, rate: u32, ch: u32) -> Vec<f32> {
    let o = run(
        "ffmpeg",
        &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:a:0", "-f", "f32le", "-ar", &rate.to_string(), "-ac", &ch.to_string(), "-"],
    );
    o.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}
#[test]
fn audio_is_aligned_to_the_sample() {
    let _turn = encoder();
    if !have_ffmpeg() {
        return;
    }
    let frames: Vec<i64> = (0..75).collect();
    for (k, (codec, ext, name)) in [
        (AudioCodec::Pcm16, "mov", "pcm_s16le"),
        (AudioCodec::Pcm24, "mov", "pcm_s24le"),
        (AudioCodec::Pcm32f, "mov", "pcm_f32le"),
        (AudioCodec::Aac, "mov", "aac"),
        (AudioCodec::Aac, "mp4", "aac"),
        (AudioCodec::Alac, "mov", "alac"),
        (AudioCodec::Alac, "mp4", "alac"),
        (AudioCodec::Pcm16, "mp4", "pcm_s16le"),
        (AudioCodec::Pcm24, "mp4", "pcm_s24le"),
        (AudioCodec::Pcm32f, "mp4", "pcm_f32le"),
    ]
    .into_iter()
    .enumerate()
    {
        // one layout each: every one of them is a session of the hardware encoder
        for (rate, ch) in [[(48000u32, 2u32), (44100, 1), (48000, 6)][k % 3]] {
            let p = out(&format!("a-{codec:?}-{rate}-{ch}.{ext}"));
            let s = WriterSettings {
                audio: codec,
                audio_rate: rate,
                audio_channels: ch,
                audio_bitrate: if ch == 1 {
                    128_000
                } else if ch == 6 {
                    512_000
                } else {
                    256_000
                },
                rate: FrameRate::new(25, 1),
                ..settings(VideoCodec::H264)
            };
            write(&p, &s, &frames);
            let what = format!("{codec:?} {rate} Hz {ch} ch .{ext}");
            assert_eq!(field(&p, "a:0", "codec_name"), name, "{what}");
            assert_eq!((field(&p, "a:0", "sample_rate"), field(&p, "a:0", "channels")), (rate.to_string(), ch.to_string()), "{what}");
            let want = tone(rate, ch as usize, 3 * rate as usize);
            let got = audio(&p, rate, ch);
            // ffmpeg does not trim the padding of the last AAC packet in every case; everything before must be there
            assert!(
                got.len() >= want.len() && got.len() - want.len() <= 2048 * ch as usize,
                "{what}: {} of {} samples",
                got.len(),
                want.len()
            );
            let tol = match codec {
                AudioCodec::Pcm16 => 1.01 / 65536.,
                AudioCodec::Pcm24 | AudioCodec::Alac => 1.01 / 16_777_216.,
                AudioCodec::Pcm32f => 0.,
                _ => 0.12,
            };
            let worst = want.iter().zip(&got).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            if codec != AudioCodec::Aac {
                assert!(worst <= tol, "{what}: error {worst}")
            } else {
                // the click must come out at its own sample
                let c = 0;
                let at =
                    |d: &[f32]| (500..2000).max_by(|a, b| d[a * ch as usize + c].abs().total_cmp(&d[b * ch as usize + c].abs())).unwrap();
                assert_eq!(at(&got), at(&want), "{what}");
                for c in (0..ch as usize).filter(|c| !(ch == 6 && *c == 3)) {
                    // (the low-frequency channel is band limited by the format)
                    let (mut e, mut p) = (0f64, 0f64);
                    for i in (c..want.len()).step_by(ch as usize) {
                        e += ((want[i] - got[i]) as f64).powi(2);
                        p += (want[i] as f64).powi(2)
                    }
                    assert!(10. * (p / e).log10() > 12., "{what}: channel {c} {:.1} dB", 10. * (p / e).log10());
                }
            }
            let v: f64 = field(&p, "a:0", "duration").parse().unwrap();
            assert!((v - 3.0).abs() < 1.5 / rate as f64 + 1e-3, "{what}: duration {v}");
            assert_eq!(field(&p, "v:0", "nb_frames"), "75");
            std::fs::remove_file(&p).unwrap();
        }
    }
}
#[test]
fn audio_after_all_video_does_not_deadlock() {
    let _turn = encoder();
    let p = out("late-audio.mov");
    let s = WriterSettings { audio: AudioCodec::Pcm24, rate: FrameRate::new(25, 1), ..settings(VideoCodec::Prores422) };
    let mut w = create_writer(&p, &s).unwrap();
    for n in 0..200 {
        let mut pb = w.pixel_buffer().unwrap();
        if n < 3 {
            fill(&mut pb, n)
        }
        w.append_video(n, pb.freeze()).unwrap()
    }
    w.append_audio(&tone(48000, 2, 8 * 48000)).unwrap();
    w.finish().unwrap();
    let mut w = create_writer(&p, &s).unwrap();
    w.append_audio(&tone(48000, 2, 8 * 48000)).unwrap();
    for n in 0..200 {
        w.append_video(n, w.pixel_buffer().unwrap().freeze()).unwrap()
    }
    w.finish().unwrap();
    std::fs::remove_file(&p).unwrap();
}
#[test]
fn large_files_spill_and_keep_faststart() {
    let _turn = encoder();
    if !have_ffmpeg() {
        return;
    }
    for (fast, frames) in [(true, 100i64), (false, 100)] {
        let p = out(&format!("large-{fast}.mov"));
        let s =
            WriterSettings { width: 1920, height: 1080, faststart: fast, audio: AudioCodec::Pcm24, ..settings(VideoCodec::Prores4444Xq) };
        let mut w = create_writer(&p, &s).unwrap();
        for n in 0..frames {
            let mut pb = w.pixel_buffer().unwrap();
            fill(&mut pb, n);
            w.append_video(n, pb.freeze()).unwrap();
            w.append_audio(&vec![0.1; 1600 * 2]).unwrap()
        }
        let size = w.finish().unwrap();
        assert!(size > 40 << 20, "{size}");
        let b = boxes(&p);
        assert_eq!(b.iter().position(|x| x == "moov") < b.iter().position(|x| x == "mdat"), fast, "{b:?}");
        assert_eq!(reference(&p), (0..frames).collect::<Vec<_>>());
        std::fs::remove_file(&p).unwrap();
    }
}
#[test]
fn cancel_and_errors() {
    let _turn = encoder();
    let p = out("cancel.mov");
    let s = WriterSettings { audio: AudioCodec::Aac, ..settings(VideoCodec::Hevc10) };
    for k in 0..2 {
        let mut w = create_writer(&p, &s).unwrap();
        for n in 0..30 {
            w.append_video(n, w.pixel_buffer().unwrap().freeze()).unwrap()
        }
        w.append_audio(&[0.0; 4096]).unwrap();
        if k % 2 == 0 {
            w.cancel()
        } else {
            drop(w)
        }
        assert!(!p.exists());
        assert_eq!(leftovers(&p), 0);
    }
    // an existing file survives a failed export
    std::fs::write(&p, b"precious").unwrap();
    let w = create_writer(&p, &s).unwrap();
    assert!(w.finish().is_err(), "a movie without frames");
    assert_eq!(std::fs::read(&p).unwrap(), b"precious");
    std::fs::remove_file(&p).unwrap();
    let msg = |p: &str, s: WriterSettings| format!("{:#}", create_writer(Path::new(p), &s).err().expect("must fail"));
    assert!(msg("/tmp/x.mp4", settings(VideoCodec::Prores422)).contains(".mov"));
    assert!(msg("/tmp/x.avi", settings(VideoCodec::H264)).contains("unknown movie extension"));
    assert!(msg("/nonexistent/x.mov", settings(VideoCodec::H264)).contains("/nonexistent/x.mov"));
    assert!(msg("/tmp/x.mov", WriterSettings { width: 641, ..settings(VideoCodec::H264) }).contains("even"));
    assert!(
        msg("/tmp/x.mov", WriterSettings { drop_frame: true, rate: FrameRate::new(25, 1), ..settings(VideoCodec::H264) })
            .contains("drop-frame")
    );
    let p = out("order.mov");
    let mut w = create_writer(&p, &settings(VideoCodec::H264)).unwrap();
    w.append_video(3, w.pixel_buffer().unwrap().freeze()).unwrap();
    assert!(w.append_video(3, w.pixel_buffer().unwrap().freeze()).is_err());
    let e = format!("{:#}", w.append_video(4, PixelBuffer::new(64, 64, pn_gpu::fourcc(b"BGRA")).unwrap().freeze()).err().unwrap());
    assert!(e.contains("expected") && e.contains("BGRA"), "{e}");
    // a buffer that is still inside the encoder cannot be submitted again
    let pb = w.pixel_buffer().unwrap().freeze();
    w.append_video(5, pb.clone()).unwrap();
    let e = format!("{:#}", w.append_video(6, pb).err().unwrap());
    assert!(e.contains("still being encoded"), "{e}");
    assert!(w.append_audio(&[0.0]).is_err());
    w.cancel();
}
