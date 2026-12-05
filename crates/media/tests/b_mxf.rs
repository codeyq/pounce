//! out-dnx-mxf: movies of VC-3 in MXF, OP1a and OP-Atom, written as a render writes them and read back by Pounce's reader, decoded by
//! `pn_dnx`; sound in sync; nothing that names a maker's codec in the file.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::PathBuf;

fn out(name: &str) -> PathBuf {
    home();
    let d = dir().join("out-mxf");
    std::fs::create_dir_all(&d).unwrap();
    d.join(format!("{}-{name}", std::process::id()))
}
fn settings(codec: VideoCodec, w: u32, h: u32) -> WriterSettings {
    WriterSettings {
        codec,
        width: w,
        height: h,
        rate: FrameRate::new(30000, 1001),
        audio: AudioCodec::Pcm24,
        audio_channels: 2,
        audio_rate: 48000,
        start_timecode: Some(3600 * 30),
        drop_frame: true,
        primaries: 1,
        transfer: 1,
        matrix: 1,
        replace: true,
        ..Default::default()
    }
}
/// Cb and Cr (of 10 bits) of a picture of 4:4:4; others are neutral.
const CB: u16 = 400;
const CR: u16 = 600;
/// A picture whose luma is a ramp from left to right, its level raised by the number of the frame; chroma neutral, of 4:4:4 `CB` and `CR`.
fn picture(w: &dyn MovieWriter, n: i64, deep: bool) -> PixelBuffer {
    let c444 = w.pixel_buffer().unwrap().format() == pn_gpu::fourcc(b"x444");
    let mut pb = w.pixel_buffer().unwrap();
    let (wd, ht) = (pb.width() as usize, pb.height() as usize);
    let level = |x: usize| 32 + (x * 160 / wd) as u32 + n as u32 * 4;
    pb.map_write(0, |d, row| {
        for y in 0..ht {
            for x in 0..wd {
                if deep {
                    d[y * row + 2 * x..][..2].copy_from_slice(&(((level(x) << 2) as u16) << 6).to_le_bytes());
                } else {
                    d[y * row + x] = level(x) as u8;
                }
            }
        }
    })
    .unwrap();
    pb.map_write(1, |d, row| {
        for y in 0..ht {
            for x in 0..if c444 { wd * 2 } else { wd.div_ceil(2) * 2 } {
                if deep {
                    let v = if !c444 { 512 } else if x % 2 == 0 { CB } else { CR };
                    d[y * row + 2 * x..][..2].copy_from_slice(&(v << 6).to_le_bytes());
                } else {
                    d[y * row + x] = 128;
                }
            }
        }
    })
    .unwrap();
    pb.freeze()
}
/// Sound whose every sample is its place (in 1/2^23), left and right apart.
fn sound(from: i64, n: i64) -> Vec<f32> {
    (from..from + n).flat_map(|i| [((i % 4096) as f32) / 8_388_608.0, -(((i % 4096) as f32) / 8_388_608.0)]).collect()
}
fn write(path: &std::path::Path, s: &WriterSettings, frames: i64) -> PathBuf {
    let mut w = create_writer(path, s).unwrap();
    let deep = matches!(s.codec, VideoCodec::DnxhrHqx | VideoCodec::Dnxhr444);
    let mut done = 0i64;
    let until = |n: i64| ((n + 1) as f64 * 48000.0 * 1001.0 / 30000.0) as i64;
    for n in 0..frames {
        // the sound in pieces that are not frames, as the render gives it: a little ahead of the pictures, or behind them
        let to = until(n) + if n % 3 == 1 { -700 } else { 700 };
        let piece = (to - done).max(0);
        w.append_stream(0, &sound(done, piece)).unwrap();
        done += piece;
        let pb = picture(&*w, n, deep);
        w.append_video(n, pb).unwrap();
    }
    let rest = (until(frames - 1) + 700 - done).max(0);
    w.append_stream(0, &sound(done, rest)).unwrap();
    w.finish_named().unwrap().1
}

