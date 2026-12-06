//! Further windows and displays (4.10, 4.11): the second window, a clean picture on another display, the picture on the whole display.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::{Display, WindowKind};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::displays;
use pn_views::win::Second;
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
fn display(id: u32, main: bool, w: f32, h: f32, scale: f32, headroom: f32) -> Display {
    Display { id, name: format!("Display {id}"), size: vec2(w, h), scale, main, hz: 60.0, headroom, now: headroom, reference: 0.0 }
}
fn two() -> Vec<Display> {
    vec![display(1, true, 1728.0, 1117.0, 2.0, 1.0), display(2, false, 1280.0, 720.0, 1.0, 4.0)]
}
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new(d: Vec<Display>, output: &str) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project::default();
        p.color.output = output.into();
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: R.from_frame(1000), ..Default::default() };
        c.gen_params.set(schemas::generator("solid").unwrap(), "color", [0.5, 0.5, 0.5, 1.0], None).unwrap();
        let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
        p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
        let sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.engine.sound.set_silent();
        let mut h = Headless::new(1728.0, 1077.0, 1.0);
        h.platform().inset = 84.0;
        h.platform().displays = d;
        let mut r = Rig { sh, h, _home };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, mut f: impl FnMut(&mut Rig) -> bool) {
        let t = Instant::now();
        loop {
            self.step();
            if f(self) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}");
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    /// Open windows: key and what they are.
    fn windows(&mut self) -> Vec<(String, WindowKind)> {
        self.h.platform().windows.iter().map(|w| (w.key.clone(), w.opts.kind.clone())).collect()
    }
    fn keys(&mut self) -> Vec<String> {
        self.windows().into_iter().map(|w| w.0).collect()
    }
    fn has(&self, path: &str) -> bool {
        self.h.tree().find(path).is_some()
    }
    fn edr(&mut self, key: &str) -> bool {
        let id = self.h.ui.window_named(key).expect("a window");
        self.h.platform().edr.contains(&id)
    }
    fn save(&mut self, key: &str, name: &str) {
        if let Ok(d) = std::env::var("POUNCE_SHOTS") {
            self.h.save_window_png(key, format!("{d}/{name}.png")).unwrap();
        }
    }
    /// The frame of the playhead has been rendered at the size that was asked for.
    fn ready(&mut self) {
        let pb = self.sh.s.app.engine.playback.clone();
        self.until("the picture", |_| {
            let v = pb.view();
            pb.current().is_some_and(|c| (c.tex.width(), c.tex.height()) == (v.w, v.h) && c.frame == R.to_frame(pb.position()))
        });
        self.settle();
    }
}
#[test]
fn the_second_window_opens_closes_and_remembers_its_layout() {
    let mut r = Rig::new(two(), "rec709-g24");
    assert!(r.windows().is_empty());
    assert!(r.has("top/window.second"), "the button is there: {}", r.h.dump());
    r.run("click top/window.second");
    assert_eq!(r.windows(), vec![("second".to_string(), WindowKind::Window)]);
    assert!(r.has("second/reference"), "{}", r.h.dump());
    r.run("command window.second");
    assert!(r.windows().is_empty() && r.sh.s.win.second.is_none());
    // every layout, beside a page that shows the same panels
    r.run("command window.second");
    r.sh.s.page = Page::Color;
    r.settle();
    for l in Second::ALL {
        let name = ["Reference", "Scopes", "Grade", "Media", "Mixer"][l as usize];
        let tab = r.h.tree().nodes.iter().find(|n| n.path.starts_with("second/") && n.label == name).map(|n| n.path.clone());
        r.run(&format!("click {}", tab.unwrap_or_else(|| panic!("no tab {name}:\n{}", r.h.dump()))));
        assert_eq!(r.sh.s.win.second, Some(l));
        assert_eq!(r.has("second/reference"), matches!(l, Second::Reference | Second::Scopes | Second::Grade), "{name}");
        r.ready();
        r.save("second", &format!("second-{name}"));
    }
    // the person closes it: it opens again as it was
    r.h.platform().windows[0].close = true;
    r.settle();
    assert!(r.windows().is_empty() && r.sh.s.win.second.is_none());
    r.run("key ctrl+cmd+2");
    assert_eq!(r.sh.s.win.second, Some(Second::Mixer));
    r.run("key ctrl+cmd+2");
    // with another display it has no history
    r.h.platform().displays[1] = display(7, false, 1080.0, 1920.0, 1.0, 1.0);
    r.run("key ctrl+cmd+2");
    assert_eq!(r.sh.s.win.second, Some(Second::Reference));
    // portrait layouts
    let id = r.h.ui.window_named("second").unwrap();
    r.h.platform().windows.iter_mut().find(|w| w.id == id).unwrap().size = vec2(1080.0, 1888.0);
    for l in Second::ALL {
        let Rig { sh, h, .. } = &mut r;
        displays::set_layout(&mut h.ui, &mut sh.s, l);
        r.settle();
        assert_eq!(r.sh.s.win.second, Some(l));
    }
}
#[test]
fn one_state_in_two_windows() {
    let mut r = Rig::new(two(), "rec709-g24");
    r.run("command window.second");
    let pb = r.sh.s.app.engine.playback.clone();
    // keys work wherever the pointer is
    r.run("window second\nmouse 400 300\nkey right\nkey right");
    assert_eq!(R.to_frame(pb.position()), 2);
    r.run("key cmd+k");
    assert!(r.h.dump().contains("palette"), "the palette opens in the main window");
    r.run("key escape");
    // closing the project closes the windows
    r.sh.s.app.engine.doc.reset(Project::default());
    r.settle();
    r.sh.s.open = false;
    r.settle();
    assert!(r.windows().is_empty());
}
#[test]
fn a_clean_picture_on_another_display() {
    let mut r = Rig::new(two(), "rec709-g24");
    // everything that may lie over the picture is on
    r.sh.s.overlays.safe = true;
    r.sh.s.overlays.false_color = true;
    let clip = r.sh.s.seq().unwrap().video[0].clips[0].id;
    r.sh.s.click(Obj::Clip(clip), None);
    r.settle();
    r.run("command viewer.feed");
    assert_eq!(r.windows(), vec![("feed2".to_string(), WindowKind::Display(2))]);
    r.ready();
    let n: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.starts_with("feed2/")).map(|n| n.path.clone()).collect();
    assert_eq!(n, vec!["feed2/reference"], "nothing but the picture");
    let rect = r.h.tree().find("feed2/reference").unwrap().rect;
    assert_eq!((rect.w, rect.h), (1280.0, 720.0), "it fills a display of its shape");
    r.save("feed2", "feed");
    let px = r.h.window_pixels("feed2").unwrap().2;
    let mid = &px[((360 * 1280 + 640) * 4)..][..3];
    assert!(mid[0] > 60 && mid[0] == mid[1] && mid[1] == mid[2], "no false colour: {mid:?}");
    let corner = &px[((36 * 1280 + 64) * 4)..][..3];
    assert!((0..3).all(|i| corner[i].abs_diff(mid[i]) <= 2), "no safe area: {corner:?} {mid:?}");
    // enough pixels for the larger of the two
    assert!(r.sh.s.app.engine.playback.view().w >= 1280);
    // an ordinary picture needs no extra light
    assert!(!r.edr("feed2"));
    r.run("command viewer.feed");
    assert!(r.windows().is_empty());
}
#[test]
fn hdr_asks_for_the_extra_light_of_its_own_display() {
    let mut r = Rig::new(two(), "pq");
    r.sh.s.app.engine.doc.edit("peak", "", |p| { p.color.peak_nits = 1000.0; Ok(()) }).unwrap();
    r.run("command viewer.feed");
    r.ready();
    assert!(r.edr("feed2"));
    // a display that has none is not asked
    r.h.platform().displays[1].headroom = 1.0;
    r.settle();
    assert!(!r.edr("feed2"));
    r.h.platform().displays[1].headroom = 4.0;
    r.settle();
    assert!(r.edr("feed2"));
    // back to an ordinary picture
    r.sh.s.app.engine.doc.edit("output", "", |p| { p.color.output = "rec709-g24".into(); Ok(()) }).unwrap();
    r.ready();
    r.until("no extra light", |r| !r.edr("feed2"));
}
#[test]
fn displays_come_and_go() {
    let mut r = Rig::new(two(), "rec709-g24");
    r.run("command viewer.feed");
    r.ready();
    assert_eq!(r.keys(), ["feed2"]);
    // unplugged: closed, nothing else happens
    let pb = r.sh.s.app.engine.playback.clone();
    pb.play(1.0);
    r.h.platform().displays.truncate(1);
    r.h.platform().windows[0].close = true;
    r.settle();
    assert!(r.windows().is_empty());
    assert!(pb.is_playing());
    assert!(r.h.ui.cmds.reason("viewer.feed").is_some_and(|w| w.contains("Only one")), "and why there is none");
    // plugged in again, with another number: it is the same display
    r.h.platform().displays.push(Display { id: 9, ..display(2, false, 1280.0, 720.0, 1.0, 4.0) });
    r.settle();
    assert_eq!(r.windows(), vec![("feed9".to_string(), WindowKind::Display(9))]);
    // the main window moves there: it is not covered
    for d in &mut r.h.platform().displays {
        d.main = !d.main;
    }
    r.settle();
    assert!(r.windows().is_empty());
    for d in &mut r.h.platform().displays {
        d.main = !d.main;
    }
    r.settle();
    assert_eq!(r.keys(), ["feed9"]);
    // off is off, also the next time it is plugged in
    r.run("command viewer.feed");
    r.h.platform().displays.truncate(1);
    r.settle();
    r.h.platform().displays.push(display(2, false, 1280.0, 720.0, 1.0, 4.0));
    r.settle();
    assert!(r.windows().is_empty());
    pb.pause();
}
#[test]
fn the_button_lists_the_displays() {
    let mut d = two();
    d.push(display(3, false, 1920.0, 1080.0, 1.0, 1.0));
    let mut r = Rig::new(d, "rec709-g24");
    r.run("rclick top/window.second");
    let item = |r: &Rig, t: &str| r.h.tree().nodes.iter().find(|n| n.label.contains(t)).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {t}:\n{}", r.h.dump()));
    assert!(!r.h.dump().contains("Picture on Display 1"), "not over the main window");
    let i = item(&r, "Picture on Display 3");
    r.run(&format!("click {i}"));
    assert_eq!(r.keys(), ["feed3"]);
    r.run("rclick top/window.second");
    let i = item(&r, "Picture on Display 2");
    r.run(&format!("click {i}"));
    let mut k = r.keys();
    k.sort();
    assert_eq!(k, ["feed2", "feed3"]);
    // the command takes all of them away and brings the last one back
    r.run("command viewer.feed");
    assert!(r.windows().is_empty());
    r.run("command viewer.feed");
    assert_eq!(r.keys(), ["feed2"]);
}
#[test]
fn the_picture_comes_also_when_the_page_shows_no_viewer() {
    let mut r = Rig::new(two(), "rec709-g24");
    r.ready();
    r.sh.s.win.max = Some(pn_views::layout::PanelId::Timeline);
    r.settle();
    assert!(!r.has("viewer/program"), "{}", r.h.dump());
    r.run("command viewer.feed");
    r.ready();
    let v = r.sh.s.app.engine.playback.view();
    assert_eq!((v.w, v.h), (1280, 720));
    let px = r.h.window_pixels("feed2").unwrap().2;
    assert!(px[(360 * 1280 + 640) * 4] > 60);
    // and when both show it, it is made for the larger one
    r.run("command window.second");
    r.ready();
    assert_eq!(r.sh.s.app.engine.playback.view().w, 1280);
}
#[test]
fn the_picture_on_the_whole_display_and_back() {
    let mut r = Rig::new(two(), "rec709-g24");
    r.ready();
    let pb = r.sh.s.app.engine.playback.clone();
    pb.play(1.0);
    r.until("it plays", |_| pb.current().is_some_and(|f| f.frame > 2));
    r.run("key shift+cmd+f");
    assert_eq!(r.windows(), vec![("cinema".to_string(), WindowKind::Display(1))]);
    assert!(pb.is_playing(), "entering does not stop it");
    assert!(r.has("cinema/viewer/program"), "{}", r.h.dump());
    assert!(!r.h.platform().log.iter().any(|l| l.contains("fullscreen")), "the window itself stays as it is");
    // all keys work
    r.run("key space");
    assert!(!pb.is_playing());
    let at = R.to_frame(pb.position());
    r.run("key right");
    assert_eq!(R.to_frame(pb.position()), at + 1);
    // timecode and transport come with the pointer
    r.run("window cinema\nmouse 300 300\nmouse 320 300");
    assert!(r.has("cinema/timecode") || r.h.dump().contains("cinema/play.toggle"), "{}", r.h.dump());
    let sel = r.sh.s.sel.to_vec();
    r.run("key escape");
    assert!(r.windows().is_empty() && !r.sh.s.win.cinema);
    assert!(r.h.dump().contains("viewer/program") && r.sh.s.page == Page::Edit, "{}", r.h.dump());
    assert_eq!(r.sh.s.sel.to_vec(), sel);
    assert_eq!(R.to_frame(pb.position()), at + 1, "leaving changes nothing");
    // the display goes away while it is shown
    r.run("key shift+cmd+f");
    r.h.platform().windows[0].close = true;
    r.settle();
    assert!(!r.sh.s.win.cinema && r.windows().is_empty());
    // together with the other windows
    r.run("command viewer.feed\ncommand window.second\nkey shift+cmd+f");
    let mut k = r.keys();
    k.sort();
    assert_eq!(k, ["cinema", "feed2", "second"]);
    r.run("key escape");
    assert_eq!(r.keys().len(), 2);
}
/// The Mac is about to sleep, and wakes: playing stops, and what is rendered waits until it is awake. (What the engine does then is in commands b_faults.)
#[test]
fn the_window_hears_of_sleep() {
    use pn_engine::export::{ExportSettings, Kind};
    use pn_ui::shell::{App as Host, AppEvent};
    let mut r = Rig::new(two(), "rec709-g24");
    let e = r.sh.s.app.engine.clone();
    let mut say = |x: AppEvent| {
        let Rig { sh, h, .. } = &mut r;
        Host::event(sh, x, &mut h.ui)
    };
    e.playback.play(1.0);
    say(AppEvent::WillSleep);
    assert!(!e.playback.is_playing());
    let dir = std::env::temp_dir().join(format!("pn-asleep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let set = ExportSettings { kind: Kind::ImageSequence, image_format: pn_media::ImageFormat::Png8, width: 64, height: 0, audio: pn_media::AudioCodec::None, ..Default::default() };
    let id = e.exporter.add(e.project().active_sequence, &dir.join("f.png").to_string_lossy(), set, Some((Time::ZERO, R.from_frame(3)))).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(e.exporter.status(id).unwrap().state, JobState::Queued, "nothing begins while the Mac sleeps");
    say(AppEvent::Woke);
    assert_eq!(e.exporter.wait(id, Duration::from_secs(30)).unwrap().state, JobState::Done);
    std::fs::remove_dir_all(&dir).unwrap();
}
/// What the system tells about volumes and the application reaches the files.
#[test]
fn volumes_and_the_background_let_go_of_files() {
    use pn_ui::shell::{App as Host, AppEvent};
    let mut r = Rig::new(two(), "rec709-g24");
    let e = r.sh.s.app.engine.clone();
    let mut say = |x: AppEvent| {
        let Rig { sh, h, .. } = &mut r;
        Host::event(sh, x, &mut h.ui)
    };
    let n = e.frames.released();
    say(AppEvent::WillUnmount("/Volumes/CARD".into()));
    assert_eq!(e.frames.released(), n + 1);
    // what is played keeps its files, so that the system refuses; another volume goes; one that is gone is let go of in any case
    e.doc
        .edit("media", "", |p| {
            let m = p.add_media(MediaItem { path: "/Volumes/CARD/a.mov".into(), offline: true, ..Default::default() });
            let c = Clip { id: p.new_id(), media: m, start: R.from_frame(1000), dur: R.from_frame(50), ..Default::default() };
            let q = p.active_sequence;
            Arc::make_mut(&mut p.seq_mut(q)?.video[0]).clips.push(Arc::new(c));
            Ok(())
        })
        .unwrap();
    e.playback.play(1.0);
    assert!(e.playback.is_playing());
    say(AppEvent::WillUnmount("/Volumes/CARD".into()));
    assert_eq!(e.frames.released(), n + 1, "played");
    say(AppEvent::WillUnmount("/Volumes/OTHER".into()));
    assert_eq!(e.frames.released(), n + 2, "another one");
    say(AppEvent::Unmounted("/Volumes/CARD".into()));
    let t = std::time::Instant::now();
    while e.frames.released() < n + 3 {
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "gone");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    e.playback.pause();
    say(AppEvent::WillUnmount("/Volumes/CARD".into()));
    assert_eq!(e.frames.released(), n + 4, "paused");
    say(AppEvent::Active(false));
    assert!(e.frames.away());
    say(AppEvent::Active(true));
    assert!(!e.frames.away());
}
/// The picture on the display, its upper part and the middle of it.
fn on_the_display(r: &mut Rig) -> (Vec<u8>, [u8; 3]) {
    let (w, h, px) = r.h.window_pixels("cinema").unwrap();
    let i = (((h / 2 + 7) * w + w / 2 + 11) * 4) as usize;
    let mid = [px[i], px[i + 1], px[i + 2]];
    // (the transport comes and goes at the bottom, with the pointer)
    let top = (h * 9 / 10 * w * 4) as usize;
    (px[..top].to_vec(), mid)
}
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3)
}
/// play-fullscreen: the source that is driven is on the whole display, with its own keys; when the program is driven it is the program.
#[test]
fn a_source_on_the_whole_display() {
    let mut r = Rig::new(two(), "srgb");
    r.sh.s.overlays.controls = false;
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("display-source-{}.png", std::process::id()));
    std::fs::write(&path, pn_ui::render::png::encode_rgba(160, 90, &[40, 200, 90, 255].repeat(160 * 90))).unwrap();
    let m = r.sh.s.app.call(&pn_commands::Ctx::none(), "media_import", serde_json::json!({"paths": [path]})).unwrap().json["imported"][0]["id"].as_str().unwrap()[6..].parse::<pn_base::Id>().unwrap();
    r.settle();
    r.sh.s.show_source(m);
    r.sh.s.click(Obj::Media(m), None);
    r.settle();
    r.ready();
    let (pb, src) = (r.sh.s.app.engine.playback.clone(), r.sh.s.app.engine.source.clone());
    let rate = src.sequence().unwrap().rate;
    src.seek(rate.from_frame(12), false);
    r.settle();
    r.run("key shift+cmd+f");
    assert!(r.has("cinema/viewer/source") && !r.has("cinema/viewer/program"), "{}", r.h.dump());
    r.until("the source on the display", |r| near(on_the_display(r).1, [40, 200, 90]));
    let at = R.to_frame(pb.position());
    r.run("key right\nkey right");
    assert_eq!((rate.to_frame(src.position()), R.to_frame(pb.position())), (14, at), "its keys");
    r.run("key space");
    assert!(src.is_playing() && !pb.is_playing());
    r.run("key k");
    src.seek(rate.from_frame(14), false);
    r.run("key escape");
    assert!(r.windows().is_empty() && rate.to_frame(src.position()) == 14 && r.sh.s.sel.to_vec() == [Obj::Media(m)]);
    // the program
    let clip = r.sh.s.f.p.active().unwrap().video[0].clips[0].id;
    r.sh.s.click(Obj::Clip(clip), None);
    r.settle();
    r.run("key shift+cmd+f");
    assert!(r.has("cinema/viewer/program") && !r.has("cinema/viewer/source"));
    r.until("the program on the display", |r| { let v = on_the_display(r).1; v[0].abs_diff(v[1]) <= 2 && v[1].abs_diff(v[2]) <= 2 });
}
/// play-fullscreen: overlays go on and off while the picture is on the whole display, and are drawn there.
#[test]
fn overlays_on_the_whole_display() {
    let mut r = Rig::new(two(), "rec709-g24");
    r.sh.s.overlays.controls = false;
    r.ready();
    r.run("key shift+cmd+f");
    r.ready();
    r.until("the picture", |r| on_the_display(r).1[0] > 60);
    let plain = on_the_display(&mut r).0;
    let differ = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > 8)).count();
    for (key, id) in [("alt+1", "viewer.safe"), ("alt+2", "viewer.guides"), ("alt+3", "viewer.falseColor"), ("alt+8", "viewer.data")] {
        if id == "viewer.guides" {
            r.sh.s.viewer.guides.thirds = true;
        }
        r.run(&format!("key {key}"));
        r.settle();
        let on = on_the_display(&mut r).0;
        assert!(differ(&plain, &on) > 400, "{id}: {}", differ(&plain, &on));
        assert!(r.sh.s.win.cinema, "{id}: it stays there");
        r.run(&format!("key {key}"));
        let t0 = Instant::now();
        loop {
            r.settle();
            let now = on_the_display(&mut r).0;
            let n = differ(&plain, &now);
            if n == 0 {
                break;
            }
            let w = r.h.window_pixels("cinema").unwrap().0 as usize;
            let at: Vec<(usize, usize)> = plain.chunks(4).zip(now.chunks(4)).enumerate().filter(|(_, (a, b))| (0..3).any(|k| a[k].abs_diff(b[k]) > 8)).map(|(i, _)| (i % w, i / w)).collect();
            let b = (at.iter().map(|p| p.0).min(), at.iter().map(|p| p.0).max(), at.iter().map(|p| p.1).min(), at.iter().map(|p| p.1).max());
            assert!(t0.elapsed() < Duration::from_secs(20), "{id} is off again: {n} points differ in {b:?}");
        }
    }
}
/// play-fullscreen: entering and leaving keep the speed and the direction of what plays, the place of what does not, and what has the keyboard.
#[test]
fn entering_and_leaving_keep_rate_and_focus() {
    let mut r = Rig::new(two(), "rec709-g24");
    r.ready();
    let pb = r.sh.s.app.engine.playback.clone();
    for (keys, speed) in [("key l\nkey l", 2.0), ("key j", -1.0), ("key shift+l", 0.5), ("key l", 1.0)] {
        pb.seek(R.from_frame(500), false);
        r.run(keys);
        assert_eq!((pb.is_playing(), pb.state().speed), (true, speed), "{keys}");
        for what in ["entering", "leaving"] {
            let before = pb.position();
            r.run("key shift+cmd+f");
            assert_eq!((pb.is_playing(), pb.state().speed, r.sh.s.win.cinema), (true, speed, what == "entering"), "{what} at {speed}");
            let moved = (pb.position() - before).secs();
            assert!(moved * speed >= 0.0 && moved.abs() < 5.0, "{what} at {speed}: it goes on, by {moved} s");
        }
        // by Esc as well
        r.run("key shift+cmd+f\nkey escape");
        assert_eq!((pb.is_playing(), pb.state().speed, r.sh.s.win.cinema), (true, speed, false));
        r.run("key k");
        assert!(!pb.is_playing());
    }
    // what has the keyboard: a control of the inspector, of the timeline, of the browser; and none
    let all: Vec<(String, pn_ui::core::Id)> = r.h.tree().nodes.iter().map(|x| (x.path.clone(), x.id)).filter(|x| !x.1.is_none()).collect();
    let mut some = vec![];
    for (n, id) in all {
        r.h.ui.set_focus(id, true);
        r.settle();
        let part = n.split('/').take(2).collect::<Vec<_>>().join("/");
        // (a field that is typed in gives the keyboard back at any command)
        if r.h.focus() == id && !r.h.ui.editing_text() && !n.ends_with("timecode") && !some.iter().any(|s: &(String, _)| s.0.starts_with(&part)) {
            some.push((n, id));
        }
    }
    assert!(some.len() >= 6 && some.iter().any(|s| s.0.starts_with("edit/")), "{some:?}");
    for (what, id) in some.into_iter().chain([("nothing".to_string(), pn_ui::core::Id::NONE)]) {
        r.h.ui.set_focus(id, true);
        r.settle();
        assert_eq!(r.h.focus(), id, "{what} has it");
        let (sel, at) = (r.sh.s.sel.to_vec(), pb.position());
        r.run("key shift+cmd+f");
        assert!(r.sh.s.win.cinema);
        r.settle();
        r.run("key shift+cmd+f");
        r.settle();
        assert!(!r.sh.s.win.cinema);
        assert_eq!((r.h.focus(), r.sh.s.sel.to_vec(), pb.position()), (id, sel, at), "{what} has it again");
    }
}
/// play-fullscreen: the output of a node on the whole display: the one that is the subject, as it changes, also while it plays; off it is the whole grade.
#[test]
fn the_output_of_a_node_on_the_whole_display() {
    let mut r = Rig::new(two(), "srgb");
    r.sh.s.overlays.controls = false;
    let clip = r.sh.s.f.p.active().unwrap().video[0].clips[0].id;
    let call = |r: &Rig, tool: &str, a: serde_json::Value| r.sh.s.app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let c = format!("clip:{clip}");
    r.settle();
    assert_eq!(r.h.ui.cmds.reason("viewer.node").unwrap_or_default(), "Choose a node", "there is none");
    for (k, v) in [("exposure", -1.5), ("exposure", 1.0), ("exposure", -2.5)] {
        call(&r, "grade_node", serde_json::json!({"op": "add", "clip": c}));
        let n = r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().output;
        call(&r, "param_set", serde_json::json!({"target": format!("node:{clip}/{n}"), "values": {k: v}}));
    }
    let nodes: Vec<pn_base::Id> = r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().nodes.iter().map(|n| n.id).collect();
    r.sh.s.click(Obj::Clip(clip), None);
    r.ready();
    r.run("key shift+cmd+f");
    r.until("the picture", |r| on_the_display(r).1[0] > 2);
    // (on a busy machine the picture that was there stays for a while, and it is settled: it stands when it has stood for twenty looks)
    let shown = |r: &mut Rig| {
        r.settle();
        let (mut last, mut same) = ([0; 3], 0);
        for _ in 0..2000 {
            r.step();
            std::thread::sleep(Duration::from_millis(5));
            let now = on_the_display(r).1;
            same = if r.sh.s.app.engine.playback.settled() && now == last { same + 1 } else { 0 };
            if same >= 20 {
                return now;
            }
            last = now;
        }
        last
    };
    let whole = shown(&mut r);
    // what it is with the nodes behind it off
    let mut want = vec![];
    for n in &nodes {
        for x in nodes.iter().skip_while(|x| *x != n).skip(1) {
            call(&r, "param_set", serde_json::json!({"target": format!("node:{clip}/{x}"), "values": {"enabled": false}}));
        }
        want.push(shown(&mut r));
        while r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().nodes.iter().any(|n| !n.enabled) {
            assert!(r.sh.s.app.engine.doc.undo());
        }
        r.settle();
    }
    assert!((0..want.len()).all(|i| !near(want[i], want[(i + 1) % want.len()])), "{want:?}");
    r.run("command viewer.node");
    assert!(r.h.ui.cmds.is_on("viewer.node"));
    let rev = r.sh.s.app.engine.doc.revision();
    for (n, want) in nodes.iter().zip(&want) {
        r.sh.s.set_sub(Obj::Node(clip, *n));
        r.settle();
        let got = (0..20).map(|_| shown(&mut r)).find(|g| near(*g, *want)).unwrap_or_else(|| shown(&mut r));
        assert!(near(got, *want), "node {n}: {got:?}, not {want:?}");
    }
    // while it plays
    r.sh.s.set_sub(Obj::Node(clip, nodes[0]));
    let pb = r.sh.s.app.engine.playback.clone();
    r.run("key space");
    r.until("it plays", |r| pb.is_playing() && pb.current().is_some_and(|f| f.frame > 4) && near(on_the_display(r).1, want[0]));
    r.run("key k");
    // off
    r.run("command viewer.node");
    r.until("the whole picture again", |r| near(on_the_display(r).1, whole));
    assert!(r.sh.s.app.engine.doc.revision() == rev);
    r.run("key escape");
}

