//! `ui-perf`, on a quiet Mac and in release : `cargo test --release -p pn-views --test session_perf -- --ignored --nocapture`.
//! A scripted session with 2,000 clips while a timeline plays: what the main thread takes for every frame of the window, building and encoding it.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Event, Headless, Lang, Phase, Ui, vec2};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
struct T {
    sh: Shell,
    hl: Headless,
    /// What was done, and the milliseconds of every frame meanwhile: what went by, and what of it the thread had a processor; the shaders it waited for.
    took: Vec<(&'static str, f64, f64, Vec<String>)>,
    _home: pn_base::Home,
}
impl T {
    /// One frame at 120 Hz: its main thread time, and what is left of it is slept.
    fn frame(&mut self, what: &'static str) {
        let (t, worked, made) = (Instant::now(), pn_base::sys::thread_cpu(), pn_gpu::made_here());
        let T { sh, hl, .. } = self;
        hl.step(1.0 / 120.0, &mut |ui: &mut Ui| sh.ui(ui));
        let (encode, _) = hl.render_timed(pn_gpu::fmt::BGR10A2).unwrap();
        let worked = pn_base::sys::thread_cpu().saturating_sub(worked).as_secs_f64() * 1e3;
        self.took.push((what, self.hl.cpu_ms + encode, worked, pn_gpu::made_here_since(made)));
        std::thread::sleep(Duration::from_micros(8333).saturating_sub(t.elapsed()));
    }
    fn frames(&mut self, what: &'static str, n: usize) {
        for _ in 0..n {
            self.frame(what)
        }
    }
    fn run(&mut self, what: &'static str, cmd: &str) {
        self.hl.ui.run(cmd);
        self.frames(what, 6);
    }
    fn node(&self, path: &str) -> Option<Rect> {
        self.hl.tree().find(path).map(|n| n.rect)
    }
}
/// A window with 2,000 clips on eight tracks: two seconds each, most of them from a film.
fn window() -> T {
    // as the main thread of the application
    pn_base::sys::set_thread_qos(pn_base::sys::Qos::UserInteractive);
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    let _home = pn_base::Home::new();
    let film = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/counter-25.mp4");
    let mut p = Project { uuid: new_uuid(), next_id: 50_000, ..Default::default() };
    let mut media = 0;
    if film.exists() {
        let mut m = pn_engine::import::item(&film.canonicalize().unwrap()).unwrap();
        m.id = p.new_id();
        media = m.id;
        p.media.insert(media, Arc::new(m));
    }
    // 8 tracks of 250 clips: two seconds each, most of them from the film, graded on every third
    let mut id = 1000;
    let mut tracks = |kind: TrackKind, n: usize| -> Vec<Arc<Track>> {
        (0..n)
            .map(|k| {
                let clips = (0..250)
                    .map(|i| {
                        id += 1;
                        let moving = media != 0 && (kind == TrackKind::Audio || i % 4 != 3);
                        let mut c = Clip { id, name: format!("Clip {id}"), start: R.from_frame(i * 50), dur: R.from_frame(if k == 0 { 50 } else { 24 }), ..Default::default() };
                        if moving {
                            (c.media, c.src_in) = (media, R.from_frame(i % 100));
                        } else {
                            (c.kind, c.generator) = (ClipKind::Generator, "gradient".into());
                        }
                        Arc::new(c)
                    })
                    .collect();
                Arc::new(Track { id: 10 + k as Id + if kind == TrackKind::Audio { 100 } else { 0 }, kind, clips, ..Default::default() })
            })
            .collect()
    };
    let (video, audio) = (tracks(TrackKind::Video, 4), tracks(TrackKind::Audio, 4));
    p.active_sequence = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video, audio, ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let mut sh = Shell::new(App::new(e));
    sh.s.page = Page::Edit;
    let mut t = T { sh, hl: Headless::new(1728.0, 1117.0, 2.0), took: vec![], _home };
    t.hl.platform().inset = 84.0;
    t
}
/// What is drawn for the first time is drawn with shaders that were made beside the frames before it: no page, no panel and no picture waits for a compiler.
#[test]
fn no_page_makes_a_shader() {
    let mut t = window();
    t.frames("first", 3);
    pn_views::app::prepare_here();
    t.took.clear();
    for page in ["page.media", "page.edit", "page.color", "page.audio", "page.deliver", "page.edit"] {
        t.run("pages", page);
        t.frames("pages", 30);
        if page == "page.color" {
            let clip = t.sh.s.seq().unwrap().video[0].clips[3].id;
            t.sh.s.sel.set(vec![Obj::Clip(clip)]);
            t.frames("pages", 30);
        }
    }
    let made: Vec<&String> = t.took.iter().flat_map(|x| &x.3).collect();
    assert!(made.is_empty(), "made while somebody waits for a frame: {made:?}");
}
#[test]
#[ignore = "measures time: a quiet Mac, release"]
fn a_session_never_waits() {
    let mut t = window();
    let t0 = Instant::now();
    t.frame("first");
    println!("the window's first frame: {:.0} ms after the project was there", t0.elapsed().as_secs_f64() * 1e3);
    // as the application does when its first frame is on the screen
    pn_views::app::prepare();
    t.took.clear();
    t.frames("at rest", 120);
    let pb = t.sh.s.app.engine.playback.clone();
    pb.set_loop(true);
    pb.play(1.0);
    for round in 0..4 {
        // the timeline: scrolled, zoomed, scrubbed
        t.run("pages", "page.edit");
        let ruler = t.node("edit/timeline/ruler").expect("the ruler of the timeline");
        let over = vec2(ruler.cx(), ruler.b() + 60.0);
        t.hl.mouse_move(over.x, over.y);
        for k in 0..120 {
            let delta = vec2(if k < 60 { -120.0 } else { 120.0 }, 0.0);
            t.hl.event(Event::Scroll { pos: over, delta, precise: true, phase: Phase::Changed });
            t.frame("scroll");
        }
        for k in 0..60 {
            t.hl.ui.run(if k < 30 { "view.zoomIn" } else { "view.zoomOut" });
            t.frame("zoom");
        }
        t.run("fit", "view.fit");
        t.frames("fit", 30);
        // everything is selected and nothing
        t.run("select", "selection.all");
        t.frames("select", 20);
        t.run("select", "selection.none");
        // one clip: the Inspector
        let clip = t.sh.s.seq().unwrap().video[0].clips[round * 7].id;
        t.sh.s.sel.set(vec![Obj::Clip(clip)]);
        t.frames("inspector", 20);
        // a value is dragged: the picture and the Inspector follow
        for k in 0..60 {
            let v = 1.0 + 0.2 * (k as f32 / 60.0);
            t.sh.s.app.engine.doc.edit("zoom", &format!("drag{round}"), |p| {
                let s = p.active_sequence;
                let zoom = [v, v, 0.0, 0.0];
                p.clip_mut(s, clip)?.video.set(schemas::clip_video(), "zoom", zoom, None)
            }).unwrap();
            t.frame("a value is dragged");
        }
        for _ in 0..4 {
            t.run("undo", "edit.undo");
            t.run("undo", "edit.redo");
        }
        // the palette, and what is typed
        t.run("palette", "app.palette");
        for c in "split clip".chars() {
            t.hl.text(&c.to_string());
            t.frames("palette", 3);
        }
        t.hl.key("esc");
        t.frames("palette", 10);
        // every page
        for page in ["page.media", "page.color", "page.audio", "page.deliver", "page.edit"] {
            t.run("pages", page);
            t.frames("pages", 24);
        }
        // the pointer over everything there is
        let nodes: Vec<Rect> = t.hl.tree().nodes.iter().map(|n| n.rect).filter(|r| r.w > 4.0 && r.h > 4.0).step_by(9).take(120).collect();
        for r in nodes {
            t.hl.mouse_move(r.cx(), r.cy());
            t.frame("hover");
        }
    }
    let dropped = pb.stats().dropped;
    pb.pause();
    let locks = parking_lot::waited();
    println!("the thread waited for locks {} times, {:.1} ms in all, {:.1} ms at most", locks.times, locks.all.as_secs_f64() * 1e3, locks.longest.as_secs_f64() * 1e3);
    let mut all: Vec<f64> = t.took.iter().map(|x| x.1).collect();
    all.sort_by(f64::total_cmp);
    let of = |v: &[f64], q: f64| v[((v.len() - 1) as f64 * q) as usize];
    println!("{} frames: median {:.2} ms, p99 {:.2}, worst {:.2}; {dropped} pictures dropped", all.len(), of(&all, 0.5), of(&all, 0.99), all.last().unwrap());
    let mut names: Vec<&str> = t.took.iter().map(|x| x.0).collect();
    names.dedup();
    names.sort();
    names.dedup();
    for n in names {
        let mut v: Vec<f64> = t.took.iter().filter(|x| x.0 == n).map(|x| x.1).collect();
        v.sort_by(f64::total_cmp);
        println!("  {n:<20} {:>5} frames, median {:>6.2}, p99 {:>6.2}, worst {:>6.2}", v.len(), of(&v, 0.5), of(&v, 0.99), v.last().unwrap());
    }
    // (a frame that waited for a processor is the machine's: what it worked is the program's)
    let mut worked: Vec<f64> = t.took.iter().map(|x| x.2).collect();
    worked.sort_by(f64::total_cmp);
    println!("of it on a processor: median {:.2} ms, p99 {:.2}, worst {:.2}", of(&worked, 0.5), of(&worked, 0.99), worked.last().unwrap());
    let mut worst: Vec<usize> = (0..t.took.len()).collect();
    worst.sort_by(|a, b| t.took[*b].1.total_cmp(&t.took[*a].1));
    for k in &worst[..12] {
        let (what, ms, cpu, made) = &t.took[*k];
        println!("  frame {k:>5} {what:<20} {ms:>7.2} ms, {cpu:>7.2} on a processor, shaders made: {made:?}");
    }
    assert!(of(&all, 0.99) <= 16.0, "p99 {:.2} ms", of(&all, 0.99));
    assert!(*all.last().unwrap() <= 50.0, "the main thread stood still for {:.1} ms", all.last().unwrap());
}
