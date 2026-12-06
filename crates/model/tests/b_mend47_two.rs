//! Two people on one gapless film, and what both did comes together (`ways::join`): what was put on a track that the other one took away stays; the sound of a shot
//! that both put another recording into lies beside it; a part of a shot is known by what it shows; a shot that came back under another number is the same shot.
use pn_base::*;
use pn_model::merge3::Side;
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time {
    FrameRate::new(25, 1).from_frame(n)
}
fn fr(t: Time) -> i64 {
    FrameRate::new(25, 1).to_frame_round(t)
}
struct Film {
    p: Project,
    s: Id,
    new: Id,
    /// The shots of the storyline, and their sounds (0 where they have none).
    shots: Vec<Id>,
    sounds: Vec<Id>,
}
fn medium(p: &mut Project, name: &str) -> Id {
    let rate = FrameRate::new(25, 1);
    let v = VideoStream { codec: "h264".into(), rate, duration: f(9000), width: 64, height: 36, frames: 9000, par: 1.0, ..Default::default() };
    let a = AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: f(9000), ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info: MediaInfo { duration: f(9000), video: vec![v], audio: vec![a], ..Default::default() }, offline: true, ..Default::default() })
}
/// Shots of these lengths, each of another part of one recording, with their sounds or not; V2, V3, A2 and a track of captions, empty.
fn film(lens: &[i64], sound: bool) -> Film {
    let mut p = Project::default();
    let (one, new) = (medium(&mut p, "film.mov"), medium(&mut p, "new.mov"));
    let (mut v, mut a, mut at) = (vec![], vec![], 0);
    for (i, n) in lens.iter().enumerate() {
        let link = if sound { p.new_id() } else { 0 };
        let x = Clip { id: p.new_id(), link, media: one, name: format!("c{i}"), start: f(at), dur: f(*n), src_in: f(30 + i as i64 * 150), ..Default::default() };
        if sound {
            a.push(Arc::new(Clip { id: p.new_id(), ..x.clone() }))
        }
        v.push(Arc::new(x));
        at += n
    }
    let (shots, sounds) = (v.iter().map(|c| c.id).collect(), if sound { a.iter().map(|c| c.id).collect() } else { vec![0; lens.len()] });
    let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
    let video = vec![track(TrackKind::Video, v), track(TrackKind::Video, vec![]), track(TrackKind::Video, vec![])];
    let audio = vec![track(TrackKind::Audio, a), track(TrackKind::Audio, vec![])];
    let subs = vec![track(TrackKind::Subtitle, vec![])];
    let s = p.add_sequence(Sequence { name: "EP".into(), rate: FrameRate::new(25, 1), width: 64, height: 36, gapless: true, video, audio, subs, ..Default::default() });
    p.active_sequence = s;
    Film { p, s, new, shots, sounds }
}
impl Film {
    fn seq<'a>(&self, p: &'a Project) -> &'a Sequence {
        p.seq(self.s).unwrap()
    }
    /// A clip over the film on a track (index into the video tracks), connected to a shot.
    fn over(&self, p: &mut Project, track: usize, to: Id, at: i64, dur: i64, name: &str) -> Id {
        let id = p.new_id();
        let s = p.seq_mut(self.s).unwrap();
        let a = s.clip(to).unwrap().clone();
        let mut x = Clip { id, kind: ClipKind::Title, name: name.into(), start: a.start - a.key_origin + f(at), dur: f(dur), ..Default::default() };
        x.gen_params.set_text("text", name);
        x.connected = Connection { to, at: f(at) };
        let t = Arc::make_mut(&mut s.video[track]);
        t.clips.push(Arc::new(x));
        t.clips.sort_by_key(|c| c.start);
        id
    }
    /// Every clip of the storyline begins where the one before it ends; its sound and what is connected to it go with it.
    fn close(&self, p: &mut Project) {
        let s = p.seq_mut(self.s).unwrap();
        let mut moved = std::collections::HashMap::new();
        let mut at = Time::ZERO;
        for c in &mut Arc::make_mut(&mut s.video[0]).clips {
            moved.insert(c.id, at - c.start);
            if c.link != 0 {
                moved.insert(c.link, at - c.start);
            }
            Arc::make_mut(c).start = at;
            at += c.dur
        }
        for t in s.video.iter_mut().skip(1).chain(s.audio.iter_mut()) {
            for c in &mut Arc::make_mut(t).clips {
                let by = if c.link != 0 { moved.get(&c.link) } else { moved.get(&c.connected.to) };
                if let Some(d) = by.copied() {
                    Arc::make_mut(c).start += d
                }
            }
        }
    }
    fn valid(&self, p: &Project, who: &str) {
        assert_eq!(validate::validate(p), Vec::<String>::new(), "{who}");
    }
}
/// The storyline: id, start, length; and that it has no gap.
fn line(s: &Sequence) -> Vec<(Id, i64, i64)> {
    let mut at = Time::ZERO;
    for c in &s.video[0].clips {
        assert_eq!(c.start, at, "a gap before clip {}", c.id);
        at = c.end()
    }
    s.video[0].clips.iter().map(|c| (c.id, fr(c.start), fr(c.dur))).collect()
}
fn join(base: &Project, a: &Project, b: &Project, side: Side) -> ways::Joined {
    let j = ways::join(base, a, b, &|_| Some(side)).unwrap();
    assert!(j.open.is_empty());
    assert_eq!(validate::validate(&j.p), Vec::<String>::new(), "{side:?}");
    j
}

