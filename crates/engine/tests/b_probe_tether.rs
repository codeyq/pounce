//! photo-tether: a camera that stands in for one (`Simulated`, as the standard PTP has it and as Sony's speak) is used from here: settings, focus, what it sees, and pictures, there and back.
//! No camera of this Mac is opened or looked for.
use pn_base::*;
use pn_engine::tether::simulated::Simulated;
use pn_engine::tether::{Focus, SETTINGS, Tether, To, ptp};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-probe-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(Instant::now() < end, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(10))
    }
}
fn setting(t: &Tether, id: &str) -> pn_engine::tether::Setting {
    t.status().unwrap().settings.into_iter().find(|s| s.id == id).unwrap_or_else(|| panic!("no {id}"))
}
fn files(d: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    v.sort();
    v
}
fn start(c: &Simulated, name: &str, names: &str) -> (Tether, PathBuf) {
    let (t, d) = (Tether::default(), dir(name));
    t.start(c.boxed(), To { folder: d.clone(), name: names.into() }).unwrap();
    (t, d)
}
/// Settings: what the camera has is said in words, what is set is set in the camera, what it changes by itself is seen.
#[test]
fn settings_go_there_and_come_back() {
    for (c, name, codes) in [(Simulated::standard(), "Stand-in Camera", [(ptp::EXPOSURE_TIME, 20), (ptp::F_NUMBER, 560), (ptp::EXPOSURE_INDEX, 1600), (ptp::FOCUS_MODE, 2)]), (Simulated::sony(), "Sony Corporation ILCE-7RM5", [(0xD20D, 1 << 16 | 500), (ptp::F_NUMBER, 560), (0xD21E, 1600), (ptp::FOCUS_MODE, 1)])] {
        let (t, _) = start(&c, "settings", "");
        let s = t.status().unwrap();
        assert_eq!((&*s.camera, s.battery.is_some(), s.steps), (name, true, true));
        assert_eq!(s.settings.iter().map(|x| x.id).collect::<Vec<_>>(), SETTINGS);
        assert_eq!([setting(&t, "shutter").value, setting(&t, "aperture").value, setting(&t, "iso").value, setting(&t, "compensation").value], ["1/125", "f/4", "400", "0"]);
        assert_eq!(setting(&t, "aperture").choices, ["f/2.8", "f/4", "f/5.6", "f/8"]);
        assert_eq!(setting(&t, "shutter").choices.last().unwrap(), "1 s");
        let to = if name.starts_with("Sony") { "manual" } else { "auto" };
        for ((id, v), (code, n)) in [("shutter", "1/500"), ("aperture", "f/5.6"), ("iso", "1600"), ("focus", to)].into_iter().zip(codes) {
            t.set(id, v).unwrap();
            assert_eq!((c.value(code), &*setting(&t, id).value), (Some(n), v), "{id}");
        }
        t.set("compensation", "-1.0").unwrap();
        assert_eq!(c.value(ptp::EXPOSURE_BIAS), Some(-1000));
        t.set("white_balance", "Daylight").unwrap();
        assert_eq!(c.value(ptp::WHITE_BALANCE), Some(4));
        // somebody turns a wheel of the camera
        c.turned(ptp::F_NUMBER, 800);
        until("the wheel is seen", || setting(&t, "aperture").value == "f/8");
        // what it does not have, and what is in its own hands
        for (id, v, says) in [("aperture", "f/1.2", "f/2.8, f/4, f/5.6, f/8"), ("program", "auto", "cannot be set from here"), ("zoom", "1", "no setting of a camera")] {
            let e = t.set(id, v).unwrap_err().to_string();
            assert!(e.contains(says), "{id}: {e}");
        }
        // a camera that says yes and does nothing
        c.0.lock().deaf = true;
        let e = t.set("iso", "100").unwrap_err().to_string();
        assert!(e.contains("did not take"), "{e}");
        assert!(t.end() && t.status().is_none());
    }
}
/// Live view: pictures come one after the other, as bright as the exposure and with the focus where it is.
#[test]
fn what_it_sees_follows_its_settings() {
    let c = Simulated::sony();
    let (t, _) = start(&c, "live", "");
    assert!(t.seen().is_none(), "nothing is shown before it is asked for");
    t.live(true).unwrap();
    let grey = |t: &Tether| t.seen().map(|s| s.1.px[(s.1.w * s.1.h / 2 + s.1.w / 2) as usize][1]).unwrap_or(-1.0);
    let want = |c: &Simulated| pn_color::Transfer::Srgb.encode(c.0.lock().light()) as f32;
    until("a picture", || (grey(&t) - want(&c)).abs() < 0.02);
    let (n, w) = (t.seen().unwrap().0, t.seen().unwrap().1.w);
    assert_eq!(w, 160);
    until("the next ones", || t.seen().unwrap().0 > n + 3);
    let before = grey(&t);
    t.set("shutter", "1/60").unwrap();
    until("it is brighter", || (grey(&t) - want(&c)).abs() < 0.02 && grey(&t) > before + 0.1);
    t.set("iso", "100").unwrap();
    until("it is darker", || (grey(&t) - want(&c)).abs() < 0.02 && grey(&t) < before - 0.05);
    // focus by hand: the mark in the picture goes where it goes
    let mark = |t: &Tether| t.seen().map(|s| (0..s.1.w as usize).filter(|x| { let p = s.1.px[2 * s.1.w as usize + x]; p[0] > 0.7 && p[1] < 0.4 }).sum::<usize>() as f32 / 4.0).unwrap_or(0.0);
    t.set("focus", "manual").unwrap();
    let at = { until("the mark", || mark(&t) > 10.0); mark(&t) };
    t.focus(Focus::Step(5)).unwrap();
    assert_eq!(c.0.lock().focus, 5);
    until("farther", || mark(&t) > at + 3.0);
    t.focus(Focus::Step(-7)).unwrap();
    until("nearer", || mark(&t) < at);
    // by itself
    t.set("focus", "auto").unwrap();
    assert!(t.focus(Focus::Auto).unwrap());
    let e = t.focus(Focus::Step(1)).unwrap_err().to_string();
    assert!(e.contains("does not allow that now"), "{e}");
    t.live(false).unwrap();
    assert!(t.seen().is_none());
    t.end();
    // cameras of the standard do not say what they see
    let c = Simulated::standard();
    let (t, _) = start(&c, "live-no", "");
    let e = t.live(true).unwrap_err().to_string();
    assert!(e.contains("does not show what it sees") && !t.status().unwrap().sees, "{e}");
    // their focus has distances
    t.focus(Focus::Step(1)).unwrap();
    assert_eq!(c.value(ptp::FOCUS_DISTANCE), Some(2000));
    t.focus(Focus::Step(-9)).unwrap();
    assert_eq!(c.value(ptp::FOCUS_DISTANCE), Some(500));
    assert!(t.focus(Focus::Auto).unwrap_err().to_string().contains("when it takes a picture"));
    t.end();
}
/// Pictures: what is taken from here and at the camera comes into the folder, whole, under its name.
#[test]
fn pictures_come_under_their_names() {
    for (c, k) in [(Simulated::standard(), "standard"), (Simulated::sony(), "sony")] {
        let (t, d) = start(&c, &format!("shots-{k}"), "");
        t.set("iso", "200").unwrap();
        t.shoot().unwrap();
        until("the first", || t.status().unwrap().shots == 1);
        assert_eq!(files(&d), ["DSC00001.jpg"]);
        // it is the picture that the camera made, with the settings that it had
        let m = pn_media::load_image(&d.join("DSC00001.jpg")).unwrap();
        let want = pn_color::Transfer::Srgb.encode(c.0.lock().light()) as f32;
        assert!((m.w, m.h) == (96, 64) && (m.px[(m.w * m.h / 2 + 40) as usize][1] - want).abs() < 0.03);
        // the person at the camera presses its button, twice
        c.pressed().unwrap();
        c.pressed().unwrap();
        until("three", || t.status().unwrap().shots == 3);
        // camera RAW and the picture beside it
        c.0.lock().raw = true;
        t.shoot().unwrap();
        until("both", || t.status().unwrap().shots == 5 && t.status().unwrap().waiting == 0);
        assert_eq!(files(&d), ["DSC00001.jpg", "DSC00002.jpg", "DSC00003.jpg", "DSC00004.jpg", "DSC00004.tif"]);
        // one of which the camera sends a part is none, and that is said; the next one comes
        c.0.lock().short = true;
        t.shoot().unwrap();
        until("it is said", || t.error().contains("did not come whole"));
        assert!(t.status().is_some() && files(&d).len() == 5, "{:?}", files(&d));
        c.0.lock().short = false;
        until("nothing waits", || t.status().unwrap().waiting == 0);
        let n = t.status().unwrap().shots;
        // what a camera calls its pictures is a name, and no way to somewhere
        c.0.lock().called = Some("../../away/x:y.jpg".into());
        c.0.lock().raw = false;
        t.shoot().unwrap();
        until("the next", || t.status().unwrap().shots == n + 1);
        assert!(files(&d).contains(&"-..-away-x-y.jpg".to_string()), "{:?}", files(&d));
        c.0.lock().called = None;
        c.0.lock().raw = true;
        let n = files(&d).len();
        // the last one comes before it is let go
        t.shoot().unwrap();
        t.end();
        assert!(files(&d).len() == n + 2, "{k}: {:?}", files(&d));
        // the camera is as it was: nothing is pressed, its wheels are its own again
        let w = c.0.lock();
        assert!(*w.asked.last().unwrap() == ptp::CLOSE_SESSION);
        drop(w);
        assert!(k != "sony" || c.value(0xD25A) == Some(0));
    }
}
#[test]
fn names_are_as_they_are_asked_for() {
    let c = Simulated::sony();
    c.0.lock().raw = true;
    let (t, d) = start(&c, "names", "Anna_{counter:4}");
    std::fs::write(d.join("Anna_0002.jpg"), b"mine").unwrap();
    for n in 1..=3 {
        t.shoot().unwrap();
        until("it came", || t.status().unwrap().shots == 2 * n);
    }
    // RAW and JPEG are called the same; a file that was there is not written over, and nothing else is called as it is
    assert_eq!(files(&d), ["Anna_0001.jpg", "Anna_0001.tif", "Anna_0002.jpg", "Anna_0003.jpg", "Anna_0003.tif", "Anna_0004.jpg", "Anna_0004.tif"]);
    assert_eq!(std::fs::read(d.join("Anna_0002.jpg")).unwrap(), b"mine");
    t.end();
    // what the words are
    let (t, d) = start(&Simulated::standard(), "words", "{camera} {name} {year}");
    t.shoot().unwrap();
    until("it came", || t.status().unwrap().shots == 1);
    let year = sys::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64)[..4].to_string();
    assert_eq!(files(&d), [format!("Stand-in Camera DSC00001 {year}.jpg")]);
    t.end();
    let e = Tether::default().start(Simulated::standard().boxed(), To { folder: d, name: "{nothing}".into() }).unwrap_err().to_string();
    assert!(e.contains("no word {nothing}"), "{e}");
}
/// The cable is pulled out: it ends, says why, and another one can be connected.
#[test]
fn a_camera_that_goes_is_said() {
    let c = Simulated::sony();
    let (t, d) = start(&c, "gone", "");
    t.live(true).unwrap();
    until("a picture", || t.seen().is_some());
    let e = t.start(Simulated::standard().boxed(), To { folder: d.clone(), name: String::new() }).unwrap_err().to_string();
    assert!(e.contains("connected already"), "{e}");
    c.0.lock().gone = true;
    until("it ended", || t.status().is_none());
    assert!(t.error().contains("not connected any more") && t.seen().is_none(), "{}", t.error());
    assert!(t.shoot().unwrap_err().to_string().contains("connected"));
    t.start(Simulated::standard().boxed(), To { folder: d, name: String::new() }).unwrap();
    assert!(t.error().is_empty() && t.status().is_some());
    t.end();
    // one that keeps its pictures on its card
    let c = Simulated::sony();
    c.turned(0xD222, 0x10);
    let (t, _) = start(&c, "card", "");
    let e = t.shoot().unwrap_err().to_string();
    assert!(e.contains("Still Image Save Destination"), "{e}");
    t.end();
    // and none of this Mac is looked for
    let e = Tether::default().link(None).err().unwrap().to_string();
    assert!(e.contains("not used here"), "{e}");
}
/// Who lets a folder go that a camera writes into waits for what is done with its photos: a photo that is in the project is not in its album yet.
#[test]
fn what_came_is_waited_for() {
    use pn_engine::watched::{Photos, REST, poll};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::*};
    let d = dir("settled");
    let e = pn_engine::Engine::with(pn_model::Document::new(pn_model::Project { uuid: pn_model::new_uuid(), next_id: 10, ..Default::default() }));
    let done = Arc::new(AtomicBool::new(false));
    let f = done.clone();
    e.watched.on_photos(Photos {
        place: Box::new(|_, _, _| Ok(())),
        then: Box::new(move |_, _| {
            std::thread::sleep(Duration::from_millis(800));
            f.store(true, Release)
        }),
    });
    e.watched.begin(e.doc.opened(), &d, 0);
    e.watched.photos(&d, true);
    pn_media::save_image(&d.join("a.png"), &pn_media::Image { w: 32, h: 32, px: vec![[0.5, 0.5, 0.5, 1.0]; 1024], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let (e2, t0) = (e.clone(), Instant::now());
    let looks = std::thread::spawn(move || (0..40).find(|i| !poll(&e2, t0 + Duration::from_secs(10 * i), REST).is_empty()));
    until("it is in the project", || !e.doc.snapshot().media.is_empty());
    assert!(!done.load(Acquire) && !e.watched.settled(Duration::from_millis(10)), "it is being taken in");
    assert!(e.watched.settled(Duration::from_secs(20)) && done.load(Acquire));
    assert!(looks.join().unwrap().is_some());
}
