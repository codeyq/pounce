//! Two hands on one timeline of tracks  fault 1 of judge 49b): time that one opens or closes is so for both; what a hand has put somewhere, or made, goes along with what the other one opened and closed
//! before that place; what is linked goes as one, and what lies over a shot that somebody took elsewhere goes with the shot. What cannot be known is asked.
use pn_base::*;
use pn_model::edit as ed;
use pn_model::merge3::Side;
use pn_model::*;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn fr(t: Time) -> i64 {
    R.to_frame_round(t)
}
/// Eight shots of fifty frames with their sound (V1, A1); a title ten frames into each (V2), twenty long; markers fifteen frames into each. V3 is empty.
struct Film {
    p: Project,
    s: Id,
    shots: Vec<Id>,
    sounds: Vec<Id>,
    titles: Vec<Id>,
    m: Id,
}
fn film() -> Film {
    let mut p = Project::default();
    let v = VideoStream { codec: "h264".into(), rate: R, duration: f(9000), width: 64, height: 36, frames: 9000, par: 1.0, ..Default::default() };
    let a = AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: f(9000), ..Default::default() };
    let m = p.add_media(MediaItem { name: "film.mov".into(), path: "/m/film.mov".into(), info: MediaInfo { duration: f(9000), video: vec![v], audio: vec![a], ..Default::default() }, offline: true, ..Default::default() });
    let (mut v, mut a, mut t, mut marks) = (vec![], vec![], vec![], vec![]);
    for i in 0..8 {
        let x = Clip { id: p.new_id(), link: p.new_id(), media: m, name: format!("c{i}"), start: f(i * 50), dur: f(50), src_in: f(100 + i * 300), ..Default::default() };
        a.push(Arc::new(Clip { id: p.new_id(), ..x.clone() }));
        v.push(Arc::new(x));
        let mut x = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("t{i}"), start: f(i * 50 + 10), dur: f(20), ..Default::default() };
        x.gen_params.set_text("text", &format!("t{i}"));
        t.push(Arc::new(x));
        marks.push(Marker { id: p.new_id(), t: f(i * 50 + 15), name: format!("m{i}"), ..Default::default() })
    }
    let ids = |l: &[ClipRef]| l.iter().map(|c| c.id).collect::<Vec<Id>>();
    let (shots, sounds, titles) = (ids(&v), ids(&a), ids(&t));
    let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
    let video = vec![track(TrackKind::Video, v), track(TrackKind::Video, t), track(TrackKind::Video, vec![])];
    let audio = vec![track(TrackKind::Audio, a)];
    let s = p.add_sequence(Sequence { name: "EP".into(), rate: R, width: 64, height: 36, video, audio, markers: marks, ..Default::default() });
    p.active_sequence = s;
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    Film { p, s, shots, sounds, titles, m }
}
type Edit<'a> = &'a dyn Fn(&mut Project);
impl Film {
    fn with(&self, l: &[Edit]) -> Project {
        let mut p = self.p.clone();
        l.iter().for_each(|e| e(&mut p));
        p
    }
    fn out(&self, i: usize) -> impl Fn(&mut Project) + use<> {
        let (s, id) = (self.s, self.shots[i]);
        move |p| ed::remove_clips(p, s, &[id], true, true).unwrap()
    }
    fn trim(&self, i: usize, head: bool, d: i64) -> impl Fn(&mut Project) + use<> {
        let (s, id) = (self.s, self.shots[i]);
        move |p| drop(ed::trim(p, s, id, head, f(d), true, true).unwrap())
    }
    fn spec(&self, long: i64) -> ed::SourceSpec {
        ed::SourceSpec { media: self.m, src_in: Some(f(5000)), src_out: Some(f(5000 + long)), ..Default::default() }
    }
    fn append(&self, long: i64) -> impl Fn(&mut Project) + use<> {
        let (s, spec) = (self.s, self.spec(long));
        move |p| {
            let (end, v) = (p.seq(s).unwrap().video[0].end(), p.seq(s).unwrap().video[0].id);
            let a = p.seq(s).unwrap().audio[0].id;
            let id = ed::place(p, s, &spec, ed::PlaceMode::Overwrite, end, Some(v), Some(a), None).unwrap().video[0];
            p.clip_mut(s, id).unwrap().name = "new".into()
        }
    }
    /// Over a shot, so far behind its head (8: the new one at the end).
    fn title(&self, track: usize, over: usize, far: i64) -> impl Fn(&mut Project) + use<> {
        let (s, over) = (self.s, self.shots.get(over).copied());
        move |p| {
            let spec = ed::SourceSpec { kind: ClipKind::Generator, generator: "solid".into(), src_in: Some(Time::ZERO), src_out: Some(f(7)), ..Default::default() };
            let q = p.seq(s).unwrap();
            let (track, at) = (q.video[track].id, over.map_or_else(|| q.video[0].clips.last().unwrap().start, |id| q.clip(id).unwrap().start));
            let id = ed::place(p, s, &spec, ed::PlaceMode::Overwrite, at + f(far), Some(track), None, None).unwrap().video[0];
            p.clip_mut(s, id).unwrap().name = "new title".into()
        }
    }
    fn mark(&self, over: usize, far: i64) -> impl Fn(&mut Project) + use<> {
        let (s, id) = (self.s, self.shots[over]);
        move |p| {
            let at = p.seq(s).unwrap().clip(id).unwrap().start;
            ed::add_marker(p, s, Marker { t: at + f(far), name: "new mark".into(), ..Default::default() }).unwrap();
        }
    }
    /// A clip by hand over another shot.
    fn onto(&self, id: Id, over: usize, far: i64) -> impl Fn(&mut Project) + use<> {
        let (s, shot) = (self.s, self.shots[over]);
        move |p| {
            let q = p.seq(s).unwrap();
            let d = q.clip(shot).unwrap().start + f(far) - q.clip(id).unwrap().start;
            ed::move_clips(p, s, &[id], d, 1, ed::PlaceMode::Overwrite, false, true).unwrap();
        }
    }
    /// A clip by hand, with what is linked to it: so far, so many tracks up.
    fn shift(&self, id: Id, d: i64, up: i32) -> impl Fn(&mut Project) + use<> {
        let s = self.s;
        move |p| drop(ed::move_clips(p, s, &[id], f(d), up, ed::PlaceMode::Overwrite, false, true).unwrap())
    }
    /// A shot to the front of the film: the others make room.
    fn front(&self, i: usize) -> impl Fn(&mut Project) + use<> {
        let (s, id) = (self.s, self.shots[i]);
        move |p| {
            let at = p.seq(s).unwrap().clip(id).unwrap().start;
            ed::move_clips(p, s, &[id], Time::ZERO - at, 0, ed::PlaceMode::Insert, false, true).unwrap();
        }
    }
}
/// Where everything is.
fn places(p: &Project, s: Id) -> Vec<String> {
    let q = p.seq(s).unwrap();
    let mut out: Vec<String> = vec![];
    for (k, l) in [("V", &q.video), ("A", &q.audio)] {
        l.iter().for_each(|t| out.extend(t.clips.iter().map(|c| format!("{k} {} {} +{} of {}", c.name, fr(c.start), fr(c.dur), fr(c.src_in)))))
    }
    out.extend(q.markers.iter().map(|m| format!("{} {}", m.name, fr(m.t))));
    out.sort();
    out
}
/// Nothing is black, and the sound of every shot is in time with it.
fn whole(p: &Project, s: Id) -> Vec<String> {
    let q = p.seq(s).unwrap();
    let mut out = validate::validate(p);
    out.extend(q.video[0].clips.windows(2).filter(|w| w[0].end() != w[1].start).map(|w| format!("{} frames of black before {}", fr(w[1].start - w[0].end()), w[1].name)));
    for v in q.video.iter().flat_map(|t| &t.clips) {
        let late = |x: &&ClipRef| x.link == v.link && v.link != 0 && x.start - x.src_in != v.start - v.src_in;
        out.extend(q.audio.iter().flat_map(|t| &t.clips).filter(late).map(|x| format!("the sound of {} at {}, its picture at {}", x.name, fr(x.start), fr(v.start))))
    }
    out
}
/// Two files come together as one edit after the other, whichever is called ours, and nothing is asked.
#[track_caller]
fn both(k: &Film, a: Edit, b: Edit) {
    let (pa, pb, ab) = (k.with(&[a]), k.with(&[b]), k.with(&[a, b]));
    assert_eq!(places(&ab, k.s), places(&k.with(&[b, a]), k.s), "the order counts");
    for (x, y) in [(&pa, &pb), (&pb, &pa)] {
        let j = ways::join(&k.p, x, y, &|_| None).unwrap();
        assert_eq!(j.open, vec![]);
        assert_eq!(places(&j.p, k.s), places(&ab, k.s));
        assert_eq!(whole(&j.p, k.s), Vec::<String>::new());
    }
    // and each is taken back from under the other
    for (x, y) in [(&pa, &pb), (&pb, &pa)] {
        let q = merge3::merge(x, &ab, &k.p).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(places(&q, k.s), places(y, k.s), "taken back")
    }
}
/// **One puts a shot at the end of the film, the other makes it shorter or longer anywhere before that**, also at its very end: it is at the end.
#[test]
fn a_shot_at_the_end_is_at_the_end() {
    let k = film();
    both(&k, &k.append(44), &k.trim(1, false, -9));
    both(&k, &k.append(44), &k.trim(7, false, -9));
    both(&k, &k.append(44), &k.out(7));
    both(&k, &k.append(44), &k.out(0));
    let two = |p: &mut Project| { k.out(1)(p); k.out(3)(p) };
    both(&k, &k.append(44), &two);
    let last = |p: &mut Project| { k.out(6)(p); k.out(7)(p) };
    both(&k, &k.append(44), &last);
    let trims = |p: &mut Project| { k.trim(1, false, -9)(p); k.trim(3, true, 7)(p) };
    both(&k, &k.append(44), &trims);
    // a title over the new one goes with it
    let titled = |p: &mut Project| { k.append(44)(p); k.title(2, 8, 10)(p) };
    both(&k, &titled, &k.out(7));
    // each puts one there: one behind the other, as both see it
    let (a, b) = (k.with(&[&k.append(44)]), k.with(&[&k.append(31)]));
    let j = ways::join(&k.p, &a, &b, &|_| None).unwrap();
    let w = ways::join(&k.p, &b, &a, &|_| None).unwrap();
    assert_eq!((j.open.len(), whole(&j.p, k.s), j.p.seq(k.s).unwrap().video[0].clips.len()), (0, vec![], 10));
    assert_eq!(places(&j.p, k.s), places(&w.p, k.s));
}
/// **Undo in a film with others takes back one's own step alone**: mine was at the end of the film and theirs is behind it; mine goes, and theirs stays where they put it. The last shot that
/// comes back does not push away what they have put in its place: that undo is refused. (Beside an agent on the same Mac what joined on to the film joins on to it still.) Where time was closed with the last shot it is
/// opened again, and what they have put there is behind it  it is known now).
#[test]
fn what_others_have_put_at_the_end_is_theirs() {
    let k = film();
    let last = |p: &Project| { let q = p.seq(k.s).unwrap(); [&q.video[0], &q.audio[0]].map(|t| t.clips.last().map(|c| (t.clips.len(), fr(c.start), fr(c.dur))).unwrap()) };
    let (mine, now) = (k.with(&[&k.append(44)]), k.with(&[&k.append(44), &k.append(31)]));
    let q = merge3::merge_beside(&mine, &now, &k.p).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!((last(&now), last(&q)), ([(10, 444, 31); 2], [(9, 444, 31); 2]));
    let q = merge3::merge(&mine, &now, &k.p).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(last(&q), [(9, 400, 31); 2]);
    let lift = |p: &mut Project| ed::remove_clips(p, k.s, &[k.shots[7]], false, true).unwrap();
    for (out, lifted) in [(&lift as Edit, true), (&k.out(7), false)] {
        let (mut mine, mut now, mut was) = (k.with(&[out]), k.with(&[out, &k.append(31)]), k.p.clone());
        for known in [true, false] {
            if !known {
                [&mut mine, &mut now, &mut was].into_iter().for_each(went::forget)
            }
            match merge3::merge_beside(&mine, &now, &was) {
                Err(e) if lifted || !known => assert!(e.iter().all(|c| c.text.contains("would lie over")), "{e:?}"),
                r => assert_eq!((lifted || !known, last(&r.unwrap_or_else(|e| panic!("{e:?}")))), (false, [(9, 400, 31); 2])),
            }
            let q = merge3::merge(&mine, &now, &was).unwrap_or_else(|e| panic!("{e:?}"));
            assert_eq!(last(&q), [(9, 400, 31); 2]);
        }
    }
}
/// **In a film with others, what went so far alone was moved by a hand.** Others have taken two shots out of V1, put one in and moved the last one, by just as much: it looks as if time had been closed. My
/// move of a shot is taken back, and it is where it was. And my move over another shot, which looks as if that one had been taken out and time closed, is taken back: what others have put on V2 stays.
#[test]
fn what_went_alone_was_moved_by_a_hand() {
    let solid = |id: Id, at: i64| Arc::new(Clip { id, kind: ClipKind::Generator, generator: "solid".into(), name: format!("c{id}"), start: f(at), dur: f(25), ..Default::default() });
    let film = |v1: &[(Id, i64)], v2: &[(Id, i64)]| {
        let track = |id: Id, l: &[(Id, i64)]| Arc::new(Track { id, clips: l.iter().map(|(id, at)| solid(*id, *at)).collect(), ..Default::default() });
        let mut p = Project { next_id: 1000, ..Default::default() };
        p.sequences.insert(100, Arc::new(Sequence { id: 100, name: "Cut".into(), rate: R, width: 64, height: 36, video: vec![track(1, v1), track(2, v2)], ..Default::default() }));
        p.active_sequence = 100;
        assert_eq!(validate::validate(&p), Vec::<String>::new());
        p
    };
    let before = film(&[(10, 25), (11, 125), (13, 175), (12, 200), (14, 300), (15, 425)], &[]);
    let after = film(&[(10, 25), (11, 125), (12, 150), (13, 175), (14, 300), (15, 425)], &[]);
    let now = film(&[(10, 25), (12, 150), (30, 375), (15, 400)], &[]);
    let q = merge3::merge_beside(&after, &now, &before).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(places(&q, 100), places(&film(&[(10, 25), (12, 200), (30, 375), (15, 400)], &[]), 100));
    let (before, after) = (film(&[(10, 0), (11, 25)], &[]), film(&[(11, 0)], &[]));
    let q = merge3::merge_beside(&after, &film(&[(11, 0)], &[(30, 0)]), &before).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(places(&q, 100), places(&film(&[(10, 0), (11, 25)], &[(30, 0)]), 100));
    // a shot that others took out, with all that is behind it, is such time still: what I moved away comes back over the shot that it lay over
    let k = self::film();
    let moved = k.shift(k.titles[5], -78, 0);
    // (before both places, and between the two, where no other title lies in the way)
    let room = |p: &mut Project| ed::remove_clips(p, k.s, &[k.titles[4]], false, true).unwrap();
    for i in [2, 4] {
        let (before, after, now) = (k.with(&[&room]), k.with(&[&room, &moved]), k.with(&[&room, &moved, &k.out(i)]));
        let q = merge3::merge_beside(&after, &now, &before).unwrap_or_else(|e| panic!("{i}: {e:?}"));
        assert_eq!(places(&q, k.s), places(&k.with(&[&room, &k.out(i)]), k.s), "{i}");
    }
}
/// **A track that did not go along so far does not begin to.** Others have moved a shot of V1 by hand and put three new ones before it, which looks as if time had been opened there and closed behind
/// it; on V3 nothing went anywhere. Mine, the last one of V3, was moved from 450 to 425: that is taken back, and it is at 450. (It went to 400: along with what was closed, and not with what was opened.)
#[test]
fn a_track_that_stayed_stays() {
    let solid = |id: Id, at: i64| Arc::new(Clip { id, kind: ClipKind::Generator, generator: "solid".into(), name: format!("c{id}"), start: f(at), dur: f(25), ..Default::default() });
    let film = |v1: &[(Id, i64)], v3: &[(Id, i64)]| {
        let track = |id: Id, l: &[(Id, i64)]| Arc::new(Track { id, clips: l.iter().map(|(id, at)| solid(*id, *at)).collect(), ..Default::default() });
        let mut p = Project { next_id: 1000, ..Default::default() };
        let q = Sequence { id: 100, name: "Cut".into(), rate: R, width: 64, height: 36, video: vec![track(1, v1), track(2, &[]), track(3, v3)], ..Default::default() };
        p.sequences.insert(100, Arc::new(q));
        p.active_sequence = 100;
        assert_eq!(validate::validate(&p), Vec::<String>::new());
        p
    };
    let was = [(10, 25), (11, 125), (12, 150), (13, 375), (14, 450), (15, 550)];
    let (before, after) = (film(&was, &[(20, 300), (21, 450)]), film(&was, &[(20, 300), (21, 425)]));
    let now = film(&[(10, 25), (11, 125), (12, 150), (30, 225), (31, 325), (32, 375), (13, 425), (14, 450), (15, 550)], &[(20, 300), (33, 375), (21, 425)]);
    let want = film(&[(10, 25), (11, 125), (12, 150), (30, 225), (31, 325), (32, 375), (13, 425), (14, 450), (15, 550)], &[(20, 300), (33, 375), (21, 450)]);
    for merge in [merge3::merge_beside, merge3::merge] {
        let q = merge(&after, &now, &before).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(places(&q, 100), places(&want, 100));
    }
}
/// What lies far behind the film was put there: it stays where it is when the film ends earlier.
#[test]
fn what_is_parked_far_away_stays() {
    let k = film();
    let parked = |p: &mut Project| k.shift(k.shots[4], 5000, 0)(p);
    let lifted = |p: &mut Project| ed::remove_clips(p, k.s, &[k.shots[7]], false, true).unwrap();
    let j = ways::join(&k.p, &k.with(&[&parked]), &k.with(&[&lifted]), &|_| None).unwrap();
    assert_eq!((j.open.len(), fr(j.p.seq(k.s).unwrap().clip(k.shots[4]).unwrap().start)), (0, 5200));
}
/// **What one puts over a shot lies over that shot** where the other has taken something out at one place, at two, or over a cut: on a track where other things say so, and on one where nothing lies.
#[test]
fn what_is_put_over_a_shot_lies_over_it() {
    let k = film();
    let over_a_cut = |p: &mut Project| { k.trim(1, false, -14)(p); k.trim(2, true, 11)(p) };
    let trims = |p: &mut Project| { k.trim(1, false, -9)(p); k.trim(3, true, 7)(p) };
    for b in [&k.trim(1, false, -9) as Edit, &k.trim(0, false, 12), &over_a_cut, &trims] {
        for a in [&k.title(1, 6, 35) as Edit, &k.title(2, 6, 35), &k.mark(6, 35), &k.title(2, 7, 15)] {
            both(&k, a, b)
        }
    }
}
/// The same where something lies below the whole film: the film is the track with the shots.
#[test]
fn a_film_over_a_background() {
    let mut k = film();
    let back = Arc::new(Clip { id: k.p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), name: "back".into(), dur: f(900), ..Default::default() });
    let t = Arc::new(Track { id: k.p.new_id(), kind: TrackKind::Video, clips: vec![back], ..Default::default() });
    k.p.seq_mut(k.s).unwrap().video.insert(0, t);
    let trims = |p: &mut Project| { k.trim(1, false, -9)(p); k.trim(3, true, 7)(p) };
    for b in [&k.trim(1, false, -9) as Edit, &trims] {
        both(&k, &k.title(3, 6, 35), b);
        both(&k, &k.title(2, 6, 35), b)
    }
}
/// **A title that one has moved, and the other has rippled before it: both hold.** It was asked. Also where it went over another shot, behind or before that place.
#[test]
fn what_a_hand_has_moved_goes_along() {
    let k = film();
    for d in [6, -4] {
        both(&k, &k.shift(k.titles[5], d, 0), &k.trim(1, false, -9));
        both(&k, &k.shift(k.titles[5], d, 1), &k.trim(2, true, 7));
        both(&k, &k.shift(k.titles[7], d, 0), &k.trim(1, false, 11));
    }
    both(&k, &k.onto(k.titles[0], 6, 35), &k.trim(3, false, -9));
    both(&k, &k.onto(k.titles[7], 0, 35), &k.trim(3, false, -9));
    // two hands on one
    let (a, b) = (k.with(&[&k.shift(k.titles[5], 6, 0)]), k.with(&[&k.shift(k.titles[5], -4, 0)]));
    let j = ways::join(&k.p, &a, &b, &|_| None).unwrap();
    assert_eq!(j.open.iter().map(|c| (c.object.clone(), c.field.as_str(), c.text.as_str())).collect::<Vec<_>>(), [(format!("clip:{}", k.titles[5]), "start", "was moved to another place meanwhile")]);
    for (side, at) in [(Side::Ours, 266), (Side::Theirs, 256)] {
        let j = ways::join(&k.p, &a, &b, &|_| Some(side)).unwrap();
        assert_eq!(fr(j.p.seq(k.s).unwrap().clip(k.titles[5]).unwrap().start), at);
    }
}
/// **One takes a shot elsewhere, the other trims it, or puts something over it**: it is as long as it is now where it is now, and what lies over it is over it.
#[test]
fn a_shot_that_one_takes_elsewhere() {
    let k = film();
    for i in [3, 5, 7] {
        for b in [&k.trim(i, false, -9) as Edit, &k.trim(i, true, 7), &k.trim(i, false, 12)] {
            let (a, b, ab) = (k.with(&[&k.front(i)]), k.with(&[b]), k.with(&[&k.front(i), b]));
            for (x, y) in [(&a, &b), (&b, &a)] {
                let j = ways::join(&k.p, x, y, &|_| None).unwrap();
                let film = |p: &Project| places(p, k.s).into_iter().filter(|x| !x.starts_with('t') && !x.starts_with('m') && !x.contains(" t")).collect::<Vec<_>>();
                assert_eq!((j.open, whole(&j.p, k.s), film(&j.p)), (vec![], vec![], film(&ab)), "shot {i}");
            }
        }
    }
    let over = |p: &Project, name: &str| {
        let q = p.seq(k.s).unwrap();
        let t = q.markers.iter().find(|m| m.name == name).map(|m| m.t).or_else(|| q.video.iter().flat_map(|t| &t.clips).find(|c| c.name == name).map(|c| c.start)).unwrap();
        q.video[0].at(t).map(|(_, c)| (c.name.clone(), fr(t - c.start)))
    };
    for (put, name) in [(&k.title(2, 5, 35) as Edit, "new title"), (&k.mark(5, 35), "new mark")] {
        let (a, b) = (k.with(&[&k.front(5)]), k.with(&[put]));
        for (x, y) in [(&a, &b), (&b, &a)] {
            let j = ways::join(&k.p, x, y, &|_| None).unwrap();
            assert_eq!((j.open, over(&j.p, name)), (vec![], Some(("c5".into(), 35))), "{name}");
        }
    }
}
/// **What a person made is taken back where an agent has trimmed something before it**: it was refused ("was changed meanwhile, and would have to be deleted"). Where somebody has moved it by hand, it still is.
#[test]
fn what_was_made_is_taken_back() {
    let k = film();
    for make in [&k.append(44) as Edit, &k.title(2, 6, 35), &k.mark(6, 35)] {
        for then in [&k.trim(1, false, -9) as Edit, &k.out(2)] {
            let (made, now) = (k.with(&[make]), k.with(&[make, then]));
            let q = merge3::merge(&made, &now, &k.p).unwrap_or_else(|e| panic!("{e:?}"));
            assert_eq!(places(&q, k.s), places(&k.with(&[then]), k.s));
        }
    }
    // a clip that the agent took out, which the person's trim had only moved
    let (trimmed, now) = (k.with(&[&k.trim(1, false, -9)]), k.with(&[&k.trim(1, false, -9), &k.out(5)]));
    assert_eq!(places(&merge3::merge(&trimmed, &now, &k.p).unwrap(), k.s), places(&k.with(&[&k.out(5)]), k.s));
    let made = k.with(&[&k.title(2, 6, 35)]);
    let id = made.seq(k.s).unwrap().video[2].clips[0].id;
    let mut now = made.clone();
    k.shift(id, 8, 0)(&mut now);
    let e = merge3::merge(&made, &now, &k.p).unwrap_err();
    assert!(e.iter().any(|c| c.object == format!("clip:{id}") && c.text.contains("changed meanwhile")), "{e:?}");
}
/// The sound of a shot lies beside its picture: where it comes back, and where one has let it begin earlier while the other slipped the shot, ran it backwards or took it elsewhere.
#[test]
fn sound_stays_with_its_picture() {
    let k = film();
    let gone = |p: &mut Project| ed::remove_clips(p, k.s, &[k.sounds[7]], false, false).unwrap();
    for then in [&k.out(1) as Edit, &k.trim(1, false, -9), &k.trim(7, true, 7), &k.trim(7, false, -9)] {
        let q = merge3::merge(&k.with(&[&gone]), &k.with(&[&gone, then]), &k.p).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(places(&q, k.s), places(&k.with(&[then]), k.s));
    }
    // (the cut of the sound alone, six frames before that of the picture)
    let early = |p: &mut Project| drop(ed::roll(p, k.s, k.sounds[2], k.sounds[3], f(-6), false).unwrap());
    let slip = |p: &mut Project| drop(ed::slip(p, k.s, k.shots[3], f(8), true).unwrap());
    for b in [&slip as Edit, &k.front(3), &k.trim(1, false, -9)] {
        let (x, y) = (k.with(&[&early]), k.with(&[b]));
        for (x, y) in [(&x, &y), (&y, &x)] {
            let j = ways::join(&k.p, x, y, &|_| None).unwrap();
            assert_eq!((j.open, whole(&j.p, k.s)), (vec![], vec![]));
        }
    }
    // it was unlinked, and the picture alone went elsewhere, or shows another part; linked again by an undo, it is beside it
    let apart = |p: &mut Project| ed::unlink(p, k.s, &[k.shots[3]]).unwrap();
    let away = |p: &mut Project| k.shift(k.shots[3], 600, 0)(p);
    for then in [&slip as Edit, &away] {
        let q = merge3::merge(&k.with(&[&apart]), &k.with(&[&apart, then]), &k.p).unwrap_or_else(|e| panic!("{e:?}"));
        let late: Vec<String> = whole(&q, k.s).into_iter().filter(|x| x.contains("sound")).collect();
        assert_eq!(late, Vec::<String>::new());
    }
    // both have moved that cut: it is asked, and whoever's it is, it is in time
    let late = |p: &mut Project| drop(ed::roll(p, k.s, k.sounds[2], k.sounds[3], f(8), false).unwrap());
    let (x, y) = (k.with(&[&early]), k.with(&[&late]));
    assert!(!ways::join(&k.p, &x, &y, &|_| None).unwrap().open.is_empty());
    for side in [Side::Ours, Side::Theirs] {
        let j = ways::join(&k.p, &x, &y, &|_| Some(side)).unwrap();
        assert_eq!((j.open, whole(&j.p, k.s)), (vec![], vec![]), "{side:?}");
    }
}
/// One has cut a shot in two, the other has slipped it: both hold, and both parts show as much later a part.
#[test]
fn a_shot_that_one_cuts_and_the_other_slips() {
    let k = film();
    let cut = |p: &mut Project| drop(ed::split_clip(p, k.s, k.shots[3], f(170), true).unwrap());
    let slip = |p: &mut Project| drop(ed::slip(p, k.s, k.shots[3], f(8), true).unwrap());
    let (x, y) = (k.with(&[&cut]), k.with(&[&slip]));
    for (x, y) in [(&x, &y), (&y, &x)] {
        let j = ways::join(&k.p, x, y, &|_| None).unwrap();
        let v: Vec<(i64, i64, i64)> = j.p.seq(k.s).unwrap().video[0].clips.iter().filter(|c| c.name == "c3").map(|c| (fr(c.start), fr(c.dur), fr(c.src_in))).collect();
        assert_eq!((j.open, whole(&j.p, k.s), v), (vec![], vec![], vec![(150, 20, 1008), (170, 30, 1028)]));
    }
}
/// One has cut a shot in two, the other has changed its end: both hold. It was asked.
#[test]
fn a_shot_that_one_cuts_and_the_other_trims() {
    let k = film();
    let cut = |p: &mut Project| drop(ed::split_clip(p, k.s, k.shots[3], k.p.seq(k.s).unwrap().clip(k.shots[3]).unwrap().start + f(20), true).unwrap());
    for d in [-9, 12] {
        for (head, d) in [(false, d), (true, 7)] {
            // (its last part, its first one)
            let trim = |p: &mut Project| {
                let l: Vec<Id> = p.seq(k.s).unwrap().video[0].clips.iter().filter(|c| c.name == "c3").map(|c| c.id).collect();
                ed::trim(p, k.s, if head { l[0] } else { l[l.len() - 1] }, head, f(d), true, true).unwrap();
            };
            let (pa, pb, ab) = (k.with(&[&cut]), k.with(&[&trim]), k.with(&[&cut, &trim]));
            for (x, y) in [(&pa, &pb), (&pb, &pa)] {
                let j = ways::join(&k.p, x, y, &|_| None).unwrap();
                assert_eq!((j.open, whole(&j.p, k.s), places(&j.p, k.s)), (vec![], vec![], places(&ab, k.s)), "{d}");
            }
        }
    }
}
/// Questions are asked in words: lengths in seconds and frames, what was put behind the film by its place.
#[test]
fn a_picture_that_stands_is_no_rest() {
    // (it stands for as long as what is behind it: which of the two is the rest of the shot was chance)
    let k = film();
    let stands = |p: &mut Project| drop(ed::insert_freeze(p, k.s, k.shots[3], f(175), f(25)).unwrap());
    let shorter = |p: &mut Project| drop(ed::trim(p, k.s, k.shots[3], false, f(-7), false, true).unwrap());
    let (a, b) = (k.with(&[&stands]), k.with(&[&shorter]));
    for _ in 0..12 {
        for (x, y) in [(&a, &b), (&b, &a)] {
            let j = ways::join(&k.p, x, y, &|_| None).unwrap();
            let l: Vec<(bool, i64, i64)> = j.p.seq(k.s).unwrap().video[0].clips.iter().filter(|c| c.name == "c3").map(|c| (c.freeze, fr(c.start), fr(c.dur))).collect();
            assert_eq!((j.open.len(), l), (0, vec![(false, 150, 25), (true, 175, 25), (false, 200, 18)]));
        }
    }
}
#[test]
fn questions_have_units() {
    let k = film();
    let (x, y) = (k.with(&[&k.trim(3, false, -9)]), k.with(&[&k.trim(3, false, -4)]));
    let j = ways::join(&k.p, &x, &y, &|_| None).unwrap();
    let text = |o: Id| j.open.iter().find(|c| c.object == format!("clip:{o}") && c.field == "dur").map(|c| c.text.clone()).unwrap();
    assert_eq!(text(k.shots[3]), "is 1.64 s (41 frames) now; it was 2 s (50 frames) and would become 1.84 s (46 frames)");
    assert!(j.open.iter().all(|c| !c.text.chars().collect::<Vec<_>>().windows(8).any(|w| w.iter().all(char::is_ascii_digit))), "{:?}", j.open);
    let (x, mut y) = (k.with(&[&k.title(2, 7, 250)]), k.with(&[&k.trim(3, false, -9)]));
    // (where it is written down that time was closed on that track too, nothing is asked)
    assert_eq!(ways::join(&k.p, &x, &y, &|_| None).unwrap().open, vec![]);
    went::forget(&mut y);
    let j = ways::join(&k.p, &x, &y, &|_| None).unwrap();
    assert_eq!(j.open.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["was put on V3 at 0:00:24.000, where nothing else lies; the other one made the film 9 frames shorter before that place. Whether it goes along or keeps its time cannot be told"]);
}