/// Ann lifts a shot out of the storyline onto V2; Bo takes V2 away with what lay on it. The shot was never on Bo's V2: it stays, on a track with room, and it is said.
#[test]
fn a_shot_that_one_lifted_stays_where_the_other_took_its_track_away() {
    let k = film(&[50, 40, 60, 50], false);
    let mut base = k.p.clone();
    let over = k.over(&mut base, 1, k.shots[2], 10, 20, "over");
    k.valid(&base, "base");
    let mut ann = base.clone();
    let lifted = {
        let s = ann.seq_mut(k.s).unwrap();
        let v1 = Arc::make_mut(&mut s.video[0]);
        let i = v1.clips.iter().position(|c| c.id == k.shots[1]).unwrap();
        v1.clips.remove(i)
    };
    k.close(&mut ann);
    {
        let s = ann.seq_mut(k.s).unwrap();
        let mut x = (*lifted).clone();
        (x.start, x.connected) = (Time::ZERO, Connection { to: k.shots[0], at: Time::ZERO });
        let v2 = Arc::make_mut(&mut s.video[1]);
        v2.clips.insert(0, Arc::new(x));
    }
    k.valid(&ann, "ann");
    let mut bo = base.clone();
    bo.seq_mut(k.s).unwrap().video.remove(1);
    k.valid(&bo, "bo");
    for (who, a, b) in [("Ann, Bo", &ann, &bo), ("Bo, Ann", &bo, &ann)] {
        for side in [Side::Ours, Side::Theirs] {
            let j = join(&base, a, b, side);
            let s = k.seq(&j.p);
            assert_eq!(line(s).iter().map(|x| x.0).collect::<Vec<_>>(), vec![k.shots[0], k.shots[2], k.shots[3]], "{who}, {side:?}");
            let on = s.video.iter().position(|t| t.clips.iter().any(|c| c.id == k.shots[1]));
            assert!(on.is_some_and(|i| i > 0), "{who}, {side:?}: the lifted shot is gone, and nobody took it out: {:?}", j.settled);
            let x = s.clip(k.shots[1]).unwrap();
            assert_eq!((fr(x.start), fr(x.dur)), (0, 40), "{who}, {side:?}");
            // (whose V2 holds: what lay on it went with it or stayed with it)
            let kept = s.clip(over).is_some();
            assert!(kept || s.video.iter().all(|t| t.id != base.seq(k.s).unwrap().video[1].id), "{who}, {side:?}");
            if !kept {
                assert!(j.mended.iter().any(|m| m.starts_with(&format!("clip:{}", k.shots[1])) && m.contains("taken away")), "{who}, {side:?}: {:?}", j.mended)
            }
        }
    }
}

