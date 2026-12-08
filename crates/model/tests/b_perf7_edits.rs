//! What an edit of one clip costs in a large film: the clips that it does not touch are not looked at one by one . Counted, not timed.
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

/// Instructions that the calling thread has carried out (the counters of the processor, which do not move when another process takes the core).
fn instructions() -> u64 {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Level {
        instructions: u64,
        rest: [u64; 4],
    }
    unsafe extern "C" {
        fn thread_selfcounts(kind: u32, buf: *mut std::ffi::c_void, size: usize) -> std::ffi::c_int;
    }
    let mut l = [Level::default(); 2];
    // SAFETY: two records of the layout of `thsc_time_energy_cpi` (kind 6), as the kernel fills them; it checks the size.
    let r = unsafe { thread_selfcounts(6, l.as_mut_ptr().cast(), size_of_val(&l)) };
    if r == 0 { l.iter().map(|x| x.instructions).sum() } else { 0 }
}
/// The fewest of some runs.
fn cost(mut f: impl FnMut(usize)) -> u64 {
    (0..9).map(|k| { let t = instructions(); f(k); instructions() - t }).min().unwrap_or(0)
}
fn recording(p: &mut Project, i: usize) -> Id {
    let v = VideoStream { codec: "hevc".into(), width: 3840, height: 2160, rate: FrameRate::new(25, 1), frames: 1500, par: 1.0, duration: Time::SECOND * 60, ..Default::default() };
    let info = MediaInfo { container: "mov".into(), video: vec![v], duration: Time::SECOND * 60, ..Default::default() };
    p.add_media(MediaItem { name: format!("C{i}"), path: format!("/nowhere/{i}.mov"), info, offline: true, ..Default::default() })
}
fn photo(p: &mut Project, i: usize) -> Id {
    let info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
    p.add_media(MediaItem { name: format!("P{i}"), path: format!("/nowhere/{i}.jpg"), info, offline: true, ..Default::default() })
}
/// A film of `n` clips of a second on eight tracks, one after another.
fn film(n: usize, media: fn(&mut Project, usize) -> Id, files: usize) -> (Document, Id, Id) {
    let mut p = Project::default();
    let m: Vec<Id> = (0..files).map(|i| media(&mut p, i)).collect();
    let video = (0..8)
        .map(|t| {
            let clips = (0..n / 8).map(|i| Arc::new(Clip { id: p.new_id(), media: m[(t + 8 * i) % m.len()], name: format!("{t} {i}"), start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })).collect();
            Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() })
        })
        .collect();
    let q = p.add_sequence(Sequence { name: "Film".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video, ..Default::default() });
    p.active_sequence = q;
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    // (the first of its track: what is found by going through the track is found at once)
    let c = p.seq(q).unwrap().video[0].clips[0].id;
    (Document::new(p), q, c)
}
fn opacity(d: &Document, q: Id, c: Id, k: usize) {
    d.edit("opacity", "", |p| p.clip_mut(q, c)?.video.set_f(schemas::clip_video(), "opacity", 10.0 + k as f32)).unwrap();
}
#[test]
#[cfg_attr(debug_assertions, ignore = "a debug build checks the whole project after every edit: cargo test --release")]
fn an_edit_costs_little_for_each_clip_that_it_leaves_alone() {
    let (small, large) = (film(1_600, recording, 200), film(33_600, recording, 200));
    let of = |f: &(Document, Id, Id)| cost(|k| opacity(&f.0, f.1, f.2, k));
    let (a, b) = (of(&small), of(&large));
    let each = (b - a) as f64 / 32_000.0;
    println!("an edit of one clip: {a} instructions of 1,600, {b} of 33,600: {each:.1} for each more");
    assert!(each < 45.0, "{each:.1} instructions for each clip that is not touched");
}
/// Photos in a film were looked for in the timeline of before, one by one, after every edit of it.
#[test]
#[cfg(debug_assertions)]
fn a_film_of_photos_is_not_searched_for_each_of_them() {
    let (d, q, c) = film(4_000, photo, 4_000);
    opacity(&d, q, c, 0);
    let before = searched();
    opacity(&d, q, c, 1);
    let n = searched() - before;
    assert!(n < 100, "{n} clips were looked at");
}
/// What is looked at is what was looked at: a photo that comes into a film comes as it is developed, wherever in the film it comes to lie, and one that was there before stays as it is.
#[test]
fn photos_come_into_a_film_as_they_are_developed() {
    let (d, q, _) = film(80, photo, 80);
    let (m, grade) = {
        let p = d.snapshot();
        let m: Vec<Id> = p.media.keys().copied().collect();
        (m, Grade { output: 900_001, nodes: vec![Node { id: 900_001, inputs: vec![0], ..Default::default() }], ..Default::default() })
    };
    // all of them are in an album, developed
    d.edit("album", "", |p| {
        let clips = m.iter().enumerate().map(|(i, m)| {
            let mut g = grade.clone();
            g.nodes[0].id = p.new_id();
            g.output = g.nodes[0].id;
            g.nodes[0].params.set_f(schemas::node(), "exposure", 0.5).unwrap();
            Arc::new(Clip { id: p.new_id(), media: *m, name: format!("P{m}"), start: Time::SECOND * i as i64, dur: Time::SECOND, grade: Some(Arc::new(g)), ..Default::default() })
        }).collect();
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
        p.add_sequence(Sequence { name: "All".into(), width: 1920, height: 1080, album: true, video: vec![t], ..Default::default() });
        Ok(())
    })
    .unwrap();
    let graded = |p: &Project, t: usize| p.seq(q).unwrap().video[t].clips.iter().map(|c| c.grade.is_some()).collect::<Vec<_>>();
    assert!((0..8).all(|t| graded(&d.snapshot(), t).iter().all(|g| !g)), "those that were there before are as they were");
    // one before all others of a track, one between them, one behind them, one on a track of its own; and one goes from a track to another
    let put = |p: &mut Project, t: usize, at: usize, start: i64| -> Result<()> {
        let c = Clip { id: p.new_id(), media: m[at], name: "new".into(), start: Time::SECOND * start, dur: Time::SECOND, ..Default::default() };
        let t = Arc::make_mut(&mut p.seq_mut(q)?.video[t]);
        let i = t.clips.partition_point(|k| k.start < c.start);
        t.clips.insert(i, Arc::new(c));
        Ok(())
    };
    d.edit("put", "", |p| {
        let s = p.seq_mut(q)?;
        for t in 0..3 {
            let t = Arc::make_mut(&mut s.video[t]);
            t.clips.iter_mut().for_each(|c| { let c = Arc::make_mut(c); c.start = c.start * 2 + Time::SECOND });
        }
        put(p, 0, 0, 0)?;
        put(p, 1, 1, 10)?;
        put(p, 2, 2, 30)?;
        let s = p.seq_mut(q)?;
        let moved = Arc::make_mut(&mut s.video[7]).clips.pop().unwrap();
        let mut moved = (*moved).clone();
        moved.start = Time::SECOND * 40;
        Arc::make_mut(&mut s.video[6]).clips.push(Arc::new(moved));
        let id = p.new_id();
        p.seq_mut(q)?.video.push(Arc::new(Track { id, kind: TrackKind::Video, ..Default::default() }));
        put(p, 8, 3, 5)
    })
    .unwrap();
    let p = d.snapshot();
    let new: Vec<(usize, usize)> = (0..9).flat_map(|t| graded(&p, t).into_iter().enumerate().filter(|x| x.1).map(move |x| (t, x.0)).collect::<Vec<_>>()).collect();
    assert_eq!(new, [(0, 0), (1, 5), (2, 10), (8, 0)], "those that came, and no others");
    assert!(new.iter().all(|(t, i)| p.seq(q).unwrap().video[*t].clips[*i].name == "new"));
}
/// Whoever asks for all clips of a film, one after the other, goes along its tracks: the next one is found where it is. (A slider of all that are selected, an agent's batch.)
#[test]
#[cfg(debug_assertions)]
fn clips_one_after_the_other_are_not_searched_for() {
    let (d, q, _) = film(16_000, recording, 20);
    let mut s = (**d.snapshot().seq(q).unwrap()).clone();
    // four tracks of pictures, four of sound
    s.audio = s.video.split_off(4);
    let along: Vec<Id> = s.tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
    // a picture and its sound in turn
    let pairs: Vec<Id> = (0..4).flat_map(|t| (0..2_000).flat_map(|i| [s.video[t].clips[i].id, s.audio[t].clips[i].id]).collect::<Vec<_>>()).collect();
    for (what, ids) in [("along the tracks", &along), ("in turn", &pairs)] {
        let before = searched();
        for id in ids {
            assert_eq!(s.clip(*id).unwrap().id, *id);
            // (and to change it)
            s.clip_mut(*id).unwrap().enabled = true
        }
        let n = searched() - before;
        assert!(n < 10 * 16_000, "{what}: {n} clips were looked at for {}", ids.len());
    }
    // it is the clip that it was, also where others came in between and went
    let gone = Arc::make_mut(&mut s.video[1]).clips.remove(700);
    Arc::make_mut(&mut s.audio[2]).clips.swap(3, 4);
    let all: Vec<(Id, Id, usize)> = s.tracks().flat_map(|t| t.clips.iter().enumerate().map(|(i, c)| (c.id, t.id, i)).collect::<Vec<_>>()).collect();
    for (id, track, i) in all.iter().step_by(3).chain(&all[2_000..5_000]) {
        let f = s.find(*id).unwrap();
        assert_eq!((f.2.id, f.0.id, f.1), (*id, *track, *i));
    }
    assert!(s.find(gone.id).is_none());
}
