//! A whole timeline in a few lines: for a reader that has to know what is there before it asks for the rest.
use super::*;
use std::collections::BTreeMap;

/// One line per track, and what it is made of.
pub(crate) fn timeline(p: &Project, s: &Sequence) -> Value {
    let f = |t: Time| s.rate.to_frame_round(t);
    let mut lines = vec![];
    for t in s.video.iter().rev().chain(&s.audio).chain(&s.subs) {
        let n = t.clips.len();
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        let mut media: BTreeMap<Id, usize> = BTreeMap::new();
        let (mut gap, mut gaps, mut last) = (Time::ZERO, 0, Time::ZERO);
        let (mut graded, mut off, mut lens): (usize, usize, Vec<i64>) = (0, 0, vec![]);
        for c in &t.clips {
            *kinds.entry(serde_json::to_value(c.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()).or_default() += 1;
            if c.kind == ClipKind::Media {
                *media.entry(c.media).or_default() += 1;
            }
            if c.start > last {
                gap += c.start - last;
                gaps += 1;
            }
            last = c.end();
            graded += c.grade.is_some() as usize;
            off += !c.enabled as usize;
            lens.push(f(c.end()) - f(c.start));
        }
        lens.sort_unstable();
        let mut top: Vec<(usize, Id)> = media.iter().map(|(k, v)| (*v, *k)).collect();
        top.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let names: Vec<String> = top.iter().take(3).map(|(n, id)| format!("{} x{n}", p.media.get(id).map_or("?", |m| m.name.as_str()))).collect();
        let mut l = format!("{}{}: {n} clips", s.track_label(t.id), if t.name.is_empty() || t.name == s.track_label(t.id) { String::new() } else { format!(" '{}'", t.name) });
        if n > 0 {
            l += &format!(" [{}..{}), {} to {} frames, median {}", f(t.clips[0].start), f(last), lens[0], lens[n - 1], lens[n / 2]);
            l += &format!(" | {}", kinds.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "));
            if !media.is_empty() {
                l += &format!(" | {} media: {}{}", media.len(), names.join(", "), if media.len() > 3 { ", ..." } else { "" });
            }
        }
        for (k, v) in [("gaps", gaps), ("graded", graded), ("disabled", off)] {
            if v > 0 {
                l += &format!(" | {v} {k}");
            }
        }
        if gaps > 0 {
            l += &format!(" ({} frames)", f(gap));
        }
        for (k, v) in [("locked", t.locked), ("muted", t.muted), ("solo", t.solo)] {
            if v {
                l += &format!(" | {k}");
            }
        }
        lines.push(l);
    }
    let marks: Vec<String> = s.markers.iter().take(12).map(|m| format!("{} {}", tc(s, m.t), m.name)).collect();
    let mut o = json!({"timeline": format!("timeline:{}", s.id), "name": s.name, "rate": s.rate, "size": [s.width, s.height], "frames": s.frame_count(), "duration": time_json(s, s.duration()), "tracks": lines, "clips": s.tracks().map(|t| t.clips.len()).sum::<usize>(), "more": "timeline_get with from/to, tracks or clips lists clips; select finds them"});
    if !marks.is_empty() {
        o["markers"] = json!(marks);
        if s.markers.len() > 12 {
            o["markers_in_all"] = json!(s.markers.len());
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ten_thousand_clips_are_known_in_two_thousand_tokens() {
        let mut p = Project::default();
        for i in 0..400u64 {
            p.add_media(MediaItem { name: format!("A{i:03}_C{:03}_260903.MOV", i % 50), path: format!("/x/{i}"), info: MediaInfo { duration: Time::SECOND * 60, meta: [("camera.model".to_string(), format!("Camera {}", i % 5))].into(), video: vec![VideoStream { codec: "hevc".into(), width: 3840, height: 2160, rate: FrameRate::new(25, 1), frames: 1500, duration: Time::SECOND * 60, ..Default::default() }], ..Default::default() }, ..Default::default() });
        }
        for i in 0..60 {
            let id = p.new_id();
            p.bins.push(Bin { id, name: format!("Day {i:02}"), query: if i % 3 == 0 { format!("date:2026-09-{i:02}") } else { String::new() }, ..Default::default() });
        }
        let ids: Vec<Id> = p.media.keys().copied().collect();
        let r = FrameRate::new(25, 1);
        let mut tracks = vec![];
        for t in 0..10 {
            let mut clips = vec![];
            for i in 0..1000i64 {
                let id = p.new_id();
                clips.push(Arc::new(Clip { id, media: ids[(i as usize * 7 + t) % ids.len()], name: "clip".into(), start: r.from_frame(i * 50), dur: r.from_frame(48), ..Default::default() }));
            }
            let id = p.new_id();
            tracks.push(Arc::new(Track { id, clips, ..Default::default() }));
        }
        let s = Sequence { name: "Feature".into(), rate: r, video: tracks, ..Default::default() };
        p.add_sequence(s);
        let app = App::new(pn_engine::Engine::new());
        app.engine.doc.reset(p);
        let call = |t: &str, a: Value| app.call(&Ctx::none(), t, a).unwrap().json;
        let a = call("project_get", json!({"format": "compact"}));
        let b = call("timeline_get", json!({"format": "summary"}));
        let (x, y) = (crate::budget::of(&a), crate::budget::of(&b));
        println!("project {x} tokens, timeline {y} tokens");
        assert!(x <= 2000 && y <= 2000 && x + y <= 2600, "{x} {y}\n{a}\n{b}");
        assert!(b["clips"] == 10_000 && b["tracks"].as_array().unwrap().len() == 10);
        // any answer can be asked to fit
        for (t, args) in [("timeline_get", json!({"max_tokens": 1500})), ("media_get", json!({"max_tokens": 800})), ("project_get", json!({"max_tokens": 600}))] {
            let v = call(t, args.clone());
            let max = args["max_tokens"].as_u64().unwrap() as usize;
            assert!(crate::budget::of(&v) <= max + 10, "{t}: {}", crate::budget::of(&v));
            assert!(v["left_out"].is_array(), "{t}: what is missing is said");
        }
        let v = call("timeline_get", json!({"max_tokens": 1500}));
        assert!(v["tracks"].as_array().unwrap().len() >= 1);
    }
}
