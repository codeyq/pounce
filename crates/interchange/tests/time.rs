//! Edits stay on their frames and source times exact to the flick, hours into a timeline, at every rate.
mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use std::sync::Arc;

/// Cuts of prime lengths, sources at prime frames with timecode, starting at one hour.
fn cuts(rate: FrameRate, drop: bool) -> (Project, Id) {
    let mut p = Project { default_rate: rate, ..Default::default() };
    let day = rate.nominal() * 86_400;
    let v = VideoStream {
        rate,
        frames: day,
        width: 1920,
        height: 1080,
        coded_w: 1920,
        coded_h: 1080,
        par: 1.0,
        duration: rate.from_frame(day),
        codec: "h264".into(),
        ..Default::default()
    };
    let start = rate.nominal() * 3600;
    let info = MediaInfo {
        duration: rate.from_frame(day),
        video: vec![v],
        start_tc: Some(start),
        tc_rate: Some(rate),
        drop_frame: drop,
        reel: "A001".into(),
        ..Default::default()
    };
    let media = p.add_media(MediaItem { name: "a.mov".into(), path: "/v/a.mov".into(), info, offline: true, ..Default::default() });
    let (mut at, mut src) = (0, 1);
    let mut clips = vec![];
    for i in 0..700 {
        let n = [1, 2, 3, 101, 1009, 2003][i % 6];
        let clip = Clip {
            id: p.new_id(),
            media,
            name: format!("c{i}"),
            start: rate.from_frame(at),
            dur: rate.from_frame(at + n) - rate.from_frame(at),
            src_in: rate.from_frame(src),
            ..Default::default()
        };
        clips.push(Arc::new(clip));
        at += n + (i as i64 % 2);
        src += 1_000_003 % (n + 7) + 613;
    }
    let t = Track { id: p.new_id(), name: "V1".into(), clips, ..Default::default() };
    let id = p.add_sequence(Sequence {
        rate,
        drop_frame: drop,
        start_tc: rate.from_frame(start),
        video: vec![Arc::new(t)],
        width: 1920,
        height: 1080,
        ..Default::default()
    });
    (p, id)
}
#[test]
fn exact_at_every_rate() {
    for rate in RATES {
        for drop in [false, true] {
            if drop && !(rate.is_ntsc() && rate.nominal() % 30 == 0) {
                continue;
            }
            let (p, id) = cuts(rate, drop);
            let s = p.seq(id).unwrap();
            let last = s.video[0].end();
            assert!(last.secs() > 3600.0 * if rate.nominal() > 30 { 1.0 } else { 2.0 });
            for f in [Format::Otio, Format::Edl, Format::Xmeml, Format::Fcpxml, Format::ClipCsv] {
                let (files, _) = export(&p, id, f, &ExportOptions::default()).unwrap();
                let mut q = Project { sequences: Default::default(), active_sequence: 0, ..p.clone() };
                let r = import(&mut q, &files[0].1, f.id(), &ImportOptions::default()).unwrap();
                check(&q);
                let t = q.seq(r.sequences[0]).unwrap();
                assert_eq!((t.rate, t.drop_frame, t.start_tc), (rate, drop, s.start_tc), "{f:?} {rate}");
                let facts = |s: &Sequence| s.video[0].clips.iter().map(|c| (c.start, c.dur, c.src_in, c.speed)).collect::<Vec<_>>();
                assert_eq!(facts(t), facts(s), "{f:?} {rate} drop {drop}");
            }
        }
    }
}
