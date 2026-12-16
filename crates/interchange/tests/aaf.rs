//! AAF (xchg-aaf): what is written is read; files of other programmes parse; what is damaged ends.
mod common;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn item(p: &mut Project, name: &str, audio: &[u32], video: bool, tc: Option<i64>, reel: &str) -> Id {
    let dur = f(5000);
    let v = VideoStream { codec: "prores".into(), width: 1920, height: 1080, coded_w: 1920, coded_h: 1080, rate: R, frames: 5000, duration: dur, bit_depth: 10, chroma: 422, ..Default::default() };
    let a = audio.iter().map(|n| AudioStream { codec: "pcm".into(), channels: *n, sample_rate: 48_000, duration: dur, ..Default::default() }).collect();
    let info = MediaInfo { video: if video { vec![v] } else { vec![] }, audio: a, duration: dur, start_tc: tc, tc_rate: tc.map(|_| R), reel: reel.into(), ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/Volumes/Cards/Day 1 é/{name}"), info, ..Default::default() })
}
fn clip(p: &mut Project, m: Id, at: i64, len: i64, src: i64) -> Clip {
    Clip { id: p.new_id(), media: m, name: p.media[&m].name.clone(), start: f(at), dur: f(len), src_in: f(src), ..Default::default() }
}
fn track(p: &mut Project, name: &str, kind: TrackKind, clips: Vec<Clip>) -> TrackRef {
    Arc::new(Track { id: p.new_id(), name: name.into(), kind, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() })
}
/// Everything that the definition names: media links, levels, dissolves, speeds, sound of several channels.
fn film() -> (Project, Id) {
    let mut p = Project::default();
    let a = item(&mut p, "A001.mov", &[2], true, Some(25 * 3600), "A001");
    let b = item(&mut p, "B002.mov", &[1, 1], true, Some(25 * 7200 + 10), "B002");
    let m = item(&mut p, "music.wav", &[6], false, None, "");
    let mut v: Vec<Clip> = vec![clip(&mut p, a, 0, 100, 200), clip(&mut p, b, 100, 100, 300), clip(&mut p, a, 250, 50, 1000), clip(&mut p, b, 300, 80, 900), clip(&mut p, a, 380, 40, 100)];
    // a dissolve of 20 frames around the first cut, a fade from nothing, and one to nothing
    v[1].head = Some(Transition { dur: f(20), align: 0.5, ..Transition::default() });
    v[2].head = Some(Transition { dur: f(10), align: 0.5, ..Transition::default() });
    v[4].tail = Some(Transition { dur: f(8), ..Transition::default() });
    // twice as fast, back at half the speed, standing still
    v[2].speed = 2.0;
    (v[3].speed, v[3].reverse) = (0.5, true);
    v[4].freeze = true;
    let mut s1: Vec<Clip> = vec![clip(&mut p, a, 0, 100, 200), clip(&mut p, b, 100, 100, 300)];
    s1[0].audio.set_f(schemas::clip_audio(), "volume", -6.0).unwrap();
    let keys = vec![Keyframe::new(f(0), 0.0), Keyframe::new(f(50), -12.0), Keyframe::new(f(100), -3.0)];
    s1[1].stream = 1;
    s1[1].audio.set_keys(schemas::clip_audio(), "volume", keys).unwrap();
    s1[1].audio.set_f(schemas::clip_audio(), "pan", -50.0).unwrap();
    let mut s2: Vec<Clip> = vec![clip(&mut p, m, 20, 300, 0)];
    (s2[0].fade_in, s2[0].fade_out) = (f(12), f(25));
    let video = track(&mut p, "Pictures", TrackKind::Video, v);
    let over = clip(&mut p, b, 40, 30, 50);
    let over = track(&mut p, "", TrackKind::Video, vec![over]);
    let one = track(&mut p, "Dialogue", TrackKind::Audio, s1);
    let two = track(&mut p, "Music", TrackKind::Audio, s2);
    let id = p.add_sequence(Sequence { name: "Cut 3".into(), rate: R, width: 1920, height: 1080, start_tc: f(25 * 3600), video: vec![video, over], audio: vec![one, two], markers: vec![Marker { id: 900, t: f(30), name: "Look".into(), note: "here".into(), ..Default::default() }], ..Default::default() });
    (p, id)
}
fn written(p: &Project, id: Id) -> (Vec<u8>, Vec<Warning>) {
    let (files, notes) = export(p, id, Format::Aaf, &ExportOptions::default()).unwrap();
    assert!(files.len() == 1 && files[0].0.ends_with(".aaf"));
    (files.into_iter().next().unwrap().1, notes)
}
fn read(b: &[u8]) -> (Project, Sequence, ImportReport) {
    let mut q = Project::default();
    let r = import(&mut q, b, "aaf", &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    let s = (**q.seq(r.sequences[0]).unwrap()).clone();
    (q, s, r)
}
#[test]
fn a_timeline_comes_back() {
    let (p, id) = film();
    let (b, notes) = written(&p, id);
    // the same timeline is the same bytes
    assert!(written(&p, id).0 == b);
    let said: Vec<String> = notes.iter().map(|n| n.to_string()).collect();
    assert!(said.iter().any(|n| n.contains("interpolates gain")), "{said:?}");
    let (q, s, r) = read(&b);
    let was = p.seq(id).unwrap();
    assert_eq!((s.name.as_str(), s.rate, s.start_tc, (s.width, s.height)), ("Cut 3", R, was.start_tc, (1920, 1080)));
    assert_eq!((s.video.len(), s.audio.len()), (2, 2), "{:?}", s.audio.iter().map(|t| (&t.name, t.clips.len())).collect::<Vec<_>>());
    assert_eq!(s.video[0].name, "Pictures");
    let path = |q: &Project, c: &Clip| q.media[&c.media].path.clone();
    for (t, u) in was.video.iter().zip(&s.video) {
        assert_eq!(t.clips.len(), u.clips.len());
        for (x, y) in t.clips.iter().zip(&u.clips) {
            assert_eq!((x.start, x.dur, path(&p, x), &x.name), (y.start, y.dur, path(&q, y), &y.name), "{}", x.name);
            assert_eq!((x.speed, x.reverse, x.freeze), (y.speed, y.reverse, y.freeze), "{}", x.name);
            assert!((x.src_in - y.src_in).abs() <= f(1) / 2, "{}: {:?} {:?}", x.name, x.src_in.secs(), y.src_in.secs());
        }
    }
    // dissolves: where, how long, how much before the cut
    let heads = |s: &Sequence| -> Vec<Option<(i64, i64)>> { s.video[0].clips.iter().map(|c| c.head.as_ref().map(|h| (R.to_frame_round(h.dur), (h.align * 100.0) as i64))).collect() };
    assert_eq!(heads(&s)[1], Some((20, 50)));
    assert_eq!(heads(&s)[2].unwrap().0, 10);
    assert_eq!(R.to_frame_round(s.video[0].clips[4].tail.as_ref().unwrap().dur), 8);
    // sound: the stereo recording is one track again, its level and its keyframes are there; the other one is the second stream of its file
    let a = &s.audio[0].clips;
    assert_eq!((a.len(), a[0].channel_mode, a[0].stream, a[1].stream), (2, 0, 0, 1));
    assert_eq!(q.media[&a[1].media].info.audio.iter().map(|x| x.channels).collect::<Vec<_>>(), [1, 1]);
    let level = |c: &Clip, at: i64| c.audio.float(schemas::clip_audio(), "volume", c.key_origin + f(at));
    assert!((level(&a[0], 0) + 6.0).abs() < 0.001, "{}", level(&a[0], 0));
    for (at, want) in [(0, 0.0), (50, -12.0), (100, -3.0)] {
        assert!((level(&a[1], at) - want).abs() < 0.01, "{at}: {}", level(&a[1], at));
    }
    assert!((a[1].audio.float(schemas::clip_audio(), "pan", Time::ZERO) + 50.0).abs() < 0.01);
    // six channels are one clip of six
    let m = &s.audio[1].clips;
    assert_eq!((m.len(), m[0].channel_mode, m[0].start, m[0].dur, q.media[&m[0].media].info.audio[0].channels), (1, 0, f(20), f(300), 6));
    assert_eq!((m[0].fade_in, m[0].fade_out, m[0].head.is_none(), m[0].tail.is_none()), (f(12), f(25), true, true));
    // where the media are, and what they say: the tape and its timecode
    let a = q.media.values().find(|m| m.name == "A001.mov").unwrap();
    assert_eq!((a.path.as_str(), a.info.reel.as_str(), a.info.start_tc, a.info.tc_rate), ("/Volumes/Cards/Day 1 é/A001.mov", "A001", Some(25 * 3600), Some(R)));
    assert_eq!(r.media_created.len(), 3);
}
#[test]
fn sound_that_is_cut_between_frames_is_in_samples() {
    let (mut p, id) = film();
    {
        let s = p.seq_mut(id).unwrap();
        let c = Arc::make_mut(&mut Arc::make_mut(&mut s.audio[1]).clips[0]);
        c.start += Time::from_scale(333, 48_000);
        c.src_in += Time::from_scale(7, 48_000);
    }
    let (b, _) = written(&p, id);
    let (_, s, _) = read(&b);
    let c = &s.audio[1].clips[0];
    assert_eq!((c.start, c.src_in), (f(20) + Time::from_scale(333, 48_000), Time::from_scale(7, 48_000)));
}
#[test]
fn what_is_left_out_is_said() {
    let (mut p, id) = film();
    let t = Clip { id: p.new_id(), kind: ClipKind::Title, name: "Hello".into(), start: f(500), dur: f(50), ..Default::default() };
    let s = p.seq_mut(id).unwrap();
    Arc::make_mut(&mut s.video[0]).clips.push(Arc::new(t));
    Arc::make_mut(&mut s.video[1]).muted = true;
    Arc::make_mut(&mut Arc::make_mut(&mut s.audio[0]).clips[1]).enabled = false;
    let said: Vec<String> = written(&p, id).1.iter().map(|n| n.to_string()).collect();
    for w in ["titles, generators", "hidden tracks", "disabled clips"] {
        assert!(said.iter().any(|n| n.contains(w)), "{w}: {said:?}");
    }
}
/// Damaged anywhere it is read or refused: never a panic, never long, and the project is as it was.
#[test]
fn damaged_files() {
    let (p, id) = film();
    let (b, _) = written(&p, id);
    let mut r = 0x1357_9bdfu32;
    let mut next = move || {
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        r
    };
    let began = std::time::Instant::now();
    let (mut ok, mut bad) = (0, 0);
    for k in 0..1200 {
        let mut x = b.clone();
        for _ in 0..1 + next() % 6 {
            let n = x.len();
            let i = if k % 2 == 0 { n - 1 - next() as usize % (n / 2) } else { next() as usize % n };
            match next() % 3 {
                0 => x[i] = (next() % 256) as u8,
                1 => x[i] ^= 1 << (next() % 8),
                _ => x[i..(i + 4).min(n)].fill([0, 0xff][next() as usize % 2]),
            }
        }
        if next() % 12 == 0 {
            x.truncate(next() as usize % x.len())
        }
        let mut q = Project::default();
        match import(&mut q, &x, "aaf", &ImportOptions::default()) {
            Ok(_) => ok += 1,
            Err(_) => {
                bad += 1;
                assert_eq!(q, Project::default());
            }
        }
        let _ = pn_interchange::inside(&x, Path::new("/x/y Media"));
    }
    assert!(ok > 100 && bad > 100 && began.elapsed().as_secs() < 300, "{ok} {bad} {:?}", began.elapsed());
}
/// A file that another writer made (pyaaf2 1.7, of a timeline of our own): a dissolve, a speed, sound of two channels cut between frames with a level that moves,
/// tapes with a timecode.
#[test]
fn a_file_of_another_writer() {
    let (q, s, r) = read(include_bytes!("aaf/pyaaf2.aaf"));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!((s.name.as_str(), s.rate, s.start_tc, s.video.len(), s.audio.len()), ("Made by pyaaf2", R, f(90_000), 1, 2));
    let v: Vec<(i64, i64, f64, &str)> = s.video[0].clips.iter().map(|c| (R.to_frame_round(c.start), R.to_frame_round(c.dur), c.speed, q.media[&c.media].path.as_str())).collect();
    assert_eq!(v, [(0, 100, 1.0, "/Volumes/Media/shot one.mov"), (100, 70, 1.0, "/Volumes/Media/shot two.mov"), (170, 50, 2.0, "/Volumes/Media/shot one.mov")]);
    assert_eq!(s.video[0].clips.iter().map(|c| R.to_frame_round(c.src_in)).collect::<Vec<_>>(), [20, 50, 300]);
    let h = s.video[0].clips[1].head.as_ref().unwrap();
    assert_eq!((R.to_frame_round(h.dur), h.align), (20, 0.5));
    // the tapes: the first file begins 100 frames into its tape, whose timecode begins at an hour
    let m = |n: &str| q.media.values().find(|m| m.path.ends_with(n)).unwrap();
    assert_eq!((m("one.mov").info.reel.as_str(), m("one.mov").info.start_tc, m("two.mov").info.start_tc), ("CARD7", Some(90_100), Some(180_250)));
    // two sounds of one file, cut between frames, with their level
    assert_eq!(m("one.mov").info.audio.iter().map(|x| x.channels).collect::<Vec<_>>(), [1, 1]);
    for (i, t) in s.audio.iter().enumerate() {
        let c = &t.clips[0];
        assert_eq!((t.name.as_str(), t.clips.len(), c.channel_mode, c.stream), (["Dialogue L", "Dialogue R"][i], 1, 0, i as u32));
        assert_eq!((c.start, c.dur, c.src_in), (f(10), f(100), f(20) + Time::from_scale(7, 48_000)));
        let level = |n: i64| c.audio.float(schemas::clip_audio(), "volume", c.key_origin + f(n));
        assert!(level(0).abs() < 0.01 && (level(50) + 6.02).abs() < 0.01 && level(100).abs() < 0.01, "{} {} {}", level(0), level(50), level(100));
    }
}
/// Files that other programmes made, where they are (the test files of pyaaf2 in target/scratch): each one parses, or says that it holds no timeline.
#[test]
fn files_of_others() {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/pyaaf2-src/pyaaf2-main/tests/test_files");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).chain(std::fs::read_dir(d.join("retimes")).into_iter().flatten().flatten().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == "aaf")).collect();
    files.sort();
    for f in &files {
        let b = std::fs::read(f).unwrap();
        let mut q = Project::default();
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        match import(&mut q, &b, "", &ImportOptions::default()) {
            Ok(r) => {
                let s = q.seq(r.sequences[0]).unwrap();
                assert!(name != "empty.aaf" && s.tracks().map(|t| t.clips.len()).sum::<usize>() > 0, "{name}");
                // the speed maps of Media Composer: the source at every frame
                if f.parent().is_some_and(|p| p.ends_with("retimes")) {
                    let c = &s.video[0].clips[0];
                    assert!(c.remap.len() > 10 && c.remap.windows(2).all(|w| w[0].t < w[1].t), "{name}: {:?}", c.remap.len());
                }
            }
            Err(e) => assert!(name == "empty.aaf" && format!("{e:#}").contains("no composition"), "{name}: {e:#}"),
        }
    }
    if files.is_empty() {
        skips::missing("files of other programmes")
    }
}
/// A file for another reader (`POUNCE_AAF_OUT`): tools outside of this repository read it and say what is in it.
#[test]
fn a_file_for_another_reader() {
    let Some(out) = std::env::var_os("POUNCE_AAF_OUT") else { return };
    let (p, id) = film();
    std::fs::write(out, written(&p, id).0).unwrap();
}
/// The document as a programme reads it that knows nothing of what Pounce says beside it.
fn plain(b: &[u8]) -> Vec<u8> {
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let (from, to) = (wide("Pounce "), wide("Xounce "));
    let mut v = b.to_vec();
    let mut i = 0;
    while let Some(k) = v[i..].windows(from.len()).position(|w| w == from) {
        v[i + k..i + k + to.len()].copy_from_slice(&to);
        i += k + to.len()
    }
    v
}
/// Sound that is routed: what comes back is the same routing, or another way of saying it that sounds the same.
fn routed() -> (Project, Id) {
    let mut p = Project::default();
    let two = item(&mut p, "two.wav", &[2], false, None, "");
    let one = item(&mut p, "one.wav", &[1], false, None, "");
    let six = item(&mut p, "six.wav", &[6], false, None, "");
    let cam = item(&mut p, "cam.mov", &[2, 1], false, None, "");
    let turned = item(&mut p, "turned.wav", &[2], false, None, "");
    p.media_mut(turned).unwrap().channel_order = vec![2, 1];
    let left = item(&mut p, "left.wav", &[2], false, None, "");
    p.media_mut(left).unwrap().channel_mode = 1;
    let mut tracks = vec![];
    let mut add = |p: &mut Project, name: &str, m: Id, set: &dyn Fn(&mut Clip)| {
        let mut c = clip(p, m, 10, 60, 30);
        set(&mut c);
        tracks.push(track(p, name, TrackKind::Audio, vec![c]))
    };
    add(&mut p, "plain", two, &|_| {});
    add(&mut p, "boom", two, &|c| c.channel_mode = 1);
    add(&mut p, "lavalier", two, &|c| c.channel_mode = 2);
    add(&mut p, "turned", two, &|c| c.channel_order = vec![2, 1]);
    add(&mut p, "left alone", two, &|c| c.channel_order = vec![1, 0]);
    add(&mut p, "right alone", two, &|c| c.channel_order = vec![0]);
    add(&mut p, "mixed", two, &|c| c.channel_mode = 3);
    add(&mut p, "fourth", six, &|c| c.channel_mode = 7);
    add(&mut p, "six in another order", six, &|c| c.channel_order = vec![1, 2, 5, 0, 3, 6]);
    add(&mut p, "all that is recorded", cam, &|c| c.stream = ALL_STREAMS);
    add(&mut p, "second sound", cam, &|c| c.stream = 1);
    add(&mut p, "turned by the recording", turned, &|_| {});
    add(&mut p, "left of the recording", left, &|_| {});
    // one track with all kinds of sound, a crossfade between them, and the level of one of them
    let mut v = vec![clip(&mut p, two, 0, 50, 100), clip(&mut p, one, 50, 50, 100), clip(&mut p, six, 120, 50, 100), clip(&mut p, two, 170, 50, 100), clip(&mut p, two, 230, 20, 100)];
    v[1].head = Some(Transition { kind: "audio_fade".into(), dur: f(10), align: 0.5, ..Default::default() });
    v[3].head = Some(Transition { kind: "audio_fade".into(), dur: f(10), align: 0.5, ..Default::default() });
    v[3].channel_order = vec![0, 2];
    v[4].channel_mode = 1;
    v[4].audio.set_f(schemas::clip_audio(), "volume", -9.0).unwrap();
    tracks.push(track(&mut p, "all kinds", TrackKind::Audio, v));
    let id = p.add_sequence(Sequence { name: "Sound".into(), rate: R, width: 1920, height: 1080, audio: tracks, ..Default::default() });
    (p, id)
}
#[test]
fn routed_sound_comes_back() {
    let (p, id) = routed();
    let (b, notes) = written(&p, id);
    let (q, s, r) = read(&b);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let was = p.seq(id).unwrap();
    assert_eq!(s.audio.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), was.audio.iter().map(|t| t.name.as_str()).collect::<Vec<_>>());
    let of = |p: &Project, c: &Clip| {
        let m = &p.media[&c.media];
        let mode = if c.channel_mode == 0 { m.channel_mode } else { c.channel_mode };
        let order = if c.channel_order.is_empty() { m.channel_order.clone() } else { c.channel_order.clone() };
        // (the place behind the list has its own channel)
        let n = m.info.audio.get(c.stream as usize).map_or(m.info.audio.iter().map(|a| a.channels).sum(), |a| a.channels) as usize;
        let order: Vec<u8> = (0..n).map(|k| order.get(k).copied().unwrap_or(k as u8 + 1)).collect();
        (file_name(&m.path).to_string(), c.start, c.dur, c.src_in, c.stream, mode, if mode == 0 || mode == 3 { order } else { vec![] })
    };
    for (t, u) in was.audio.iter().zip(&s.audio) {
        assert_eq!(t.clips.iter().map(|c| of(&p, c)).collect::<Vec<_>>(), u.clips.iter().map(|c| of(&q, c)).collect::<Vec<_>>(), "{}", t.name);
        for (x, y) in t.clips.iter().zip(&u.clips) {
            assert_eq!(x.head.as_ref().map(|h| (h.dur, h.align)), y.head.as_ref().map(|h| (h.dur, h.align)), "{}", t.name);
            let level = |c: &Clip| c.audio.float(schemas::clip_audio(), "volume", c.key_origin);
            assert!((level(x) - level(y)).abs() < 0.001, "{}: {} {}", t.name, level(x), level(y));
        }
    }
    let said: Vec<String> = notes.iter().map(|n| n.to_string()).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("mono mixes: written as all channels"), "{said:?}");
}
/// What others are told, who know nothing of a track of several channels: a slot for every channel, each with the channel that it plays, and nothing where it is silent.
#[test]
fn others_read_every_channel_at_its_place() {
    let (p, id) = routed();
    let (_, s, _) = read(&plain(&written(&p, id).0));
    let of = |name: &str| -> Vec<(u32, u8)> { s.audio.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{name}: {:?}", s.audio.iter().map(|t| t.name.as_str()).collect::<Vec<_>>())).clips.iter().filter(|c| c.audio.float(schemas::clip_audio(), "volume", c.key_origin) > -99.0).map(|c| (c.stream, c.channel_mode)).collect() };
    // (1 and 2: the first and the second channel of a recording; what is called "L" and "R" and is the recording's own is one track)
    assert_eq!((of("plain"), of("boom"), of("lavalier")), (vec![(0, 0)], vec![(0, 1)], vec![(0, 2)]));
    assert_eq!((of("turned L"), of("turned R")), (vec![(0, 2)], vec![(0, 1)]));
    assert_eq!((of("left alone L"), of("left alone R")), (vec![(0, 1)], vec![]));
    assert_eq!((of("right alone L"), of("right alone R")), (vec![], vec![(0, 2)]));
    assert_eq!((of("fourth"), of("second sound")), (vec![(0, 7)], vec![(1, 0)]));
    assert_eq!(["six in another order 1", "six in another order 3", "six in another order 4", "six in another order 5"].map(of), [vec![(0, 1)], vec![(0, 8)], vec![], vec![(0, 6)]]);
    // (the first two are the two channels of one sound)
    assert_eq!(["all that is recorded", "all that is recorded 3"].map(of), [vec![(0, 0)], vec![(1, 0)]]);
    assert_eq!((of("turned by the recording L"), of("left of the recording")), (vec![(0, 2)], vec![(0, 1)]));
    // a sound of one channel is on both sides of its track
    assert_eq!((of("all kinds 1"), of("all kinds 2")), (vec![(0, 1), (0, 0), (0, 1), (0, 1)], vec![(0, 2), (0, 0), (0, 2), (0, 2), (0, 1)]));
    assert_eq!(of("all kinds 5"), vec![(0, 8)]);
}
/// Tracks of others that play the two channels of one recording: one track by their names or without names, else two.
#[test]
fn tracks_of_others() {
    for (names, want) in [(["Music L", "Music R"], vec!["Music"]), (["Music 1", "Music 2"], vec!["Music"]), (["A1", "A2"], vec!["A1"]), (["Boom", "Lav"], vec!["Boom", "Lav"]), (["Boom 1", "Lav 2"], vec!["Boom 1", "Lav 2"])] {
        let mut p = Project::default();
        let m = item(&mut p, "two.wav", &[2], false, None, "");
        let t = names.iter().enumerate().map(|(k, n)| {
            let mut c = clip(&mut p, m, 10, 60, 30);
            c.channel_mode = k as u8 + 1;
            track(&mut p, n, TrackKind::Audio, vec![c])
        });
        let audio = t.collect();
        let id = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 1920, height: 1080, audio, ..Default::default() });
        let (b, _) = written(&p, id);
        // (our own document: two tracks, whatever they are called)
        let (_, s, _) = read(&b);
        assert_eq!(s.audio.iter().map(|t| (t.name.as_str(), t.clips[0].channel_mode)).collect::<Vec<_>>(), [(names[0], 1), (names[1], 2)]);
        let (_, s, r) = read(&plain(&b));
        assert_eq!(s.audio.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), want, "{names:?}");
        assert_eq!(s.audio.iter().map(|t| t.clips[0].channel_mode).collect::<Vec<_>>(), if want.len() == 1 { vec![0] } else { vec![1, 2] });
        assert_eq!(r.warnings.iter().any(|w| w.what.contains("without names of their own")), names[0] == "A1", "{names:?}");
    }
}
/// A slot of a track of two is gone, or plays at another level: what is left plays on its own side.
#[test]
fn slots_that_go_their_own_ways() {
    let mut p = Project::default();
    let m = item(&mut p, "two.wav", &[2], false, None, "");
    let t = ["One", "Two"].map(|n| {
        let c = clip(&mut p, m, 10, 60, 30);
        track(&mut p, n, TrackKind::Audio, vec![c])
    });
    let id = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 1920, height: 1080, audio: t.to_vec(), ..Default::default() });
    let mut b = written(&p, id).0;
    // the second slot of the first track says that it is the first one of the second
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let (from, to) = (wide("{\"track\":1,\"channel\":2"), wide("{\"track\":9,\"channel\":2"));
    let at = b.windows(from.len()).position(|w| w == from).unwrap();
    b[at..at + to.len()].copy_from_slice(&to);
    let (_, s, r) = read(&b);
    assert_eq!(s.audio.iter().map(|t| (t.name.as_str(), t.clips[0].channel_mode, t.clips[0].channel_order.clone())).collect::<Vec<_>>(), [("One L", 0, vec![1, 0]), ("One R", 0, vec![0, 2]), ("Two", 0, vec![])]);
    assert!(r.warnings.iter().any(|w| w.what.contains("go their own ways")), "{:?}", r.warnings);
}
/// Several items of one recording: each at its place, of one file; one that has its own timecode keeps it.
#[test]
fn items_of_one_file() {
    let mut p = Project::default();
    let a = item(&mut p, "A001.mov", &[2], true, Some(90_000), "A001");
    let copy = |p: &mut Project, name: &str, set: &dyn Fn(&mut MediaItem)| {
        let mut m = MediaItem { id: 0, name: name.into(), ..(*p.media[&a]).clone() };
        set(&mut m);
        p.add_media(m)
    };
    let b = copy(&mut p, "brighter", &|m| m.exposure = 1.0);
    let c = copy(&mut p, "another clock", &|m| m.info.start_tc = Some(180_000));
    let v: Vec<Clip> = [a, b, c, a].iter().enumerate().map(|(i, m)| clip(&mut p, *m, i as i64 * 50, 50, 100 + i as i64)).collect();
    let sound: Vec<Clip> = [b, c].iter().enumerate().map(|(i, m)| clip(&mut p, *m, i as i64 * 50, 50, 200 + i as i64)).collect();
    let (v, t) = (track(&mut p, "V", TrackKind::Video, v), track(&mut p, "A", TrackKind::Audio, sound));
    let id = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 1920, height: 1080, video: vec![v], audio: vec![t], ..Default::default() });
    let (b, _) = written(&p, id);
    let (q, s, _) = read(&b);
    assert_eq!(s.video[0].clips.iter().map(|c| (q.media[&c.media].path.as_str(), c.name.as_str(), R.to_frame_round(c.src_in))).collect::<Vec<_>>(), ["A001.mov", "brighter", "another clock", "A001.mov"].iter().enumerate().map(|(i, n)| ("/Volumes/Cards/Day 1 é/A001.mov", *n, 100 + i as i64)).collect::<Vec<_>>());
    assert_eq!(s.audio[0].clips.iter().map(|c| (R.to_frame_round(c.src_in), c.channel_mode)).collect::<Vec<_>>(), [(200, 0), (201, 0)]);
    // both of one file are of one package of it: a name that is written once
    let wide: Vec<u8> = "file:///Volumes".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(b.windows(wide.len()).filter(|w| *w == wide).count(), 4, "a package for the picture and the sound of the file, and of the one that has another timecode");
}
/// Markers with all that they say, wipes and transitions of other kinds with their settings, names of clips, fades: as they were; for others what they can read of it.
#[test]
fn markers_transitions_and_names_come_back() {
    let (mut p, id) = film();
    let s = p.seq_mut(id).unwrap();
    let m = |id: Id, t: i64, d: i64, name: &str, note: &str| Marker { id, t: f(t), dur: f(d), name: name.into(), note: note.into(), ..Default::default() };
    s.markers = vec![
        Marker { color: LabelColor::Teal, keywords: vec!["take".into()], ..m(900, 30, 0, "Look", "here") },
        Marker { chapter: Some(Box::new(Chapter { title: "One".into(), thumb: f(3) })), ..m(901, 60, 25, "Part", "") },
        Marker { shapes: vec![Drawing { points: vec![[0.5, 0.5]], ..Default::default() }], ..m(902, 90, 1, "", "a note: with a colon") },
        m(903, 120, 0, "日本", "b"),
    ];
    let v = Arc::make_mut(&mut s.video[0]);
    for (i, kind) in [(1, "wipe"), (2, "clock_wipe"), (4, "push")] {
        let c = Arc::make_mut(&mut v.clips[i]);
        let mut t = Transition { kind: kind.into(), dur: f(10), align: 0.5, ..Default::default() };
        let sc = schemas::transition(kind).unwrap();
        let soft = sc.defs.iter().find(|d| d.id == "softness" || d.id == "soft" || d.id == "angle");
        if let Some(d) = soft {
            t.params.set_f(sc, d.id, d.max * 0.25).unwrap();
        }
        c.head = Some(t);
        c.tail = None;
        c.name = format!("clip with a {kind}");
    }
    let marks = |s: &Sequence| s.markers.iter().map(|m| Marker { id: 0, ..m.clone() }).collect::<Vec<_>>();
    let heads = |s: &Sequence| s.video[0].clips.iter().map(|c| (c.name.clone(), c.head.clone(), c.tail.clone())).collect::<Vec<_>>();
    let was = p.seq(id).unwrap().clone();
    let (b, notes) = written(&p, id);
    let (_, s, _) = read(&b);
    assert_eq!(marks(&s), marks(&was));
    assert_eq!(heads(&s), heads(&was));
    let said: Vec<String> = notes.iter().map(|n| n.to_string()).collect();
    for w in ["only Pounce reads this back: colors, keywords, drawings and chapters of markers (3×", "only Pounce reads this back: kinds and settings of transitions (3×", "approximated: wipes of other kinds: a plain one (V1 'clip with a clock_wipe'", "approximated: transitions of other kinds: a dissolve (V1 'clip with a push'"] {
        assert!(said.iter().any(|n| n.starts_with(w)), "{w}: {said:#?}");
    }
    // another reader: the moments and the texts; a wipe, a wipe, a dissolve
    let (_, s, _) = read(&plain(&b));
    assert_eq!(s.markers.iter().map(|m| (R.to_frame_round(m.t), R.to_frame_round(m.dur), m.name.as_str())).collect::<Vec<_>>(), [(30, 0, "Look: here"), (60, 25, "Part"), (90, 0, "a note: with a colon"), (120, 0, "日本: b")]);
    assert_eq!(s.video[0].clips.iter().filter_map(|c| c.head.as_ref().map(|h| h.kind.as_str())).collect::<Vec<_>>(), ["wipe", "wipe", "cross_dissolve"]);
}
/// A marker that another programme has written anew says what that one says.
#[test]
fn markers_that_were_changed_elsewhere() {
    let (mut p, id) = film();
    p.seq_mut(id).unwrap().markers[0].color = LabelColor::Teal;
    let mut b = written(&p, id).0;
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let at = b.windows(22).position(|w| w == &wide("Look: here\0")[..22]).unwrap();
    b[at..at + 20].copy_from_slice(&wide("Lock: them"));
    let s = read(&b).1;
    assert_eq!((s.markers[0].name.as_str(), s.markers[0].note.as_str(), s.markers[0].color), ("Lock: them", "", LabelColor::None));
}
/// Speeds that are no simple ratio of the frames that they take: exact, not what the lengths say.
#[test]
fn speeds_are_exact() {
    let speeds = [1.001, 0.973, 1.234_567_8, 1001.0 / 1000.0, 0.07, 1.0 / 3.0, 25.0 / 24.0, 3.7];
    let (mut p, id) = film();
    let m = *p.media.keys().next().unwrap();
    let v: Vec<Clip> = speeds.iter().enumerate().map(|(i, k)| Clip { speed: *k, reverse: i % 3 == 2, ..clip(&mut p, m, i as i64 * 40, 37, 2000) }).collect();
    let a: Vec<Clip> = v.iter().map(|c| Clip { id: p.new_id(), ..c.clone() }).collect();
    let (v, a) = (track(&mut p, "V", TrackKind::Video, v), track(&mut p, "A", TrackKind::Audio, a));
    let s = p.seq_mut(id).unwrap();
    (s.video, s.audio) = (vec![v], vec![a]);
    let s = read(&written(&p, id).0).1;
    for t in [&s.video[0], &s.audio[0]] {
        for (c, k) in t.clips.iter().zip(speeds) {
            assert!((c.speed - k).abs() < 2e-6 * k, "{}: {} for {k}", t.name, c.speed);
        }
    }
}
/// The name that is asked for is that of the timeline, and no other one's.
#[test]
fn the_name_that_is_asked_for() {
    let (mut p, id) = film();
    let inner = p.add_sequence(Sequence { name: "Inner".into(), rate: R, width: 1920, height: 1080, ..Default::default() });
    let c = Clip { id: p.new_id(), kind: ClipKind::Compound, sequence: inner, start: f(600), dur: f(20), ..Default::default() };
    let t = track(&mut p, "V9", TrackKind::Video, vec![c]);
    p.seq_mut(id).unwrap().video.push(t);
    let x = clip(&mut p, 1, 0, 50, 0);
    let x = track(&mut p, "V1", TrackKind::Video, vec![x]);
    p.seq_mut(inner).unwrap().video.push(x);
    let (b, _) = written(&p, id);
    let mut q = Project::default();
    let r = import(&mut q, &b, "aaf", &ImportOptions { name: "Mine".into(), ..Default::default() }).unwrap();
    let names: Vec<&str> = q.sequences.values().map(|s| s.name.as_str()).collect();
    assert_eq!((q.seq(r.sequences[0]).unwrap().name.as_str(), names.len()), ("Mine", 2));
    assert!(names.contains(&"Inner"), "{names:?}");
}
/// A transition that reaches beyond what there is to play is shorter or left out, and said; no clip is moved by it, and nothing behind it.
#[test]
fn transitions_move_no_clip() {
    // (the source of the left clip, its speed, the same of the right one; what is left of a dissolve of 20 in the middle of the cut: before and behind it)
    type Case = (i64, f64, i64, f64, Option<(i64, i64)>);
    let cases: [Case; 8] = [
        (200, 1.0, 300, 1.0, Some((10, 10))),
        (4895, 1.0, 300, 1.0, Some((10, 5))),
        (200, 1.0, 3, 1.0, Some((3, 10))),
        (4900, 1.0, 0, 1.0, None),
        (4800 - 10, 2.0, 9, 2.0, Some((4, 5))),
        // backwards: what is under its head lies behind it in the recording
        (4, -1.0, 4890, -1.0, Some((10, 4))),
        (200, 1.0, 4894, -1.0, Some((6, 10))),
        (4895, 1.0, 4896, -1.0, Some((4, 5))),
    ];
    for (n, (l, lv, r, rv, want)) in cases.into_iter().enumerate() {
        for off in [false, true] {
            let mut p = Project::default();
            let m = item(&mut p, "A001.mov", &[2], true, None, "");
            let make = |p: &mut Project, at: i64, src: i64, v: f64| Clip { speed: v.abs(), reverse: v < 0.0, ..clip(p, m, at, 100, src) };
            let mut list = |p: &mut Project| {
                let mut v = vec![make(p, 50, l, lv), make(p, 150, r, rv), make(p, 250, 1000, 1.0)];
                v[1].head = Some(Transition { dur: f(20), align: 0.5, ..Transition::default() });
                v[0].enabled = !off;
                v
            };
            let (v, a) = (list(&mut p), list(&mut p));
            let (v, a) = (track(&mut p, "V", TrackKind::Video, v), track(&mut p, "A", TrackKind::Audio, a));
            let id = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 1920, height: 1080, video: vec![v], audio: vec![a], ..Default::default() });
            let (b, notes) = written(&p, id);
            let s = read(&b).1;
            for t in [&s.video[0], &s.audio[0]] {
                let is: Vec<(i64, i64, i64)> = t.clips.iter().map(|c| (R.to_frame_round(c.start), R.to_frame_round(c.dur), R.to_frame_round(c.src_in))).collect();
                let all = [(50, 100, l), (150, 100, r), (250, 100, 1000)];
                assert_eq!(is, &all[off as usize..], "case {n} off {off} {:?}", t.kind);
                let h = t.clips[1 - off as usize].head.as_ref().map(|h| { let b = R.to_frame_round(h.dur.mul_f64(h.align as f64)); (b, R.to_frame_round(h.dur) - b) });
                // (over a clip that is off it comes from nothing)
                let h = if off { h.map(|h| (0, h.0 + h.1)) } else { h };
                assert_eq!(h, if off { Some((0, 20)) } else { want }, "case {n} off {off} {:?}", t.kind);
            }
            let said = notes.iter().filter(|w| w.what.contains("reach beyond their recording")).map(|w| w.count).sum::<usize>();
            assert_eq!(said, if !off && want != Some((10, 10)) { 2 } else { 0 }, "case {n} off {off}: {notes:?}");
        }
    }
}
/// A transition into a clip that is off does not play: the clip before it ends as it would, and its fade is there.
#[test]
fn a_transition_into_a_clip_that_is_off() {
    let mut p = Project::default();
    let m = item(&mut p, "A001.mov", &[2], true, None, "");
    let mut list = |p: &mut Project| {
        let mut v = vec![clip(p, m, 50, 100, 200), clip(p, m, 150, 100, 400), clip(p, m, 250, 100, 1000)];
        v[0].fade_out = f(10);
        v[1].head = Some(Transition { dur: f(20), align: 0.5, ..Transition::default() });
        v[1].enabled = false;
        v
    };
    let (v, a) = (list(&mut p), list(&mut p));
    let (v, a) = (track(&mut p, "V", TrackKind::Video, v), track(&mut p, "A", TrackKind::Audio, a));
    let id = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 1920, height: 1080, video: vec![v], audio: vec![a], ..Default::default() });
    let s = read(&written(&p, id).0).1;
    for t in [&s.video[0], &s.audio[0]] {
        let is: Vec<(i64, i64, i64)> = t.clips.iter().map(|c| (R.to_frame_round(c.start), R.to_frame_round(c.dur), R.to_frame_round(c.src_in))).collect();
        assert_eq!(is, [(50, 100, 200), (250, 100, 1000)], "{:?}", t.kind);
        assert!(t.clips.iter().all(|c| c.head.is_none() && c.tail.is_none()), "{:?}", t.kind);
    }
    assert_eq!(s.audio[0].clips[0].fade_out, f(10));
}
