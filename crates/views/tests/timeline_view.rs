//! The view of the timeline (edit-view): a zoom keeps the playhead where it stands, to the pixel, also by key and by the slider; what plays is followed by
//! page, continuously, or not.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Follow, Page, Shell};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(24, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct T {
    sh: Shell,
    hl: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
/// Generators of 100 frames, one behind the other, two minutes of them, on two tracks.
fn project() -> Project {
    let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
    let clips = |first: Id| (0..30).map(|i| Arc::new(Clip { id: first + i as Id, kind: ClipKind::Generator, generator: "solid".into(), name: format!("c{i}"), start: f(i * 100), dur: f(100), ..Default::default() })).collect::<Vec<_>>();
    let q = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: R,
        video: vec![Arc::new(Track { id: 1, kind: TrackKind::Video, clips: clips(100), ..Default::default() }), Arc::new(Track { id: 2, kind: TrackKind::Video, clips: clips(200), ..Default::default() })],
        audio: vec![Arc::new(Track { id: 3, kind: TrackKind::Audio, ..Default::default() })],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    p
}
impl T {
    fn new(scale: f32) -> T {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let e = Engine::with(Document::new(project()));
        e.sound.set_silent();
        let mut sh = Shell::new(App::new(e));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, scale);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t
    }
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn go(&mut self, script: &str) {
        let T { sh, hl, .. } = self;
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    /// Points per frame, the first frame in view, the playhead.
    fn look(&mut self, ppf: f64, origin: i64, head: i64) {
        self.sh.s.place_playhead(f(head), false);
        self.frames(2);
        self.sh.s.tl.scale = ppf * R.fps();
        self.sh.s.tl.origin = f(origin);
        self.frames(3);
    }
    fn ppf(&self) -> f64 {
        self.sh.s.tl.scale / R.fps()
    }
    fn node(&self, path: &str) -> Rect {
        self.hl.tree().find(path).unwrap_or_else(|| panic!("{path} is not shown")).rect
    }
    fn slider(&self) -> Rect {
        self.node("edit/editbar/zoom")
    }
    fn ruler(&self) -> Rect {
        self.node("edit/timeline/ruler")
    }
    /// Where a clip begins, as it is drawn (a clip with its head out of sight begins at the edge of the view).
    fn head(&self, clip: Id) -> f32 {
        self.node(&format!("edit/timeline/tracks/clip.{clip}")).x
    }
}
/// What was seen while it played: where the playhead is drawn, the first frame in view.
struct Seen {
    x: f32,
    origin: Time,
    t: Time,
}
impl T {
    fn mode(&mut self, to: Follow) {
        for _ in 0..3 {
            if self.sh.s.tl.follow == to {
                return;
            }
            self.go("command play.follow");
        }
        panic!("{:?} is not reached by the command", to as u8);
    }
    /// Where the playhead is.
    fn at(&self) -> f32 {
        self.ruler().x + self.sh.s.tl.x(R.snap_down(self.sh.s.f.t))
    }
    /// Where the line of the playhead is in the picture of the window: in the lowest row of the ruler.
    fn drawn(&mut self) -> Option<f32> {
        let (r, a) = (self.ruler(), self.hl.ui.theme.accent);
        let (scale, wide) = (self.hl.ui.draw.scale, self.hl.pixel_size().0 as usize);
        let px = self.hl.pixels().unwrap();
        let y = ((r.b() - 1.5) * scale) as usize;
        let is = |x: usize| [a.r, a.g, a.b].iter().zip(&px[(y * wide + x) * 4..]).all(|(a, b)| (a * 255.0 - *b as f32).abs() < 30.0);
        ((r.x * scale) as usize..(r.r() * scale) as usize).find(|x| is(*x)).map(|x| x as f32 / scale)
    }
    /// Plays until it has been seen at `until`.
    fn play(&mut self, until: i64) -> Vec<Seen> {
        self.go("key space");
        let mut v = vec![];
        let end = Instant::now() + Duration::from_secs(90);
        while self.sh.s.f.t < f(until) {
            assert!(Instant::now() < end, "it plays: {:?}, {}", self.sh.s.f.t, v.len());
            self.frames(1);
            std::thread::sleep(Duration::from_millis(4));
            if self.sh.s.f.playing {
                let (x, n) = (self.at(), v.len());
                v.push(Seen { x, origin: self.sh.s.tl.origin, t: self.sh.s.f.t });
                // (it is drawn there: seen in some of the pictures)
                if n % 12 == 5 && x > self.ruler().x && x < self.ruler().r() - 1.0 {
                    let d = self.drawn();
                    assert!(d.is_some_and(|d| (d - x).abs() <= 0.5), "the playhead is drawn at {d:?} and is at {x}");
                }
            }
        }
        self.go("key space");
        self.frames(2);
        assert!(v.len() > 10, "{}", v.len());
        v
    }
}
#[test]
fn what_plays_is_followed() {
    let mut t = T::new(2.0);
    let ppf = 48.0;
    let r = t.ruler();
    let w = r.w as f64 / ppf;
    // by page: it stands until the playhead is at its end, then the next page begins where this one ended
    t.mode(Follow::Page);
    t.look(ppf, 1200, 1210);
    let v = t.play(1200 + (w * 2.4) as i64);
    let mut turned = 0;
    for p in v.windows(2) {
        let moved = (p[1].origin - p[0].origin).secs() * R.fps();
        if moved != 0.0 {
            turned += 1;
            let x = p[1].x;
            assert!(moved > w * 0.8 && moved <= w + 0.5, "a page of {w} frames turned by {moved}");
            // (as far into it as it came since it was seen last, and a frame: a busy machine shows few of them)
            let came = (p[1].t - p[0].t).secs() * R.fps() * ppf + ppf + 24.0;
            assert!(x >= r.x - 0.5 && ((x - r.x) as f64) <= came, "after a page was turned the playhead is at its beginning: {x} in {r:?}, {came}");
        }
        let x = p[1].x;
        assert!(x >= r.x - 0.5 && x <= r.r() + 0.5, "the playhead stays in sight: {x} in {r:?}");
    }
    assert!(turned == 2, "{turned} pages over {w} frames each");
    // continuously: the playhead stands in the middle, the timeline runs under it
    t.mode(Follow::Continuous);
    t.look(ppf, 1200, 1210);
    let v = t.play(1260);
    for s in &v[1..] {
        assert!((s.x - r.cx()).abs() <= 0.5, "the playhead stands in the middle ({}): {} at {:?}", r.cx(), s.x, s.t);
    }
    assert!(v.windows(2).all(|p| p[1].origin >= p[0].origin) && v.last().unwrap().origin > v[0].origin + f(20), "the timeline runs under it");
    // off: the view stays, the playhead leaves it
    t.mode(Follow::Off);
    t.look(ppf, 1200, 1210);
    let v = t.play(1200 + (w * 1.3) as i64);
    assert!(v.iter().all(|s| s.origin == f(1200)), "the view moved");
    assert_eq!(t.sh.s.tl.origin, f(1200), "also when it stops");
    // a view that is moved by hand is not followed any more, until the chip or the next start
    t.mode(Follow::Page);
    t.look(ppf, 1200, 1210);
    t.go("key space");
    t.frames(3);
    t.go(&format!("mouse {} {}\nscroll edit/timeline/ruler -4000 0", r.cx(), r.b() + 40.0));
    t.frames(2);
    let o = t.sh.s.tl.origin;
    assert!(o > f(1205));
    let until = Instant::now() + Duration::from_millis(400);
    while Instant::now() < until {
        t.frames(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(t.sh.s.tl.origin, o, "it stays where it was put");
    t.go("click edit/timeline/follow");
    t.frames(2);
    let x = t.at();
    assert!(x >= r.x - 0.5 && x <= r.r() + 0.5 && t.sh.s.tl.origin != o, "followed again: {x}");
    t.go("key space");
}
