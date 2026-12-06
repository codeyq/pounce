//! Two people on one gapless film (`ways::join`): what nobody named lies over the picture that it lay over, where that picture is in the film that comes of both.
//! A head that one lengthened runs at the speed that the other gave the shot; what lay over a picture that one cut out lies over it where the other one's cut holds;
//! what lay over a shot whose recording the other one took away lies over it again when the shot is as it was.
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
    one: Id,
    new: Id,
    shots: Vec<Id>,
}
fn medium(p: &mut Project, name: &str) -> Id {
    let rate = FrameRate::new(25, 1);
    let v = VideoStream { codec: "h264".into(), rate, duration: f(9000), width: 64, height: 36, frames: 9000, par: 1.0, ..Default::default() };
    let a = AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: f(9000), ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info: MediaInfo { duration: f(9000), video: vec![v], audio: vec![a], ..Default::default() }, offline: true, ..Default::default() })
}
/// Shots of these lengths, each of another part of one recording; V2 and V3 empty.
fn film(lens: &[i64]) -> Film {
    let mut p = Project::default();
    let (one, new) = (medium(&mut p, "film.mov"), medium(&mut p, "new.mov"));
    let v: Vec<ClipRef> = lens.iter().enumerate().map(|(i, n)| Arc::new(Clip { id: p.new_id(), media: one, name: format!("c{i}"), dur: f(*n), src_in: f(30 + i as i64 * 150), ..Default::default() })).collect();
    let shots = v.iter().map(|c| c.id).collect();
    let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
    let video = vec![track(TrackKind::Video, v), track(TrackKind::Video, vec![]), track(TrackKind::Video, vec![])];
    let s = p.add_sequence(Sequence { name: "EP".into(), rate: FrameRate::new(25, 1), width: 64, height: 36, gapless: true, video, ..Default::default() });
    p.active_sequence = s;
    let mut k = Film { p, s, one, new, shots };
    k.fit_self();
    k
}
impl Film {
    fn fit_self(&mut self) {
        let mut p = std::mem::take(&mut self.p);
        self.fit(&mut p);
        self.p = p
    }
    /// The storyline from 0 without gaps, and what is connected to it over its picture.
    fn fit(&self, p: &mut Project) {
        let s = p.seq_mut(self.s).unwrap();
        let mut at = Time::ZERO;
        for c in &mut Arc::make_mut(&mut s.video[0]).clips {
            Arc::make_mut(c).start = at;
            at += c.dur
        }
        let main = s.video[0].clips.clone();
        for t in s.video.iter_mut().skip(1) {
            let t = Arc::make_mut(t);
            for c in &mut t.clips {
                if let Some(a) = main.iter().find(|a| a.id == c.connected.to) {
                    let x = Arc::make_mut(c);
                    x.start = a.start - a.key_origin + x.connected.at + x.key_origin
                }
            }
            t.clips.sort_by_key(|c| c.start)
        }
        assert_eq!(validate::validate(p), Vec::<String>::new());
    }
    /// A title on V2 over a moment of a shot.
    fn over(&self, p: &mut Project, to: Id, at: i64) -> Id {
        let id = p.new_id();
        let mut x = Clip { id, kind: ClipKind::Title, name: "over".into(), dur: f(12), connected: Connection { to, at: f(at) }, ..Default::default() };
        x.gen_params.set_text("text", "over");
        Arc::make_mut(&mut p.seq_mut(self.s).unwrap().video[1]).clips.push(Arc::new(x));
        self.fit(p);
        id
    }
    /// It hangs on another moment, or another shot.
    fn hang(&self, p: &mut Project, id: Id, to: Id, at: i64) {
        let s = p.seq_mut(self.s).unwrap();
        let x = Arc::make_mut(&mut s.video[1]).clips.iter_mut().find(|c| c.id == id).unwrap();
        Arc::make_mut(x).connected = Connection { to, at: f(at) };
        self.fit(p)
    }
    fn shot(&self, p: &mut Project, id: Id, f: impl FnOnce(&mut Clip)) {
        let s = p.seq_mut(self.s).unwrap();
        f(Arc::make_mut(Arc::make_mut(&mut s.video[0]).clips.iter_mut().find(|c| c.id == id).unwrap()))
    }
    /// The frame of the recording that is seen at a time.
    fn moment(&self, s: &Sequence, t: Time) -> Option<i64> {
        let x = s.video[0].clips.iter().find(|c| c.contains(t))?;
        (x.media == self.one && !x.freeze).then(|| s.rate.to_frame(x.source_time(t)))
    }
    /// Where a frame of the recording is seen.
    fn seen(&self, s: &Sequence, m: i64) -> Vec<i64> {
        let end = fr(s.video[0].clips.last().map_or(Time::ZERO, |c| c.end()));
        (0..end).filter(|i| self.moment(s, f(*i)) == Some(m)).collect()
    }
}
fn join(base: &Project, a: &Project, b: &Project, side: Side) -> ways::Joined {
    let j = ways::join(base, a, b, &|_| Some(side)).unwrap();
    assert!(j.open.is_empty());
    assert_eq!(validate::validate(&j.p), Vec::<String>::new(), "{side:?}");
    j
}

