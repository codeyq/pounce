//! Closed captions (`pn_cea`) in a movie: in the pictures of H.264 and HEVC, as a track of their own beside ProRes (QuickTime `clcp`, CEA-608 as it is), as
//! ancillary data in MXF.
use super::mux::{Media, Muxer, Track, bx};
use crate::*;
use pn_cea::carry::{self, Coding};

fn coding(c: VideoCodec) -> Option<Coding> {
    match c {
        VideoCodec::H264 => Some(Coding::H264),
        VideoCodec::Hevc | VideoCodec::Hevc10 | VideoCodec::Hevc42210 => Some(Coding::Hevc),
        _ => None,
    }
}
/// What has no place for them, in words.
pub fn problem(ext: &str, s: &WriterSettings) -> Option<String> {
    let n = s.rate.nominal() as u32;
    let mxf = ext == "mxf";
    match () {
        _ if !pn_cea::stream::RATES.contains(&n) => Some(format!("closed captions are of 23.976 to 60 frames a second, not of {}", s.rate)),
        _ if mxf && s.op_atom => Some("closed captions are in MXF files of OP1a; choose that pattern".into()),
        _ if mxf && carry::cdp(&[], n, s.rate.is_ntsc(), 0).is_none() => Some(format!("an MXF file holds no closed captions at {} frames a second; choose 23.976, 24, 25, 29.97, 30, 50, 59.94 or 60", s.rate)),
        _ if mxf => None,
        _ if coding(s.codec).is_some() => None,
        _ if s.codec.is_prores() && matches!(ext, "mov" | "qt") => None,
        _ => Some("closed captions are of H.264, H.265 and ProRes movies and of MXF files; choose one of them, or subtitle tracks (embed_as timed_text)".into()),
    }
}
/// The coded picture with the captions of its frame. None: it has none, or they are not in the pictures.
pub fn in_picture(s: &WriterSettings, frame: i64, d: &[u8]) -> Result<Option<Vec<u8>>> {
    let Some((c, coding)) = s.captions.as_ref().zip(coding(s.codec)) else { return Ok(None) };
    carry::into_picture(coding, d, &c.frame(frame)).context("a picture whose units have no lengths").map(Some)
}
/// A picture with the closed captions of another of the same track, where that has some.
pub fn kept(t: &pn_demux::Track, old: &[u8], new: Vec<u8>) -> Vec<u8> {
    let coding = match t.codec.as_str() {
        "h264" => Coding::H264,
        "hevc" => Coding::Hevc,
        _ => return new,
    };
    let said = carry::of_picture(coding, old, 4);
    if said.is_empty() { new } else { carry::into_picture(coding, &new, &said).unwrap_or(new) }
}
/// The track beside pictures that have no place for captions (QuickTime File Format, closed captioning media): a sample a frame, a box of pairs for every field.
pub fn add(m: &mut Muxer, s: &WriterSettings) -> Result<()> {
    let Some(c) = s.captions.as_ref().filter(|_| coding(s.codec).is_none()) else { return Ok(()) };
    let (frames, unit, scale) = (m.progress(0).0 as i64, m.tracks[0].unit, m.tracks[0].timescale);
    let mut t = Track::new(Media::Captions, scale, unit);
    t.language = c.languages.first().map(|l| super::text::three(l).to_string()).unwrap_or_default();
    t.entry = bx(b"c608", [0, 0, 0, 0, 0, 0, 0, 1]);
    m.tracks.push(t);
    let k = m.tracks.len() - 1;
    for n in 0..frames {
        let mut d = bx(b"cdat", c.field(n, 0).concat());
        if c.languages.len() > 1 {
            d.extend(bx(b"cdt2", c.field(n, 1).concat()));
        }
        m.sample(k, &d, n * unit as i64, true)?;
    }
    Ok(())
}
/// The ancillary data of a frame in MXF.
pub fn ancillary(s: &pn_cea::stream::Stream, ntsc: bool, frame: u64) -> Vec<u8> {
    let cdp = carry::cdp(&s.frame(frame as i64), s.fps(), ntsc, frame as u16).unwrap_or_default();
    // (DID 61h, SDID 01h: a caption distribution packet, ST 334-1; line 9 is where it is looked for)
    carry::anc(&[(9, 0x61, 0x01, &cdp)])
}
#[cfg(test)]
mod tests {
    use super::super::mux::{Brand, Out};
    use super::*;
    use pn_cea::stream::{Service, Stream};
    use pn_cea::{Caption, Cell, Row};
    use std::ffi::OsStr;
    use std::process::Command;
    use std::sync::Arc;