/// Ann and Bo each put another part of a new recording into the same shot; Bo's runs at half speed. Whichever holds, its sound runs as it does and lies beside it.
#[test]
fn the_sound_of_a_shot_that_both_gave_another_recording_lies_beside_it() {
    let k = film(&[50, 44, 60], true);
    let base = k.p.clone();
    k.valid(&base, "base");
    let put = |src: i64, speed: f64| {
        let mut p = base.clone();
        let s = p.seq_mut(k.s).unwrap();
        for t in s.video.iter_mut().take(1).chain(s.audio.iter_mut().take(1)) {
            for c in Arc::make_mut(t).clips.iter_mut().filter(|c| c.id == k.shots[1] || c.id == k.sounds[1]) {
                let c = Arc::make_mut(c);
                (c.media, c.src_in, c.speed, c.name) = (k.new, f(src), speed, "new.mov".into())
            }
        }
        k.valid(&p, "a side");
        p
    };
    let (ann, bo) = (put(1525, 1.0), put(125, 0.5));
    for (who, a, b) in [("Ann, Bo", &ann, &bo), ("Bo, Ann", &bo, &ann)] {
        for side in [Side::Ours, Side::Theirs] {
            let j = join(&base, a, b, side);
            let s = k.seq(&j.p);
            line(s);
            let (x, y) = (s.clip(k.shots[1]).unwrap(), s.clip(k.sounds[1]).unwrap());
            assert_eq!((x.speed, x.src_in), (y.speed, y.src_in), "{who}, {side:?}");
            assert_eq!((fr(y.start), fr(y.dur)), (fr(x.start), fr(x.dur)), "{who}, {side:?}: the sound lies beside its picture");
        }
    }
}

/// Bo takes out what lies from the middle of the first shot to the middle of the second one, of the same recording; Ann puts a title over the first one. What lay over
/// the rest of the second shot lies over the same picture of it: that rest is known by what it shows, not by the first shot, which is of the same recording too.
#[test]
fn the_rest_of_a_shot_is_known_by_what_it_shows() {
    let k = film(&[84, 80, 60], false);
    let mut base = k.p.clone();
    let over = k.over(&mut base, 1, k.shots[1], 63, 10, "over");
    k.valid(&base, "base");
    let mut ann = base.clone();
    let title = k.over(&mut ann, 2, k.shots[0], 5, 10, "title");
    k.valid(&ann, "ann");
    let mut bo = base.clone();
    let rest = bo.new_id();
    {
        let s = bo.seq_mut(k.s).unwrap();
        let v1 = Arc::make_mut(&mut s.video[0]);
        let (a, b) = (v1.clips[0].clone(), v1.clips[1].clone());
        v1.clips[0] = Arc::new(Clip { dur: f(21), ..(*a).clone() });
        v1.clips[1] = Arc::new(Clip { id: rest, start: f(21), dur: f(20), key_origin: f(60), src_in: b.src_in + f(60), ..(*b).clone() });
    }
    k.close(&mut bo);
    {
        let s = bo.seq_mut(k.s).unwrap();
        let o = Arc::make_mut(&mut Arc::make_mut(&mut s.video[1]).clips[0]);
        (o.start, o.connected) = (f(24), Connection { to: rest, at: f(63) });
    }
    k.valid(&bo, "bo");
    for (who, a, b) in [("Ann, Bo", &ann, &bo), ("Bo, Ann", &bo, &ann)] {
        for side in [Side::Ours, Side::Theirs] {
            let j = join(&base, a, b, side);
            let s = k.seq(&j.p);
            // (what the second one made has other numbers where the first one has those)
            let here = |id: Id, of: &Project| if std::ptr::eq(of, b) { j.numbers.get(&id).copied().unwrap_or(id) } else { id };
            let (rest, title) = (here(rest, &bo), here(title, &ann));
            assert_eq!(line(s).iter().map(|x| x.0).collect::<Vec<_>>(), vec![k.shots[0], rest, k.shots[2]], "{who}, {side:?}");
            assert_eq!(fr(s.clip(over).unwrap().start), 24, "{who}, {side:?}: over the same picture; told {:?}", j.mended);
            assert_eq!(fr(s.clip(title).unwrap().start), 5, "{who}, {side:?}");
        }
    }
}

