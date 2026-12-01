//! Recordings and clips onto one clock by hand (6.11): the verbs act at once, the popover says what was found, another choice takes the place of the first.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;
use std::time::Duration;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct T {
    sh: Shell,
    hl: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
/// Nothing is there, so nothing can be heard: what says no timecode has no place by itself.
fn media(id: Id, name: &str, video: bool, tc: Option<i64>) -> Arc<MediaItem> {
    let info = MediaInfo {
        duration: f(500),
        video: if video { vec![VideoStream { rate: R, duration: f(500), width: 1920, height: 1080, frames: 500, ..Default::default() }] } else { vec![] },
        audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: f(500), ..Default::default() }],
        start_tc: tc,
        tc_rate: Some(R),
        reel: format!("R{id}"),
        ..Default::default()
    };
    Arc::new(MediaItem { id, name: name.into(), path: format!("/nowhere/{name}"), info, offline: true, mark_in: Some(f(50)), mark_out: Some(f(50 * id as i64)), ..Default::default() })
}
/// Media 7 (picture, 10:00:00:00), 8 (picture, 10:00:03:08), 9 (sound, 10:00:02:00), 10 (sound without timecode); V1 11 of 7 and V2 12 of 8, with markers.
fn project() -> Project {
    let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
    let day = 36000 * 25;
    for m in [media(7, "A.mov", true, Some(day)), media(8, "B.mov", true, Some(day + 83)), media(9, "S.wav", false, Some(day + 50)), media(10, "N.wav", false, None)] {
        p.media.insert(m.id, m);
    }
    let clip = |id: Id, m: Id, at: i64, mark: i64| {
        let k = Marker { id: id + 100, t: f(mark), dur: Time::ZERO, name: "clap".into(), note: String::new(), color: LabelColor::Blue, ..Default::default() };
        Arc::new(Clip { id, media: m, name: format!("c{id}"), start: f(at), dur: f(100), src_in: f(50), markers: vec![k], ..Default::default() })
    };
    let track = |id: Id, clips: Vec<ClipRef>| Arc::new(Track { id, clips, ..Default::default() });
    let s = Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: R, video: vec![track(1, vec![clip(11, 7, 100, 20)]), track(2, vec![clip(12, 8, 300, 55)])], ..Default::default() };
    p.active_sequence = p.add_sequence(s);
    p
}
impl T {
    fn new() -> T {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(project()))));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, 2.0);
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
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", hl.dump()));
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn select(&mut self, v: &[Obj]) {
        self.sh.s.sel.set(v.to_vec());
        self.sh.s.sel.lead = v.first().cloned();
        self.frames(2);
    }
    /// Rows of the popover: what is called what.
    fn rows(&self, kind: &str) -> Vec<(String, String)> {
        self.hl.tree().nodes.iter().filter(|n| n.path.rsplit('/').next().is_some_and(|e| e.split('.').next() == Some(kind))).map(|n| (n.label.clone(), n.value.clone())).collect()
    }
    /// Until nothing is compared any more.
    fn done(&mut self) {
        for k in 0..600 {
            self.frames(2);
            if self.rows("looking").is_empty() && k > 1 && (!self.rows("found").is_empty() || !self.rows("left").is_empty() || !self.rows("err").is_empty()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("it goes on and on:\n{}", self.hl.dump());
    }
    /// Another item of a menu, or another part of a row, of the popover.
    fn choose(&mut self, menu: &str, item: &str) {
        if !menu.is_empty() {
            self.go(&format!("click popup/{menu}"));
            self.frames(4);
        }
        self.go(&format!("click {item}"));
        self.frames(1);
        self.done();
    }
    fn at(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
}
/// Sound kept with a picture: by itself, by another way, beside the picture's own sound, by hand; one step, whatever was tried.
#[test]
fn sound_is_kept_with_a_picture() {
    let mut t = T::new();
    let held = t.p();
    let n = t.at();
    let kept = |t: &T| t.p().media[&7].synced.iter().map(|s| (s.media, (s.at.secs() * 1e4).round() / 1e4, s.replace, s.method.clone())).collect::<Vec<_>>();
    t.select(&[Obj::Media(7), Obj::Media(9), Obj::Media(10)]);
    t.go("command media.syncSound");
    t.done();
    // nothing can be heard here: what says its timecode is found by that
    assert_eq!(kept(&t), [(9, 2.0, true, "timecode".to_string())]);
    assert_eq!(t.rows("found"), [("S.wav".to_string(), "+2.0000 s · Timecode · 90 %".to_string())]);
    assert_eq!(t.rows("left"), [("N.wav".to_string(), "It has no timecode".to_string())]);
    assert_eq!(t.at(), n + 1);
    // another way, in the place of the first: the out points at 14, 18 and 20 s
    t.choose("method", "popup/popup/out");
    let mut k = kept(&t);
    k.sort_by_key(|x| x.0);
    assert_eq!(k, [(9, -4.0, true, "out".to_string()), (10, -6.0, true, "out".to_string())]);
    assert_eq!((t.rows("found").len(), t.rows("left").len(), t.at()), (2, 0, n + 1));
    t.choose("", "popup/mode/append");
    assert!(kept(&t).len() == 2 && kept(&t).iter().all(|x| !x.2), "{:?}", kept(&t));
    // a way that finds nothing leaves nothing
    t.choose("method", "popup/popup/marker");
    assert!(kept(&t).is_empty() && t.rows("err").len() == 1, "{:?} {:?}", kept(&t), t.rows("err"));
    assert_eq!(t.rows("err")[0].0, "Nothing was changed");
    assert!(t.rows("left").contains(&("S.wav".to_string(), "None of its clips has a marker".to_string())), "{:?}", t.rows("left"));
    t.choose("method", "popup/popup/in");
    assert_eq!((kept(&t).len(), t.at()), (2, n + 1));
    t.go("key escape");
    t.frames(3);
    assert!(t.rows("found").is_empty(), "the popover is closed");
    t.sh.s.app.engine.doc.undo();
    t.frames(2);
    assert_eq!(*t.p(), *held, "one step, whatever was tried");
    // one picture and one sound: by hand
    t.select(&[Obj::Media(7), Obj::Media(9)]);
    t.go("command media.syncSound");
    t.done();
    t.choose("method", "popup/popup/offset");
    assert_eq!(kept(&t)[0].1, 0.0);
    t.go("click popup/seconds\nkey cmd+a\ntype 1.5\nkey enter");
    t.frames(1);
    t.done();
    assert_eq!(kept(&t), [(9, 1.5, true, "offset".to_string())]);
    // where it is kept, the Inspector says the name of the file, the place and how it was found
    t.go("key escape");
    t.select(&[Obj::Media(7)]);
    t.frames(4);
    let said: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("ext.")).map(|n| format!("{} {}", n.label, n.value)).collect();
    for want in ["S.wav", "+1.5000 s", "hand"] {
        assert!(said.iter().any(|x| x.contains(want)), "{want}: {said:?}");
    }
}
/// A minute of noise as a file, `from` samples into it.
fn noise(path: &std::path::Path, from: usize) {
    let mut x = 88172645463325252u64;
    let all: Vec<i16> = (0..48000 * 62).map(|_| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 50) as i16 - 8192
    }).collect();
    let data: Vec<u8> = all[from..from + 48000 * 60].iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut out = b"RIFF".to_vec();
    out.extend((data.len() as u32 + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes()));
    out.extend(48000u32.to_le_bytes());
    out.extend(96000u32.to_le_bytes());
    out.extend([2u16, 16].iter().flat_map(|v| v.to_le_bytes()));
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(path, out).unwrap();
}
/// Closed before it is done, a toast says how it went.
#[test]
fn a_popover_that_was_closed_says_it_by_a_toast() {
    let d = std::env::temp_dir().join(format!("pn-sync-view-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    noise(&d.join("one.wav"), 0);
    noise(&d.join("two.wav"), 72000);
    let mut t = T::new();
    let o = t.sh.s.app.call(&pn_commands::Ctx::none(), "media_import", serde_json::json!({"paths": [d.join("one.wav"), d.join("two.wav")]})).unwrap().json;
    let ids: Vec<Id> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()[6..].parse().unwrap()).collect();
    t.frames(2);
    t.select(&ids.iter().map(|i| Obj::Media(*i)).collect::<Vec<_>>());
    t.go("command clip.multicam\nkey escape");
    assert!(t.sh.s.notices.is_empty(), "two minutes of sound are not compared in a frame");
    for _ in 0..4000 {
        t.frames(2);
        if !t.sh.s.notices.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let said: Vec<String> = t.sh.s.notices.iter().map(|n| n.text.clone()).collect();
    assert_eq!(said, ["one: 2 angles"]);
    let m = t.p().sequences.values().find(|s| s.multicam).cloned().unwrap();
    let at = |i: usize| { let c = &m.audio[i].clips[0]; (c.start - c.src_in).secs() };
    assert!((at(1) - at(0) - 1.5).abs() < 1e-3, "{} {}", at(0), at(1));
    let _ = std::fs::remove_dir_all(&d);
}
/// Clips beside the one that stays: by timecode, by their markers, moved or slipped.
#[test]
fn clips_are_aligned() {
    let mut t = T::new();
    let held = t.p();
    let n = t.at();
    let at = |t: &T, c: Id| { let p = t.p(); let c = p.active().unwrap().clip(c).unwrap().clone(); (R.to_frame(c.start), R.to_frame(c.src_in)) };
    t.select(&[Obj::Clip(11), Obj::Clip(12)]);
    t.go("command clip.align");
    t.done();
    assert_eq!((at(&t, 11), at(&t, 12)), ((100, 50), (183, 50)));
    assert_eq!(t.rows("found")[0].0, "c12");
    assert!(t.rows("found")[0].1.starts_with("-4.6800 s · Timecode"), "{:?}", t.rows("found"));
    t.choose("method", "popup/popup/marker");
    assert_eq!((at(&t, 11), at(&t, 12)), ((100, 50), (65, 50)));
    t.choose("method", "popup/popup/timecode");
    t.choose("", "popup/mode/slip");
    assert_eq!((at(&t, 11), at(&t, 12)), ((100, 50), (300, 167)));
    assert_eq!(t.at(), n + 1);
    t.go("key escape");
    t.sh.s.app.engine.doc.undo();
    t.frames(2);
    assert_eq!(*t.p(), *held);
}
/// Angles: what they are named after, the originals in a bin, where they lie; and the same again for a multicam clip that is there.
#[test]
fn angles_are_made_and_made_again() {
    let mut t = T::new();
    let n = t.at();
    t.select(&[Obj::Media(7), Obj::Media(8)]);
    t.go("command clip.multicam");
    t.done();
    let multi = |t: &T| t.p().sequences.values().filter(|s| s.multicam).cloned().collect::<Vec<_>>();
    let shape = |t: &T| {
        let m = multi(t);
        assert_eq!(m.len(), 1);
        let at = |i: usize| { let c = &m[0].video[i].clips[0]; R.to_frame(c.start - c.src_in) };
        (edit::angle_name(&m[0], 0).to_string(), edit::angle_name(&m[0], 1).to_string(), at(0), at(1))
    };
    assert_eq!(shape(&t), ("A".into(), "B".into(), 0, 83));
    t.choose("", "popup/names/reel");
    assert_eq!(shape(&t), ("R7".into(), "R8".into(), 0, 83));
    t.choose("", "popup/sync.bin");
    let p = t.p();
    let bin = p.bins.iter().find(|b| b.name == "A").expect("a bin").id;
    assert!([7, 8].iter().all(|m| p.media[m].bin == bin) && t.at() == n + 1);
    // the in points lie at one time
    t.choose("method", "popup/popup/in");
    assert_eq!((shape(&t).2, shape(&t).3), (0, 0));
    t.go("key escape");
    // a clip of it on the timeline: its angles again, by timecode
    let id = multi(&t)[0].id;
    let o = t.sh.s.app.call(&pn_commands::Ctx::none(), "place", serde_json::json!({"source": {"kind": "multicam", "timeline": format!("timeline:{id}")}, "mode": "append"})).unwrap().json;
    let c: Id = o["video"][0].as_str().unwrap()[5..].parse().unwrap();
    t.frames(2);
    t.select(&[Obj::Clip(c)]);
    t.go("command multicam.resync");
    t.done();
    assert_eq!((shape(&t).2 - shape(&t).3).abs(), 83);
    t.choose("method", "popup/popup/in");
    assert_eq!(shape(&t).2, shape(&t).3);
}
