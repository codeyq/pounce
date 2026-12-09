//! What an edit that moves clips costs in a large film : a tool, and nothing in it knows of what is written down, so that it runs on a tree of before as well.
use pn_base::*;
use pn_model::edit as ed;
use pn_model::*;
use std::sync::Arc;
use std::time::Instant;

/// Instructions that the calling thread has carried out.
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
#[test]
#[ignore = "a tool: cargo test --release"]
fn what_an_edit_costs() {
    let (mut p, n) = (Project::default(), 10_000);
    let v = VideoStream { codec: "hevc".into(), width: 3840, height: 2160, rate: FrameRate::new(25, 1), frames: 1500, par: 1.0, duration: Time::SECOND * 60, ..Default::default() };
    let m = p.add_media(MediaItem { name: "C".into(), path: "/nowhere/c.mov".into(), info: MediaInfo { container: "mov".into(), video: vec![v], duration: Time::SECOND * 60, ..Default::default() }, offline: true, ..Default::default() });
    let video = (0..8)
        .map(|t| {
            let clips = (0..n / 8).map(|i| Arc::new(Clip { id: p.new_id(), media: m, name: format!("{t} {i}"), start: Time::SECOND * (2 * i as i64), dur: Time::SECOND, src_in: Time::SECOND * 5, ..Default::default() })).collect();
            Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() })
        })
        .collect();
    let q = p.add_sequence(Sequence { name: "Film".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video, ..Default::default() });
    p.active_sequence = q;
    let id = |t: usize, i: usize| p.seq(q).unwrap().video[t].clips[i].id;
    let (first, middle, last) = (id(0, 0), id(0, n / 16), id(3, n / 8 - 1));
    let many: Vec<Id> = (0..n / 8).map(|i| id(5, i)).collect();
    let d = Document::new(p.clone());
    let fr = |n: i64| FrameRate::new(25, 1).from_frame(n);
    let one = |what: &str, f: &dyn Fn(&mut Project, i64) -> Result<()>| {
        let (mut t, mut k) = (vec![], vec![]);
        for i in 0..31 {
            let (a, b) = (Instant::now(), instructions());
            d.edit("edit", "", |p| f(p, i)).unwrap();
            t.push(a.elapsed().as_secs_f64() * 1e3);
            k.push((instructions() - b) as f64 / 1e6)
        }
        t.sort_by(f64::total_cmp);
        k.sort_by(f64::total_cmp);
        println!("{what}: {:.2} ms (the least {:.2}), {:.2} million instructions", t[15], t[0], k[15]);
    };
    let way = |i: i64| if i % 2 == 0 { 1 } else { -1 };
    one("a parameter", &|p, i| p.clip_mut(q, first)?.video.set_f(schemas::clip_video(), "opacity", 10.0 + i as f32));
    one("a ripple of all", &|p, i| ed::trim(p, q, first, false, fr(-way(i)), true, true).map(drop));
    one("a ripple of half", &|p, i| ed::trim(p, q, middle, false, fr(-way(i)), true, true).map(drop));
    one("a move of one", &|p, i| ed::move_clips(p, q, &[last], fr(way(i)), 0, ed::PlaceMode::Overwrite, false, true).map(drop));
    one("a move of 1,250", &|p, i| ed::move_clips(p, q, &many, fr(way(i)), 0, ed::PlaceMode::Overwrite, false, true).map(drop));
    // (from here on a hand has moved every clip)
    d.edit("all", "", |p| { let all: Vec<Id> = p.seq(q).unwrap().tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).collect(); ed::move_clips(p, q, &all, fr(3), 0, ed::PlaceMode::Overwrite, false, true).map(drop) }).unwrap();
    one("then a ripple of all", &|p, i| ed::trim(p, q, first, false, fr(-way(i)), true, true).map(drop));
    one("then a move of one", &|p, i| ed::move_clips(p, q, &[last], fr(way(i)), 0, ed::PlaceMode::Overwrite, false, true).map(drop));
    let (a, t) = (Instant::now(), serialize::project_bytes(&d.snapshot(), None).unwrap());
    println!("the file: {} bytes, written in {:.1} ms", t.len(), a.elapsed().as_secs_f64() * 1e3);
}