/// Bo makes a compound of a shot and takes it apart again: the shot is there as it was, under another number. Ann shortens it meanwhile. It is one shot, shortened
/// once, under the number of the first one; what lay over the next shot lies over it still.
#[test]
fn a_shot_that_came_back_under_another_number_is_the_same_shot() {
    let k = film(&[50, 70, 60], false);
    let mut base = k.p.clone();
    let over = k.over(&mut base, 1, k.shots[2], 10, 20, "over");
    k.valid(&base, "base");
    let mut ann = base.clone();
    {
        let s = ann.seq_mut(k.s).unwrap();
        let c = Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[1]);
        c.dur = f(60)
    }
    k.close(&mut ann);
    k.valid(&ann, "ann");
    let mut bo = base.clone();
    let again = bo.new_id();
    {
        let s = bo.seq_mut(k.s).unwrap();
        let c = &mut Arc::make_mut(&mut s.video[0]).clips[1];
        *c = Arc::new(Clip { id: again, ..(**c).clone() })
    }
    k.valid(&bo, "bo");
    for (who, a, b, first) in [("Ann, Bo", &ann, &bo, k.shots[1]), ("Bo, Ann", &bo, &ann, again)] {
        for side in [Side::Ours, Side::Theirs] {
            let j = join(&base, a, b, side);
            let s = k.seq(&j.p);
            let got = line(s);
            let shot = if first == again { again } else { k.shots[1] };
            assert_eq!(got.iter().map(|x| (x.0, x.2)).collect::<Vec<_>>(), vec![(k.shots[0], 50), (shot, 60), (k.shots[2], 60)], "{who}, {side:?}: {:?}", j.settled);
            assert_eq!(fr(s.clip(over).unwrap().start), 120, "{who}, {side:?}");
        }
    }
}

/// Ann cuts the second shot in two. Bo takes out what lies from the middle of the first shot to the middle of the second one; a title over the part that he took
/// out stays at its time, over the third shot. It is asked; where Ann's cut holds, the second shot is whole again for Bo, and the title lies over it as before; where
/// his holds, over the third shot, as he has it.
#[test]
fn what_lay_over_a_shot_that_comes_back_lies_over_it_again() {
    let k = film(&[84, 70, 100], false);
    let mut base = k.p.clone();
    let title = k.over(&mut base, 1, k.shots[1], 29, 10, "title");
    k.valid(&base, "base");
    let mut ann = base.clone();
    let part = ann.new_id();
    {
        let v1 = Arc::make_mut(&mut ann.seq_mut(k.s).unwrap().video[0]);
        let b = v1.clips[1].clone();
        v1.clips[1] = Arc::new(Clip { dur: f(42), ..(*b).clone() });
        v1.clips.insert(2, Arc::new(Clip { id: part, start: b.start + f(42), dur: f(28), key_origin: f(42), src_in: b.src_in + f(42), ..(*b).clone() }));
    }
    k.valid(&ann, "ann");
    let mut bo = base.clone();
    let rest = bo.new_id();
    {
        let s = bo.seq_mut(k.s).unwrap();
        let v1 = Arc::make_mut(&mut s.video[0]);
        let (a, b) = (v1.clips[0].clone(), v1.clips[1].clone());
        v1.clips[0] = Arc::new(Clip { dur: f(23), ..(*a).clone() });
        v1.clips[1] = Arc::new(Clip { id: rest, start: f(23), dur: f(29), key_origin: f(41), src_in: b.src_in + f(41), ..(*b).clone() });
    }
    k.close(&mut bo);
    {
        let s = bo.seq_mut(k.s).unwrap();
        let c = s.clip(k.shots[2]).unwrap().clone();
        let t = Arc::make_mut(&mut Arc::make_mut(&mut s.video[1]).clips[0]);
        t.connected = Connection { to: c.id, at: t.start - c.start };
    }
    k.valid(&bo, "bo");
    for (who, a, b, ann_first) in [("Ann, Bo", &ann, &bo, true), ("Bo, Ann", &bo, &ann, false)] {
        for ann_holds in [true, false] {
            let side = if ann_holds == ann_first { Side::Ours } else { Side::Theirs };
            let j = join(&base, a, b, side);
            let s = k.seq(&j.p);
            line(s);
            let t = fr(s.clip(title).unwrap().start);
            let want = if ann_holds { fr(s.clip(k.shots[1]).unwrap().start) + 29 } else { fr(s.clip(k.shots[2]).unwrap().start) + 61 };
            assert_eq!(t, want, "{who}, Ann's cut holds: {ann_holds}: {:?}", j.settled);
        }
    }
}
