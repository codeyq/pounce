//! Kept pictures, end to end: what was played plays again without being drawn, edits cost what they change and nothing else, and whatever happens
//! to files, disks and processes, what is shown is what rendering gives.
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::cache::*;
use pn_engine::frames::FrameServer;
use pn_engine::playback::*;
use pn_engine::{Engine, background::Background};
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(24, 1);
fn at(f: i64) -> Time {
    R.from_frame(f)
}
fn mid(f: i64) -> Time {
    at(f) + R.frame_dur() / 2
}
#[derive(Default)]
struct Hand {
    t: Mutex<Time>,
    on: Mutex<bool>,
}
impl MasterClock for Hand {
    fn start(&self, _: &SequenceRef, _: &ProjectRef, t: Time, _: f64) {
        *self.t.lock() = t;
        *self.on.lock() = true;
    }
    fn stop(&self) {
        *self.on.lock() = false;
    }
    fn seek(&self, t: Time) {
        *self.t.lock() = t;
    }
    fn scrub(&self, _: &ProjectRef, _: &SequenceRef, _: Time) {}
    fn position(&self) -> Option<Time> {
        self.on.lock().then(|| *self.t.lock())
    }
    fn project_changed(&self, _: &ProjectRef) {}
}
/// A folder of the test's own.
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-kept-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
struct Rig {
    doc: Arc<Document>,
    pb: Arc<Playback>,
    hand: Arc<Hand>,
    cache: Arc<Cache>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.cache.shutdown();
        self.pb.shutdown();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Two clips of moving noise, 60 frames each, with an effect.
fn project() -> Project {
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let mut clip = |start: i64, scale: f32| {
        let id = p.new_id();
        let fx = p.new_id();
        let mut c = Clip {
            id,
            kind: ClipKind::Generator,
            generator: "noise".into(),
            start: at(start),
            dur: at(60),
            name: "g".into(),
            ..Default::default()
        };
        c.gen_params.set_f(schemas::generator("noise").unwrap(), "scale", scale).unwrap();
        c.fx.push(Effect::new(fx, "vignette"));
        Arc::new(c)
    };
    let clips = vec![clip(0, 60.0), clip(60, 30.0)];
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    let s = Sequence { rate: R, width: 320, height: 180, video: vec![Arc::new(t)], ..Default::default() };
    p.active_sequence = p.add_sequence(s);
    p
}
fn rig(name: &str, mode: Mode) -> Rig {
    let dir = dir(name);
    let doc = Arc::new(Document::new(project()));
    let frames = Arc::new(FrameServer::default());
    let pb = Playback::new(doc.clone(), frames.clone());
    let background = Arc::new(Background::default());
    // whatever the temperature and the power supply of this Mac
    background.pretend(Some((0, false, false)));
    let cache = Cache::new(doc.clone(), frames, background);
    cache.pretend(|s| *s = Settings { mode, scale: Scale::Full, folder: dir.to_string_lossy().into_owned(), ..Default::default() });
    cache.run();
    pb.set_cache(cache.clone());
    let hand = Arc::new(Hand::default());
    pb.set_clock(hand.clone());
    pb.set_view(ViewSettings { w: 320, h: 180, ..ViewSettings::default() });
    // files (fonts) that were looked at for the first time are not trusted at once
    rested(&doc, &pb);
    Rig { doc, pb, hand, cache, dir }
}
fn rested(doc: &Document, _: &Playback) {
    let p = doc.snapshot();
    let s = p.active().unwrap().clone();
    until("files have rested", || Plan::build(&p, &s, at(1), &RenderOpts::new(64, 36)).identity().unwrap().rested);
}
#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(90), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}
#[track_caller]
fn shows(r: &Rig, f: i64) -> Arc<ViewerFrame> {
    let t = Instant::now();
    loop {
        if let Some(x) = r.pb.current().filter(|x| x.frame == f && x.complete) {
            return x;
        }
        assert!(t.elapsed() < Duration::from_secs(60), "frame {f} never came");
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[track_caller]
fn tick(r: &Rig, f: i64) -> Arc<ViewerFrame> {
    until("frames ahead", || r.pb.stats().ahead >= 2);
    *r.hand.t.lock() = mid(f);
    shows(r, f)
}
fn bits(t: &pn_gpu::Tex) -> Vec<u16> {
    let q = &gpu().background;
    let b = q.buffer(t.width() as usize * t.height() as usize * 8);
    let mut c = q.cmd("read");
    c.copy_to_buffer(t, &b);
    c.commit().wait().unwrap();
    b.read::<u16>(0, t.width() as usize * t.height() as usize * 4)
}
/// What rendering gives now, by the same options.
fn live(doc: &Document, f: i64, o: &RenderOpts) -> Vec<u16> {
    let p = doc.snapshot();
    let s = p.active().unwrap().clone();
    let plan = Plan::build(&p, &s, at(f), &RenderOpts { exact: true, live: false, ..o.clone() });
    let q = &gpu().background;
    let tex = q.texture(o.w, o.h, fmt::RGBA16F);
    let mut cmd = q.cmd("live");
    let none = |_: &Need| None;
    Renderer::global().render(&mut cmd, &plan, &none, &tex, q).unwrap();
    cmd.commit().wait().unwrap();
    bits(&tex)
}
fn draft(w: u32, h: u32) -> RenderOpts {
    RenderOpts { quality: Quality::Draft, ..RenderOpts::new(w, h) }
}
fn edit(r: &Rig, clip: usize, scale: f32) {
    let s = r.doc.snapshot().active_sequence;
    r.doc
        .edit("x", "", |p| {
            let id = p.seq(s).unwrap().video[0].clips[clip].id;
            p.clip_mut(s, id)?.gen_params.set_f(schemas::generator("noise").unwrap(), "scale", scale)
        })
        .unwrap();
}

/// Where pictures are kept is asked of the disk once a second, whatever is edited: a drag changes the project 120 times a second and each of its pictures
/// asks for the store. Another folder is another place at once.
#[test]
fn an_edit_does_not_ask_where_pictures_are_kept() {
    let r = rig("where", Mode::Off);
    r.cache.store();
    let (before, t) = (r.cache.looked(), Instant::now());
    for k in 0..300 {
        edit(&r, 0, 20.0 + k as f32 * 0.1);
        r.cache.store();
    }
    let n = r.cache.looked() - before;
    assert!(n <= t.elapsed().as_secs() + 1, "300 edits asked {n} times in {:.1} s", t.elapsed().as_secs_f64());
    let before = r.cache.looked();
    r.doc.edit("folder", "", |p| Ok(p.folders.cache = "elsewhere".into())).unwrap();
    r.cache.store();
    assert_eq!(r.cache.looked(), before + 1);
}
/// play-frame-cache: the second pass of a loop is not drawn at all, and every bit is the same.
#[test]
fn the_second_pass_of_a_loop_comes_from_memory() {
    let r = rig("loop", Mode::Off);
    r.pb.play_range(at(10), at(22), 1.0);
    r.pb.set_loop(true);
    let first: Vec<_> = (10..22).map(|f| tick(&r, f)).collect();
    // what the packers were too late for (others use the GPU) is drawn and kept again
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(200));
        if r.cache.ram.len() >= 12 {
            break;
        }
        (10..22).for_each(|f| drop(tick(&r, f)));
    }
    assert!(r.cache.ram.len() >= 12);
    let drawn = r.pb.stats().rendered;
    let pass: Vec<_> = (10..22).map(|f| tick(&r, f)).collect();
    let pass2: Vec<_> = (10..22).map(|f| tick(&r, f)).collect();
    let memory = pass2.iter().filter(|f| f.kept == Some(From::Memory)).count();
    assert_eq!(memory, 12, "{:?}", pass2.iter().map(|f| f.kept).collect::<Vec<_>>());
    assert!(r.pb.stats().rendered - drawn <= 6, "frames that were on their way: {}", r.pb.stats().rendered - drawn);
    for (a, b) in first.iter().zip(&pass2).chain(first.iter().zip(&pass)) {
        assert!(bits(&a.tex) == bits(&b.tex), "frame {}", a.frame);
    }
    for f in &pass2 {
        assert!(bits(&f.tex) == live(&r.doc, f.frame, &draft(320, 180)), "frame {}", f.frame);
    }
}
/// An edit costs the frames it changes; taking it back costs nothing.
#[test]
fn edits_cost_what_they_change() {
    let r = rig("edits", Mode::Off);
    let pass = |r: &Rig| -> Vec<Option<From>> {
        r.pb.play_range(at(52), at(68), 1.0);
        r.pb.set_loop(true);
        for _ in 0..2 {
            (52..68).for_each(|f| drop(tick(r, f)));
        }
        let v = (52..68).map(|f| tick(r, f).kept).collect();
        r.pb.pause();
        v
    };
    let all = [Some(From::Memory); 16];
    until("everything is kept", || pass(&r) == all);
    // the second clip: its frames are drawn once more, those of the first are not
    edit(&r, 1, 31.0);
    r.pb.play_range(at(52), at(68), 1.0);
    r.pb.set_loop(true);
    let v: Vec<_> = (52..68).map(|f| tick(&r, f)).collect();
    assert!(v[..8].iter().all(|f| f.kept == Some(From::Memory)), "{:?}", v.iter().map(|f| f.kept).collect::<Vec<_>>());
    assert!(v[8..].iter().all(|f| f.kept.is_none()));
    for f in &v {
        assert!(bits(&f.tex) == live(&r.doc, f.frame, &draft(320, 180)), "frame {}", f.frame);
    }
    r.pb.pause();
    r.doc.undo();
    let before = r.pb.stats().rendered;
    assert_eq!(pass(&r), all, "undo finds the old pictures again");
    assert!(r.pb.stats().rendered - before <= 2);
}
/// play-render-cache: what is on disk is what rendering gives, bit for bit, and it is what is shown.
#[test]
fn kept_on_disk_is_shown_and_equal() {
    let r = rig("disk", Mode::Manual);
    let p = r.doc.snapshot();
    let s = p.active().unwrap().clone();
    r.pb.seek(at(5), false);
    shows(&r, 5);
    let m = r.cache.render(&s, 0..30, &|_, _| {}, &|| true);
    assert_eq!((m.made, m.had, m.failed), (30, 0, 0), "{m:?}");
    assert_eq!(r.cache.render(&s, 0..30, &|_, _| {}, &|| true).had, 30);
    let o = r.cache.opts(&s);
    assert_eq!((o.w, o.h, o.quality), (320, 180, Quality::High));
    r.pb.seek(at(0), false);
    r.pb.play(1.0);
    for f in 0..30 {
        let x = tick(&r, f);
        assert_eq!(x.kept, Some(From::Disk), "frame {f}");
        assert!(bits(&x.tex) == live(&r.doc, f, &o), "frame {f}");
    }
    assert!(tick(&r, 33).kept.is_none_or(|k| k == From::Memory));
    r.pb.pause();
    assert_eq!(r.cache.verify(&s, 0..30, 30, &|| true).unwrap(), (30, vec![]));
    // off: nothing from disk is shown
    r.cache.pretend(|s| s.mode = Mode::Off);
    r.pb.seek(at(12), false);
    r.pb.invalidate();
    until("drawn", || r.pb.current().is_some_and(|x| x.frame == 12 && x.kept != Some(From::Disk)));
}
/// A file that was spoiled is not shown; it is drawn, and made again.
#[test]
fn a_spoiled_file_is_drawn_and_made_again() {
    let r = rig("spoiled", Mode::Manual);
    let s = r.doc.snapshot().active().unwrap().clone();
    r.cache.render(&s, 0..8, &|_, _| {}, &|| true);
    let files: Vec<PathBuf> = std::fs::read_dir(r.cache.store().dir())
        .unwrap()
        .flatten()
        .filter(|d| d.file_name().len() == 2)
        .flat_map(|d| std::fs::read_dir(d.path()).unwrap().flatten())
        .map(|e| e.path())
        .collect();
    assert_eq!(files.len(), 8);
    for (i, f) in files.iter().enumerate() {
        let mut b = std::fs::read(f).unwrap();
        match i % 3 {
            0 => b.truncate(b.len() / 2),
            1 => {
                let n = b.len() - 5;
                b[n] ^= 4
            }
            _ => b.clear(),
        }
        std::fs::write(f, b).unwrap();
    }
    let o = r.cache.opts(&s);
    for f in 0..8 {
        // another place first: what is on the screen already is not looked for
        r.pb.seek(at(40), false);
        shows(&r, 40);
        r.pb.seek(at(f), false);
        assert_ne!(shows(&r, f).kept, Some(From::Disk));
    }
    assert_eq!(r.cache.stats().spoiled, 8);
    let m = r.cache.render(&s, 0..8, &|_, _| {}, &|| true);
    assert_eq!((m.made, m.failed), (8, 0));
    assert_eq!(r.cache.verify(&s, 0..8, 8, &|| true).unwrap(), (8, vec![]));
    r.pb.seek(at(3), false);
    until("from disk again", || {
        r.pb.current().is_some_and(|x| x.frame == 3 && (x.kept == Some(From::Disk) && bits(&x.tex) == live(&r.doc, 3, &o)))
    });
}
/// Somebody edits while the worker renders, plays meanwhile, and undoes: what is shown is always what the project of that moment gives.
#[test]
fn editing_while_it_renders_shows_nothing_old() {
    let r = rig("edit-while", Mode::Manual);
    let p = r.doc.snapshot();
    let s = p.active().unwrap().clone();
    r.cache.pretend(|c| c.mark(&p.uuid, s.id, [0, 120], true));
    r.pb.seek(at(0), false);
    let mut rng = 9u64;
    let mut found = 0;
    for round in 0..40 {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut f = (rng >> 33) as i64 % 120;
        match round % 5 {
            0 | 1 => edit(&r, (round % 2) as usize, 20.0 + (rng >> 40) as f32 % 60.0),
            2 => drop(r.doc.undo()),
            3 => drop(r.doc.redo()),
            _ => {
                // what is known is about the project as it was until the worker has looked again
                std::thread::sleep(Duration::from_millis(1200));
                until("something is kept", || r.cache.status().is_some_and(|s| s.kept >= 4));
                let st = r.cache.status().unwrap();
                f = st.spans.iter().find(|s| s.what == What::Kept).map_or(f, |s| s.from);
            }
        }
        r.pb.seek(at(f), false);
        let rev = r.doc.revision();
        let x = {
            let t = Instant::now();
            loop {
                match r.pb.current() {
                    Some(x) if x.frame == f && x.rev == rev => break x,
                    _ => assert!(t.elapsed() < Duration::from_secs(60), "round {round}"),
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        // what is drawn now may be drawn by the interpreter while its shader is being made; what was kept never was
        if let Some(from) = x.kept {
            let o = if from == From::Disk { r.cache.opts(&s) } else { RenderOpts::new(320, 180) };
            assert!(bits(&x.tex) == live(&r.doc, f, &o), "round {round}, frame {f}, kept {:?}", x.kept);
            found += 1;
        }
    }
    assert!(found > 0, "nothing kept was ever shown: this proves nothing");
    until("the rest is rendered", || r.cache.status().is_some_and(|s| s.kept == 120));
    assert_eq!(r.cache.stats().spoiled, 0);
    let s = r.doc.snapshot().active().unwrap().clone();
    assert_eq!(r.cache.verify(&s, 0..120, 40, &|| true).unwrap(), (40, vec![]));
}
/// Smart: what keeps up is left alone, what does not is kept, and the ruler says so.
#[test]
fn smart_keeps_what_does_not_keep_up() {
    const HEAVY: i64 = 16;
    let r = rig("smart", Mode::Smart);
    // the second clip is made far too expensive
    let s = r.doc.snapshot().active_sequence;
    r.doc
        .edit("heavy", "", |p| {
            let id = p.seq(s).unwrap().video[0].clips[1].id;
            let ids: Vec<Id> = (0..60).map(|_| p.new_id()).collect();
            let c = p.clip_mut(s, id)?;
            for i in ids {
                let mut e = Effect::new(i, "lens_blur");
                e.params.set_f(schemas::video_fx("lens_blur").unwrap(), "radius", 200.0)?;
                c.fx.push(e);
            }
            // short: every picture of it is drawn at full quality, on a machine that others use as well
            c.dur = at(HEAVY);
            let q = p.seq_mut(s)?;
            (q.width, q.height) = (1280, 720);
            Ok(())
        })
        .unwrap();
    r.pb.set_view(ViewSettings { w: 1280, h: 720, ..ViewSettings::default() });
    r.pb.seek(at(64), false);
    let seq = r.doc.snapshot().active().unwrap().clone();
    until("measured", || r.cache.status().is_some_and(|s| s.unmeasured == 0));
    let light = r.cache.measure_now(&seq, 0..60).unwrap();
    let heavy = r.cache.measure_now(&seq, 60..60 + HEAVY).unwrap();
    assert!(!light.heavy(), "{light:?}");
    if !heavy.heavy() {
        eprintln!("this machine draws 60 lens blurs in time: {heavy:?}");
        return;
    }
    until("rendered", || r.cache.status().is_some_and(|s| s.kept == HEAVY && s.wanted == HEAVY));
    let st = r.cache.status().unwrap();
    // heavy is what takes the GPU more than 0.75 of a frame's time (`Cost::heavy`): less than 24 / 0.75 pictures per second
    assert!(
        st.spans
            .iter()
            .filter(|s| s.what == What::Kept)
            .all(|s| s.from >= 60 && s.to <= 60 + HEAVY && s.fps.is_some_and(|f| f < 24.0 / 0.75)),
        "{:?}",
        st.spans
    );
    r.pb.seek(at(70), false);
    assert_eq!(shows(&r, 70).kept, Some(From::Disk));
}
/// The worker waits while somebody plays, and says so.
#[test]
fn nothing_is_rendered_while_playing() {
    let e = Engine::with(Document::new(project()));
    let d = dir("playing");
    e.background.pretend(Some((0, false, false)));
    let p = e.project();
    let s = p.active().unwrap().clone();
    e.playback.set_clock(Arc::new(Hand::default()));
    e.playback.set_view(ViewSettings { w: 320, h: 180, ..ViewSettings::default() });
    rested(&e.doc, &e.playback);
    e.playback.play(1.0);
    e.cache.pretend(|c| {
        *c = Settings { mode: Mode::Manual, scale: Scale::Full, folder: d.to_string_lossy().into_owned(), ..Default::default() };
        c.mark(&p.uuid, s.id, [0, 100], true);
    });
    until("it waits", || {
        e.background.list().iter().any(|i| i.class == Some(pace::Class::Cache) && i.why == Some(pn_engine::background::Why::Playing))
    });
    let n = e.cache.store().written.load(Relaxed);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(e.cache.store().written.load(Relaxed), n);
    e.playback.pause();
    until("it renders", || e.cache.status().is_some_and(|s| s.kept == 100));
    until("and is done", || !e.background.list().iter().any(|i| i.class == Some(pace::Class::Cache)));
    e.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
/// Another Pounce on this Mac throws the pictures away that this one has made: what is said to be kept is there, and what is rendered again is.
#[test]
fn another_process_clears_the_folder() {
    let e = Engine::with(Document::new(project()));
    let d = dir("cleared");
    e.background.pretend(Some((0, false, false)));
    rested(&e.doc, &e.playback);
    let p = e.project();
    let s = p.active().unwrap().clone();
    e.cache.pretend(|c| {
        // nothing is rendered in the background: what is there is what was asked for
        *c = Settings { mode: Mode::Off, scale: Scale::Full, folder: d.to_string_lossy().into_owned(), ..Default::default() };
        c.mark(&p.uuid, s.id, [0, 20], true);
    });
    let render = || e.cache.render(&s, 0..20, &|_, _| {}, &|| true);
    let files = || files_in(&e.cache.settings().dir());
    let m = render();
    assert_eq!((m.made, m.had, m.failed, files()), (20, 0, 0, 20));
    let m = render();
    assert_eq!((m.made, m.had), (0, 20));
    let other = pn_engine::cache::store::Store::new(e.cache.settings().dir(), 1 << 40, 0);
    other.look();
    assert_eq!(other.clean(None).pictures, 20);
    assert_eq!(files(), 0);
    let st = e.cache.status_now(&s);
    assert!(!st.spans.iter().any(|x| x.what == What::Kept), "{:?}", st.spans);
    let m = render();
    assert_eq!((m.made, m.had, files()), (20, 0, 20), "what is not there is not counted as there, but made");
    let (n, bad) = e.cache.verify(&s, 0..20, 20, &|| true).unwrap();
    assert_eq!((n, bad.len()), (20, 0));
    // without looking first, and in the middle of it: the file of each picture decides
    other.look();
    other.clean(None);
    let m = render();
    assert_eq!((m.made, m.had, files()), (20, 0, 20));
    let m = e.cache.render(
        &s,
        0..20,
        &|n, _| {
            if n == 1 {
                other.look();
                assert_eq!(other.clean(None).pictures, 20);
            }
        },
        &|| true,
    );
    assert_eq!((m.made, m.had, files()), (19, 1, 19), "the first was there when it was asked for, the others were not any more");
    e.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
/// Settings of a test are its own: another engine starts with those that are kept, and would clean up in the test's folder.
#[test]
fn pretended_settings_are_kept_to_themselves() {
    let d = dir("alone");
    // a value of this run: what an earlier one left behind is not it
    let days = 1000 + std::process::id();
    let e = Engine::with(Document::new(project()));
    e.cache.pretend(|s| (s.mode, s.folder) = (Mode::Off, d.to_string_lossy().into_owned()));
    e.cache
        .set(|s| {
            s.days = days;
            Ok(())
        })
        .unwrap();
    assert_eq!(e.cache.settings().days, days);
    let other = Engine::with(Document::new(project()));
    let o = other.cache.settings();
    assert!(o.days != days && o.dir() != e.cache.settings().dir(), "{o:?}");
    other.shutdown(false);
    e.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
/// Pictures in a folder, as files.
fn files_in(d: &std::path::Path) -> usize {
    let sub = std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_name().len() == 2);
    let all = sub.flat_map(|e| std::fs::read_dir(e.path()).into_iter().flatten().flatten());
    all.filter(|e| e.path().extension().is_some_and(|x| x == "pnpic")).count()
}
/// A render takes kept pictures only when it was asked to, proves them, and gives them up at the first that is not equal (two short encodes).
#[test]
fn delivery_takes_only_what_is_proven() {
    use pn_engine::cache::pack::pack;
    use pn_engine::export::ExportSettings;
    let e = Engine::with(Document::new(project()));
    let d = dir("deliver");
    e.background.pretend(Some((0, false, false)));
    rested(&e.doc, &e.playback);
    e.cache.pretend(|s| {
        *s = Settings { mode: Mode::Manual, scale: Scale::Full, folder: d.to_string_lossy().into_owned(), ..Default::default() }
    });
    let s = e.project().active().unwrap().clone();
    let m = e.cache.render(&s, 0..20, &|_, _| {}, &|| true);
    assert_eq!((m.made + m.had, m.failed), (20, 0), "{m:?}");
    let render = |name: &str, use_kept: bool| {
        let out = d.join(name);
        let set =
            ExportSettings { codec: pn_media::VideoCodec::Prores422Hq, audio: pn_media::AudioCodec::None, use_kept, ..Default::default() };
        let id = e.exporter.add(s.id, &out.to_string_lossy(), set, Some((at(0), at(30)))).unwrap();
        let st = e.exporter.wait(id, Duration::from_secs(120)).unwrap();
        assert_eq!(st.state, JobState::Done, "{}", st.error);
        st
    };
    assert_eq!(render("plain.mov", false).kept_frames, 0);
    let st = render("kept.mov", true);
    assert_eq!((st.kept_frames, st.warnings.len()), (20, 0), "{:?}", st.warnings);
    // the same movie
    let frames = |n: &str| -> Vec<Vec<u8>> {
        let src = pn_media::open_video(&d.join(n), 0, Default::default()).unwrap();
        (0..30).map(|i| src.get(i).unwrap().pb.map_read(0, |b, _| b.to_vec()).unwrap()).collect()
    };
    assert!(frames("plain.mov") == frames("kept.mov"), "a render with kept pictures is another movie");
    // a picture that is not what rendering gives, whole and under the right key
    let o = e.cache.opts(&s);
    let p = e.project();
    let id = |f: i64| Plan::build(&p, &s, at(f), &o).identity().unwrap().key;
    let q = &gpu().background;
    let grey = pack(q, &q.texture_from(320, 180, fmt::RGBA16F, &vec![0x38; 320 * 180 * 8])).unwrap();
    let store = e.cache.store();
    store.remove(id(0));
    store.put(id(0), &grey, 0).unwrap().unwrap();
    let st = render("broken.mov", true);
    assert!(st.kept_frames == 0 && st.warnings.iter().any(|w| w.contains("render cache")), "{st:?}");
    assert!(frames("plain.mov") == frames("broken.mov"));
    assert!(!store.has(id(0)), "thrown away");
    assert_eq!(e.cache.verify(&s, 0..20, 20, &|| true).unwrap(), (19, vec![]));
    e.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
/// The disk is full, or the cache is as large as it may be: it is said, nothing is left half done, and it goes on when there is room again.
#[test]
fn a_full_disk_is_said() {
    use pn_engine::cache::store::Full;
    let r = rig("full", Mode::Manual);
    let s = r.doc.snapshot().active().unwrap().clone();
    let m = r.cache.render(&s, 0..1, &|_, _| {}, &|| true);
    assert_eq!(m.made, 1);
    let one = r.cache.stats().disk.bytes;
    pn_base::output::simulate_full(&r.dir, Some(one * 5));
    let m = r.cache.render(&s, 0..30, &|_, _| {}, &|| true);
    assert!(m.full == Some(Full::Volume) && m.made < 30, "{m:?}");
    assert_eq!(r.cache.verify(&s, 0..30, 30, &|| true).unwrap(), (m.made + m.had, vec![]));
    r.pb.seek(at(20), false);
    let x = shows(&r, 20);
    assert_ne!(x.kept, Some(From::Disk));
    pn_base::output::simulate_full(&r.dir, None);
    let m = r.cache.render(&s, 0..30, &|_, _| {}, &|| true);
    assert_eq!((m.full, m.made + m.had), (None, 30));
    // as large as it may be: what is wanted now stays, the worker says why it stands still
    let p = r.doc.snapshot();
    let all = r.cache.stats().disk.bytes;
    r.cache.store().clean(None);
    r.cache.pretend(|c| {
        c.limit_bytes = all / 2;
        c.mark(&p.uuid, s.id, [0, 60], true)
    });
    until("it is full", || r.cache.status().is_some_and(|s| s.full == Some(Full::Limit)));
    let st = r.cache.status().unwrap();
    assert!(st.kept > 5 && st.kept < 60 && r.cache.stats().disk.bytes <= all / 2, "{} {:?}", st.kept, r.cache.stats());
    let evicted = r.cache.stats().evicted;
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(r.cache.stats().evicted, evicted, "it does not go round in circles");
    // the same half is kept, and it is right
    assert_eq!(r.cache.verify(&s, 0..60, 60, &|| true).unwrap(), (st.kept, vec![]));
}
