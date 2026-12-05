//! edit-gapless: random edits of a film with everything that a film has. What nobody named lies where its picture is: connected pictures with sound that begins before
//! them, captions (linked or not), markers and their ranges, levels that were ridden; the film is the one that the same edit makes in a timeline of tracks whose gaps
//! close; a copy of the timeline is edited like the first one; one step takes it back and brings it again, byte for byte.
mod cutting;
use cutting::*;
use pn_base::*;
use pn_model::serialize::project_bytes;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
    fn at(&mut self, a: i64, b: i64) -> i64 {
        a + self.n((b - a).max(1) as usize) as i64
    }
}
fn fr(t: Time) -> i64 {
    R.to_frame_round(t)
}
fn mode(k: &Kit, m: &str) {
    k.call("timeline", json!({"op": "settings", "values": {"mode": m}}));
}
/// V1 and A1: eight linked pairs, each of a part of the first medium that no other one shows. V2 and A2: connected pictures with their sound, which begins 6 frames
/// before some of them. V3: pictures alone; A3: sound alone, ridden. S1: captions linked to the pairs of V1, S2: captions that are linked to nothing. Markers.
fn film(r: &mut Rng) -> Kit {
    let k = kit();
    let mut p = (*k.app.project()).clone();
    let mut s = (**p.seq(k.s).unwrap()).clone();
    let (mut v, mut a, mut sub, mut loose, mut at) = (vec![], vec![], vec![], vec![], 0);
    let media = |p: &mut Project, m: Id, name: String, at: i64, n: i64, src: i64, link: Id| Arc::new(Clip { id: p.new_id(), link, media: m, name, start: f(at), dur: f(n), src_in: f(src), ..Default::default() });
    let text = |p: &mut Project, t: String, at: i64, n: i64, link: Id| {
        let mut c = Clip { id: p.new_id(), link, kind: ClipKind::Title, name: t.clone(), start: f(at), dur: f(n), ..Default::default() };
        c.gen_params.set_text("text", &t);
        Arc::new(c)
    };
    for i in 0..8 {
        let n = r.at(24, 70);
        let link = p.new_id();
        v.push(media(&mut p, k.m[0], format!("c{i}"), at, n, 20 + i * 110, link));
        a.push(media(&mut p, k.m[0], format!("c{i}"), at, n, 20 + i * 110, link));
        sub.push(text(&mut p, format!("said {i}"), at + 3, 12, link));
        loose.push(text(&mut p, format!("loose {i}"), at + 5, 9, 0));
        at += n;
    }
    let (mut v2, mut a2, mut v3, mut a3, mut t) = (vec![], vec![], vec![], vec![], r.at(8, 20));
    while t < at - 20 {
        let n = r.at(8, 40);
        let (link, early) = (p.new_id(), 6 * r.n(2) as i64);
        v2.push(media(&mut p, k.m[1], format!("over {t}"), t, n, 100 + t % 300, link));
        a2.push(media(&mut p, k.m[1], format!("over {t}"), t - early, n + early, 100 + t % 300 - early, link));
        t += n + r.at(7, 30)
    }
    for list in [&mut v3, &mut a3] {
        let mut t = r.at(0, 25);
        while t < at - 10 {
            let n = r.at(5, 50);
            list.push(media(&mut p, k.m[2], format!("more {t}"), t, n, t % 300, 0));
            t += n + r.at(0, 30)
        }
    }
    let track = |p: &mut Project, kind, clips| Track { id: p.new_id(), kind, clips, ..Default::default() };
    let mut ridden = track(&mut p, TrackKind::Audio, a3);
    let keys = (0..at / 15).map(|i| Keyframe::new(f(i * 15), -(r.n(20) as f32))).collect();
    ridden.audio.set_keys(schemas::track_audio(), "volume", keys).unwrap();
    s.video = vec![Arc::new(Track { clips: v, ..(*s.video[0]).clone() }), Arc::new(track(&mut p, TrackKind::Video, v2)), Arc::new(track(&mut p, TrackKind::Video, v3))];
    s.audio = vec![Arc::new(Track { clips: a, ..(*s.audio[0]).clone() }), Arc::new(track(&mut p, TrackKind::Audio, a2)), Arc::new(ridden)];
    s.subs = vec![Arc::new(track(&mut p, TrackKind::Subtitle, sub)), Arc::new(track(&mut p, TrackKind::Subtitle, loose))];
    s.markers = (0..6).map(|i| Marker { id: p.new_id(), t: f(r.at(0, at)), dur: if i % 2 == 0 { f(r.at(2, 12)) } else { Time::ZERO }, ..Default::default() }).collect();
    s.markers.sort_by_key(|m| (m.t, m.id));
    s.automation_follows = true;
    p.sequences.insert(k.s, Arc::new(s));
    assert!(pn_model::validate::validate(&p).is_empty(), "{:?}", pn_model::validate::validate(&p));
    k.app.engine.doc.reset(p);
    mode(&k, "gapless");
    k
}
/// An edit, and the clips that it names. `pair`: what the same edit of the copy names, by their places.
fn edit_of(r: &mut Rng, s: &Sequence, m: &[Id; 3]) -> (&'static str, Value, Vec<Id>) {
    let v = &s.video[0].clips;
    let any = v[r.n(v.len())].clone();
    let end = fr(v.last().unwrap().end());
    let (from, n) = (r.at(0, end - 5), r.at(2, 30));
    let others: Vec<Id> = s.video.iter().skip(1).chain(s.audio.iter().skip(1)).flat_map(|t| &t.clips).map(|c| c.id).collect();
    let o = others.get(r.n(others.len())).copied().unwrap_or(any.id);
    let src = r.at(0, 15);
    let new = json!({"media": format!("media:{}", m[2]), "in": src, "out": src + 1});
    let d = match r.at(-12, 13) {
        0 => 3,
        d => d,
    };
    let edge = ["head", "tail"][r.n(2)];
    let (a, b) = (format!("{from}f"), format!("{}f", from + n));
    match r.n(31) {
        0 => ("edit", json!({"op": "delete", "clips": [c(any.id)]}), vec![any.id]),
        1 => ("edit", json!({"op": "ripple_delete", "clips": [c(any.id)]}), vec![any.id]),
        2 => ("edit", json!({"op": "extract", "from": a, "to": b}), vec![]),
        3 => ("edit", json!({"op": "extract", "from": a, "to": b, "tracks": ["V1", "A1"]}), vec![]),
        4 => ("edit", json!({"op": "split", "at": a, "tracks": ["V1", "A1"]}), vec![]),
        5 => ("edit", json!({"op": "split", "at": a}), vec![]),
        6 => ("trim", json!({"op": "ripple", "clip": c(any.id), "edge": edge, "delta": format!("{d}f")}), vec![any.id]),
        7 => ("trim", json!({"op": "resize", "clip": c(any.id), "edge": edge, "delta": format!("{d}f")}), vec![any.id]),
        8 => ("trim", json!({"op": "roll", "clip": c(any.id), "edge": edge, "delta": format!("{d}f")}), vec![any.id]),
        9 => ("trim", json!({"op": "slide", "clip": c(any.id), "delta": format!("{d}f")}), vec![any.id]),
        10 => ("place", json!({"source": new, "mode": "insert", "at": a, "track": "V1"}), vec![]),
        11 => ("place", json!({"source": new, "mode": "insert", "at": a, "track": "V2", "audio_track": "A2"}), vec![]),
        12 => ("place", json!({"source": new, "mode": "on_top", "at": a}), vec![]),
        13 => ("place", json!({"source": new, "mode": "append", "track": "V1"}), vec![]),
        14 => ("edit", json!({"op": "move", "clips": [c(any.id)], "dt": format!("{}f", r.at(-150, 150)), "mode": "insert"}), vec![any.id]),
        15 => ("edit", json!({"op": "move", "clips": [c(any.id)], "dt": format!("{}f", r.at(-150, 150))}), vec![any.id]),
        16 => ("edit", json!({"op": "move", "clips": [c(o)], "dt": format!("{}f", r.at(-40, 60))}), vec![o]),
        17 => ("edit", json!({"op": "ripple_delete", "clips": [c(o)]}), vec![o]),
        18 => ("edit", json!({"op": "delete", "clips": [c(any.id), c(o)]}), vec![any.id, o]),
        19 => ("trim", json!({"op": "ripple", "clip": c(o), "edge": edge, "delta": format!("{d}f")}), vec![o]),
        20 => {
            let other = v[r.n(v.len() - 1)].id;
            ("edit", json!({"op": "swap", "clips": [c(other), c(any.id)]}), vec![other, any.id])
        }
        21 => ("edit", json!({"op": "freeze", "clips": [c(any.id)], "at": format!("{}f", fr(any.start) + r.at(1, fr(any.dur))), "dur": "20f"}), vec![any.id]),
        22 => ("speed", json!({"op": "set", "clips": [c(any.id)], "speed": (if r.n(2) == 0 { 0.5 } else { 2.0 }), "ripple": true}), vec![any.id]),
        23 => ("edit", json!({"op": "ripple_delete", "from": a, "to": b, "tracks": ["V1", "A1"]}), vec![]),
        24 => ("edit", json!({"op": "duplicate", "clips": [c(any.id)]}), vec![any.id]),
        25 => ("place", json!({"source": new, "mode": "overwrite", "at": a, "track": "V1"}), vec![]),
        26 => ("place", json!({"source": new, "mode": "ripple_overwrite", "at": a, "track": "V1"}), s.video[0].clips.iter().find(|c| c.contains(f(from))).map(|c| c.id).into_iter().collect()),
        27 => ("compound", json!({"op": "create", "clips": [c(any.id)], "name": "In one"}), vec![any.id]),
        28 => ("nudge", json!({"op": "cuts", "cuts": [format!("{}.{edge}", c(any.id))], "by": format!("{d}f"), "how": (["ripple", "roll", "trim"][r.n(3)])}), vec![any.id]),
        29 => ("batch", json!({"ops": [{"tool": "edit", "args": {"op": "copy", "clips": [c(any.id), c(o)]}}, {"tool": "edit", "args": {"op": "paste", "at": a, "mode": "insert"}}]}), vec![any.id, o]),
        _ => ("trim", json!({"op": "slip", "clip": c(any.id), "delta": format!("{d}f")}), vec![any.id]),
    }
}
/// The picture of V1 at a time, where it is shown nowhere else: its medium and the frame of it.
fn picture(s: &Sequence, t: Time) -> Option<(Id, i64)> {
    let c = s.video[0].clips.iter().find(|c| c.contains(t))?;
    let x = (c.media, fr(c.src_in + (t - c.start)));
    (c.media != 0 && !c.freeze && c.speed == 1.0 && shown_at(s, x).is_some()).then_some(x)
}
/// Where V1 shows it, when it does so once.
fn shown_at(s: &Sequence, x: (Id, i64)) -> Option<i64> {
    let mut at = s.video[0].clips.iter().filter(|c| !c.freeze && c.speed == 1.0).filter_map(|c| {
        let d = x.1 - fr(c.src_in);
        (c.media == x.0 && d >= 0 && d < fr(c.dur)).then(|| fr(c.start) + d)
    });
    at.next().filter(|_| at.next().is_none())
}
fn film_of(s: &Sequence) -> Vec<(Id, i64, i64)> {
    let mut out: Vec<(Id, i64, i64)> = vec![];
    for c in &s.video[0].clips {
        let x = (c.media, fr(c.src_in), fr(c.dur));
        match out.last_mut() {
            Some(l) if l.0 == x.0 && l.1 + l.2 == x.1 && !c.freeze => l.2 += x.2,
            _ => out.push(x),
        }
    }
    out
}
/// What lies where, without the numbers of clips.
fn places(s: &Sequence) -> Vec<Vec<(String, i64, i64)>> {
    s.tracks().map(|t| t.clips.iter().map(|c| (c.name.clone(), fr(c.start), fr(c.dur))).collect()).collect()
}
#[test]
fn everything_lies_where_its_picture_is() {
    let seeds: u64 = std::env::var("GAPLESS_SEEDS").ok().and_then(|x| x.parse().ok()).unwrap_or(40);
    let one: Option<u64> = std::env::var("GAPLESS_SEED").ok().and_then(|x| x.parse().ok());
    let mut wrong: BTreeMap<String, (usize, String)> = Default::default();
    let mut refused: BTreeMap<String, (usize, String)> = Default::default();
    let mut done = 0;
    for seed in one.map_or(1..=seeds, |s| s..=s) {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let k = film(&mut r);
        for step in 0..8 {
            let before = k.seq();
            let (tool, v, named) = edit_of(&mut r, &before, &k.m);
            let state = k.app.project();
            let bytes = project_bytes(&state, None).unwrap();
            let kind = format!("{tool} {}{}", v["op"].as_str().or(v["mode"].as_str()).unwrap_or("?"), if named.iter().any(|n| before.find(*n).is_some_and(|f| f.0.id != before.video[0].id)) { " of another track" } else { "" });
            let mut say = |what: &str, more: String| {
                let e = wrong.entry(format!("{what}: {kind}")).or_insert((0, format!("seed {seed} step {step} {v}: {more}")));
                e.0 += 1;
            };
            // in tracks, and the gaps of V1 closed behind it (a delete on the storyline is a ripple delete there, a resize a ripple; a clip that is pulled changes the order)
            let pulled = v["op"] == "move" && v["mode"].is_null() && before.video[0].clips.iter().any(|c| named.contains(&c.id)) || v["op"] == "duplicate";
            let mut w = v.clone();
            match v["op"].as_str() {
                Some("delete") if named.len() == 1 => w["op"] = json!("ripple_delete"),
                Some("resize") => w["op"] = json!("ripple"),
                _ => {}
            }
            mode(&k, "tracks");
            let t = k.app.call(&pn_commands::Ctx::none(), tool, w);
            let tracks = t.is_ok().then(|| {
                let _ = k.app.call(&pn_commands::Ctx::none(), "edit", json!({"op": "close_all_gaps", "track": "V1"}));
                k.seq()
            });
            k.app.engine.doc.reset((*state).clone());
            if let Err(e) = k.app.call(&pn_commands::Ctx::none(), tool, v.clone()) {
                assert!(*k.app.project() == *state, "a refusal changed the project");
                if tracks.is_some() {
                    let e = format!("{e:#}");
                    let x = refused.entry(format!("{kind}: {}", e.chars().filter(|c| !c.is_ascii_digit()).take(70).collect::<String>())).or_insert((0, format!("seed {seed} step {step} {v}: {e}")));
                    x.0 += 1;
                }
                continue;
            }
            done += 1;
            let (now, after) = (k.seq(), k.app.project());
            if one.is_some() {
                println!("step {step} {v}");
                places(&now).iter().for_each(|t| println!("   {t:?}"));
                println!("   links {:?}", now.tracks().map(|t| t.clips.iter().map(|c| (c.id, c.name.clone(), fr(c.start), c.link, c.connected.to)).collect::<Vec<_>>()).collect::<Vec<_>>());
                println!("   markers {:?}", now.markers.iter().map(|m| (m.id, fr(m.t), fr(m.dur))).collect::<Vec<_>>())
            }
            let errors = pn_model::validate::validate(&after);
            if !errors.is_empty() {
                say("not valid", format!("{errors:?}"))
            }
            if !pn_model::edit::gapless::gaps(&now).is_empty() {
                say("gaps", format!("{:?}", pn_model::edit::gapless::gaps(&now)))
            }
            // back and forth
            k.undo();
            if project_bytes(&k.app.project(), None).unwrap() != bytes {
                say("undo", String::new())
            }
            k.app.engine.doc.redo();
            assert!(*k.app.project() == *after, "redo");
            if let Some(t) = tracks.as_ref().filter(|_| !pulled) {
                if film_of(t) != film_of(&now) {
                    say("another film", format!("tracks {:?}\n   gapless {:?}", film_of(t), film_of(&now)))
                }
            }
            // a slip changes what is seen and moves nothing; the rest is looked at by what is seen
            let slip = v["op"] == "slip";
            let gone = |id: Id| now.clip(id).is_none();
            // where the picture of the film at a time is now. (What a trim takes of a clip its neighbour may show, when both were one: that is none of it; nor is what was placed of the same medium.)
            let same = |t: Time, x: (Id, i64)| {
                let clip = |s: &Sequence, t: Time| s.video[0].clips.iter().find(|c| c.contains(t)).map(|c| c.id);
                shown_at(&now, x).filter(|_| tool != "place" || x.0 != k.m[2]).filter(|at| tool != "trim" || clip(&now, f(*at)) == clip(&before, t))
            };
            if slip {
                for (a, b) in before.tracks().zip(now.tracks()) {
                    if a.clips.iter().map(|c| (c.id, c.start, c.dur)).ne(b.clips.iter().map(|c| (c.id, c.start, c.dur))) {
                        say("a slip moved something", format!("on {}", before.track_label(a.id)))
                    }
                }
            }
            // automation of sound that lies where it lay is as it was, whatever the steps of the edit did with it
            for (a, b) in before.audio.iter().filter_map(|a| Some((a, now.track(a.id)?))) {
                if a.clips.iter().map(|c| (c.id, c.start, c.dur, c.src_in)).eq(b.clips.iter().map(|c| (c.id, c.start, c.dur, c.src_in))) && a.audio != b.audio {
                    say("automation that had nowhere to go", format!("on {}", before.track_label(a.id)))
                }
            }
            let of_named = |c: &Clip| named.contains(&c.id) || c.link != 0 && named.iter().any(|n| before.clip(*n).is_some_and(|n| n.link == c.link));
            for old in before.tracks().skip(1).filter(|t| t.kind != TrackKind::Subtitle).flat_map(|t| &t.clips).filter(|c| !of_named(c)) {
                let main = before.video[0].clips.iter().any(|c| c.link != 0 && c.link == old.link);
                let Some(new) = now.clip(old.id).filter(|n| n.dur == old.dur) else { continue };
                // the content of it that lay over a picture; linked ones go by the lowest picture among them
                let lead = before.video.iter().flat_map(|t| &t.clips).chain(before.audio.iter().flat_map(|t| &t.clips)).find(|c| c.link == old.link && old.link != 0).unwrap_or(old);
                let (a, b) = (lead.start - old.start, old.start - old.key_origin);
                // (one that is connected to a clip which does not lie under it goes with that)
                let under = before.video[0].clips.iter().find(|c| c.contains(lead.start));
                if !main && under.is_none_or(|u| u.id != lead.connected.to) {
                    continue;
                }
                let Some(x) = picture(&before, lead.start).filter(|_| !slip) else { continue };
                let there = now.clip(lead.id).is_none_or(|l| l.key_origin == lead.key_origin) && !gone(lead.id);
                if let Some(at) = same(lead.start, x).filter(|_| there) {
                    let is = fr(new.start - new.key_origin - b + old.start + a);
                    // (what would begin before the film begins with it)
                    if is != at && new.start > Time::ZERO {
                        say(if main { "sound of the film out of sync" } else { "beside its picture" }, format!("{} was at {}, is at {}; its picture is at {at}, it lies at {is}", old.name, fr(old.start), fr(new.start)))
                    }
                }
            }
            // captions with the clip of their link that most of them lies over, those that are linked to nothing with the picture there
            for old in before.subs.iter().flat_map(|t| &t.clips).filter(|c| !of_named(c)) {
                let Some(new) = now.clip(old.id).filter(|n| n.dur == old.dur && !slip) else { continue };
                let mid = |c: &Clip| c.start + f(fr(c.dur) / 2);
                let over = |x: &Clip| x.end().min(old.end()) - x.start.max(old.start);
                let of = before.video.iter().chain(&before.audio).flat_map(|t| &t.clips).filter(|x| old.link != 0 && x.link == old.link && over(x).0 > 0).max_by_key(|x| over(x));
                if let Some(x) = of {
                    if let Some(n) = now.clip(x.id).filter(|n| (n.dur, n.key_origin, n.speed) == (x.dur, x.key_origin, x.speed) && n.start - x.start != new.start - old.start) {
                        say("a caption beside its clip", format!("{} was at {}, is at {}; {} went from {} to {}", old.name, fr(old.start), fr(new.start), x.name, fr(x.start), fr(n.start)))
                    }
                    continue;
                }
                if let Some(at) = picture(&before, mid(old)).filter(|_| old.link == 0).and_then(|x| same(mid(old), x)).filter(|at| (at - fr(mid(new))).abs() > 1) {
                    say("a caption beside its picture", format!("{} was at {}, is at {}; what its middle lay over is at {at}", old.name, fr(old.start), fr(new.start)))
                }
            }
            for old in &before.markers {
                let new = now.markers.iter().find(|m| m.id == old.id).expect("a marker is gone");
                if let Some(at) = picture(&before, old.t).filter(|_| !slip).and_then(|x| same(old.t, x)) {
                    if at != fr(new.t) {
                        say("a marker beside its picture", format!("it was at {}, is at {}; its picture is at {at}", fr(old.t), fr(new.t)))
                    }
                }
                let end = picture(&before, old.t + old.dur - f(1)).zip(picture(&before, old.t)).filter(|(a, b)| old.dur.0 > 0 && !slip && a.0 == b.0 && a.1 - b.1 == fr(old.dur) - 1);
                if let Some((a, b)) = end.and_then(|(a, b)| same(old.t + old.dur - f(1), a).zip(same(old.t, b))) {
                    if a >= b && a - b + 1 != fr(new.dur) {
                        say("a marker of another length", format!("{} frames, it was {}; its pictures are {} frames", fr(new.dur), fr(old.dur), a - b + 1))
                    }
                }
            }
            // what is heard of sound that was ridden is as loud as it was
            let level = |s: &Sequence, track: Id, t: Time| s.track(track).map(|k| k.audio.float(schemas::track_audio(), "volume", t));
            for old in before.audio[2].clips.iter().filter(|c| !of_named(c)) {
                let Some((t, _, new)) = now.find(old.id).filter(|x| x.0.id == before.audio[2].id) else { continue };
                for part in [0.2, 0.5, 0.8] {
                    let d = f((fr(new.dur) as f64 * part) as i64);
                    let was = old.start - old.key_origin + new.key_origin + d;
                    let (a, b) = (level(&before, before.audio[2].id, was).unwrap(), level(&now, t.id, new.start + d).unwrap());
                    if (a - b).abs() > 0.6 && was >= old.start && was < old.end() {
                        let spans = |s: &Sequence| s.track(t.id).map(|t| t.clips.iter().map(|c| (c.name.clone(), fr(c.start), fr(c.end()))).collect::<Vec<_>>());
                        let keys = |s: &Sequence| s.track(t.id).and_then(|t| t.audio.keys("volume").map(|k| k.iter().map(|k| (fr(k.t), k.v[0])).collect::<Vec<_>>()));
                        say("another level", format!("{} at {}, now {}: {a} dB, is {b}\n   {:?}\n   {:?}\n   {:?}\n   {:?}", old.name, fr(was), fr(new.start + d), spans(&before), spans(&now), keys(&before), keys(&now)));
                        break;
                    }
                }
            }
            for t in now.tracks() {
                for w in t.clips.windows(2).filter(|w| w[0].end() > w[1].start) {
                    say("covered", format!("{} on {}", w[1].name, now.track_label(t.id)))
                }
            }
            // the same in a copy of the timeline
            if step % 3 == 0 && tool != "batch" {
                k.undo();
                let o = k.call("timeline", json!({"op": "duplicate", "timeline": format!("timeline:{}", k.s), "name": "copy"}));
                let id = pn_commands::id_of(&o["timeline"]).unwrap();
                let copy = k.app.project().seq(id).unwrap().clone();
                let mut text = v.to_string();
                for (a, b) in before.tracks().flat_map(|t| &t.clips).zip(copy.tracks().flat_map(|t| &t.clips)) {
                    for end in ["\"", "."] {
                        text = text.replace(&format!("\"clip:{}{end}", a.id), &format!("\"CLIP:{}{end}", b.id))
                    }
                }
                let mut w: Value = serde_json::from_str(&text.replace("CLIP:", "clip:")).unwrap();
                w["timeline"] = json!(format!("timeline:{id}"));
                k.call(tool, w);
                let q = k.app.project().seq(id).unwrap().clone();
                if places(&q) != places(&now) {
                    say("another result in a copy", format!("\n   {:?}\n   {:?}", places(&now), places(&q)))
                }
                k.app.engine.doc.reset((*after).clone());
            }
        }
    }
    println!("{done} edits were made");
    for (k, (n, e)) in &refused {
        println!("refused here and not in tracks, {n}: {k}\n   {e}")
    }
    for (k, (n, e)) in &wrong {
        println!("{n} x {k}\n   {e}")
    }
    assert!(wrong.is_empty(), "{} kinds of wrong", wrong.len());
    assert!(done > 200, "only {done} edits were made");
}
