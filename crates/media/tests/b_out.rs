//! AV1, VP9 and Opus, WebM, MKV and HLS: other programs read what was written, decode it close to what went in, and find the tags, the times and the ends. No
//! hardware encoder is used here: the processor encodes, and H.264 and HEVC are taken over from what x264 and x265 made.
mod common;
use common::*;
use pn_base::{FrameRate, Time};
use pn_media::*;
use std::path::{Path, PathBuf};

fn out(name: &str) -> PathBuf {
    let d = dir().join("b_out");
    if name == "given_up" {
        return d.join(name);
    }
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(name);
    let _ = std::fs::remove_file(&p);
    // (the segments of an earlier run have no list any more: the next ones would get another name)
    if name.ends_with(".m3u8") {
        let _ = std::fs::remove_dir_all(p.with_extension("hls"));
    }
    p
}
/// Frames of moving colours as another program makes them: every frame, planes after each other.
fn footage(w: u32, h: u32, n: u32, fmt: &str) -> Option<Vec<u8>> {
    let p = make(&format!("b_out_{w}x{h}_{n}_{fmt}.yuv"), |o| {
        let src = format!("testsrc2=s={w}x{h}:r=25,noise=alls=6:allf=t:all_seed=5,trim=end_frame={n},format={fmt}");
        drop(run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-f", "rawvideo", o]));
    })?;
    Some(std::fs::read(p).unwrap())
}
fn fill(w: &dyn MovieWriter, (cw, ch): (usize, usize), frame: &[u8], ten: bool) -> PixelBuffer {
    let mut pb = w.pixel_buffer().unwrap();
    let deep = if ten { 2 } else { 1 };
    let (y, c) = frame.split_at(cw * ch * deep);
    let (u, v) = c.split_at(cw * ch / 4 * deep);
    pb.map_write(0, |d, row| {
        for l in 0..ch {
            let from = &y[l * cw * deep..][..cw * deep];
            match ten {
                false => d[l * row..][..cw].copy_from_slice(from),
                true => d[l * row..][..cw * 2].as_chunks_mut::<2>().0.iter_mut().zip(from.as_chunks::<2>().0).for_each(|(o, v)| *o = (u16::from_le_bytes(*v) << 6).to_le_bytes()),
            }
        }
    })
    .unwrap();
    pb.map_write(1, |d, row| {
        for l in 0..ch / 2 {
            for x in 0..cw / 2 {
                let i = l * cw / 2 + x;
                match ten {
                    false => d[l * row + x * 2..][..2].copy_from_slice(&[u[i], v[i]]),
                    true => {
                        let of = |p: &[u8]| (u16::from_le_bytes([p[i * 2], p[i * 2 + 1]]) << 6).to_le_bytes();
                        d[l * row + x * 4..][..2].copy_from_slice(&of(u));
                        d[l * row + x * 4 + 2..][..2].copy_from_slice(&of(v));
                    }
                }
            }
        }
    })
    .unwrap();
    pb.freeze()
}
const HZ: [f64; 8] = [400.0, 600.0, 800.0, 60.0, 1400.0, 1600.0, 1000.0, 1200.0];
/// Each channel hums, and clicks once (but for the deep one).
fn click(c: usize) -> usize {
    40_000 + 1500 * c
}
fn tone(rate: usize, ch: usize, secs: f64) -> Vec<f32> {
    let hum = |t: usize, c: usize| (t as f64 * HZ[c] * std::f64::consts::TAU / rate as f64).sin() as f32 * 0.1;
    (0..(rate as f64 * secs) as usize * ch).map(|i| hum(i / ch, i % ch) + if i / ch == click(i % ch) && i % ch != 3 { 0.8 } else { 0.0 }).collect()
}
/// Writes a movie of these frames and of tones; its name and length.
fn written(p: &Path, s: &WriterSettings, frames: &[u8], secs: f64) -> (u64, PathBuf) {
    let mut w = create_writer(p, s).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    let ten = matches!(s.codec, VideoCodec::Av1Ten | VideoCodec::Vp9Ten | VideoCodec::Hevc10);
    let (cw, ch) = (s.width as usize, s.height as usize);
    let one = cw * ch * 3 / 2 * if ten { 2 } else { 1 };
    for (i, f) in frames.chunks_exact(one).enumerate() {
        let pb = fill(&*w, (cw, ch), f, ten);
        w.append_video(i as i64, pb).unwrap();
    }
    if s.audio != AudioCodec::None {
        w.append_audio(&tone(s.audio_rate as usize, s.audio_channels as usize, secs)).unwrap();
    }
    w.finish_named().unwrap_or_else(|e| panic!("{}: {e:#}", p.display()))
}
fn base(codec: VideoCodec) -> WriterSettings {
    WriterSettings { codec, width: 640, height: 360, rate: FrameRate::new(25, 1), quality: 0.75, gop_secs: 1.0, primaries: 1, transfer: 1, matrix: 1, audio: AudioCodec::None, audio_rate: 48000, audio_channels: 2, audio_bitrate: 160_000, replace: true, ..Default::default() }
}
fn psnr(a: &[u8], b: &[u8], ten: bool) -> f64 {
    let top = if ten { 1023.0 } else { 255.0 };
    let (mut e, mut n) = (0f64, 0f64);
    if ten {
        for (x, y) in a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0) {
            e += (u16::from_le_bytes(*x) as f64 - u16::from_le_bytes(*y) as f64).powi(2);
            n += 1.0;
        }
    } else {
        for (x, y) in a.iter().zip(b) {
            e += (*x as f64 - *y as f64).powi(2);
            n += 1.0;
        }
    }
    10.0 * (top * top / (e / n).max(1e-9)).log10()
}
fn says(p: &Path, what: &str) -> String {
    ffprobe(p, &["-show_entries", what, "-of", "default=nw=1"])
}
fn decoded(p: &Path, fmt: &str) -> Vec<u8> {
    run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-fps_mode", "passthrough", "-pix_fmt", fmt, "-f", "rawvideo", "-"])
}
#[test]
fn av1_and_vp9_are_decoded_by_others() {
    home();
    let (w, h, n) = (640, 360, 60);
    let (Some(eight), Some(ten)) = (footage(w, h, n, "yuv420p"), footage(w, h, n, "yuv420p10le")) else { return pn_base::skips::missing("ffmpeg") };
    let mut told = vec![];
    for (name, codec, least, more) in [
        ("a8.mp4", VideoCodec::Av1, 38.0, WriterSettings::default()),
        ("a10.mp4", VideoCodec::Av1Ten, 38.0, WriterSettings::default()),
        ("a10.webm", VideoCodec::Av1Ten, 38.0, WriterSettings { audio: AudioCodec::Opus, ..Default::default() }),
        ("a10.mkv", VideoCodec::Av1Ten, 38.0, WriterSettings { audio: AudioCodec::Aac, ..Default::default() }),
        ("a8_rate.mp4", VideoCodec::Av1, 30.0, WriterSettings { bitrate: 1_500_000, audio: AudioCodec::Opus, ..Default::default() }),
        ("a8_constant.mp4", VideoCodec::Av1, 28.0, WriterSettings { bitrate: 1_500_000, constant: true, ..Default::default() }),
        ("a8_intra.mp4", VideoCodec::Av1, 38.0, WriterSettings { all_intra: true, ..Default::default() }),
        ("a8_low.mp4", VideoCodec::Av1, 30.0, WriterSettings { quality: 0.2, ..Default::default() }),
        ("v8.webm", VideoCodec::Vp9, 38.0, WriterSettings { audio: AudioCodec::Opus, ..Default::default() }),
        ("v10.webm", VideoCodec::Vp9Ten, 38.0, WriterSettings { audio: AudioCodec::Opus, ..Default::default() }),
        ("v8.mp4", VideoCodec::Vp9, 38.0, WriterSettings::default()),
        ("v8.mkv", VideoCodec::Vp9, 38.0, WriterSettings { audio: AudioCodec::Pcm24, ..Default::default() }),
        ("v8_rate.webm", VideoCodec::Vp9, 30.0, WriterSettings { bitrate: 1_500_000, audio: AudioCodec::Opus, ..Default::default() }),
        ("v8_constant.webm", VideoCodec::Vp9, 28.0, WriterSettings { bitrate: 1_500_000, constant: true, audio: AudioCodec::Opus, ..Default::default() }),
        ("v8_intra.webm", VideoCodec::Vp9, 38.0, WriterSettings { all_intra: true, audio: AudioCodec::Opus, ..Default::default() }),
    ] {
        let p = out(name);
        let deep = matches!(codec, VideoCodec::Av1Ten | VideoCodec::Vp9Ten);
        let quality = if more.quality != WriterSettings::default().quality { more.quality } else { 0.75 };
        let s = WriterSettings { audio: more.audio, bitrate: more.bitrate, constant: more.constant, all_intra: more.all_intra, quality, ..base(codec) };
        let source = if deep { &ten } else { &eight };
        let (size, got) = written(&p, &s, source, n as f64 / 25.0);
        assert_eq!((got.as_path(), size), (p.as_path(), p.metadata().unwrap().len()), "{name}");
        let fmt = if deep { "yuv420p10le" } else { "yuv420p" };
        let d = decoded(&p, fmt);
        assert_eq!(d.len(), source.len(), "{name}: frames of another decoder");
        let q = psnr(source, &d, deep);
        told.push(format!("{name}: {q:.1} dB, {:.2} Mb/s", size as f64 * 8.0 / 1e6 / (n as f64 / 25.0)));
        assert!(q > least, "{name}: {q:.1} dB");
        let v = says(&p, "stream=codec_name,pix_fmt,color_range,color_space,color_transfer,color_primaries,r_frame_rate,width,height");
        let want = if codec.is_av1() { "av1" } else { "vp9" };
        assert!(v.contains(&format!("codec_name={want}")) && v.contains(&format!("pix_fmt={fmt}")) && v.contains("r_frame_rate=25/1"), "{name}: {v}");
        assert!(v.contains("color_range=tv") && v.contains("color_space=bt709") && v.contains("color_transfer=bt709") && v.contains("color_primaries=bt709"), "{name}: {v}");
        // every frame in its place, and the key frames where they were asked for
        let pts: Vec<f64> = ffprobe(&p, &["-select_streams", "v", "-show_entries", "frame=pts_time", "-of", "csv=p=0"]).lines().filter_map(|l| l.trim_end_matches(',').parse().ok()).collect();
        assert_eq!(pts.len(), n as usize, "{name}");
        assert!(pts.iter().enumerate().all(|(i, t)| (t - i as f64 / 25.0).abs() < 0.0006), "{name}: {pts:?}");
        let keys = ffprobe(&p, &["-select_streams", "v", "-show_entries", "packet=flags", "-of", "csv=p=0"]).lines().filter(|l| l.contains('K')).count();
        assert!(if s.all_intra { keys == n as usize } else { (3..=6).contains(&keys) }, "{name}: {keys} key frames");
        if s.bitrate > 0 {
            let rate = size as f64 * 8.0 / (n as f64 / 25.0);
            assert!((0.5..1.7).contains(&(rate / s.bitrate as f64)), "{name}: {rate:.0}");
        }
        // and Pounce itself reads it
        let i = probe(&p).unwrap();
        assert_eq!((i.video[0].codec.as_str(), i.video[0].frames, i.video[0].bit_depth, i.video[0].rate), (want, n as i64, if deep { 10 } else { 8 }, FrameRate::new(25, 1)), "{name}");
        let src = open_video(&p, 0, OpenOptions::default()).unwrap();
        for k in [0, 1, n as i64 / 2, n as i64 - 1] {
            assert!(!src.get(k).unwrap_or_else(|e| panic!("{name} {k}: {e:#}")).concealed, "{name} {k}");
        }
        if s.audio != AudioCodec::None {
            let a = says(&p, "stream=codec_name,sample_rate,channels");
            let c = match s.audio { AudioCodec::Opus => "opus", AudioCodec::Aac => "aac", _ => "pcm_s24le" };
            assert!(a.contains(&format!("codec_name={c}")) && a.contains("sample_rate=48000") && a.contains("channels=2"), "{name}: {a}");
            in_tune(&p, 2, n as f64 / 25.0);
        }
    }
    println!("{}", told.join("\n"));
    // macOS reads AV1 where the chip does, and Opus
    if decoders().iter().any(|d| d.codec == "AV1" && d.by == "hardware") {
        let there = |n: &str| out("none").with_file_name(n);
        match as_macos_reads(&[&there("a8.mp4"), &there("a10.mp4"), &there("a8_rate.mp4")]) {
            Some(r) => assert_eq!(r, [(60, click(0) as i64); 3]),
            None => println!("no swift here"),
        }
    }
}
/// What another program and Pounce hear is the tone of each channel, from the first sample on and as long as it was.
fn in_tune(p: &Path, ch: usize, secs: f64) {
    let want = tone(48000, ch, secs);
    let a = open_audio(p, 0, 48000).unwrap();
    a.wait_ready(a.frames()).unwrap();
    assert_eq!((a.frames(), a.channels() as usize), ((want.len() / ch) as i64, ch), "{}", p.display());
    let mut mine = vec![0.0; want.len()];
    a.read(0, &mut mine);
    let mut other: Vec<f32> = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:a:0", "-f", "f32le", "-"]).as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
    // (ffmpeg hands out what is before the first sound of AAC in Matroska, with times before 0)
    let before = other.len().saturating_sub(want.len()) / ch;
    if p.extension().is_some_and(|e| e == "mkv") && before >= 2112 {
        other.drain(..2112 * ch);
    }
    assert!((other.len() as i64 - want.len() as i64).abs() <= 1024 * ch as i64, "{}: {} samples, {} wanted", p.display(), other.len() / ch, want.len() / ch);
    // (ffmpeg has the places behind before those beside)
    let place = |c: usize| if ch == 8 { [0, 1, 2, 3, 6, 7, 4, 5][c] } else { c };
    for c in 0..ch {
        for (name, x, of) in [("Pounce", &mine, c), ("ffmpeg", &other, place(c))] {
            let what = format!("{}: channel {c} of {name}", p.display());
            let of = |t: usize| x[t * ch + of] as f64;
            let level = |f: f64| {
                let (a, b) = (60_000..100_000.min(want.len() / ch - 4800)).fold((0.0, 0.0), |(a, b), t| {
                    let w = t as f64 * f * std::f64::consts::TAU / 48000.0;
                    (a + of(t) * w.cos(), b + of(t) * w.sin())
                });
                2.0 * (a * a + b * b).sqrt() / (100_000.min(want.len() / ch - 4800) - 60_000) as f64
            };
            let own = level(HZ[c]);
            assert!((0.07..0.13).contains(&own), "{what}: {own}");
            for k in (0..ch).filter(|k| *k != c) {
                assert!(level(HZ[k]) < 0.01, "{what}: hums as {k}");
            }
            if c != 3 {
                let best = (click(c) - 700..click(c) + 700).max_by(|a, b| of(*a).abs().total_cmp(&of(*b).abs())).unwrap();
                assert_eq!(best, click(c), "{what}");
            }
        }
    }
}
#[test]
fn opus_of_every_number_of_channels() {
    home();
    let Some(f) = footage(640, 360, 60, "yuv420p") else { return pn_base::skips::missing("ffmpeg") };
    for ch in [1u32, 2, 6, 8] {
        for ext in ["mp4", "mkv", "webm"] {
            let p = out(&format!("o{ch}.{ext}"));
            let s = WriterSettings { audio: AudioCodec::Opus, audio_channels: ch, audio_bitrate: 96_000 * ch, quality: 0.2, ..base(VideoCodec::Av1) };
            written(&p, &s, &f, 2.4);
            let a = says(&p, "stream=codec_name,channels,channel_layout");
            let layout = ["", "mono", "stereo", "", "", "", "5.1", "", "7.1"][ch as usize];
            assert!(a.contains("codec_name=opus") && a.contains(&format!("channels={ch}")) && a.contains(&format!("channel_layout={layout}")), "{ch} {ext}: {a}");
            in_tune(&p, ch as usize, 2.4);
        }
    }
    for (rate, ch) in [(44100, 2), (48000, 3)] {
        let s = WriterSettings { audio: AudioCodec::Opus, audio_rate: rate, audio_channels: ch, ..base(VideoCodec::Av1) };
        let e = create_writer(&out("bad.mp4"), &s).err().expect("no such Opus");
        assert!(format!("{e:#}").contains("Opus"), "{e:#}");
    }
}
/// HDR10 and HLG: what decoders and players are told, in the container and in the stream, also when the light was measured at the end.
#[test]
fn hdr_is_told() {
    home();
    let Some(f) = footage(640, 360, 60, "yuv420p10le") else { return pn_base::skips::missing("ffmpeg") };
    for (name, codec, transfer) in [("h.mp4", VideoCodec::Av1Ten, 16u16), ("h.webm", VideoCodec::Av1Ten, 16), ("h.mkv", VideoCodec::Av1Ten, 16), ("hv.webm", VideoCodec::Vp9Ten, 16), ("g.mp4", VideoCodec::Av1Ten, 18), ("g.webm", VideoCodec::Vp9Ten, 18)] {
        let p = out(name);
        let s = WriterSettings { primaries: 9, transfer, matrix: 9, master_max: 1000.0, master_min: 0.005, max_cll: 1000.0, max_fall: 400.0, ..base(codec) };
        let mut w = create_writer(&p, &s).unwrap();
        for (i, x) in f.chunks_exact(640 * 360 * 3).enumerate() {
            let pb = fill(&*w, (640, 360), x, true);
            w.append_video(i as i64, pb).unwrap();
        }
        w.set_light(743.0, 211.0).unwrap();
        w.finish().unwrap();
        let v = says(&p, "stream=color_space,color_transfer,color_primaries");
        assert!(v.contains("color_space=bt2020nc") && v.contains("color_primaries=bt2020") && v.contains(if transfer == 16 { "smpte2084" } else { "arib-std-b67" }), "{name}: {v}");
        let of = |what: &str| run("ffprobe", &["-v", "error", "-select_streams", "v", "-read_intervals", "%+#1", "-show_entries", what, "-of", "json", p.to_str().unwrap()]);
        let container = String::from_utf8(of("stream_side_data")).unwrap();
        if transfer == 16 {
            assert!(container.contains("\"max_content\": 743") && container.contains("\"max_average\": 211"), "{name}: {container}");
            assert!(container.contains("Mastering display metadata"), "{name}: {container}");
            // (VP9 has no place for it in its stream)
            if codec.is_av1() {
                // (alone: a reader gives what the container says to every picture)
                let bare = p.with_extension(format!("{}.obu", name.len()));
                run("ffmpeg", &["-v", "error", "-y", "-i", p.to_str().unwrap(), "-c", "copy", "-f", "obu", bare.to_str().unwrap()]);
                let o = run("ffprobe", &["-v", "error", "-read_intervals", "%+#1", "-show_entries", "frame_side_data", "-of", "json", bare.to_str().unwrap()]);
                let stream = String::from_utf8(o).unwrap();
                assert!(stream.contains("\"max_content\": 743") && stream.contains("\"max_average\": 211") && stream.contains("\"max_luminance\": \"256000/256\"") && stream.contains("\"red_x\": \"44564/65536\""), "{name}: {stream}");
            }
        } else {
            assert!(!container.contains("max_content"), "{name}: {container}");
        }
        let t = probe(&p).unwrap().video[0].tags.clone();
        assert_eq!((t.primaries, t.transfer, t.matrix, t.full_range), (9, transfer, 9, false), "{name}");
        if transfer == 16 {
            assert_eq!((t.max_cll, t.max_fall), (743.0, 211.0), "{name}");
        }
    }
    // full range
    for (name, codec) in [("f.mp4", VideoCodec::Av1), ("f.webm", VideoCodec::Vp9)] {
        let Some(f) = footage(640, 360, 60, "yuv420p") else { return };
        let p = out(name);
        written(&p, &WriterSettings { full_range: true, ..base(codec) }, &f, 0.0);
        assert!(says(&p, "stream=color_range").contains("pc") && probe(&p).unwrap().video[0].tags.full_range, "{name}");
    }
}
/// What another program made of H.264 and HEVC, taken over as it is.
fn taken_over(p: &Path, from: &Path, s: &WriterSettings, secs: f64) -> (u64, PathBuf) {
    let c = Copyable::open(from, 0).unwrap();
    let s = WriterSettings { codec: c.codec, width: c.width, height: c.height, rate: c.rate(), copies: true, ..s.clone() };
    let mut w = create_writer(p, &s).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    let (a, b) = c.whole(0, c.frames()).unwrap();
    assert_eq!((a, b), (0, c.frames()));
    for x in c.packets(0, c.frames(), 0).unwrap() {
        w.append_packet(x).unwrap();
    }
    if s.audio != AudioCodec::None {
        w.append_audio(&tone(48000, 2, secs)).unwrap();
    }
    w.finish_named().unwrap()
}
fn x26(name: &str, args: &str) -> Option<PathBuf> {
    make(name, |o| {
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30000/1001,trim=end_frame=400", "-threads", "4"];
        a.extend(args.split(' '));
        a.push(o);
        drop(run("ffmpeg", &a));
    })
}
const X264: &str = "-c:v libx264 -preset ultrafast -bf 2 -g 60 -keyint_min 60 -sc_threshold 0 -x264-params open-gop=0 -pix_fmt yuv420p";
const X265: &str = "-c:v libx265 -preset ultrafast -x265-params keyint=60:min-keyint=60:open-gop=0:scenecut=0:bframes=2:pools=4:log-level=error -tag:v hvc1 -pix_fmt yuv420p10le";
#[test]
fn h264_and_hevc_in_mkv() {
    home();
    let secs = 400.0 * 1001.0 / 30000.0;
    let subtitles = vec![TextTrack { language: "zh-Hans".into(), cues: vec![(Time::from_secs(1.0), Time::from_secs(2.5), "你好，世界".into()), (Time::from_secs(4.0), Time::from_secs(5.0), "two\nlines".into())] }, TextTrack { language: "en".into(), cues: vec![(Time::from_secs(0.5), Time::from_secs(1.5), "Hello".into())] }];
    for (name, from, args, audio) in [("t264.mkv", "b_out_264.mp4", X264, AudioCodec::Aac), ("t265.mkv", "b_out_265.mp4", X265, AudioCodec::Opus), ("t264_pcm.mkv", "b_out_264.mp4", X264, AudioCodec::Pcm16), ("t265_alac.mkv", "b_out_265.mp4", X265, AudioCodec::Alac), ("t264_f32.mkv", "b_out_264.mp4", X264, AudioCodec::Pcm32f)] {
        let Some(from) = x26(from, args) else { return pn_base::skips::missing("ffmpeg") };
        let p = out(name);
        let s = WriterSettings {
            audio,
            subtitles: subtitles.clone(),
            chapters: vec![(Time::ZERO, "Opening".into()), (Time::from_secs(6.0), "第二章".into())],
            metadata: vec![("title".into(), "A film".into()), ("com.apple.quicktime.author".into(), "Somebody".into())],
            start_timecode: Some(107_892),
            drop_frame: true,
            streams: vec![StreamLabel { name: "Main".into(), language: "eng".into(), ..Default::default() }],
            ..base(VideoCodec::H264)
        };
        taken_over(&p, &from, &s, secs);
        // every picture and its time
        let frames = |p: &Path| run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-f", "framemd5", "-"]);
        let sums = |p: &Path| String::from_utf8(frames(p)).unwrap().lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect::<Vec<_>>();
        assert_eq!(sums(&p), sums(&from), "{name}");
        let i = probe(&p).unwrap();
        assert_eq!((i.video[0].frames, i.video[0].rate, i.container.as_str()), (400, FrameRate::new(30000, 1001), "mkv"), "{name}");
        // its packets as another demuxer has them: those of the file it came from, in their order
        let packets = |p: &Path, what: &str| ffprobe(p, &["-select_streams", "v", "-show_entries", what, "-of", "csv=p=0"]);
        assert_eq!(packets(&p, "packet=size,flags"), packets(&from, "packet=size,flags"), "{name}");
        let pts: Vec<f64> = packets(&p, "packet=pts_time").lines().filter_map(|l| l.trim_end_matches(',').parse().ok()).collect();
        let want: Vec<f64> = packets(&from, "packet=pts_time").lines().filter_map(|l| l.trim_end_matches(',').parse().ok()).collect();
        assert!(pts.len() == 400 && pts.iter().zip(&want).all(|(a, b)| (a - b).abs() < 0.0011), "{name}");
        // a jump goes by the cues
        let jump = run("ffmpeg", &["-v", "error", "-seek_timestamp", "1", "-ss", "10.02", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-frames:v", "1", "-f", "framemd5", "-"]);
        let same = run("ffmpeg", &["-v", "error", "-seek_timestamp", "1", "-ss", "10.02", "-i", from.to_str().unwrap(), "-map", "0:v:0", "-frames:v", "1", "-f", "framemd5", "-"]);
        let last = |d: &[u8]| String::from_utf8_lossy(d).lines().last().unwrap().rsplit(',').next().unwrap().to_string();
        assert_eq!(last(&jump), last(&same), "{name}");
        in_tune_long(&p, secs);
        let all = String::from_utf8(run("ffprobe", &["-v", "error", "-show_chapters", "-show_streams", "-show_format", "-of", "json", p.to_str().unwrap()])).unwrap();
        for w in ["\"Opening\"", "第二章", "\"title\": \"A film\"", "\"AUTHOR\": \"Somebody\"", "01:00:00;00", "\"codec_name\": \"subrip\"", "\"language\": \"eng\"", "\"title\": \"Main\""] {
            assert!(all.contains(w), "{name}: {w} is not in {all}");
        }
        let words = String::from_utf8(run("ffmpeg", &["-v", "error", "-copyts", "-i", p.to_str().unwrap(), "-map", "0:s:0", "-f", "srt", "-"])).unwrap();
        assert!(words.contains("00:00:01,000 --> 00:00:02,500") && words.contains("你好，世界") && words.contains("two\nlines"), "{name}: {words}");
    }
}
fn in_tune_long(p: &Path, secs: f64) {
    let want = tone(48000, 2, secs);
    let a = open_audio(p, 0, 48000).unwrap();
    a.wait_ready(a.frames()).unwrap();
    assert!((a.frames() - (want.len() / 2) as i64).abs() <= 1, "{}: {} frames, {} wanted", p.display(), a.frames(), want.len() / 2);
    let mut mine = vec![0.0; want.len()];
    a.read(0, &mut mine);
    for c in 0..2 {
        let best = (click(c) - 2500..click(c) + 2500).max_by(|a, b| mine[a * 2 + c].abs().total_cmp(&mine[b * 2 + c].abs())).unwrap();
        assert_eq!(best, click(c), "{}", p.display());
    }
}
/// HLS: another program plays it, the pieces are as long as the movie, each begins with a picture that stands alone, and their times add up.
/// The reader of macOS (AVFoundation, by `swift`): how many pictures it decodes, and at which sample the loudest one of the sound lies. None: no swift here.
fn as_macos_reads(files: &[&Path]) -> Option<Vec<(usize, i64)>> {
    let script = r#"
        import AVFoundation
        // (whoever waits for ever is told)
        DispatchQueue.global().asyncAfter(deadline: .now() + 120) { exit(3) }
        let done = DispatchSemaphore(value: 0)
        Task {
            do {
                for p in CommandLine.arguments.dropFirst() {
                    let a = AVURLAsset(url: URL(fileURLWithPath: p))
                    // (a reader of its own for each: one that has two outputs waits for both to be taken)
                    let r = try AVAssetReader(asset: a)
                    let v = AVAssetReaderTrackOutput(track: try await a.loadTracks(withMediaType: .video)[0], outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange])
                    r.add(v)
                    _ = r.startReading()
                    var n = 0
                    while let b = v.copyNextSampleBuffer() { if CMSampleBufferGetImageBuffer(b) != nil { n += 1 } }
                    let q = try AVAssetReader(asset: a)
                    let s = AVAssetReaderTrackOutput(track: try await a.loadTracks(withMediaType: .audio)[0], outputSettings: [AVFormatIDKey: kAudioFormatLinearPCM, AVLinearPCMBitDepthKey: 32, AVLinearPCMIsFloatKey: true, AVLinearPCMIsNonInterleaved: false, AVLinearPCMIsBigEndianKey: false])
                    q.add(s)
                    _ = q.startReading()
                    var best: (Float, Double) = (0, 0)
                    while let b = s.copyNextSampleBuffer() {
                        let at = CMSampleBufferGetPresentationTimeStamp(b).seconds * 48000
                        var held: CMBlockBuffer?
                        var l = AudioBufferList()
                        CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(b, bufferListSizeNeededOut: nil, bufferListOut: &l, bufferListSize: MemoryLayout<AudioBufferList>.size, blockBufferAllocator: nil, blockBufferMemoryAllocator: nil, flags: 0, blockBufferOut: &held)
                        let ch = Int(l.mBuffers.mNumberChannels)
                        let f = l.mBuffers.mData!.assumingMemoryBound(to: Float.self)
                        for i in 0..<CMSampleBufferGetNumSamples(b) where abs(f[i * ch]) > best.0 { best = (abs(f[i * ch]), at + Double(i)) }
                    }
                    print(n, Int(best.1.rounded()))
                }
                exit(0)
            } catch {
                print(error)
                exit(1)
            }
        }
        done.wait()
"#;
    let f = files[0].with_extension("swift");
    std::fs::write(&f, script).unwrap();
    let o = std::process::Command::new("/usr/bin/swift").arg("-suppress-warnings").arg(&f).args(files).output().ok()?;
    let code = o.status.code();
    assert!(!matches!(code, Some(1 | 3)) || !o.stderr.is_empty(), "{code:?}: {}", String::from_utf8_lossy(&o.stdout));
    if !o.status.success() {
        return None;
    }
    let t = String::from_utf8_lossy(&o.stdout).into_owned();
    Some(t.lines().filter_map(|l| l.split_once(' ')).map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).collect())
}
#[test]
fn hls_adds_up() {
    home();
    let secs = 400.0 * 1001.0 / 30000.0;
    let mut kinds: Vec<(String, PathBuf, f64, i64, Vec<String>)> = vec![];
    for (name, from, args, codec) in [("l264.m3u8", "b_out_264.mp4", X264, "avc1.42C01E"), ("l265.m3u8", "b_out_265.mp4", X265, "hvc1.2.4.L63")] {
        let Some(from) = x26(from, args) else { return pn_base::skips::missing("ffmpeg") };
        let p = out(name);
        let (_, got) = taken_over(&p, &from, &WriterSettings { audio: AudioCodec::Aac, ..base(VideoCodec::H264) }, secs);
        assert_eq!(got, p);
        let sums = |p: &Path| String::from_utf8(run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-f", "framemd5", "-"])).unwrap().lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect::<Vec<_>>();
        assert_eq!(sums(&p), sums(&from), "{name}");
        kinds.push((name.into(), p, secs, 400, vec![codec[..4].to_string()]));
    }
    let Some(f) = footage(640, 360, 200, "yuv420p10le") else { return };
    let p = out("la1.m3u8");
    written(&p, &WriterSettings { audio: AudioCodec::Aac, quality: 0.3, primaries: 9, transfer: 16, matrix: 9, ..base(VideoCodec::Av1Ten) }, &f, 8.0);
    assert_eq!(decoded(&p, "yuv420p10le").len(), f.len());
    kinds.push(("la1.m3u8".into(), p, 8.0, 200, vec!["av01.0.".into(), ".10".into(), "VIDEO-RANGE=PQ".into()]));
    for (name, p, secs, frames, words) in kinds {
        let master = std::fs::read_to_string(&p).unwrap();
        let folder = p.with_extension("hls");
        let list = std::fs::read_to_string(folder.join("playlist.m3u8")).unwrap();
        for w in words.iter().map(String::as_str).chain(["#EXTM3U", "RESOLUTION=640x360", "mp4a.40.2", "CODECS=\""]) {
            assert!(master.contains(w), "{name}: {w}: {master}");
        }
        let times: Vec<f64> = list.lines().filter_map(|l| l.strip_prefix("#EXTINF:")?.trim_end_matches(',').parse().ok()).collect();
        let sum: f64 = times.iter().sum();
        assert!((sum - secs).abs() < 1e-5, "{name}: {sum} of {secs}");
        assert!(times.len() >= 2, "{name}: {times:?}");
        let target: f64 = list.lines().find_map(|l| l.strip_prefix("#EXT-X-TARGETDURATION:")).unwrap().parse().unwrap();
        assert!(times.iter().all(|t| t.round() <= target) && list.trim_end().ends_with("#EXT-X-ENDLIST"), "{name}");
        // each segment is decoded by itself behind the header, and all its frames are there
        let mut n = 0;
        let init = std::fs::read(folder.join("init.mp4")).unwrap();
        for (k, t) in times.iter().enumerate() {
            let one = [init.clone(), std::fs::read(folder.join(format!("segment{:05}.m4s", k + 1))).unwrap()].concat();
            let q = out("one.mp4");
            std::fs::write(&q, one).unwrap();
            let count = ffprobe(&q, &["-select_streams", "v", "-count_frames", "-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"]);
            let c: i64 = count.trim().trim_end_matches(',').parse().unwrap_or_else(|_| panic!("{name} {k}: {count}"));
            assert!((c as f64 * secs / frames as f64 - t).abs() < 1e-3, "{name}: segment {k} has {c} frames, {t} s");
            n += c;
        }
        assert_eq!(n, frames, "{name}");
        // nothing is there twice, and nothing is missing between two of them
        let packets = |p: &Path, what: &str| -> Vec<f64> { ffprobe(p, &["-select_streams", what, "-show_entries", "packet=pts_time", "-of", "csv=p=0"]).lines().filter_map(|l| l.trim_end_matches(',').parse().ok()).collect() };
        let list = folder.join("playlist.m3u8");
        assert_eq!(packets(&list, "v").len(), frames as usize, "{name}");
        let sound = packets(&list, "a");
        assert!(sound.len() as f64 * 1024.0 / 48000.0 > secs - 0.03 && sound.windows(2).all(|w| (w[1] - w[0] - 1024.0 / 48000.0).abs() < 1e-3), "{name}: {sound:?}");
        let a: f64 = ffprobe(&p, &["-show_entries", "format=duration", "-of", "csv=p=0"]).trim().parse().unwrap();
        assert!((a - secs).abs() < 0.06, "{name}: {a} of {secs}");
        // what is heard begins with the picture
        let x: Vec<f32> = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:a:0", "-ac", "2", "-f", "f32le", "-"]).as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        let best = (click(0) - 3000..click(0) + 3000).max_by(|a, b| x[a * 2].abs().total_cmp(&x[b * 2].abs())).unwrap();
        println!("{name}: {} segments, the click of {} at {best}", times.len(), click(0));
        assert_eq!(best, click(0), "{name}");
        // and as macOS has it, all segments behind the header
        let q = out(&format!("{name}.whole.mp4"));
        let all = (0..times.len()).flat_map(|k| std::fs::read(folder.join(format!("segment{:05}.m4s", k + 1))).unwrap());
        std::fs::write(&q, init.iter().copied().chain(all).collect::<Vec<u8>>()).unwrap();
        match as_macos_reads(&[&q]) {
            Some(r) => assert_eq!(r, [(frames as usize, click(0) as i64)], "{name}"),
            None => println!("no swift here"),
        }
    }
}
/// What a container does not hold is told before anything is rendered.
#[test]
fn what_cannot_be_is_told() {
    home();
    for (name, s, words) in [
        ("x.webm", WriterSettings { audio: AudioCodec::Aac, ..base(VideoCodec::Av1) }, "Opus"),
        ("x.webm", base(VideoCodec::H264), "AV1 and VP9"),
        ("x.mkv", base(VideoCodec::Prores422), ".mov"),
        ("x.mov", base(VideoCodec::Av1), "AV1 and VP9"),
        ("x.mov", WriterSettings { audio: AudioCodec::Opus, ..base(VideoCodec::Vp9) }, "AV1 and VP9"),
        ("x.m3u8", base(VideoCodec::Vp9), "HLS"),
        ("x.m3u8", WriterSettings { audio: AudioCodec::Opus, ..base(VideoCodec::Av1) }, "AAC"),
        ("x.mp4", WriterSettings { two_passes: true, bitrate: 1_000_000, ..base(VideoCodec::Av1) }, "one pass"),
        ("x.avi", base(VideoCodec::Av1), "unknown movie extension"),
        ("x.mp4", WriterSettings { audio: AudioCodec::Opus, audio_rate: 44100, ..base(VideoCodec::Av1) }, "48 kHz"),
        ("x.mp4", WriterSettings { audio: AudioCodec::Opus, audio_channels: 4, ..base(VideoCodec::Av1) }, "not with 4 channels"),
    ] {
        let p = out(name);
        let e = create_writer(&p, &s).err().unwrap_or_else(|| panic!("{name}: {words}"));
        assert!(format!("{e:#}").contains(words), "{name}: {e:#}");
        assert!(!p.exists());
    }
    // what is given up leaves nothing
    let Some(f) = footage(640, 360, 60, "yuv420p") else { return };
    for name in ["c.webm", "c.mkv", "c.m3u8"] {
        let p = out("given_up").join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let s = WriterSettings { audio: if name == "c.m3u8" { AudioCodec::Aac } else { AudioCodec::Opus }, ..base(VideoCodec::Av1) };
        let mut w = create_writer(&p, &s).unwrap();
        for i in 0..5 {
            let pb = fill(&*w, (640, 360), &f[..640 * 360 * 3 / 2], false);
            w.append_video(i, pb).unwrap();
        }
        w.cancel();
        let left: Vec<String> = std::fs::read_dir(p.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(".part-") || n.starts_with("c.")).collect();
        assert!(left.is_empty(), "{left:?}");
    }
}
/// How fast the processor writes, by hand.
#[test]
#[ignore = "a measurement"]
fn speed_of_writing() {
    home();
    for (w, h, n) in [(1920u32, 1080u32, 120u32), (3840, 2160, 60)] {
        let Some(frames) = footage(w, h, n, "yuv420p10le") else { return };
        for codec in [VideoCodec::Av1Ten, VideoCodec::Vp9Ten] {
            let p = out(&format!("speed_{w}_{codec:?}.mp4"));
            let s = WriterSettings { width: w, height: h, quality: 0.75, audio: AudioCodec::None, ..base(codec) };
            let t = std::time::Instant::now();
            let (size, _) = written(&p, &s, &frames, n as f64 / 25.0);
            let d = decoded(&p, "yuv420p10le");
            println!("{w}x{h} {codec:?}: {:.1} pictures a second, {:.1} Mb/s, {:.1} dB", n as f64 / t.elapsed().as_secs_f64(), size as f64 * 8.0 / 1e6 / (n as f64 / 25.0), psnr(&frames, &d, true));
        }
    }
}
