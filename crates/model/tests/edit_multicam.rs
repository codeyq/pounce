//! Multicam timelines, switching, their sound and grades, flattening; takes; external sound; clips brought into sync.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
fn rec(media: Id, at: Time, speed: f64) -> Recording {
    Recording { media, at, speed }
}
fn angle(name: &str, r: Vec<Recording>) -> Angle {
    Angle { name: name.into(), recordings: r }
}
/// Three cameras of 500 frames and a recorder of 30 s, at 0, 1.25 s + 7.3 ms, 2 s and -0.4 s.
struct Cams {
    g: Rig,
    mc: Id,
    m: [Id; 4],
    at: [Time; 4],
}
fn cams(sound: AngleSound) -> Cams {
    let mut g = Rig::new(R24);
    let m = [footage(&mut g.p, R24, 500, 1), footage(&mut g.p, R24, 500, 1), footage(&mut g.p, R24, 500, 1), song(&mut g.p, 30.0)];
    let at = [Time::ZERO, Time::from_secs(1.2573), Time::from_secs(2.0), Time::from_secs(-0.4)];
    let names = ["Wide", "Left", "Right", "Recorder"];
    let list: Vec<Angle> = (0..4).map(|i| angle(names[i], vec![rec(m[i], at[i], 1.0)])).collect();
    let mc = make_multicam_of(&mut g.p, &list, &MulticamSpec { sound, sound_angle: 3, rate: Some(R24), ..Default::default() }).unwrap();
    Cams { g, mc, m, at }
}
impl Cams {
    fn place(&mut self) -> (Id, Id) {
        let src = SourceSpec { kind: ClipKind::Multicam, sequence: self.mc, ..Default::default() };
        let x = place(&mut self.g.p, self.g.s, &src, PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
        (x.video[0], x.audio[0])
    }
    fn angles(&self, track: &str) -> Vec<(i64, i64, u32)> {
        self.g.track(track).clips.iter().map(|c| (R24.to_frame(c.start), R24.to_frame(c.end()), c.angle)).collect()
    }
}

#[test]
fn recordings_lie_where_the_clock_says() {
    let c = cams(AngleSound::Locked);
    let q = c.g.p.seq(c.mc).unwrap();
    assert!(q.multicam && angles(q) == 4 && angle_name(q, 3) == "Recorder" && q.video[3].clips.is_empty());
    for i in 0..4 {
        for k in q.video[i].clips.iter().chain(&q.audio[i].clips) {
            // content is exactly where the clock says, to the flick
            assert_eq!(k.source_time(k.start), k.start - (c.at[i] - c.at[3]), "{i}");
            assert_eq!(R24.snap(k.start), k.start);
        }
    }
    c.g.ok();
}
#[test]
fn parts_of_one_take_leave_no_hole() {
    let mut g = Rig::new(R24);
    let (a, b) = (footage(&mut g.p, R24, 100, 1), footage(&mut g.p, R24, 100, 1));
    // the second file goes on where the first ended, between two frames of the timeline
    let at = Time::from_secs(0.31);
    let other = footage(&mut g.p, R24, 300, 1);
    let list = [angle("A", vec![rec(b, at + f(100), 1.0), rec(a, at, 1.0)]), angle("B", vec![rec(other, Time::ZERO, 1.0)])];
    let mc = make_multicam_of(&mut g.p, &list, &MulticamSpec::default()).unwrap();
    let q = g.p.seq(mc).unwrap().clone();
    let (v, s) = (&q.video[0].clips, &q.audio[0].clips);
    assert_eq!((v.len(), v[0].end(), s[0].end()), (2, v[1].start, s[1].start));
    assert_eq!((s[1].start, s[1].src_in), (at + f(100), Time::ZERO), "sound goes on to the sample");
    assert_eq!(v[1].source_time(v[1].start), v[1].start - at - f(100));
    g.ok();
    // at the same time they need angles of their own
    let list = [angle("A", vec![rec(a, Time::ZERO, 1.0), rec(b, f(50), 1.0)])];
    let e = make_multicam_of(&mut g.p, &list, &MulticamSpec::default()).unwrap_err().to_string();
    assert!(e.contains("angles of their own"), "{e}");
    assert!(make_multicam_of(&mut g.p, &[], &MulticamSpec::default()).is_err());
}
#[test]
fn a_clock_that_runs_faster_stays_in_sync_for_an_hour() {
    let mut g = Rig::new(R24);
    let (a, b) = (footage(&mut g.p, R24, 24 * 3600, 1), footage(&mut g.p, R24, 24 * 3600, 1));
    let ppm = 73.0;
    let speed = 1.0 / (1.0 + ppm * 1e-6);
    let list = [angle("A", vec![rec(a, Time::ZERO, 1.0)]), angle("B", vec![rec(b, Time::SECOND * 5, speed)])];
    let mc = make_multicam_of(&mut g.p, &list, &MulticamSpec::default()).unwrap();
    let q = g.p.seq(mc).unwrap();
    for c in [&q.video[1].clips[0], &q.audio[1].clips[0]] {
        for s in [10, 1800, 3500] {
            let t = Time::SECOND * s;
            let want = (t.secs() - 5.0) * speed;
            assert!((c.source_time(t).secs() - want).abs() < 1e-6, "{} {want}", c.source_time(t).secs());
        }
    }
    assert!(!q.audio[1].clips[0].preserve_pitch, "a clock is not stretched, it is resampled");
    g.ok();
}
#[test]
fn angles_are_renamed_moved_shifted_and_removed() {
    let mut c = cams(AngleSound::Locked);
    let (v, a) = c.place();
    let (s, mc) = (c.g.s, c.mc);
    assert_eq!((c.g.c(v).angle, c.g.c(a).angle), (0, 3), "the recorder is heard, the first picture seen");
    rename_angle(&mut c.g.p, mc, 1, "Close").unwrap();
    switch_angles(&mut c.g.p, s, v, &[(f(100), 1)], Switch::Picture, true).unwrap();
    // the clips go on showing what they showed
    move_angle(&mut c.g.p, mc, 1, 3).unwrap();
    let q = c.g.p.seq(mc).unwrap().clone();
    assert_eq!((angle_name(&q, 3), angle_name(&q, 2), q.sound_angle), ("Close", "Recorder", 2));
    assert_eq!(c.angles("V1"), [(0, 100, 0), (100, c.angles("V1")[1].1, 3)]);
    assert_eq!(c.g.c(a).angle, 2);
    let e = remove_angle(&mut c.g.p, mc, 3).unwrap_err().to_string();
    assert!(e.contains("1 clips show angle 4"), "{e}");
    switch_angles(&mut c.g.p, s, v, &[(f(100), 0)], Switch::Picture, true).unwrap();
    remove_angle(&mut c.g.p, mc, 3).unwrap();
    c.g.ok();
    // by half a frame and 12 frames: pictures stay on the grid, content is exact
    for by in [f(12) + f(1) / 2, -f(3) - Time(12345), -f(400)] {
        let was = c.g.p.clone();
        shift_angle(&mut c.g.p, mc, 1, by).unwrap();
        c.g.ok();
        let q = c.g.p.seq(mc).unwrap();
        let old = was.seq(mc).unwrap();
        for (n, o) in q.video[1].clips.iter().chain(&q.audio[1].clips).zip(old.video[1].clips.iter().chain(&old.audio[1].clips)) {
            assert_eq!(n.start - n.src_in, o.start - o.src_in + by, "{by:?}");
            assert!(R24.snap(n.start) == n.start && n.src_in.0 >= 0 && n.source_range().1 <= f(500) + Time(64));
        }
        c.g.p = was;
    }
    assert!(shift_angle(&mut c.g.p, s, 0, f(1)).is_err(), "not a multicam timeline");
}
#[test]
fn another_angle_later() {
    let mut c = cams(AngleSound::Locked);
    let m = footage(&mut c.g.p, R24, 200, 1);
    let i = add_angle(&mut c.g.p, c.mc, &angle("Late", vec![rec(m, f(50) + Time(777), 1.0)])).unwrap();
    let q = c.g.p.seq(c.mc).unwrap();
    assert_eq!((i, angles(q), q.video[4].clips[0].start, q.video[4].clips[0].src_in), (4, 5, f(51), f(1) - Time(777)));
    let e = add_angle(&mut c.g.p, c.mc, &angle("Early", vec![rec(m, -f(1), 1.0)])).unwrap_err().to_string();
    assert!(e.contains("begins"), "{e}");
    c.g.ok();
}

// ------------------------------------------------------------------ switching
#[test]
fn switching_cuts_the_picture_and_leaves_the_sound_whole() {
    let mut c = cams(AngleSound::Locked);
    let (v, a) = c.place();
    let s = c.g.s;
    let before = c.g.p.clone();
    let end = R24.to_frame(c.g.c(v).end());
    let n = switch_angles(&mut c.g.p, s, v, &[(f(48), 1), (f(96), 2), (f(144), 0), (f(144), 1)], Switch::Picture, true).unwrap();
    assert_eq!(n, 3);
    assert_eq!(c.angles("V1"), [(0, 48, 0), (48, 96, 1), (96, 144, 2), (144, end, 1)], "of two at one frame the later counts");
    assert_eq!(c.angles("A1"), [(0, R24.to_frame(c.g.c(a).end()), 3)], "the sound is not cut");
    // sync: every piece shows the moment it showed before
    let was = before.seq(s).unwrap().clip(v).unwrap().clone();
    for p in &c.g.track("V1").clips {
        assert_eq!(p.source_time(p.start), was.source_time(p.start));
        assert_eq!(p.link, was.link, "one sound holds them together");
    }
    // the same angle again is no cut, and one at the head of a piece turns all of it
    assert_eq!(switch_angles(&mut c.g.p, s, v, &[(f(60), 1)], Switch::Picture, true).unwrap(), 0);
    switch_angles(&mut c.g.p, s, v, &[(f(96), 1)], Switch::Picture, true).unwrap();
    assert_eq!(join_angles(&mut c.g.p, s, c.mc).unwrap(), 2);
    assert_eq!(c.angles("V1"), [(0, 48, 0), (48, end, 1)]);
    c.g.ok();
    let e = switch_angles(&mut c.g.p, s, v, &[(f(9999), 1)], Switch::Picture, true).unwrap_err().to_string();
    assert!(e.contains("is not inside"), "{e}");
    let e = switch_angles(&mut c.g.p, s, v, &[(f(50), 7)], Switch::Picture, true).unwrap_err().to_string();
    assert!(e.contains("no angle 8: it has 4"), "{e}");
}
#[test]
fn the_sound_follows_where_there_is_sound() {
    let mut c = cams(AngleSound::Follow);
    let (v, a) = c.place();
    let s = c.g.s;
    assert_eq!((c.g.c(v).angle, c.g.c(a).angle), (0, 0));
    let end = R24.to_frame(c.g.c(a).end());
    switch_angles(&mut c.g.p, s, v, &[(f(48), 1), (f(96), 2)], Switch::Both, true).unwrap();
    assert_eq!(c.angles("V1"), [(0, 48, 0), (48, 96, 1), (96, end, 2)]);
    assert_eq!(c.angles("A1"), c.angles("V1"));
    let (vs, as_) = (c.g.track("V1").clips.clone(), c.g.track("A1").clips.clone());
    for (x, y) in vs.iter().zip(&as_) {
        assert!(x.link == y.link && x.link != 0);
        assert_eq!(x.source_time(x.start), y.source_time(y.start));
    }
    // angle 2 (Left) has not begun at frame 12: its picture is shown, the sound stays what it was
    switch_angles(&mut c.g.p, s, v, &[(f(12), 2)], Switch::Both, true).unwrap();
    assert_eq!(c.angles("A1")[0], (0, 48, 0));
    assert_eq!(c.angles("V1")[..2], [(0, 12, 0), (12, 48, 2)]);
    // the sound by itself
    let second = c.g.track("A1").clips[1].id;
    switch_angles(&mut c.g.p, s, second, &[(f(60), 3)], Switch::Sound, true).unwrap();
    assert_eq!(c.angles("A1")[1..3], [(48, 60, 1), (60, 96, 3)]);
    c.g.ok();
}
#[test]
fn sound_modes() {
    let mut c = cams(AngleSound::Locked);
    let (v, a) = c.place();
    let (s, mc) = (c.g.s, c.mc);
    switch_angles(&mut c.g.p, s, v, &[(f(48), 1), (f(96), 2)], Switch::Picture, true).unwrap();
    let before = c.angles("V1");
    // all of them, as the faders inside mix them
    set_angle_sound(&mut c.g.p, s, mc, &[a], AngleSound::Mix, None).unwrap();
    assert_eq!((c.g.c(a).kind, c.g.p.seq(mc).unwrap().angle_sound), (ClipKind::Compound, AngleSound::Mix));
    // what is seen
    set_angle_sound(&mut c.g.p, s, mc, &[v], AngleSound::Follow, None).unwrap();
    assert_eq!(c.angles("A1").iter().map(|x| (x.0, x.2)).collect::<Vec<_>>(), [(0, 0), (48, 1), (96, 2)]);
    c.g.ok();
    // one, whole again
    let ids: Vec<Id> = c.g.track("A1").clips.iter().map(|x| x.id).collect();
    set_angle_sound(&mut c.g.p, s, mc, &ids, AngleSound::Locked, Some(3)).unwrap();
    join_angles(&mut c.g.p, s, mc).unwrap();
    assert_eq!(c.angles("A1").len(), 1);
    assert_eq!(c.g.c(a).angle, 3);
    assert_eq!(c.angles("V1"), before, "the pictures did not change");
    c.g.ok();
    assert!(set_angle_sound(&mut c.g.p, s, mc, &[a], AngleSound::Locked, Some(9)).is_err());
    // a new clip is placed the way the timeline says
    set_angle_sound(&mut c.g.p, s, mc, &[], AngleSound::Mix, None).unwrap();
    let (_, a) = c.place();
    assert_eq!(c.g.c(a).kind, ClipKind::Compound);
}

// ------------------------------------------------------------------ grades
fn graded(p: &mut Project, seq: Id, clip: Id, exposure: f32) {
    mutate_grade(p, seq, clip, |g| g.nodes[0].params.set_f(schemas::node(), "exposure", exposure)).unwrap();
}
#[test]
fn grades_of_the_angle_and_of_the_cut() {
    let mut c = cams(AngleSound::Locked);
    let (v, _) = c.place();
    let (s, mc) = (c.g.s, c.mc);
    let inner = c.g.p.seq(mc).unwrap().video[0].clips[0].id;
    graded(&mut c.g.p, mc, inner, 1.5);
    let of = |p: &Project, id: Id| p.seq(s).unwrap().clip(id).unwrap().clone();
    let value = |g: &Arc<Grade>| g.nodes[0].params.float(schemas::node(), "exposure", Time::ZERO);
    // by default a first grade of the clip is empty and lies over the angle's
    assert_eq!(Graded::of(&of(&c.g.p, v)), Graded::Over);
    let untouched = c.g.p.clone();
    mutate_grade(&mut c.g.p, s, v, |g| Ok(assert_eq!(g.nodes[0].params.float(schemas::node(), "exposure", Time::ZERO), 0.0))).unwrap();
    assert_eq!(of(&c.g.p, v).angle_grade, AngleGrade::Over);
    c.g.p = untouched;
    // in place of the angle's it begins as a copy of it
    set_angle_grade(&mut c.g.p, s, &[v], Graded::Replace).unwrap();
    assert_eq!(value(of(&c.g.p, v).grade.as_ref().unwrap()), 1.5);
    graded(&mut c.g.p, s, v, 0.25);
    let own = of(&c.g.p, v);
    // back and forth loses nothing
    set_angle_grade(&mut c.g.p, s, &[v], Graded::Angle).unwrap();
    assert!(of(&c.g.p, v).own_grade().is_none() && of(&c.g.p, v).grade == own.grade);
    assert!(effective_grade(&c.g.p, &of(&c.g.p, v)).is_none());
    set_angle_grade(&mut c.g.p, s, &[v], Graded::Over).unwrap();
    assert_eq!((Graded::of(&of(&c.g.p, v)), of(&c.g.p, v).grade.clone()), (Graded::Over, own.grade.clone()));
    set_angle_grade(&mut c.g.p, s, &[v], Graded::Replace).unwrap();
    assert_eq!(of(&c.g.p, v), own);
    assert_eq!(value(&angle_grade(&c.g.p, &own).unwrap()), 1.5);
    // what is graded is seen, as it was chosen
    set_angle_grade(&mut c.g.p, s, &[v], Graded::Angle).unwrap();
    graded(&mut c.g.p, s, v, 0.5);
    assert_eq!(Graded::of(&of(&c.g.p, v)), Graded::Replace);
    // cut, copied, joined: the choice goes along
    let right = split_clip(&mut c.g.p, s, v, f(100), true).unwrap();
    assert_eq!(Graded::of(&of(&c.g.p, right)), Graded::Replace);
    c.g.ok();
}
#[test]
fn the_choice_of_a_grade_round_trips_and_old_files_say_nothing_about_it() {
    let mut c = cams(AngleSound::Locked);
    let (v, _) = c.place();
    let s = c.g.s;
    graded(&mut c.g.p, s, v, 0.25);
    let json = |p: &Project| serde_json::to_value(&**p.seq(s).unwrap().clip(v).unwrap()).unwrap();
    // a clip as earlier versions wrote it: no word of it, graded over its angle
    let old = json(&c.g.p);
    assert!(old.get("angle_grade").is_none() && old.get("grade_off").is_none());
    let read: Clip = serde_json::from_value(old).unwrap();
    assert_eq!((Graded::of(&read), read), (Graded::Over, (**c.g.p.seq(s).unwrap().clip(v).unwrap()).clone()));
    for how in [Graded::Over, Graded::Replace, Graded::Angle] {
        set_angle_grade(&mut c.g.p, s, &[v], how).unwrap();
        let x = (**c.g.p.seq(s).unwrap().clip(v).unwrap()).clone();
        let back: Clip = serde_json::from_value(json(&c.g.p)).unwrap();
        assert_eq!((Graded::of(&back), &back), (how, &x));
        let file = std::env::temp_dir().join(format!("pn-angle-grade-{}-{how:?}.pounce", std::process::id()));
        let doc = Document::new(c.g.p.clone());
        doc.save(Some(&file)).unwrap();
        let again = Document::new(Project::default());
        again.open(&file).unwrap();
        assert_eq!(*again.snapshot().seq(s).unwrap().clip(v).unwrap().clone(), x, "{how:?}");
        std::fs::remove_file(&file).ok();
        // and through the clipboard into another project
        let copied = copy_clips(&c.g.p, s, &[v]).unwrap();
        let mut other = Project { uuid: "other".into(), ..Default::default() };
        let t = new_sequence(&mut other, "T", R24, 1920, 1080, 1, 1).unwrap();
        let n = paste_clips(&mut other, t, &copied, Time::ZERO, PlaceMode::Overwrite, 0).unwrap()[0];
        assert_eq!(Graded::of(other.seq(t).unwrap().clip(n).unwrap()), how);
    }
}

// ------------------------------------------------------------------ flattening
#[test]
fn flattened_clips_are_what_was_shown() {
    let mut c = cams(AngleSound::Follow);
    let (v, _) = c.place();
    let (s, mc) = (c.g.s, c.mc);
    let inner = c.g.p.seq(mc).unwrap().video[1].clips[0].id;
    graded(&mut c.g.p, mc, inner, 0.5);
    switch_angles(&mut c.g.p, s, v, &[(f(48), 1), (f(96), 2)], Switch::Both, true).unwrap();
    c.g.p.clip_mut(s, v).unwrap().video.set_f(schemas::clip_video(), "opacity", 50.0).unwrap();
    let before = c.g.p.seq(s).unwrap().clone();
    let shown = |p: &Project, q: &Sequence, n: i64, sound: bool| -> Option<(Id, Time)> {
        let t = f(n);
        let x = if sound { &q.audio[0] } else { &q.video[0] }.at(t)?.1.clone();
        if x.kind == ClipKind::Media {
            return Some((x.media, x.source_time(t)));
        }
        let i = p.seq(x.sequence)?;
        let nt = x.source_time(t);
        let y = if sound { &i.audio } else { &i.video }[x.angle as usize].at(nt)?.1.clone();
        Some((y.media, y.source_time(nt)))
    };
    let ids: Vec<Id> = before.video[0].clips.iter().map(|x| x.id).collect();
    let out = flatten(&mut c.g.p, s, &ids).unwrap();
    assert_eq!(out.len(), 6);
    c.g.ok();
    let after = c.g.p.seq(s).unwrap().clone();
    for n in 0..500 {
        for sound in [false, true] {
            assert_eq!(shown(&c.g.p, &before, n, sound), shown(&c.g.p, &after, n, sound), "frame {n} sound {sound}");
        }
    }
    let pieces = &after.video[0].clips;
    assert!(pieces.iter().all(|x| x.kind == ClipKind::Media));
    assert_eq!(pieces[0].video.float(schemas::clip_video(), "opacity", Time::ZERO), 50.0);
    assert!(pieces[1].grade.is_some() && pieces[0].grade.is_none(), "the angle's grade comes along");
    assert!(pieces.iter().zip(&after.audio[0].clips).all(|(a, b)| a.link == b.link && a.link != 0));
    // what cannot come along is said
    let (w, _) = c.place();
    graded(&mut c.g.p, s, w, 0.3);
    let held = c.g.p.seq(s).unwrap().clone();
    let e = flatten(&mut c.g.p, s, &[w]).unwrap_err().to_string();
    assert!(e.contains("graded over its angle") && *c.g.p.seq(s).unwrap() == held, "{e}");
    c.g.p.clip_mut(s, w).unwrap().grade = None;
    c.g.p.clip_mut(s, w).unwrap().video.set_f(schemas::clip_video(), "zoom", 120.0).ok();
    c.g.p.clip_mut(mc, inner).unwrap().video.set_f(schemas::clip_video(), "opacity", 10.0).unwrap();
    let head = c.g.c(w).start;
    switch_angles(&mut c.g.p, s, w, &[(head, 1)], Switch::Picture, true).unwrap();
    if !c.g.c(w).video.is_empty() {
        let e = flatten(&mut c.g.p, s, &[w]).unwrap_err().to_string();
        assert!(e.contains("both have picture settings"), "{e}");
    }
}
/// A timeline of the angles that is half as large: what counts pixels there counts twice as many here.
#[test]
fn flattened_clips_stay_where_they_were_in_the_frame() {
    let mut c = cams(AngleSound::Locked);
    let (v, _) = c.place();
    let (s, mc) = (c.g.s, c.mc);
    let (w, h) = c.g.p.seq(s).map(|q| (q.width, q.height)).unwrap();
    assert_eq!(c.g.p.seq(mc).map(|q| (q.width, q.height)), Some((w, h)));
    resize(&mut c.g.p, mc, w / 2, h / 2).unwrap();
    let inner = c.g.p.seq(mc).unwrap().video[0].clips[0].id;
    c.g.p.clip_mut(mc, inner).unwrap().video.set(schemas::clip_video(), "position", [100.0, -40.0, 0.0, 0.0], None).unwrap();
    let out = flatten(&mut c.g.p, s, &[v]).unwrap();
    assert_eq!(c.g.c(out[0]).video.value(schemas::clip_video(), "position", Time::ZERO), [200.0, -80.0, 0.0, 0.0]);
    c.g.ok();
}
#[test]
fn flattening_keeps_speed() {
    let mut c = cams(AngleSound::Locked);
    let (v, _) = c.place();
    let s = c.g.s;
    set_speed(&mut c.g.p, s, v, 2.0, false, false, false, true).unwrap();
    let before = c.g.p.seq(s).unwrap().clone();
    let inner = c.g.p.seq(c.mc).unwrap().clone();
    let last = R24.to_frame(c.g.c(v).end()).min(200);
    flatten(&mut c.g.p, s, &[v]).unwrap();
    c.g.ok();
    let x = c.g.track("V1").clips[0].clone();
    assert_eq!((x.kind, x.speed, x.media), (ClipKind::Media, 2.0, c.m[0]));
    for n in 0..last {
        let t = f(n);
        let Some((_, o)) = before.video[0].at(t) else { continue };
        let Some((_, y)) = inner.video[0].at(o.source_time(t)) else { continue };
        let Some((_, x)) = c.g.track("V1").at(t) else { panic!("hole at {n}") };
        // the same frame of the recording: the inside shows whole frames of its own
        assert_eq!(R24.to_frame(x.source_time(t) + Time(64)), R24.to_frame(y.source_time(R24.snap_down(o.source_time(t) + Time(64))) + Time(64)), "{n}");
    }
}
/// Flattened at any speed, backwards and along ramps, of recordings that lie between the frames and whose clocks are corrected: the frames of the
/// recordings that were shown, where there are any.
#[test]
fn flattened_it_shows_the_same_frames() {
    struct Rng(u64);
    impl Rng {
        fn n(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
        fn secs(&mut self, from: f64, to: f64) -> Time {
            Time::from_secs(from + (to - from) * self.n(1 << 20) as f64 / (1u64 << 20) as f64)
        }
    }
    let mut r = Rng(11);
    let mut seen: std::collections::BTreeMap<&str, usize> = Default::default();
    let (mut exact, mut all) = (0, 0);
    for case in 0..400 {
        let mut g = Rig::new(R24);
        let m = [footage(&mut g.p, R24, 500, 1), footage(&mut g.p, R24, 150, 1), footage(&mut g.p, R24, 220, 1)];
        let clock = |r: &mut Rng| if r.n(2) == 0 { 1.0 } else { 1.0 + (r.n(120) as f64 - 60.0) * 1e-6 };
        let a = r.secs(0.0, 3.0);
        let b = r.secs(0.0, 2.0);
        let c = b + f(150) + r.secs(0.0, 1.5);
        let list = [angle("A", vec![rec(m[0], a, clock(&mut r))]), angle("B", vec![rec(m[1], b, clock(&mut r)), rec(m[2], c, clock(&mut r))])];
        let mc = make_multicam_of(&mut g.p, &list, &MulticamSpec { rate: Some(R24), ..Default::default() }).unwrap();
        let src = SourceSpec { kind: ClipKind::Multicam, sequence: mc, ..Default::default() };
        let s = g.s;
        let v = place(&mut g.p, s, &src, PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
        g.p.clip_mut(s, v).unwrap().angle = r.n(2) as u32;
        let what = match r.n(4) {
            0 => "at its own speed",
            k @ (1 | 2) => {
                let speed = [0.25, 0.37, 0.5, 1.5, 2.0, 3.3, 1.0][r.n(7) as usize];
                let ok = set_speed(&mut g.p, s, v, speed, k == 2, true, false, true).is_ok();
                if !ok { continue }
                if k == 2 { "backwards" } else { "at another speed" }
            }
            _ => {
                let mut t = Time::ZERO;
                let end = g.p.seq(mc).unwrap().duration().secs() - 0.1;
                let points = (0..2 + r.n(4)).map(|_| {
                    let x = RemapPoint { t, src: r.secs(0.0, end), interp: Interp::Linear, ..Default::default() };
                    t += r.secs(0.5, 6.0);
                    x
                }).collect();
                if set_remap(&mut g.p, s, v, points, true).is_err() { continue }
                "along a ramp"
            }
        };
        let before = g.p.seq(s).unwrap().clone();
        let inner = g.p.seq(mc).unwrap().clone();
        let o = before.clip(v).unwrap();
        let at = |q: &Sequence, t: Time| q.video[0].at(t).map(|(_, x)| (x.media, R24.to_frame(x.source_time(t))));
        let shown: Vec<_> = (R24.to_frame(o.start)..R24.to_frame(o.end())).map(|n| {
            let k = R24.to_frame(o.source_time(f(n)));
            inner.video[o.angle as usize].at(f(k)).map(|(_, y)| (y.media, R24.to_frame(y.source_time(f(k))), k))
        }).collect();
        // a corrected clock takes a frame more or less somewhere in between: of such a recording there may be one frame between them
        let steady = |m: Id| shown.iter().flatten().filter(|x| x.0 == m).map(|x| x.1 - x.2).collect::<std::collections::BTreeSet<_>>().len() == 1;
        if let Err(e) = flatten(&mut g.p, s, &[v]) {
            assert!(shown.iter().all(Option::is_none) && e.to_string().contains("recorded nothing here"), "{case} {what}: {e}");
            continue;
        }
        g.ok();
        let q = g.p.seq(s).unwrap().clone();
        all += shown.len();
        for (k, want) in shown.iter().enumerate() {
            let got = at(&q, o.start + f(k as i64));
            let far = match (got, want) {
                (Some(a), Some(b)) if a.0 == b.0 => (a.1 - b.1).abs(),
                (None, None) => 0,
                _ => 9,
            };
            let most = want.map_or(0, |w| !steady(w.0) as i64);
            assert!(far <= most, "{case} {what} x{} angle {}: frame {k} of {}: {got:?}, not {want:?}, ramp {:?}", o.speed, o.angle, shown.len(), o.remap.iter().map(|p| (p.t.secs(), p.src.secs())).collect::<Vec<_>>());
            exact += (most == 0) as usize;
        }
        // its points can be edited: they lie in the recording
        for x in &q.video[0].clips {
            let end = g.p.media[&x.media].info.duration;
            assert!(x.remap.iter().all(|p| p.src.0 >= 0 && p.src <= end + Time(64)), "{case} {what}: {:?}", x.remap);
        }
        *seen.entry(what).or_default() += 1;
        if q.video[0].clips.len() > 1 {
            *seen.entry("of several recordings").or_default() += 1;
        }
    }
    assert!(seen.values().all(|n| *n > 20) && seen.len() == 5, "{seen:?}");
    assert!(exact * 10 > all * 8, "{exact} of {all}");
}

// ------------------------------------------------------------------ takes
#[test]
fn takes_share_a_place() {
    let mut g = Rig::new(R24);
    let s = g.s;
    g.put(0, 0, 50);
    let (v, a) = g.put(50, 100, 200);
    g.put(150, 500, 550);
    let b = footage(&mut g.p, R24, 400, 1);
    let before = g.p.clone();
    graded(&mut g.p, s, v, 0.7);
    let i = add_take(&mut g.p, s, v, &range(b, R24, 40, 300), true).unwrap();
    assert_eq!((i, g.c(v).takes.len(), g.c(a).takes.len(), g.c(v).take), (1, 2, 2, 0));
    let first = g.p.clone();
    select_take(&mut g.p, s, v, 1, TakeLength::Keep).unwrap();
    assert_eq!((g.c(v).media, g.c(a).media, g.c(v).src_in, g.c(v).dur), (b, b, f(40), f(100)));
    assert!(g.c(v).grade.is_some() && g.c(v).link == g.c(a).link);
    g.ok();
    // cycling gives back what was there, byte for byte
    select_take(&mut g.p, s, v, 0, TakeLength::Keep).unwrap();
    assert_eq!((g.c(v).media, g.c(v).src_in, g.c(v).dur, g.c(v).key_origin), (before.seq(s).unwrap().clip(v).unwrap().media, f(100), f(100), Time::ZERO));
    select_take(&mut g.p, s, v, 1, TakeLength::Keep).unwrap();
    select_take(&mut g.p, s, v, 0, TakeLength::Keep).unwrap();
    assert_eq!(g.p.seq(s).unwrap().clip(v).unwrap().src_in, first.seq(s).unwrap().clip(v).unwrap().src_in);
    // what is trimmed from the place is trimmed from every take
    trim(&mut g.p, s, v, true, f(10), false, true).unwrap();
    select_take(&mut g.p, s, v, 1, TakeLength::Keep).unwrap();
    assert_eq!((g.c(v).start, g.c(v).src_in, g.c(v).dur), (f(60), f(50), f(90)));
    trim(&mut g.p, s, v, true, f(-10), false, true).unwrap();
    // its own length: what follows moves
    select_take(&mut g.p, s, v, 0, TakeLength::Keep).unwrap();
    g.is("V1 0-50@0 50-150@100 150-200@500 | A1 0-50@0 50-150@100 150-200@500");
    select_take(&mut g.p, s, v, 1, TakeLength::Ripple).unwrap();
    g.is("V1 0-50@0 50-150@40 150-200@500 | A1 0-50@0 50-150@40 150-200@500");
    g.ok();
}
#[test]
fn takes_of_another_length() {
    let mut g = Rig::new(R24);
    let s = g.s;
    let (v, a) = g.put(0, 100, 200);
    g.put(100, 500, 550);
    let (long, short) = (footage(&mut g.p, R24, 260, 1), footage(&mut g.p, R24, 30, 1));
    add_take(&mut g.p, s, v, &media(long), true).unwrap();
    add_take(&mut g.p, s, v, &media(short), true).unwrap();
    let before = g.p.clone();
    let e = select_take(&mut g.p, s, v, 2, TakeLength::Keep).unwrap_err().to_string();
    assert!(e.contains("too short for this place") && g.p.seq(s) == before.seq(s), "{e}");
    select_take(&mut g.p, s, v, 1, TakeLength::Ripple).unwrap();
    g.is("V1 0-260@0 260-310@500 | A1 0-260@0 260-310@500");
    select_take(&mut g.p, s, v, 2, TakeLength::Ripple).unwrap();
    g.is("V1 0-30@0 30-80@500 | A1 0-30@0 30-80@500");
    select_take(&mut g.p, s, v, 0, TakeLength::Ripple).unwrap();
    g.is("V1 0-100@100 100-150@500 | A1 0-100@100 100-150@500");
    // rate, remove, finalise
    rate_take(&mut g.p, s, v, 1, Some(4), Some("smile")).unwrap();
    assert!(rate_take(&mut g.p, s, v, 1, Some(9), None).is_err());
    assert_eq!((g.c(a).takes[1].rating, g.c(v).takes[1].note.as_str()), (4, "smile"));
    assert!(remove_take(&mut g.p, s, v, 0).unwrap_err().to_string().contains("in use"));
    remove_take(&mut g.p, s, v, 2).unwrap();
    select_take(&mut g.p, s, v, 1, TakeLength::Ripple).unwrap();
    assert_eq!(g.c(v).takes[1].rating, 4);
    finalise_takes(&mut g.p, s, v).unwrap();
    assert!(g.c(v).takes.is_empty() && g.c(a).takes.is_empty() && g.c(v).media == long);
    assert!(select_take(&mut g.p, s, v, 0, TakeLength::Keep).unwrap_err().to_string().contains("no takes"));
    g.ok();
    // no sound, no take for linked sound
    let mute = footage(&mut g.p, R24, 300, 0);
    assert!(add_take(&mut g.p, s, v, &media(mute), true).unwrap_err().to_string().contains("no sound"));
    add_take(&mut g.p, s, v, &media(mute), false).unwrap();
    select_take(&mut g.p, s, v, 1, TakeLength::Keep).unwrap();
    assert!(g.c(v).media == mute && g.c(a).media == long);
    // a take outlives its media in the list, but cannot be chosen
    let copied = copy_clips(&g.p, s, &[v]).unwrap();
    let mut other = Project { uuid: "other".into(), ..Default::default() };
    let t = new_sequence(&mut other, "T", R24, 1920, 1080, 1, 1).unwrap();
    let n = paste_clips(&mut other, t, &copied, Time::ZERO, PlaceMode::Overwrite, 0).unwrap()[0];
    let c = other.seq(t).unwrap().clip(n).unwrap().clone();
    assert!(c.takes.len() == 2 && c.all_media().all(|m| other.media.contains_key(&m)));
    assert!(pn_model::validate::validate(&other).is_empty());
}

// ------------------------------------------------------------------ external sound
#[test]
fn external_sound_is_laid_with_its_picture() {
    let mut g = Rig::new(R24);
    let (cam, wav) = (footage(&mut g.p, R24, 480, 1), song(&mut g.p, 60.0));
    let s = g.s;
    // the recorder began 3.21234 s before the camera
    let at = Time::from_secs(-3.21234);
    attach_sound(&mut g.p, cam, SyncedSound { media: wav, at, method: "waveform".into(), ..Default::default() }).unwrap();
    let x = place(&mut g.p, s, &range(cam, R24, 48, 240), PlaceMode::Overwrite, f(100), None, None, None).unwrap();
    g.ok();
    let (v, a) = (g.c(x.video[0]).clone(), g.c(x.audio[0]).clone());
    assert_eq!((x.audio.len(), a.media, a.start, a.dur, a.link), (1, wav, v.start, v.dur, v.link));
    assert_eq!(a.src_in, f(48) - at, "to the flick");
    // nudged by 5 ms for what is placed from now on
    nudge_synced(&mut g.p, cam, None, Time::from_secs(0.005)).unwrap();
    let x = place(&mut g.p, s, &range(cam, R24, 48, 240), PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    assert_eq!(g.c(x.audio[0]).src_in, f(48) - at - Time::from_secs(0.005));
    // beside the camera's own sound, from where it began
    detach_sound(&mut g.p, cam, None).unwrap();
    let late = Time::from_secs(1.00007);
    attach_sound(&mut g.p, cam, SyncedSound { media: wav, at: late, replace: false, ..Default::default() }).unwrap();
    let x = place(&mut g.p, s, &media(cam), PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    assert_eq!(x.audio.len(), 2);
    let (own, ext) = (g.c(x.audio[0]).clone(), g.c(x.audio[1]).clone());
    assert_eq!((own.media, ext.media, ext.start - own.start, ext.src_in), (cam, wav, late, Time::ZERO));
    assert_eq!(ext.end(), own.end());
    g.ok();
    assert!(detach_sound(&mut g.p, cam, Some(cam)).is_err());
    assert!(attach_sound(&mut g.p, wav, SyncedSound { media: cam, ..Default::default() }).is_err(), "it has no picture");
}

// ------------------------------------------------------------------ in sync on a timeline
#[test]
fn clips_move_or_slip_into_sync() {
    let mut g = Rig::new(R24);
    let s = g.s;
    let cam = g.put(100, 0, 200);
    let wav = song(&mut g.p, 60.0);
    let au = g.tid("A2");
    let x = place(&mut g.p, s, &SourceSpec { media: wav, src_in: Some(Time::from_secs(2.0)), src_out: Some(Time::from_secs(7.0)), ..Default::default() }, PlaceMode::Overwrite, f(300), None, Some(au), None).unwrap().audio[0];
    let want = f(100) + Time::from_secs(1.0123);
    let before = g.p.clone();
    align_clips(&mut g.p, s, &[(x, want)], false).unwrap();
    g.ok();
    let c = g.c(x).clone();
    // its content is where it belongs to the flick, whatever the frame grid
    assert_eq!(want - c.start, Time::from_secs(2.0) - c.src_in);
    assert!((c.start - want).abs() <= R24.frame_dur() && R24.snap(c.start) == c.start);
    g.p = before.clone();
    align_clips(&mut g.p, s, &[(x, f(300) - Time::from_secs(0.5))], true).unwrap();
    assert_eq!((g.c(x).start, g.c(x).src_in), (f(300), Time::from_secs(2.5)));
    g.p = before.clone();
    // not over something else, not before the start, and then nothing happened
    let e = align_clips(&mut g.p, s, &[(cam.1, f(300))], false);
    assert!(e.is_ok(), "A1 is free there");
    g.p = before.clone();
    g.put_on(0, 300, 340, "V2", "A2");
    let held = g.p.clone();
    let e = align_clips(&mut g.p, s, &[(x, f(10))], false).unwrap_err().to_string();
    assert!(e.contains("make room") && g.p == held, "{e}");
    assert!(align_clips(&mut g.p, s, &[(x, -f(10))], false).unwrap_err().to_string().contains("before the start"));
}
#[test]
fn a_pass_is_one_step() {
    let mut c = cams(AngleSound::Locked);
    let (v, _) = c.place();
    let s = c.g.s;
    let doc = Document::new(c.g.p.clone());
    let held = doc.snapshot();
    let press = |t: i64, a: u32, key: &str| doc.edit("Switch angle", key, |p| switch_angles(p, s, v, &[(f(t), a)], Switch::Picture, true)).unwrap();
    for (k, t) in [30, 70, 110, 150].into_iter().enumerate() {
        press(t, 1 + (k as u32 & 1), "pass:1");
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    assert_eq!(doc.snapshot().seq(s).unwrap().video[0].clips.len(), 5);
    press(200, 0, "pass:2");
    doc.undo();
    assert_eq!(doc.snapshot().seq(s).unwrap().video[0].clips.len(), 5, "another pass is another step");
    doc.undo();
    assert_eq!(doc.snapshot(), held, "the whole pass, byte for byte");
}
