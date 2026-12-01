//! aud-surround and aud-busses in the window: what the main output is, the panner of a strip in the mixer and the Inspector, the channels it goes to, the bars, the
//! surround scope and what stereo and mono leave.
use pn_audio::MeterFrame;
use pn_audio::meter::BedMeter;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48000;
fn rate() -> FrameRate {
    FrameRate::new(25, 1)
}
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// `clips`: name of a file, start and length in seconds, one track each.
    fn new(name: &str, page: Page, w: f32, h: f32, files: &[(&str, Vec<f32>)]) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-surround-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { next_id: 1000, ..Default::default() };
        p.path = dir.join("b.pounce").to_string_lossy().into_owned();
        let mut a = vec![];
        for (i, (n, x)) in files.iter().enumerate() {
            let f = dir.join(format!("{n}.wav"));
            pn_audio::offline::write_wav(&f, SR, 1, 32, x).unwrap();
            let d = Time::from_scale(x.len() as i64, SR as i64);
            let info = MediaInfo { duration: d, audio: vec![AudioStream { codec: "pcm".into(), channels: 1, sample_rate: SR, duration: d, ..Default::default() }], ..Default::default() };
            p.add_media(MediaItem { id: 7 + i as Id, name: format!("{n}.wav"), path: f.to_string_lossy().into(), info, ..Default::default() });
            let c = Arc::new(Clip { id: 30 + i as Id, media: 7 + i as Id, name: n.to_string(), dur: d, ..Default::default() });
            a.push(Arc::new(Track { id: 20 + i as Id, kind: TrackKind::Audio, clips: vec![c], ..Default::default() }));
        }
        let q = Sequence { name: "T".into(), width: 1920, height: 1080, rate: rate(), audio: a, ..Default::default() };
        p.active_sequence = p.add_sequence(q);
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(App::new(e)), h, dir, _home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    fn call(&mut self, tool: &str, v: Value) -> Value {
        let x = self.sh.s.app.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        self.settle();
        x
    }
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = std::time::Instant::now();
        while !f(self) {
            assert!(t.elapsed().as_secs() < 90, "{what}\n{}", self.h.dump());
            self.settle();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn choose(&mut self, v: &[Obj]) {
        self.sh.s.sel.set(v.to_vec());
        self.sh.s.sel.lead = v.last().cloned();
        self.sh.s.held = true;
        self.settle();
    }
    #[track_caller]
    fn rect(&self, part: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.contains(part) && !n.visible.is_empty()).unwrap_or_else(|| panic!("no {part} in\n{}", self.h.dump())).rect
    }
}
#[test]
fn the_room_is_in_the_window() {
    let tone: Vec<f32> = (0..SR as usize * 4).map(|i| (i as f32 * 0.06).sin() * 0.2).collect();
    let mut r = Rig::new("room", Page::Audio, 1900.0, 1300.0, &[("tone", tone)]);
    // a stereo main output has no panner of rooms, no scope and two bars
    r.choose(&[Obj::Track(20)]);
    assert!(!r.h.dump().contains("room") && !r.h.dump().contains("surround"), "{}", r.h.dump());
    // the main output becomes 5.1, as one step
    r.choose(&[Obj::Bus(0)]);
    r.run("click main_format");
    r.run("click popup/5.1");
    assert_eq!(r.seq().main_format, ChannelFormat::Surround51);
    r.run("key cmd+z");
    assert_eq!(r.seq().main_format, ChannelFormat::Stereo);
    r.call("track", json!({"op": "set", "track": "master", "values": {"format": "5.1"}}));
    // the pad of the strip: pan and depth are one gesture and one step
    let pads: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.ends_with("/room")).map(|n| n.path.clone()).collect();
    assert!(pads.iter().any(|p| p.contains("mixer")), "{pads:?}");
    r.choose(&[Obj::Track(20)]);
    let pads: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.ends_with("/room")).map(|n| n.path.clone()).collect();
    assert_eq!(pads.len(), 2, "{pads:?}");
    for (p, size) in pads.iter().map(|p| (p.clone(), if p.contains("mixer") { 22.0f32 } else { 152.0 })) {
        let before = r.seq();
        let a = |r: &Rig, id: &str| r.seq().audio[0].audio.float(schemas::track_audio(), id, Time::ZERO);
        let d = (size / 4.0).round();
        if !p.contains("mixer") {
            r.run("scroll audio/inspector/body/scroll 0 -140");
        }
        r.run(&format!("drag {p} {} {} 6", d, 2.0 * d));
        assert!((a(&r, "pan") - d / size * 200.0).abs() < 1.5 && (a(&r, "pan_depth") + 100.0 - 2.0 * d / size * 200.0).abs() < 1.5, "{p}: {} {}", a(&r, "pan"), a(&r, "pan_depth"));
        r.run("key cmd+z");
        assert_eq!(r.seq(), before, "{p}: one step");
        // a press alone moves nothing
        r.run(&format!("click {p}"));
        assert_eq!(r.seq(), before, "{p}");
    }
    // rows of the panner, with names in both languages
    for (lang, name) in [(Lang::Zh, "前后"), (Lang::En, "Front to rear")] {
        pn_ui::i18n::set_thread_lang(Some(lang));
        r.settle();
        assert!(r.h.dump().contains(name), "{}", r.h.dump());
    }
    // certain channels instead: there is no pad then, and one step
    r.run("scroll audio/inspector/body/scroll 0 -330");
    r.run("click routing/channels");
    r.run("click popup/lfe");
    assert_eq!(r.seq().audio[0].feed.channels, BedChannels::Lfe);
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.ends_with("/room")));
    r.run("key cmd+z");
    assert_eq!(r.seq().audio[0].feed.channels, BedChannels::Panned);
    // a 5.1 track keeps its channels: nothing to place
    r.call("param_set", json!({"target": "track:A1", "values": {"format": "5.1"}}));
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.ends_with("/room")));
    // bars and scope, of what the mix says
    let mut bed = BedMeter { channels: 6, ..Default::default() };
    (bed.peak[2], bed.rms[2], bed.true_peak[2], bed.peak[3], bed.rms[3]) = (0.5, 0.25, 0.5, 1.2, 0.9);
    r.sh.s.audio.inject = Some(MeterFrame { bed, ..Default::default() });
    r.settle();
    assert_eq!(r.sh.s.audio.bars().len(), 6);
    assert!(r.sh.s.audio.bed.ch[3].level.over && !r.sh.s.audio.bed.ch[2].level.over);
    let scope = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/surround") && n.value.starts_with("L ")).unwrap_or_else(|| panic!("{}", r.h.dump())).value.clone();
    assert!(scope.contains("C −12.0") && scope.contains("LFE −0.9") && scope.contains("L −∞"), "{scope}");
    r.sh.s.audio.inject = None;
    // what stereo and mono leave, after an analysis: L and R against each other are gone in mono
    r.call("param_set", json!({"target": "track:A1", "values": {"format": "stereo"}}));
    r.sh.s.app.engine.doc.edit("against", "", |p| {
        let q = p.active_sequence;
        let s = p.seq_mut(q)?;
        let mut t = Track::clone(&s.audio[0]);
        t.clips.truncate(1);
        s.audio = vec![Arc::new(t.clone())];
        let mut u = t;
        u.id = 999;
        u.clips = u.clips.iter().map(|c| Arc::new(Clip { id: 998, ..Clip::clone(c) })).collect();
        for (t, pan) in [(&mut s.audio[0], -100.0)] {
            Arc::make_mut(t).audio.set_f(schemas::track_audio(), "pan", pan)?;
        }
        u.audio.set_f(schemas::track_audio(), "pan", 100.0)?;
        u.audio.set_f(schemas::track_audio(), "phase", 1.0)?;
        s.audio.push(Arc::new(u));
        Ok(())
    }).unwrap();
    r.settle();
    r.h.ui.run("audio.analyse");
    r.settle();
    r.until("measured", |r| r.sh.s.audio.loud.done.is_some());
    let d = r.sh.s.audio.loud.done.clone().unwrap();
    assert_eq!(d.report.measure, d.bed.unwrap().all, "the numbers are of all channels");
    let say = |r: &Rig, key: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(key)).map(|n| n.value.clone()).unwrap_or_else(|| panic!("no {key}\n{}", r.h.dump()));
    let (stereo, mono) = (say(&r, "/surround.stereo"), say(&r, "/surround.mono"));
    assert!(stereo.contains("LUFS") && !stereo.contains("lost"), "{stereo}");
    assert!(mono.contains("lost: L R"), "{mono}");
}
