//! `edit-clip-names`: what is shown on clips: their names or those of their files, how long they are, their labels, pictures, waveforms. Every option
//! looks as it did (tests/golden/clips-*.png, made on the reference machine; `POUNCE_BLESS=1` makes them again, and then somebody looks at them) and
//! unlike every other one. Renamed and coloured together is one step.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct T {
    sh: Shell,
    hl: Headless,
    dir: std::path::PathBuf,
    _home: pn_base::Home,
}
impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// V1: a picture (11), a generator (12) and a picture again (13, named by hand, labelled); A1: sound (21, 22).
fn rig() -> Option<T> {
    rig_of((0..48000 * 8).flat_map(|i| { let v = (i as f32 / 384000.0) * if i % 2 == 0 { 1.0 } else { -1.0 }; [v, v * 0.5] }).collect())
}
fn rig_of(x: Vec<f32>) -> Option<T> {
    static NTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    let _home = pn_base::Home::new();
    let dir = std::env::temp_dir().join(format!("pn-clips-{}-{}", std::process::id(), NTH.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    // pictures that are counted, and sound that grows
    let film = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/counter-25.mp4");
    if !film.exists() {
        pn_base::skips::missing("media/kit");
        return None;
    }
    std::os::unix::fs::symlink(film.canonicalize().unwrap(), dir.join("C0042.mp4")).unwrap();
    pn_audio::offline::write_wav(&dir.join("ZOOM0007.wav"), 48000, 2, 32, &x).unwrap();
    let mut p = Project { next_id: 1000, uuid: "00000000-0000-0000-0000-00000000clip".into(), name: "T".into(), ..Default::default() };
    let app = App::new(Engine::new());
    app.call(&pn_commands::Ctx::none(), "media_import", serde_json::json!({"paths": [dir.join("C0042.mp4"), dir.join("ZOOM0007.wav")]})).unwrap();
    let read = app.project();
    for (id, name, file) in [(7, "Harbour", "C0042.mp4"), (8, "Wind", "ZOOM0007.wav")] {
        let m = read.media.values().find(|m| m.path.ends_with(file)).unwrap();
        p.media.insert(id, Arc::new(MediaItem { id, name: name.into(), bin: 0, ..(**m).clone() }));
    }
    drop(app);
    let clip = |id: Id, media: Id, name: &str, at: i64, n: i64, label: LabelColor| Clip { id, media, name: name.into(), start: f(at), dur: f(n), label, ..Default::default() };
    let v = vec![
        Arc::new(clip(11, 7, "Harbour", 0, 100, LabelColor::None)),
        Arc::new(Clip { kind: ClipKind::Generator, generator: "solid".into(), ..clip(12, 0, "Black", 100, 30, LabelColor::None) }),
        Arc::new(Clip { src_in: f(20), ..clip(13, 7, "The boat leaves", 130, 70, LabelColor::Teal) }),
    ];
    let a = vec![Arc::new(clip(21, 8, "Wind", 0, 110, LabelColor::None)), Arc::new(clip(22, 8, "Wind, loud", 110, 90, LabelColor::Pink))];
    let q = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: R,
        video: vec![Arc::new(Track { id: 1, kind: TrackKind::Video, clips: v, ..Default::default() })],
        audio: vec![Arc::new(Track { id: 2, kind: TrackKind::Audio, clips: a, ..Default::default() })],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let mut sh = Shell::new(App::new(e));
    sh.s.page = Page::Edit;
    let mut hl = Headless::new(1728.0, 1117.0, 1.0);
    hl.platform().inset = 72.0;
    let mut t = T { sh, hl, dir, _home };
    t.frames(4);
    t.sh.s.tl.scale = 4.0 * R.fps();
    t.sh.s.tl.origin = Time::ZERO;
    t.sh.s.place_playhead(f(240), false);
    t.frames(6);
    Some(t)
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
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", hl.dump().lines().filter(|l| l.contains("popup")).collect::<Vec<_>>().join("\n")));
        self.frames(3);
    }
    /// An entry of the menu that a track is displayed by.
    fn show(&mut self, track: Id, item: &str) {
        self.sh.s.sel.set(vec![Obj::Track(track)]);
        self.frames(2);
        self.go(&format!("command track.display\nclick popup/{item}"));
        self.sh.s.sel.clear();
        self.frames(2);
    }
    /// The clips of both tracks as they are drawn.
    fn cut(&mut self) -> (usize, usize, Vec<u8>) {
        self.frames(2);
        let r: Vec<Rect> = self.hl.tree().nodes.iter().filter(|n| n.path.contains("timeline/tracks/clip.")).map(|n| n.rect).collect();
        assert_eq!(r.len(), 5);
        let (x0, y0) = (r.iter().map(|r| r.x).fold(f32::MAX, f32::min) as usize, r.iter().map(|r| r.y).fold(f32::MAX, f32::min) as usize);
        let (x1, y1) = (r.iter().map(|r| r.r()).fold(0.0, f32::max) as usize, r.iter().map(|r| r.b()).fold(0.0, f32::max) as usize);
        let wide = self.hl.pixel_size().0 as usize;
        let px = self.hl.pixels().unwrap();
        (x1 - x0, y1 - y0, (y0..y1).flat_map(|y| px[(y * wide + x0) * 4..(y * wide + x1) * 4].to_vec()).collect())
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
}
/// How far two pictures are from each other: on the whole, and how many places are plainly another.
fn distance(a: &[u8], b: &[u8]) -> (f64, usize) {
    let n = a.len() / 4;
    a.chunks_exact(4).zip(b.chunks_exact(4)).map(|(a, b)| (0..3).map(|i| (a[i] as f64 - b[i] as f64).abs()).fold(0.0, f64::max)).fold((0.0, 0), |(s, far), d| (s + d / n as f64, far + (d > 24.0) as usize))
}
/// aud-spectral: the spectrogram on a clip has every tone when it sounds and as high as it is: two octaves are the same step everywhere.
#[test]
fn a_spectrogram_has_its_tones_when_and_where_they_are() {
    let hz = [250.0, 1000.0, 4000.0];
    // a second each, then nothing
    let x = (0..48000 * 8).flat_map(|i| { let v = hz.get(i / 48000).map_or(0.0, |f| ((i as f64 * f / 48000.0 * std::f64::consts::TAU).sin() * 0.5) as f32); [v, v] }).collect();
    let Some(mut t) = rig_of(x) else { return };
    let before = t.p();
    t.show(2, "tl.wave.spectrum");
    let c = t.hl.tree().nodes.iter().find(|n| n.path.ends_with("timeline/tracks/clip.21")).unwrap().rect;
    // (all of the clip is in view: 110 frames)
    let per = c.w as f64 / (110.0 / R.fps());
    let began = Instant::now();
    // left above, right below
    let rows = loop {
        t.frames(2);
        let wide = t.hl.pixel_size().0 as usize;
        let px = t.hl.pixels().unwrap();
        let light = |x: usize, y: usize| px[(y * wide + x) * 4..][..3].iter().map(|v| *v as f64).sum::<f64>();
        let quiet = c.x as usize + (3.6 * per) as usize;
        let (top, end) = (c.y as usize + 17, c.b() as usize);
        let mid = (top + end) / 2;
        let row = |a: usize, b: usize, secs: f64| {
            let x = c.x as usize + (secs * per) as usize;
            // what is drawn over it (the line of the volume) is there in the silence too
            (a..b).map(|y| (y, light(x, y) - light(quiet, y))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
        };
        let at = [0.3, 0.7, 1.3, 1.7, 2.3, 2.7];
        let v: Vec<(usize, f64)> = at.iter().map(|s| row(top, mid - 1, *s)).chain(at.iter().map(|s| row(mid + 1, end, *s))).collect();
        let dark = [top + 4, mid + 6].iter().all(|y| light(quiet, *y) < 40.0);
        if dark && v.iter().all(|r| r.1 > 250.0) {
            break v;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "{v:?} {dark}");
        std::thread::sleep(Duration::from_millis(20));
    };
    if let Ok(f) = std::env::var("POUNCE_LOOK") {
        let (w, h, px) = t.cut();
        let i = pn_media::Image { w: w as u32, h: h as u32, px: px.chunks_exact(4).map(|c| [c[0], c[1], c[2], 255].map(|v| v as f32 / 255.0)).collect(), color_space: "srgb".into() };
        pn_media::save_image(std::path::Path::new(&f), &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    for lane in rows.chunks(6) {
        let y: Vec<f64> = lane.iter().map(|r| r.0 as f64).collect();
        // the same all the time that it sounds; two octaves and two octaves
        assert!(y.chunks(2).all(|c| (c[0] - c[1]).abs() <= 1.0), "{rows:?}");
        let (a, b) = (y[0] - y[2], y[2] - y[4]);
        assert!((a - b).abs() <= 2.0 && a > 2.0, "{rows:?}");
        // as high as its half of the clip has room: 40 Hz to 20 kHz, nine octaves
        let whole = a / (4f64.ln() / 500f64.ln());
        assert!(whole > 0.28 * c.h as f64 && whole < 0.6 * c.h as f64, "{whole} of {}", c.h);
    }
    assert_eq!(*t.p(), *before, "only looked at");
}
#[test]
fn what_is_shown_on_clips_looks_as_it_did() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let Some(mut t) = rig() else { return };
    let same = |d: (f64, usize), n: usize| d.0 < 0.35 && d.1 * 2000 < n;
    let mut seen: Vec<(&str, Vec<u8>)> = vec![];
    let mut bad = vec![];
    let (video, audio) = (1, 2);
    // the first one waits for pictures and peaks; what is off comes after it, so that it is not merely late
    for (name, menu, item, back) in [
        ("strip", 0, "", ""),
        ("ends", video, "tl.pic.ends", "tl.pic.strip"),
        ("head", video, "tl.pic.head", "tl.pic.strip"),
        ("no-pictures", video, "tl.pic.off", "tl.pic.strip"),
        ("wave-small", audio, "tl.wave.small", "tl.wave.full"),
        ("wave-off", audio, "tl.wave.off", "tl.wave.full"),
        ("wave-mirrored", audio, "tl.wave.mirrored", "tl.wave.mirrored"),
        ("files", video, "tl.written.file", "tl.written.clip"),
        ("no-names", audio, "tl.written.none", "tl.written.clip"),
        ("durations", video, "tl.written.durations", "tl.written.durations"),
        ("labels", audio, "tl.written.labels", "tl.written.labels"),
    ] {
        if !item.is_empty() {
            t.show(menu, item);
        }
        let file = dir.join(format!("clips-{name}.png"));
        let load = || pn_media::load_image(&file).ok().map(|i| (i.w as usize, i.h as usize, i.px.iter().flat_map(|c| [0, 1, 2, 3].map(|k| (c[k] * 255.0).round().clamp(0.0, 255.0) as u8)).collect::<Vec<u8>>()));
        let began = Instant::now();
        let want = load();
        let wait = Duration::from_secs(if name == "strip" { 30 } else { 4 });
        let (w, h, px) = loop {
            let (w, h, px) = t.cut();
            let there = !bless && want.as_ref().is_some_and(|x| (x.0, x.1) == (w, h) && same(distance(&px, &x.2), w * h));
            if there || began.elapsed() > if bless { Duration::from_secs(3) } else { wait } {
                break (w, h, px);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if bless {
            let i = pn_media::Image { w: w as u32, h: h as u32, px: px.chunks_exact(4).map(|c| [c[0], c[1], c[2], 255].map(|v| v as f32 / 255.0)).collect(), color_space: "srgb".into() };
            pn_media::save_image(&file, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
        }
        let want = load().unwrap_or_else(|| panic!("{}", file.display()));
        if (want.0, want.1) != (w, h) || !same(distance(&px, &want.2), w * h) {
            bad.push(format!("{name}: {w} x {h}, {:?}", distance(&px, &want.2)));
        }
        // no two options look the same, and the pictures of them do not
        for (other, x) in &seen {
            assert!(!same(distance(&px, x), w * h), "{name} looks like {other}");
        }
        seen.push((name, px));
        if !back.is_empty() {
            t.show(menu, back);
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    // and back: as at first
    let (w, h, px) = t.cut();
    assert!(same(distance(&px, &seen[0].1), w * h));
    // a name three points to the side would not be the same
    let moved: Vec<u8> = px.chunks_exact(w * 4).flat_map(|r| [&r[12..], &r[..12]].concat()).collect();
    assert!(!same(distance(&moved, &seen[0].1), w * h));
}
/// What stands on them is a setting, for agents as for people, and the entries of the menu are marked.
#[test]
fn what_is_written_on_clips_is_a_setting() {
    let Some(mut t) = rig() else { return };
    let texts = |t: &mut T| {
        let T { sh, hl, .. } = t;
        hl.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text).collect::<Vec<_>>()
    };
    let has = |t: &mut T, s: &str| texts(t).iter().any(|x| x == s);
    assert!(has(&mut t, "The boat leaves") && !has(&mut t, "C0042.mp4"));
    let mut p = t.sh.s.prefs.clone();
    (p.clip_names, p.clip_durations) = (1, true);
    t.sh.s.set_prefs(p);
    t.frames(2);
    assert!(has(&mut t, "C0042.mp4") && has(&mut t, "ZOOM0007.wav") && !has(&mut t, "The boat leaves"));
    // a generator has no file; its name stays
    assert!(has(&mut t, "Black"));
    assert!(has(&mut t, "04:00") && has(&mut t, "02:20") && has(&mut t, "04:10"), "{:?}", texts(&mut t));
    let mut p = t.sh.s.prefs.clone();
    p.clip_names = 2;
    t.sh.s.set_prefs(p);
    t.frames(2);
    assert!(!has(&mut t, "C0042.mp4") && !has(&mut t, "Black") && has(&mut t, "04:00") && has(&mut t, "01:05"), "{:?}", texts(&mut t));
    t.sh.s.sel.set(vec![Obj::Track(1)]);
    t.frames(2);
    t.go("command track.display");
    for (id, on) in [("tl.written.none", true), ("tl.written.clip", false), ("tl.written.durations", true), ("tl.written.labels", false)] {
        let n = t.hl.tree().nodes.iter().find(|n| n.path.ends_with(id)).unwrap_or_else(|| panic!("{id}\n{}", t.hl.dump())).clone();
        assert_eq!(n.flags.has(pn_ui::prelude::Flags::CHECKED), on, "{id}");
    }
}
/// Several clips renamed, and coloured, at once: one step each.
#[test]
fn a_batch_is_renamed_in_one_step() {
    let Some(mut t) = rig() else { return };
    let held = t.p();
    let n = t.sh.s.app.engine.doc.position().0;
    t.sh.s.sel.set(vec![Obj::Clip(11), Obj::Clip(13)]);
    t.sh.s.sel.lead = Some(Obj::Clip(11));
    t.frames(3);
    t.go("key enter");
    t.go("key cmd+a\ntype Harbour A\nkey enter");
    let name = |t: &T, i: Id| t.p().active().unwrap().clip(i).unwrap().name.clone();
    assert_eq!((name(&t, 11).as_str(), name(&t, 13).as_str(), name(&t, 12).as_str()), ("Harbour A", "Harbour A", "Black"));
    assert_eq!(t.sh.s.app.engine.doc.position().0, n + 1);
    t.sh.s.app.engine.doc.undo();
    assert_eq!(*t.p(), *held);
    // as agents do it, with a label
    let call = |t: &T, a: serde_json::Value| t.sh.s.app.call(&pn_commands::Ctx::none(), "edit", a).map(|o| o.json).unwrap();
    call(&t, serde_json::json!({"op": "rename", "clips": ["clip:11", "clip:12", "clip:13"], "name": "X"}));
    assert_eq!(t.sh.s.app.engine.doc.position().0, n + 1);
    call(&t, serde_json::json!({"op": "label", "clips": ["clip:11", "clip:12", "clip:13"], "value": "olive"}));
    assert!([11, 12, 13].iter().all(|i| t.p().active().unwrap().clip(*i).unwrap().label == LabelColor::Olive));
    assert_eq!(t.sh.s.app.engine.doc.position().0, n + 2);
    t.sh.s.app.engine.doc.undo();
    t.sh.s.app.engine.doc.undo();
    assert_eq!(*t.p(), *held);
}
