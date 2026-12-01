//! MXF, Matroska/WebM, MPEG-TS and audio files written by ffmpeg, compared with ffprobe.
mod common;
use common::*;

fn a(r: u32, ch: u32) -> String { format!("-f lavfi -i aevalsrc=exprs={}:s={r}:d=2", (0..ch).map(|i| format!("0.1*sin({}*t)", 1000 + i * 200)).collect::<Vec<_>>().join("|")) }
fn run(l: &[(String, String, &str)]) { run_all(&l.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), *c)).collect::<Vec<_>>()) }

#[test]
fn mxf() {
    let v = |rate: &str, size: &str| format!("-f lavfi -i testsrc2=s={size}:r={rate}:d=2");
    let mut l: Vec<(String, String, &str)> = vec![];
    let mut add = |n: &str, a: String, skip: &'static str| l.push((n.into(), a, skip));
    // every position is that of the KLV key; of H.264 ffprobe says the order of decoding (the file has no other), media/b_broadcast looks at what is shown
    let hd = v("25", "1920x1080");
    add("xdcam422.mxf", format!("{hd} {} -c:v mpeg2video -pix_fmt yuv422p -b:v 50M -minrate 50M -maxrate 50M -bufsize 17M -g 12 -bf 2 -c:a pcm_s24le", a(48000, 2)), "tags field adur klv");
    add("xdcam422_ntsc.mxf", format!("{} {} -c:v mpeg2video -pix_fmt yuv422p -b:v 20M -g 15 -bf 2 -c:a pcm_s16le -timecode 01:00:00;02", v("30000/1001", "1280x720"), a(48000, 2)), "tags field adur klv");
    add("xdcam_i.mxf", format!("{hd} {} -c:v mpeg2video -pix_fmt yuv422p -b:v 30M -flags +ildct+ilme -top 1 -g 12 -bf 2 -c:a pcm_s16le", a(48000, 2)), "tags field adur klv");
    add("d10.mxf", format!("{} {} -c:v mpeg2video -r 25 -pix_fmt yuv422p -b:v 30000k -minrate 30000k -maxrate 30000k -bufsize 30000k -rc_init_occupancy 30000k -qmin 2 -qmax 12 -g 1 -flags +ildct+low_delay -top 1 -c:a pcm_s16le -ac 2 -f mxf_d10", v("25", "720x608"), a(48000, 2)), "tags field acodec pcm pos apkt adur arate ach sar klv");
    add("prores.mxf", format!("{} {} -c:v prores_ks -profile:v 3 -pix_fmt yuv422p10le -c:a pcm_s24le -timecode 10:11:12:13", v("24", "1280x720"), a(48000, 2)), "tags adur klv");
    add("prores4444.mxf", format!("{} -c:v prores_ks -profile:v 4 -pix_fmt yuv444p10le", v("24000/1001", "1280x720")), "tags pix klv");
    add("dnxhd.mxf", format!("{hd} {} -t 1 -c:v dnxhd -b:v 120M -pix_fmt yuv422p -c:a pcm_s16le", a(48000, 2)), "tags adur klv");
    add("dnxhr.mxf", format!("{} -t 1 -c:v dnxhd -profile:v dnxhr_hqx -pix_fmt yuv422p10le", v("25", "1280x720")), "tags klv");
    add("avc_intra.mxf", format!("{hd} {} -t 1 -c:v libx264 -preset ultrafast -pix_fmt yuv422p10le -g 1 -c:a pcm_s24le", a(48000, 2)), "tags adur profile klv");
    add("avc_long.mxf", format!("{} {} -c:v libx264 -preset veryfast -threads 1 -pix_fmt yuv422p10le -g 12 -bf 2 -c:a pcm_s24le", v("30000/1001", "1280x720"), a(48000, 2)), "frames tags adur profile klv");
    add("avc_long8.mxf", format!("{} -c:v libx264 -preset veryfast -threads 1 -pix_fmt yuv420p -g 12 -bf 3", v("60000/1001", "640x360")), "frames tags profile klv");
    add("mono8.mxf", format!("{hd} {} -t 1 -map 0 {} -c:v mpeg2video -b:v 10M -c:a pcm_s24le", a(48000, 1), (0..4).map(|_| "-map 1").collect::<Vec<_>>().join(" ")), "tags field adur klv");
    add("opatom_v.mxf", format!("{hd} -t 1 -c:v dnxhd -b:v 120M -pix_fmt yuv422p -f mxf_opatom"), "tags klv");
    add("opatom_a.mxf", format!("{} -c:a pcm_s16le -f mxf_opatom", a(48000, 1)), "adur klv");
    run(&l);
}
/// Private gamma / gamut labels in the picture descriptor (Sony, Canon), patched into an ffmpeg file.
#[test]
fn mxf_log_labels() {
    if !have_ffmpeg() {
        return;
    }
    let p = make("tagged.mxf", "-f lavfi -i testsrc2=s=320x192:r=25:d=0.4 -vf setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709 -c:v mpeg2video -pix_fmt yuv422p -b:v 2M -g 1").unwrap();
    let base = std::fs::read(&p).unwrap();
    let i = pn_demux::probe(&p).unwrap();
    assert_eq!((i.video[0].tags.transfer, i.video[0].tags.primaries, i.video[0].tags.matrix), (1, 1, 1));
    let patch = |gamma: [u8; 8], prim: [u8; 8]| {
        let mut b = base.clone();
        for (tag, v) in [([0x32, 0x10, 0, 16], gamma), ([0x32, 0x19, 0, 16], prim)] {
            let at: Vec<usize> = b.windows(8).enumerate().filter(|(_, w)| w[..4] == tag && w[4..] == [6, 14, 0x2b, 0x34]).map(|x| x.0).collect();
            assert!(!at.is_empty());
            for i in at {
                b[i + 12..i + 20].copy_from_slice(&v);
            }
        }
        let q = dir().join("tagged-patched.mxf");
        std::fs::write(&q, &b).unwrap();
        pn_demux::probe(&q).unwrap()
    };
    for (gamma, prim, id) in [([0x0e, 6, 4, 1, 1, 1, 6, 5], [0x0e, 6, 4, 1, 1, 3, 1, 5], "slog3-sgamut3cine"), ([0x0e, 6, 4, 1, 1, 1, 6, 4], [0x0e, 6, 4, 1, 1, 3, 1, 4], "slog3-sgamut3"), ([0x0e, 6, 4, 1, 1, 1, 5, 8], [0x0e, 6, 4, 1, 1, 3, 1, 3], "slog2-sgamut"), ([0x0e, 0x15, 0, 1, 2, 0, 0, 0], [0x0e, 0x15, 0, 2, 2, 0, 0, 0], "clog2-cgamut"), ([4, 1, 1, 1, 1, 0x0f, 0, 0], [4, 1, 1, 1, 3, 0x0d, 0, 0], "vlog-vgamut"), ([4, 1, 1, 1, 1, 0x0b, 0, 0], [4, 1, 1, 1, 3, 4, 0, 0], "hlg")] {
        let i = patch(gamma, prim);
        assert!(i.color_space == id && i.color_confidence > 0.85, "{id}: {} {} {}", i.color_space, i.color_confidence, i.color_reason);
    }
}
#[test]
fn matroska() {
    let v = |rate: &str, d: &str| format!("-f lavfi -i testsrc2=s=320x180:r={rate}:d={d}");
    let x = "-c:v libx264 -preset veryfast -threads 1 -pix_fmt yuv420p";
    let mut l: Vec<(String, String, &str)> = vec![];
    let mut add = |n: &str, a: String, skip: &'static str| l.push((n.into(), a, skip));
    add("h264.mkv", format!("{} {x} -bf 2 -g 24", v("24000/1001", "3")), "klv block pts_round rate dts");
    add("h264_60.mkv", format!("{} {x} -bf 3 -g 60", v("60000/1001", "3")), "klv block pts_round dts");
    add("h264_open.mkv", format!("{} {x} -x264-params open-gop=1:bframes=3:keyint=12:min-keyint=12:scenecut=0", v("25", "3")), "klv block pts_round dts");
    add("h264_vfr.mkv", format!("{} -vf select=not(eq(mod(n\\,5)\\,3)) -fps_mode vfr {x} -bf 2", v("24", "2")), "klv block pts_round rate dts dur");
    add("hevc10.mkv", format!("{} -c:v libx265 -preset ultrafast -x265-params log-level=error:pools=1:frame-threads=1:keyint=24:bframes=3 -pix_fmt yuv420p10le -color_primaries bt2020 -color_trc smpte2084 -colorspace bt2020nc", v("24", "3")), "klv block pts_round dts");
    add("av1.mkv", format!("{} -c:v libsvtav1 -preset 12 -g 24 -pix_fmt yuv420p10le -svtav1-params lp=1", v("30", "2")), "klv block pts_round dts range");
    add("vp9.webm", format!("{} -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 12 -pix_fmt yuv420p", v("30", "2")), "klv block pts_round dts range tags");
    add("vp8.webm", format!("{} -c:v libvpx -deadline realtime -cpu-used 8 -g 12", v("25", "2")), "klv block pts_round dts range tags");
    add("mjpeg.mkv", format!("{} -c:v mjpeg -pix_fmt yuvj422p", v("25", "1")), "klv block pts_round dts tags");
    add("mpeg2.mkv", format!("{} -c:v mpeg2video -bf 2 -g 12", v("25", "2")), "klv block pts_round dts tags field range");
    add("prores.mkv", format!("{} -c:v prores_ks -profile:v 2 -pix_fmt yuv422p10le", v("25", "1")), "klv block pts_round dts tags size");
    add("ffv1.mkv", format!("{} -c:v ffv1 -pix_fmt yuv422p", v("25", "1")), "klv block pts_round dts tags pix");
    add("av_aac.mkv", format!("{} {} {x} -bf 2 -c:a aac", v("24000/1001", "2"), a(48000, 2)), "klv block pts_round dts adur");
    add("av_opus.webm", format!("{} {} -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 12 -c:a libopus", v("30", "2"), a(48000, 2)), "klv block pts_round dts range tags adur apts");
    add("a_flac.mka", format!("{} -c:a flac", a(48000, 2)), "klv block pts_round adur");
    add("a_pcm.mkv", format!("{} -c:a pcm_s24le", a(48000, 2)), "klv block pts_round adur");
    add("a_pcmbe.mkv", format!("{} -c:a pcm_s16be", a(44100, 1)), "klv block pts_round adur");
    add("a_f32.mkv", format!("{} -c:a pcm_f32le", a(96000, 2)), "klv block pts_round adur");
    add("a_ac3.mkv", format!("{} -c:a ac3", a(48000, 2)), "klv block pts_round adur");
    add("a_mp3.mkv", format!("{} -c:a libmp3lame", a(44100, 2)), "klv block pts_round adur");
    add("a_vorbis.webm", format!("{} -c:a libvorbis", a(48000, 2)), "klv block pts_round adur apts acodec");
    add("sar.mkv", format!("{} -vf setsar=4/3 {x}", v("25", "1")), "klv block pts_round dts");
    add("live.webm", format!("{} -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 12 -live 1", v("30", "2")), "klv block pts_round dts range tags");
    add("cluster.mkv", format!("{} {} {x} -bf 2 -c:a aac -cluster_time_limit 100", v("30000/1001", "4"), a(44100, 2)), "klv block pts_round dts adur");
    run(&l);
}
/// Transport streams: timing against ffprobe, and the gathered elementary stream data against ffmpeg's own demuxer, byte for byte.
#[test]
fn mpegts() {
    if !have_ffmpeg() {
        return;
    }
    let v = |rate: &str, d: &str, size: &str| format!("-f lavfi -i testsrc2=s={size}:r={rate}:d={d}");
    let x = "-c:v libx264 -preset veryfast -threads 1 -pix_fmt yuv420p";
    let mut l: Vec<(String, String, &str)> = vec![];
    let mut add = |n: &str, a: String, skip: &'static str| l.push((n.into(), a, skip));
    add("h264.ts", format!("{} {} {x} -bf 2 -g 12 -c:a aac", v("25", "3", "320x180"), a(48000, 2)), "pos size order dts adur acount apts");
    add("h264_60.ts", format!("{} {x} -bf 3 -g 60", v("60000/1001", "3", "640x360")), "pos size order dts dur pts_round");
    add("h264_open.ts", format!("{} {x} -x264-params open-gop=1:bframes=3:keyint=12:min-keyint=12:scenecut=0", v("24000/1001", "3", "320x180")), "pos size order dts dur pts_round");
    add("h264_ac3.m2ts", format!("{} {} {x} -bf 2 -g 12 -c:a ac3 -f mpegts -mpegts_m2ts_mode 1", v("50", "2", "320x180"), a(48000, 2)), "pos size order dts adur acount apts");
    add("avchd_i.mts", format!("{} {} {x} -flags +ildct+ilme -x264-params tff=1 -bf 2 -g 12 -c:a ac3 -f mpegts -mpegts_m2ts_mode 1", v("25", "2", "640x368"), a(48000, 2)), "pos size order dts adur acount apts");
    add("hevc.ts", format!("{} -c:v libx265 -preset ultrafast -x265-params log-level=error:pools=1:frame-threads=1:keyint=24:bframes=3 -pix_fmt yuv420p10le", v("24", "3", "320x180")), "pos size order dts dur pts_round");
    add("mpeg2.ts", format!("{} {} -c:v mpeg2video -bf 2 -g 12 -b:v 4M -c:a mp2", v("25", "3", "320x192"), a(48000, 2)), "pos size order dts tags field range adur acount apts profile");
    add("mpeg2_ntsc.ts", format!("{} {} -c:v mpeg2video -bf 2 -g 15 -b:v 4M -c:a ac3", v("30000/1001", "3", "320x192"), a(48000, 2)), "pos size order dts tags field range adur acount apts dur pts_round");
    add("eac3.ts", format!("{} {} {x} -g 12 -bf 0 -c:a eac3", v("25", "2", "320x180"), a(48000, 2)), "pos size order dts adur acount apts");
    add("mp3.ts", format!("{} {} {x} -g 12 -bf 0 -c:a libmp3lame", v("25", "2", "320x180"), a(48000, 2)), "pos size order dts adur acount apts");
    add("lpcm.m2ts", format!("{} {} {x} -g 12 -bf 0 -c:a pcm_bluray -f mpegts -mpegts_m2ts_mode 1", v("25", "2", "320x180"), a(48000, 2)), "pos size order dts adur acount apts pcm apkt");
    add("big.ts", format!("{} {} {x} -bf 2 -g 25 -b:v 60M -minrate 60M -maxrate 60M -bufsize 10M -x264-params nal-hrd=cbr -c:a aac", v("25", "8", "1280x720"), a(48000, 2)), "pos size order dts adur acount apts");
    run(&l);
    // byte-exact sample data: concatenated samples must equal ffmpeg's elementary streams
    let dir = dir();
    for (n, map, fmt, whole) in [("h264.ts", "0:v", "h264", true), ("avchd_i.mts", "0:v", "h264", true), ("hevc.ts", "0:v", "hevc", true), ("mpeg2.ts", "0:v", "mpeg2video", true), ("mpeg2.ts", "0:a", "mp2", true), ("h264_ac3.m2ts", "0:a", "ac3", true), ("eac3.ts", "0:a", "eac3", true), ("h264.ts", "0:a", "adts", false), ("big.ts", "0:v", "h264", true), ("big.ts", "0:a", "adts", false)] {
        let es = dir.join(format!("{n}.{fmt}.es"));
        let o = std::process::Command::new("ffmpeg").args(["-y", "-v", "error", "-i"]).arg(dir.join(n)).args(["-map", map, "-c", "copy", "-f", fmt]).arg(&es).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let want = std::fs::read(&es).unwrap();
        let c = pn_demux::open(&dir.join(n)).unwrap();
        let t = c.nth(if map == "0:v" { pn_demux::Kind::Video } else { pn_demux::Kind::Audio }, 0).unwrap();
        let mut got = vec![];
        for s in t.samples.iter() {
            if !whole {
                // ADTS headers are stripped from samples: put a placeholder of the same size in
                got.extend_from_slice(&want[got.len().min(want.len())..(got.len() + 7).min(want.len())]);
            }
            got.extend_from_slice(&c.read_sample(t, s).unwrap());
        }
        assert_eq!(got.len(), want.len(), "{n} {map}");
        assert!(got == want, "{n} {map}: data differs");
        std::fs::remove_file(es).unwrap();
    }
}
#[test]
fn audio_files() {
    let mut l: Vec<(String, String, &str)> = vec![];
    let mut add = |n: &str, a: String, skip: &'static str| l.push((n.into(), a, skip));
    for c in ["pcm_s16le", "pcm_s24le", "pcm_s32le", "pcm_f32le", "pcm_f64le", "pcm_u8", "pcm_mulaw"] {
        add(&format!("{c}.wav"), format!("{} -c:a {c}", a(48000, 2)), "");
    }
    add("rf64.wav", format!("{} -c:a pcm_s24le -rf64 always", a(96000, 8)), "");
    add("w64.w64", format!("{} -c:a pcm_s24le", a(48000, 2)), "");
    for c in ["pcm_s16be", "pcm_s24be", "pcm_s32be", "pcm_s16le", "pcm_f32be"] {
        add(&format!("{c}.aiff"), format!("{} -c:a {c}", a(44100, 2)), "");
    }
    add("pcm.caf", format!("{} -c:a pcm_s24be", a(48000, 2)), "");
    add("pcmf.caf", format!("{} -c:a pcm_f32le", a(48000, 1)), "");
    add("alac.caf", format!("{} -c:a alac", a(48000, 2)), "apts adur acount");
    add("a.flac", format!("{} -c:a flac", a(96000, 2)), "apkt");
    add("cbr.mp3", format!("{} -c:a libmp3lame -b:a 192k", a(44100, 2)), "apkt");
    add("vbr.mp3", format!("{} -c:a libmp3lame -q:a 2", a(48000, 2)), "apkt");
    add("a.aac", format!("{} -c:a aac", a(48000, 2)), "apkt adur");
    run(&l);
    if !have_ffmpeg() {
        return;
    }
    // AAC in CAF and M4A by Apple's encoder: packet table against ffprobe
    let wav = make("pcm_s16le.wav", "").unwrap();
    for (n, f, d) in [("apple_aac.caf", "caff", "aac"), ("apple_alac.caf", "caff", "alac"), ("apple_aac.m4a", "m4af", "aac"), ("apple_he.m4a", "m4af", "aach")] {
        let out = dir().join(n);
        if !out.exists() && !std::process::Command::new("afconvert").args(["-f", f, "-d", d]).arg(&wav).arg(&out).status().is_ok_and(|s| s.success()) {
            continue;
        }
        let e = compare(&out, "apts adur acount apkt");
        assert!(e.is_empty(), "{n}: {e:?}");
        let c = pn_demux::open(&out).unwrap();
        let t = c.nth(pn_demux::Kind::Audio, 0).unwrap();
        assert!((t.duration.secs() - 2.0).abs() < 0.05, "{n}: {}", t.duration.secs());
        let pk = packets(&ffprobe(&out).unwrap(), 0);
        assert_eq!(t.samples.iter().map(|s| (s.offset, s.size)).collect::<Vec<_>>(), pk.iter().map(|p| (p.pos, p.size)).collect::<Vec<_>>(), "{n}");
    }
    // broadcast time reference: 01:00:00 at 48 kHz
    let p = make("bext.wav", &format!("{} -c:a pcm_s24le -write_bext 1 -metadata time_reference=172800000 -metadata origination_date=2026-01-02 -metadata origination_time=03:04:05 -metadata description=Scene%201", a(48000, 2))).unwrap();
    let i = pn_demux::probe(&p).unwrap();
    assert_eq!(i.tc_rate.map(|r| i.start_tc.unwrap() as f64 / r.fps()), Some(3600.0));
    assert_eq!((i.meta["date"].as_str(), i.meta["comment"].as_str(), i.meta["bext.time_reference"].as_str()), ("2026-01-02T03:04:05", "Scene 1", "172800000"));
}