// -------------------------------------------------------------------- levels (cm-data-levels, monitoring)
impl Rig {
    /// The grey of the solid.
    fn grey(&mut self, v: f32) {
        self.sh.s.app.engine.doc.edit("grey", "", |p| {
            let id = p.active().unwrap().video[0].clips[0].id;
            let q = p.active().unwrap().id;
            p.clip_mut(q, id)?.gen_params.set(schemas::generator("solid").unwrap(), "color", [v, v, v, 1.0], None)
        }).unwrap();
        self.ready();
    }
    /// Middle and corner of a window, 8 bits.
    fn seen(&mut self, key: &str) -> [u8; 2] {
        self.settle();
        let (w, h, px) = self.h.window_pixels(key).unwrap();
        let at = |x: u32, y: u32| {
            let p = &px[((y * w + x) * 4) as usize..][..3];
            assert!(p[0] == p[1] && p[1] == p[2], "{p:?}");
            p[0]
        };
        [at(w / 2, h / 2), at(2, 2)]
    }
    /// The middle of the picture in the main window (what else is there says what agents do).
    fn main_picture(&mut self) -> Vec<u8> {
        self.settle();
        let (at, w, px) = (self.h.tree().find("viewer/program").unwrap().rect, self.h.pixel_size().0 as usize, self.h.pixels().unwrap());
        let rows = (at.cy() - 40.0) as usize..(at.cy() + 40.0) as usize;
        rows.flat_map(|y| px[(y * w + at.cx() as usize - 60) * 4..][..120 * 4].to_vec()).collect()
    }
    /// A command of an agent, with the window there.
    fn prefs(&mut self, v: serde_json::Value) -> Result<serde_json::Value> {
        let app = self.sh.s.app.clone();
        if app.ui.read().is_none() {
            pn_views::prefs::install(&app);
            *app.ui.write() = Some(self.sh.host.clone());
        }
        let agent = std::thread::spawn(move || app.call(&pn_commands::Ctx { actor: "agent:test", ..pn_commands::Ctx::none() }, "prefs", v).map(|o| o.json));
        self.until("the answer", |_| agent.is_finished());
        agent.join().unwrap()
    }
    fn of_levels(&mut self) -> serde_json::Value {
        self.prefs(serde_json::json!({"op": "get", "keys": ["monitor_levels"]})).unwrap()["settings"][0].clone()
    }
    fn menu_item(&mut self, label: &str) {
        let i = self.h.tree().nodes.iter().find(|n| n.label.contains(label)).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {label}:\n{}", self.h.dump()));
        self.run(&format!("click {i}"));
    }
}
/// A display that is higher than the picture: there are bars.
fn tall() -> Vec<Display> {
    vec![display(1, true, 1728.0, 1117.0, 2.0, 1.0), display(2, false, 1280.0, 800.0, 1.0, 4.0), display(3, false, 1280.0, 800.0, 1.0, 1.0)]
}
/// cm-monitor-lut: a LUT of the viewers, of the picture on other displays or of the scopes is seen there and nowhere else; the viewer says that it has one, also
/// when its file is gone, and shows the picture then.
#[test]
fn a_lut_is_on_its_surface_alone() {
    let mut r = Rig::new(tall(), "rec709-g24");
    r.grey(0.25);
    r.run("command page.color");
    r.run("rclick top/window.second");
    r.menu_item("Picture on Display 2");
    r.ready();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let file = dir.join(format!("turned-{}.cube", std::process::id()));
    let mut l = pn_color::Lut::identity(2);
    l.table.iter_mut().for_each(|v| *v = v.map(|v| 1.0 - v));
    std::fs::write(&file, l.to_cube()).unwrap();
    let file = file.to_string_lossy().into_owned();
    let dec = |v: u8| pn_color::Transfer::Srgb.decode(v as f64 / 255.0);
    let enc = |l: f64| (pn_color::Transfer::Srgb.encode(l) * 255.0).round() as u8;
    let turned = |v: u8| enc((1.0 - dec(v).powf(1.0 / 2.4)).powf(2.4));
    // (viewer, feed, scopes)
    fn all(r: &mut Rig) -> (u8, u8, Vec<u8>) {
        r.settle();
        let plot = r.h.tree().nodes.iter().find(|n| n.path.ends_with("scopes/0/plot")).map(|n| n.rect).expect("a scope");
        let (w, px) = (r.h.pixel_size().0 as usize, r.h.pixels().unwrap());
        let scope = (plot.y as usize + 2..plot.b() as usize - 2).flat_map(|y| px[(y * w + plot.x as usize + 2) * 4..(y * w + plot.r() as usize - 2) * 4].to_vec()).collect();
        (r.main_picture()[0], r.seen("feed2")[0], scope)
    }
    let was = all(&mut r);
    assert!((40..100).contains(&was.0) && was.1.abs_diff(was.0) <= 1, "{:?}", (was.0, was.1));
    let want = turned(was.0);
    assert!(want.abs_diff(was.0) > 60);
    let set = |r: &mut Rig, who: &str, l: &str| {
        r.sh.s.app.engine.doc.edit("lut", "", |p| {
            *p.color.monitor_lut_mut(who).unwrap() = l.into();
            Ok(())
        }).unwrap();
        // (it is read in the background)
        for _ in 0..10 {
            r.settle();
            std::thread::sleep(Duration::from_millis(20));
        }
        all(r)
    };
    for who in ColorSettings::MONITORS {
        let now = set(&mut r, who, &file);
        assert_eq!((now.0.abs_diff(if who == "viewer" { want } else { was.0 }) <= 1, now.1.abs_diff(if who == "feed" { want } else { was.1 }) <= 1, now.2 == was.2), (true, true, who != "scopes"), "{who}: {:?} {:?}", (now.0, now.1), (was.0, was.1, want));
        let badge = |r: &Rig| r.h.tree().nodes.iter().any(|n| n.path.ends_with("viewerLut"));
        assert_eq!(badge(&r), who == "viewer", "{who}");
        let back = set(&mut r, who, "");
        assert!((back.0, back.1) == (was.0, was.1) && back.2 == was.2, "{who}: back");
    }
    // all three
    for who in ColorSettings::MONITORS {
        set(&mut r, who, &file);
    }
    let now = all(&mut r);
    assert!(now.0.abs_diff(want) <= 1 && now.1.abs_diff(want) <= 1 && now.2 != was.2);
    // a LUT that is gone
    set(&mut r, "viewer", "/nowhere/gone.cube");
    assert!(all(&mut r).0.abs_diff(was.0) <= 1);
    let said: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.ends_with("viewerLut")).map(|n| n.label.clone()).collect();
    assert!(said.iter().any(|t| t.contains("LUT is missing: gone")), "{said:?}");
    std::fs::remove_file(&file).ok();
}
#[test]
fn the_levels_of_the_picture_on_a_display() {
    use serde_json::json;
    let mut r = Rig::new(tall(), "rec709-g24");
    r.grey(0.25);
    r.run("rclick top/window.second");
    r.menu_item("Picture on Display 2");
    r.run("rclick top/window.second");
    r.menu_item("Picture on Display 3");
    r.ready();
    let video = |full: u8| (16.0 + 219.0 * full as f32 / 255.0).round() as u8;
    let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
    let [was, bars] = r.seen("feed2");
    assert!((40..100).contains(&was) && bars == 0 && r.seen("feed3") == [was, 0], "the whole range at first: {was} {bars}");
    let main = r.main_picture();
    assert!(main.chunks(4).all(|p| (40..100).contains(&p[0])), "the picture is there");
    assert_eq!((r.of_levels()["value"].clone(), r.of_levels()["displays"].clone()), (json!("auto"), json!([{"name": "Display 1", "levels": "auto", "own": false}, {"name": "Display 2", "levels": "auto", "own": false}, {"name": "Display 3", "levels": "auto", "own": false}])));
    // one display, by a command: the picture and what is around it, and nothing else
    r.prefs(json!({"op": "set", "values": {"monitor_levels": {"Display 2": "video"}}})).unwrap();
    let [got, bars] = r.seen("feed2");
    assert!(near(got, video(was)) && near(bars, 16), "video levels: {got} and {bars}, of {was}");
    assert_eq!(r.seen("feed3"), [was, 0], "the other display is as it was");
    assert_eq!(r.of_levels()["displays"][1], json!({"name": "Display 2", "levels": "video", "own": true}));
    assert!(r.main_picture() == main, "the main window is as it was");
    // white and black
    for (v, want) in [(1.0, 235), (0.0, 16)] {
        r.grey(v);
        let got = r.seen("feed2");
        assert!(near(got[0], want) && near(got[1], 16), "{v}: {got:?}");
        assert_eq!(r.seen("feed3")[0], if v > 0.5 { 255 } else { 0 });
    }
    r.grey(0.25);
    // all displays, and one that says it itself
    r.prefs(json!({"op": "set", "values": {"monitor_levels": "video"}})).unwrap();
    assert!(near(r.seen("feed3")[0], video(was)));
    r.prefs(json!({"op": "set", "values": {"monitor_levels": {"Display 3 1280x800": "full"}}})).unwrap();
    assert_eq!(r.seen("feed3"), [was, 0]);
    r.prefs(json!({"op": "set", "values": {"monitor_levels": {"display 3": "auto"}}})).unwrap();
    assert!(near(r.seen("feed3")[0], video(was)), "as the others again");
    // what is not possible is refused and changes nothing
    let before = r.of_levels();
    for (v, says) in [
        (json!({"monitor_levels": {"Display 9": "video"}}), "Displays: Display 1, Display 2, Display 3"),
        (json!({"monitor_levels": "legal"}), "auto, full, video"),
        (json!({"monitor_levels": {"Display 2": "full", "Display 3": "legal"}}), "auto, full, video"),
    ] {
        let e = format!("{:#}", r.prefs(json!({"op": "set", "values": v})).unwrap_err());
        assert!(e.contains(says), "{v}: {e}");
    }
    assert_eq!(r.of_levels(), before);
    r.prefs(json!({"op": "reset", "keys": ["monitor_levels"]})).unwrap();
    assert_eq!(r.seen("feed3"), [was, 0]);
    // kept in the file of settings, by the display and not by its number
    let kept: pn_views::prefs::Prefs = serde_json::from_slice(&r.sh.s.prefs.bytes()).unwrap();
    assert_eq!((kept.monitor_levels, kept.levels("Display 2 1280x800"), kept.levels("Display 3 1280x800"), kept.displays.len()), (0, 2, 0, 0));
    r.h.platform().displays[1].id = 9;
    r.settle();
    assert!(near(r.seen("feed9")[0], video(was)), "plugged in elsewhere, it is the same display");
    // one that is not there any more can be forgotten
    r.h.platform().displays.remove(1);
    r.settle();
    assert_eq!(r.of_levels()["displays"][2], json!({"name": "Display 2 1280x800", "levels": "video", "own": true, "connected": false}));
    r.prefs(json!({"op": "set", "values": {"monitor_levels": {"Display 2 1280x800": "auto"}}})).unwrap();
    assert!(r.sh.s.prefs.monitor_levels_of.is_empty());
}
#[test]
fn the_levels_are_chosen_in_the_menu_of_the_displays() {
    let mut r = Rig::new(tall(), "rec709-g24");
    r.run("rclick top/window.second");
    r.menu_item("Picture on Display 2");
    r.grey(0.25);
    let [was, _] = r.seen("feed2");
    r.run("rclick top/window.second");
    r.menu_item("Levels on Display 2");
    assert!(r.h.dump().contains("Automatic (Full (0–255))"), "{}", r.h.dump());
    r.menu_item("Video (16–235)");
    assert_eq!((r.sh.s.prefs.levels("Display 2 1280x800"), r.sh.s.prefs.levels("Display 3 1280x800")), (2, 0));
    assert!(r.seen("feed2")[0] != was && r.seen("feed2")[1].abs_diff(16) <= 1);
    r.run("rclick top/window.second");
    r.menu_item("Levels on Display 2");
    r.menu_item("Automatic (");
    assert_eq!(r.seen("feed2"), [was, 0]);
    assert!(r.sh.s.prefs.monitor_levels_of.is_empty());
}
/// The codes are those that arrive at the display: the window goes the way of its profile. And a display with video levels is asked for no light above white.
#[test]
fn the_levels_go_by_the_profile_of_the_display() {
    let mut r = Rig::new(tall(), "pq");
    r.sh.s.app.engine.doc.edit("peak", "", |p| { p.color.peak_nits = 1000.0; Ok(()) }).unwrap();
    r.run("rclick top/window.second");
    r.menu_item("Picture on Display 2");
    r.ready();
    assert!(r.edr("feed2"));
    r.sh.s.prefs.set_levels("Display 2 1280x800", 2);
    assert!(r.seen("feed2")[1].abs_diff(16) <= 1 && !r.edr("feed2"), "a signal of SDR");
    // the same code is other light on a display of another gamma
    let d = pn_gpu::DisplayCodes::of_profile(&std::fs::read("/System/Library/ColorSync/Profiles/AdobeRGB1998.icc").unwrap()).unwrap();
    let want = (d.window([16.0 / 255.0; 3])[0] * 255.0).round() as u8;
    assert!(want.abs_diff(16) > 4, "{want}");
    r.h.platform().codes.insert(2, Arc::new(d));
    assert!(r.seen("feed2")[1].abs_diff(want) <= 1, "{:?}, not {want}", r.seen("feed2"));
    r.sh.s.prefs.set_levels("Display 2 1280x800", 0);
    r.settle();
    assert!(r.edr("feed2"));
}
/// A reference mode of the display is known, said where HDR is read off, and kept to: light is drawn up to what the mode shows as it is meant, and what lies
/// above is rolled off by the viewer instead of by the system. `app_info topic=display` says the same.
#[test]
fn a_reference_mode_is_known_and_kept_to() {
    let mut one = vec![display(1, true, 1728.0, 1117.0, 1.0, 16.0)];
    one[0].now = 12.0;
    let mut r = Rig::new(one, "pq");
    r.sh.s.app.engine.doc.edit("peak", "", |p| { p.color.peak_nits = 1000.0; Ok(()) }).unwrap();
    r.ready();
    r.until("more light", |r| r.h.ui.plat.headroom() > 1.0);
    let said = |r: &mut Rig| {
        r.run("click top/hdr");
        let t = r.h.dump();
        r.run("key esc");
        t
    };
    // in none: what the display can show now, its peak, and why that is not exact
    assert_eq!(r.h.ui.plat.headroom(), 12.0);
    let t = said(&mut r);
    assert!(t.contains("×12.0") && t.contains("×16.0 · 3248 nits") && t.contains("Off") && t.contains("brightness decides how bright white is"), "{t}");
    // in one: up to where light is as it is meant, and no further
    r.h.platform().displays[0].reference = 4.926;
    r.settle();
    assert_eq!(r.h.ui.plat.headroom(), 4.926);
    let t = said(&mut r);
    assert!(t.contains("On · exact up to ×4.9") && t.contains("×4.9") && !t.contains("brightness decides"), "{t}");
    // a mode that shows less than the display can at the moment, and one that shows more
    r.h.platform().displays[0].now = 3.0;
    assert_eq!(r.h.ui.plat.headroom(), 3.0);
    r.h.platform().displays[0].now = 12.0;
    let app = r.sh.s.app.clone();
    *app.ui.write() = Some(r.sh.host.clone());
    let asked = std::thread::spawn(move || app.call(&pn_commands::Ctx { actor: "cli", ..pn_commands::Ctx::none() }, "app_info", serde_json::json!({"topic": "display"})).unwrap().json);
    r.until("an answer", |_| asked.is_finished());
    let o = asked.join().unwrap();
    *r.sh.s.app.ui.write() = None;
    let d = &o["displays"][0];
    assert_eq!((&d["name"], &d["reference_mode"], &d["edr"]["most"], &d["edr"]["now"], &d["edr"]["peak_nits"]), (&"Display 1".into(), &true.into(), &16.0.into(), &12.0.into(), &3248.0.into()), "{o}");
    assert_eq!((&o["output"]["hdr"], &o["output"]["peak_nits"]), (&true.into(), &1000.0.into()), "{o}");
    // the light at the moment changes by itself: nothing is laid out again for it
    let was = r.sh.s.win.displays.clone();
    r.h.platform().displays[0].now = 9.0;
    r.settle();
    assert_eq!(r.sh.s.win.displays, was);
}
/// play-clean-feed: a display that shows the picture goes at a multiple of the timeline's rate when its menu says so, and as it was when the picture ends, another
/// project comes, or nobody wants it any more. (The stand-in of the platform notes it: no display of this Mac is changed.)
#[test]
fn the_rate_of_a_display_matches_the_timeline() {
    use pn_ui::core::rate_for;
    // every frame equally long: what there is of multiples, the nearest to the rate that the display has
    let tv = [23.976, 24.0, 25.0, 29.97, 30.0, 50.0, 59.94, 60.0, 119.88, 120.0];
    for (now, fps, want) in [
        (60.0, 25.0, Some(50.0)),
        (60.0, 24.0, Some(24.0)),
        (60.0, 30000.0 / 1001.0, Some(59.94)),
        (60.0, 24000.0 / 1001.0, Some(23.976)),
        (119.0, 24.0, Some(120.0)),
        (60.0, 30.0, None),
        (50.0, 25.0, None),
        (60.0, 48.0, None),
    ] {
        assert_eq!(rate_for(now, &tv, fps), want, "{fps} at {now}");
    }
    // only the round rates: nearly a multiple is better than none
    assert_eq!(rate_for(50.0, &[50.0, 60.0], 30000.0 / 1001.0), Some(60.0));
    assert_eq!(rate_for(60.0, &[60.0], 25.0), None);

    let mut r = Rig::new(two(), "rec709-g24");
    r.run("command viewer.feed");
    r.ready();
    let said = |r: &mut Rig| -> Vec<String> { r.h.platform().log.iter().filter(|l| l.starts_with("rate ")).cloned().collect() };
    assert!(said(&mut r).is_empty(), "as it is set");
    r.run("rclick top/window.second");
    let item = r.h.tree().nodes.iter().find(|n| n.label.contains("Refresh rate of Display 2")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {item}"));
    r.settle();
    let fps = r.sh.s.seq().unwrap().rate.fps();
    assert_eq!(said(&mut r), [format!("rate 2 {}", (fps * 1000.0).round() as i64)]);
    // a timeline of another rate
    let id = r.sh.s.seq().unwrap().id;
    r.sh.s.app.engine.doc.edit("rate", "", |p| { p.seq_mut(id)?.rate = FrameRate::new(50, 1); Ok(()) }).unwrap();
    r.settle();
    assert_eq!(said(&mut r).last().unwrap(), "rate 2 50000");
    // the picture ends
    r.run("command viewer.feed");
    r.settle();
    assert_eq!(said(&mut r).last().unwrap(), "rate 2 as it was");
    let n = said(&mut r).len();
    r.run("command viewer.feed");
    r.settle();
    r.prefs(serde_json::json!({"op": "set", "values": {"monitor_rate": {"Display 2": "keep"}}})).unwrap();
    r.settle();
    assert_eq!(said(&mut r)[n..], ["rate 2 50000", "rate 2 as it was"]);
    let o = r.prefs(serde_json::json!({"op": "get", "keys": ["monitor_rate"]})).unwrap();
    assert_eq!(o["settings"][0]["displays"][0]["rate"], "keep", "{o}");
}