/// Ann makes a shot a quarter longer and slower, with the picture that it shows (13/16 of the speed); Bo lengthens its head by 7 frames. Both hold, and the head that
/// Bo opened runs at Ann's speed: the title over the shot is over the frame of the recording that it was over, in both orders, whoever is asked.
#[test]
fn a_head_that_one_lengthened_runs_at_the_speed_that_the_other_gave_the_shot() {
    let mut k = film(&[40, 72, 78, 70]);
    let mut base = std::mem::take(&mut k.p);
    let c2 = k.shots[2];
    let over = k.over(&mut base, c2, 27);
    let m = k.moment(base.seq(k.s).unwrap(), base.seq(k.s).unwrap().clip(over).unwrap().start).unwrap();
    let mut ann = base.clone();
    k.shot(&mut ann, c2, |c| (c.speed, c.dur) = (0.8125, f(96)));
    // (where Ann's shot shows that frame now)
    k.hang(&mut ann, over, c2, 34);
    let mut bo = base.clone();
    k.shot(&mut bo, c2, |c| (c.key_origin, c.src_in, c.dur) = (f(-7), c.src_in - f(7), c.dur + f(7)));
    k.fit(&mut bo);
    for (who, p, q) in [("Ann, Bo", &ann, &bo), ("Bo, Ann", &bo, &ann)] {
        for (w, x) in [("Ann", &ann), ("Bo", &bo)] {
            let s = x.seq(k.s).unwrap();
            assert_eq!(k.moment(s, s.clip(over).unwrap().start), Some(m), "{w} alone");
        }
        for side in [Side::Ours, Side::Theirs] {
            let j = join(&base, p, q, side);
            let s = k.seq_of(&j.p);
            let x = s.clip(c2).unwrap();
            assert_eq!((fr(x.dur), fr(x.key_origin), x.speed), (103, -7, 0.8125), "{who}, {side:?}");
            assert_eq!(k.moment(s, s.clip(over).unwrap().start), Some(m), "{who}, {side:?}: the title is off its picture, which is seen at {:?}", k.seen(s, m));
        }
    }
}

/// Ann cuts 10 frames out of the middle of a shot, Bo cuts from inside of it into the next one; a picture over the shot lay in what Ann took out. Whoever is asked
/// says whose cut holds: where Bo's does, the picture is there, and what lay over it lies over it again.
#[test]
fn what_lay_over_a_picture_that_one_cut_out_lies_over_it_where_the_other_ones_cut_holds() {
    let mut k = film(&[80, 70, 42, 94, 46, 50]);
    let mut base = std::mem::take(&mut k.p);
    let (c4, c5) = (k.shots[4], k.shots[5]);
    let over = k.over(&mut base, c4, 15);
    let m = k.moment(base.seq(k.s).unwrap(), base.seq(k.s).unwrap().clip(over).unwrap().start).unwrap();
    let mut ann = base.clone();
    let rest = ann.new_id();
    {
        let s = ann.seq_mut(k.s).unwrap();
        let v1 = &mut Arc::make_mut(&mut s.video[0]).clips;
        let i = v1.iter().position(|c| c.id == c4).unwrap();
        let x = (*v1[i]).clone();
        v1.insert(i + 1, Arc::new(Clip { id: rest, key_origin: f(22), src_in: x.src_in + f(22), dur: f(24), ..x }));
        Arc::make_mut(&mut v1[i]).dur = f(12);
    }
    // (it stays where it was, over the rest)
    k.hang(&mut ann, over, rest, 25);
    let mut bo = base.clone();
    let part = bo.new_id();
    {
        let s = bo.seq_mut(k.s).unwrap();
        let v1 = &mut Arc::make_mut(&mut s.video[0]).clips;
        let i = v1.iter().position(|c| c.id == c5).unwrap();
        let x = (*v1[i]).clone();
        v1[i] = Arc::new(Clip { id: part, key_origin: f(6), src_in: x.src_in + f(6), dur: f(44), ..x });
        Arc::make_mut(&mut v1[i - 1]).dur = f(19);
    }
    k.fit(&mut bo);
    let mut held = 0;
    for (who, p, q, bos) in [("Ann, Bo", &ann, &bo, Side::Theirs), ("Bo, Ann", &bo, &ann, Side::Ours)] {
        for side in [Side::Ours, Side::Theirs] {
            let j = join(&base, p, q, side);
            let s = k.seq_of(&j.p);
            assert!(j.settled.iter().any(|x| x.0.object == format!("clip:{c4}")), "{who}, {side:?}: nobody was asked whose cut holds: {:?}", j.settled);
            if side == bos {
                held += 1;
                assert_eq!(fr(s.clip(c4).unwrap().dur), 19, "{who}, {side:?}");
                assert_eq!(k.moment(s, s.clip(over).unwrap().start), Some(m), "{who}, {side:?}: the picture is off what it lay over, which is seen at {:?}", k.seen(s, m));
            }
        }
    }
    assert_eq!(held, 2);
}

