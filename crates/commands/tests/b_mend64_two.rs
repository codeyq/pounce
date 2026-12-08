//! b-mend64, `edit-gapless`: what one hand put beside shots stays on its side of them when another takes back what it made of those shots, with the sound in time; where there is no
//! right place, the step is not taken back, and the reason is said.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::merge3::Side;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    RATE.from_frame(n)
}
fn c(id: Id) -> String {
    format!("clip:{id}")
}
struct Film {
    app: Arc<App>,
    s: Id,
    new: Id,
}
fn medium(p: &mut Project, name: &str) -> Id {
    let v = VideoStream { codec: "h264".into(), rate: RATE, duration: f(15000), width: 1920, height: 1080, frames: 15000, par: 1.0, ..Default::default() };
    let a = AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: f(15000), ..Default::default() };
    let info = MediaInfo { duration: f(15000), video: vec![v], audio: vec![a], ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
}
/// Six shots of 50, 51, … 55 frames with their sound; over each a title, ten frames behind its beginning, that is called as it is.
fn film(gapless: bool) -> Film {
    let mut p = Project::default();
    let (m, new) = (medium(&mut p, "film.mov"), medium(&mut p, "new.mov"));
    let (mut v, mut a, mut over, mut at) = (vec![], vec![], vec![], 0);
    for i in 0..6 {
        let x = Clip { id: p.new_id(), link: p.new_id(), media: m, name: format!("c{i}"), start: f(at), dur: f(50 + i), src_in: f(30 + i * 200), ..Default::default() };
        a.push(Arc::new(Clip { id: p.new_id(), ..x.clone() }));
        v.push(Arc::new(x));
        over.push(Arc::new(Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("over c{i}"), start: f(at + 10), dur: f(12), ..Default::default() }));
        at += 50 + i
    }
    let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
    let video = vec![track(TrackKind::Video, v), track(TrackKind::Video, over)];
    let audio = vec![track(TrackKind::Audio, a)];
    let s = p.add_sequence(Sequence { name: "EP".into(), rate: RATE, width: 1920, height: 1080, video, audio, ..Default::default() });
    p.active_sequence = s;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    if gapless {
        app.call(&Ctx::none(), "timeline", json!({"op": "settings", "values": {"mode": "gapless"}})).unwrap();
        let p = (*app.project()).clone();
        app.engine.doc.reset(p)
    }
    Film { app, s, new }
}
impl Film {
    fn run(&self, actor: &str, tool: &str, v: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, tool, v).map(|o| o.json)
    }
    #[track_caller]
    fn call(&self, actor: &str, tool: &str, v: Value) -> Value {
        self.run(actor, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().seq(self.s).cloned().unwrap()
    }
    fn shot(&self, i: usize) -> (ClipRef, ClipRef) {
        let s = self.seq();
        let v = s.video[0].clips.iter().find(|x| x.name == format!("c{i}")).cloned().unwrap();
        let a = s.audio.iter().flat_map(|t| &t.clips).find(|x| x.link == v.link && x.id != v.id).cloned().unwrap();
        (v, a)
    }
    fn names(&self) -> Vec<String> {
        self.seq().video[0].clips.iter().map(|x| x.name.clone()).collect()
    }
    fn insert(&self, at: i64) -> Result<Value> {
        self.run("agent:t", "place", json!({"source": {"media": format!("media:{}", self.new), "in": 68, "duration": "31f"}, "mode": "insert", "at": format!("{at}f"), "track": "V1"}))
    }
    fn undo(&self) -> Result<Value> {
        self.run("person", "history", json!({"op": "undo", "actor": "person"}))
    }
    /// No gap, every sound in time, everything over the picture that it lay over.
    fn wrong(&self) -> Vec<String> {
        let s = self.seq();
        let (mut out, mut at) = (validate::validate(&self.app.project()), Time::ZERO);
        for x in &s.video[0].clips {
            if x.start != at {
                out.push(format!("a gap before {}", x.name))
            }
            at = x.end()
        }
        for x in s.audio.iter().flat_map(|t| &t.clips).filter(|x| x.kind == ClipKind::Media) {
            if let Some(v) = s.video[0].clips.iter().find(|v| v.link == x.link && x.link != 0)
                && v.kind == ClipKind::Media
                && x.start - v.start != x.src_in - v.src_in
            {
                out.push(format!("the sound of {} is at {} and it at {}", v.name, RATE.to_frame_round(x.start), RATE.to_frame_round(v.start)))
            }
        }
        for x in s.video.iter().skip(1).flat_map(|t| &t.clips).filter(|x| x.name.starts_with("over ")) {
            // (the part of that shot that shows its eleventh frame)
            let i: i64 = x.name[6..].parse().unwrap();
            let Some(v) = s.video[0].clips.iter().find(|v| v.name == x.name[5..] && v.kind == ClipKind::Media && (v.src_in..v.src_in + v.dur).contains(&f(40 + i * 200))) else { continue };
            if x.start - v.start != f(40 + i * 200) - v.src_in {
                out.push(format!("{} lies at {} and its shot at {}", x.name, RATE.to_frame_round(x.start), RATE.to_frame_round(v.start)))
            }
        }
        out
    }
}
fn at(f: &Film, name: &str) -> i64 {
    RATE.to_frame_round(f.seq().video[0].clips.iter().find(|x| x.name == name).unwrap().start)
}
/// The person makes a compound of shots (with their sound or without), the agent puts something in somewhere, the person takes the compound back: the film is what it was with the
/// shots in the place of the compound.
#[test]
fn what_lies_beside_a_compound_lies_beside_what_it_was_made_of() {
    let mut n = 0;
    for shots in [vec![0], vec![1], vec![5], vec![1, 2], vec![2, 3, 4], vec![0, 1], vec![4, 5]] {
        for sound in [true, false] {
            for place in ["before", "behind", "in the one before", "at the beginning", "at the end", "twice"] {
                let k = film(true);
                let ids: Vec<String> = shots.iter().flat_map(|i| [Some(k.shot(*i).0.id), sound.then(|| k.shot(*i).1.id)]).flatten().map(c).collect();
                k.call("person", "compound", json!({"op": "create", "clips": ids, "name": "Two"}));
                let s = k.seq();
                let i = s.video[0].clips.iter().position(|x| x.name == "Two").unwrap();
                let two = s.video[0].clips[i].clone();
                let frame = |t: Time| RATE.to_frame_round(t);
                let _ = match place {
                    "before" => k.insert(frame(two.start)),
                    "behind" => k.insert(frame(two.end())),
                    "in the one before" if i > 0 => k.insert(frame(two.start) - 20),
                    "in the one before" => continue,
                    "at the beginning" => k.insert(0),
                    "at the end" => k.insert(frame(s.video[0].clips.last().unwrap().end())),
                    _ => {
                        k.insert(frame(two.start)).unwrap();
                        k.insert(frame(two.end()) + 31)
                    }
                }
                .unwrap();
                let want: Vec<String> = k.names().into_iter().flat_map(|x| if x == "Two" { shots.iter().map(|i| format!("c{i}")).collect() } else { vec![x] }).collect();
                let what = format!("{shots:?}, sound {sound}, {place}");
                k.undo().unwrap_or_else(|e| panic!("{what}: {e:#}"));
                assert_eq!((k.names(), k.wrong()), (want, vec![]), "{what}");
                n += 1
            }
        }
    }
    assert!(n > 70, "{n}")
}
/// The agent took the compound to another place: what it was made of is there.
#[test]
fn where_a_compound_was_taken_its_shots_are() {
    for (shots, to) in [(vec![1], 4), (vec![4], 1), (vec![1, 2], 5), (vec![3, 4], 0)] {
        let k = film(true);
        let ids: Vec<String> = shots.iter().flat_map(|i| [k.shot(*i).0.id, k.shot(*i).1.id]).map(c).collect();
        k.call("person", "compound", json!({"op": "create", "clips": ids, "name": "Two"}));
        let two = k.seq().video[0].clips.iter().find(|x| x.name == "Two").unwrap().id;
        let place = at(&k, &format!("c{to}"));
        k.call("agent:t", "edit", json!({"op": "move", "clips": [c(two)], "to": format!("{place}f"), "mode": "insert"}));
        let was = k.names();
        let want: Vec<String> = was.iter().flat_map(|x| if x == "Two" { shots.iter().map(|i| format!("c{i}")).collect() } else { vec![x.clone()] }).collect();
        assert_ne!(want, (0..6).map(|i| format!("c{i}")).collect::<Vec<_>>(), "it was moved");
        match k.undo() {
            Ok(_) => assert_eq!((k.names(), k.wrong()), (want, vec![]), "{shots:?} to {to}"),
            Err(e) => {
                println!("{shots:?} to {to}: {e:#}");
                assert_eq!(k.names(), was)
            }
        }
    }
}
/// The person takes a compound apart; the agent puts something before, behind or between what was in it; the person takes that back. Between them there is no place in a compound.
#[test]
fn between_the_shots_of_a_compound_is_no_place() {
    let made = || {
        let k = film(true);
        let ids: Vec<String> = [2, 3].iter().flat_map(|i| [k.shot(*i).0.id, k.shot(*i).1.id]).map(c).collect();
        k.call("person", "compound", json!({"op": "create", "clips": ids, "name": "Two"}));
        let p = (*k.app.project()).clone();
        k.app.engine.doc.reset(p);
        let two = k.seq().video[0].clips.iter().find(|x| x.name == "Two").unwrap().id;
        k.call("person", "compound", json!({"op": "decompose", "clip": c(two)}));
        k
    };
    for (place, want) in [("c2", Some(vec!["c0", "c1", "new.mov", "Two", "c4", "c5"])), ("c4", Some(vec!["c0", "c1", "Two", "new.mov", "c4", "c5"])), ("c3", None)] {
        let k = made();
        k.insert(at(&k, place)).unwrap();
        let was = k.seq();
        match (k.undo(), want) {
            (Ok(_), Some(w)) => assert_eq!((k.names(), k.wrong()), (w.into_iter().map(String::from).collect(), vec![]), "before {place}"),
            (Err(e), None) => {
                let e = format!("{e:#}");
                assert!(e.contains("cannot be taken apart there"), "{e}");
                assert_eq!(*k.seq(), *was, "nothing is changed")
            }
            (r, w) => panic!("before {place}: {:?}, and {w:?} was to be", r.map_err(|e| format!("{e:#}"))),
        }
    }
    // each shot a compound of its own, in one step: between them there is one
    let k = film(true);
    let ids: Vec<Value> = [2, 3].iter().map(|i| json!({"tool": "compound", "args": {"op": "create", "clips": [c(k.shot(*i).0.id), c(k.shot(*i).1.id)], "name": format!("K{i}")}})).collect();
    k.call("person", "batch", json!({"ops": ids}));
    k.insert(at(&k, "K3")).unwrap();
    k.undo().unwrap();
    assert_eq!((k.names().join(" "), k.wrong()), ("c0 c1 c2 new.mov c3 c4 c5".into(), vec![]));
}
/// Two files of one film: one cut a stretch out, the other changed a shot of it; somebody decides for one of them. What lay over the stretch lies as the one has it whose shot it is.
#[test]
fn what_lay_over_a_stretch_goes_with_whose_it_is() {
    let pull = |k: &Film, by: i64| k.call("person", "trim", json!({"op": "ripple", "clip": c(k.shot(2).0.id), "edge": "tail", "delta": format!("{by}f")}));
    // (from the middle of c1 to twenty frames before the end of c2; the part that is left is pulled out)
    let cut = |k: &Film| {
        k.call("person", "edit", json!({"op": "cut", "from": "70f", "to": "133f", "tracks": ["V1", "A1"]}));
        k.call("person", "trim", json!({"op": "ripple", "clip": c(k.shot(0).0.id), "edge": "tail", "delta": "-4f"}))
    };
    for (side, whose) in [(Side::Ours, "the one who pulled"), (Side::Theirs, "the one who cut")] {
        let k = film(true);
        let base = (*k.app.project()).clone();
        pull(&k, -6);
        let ours = (*k.app.project()).clone();
        k.app.engine.doc.reset(base.clone());
        cut(&k);
        let theirs = (*k.app.project()).clone();
        let j = ways::join(&base, &ours, &theirs, &|_| Some(side)).unwrap();
        let s = j.p.seq(k.s).cloned().unwrap();
        let place = |s: &Sequence| RATE.to_frame_round(s.video.iter().skip(1).flat_map(|t| &t.clips).find(|x| x.name == "over c2").unwrap().start);
        k.app.engine.doc.reset(j.p.clone());
        assert_eq!(k.wrong(), Vec::<String>::new(), "{whose}");
        if side == Side::Theirs {
            assert_eq!(place(&s), place(theirs.seq(k.s).unwrap()), "{whose}: {:?}", k.names())
        } else {
            assert_eq!(place(&s), at(&k, "c2") + 10, "{whose}: {:?}", k.names())
        }
    }
}
/// Two files of one film, decided for one of them where both did something to one thing: the film that comes out.
fn joined(one: &dyn Fn(&Film), other: &dyn Fn(&Film), side: Side) -> (Film, Project, Project) {
    let k = film(true);
    let base = (*k.app.project()).clone();
    one(&k);
    let ours = (*k.app.project()).clone();
    k.app.engine.doc.reset(base.clone());
    other(&k);
    let theirs = (*k.app.project()).clone();
    let j = ways::join(&base, &ours, &theirs, &|_| Some(side)).unwrap();
    k.app.engine.doc.reset(j.p);
    (k, ours, theirs)
}
fn over(p: &Project, seq: Id, name: &str) -> i64 {
    RATE.to_frame_round(p.seq(seq).unwrap().video.iter().skip(1).flat_map(|t| &t.clips).find(|x| x.name == name).unwrap().start)
}
/// One cuts two shots out altogether, the other makes one of them run faster; it is decided for who cut: what lay over them lies where that one left it.
#[test]
fn who_cuts_leaves_what_lay_there_where_it_is() {
    let cut = |k: &Film| drop(k.call("person", "edit", json!({"op": "cut", "from": format!("{}f", at(k, "c2")), "to": format!("{}f", at(k, "c4")), "tracks": ["V1", "A1"]})));
    let fast = |k: &Film| drop(k.call("person", "speed", json!({"op": "set", "clips": [c(k.shot(3).0.id)], "percent": 110})));
    for ours in [true, false] {
        let (k, a, b) = if ours { joined(&cut, &fast, Side::Ours) } else { joined(&fast, &cut, Side::Theirs) };
        let who = if ours { &a } else { &b };
        assert_eq!(k.names().join(" "), "c0 c1 c4 c5", "{ours}");
        for name in ["over c2", "over c3", "over c4", "over c5"] {
            assert_eq!(over(&k.app.project(), k.s, name), over(who, k.s, name), "{name}, {ours}")
        }
        assert_eq!(k.wrong(), Vec::<String>::new(), "{ours}");
    }
}
/// One cuts the head off a shot and pulls its end out, the other trims its end: it is one shot, and it is there once.
#[test]
fn a_shot_that_was_cut_and_pulled_out_is_there_once() {
    let cut = |k: &Film| {
        let from = at(k, "c2");
        k.call("person", "edit", json!({"op": "cut", "from": format!("{}f", from - 5), "to": format!("{}f", from + 20), "tracks": ["V1", "A1"]}));
        k.call("person", "trim", json!({"op": "ripple", "clip": c(k.shot(2).0.id), "edge": "tail", "delta": "9f"}));
    };
    let trim = |k: &Film| drop(k.call("person", "trim", json!({"op": "ripple", "clip": c(k.shot(2).0.id), "edge": "tail", "delta": "-4f"})));
    for side in [Side::Ours, Side::Theirs] {
        for turn in [false, true] {
            let (k, ..) = if turn { joined(&trim, &cut, side) } else { joined(&cut, &trim, side) };
            assert_eq!((k.names().join(" "), k.wrong()), ("c0 c1 c2 c3 c4 c5".into(), vec![]), "{side:?} {turn}");
        }
    }
}
/// One puts something right before a shot; the other takes out what was before that, and puts another shot there: it is right before its shot.
#[test]
fn what_was_put_before_a_shot_is_before_it() {
    let put = |k: &Film| drop(k.insert(at(k, "c4")).unwrap());
    let other = |k: &Film| {
        k.call("person", "edit", json!({"op": "move", "clips": [c(k.shot(1).0.id)], "to": format!("{}f", at(k, "c4") - 51), "mode": "insert"}));
        k.call("person", "edit", json!({"op": "ripple_delete", "clips": [c(k.shot(3).0.id)]}));
        assert_eq!(k.names().join(" "), "c0 c2 c1 c4 c5")
    };
    for turn in [false, true] {
        let (k, ..) = if turn { joined(&other, &put, Side::Ours) } else { joined(&put, &other, Side::Ours) };
        assert_eq!((k.names().join(" "), k.wrong()), ("c0 c2 c1 new.mov c4 c5".into(), vec![]), "{turn}");
    }
}
/// The person takes out a picture and leaves its sound; the agent puts something behind the film; the person takes that back: the picture is there again, in time with its sound.
#[test]
fn a_picture_that_comes_back_is_in_time_with_its_sound() {
    for shot in [1, 3, 5] {
        let k = film(true);
        k.call("person", "edit", json!({"op": "ripple_delete", "clips": [c(k.shot(shot).0.id)], "linked": false}));
        let end = RATE.to_frame_round(k.seq().video[0].clips.last().unwrap().end());
        k.insert(end).unwrap();
        k.undo().unwrap();
        assert!(k.wrong().is_empty() && k.names().len() == 7, "{shot}: {:?} {:?}", k.names(), k.wrong());
    }
}
