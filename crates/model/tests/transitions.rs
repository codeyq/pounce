//! Transitions and the media beside their cuts: what is asked for, what there is, and what is said about it.
use pn_base::*;
use pn_model::edit::*;
use pn_model::transition::Missing;
use pn_model::*;

/// Two touching clips with this many frames of media beside their cut: (after the first, before the second).
fn cut(after: i64, before: i64) -> (Project, Id, Id, Id) {
    let mut p = Project::default();
    let r = FrameRate::new(25, 1);
    let f = |n: i64| r.from_frame(n);
    let media = |p: &mut Project, len: i64| {
        let id = p.new_id();
        let v = VideoStream { rate: r, duration: f(len), frames: len, width: 64, height: 36, ..Default::default() };
        let info = MediaInfo { duration: f(len), video: vec![v], ..Default::default() };
        p.media.insert(id, std::sync::Arc::new(MediaItem { id, name: format!("m{id}"), info, ..Default::default() }));
        id
    };
    let (ma, mb) = (media(&mut p, 100 + after), media(&mut p, 300));
    let (a, b) = (p.new_id(), p.new_id());
    let clip = |id, media, start: i64, src: i64| Clip {
        id,
        name: format!("c{id}"),
        kind: ClipKind::Media,
        media,
        start: f(start),
        dur: f(100),
        src_in: f(src),
        ..Default::default()
    };
    let clips = vec![clip(a, ma, 0, 0).into(), clip(b, mb, 100, before).into()];
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    let s = p.add_sequence(Sequence { rate: r, width: 64, height: 36, video: vec![t.into()], ..Default::default() });
    p.active_sequence = s;
    (p, s, a, b)
}
fn of(n: i64, align: f32) -> Transition {
    Transition { dur: FrameRate::new(25, 1).from_frame(n), align, ..Default::default() }
}
fn frames(t: Time) -> i64 {
    FrameRate::new(25, 1).to_frame_round(t)
}
/// For every amount of media, length and place: no more than there is, never more than was asked, and every change is said.
#[test]
fn length_follows_the_media_and_is_reported() {
    let mut rng = 1u64;
    let mut next = |n: u64| {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (rng >> 33) % n
    };
    for _ in 0..400 {
        let (after, before, n) = (next(40) as i64, next(40) as i64, 1 + next(60) as i64);
        let align = [0.0f32, 0.5, 1.0, 0.25, 0.7][next(5) as usize];
        for how in [Short::Shorten, Short::Fit, Short::Skip, Short::Trim, Short::Show(Missing::Freeze), Short::Show(Missing::Bounce)] {
            let (mut p, s, a, b) = cut(after, before);
            let room = Room::at(&p, p.seq(s).unwrap(), b, true).unwrap();
            assert_eq!(room, Room { before: Some(before), after: Some(after) });
            let (t, notes) = put_transition(&mut p, s, b, true, of(n, align), how).unwrap();
            let what = format!("{after}|{before} {n} at {align} {how:?}: {t:?} {notes:?}");
            let short = room.lacks(n, frames_before(n, align as f64)) != (0, 0);
            let Some(t) = t else {
                assert!(short && !notes.is_empty() && matches!(how, Short::Skip | Short::Shorten | Short::Fit), "{what}");
                assert!(p.seq(s).unwrap().clip(b).unwrap().head.is_none());
                continue;
            };
            let m = frames(t.dur);
            assert!(m >= 1 && m <= n, "{what}");
            let now = Room::at(&p, p.seq(s).unwrap(), b, true).unwrap();
            let lacks = now.lacks(m, frames_before(m, t.align as f64));
            match how {
                Short::Show(_) => assert!(m == n && (lacks != (0, 0)) == short && notes.is_empty() != short, "{what}"),
                Short::Trim => assert!(m == n && lacks == (0, 0) && notes.is_empty() != short, "{what}"),
                _ => assert!(lacks == (0, 0) && (m == n && t.align == align) == notes.is_empty(), "{what}"),
            }
            if how == Short::Shorten {
                assert_eq!(t.align, align, "{what}");
                assert!(m == n || now.lacks(m + 1, frames_before(m + 1, align as f64)) != (0, 0), "{what}: it could be longer");
            }
            if how == Short::Fit {
                assert_eq!(m, n.min(after + before), "{what}");
            }
            if how == Short::Trim && short {
                let c = p.seq(s).unwrap().clip(a).unwrap();
                assert!(
                    c.dur < p.seq(s).unwrap().rate.from_frame(100)
                        || p.seq(s).unwrap().clip(b).unwrap().dur < p.seq(s).unwrap().rate.from_frame(100),
                    "{what}"
                );
                assert_eq!(p.seq(s).unwrap().clip(a).unwrap().end(), p.seq(s).unwrap().clip(b).unwrap().start, "{what}: they still touch");
            }
        }
    }
}
/// A place of the cut in whole frames is that place exactly: no frame sooner or later, at any rate.
#[test]
fn places_are_exact() {
    for (a, b) in [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (50, 1), (60000, 1001), (120, 1)] {
        let r = FrameRate::new(a, b);
        for n in 1..200i64 {
            for k in 0..=n {
                let (dur, before) = (r.from_frame(n), r.from_frame(k));
                let al = align_for(before, dur);
                let start = dur.mul_f64(al as f64);
                // the renderer asks: which frames lie at or after the cut minus that?
                assert!(start >= before && start < before + Time(r.frame_dur().0 / 2), "{a}/{b} {k} of {n}");
                assert_eq!(frames_before(n, al as f64), k);
            }
        }
    }
}
/// A clip that has no end lacks nothing; a free end uses no media outside of the clip.
#[test]
fn stills_and_free_ends_have_room() {
    let (mut p, s, a, b) = cut(0, 0);
    p.seq_mut(s).unwrap().clip_mut(a).unwrap().freeze = true;
    let q = p.seq(s).unwrap().clone();
    assert_eq!(Room::at(&p, &q, b, true).unwrap(), Room { before: Some(0), after: None });
    assert_eq!(Room::at(&p, &q, a, true).unwrap(), Room::default());
    assert_eq!(home_of(&q, a, false), (b, true));
    assert_eq!(home_of(&q, b, false), (b, false));
    let (t, notes) = put_transition(&mut p, s, b, true, of(20, 0.5), Short::Fit).unwrap();
    assert_eq!((frames(t.as_ref().unwrap().dur), t.unwrap().align), (20, 0.0));
    assert_eq!(notes.len(), 1, "{notes:?}");
}
/// The picture that drives an image wipe is a media item: it goes along to other projects and is renumbered there like those of clips.
#[test]
fn pictures_of_transitions_go_along() {
    let (mut p, s, a, b) = cut(50, 50);
    let still = p.add_media(MediaItem { name: "matte".into(), path: "/matte.png".into(), ..Default::default() });
    let mut t = of(12, 0.5);
    t.kind = "matte_wipe".into();
    assert_eq!(transition::picture(&t), None);
    transition::set_picture(&mut t, Some(still));
    assert_eq!((t.params.text("media"), transition::picture(&t)), (format!("media:{still}").as_str(), Some(still)));
    set_transition(&mut p, s, b, true, Some(t)).unwrap();
    let load = copy_clips(&p, s, &[a, b]).unwrap();
    // elsewhere, where the number is another item's
    let (mut q, t, ..) = cut(9, 9);
    q.path = "/elsewhere.pounce".into();
    for i in 0..9 {
        q.add_media(MediaItem { name: format!("x{i}"), path: format!("/x{i}.png"), ..Default::default() });
    }
    let end = q.seq(t).unwrap().duration();
    let new = paste_clips(&mut q, t, &load, end, PlaceMode::Overwrite, 0).unwrap();
    let c = new.iter().filter_map(|i| q.seq(t).unwrap().clip(*i)).find(|c| c.head.is_some()).expect("the transition came along");
    let i = transition::picture(c.head.as_ref().unwrap()).expect("with its picture");
    assert!(i != still || q.media[&i].path == "/matte.png");
    assert_eq!(q.media[&i].path, "/matte.png");
    assert_eq!(pn_model::validate::validate(&q), Vec::<String>::new());
    // once only
    let again = paste_clips(&mut q, t, &load, end * 3, PlaceMode::Overwrite, 0).unwrap();
    assert!(!again.is_empty());
    assert_eq!(q.media.values().filter(|m| m.path == "/matte.png").count(), 1);
}
