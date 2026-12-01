//! A bin as one continuous clip: media laid end to end in an order, with a time that names the place in each of them.
use super::*;

pub const ORDERS: &[&str] = &["name", "timecode", "camera", "duration", "date", "bin"];
/// A clip of the tape: where it begins and how long it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub media: Id,
    pub start: Time,
    pub len: Time,
}
/// In the order asked for; what has no length is left out.
pub fn tape(p: &Project, ids: &[Id], order: &str) -> Vec<Piece> {
    let mut l: Vec<&Arc<MediaItem>> = ids.iter().filter_map(|i| p.media.get(i)).filter(|m| m.info.has_video() && m.info.duration.0 > 0 && !m.info.is_still()).collect();
    let tc = |m: &MediaItem| match (m.info.start_tc, m.info.tc_rate.or(m.info.video.first().map(|v| v.rate))) {
        (Some(f), Some(r)) if r.num > 0 => r.from_frame(f).0,
        _ => i64::MAX,
    };
    // the natural order of names: clip 2 before clip 10
    let name = |m: &MediaItem| -> Vec<(u64, String)> {
        let mut out = vec![];
        let (mut word, mut num) = (String::new(), String::new());
        for c in m.name.to_lowercase().chars().chain(['\0']) {
            if c.is_ascii_digit() {
                num.push(c)
            } else {
                if !num.is_empty() {
                    out.push((num.parse().unwrap_or(u64::MAX), std::mem::take(&mut word)));
                    num.clear();
                }
                word.push(c)
            }
        }
        out.push((0, word));
        out.into_iter().map(|(n, w)| (n, w)).collect()
    };
    let words = |m: &MediaItem| name(m).into_iter().map(|(n, w)| (w, n)).collect::<Vec<_>>();
    match order {
        "timecode" => l.sort_by(|a, b| tc(a).cmp(&tc(b)).then(words(a).cmp(&words(b))).then(a.id.cmp(&b.id))),
        "camera" => l.sort_by(|a, b| a.info.camera().cmp(b.info.camera()).then(recorded(a).total_cmp(&recorded(b))).then(words(a).cmp(&words(b))).then(a.id.cmp(&b.id))),
        "duration" => l.sort_by(|a, b| b.info.duration.cmp(&a.info.duration).then(words(a).cmp(&words(b))).then(a.id.cmp(&b.id))),
        "date" => l.sort_by(|a, b| recorded(a).total_cmp(&recorded(b)).then(words(a).cmp(&words(b))).then(a.id.cmp(&b.id))),
        "bin" => l.sort_by(|a, b| a.place().total_cmp(&b.place()).then(a.id.cmp(&b.id))),
        _ => l.sort_by(|a, b| words(a).cmp(&words(b)).then(a.id.cmp(&b.id))),
    }
    let mut at = Time::ZERO;
    l.into_iter()
        .map(|m| {
            // whole frames of the source, so that every time of the tape is one frame of one clip
            let len = match m.info.video.first() {
                Some(v) if v.rate.num > 0 && v.frames > 0 && !v.vfr => v.rate.from_frame(v.frames),
                _ => m.info.duration,
            };
            let p = Piece { media: m.id, start: at, len };
            at += len;
            p
        })
        .collect()
}
/// Time of the tape -> clip and its own time.
pub fn find(t: &[Piece], at: Time) -> Option<(usize, Time)> {
    let i = t.partition_point(|p| p.start + p.len <= at);
    t.get(i).filter(|p| at >= p.start).map(|p| (i, at - p.start))
}
/// The stretch [from, to) of the tape as sources for `place`.
pub fn sources(t: &[Piece], from: Time, to: Time) -> Vec<(Id, Time, Time)> {
    t.iter()
        .filter_map(|p| {
            let (a, b) = (from.max(p.start), to.min(p.start + p.len));
            (b > a).then(|| (p.media, a - p.start, b - p.start))
        })
        .collect()
}
/// `media_get` with as=tape: the items that were found, as a tape.
pub(crate) fn answer(p: &Project, ids: &[Id], a: &Args) -> Result<Value> {
    let order = a.str("order").unwrap_or("name");
    ensure!(ORDERS.contains(&order), "order '{order}' is none of {}", ORDERS.join(", "));
    let t = tape(p, ids, order);
    ensure!(!t.is_empty(), "nothing that was found has moving pictures");
    let total = t.last().map_or(Time::ZERO, |p| p.start + p.len);
    let secs = |k: &str| -> Result<Option<Time>> {
        a.get(k).map(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim_end_matches('s').parse().ok())).filter(|x| *x >= 0.0).map(Time::from_secs).with_context(|| format!("{k}: seconds of the tape, a number"))).transpose()
    };
    let name = |id: Id| p.media.get(&id).map_or("", |m| m.name.as_str()).to_string();
    let s6 = |t: Time| (t.secs() * 1e6).round() / 1e6;
    let lines: Vec<String> = t.iter().map(|x| format!("{} [{:.3}..{:.3}) {}", mid(x.media), x.start.secs(), (x.start + x.len).secs(), name(x.media))).collect();
    let mut o = json!({"tape": lines, "order": order, "clips": t.len(), "duration_s": s6(total)});
    if let Some(at) = secs("at")? {
        let (i, inside) = find(&t, at).with_context(|| format!("at: {} s is beyond the end of the tape ({:.3} s)", at.secs(), total.secs()))?;
        o["at"] = json!({"media": mid(t[i].media), "name": name(t[i].media), "s": s6(inside)});
    }
    let (from, to) = (secs("from")?, secs("to")?);
    if from.is_some() || to.is_some() {
        let (f, mut e) = (from.unwrap_or(Time::ZERO), to.unwrap_or(total));
        ensure!(f < total, "from: {} s is beyond the end of the tape ({:.3} s)", f.secs(), total.secs());
        if e > total {
            e = crate::value::brought("to", e, total, (Time::ZERO, total))
        }
        ensure!(e > f, "from must be before to: {} s and {} s", f.secs(), e.secs());
        // seconds as they are: place reads them back to the same tick
        o["sources"] = json!(sources(&t, f, e).iter().map(|(m, a, b)| json!({"media": mid(*m), "in": a.secs(), "out": b.secs()})).collect::<Vec<_>>());
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> (Project, Vec<Id>) {
        let mut p = Project::default();
        let mut ids = vec![];
        for (i, (n, r, f)) in [("clip 10", FrameRate::new(30000, 1001), 300), ("clip 2", FrameRate::new(24000, 1001), 120), ("a", FrameRate::new(50, 1), 77), ("clip 2b", FrameRate::new(120000, 1001), 1)].iter().enumerate() {
            let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: *r, frames: *f, duration: r.from_frame(*f), par: 1.0, ..Default::default() };
            ids.push(p.add_media(MediaItem { name: n.to_string(), path: format!("/{i}"), info: MediaInfo { duration: r.from_frame(*f), start_tc: Some(1000 - i as i64), tc_rate: Some(*r), video: vec![v], ..Default::default() }, ..Default::default() }));
        }
        (p, ids)
    }
    #[test]
    fn every_moment_of_the_tape_is_one_moment_of_one_clip() {
        let (p, ids) = project();
        for order in ORDERS {
            let t = tape(&p, &ids, order);
            assert_eq!(t.len(), 4);
            let total = t.last().map(|x| x.start + x.len).unwrap();
            // every frame of every clip, there and back
            for (i, x) in t.iter().enumerate() {
                let r = p.media[&x.media].info.video[0].rate;
                for f in 0..r.to_frame_round(x.len) {
                    let inside = r.from_frame(f);
                    assert_eq!(find(&t, x.start + inside), Some((i, inside)), "{order} {f}");
                }
            }
            // and any tick of the tape is inside of exactly one
            for k in 0..997 {
                let at = Time(total.0 * k / 997);
                let (i, inside) = find(&t, at).unwrap();
                assert!(inside.0 >= 0 && inside < t[i].len && t[i].start + inside == at);
            }
            assert!(find(&t, total).is_none());
            let parts = sources(&t, Time(total.0 / 5), Time(total.0 * 4 / 5));
            assert_eq!(parts.iter().map(|x| (x.2 - x.1).0).sum::<i64>(), total.0 * 4 / 5 - total.0 / 5);
        }
        let names = |o: &str| tape(&p, &ids, o).iter().map(|x| p.media[&x.media].name.clone()).collect::<Vec<_>>();
        assert_eq!(names("name"), ["a", "clip 2", "clip 2b", "clip 10"]);
        assert_eq!(names("duration")[0], "clip 10");
    }
    /// Any bin: the orders are what they say, the tape has no hole and no overlap, every time of it is one (clip, time) and every (clip, time) one time.
    #[test]
    fn any_bin_is_a_tape() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut rng = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let rates = [FrameRate::new(24000, 1001), FrameRate::new(25, 1), FrameRate::new(30000, 1001), FrameRate::new(50, 1), FrameRate::new(120000, 1001)];
        for round in 0..60 {
            let mut p = Project::default();
            let mut ids = vec![];
            for i in 0..1 + rng(25) {
                let rate = rates[rng(5) as usize];
                let frames = 1 + rng(300) as i64;
                let vfr = rng(6) == 0;
                // a variable rate: it is as long as it is, whatever its frames would be
                let dur = if vfr { Time(rate.from_frame(frames).0 + rng(9999) as i64 * 17) } else { rate.from_frame(frames) };
                let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate, frames, duration: dur, vfr, par: 1.0, ..Default::default() };
                let kind = rng(8);
                let video = if kind == 0 { vec![] } else { vec![v] };
                let tc = (rng(4) > 0).then(|| rng(100_000) as i64);
                let mut info = MediaInfo { duration: if kind == 1 { Time::ZERO } else { dur }, video, start_tc: tc, tc_rate: tc.map(|_| rate), ..Default::default() };
                info.meta.insert("camera.model".into(), ["Zf", "A7R V", ""][rng(3) as usize].into());
                ids.push(p.add_media(MediaItem { name: format!("{} {}", ["clip", "B", "a"][rng(3) as usize], rng(120)), path: format!("/{i}"), info, ..Default::default() }));
            }
            let moving = ids.iter().filter(|i| p.media[i].info.has_video() && p.media[i].info.duration.0 > 0 && !p.media[i].info.is_still()).count();
            for order in ORDERS.iter().filter(|_| moving > 0) {
                let t = tape(&p, &ids, order);
                assert_eq!(t.len(), moving, "{round} {order}: every moving one, once");
                let once: std::collections::BTreeSet<Id> = t.iter().map(|x| x.media).collect();
                assert_eq!(once.len(), t.len());
                // no hole, no overlap
                let mut at = Time::ZERO;
                for x in &t {
                    assert!(x.start == at && x.len.0 > 0, "{round} {order}");
                    at += x.len;
                }
                // there and back, at the edges and inside
                for (i, x) in t.iter().enumerate() {
                    for inside in [Time::ZERO, Time(x.len.0 / 3), x.len - Time(1)] {
                        assert_eq!(find(&t, x.start + inside), Some((i, inside)), "{round} {order}");
                    }
                }
                assert!(find(&t, at).is_none() && find(&t, Time(-1)).is_none());
                for _ in 0..20 {
                    let a = Time(rng(at.0.max(1) as u64) as i64);
                    let Some((i, inside)) = find(&t, a) else { panic!("{round} {order}: no clip at {a:?}") };
                    assert!(t[i].start + inside == a && inside < t[i].len);
                }
                // a stretch is its parts, in their order, and each carries its clip
                let (a, b) = (Time(rng(at.0.max(1) as u64) as i64), Time(rng(at.0.max(1) as u64) as i64));
                let (a, b) = (a.min(b), a.max(b));
                let parts = sources(&t, a, b);
                assert_eq!(parts.iter().map(|x| (x.2 - x.1).0).sum::<i64>(), (b - a).0);
                let mut at = a;
                for (m, from, to) in parts {
                    let (i, inside) = find(&t, at).unwrap();
                    assert!((t[i].media, inside) == (m, from) && to > from && to <= t[i].len, "{round} {order}");
                    at += to - from;
                }
                // sorted as it says
                let item = |x: &Piece| p.media[&x.media].clone();
                let tc = |x: &Piece| item(x).info.start_tc.zip(item(x).info.tc_rate).map(|(f, r)| r.from_frame(f).0);
                match *order {
                    "duration" => assert!(t.windows(2).all(|w| item(&w[0]).info.duration >= item(&w[1]).info.duration), "{round}"),
                    "timecode" => assert!(t.windows(2).all(|w| match (tc(&w[0]), tc(&w[1])) { (Some(a), Some(b)) => a <= b, (None, Some(_)) => false, _ => true }), "{round}: without one they are last"),
                    "camera" => assert!(t.windows(2).all(|w| item(&w[0]).info.camera() <= item(&w[1]).info.camera()), "{round}"),
                    "name" => {
                        let key = |x: &Piece| { let n = item(x).name.to_lowercase(); let (w, d) = n.rsplit_once(' ').map(|(w, d)| (w.to_string(), d.parse::<u64>().unwrap())).unwrap(); (w, d) };
                        assert!(t.windows(2).all(|w| key(&w[0]) <= key(&w[1])), "{round}: {:?}", t.iter().map(key).collect::<Vec<_>>());
                    }
                    _ => {}
                }
            }
        }
    }
    /// What the command says of a stretch is placed as it is: each part is its clip, from and to the same frames.
    #[test]
    fn a_stretch_is_placed_as_it_is_said() {
        let (p, ids) = project();
        let app = App::new(pn_engine::Engine::with(Document::new(p)));
        let c = |t: &str, a: Value| app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        c("timeline", json!({"op": "create", "name": "T", "rate": "50", "size": [64, 64]}));
        let all = ids.iter().map(|i| mid(*i)).collect::<Vec<_>>();
        let t = c("media_get", json!({"as": "tape", "ids": all, "order": "duration"}));
        // into the second clip of the tape and out of it
        let o = c("media_get", json!({"as": "tape", "ids": all, "order": "duration", "from": 9.5, "to": 14.0, "at": 10.0}));
        assert_eq!((o["at"]["name"].as_str(), o["clips"].as_u64()), (Some("clip 10"), Some(4)), "{t}");
        let list = o["sources"].as_array().unwrap().clone();
        assert_eq!(list.len(), 2, "{o}");
        let placed = c("place", json!({"sources": list, "mode": "append"}));
        let clips = app.project().active().unwrap().video[0].clips.clone();
        assert_eq!(clips.len(), 2, "{placed}");
        for (k, s) in clips.iter().zip(&list) {
            assert_eq!(mid(k.media), s["media"].as_str().unwrap());
            let r = app.project().media[&k.media].info.video[0].rate;
            let want = Time::from_secs(s["in"].as_f64().unwrap());
            assert!((k.src_in - want).abs() <= r.frame_dur(), "{:?} {want:?}", k.src_in);
            let long = s["out"].as_f64().unwrap() - s["in"].as_f64().unwrap();
            assert!((k.dur.secs() - long).abs() <= 0.041, "{} {long}", k.dur.secs());
        }
    }
}
