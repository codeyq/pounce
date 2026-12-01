//! Kept pictures: what it costs to know a picture, to pack, write, read and show it, and what that does to a timeline that cannot be drawn in time.
use super::media::{clip, fresh_cache};
use super::play::{self, Load};
use crate::fixtures;
use crate::harness::*;
use crate::result::Kind;
use crate::scene::{self, LayerSpec, Nodes};
use crate::sys;
use pn_base::*;
use pn_engine::Engine;
use pn_engine::cache::store::Store;
use pn_engine::cache::{Mode, Scale, pack, store};
use pn_engine::export::ExportSettings;
use pn_engine::playback::ViewSettings;
use pn_gpu::{autorelease, fmt, gpu};
use pn_media::{AudioCodec, VideoCodec};
use pn_model::*;
use pn_render::identity::Key;
use pn_render::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn add(s: &mut Suite) {
    identity(s);
    packing(s);
    files(s);
    playing(s);
    formats(s);
}
fn identity(s: &mut Suite) {
    for (id, about, n, nodes) in [
        ("1", "1 layer, 4 rich nodes", 1usize, 4usize),
        ("4", "4 layers with 4 rich nodes", 4, 4),
        ("4x20", "4 layers with 20 rich nodes", 4, 20),
    ] {
        s.add(Weight::Cpu, format!("cache.identity.{id}"), format!("identity of a picture: {about}"), move |c| {
            let v = vec![LayerSpec { nodes, kind: Nodes::Rich, ..Default::default() }; n];
            let (p, q) = scene::layers(3840, 2160, &v, |_, _, _| {});
            let o = RenderOpts::new(3840, 2160);
            // what an edit or a file that changes costs is the first one; this is every frame
            let plans: Vec<Plan> = (0..64).map(|i| Plan::build(&p, &q, q.rate.from_frame(i), &o)).collect();
            ensure!(plans[0].identity().is_ok() && plans[0].identity() != plans[1].identity(), "identities do not tell frames apart");
            let mut i = 0;
            c.cpu(|| {
                i = (i + 1) % plans.len();
                plans[i].identity().ok()
            });
            Ok(())
        });
        if n == 4 && nodes == 4 {
            s.key()
        }
    }
    s.add(Weight::Cpu, "cache.survey.10k", "plan and identity of every 100th frame of a timeline of 10,000 clips", |c| {
        let p = Arc::new(scene::project(10_000));
        let q = p.active().context("sequence")?.clone();
        let (o, n) = (RenderOpts::new(1920, 1080), q.frame_count());
        let mut f = 0;
        c.cpu(|| {
            f = (f + 100) % n;
            Plan::build(&p, &q, q.rate.from_frame(f), &o).identity().ok()
        });
        Ok(())
    });
}
/// A graded camera picture as it is kept.
fn picture(w: u32, h: u32) -> Result<pn_gpu::Tex> {
    let (spec, path) = clip("zf-uhd60-hevc10")?;
    let p = play::timeline(&spec, &path, 1.0, &Load { nodes: 4, ..Default::default() })?;
    let e = Engine::with(Document::new(p));
    let (p, q) = (e.project(), e.active()?);
    let o = RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(w, h) };
    let plan = Plan::build(&p, &q, q.rate.from_frame(20), &o);
    let set = e.frames.collect(&plan);
    let tex = gpu().main.texture(w, h, fmt::RGBA16F);
    let mut cmd = gpu().main.cmd("picture");
    let info = Renderer::global().render(&mut cmd, &plan, &e.frames.lookup(&set), &tex, &gpu().main)?;
    cmd.commit().wait()?;
    ensure!(info.final_(), "the picture is not complete: {:?}", info.warnings);
    Ok(tex)
}
const SIZES: [(&str, u32, u32); 2] = [("hd", 1920, 1080), ("uhd", 3840, 2160)];
fn packing(s: &mut Suite) {
    for (id, w, h) in SIZES {
        s.add(Weight::Gpu, format!("cache.pack.{id}"), format!("pack a graded camera picture without loss, {w}x{h}"), move |c| {
            let t = picture(w, h)?;
            let p = pack::pack(&gpu().background, &t)?;
            c.value("ratio", Kind::Factor, (w as f64 * h as f64 * 8.0) / p.bytes() as f64);
            c.value("bytes", Kind::Bytes, p.bytes() as f64);
            c.events("", c.scaled(24), |_| autorelease(|| pack::pack(&gpu().background, &t).map(drop)))
        });
        s.add(Weight::Gpu, format!("cache.unpack.{id}"), format!("unpack a kept picture, {w}x{h}"), move |c| {
            let p = pack::pack(&gpu().background, &picture(w, h)?)?;
            c.gpu(|_| {
                let p = p.clone();
                autorelease(|| {
                    GpuSample::run(
                        move || {
                            let q = &gpu().main;
                            let mut cmd = q.cmd("unpack");
                            let t = p.unpack(&mut cmd, q)?;
                            cmd.keep(t);
                            Ok(cmd.commit())
                        },
                        |f| Ok(f.wait()?.gpu_ms),
                    )
                })
            })
        });
        if id == "hd" {
            s.key()
        }
    }
}
fn scratch(n: &str) -> Result<PathBuf> {
    let d = fixtures::dir().join("tmp").join(format!("cache-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d)?;
    Ok(d)
}
fn files(s: &mut Suite) {
    for (id, w, h) in SIZES {
        s.add(Weight::Media, format!("cache.file.{id}"), format!("write and read a kept picture with its checksums, {w}x{h}"), move |c| {
            let d = scratch(id)?;
            let st = Store::new(d.clone(), 1 << 40, 0);
            let p = pack::pack(&gpu().background, &picture(w, h)?)?;
            let key = |n: usize| Key([(n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15), n as u64]);
            let n = c.scaled(40);
            c.events("write", n, |i| st.put(key(i), &p, 0)?.map_err(|f| anyhow!("{f:?}")))?;
            // what the system still holds of what was just written is not what is read later
            for f in std::fs::read_dir(&d)?.flatten().flat_map(|x| std::fs::read_dir(x.path()).into_iter().flatten().flatten()) {
                if let Ok(f) = std::fs::File::open(f.path()) {
                    let _ = f.sync_all();
                    pn_base::sys::evict(&f);
                }
            }
            c.events("read", n, |i| st.get(key(i), &gpu().background).context("gone").map(drop))?;
            let bytes = store::encode(key(0), &p).len() as f64;
            c.value("bytes", Kind::Bytes, bytes);
            let _ = std::fs::remove_dir_all(&d);
            Ok(())
        });
    }
}
/// A timeline whose frames cost about `times` as much as there is time for, at the view size.
fn heavy(times: f64, secs: f64) -> Result<(Arc<Engine>, (u32, u32), f64)> {
    let (spec, path) = clip("zf-uhd60-hevc10")?;
    let view = (1920, 1080);
    let mut p = play::timeline(&spec, &path, secs, &Load { nodes: 4, ..Default::default() })?;
    let sid = p.active_sequence;
    let blurs = |p: &mut Project, n: usize| -> Result<()> {
        let mut next = 900_000;
        let s = p.seq_mut(sid)?;
        for t in &mut s.video {
            for c in &mut Arc::make_mut(t).clips {
                let c = Arc::make_mut(c);
                c.fx = (0..n)
                    .map(|_| {
                        next += 1;
                        let mut e = Effect::new(next, "lens_blur");
                        e.params.set_f(schemas::video_fx("lens_blur").context("lens_blur")?, "radius", 60.0)?;
                        Ok(e)
                    })
                    .collect::<Result<_>>()?;
            }
        }
        p.next_id = next + 1;
        Ok(())
    };
    let measure = |p: &Project| -> Result<f64> {
        let e = Engine::with(Document::new(p.clone()));
        e.playback.set_view(ViewSettings { w: view.0, h: view.1, ..Default::default() });
        let q = e.active()?;
        e.cache.see(q.id, Some(view), false, 0, true);
        let m = e.cache.measure_now(&q, 0..60).context("not measured")?;
        e.shutdown(false);
        Ok(m.gpu_ms as f64 / m.frame_ms as f64)
    };
    let mut n = 2;
    blurs(&mut p, n)?;
    let mut got = measure(&p)?;
    while got < times && n < 400 {
        n = ((n as f64 * (times / got.max(0.01)).clamp(1.1, 4.0)).ceil() as usize).max(n + 1);
        blurs(&mut p, n)?;
        got = measure(&p)?;
    }
    Ok((Engine::with(Document::new(p)), view, got))
}
fn playing(s: &mut Suite) {
    s.add(
        Weight::System,
        "cache.play.3x",
        "a timeline three times over budget at 60 fps, played before and after it was rendered ahead",
        |c| {
            fresh_cache();
            let secs = c.secs(4.0).as_secs_f64().max(2.0);
            let t_phase = Instant::now();
            let (e, view, times) = heavy(3.0, secs + 1.0)?;
            c.value("phase.calibrate", Kind::Info, t_phase.elapsed().as_secs_f64());
            eprintln!("cache.play.3x: calibrated after {:.1} s", t_phase.elapsed().as_secs_f64());
            let d = scratch("play")?;
            e.cache.pretend(|s| (s.mode, s.scale, s.folder) = (Mode::Off, Scale::Auto, d.to_string_lossy().into_owned()));
            e.cache.ram.set_budget(0);
            c.value("budget", Kind::Ratio, times);
            let before = play::play(&e, view, secs)?;
            let q = e.active()?;
            e.cache.see(q.id, Some(view), false, 0, true);
            let n = ((secs + 1.0) * q.rate.fps()) as i64;
            let t = Instant::now();
            let m = e.cache.render(&q, 0..n, &|_, _| {}, &|| true);
            let el = t.elapsed().as_secs_f64();
            c.value("phase.render", Kind::Info, el);
            eprintln!("cache.play.3x: rendered after {:.1} s", t_phase.elapsed().as_secs_f64());
            ensure!(m.made + m.had == n, "{m:?}");
            e.cache.pretend(|s| s.mode = Mode::Manual);
            let hits = e.cache.stats().disk_hits;
            let after = play::play(&e, view, secs)?;
            let hits = e.cache.stats().disk_hits - hits;
            // play() began counting at zero
            let drawn = e.playback.stats().rendered;
            let fps = |r: &play::Shown| r.distinct as f64 / r.due.max(1) as f64 * q.rate.fps();
            c.value("before.fps", Kind::Rate, fps(&before));
            c.value("before.late", Kind::Count, before.missed as f64);
            c.value("after.fps", Kind::Rate, fps(&after));
            c.value("after.late", Kind::Count, after.missed as f64);
            c.value("render.fps", Kind::Rate, m.made as f64 / el);
            // of the pictures playback asked for, those that were kept (pictures read ahead count too)
            c.value("hit_rate", Kind::Ratio, hits as f64 / (hits + drawn).max(1) as f64);
            c.value("after.drawn", Kind::Count, drawn as f64);
            c.value("bytes_per_frame", Kind::Bytes, e.cache.stats().disk.bytes as f64 / n as f64);
            let (compared, bad) = e.cache.verify(&q, 0..n, 8, &|| true)?;
            ensure!(compared > 0 && bad.is_empty(), "{bad:?} of {compared} are not what rendering gives");
            eprintln!("cache.play.3x: verified after {:.1} s", t_phase.elapsed().as_secs_f64());
            // the second pass of a loop, from memory alone
            e.cache.pretend(|s| s.mode = Mode::Off);
            e.cache.ram.set_budget(4 << 30);
            // a second of it in a loop: every pass draws what the passes before had no time for
            let pb = &e.playback;
            pb.set_loop(true);
            pb.play_range(Time::ZERO, q.rate.from_frame(q.rate.nominal()), 1.0);
            let pass = |secs: f64| -> (f64, u64) {
                let (t0, from) = (Instant::now(), pb.stats().rendered);
                let (mut last, mut n, mut k) = (-1, 0u32, 0u32);
                while t0.elapsed().as_secs_f64() < secs {
                    k += 1;
                    sys::sleep_until(t0 + Duration::from_secs_f64(k as f64 / play::DISPLAY_HZ));
                    if let Some(f) = pb.current().filter(|f| f.frame != last) {
                        last = f.frame;
                        n += 1;
                    }
                }
                (n as f64 / t0.elapsed().as_secs_f64(), pb.stats().rendered - from)
            };
            let first = pass(1.0);
            let mut passes = 1.0;
            while pass(1.0).1 > 0 && passes < 30.0 {
                passes += 1.0;
            }
            let r = pass(2.0);
            pb.pause();
            c.value("loop.first_fps", Kind::Rate, first.0);
            c.value("loop.passes", Kind::Count, passes);
            c.value("loop.fps", Kind::Rate, r.0);
            c.value("loop.drawn", Kind::Count, r.1 as f64);
            e.shutdown(false);
            fresh_cache();
            let _ = std::fs::remove_dir_all(&d);
            Ok(())
        },
    );
}
/// What else could hold kept pictures: ProRes, written by the media engine (in turns, one process at a time).
fn formats(s: &mut Suite) {
    for (id, codec) in [("prores422hq", VideoCodec::Prores422Hq), ("prores4444", VideoCodec::Prores4444), ("hevc10", VideoCodec::Hevc10)] {
        s.add(
            Weight::System,
            format!("cache.format.{id}"),
            format!("{codec:?} instead of packed half float: speed and size (it is not lossless, and how far it is from the picture is not measured)"),
            move |c| {
                let (spec, path) = clip("zf-uhd60-hevc10")?;
                let secs = 2.0;
                let p = play::timeline(&spec, &path, secs, &Load { nodes: 4, ..Default::default() })?;
                let e = Engine::with(Document::new(p));
                let d = scratch(id)?;
                let out = d.join("x.mov");
                crate::encoder::wait_turn()?;
                let n = (secs * spec.fps()) as i64;
                perf::reset_all();
                let u0 = sys::usage();
                let t0 = Instant::now();
                let set = ExportSettings { codec, audio: AudioCodec::None, ..Default::default() };
                let job = e.exporter.add(e.active()?.id, &out.to_string_lossy(), set, Some((Time::ZERO, spec.rate.from_frame(n))))?;
                let st = e.exporter.wait(job, Duration::from_secs(120)).context("gone")?;
                let el = t0.elapsed().as_secs_f64();
                ensure!(st.state == JobState::Done, "{:?}: {}", st.state, st.error);
                c.value("encode.fps", Kind::Rate, n as f64 / el);
                // what the render waited for, per frame
                for (name, x) in perf::all().into_iter().filter(|x| x.0.starts_with("export.")) {
                    c.value(&name.replace("export.", "stage."), Kind::Wall, x.mean as f64 * x.count as f64 / n as f64 * 1e6);
                }
                c.value("bytes_per_frame", Kind::Bytes, st.size as f64 / n as f64);
                c.value("cpu_per_frame", Kind::Cpu, (sys::usage() - u0).cpu_ns as f64 / n as f64);
                // decode in order, as playback does
                fresh_cache();
                let src = pn_media::open_video(&out, 0, Default::default())?;
                let t0 = Instant::now();
                src.hint(1, 0, 1, 24, 1);
                for i in 0..n {
                    src.get(i)?;
                }
                c.value("decode.fps", Kind::Rate, n as f64 / t0.elapsed().as_secs_f64());
                e.shutdown(false);
                fresh_cache();
                let _ = std::fs::remove_dir_all(&d);
                Ok(())
            },
        );
        s.encodes();
    }
}
