//! fast-nearest-insert: the source goes in at the cut nearest to the playhead of the tracks that it goes to. Property: no clip is split, on any track; the cut
//! that is chosen is the closest in frames; what is said (target_cut, also of a rehearsal) is where it went.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn to(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
/// Three media: with picture and sound, picture alone, sound alone, sound of three streams.
fn project(rng: &mut Rng) -> Project {
    let mut p = Project { next_id: 9000, ..Default::default() };
    let v = VideoStream { width: 1920, height: 1080, rate: R, frames: 90_000, duration: Time::SECOND * 3600, par: 1.0, ..Default::default() };
    let a = AudioStream { channels: 2, sample_rate: 48000, duration: Time::SECOND * 3600, ..Default::default() };
    for (id, vs, n) in [(11, 1, 1), (12, 1, 0), (13, 0, 1), (14, 1, 3)] {
        let info = MediaInfo { duration: Time::SECOND * 3600, video: vec![v.clone(); vs], audio: vec![a.clone(); n], ..Default::default() };
        p.media.insert(id, Arc::new(MediaItem { id, name: format!("m{id}"), path: format!("/nowhere/{id}"), info, ..Default::default() }));
    }
    let mut next = 100u64;
    let mut track = |rng: &mut Rng, kind: TrackKind, id: Id, media: Id| {
        let (mut t, mut clips, sub) = (rng.to(3) as i64 * 5, vec![], rng.to(2));
        for _ in 0..rng.to(7) {
            t += [0, 0, 9][rng.to(3) as usize];
            let dur = 5 + rng.to(40) as i64;
            next += 1;
            // sound may end between two frames, and the next one begins there
            let off = |f: i64, a: u64| if kind == TrackKind::Audio && a > 0 && f % 3 == 0 { R.frame_dur() / 4 } else { Time::ZERO };
            let (x, y) = (R.from_frame(t) + off(t, sub), R.from_frame(t + dur) + off(t + dur, sub));
            clips.push(Arc::new(Clip { id: next, name: format!("c{next}"), kind: ClipKind::Media, media, start: x, dur: y - x, src_in: R.from_frame(1000), ..Default::default() }));
            t += dur;
        }
        Arc::new(Track { id, kind, clips, locked: rng.to(6) == 0, target: rng.to(3) > 0, sync_lock: rng.to(2) == 0, ..Default::default() })
    };
    let video = (0..3).map(|i| track(rng, TrackKind::Video, 1 + i, 12)).collect();
    // (numbers of their own: a project whose media and tracks share one is not sound, and an edit of it is refused where that is seen)
    let audio = (0..4).map(|i| track(rng, TrackKind::Audio, 20 + i, 13)).collect();
    let id = p.add_sequence(Sequence { name: "T".into(), rate: R, width: 1920, height: 1080, video, audio, ..Default::default() });
    p.active_sequence = id;
    let errors = validate::validate(&p);
    assert!(errors.is_empty(), "{errors:?}");
    p
}
type Kept = BTreeMap<Id, (Time, Time, f64, u32)>;
fn kept(s: &Sequence) -> Kept {
    s.tracks().flat_map(|t| &t.clips).map(|c| (c.id, (c.dur, c.src_in, c.speed, c.stream))).collect()
}
#[test]
fn no_clip_is_split_and_the_cut_is_the_closest() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut done, mut refused, mut moved, mut ties) = (0, 0, 0, 0);
    for _ in 0..400 {
        let p = project(&mut rng);
        let app = App::new(Engine::with(Document::new(p)));
        let s = app.project().active().unwrap().clone();
        let at = rng.to(260) as i64;
        let media = [11, 12, 13, 14][rng.to(4) as usize];
        let mut a = json!({"source": {"media": format!("media:{media}"), "in": "10f", "out": format!("{}f", 15 + rng.to(30))}, "mode": "nearest_insert", "at": format!("{at}f")});
        // a track by its name, or the target tracks
        if rng.to(4) == 0 {
            a["track"] = json!(format!("V{}", 1 + rng.to(3)));
        }
        if rng.to(4) == 0 {
            a["audio_track"] = json!(format!("A{}", 1 + rng.to(4)));
        }
        let said = app.call(&Ctx::none(), "place", { let mut d = a.clone(); d["dry_run"] = json!(true); d }).map(|o| o.json["target_cut"].clone());
        let o = match app.call(&Ctx::none(), "place", a.clone()) {
            Ok(o) => o.json,
            Err(e) => {
                assert!(said.is_err(), "{a}: rehearsed, and refused: {e:#}");
                assert!(*app.project().active().unwrap() == s);
                refused += 1;
                continue;
            }
        };
        let n = app.project().active().unwrap().clone();
        assert_eq!(said.unwrap(), o["target_cut"], "{a}");
        let cut = o["target_cut"]["f"].as_i64().unwrap();
        let new: Vec<(Id, ClipRef)> = n.tracks().flat_map(|t| t.clips.iter().map(move |c| (t.id, c.clone()))).filter(|(_, c)| s.clip(c.id).is_none()).collect();
        // no clip is split, on any track: those that were there are there, as long as they were
        let (before, after) = (kept(&s), kept(&n));
        for (id, was) in &before {
            assert_eq!(after.get(id), Some(was), "{a}: clip {id}");
        }
        let streams = |v: &Value| v.as_array().map_or(0, Vec::len);
        assert_eq!(new.len(), streams(&o["video"]) + streams(&o["audio"]), "{a}: {o}");
        assert!(!new.is_empty() && new.iter().all(|(_, c)| c.start == R.from_frame(cut)), "{a}: at the cut");
        // the closest one, of the tracks that it went to: every frame is asked whether a cut is there, and nothing lies over it
        let on: Vec<&TrackRef> = s.tracks().filter(|t| new.iter().any(|x| x.0 == t.id)).collect();
        let near = |t: Time, x: i64| (t - R.from_frame(x)).abs() < R.frame_dur();
        let ok = |x: i64| (x == 0 || on.iter().any(|t| t.clips.iter().any(|c| near(c.start, x) || near(c.end(), x)))) && !on.iter().any(|t| t.clips.iter().any(|c| c.start < R.from_frame(x) && R.from_frame(x) < c.end()));
        let best = (0..600).filter(|x| ok(*x)).min_by_key(|x| ((x - at).abs(), *x)).unwrap();
        assert_eq!(cut, best, "{a}: at {at}, on {:?}", on.iter().map(|t| s.track_label(t.id)).collect::<Vec<_>>());
        ties += (0..600).filter(|x| ok(*x) && (x - at).abs() == (best - at).abs()).count().saturating_sub(1);
        moved += (cut != at) as usize;
        done += 1;
        assert!(app.engine.doc.undo() && *app.project().active().unwrap() == s, "one step");
    }
    assert!(done > 200 && moved > 100 && refused > 5 && ties > 0, "{done} {moved} {refused} {ties}");
}
#[test]
fn the_playhead_is_meant_and_marks_are_not() {
    let mut rng = Rng(77);
    let mut p = project(&mut rng);
    let sid = p.active_sequence;
    {
        let s = p.seq_mut(sid).unwrap();
        let clip = |id: Id, at: i64, n: i64| Arc::new(Clip { id, kind: ClipKind::Media, media: 12, start: R.from_frame(at), dur: R.from_frame(n), src_in: R.from_frame(100), ..Default::default() });
        for (i, t) in s.video.iter_mut().enumerate() {
            let t = Arc::make_mut(t);
            (t.clips, t.locked, t.target) = (if i == 0 { vec![clip(501, 0, 40), clip(502, 40, 60)] } else { vec![] }, false, i == 0);
        }
    }
    let app = App::new(Engine::with(Document::new(p)));
    let call = |a: Value| app.call(&Ctx::none(), "place", a);
    app.call(&Ctx::none(), "ui_control", json!({"op": "seek", "at": "55f"})).map(|_| ()).unwrap();
    let a = json!({"source": {"media": "media:12", "in": "0f", "out": "10f"}, "mode": "nearest_insert"});
    let o = call(a.clone()).unwrap().json;
    assert_eq!(o["target_cut"]["f"], 40, "{o}");
    app.engine.doc.undo();
    for (change, why) in [(json!({"range": {"in": "5f", "out": "9f"}}), "no range with mode=nearest_insert"), (json!({"fill": "9f"}), "fill_fill"), (json!({"track": "V99"}), "V99")] {
        let mut x = a.clone();
        x.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        let e = format!("{:#}", call(x).err().unwrap());
        assert!(e.contains(why) || why == "fill_fill" && e.contains("fit_to_fill"), "{change}: {e}");
    }
    // several sources one behind the other, at one cut
    let o = call(json!({"sources": [{"media": "media:12", "in": "0f", "out": "10f"}, {"media": "media:12", "in": "20f", "out": "25f"}], "mode": "nearest_insert", "at": "45f"})).unwrap().json;
    let v: Vec<(i64, i64)> = app.project().active().unwrap().video[0].clips.iter().map(|c| (R.to_frame_round(c.start), R.to_frame_round(c.dur))).collect();
    assert_eq!(v, [(0, 40), (40, 10), (50, 5), (55, 60)], "{o}");
}