    const NTSC: FrameRate = FrameRate { num: 30000, den: 1001 };
    fn caption(from: i64, to: i64, lines: &[&str]) -> Caption {
        let n = lines.len();
        let row = |(i, t): (usize, &&str)| Row { row: 15 - n + i, col: (32 - t.chars().count()) / 2, cells: t.chars().map(Cell::plain).collect() };
        Caption { from, to, rows: lines.iter().enumerate().map(row).collect() }
    }
    fn captions() -> (Arc<Stream>, Vec<(i64, i64, String)>, Vec<(i64, i64, String)>) {
        let one = vec![caption(40, 75, &["¿Qué dice él?"]), caption(75, 110, &["First line", "and the second"])];
        let two = vec![caption(60, 100, &["Una otra lengua"])];
        let plain = |v: &[Caption]| v.iter().map(|c| (c.from, c.to, c.rows.iter().map(Row::text).collect::<Vec<_>>().join("\n"))).collect::<Vec<_>>();
        let (a, b) = (plain(&one), plain(&two));
        let (s, told) = Stream::new(&[Service { language: "eng".into(), captions: one }, Service { language: "spa".into(), captions: two }], 30);
        assert!(told.iter().all(|t| *t == Default::default()), "{told:?}");
        (Arc::new(s), a, b)
    }
    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pn-closed-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    use std::path::PathBuf;
    fn ffmpeg(args: &[&OsStr]) -> Option<String> {
        let o = Command::new("ffmpeg").args(["-hide_banner", "-nostdin", "-v", "error", "-y"]).args(args).output().ok()?;
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        Some(String::from_utf8_lossy(&o.stdout).into_owned())
    }
    fn o(s: &'static str) -> &'static OsStr {
        OsStr::new(s)
    }
    /// What our own reader finds, stream by stream, in frames.
    fn read(p: &Path) -> Vec<(String, Vec<(i64, i64, String)>)> {
        let w = crate::words(p).unwrap();
        let of = |k: usize| crate::cues(p, k as u32).unwrap().into_iter().map(|c| (NTSC.to_frame_round(c.0), NTSC.to_frame_round(c.1), c.2)).collect();
        w.streams.iter().enumerate().map(|(k, s)| (s.codec.clone(), of(k))).collect()
    }
    /// What FFmpeg reads of the first language (CC1), in frames. (It shows a caption when its command has come for the second time.)
    fn theirs(text: &str) -> Vec<(i64, i64, String)> {
        let at = |s: &str| {
            let v: Vec<i64> = s.trim().split([':', ',']).map(|x| x.parse().unwrap()).collect();
            NTSC.to_frame_round(Time::from_scale(((v[0] * 60 + v[1]) * 60 + v[2]) * 1000 + v[3], 1000))
        };
        let one = |b: &str| {
            let mut l = b.lines().skip(1);
            let (a, z) = l.next()?.split_once("-->")?;
            let words: Vec<String> = l.map(|x| x.replace("\\h", " ").replace("{\\an7}", "").replace("<font face=\"Monospace\">", "").replace("</font>", "").trim().to_string()).filter(|x| !x.is_empty()).collect();
            Some((at(a), at(z), words.join("\n")))
        };
        text.replace("\r\n", "\n").split("\n\n").filter_map(one).collect()
    }
    fn near(got: &[(i64, i64, String)], want: &[(i64, i64, String)], name: &str) {
        assert_eq!(got.len(), want.len(), "{name}: {got:?}");
        for (g, w) in got.iter().zip(want) {
            assert!((0..=1).contains(&(g.0 - w.0)) && (g.1 - w.1).abs() <= 1 && g.2 == w.2, "{name}: {g:?} {w:?}");
        }
    }
    fn settings(codec: VideoCodec, c: &Arc<Stream>) -> WriterSettings {
        WriterSettings { codec, width: 320, height: 180, rate: NTSC, captions: Some(c.clone()), audio: AudioCodec::None, ..Default::default() }
    }
    const SOURCE: &str = "testsrc2=s=320x180:r=30000/1001:d=4";
    /// sub-cc-broadcast: captions embedded in pictures that come out of their order, H.264 and HEVC: every frame has its own, both languages and both standards
    /// are read at their frames by us and by FFmpeg, and every picture is the one that it was.
    #[test]
    fn captions_in_pictures() {
        let d = dir("pictures");
        let (c, one, two) = captions();
        for (codec, name, entry, box_, args) in [
            (VideoCodec::H264, "h264", b"avc1", b"avcC", &["-c:v", "libx264", "-bf", "3", "-g", "30"][..]),
            (VideoCodec::Hevc, "hevc", b"hvc1", b"hvcC", &["-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", "log-level=error:bframes=3:keyint=30"]),
        ] {
            let a = d.join(format!("{name}.mp4"));
            let made = Command::new("ffmpeg").args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", SOURCE]).args(args).args(["-threads", "4", "-pix_fmt", "yuv420p"]).arg(&a).status();
            if !made.is_ok_and(|s| s.success()) {
                return pn_base::skips::missing("ffmpeg");
            }
            assert!(read(&a).is_empty(), "there are none yet");
            let src = pn_demux::open(&a).unwrap();
            let v = src.nth(pn_demux::Kind::Video, 0).unwrap();
            let unit = v.samples[0].dur as i64;
            assert!(v.samples.windows(2).any(|w| w[1].pts < w[0].pts), "pictures come out of their order");
            let b = d.join(format!("{name}-said.mp4"));
            let s = settings(codec, &c);
            let mut m = Muxer::create(&b, Brand::Mp4, true, 0, pn_base::output::Taken::Replace).unwrap();
            let mut t = Track::new(Media::Video { w: 320, h: 180 }, v.timescale as u32, unit as u32);
            let head = Out::default().zeros(6).u16(1).zeros(16).u16(320).u16(180).u32(0x48_0000).u32(0x48_0000).u32(0).u16(1).zeros(32).u16(24).u16(0xffff);
            t.entry = bx(entry, head.raw(bx(box_, v.atom(std::str::from_utf8(box_).unwrap()).unwrap())).0);
            m.tracks.push(t);
            for x in v.samples.iter() {
                let p = in_picture(&s, x.pts / unit, &src.read_sample(v, x).unwrap()).unwrap().unwrap();
                // (twice is once: a picture has one set)
                assert_eq!(in_picture(&s, x.pts / unit, &p).unwrap().unwrap(), p);
                m.sample(0, &p, x.pts, x.sync).unwrap()
            }
            add(&mut m, &s).unwrap();
            m.finish().unwrap();
            let sums = |p: &Path| ffmpeg(&[o("-i"), p.as_os_str(), o("-map"), o("0:v"), o("-f"), o("framemd5"), o("-")]).unwrap().lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().to_string()).collect::<Vec<_>>();
            let was = sums(&a);
            assert!(was.len() == 120 && was == sums(&b), "{name}: the pictures");
            assert_eq!(read(&b), [("cea-608".to_string(), one.clone()), ("cea-608 cc3".into(), two.clone()), ("cea-708".into(), one.clone()), ("cea-708 service 2".into(), two.clone())], "{name}");
            let movie = format!("movie={}[out0+subcc]", b.display());
            let text = ffmpeg(&[o("-f"), o("lavfi"), o("-i"), OsStr::new(&movie), o("-map"), o("0:s"), o("-f"), o("srt"), o("-")]).unwrap();
            near(&theirs(&text), &one, name);
            // the same without an index: the reader of transport streams
            let ts = d.join(format!("{name}.ts"));
            ffmpeg(&[o("-i"), b.as_os_str(), o("-c"), o("copy"), ts.as_os_str()]).unwrap();
            assert_eq!(read(&ts)[0], ("cea-608".to_string(), one.clone()), "{name}.ts");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Pictures that are put into a finished movie (out-patch) keep the captions of those that they replace.
    #[test]
    fn a_patch_keeps_captions() {
        let d = dir("patch");
        let (c, one, _) = captions();
        let (a, b, said) = (d.join("a.mp4"), d.join("b.mp4"), d.join("said.mp4"));
        for (f, src) in [(&a, SOURCE), (&b, "mandelbrot=s=320x180:r=30000/1001,trim=end_frame=20")] {
            let made = Command::new("ffmpeg").args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", src, "-c:v", "libx264", "-g", "1", "-threads", "4", "-pix_fmt", "yuv420p"]).arg(f).status();
            if !made.is_ok_and(|s| s.success()) {
                return pn_base::skips::missing("ffmpeg");
            }
        }
        let src = pn_demux::open(&a).unwrap();
        let v = src.nth(pn_demux::Kind::Video, 0).unwrap();
        let unit = v.samples[0].dur as i64;
        let s = settings(VideoCodec::H264, &c);
        let mut m = Muxer::create(&said, Brand::Mp4, true, 0, pn_base::output::Taken::Replace).unwrap();
        let mut t = Track::new(Media::Video { w: 320, h: 180 }, v.timescale as u32, unit as u32);
        let head = Out::default().zeros(6).u16(1).zeros(16).u16(320).u16(180).u32(0x48_0000).u32(0x48_0000).u32(0).u16(1).zeros(32).u16(24).u16(0xffff);
        t.entry = bx(b"avc1", head.raw(bx(b"avcC", v.atom("avcC").unwrap())).0);
        m.tracks.push(t);
        for x in v.samples.iter() {
            m.sample(0, &in_picture(&s, x.pts / unit, &src.read_sample(v, x).unwrap()).unwrap().unwrap(), x.pts, x.sync).unwrap()
        }
        m.finish().unwrap();
        let out = d.join("out.mp4");
        super::super::patch::patch_to(&said, &b, 60, &out, pn_base::output::Taken::Replace).unwrap();
        assert_eq!(read(&out)[0], ("cea-608".to_string(), one));
        let sums = |p: &Path| ffmpeg(&[o("-i"), p.as_os_str(), o("-map"), o("0:v"), o("-f"), o("framemd5"), o("-")]).unwrap().lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().to_string()).collect::<Vec<_>>();
        let (was, with, is) = (sums(&a), sums(&b), sums(&out));
        assert_eq!((&is[..60], &is[60..80], &is[80..]), (&was[..60], &with[..], &was[80..]));
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// The same of MPEG-2: user data behind the header of each picture.
    #[test]
    fn captions_in_mpeg2() {
        let d = dir("mpeg2");
        let (c, one, _) = captions();
        let a = d.join("a.ts");
        let made = Command::new("ffmpeg").args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", SOURCE, "-c:v", "mpeg2video", "-q:v", "3", "-bf", "2", "-g", "15", "-threads", "4"]).arg(&a).status();
        if !made.is_ok_and(|s| s.success()) {
            return pn_base::skips::missing("ffmpeg");
        }
        assert!(read(&a).is_empty());
        let src = pn_demux::open(&a).unwrap();
        let v = src.nth(pn_demux::Kind::Video, 0).unwrap();
        let mut order: Vec<i64> = v.samples.iter().map(|s| s.pts).collect();
        order.sort_unstable();
        let b = d.join("b.mov");
        let mut m = Muxer::create(&b, Brand::Mov, true, 0, pn_base::output::Taken::Replace).unwrap();
        let mut t = Track::new(Media::Video { w: 320, h: 180 }, 30000, 1001);
        t.entry = bx(b"m2v1", Out::default().zeros(6).u16(1).zeros(16).u16(320).u16(180).u32(0x48_0000).u32(0x48_0000).u32(0).u16(1).zeros(32).u16(24).u16(0xffff).0);
        m.tracks.push(t);
        for x in v.samples.iter() {
            let n = order.iter().position(|p| *p == x.pts).unwrap() as i64;
            let p = src.read_sample(v, x).unwrap();
            let q = carry::into_picture(Coding::Mpeg2, &p, &c.frame(n)).unwrap();
            assert_eq!(carry::into_picture(Coding::Mpeg2, &q, &c.frame(n)).unwrap(), q, "a picture has one set");
            m.sample(0, &q, n * 1001, x.sync).unwrap()
        }
        m.finish().unwrap();
        let sums = |p: &Path| ffmpeg(&[o("-i"), p.as_os_str(), o("-map"), o("0:v"), o("-f"), o("framemd5"), o("-")]).unwrap().lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(sums(&a), sums(&b), "the pictures");
        let got = read(&b);
        assert_eq!(got.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), pn_demux::texts::CAPTIONS, "{got:?}");
        assert_eq!((&got[0].1, &got[2].1), (&one, &one));
        let movie = format!("movie={}[out0+subcc]", b.display());
        let text = ffmpeg(&[o("-f"), o("lavfi"), o("-i"), OsStr::new(&movie), o("-map"), o("0:s"), o("-f"), o("srt"), o("-")]).unwrap();
        near(&theirs(&text), &one, "mpeg2");
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// What the reader of captions of macOS finds in a track (AVFoundation, by `swift`): line by line, in frames.
    #[cfg(target_os = "macos")]
    fn apple(p: &Path, want: &str) {
        let script = r#"
            import AVFoundation
            let a = AVURLAsset(url: URL(fileURLWithPath: CommandLine.arguments[1]))
            let done = DispatchSemaphore(value: 0)
            Task {
                for t in try await a.loadTracks(withMediaType: .closedCaption) {
                    let r = try AVAssetReader(asset: a)
                    let o = AVAssetReaderTrackOutput(track: t, outputSettings: nil)
                    let c = AVAssetReaderOutputCaptionAdaptor(assetReaderTrackOutput: o)
                    r.add(o)
                    _ = r.startReading()
                    let n = { (t: CMTime) in Int((t.seconds * 30000 / 1001).rounded()) }
                    while let g = c.nextCaptionGroup() {
                        for x in g.captions { print(n(g.timeRange.start), n(g.timeRange.end), x.text) }
                    }
                }
                done.signal()
            }
            _ = done.wait(timeout: .now() + 30)
"#;
        let f = p.with_extension("swift");
        std::fs::write(&f, script).unwrap();
        match Command::new("/usr/bin/swift").arg("-suppress-warnings").arg(&f).arg(p).output() {
            Ok(o) if o.status.success() => assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), want),
            Ok(o) => println!("no swift here: {}", String::from_utf8_lossy(&o.stderr)),
            Err(_) => println!("no swift here"),
        }
    }
    /// Beside pictures that have no place for them (ProRes): a track of CEA-608, with both languages.
    #[test]
    fn a_caption_track() {
        let d = dir("track");
        let (c, one, two) = captions();
        let p = d.join("a.mov");
        let s = settings(VideoCodec::Prores422, &c);
        let mut m = Muxer::create(&p, Brand::Mov, true, 0, pn_base::output::Taken::Replace).unwrap();
        let mut v = Track::new(Media::Video { w: 16, h: 16 }, 30000, 1001);
        v.entry = bx(b"jpeg", [0; 78]);
        m.tracks.push(v);
        for i in 0..120 {
            assert!(in_picture(&s, i, &[1, 2, 3, 4]).unwrap().is_none());
            m.sample(0, &[1, 2, 3, 4], i * 1001, true).unwrap()
        }
        add(&mut m, &s).unwrap();
        m.finish().unwrap();
        assert_eq!(read(&p), [("cea-608".to_string(), one.clone()), ("cea-608 cc3".into(), two)]);
        if let Some(text) = ffmpeg(&[o("-i"), p.as_os_str(), o("-map"), o("0:s"), o("-f"), o("srt"), o("-")]) {
            near(&theirs(&text), &one, "track");
        }
        #[cfg(target_os = "macos")]
        apple(&p, "40 75 ¿Qué dice él?\n75 110 First line\n75 110 and the second");
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// MXF: ancillary data of every frame beside pictures and sound (ST 436), which FFmpeg turns into line 21 again.
    #[test]
    fn captions_in_mxf() {
        let d = dir("mxf");
        let (c, one, two) = captions();
        let p = d.join("a.mxf");
        let s = WriterSettings { width: 1280, height: 720, audio: AudioCodec::Pcm24, replace: true, ..settings(VideoCodec::DnxhrLb, &c) };
        let mut w = crate::create_writer(&p, &s).unwrap();
        for n in 0..120 {
            let pb = w.pixel_buffer().unwrap();
            w.append_video(n, pb.freeze()).unwrap();
            w.append_stream(0, &vec![0.25; 2 * 1602]).unwrap();
        }
        w.finish_named().unwrap();
        let want = [("cea-608".to_string(), one.clone()), ("cea-608 cc3".into(), two.clone()), ("cea-708".into(), one.clone()), ("cea-708 service 2".into(), two)];
        assert_eq!(read(&p), want);
        // the keys of data in a content package (ST 379-2, ST 436), as another program writes them
        let x = pn_demux::open(&p).unwrap();
        for s in x.tracks.iter().find(|t| t.codec == "anc").unwrap().samples.iter() {
            assert_eq!(x.reader.read_vec(s.offset - 20, 16).unwrap(), [0x06, 0x0e, 0x2b, 0x34, 0x01, 0x02, 0x01, 0x01, 0x0d, 0x01, 0x03, 0x01, 0x17, 0x01, 0x02, 0x01]);
        }
        let info = crate::probe(&p).unwrap();
        assert_eq!((info.video.len(), info.audio.len(), info.video[0].frames), (1, 1, 120));
        let scc = d.join("a.scc");
        let there = Command::new("ffmpeg").args(["-hide_banner", "-bsfs"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("smpte436m_to_eia608"));
        if there {
            ffmpeg(&[o("-i"), p.as_os_str(), o("-map"), o("0:d"), o("-c"), o("copy"), o("-bsf"), o("smpte436m_to_eia608"), scc.as_os_str()]).unwrap();
            let text = ffmpeg(&[o("-i"), scc.as_os_str(), o("-f"), o("srt"), o("-")]).unwrap();
            assert_eq!(theirs(&text).iter().map(|t| t.2.clone()).collect::<Vec<_>>(), one.iter().map(|t| t.2.clone()).collect::<Vec<_>>());
        }
        // a pattern and a rate that have no place for them say so
        assert!(problem("mxf", &WriterSettings { op_atom: true, ..s.clone() }).unwrap().contains("OP1a"));
        assert!(problem("mxf", &WriterSettings { rate: FrameRate::new(48, 1), ..s.clone() }).unwrap().contains("48"));
        assert!(problem("mp4", &WriterSettings { codec: VideoCodec::Av1, ..s.clone() }).is_some() && problem("mov", &WriterSettings { codec: VideoCodec::Prores422, ..s }).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
