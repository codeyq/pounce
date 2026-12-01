//! MP4/MOV fixtures written by ffmpeg, compared with ffprobe packet by packet.
mod common;
use common::*;

const V: &str = "-f lavfi -i testsrc2=s=320x180:r=24:d=2";
const X264: &str = "-c:v libx264 -preset veryfast -threads 1";

#[test]
fn video() {
    let v = |rate: &str, d: &str, size: &str| format!("-f lavfi -i testsrc2=s={size}:r={rate}:d={d}");
    let std = v("24", "2", "320x180");
    let ntsc = v("24000/1001", "2", "320x180");
    let p60 = v("60000/1001", "1.5", "320x180");
    let mut l: Vec<(String, String, &str)> = vec![];
    let mut add = |n: &str, a: String, skip: &'static str| l.push((n.into(), a, skip));
    // ---------------------------------------------------------------- H.264
    let x = format!("{X264} -pix_fmt yuv420p");
    add("h264_ip.mp4", format!("{std} {x} -bf 0 -g 12"), "");
    add("h264_b3.mp4", format!("{ntsc} {x} -bf 3 -g 24"), "");
    add("h264_b3_pyr.mov", format!("{p60} {x} -x264-params bframes=8:b-pyramid=normal:keyint=40"), "");
    add("h264_opengop.mp4", format!("{ntsc} {x} -x264-params open-gop=1:bframes=3:keyint=12:min-keyint=12:scenecut=0"), "");
    add("h264_noedit.mp4", format!("{std} {x} -bf 2 -use_editlist 0"), "");
    add("h264_negcts.mp4", format!("{std} {x} -bf 2 -movflags negative_cts_offsets"), "");
    add("h264_negcts.mov", format!("{std} {x} -bf 2 -movflags negative_cts_offsets"), "");
    add("h264_intra422_10.mov", format!("{std} {X264} -pix_fmt yuv422p10le -g 1"), "");
    add("h264_444.mp4", format!("{std} {X264} -pix_fmt yuv444p -g 10"), "");
    add("h264_hi10.mp4", format!("{std} {X264} -pix_fmt yuv420p10le -g 10"), "");
    add("h264_gray.mp4", format!("{std} {X264} -pix_fmt gray -g 10"), "pix");
    add("h264_baseline.mp4", format!("{std} {x} -profile:v baseline"), "");
    add("h264_main.3gp", format!("{std} {x} -profile:v main"), "");
    add("h264_avc3.mp4", format!("{std} {x} -bf 2 -tag:v avc3"), "");
    add("h264_faststart.mp4", format!("{std} {x} -bf 2 -movflags +faststart"), "");
    add("h264_tff.mp4", format!("{} {x} -flags +ildct+ilme -x264-params tff=1 -field_order tt", v("25", "2", "320x192")), "");
    add("h264_bff.mov", format!("{} {x} -flags +ildct+ilme -x264-params bff=1 -field_order bb", v("25", "2", "320x192")), "");
    add("h264_sar.mp4", format!("{std} -vf setsar=4/3 {x}"), "");
    add("h264_sar.mov", format!("{std} -vf setsar=64/45 {x}"), "");
    add("h264_odd.mp4", format!("{} {x}", v("25", "1", "322x182")), "");
    add("h264_vfr.mp4", format!("{std} -vf select=not(eq(mod(n\\,5)\\,3)) -fps_mode vfr {x} -bf 2"), "rate dur");
    add("h264_vfr_ts.mp4", format!("{std} -vf setpts=N/24/TB+0.004*mod(N\\,3)/TB -fps_mode vfr -video_track_timescale 90000 {x} -bf 2"), "rate dur");
    add("h264_ts600.mov", format!("{} {x} -video_track_timescale 600", v("30000/1001", "3", "320x180")), "rate dur pts_round");
    add("h264_ts1000.mp4", format!("{p60} {x} -video_track_timescale 1000"), "rate dur pts_round");
    add("h264_100fps.mp4", format!("{} {x}", v("100", "1", "320x180")), "");
    add("h264_120fps.mov", format!("{} {x}", v("120000/1001", "1", "320x180")), "");
    add("h264_15fps.mp4", format!("{} {x}", v("15", "1", "320x180")), "");
    add("h264_1frame.mp4", format!("{std} -frames:v 1 {x}"), "rate");
    add("h264_full.mp4", format!("{std} -vf scale=out_range=full {X264} -pix_fmt yuvj420p"), "");
    add("h264_709.mov", format!("{std} {x} -color_primaries bt709 -color_trc bt709 -colorspace bt709 -color_range tv -movflags +write_colr"), "");
    add("h264_601.mp4", format!("{std} {x} -color_primaries smpte170m -color_trc smpte170m -colorspace smpte170m -color_range tv"), "");
    // ---------------------------------------------------------------- fragmented
    add("frag_key.mp4", format!("{std} {x} -bf 2 -g 12 -movflags frag_keyframe+empty_moov"), "");
    add("frag_hybrid.mp4", format!("{std} {x} -bf 2 -g 12 -movflags frag_keyframe"), "");
    add("frag_cmaf.mp4", format!("{ntsc} {x} -bf 2 -g 12 -movflags cmaf+frag_keyframe+empty_moov+default_base_moof"), "");
    add("frag_every.mp4", format!("{std} {x} -bf 2 -movflags frag_every_frame+empty_moov+default_base_moof"), "");
    add("frag_delay.mp4", format!("{ntsc} {x} -bf 2 -g 12 -movflags frag_keyframe+delay_moov+default_base_moof"), "");
    add("frag_dash.mp4", format!("{ntsc} {x} -bf 2 -g 12 -movflags dash+frag_keyframe+delay_moov"), "");
    add("frag_negcts.mp4", format!("{std} {x} -bf 2 -g 12 -movflags frag_keyframe+empty_moov+negative_cts_offsets"), "");
    add("frag.mov", format!("{std} {x} -bf 0 -g 12 -movflags frag_keyframe+empty_moov"), "");
    add("frag_av.mp4", format!("{std} -f lavfi -i sine=r=48000:d=2 {x} -bf 2 -g 12 -c:a aac -movflags frag_keyframe+empty_moov"), "");
    add("frag_av_delay.mp4", format!("{std} -f lavfi -i sine=r=48000:d=2 {x} -bf 2 -g 12 -c:a aac -movflags frag_keyframe+delay_moov+default_base_moof"), "adur");
    add("frag.ismv", format!("{std} {x} -bf 2 -g 12"), "rate dur pts_round");
    // ---------------------------------------------------------------- HEVC
    let h = |p: &str| format!("-c:v libx265 -preset ultrafast -x265-params log-level=error:pools=1:frame-threads=1:{p}");
    add("hevc_main.mp4", format!("{std} {} -pix_fmt yuv420p -tag:v hvc1", h("keyint=12:bframes=0")), "");
    add("hevc_main10_b.mp4", format!("{ntsc} {} -pix_fmt yuv420p10le -tag:v hvc1", h("keyint=24:bframes=3:open-gop=0")), "");
    add("hevc_opengop.mp4", format!("{ntsc} {} -pix_fmt yuv420p10le -tag:v hvc1", h("keyint=12:min-keyint=12:scenecut=0:bframes=4:open-gop=1")), "");
    add("hevc_radl.mp4", format!("{ntsc} {} -pix_fmt yuv420p10le -tag:v hvc1", h("keyint=12:min-keyint=12:scenecut=0:bframes=4:open-gop=0:radl=2")), "");
    add("hevc_hev1.mp4", format!("{ntsc} {} -pix_fmt yuv420p10le -tag:v hev1", h("keyint=12:bframes=4")), "");
    add("hevc_422_10.mov", format!("{p60} {} -pix_fmt yuv422p10le -tag:v hvc1", h("keyint=30:bframes=2")), "");
    add("hevc_422_10_intra.mov", format!("{p60} {} -pix_fmt yuv422p10le -tag:v hvc1", h("keyint=1")), "");
    add("hevc_444_8.mp4", format!("{std} {} -pix_fmt yuv444p -tag:v hvc1", h("keyint=12")), "");
    add("hevc_444_12.mp4", format!("{std} {} -pix_fmt yuv444p12le -tag:v hvc1", h("keyint=12")), "");
    add("hevc_420_12.mp4", format!("{std} {} -pix_fmt yuv420p12le -tag:v hvc1", h("keyint=12")), "");
    add("hevc_gray.mp4", format!("{std} {} -pix_fmt gray -tag:v hvc1", h("keyint=12")), "");
    add("hevc_hdr10.mp4", format!("{std} {} -pix_fmt yuv420p10le -tag:v hvc1 -color_primaries bt2020 -color_trc smpte2084 -colorspace bt2020nc -color_range tv", h("keyint=12:repeat-headers=1:hdr10=1:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,50):max-cll=1000,400")), "");
    add("hevc_hlg.mov", format!("{std} {} -pix_fmt yuv420p10le -tag:v hvc1 -color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc -color_range tv", h("keyint=12")), "");
    add("hevc_full.mp4", format!("{std} -vf scale=out_range=full {} -pix_fmt yuv420p10le -tag:v hvc1 -color_range pc", h("keyint=12")), "");
    add("hevc_frag.mp4", format!("{ntsc} {} -pix_fmt yuv420p10le -tag:v hvc1 -movflags frag_keyframe+empty_moov+default_base_moof", h("keyint=12:bframes=3")), "");
    add("hevc_crop.mp4", format!("{} {} -pix_fmt yuv420p -tag:v hvc1", v("25", "1", "322x182"), h("keyint=12")), "");
    // ---------------------------------------------------------------- ProRes and other intra codecs
    for (p, n, pf) in [(0, "proxy", "yuv422p10le"), (1, "lt", "yuv422p10le"), (2, "std", "yuv422p10le"), (3, "hq", "yuv422p10le"), (4, "4444", "yuv444p10le"), (5, "xq", "yuv444p10le")] {
        add(&format!("prores_{n}.mov"), format!("{ntsc} -vf setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709 -c:v prores_ks -profile:v {p} -pix_fmt {pf}"), if p >= 4 { "pix" } else { "" });
    }
    add("prores_alpha.mov", format!("{std} -c:v prores_ks -profile:v 4444 -pix_fmt yuva444p10le"), "pix tags");
    add("prores_tff.mov", format!("{} -c:v prores_ks -profile:v 3 -pix_fmt yuv422p10le -flags +ildct -top 1", v("25", "1", "320x192")), "field tags");
    add("prores_2020.mov", format!("{std} -vf setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc -c:v prores_ks -profile:v 3 -pix_fmt yuv422p10le"), "");
    add("dnxhr_hqx.mov", format!("{std} -vf scale=1280:720 -c:v dnxhd -profile:v dnxhr_hqx -pix_fmt yuv422p10le"), "tags");
    add("dnxhr_sq.mov", format!("{std} -vf scale=1280:720 -c:v dnxhd -profile:v dnxhr_sq -pix_fmt yuv422p"), "tags");
    add("dnxhd.mov", format!("{} -c:v dnxhd -b:v 120M -pix_fmt yuv422p", v("25", "0.4", "1920x1080")), "tags");
    add("mjpeg.mov", format!("{std} -c:v mjpeg -pix_fmt yuvj422p"), "tags");
    add("mjpeg.mp4", format!("{std} -c:v mjpeg -pix_fmt yuvj420p"), "tags");
    add("mpeg2.mov", format!("{std} -c:v mpeg2video -bf 2 -g 12"), "tags field range");
    add("mpeg2.mp4", format!("{} -c:v mpeg2video -bf 2 -g 12 -b:v 4M", v("25", "2", "320x192")), "tags field range");
    add("mpeg2_422_tff.mov", format!("{} -c:v mpeg2video -pix_fmt yuv422p -flags +ildct+ilme -top 1 -bf 2", v("25", "2", "320x192")), "tags field range");
    add("mpeg4.mp4", format!("{std} -c:v mpeg4 -bf 2"), "pix tags");
    add("av1_8.mp4", format!("{std} -c:v libsvtav1 -preset 12 -g 24 -pix_fmt yuv420p -svtav1-params lp=1"), "range");
    add("av1_10.mp4", format!("{ntsc} -c:v libsvtav1 -preset 12 -g 24 -pix_fmt yuv420p10le -svtav1-params lp=1 -color_primaries bt2020 -color_trc smpte2084 -colorspace bt2020nc"), "range");
    add("av1_444.mp4", format!("{std} -t 0.5 -c:v libaom-av1 -cpu-used 8 -pix_fmt yuv444p"), "range");
    add("vp9.mp4", format!("{std} -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 12 -pix_fmt yuv420p"), "tags range");
    add("vp9_10.mp4", format!("{std} -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 12 -pix_fmt yuv420p10le"), "tags range");
    add("v210.mov", format!("{std} -t 0.3 -c:v v210 -pix_fmt yuv422p10le"), "tags");
    add("png.mov", format!("{std} -t 0.3 -c:v png -pix_fmt rgba"), "tags range");
    add("dv.mov", format!("{} -c:v dvvideo -pix_fmt yuv420p", v("25", "0.4", "720x576")), "tags field pix sar");
    add("hap.mov", format!("{std} -t 0.5 -c:v hap"), "tags pix");
    add("cfhd.mov", format!("{std} -t 0.5 -c:v cfhd -pix_fmt yuv422p10le"), "tags");
    // ---------------------------------------------------------------- timecode
    add("tc_24.mov", format!("{ntsc} {x} -timecode 01:02:03:04"), "");
    add("tc_df.mov", format!("{} {x} -timecode 00:59:59;28", v("30000/1001", "1", "320x180")), "");
    add("tc_df60.mov", format!("{p60} {x} -timecode 10:00:00;02"), "");
    add("tc_25.mp4", format!("{} {x} -timecode 23:59:58:00", v("25", "1", "320x180")), "");
    add("tc_60.mov", format!("{} {x} -timecode 00:00:10:59", v("60", "1", "320x180")), "");
    // ---------------------------------------------------------------- audio
    let a = |r: u32, ch: u32| format!("-f lavfi -i aevalsrc=exprs={}:s={r}:d=1.3", (0..ch).map(|i| format!("0.1*sin({}*t)", 1000 + i * 200)).collect::<Vec<_>>().join("|"));
    for c in ["pcm_s16le", "pcm_s16be", "pcm_s24le", "pcm_s24be", "pcm_s32le", "pcm_s32be", "pcm_f32le", "pcm_f32be", "pcm_f64le", "pcm_f64be", "pcm_s8", "pcm_mulaw", "pcm_alaw"] {
        add(&format!("a_{c}.mov"), format!("{} -c:a {c}", a(48000, 2)), "");
        add(&format!("av_{c}.mov"), format!("{std} {} {x} -bf 2 -c:a {c}", a(48000, 2)), "");
    }
    for c in ["pcm_s16le", "pcm_s16be", "pcm_s24le", "pcm_s24be", "pcm_s32le", "pcm_f32le", "pcm_f64be"] {
        add(&format!("av_{c}.mp4"), format!("{std} {} {x} -bf 2 -c:a {c}", a(48000, 2)), "");
    }
    add("a_pcm_8ch.mov", format!("{} -c:a pcm_s24le", a(96000, 8)), "");
    add("a_pcm_1ch.mov", format!("{} -c:a pcm_s16le", a(44100, 1)), "");
    add("a_aac.m4a", format!("{} -c:a aac", a(44100, 2)), "");
    add("a_aac_mono.mp4", format!("{} -c:a aac", a(48000, 1)), "");
    add("a_aac_51.mp4", format!("{} -c:a aac -channel_layout 5.1", a(48000, 6)), "");
    add("a_aac_71.mov", format!("{} -c:a aac -channel_layout 7.1", a(48000, 8)), "");
    add("a_aac_he.m4a", format!("{} -c:a aac_at -profile:a 4 -b:a 64k", a(48000, 2)), "");
    add("a_aac_hev2.m4a", format!("{} -c:a aac_at -profile:a 28 -b:a 32k", a(48000, 2)), "");
    add("a_alac.m4a", format!("{} -c:a alac", a(48000, 2)), "");
    add("a_alac24.mov", format!("{} -c:a alac -sample_fmt s32p", a(96000, 2)), "");
    add("a_mp3.mov", format!("{} -c:a libmp3lame", a(44100, 2)), "");
    add("a_mp3.mp4", format!("{} -c:a libmp3lame", a(48000, 2)), "");
    add("a_ac3.mp4", format!("{} -c:a ac3 -channel_layout 5.1", a(48000, 6)), "");
    add("a_ac3.mov", format!("{} -c:a ac3", a(48000, 2)), "");
    add("a_eac3.mp4", format!("{} -c:a eac3", a(48000, 2)), "");
    add("a_opus.mp4", format!("{} -c:a libopus", a(48000, 2)), "");
    add("a_flac.mp4", format!("{} -c:a flac", a(48000, 2)), "");
    add("av_aac.mp4", format!("{ntsc} {} {x} -bf 3 -c:a aac -metadata:s:a:0 language=deu", a(48000, 2)), "");
    add("av_aac.mov", format!("{ntsc} {} {x} -bf 3 -c:a aac", a(44100, 2)), "");
    add("av_aac_noedit.mp4", format!("{ntsc} {} {x} -bf 3 -c:a aac -use_editlist 0", a(48000, 2)), "");
    add("av_multi.mov", format!("{std} {} {} {} -map 0 -map 1 -map 2 -map 3 {x} -c:a:0 aac -c:a:1 pcm_s24le -c:a:2 alac -metadata:s:a:0 language=eng -metadata:s:a:1 language=jpn", a(48000, 2), a(48000, 4), a(48000, 1)), "");
    let l2: Vec<(&str, &str, &str)> = l.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), *c)).collect();
    run_all(&l2);
}

