//! b-mend22 (xchg-aaf, fault 8 of judged-7ee772fe): speeds that change are written as AAF has them, a time warp with the source at its points
//! (`PARAM_SPEED_OFFSET_MAP_U`, as Media Composer writes it). Speed maps of Pounce's own making (straight, eased, held, backwards, beginning before and ending
//! behind the clip, points between frames, under dissolves), of pictures and of sound (in frames and in samples), at 23.976, 25, 29.97 and 59.94, written
//! and read twice: the source at every frame of each clip, and under its transitions, within a hundredth of a frame. Files of Media Composer (pyaaf2's
//! retimes, MIT, read where they lie: J19_PYAAF, else target/scratch/pyaaf2-src of this tree): each clip as long as its time warp.
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use std::path::PathBuf;
use std::sync::Arc;

const RATES: [FrameRate; 4] = [FrameRate::new(24000, 1001), FrameRate::new(25, 1), FrameRate::new(30000, 1001), FrameRate::new(60000, 1001)];
const NEAR: i64 = FLICKS / 480_000;

fn item(p: &mut Project, rate: FrameRate) -> Id {
    let dur = Time::SECOND * 400;
    let v = VideoStream { codec: "prores".into(), width: 1920, height: 1080, coded_w: 1920, coded_h: 1080, rate, frames: rate.to_frame(dur), duration: dur, bit_depth: 10, chroma: 422, ..Default::default() };
    let a = AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48_000, duration: dur, ..Default::default() };
    p.add_media(MediaItem { name: "A001.mov".into(), path: "/Volumes/Cards/A001.mov".into(), info: MediaInfo { video: vec![v], audio: vec![a], duration: dur, ..Default::default() }, ..Default::default() })
}
fn written(p: &Project, id: Id) -> (Vec<u8>, Vec<String>) {
    let (files, notes) = export(p, id, Format::Aaf, &ExportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    (files.into_iter().next().unwrap().1, notes.iter().map(|n| n.to_string()).collect())
}
fn read(b: &[u8]) -> (Project, Id, Vec<String>) {
    let mut q = Project::default();
    let r = import(&mut q, b, "aaf", &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    (q, r.sequences[0], r.warnings.iter().map(|w| w.to_string()).collect())
}
fn point(t: Time, src: Time, interp: Interp, ease: [f32; 4]) -> RemapPoint {
    RemapPoint { t, src, interp, ease }
}
/// The speed maps: a name, where the clip looks into its map (`key_origin`), the points.
fn maps(rate: FrameRate) -> Vec<(&'static str, Time, Vec<RemapPoint>)> {
    let f = |n: i64| rate.from_frame(n);
    let half = rate.frame_dur() / 2;
    let (l, h, b) = (Interp::Linear, Interp::Hold, Interp::Bezier);
    let plain = EASE_DEFAULT;
    vec![
        // twice as fast, then half as fast
        ("straight", Time::ZERO, vec![point(Time::ZERO, f(100), l, plain), point(f(20), f(140), l, plain), point(f(40), f(150), l, plain)]),
        // in and out, and a steep ease of its own
        ("eased", Time::ZERO, vec![point(Time::ZERO, f(200), b, plain), point(f(25), f(260), b, [0.1, 0.8, 0.3, 1.0]), point(f(40), f(270), l, plain)]),
        // a frame held, then on, then held and a jump
        ("held", Time::ZERO, vec![point(Time::ZERO, f(300), h, plain), point(f(12), f(330), l, plain), point(f(30), f(350), h, plain), point(f(36), f(400), l, plain)]),
        // back twice as fast, back eased, forwards
        ("backwards", Time::ZERO, vec![point(Time::ZERO, f(560), l, plain), point(f(20), f(520), b, [0.2, 0.0, 0.6, 1.0]), point(f(32), f(500), l, plain), point(f(40), f(530), l, plain)]),
        // the map begins ten frames before the clip and ends twenty behind it
        ("around", f(10), vec![point(Time::ZERO, f(600), l, plain), point(f(30), f(640), b, plain), point(f(70), f(650), l, plain)]),
        // points between two frames
        ("between", Time::ZERO, vec![point(Time::ZERO, f(700), l, plain), point(f(10) + half, f(731), l, plain), point(f(27) + half / 3, f(735) + half, l, plain), point(f(40), f(760), l, plain)]),
    ]
}
/// One clip of each map, and two of them again with dissolves before and behind them; pictures and sound. `off`: sound begins so many samples behind the
/// frame (and is counted in samples).
fn timeline(rate: FrameRate, off: i64, video: bool) -> (Project, Id) {
    let f = |n: i64| rate.from_frame(n);
    let mut p = Project::default();
    let m = item(&mut p, rate);
    let mut clips: Vec<Clip> = vec![];
    for (i, (name, origin, map)) in maps(rate).into_iter().enumerate() {
        clips.push(Clip { media: m, name: name.into(), start: f(50 * i as i64), dur: f(40), key_origin: origin, remap: map, ..Default::default() });
    }
    // touching, under dissolves (the map goes on under them)
    let at = 50 * clips.len() as i64;
    let both: Vec<Clip> = maps(rate).into_iter().take(4).enumerate().map(|(i, (name, origin, map))| {
        let head = (i > 0).then(|| Transition { kind: "cross_dissolve".into(), dur: f([0, 10, 7, 12][i]), align: [0.0, 0.5, 0.0, 1.0][i], ..Default::default() });
        Clip { media: m, name: format!("{name} under dissolves"), start: f(at + 40 * i as i64), dur: f(40), key_origin: origin + f(10), remap: map, head, ..Default::default() }
    }).collect();
    clips.extend(both);
    for c in &mut clips {
        // (of a speed map the lowest source, as the editor has it)
        c.src_in = c.source_range().0
    }
    let sound: Vec<Clip> = clips.iter().map(|c| Clip {
        start: c.start + Time::from_scale(off, 48_000),
        head: c.head.as_ref().map(|h| Transition { kind: "audio_fade".into(), ..h.clone() }),
        ..c.clone()
    }).collect();
    let track = |p: &mut Project, name: &str, kind: TrackKind, v: Vec<Clip>| -> TrackRef {
        Arc::new(Track { id: p.new_id(), name: name.into(), kind, clips: v.into_iter().map(|c| Arc::new(Clip { id: p.new_id(), ..c })).collect(), ..Default::default() })
    };
    let v = if video { vec![track(&mut p, "V1", TrackKind::Video, clips)] } else { vec![] };
    let a = vec![track(&mut p, "A1", TrackKind::Audio, sound)];
    let id = p.add_sequence(Sequence { name: "S".into(), rate, width: 1920, height: 1080, sample_rate: 48_000, video: v, audio: a, ..Default::default() });
    assert!(validate::validate(&p).is_empty(), "{:?}", validate::validate(&p));
    (p, id)
}
/// Where a clip begins to be seen and ends, with its transitions.
fn reach(c: &Clip) -> (Time, Time) {
    let head = c.head.as_ref().map_or(Time::ZERO, |h| Time((h.dur.0 as f64 * h.align.clamp(0.0, 1.0) as f64).round() as i64));
    (c.start - head, c.end())
}
/// Every clip of a speed map against the one that came back: where it is, a map, the source at every frame of it and under its transitions (within a
/// hundredth of a frame), its source as the lowest of the map. Also the largest difference, in frames.
fn differences(p: &Project, id: Id, q: &Project, qid: Id, tag: &str) -> (Vec<String>, f64) {
    let (a, b) = (p.seq(id).unwrap(), q.seq(qid).unwrap());
    let frame = a.rate.frame_dur();
    let mut bad = vec![];
    let mut worst = 0f64;
    for (x, y) in a.tracks().zip(b.tracks()) {
        if x.clips.len() != y.clips.len() {
            bad.push(format!("{tag} {}: {} clips came back as {}", x.name, x.clips.len(), y.clips.len()));
            continue;
        }
        // (the transition before a clip is under the one before it too: it is looked at there)
        let behind: Vec<Time> = (0..x.clips.len()).map(|i| x.clips.get(i + 1).filter(|n| n.start == x.clips[i].end()).map_or(x.clips[i].end(), |n| x.clips[i].end() + (n.start - reach(n).0).max(Time::ZERO))).collect();
        for (i, (c, d)) in x.clips.iter().zip(&y.clips).enumerate() {
            let w = format!("{tag} {} {}", x.name, c.name);
            if (c.start - d.start).0.abs() > NEAR || (c.end() - d.end()).0.abs() > NEAR {
                bad.push(format!("{w}: {:.6}..{:.6} s came back as {:.6}..{:.6} s", c.start.secs(), c.end().secs(), d.start.secs(), d.end().secs()))
            }
            if c.remap.len() < 2 {
                continue;
            }
            if d.remap.len() < 2 || d.speed != 1.0 || d.reverse || d.freeze {
                bad.push(format!("{w}: a map of {} points came back as {} (speed {} backwards {} still {})", c.remap.len(), d.remap.len(), d.speed, d.reverse, d.freeze));
                continue;
            }
            if d.src_in != d.source_range().0.max(Time::ZERO) {
                bad.push(format!("{w}: its source {:.6} s is not the lowest of its map, {:.6} s", d.src_in.secs(), d.source_range().0.secs()))
            }
            // the frames of the timeline from where it begins to be seen to where it ends to be
            let (from, to) = (reach(c).0, behind[i]);
            let mut k = a.rate.to_frame(from);
            while a.rate.from_frame(k) < to {
                let at = a.rate.from_frame(k);
                k += 1;
                if at < from {
                    continue;
                }
                let off = (c.source_time(at) - d.source_time(at)).0.abs() as f64 / frame.0 as f64;
                worst = worst.max(off);
                if off > 0.01 {
                    bad.push(format!("{w}: at {:.6} s the source {:.6} s came back as {:.6} s ({off:.4} frames)", at.secs(), c.source_time(at).secs(), d.source_time(at).secs()));
                }
            }
        }
    }
    (bad, worst)
}
/// Written and read, and that written and read again: each against the timeline, the second against the first.
fn twice(p: &Project, id: Id, tag: &str, bad: &mut Vec<String>) -> Vec<String> {
    let (b, said) = written(p, id);
    let (q, qid, _) = read(&b);
    let (b2, _) = written(&q, qid);
    let (q2, qid2, _) = read(&b2);
    let (d1, w1) = differences(p, id, &q, qid, &format!("{tag} once"));
    let (d2, w2) = differences(p, id, &q2, qid2, &format!("{tag} twice"));
    let (d3, w3) = differences(&q, qid, &q2, qid2, &format!("{tag} second against first"));
    println!("{tag}: once {} ({w1:.5} frames), twice {} ({w2:.5}), second against first {} ({w3:.5}); said {said:?}", d1.len(), d2.len(), d3.len());
    bad.extend(d1.into_iter().chain(d2).chain(d3));
    said
}

/// Speed maps of every kind, of pictures and of sound (in units as its cuts fall), at four rates, twice: the source at every frame as it was; what is said.
#[test]
fn speed_maps_of_pictures_and_sound_twice() {
    let mut bad = vec![];
    for rate in RATES {
        let (p, id) = timeline(rate, 0, true);
        let said = twice(&p, id, &format!("{}/{}", rate.num, rate.den), &mut bad);
        // (no mean speed; eases and holds as straight pieces, by name and place: 7 clips of pictures, 7 of sound; nothing of the straight ones)
        let speeds: Vec<&String> = said.iter().filter(|s| s.contains("speed")).collect();
        let shaped = said.iter().find(|s| s.contains("eased or held speed changes"));
        if said.iter().any(|s| s.contains("their mean")) || shaped.is_none_or(|s| !s.contains("'eased'") || !s.contains("14×")) || speeds.len() != 2 {
            bad.push(format!("{}/{}: said {speeds:?}", rate.num, rate.den))
        }
    }
    assert!(bad.is_empty(), "{} differences: {:#?}", bad.len(), &bad[..bad.len().min(40)]);
}
/// The same of sound that is cut between frames, which is written in samples (a map of many thousands of them).
#[test]
fn speed_maps_of_sound_in_samples_twice() {
    let mut bad = vec![];
    for rate in RATES {
        let (p, id) = timeline(rate, 7, false);
        twice(&p, id, &format!("{}/{} in samples", rate.num, rate.den), &mut bad);
    }
    assert!(bad.is_empty(), "{} differences: {:#?}", bad.len(), &bad[..bad.len().min(40)]);
}
/// Only straight maps: nothing is said of them but that sound has the operation of pictures.
#[test]
fn straight_maps_are_not_said() {
    let rate = FrameRate::new(25, 1);
    let f = |n: i64| rate.from_frame(n);
    let mut p = Project::default();
    let m = item(&mut p, rate);
    let map = vec![RemapPoint::new(Time::ZERO, f(100)), RemapPoint::new(f(20), f(140)), RemapPoint::new(f(40), f(120))];
    let c = Clip { id: p.new_id(), media: m, name: "straight".into(), dur: f(40), src_in: f(100), remap: map, ..Default::default() };
    let t = Arc::new(Track { id: p.new_id(), name: "V1".into(), kind: TrackKind::Video, clips: vec![Arc::new(c)], ..Default::default() });
    let id = p.add_sequence(Sequence { name: "S".into(), rate, width: 1920, height: 1080, sample_rate: 48_000, video: vec![t], ..Default::default() });
    let (_, said) = written(&p, id);
    assert!(said.iter().all(|s| !s.contains("speed")), "{said:?}");
}
/// Time warps of Media Composer (pyaaf2's retimes, whose source is a sequence shorter or longer than the result): each clip is as long as its warp, 56
/// frames, as the slot is, and its map reaches all of it: a point at every frame (those at every half between are on the way).
#[test]
fn time_warps_of_media_composer_are_as_long_as_their_result() {
    let d = std::env::var_os("J19_PYAAF").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/pyaaf2-src")).join("pyaaf2-main/tests/test_files/retimes");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "aaf")).collect();
    files.sort();
    if files.is_empty() {
        pn_base::skips::missing(&format!("the retimes of pyaaf2 in {}", d.display()));
        return;
    }
    let mut bad = vec![];
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let (q, id, _) = read(&std::fs::read(f).unwrap());
        let s = q.seq(id).unwrap();
        let c = &s.video[0].clips[0];
        let frames = s.rate.to_frame_round(c.dur);
        let reach = c.remap.last().map_or(0, |l| s.rate.to_frame_round(l.t - c.key_origin));
        println!("{name}: {frames} frames, a map of {} points to frame {reach}", c.remap.len());
        if frames != 56 || reach < 56 || c.remap.len() != 57 || c.remap.first().is_none_or(|x| x.t > c.key_origin) {
            bad.push(format!("{name}: {frames} frames, a map of {} points to frame {reach}", c.remap.len()))
        }
    }
    assert_eq!(files.len(), 12);
    assert!(bad.is_empty(), "{bad:#?}");
}
