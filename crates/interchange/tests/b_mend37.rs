//! What a list counts by is read in it: an event without a speed is as long in its source as in the film. What nothing tells is as the project, or as all of the media are.
use pn_base::*;
use pn_interchange::*;
use pn_model::*;

const FILM: FrameRate = FrameRate::new(24000, 1001);
const PAL: FrameRate = FrameRate::new(25, 1);
const NTSC: FrameRate = FrameRate::new(30000, 1001);
const ALL: [FrameRate; 6] = [FILM, PAL, NTSC, FrameRate::new(50, 1), FrameRate::new(60000, 1001), FrameRate::new(24, 1)];
fn project(own: FrameRate, chosen: bool, media: &[(&str, FrameRate)]) -> Project {
    let mut p = Project { default_rate: own, default_chosen: chosen, ..Default::default() };
    for (name, rate) in media {
        let d = rate.from_frame(rate.nominal() * 600);
        let v = VideoStream { codec: "h264".into(), rate: *rate, duration: d, frames: rate.nominal() * 600, width: 1920, height: 1080, par: 1.0, ..Default::default() };
        p.add_media(MediaItem { name: name.to_string(), path: format!("/m/{name}"), info: MediaInfo { duration: d, video: vec![v], ..Default::default() }, offline: true, ..Default::default() });
    }
    p
}
fn read(p: &Project, text: &str) -> (Project, SequenceRef, Vec<String>) {
    let mut q = p.clone();
    let r = import(&mut q, text.as_bytes(), "edl", &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}\n{text}"));
    assert_eq!(pn_model::validate::validate(&q), Vec::<String>::new());
    let s = q.seq(r.sequences[0]).unwrap().clone();
    (q, s, r.warnings.iter().map(|w| w.to_string()).collect())
}
/// Twenty shots; `more`: the source of sound is so many frames longer.
fn list(rate: FrameRate, drop: bool, channel: &str, more: i64) -> String {
    let tc = |n: i64| rate.timecode(n, drop);
    let mut at = rate.parse_timecode(if drop { "00:59:50;00" } else { "00:59:50:00" }).unwrap().0;
    let mut s = format!("TITLE: x\nFCM: {}\n\n", if drop { "DROP FRAME" } else { "NON-DROP FRAME" });
    for i in 0..20i64 {
        let n = rate.nominal();
        let (src, len) = (n * (3600 + 31 * i) + i * 11 % n, n * 3 + i * 7 % n);
        s += &format!("{:03}  R{i:03}     {channel:5} C        {} {} {} {}\n* FROM CLIP NAME: shot {i}\n", i + 1, tc(src), tc(src + len + more), tc(at), tc(at + len));
        at += len
    }
    s
}
/// Whatever the project makes: a list counts as it is written, with no clip faster or slower.
#[test]
fn lists_of_every_rate_in_every_project() {
    let mut bad = vec![];
    for (rate, drop) in [(FILM, false), (FrameRate::new(24, 1), false), (PAL, false), (NTSC, true), (NTSC, false), (FrameRate::new(50, 1), false), (FrameRate::new(60000, 1001), true)] {
        for own in ALL {
            for (channel, more) in [("V", 0), ("A", 0), ("A", 1), ("B", 0)] {
                let (_, s, said) = read(&project(own, true, &[]), &list(rate, drop, channel, more));
                // (which of two that count alike the list does not say: the project's own, else the one that is met more often)
                let want = if own.nominal() == rate.nominal() && (!drop || own.is_ntsc()) { own } else if rate.den == 1 && rate.nominal() == 24 { FILM } else { rate };
                let clips: Vec<&ClipRef> = s.video.iter().chain(&s.audio).flat_map(|t| &t.clips).collect();
                let fast = clips.iter().filter(|c| c.speed != 1.0 || c.freeze).count();
                if s.rate != want || fast > 0 || clips.len() < 20 {
                    bad.push(format!("{rate} (drop {drop}) {channel}+{more} in {own}: {} clips at {}, {fast} faster: {said:?}", clips.len(), s.rate))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of them: {:#?}", bad.len(), &bad[..bad.len().min(8)]);
}
fn short(name: &str) -> String {
    format!("TITLE: x\nFCM: NON-DROP FRAME\n\n001  AX       V     C        00:00:02:00 00:00:04:10 01:00:00:00 01:00:02:10\n* FROM CLIP NAME: {name}\n\n002  AX       V     C        00:00:10:00 00:00:11:00 01:00:02:10 01:00:03:10\n* FROM CLIP NAME: other.mov\n")
}
/// Two events that tell nothing: as all of the media count where they are there, else as the project; pictures of 50 a second say nothing of a list whose frames are all below 25.
#[test]
fn where_nothing_tells() {
    let of = |own: FrameRate, media: &[(&str, FrameRate)]| read(&project(own, true, media), &short("a.mov"));
    let (_, s, said) = of(FILM, &[("a.mov", PAL), ("other.mov", PAL)]);
    assert_eq!(s.rate, PAL);
    assert!(said.iter().any(|w| w.contains("as its media; rate says another one")), "{said:?}");
    assert_eq!(of(FILM, &[("a.mov", PAL)]).1.rate, FILM, "one of them is not there");
    assert_eq!(of(FILM, &[("a.mov", PAL), ("other.mov", NTSC)]).1.rate, FILM, "they do not count alike");
    let fifty = FrameRate::new(50, 1);
    assert_eq!(of(PAL, &[("a.mov", fifty), ("other.mov", fifty)]).1.rate, PAL, "filmed for slow motion");
    assert_eq!(of(FILM, &[]).1.rate, FILM);
    // by a Windows path alone
    let paths = short("take 1").replace("* FROM CLIP NAME: take 1", "* FROM CLIP NAME: take 1\n* FROM CLIP: S:\\films\\day 1\\a.mov");
    assert_eq!(read(&project(FILM, true, &[("a.mov", PAL), ("other.mov", PAL)]), &paths).1.rate, PAL);
    // the names of two recordings that count otherwise say nothing
    let mut p = project(FILM, true, &[("a.mov", PAL), ("other.mov", PAL)]);
    let mut twice = MediaItem::clone(p.media.values().next().unwrap());
    (twice.id, twice.path) = (0, "/n/a.mov".into());
    twice.info.video[0].rate = NTSC;
    p.add_media(twice);
    assert_eq!(read(&p, &short("a.mov")).1.rate, FILM);
}
/// A sound whose source is a frame longer or shorter than its place is as fast as it was; a picture, or a sound that differs by more, has the speed that the lengths say.
#[test]
fn a_frame_more_of_sound() {
    let ev = |n: u32, ch: &str, out: &str| format!("{n:03}  SR{n:03}   {ch}     C        10:00:00:00 {out} 01:00:0{n}:00 01:00:0{n}:20\n* FROM CLIP NAME: s{n}\n");
    let text = format!("TITLE: x\nFCM: NON-DROP FRAME\n{}{}{}{}", ev(1, "A", "10:00:00:21"), ev(2, "A", "10:00:00:19"), ev(3, "A", "10:00:01:06"), ev(4, "V", "10:00:00:21"));
    let (_, s, _) = read(&project(FILM, true, &[]), &text);
    let speeds = |t: &TrackRef| t.clips.iter().map(|c| c.speed).collect::<Vec<_>>();
    assert_eq!((speeds(&s.audio[0]), speeds(&s.video[0])), (vec![1.0, 1.0, 1.5], vec![21.0 / 20.0]));
}
/// A recorder that counts 30 in a film at 23.976: what it recorded lies where it was said, in its medium too; the film and its other sources are as they were.
#[test]
fn a_recorder_that_counts_by_itself() {
    let s = list(FILM, false, "V", 0) + "021  SR39     A     C        17:52:28:26 17:52:29:22 01:00:10:16 01:00:11:13\n* FROM CLIP NAME: 75F-4\n022  SR39     A     C        17:52:32:27 17:52:38:04 01:00:11:13 01:00:16:19\n* FROM CLIP NAME: 75F-4\n";
    let mut p = project(FILM, true, &[]);
    let start = NTSC.parse_timecode("17:52:20:00").unwrap().0;
    let a = AudioStream { channels: 2, sample_rate: 48000, duration: Time::SECOND * 60, ..Default::default() };
    p.add_media(MediaItem { name: "SR39".into(), path: "/m/SR39.wav".into(), info: MediaInfo { duration: Time::SECOND * 60, audio: vec![a], start_tc: Some(start), tc_rate: Some(NTSC), ..Default::default() }, offline: true, ..Default::default() });
    let (q, s, said) = read(&p, &s);
    let sounds = &s.audio[0].clips;
    assert_eq!((s.rate, sounds.len()), (FILM, 2), "{said:?}");
    for (c, n) in sounds.iter().zip([266i64, 387]) {
        assert_eq!((q.media[&c.media].name.as_str(), c.speed), ("SR39", 1.0), "{said:?}");
        assert!((c.src_in - NTSC.from_frame(n)).abs() < Time::SECOND / 1000, "{} s in it", c.src_in.secs());
    }
    assert!(said.iter().any(|w| w.contains("counts its frames otherwise") && w.contains("SR39")), "{said:?}");
}
/// Music without timecode is heard from its beginning, and that is said; the timecodes of the rest of a recording are not those of the part without one.
#[test]
fn sound_without_timecode() {
    let text = "TITLE: x\nFCM: NON-DROP FRAME\n001  SR001    A     C        10:00:05:00 10:00:07:00 01:00:00:00 01:00:02:00\n* FROM CLIP NAME: a\n* SOURCE FILE: SR001\n002  SR001    A     C        00:00:00:00 00:00:00:00 01:00:02:00 01:00:04:00\n* FROM CLIP NAME: b\n* SOURCE FILE: SR001\n003  MUSIC    A2    C        00:00:00:00 00:00:00:00 01:00:00:00 01:00:04:00\n* FROM CLIP NAME: song.wav\n* SOURCE FILE: song.wav\n004  GFX      V     C        00:00:00:00 00:00:00:00 01:00:00:00 01:00:04:00\n* FROM CLIP NAME: card.png\n";
    let mut p = project(FILM, true, &[]);
    let a = AudioStream { channels: 2, sample_rate: 48000, duration: Time::SECOND * 60, ..Default::default() };
    // (a wave file says when it was written)
    let song = p.add_media(MediaItem { name: "song.wav".into(), path: "/m/song.wav".into(), info: MediaInfo { duration: Time::SECOND * 60, audio: vec![a], start_tc: Some(1_000_000), tc_rate: Some(FILM), ..Default::default() }, offline: true, ..Default::default() });
    let (q, s, said) = read(&p, text);
    let m = s.audio[1].clips[0].clone();
    assert_eq!((m.media, m.src_in, m.freeze, m.speed), (song, Time::ZERO, false, 1.0), "{said:?}");
    assert!(s.audio[0].clips.iter().all(|c| !c.freeze && c.src_in < Time::SECOND) && q.media[&s.audio[0].clips[0].media].info.duration < Time::SECOND * 60, "its first timecode is 10:00:05:00");
    assert!(s.video[0].clips[0].freeze, "a picture stands still");
    assert!(said.iter().any(|w| w.contains("sound without timecode") && w.contains('2')), "{said:?}");
}
fn lines(ext: &str, t: &str) -> Vec<(String, String)> {
    let k = screenplay::Kind::of(&format!("film.{ext}"), t);
    screenplay::read(t.as_bytes(), k).map(|s| s.lines.into_iter().map(|l| (l.speaker, l.text)).collect()).unwrap_or_default()
}
/// Plain text stays plain text where nobody stands on a line of their own.
#[test]
fn scripts_as_text() {
    let want = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
    assert_eq!(lines("txt", "                    BIG DAY\n                    written by\n                    Anna Lee\n\nINT. KITCHEN - DAY\n\n     BOB\n  By now he is gone.\n"), want(&[("BOB", "By now he is gone.")]));
    assert_eq!(lines("txt", "第一场 内景 厨房 夜\n\n安娜\n我们走吧。\n\n老王\n好。\n\n安娜\n现在。\n"), want(&[("安娜", "我们走吧。"), ("老王", "好。"), ("安娜", "现在。")]));
    assert_eq!(lines("txt", "第一场 内景 厨房 夜\n\n火车六点开\n我们没有伞\n"), want(&[("", "火车六点开"), ("", "我们没有伞")]));
    assert_eq!(lines("txt", "INT. KITCHEN\nWe go now.\nIt is late.\n"), want(&[("", "We go now."), ("", "It is late.")]));
    assert_eq!(lines("txt", "INT. KITCHEN\n\nANNA: We go.\nBOB: Yes.\n"), want(&[("ANNA", "We go."), ("BOB", "Yes.")]));
}
