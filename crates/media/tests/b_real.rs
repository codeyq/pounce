//! Recordings of cameras and programs of others, read by Pounce and by FFmpeg  says where each is from and what it showed). They are not in the repository:
//! `PN_REAL`, else target/scratch/real/files of this tree; what is not there is said. What they showed has small files of its own here and in the tests of demux, avc and dnx.
mod common;
#[path = "../../demux/tests/common/mxf.rs"]
mod mxf;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn folder() -> PathBuf {
    std::env::var_os("PN_REAL").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/real/files"))
}
/// Planes of codes as Pounce has them: Y, Cb, Cr; and how they lie: divisors of the colours, bits.
fn planes(f: &VideoFrame) -> ([Vec<u16>; 3], (usize, usize, u32)) {
    let (Layout::BiPlanar { chroma_w, chroma_h, bits } | Layout::BiPlanarAlpha { chroma_w, chroma_h, bits }) = f.layout else { panic!("{:?}", f.layout) };
    let (cw, ch, bits) = (chroma_w as usize, chroma_h as usize, bits as u32);
    let [x, y, w, h] = f.crop.map(|v| v as usize);
    let plane = |p: usize, (x, y, w, h): (usize, usize, usize, usize), step: usize, from: usize| -> Vec<u16> {
        let at = |d: &[u8], i: usize| if bits == 8 { d[i] as u16 } else { u16::from_le_bytes([d[2 * i], d[2 * i + 1]]) >> (16 - bits) };
        f.pb.map_read(p, |d, row| (y..y + h).flat_map(|l| (x..x + w).map(move |c| (l, c))).map(|(l, c)| at(&d[l * row..], c * step + from)).collect()).unwrap()
    };
    let half = (x / cw, y / ch, w.div_ceil(cw), h.div_ceil(ch));
    ([plane(0, (x, y, w, h), 1, 0), plane(1, half, 2, 0), plane(1, half, 2, 1)], (cw, ch, bits))
}
/// What FFmpeg is given: the file. Of H.264 of fields its stream alone: where the two fields of a packet name different parameters (those of Sony and Panasonic do) it decodes
/// the second one with those of the first, unless it takes the stream apart itself. (Apple's decoder, Pounce's and FFmpeg's of the stream agree.)
fn given(p: &Path) -> PathBuf {
    let what = ffprobe(p, &["-select_streams", "v:0", "-show_entries", "stream=codec_name,field_order", "-of", "csv=p=0"]);
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mxf")) || !what.starts_with("h264,") || what.contains("progressive") || what.contains("unknown") {
        return p.into();
    }
    let to = dir().join("out").join(format!("{}-{:x}.h264", std::process::id(), pn_base::hash64(p.to_string_lossy().as_bytes(), 1)));
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    run("ffmpeg", &["-v", "error", "-y", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-c", "copy", "-frames:v", "400", "-f", "h264", to.to_str().unwrap()]);
    // (AVC-Intra without its parameters is none without the file)
    let sets = std::fs::read(&to).unwrap().windows(4).take(1 << 20).any(|w| w[..3] == [0, 0, 1] && w[3] & 31 == 7);
    if !sets {
        std::fs::remove_file(&to).unwrap();
        return p.into();
    }
    to
}
/// Two planes: how far they are apart at the most, and on average.
fn apart(a: &[u16], b: &[u16]) -> (u32, f64) {
    assert_eq!(a.len(), b.len());
    let d = || a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u32);
    (d().max().unwrap_or(0), d().map(f64::from).sum::<f64>() / a.len().max(1) as f64)
}
/// Pictures (the first ones, one in the middle, the last one) as FFmpeg decodes them; `skew`: it does not know where the film begins and shows so many before it.
fn as_ffmpeg_has_them(name: &str, skew: i64, most: u32) -> Result<(), String> {
    let p = folder().join(name);
    let s = open_video(&p, 0, OpenOptions::default()).map_err(|e| format!("{e:#}"))?;
    let n = s.frame_count();
    use std::os::unix::fs::MetadataExt;
    // (of large files the beginning is there, the rest is a hole)
    let part = std::fs::metadata(&p).is_ok_and(|m| m.blocks() * 512 < m.len() / 10 * 9);
    let mut of: Vec<i64> = (0..n.min(6)).collect();
    if !part {
        of.extend([n / 2, n - 1].into_iter().filter(|k| *k >= 6));
    }
    let q = given(&p);
    let mut said = vec![];
    // from behind, so that each has to be found
    for k in of.iter().rev() {
        let f = s.get(*k).map_err(|e| format!("picture {k}: {e:#}"))?;
        let (own, (cw, ch, bits)) = planes(&f);
        let c = match (cw, ch) { (2, 2) => "420", (2, 1) => "422", _ => "444" };
        let full = if ffprobe(&p, &["-select_streams", "v:0", "-show_entries", "stream=pix_fmt", "-of", "csv=p=0"]).starts_with("yuvj") { "j" } else { "" };
        let pix = if bits == 8 { format!("yuv{full}{c}p") } else { format!("yuv{c}p{bits}le") };
        let [x, y, w, h] = f.crop.map(|v| v as usize);
        let cut = format!("select=eq(n\\,{}),crop={w}:{h}:{x}:{y}:exact=1", k + skew);
        let o = Command::new("ffmpeg").args(["-timelimit", "200", "-v", "error", "-noautorotate", "-apply_cropping", "codec", "-threads", "4", "-i"]).arg(&q).args(["-map", "0:v:0", "-fps_mode", "passthrough", "-vf", &cut, "-frames:v", "1", "-pix_fmt", &pix, "-f", "rawvideo", "-"]).output().unwrap();
        let t: Vec<u16> = if bits == 8 { o.stdout.iter().map(|v| *v as u16).collect() } else { o.stdout.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect() };
        if t.len() != own.iter().map(Vec::len).sum::<usize>() {
            said.push(format!("picture {k}: FFmpeg has {} samples: {}", t.len(), String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("")));
            continue;
        }
        let (a, b) = (own[0].len(), own[1].len());
        for (what, own, t) in [("luma", &own[0], &t[..a]), ("Cb", &own[1], &t[a..a + b]), ("Cr", &own[2], &t[a + b..])] {
            let (far, mean) = apart(own, t);
            if far > most || f.concealed {
                said.push(format!("picture {k}, {what}: {far} apart (mean {mean:.2}){}", if f.concealed { ", told to be damaged" } else { "" }));
            }
        }
    }
    if q != p {
        let _ = std::fs::remove_file(q);
    }
    if said.is_empty() { Ok(()) } else { Err(said.join("; ")) }
}
/// The first sound of a recording, as FFmpeg decodes it: its first seconds, every channel. To the sample where it is PCM (what a float keeps of 24 bits), within a
/// hundredth of its loudness where it is coded otherwise (decoders round otherwise), a tenth of AC-3 (its decoders add noise). `skew`: FFmpeg shows so many pictures before the film; its sound may begin
/// as much earlier, and is compared from there where that is nearer.
fn sound_as_ffmpeg_has_it(name: &str, skew: i64) -> Result<(), String> {
    let p = folder().join(name);
    let said = ffprobe(&p, &["-select_streams", "a:0", "-show_entries", "stream=codec_name,channels,sample_rate", "-of", "default=nw=1"]);
    let field = |k: &str| said.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(str::to_string);
    let (Some(codec), Some(rate), Some(ch)) = (field("codec_name"), field("sample_rate").and_then(|r| r.parse::<u32>().ok()), field("channels").and_then(|c| c.parse::<usize>().ok())) else { return Ok(()) };
    let i = probe(&p).map_err(|e| format!("{e:#}"))?;
    if i.audio.is_empty() {
        return Err(format!("no sound; FFmpeg has {codec}"));
    }
    let a = open_audio(&p, 0, rate).map_err(|e| format!("{e:#}"))?;
    if a.channels() as usize != ch {
        return Err(format!("{} channels, FFmpeg {ch}", a.channels()));
    }
    let n = a.frames().min(rate as i64 * 3);
    a.wait_ready(n).map_err(|e| format!("{e:#}"))?;
    let mut own = vec![0f32; n as usize * ch];
    a.read(0, &mut own);
    let o = Command::new("ffmpeg").args(["-timelimit", "200", "-v", "error", "-i"]).arg(&p).args(["-map", "0:a:0", "-t", "8", "-f", "f32le", "-c:a", "pcm_f32le", "-"]).output().unwrap();
    let theirs: Vec<f32> = o.stdout.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    let fps = i.video.first().map_or(25., |v| v.rate.fps());
    let pcm = codec.starts_with("pcm");
    // (the most apart, the loudness of what is apart beside that of FFmpeg's)
    let at = |lag: usize| -> Option<(f32, f64, usize)> {
        let t = theirs.get(lag * ch..)?;
        let k = own.len().min(t.len());
        (k >= ch * rate as usize / 10).then(|| {
            let far = own[..k].iter().zip(t).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            let sq = |v: &mut dyn Iterator<Item = f64>| v.map(|x| x * x).sum::<f64>();
            let rel = (sq(&mut own[..k].iter().zip(t).map(|(a, b)| (a - b) as f64)) / sq(&mut t[..k].iter().map(|b| *b as f64)).max(1e-12)).sqrt();
            (far, rel, lag)
        })
    };
    let lags = [0, (skew as f64 * rate as f64 / fps).round() as usize];
    let Some((far, rel, lag)) = lags.into_iter().filter_map(at).min_by(|x, y| x.1.total_cmp(&y.1)) else {
        return Err(format!("{} samples of FFmpeg's, {} of Pounce's", theirs.len(), own.len()));
    };
    // (AC-3 fills mantissas that it codes with no bits with noise of the decoder's own, where the stream sets dithflag: ATSC A/52; Apple's and FFmpeg's noise
    // differ, by up to 0.08 of the loudness of quiet recordings of LUMIX and Panasonic here)
    let most = if matches!(codec.as_str(), "ac3" | "eac3") { 0.1 } else { 0.01 };
    if if pcm { far > 1e-6 } else { rel > most } {
        return Err(format!("{codec}: {far:.4} apart at the most, {rel:.4} of its loudness (from FFmpeg's sample {lag})"));
    }
    Ok(())
}
/// Every recording that lies there is what FFmpeg makes of it: to the code where a codec says every bit (H.264), within a few codes where it leaves the transform to the decoder
/// (MPEG-2: both round otherwise, more the longer a group is). One that is marked damaged, misses a picture or has another in its place is red. Its sound too.
#[test]
fn recordings_are_as_ffmpeg_reads_them() {
    home();
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    let mut bad = vec![];
    for (name, skew, most) in [
        // XAVC Intra and Long, AVC-LongG, AVC-Intra of cameras, Avid, Matrox and Adobe's programs
        ("V-codecs_h264_XAVC_001_4096P25_250MBPS.MXF", 0, 0),
        ("ffmpeg-bugs_trac_ticket5730_sony_pxw_fs7_1080_xavc_2997p_13s.MXF", 0, 0),
        ("h264_SonyXAVC_LongGOP_green_pixelation_early_Frames.MXF", 0, 0),
        ("ffmpeg-bugs_trac_ticket4040_AVC-LongG_25_1080-59.94i.MXF", 0, 0),
        ("ffmpeg-bugs_trac_ticket5320_seek_fail.MXF", 0, 0),
        ("MXF_085FV4BR.MXF", 0, 0),
        ("ffmpeg-bugs_trac_ticket3147_VIDEO_Panasonic_AG_HPX_600.MXF", 0, 0),
        ("ffmpeg-bugs_trac_ticket4107_00530I.MXF", 0, 0),
        ("ffmpeg-bugs_trac_ticket6631_015545.MXF", 0, 0),
        ("ffmpeg-bugs_trac_ticket7249_ffmpeg__2018_Sample-from-AVIDSystem--Overread.VUI.by.5.bits.Problem___NEW.mxf", 0, 0),
        ("ffmpeg-bugs_trac_ticket5029_Train_AVC-Intra_50_Mbps_No_Frames_SPS-PPS_Header_.mxf", 0, 0),
        ("ffmpeg-bugs_trac_ticket524_AVCI50.mov", 0, 0),
        ("ffmpeg-bugs_trac_ticket524_AVCI100.mov", 0, 0),
        ("_ticket3624_02_optTFF_MPEG4_AVC_part10_AVC1__YUV422__pc_bt709__10bit__4xMono-PCM24bit__Matrox_Electronic_DSX__AVC100.mxf", 0, 0),
        // XDCAM, IMX, HDV
        ("ffmpeg-bugs_trac_ticket726_C0001.MXF", 0, 8),
        ("ffmpeg-bugs_trac_ticket475_AV_Desync.MXF", 0, 8),
        ("ffmpeg-bugs_trac_ticket6345_mpeg2_decode_artefact.mxf", 0, 8),
        ("ffmpeg-bugs_trac_ticket2573_fcp7_xdcam_hd422_1080_25p_syncbeep_2s.mov", 0, 8),
        ("ffmpeg-bugs_trac_ticket3100_1sec_mxf_test_Video5270C795.mxf", 0, 8),
        ("ffmpeg-bugs_trac_ticket8366_input.mxf", 12, 8),
        ("archive_container_mxf_mxf_mpeg2video_pcm_s16le_34582.mxf", 0, 4),
        ("mxf_omneon_8.3.0.0_xdcam_startc_footer.mxf", 4, 8),
        ("mov_FCP_HDV_1080i50.mov", 0, 8),
        // AVCHD and MP4 of LUMIX, Sony and Canon
        ("ffmpeg-bugs_roundup_issue2437_gh1-720p-50-6-seconds.mts", 0, 0),
        ("ffmpeg-bugs_roundup_issue2437_gh1-1080p-25-psf-6-seconds.mts", 0, 0),
        ("ffmpeg-bugs_trac_ticket2336_gh2-50i-psf.mts", 0, 0),
        ("mplayer-bugs_bug1898_Panasonic.mts", 0, 0),
        ("ffmpeg-bugs_trac_ticket993_00009.MTS", 0, 0),
        ("ffmpeg-bugs_trac_ticket6253_canon_c100_h264_pcmbluray_1080_5994i_3s.MTS", 0, 0),
        ("ffmpeg-bugs_trac_ticket5645_sony_a7s_XAVC_S_1080_25p_10s.MP4", 0, 0),
        ("mov_canon_6d_mvi_9112.mov", 0, 0),
        // DNx
        ("MXF_issue2160_PW0805A0V01.4C5B5636.EFA330.mxf", 0, 1),
        ("MXF_DolbyE_DNXHD-DOLBYE-MXF-OMNEON_DNXDH-DLBYE-MXF-TRUNCATED.mxf", 0, 1),
        ("ffmpeg-bugs_trac_ticket3450_WriteAvidMXFgenerated_5502_0010_v1.mxf", 0, 1),
        ("ffmpeg-bugs_trac_ticket4353_ffmpeg_decodes_first_frame_only.mxf", 0, 64),
        ("ffmpeg-bugs_trac_ticket4876_DNxHD100_cid1260_example.mov", 0, 1),
        ("mxf_track_01_v02.mxf", 0, 1),
        // Motion JPEG of cameras, v210; uncompressed of other names: yuv2 of QuickTime (its colours signed), UYNY, auv2, V422, P422 in AVI
        ("V-codecs_MJPEGs_MVI_3774.AVI", 0, 32),
        ("V-codecs_v210.mov", 0, 0),
        // (not V-codecs/YUV2's s_eel.mov: its edit begins inside its first picture, which FFmpeg leaves out; nor inclineslug2.mov: all but three of its pictures
        // are Apple Video, 'rpza', which this Mac has no decoder of)
        ("mov_yuv2.mov", 0, 0),
        ("V-codecs_UYNY.avi", 0, 0),
        ("V-codecs_auv2.avi", 0, 0),
        ("V-codecs_V422.AVI", 0, 0),
        ("V-codecs_P422.AVI", 0, 0),
    ] {
        if !folder().join(name).is_file() {
            pn_base::skips::missing(name);
            continue;
        }
        if let Err(e) = as_ffmpeg_has_them(name, skew, most) {
            bad.push(format!("{name}: {e}"));
        }
        if let Err(e) = sound_as_ffmpeg_has_it(name, skew) {
            bad.push(format!("{name}, sound: {e}"));
        }
        cache::clear();
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// XDCAM HD422 whose last group is cut (FFmpeg's ticket 5152: it ends I2 B0 B1 P5 B3, B4 is not there, and the index places B4 behind the end, P5 nowhere):
/// every picture that is there is shown, P5 behind B3 as FFmpeg shows it (125 pictures), and the last two are FFmpeg's, within what two decoders of MPEG-2
/// round apart, none told damaged.
#[test]
fn the_last_group_that_is_cut_is_whole() {
    home();
    let p = folder().join("ffmpeg-bugs_trac_ticket5152_opengop.mxf");
    if !p.is_file() || !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg-bugs_trac_ticket5152_opengop.mxf (samples.ffmpeg.org, docs/qa/b-real.md)");
    }
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    let n = s.frame_count();
    assert_eq!(n, 125, "pictures");
    for k in [n - 1, n - 2] {
        let f = s.get(k).unwrap();
        let (own, (cw, ch, bits)) = planes(&f);
        assert_eq!((cw, ch, bits), (2, 1, 8));
        let [x, y, w, h] = f.crop.map(|v| v as usize);
        let o = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-fps_mode", "passthrough", "-vf", &format!("select=eq(n\\,{k}),crop={w}:{h}:{x}:{y}:exact=1"), "-frames:v", "1", "-pix_fmt", "yuv422p", "-f", "rawvideo", "-"]);
        let theirs: Vec<u16> = o[..w * h].iter().map(|v| *v as u16).collect();
        let (_, mean) = apart(&own[0], &theirs);
        assert!(mean < 1.0 && !f.concealed, "picture {k}: {mean:.2} codes apart on average, told damaged: {}", f.concealed);
    }
}
/// A ProRes RAW recording (Sony FS7, Atomos Shogun Inferno): Apple's decoder gives light, FFmpeg's what is stored. One is a curve of the other, in every place of the mosaic.
#[test]
fn prores_raw_is_as_ffmpeg_reads_it() {
    home();
    let p = folder().join("ac_ticket7887_Filmplusgear-ProRes-RAW-testfiles-6.mov");
    let p = if p.is_file() { p } else { folder().join("ffmpeg-bugs_trac_ticket7887_Filmplusgear-ProRes-RAW-testfiles-6.mov") };
    if !p.is_file() || !have_ffmpeg() {
        return pn_base::skips::missing("a ProRes RAW recording (samples.ffmpeg.org, ticket 7887)");
    }
    let i = probe(&p).unwrap();
    assert_eq!((i.video[0].codec.as_str(), i.video[0].raw, i.meta.get("white_balance").map(String::as_str)), ("prores_raw_hq", true, Some("4300K")));
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    for k in [0i64, 5] {
        let f = s.get(k).unwrap();
        let (w, h) = (f.pb.width() as usize, f.pb.height() as usize);
        let own: Vec<u16> = f.pb.map_read(0, |d, row| (0..h).flat_map(|y| d[y * row..][..w * 2].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect::<Vec<_>>()).collect()).unwrap();
        let o = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-vf", &format!("select=eq(n\\,{k})"), "-frames:v", "1", "-f", "rawvideo", "-"]);
        let t: Vec<u16> = o.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        assert_eq!(own.len(), t.len());
        // (how many, their sum, the sum of their squares)
        let mut of = vec![(0f64, 0f64, 0f64); 65536];
        for (a, b) in own.iter().zip(&t) {
            let e = &mut of[*a as usize];
            (e.0, e.1, e.2) = (e.0 + 1., e.1 + *b as f64, e.2 + (*b as f64).powi(2));
        }
        let seen: Vec<(f64, f64, f64)> = of.iter().filter(|e| e.0 > 50.).map(|e| { let m = e.1 / e.0; (e.0, m, (e.2 / e.0 - m * m).max(0.).sqrt()) }).collect();
        let n: f64 = seen.iter().map(|s| s.0).sum();
        let beside = seen.iter().map(|s| s.0 * s.2).sum::<f64>() / n;
        // a code of 12 bits is 16 of these
        assert!(n > own.len() as f64 * 0.9 && beside < 12., "picture {k}: theirs is {beside:.1} beside the curve ({n} of {})", own.len());
        assert!(seen.windows(20).all(|w| w[19].1 > w[0].1), "picture {k}: the curve falls");
    }
}
fn put(name: &str, d: &[u8]) -> PathBuf {
    home();
    let out = dir().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let p = out.join(format!("{}-real-{name}", std::process::id()));
    std::fs::write(&p, d).unwrap();
    p
}
/// DNxHR of 4:2:0: its colours have half the lines, to the renderer too.
#[test]
fn dnxhr_of_half_the_lines_of_colour() {
    use pn_vc3::{Class, Encoder, Picture, Volume};
    let (w, h) = (256usize, 144usize);
    for (class, bits, format) in [(Class::Hq, 8u32, b"420v"), (Class::Hqx, 12, b"x420")] {
        let e = Encoder::new(class, w as u32, h as u32, Volume::Bt709).unwrap().quarter();
        let code = |v: usize| if bits == 8 { vec![v as u8] } else { ((v as u16) << 8).to_le_bytes().to_vec() };
        let y: Vec<u8> = (0..w * h).flat_map(|i| code(40 + i % w / 2 + i / w / 2)).collect();
        // (Cb runs from the top to the bottom)
        let c: Vec<u8> = (0..w * h / 2).flat_map(|i| code(if i % 2 == 0 { 90 + i / w } else { 160 - i % w / 8 })).collect();
        let n = if bits == 8 { 1 } else { 2 };
        let f = e.encode(&Picture { luma: &y, luma_stride: w * n, chroma: &c, chroma_stride: w * n, words: bits > 8 }, 2).unwrap();
        let track = mxf::picture(0x15010500, "060e2b340401010a0d01030102110100", "060e2b340401010a0401020271240000", (w as u32, h as u32), vec![(0x3301, vec![0, 0, 0, bits as u8])]);
        let p = put("420.mxf", &mxf::file(&[track], 2, &[], &mxf::element(0x15010500, &f).repeat(2), &[]));
        let i = probe(&p).unwrap();
        assert_eq!((i.video[0].codec.as_str(), i.video[0].chroma, i.video[0].width, i.video[0].frames), ("dnxhd", 420, w as u32, 2));
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        let f = s.get(1).unwrap();
        std::fs::remove_file(p).unwrap();
        assert_eq!(&f.pb.format().to_be_bytes(), format);
        let (own, (cw, ch, at)) = planes(&f);
        assert_eq!((cw, ch, f.concealed), (2, 2, false));
        let eight = |v: &[u16]| v.iter().map(|v| v >> (at - 8)).collect::<Vec<_>>();
        let want = |of: &dyn Fn(usize) -> usize, n: usize| (0..n).map(|i| of(i) as u16).collect::<Vec<_>>();
        assert!(apart(&eight(&own[0]), &want(&|i| 40 + i % w / 2 + i / w / 2, w * h)).0 <= 1);
        assert!(apart(&eight(&own[1]), &want(&|i| 90 + i / (w / 2), w * h / 4)).0 <= 1);
    }
}
/// XDCAM begins with two pictures that are shown before the first one that stands alone, and need nothing else: its group is closed (Rec. ITU-T H.262, 6.3.8). They are there,
/// and not told to be damaged; in an open group at the beginning they cannot be.
#[test]
fn pictures_before_the_first_one_of_a_closed_group() {
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    // an intra picture of 352 by 288 of ffmpeg, then pictures of which every macroblock is the next one's: "backward, not coded" with a vector of nought (table B.4: 010)
    let i = run("ffmpeg", &["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=352x288:r=25:d=0.04", "-pix_fmt", "yuv420p", "-c:v", "mpeg2video", "-q:v", "3", "-f", "mpeg2video", "-"]);
    let at = |code: u8, from: usize| from + i[from..].windows(4).position(|w| w == [0, 0, 1, code]).unwrap();
    let (group, picture) = (at(0xb8, 0), at(0, 0));
    let pack = |bits: &str| -> Vec<u8> { bits.as_bytes().chunks(8).map(|c| c.iter().enumerate().fold(0, |v, (k, b)| v | (b - b'0') << (7 - k))).collect() };
    let other = |place: u32| {
        // temporal_reference, B, vbv_delay, full_pel and f_code of both ways as MPEG-2 has them
        let mut d = [&[0, 0, 1, 0][..], &pack(&format!("{place:010b}011{:016b}01110111{}", 0xffff, "0"))].concat();
        // picture_coding_extension: f_code 1 and 1 of backward vectors, 8 bits of DC, a frame, every macroblock of frames
        d.extend([0, 0, 1, 0xb5]);
        d.extend(pack(&format!("1000{}{}{}{}00111{}", "0001", "0001", "0001", "0001", "10000000100000")));
        for row in 0..18 {
            d.extend([0, 0, 1, row + 1]);
            let mut bits = String::from("000010");
            (0..22).for_each(|_| bits += "101011");
            while bits.len() % 8 != 0 {
                bits.push('0')
            }
            d.extend(pack(&bits));
        }
        d
    };
    let stream = |closed: bool| {
        let mut first = i.clone();
        first[group + 7] = if closed { 0x40 } else { 0 };
        // (shown third)
        (first[picture + 4], first[picture + 5]) = (0, first[picture + 5] & 0x3f | 2 << 6);
        [first, other(0), other(1)]
    };
    let n = 0x15010500;
    for closed in [true, false] {
        let of: Vec<Vec<u8>> = [stream(closed), stream(false)].concat().iter().map(|d| mxf::element(n, d)).collect();
        let mut from = 0;
        let e: Vec<(i8, u8, u64)> = of.iter().enumerate().map(|(k, x)| { from += x.len() as u64; ([1, 1, -2][k % 3], [0xc0, 0x33, 0x33][k % 3], from - x.len() as u64) }).collect();
        let track = mxf::picture(n, "060e2b34040101020d01030102046001", "060e2b34040101030401020201040300", (352, 288), vec![]);
        let p = put("closed.mxf", &mxf::file(&[track], 6, &[], &of.concat(), &[mxf::index(0, 6, &e)]));
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        assert_eq!(s.frame_count(), 6);
        let all: Vec<FrameRef> = (0..6).rev().map(|k| s.get(k).unwrap()).collect::<Vec<_>>().into_iter().rev().collect();
        std::fs::remove_file(p).unwrap();
        assert_eq!(all.iter().map(|f| f.concealed).collect::<Vec<_>>(), [!closed, !closed, false, false, false, false], "closed {closed}: {:?}", s.damage());
        // every picture is the one
        let one = planes(&all[0]).0;
        assert!(all.iter().all(|f| apart(&planes(f).0[0], &one[0]).0 <= 2), "closed {closed}");
    }
}
/// Bits of a unit, without what keeps start codes out of it.
struct Raw(Vec<u8>, usize);
impl Raw {
    fn new(nal: &[u8]) -> Raw {
        let mut o: Vec<u8> = vec![];
        let mut zeros = 0;
        for b in &nal[1..] {
            if zeros >= 2 && *b == 3 { zeros = 0; continue }
            zeros = if *b == 0 { zeros + 1 } else { 0 };
            o.push(*b);
        }
        Raw(o, 0)
    }
    fn u(&mut self, n: usize) -> u32 { (0..n).fold(0, |v, _| { self.1 += 1; v << 1 | (self.0[(self.1 - 1) / 8] >> (7 - (self.1 - 1) % 8) & 1) as u32 }) }
    fn ue(&mut self) -> u32 { let mut n = 0; while self.u(1) == 0 { n += 1 } (1 << n) - 1 + self.u(n) }
}
#[derive(Default)]
struct Out(Vec<bool>);
impl Out {
    fn u(&mut self, n: usize, v: u32) { (0..n).rev().for_each(|i| self.0.push(v >> i & 1 == 1)) }
    fn ue(&mut self, v: u32) { let n = (v + 1).ilog2() as usize; self.u(n, 0); self.u(n + 1, v + 1) }
    fn se(&mut self, v: i32) { self.ue(if v > 0 { 2 * v as u32 - 1 } else { 2 * v.unsigned_abs() }) }
    fn unit(&self, head: u8, rest: &[u8]) -> Vec<u8> {
        let mut o = vec![0, 0, 0, 1, head];
        let mut zeros = 0;
        for b in self.0.chunks(8).map(|c| c.iter().enumerate().fold(0u8, |v, (i, b)| v | u8::from(*b) << (7 - i))).chain(rest.iter().copied()) {
            if zeros >= 2 && b <= 3 { o.push(3); zeros = 0 }
            o.push(b);
            zeros = if b == 0 { zeros + 1 } else { 0 };
        }
        o
    }
}
/// The AVCHD of LUMIX and of Panasonic's camcorders has picture parameters of its own for every picture, all under one number. A stream of x264, rewritten so: the quantiser that
/// the parameters begin with is another one each time, and the slices say the difference. It is the same film.
#[test]
fn parameters_that_change_from_picture_to_picture() {
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    let d = run("ffmpeg", &["-v", "error", "-f", "lavfi", "-i", &source(640, 360, "25", 12), "-pix_fmt", "yuv420p", "-c:v", "libx264", "-profile:v", "main", "-bf", "0", "-g", "12", "-refs", "1", "-x264-params", "slices=1:weightp=0:aud=1:scenecut=0", "-f", "h264", "-"]);
    let at: Vec<usize> = (3..d.len()).filter(|i| d[i - 3..*i] == [0, 0, 1]).collect();
    let units: Vec<&[u8]> = at.iter().enumerate().map(|(k, a)| { let u = &d[*a..at.get(k + 1).map_or(d.len(), |n| n - 3)]; &u[..u.iter().rposition(|b| *b != 0).unwrap() + 1] }).collect();
    let find = |t: u8| *units.iter().find(|u| u[0] & 31 == t).unwrap();
    let mut s = Raw::new(find(7));
    s.u(24);
    s.ue();
    let frame_num = s.ue() as usize + 4;
    assert_eq!(s.ue(), 2, "the order of pictures is told otherwise");
    // the parameters up to the quantiser, and what is behind it
    let mut p = Raw::new(find(8));
    let head = [p.ue(), p.ue(), p.u(1), p.u(1), p.ue(), p.ue(), p.ue(), p.u(1), p.u(2)];
    let se = |v: u32| if v & 1 == 1 { v.div_ceil(2) as i32 } else { -(v as i32 / 2) };
    let qp = se(p.ue());
    let behind = [p.ue(), p.ue(), p.u(1), p.u(1), p.u(1)];
    assert!(head[2] == 1 && head[4] == 0 && behind[2] == 1 && behind[4] == 0);
    let parameters = |by: i32| {
        let mut o = Out::default();
        for (i, v) in head.iter().enumerate() {
            match i { 2 | 3 | 7 => o.u(1, *v), 8 => o.u(2, *v), _ => o.ue(*v) }
        }
        (o.se(qp + by), o.ue(behind[0]), o.ue(behind[1]), o.u(3, behind[2] << 2 | behind[3] << 1), o.u(1, 1));
        o.unit(0x68, &[])
    };
    let mut pictures: Vec<Vec<u8>> = vec![];
    for u in &units {
        let (t, k) = (u[0] & 31, pictures.len() as i32);
        if !matches!(t, 1 | 5) {
            continue;
        }
        let by = if k == 0 { 0 } else { k % 5 * 2 - 5 };
        let (mut r, mut o) = (Raw::new(u), Out::default());
        for _ in 0..3 { let v = r.ue(); o.ue(v) }
        let v = r.u(frame_num);
        o.u(frame_num, v);
        if t == 5 { let v = r.ue(); (o.ue(v), o.u(2, r.u(2))); } else {
            // no other number of pictures, no other order of them
            let more = r.u(1);
            o.u(1, more);
            if more == 1 { let v = r.ue(); o.ue(v) }
            assert_eq!(r.u(1), 0);
            o.u(1, 0);
            if u[0] >> 5 & 3 != 0 { let v = r.u(1); assert_eq!(v, 0); o.u(1, 0) }
            let v = r.ue();
            o.ue(v)
        }
        let delta = se(r.ue());
        o.se(delta - by);
        let off = r.ue();
        o.ue(off);
        if off != 1 { for _ in 0..2 { let v = r.ue(); o.ue(v) } }
        while o.0.len() % 8 != 0 { o.u(1, 1) }
        let sets = if k == 0 { [&[0, 0, 0, 1][..], find(7)].concat() } else { vec![] };
        pictures.push([&[0, 0, 0, 1, 9, 0x30][..], &sets, &parameters(by), &o.unit(u[0], &r.0[r.1.div_ceil(8)..])].concat());
    }
    assert_eq!(pictures.len(), 12);
    let n = 0x15010500;
    let of: Vec<Vec<u8>> = pictures.iter().map(|d| mxf::element(n, d)).collect();
    let mut from = 0;
    let e: Vec<(i8, u8, u64)> = of.iter().enumerate().map(|(k, x)| { from += x.len() as u64; (0, if k == 0 { 0xc0 } else { 0x22 }, from - x.len() as u64) }).collect();
    let track = mxf::picture(n, "060e2b340401010a0d01030102106001", "060e2b340401010d0401020201312001", (640, 360), vec![]);
    let p = put("parameters.mxf", &mxf::file(&[track], 12, &[], &of.concat(), &[mxf::index(0, 12, &e)]));
    let h = put("parameters.h264", &d);
    let want = reference_luma(&h, 640, 360, 8);
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    for k in (0..12).rev() {
        let f = s.get(k).unwrap();
        assert!(!f.concealed && number(&f) == Some(k) && luma_hash(&f) == want[k as usize], "picture {k}");
    }
    [p, h].iter().for_each(|p| std::fs::remove_file(p).unwrap());
}
/// What Pounce does not read itself the readers of the system read, and media extensions that somebody installed: the file says which one did, and what it reads is
/// what FFmpeg reads: the pictures within a code on average (two decoders of DV), the sound to the sample. (A real extension is not on this Mac: that it is named is
/// seen with one.)
#[test]
fn the_reader_of_a_file_is_said() {
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    let p = dir().join("out").join(format!("{}-real.dv", std::process::id()));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let s = p.to_str().unwrap();
    run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=720x576:r=25:d=0.4", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=0.4", "-pix_fmt", "yuv420p", "-c:v", "dvvideo", "-ac", "2", "-c:a", "pcm_s16le", "-shortest", s]);
    let i = probe(&p).unwrap();
    assert_eq!((i.container.as_str(), i.meta.get("reader").map(String::as_str)), ("dv", Some("AVFoundation")));
    // the third picture
    let f = open_video(&p, 0, OpenOptions::default()).unwrap().get(2).unwrap();
    let (own, (_, _, bits)) = planes(&f);
    let o = run("ffmpeg", &["-v", "error", "-i", s, "-vf", "select=eq(n\\,2)", "-frames:v", "1", "-pix_fmt", "yuv420p", "-f", "rawvideo", "-"]);
    let theirs: Vec<u16> = o[..720 * 576].iter().map(|v| *v as u16).collect();
    let luma: Vec<u16> = own[0].iter().map(|v| v >> (bits - 8)).collect();
    let (_, mean) = apart(&luma, &theirs);
    assert!(mean < 1.5, "the picture is {mean:.2} codes apart from FFmpeg's on average");
    // the sound
    let a = open_audio(&p, 0, 48000).unwrap();
    let n = a.frames().min(16000);
    a.wait_ready(n).unwrap();
    let mut heard = vec![0f32; n as usize * a.channels() as usize];
    a.read(0, &mut heard);
    let o = run("ffmpeg", &["-v", "error", "-i", s, "-map", "0:a:0", "-f", "f32le", "-c:a", "pcm_f32le", "-"]);
    std::fs::remove_file(&p).unwrap();
    let theirs: Vec<f32> = o.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    assert_eq!(a.channels(), 2);
    let far = heard.iter().zip(&theirs).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(n > 8000 && far < 1e-6 && heard.iter().any(|v| v.abs() > 0.05), "the sound is {far} apart from FFmpeg's ({n} frames)");
}
/// Motion JPEG of Avid (AVRn in AVI, AVDJ in a movie) codes 496 lines and says 486: it is as high as it says, the lower 486 lines, as FFmpeg shows them (to the code
/// in brightness; of the movie, which comes as RGB, in green within one code on average).
#[test]
fn avid_motion_jpeg_is_as_high_as_it_says() {
    home();
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    for name in ["V-codecs_MJPEGs_AVID-AVRn_AVID_CODEC_encoded.06.AVI", "V-codecs_MJPEGs_AVID-AVRn_avidquicktime.mov"] {
        let p = folder().join(name);
        if !p.is_file() {
            pn_base::skips::missing(name);
            continue;
        }
        let i = probe(&p).unwrap();
        let f = open_video(&p, 0, OpenOptions::default()).unwrap().get(0).unwrap();
        let [x, y, w, h] = f.crop.map(|v| v as usize);
        assert_eq!((i.video[0].width, i.video[0].height, w, h), (720, 486, 720, 486), "{name}");
        let rgb = matches!(f.layout, Layout::Rgba);
        let (n, at) = if rgb { (4, 1) } else { (1, 0) };
        let own: Vec<u8> = f.pb.map_read(0, |d, row| (y..y + h).flat_map(|l| d[l * row + x * n..][..w * n].iter().copied().skip(at).step_by(n).collect::<Vec<_>>()).collect()).unwrap();
        let o = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-frames:v", "1", "-pix_fmt", if rgb { "rgba" } else { "gray" }, "-f", "rawvideo", "-"]);
        let theirs: Vec<u8> = o.iter().copied().skip(at).step_by(n).collect();
        assert_eq!(own.len(), theirs.len(), "{name}");
        let mean = own.iter().zip(&theirs).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / own.len() as f64;
        assert!(mean < if rgb { 1.0 } else { 0.05 }, "{name}: {mean:.2} apart from FFmpeg's on average");
    }
}
/// Pictures a second that recordings are decoded at, forwards from their beginning, three times from nothing: what they are shown at is asked for. 1080i of fields that
/// need others (AVC-LongG of Panasonic, decoded by Pounce), of fields that stand alone (AVC-Intra), XAVC Intra of 4096 by 2160, and ProRes RAW of 4112 by 2176.
#[test]
#[ignore = "a measurement: on a quiet Mac"]
fn speed_of_recordings() {
    home();
    let mut slow = vec![];
    for (name, n) in [
        ("ffmpeg-bugs_trac_ticket4040_AVC-LongG_25_1080-59.94i.MXF", 120i64),
        ("ffmpeg-bugs_trac_ticket3147_VIDEO_Panasonic_AG_HPX_600.MXF", 60),
        ("V-codecs_h264_XAVC_001_4096P25_250MBPS.MXF", 50),
        // (of what was fetched the first 40 pictures are there)
        ("ffmpeg-bugs_trac_ticket7887_Filmplusgear-ProRes-RAW-testfiles-6.mov", 40),
    ] {
        let p = folder().join(name);
        if !p.is_file() {
            pn_base::skips::missing(name);
            continue;
        }
        let (mut rates, mut want) = (vec![], 0.);
        for _ in 0..3 {
            cache::clear();
            let s = open_video(&p, 0, OpenOptions::default()).unwrap();
            want = s.info().rate.fps();
            s.hint(1, 0, 1, 8, 1);
            let t = std::time::Instant::now();
            (0..n).for_each(|k| assert!(!s.get(k).unwrap().concealed));
            rates.push(n as f64 / t.elapsed().as_secs_f64());
        }
        println!("{name}: {rates:.0?} pictures a second, {want:.2} asked for");
        if rates.iter().copied().fold(0., f64::max) < want {
            slow.push(name);
        }
    }
    assert!(slow.is_empty(), "{slow:?}");
}