/// Stream copies of the files above: trims, offsets, rotations.
#[test]
fn edits() {
    if !have_ffmpeg() {
        return;
    }
    let src = make("edit_src.mp4", &format!("{V} -f lavfi -i sine=r=48000:d=2 {X264} -pix_fmt yuv420p -bf 2 -g 12 -c:a aac")).unwrap();
    make("edit_src_h265.mov", "-f lavfi -i testsrc2=s=320x180:r=30000/1001:d=3 -f lavfi -i sine=r=48000:d=3 -c:v libx265 -preset ultrafast -x265-params log-level=error:pools=1:frame-threads=1:keyint=15:bframes=3 -pix_fmt yuv420p10le -tag:v hvc1 -c:a pcm_s16le").unwrap();
    let _ = src;
    run_all(&[
        // ffmpeg moves the first whole frame to 0 without moving the audio along; we keep them in sync
        ("trim_copy.mp4", "-ss 0.7 -i @edit_src.mp4 -c copy", "apts"),
        ("trim_copy.mov", "-ss 0.7 -i @edit_src.mp4 -c copy", "apts"),
        // frame 7 is 80 % visible: we show it, ffmpeg drops it
        ("trim_copy_t.mp4", "-ss 0.3 -i @edit_src.mp4 -t 1 -c copy", "frames apts"),
        // our PCM runs are already cut to the edit
        ("trim_h265.mov", "-ss 1.1 -i @edit_src_h265.mov -c copy", "pos adur"),
        ("audio_late.mp4", "-i @edit_src.mp4 -itsoffset 0.5 -i @edit_src.mp4 -map 0:v -map 1:a -c copy", ""),
        ("video_late.mp4", "-i @edit_src.mp4 -itsoffset 0.5 -i @edit_src.mp4 -map 1:v -map 0:a -c copy", ""),
        ("video_late.mov", "-i @edit_src_h265.mov -itsoffset 0.25 -i @edit_src_h265.mov -map 1:v -map 0:a -c copy", ""),
        ("rot90.mp4", "-display_rotation:v:0 90 -i @edit_src.mp4 -c copy", ""),
        ("rot180.mov", "-display_rotation:v:0 180 -i @edit_src.mp4 -c copy", ""),
        ("rot270.mp4", "-display_rotation:v:0 270 -i @edit_src.mp4 -c copy", ""),
        ("remux_frag.mp4", "-i @edit_src.mp4 -c copy -movflags frag_keyframe+empty_moov+default_base_moof", "adur"),
        ("remux_frag_offs.mp4", "-ss 0.7 -i @edit_src.mp4 -c copy -movflags frag_keyframe+empty_moov+default_base_moof", "adur"),
    ]);
    let c = pn_demux::open(&dir().join("trim_h265.mov")).unwrap();
    let t = c.nth(pn_demux::Kind::Audio, 0).unwrap();
    assert_eq!((t.samples[0].pts, t.samples.iter().map(|s| s.dur as i64).sum::<i64>()), (0, 91200));
    // mirrored matrices
    for (n, args, rot, mir) in [("hflip.mp4", "-display_hflip:v:0 -i @edit_src.mp4 -c copy", 0, true), ("vflip.mp4", "-display_vflip:v:0 -i @edit_src.mp4 -c copy", 180, true)] {
        let i = pn_demux::probe(&make(n, args).unwrap()).unwrap();
        assert_eq!((i.video[0].rotation, i.video[0].mirrored), (rot, mir), "{n}");
    }
}

