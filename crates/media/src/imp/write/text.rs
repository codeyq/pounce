//! Subtitles inside a movie: one track per language, as 3GPP timed text (tx3g) or as WebVTT (wvtt, ISO/IEC 14496-30). Players offer them as choices; none of
//! them is in the picture.
use super::mux::{Media, Muxer, Out, Track, bx, full};
use crate::TextTrack;
use pn_base::*;

/// ISO 639-2/T, as three letters of five bits, for the header; the whole tag goes into `elng`.
pub(super) fn packed(language: &str) -> u16 {
    three(language).bytes().fold(0, |v, b| v << 5 | (b - 0x60) as u16)
}
/// Two tags of one language: what says less ("zho" for "zh-Hans") is it too.
pub fn same_language(a: &str, b: &str) -> bool {
    let whole = |t: &str| t.contains('-');
    a == b || three(a) == three(b) && three(a) != "und" && !(whole(a) && whole(b))
}
pub(super) fn three(language: &str) -> &str {
    match language.split('-').next().unwrap_or("") {
        "zh" | "cmn" | "chi" => "zho",
        "yue" => "yue",
        "en" => "eng",
        "ja" => "jpn",
        "ko" => "kor",
        "fr" | "fre" => "fra",
        "de" | "ger" => "deu",
        "es" => "spa",
        "it" => "ita",
        "pt" => "por",
        "ru" => "rus",
        "th" => "tha",
        "vi" => "vie",
        "id" => "ind",
        "ar" => "ara",
        l if l.len() == 3 && l.bytes().all(|b| b.is_ascii_lowercase()) => l,
        _ => "und",
    }
}
/// Extended language tag; None when nothing is known.
pub(super) fn tag(language: &str) -> Option<Vec<u8>> {
    let l = language.trim();
    (!l.is_empty() && l.is_ascii()).then(|| full(b"elng", 0, 0, Out::default().raw(l).u8(0).0))
}
fn entry() -> Vec<u8> {
    // centred at the bottom, white, no background; players use their own style
    let font = "Helvetica";
    let table = bx(b"ftab", Out::default().u16(1).u16(1).u8(font.len() as u8).raw(font).0);
    bx(
        b"tx3g",
        Out::default()
            .zeros(6)
            .u16(1)
            .u32(0)
            .u8(1)
            .u8(0xff)
            .u32(0)
            .zeros(8)
            .u16(0)
            .u16(0)
            .u16(1)
            .u8(0)
            .u8(18)
            .u32(0xffff_ffff)
            .raw(table)
            .0,
    )
}
fn sample(text: &str) -> Vec<u8> {
    // longer ones cannot be told: the length has 16 bits
    let end = (0..=text.len().min(u16::MAX as usize)).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    Out::default().u16(end as u16).raw(&text.as_bytes()[..end]).0
}
fn entry_vtt() -> Vec<u8> {
    bx(b"wvtt", Out::default().zeros(6).u16(1).raw(bx(b"vttC", "WEBVTT")).0)
}
/// A cue, or a time without any.
fn sample_vtt(text: &str) -> Vec<u8> {
    if text.is_empty() {
        return bx(b"vtte", []);
    }
    // (an empty line would end the cue where the text is written into a file again)
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let text = lines.join("\n").replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    bx(b"vttc", bx(b"payl", text))
}
/// Writes the tracks behind everything else. `length`: of the movie.
pub(super) fn add(m: &mut Muxer, tracks: &[TextTrack], length: Time, vtt: bool) -> Result<()> {
    let scale = m.tracks[0].timescale;
    let at = |t: Time| t.to_scale(scale as i64);
    for t in tracks {
        // (from, text) without holes: nothing is shown between captions
        let mut v: Vec<(i64, &str)> = vec![];
        let mut end = 0;
        let mut cues: Vec<&(Time, Time, String)> = t.cues.iter().filter(|c| c.1 > c.0 && c.0 < length && !c.2.trim().is_empty()).collect();
        cues.sort_by_key(|c| c.0);
        for (a, b, text) in cues {
            let (a, b) = (at((*a).max(Time::ZERO)).max(end), at((*b).min(length)));
            if b <= a {
                continue;
            }
            if a > end {
                v.push((end, ""))
            }
            v.push((a, text));
            end = b
        }
        let Some(last) = v.last().map(|x| x.0) else { continue };
        let mut track = Track::new(Media::Subtitles { language: packed(&t.language), vtt }, scale, (end - last).clamp(1, u32::MAX as i64) as u32);
        track.entry = if vtt { entry_vtt() } else { entry() };
        track.tag = tag(&t.language).unwrap_or_default();
        m.tracks.push(track);
        let k = m.tracks.len() - 1;
        for (pts, text) in v {
            m.sample(k, &if vtt { sample_vtt(text) } else { sample(text) }, pts, true)?
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn languages_and_samples() {
        assert_eq!(packed("und"), 0x55c4);
        assert_eq!((packed("zh-Hans"), packed("en-GB"), packed("xx")), (packed("zho"), packed("eng"), 0x55c4));
        assert_eq!(sample("日"), [0, 3, 0xe6, 0x97, 0xa5]);
        assert_eq!(sample(""), [0, 0]);
        assert_eq!(sample(&"字".repeat(30000)).len(), 2 + 65535);
        for (a, b, same) in [("en", "eng", true), ("de", "ger", true), ("zh-Hans", "zho", true), ("zh-Hans", "zh", true), ("zh-Hans", "zh-Hant", false), ("en", "de", false), ("", "xx", false), ("en-GB", "en-GB", true)] {
            assert!(same_language(a, b) == same && same_language(b, a) == same, "{a} {b}");
        }
        assert!(tag("").is_none() && tag("zh-Hans").is_some_and(|t| t.ends_with(b"zh-Hans\0")));
    }
    /// The boxes of WebVTT as the standard has them (ISO/IEC 14496-30, 7): every track a `text` handler with a `nmhd` and the entry `wvtt` with its `vttC`,
    /// every sample one `vttc` with a `payl` or an empty `vtte`.
    fn boxes_of(b: &[u8]) {
        fn inside<'a>(b: &'a [u8], path: &[&[u8; 4]], out: &mut Vec<&'a [u8]>) {
            let mut at = 0;
            while at + 8 <= b.len() {
                let n = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
                let n = if n == 1 { u64::from_be_bytes(b[at + 8..at + 16].try_into().unwrap()) as usize } else { n };
                assert!(n >= 8 && at + n <= b.len(), "a box of {n} at {at} of {}", b.len());
                if &b[at + 4..at + 8] == path[0] {
                    if path.len() == 1 { out.push(&b[at..at + n]) } else { inside(&b[at + 8..at + n], &path[1..], out) }
                }
                at += n
            }
        }
        let find = |b: &'static [u8], p: &[&[u8; 4]]| { let mut v = vec![]; inside(b, p, &mut v); v };
        let b: &'static [u8] = Box::leak(b.to_vec().into_boxed_slice());
        let tracks = find(b, &[b"moov", b"trak", b"mdia"]);
        let text: Vec<&&[u8]> = tracks.iter().filter(|t| t.windows(4).any(|w| w == b"wvtt")).collect();
        assert_eq!(text.len(), 2);
        for t in text {
            let t: &'static [u8] = &t[8..];
            assert_eq!(&find(t, &[b"hdlr"])[0][16..20], b"text");
            assert_eq!(find(t, &[b"minf", b"nmhd"])[0], [0, 0, 0, 12, b'n', b'm', b'h', b'd', 0, 0, 0, 0]);
            let d = find(t, &[b"minf", b"stbl", b"stsd"])[0];
            // one entry: wvtt, reserved, data reference 1, vttC "WEBVTT"
            assert_eq!(&d[8..], [&[0, 0, 0, 0, 0, 0, 0, 1][..], &[0, 0, 0, 30], b"wvtt", &[0, 0, 0, 0, 0, 0, 0, 1], &[0, 0, 0, 14], b"vttC", b"WEBVTT"].concat());
        }
        let has = |w: &[u8]| b.windows(w.len()).any(|x| x == w);
        assert!(has(&[&[0, 0, 0, 19][..], b"vttc", &[0, 0, 0, 11], b"payltwo"].concat()) && has(&[0, 0, 0, 8, b'v', b't', b't', b'e']));
        assert!(has(b"paylfour &lt; 5 &amp; more") && has("payl二\n行".as_bytes()));
    }
    /// The readers of macOS (AVFoundation, by `swift`): two tracks of WebVTT in their languages, both offered as subtitles, and every cue with its text and times.
    #[cfg(target_os = "macos")]
    fn apple(p: &std::path::Path) {
        let script = r#"
            import AVFoundation
            let a = AVURLAsset(url: URL(fileURLWithPath: CommandLine.arguments[1]))
            let done = DispatchSemaphore(value: 0)
            Task {
                let tracks = try await a.loadTracks(withMediaType: .text)
                for t in tracks {
                    let f = try await t.load(.formatDescriptions)[0]
                    let s = CMFormatDescriptionGetMediaSubType(f)
                    let code = String(bytes: [UInt8(s >> 24 & 255), UInt8(s >> 16 & 255), UInt8(s >> 8 & 255), UInt8(s & 255)], encoding: .ascii)!
                    print(code, try await t.load(.extendedLanguageTag) ?? "-")
                    // what is said when, by the reader of captions of the system
                    let r = try AVAssetReader(asset: a)
                    let o = AVAssetReaderTrackOutput(track: t, outputSettings: nil)
                    let c = AVAssetReaderOutputCaptionAdaptor(assetReaderTrackOutput: o)
                    r.add(o)
                    _ = r.startReading()
                    while let g = c.nextCaptionGroup() {
                        let ms = { (t: CMTime) in Int((t.seconds * 1000).rounded()) }
                        for x in g.captions {
                            print(ms(g.timeRange.start), ms(g.timeRange.end), x.text.replacingOccurrences(of: "\n", with: "/"))
                        }
                    }
                }
                let g = try await a.loadMediaSelectionGroup(for: .legible)
                print("offered", g?.options.count ?? 0)
                done.signal()
            }
            done.wait()
"#;
        let f = p.with_extension("swift");
        std::fs::write(&f, script).unwrap();
        match std::process::Command::new("/usr/bin/swift").arg("-suppress-warnings").arg(&f).arg(p).output() {
            Ok(o) if o.status.success() => assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "wvtt zh-Hans\n480 1200 一\n1200 2000 二/行\n3000 3999 三\nwvtt en\n1000 1500 two\n2000 2500 four < 5 & more\noffered 2"),
            Ok(o) => println!("no swift here: {}", String::from_utf8_lossy(&o.stderr)),
            Err(_) => println!("no swift here"),
        }
    }
    fn ffmpeg(args: &[&std::ffi::OsStr]) -> Option<String> {
        let o = std::process::Command::new("ffmpeg").args(["-hide_banner", "-nostdin", "-v", "error", "-y"]).args(args).output().ok()?;
        assert!(o.status.success() && o.stderr.is_empty(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        Some(String::from_utf8(o.stdout).unwrap())
    }
    /// sub-deliver: beside pictures of a real stream (software H.264 with pictures that come out of their order) the texts are there for another reader,
    /// as text, at their times, and every picture is the one that it was.
    #[test]
    fn pictures_and_texts_in_one_movie() {
        use std::ffi::OsStr;
        let dir = std::env::temp_dir().join(format!("pn-texts-real-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.mp4");
        let o = |s: &'static str| OsStr::new(s);
        let made = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=4", "-c:v", "libx264", "-bf", "3", "-g", "25", "-pix_fmt", "yuv420p"])
            .arg(&a)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return pn_base::skips::missing("ffmpeg");
        }
        let c = pn_demux::open(&a).unwrap();
        let v = c.nth(pn_demux::Kind::Video, 0).unwrap();
        assert!(v.samples.windows(2).any(|w| w[1].pts < w[0].pts), "pictures come out of their order");
        let t = |ms: i64| Time::from_scale(ms, 1000);
        let cue = |a, b, s: &str| (t(a), t(b), s.to_string());
        let tracks = [
            TextTrack { language: "zh-Hans".into(), cues: vec![cue(480, 1200, "一"), cue(1200, 2000, "二\n行"), cue(3000, 3999, "三")] },
            TextTrack { language: "en".into(), cues: vec![cue(1000, 1500, "two"), cue(2000, 2500, "four < 5 & more")] },
        ];
        let pictures = |p: &std::path::Path| ffmpeg(&[o("-i"), p.as_os_str(), o("-map"), o("0:v"), o("-f"), o("framemd5"), o("-")]).unwrap();
        let sums = |s: &str| s.lines().filter(|l| !l.starts_with('#')).map(|l| (l.split(',').nth(2).unwrap().trim().to_string(), l.rsplit(',').next().unwrap().trim().to_string())).collect::<Vec<_>>();
        let was = sums(&pictures(&a));
        assert_eq!(was.len(), 100);
        let (mp4, mov) = (super::super::mux::Brand::Mp4, super::super::mux::Brand::Mov);
        for (name, brand, fast, vtt) in [("b.mp4", mp4, true, false), ("c.mp4", mp4, false, false), ("d.mov", mov, true, false), ("e.mp4", mp4, true, true), ("f.mp4", mp4, false, true)] {
            let p = dir.join(name);
            let mut m = Muxer::create(&p, brand, fast, 0, pn_base::output::Taken::Replace).unwrap();
            let mut x = Track::new(Media::Video { w: 320, h: 180 }, v.timescale as u32, v.samples[0].dur);
            let head = Out::default().zeros(6).u16(1).zeros(16).u16(320).u16(180).u32(0x48_0000).u32(0x48_0000).u32(0).u16(1).zeros(32).u16(24).u16(0xffff);
            x.entry = bx(b"avc1", head.raw(bx(b"avcC", v.atom("avcC").unwrap())).0);
            m.tracks.push(x);
            for s in v.samples.iter() {
                m.sample(0, &c.read_sample(v, s).unwrap(), s.pts, s.sync).unwrap()
            }
            add(&mut m, &tracks, t(4000), vtt).unwrap();
            m.finish().unwrap();
            let is = sums(&pictures(&p));
            assert_eq!(is.iter().map(|x| &x.1).collect::<Vec<_>>(), was.iter().map(|x| &x.1).collect::<Vec<_>>(), "{name}: the pictures");
            assert_eq!(is.len(), 100);
            let w = crate::words(&p).unwrap();
            let kind = if vtt { "webvtt" } else { "timed text" };
            assert_eq!(w.streams.iter().map(|s| (s.language.as_str(), s.codec.as_str(), s.readable)).collect::<Vec<_>>(), [("zh-Hans", kind, true), ("en", kind, true)], "{name}");
            for (k, t) in tracks.iter().enumerate() {
                let is = crate::cues(&p, k as u32).unwrap();
                // (to the tick of the track, 1/12800 s)
                let near = |a: Time, b: Time| (a - b).abs() <= Time::from_scale(1, 12800);
                assert!(is.len() == t.cues.len() && is.iter().zip(&t.cues).all(|(a, b)| near(a.0, b.0) && near(a.1, b.1) && a.2 == b.2), "{name}: {is:?}");
            }
            if vtt {
                boxes_of(&std::fs::read(&p).unwrap());
                #[cfg(target_os = "macos")]
                apple(&p);
                continue;
            }
            for (k, want) in [
                (0, "1\n00:00:00,480 --> 00:00:01,200\n一\n\n2\n00:00:01,200 --> 00:00:02,000\n二\n行\n\n3\n00:00:03,000 --> 00:00:03,999\n三"),
                (1, "1\n00:00:01,000 --> 00:00:01,500\ntwo\n\n2\n00:00:02,000 --> 00:00:02,500\nfour < 5 & more"),
            ] {
                let map = format!("0:s:{k}");
                let text = ffmpeg(&[o("-i"), p.as_os_str(), o("-map"), OsStr::new(&map), o("-f"), o("srt"), o("-")]).unwrap();
                let plain = text.replace("\r\n", "\n").replace("<font face=\"Helvetica\" size=\"18\">", "").replace("</font>", "");
                assert_eq!(plain.trim_end(), want, "{name}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// sub-deliver: the file has the tracks, with their languages, texts and times, for whoever reads it. (The picture track stands for the frames of
    /// an encoder: a movie needs one to lay texts beside.)
    #[test]
    fn a_movie_holds_the_texts() {
        let dir = std::env::temp_dir().join(format!("pn-texts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let t = |ms: i64| Time::from_scale(ms, 1000);
        let cue = |a, b, s: &str| (t(a), t(b), s.to_string());
        let tracks = [
            TextTrack { language: "zh-Hans".into(), cues: vec![cue(1000, 3000, "一"), cue(3000, 4000, "二\n行"), cue(6000, 99_000, "三")] },
            TextTrack { language: "en".into(), cues: vec![cue(3000, 4000, "two"), cue(200, 100, "backwards"), cue(5000, 6000, "  ")] },
        ];
        for (name, brand, fast) in [("a.mp4", super::super::mux::Brand::Mp4, true), ("b.mov", super::super::mux::Brand::Mov, false)] {
            let p = dir.join(name);
            let mut m = Muxer::create(&p, brand, fast, 0, pn_base::output::Taken::Replace).unwrap();
            let mut v = Track::new(Media::Video { w: 16, h: 16 }, 600, 24);
            v.entry = bx(b"jpeg", [0; 78]);
            m.tracks.push(v);
            for i in 0..250 {
                m.sample(0, &[1, 2, 3, 4], i * 24, true).unwrap()
            }
            add(&mut m, &tracks, t(10_000), false).unwrap();
            m.finish().unwrap();
            let w = crate::words(&p).unwrap();
            assert_eq!(w.streams.iter().map(|s| s.language.as_str()).collect::<Vec<_>>(), ["zh-Hans", "en"], "{name} {:?}", w.streams);
            assert!(w.streams.iter().all(|s| s.readable), "{:?}", w.streams);
            let read = |k| crate::cues(&p, k).unwrap();
            assert_eq!(read(0), [cue(1000, 3000, "一"), cue(3000, 4000, "二\n行"), cue(6000, 10_000, "三")], "{name}");
            assert_eq!(read(1), [cue(3000, 4000, "two")], "{name}");
            // somebody else reads them too
            if let Ok(o) = std::process::Command::new("ffprobe")
                .args(["-v", "error", "-select_streams", "s", "-show_entries", "stream=codec_name:stream_tags=language", "-of", "csv=p=0"])
                .arg(&p)
                .output()
            {
                let o = String::from_utf8_lossy(&o.stdout).into_owned();
                assert_eq!(o.lines().map(str::trim).collect::<Vec<_>>(), ["mov_text,chi", "mov_text,eng"].map(|l| if o.contains("zho") { l.replace("chi", "zho") } else { l.into() }), "{o}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
