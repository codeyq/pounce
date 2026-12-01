//! What a frame of the window costs while thousands of clips are selected.
//! cargo test --release -p pn-views --test selection_cost -- --ignored --nocapture --test-threads=1
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;
use std::time::Instant;

const R: FrameRate = FrameRate::new(24, 1);
const TRACKS: usize = 4;

fn project(clips: usize) -> Project {
    let mut p = Project { next_id: 1_000_000, name: "Big".into(), ..Default::default() };
    let d = R.from_frame(9000);
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream { rate: R, duration: d, width: 3840, height: 2160, frames: 9000, ..Default::default() }],
        audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
        ..Default::default()
    };
    p.media.insert(7, Arc::new(MediaItem { id: 7, name: "A007".into(), path: "/nowhere/7.mov".into(), info, offline: true, ..Default::default() }));
    let per = clips / (2 * TRACKS);
    let track = |k: usize, kind: TrackKind| {
        let clips = (0..per).map(|i| {
            let id = (1000 + k * per + i) as Id;
            let mut c = Clip { id, link: (500_000 + (k % TRACKS) * per + i) as Id, media: 7, name: format!("c{id}"), start: R.from_frame(i as i64 * 48), dur: R.from_frame(48), src_in: R.from_frame(100), ..Default::default() };
            if i % 3 == 0 {
                let _ = c.video.set_f(schemas::clip_video(), "opacity", 10.0 + (i % 80) as f32);
            }
            if i % 50 == 0 {
                let _ = c.video.add_key(schemas::clip_video(), "rotation", Keyframe::new(Time::ZERO, 0.0));
                let _ = c.video.add_key(schemas::clip_video(), "rotation", Keyframe::new(R.from_frame(40), 9.0));
            }
            Arc::new(c)
        });
        Arc::new(Track { id: 1 + k as Id, kind, clips: clips.collect(), ..Default::default() })
    };
    let s = Sequence {
        name: "EP01".into(),
        rate: R,
        video: (0..TRACKS).map(|k| track(k, TrackKind::Video)).collect(),
        audio: (TRACKS..2 * TRACKS).map(|k| track(k, TrackKind::Audio)).collect(),
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(s);
    p
}
struct T {
    sh: Shell,
    hl: Headless,
    /// With the automation tree, as during an agent's session; a person's window makes none.
    record: bool,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl T {
    fn new(p: Project, page: Page) -> T {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
        let _home = pn_base::Home::new();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = page;
        let mut hl = Headless::new(1728.0, 1117.0, 2.0);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, record: std::env::var_os("SEL_RECORD").is_some(), _home };
        (0..6).for_each(|_| t.step());
        t
    }
    fn step(&mut self) {
        let T { sh, hl, record, .. } = self;
        let record = *record;
        hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            ui.set_recording(record);
            sh.ui(ui)
        });
    }
    fn select(&mut self, n: usize) {
        let ids: Vec<Id> = self.sh.s.seq().unwrap().tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).take(n).collect();
        self.sh.s.sel.clear();
        ids.into_iter().for_each(|i| self.sh.s.sel.add(Obj::Clip(i)));
        self.sh.s.hold();
        (0..3).for_each(|_| self.step());
    }
    /// Fastest frame in milliseconds; `before` changes something first.
    fn cost(&mut self, frames: usize, mut before: impl FnMut(&mut T, usize)) -> f64 {
        let mut v: Vec<f64> = (0..frames)
            .map(|k| {
                before(self, k);
                let t = Instant::now();
                self.step();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        v.sort_by(f64::total_cmp);
        v[0]
    }
}
#[test]
#[ignore = "timing; run alone, in release"]
fn frames_with_many_selected() {
    for page in [Page::Edit, Page::Color, Page::Audio] {
        let mut t = T::new(project(6000), page);
        for n in [1, 6000] {
            let first = Instant::now();
            t.select(n);
            let first = first.elapsed().as_secs_f64() * 1e3 / 3.0;
            let rest = t.cost(25, |_, _| ());
            let seek = t.cost(25, |t, k| t.sh.s.playback().seek(R.from_frame(1000 + k as i64), false));
            let id = t.sh.s.seq().unwrap().video[0].clips[10].id;
            let seq = t.sh.s.seq().unwrap().id;
            let edit = t.cost(25, |t, k| {
                t.sh.s.app.engine.doc.edit("x", "", |p| p.clip_mut(seq, id)?.video.set_f(schemas::clip_video(), "opacity", k as f32 + 1.0)).unwrap();
            });
            t.sh.s.playback().play(1.0);
            let play = t.cost(25, |_, _| ());
            t.sh.s.playback().pause();
            println!("{page:?} {n:>5} selected: after selecting {first:8.2} ms, at rest {rest:8.2}, playhead moves {seek:8.2}, plays {play:8.2}, project changes {edit:8.2}");
        }
    }
}
/// No frame searches the timeline for every selected clip: what searches look at per frame is a few passes over the timeline, whatever the
/// selection. Counted, not timed: a busy machine does not matter.
#[cfg(debug_assertions)]
#[test]
fn no_search_per_selected_clip() {
    const CLIPS: usize = 4000;
    for page in [Page::Edit, Page::Color, Page::Audio, Page::Media, Page::Deliver] {
        let mut t = T::new(project(CLIPS), page);
        t.select(CLIPS);
        let (id, seq) = (t.sh.s.seq().unwrap().video[0].clips[10].id, t.sh.s.seq().unwrap().id);
        let passes = |t: &mut T, what: &str, limit: f64, change: &mut dyn FnMut(&mut T)| {
            let n = (0..3)
                .map(|_| {
                    change(t);
                    let n = pn_model::model::searched();
                    t.step();
                    pn_model::model::searched() - n
                })
                .min()
                .unwrap();
            let n = n as f64 / CLIPS as f64;
            println!("{page:?} {what}: {n:.1} passes over the timeline");
            assert!(n < limit, "{page:?} {what}: a frame searched {n:.0} times the length of the timeline");
        };
        passes(&mut t, "at rest", 60.0, &mut |_| ());
        let mut k = 0;
        passes(&mut t, "playhead moves", 60.0, &mut |t| {
            k += 1;
            t.sh.s.playback().seek(R.from_frame(1000 + k), false);
        });
        passes(&mut t, "after an edit", 60.0, &mut |t| {
            k += 1;
            t.sh.s.app.engine.doc.edit("x", "", |p| p.clip_mut(seq, id)?.video.set_f(schemas::clip_video(), "opacity", k as f32 % 90.0)).unwrap();
        });
        t.sh.s.playback().play(1.0);
        passes(&mut t, "plays", 60.0, &mut |_| ());
        t.sh.s.playback().pause();
    }
}
/// For a profiler: SEL_PAGE=Edit SEL_CASE=rest|seek|edit|play SEL_N=6000 SEL_SECS=10 ... --ignored one_case
#[test]
#[ignore = "for a profiler"]
fn one_case() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let page = match var("SEL_PAGE", "Edit").as_str() {
        "Color" => Page::Color,
        "Audio" => Page::Audio,
        _ => Page::Edit,
    };
    let mut t = T::new(project(6000), page);
    t.select(var("SEL_N", "6000").parse().unwrap());
    let (id, seq, case) = (t.sh.s.seq().unwrap().video[0].clips[10].id, t.sh.s.seq().unwrap().id, var("SEL_CASE", "rest"));
    if case == "play" {
        t.sh.s.playback().play(1.0);
    }
    let (t0, mut k) = (Instant::now(), 0);
    while t0.elapsed().as_secs_f64() < var("SEL_SECS", "10").parse().unwrap() {
        k += 1;
        match case.as_str() {
            "seek" => t.sh.s.playback().seek(R.from_frame(1000 + k % 500), false),
            "edit" => t.sh.s.app.engine.doc.edit("x", "", |p| p.clip_mut(seq, id)?.video.set_f(schemas::clip_video(), "opacity", (k % 90) as f32 + 1.0)).unwrap(),
            _ => {}
        }
        t.step();
    }
    println!("{:.2} ms per frame", t0.elapsed().as_secs_f64() * 1e3 / k as f64);
}
