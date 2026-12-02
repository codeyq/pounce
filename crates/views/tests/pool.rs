//! The pool (media-pool): everything of it as thumbnails and as a list, generators too; every column says what is so; the poster frame; thumbnails are made
//! when they come into sight and not before. And what hovering shows (media-hover-scrub).
mod counter;
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Event, Headless, Lang, Phase, Role, Ui};
use pn_views::browser::{Browser, View, catalog::smart};
use pn_views::{Obj, Session};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    s: Session,
    b: Browser,
    h: Headless,
    view: View,
    dir: PathBuf,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        pn_ui::i18n::set_thread_lang(None);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn step(s: &mut Session, b: &mut Browser, view: View, ui: &mut Ui) {
    if ui.cmds.get("media.import").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    let r = ui.screen();
    b.ui(ui, s, r, view);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new(name: &str, size: (f32, f32, f32), make: impl FnOnce(&std::path::Path, &mut Project)) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-pool-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { default_rate: R, ..Default::default() };
        make(&dir, &mut p);
        let mut r = Rig { s: Session::new(App::new(Engine::with(Document::new(p)))), b: Browser::default(), h: Headless::new(size.0, size.1, size.2), view: View::Pool, dir, _home };
        r.idle(20);
        r
    }
    fn idle(&mut self, n: usize) {
        for _ in 0..n {
            let Rig { s, b, h, view, .. } = self;
            h.step(1.0 / 60.0, &mut |ui| step(s, b, *view, ui));
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { s, b, h, view, .. } = self;
        h.run(script, &mut |ui| step(s, b, *view, ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        h.settle(0.4, &mut |ui| step(s, b, *view, ui));
    }
    #[track_caller]
    fn until(&mut self, what: &str, mut f: impl FnMut(&mut Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(40);
        while !f(self) {
            assert!(Instant::now() < end, "{what} did not happen");
            self.idle(1);
        }
    }
    fn p(&self) -> ProjectRef {
        self.s.app.engine.doc.snapshot()
    }
    #[track_caller]
    fn call(&self, tool: &str, a: Value) -> Value {
        self.s.app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    /// What the list of the pool has, by its name.
    fn names(&self) -> Vec<String> {
        self.b.pool_list().iter().map(|o| self.s.name(o)).collect()
    }
    /// Cards or rows that are drawn: (name, where).
    fn cards(&self, role: Role) -> Vec<(String, Rect)> {
        let list = if role == Role::Row { "/table/" } else { "/grid/" };
        self.h.tree().nodes.iter().filter(|n| n.role == role && n.path.contains(list)).map(|n| (n.label.clone(), n.rect)).collect()
    }
    /// Texts that are drawn now, and where.
    fn texts(&mut self) -> Vec<(String, Rect)> {
        let Rig { s, b, h, view, .. } = self;
        h.texts_drawn(&mut |ui| step(s, b, *view, ui)).into_iter().map(|d| (d.text, d.rect)).collect()
    }
    /// Is a part of the window of more than one colour?
    fn drawn_in(&mut self, r: Rect) -> usize {
        let (scale, wide) = (self.h.ui.draw.scale, self.h.pixel_size().0 as usize);
        let px = self.h.pixels().unwrap();
        let mut all = BTreeSet::new();
        for y in ((r.y * scale) as usize)..((r.b() * scale) as usize) {
            for x in ((r.x * scale) as usize)..((r.r() * scale) as usize) {
                let i = (y * wide + x) * 4;
                all.insert([px[i] >> 4, px[i + 1] >> 4, px[i + 2] >> 4]);
            }
        }
        all.len()
    }
}
fn kit(name: &str) -> Option<PathBuf> {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns").join(name);
    if !f.exists() {
        pn_base::skips::missing("media/kit");
    }
    f.canonicalize().ok()
}
/// Everything that the pool says of an item.
fn full() -> MediaItem {
    let mut m = MediaItem { name: "Harbour".into(), path: "/nowhere/A001/Harbour.mov".into(), offline: true, ..Default::default() };
    m.info.duration = Time::SECOND * 5;
    m.info.file_size = 3_400_000_000;
    m.info.start_tc = Some(25 * 3600);
    m.info.tc_rate = Some(R);
    m.info.reel = "A001".into();
    m.info.color_space = "slog3-sgamut3cine".into();
    m.info.color_confidence = 0.9;
    m.info.video.push(VideoStream { width: 3840, height: 2160, rate: R, frames: 125, duration: Time::SECOND * 5, codec: "prores_422_hq".into(), par: 1.0, ..Default::default() });
    m.info.audio.push(AudioStream { channels: 2, sample_rate: 48000, ..Default::default() });
    for (k, v) in [("camera.model", "ILCE-7RM5"), ("date", "2026-09-03T06:00:00"), ("iso", "800"), ("shutter", "1/50"), ("aperture", "f/4"), ("lens", "FE 35mm F1.4 GM")] {
        m.info.meta.insert(k.into(), v.into());
    }
    m.notes = "Wind in the second half".into();
    m.keywords = vec!["boat".into(), "dawn".into()];
    m.label = LabelColor::Teal;
    m.rating = 3;
    m.flags = vec![LabelColor::Orange];
    for (k, v) in [("scene", "12"), ("shot", "B"), ("take", "4")] {
        m.fields.insert(k.into(), v.into());
    }
    m
}
/// Title of each column and what stands in it for that item. (Stars and flags are drawn.)
const COLUMNS: [(&str, &str, &str); 29] = [
    ("name", "Name", "Harbour"),
    ("dur", "Duration", "00:00:05:00"),
    ("rate", "Rate", "25"),
    ("res", "Resolution", "3840 × 2160"),
    ("codec", "Codec", "422 HQ"),
    ("camera", "Camera", "ILCE-7RM5"),
    ("space", "", "S-Log3"),
    ("transform", "", "Managed"),
    ("used", "", "×1"),
    ("rating", "", ""),
    ("label", "", "Teal"),
    ("flags", "", ""),
    ("date", "", "2026-09-03 06:00"),
    ("iso", "", "800"),
    ("audio", "", "2 × 48 kHz"),
    ("size", "", "SIZE"),
    ("notes", "", "Wind in the second half"),
    ("bin", "", "Day 1"),
    ("kind", "", "Video"),
    ("tc", "", "01:00:00:00"),
    ("reel", "", "A001"),
    ("scene", "", "12"),
    ("shot", "", "B"),
    ("take", "", "4"),
    ("shutter", "", "1/50"),
    ("aperture", "", "f/4"),
    ("lens", "", "FE 35mm F1.4 GM"),
    ("keys", "", "boat, dawn"),
    ("path", "", "/nowhere/A001/Harbour.mov"),
];
#[test]
fn the_list_shows_every_column() {
    let mut r = Rig::new("columns", (4600.0, 1100.0, 1.0), |_, p| {
        let day = p.new_id();
        p.bins.push(Bin { id: day, name: "Day 1".into(), ..Default::default() });
        let id = p.add_media(MediaItem { bin: day, ..full() });
        // another one, of which nothing is known
        let mut bare = MediaItem { name: "Nothing".into(), path: "/nowhere/Nothing.wav".into(), bin: day, offline: true, ..Default::default() };
        bare.info.audio.push(AudioStream { channels: 1, sample_rate: 44100, ..Default::default() });
        p.add_media(bare);
        let t = Track { id: p.new_id(), clips: vec![Arc::new(Clip { id: p.new_id(), media: id, dur: Time::SECOND, ..Default::default() })], ..Default::default() };
        let s = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, bin: day, video: vec![Arc::new(t)], ..Default::default() });
        p.active_sequence = s;
        p.bins.push(Bin { id: p.next_id, name: "Inside".into(), parent: day, ..Default::default() });
        p.next_id += 1;
    });
    let day = r.p().bins[0].id;
    r.h.ui.post(pn_views::browser::pool::OpenBin(day));
    r.run("click browser.table");
    // what is hidden is chosen in the menu of the header
    let head = |r: &mut Rig| r.texts().into_iter().filter(|t| t.0 == "Name").map(|t| t.1).min_by(|a, b| a.y.total_cmp(&b.y)).expect("a header");
    let at = head(&mut r);
    let menu = |r: &mut Rig| {
        r.run("rclick pool/table/name");
        r.h.tree().nodes.iter().filter(|n| n.path.contains("/popup/") && n.role == Role::MenuItem).map(|n| (n.path.rsplit('/').next().unwrap().to_string(), n.flags.has(pn_ui::prelude::Flags::CHECKED))).collect::<Vec<_>>()
    };
    let all = menu(&mut r);
    let keys: Vec<&str> = all.iter().map(|x| x.0.as_str()).filter(|k| *k != "#widths").collect();
    assert_eq!(keys, COLUMNS.map(|c| c.0), "the menu of the columns is what is asked for here");
    r.run("key escape");
    for (k, shown) in &all {
        if !shown && k != "#widths" {
            menu(&mut r);
            r.run(&format!("click pool/table/popup/{k}"));
        }
    }
    r.idle(6);
    let rows = r.cards(Role::Row);
    // everything of the bin, whatever it is
    assert_eq!(rows.iter().map(|x| x.0.as_str()).collect::<BTreeSet<_>>(), BTreeSet::from(["Harbour", "Nothing", "EP01", "Inside"]));
    let row = |n: &str| rows.iter().find(|x| x.0 == n).unwrap().1;
    let texts = r.texts();
    let titles: Vec<(String, Rect)> = texts.iter().filter(|t| (t.1.cy() - at.cy()).abs() < 4.0 && t.1.x > at.x - 2.0).cloned().collect();
    assert_eq!(titles.len(), COLUMNS.len(), "a title for each: {titles:?}");
    let mut titles = titles;
    titles.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
    let here = |x: f32, r: Rect| x >= r.x - 3.0 && x <= r.r() + 3.0;
    let mut bad = vec![];
    for (i, (key, title, says)) in COLUMNS.iter().enumerate() {
        let t = &titles[i];
        if !title.is_empty() && t.0 != *title {
            bad.push(format!("column {key} is called {}", t.0));
        }
        // from this title to the next one
        let (x0, x1) = (t.1.x - 6.0, titles.get(i + 1).map_or(4600.0, |n| n.1.x - 6.0));
        let h = row("Harbour");
        let says = if *says == "SIZE" { &*pn_engine::ingest::size(full().info.file_size) } else { *says };
        if says.is_empty() {
            let (a, b) = (rect(t.1.x, h.y + 3.0, 40.0, h.h - 6.0), rect(t.1.x, row("Nothing").y + 3.0, 40.0, h.h - 6.0));
            let (a, b) = (r.drawn_in(a), r.drawn_in(b));
            if a <= b {
                bad.push(format!("column {key} draws nothing: {a} and {b} colours"));
            }
            continue;
        }
        let found = texts.iter().find(|x| x.0 == says && x.1.cy() > h.y && x.1.cy() < h.b() && (x.1.x >= x0 && x.1.x < x1 || here(t.1.r(), x.1) || here(t.1.x, x.1)));
        if found.is_none() {
            let v: Vec<&String> = texts.iter().filter(|x| x.1.cy() > h.y && x.1.cy() < h.b() && x.1.x >= x0 && x.1.x < x1).map(|x| &x.0).collect();
            bad.push(format!("column {key} ({}) says {v:?}, not {says}", t.0));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // a timeline and a bin say what they have
    for (n, says) in [("EP01", "00:00:01:00"), ("EP01", "1920 × 1080"), ("EP01", "Timeline"), ("Inside", "Bin")] {
        let h = row(n);
        assert!(texts.iter().any(|x| x.0 == says && x.1.cy() > h.y && x.1.cy() < h.b()), "{n}: {says}");
    }
}
/// The list and the thumbnails have the same objects, in every bin: all that the model has.
#[test]
fn both_views_have_everything() {
    let mut r = Rig::new("both", (1400.0, 900.0, 1.0), |_, p| {
        let mut bins = vec![0];
        for n in ["Day 1", "Day 2"] {
            let id = p.new_id();
            p.bins.push(Bin { id, name: n.into(), ..Default::default() });
            bins.push(id);
        }
        for i in 0..12 {
            p.add_media(MediaItem { name: format!("M{i:02}"), path: format!("/nowhere/{i}.mov"), bin: bins[i % 3], offline: true, ..full() });
        }
        for i in 0..3 {
            p.add_sequence(Sequence { name: format!("T{i}"), rate: R, width: 1920, height: 1080, bin: bins[i % 3], ..Default::default() });
        }
    });
    let p = r.p();
    let mut seen = std::collections::HashSet::new();
    for bin in [0, p.bins[0].id, p.bins[1].id, smart::TIMELINES, smart::GENERATORS] {
        r.h.ui.post(pn_views::browser::pool::OpenBin(bin));
        r.idle(4);
        let want: BTreeSet<String> = r.names().into_iter().collect();
        seen.extend(r.b.pool_list());
        for (view, role) in [("browser.table", Role::Row), ("browser.grid", Role::GridItem)] {
            r.run(&format!("click {view}"));
            let mut got: BTreeSet<String> = BTreeSet::new();
            for _ in 0..40 {
                got.extend(r.cards(role).into_iter().map(|c| c.0));
                r.h.event(Event::Scroll { pos: vec2(900.0, 600.0), delta: vec2(0.0, -200.0), precise: true, phase: Phase::Changed });
                r.idle(1);
            }
            assert_eq!(got, want, "bin {bin}, {view}");
            r.h.event(Event::Scroll { pos: vec2(900.0, 600.0), delta: vec2(0.0, 99999.0), precise: true, phase: Phase::Changed });
            r.idle(2);
        }
    }
    let count = |f: fn(&Obj) -> bool| seen.iter().filter(|o| f(o)).count();
    assert_eq!((count(|o| matches!(o, Obj::Media(_))), count(|o| matches!(o, Obj::Timeline(_))), count(|o| matches!(o, Obj::Bin(_)))), (12, 3, 2));
    // every generator there is, and the adjustment clip
    assert_eq!(count(|o| matches!(o, Obj::Preset(_))), schemas::GENERATORS.len() + pn_model::graphics::GRAPHICS.len());
}
/// Generators are in the pool: seen, chosen, named, found, sorted, placed.
#[test]
fn generators() {
    let mut r = Rig::new("generators", (1400.0, 900.0, 1.0), |_, p| {
        p.add_media(MediaItem { name: "Harbour".into(), path: "/nowhere/a.mov".into(), offline: true, ..full() });
        let t = |p: &mut Project, kind| Arc::new(Track { id: p.new_id(), kind, target: true, ..Default::default() });
        let (v, a) = (t(p, TrackKind::Video), t(p, TrackKind::Audio));
        let s = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![v], audio: vec![a], ..Default::default() });
        p.active_sequence = s;
    });
    r.run("click Generators");
    assert_eq!(r.b.pool_list().len(), schemas::GENERATORS.len() + pn_model::graphics::GRAPHICS.len());
    r.run("click browser.grid");
    // each card has its picture: it comes while it is in sight
    let bars = r.cards(Role::GridItem).into_iter().find(|c| c.0 == "SMPTE Color Bars" || c.0.contains("SMPTE")).unwrap_or_else(|| panic!("{:?}", r.cards(Role::GridItem)));
    let pic = rect(bars.1.x + 8.0, bars.1.y + 30.0, bars.1.w - 16.0, bars.1.w * 9.0 / 16.0 - 34.0);
    r.until("the bars are drawn", |r| r.drawn_in(pic) > 6);
    // (moved off it again: what lies under the pointer is shown in the viewer, and not chosen)
    let n = r.s.app.engine.doc.position().0;
    r.run(&format!("mouse {} {}\nwait 0.3", pic.cx(), pic.cy()));
    assert!(r.s.sel.is_empty() || !r.s.sel.iter().any(|o| matches!(o, Obj::Preset(_))));
    assert_eq!(r.s.app.engine.doc.position().0, n);
    // chosen by a press, several with the command key
    r.run(&format!("click {}", bars.0));
    let o = r.s.sel.lead.clone().unwrap();
    assert!(matches!(&o, Obj::Preset(x) if x.starts_with("generator:")), "{o:?}");
    r.run("mouse 1300 880");
    // named in place, as in the library, and the name is everywhere
    r.run("key enter\nkey cmd+a\ntype Test card\nkey enter");
    r.idle(20);
    assert!(r.names().contains(&"Test card".to_string()) || r.cards(Role::GridItem).iter().any(|c| c.0 == "Test card"), "{:?}", r.cards(Role::GridItem));
    // found with the words of either language; media are found beside them
    r.run("set pool/tools/search 彩条");
    assert!(r.b.pool_list().iter().all(|o| matches!(o, Obj::Preset(_))) && !r.b.pool_list().is_empty(), "{:?}", r.b.pool_list());
    r.run("set pool/tools/search harbour");
    assert_eq!(r.names(), ["Harbour"]);
    // a filter is about media: no generator passes what it leaves out
    for q in ["-harbour", "rating:>2", "-kind:video"] {
        r.run(&format!("set pool/tools/search {q}"));
        assert!(!r.b.pool_list().iter().any(|o| matches!(o, Obj::Preset(_))), "{q}: {:?}", r.b.pool_list());
    }
    r.run("set pool/tools/search \"\"");
    // the list, by name and back
    r.run("click browser.table");
    let names = |r: &Rig| r.cards(Role::Row).into_iter().map(|c| c.0).collect::<Vec<_>>();
    let texts = r.texts();
    let h = r.cards(Role::Row)[0].1;
    assert!(["00:00:05:00", "Generator"].iter().all(|w| *w == "Generator" || texts.iter().any(|t| t.0 == *w && t.1.cy() > h.y && t.1.cy() < h.b())), "{texts:?}");
    let up = names(&r);
    let title = texts.iter().filter(|t| t.0 == "Name").min_by(|a, b| a.1.y.total_cmp(&b.1.y)).unwrap().1;
    r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", title.cx(), title.cy()));
    let down = names(&r);
    assert!(up != down && up.first() != down.first(), "{up:?} {down:?}");
    // a double-click places it at the playhead, for as long as the list says
    let first = r.cards(Role::Row)[0].clone();
    r.run(&format!("dblclick {}", first.0));
    r.idle(6);
    let q = r.p().active().cloned().unwrap();
    let c = q.tracks().flat_map(|t| t.clips.iter()).next().unwrap_or_else(|| panic!("nothing was placed: {}", first.0));
    assert!(c.dur == Time::SECOND * 5 && matches!(c.kind, ClipKind::Generator | ClipKind::Adjustment), "{:?} {:?}", c.kind, c.dur);
    // it belongs to no bin, and is not taken into one
    assert!(r.p().media.len() == 1);
}
/// Counters on the cards.
impl Rig {
    fn counted(&mut self, card: &str) -> Option<u32> {
        let c = self.cards(Role::GridItem).into_iter().find(|c| c.0 == card)?.1;
        let (scale, wide) = (self.h.ui.draw.scale, self.h.pixel_size().0 as usize);
        let px = self.h.pixels().unwrap();
        counter::read(&px, wide, scale, rect(c.x, c.y, c.w, c.w * 9.0 / 16.0))
    }
}
/// The poster is the frame at the in point, which a person chose; without one it is near the beginning.
#[test]
fn the_poster_is_the_frame_that_was_set() {
    let Some(f) = kit("counter-25.mp4") else { return };
    let mut r = Rig::new("poster", (1000.0, 700.0, 2.0), |_, p| {
        p.add_media(pn_engine::import::item(&f).unwrap());
    });
    let m = r.p().media.values().next().unwrap().clone();
    r.run("click browser.grid");
    r.run("set pool/tools/size 224");
    // (the pointer is away: nothing is skimmed)
    r.run("mouse 990 690");
    let mut seen = vec![];
    r.until("a picture", |r| r.counted(&m.name).is_some());
    let first = r.counted(&m.name).unwrap();
    assert!(first <= 39, "a frame near the beginning, no later than a key frame behind its first second: {first}");
    for at in [37, 101, 222, 5] {
        r.call("media_set", json!({"op": "mark", "ids": [format!("media:{}", m.id)], "in": format!("{at}f")}));
        r.until("the frame at the in point", |r| {
            let n = r.counted(&m.name);
            seen.push(n);
            n == Some(at)
        });
    }
    r.call("media_set", json!({"op": "mark", "ids": [format!("media:{}", m.id)], "in": ""}));
    r.until("the first one again", |r| r.counted(&m.name) == Some(first));
    // a subject that is chosen in the list has the same picture there
    r.run("click browser.table");
    let row = r.cards(Role::Row)[0].1;
    r.until("the small one", |r| r.drawn_in(rect(row.x + 2.0, row.y + 2.0, 34.0, row.h - 4.0)) > 3);
}
/// Hovering: the thumbnail shows the frame under the pointer, exactly; its marks are on it.
#[test]
fn hovering_shows_the_frame_under_the_pointer() {
    let Some(f) = kit("counter-25.mp4") else { return };
    let mut r = Rig::new("hover", (1000.0, 700.0, 2.0), |_, p| {
        p.add_media(pn_engine::import::item(&f).unwrap());
    });
    let m = r.p().media.values().next().unwrap().clone();
    let frames = m.info.video[0].frames;
    r.run("click browser.grid");
    r.run("set pool/tools/size 224");
    r.s.toggles.skim = true;
    let c = r.cards(Role::GridItem)[0].1;
    let mut inexact = 0;
    for k in [0.06, 0.31, 0.5, 0.77, 0.93, 0.2] {
        let x = (c.x + c.w * k).round();
        r.run(&format!("mouse {x} {}", c.y + 60.0));
        let want = (((x - c.x) / c.w) as f64 * frames as f64).floor() as u32;
        // (the viewer is told the same frame)
        let at = r.s.skimmed_at().unwrap().1;
        assert_eq!(R.to_frame(at) as u32, want, "{k}: the viewer");
        r.until("the frame under the pointer", |r| {
            let n = r.counted(&m.name);
            inexact += (n.is_some() && n != Some(want)) as usize;
            n == Some(want)
        });
    }
    // away from it the poster is back
    r.run("mouse 990 690");
    r.until("the poster", |r| r.counted(&m.name).is_some_and(|n| n <= 39));
    // ears at the in and out point, where they are, while it is hovered and while it is not
    // (above the strip for listening, which is there while the card is hovered)
    let ink = |r: &mut Rig, share: f32, flip: bool, lift: f32| {
        let (scale, wide) = (2.0, r.h.pixel_size().0 as usize);
        let px = r.h.pixels().unwrap();
        let b = c.y + c.w * 9.0 / 16.0 - lift;
        let x = c.x + c.w * share + if flip { -2.0 } else { 2.0 };
        let i = (((b - 3.0) * scale) as usize * wide + (x * scale) as usize) * 4;
        px[i..i + 3].iter().map(|v| *v as u32).sum::<u32>()
    };
    let (a, b) = (0.25, 0.75);
    let before = [ink(&mut r, a, false, 0.0), ink(&mut r, b, true, 0.0)];
    r.call("media_set", json!({"op": "mark", "ids": [format!("media:{}", m.id)], "in": format!("{}f", frames as i64 / 4), "out": format!("{}f", frames as i64 * 3 / 4)}));
    r.idle(8);
    let after = [ink(&mut r, a, false, 0.0), ink(&mut r, b, true, 0.0)];
    assert!(after.iter().all(|x| *x > 540) && before.iter().all(|x| *x < 400), "the marks are drawn: {before:?} {after:?}");
    r.run(&format!("mouse {} {}", c.x + 20.0, c.y + 60.0));
    let hovered = [ink(&mut r, a, false, 16.0), ink(&mut r, b, true, 16.0)];
    assert!(hovered.iter().all(|x| *x > 540), "also while it is hovered: {hovered:?}");
}
