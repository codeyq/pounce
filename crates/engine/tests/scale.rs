//! Very large projects: 10,000 clips on twelve tracks, 500 media items, 40 timelines. What a person does all the time stays immediate; the numbers are
//! printed, and the limits are what a person would notice (a test machine is busy: they are far above what is measured on a quiet one).
use pn_base::*;
use pn_engine::Engine;
use pn_engine::cache::survey;
use pn_engine::overview::Strip;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;
use std::time::Instant;

const R: FrameRate = FrameRate::new(60, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn project(clips: usize, media: usize, timelines: usize) -> Project {
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let ids: Vec<Id> = (0..media)
        .map(|i| {
            let v = VideoStream {
                codec: "hevc".into(),
                width: 3840,
                height: 2160,
                coded_w: 3840,
                coded_h: 2160,
                par: 1.0,
                rate: R,
                frames: 36_000,
                duration: f(36_000),
                bit_depth: 10,
                chroma: 420,
                ..Default::default()
            };
            let info = MediaInfo {
                container: "mp4".into(),
                duration: f(36_000),
                file_size: 1 << 30,
                fingerprint: 1 + i as u64,
                video: vec![v],
                color_space: "slog3-sgamut3cine".into(),
                range_hint: -1,
                ..Default::default()
            };
            p.add_media(MediaItem { name: format!("C{i:04}"), path: format!("/no/such/volume/C{i:04}.MP4"), info, ..Default::default() })
        })
        .collect();
    let mut grade = Grade::default();
    for k in 1..=4 {
        let mut n = Node { id: k, inputs: vec![k - 1], ..Default::default() };
        n.params.set_f(schemas::node(), "exposure", 0.1 * k as f32).unwrap();
        grade.nodes.push(n);
    }
    grade.output = 4;
    let mut n = 0;
    for t in 0..timelines {
        let many = if t == 0 { clips } else { 20 };
        let tracks = if t == 0 { 8 } else { 2 };
        let mut video = vec![];
        for k in 0..tracks {
            let per = many / tracks;
            let clips = (0..per)
                .map(|i| {
                    n += 1;
                    let c = Clip {
                        id: p.new_id(),
                        media: ids[n * 7 % ids.len()],
                        name: format!("shot {n}"),
                        start: f((i * 90 + k * 13) as i64),
                        dur: f(90),
                        src_in: f((n * 31 % 20_000) as i64),
                        grade: Some(Arc::new(grade.clone())),
                        ..Default::default()
                    };
                    Arc::new(c)
                })
                .collect();
            video.push(Arc::new(Track { id: p.new_id(), clips, ..Default::default() }));
        }
        let id = p.add_sequence(Sequence { name: format!("T{t}"), rate: R, video, ..Default::default() });
        if t == 0 {
            p.active_sequence = id;
        }
    }
    p
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}
#[test]
fn ten_thousand_clips() {
    let d = std::env::temp_dir().join(format!("pn-scale-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join("big.pounce");
    let p = project(10_000, 500, 40);
    let clips: usize = p.sequences.values().flat_map(|s| &s.video).map(|t| t.clips.len()).sum();
    let e = Engine::with(Document::new(p));
    let t = Instant::now();
    e.doc.save(Some(&file)).unwrap();
    let save = ms(t);
    let size = std::fs::metadata(&file).unwrap().len();
    e.shutdown(false);
    let e = Engine::new();
    let t = Instant::now();
    e.doc.open(&file).unwrap();
    let open = ms(t);
    let s = e.active().unwrap();
    let id = s.video[3].clips[600].id;
    // edits as a drag makes them, and as commands do
    let mut edits: Vec<f64> = (0..60)
        .map(|i| {
            let t = Instant::now();
            e.doc.edit("x", "", |p| p.clip_mut(s.id, id)?.video.set_f(schemas::clip_video(), "rotation", i as f32 + 0.5)).unwrap();
            ms(t)
        })
        .collect();
    edits.sort_by(f64::total_cmp);
    let t = Instant::now();
    for _ in 0..40 {
        let _ = e.doc.undo();
    }
    let undo = ms(t) / 40.0;
    // what playback and the ruler ask for
    let (p, s) = (e.project(), e.active().unwrap());
    let n = s.frame_count();
    let o = RenderOpts::new(1920, 1080);
    let t = Instant::now();
    for i in 0..2000 {
        let plan = Plan::build(&p, &s, s.rate.from_frame(i * 7919 % n), &o);
        // media that is not there has no pictures to keep
        assert!(plan.identity().is_ok() || plan.items.is_empty() || p.media.values().any(|m| m.offline));
    }
    let frame = ms(t) / 2000.0 * 1000.0;
    let t = Instant::now();
    let pieces = survey::pieces(&s);
    let cut = ms(t);
    let t = Instant::now();
    let strip = Strip::new(&s, 1800);
    let whole = ms(t);
    let mut q = (*s).clone();
    Arc::make_mut(&mut Arc::make_mut(&mut q.video[0]).clips[10]).label = LabelColor::Blue;
    let q = Arc::new(q);
    let t = Instant::now();
    let strip = strip.update(&q, 1800);
    let again = ms(t);
    assert_eq!(strip.rows.len(), 8);
    let t = Instant::now();
    let st = e.cache.status_now(&s);
    let look = ms(t);
    let median = edits[edits.len() / 2];
    eprintln!(
        "{clips} clips, {} media, {} timelines, {:.1} MB: save {save:.0} ms, open {open:.0} ms, edit {median:.3} ms (longest {:.3}), undo {undo:.3} ms, plan and identity {frame:.1} us, {} pieces in {cut:.1} ms, overview {whole:.1} ms and {again:.2} ms after an edit, survey {look:.0} ms ({} unmeasured)",
        p.media.len(),
        p.sequences.len(),
        size as f64 / 1e6,
        edits[edits.len() - 1],
        pieces.len(),
        st.unmeasured
    );
    assert!(open < 2000.0 && save < 2000.0, "open {open}, save {save}");
    assert!(median < 8.0, "edit {median}");
    assert!(undo < 8.0 && frame < 1000.0 && cut < 200.0 && whole < 200.0 && look < 4000.0);
    e.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