/// Ann puts another recording into the first shot (it is 10 frames long then), and the title over it stays where it was, over the next shot; Bo takes that recording
/// out of the pool, and also takes the next shot out or not. Where Bo's word holds, the first shot is as it was, and the title lies over its picture again; what is
/// said of it is what became of it.
#[test]
fn what_lay_over_a_shot_whose_recording_the_other_took_away_lies_over_it_again() {
    for also in [false, true] {
        let mut k = film(&[48, 56, 98, 96]);
        let mut base = std::mem::take(&mut k.p);
        let (c0, c1) = (k.shots[0], k.shots[1]);
        let over = k.over(&mut base, c0, 30);
        let m = k.moment(base.seq(k.s).unwrap(), base.seq(k.s).unwrap().clip(over).unwrap().start).unwrap();
        let mut ann = base.clone();
        let new = k.new;
        k.shot(&mut ann, c0, |c| (c.media, c.src_in, c.dur, c.name) = (new, f(2225), f(10), "new.mov".into()));
        k.hang(&mut ann, over, c1, 20);
        let mut bo = base.clone();
        bo.media.remove(&k.new);
        if also {
            Arc::make_mut(&mut bo.seq_mut(k.s).unwrap().video[0]).clips.retain(|c| c.id != c1);
        }
        k.fit(&mut bo);
        for (who, p, q, bos) in [("Ann, Bo", &ann, &bo, Side::Theirs), ("Bo, Ann", &bo, &ann, Side::Ours)] {
            let j = join(&base, p, q, bos);
            let s = k.seq_of(&j.p);
            let x = s.clip(c0).unwrap();
            assert_eq!((x.media, fr(x.dur)), (k.one, 48), "{who}, {also}");
            assert_eq!(k.moment(s, s.clip(over).unwrap().start), Some(m), "{who}, {also}: the title is off its picture, which is seen at {:?}; told {:?}", k.seen(s, m), j.mended);
            assert!(!j.mended.iter().any(|l| l.starts_with(&format!("clip:{over} "))), "{who}, {also}: {:?}", j.mended);
        }
    }
}

/// Ann lengthens a shot by a frame; Bo takes 7 frames off its tail and off what lies over them (with sync), which cuts the head off a title that began 5 frames before
/// the end of the shot. Where Ann's length holds, those frames are there, and the title is whole again over the picture that it began over; where Bo's holds, it is as Bo
/// left it.
#[test]
fn what_one_cut_off_a_title_with_the_picture_under_it_comes_back_where_that_picture_stays() {
    let mut k = film(&[64, 48, 46, 50]);
    let mut base = std::mem::take(&mut k.p);
    let (c2, c3) = (k.shots[2], k.shots[3]);
    let over = k.over(&mut base, c2, 41);
    let m = k.moment(base.seq(k.s).unwrap(), base.seq(k.s).unwrap().clip(over).unwrap().start).unwrap();
    let mut ann = base.clone();
    k.shot(&mut ann, c2, |c| c.dur = f(47));
    k.fit(&mut ann);
    let mut bo = base.clone();
    k.shot(&mut bo, c2, |c| c.dur = f(39));
    {
        let s = bo.seq_mut(k.s).unwrap();
        let x = Arc::make_mut(Arc::make_mut(&mut s.video[1]).clips.iter_mut().find(|c| c.id == over).unwrap());
        (x.key_origin, x.dur, x.connected) = (f(5), f(7), Connection { to: c3, at: f(-5) });
    }
    k.fit(&mut bo);
    assert_eq!(fr(bo.seq(k.s).unwrap().clip(over).unwrap().start), 151);
    for (who, p, q, anns) in [("Ann, Bo", &ann, &bo, Side::Ours), ("Bo, Ann", &bo, &ann, Side::Theirs)] {
        for side in [Side::Ours, Side::Theirs] {
            let j = join(&base, p, q, side);
            let s = k.seq_of(&j.p);
            let x = s.clip(over).unwrap();
            if side == anns {
                assert_eq!(fr(s.clip(c2).unwrap().dur), 47, "{who}, {side:?}");
                assert_eq!((fr(x.key_origin), fr(x.dur)), (0, 12), "{who}, {side:?}: the title is not whole");
                assert_eq!(k.moment(s, x.start), Some(m), "{who}, {side:?}: the title is off its picture, which is seen at {:?}", k.seen(s, m));
            } else {
                assert_eq!((fr(s.clip(c2).unwrap().dur), fr(x.key_origin), fr(x.dur), fr(x.start)), (39, 5, 7, 151), "{who}, {side:?}");
            }
        }
    }
}

impl Film {
    fn seq_of<'a>(&self, p: &'a Project) -> &'a Sequence {
        p.seq(self.s).unwrap()
    }
}
