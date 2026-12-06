//! Two people on one gapless film: one puts a recording between two shots, the other takes it out of the pool, where nothing uses it. Who says that it goes has the film as it
//! was: what is behind moves up, with what lies over it.
use pn_base::*;
use pn_model::merge3::Side;
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time {
    FrameRate::new(25, 1).from_frame(n)
}
#[test]
fn what_is_behind_a_clip_that_goes_moves_up() {
    let mut base = Project::default();
    let medium = |p: &mut Project, name: &str| {
        let v = VideoStream { codec: "h264".into(), rate: FrameRate::new(25, 1), duration: f(5000), width: 64, height: 36, frames: 5000, par: 1.0, ..Default::default() };
        p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info: MediaInfo { duration: f(5000), video: vec![v], ..Default::default() }, offline: true, ..Default::default() })
    };
    let (film, new) = (medium(&mut base, "film.mov"), medium(&mut base, "new.mov"));
    let shots: Vec<ClipRef> = (0..3).map(|i| Arc::new(Clip { id: base.new_id(), media: film, start: f(i * 50), dur: f(50), src_in: f(i * 100), ..Default::default() })).collect();
    let mut title = Clip { id: base.new_id(), kind: ClipKind::Title, start: f(110), dur: f(20), ..Default::default() };
    title.gen_params.set_text("text", "over the last one");
    title.connected = pn_model::Connection { to: shots[2].id, at: f(10) };
    let mut track = |clips| Arc::new(Track { id: base.new_id(), clips, ..Default::default() });
    let video = vec![track(shots.clone()), track(vec![Arc::new(title.clone())])];
    let s = base.add_sequence(Sequence { name: "EP".into(), rate: FrameRate::new(25, 1), width: 64, height: 36, gapless: true, video, ..Default::default() });
    base.active_sequence = s;
    assert_eq!(validate::validate(&base), Vec::<String>::new());
    // Ann: twenty frames of the new one behind the first shot
    let mut ann = base.clone();
    let mine = Clip { id: ann.new_id(), media: new, start: f(50), dur: f(20), ..Default::default() };
    for t in ann.seq_mut(s).unwrap().video.iter_mut() {
        Arc::make_mut(t).clips.iter_mut().filter(|c| c.start >= f(50)).for_each(|c| { let c = Arc::make_mut(c); c.start += f(20) })
    }
    let t = Arc::make_mut(&mut ann.seq_mut(s).unwrap().video[0]);
    t.clips.insert(1, Arc::new(mine));
    assert_eq!(validate::validate(&ann), Vec::<String>::new());
    // Bo
    let mut bo = base.clone();
    bo.media.remove(&new);
    for (side, want) in [(Side::Ours, vec![(0, 50), (50, 20), (70, 50), (120, 50)]), (Side::Theirs, vec![(0, 50), (50, 50), (100, 50)])] {
        let j = ways::join(&base, &ann, &bo, &|_| Some(side)).unwrap();
        let q = j.p.seq(s).unwrap();
        let at = |c: &ClipRef| (q.rate.to_frame_round(c.start), q.rate.to_frame_round(c.dur));
        assert_eq!(q.video[0].clips.iter().map(at).collect::<Vec<_>>(), want, "{side:?}");
        assert_eq!(at(&q.video[1].clips[0]).0, want.last().unwrap().0 + 10, "{side:?}: over the same picture of the last shot");
        assert_eq!(validate::validate(&j.p), Vec::<String>::new());
    }
}