/// OP1a of 8 and 10 bits, 4:2:2 and 4:4:4: every frame is there in its order, decodes, has its level and its colours; the time code; the sound is
/// as long as the pictures and every sample in its place.
#[test]
fn op1a_comes_back() {
    for (codec, cid) in [(VideoCodec::DnxhrHq, 1272u32), (VideoCodec::DnxhrHqx, 1271), (VideoCodec::Dnxhr444, 1270)] {
        let p = out(&format!("{cid}.mxf"));
        let s = settings(codec, 320, 180);
        let name = write(&p, &s, 15);
        let c = pn_demux::open(&name).unwrap();
        let v = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
        assert_eq!((v.codec.as_str(), v.samples.len()), ("dnxhd", 15));
        // (the descriptor says what the pictures are: ST 2019-4, ST 377-1 G.2.21)
        let vd = v.video.as_ref().unwrap();
        assert_eq!((vd.bit_depth, vd.chroma), if cid == 1270 { (10, 444) } else if cid == 1271 { (10, 422) } else { (8, 422) }, "{cid}");
        let r = pn_demux::Reader::open(&name).unwrap();
        for (k, smp) in v.samples.iter().enumerate() {
            let mut b = vec![0u8; smp.size as usize];
            r.read_at(smp.offset, &mut b).unwrap();
            let info = pn_dnx::info(&b).unwrap();
            assert_eq!((info.cid, info.width, info.height), (cid, 320, 180));
            let deep = info.bits > 8;
            let n = if deep { 2 } else { 1 };
            let c444 = cid == 1270;
            assert_eq!(info.chroma, if c444 { pn_dnx::Chroma::C444 } else { pn_dnx::Chroma::C422 }, "{cid}");
            let cs = if c444 { 640 * n } else { 320 * n };
            let (mut y, mut ch) = (vec![0u8; 320 * 180 * n], vec![0u8; cs * 180]);
            let rep = pn_dnx::decode(&b, &mut pn_dnx::Planes { luma: &mut y, luma_stride: 320 * n, chroma: &mut ch, chroma_stride: cs }, 2).unwrap();
            assert!(rep.rows.is_empty() && !rep.color_switch);
            // the middle of the picture has the level of its frame, and its colours
            let at = 90 * 320 + 160;
            let got = if deep { (u16::from_le_bytes([y[2 * at], y[2 * at + 1]]) >> 8) as i64 } else { y[at] as i64 };
            assert!((got - (32 + 80 + 4 * k as i64)).abs() <= 2, "{cid} frame {k}: {got}");
            if c444 {
                let c = |i: usize| (u16::from_le_bytes([ch[90 * cs + 160 * 4 + 2 * i], ch[90 * cs + 160 * 4 + 2 * i + 1]]) >> 6) as i64;
                assert!((c(0) - CB as i64).abs() <= 2 && (c(1) - CR as i64).abs() <= 2, "{cid} frame {k}: Cb {} Cr {}", c(0), c(1));
            }
            assert_eq!(smp.pts, k as i64 * 1001);
        }
        let a = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Audio).unwrap();
        let samples: u64 = a.samples.iter().map(|x| x.dur as u64).sum();
        assert_eq!(samples, (15.0f64 * 48000.0 * 1001.0 / 30000.0) as u64, "{cid}");
        for x in a.samples.iter().step_by(4) {
            let mut b = [0u8; 6];
            r.read_at(x.offset, &mut b).unwrap();
            let left = i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8;
            let right = i32::from_le_bytes([0, b[3], b[4], b[5]]) >> 8;
            assert_eq!((left as i64, right as i64), (x.pts % 4096, -(x.pts % 4096)), "{cid} sample {}", x.pts);
        }
        let tc = c.tracks.iter().find_map(|t| t.timecode).unwrap();
        assert_eq!((tc.0, tc.2), (3600 * 30, true));
        let bytes = std::fs::read(&name).unwrap();
        // the descriptor's horizontal subsampling (ST 377-1 G.2.21, local tag 3302): 1 of 4:4:4, 2 of 4:2:2
        let sub: &[u8] = &[0x33, 0x02, 0, 4, 0, 0, 0, if cid == 1270 { 1 } else { 2 }];
        assert!(bytes.windows(8).any(|w| w == sub), "{cid}: the descriptor's subsampling");
        for brand in [&b"DNx"[..], b"Avid", b"AVdn", b"AVdh"] {
            let wide: Vec<u8> = brand.iter().flat_map(|c| [0, *c]).collect();
            assert!(!bytes.windows(brand.len()).any(|w| w == brand) && !bytes.windows(wide.len()).any(|w| w == wide), "{cid}: {}", String::from_utf8_lossy(brand));
        }
        std::fs::remove_file(&name).unwrap();
    }
}
/// OP-Atom: the pictures in the file that was asked for, every stream of sound in one beside it; all as long as the pictures.
#[test]
fn op_atom_is_a_file_for_each() {
    let p = out("atom.mxf");
    let s = WriterSettings { op_atom: true, ..settings(VideoCodec::DnxhrSq, 256, 144) };
    let name = write(&p, &s, 10);
    let sound = name.with_file_name(format!("{}_A1.mxf", name.file_stem().unwrap().to_string_lossy()));
    let v = pn_demux::open(&name).unwrap();
    let a = pn_demux::open(&sound).unwrap();
    assert_eq!(v.tracks.iter().filter(|t| t.kind == pn_demux::Kind::Audio).count(), 0);
    let vt = v.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    let at = a.tracks.iter().find(|t| t.kind == pn_demux::Kind::Audio).unwrap();
    assert_eq!(vt.samples.len(), 10);
    assert_eq!(at.samples.iter().map(|x| x.dur as u64).sum::<u64>(), (10.0f64 * 48000.0 * 1001.0 / 30000.0) as u64);
    assert!((vt.duration.secs() - at.duration.secs()).abs() < 1.0 / 48000.0);
    std::fs::remove_file(&name).unwrap();
    std::fs::remove_file(&sound).unwrap();
}
/// What MXF and VC-3 do not take is refused before anything is written, with words.
#[test]
fn what_is_not_taken_is_said() {
    let msg = |p: &str, s: WriterSettings| format!("{:#}", create_writer(&out(p), &s).err().expect("must fail"));
    assert!(msg("a.mov", settings(VideoCodec::DnxhrHq, 320, 180)).contains(".mxf"));
    assert!(msg("a.mxf", settings(VideoCodec::H264, 320, 180)).contains("VC-3"));
    assert!(msg("a.mxf", WriterSettings { audio: AudioCodec::Aac, ..settings(VideoCodec::DnxhrHq, 320, 180) }).contains("PCM"));
    assert!(msg("a.mxf", WriterSettings { full_range: true, ..settings(VideoCodec::DnxhrHq, 320, 180) }).contains("video range"));
    assert!(msg("a.mxf", WriterSettings { matrix: 9, ..settings(VideoCodec::DnxhrHq, 1920, 1080) }).contains("BT.709"));
    assert!(msg("a.mxf", WriterSettings { matrix: 0, ..settings(VideoCodec::Dnxhr444, 320, 180) }).contains("BT.709 or BT.2020"));
    assert!(container_problem("mxf", &settings(VideoCodec::DnxhrHq, 320, 180)).is_none());
    // (4:4:4 is of the resolution independent id at 1920 × 1080 too, which knows BT.2020)
    assert!(container_problem("mxf", &WriterSettings { matrix: 9, primaries: 9, ..settings(VideoCodec::Dnxhr444, 1920, 1080) }).is_none());
}
/// Another reader and decoder (ffmpeg, from outside): the same stream, size and number of pictures, every picture of its level, the sound
/// sample by sample. Skipped where ffmpeg is not installed.
#[test]
fn another_program_reads_it() {
    let p = out("other.mxf");
    let name = write(&p, &settings(VideoCodec::DnxhrHq, 320, 180), 15);
    let run = |args: &[&str]| std::process::Command::new(args[0]).args(&args[1..]).output().ok().filter(|o| o.status.success()).map(|o| o.stdout);
    let file = name.to_string_lossy().into_owned();
    let Some(probe) = run(&["ffprobe", "-v", "error", "-count_frames", "-show_entries", "stream=codec_type,codec_name,width,height,nb_read_frames,sample_rate,channels", "-of", "compact", &file]) else {
        std::fs::remove_file(&name).unwrap();
        return pn_base::skips::missing("ffprobe");
    };
    let probe = String::from_utf8_lossy(&probe).into_owned();
    assert!(probe.contains("codec_name=dnxhd") && probe.contains("width=320") && probe.contains("height=180") && probe.contains("nb_read_frames=15"), "{probe}");
    assert!(probe.contains("codec_type=audio") && probe.contains("sample_rate=48000") && probe.contains("channels=2"), "{probe}");
    // (4:2:2 as it is in the file: grey would be stretched to full range)
    let planes = run(&["ffmpeg", "-v", "error", "-i", &file, "-map", "0:v:0", "-f", "rawvideo", "-pix_fmt", "yuv422p", "-"]).expect("ffmpeg decodes the pictures");
    assert_eq!(planes.len(), 320 * 180 * 2 * 15);
    for (k, f) in planes.chunks_exact(320 * 180 * 2).enumerate() {
        let got = f[90 * 320 + 160] as i64;
        assert!((got - (32 + 80 + 4 * k as i64)).abs() <= 2, "frame {k}: {got}");
    }
    let pcm = run(&["ffmpeg", "-v", "error", "-i", &file, "-map", "0:a:0", "-f", "s32le", "-"]).expect("ffmpeg decodes the sound");
    let samples: Vec<i32> = pcm.chunks_exact(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) >> 8).collect();
    assert_eq!(samples.len() / 2, (15.0f64 * 48000.0 * 1001.0 / 30000.0) as usize);
    for (i, s) in samples.chunks_exact(2).enumerate().step_by(97) {
        assert_eq!((s[0] as i64, s[1] as i64), ((i % 4096) as i64, -((i % 4096) as i64)), "sample {i}");
    }
    std::fs::remove_file(&name).unwrap();
}
/// DNxHR 444 to another program (ffmpeg, from outside): Y'CbCr 4:4:4 of 10 bits (not RGB), every picture of its level and its colours.
#[test]
fn another_program_reads_444_as_ycbcr() {
    let p = out("other444.mxf");
    let name = write(&p, &settings(VideoCodec::Dnxhr444, 320, 180), 6);
    let run = |args: &[&str]| std::process::Command::new(args[0]).args(&args[1..]).output().ok().filter(|o| o.status.success()).map(|o| o.stdout);
    let file = name.to_string_lossy().into_owned();
    let Some(probe) = run(&["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name,profile,pix_fmt", "-of", "compact", &file]) else {
        std::fs::remove_file(&name).unwrap();
        return pn_base::skips::missing("ffprobe");
    };
    let probe = String::from_utf8_lossy(&probe).into_owned();
    assert!(probe.contains("codec_name=dnxhd") && probe.contains("profile=DNXHR 444") && probe.contains("pix_fmt=yuv444p10le"), "{probe}");
    let planes = run(&["ffmpeg", "-v", "error", "-timelimit", "60", "-i", &file, "-map", "0:v:0", "-f", "rawvideo", "-pix_fmt", "yuv444p10le", "-"]).expect("ffmpeg decodes the pictures");
    let one = 320 * 180 * 2;
    assert_eq!(planes.len(), one * 3 * 6);
    for (k, f) in planes.chunks_exact(one * 3).enumerate() {
        let at = |plane: usize| u16::from_le_bytes([f[plane * one + 2 * (90 * 320 + 160)], f[plane * one + 2 * (90 * 320 + 160) + 1]]) as i64;
        assert!((at(0) - 4 * (32 + 80 + 4 * k as i64)).abs() <= 6, "frame {k}: {}", at(0));
        assert!((at(1) - CB as i64).abs() <= 2 && (at(2) - CR as i64).abs() <= 2, "frame {k}: Cb {} Cr {}", at(1), at(2));
    }
    std::fs::remove_file(&name).unwrap();
}
