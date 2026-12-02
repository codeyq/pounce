//! `edit-view`: zoom by key keeps the playhead where it is, clips lie on pixels of the display, and the view follows what plays as it was asked to.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::session::Follow;
use pn_views::{Page, Shell};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(24, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct T {
    sh: Shell,
    hl: Headless,
    _home: pn_base::Home,
}
/// V1: forty clips of 37 frames that touch, A1 the same; a window of `scale` pixels a point.
fn rig(scale: f32) -> T {
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    let _home = pn_base::Home::new();
    let mut p = Project { next_id: 5000, name: "T".into(), ..Default::default() };
    let clip = |id: Id, k: i64, kind: ClipKind| Arc::new(Clip { id, kind, generator: "solid".into(), name: "x".into(), start: f(k * 37), dur: f(37), ..Default::default() });
    let v = (0..40).map(|k| clip(100 + k as Id, k, ClipKind::Generator)).collect();
    let a = (0..40).map(|k| clip(200 + k as Id, k, ClipKind::Media)).collect();
    let q = Sequence {
        name: "S".into(),
        rate: R,
        width: 1920,
        height: 1080,
        video: vec![Arc::new(Track { id: 1, kind: TrackKind::Video, clips: v, ..Default::default() })],
        audio: vec![Arc::new(Track { id: 2, kind: TrackKind::Audio, clips: a, ..Default::default() })],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let mut sh = Shell::new(App::new(e));
    sh.s.page = Page::Edit;
    let mut hl = Headless::new(1728.0, 1117.0, scale);
    hl.platform().inset = 72.0;
    let mut t = T { sh, hl, _home };
    t.frames(6);
    t
}
impl T {
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn go(&mut self, script: &str) {
        let T { sh, hl, .. } = self;
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.frames(2);
        let T { sh, hl, .. } = self;
        hl.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn view(&mut self, ppf: f64, origin: Time, head: i64) {
        self.sh.s.place_playhead(f(head), false);
        self.frames(3);
        (self.sh.s.tl.scale, self.sh.s.tl.origin) = (ppf * R.fps(), origin);
        self.frames(3);
    }
    /// Where the playhead is in the view, points from its left edge: where it is drawn, at the beginning of its frame (`Ui::playhead`), which is up to 48 points
    /// before the moment that plays in some of these tests.
    fn head(&self) -> f32 {
        self.sh.s.tl.x(R.snap_down(self.sh.s.f.t))
    }
    fn rect(&self, id: i64) -> Option<Rect> {
        self.hl.tree().find(&format!("edit/timeline/tracks/clip.{id}")).map(|n| n.rect)
    }
}
/// Zoomed in and out by key, with the pointer anywhere over the timeline: the playhead stays where it is seen, to a pixel, also after eight steps in and back;
/// one that is out of sight does not pull the view to it.
#[test]
fn zoom_by_key_keeps_the_playhead() {
    let mut t = rig(2.0);
    let over = |t: &T| { let r = t.rect(100).unwrap_or_else(|| t.hl.tree().find("edit/timeline/ruler").unwrap().rect); vec2(r.x + 40.0, r.cy()) };
    let mut steps = 0;
    for (head, origin) in [(300, 220), (520, 400), (222, 220), (700, 690)] {
        for pointer in [0.1f32, 0.6, 0.95] {
            t.view(3.0, f(origin), head);
            let w = t.sh.s.tl.width;
            let p = over(&t);
            t.go(&format!("mouse {} {}", t.hl.tree().find("edit/timeline/ruler").unwrap().rect.x + w * pointer, p.y));
            let (x, s0) = (t.head(), t.sh.s.tl.scale);
            assert!(x >= 0.0 && x <= w, "{x}");
            for (cmd, n) in [("view.zoomIn", 4), ("view.zoomOut", 4)] {
                for _ in 0..n {
                    let before = t.sh.s.tl.scale;
                    t.go(&format!("command {cmd}"));
                    let now = t.sh.s.tl.scale;
                    assert!(if cmd == "view.zoomIn" { now > before * 1.05 } else { now < before / 1.05 }, "{cmd}: {before} to {now}");
                    assert!((t.head() - x).abs() <= 0.51, "{cmd}, playhead {head}, pointer {pointer}: at {} instead of {x}", t.head());
                    steps += 1;
                }
            }
            assert!((t.sh.s.tl.scale / s0 - 1.0).abs() < 1e-6, "in and out again: {} and {s0}", t.sh.s.tl.scale);
        }
    }
    assert!(steps >= 96);
    // out of sight: it stays out of sight, the view does not jump
    t.view(8.0, f(600), 10);
    let p = over(&t);
    t.go(&format!("mouse {} {}", t.hl.tree().find("edit/timeline/ruler").unwrap().rect.x + 400.0, p.y));
    let o = t.sh.s.tl.origin;
    t.go("command view.zoomIn");
    assert!(t.sh.s.tl.origin >= o && t.sh.s.tl.origin <= o + Time::from_secs(t.sh.s.tl.width as f64 / 8.0 / R.fps()), "{:?} {:?}", o.secs(), t.sh.s.tl.origin.secs());
    assert_eq!(t.sh.s.f.t, f(10));
}
/// Edges of clips lie on pixels of the display at any zoom and place, at one, two and one and a half pixels a point; clips that touch are one pixel apart,
/// which is seen: the lane between them, and nothing of it beside.
#[test]
fn clips_lie_on_pixels() {
    let mut s = 5u64;
    let mut rnd = move || { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (s >> 33) as f64 / (1u64 << 31) as f64 };
    for scale in [1.0f32, 2.0, 1.5] {
        let mut t = rig(scale);
        let mut pairs = 0;
        // what a lane looks like where nothing lies
        t.view(2.0, f(1400), 0);
        let (wide, r) = (t.hl.pixel_size().0 as usize, t.rect(139).expect("the last clip"));
        let empty = { let px = t.hl.pixels().unwrap(); let i = (((r.cy() * scale) as usize) * wide + ((r.r() + 60.0) * scale) as usize) * 4; [px[i], px[i + 1], px[i + 2]] };
        for round in 0..24 {
            let ppf = 0.7 * 40f64.powf(rnd());
            t.view(ppf, Time((f(900).0 as f64 * rnd()) as i64), 0);
            let seen: Vec<(i64, Rect)> = (100..140).filter_map(|id| t.rect(id).map(|r| (id, r))).collect();
            let ruler = t.hl.tree().find("edit/timeline/ruler").unwrap().rect;
            let on = |x: f32| ((x * scale).round() - x * scale).abs() < 2e-2;
            for (id, r) in &seen {
                // (where the view cuts a clip the edge is the view's)
                for x in [r.x, r.r()] {
                    assert!(on(x) || x <= ruler.x + 0.5 || x >= ruler.r() - 0.5, "clip {id} at {x} of scale {scale}, {ppf:.3} points a frame");
                }
                // the frame it says it begins at, to half a pixel (to one where a point is no whole pixels: the ruler has rounded its own edge there)
                let want = t.sh.s.tl.x(f((id - 100) * 37)) + ruler.x;
                if r.x > ruler.x + 1.0 {
                    assert!((r.x - want).abs() <= if scale.fract() == 0.0 { 0.5 } else { 1.0 } / scale + 1e-2, "clip {id}: {} instead of {want}", r.x);
                }
            }
            let px = if round % 6 == 0 { Some(t.hl.pixels().unwrap()) } else { None };
            let wide = t.hl.pixel_size().0 as usize;
            for w in seen.windows(2) {
                let (a, b) = (w[0].1, w[1].1);
                if w[1].0 != w[0].0 + 1 || b.x <= ruler.x + 1.0 || b.x >= ruler.r() - 1.0 {
                    continue;
                }
                let gap = (b.x - a.r()) * scale;
                assert!((gap - 1.0).abs() < 3e-2, "clips {} and {} are {gap:.2} pixels apart at scale {scale}, {ppf:.3}", w[0].0, w[1].0);
                pairs += 1;
                // (with corners and lines of selection out of the way)
                if let Some(px) = &px && a.w > 24.0 && b.w > 24.0 {
                    let y = (a.cy() * scale) as usize;
                    let col = |x: i64| -> [u8; 3] { let i = (y * wide + x as usize) * 4; [px[i], px[i + 1], px[i + 2]] };
                    let g = (a.r() * scale).round() as i64;
                    let far = |p: [u8; 3], q: [u8; 3]| (0..3).map(|k| (p[k] as i32 - q[k] as i32).abs()).max().unwrap();
                    assert!(far(col(g), empty) <= 6, "between clips {} and {} there is {:?}, the lane is {empty:?}", w[0].0, w[1].0, col(g));
                    assert!(far(col(g - 1), empty) > 8 && far(col(g + 1), empty) > 8, "clips {} and {} at scale {scale}: {:?} {:?} {:?}, the lane is {empty:?}", w[0].0, w[1].0, col(g - 1), col(g), col(g + 1));
                }
            }
        }
        assert!(pairs > 100, "scale {scale}: {pairs}");
    }
}
/// What plays is followed: by page it is always in sight and the view stands still between two pages; continuously it stays in the middle; off, the view does
/// not move. A hand that scrolls meanwhile is left alone.
#[test]
fn what_plays_is_followed_as_it_was_asked_to() {
    for mode in [Follow::Page, Follow::Continuous, Follow::Off] {
        let mut t = rig(1.0);
        // 48 points a frame: a view of about a second and a quarter
        t.view(48.0, f(100), 104);
        t.sh.s.tl.follow = mode;
        let w = t.sh.s.tl.width;
        let began = t.sh.s.tl.origin;
        t.go_play(true);
        let (clock, mut origins, mut far) = (Instant::now(), vec![began], 0.0f32);
        while clock.elapsed() < Duration::from_secs(4) {
            t.frames(1);
            let x = t.head();
            far = far.max((t.sh.s.f.t - f(104)).secs() as f32);
            if origins.last() != Some(&t.sh.s.tl.origin) {
                origins.push(t.sh.s.tl.origin);
            }
            match mode {
                Follow::Page => assert!(x >= -0.5 && x <= w + 0.5, "by page: the playhead is at {x} of {w}"),
                Follow::Continuous => assert!((x - w * 0.5).abs() < 2.0 || t.sh.s.f.t < f(104) + Time::from_secs(0.05), "continuous: {x} of {w}"),
                Follow::Off => assert_eq!(t.sh.s.tl.origin, began, "off: the view moved"),
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        let seen = t.head();
        t.go_play(false);
        assert!(far > 2.0, "it played {far} s only");
        match mode {
            // (a page is a view less 24 points: 4 s are two or three of them, and nothing between)
            Follow::Page => {
                assert!((2..=6).contains(&origins.len()), "by page: the view moved {} times", origins.len() - 1);
                let page = (w as f64 - 24.0) / t.sh.s.tl.scale;
                for p in origins.windows(2) {
                    assert!(((p[1] - p[0]).secs() - page).abs() < 0.02 || (p[1] - p[0]).secs() > page, "a page is {page:.3} s, it went {:.3}", (p[1] - p[0]).secs());
                }
            }
            Follow::Continuous => assert!(origins.len() > 20, "continuous: the view moved {} times", origins.len() - 1),
            Follow::Off => assert!(seen > w, "off: the playhead is still in sight"),
        }
    }
    // a hand that scrolls while it plays: the view stays where it was put
    let mut t = rig(1.0);
    t.view(48.0, f(100), 104);
    t.sh.s.tl.follow = Follow::Page;
    t.go_play(true);
    t.frames(5);
    let r = t.hl.tree().find("edit/timeline/ruler").unwrap().rect;
    t.go(&format!("mouse {} {}\nscroll edit/timeline/ruler -3000 0", r.cx(), r.cy()));
    let put = t.sh.s.tl.origin;
    assert!(put > f(120), "{:?}", put.secs());
    let clock = Instant::now();
    while clock.elapsed() < Duration::from_millis(700) {
        t.frames(1);
        assert_eq!(t.sh.s.tl.origin, put, "the view was taken back while a hand had put it elsewhere");
        std::thread::sleep(Duration::from_millis(8));
    }
    t.go_play(false);
}
/// The view follows nothing: it stays where it is also when what plays stops out of its sight.
#[test]
fn a_view_that_follows_nothing_stays_when_it_stops() {
    let mut t = rig(1.0);
    t.view(48.0, f(100), 104);
    t.sh.s.tl.follow = Follow::Off;
    let began = t.sh.s.tl.origin;
    t.go_play(true);
    let clock = Instant::now();
    while clock.elapsed() < Duration::from_secs(3) {
        t.frames(1);
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(t.sh.s.tl.origin == began && t.head() > t.sh.s.tl.width);
    t.go_play(false);
    t.frames(10);
    assert_eq!(t.sh.s.tl.origin, began, "it stopped, and the view went to it");
}
impl T {
    fn go_play(&mut self, on: bool) {
        let pb = self.sh.s.app.engine.playback.clone();
        if on {
            pb.play(1.0)
        } else {
            pb.pause()
        }
        let t = Instant::now();
        while pb.is_playing() != on {
            assert!(t.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(2));
        }
        self.frames(1);
    }
}
/// The criterion, on a quiet Mac and in release : 2,000 clips are panned and zoomed, 99 of 100 frames take the main thread less than
/// 8 ms, building and encoding.
#[test]
#[ignore = "measures time: a quiet Mac, release"]
fn two_thousand_clips_are_panned_and_zoomed() {
    // as the main thread of the application
    pn_base::sys::set_thread_qos(pn_base::sys::Qos::UserInteractive);
    let mut t = rig(2.0);
    let app = t.sh.s.app.clone();
    app.engine
        .doc
        .edit("many", "", |p| {
            let s = p.active_sequence;
            let mut m = MediaItem { name: "m".into(), path: "/nowhere/m.wav".into(), ..Default::default() };
            m.info.duration = Time::SECOND * 60;
            m.info.audio.push(AudioStream { channels: 2, sample_rate: 48_000, ..Default::default() });
            let media = p.add_media(m);
            let mut id = 20_000;
            let q = p.seq_mut(s)?;
            let mut track = |k: i64, kind: TrackKind| {
                let clips = (0..200)
                    .map(|n| {
                        id += 1;
                        let kind = if kind == TrackKind::Video { ClipKind::Generator } else { ClipKind::Media };
                        Arc::new(Clip { id, kind, media: if kind == ClipKind::Media { media } else { 0 }, generator: "solid".into(), name: format!("Clip {id}"), start: f(n * 40 + k), dur: f(38), ..Default::default() })
                    })
                    .collect();
                Arc::new(Track { id: 10_000 + k as Id, kind, clips, ..Default::default() })
            };
            q.video = (0..5).map(|k| track(k, TrackKind::Video)).collect();
            q.audio = (5..10).map(|k| track(k, TrackKind::Audio)).collect();
            p.next_id = p.next_id.max(id + 1);
            Ok(())
        })
        .unwrap();
    t.frames(20);
    let mut ms = vec![];
    let mut one = |t: &mut T, ms: &mut Vec<f64>| {
        let T { sh, hl, .. } = t;
        hl.step(1.0 / 120.0, &mut |ui: &mut Ui| sh.ui(ui));
        let (encode, _) = hl.render_timed(pn_gpu::fmt::BGR10A2).unwrap();
        ms.push(hl.cpu_ms + encode);
    };
    for ppf in [0.15, 0.5, 2.0, 8.0] {
        t.view(ppf, Time::ZERO, 0);
        for k in 0..150 {
            t.sh.s.tl.origin = f(k * 6);
            one(&mut t, &mut ms);
        }
        for k in 0..150 {
            t.sh.s.tl.scale = ppf * R.fps() * (1.0 + 2.0 * (k as f64 / 150.0));
            one(&mut t, &mut ms);
        }
    }
    ms.sort_by(f64::total_cmp);
    println!("{} frames: median {:.2} ms, p99 {:.2}, worst {:.2}", ms.len(), ms[ms.len() / 2], ms[ms.len() * 99 / 100], ms.last().unwrap());
    assert!(ms[ms.len() * 99 / 100] < 8.0, "p99 {:.2} ms", ms[ms.len() * 99 / 100]);
}
