//! `media-pool`, `media-hover-scrub`: which frame a card shows, read out of the card that is drawn (the number of every frame is drawn into the footage): its
//! poster, the frame under the pointer, in the viewer too; marks on the card; pictures that are asked for only where they are seen; the table has a row for
//! everything. Footage by a software encoder.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::browser::{Browser, View};
use pn_views::{Obj, Session};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("pn-pool-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}
/// `frames` frames, the number of each as eight bars over the whole picture. False: there is no ffmpeg here.
fn film(to: &Path, w: u32, h: u32, frames: u32, codec: &str) -> bool {
    let from = format!("nullsrc=s=128x72:r=25,format=yuv420p,geq=lum='if(gt(bitand(N\\,pow(2\\,floor(X/16)))\\,0)\\,200\\,40)+6*random(1)':cb=128:cr=128,scale={w}:{h}:flags=neighbor");
    let mut a = vec!["-y".to_string(), "-v".into(), "error".into(), "-f".into(), "lavfi".into(), "-i".into(), from, "-frames:v".into(), frames.to_string(), "-threads".into(), "4".into()];
    let more: &[&str] = match codec {
        "hevc" => &["-pix_fmt", "yuv420p10le", "-c:v", "libx265", "-preset", "ultrafast", "-crf", "20", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=250:scenecut=0:pools=4"],
        // every picture by itself, or groups of twenty
        "intra" => &["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-crf", "16", "-g", "1"],
        _ => &["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-crf", "16", "-g", "20", "-sc_threshold", "0"],
    };
    a.extend(more.iter().map(|s| s.to_string()));
    a.extend(["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"].map(String::from));
    match std::process::Command::new("ffmpeg").args(&a).arg(to).output() {
        Ok(o) => {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            true
        }
        Err(_) => {
            pn_base::skips::missing("ffmpeg");
            false
        }
    }
}
struct Rig {
    s: Session,
    b: Browser,
    h: Headless,
    _home: pn_base::Home,
}
fn step(s: &mut Session, b: &mut Browser, ui: &mut Ui) {
    if ui.cmds.get("media.import").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    let r = ui.screen();
    b.ui(ui, s, r, View::Pool);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new(p: Project) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let mut r = Rig { s: Session::new(App::new(Engine::with(Document::new(p)))), b: Browser::default(), h: Headless::new(1200.0, 700.0, 2.0), _home };
        r.idle(40);
        r
    }
    fn idle(&mut self, n: usize) {
        for _ in 0..n {
            let Rig { s, b, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui| step(s, b, ui));
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { s, b, h, .. } = self;
        h.run(script, &mut |ui| step(s, b, ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.idle(4);
    }
    fn set(&mut self, id: Id, f: impl Fn(&mut MediaItem)) {
        let app = self.s.app.clone();
        app.engine.doc.edit("t", "t", |p| { f(Arc::make_mut(p.media.get_mut(&id).unwrap())); Ok(()) }).unwrap();
        self.idle(4);
    }
    fn card(&self, name: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(name)).unwrap_or_else(|| panic!("no {name}: {}", self.h.dump())).rect
    }
    /// The number that is drawn in the picture of a card (None: something else is there).
    fn number(&mut self, card: Rect) -> Option<i64> {
        let wide = self.h.pixel_size().0 as usize;
        let px = self.h.pixels().unwrap();
        // the picture is 16:9 at the top of the card
        let (w, h) = (card.w, card.w * 9.0 / 16.0);
        let mut n = 0;
        for b in 0..8 {
            let mut v: Vec<u8> = [0.35, 0.45, 0.55]
                .iter()
                .flat_map(|fy| [0.35, 0.65].map(move |fx| (fx, *fy)))
                .map(|(fx, fy)| px[((((card.y + h * fy) * 2.0) as usize) * wide + ((card.x + w * (b as f32 + fx) / 8.0) * 2.0) as usize) * 4 + 1])
                .collect();
            v.sort();
            match v[3] {
                0..90 => {}
                150.. => n |= 1 << b,
                _ => return None,
            }
        }
        Some(n)
    }
    /// Until the card shows that number.
    fn shows(&mut self, card: Rect, n: i64, what: &str) {
        let t = Instant::now();
        let mut last = None;
        while t.elapsed() < Duration::from_secs(30) {
            self.idle(2);
            last = self.number(card);
            if last == Some(n) {
                return;
            }
        }
        panic!("{what}: the card shows {last:?} instead of {n}");
    }
}
/// The frame that stands for an item is a second in (an eighth of what is short), or its in point, and changes with it. (One that nobody chose is the key frame
/// nearest to it.)
#[test]
fn a_card_shows_its_poster_and_the_frame_under_the_pointer() {
    let d = dir("faces");
    let f = d.0.join("long.mp4");
    if !film(&f, 640, 360, 200, "intra") || !film(&d.0.join("short.mp4"), 640, 360, 40, "intra") || !film(&d.0.join("group.mp4"), 640, 360, 200, "group") {
        return;
    }
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let mut ids = vec![];
    for n in ["long.mp4", "short.mp4", "group.mp4"] {
        let mut m = pn_engine::import::item(&d.0.join(n)).unwrap();
        m.name = n.replace(".mp4", "");
        m.id = p.new_id();
        ids.push(m.id);
        p.media.insert(m.id, Arc::new(m));
    }
    let mut r = Rig::new(p);
    let (long, short) = (r.card("/long"), r.card("/short"));
    r.run("mouse 1190 690");
    r.shows(long, 25, "the poster of a long one");
    r.shows(short, 5, "the poster of a short one");
    r.set(ids[0], |m| m.mark_in = Some(R.from_frame(91)));
    r.shows(long, 91, "its in point");
    // marks on the card: two ears at the bottom of the picture, where the marks are, pointing inwards
    let ear = |r: &mut Rig, f: f32, inside: f32| -> [u8; 3] {
        r.idle(3);
        let wide = r.h.pixel_size().0 as usize;
        let px = r.h.pixels().unwrap();
        let i = ((((long.y + long.w * 9.0 / 16.0 - 2.0) * 2.0) as usize) * wide + ((long.x + long.w * f + inside) * 2.0) as usize) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    let face = long.w * 9.0 / 16.0;
    let foot = long.h - face;
    assert!(foot > 8.0 && face > 40.0, "{long:?}");
    let light = |c: [u8; 3]| c.iter().all(|v| *v > 215);
    r.set(ids[0], |m| (m.mark_in, m.mark_out) = (Some(R.from_frame(50)), Some(R.from_frame(150))));
    // (the picture is dark where it may not be taken for an ear: frame 50 is 2, 16 and 32 of the bars, at a quarter is bar 2, at three quarters bar 5)
    r.shows(long, 50, "the new in point");
    let (a, b) = (ear(&mut r, 0.25, 2.0), ear(&mut r, 0.75, -2.0));
    r.set(ids[0], |m| m.mark_out = None);
    let gone = ear(&mut r, 0.75, -2.0);
    r.set(ids[0], |m| (m.mark_in, m.mark_out) = (None, Some(R.from_frame(150))));
    r.shows(long, 25, "the poster again");
    let gone_in = ear(&mut r, 0.25, 2.0);
    assert!(light(a) && light(b), "no marks on the card: {a:?} {b:?}");
    assert!(gone != b && gone_in != a, "what stands there is no mark: {gone:?} {gone_in:?}");
    r.set(ids[0], |m| m.mark_out = None);
    // skimming: the frame under the pointer, on the card and in the viewer
    r.s.toggles.skim = true;
    for x in [0.02f32, 0.333, 0.5, 0.71, 0.985] {
        r.run(&format!("mouse {} {}", long.x + long.w * x, long.y + 12.0));
        // where the pointer is on the pixel grid
        let want = ((r.h.ui.input.mouse.x - long.x) / long.w * 200.0).floor() as i64;
        r.shows(long, want, &format!("skimmed at {x}"));
        let t = Instant::now();
        let source = r.s.app.engine.source.clone();
        loop {
            r.idle(1);
            if source.peeked() == Some(R.from_frame(want)) && source.current().is_some_and(|f| f.frame == want && f.complete) {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(30), "the viewer shows {:?}, {:?} is peeked at", source.current().map(|f| f.frame), source.peeked().map(|t| R.to_frame(t)));
        }
        let shown = source.current().unwrap();
        let i = pn_render::output::read_image(&pn_gpu::gpu().background, &shown.tex, &shown.out_space).unwrap();
        let n: i64 = (0..8).map(|b| if i.px[((i.h / 2) * i.w + (b * 2 + 1) * i.w / 16) as usize][1] > 0.45 { 1 << b } else { 0 }).sum();
        assert_eq!(n, want, "the picture in the viewer");
    }
    // the pointer goes away: the poster again
    r.run("mouse 1190 690");
    r.shows(long, 25, "the poster, skimmed no more");
    // of groups of pictures too: the key frame that is nearest until the pointer rests, then the frame itself, as the viewer
    let group = r.card("/group");
    r.shows(group, 20, "the poster of groups of twenty");
    for x in [0.13f32, 0.62, 0.94] {
        r.run(&format!("mouse {} {}", group.x + group.w * x, group.y + 12.0));
        let want = ((r.h.ui.input.mouse.x - group.x) / group.w * 200.0).floor() as i64;
        r.shows(group, want, "the frame under the pointer, between two key frames");
        let t = Instant::now();
        while !r.s.app.engine.source.current().is_some_and(|f| f.frame == want && f.complete) {
            r.idle(1);
            assert!(t.elapsed() < Duration::from_secs(30), "the viewer does not come to {want}");
        }
        let shown = r.s.app.engine.source.current().unwrap();
        let i = pn_render::output::read_image(&pn_gpu::gpu().background, &shown.tex, &shown.out_space).unwrap();
        let n: i64 = (0..8).map(|b| if i.px[((i.h / 2) * i.w + (b * 2 + 1) * i.w / 16) as usize][1] > 0.45 { 1 << b } else { 0 }).sum();
        assert_eq!(n, want, "the picture in the viewer");
    }
}
/// A picture is asked for where its card is seen and not for the rest of the pool; what is scrolled to gets its own.
#[test]
fn pictures_are_made_for_what_is_seen() {
    let d = dir("lazy");
    let f = d.0.join("one.mp4");
    if !film(&f, 320, 180, 40, "intra") {
        return;
    }
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let one = std::fs::read(&f).unwrap();
    for k in 0..240u32 {
        let to = d.0.join(format!("clip{k:03}.mp4"));
        // each is another file: a box behind its end that says which
        let mut b = one.clone();
        b.extend([&12u32.to_be_bytes()[..], &b"free"[..], &k.to_be_bytes()[..]].concat());
        std::fs::write(&to, b).unwrap();
        let mut m = pn_engine::import::item(&to).unwrap();
        m.id = p.new_id();
        m.name = format!("clip{k:03}");
        p.media.insert(m.id, Arc::new(m));
    }
    let mut r = Rig::new(p);
    let seen = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("/clip")).filter(|n| n.path.rsplit('/').next().is_some_and(|x| x.len() == 7)).count();
    let rest = |r: &mut Rig| {
        let t = Instant::now();
        loop {
            r.idle(5);
            let s = r.s.app.engine.thumbs.stats();
            if s.waiting + s.running == 0 && s.ready > 0 {
                return s.ready;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{} {} {}", s.ready, s.waiting, s.running);
        }
    };
    let (n, cards) = (rest(&mut r), seen(&r));
    assert!(cards > 8 && cards < 100, "{cards}");
    assert!(n >= cards.min(8) && n <= cards + 24, "{n} pictures for {cards} cards that are seen (of 240)");
    for _ in 0..3 {
        r.h.event(pn_ui::prelude::Event::Scroll { pos: pn_ui::prelude::vec2(700.0, 400.0), delta: pn_ui::prelude::vec2(0.0, -900.0), precise: true, phase: pn_ui::prelude::Phase::Changed });
        r.idle(6);
    }
    let more = rest(&mut r);
    assert!(more > n && more < 200, "{n}, then {more}");
}
/// The table has a row for everything of the pool: media, timelines and bins, with what they are called.
#[test]
fn the_table_has_a_row_for_everything() {
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    for k in 0..6 {
        let mut m = MediaItem { name: format!("ITEM_{k}"), path: format!("/nowhere/{k}.mov"), ..Default::default() };
        m.info.duration = Time::SECOND * 5;
        m.info.video.push(VideoStream { width: 1920, height: 1080, rate: R, frames: 125, ..Default::default() });
        p.add_media(m);
    }
    for n in ["Assembly", "Trailer"] {
        p.add_sequence(Sequence { name: n.into(), rate: R, width: 1920, height: 1080, ..Default::default() });
    }
    let mut r = Rig::new(p);
    r.s.app.call(&pn_commands::Ctx::none(), "media_set", serde_json::json!({"op": "bin_create", "name": "Day 1"})).unwrap();
    r.idle(10);
    r.run("click browser.table");
    r.idle(10);
    let list: Vec<(Obj, String)> = r.b.pool_list().iter().map(|o| (o.clone(), r.s.name(o))).collect();
    assert_eq!(list.len(), 9, "{list:?}");
    let dump = r.h.dump();
    let mut at = vec![];
    for (o, n) in &list {
        let row = r.h.tree().nodes.iter().find(|x| x.path.contains("pool/table") && (x.label == *n || x.value == *n));
        let row = row.unwrap_or_else(|| panic!("no row of {o:?} '{n}'\n{dump}"));
        at.push((row.rect.y, n.clone()));
    }
    // one below the other, in the order of the list
    assert!(at.windows(2).all(|w| w[0].0 + 20.0 <= w[1].0), "{at:?}");
}
/// On a quiet Mac : skimming a card of 4K HEVC, 95 of 100 frames are in the viewer within 50 ms.
#[test]
#[ignore = "measures time: a quiet Mac"]
fn skimming_4k_takes_less_than_fifty_milliseconds() {
    // as the main thread of the application
    pn_base::sys::set_thread_qos(pn_base::sys::Qos::UserInteractive);
    let d = dir("latency");
    let f = d.0.join("big.mp4");
    if !film(&f, 3840, 2160, 250, "hevc") {
        return;
    }
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let mut m = pn_engine::import::item(&f).unwrap();
    m.name = "big".into();
    m.id = p.new_id();
    p.media.insert(m.id, Arc::new(m));
    let mut r = Rig::new(p);
    let card = r.card("/big");
    r.s.toggles.skim = true;
    let source = r.s.app.engine.source.clone();
    let mut g = 7u64;
    let mut ms = vec![];
    let mut last = -1;
    while ms.len() < 200 {
        g = g.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let x = card.x + 2.0 + (card.w - 4.0) * ((g >> 33) as f32 / (1u64 << 31) as f32);
        let want = ((x - card.x) / card.w * 250.0).floor() as i64;
        if (want - last).abs() < 3 {
            continue;
        }
        last = want;
        let t = Instant::now();
        r.h.mouse_move(x, card.y + 12.0);
        loop {
            let Rig { s, b, h, .. } = &mut r;
            h.step(1.0 / 120.0, &mut |ui| step(s, b, ui));
            if source.current().is_some_and(|f| f.frame == want && f.complete) {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "frame {want} never came");
            std::thread::sleep(Duration::from_micros(500));
        }
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    ms.sort_by(f64::total_cmp);
    println!("200 places skimmed: median {:.1} ms, p95 {:.1} ms, worst {:.1} ms", ms[100], ms[190], ms[199]);
    assert!(ms[190] < 50.0, "p95 {:.1} ms", ms[190]);
}
/// The criterion of `media-pool`, on a quiet Mac and in release : 5,000 items are scrolled as cards and as a table, 99 of 100 frames take
/// the main thread less than 16.6 ms, building and encoding.
#[test]
#[ignore = "measures time: a quiet Mac, release"]
fn five_thousand_items_are_scrolled() {
    // as the main thread of the application
    pn_base::sys::set_thread_qos(pn_base::sys::Qos::UserInteractive);
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    for k in 0..5000 {
        let mut m = MediaItem { name: format!("CLIP_{k:05}"), path: format!("/nowhere/CLIP_{k:05}.mov"), ..Default::default() };
        m.info.duration = Time::SECOND * 5;
        m.info.video.push(VideoStream { width: 3840, height: 2160, rate: R, frames: 125, codec: "prores_422_hq".into(), ..Default::default() });
        p.add_media(m);
    }
    let mut r = Rig::new(p);
    r.idle(60);
    assert_eq!(r.b.pool_list().len(), 5000);
    for table in [false, true] {
        if table {
            r.run("click browser.table");
        }
        let mut ms = vec![];
        for k in 0..400 {
            let delta = pn_ui::prelude::vec2(0.0, if k < 300 { -260.0 } else { 900.0 });
            r.h.event(pn_ui::prelude::Event::Scroll { pos: pn_ui::prelude::vec2(700.0, 400.0), delta, precise: true, phase: pn_ui::prelude::Phase::Changed });
            let Rig { s, b, h, .. } = &mut r;
            h.step(1.0 / 60.0, &mut |ui| step(s, b, ui));
            let (encode, _) = h.render_timed(pn_gpu::fmt::BGR10A2).unwrap();
            ms.push(h.cpu_ms + encode);
        }
        ms.sort_by(f64::total_cmp);
        println!("{}: median {:.2} ms, p99 {:.2}, worst {:.2}", if table { "table" } else { "cards" }, ms[200], ms[396], ms[399]);
        assert!(ms[396] < 16.6, "p99 {:.2} ms", ms[396]);
    }
}
