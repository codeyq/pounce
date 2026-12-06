//! Photographs, as somebody waits for them: the next one, a slider, a thousand of them taken in and grouped, the way out. Files of real cameras, because
//! what they cost is their compression and their size: `media/photos` or `POUNCE_RAW_SAMPLES` (one file a camera,  says which).
use super::media::fresh_cache;
use super::play::when_drawn;
use crate::harness::*;
use crate::result::Kind;
use crate::{sys, telemetry::workspace_root};
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::playback::{Playback, ViewSettings, ViewerFrame};
use pn_engine::thumbs::Prio;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// The viewer of the Photo page in a window of 1728×1117 points at 2x.
const VIEW: (u32, u32) = (2200, 1466);
/// Files larger than this are of 60 MP.
const LARGE: u64 = 70 << 20;

/// The files of the cameras, by name.
fn samples() -> Result<Vec<PathBuf>> {
    let of = std::env::var_os("POUNCE_RAW_SAMPLES").map_or_else(|| workspace_root().join("media/photos"), PathBuf::from);
    let mut v = vec![];
    let mut todo = vec![of];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).map_err(|_| skipped("no camera RAW files: media/photos or POUNCE_RAW_SAMPLES"))?.flatten() {
            match e.path() {
                p if p.is_dir() => todo.push(p),
                p if pn_media::is_image(&p) => v.push(p),
                _ => {}
            }
        }
    }
    if v.is_empty() {
        return Err(skipped("no camera RAW files: media/photos or POUNCE_RAW_SAMPLES"));
    }
    v.sort();
    Ok(v)
}
fn large(v: &[PathBuf]) -> Vec<PathBuf> {
    v.iter().filter(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > LARGE)).cloned().collect()
}
/// `n` photos, each a file of its own that shares its blocks with a sample (APFS), with other bytes at its end: no two are one for an import.
fn many(name: &str, of: &[PathBuf], n: usize) -> Result<PathBuf> {
    use std::io::Write;
    let d = workspace_root().join("target/perf/photos").join(format!("{name}-{n}"));
    std::fs::create_dir_all(&d)?;
    for k in 0..n {
        let from = &of[k % of.len()];
        let to = d.join(format!("p{k:04}.{}", from.extension().context("ending")?.to_string_lossy()));
        if !to.exists() {
            std::fs::copy(from, &to)?;
            std::fs::OpenOptions::new().append(true).open(&to)?.write_all(format!("{k:08}").as_bytes())?;
        }
    }
    Ok(d)
}
fn call(a: &App, tool: &str, args: Value) -> Result<Value> {
    Ok(a.call(&Ctx::none(), tool, args).with_context(|| tool.to_string())?.json)
}
/// A project with these photos in one album, which is open. Nothing of them was decoded.
struct Desk {
    app: Arc<App>,
    seq: SequenceRef,
    /// When what was seen last became clearer: the second picture of it, or the last one.
    clear: std::cell::Cell<f64>,
}
impl Desk {
    fn new(paths: &[PathBuf]) -> Result<Desk> {
        let app = App::new(Engine::with(Document::default()));
        app.engine.know_volumes();
        call(&app, "media_import", json!({"paths": paths}))?;
        Ok(Desk::with(app)?.shown())
    }
    /// Open in the viewer of the Photo page.
    fn shown(self) -> Desk {
        let pb = self.pb();
        pb.set_sequence(self.seq.id);
        // (an album of upright and lying photos has a square frame, as wide as a lying photo is seen)
        let h = (VIEW.0 as f64 * self.seq.height as f64 / self.seq.width.max(1) as f64).round() as u32;
        pb.set_view(ViewSettings { w: VIEW.0, h, ..Default::default() });
        self
    }
    fn with(app: Arc<App>) -> Result<Desk> {
        let mut ids: Vec<(String, Id)> = app.project().media.values().map(|m| (m.path.clone(), m.id)).collect();
        ids.sort();
        let o = call(&app, "photo", json!({"op": "album", "name": "bench", "plain": true, "ids": ids.iter().map(|m| format!("media:{}", m.1)).collect::<Vec<_>>()}))?;
        let id = o["album"].as_str().and_then(|s| s.strip_prefix("timeline:")?.parse().ok()).context("album")?;
        let seq = app.project().seq(id).cloned().context("album")?;
        fresh_cache();
        Ok(Desk { app, seq, clear: Default::default() })
    }
    fn pb(&self) -> &Arc<Playback> {
        &self.app.engine.playback
    }
    fn clips(&self) -> Vec<ClipRef> {
        self.seq.video.iter().flat_map(|t| t.clips.iter().cloned()).collect()
    }
    /// Goes to a photo and waits for it: nanoseconds until something of it is on the screen, and until it is as sharp as it gets.
    fn go(&self, c: &Clip) -> Result<(f64, f64)> {
        let f = self.seq.rate.to_frame(c.start);
        let t = Instant::now();
        self.pb().seek(c.start, false);
        self.arrives(t, |v| v.frame == f).with_context(|| c.name.clone())
    }
    /// What the window shows of a photo of so many pixels at 100 %: its middle.
    fn window(&self, v: (u32, u32)) {
        // (to compare with: all of it is drawn)
        if std::env::var_os("POUNCE_BENCH_WHOLE").is_some() {
            return;
        }
        let (w, h) = ((VIEW.0 as f32 / v.0 as f32).min(1.0), (VIEW.1 as f32 / v.1 as f32).min(1.0));
        self.pb().set_seen(Some([0.5 - w / 2.0, 0.5 - h / 2.0, w, h]))
    }
    fn arrives(&self, t: Instant, ok: impl Fn(&ViewerFrame) -> bool) -> Result<(f64, f64)> {
        let (mut seen, mut first, mut clear) = (None, 0, None);
        loop {
            if let Some(v) = self.pb().current().filter(|v| ok(v) && v.faults.is_empty()) {
                if seen.is_none() {
                    when_drawn(&v, |_| ())?.wait()?;
                    seen = Some(t.elapsed().as_nanos() as f64);
                    first = v.serial
                } else if clear.is_none() && v.serial != first {
                    when_drawn(&v, |_| ())?.wait()?;
                    clear = Some(t.elapsed().as_nanos() as f64)
                }
                // (of a photo that is larger than the window what is on the screen is all that somebody sees)
                if v.complete || v.detail.is_some() {
                    when_drawn(&v, |_| ())?.wait()?;
                    self.clear.set(clear.unwrap_or(t.elapsed().as_nanos() as f64));
                    return Ok((seen.unwrap_or(0.0), t.elapsed().as_nanos() as f64));
                }
            }
            if t.elapsed() > Duration::from_secs(20) {
                let v = self.pb().current();
                bail!("the picture never arrived; error {:?}; shown: {:?}", self.pb().error(), v.map(|v| (v.frame, v.complete, v.faults.clone())))
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }
    fn close(self) {
        self.pb().shutdown();
        self.app.engine.frames.close_all();
        fresh_cache()
    }
}
/// Milliseconds one by one, for a person.
fn each(v: &[f64]) -> String {
    v.iter().map(|x| format!("{:.0}", x / 1e6)).collect::<Vec<_>>().join(" ")
}
fn load() -> String {
    sys::load().map_or("?".into(), |l| format!("{l:.0}"))
}
fn next(c: &mut Cx, files: &[PathBuf], looks: Duration) -> Result<()> {
    c.param("load", load());
    let d = Desk::new(files)?;
    let clips = d.clips();
    let (mut seen, mut sharp) = (vec![], vec![]);
    for (k, p) in clips.iter().enumerate() {
        let (a, b) = d.go(p)?;
        // (the first picture of a process makes its shaders)
        if k > 0 {
            seen.push(a);
            sharp.push(b);
        }
        std::thread::sleep(looks)
    }
    c.metric("seen", Kind::Wall, &seen);
    c.metric("sharp", Kind::Wall, &sharp);
    c.note(format!("ms until something is seen: {}; sharp: {}", each(&seen), each(&sharp)));
    d.close();
    Ok(())
}
pub fn add(s: &mut Suite) {
    s.add(Weight::System, "photo.next", "ten cameras, two of 60 MP, for the first time: from the key to the next photo, looking at each for 0.7 s", |c| {
        next(c, &samples()?, Duration::from_millis(700))
    });
    s.add(Weight::System, "photo.next.60mp", "twelve photos of 60 MP, for the first time: from the key to the next, looking at each for 0.7 s", |c| {
        let d = many("large", &large(&samples()?), 12)?;
        next(c, &list(&d)?, Duration::from_millis(700))
    });
    s.add(Weight::System, "photo.jump.60mp", "a photo of 60 MP in the middle of others is clicked, for the first time: until it is seen, and sharp", |c| {
        c.param("load", load());
        let d = many("large", &large(&samples()?), 48)?;
        let d = Desk::new(&list(&d)?)?;
        let clips = d.clips();
        let (mut seen, mut clear, mut sharp) = (vec![], vec![], vec![]);
        perf::reset_all();
        for k in 0..12 {
            // (none of them is beside one that was looked at)
            let (a, b) = d.go(&clips[k * 4])?;
            if k > 0 {
                seen.push(a);
                sharp.push(b);
                clear.push(d.clear.get())
            }
            std::thread::sleep(Duration::from_millis(700))
        }
        steps(c);
        c.metric("seen", Kind::Wall, &seen);
        c.metric("clear", Kind::Wall, &clear);
        c.metric("sharp", Kind::Wall, &sharp);
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.held.60mp", "the key is held: twelve photos of 60 MP, one each 100 ms; how many are seen, and how long the last takes", |c| {
        c.param("load", load());
        let d = many("large", &large(&samples()?), 12)?;
        let d = Desk::new(&list(&d)?)?;
        let clips = d.clips();
        d.go(&clips[0])?;
        let mut seen = 0;
        for p in &clips[1..clips.len() - 1] {
            let (f, t) = (d.seq.rate.to_frame(p.start), Instant::now());
            d.pb().seek(p.start, false);
            let mut had = false;
            while t.elapsed() < Duration::from_millis(100) {
                had |= d.pb().current().is_some_and(|v| v.frame == f && v.faults.is_empty());
                std::thread::sleep(Duration::from_micros(500));
            }
            seen += had as usize
        }
        let (a, b) = d.go(&clips[clips.len() - 1])?;
        c.value("missed", Kind::Count, (clips.len() - 2 - seen) as f64);
        c.value("last_seen", Kind::Wall, a);
        c.value("last_sharp", Kind::Wall, b);
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.drag.60mp", "a photo of 60 MP on the Photo page: exposure is dragged, until each change is on the screen", |c| {
        c.param("load", load());
        let d = many("large", &large(&samples()?), 12)?;
        let d = Desk::new(&list(&d)?[..1])?;
        let p = d.clips()[0].clone();
        d.go(&p)?;
        drag(c, &d, &p, "")?;
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.drag.set.60mp", "one photo of a set of 20 of 60 MP: exposure of the set is dragged, fitted and at 100 %, until each change is on the screen", |c| {
        c.param("load", load());
        let d = many("large", &large(&samples()?), 20)?;
        let d = Desk::new(&list(&d)?[..20])?;
        let ids: Vec<Id> = d.clips().iter().map(|k| k.id).collect();
        d.app.engine.doc.edit("set", "", |p| pn_model::edit::group_clips(p, d.seq.id, &ids, None, "set"))?;
        both(c, &d, &d.clips()[7])?;
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.drag.album2000", "a photo of 60 MP in an album of 2000: exposure is dragged, fitted and at 100 %, until each change is on the screen", |c| {
        c.param("load", load());
        let d = many("large", &large(&samples()?), 12)?;
        let app = App::new(Engine::with(Document::default()));
        app.engine.know_volumes();
        call(&app, "media_import", json!({"paths": &list(&d)?[..12]}))?;
        // (items of the same files: nothing but their number is asked for)
        app.engine.doc.edit("many", "", |p| {
            let of: Vec<MediaItem> = p.media.values().map(|m| MediaItem::clone(m)).collect();
            (12..2000).for_each(|k| drop(p.add_media(MediaItem { id: 0, ..of[k % of.len()].clone() })));
            Ok(())
        })?;
        let d = Desk::with(app)?.shown();
        ensure!(d.clips().len() == 2000, "{} of 2000 photos are in the album", d.clips().len());
        both(c, &d, &d.clips()[900])?;
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.white.60mp", "a photo of 60 MP on the Photo page: the light it is developed for is dragged, until each change is on the screen; and until it is developed, at rest", |c| {
        c.param("load", load());
        let d = many("large", &large(&samples()?), 12)?;
        let d = Desk::new(&list(&d)?[..1])?;
        let p = d.clips()[0].clone();
        d.go(&p)?;
        let (mut v, mut rests) = (vec![], vec![]);
        for k in 0..60 {
            let t = Instant::now();
            call(&d.app, "photo", json!({"op": "edit", "ids": [format!("clip:{}", p.id)], "values": {"raw_temperature": 4600 + k * 10}}))?;
            let rev = d.app.engine.doc.revision();
            if k % 20 == 19 {
                rests.push(d.arrives(t, |x| x.rev >= rev)?.1);
                continue;
            }
            let shown = loop {
                if let Some(x) = d.pb().current().filter(|x| x.rev >= rev) {
                    break x;
                }
                ensure!(t.elapsed() < Duration::from_secs(20), "the picture never arrived");
                std::thread::sleep(Duration::from_micros(200))
            };
            when_drawn(&shown, |_| ())?.wait()?;
            // (the first step of a drag makes the engine that the others are developed with)
            if k > 0 {
                v.push(t.elapsed().as_nanos() as f64)
            }
            // a hand gives a hundred values a second
            std::thread::sleep(Duration::from_millis(10).saturating_sub(t.elapsed()))
        }
        c.metric("change", Kind::Wall, &v);
        c.metric("rests", Kind::Wall, &rests);
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.zoom.60mp", "a photo of 60 MP from fit to 100 %: until each of its pixels is one of the picture; and exposure dragged there", |c| {
        c.param("load", load());
        let d = many("large", &large(&samples()?), 12)?;
        let d = Desk::new(&list(&d)?[..1])?;
        let p = d.clips()[0].clone();
        d.go(&p)?;
        let v = d.app.project().media.get(&p.media).and_then(|m| m.info.video.first().map(|v| (v.width, v.height))).context("size")?;
        let t = Instant::now();
        d.pb().set_view(ViewSettings { w: v.0, h: v.1, ..Default::default() });
        let (_, b) = d.arrives(t, |x| x.tex.width() == v.0)?;
        c.value("whole", Kind::Wall, b);
        d.window(v);
        drag(c, &d, &p, "at100.")?;
        c.value("memory", Kind::Bytes, sys::usage().footprint as f64);
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.import", "a thousand camera RAW files are taken in, and an album is made of them", |c| {
        c.param("load", load());
        let dir = many("all", &samples()?, 1000)?;
        let app = App::new(Engine::with(Document::default()));
        // (the first of them are there while the rest is read)
        let (t, first) = (Instant::now(), AtomicU64::new(0));
        std::thread::scope(|s| -> Result<()> {
            let all = s.spawn(|| app.call(&Ctx { actor: "person", ..Ctx::none() }, "media_import", json!({"paths": [dir]})));
            while !all.is_finished() {
                if first.load(Relaxed) == 0 && !app.project().media.is_empty() {
                    first.store(t.elapsed().as_nanos() as u64, Relaxed)
                }
                std::thread::sleep(Duration::from_millis(1))
            }
            all.join().map_err(|_| anyhow!("internal error"))??;
            Ok(())
        })?;
        c.value("import", Kind::Wall, t.elapsed().as_nanos() as f64);
        c.value("first", Kind::Wall, first.load(Relaxed) as f64);
        ensure!(app.project().media.len() == 1000, "{} of 1000 were taken in", app.project().media.len());
        let t = Instant::now();
        let d = Desk::with(app)?;
        c.value("album", Kind::Wall, t.elapsed().as_nanos() as f64);
        let t = Instant::now();
        call(&d.app, "photo", json!({"op": "group", "album": format!("timeline:{}", d.seq.id)}))?;
        c.value("group", Kind::Wall, t.elapsed().as_nanos() as f64);
        strip(c, &d)?;
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.drag.begun.60mp", "a photo of 60 MP as every camera RAW file begins (its tone, its lens), sharpened: exposure is dragged, fitted and at 100 %", |c| {
        c.param("load", load());
        let d = many("large", &large(&samples()?), 12)?;
        let d = Desk::new(&list(&d)?[..1])?;
        let p = d.clips()[0].clone();
        call(&d.app, "photo", json!({"op": "auto", "album": format!("timeline:{}", d.seq.id)}))?;
        call(&d.app, "photo", json!({"op": "edit", "ids": [format!("clip:{}", p.id)], "values": {"sharpening": 40, "aberration_red": 10}}))?;
        both(c, &d, &p)?;
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.drag.jpeg.60mp", "a JPEG of 60 MP: exposure is dragged, fitted and at 100 %, until each change is on the screen", |c| {
        c.param("load", load());
        let of = many("large", &large(&samples()?), 12)?;
        let dir = of.with_file_name("jpeg");
        std::fs::create_dir_all(&dir)?;
        let d = Desk::new(&list(&of)?[..1])?;
        let o = call(&d.app, "photo", json!({"op": "export", "album": format!("timeline:{}", d.seq.id), "folder": dir, "name": "large", "format": "jpeg", "space": "srgb", "overwrite": true}))?;
        d.close();
        let d = Desk::new(&[PathBuf::from(o["photos"][0]["path"].as_str().context("path")?)])?;
        both(c, &d, &d.clips()[0])?;
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.strip", "the strip of an album of 400 camera RAW files is scrolled a page of 16 at a time", |c| {
        c.param("load", load());
        let dir = many("all", &samples()?, 1000)?;
        let d = Desk::new(&list(&dir)?[..400])?;
        strip(c, &d)?;
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.auto", "ten cameras are developed as they showed their photos, per photo", |c| {
        c.param("load", load());
        let d = Desk::new(&samples()?)?;
        let n = d.clips().len() as f64;
        let t = Instant::now();
        call(&d.app, "photo", json!({"op": "auto", "album": format!("timeline:{}", d.seq.id)}))?;
        c.value("photo", Kind::Wall, t.elapsed().as_nanos() as f64 / n);
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.export.60mp", "ten photos of 60 MP written as JPEG, one command, per photo", |c| {
        c.param("load", load());
        let d = many("large", &large(&samples()?), 12)?;
        let d = Desk::new(&list(&d)?[..10])?;
        let to = workspace_root().join("target/perf/photos/out");
        let t = Instant::now();
        let o = call(&d.app, "photo", json!({"op": "export", "album": format!("timeline:{}", d.seq.id), "folder": to, "format": "jpeg", "overwrite": true}))?;
        c.value("photo", Kind::Wall, t.elapsed().as_nanos() as f64 / 10.0);
        let files: Vec<PathBuf> = o["photos"].as_array().into_iter().flatten().filter_map(|p| p["path"].as_str().map(PathBuf::from)).collect();
        ensure!(files.len() == 10, "{} of 10 were written", files.len());
        c.note(format!("{} of {} bytes", o["photos"][0]["size"], o["photos"][0]["bytes"]));
        files.iter().for_each(|f| drop(std::fs::remove_file(f)));
        d.close();
        Ok(())
    });
    s.add(Weight::System, "photo.memory", "200 camera RAW files one after another: memory of the process at its most", |c| {
        c.param("load", load());
        let dir = many("all", &samples()?, 1000)?;
        let d = Desk::new(&list(&dir)?[..200])?;
        let (mut most, mut v, mut idle) = (0, vec![], 0);
        for p in d.clips() {
            v.push(d.go(&p)?.1);
            most = most.max(sys::usage().footprint);
            idle = idle.max(pn_gpu::gpu().main.pool_bytes() + pn_gpu::gpu().background.pool_bytes())
        }
        c.value("most", Kind::Bytes, most as f64);
        let s = pn_media::cache::stats();
        steps(c);
        c.note(format!("at the most {} MB of textures were idle; {} pictures of photos have {} MB", idle >> 20, s.frames, s.bytes >> 20));
        c.metric("sharp", Kind::Wall, &v);
        d.close();
        // (what nobody uses any more is given back within ten seconds)
        std::thread::sleep(Duration::from_secs(12));
        c.value("after", Kind::Bytes, sys::usage().footprint as f64);
        Ok(())
    });
    s.add(Weight::Gpu, "photo.develop", "one file of 60 MP: what its development takes, whole, at a half and at a quarter of its size, and its preview", |c| {
        c.param("load", load());
        let f = large(&samples()?).first().cloned().context("no file of 60 MP")?;
        for (name, reduce) in [("whole", 1u8), ("half", 2), ("quarter", 4)] {
            let mut v = vec![];
            for _ in 0..c.scaled(12) {
                fresh_cache();
                let decode = Decode { raw: Develop { reduce, ..Default::default() }, ..Default::default() };
                let t = Instant::now();
                let s = pn_media::open_video(&f, 0, pn_media::OpenOptions { downscale: 1, decode, ..Default::default() })?;
                s.get(0)?;
                v.push(t.elapsed().as_nanos() as f64);
            }
            c.metric(name, Kind::Wall, &v)
        }
        c.events("preview", c.scaled(12), |_| pn_media::preview(Path::new(&f), 2048).map(drop))
    });
}
/// What the steps of developing took.
fn steps(c: &mut Cx) {
    for (name, s) in perf::all().into_iter().filter(|x| x.0.ends_with("_raw") && x.1.count > 0) {
        c.param(name, format!("{} of {:.0} ms", s.count, s.p50));
        println!("  {name}: {} of {:.0} ms", s.count, s.p50)
    }
    perf::reset_all()
}
/// Exposure is dragged on the Photo page, and at 100 %.
fn both(c: &mut Cx, d: &Desk, p: &Clip) -> Result<()> {
    d.go(p)?;
    drag(c, d, p, "")?;
    let v = d.app.project().media.get(&p.media).and_then(|m| m.info.video.first().map(|v| (v.width, v.height))).context("size")?;
    let t = Instant::now();
    d.pb().set_view(ViewSettings { w: v.0, h: v.1, ..Default::default() });
    d.arrives(t, |x| x.tex.width() == v.0)?;
    d.window(v);
    drag(c, d, p, "at100.")
}
/// Exposure is dragged: until each change is on the screen. No value comes twice, or its picture would be there already.
fn drag(c: &mut Cx, d: &Desk, p: &Clip, name: &str) -> Result<()> {
    let (mut cmd, mut v) = (vec![], vec![]);
    // (right after a photo was developed the GPU is at its highest clock: a hand comes later)
    std::thread::sleep(Duration::from_secs(3));
    for k in 0..c.scaled(80) + 8 {
        let t = Instant::now();
        // (the hand at the window: for others a command looks at the disk first)
        let hand = Ctx { actor: "person", ..Ctx::none() };
        d.app.call(&hand, "photo", json!({"op": "edit", "ids": [format!("clip:{}", p.id)], "values": {"exposure": k as f64 * 0.004 + 0.1}}))?;
        let called = t.elapsed().as_nanos() as f64;
        let rev = d.app.engine.doc.revision();
        let (_, b) = d.arrives(t, |x| x.rev >= rev)?;
        if k >= 8 {
            cmd.push(called);
            v.push(b)
        }
    }
    c.metric(&format!("{name}change"), Kind::Wall, &v);
    c.metric(&format!("{name}command"), Kind::Wall, &cmd);
    Ok(())
}
/// The strip of an album of many is scrolled a page at a time: until all pictures of the page are there, and how many are made a second.
fn strip(c: &mut Cx, d: &Desk) -> Result<()> {
    const PAGE: usize = 16;
    let (p, th) = (d.app.project(), d.app.engine.thumbs.clone());
    // what is seen first, and for as long as nothing was developed: what their cameras stored
    let mut v = vec![];
    for page in d.clips().chunks(PAGE).take(c.scaled(40)) {
        let t = Instant::now();
        while page.iter().filter_map(|k| p.media.get(&k.media)).filter(|m| th.camera(m, 216, Prio::Visible).is_none()).count() > 0 {
            ensure!(t.elapsed() < Duration::from_secs(30), "the pictures of the strip never came");
            std::thread::sleep(Duration::from_millis(1));
        }
        v.push(t.elapsed().as_nanos() as f64);
    }
    c.metric("strip_seen", Kind::Wall, &v);
    let seq = p.seq(d.seq.id).context("album")?.clone();
    let clips: Vec<ClipRef> = seq.video.iter().flat_map(|t| t.clips.iter().cloned()).collect();
    // photos that were changed: what their cameras stored, with the changes
    let mut v = vec![];
    for page in clips.chunks(PAGE).take(c.scaled(20)) {
        let t = Instant::now();
        while page.iter().filter(|k| th.photo_soon(hash64(&k.id.to_le_bytes(), 7), &p, &seq, seq.rate.snap_down(k.start + k.dur / 2), (k.id, k.media), 216, Prio::Visible).is_none()).count() > 0 {
            ensure!(t.elapsed() < Duration::from_secs(30), "the changed pictures of the strip never came");
            std::thread::sleep(Duration::from_millis(1));
        }
        v.push(t.elapsed().as_nanos() as f64);
    }
    c.metric("strip_changed", Kind::Wall, &v);
    let (t0, mut v) = (Instant::now(), vec![]);
    for page in clips.chunks(PAGE).take(c.scaled(20)) {
        let t = Instant::now();
        loop {
            // (as the strip asks: one clip in its middle)
            let have = page.iter().filter(|k| th.timeline(hash64(&k.id.to_le_bytes(), 7), &p, &seq, seq.rate.snap_down(k.start + k.dur / 2), Some(k.id), 216, Prio::Visible).is_some()).count();
            if have == page.len() {
                break;
            }
            ensure!(t.elapsed() < Duration::from_secs(30), "{have} of {} pictures of the strip came", page.len());
            std::thread::sleep(Duration::from_millis(1));
        }
        v.push(t.elapsed().as_nanos() as f64);
    }
    c.metric("strip", Kind::Wall, &v);
    c.value("strip_rate", Kind::Rate, (v.len() * PAGE) as f64 / t0.elapsed().as_secs_f64());
    Ok(())
}
fn list(d: &Path) -> Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d)?.flatten().map(|e| e.path()).collect();
    v.sort();
    Ok(v)
}