/// Constant cadences written with a coarse timescale must land on the exact frame grid (n / rate), real VFR must be left alone.
#[test]
fn frame_grid() {
    if !have_ffmpeg() {
        return;
    }
    use pn_base::*;
    for (n, rate, vfr) in [("h264_ts600.mov", FrameRate::new(30000, 1001), false), ("h264_ts1000.mp4", FrameRate::new(60000, 1001), false), ("h264_b3.mp4", FrameRate::new(24000, 1001), false), ("h264_vfr.mp4", FrameRate::new(24, 1), true)] {
        let p = match n {
            "h264_ts600.mov" => make(n, &format!("-f lavfi -i testsrc2=s=320x180:r=30000/1001:d=3 {X264} -pix_fmt yuv420p -video_track_timescale 600")),
            "h264_ts1000.mp4" => make(n, &format!("-f lavfi -i testsrc2=s=320x180:r=60000/1001:d=1.5 {X264} -pix_fmt yuv420p -video_track_timescale 1000")),
            "h264_b3.mp4" => make(n, &format!("-f lavfi -i testsrc2=s=320x180:r=24000/1001:d=2 {X264} -pix_fmt yuv420p -bf 3 -g 24")),
            _ => make(n, &format!("-f lavfi -i testsrc2=s=320x180:r=24:d=2 -vf select=not(eq(mod(n\\,5)\\,3)) -fps_mode vfr {X264} -pix_fmt yuv420p -bf 2")),
        };
        let c = pn_demux::open(&p.unwrap()).unwrap();
        let ix = pn_demux::frame_index(c.nth(pn_demux::Kind::Video, 0).unwrap());
        assert_eq!((ix.rate, ix.vfr), (rate, vfr), "{n}");
        for (i, f) in ix.frames.iter().enumerate() {
            let t = rate.from_frame(i as i64);
            assert_eq!(f.1 == t, !vfr || i < 3, "{n} frame {i}");
            if !vfr {
                // exact frame times and the last instant before the next frame select this frame
                assert_eq!((ix.at(t), ix.at(rate.from_frame(i as i64 + 1) - Time(1))), (Some(i), Some(i)));
            }
        }
    }
}
/// Ad-hoc: compares every media file below the directories in $POUNCE_DEMUX_EXTRA (':'-separated) with ffprobe and prints the differences.
#[test]
#[ignore]
fn extra() {
    let mut todo: Vec<std::path::PathBuf> = std::env::var("POUNCE_DEMUX_EXTRA").unwrap_or_default().split(':').filter(|s| !s.is_empty()).map(Into::into).collect();
    let (mut n, mut bad) = (0, 0);
    while let Some(p) = todo.pop() {
        if p.is_dir() {
            todo.extend(std::fs::read_dir(&p).unwrap().flatten().map(|e| e.path()));
            continue;
        }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !["mp4", "mov", "m4a", "mxf", "mkv", "webm", "mts", "m2ts", "ts", "wav", "aif", "aiff", "caf", "flac", "mp3", "lrf", "insv", "360"].contains(&ext.as_str()) {
            continue;
        }
        n += 1;
        let e = compare(&p, "");
        if !e.is_empty() {
            bad += 1;
            println!("{}:\n    {}", p.display(), e.join("\n    "));
        }
    }
    println!("{n} files, {bad} differ");
}
