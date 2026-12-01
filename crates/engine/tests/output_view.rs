//! The viewer on Deliver shows what a job writes: shape, bars, cut edges, colour transform, burned-in subtitles and timecode (4.9).
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, Fit, Kind};
use pn_engine::playback::ViewSettings;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
fn project() -> Project {
    let mut p = Project::default();
    let bars = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: R.from_frame(100), name: "bars".into(), ..Default::default() };
    let mut words = Clip { id: p.new_id(), kind: ClipKind::Title, dur: R.from_frame(100), name: "words".into(), ..Default::default() };
    words.gen_params.set_text("text", "SUBTITLE");
    let v = Track { id: p.new_id(), clips: vec![Arc::new(bars)], ..Default::default() };
    let s = Track { id: p.new_id(), kind: TrackKind::Subtitle, clips: vec![Arc::new(words)], ..Default::default() };
    let mut q = Sequence { rate: R, width: 1280, height: 720, video: vec![Arc::new(v)], ..Default::default() };
    q.subs.push(Arc::new(s));
    p.add_sequence(q);
    p
}
/// What the job writes for frame 30.
fn written(e: &Arc<Engine>, name: &str, set: &ExportSettings) -> Image {
    let path = format!("{}/output-{}-{name}.png", env!("CARGO_TARGET_TMPDIR"), std::process::id());
    let id = e.exporter.add(0, &path, set.clone(), Some((R.from_frame(30), R.from_frame(31)))).unwrap();
    let st = e.exporter.wait(id, Duration::from_secs(60)).expect("a status");
    assert!(st.error.is_empty(), "{name}: {}", st.error);
    pn_media::load_image(std::path::Path::new(&path)).unwrap()
}
/// What the viewer shows there.
fn shown(e: &Arc<Engine>, job: Option<Arc<ExportSettings>>, w: u32, h: u32) -> (Image, String, f32) {
    let pb = &e.playback;
    pb.set_view(ViewSettings { w, h, job, quality: pn_render::Quality::High, ..ViewSettings::default() });
    pb.seek(R.from_frame(30), false);
    let t = Instant::now();
    loop {
        // the picture that was made for these settings, and nothing of it missing
        if let Some(f) = pb.current().filter(|f| f.frame == 30 && (f.tex.width(), f.tex.height()) == (w, h) && f.complete) {
            let one = f.serial;
            std::thread::sleep(Duration::from_millis(250));
            if pb.current().is_some_and(|f| f.serial == one) {
                let img = pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap();
                return (img, f.out_space.clone(), f.peak);
            }
        }
        assert!(t.elapsed() < Duration::from_secs(60), "the picture never came: {:?}", pb.error());
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// Share of the pixels that are clearly different.
fn differ(a: &Image, b: &Image) -> f64 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let off = a.px.iter().zip(&b.px).filter(|(x, y)| (0..3).any(|i| (x[i].clamp(0.0, 1.0) - y[i].clamp(0.0, 1.0)).abs() > 0.02)).count();
    off as f64 / a.px.len() as f64
}
#[test]
fn the_viewer_shows_what_the_job_writes() {
    let e = Engine::with(Document::new(project()));
    e.sound.set_silent();
    let still = ExportSettings { kind: Kind::Still, image_format: ImageFormat::Png16, ..Default::default() };
    let jobs = [
        ("bars", ExportSettings { width: 540, height: 960, ..still.clone() }),
        ("cut", ExportSettings { width: 480, height: 480, fit: Fit::Fill, ..still.clone() }),
        ("stretched", ExportSettings { width: 480, height: 480, fit: Fit::Stretch, ..still.clone() }),
        ("inside", ExportSettings { width: 600, height: 600, fit: Fit::Inside, ..still.clone() }),
        ("pq", ExportSettings { width: 640, height: 360, color_space: "pq".into(), peak_nits: 1000.0, ..still.clone() }),
        ("hlg", ExportSettings { width: 640, height: 360, color_space: "hlg".into(), peak_nits: 1000.0, ..still.clone() }),
        ("burned", ExportSettings { width: 640, height: 360, burn_timecode: true, burn_subtitles: true, ..still.clone() }),
        ("words", ExportSettings { width: 640, height: 360, burn_subtitles: true, ..still.clone() }),
        ("no_words", ExportSettings { width: 640, height: 360, burn_subtitles: false, ..still.clone() }),
        ("all", ExportSettings { width: 540, height: 960, color_space: "pq".into(), peak_nits: 600.0, burn_timecode: true, burn_subtitles: true, ..still.clone() }),
    ];
    let p = e.doc.snapshot();
    let q = p.active().unwrap();
    let mut pictures = vec![];
    for (name, set) in &jobs {
        let (w, h) = set.frame_size(q);
        let file = written(&e, name, set);
        assert_eq!((file.w, file.h), (w, h), "{name}");
        let (view, space, peak) = shown(&e, Some(Arc::new(set.clone())), w, h);
        let d = differ(&file, &view);
        println!("{name}: {:.4} %", d * 100.0);
        // a burned-in timecode is 0.5 % of the picture
        assert!(d < 0.001, "{name}: {:.3} % of the pixels are not what is written", d * 100.0);
        assert_eq!(space, if set.color_space.is_empty() { p.color.output.clone() } else { set.color_space.clone() });
        if !set.color_space.is_empty() {
            assert_eq!(peak, set.peak_nits, "{name}");
        }
        pictures.push((*name, view));
    }
    // the comparison sees each of these settings
    let of = |n: &str| &pictures.iter().find(|x| x.0 == n).unwrap().1;
    for (a, b) in [("pq", "hlg"), ("pq", "no_words"), ("burned", "words"), ("words", "no_words"), ("cut", "stretched"), ("bars", "all")] {
        let d = differ(of(a), of(b));
        println!("{a} and {b}: {:.4} %", d * 100.0);
        assert!(d > 0.001, "{a} and {b} look the same");
    }
    // without a job the timeline as it is
    let (plain, space, _) = shown(&e, None, 640, 360);
    assert_eq!(space, p.color.output);
    assert!(differ(&plain, of("pq")) > 0.1);
}
#[test]
fn the_timecode_runs_while_the_output_is_played() {
    let e = Engine::with(Document::new(project()));
    e.sound.set_silent();
    let set = Arc::new(ExportSettings { width: 640, height: 360, burn_timecode: true, ..Default::default() });
    let (a, ..) = shown(&e, Some(set.clone()), 640, 360);
    let pb = &e.playback;
    pb.play(1.0);
    let t = Instant::now();
    while !pb.current().is_some_and(|f| f.frame > 45) {
        assert!(t.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(5));
    }
    let f = pb.current().unwrap();
    pb.pause();
    let b = pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap();
    let box_ = |i: &Image| -> Vec<[f32; 4]> { (320..360).flat_map(|y| (220..420).map(move |x| (x, y))).map(|(x, y)| i.px[(y * i.w + x) as usize]).collect() };
    let off = box_(&a).iter().zip(&box_(&b)).filter(|(x, y)| (x[0] - y[0]).abs() > 0.1).count();
    assert!(off > 20, "the digits have changed: {off}");
}
/// play-fullscreen: the output of a node is the picture of its grade as if it ended there: of a clip, before and after the clips of a group, of the timeline; whatever
/// comes behind it in other grades goes on. Nothing of the project changes, and without it everything is there again.
#[test]
fn the_output_of_a_node_is_shown() {
    let mut p = project();
    let sid = p.active_sequence;
    let chain = |p: &mut Project, values: &[(&str, f32)]| -> Arc<Grade> {
        let mut nodes: Vec<Node> = vec![];
        for (k, v) in values {
            let mut n = Node { id: p.new_id(), inputs: vec![nodes.last().map_or(0, |n: &Node| n.id)], ..Default::default() };
            n.params.set_f(schemas::node(), k, *v).unwrap();
            nodes.push(n);
        }
        Arc::new(Grade { output: nodes.last().unwrap().id, nodes, ..Default::default() })
    };
    let own = chain(&mut p, &[("exposure", -0.6), ("saturation", 0.3), ("exposure", 0.8)]);
    let (pre, post) = (chain(&mut p, &[("contrast", 1.4), ("exposure", 0.4)]), chain(&mut p, &[("saturation", 1.8), ("exposure", -0.5)]));
    let all = chain(&mut p, &[("exposure", 0.3), ("contrast", 0.6)]);
    let group = p.new_id();
    p.groups.push(GradeGroup { id: group, name: "G".into(), pre: Some(pre.clone()), post: Some(post.clone()), ..Default::default() });
    let clip = p.seq(sid).unwrap().video[0].clips[0].id;
    let c = p.clip_mut(sid, clip).unwrap();
    (c.grade, c.group) = (Some(own.clone()), group);
    p.seq_mut(sid).unwrap().grade = Some(all.clone());
    let e = Engine::with(Document::new(p.clone()));
    e.sound.set_silent();
    // a grade cut off behind a node
    let cut = |g: &Arc<Grade>, n: usize| {
        let mut g = Grade::clone(g);
        g.nodes.truncate(n + 1);
        g.output = g.nodes[n].id;
        Some(Arc::new(g))
    };
    let (w, h) = (640, 360);
    let (full, ..) = shown(&e, None, w, h);
    let mut seen = vec![full.clone()];
    for (owner, what, g, n) in [(clip, 0, &own, 0), (clip, 0, &own, 1), (group, 1, &pre, 0), (group, 2, &post, 0), (sid, 3, &all, 0), (clip, 0, &own, 2)] {
        let mut q = p.clone();
        match what {
            0 => q.clip_mut(sid, clip).unwrap().grade = cut(g, n),
            1 => q.groups[0].pre = cut(g, n),
            2 => q.groups[0].post = cut(g, n),
            _ => q.seq_mut(sid).unwrap().grade = cut(g, n),
        }
        let other = Engine::with(Document::new(q));
        other.sound.set_silent();
        let (want, ..) = shown(&other, None, w, h);
        let pb = &e.playback;
        let rev = e.doc.revision();
        let t = Instant::now();
        pb.set_view(ViewSettings { w, h, quality: pn_render::Quality::High, upto: Some((owner, g.nodes[n].id)), ..ViewSettings::default() });
        while !pb.settled() {
            assert!(t.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(3));
        }
        let f = pb.current().unwrap();
        let got = pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap();
        assert!(differ(&got, &want) == 0.0, "owner {owner}, node {n}: {}", differ(&got, &want));
        let last = n + 1 == g.nodes.len();
        assert_eq!(differ(&got, &full) < 0.001, last, "node {n}: the last one is the whole grade");
        assert_eq!(e.doc.revision(), rev);
        if !last {
            assert!(seen.iter().all(|s| differ(s, &got) > 0.05), "another picture for every node");
            seen.push(got);
        }
        // (nothing of it is kept as the picture of the timeline)
        assert!(f.kept.is_none());
    }
    // a node that is gone: the whole picture
    let t = Instant::now();
    e.playback.set_view(ViewSettings { w, h, quality: pn_render::Quality::High, upto: Some((clip, 999_999)), ..ViewSettings::default() });
    while !e.playback.settled() {
        assert!(t.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(3));
    }
    let f = e.playback.current().unwrap();
    assert!(differ(&pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap(), &full) == 0.0);
    assert!(differ(&shown(&e, None, w, h).0, &full) == 0.0);
}
