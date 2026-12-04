//! What is mended after judge sixteen for AAF : what another programme reads of transitions is what Pounce shows and plays, to the unit;
//! what an AAF has no place for is said.
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use std::sync::Arc;

fn item(p: &mut Project, rate: FrameRate) -> Id {
    let dur = Time::SECOND * 400;
    let v = VideoStream { codec: "prores".into(), width: 1920, height: 1080, coded_w: 1920, coded_h: 1080, rate, frames: rate.to_frame(dur), duration: dur, bit_depth: 10, chroma: 422, ..Default::default() };
    let a = AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48_000, duration: dur, ..Default::default() };
    p.add_media(MediaItem { name: "A001.mov".into(), path: "/x/A001.mov".into(), info: MediaInfo { video: vec![v], audio: vec![a], duration: dur, ..Default::default() }, ..Default::default() })
}
fn written(p: &Project, id: Id) -> (Vec<u8>, Vec<String>) {
    let (files, notes) = export(p, id, Format::Aaf, &ExportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    (files.into_iter().next().unwrap().1, notes.iter().map(|n| n.to_string()).collect())
}
fn read(b: &[u8]) -> (Project, Id) {
    let mut q = Project::default();
    let r = import(&mut q, b, "aaf", &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    (q, r.sequences[0])
}
/// The document as a programme reads it that knows nothing of what Pounce says beside it (as judge16 makes it).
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
fn clips(p: &mut Project, m: Id, rate: FrameRate, joints: &[(i64, f32)], kind: &str) -> Vec<Clip> {
    let f = |n: i64| rate.from_frame(n);
    joints
        .iter()
        .enumerate()
        .map(|(i, (n, a))| {
            let at = 40 * i as i64;
            let mut c = Clip { id: p.new_id(), media: m, name: format!("c{i}"), start: f(at), dur: f(at + 40) - f(at), src_in: f(500 + 50 * i as i64), ..Default::default() };
            if i > 0 {
                c.head = Some(Transition { kind: kind.into(), dur: f(*n), align: *a, ..Default::default() });
            }
            c
        })
        .collect()
}
/// Dissolves of pictures of odd lengths and at quarter places: another programme reads them as long as they are, over the frames that Pounce shows before and
/// behind the cut; sound at 25 (where those places are whole samples) to the sample.
#[test]
fn what_others_read_of_transitions() {
    let joints: Vec<(i64, f32)> = [1i64, 3, 7, 13, 30].iter().flat_map(|n| [0.25f32, 0.5, 0.75].map(|a| (*n, a))).collect();
    let mut bad = vec![];
    for rate in [FrameRate::new(24000, 1001), FrameRate::new(25, 1), FrameRate::new(30000, 1001)] {
        let mut p = Project::default();
        let m = item(&mut p, rate);
        let v = clips(&mut p, m, rate, &joints, "cross_dissolve");
        let a = clips(&mut p, m, rate, &joints, "audio_fade");
        let (v, a) = (Arc::new(Track { id: p.new_id(), name: "V".into(), kind: TrackKind::Video, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() }), Arc::new(Track { id: p.new_id(), name: "A".into(), kind: TrackKind::Audio, clips: a.into_iter().map(Arc::new).collect(), ..Default::default() }));
        let id = p.add_sequence(Sequence { name: "S".into(), rate, width: 1920, height: 1080, video: vec![v], audio: vec![a], ..Default::default() });
        let (b, _) = written(&p, id);
        let (q, qid) = read(&plain(&b));
        let (was, s) = (p.seq(id).unwrap(), q.seq(qid).unwrap());
        for (c, d) in was.video[0].clips.iter().zip(&s.video[0].clips).skip(1) {
            let h = c.head.as_ref().unwrap();
            let n = rate.to_frame_round(h.dur);
            // (of an odd number around a cut the smaller half lies before it)
            let before = rate.to_frame(h.dur.mul_f64(h.align as f64) + rate.frame_dur() / 100);
            let got = d.head.as_ref().map(|g| (rate.to_frame_round(g.dur), rate.to_frame_round(g.dur.mul_f64(g.align as f64))));
            if got != Some((n, before)) {
                bad.push(format!("{}/{} pictures {} ({} frames, {}): {got:?}, not {:?}", rate.num, rate.den, c.name, n, h.align, (n, before)))
            }
        }
        if rate.num == 25 {
            for (c, d) in was.audio[0].clips.iter().zip(&s.audio[0].clips).skip(1) {
                let ends = |c: &Clip| c.head.as_ref().map(|h| { let x = Time((h.dur.0 as f64 * h.align as f64).round() as i64); ((c.start - x).to_scale(48_000), (c.start + h.dur - x).to_scale(48_000)) });
                if ends(c) != ends(d) {
                    bad.push(format!("{}/{} sound {}: {:?}, not {:?}", rate.num, rate.den, c.name, ends(d), ends(c)))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} wrong: {bad:#?}", bad.len());
}
/// Two dissolves that meet inside a clip shorter than both: an AAF has no place for three pictures or sounds at once; the second is shorter, said, and what
/// comes back has no two over the same frames.
#[test]
fn transitions_that_meet_inside_a_short_clip() {
    let rate = FrameRate::new(25, 1);
    let f = |n: i64| rate.from_frame(n);
    for kind in ["cross_dissolve", "audio_fade"] {
        let mut p = Project::default();
        let m = item(&mut p, rate);
        let mut v: Vec<Clip> = [(0i64, 40i64, 500i64), (40, 12, 700), (52, 40, 900)].iter().map(|(a, n, s)| Clip { id: p.new_id(), media: m, name: format!("c{a}"), start: f(*a), dur: f(*n), src_in: f(*s), ..Default::default() }).collect();
        for c in v.iter_mut().skip(1) {
            c.head = Some(Transition { kind: kind.into(), dur: f(16), align: 0.5, ..Default::default() })
        }
        let k = if kind == "audio_fade" { TrackKind::Audio } else { TrackKind::Video };
        let t = Arc::new(Track { id: p.new_id(), name: "T".into(), kind: k, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
        let id = p.add_sequence(Sequence { name: "S".into(), rate, width: 1920, height: 1080, video: if k == TrackKind::Video { vec![t.clone()] } else { vec![] }, audio: if k == TrackKind::Audio { vec![t] } else { vec![] }, ..Default::default() });
        let (b, said) = written(&p, id);
        assert!(said.iter().any(|s| s.contains("transitions that meet inside a clip shorter than both")), "{kind}: {said:?}");
        let (q, qid) = read(&b);
        let s = q.seq(qid).unwrap();
        let t = if k == TrackKind::Audio { &s.audio[0] } else { &s.video[0] };
        let reach: Vec<(Time, Time)> = t.clips.iter().filter_map(|c| c.head.as_ref().map(|h| { let x = h.dur.mul_f64(h.align as f64); (c.start - x, c.start + h.dur - x) })).collect();
        assert_eq!(reach.len(), 2, "{kind}");
        if k == TrackKind::Audio {
            // (b-mend22: of sound, Pounce reads back what it plays, three sounds at once; others read the second one shorter, as it is said)
            assert_eq!(t.clips.iter().filter_map(|c| c.head.as_ref().map(|h| (rate.to_frame_round(h.dur), h.align))).collect::<Vec<_>>(), vec![(16, 0.5), (16, 0.5)], "{kind}: {reach:?}");
            continue;
        }
        // (to the frame: a place is a share of the length in the model, a few ticks either way)
        assert!(rate.to_frame_round(reach[0].1) <= rate.to_frame_round(reach[1].0), "{kind}: {reach:?}");
    }
}
