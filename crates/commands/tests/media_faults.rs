//! Media that fails during renders, playback and analysis (review B: B-2, B-8, B-9, B-19, B-22 to B-24). Renders images only: the hardware
//! encoder is not used.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::damage::{ClipState, Damaged};
use pn_engine::export::*;
use pn_media::Priority;
use pn_model::*;
use serde_json::{Value, json};
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The tests clear the frame cache they share.
static ALONE: Mutex<()> = Mutex::new(());
fn dir() -> PathBuf {
    let d = std::env::var_os("PN_MEDIA_FIXTURES")
        .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures"), Into::into);
    std::fs::create_dir_all(&d).unwrap();
    // as the import writes it: the tests look at the sources that the engine has open
    d.canonicalize().unwrap()
}
/// 300 frames of 25 fps, long GOPs, index at the front; None without ffmpeg.
fn clip(gop: &str) -> Option<PathBuf> {
    static L: Mutex<()> = Mutex::new(());
    let _once = L.lock();
    let p = dir().join(format!("engine_gop{gop}.mp4"));
    if !p.exists() {
        let tmp = dir().join(format!("tmp{}-gop{gop}.mp4", std::process::id()));
        let a = [
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=25,trim=end_frame=300",
            "-threads",
            "4",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-bf",
            "2",
            "-x264-params",
            "scenecut=0",
            "-movflags",
            "faststart",
            "-g",
            gop,
        ];
        match std::process::Command::new("ffmpeg").args(a).arg(&tmp).status() {
            Ok(s) if s.success() => std::fs::rename(&tmp, &p).unwrap(),
            _ => {
                pn_base::skips::missing("ffmpeg");
                return None;
            }
        }
    }
    Some(p)
}
fn out(n: &str) -> PathBuf {
    let d = dir().join("out").join(format!("{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    set_cache_dir(Some(dir().join("cache")));
    d
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
fn app(file: &Path) -> (Arc<App>, SequenceRef) {
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [file.to_string_lossy()]}));
    let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
    call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
    let s = app.engine.doc.snapshot().active().unwrap().clone();
    (app, s)
}
fn png(w: u32) -> ExportSettings {
    ExportSettings {
        kind: Kind::ImageSequence,
        image_format: pn_media::ImageFormat::Png8,
        width: w,
        height: 0,
        audio: pn_media::AudioCodec::None,
        ..Default::default()
    }
}
fn render(app: &App, s: &SequenceRef, to: &Path, from: i64, till: i64) -> JobStatus {
    let r = Some((s.rate.from_frame(from), s.rate.from_frame(till)));
    let id = app.engine.exporter.add(s.id, &to.join("f.png").to_string_lossy(), png(160), r).unwrap();
    app.engine.exporter.wait(id, Duration::from_secs(120)).unwrap()
}
/// Two layers of one file, far apart.
fn two_layers(app: &App, s: &SequenceRef, frames: i64) {
    let clip = s.video[0].clips[0].id;
    let edit = |p: &mut Project| -> Result<()> {
        let (a, b, t) = (p.new_id(), p.new_id(), p.new_id());
        let rate = s.rate;
        let c0 = p.clip_mut(s.id, clip)?.clone();
        let q = p.seq_mut(s.id)?;
        q.audio.clear();
        let mut x = c0.clone();
        (x.id, x.start, x.src_in, x.dur, x.link) = (a, Time::ZERO, rate.from_frame(100), rate.from_frame(frames), 0);
        let mut y = c0.clone();
        (y.id, y.start, y.src_in, y.dur, y.link) = (b, Time::ZERO, rate.from_frame(250 - frames), rate.from_frame(frames), 0);
        y.video.set_f(schemas::clip_video(), "opacity", 50.0)?;
        q.video = vec![
            Arc::new(Track { id: q.video[0].id, clips: vec![Arc::new(x)], ..Default::default() }),
            Arc::new(Track { id: t, clips: vec![Arc::new(y)], ..Default::default() }),
        ];
        Ok(())
    };
    app.engine.doc.edit("two layers", "", edit).unwrap();
}
/// B-2: the file becomes unreadable during a render.
#[test]
fn a_render_of_unreadable_media_fails() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let o = out("gone");
    let f = o.join("clip.mp4");
    std::fs::copy(src, &f).unwrap();
    let (app, s) = app(&f);
    let data = std::fs::read(&f).unwrap();
    let mtime = std::fs::metadata(&f).unwrap().modified().unwrap();
    let _open = app.engine.frames.source(&f.to_string_lossy(), 0).unwrap();
    let h = std::fs::File::options().write(true).open(&f).unwrap();
    h.set_len(data.len() as u64 / 2).unwrap();
    h.set_modified(mtime).unwrap();
    pn_media::cache::clear();
    let st = render(&app, &s, &o, 50, 290);
    assert_eq!(st.state, JobState::Failed);
    assert!(matches!(&st.cause, Cause::Media { media, frame } if media.len() == 1 && (50..290).contains(frame)), "{:?}", st.cause);
    assert!(st.error.contains("cannot be read"), "{}", st.error);
    // every frame that was written is a picture of its own
    let all: Vec<Vec<u8>> = (50..290).filter_map(|n| std::fs::read(frame_path(&o.join("f.png"), n)).ok()).collect();
    assert!(all.len() < 200 && all.windows(2).all(|w| w[0] != w[1]), "{} frames", all.len());
    // opened when it is short already: what it has is the same, the last picture of it is not what belongs after that
    let (app3, o3) = (App::new(Engine::new()), out("short"));
    let mut p = (*app.engine.project()).clone();
    // a file that was imported is not looked at again
    p.name = "again".into();
    app3.engine
        .doc
        .edit("the same project", "", |q| {
            *q = p.clone();
            Ok(())
        })
        .unwrap();
    let s3 = app3.engine.doc.snapshot().active().unwrap().clone();
    let st = render(&app3, &s3, &o3, 50, 290);
    assert!(st.state == JobState::Failed && !st.can_conceal && st.error.contains("cannot be read"), "{:?} {}", st.state, st.error);
    let all: Vec<Vec<u8>> = (50..290).filter_map(|n| std::fs::read(frame_path(&o3.join("f.png"), n)).ok()).collect();
    assert!(all.len() < 200 && all.windows(2).all(|w| w[0] != w[1]), "{} frames", all.len());
    drop(app3);
    std::fs::remove_dir_all(&o3).unwrap();
    // a wish to deliver damage does not cover what cannot be read
    assert!(!st.can_conceal);
    let (app2, s2) = (&app, &s);
    let set = ExportSettings { damaged: Damaged::Conceal, ..png(160) };
    let id = app2
        .engine
        .exporter
        .add(s2.id, &o.join("h.png").to_string_lossy(), set, Some((s.rate.from_frame(200), s.rate.from_frame(210))))
        .unwrap();
    let st = app2.engine.exporter.wait(id, Duration::from_secs(60)).unwrap();
    assert!(st.state == JobState::Failed && st.error.contains("cannot be read"), "{}", st.error);
    // the clip says so on the timeline
    let (p, c) = (app.engine.project(), s.video[0].clips[0].clone());
    assert_eq!(app.engine.clip_health(&p, &c, true).map(|h| h.state), Some(ClipState::Unreadable));
    let rev = app.engine.health_rev();
    // the disk is back: the same render succeeds, with the same engine
    h.write_all_at(&data, 0).unwrap();
    h.set_modified(mtime).unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let o2 = out("back");
    let st = render(&app, &s, &o2, 200, 210);
    assert_eq!((st.state, st.error.as_str()), (JobState::Done, ""));
    // (its clip is longer than its media, which is said when nothing worse is)
    assert_eq!(app.engine.clip_health(&p, &c, true).map(|h| h.state), Some(ClipState::Behind));
    assert!(app.engine.health_rev() > rev);
    std::fs::remove_dir_all(&o).unwrap();
    std::fs::remove_dir_all(&o2).unwrap();
}
/// B-2: damaged data may be looked at, with a mark, but is not delivered.
#[test]
fn damage_is_shown_and_not_rendered() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let o = out("bits");
    let f = o.join("clip.mp4");
    let mut d = std::fs::read(src).unwrap();
    let mdat = d.windows(4).position(|w| w == b"mdat").unwrap();
    let a = mdat + (d.len() - mdat) / 2;
    d[a..a + 6000].iter_mut().enumerate().for_each(|(k, b)| *b = (k * 73 % 251) as u8);
    std::fs::write(&f, &d).unwrap();
    let (app, s) = app(&f);
    let st = render(&app, &s, &o, 0, 300);
    assert_eq!(st.state, JobState::Failed);
    let Cause::Media { frame, .. } = st.cause else { panic!("{:?}", st.cause) };
    assert!(st.error.contains("is damaged"), "{}", st.error);
    // all of it is known then, and that it can be delivered all the same
    assert!(st.can_conceal && !st.damage_partial);
    let places: Vec<(i64, i64)> = st.damage.iter().map(|d| (d.from, d.to)).collect();
    assert!(st.damage[0].from == frame && st.damage.iter().map(|d| d.to - d.from).sum::<i64>() >= 2, "{places:?}");
    assert!(!o.join("f.png.damage.txt").exists());
    // the same through MCP: the setting, the outcome, the list and its file
    let path = o.join("deliver/g.png");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let add =
        json!({"op": "add", "path": path, "settings": {"kind": "image_sequence", "image_format": "png8", "width": 160, "audio": "none"}});
    let id = call(&app, "render", add)["job"].as_str().unwrap().to_string();
    let wait = |id: &str| {
        let t = Instant::now();
        loop {
            let v = call(&app, "job", json!({"op": "wait", "job": id, "timeout": 20}));
            if matches!(v["state"].as_str(), Some("done" | "failed" | "cancelled")) {
                break v;
            }
            assert!(t.elapsed() < Duration::from_secs(120), "{v}");
        }
    };
    let v = wait(&id);
    assert_eq!((v["state"].as_str(), v["can_conceal"].as_bool(), v["outcome"].is_null()), (Some("failed"), Some(true), true), "{v}");
    assert_eq!(v["damage"].as_array().unwrap().len(), places.len());
    call(&app, "render", json!({"op": "set", "job": id, "values": {"damaged": "conceal"}}));
    call(&app, "render", json!({"op": "start", "job": id, "overwrite": true}));
    let v = wait(&id);
    assert_eq!((v["state"].as_str(), v["outcome"].as_str()), (Some("done"), Some("done_with_damage")), "{v}");
    let list = v["damage"].as_array().unwrap();
    assert_eq!(list.iter().map(|d| (d["from"].as_i64().unwrap(), d["to"].as_i64().unwrap())).collect::<Vec<_>>(), places, "{v}");
    assert!(
        list[0]["tc"].as_str().unwrap().len() == 11
            && list[0]["name"] == "clip.mp4"
            && v["warnings"].as_array().unwrap().len() >= list.len(),
        "{v}"
    );
    let text = std::fs::read_to_string(v["damage_report"].as_str().unwrap()).unwrap();
    assert!(text.lines().count() == 6 + list.len() && text.contains(list[0]["tc"].as_str().unwrap()), "{text}");
    assert_eq!((0..300).filter(|n| frame_path(&path, *n).exists()).count(), 300);
    // views and the timeline say so too
    let t = format!("{frame}f");
    let v = call(&app, "frame_get", json!({"op": "frame", "at": t}));
    assert_eq!(
        (v["frames"][0]["damage"][0]["fault"].as_str(), v["frames"][0]["damage"][0]["another_picture_shown"].as_bool()),
        (Some("damaged"), Some(true)),
        "{v}"
    );
    let v = call(&app, "timeline_get", json!({}));
    assert_eq!(v["damaged_media"][0]["state"], "damaged", "{v}");
    let (p, c) = (app.engine.project(), s.video[0].clips[0].clone());
    let h = app.engine.clip_health(&p, &c, true).unwrap();
    assert!(
        h.state == ClipState::Damaged && h.ranges.iter().any(|r| r.0 <= s.rate.from_frame(frame) && s.rate.from_frame(frame) < r.1),
        "{h:?}"
    );
    // the renderer itself knows
    let plan = pn_render::Plan::build(&p, &s, s.rate.from_frame(frame), &pn_render::RenderOpts::new(160, 90));
    let set = app.engine.frames.collect(&plan);
    let (_, info) = pn_render::render_image(&pn_gpu::gpu().background, &plan, &app.engine.frames.lookup(&set)).unwrap();
    assert!(info.complete && info.lacks.iter().any(|l| l.concealed == Some(frame)), "{:?}", info.lacks);
    // the viewer: a picture with a mark at that frame, none at the start
    let pb = &app.engine.playback;
    pb.set_view(pn_engine::playback::ViewSettings { w: 160, h: 90, ..Default::default() });
    for (at, marked) in [(0, false), (frame, true)] {
        pb.seek(s.rate.from_frame(at), false);
        let t = Instant::now();
        let v = loop {
            match pb.current() {
                Some(v) if v.frame == at => break v,
                _ => assert!(t.elapsed() < Duration::from_secs(20), "no picture of frame {at}"),
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(v.complete);
        assert_eq!(v.faults.iter().any(|f| f.shown), marked, "frame {at}: {:?}", v.faults);
    }
    // the sources know the place
    let src = app.engine.frames.source(&f.to_string_lossy(), 0).unwrap();
    assert!(src.damage().iter().any(|d| (d.from..d.to).contains(&frame)));
    std::fs::remove_dir_all(&o).unwrap();
}
/// B-8: more frames of one file than the viewer would queue.
#[test]
fn many_frames_of_one_file() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let (app, s) = app(&src);
    let clip = s.video[0].clips[0].id;
    let edit = |p: &mut Project| -> Result<()> {
        let id = p.new_id();
        let mut e = Effect::new(id, "flicker_removal");
        e.params.set(schemas::video_fx("flicker_removal").unwrap(), "frames", [8.0, 0.0, 0.0, 0.0], None)?;
        p.clip_mut(s.id, clip)?.fx.push(e);
        Ok(())
    };
    app.engine.doc.edit("fx", "", edit).unwrap();
    pn_media::cache::clear();
    let o = out("nine");
    let st = render(&app, &s, &o, 100, 103);
    assert_eq!((st.state, st.error.as_str()), (JobState::Done, ""));
    std::fs::remove_dir_all(&o).unwrap();
}
/// B-8, B-9: two layers in different long GOPs of one file, while the viewer skims the same file and another project is opened.
#[test]
fn far_frames_survive_skimming_and_closing() {
    let _alone = ALONE.lock();
    let Some(src) = clip("300") else { return };
    let (app, s) = app(&src);
    two_layers(&app, &s, 40);
    pn_media::cache::clear();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let noise = {
        let (app, stop, path) = (app.clone(), stop.clone(), src.to_string_lossy().into_owned());
        std::thread::spawn(move || {
            let mut k = 0i64;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                // skimming, through a source of its own
                if let Ok(v) = app.engine.frames.source(&path, 0) {
                    v.request((k * 97) % 300, Priority::Interactive, Box::new(|_| {}));
                }
                k += 1;
                if k % 20 == 0 {
                    app.engine.frames.close_all();
                    pn_media::cache::clear();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    let o = out("far");
    let s = app.engine.doc.snapshot().active().unwrap().clone();
    let st = render(&app, &s, &o, 0, 40);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    noise.join().unwrap();
    assert_eq!((st.state, st.error.as_str()), (JobState::Done, ""));
    std::fs::remove_dir_all(&o).unwrap();
}
/// B-18: cancelling a render ends the wait for frames.
#[test]
fn readers_can_be_stopped() {
    let _alone = ALONE.lock();
    let Some(src) = clip("300") else { return };
    let (app, s) = app(&src);
    pn_media::cache::clear();
    let p = app.engine.project();
    let plan = pn_render::Plan::build(&p, &s, s.rate.from_frame(280), &pn_render::RenderOpts::new(160, 90));
    let r = app.engine.frames.reader(Priority::Background);
    let set = r.collect_until(&plan, Some(&|| true));
    assert!(set.faults.iter().all(|f| f.fault == pn_media::Fault::Cancelled) && set.faults.len() == 1, "{:?}", set.faults);
    let set = r.collect(&plan);
    assert!(set.faults.is_empty(), "{:?}", set.faults);
}
/// B-19: what could not be opened is tried again, also when its date did not change.
#[test]
fn opening_is_tried_again() {
    let Some(src) = clip("25") else { return };
    let o = out("perm");
    let f = o.join("clip.mp4");
    std::fs::copy(src, &f).unwrap();
    let p = f.to_string_lossy().into_owned();
    let fs = pn_engine::frames::FrameServer::default();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
    let e = fs.source(&p, 0).err().expect("no access");
    assert_eq!(pn_media::MediaError::of(&e), Some(pn_media::Fault::Forbidden), "{e:#}");
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
    let t = Instant::now();
    while fs.source(&p, 0).is_err() {
        assert!(t.elapsed() < Duration::from_secs(5), "still refused");
        std::thread::sleep(Duration::from_millis(50));
    }
    // and let go of, so that a card can be ejected
    assert!(fs.release(&o).is_empty());
    std::fs::remove_dir_all(&o).unwrap();
}
/// B-22: two users of one clip have windows of their own.
#[test]
fn readers_do_not_share_windows() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let (app, s) = app(&src);
    let p = app.engine.project();
    let v = app.engine.frames.source(&src.to_string_lossy(), 0).unwrap();
    pn_media::cache::clear();
    let plan = |f: i64| pn_render::Plan::build(&p, &s, s.rate.from_frame(f), &pn_render::RenderOpts::new(160, 90));
    let (a, b) = (app.engine.frames.reader(Priority::Interactive), app.engine.frames.reader(Priority::Background));
    let t = Instant::now();
    while !(0..8).all(|k| v.try_get(20 + k).is_some() && v.try_get(200 + k).is_some()) {
        a.hint(&plan(20), 1, 8, s.rate);
        b.hint(&plan(200), 1, 8, s.rate);
        assert!(t.elapsed() < Duration::from_secs(20), "a window was lost");
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// B-23: camera code values are kept beyond white.
#[test]
fn raw_keeps_what_is_above_white() {
    use pn_render::Levels;
    let of = |raw, full_range, excursions| ExportSettings { raw, full_range, excursions, ..Default::default() }.levels();
    assert_eq!((of(true, false, false), of(false, false, true)), (Levels::VideoExtended, Levels::VideoExtended));
    assert_eq!((of(false, false, false), of(true, true, false)), (Levels::Video, Levels::Full));
}
/// B-24: a frame that is missing keeps its place.
#[test]
fn missing_frames_do_not_move_cuts() {
    let _alone = ALONE.lock();
    let o = out("cuts");
    for n in 0..24i32 {
        let px = (0..128 * 72)
            .map(|i| {
                let (x, y) = (i % 128, i / 72);
                let v = if n < 14 { ((x + n) / 16 % 2) as f32 * 0.3 } else { 0.6 + ((y / 9 + n) % 2) as f32 * 0.4 };
                [v, v * 0.8, if n < 14 { 0.1 } else { 0.9 }, 1.0]
            })
            .collect();
        let img = pn_media::Image { w: 128, h: 72, px, color_space: "srgb".into() };
        pn_media::save_image(&o.join(format!("s{n:03}.png")), &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    let cut = |app: &App| {
        let p = app.engine.project();
        let m = p.media.values().next().unwrap().clone();
        pn_engine::analysis::scene_cuts(&app.engine.frames, &p, &m, 0.5, &|_| {}, &|| false)
            .unwrap()
            .iter()
            .map(|c| c.frame)
            .collect::<Vec<_>>()
    };
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [o.join("s%03d.png").to_string_lossy()]}));
    let whole = cut(&app);
    assert_eq!(whole, [14]);
    for n in [3, 4, 9] {
        std::fs::set_permissions(o.join(format!("s{n:03}.png")), std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    pn_media::cache::clear();
    app.engine.frames.close_all();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(cut(&app), whole);
    std::fs::remove_dir_all(&o).unwrap();
}
/// B-3: sound that cannot be read fails a render; what is damaged is named by it.
#[test]
fn sound_that_fails() {
    let o = out("sound");
    set_cache_dir(Some(o.join("cache")));
    let (good, bad) = (o.join("good.m4a"), o.join("bad.m4a"));
    let a = [
        "-v",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "anoisesrc=d=60:c=pink:r=48000:a=0.5",
        "-threads",
        "4",
        "-c:a",
        "aac",
        "-movflags",
        "faststart",
    ];
    if !std::process::Command::new("ffmpeg").args(a).arg(&good).status().is_ok_and(|s| s.success()) {
        pn_base::skips::missing("ffmpeg");
        return;
    }
    let mut d = std::fs::read(&good).unwrap();
    let mdat = d.windows(4).position(|w| w == b"mdat").unwrap();
    let a = mdat + (d.len() - mdat) / 2;
    d[a..a + 4000].iter_mut().enumerate().for_each(|(k, b)| *b = if k % 3 == 0 { 0xff } else { (k * 91 % 253) as u8 });
    std::fs::write(&bad, &d).unwrap();
    let wav = |f: &Path, name: &str, damaged: Damaged| {
        let (app, s) = app(f);
        let set = ExportSettings { kind: Kind::AudioOnly, audio: pn_media::AudioCodec::Pcm24, damaged, ..Default::default() };
        let id = app.engine.exporter.add(s.id, &o.join(name).to_string_lossy(), set, None).unwrap();
        app.engine.exporter.wait(id, Duration::from_secs(60)).unwrap()
    };
    let st = wav(&good, "good.wav", Damaged::Fail);
    assert_eq!((st.state, st.warnings.len()), (JobState::Done, 0), "{} {:?}", st.error, st.warnings);
    let st = wav(&bad, "bad.wav", Damaged::Fail);
    assert_eq!((st.state, st.can_conceal), (JobState::Failed, true), "{}", st.error);
    assert!(
        matches!(&st.cause, Cause::Media { frame: -1, .. }) && st.error.contains("damaged") && !o.join("bad.wav").exists(),
        "{:?} {}",
        st.cause,
        st.error
    );
    assert!(st.damage.iter().any(|d| d.sound && d.name == "bad.m4a" && d.from > 20 * 25), "{:?}", st.damage);
    let st = wav(&bad, "bad.wav", Damaged::Conceal);
    assert!(st.done_with_damage(), "{:?} {}", st.state, st.error);
    assert!(st.warnings.iter().any(|w| w.contains("bad.m4a") && w.contains("silent")), "{:?}", st.warnings);
    assert!(std::fs::read_to_string(&st.damage_report).unwrap().contains("sound damaged"));
    std::fs::remove_dir_all(&o).unwrap();
}
/// A card is let go of, unless something plays from it or renders it.
#[test]
fn volumes_are_released() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let o = out("card");
    let f = o.join("clip.mp4");
    std::fs::copy(src, &f).unwrap();
    let (app, s) = app(&f);
    // lines of lsof about this process and file
    let handles = || {
        let o = std::process::Command::new("/usr/sbin/lsof")
            .args(["-a", "-p", &std::process::id().to_string(), "--"])
            .arg(&f)
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).lines().skip(1).count()
    };
    let pb = &app.engine.playback;
    pb.set_view(pn_engine::playback::ViewSettings { w: 160, h: 90, ..Default::default() });
    pb.play(1.0);
    let t = Instant::now();
    while handles() == 0 {
        assert!(t.elapsed() < Duration::from_secs(20), "it does not play");
        std::thread::sleep(Duration::from_millis(5));
    }
    let v = call(&app, "media_release", json!({"volume": o}));
    assert!(v["ok"] == false && v["busy"][0]["what"] == "timeline" && v["busy"][0]["why"].as_str().unwrap().contains("plays"), "{v}");
    pb.pause();
    // the viewer draws the frame it stopped at
    let t = Instant::now();
    while handles() > 0 {
        assert!(t.elapsed() < Duration::from_secs(20), "it is never closed");
        std::thread::sleep(Duration::from_millis(50));
    }
    // by volume, by item, by bin
    let media = format!("media:{}", app.engine.project().media.keys().next().unwrap());
    let bin = format!("bin:{}", call(&app, "media_set", json!({"op": "bin_create", "name": "Card"}))["bin"]);
    call(&app, "media_set", json!({"op": "bin_move", "ids": [media], "bin": bin}));
    for (k, what) in [json!({"volume": o}), json!({"ids": [media]}), json!({"bin": bin})].into_iter().enumerate() {
        app.engine.frames.source(&f.to_string_lossy(), 0).unwrap().get(150 + 50 * k as i64).unwrap();
        let v = call(&app, "media_release", what.clone());
        assert!(v["ok"] == true && v["released"].as_array().unwrap().len() == 1, "{what}: {v}");
        assert_eq!(handles(), 0, "{what}");
    }
    // still usable afterwards
    app.engine.frames.source(&f.to_string_lossy(), 0).unwrap().get(200).unwrap();
    // a render holds it
    let id = app.engine.exporter.add(s.id, &o.join("f.png").to_string_lossy(), png(640), None).unwrap();
    let v = call(&app, "media_release", json!({"volume": o}));
    assert!(v["ok"] == true || v["busy"][0]["what"] == format!("job:{id}"), "{v}");
    app.engine.exporter.cancel(id);
    app.engine.exporter.wait(id, Duration::from_secs(30));
    assert!(app.call(&Ctx::none(), "media_release", json!({})).is_err());
    std::fs::remove_dir_all(&o).unwrap();
}
/// Lines of lsof about this process and a file.
fn handles(f: &Path) -> usize {
    let o = std::process::Command::new("/usr/sbin/lsof").args(["-a", "-p", &std::process::id().to_string(), "--"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).lines().skip(1).count()
}
/// A clip that counts as one on the internal disk, with the playhead at rest in it and its file held for that.
fn at_rest(o: &Path, hold: pn_engine::frames::Hold) -> Option<(Arc<App>, PathBuf, Instant)> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let src = clip("25")?;
    // a file of its own each time: the pictures of the one before are still in the cache
    let f = o.join(format!("clip{}.mp4", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::copy(src, &f).unwrap();
    let (app, _) = app(&f);
    app.engine.frames.set_hold(hold);
    let pb = &app.engine.playback;
    pb.set_view(pn_engine::playback::ViewSettings { w: 160, h: 90, ..Default::default() });
    pb.seek(Time::SECOND * 3, false);
    let t = Instant::now();
    while !pb.current().is_some_and(|c| c.complete && c.t == Time::SECOND * 3) {
        assert!(t.elapsed() < Duration::from_secs(20), "no picture");
        std::thread::sleep(Duration::from_millis(5));
    }
    let rests = Instant::now();
    // the old rule closes it two seconds after the last picture
    std::thread::sleep(Duration::from_millis(3600));
    assert!(handles(&f) > 0, "it is held open");
    Some((app, f, rests))
}
fn internal(kept: u64) -> pn_engine::frames::Hold {
    use pn_engine::{files::VolumeKind, frames::Hold};
    Hold { volume: Box::new(|_| VolumeKind::Internal), kept: Duration::from_secs(kept), ..Hold::default() }
}
fn closed_after(f: &Path, rests: Instant, most: u64) -> Duration {
    while handles(f) > 0 {
        assert!(rests.elapsed() < Duration::from_secs(most), "it is never closed");
        std::thread::sleep(Duration::from_millis(50));
    }
    rests.elapsed()
}
/// On the internal disk the files of a resting playhead stay open, but not for ever.
#[test]
fn a_file_on_the_internal_disk_is_held_for_a_time() {
    let _alone = ALONE.lock();
    let o = out("held");
    // five seconds, and two until an idle file is closed
    let Some((app, f, rests)) = at_rest(&o, internal(5)) else { return };
    let took = closed_after(&f, rests, 30);
    assert!(took > Duration::from_millis(4500) && took < Duration::from_secs(12), "{took:?}");
    // what the application does: never longer than half a minute in all
    assert!(pn_engine::frames::Hold::default().kept + Duration::from_secs(2) <= Duration::from_secs(30));
    drop(app);
    // the application goes into the background
    let Some((app, f, _)) = at_rest(&o, internal(60)) else { return };
    let t = Instant::now();
    app.engine.frames.set_away(true);
    let took = closed_after(&f, t, 20);
    assert!(took < Duration::from_secs(8), "{took:?}");
    drop(app);
    // it gets hot, or the battery is saved
    let hot = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let h = hot.clone();
    let hold = pn_engine::frames::Hold { strained: Box::new(move || h.load(std::sync::atomic::Ordering::Relaxed)), ..internal(60) };
    let Some((app, f, _)) = at_rest(&o, hold) else { return };
    let t = Instant::now();
    hot.store(true, std::sync::atomic::Ordering::Relaxed);
    let took = closed_after(&f, t, 20);
    assert!(took < Duration::from_secs(10), "{took:?}");
    drop(app);
    std::fs::remove_dir_all(&o).unwrap();
}
/// Letting go closes at once also what is held, and it stays closed.
#[test]
fn what_is_held_is_released_at_once() {
    let _alone = ALONE.lock();
    let o = out("let_go");
    let Some((app, f, _)) = at_rest(&o, internal(60)) else { return };
    let stays_closed = |what: &str| {
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(3000) {
            assert_eq!(handles(&f), 0, "{what}: {:?} later", t.elapsed());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let t = Instant::now();
    let v = call(&app, "media_release", json!({"volume": o}));
    let took = t.elapsed();
    assert!(v["ok"] == true && took < Duration::from_millis(500), "{took:?}: {v}");
    stays_closed("media_release");
    // a volume that is about to go, right after the playhead was put down
    app.engine.playback.seek(Time::SECOND * 6, false);
    std::thread::sleep(Duration::from_millis(400));
    let t = Instant::now();
    let left = app.engine.frames.release_within(&o, Duration::from_millis(400));
    let took = t.elapsed();
    assert!(left.is_empty() && took < Duration::from_millis(450), "{took:?}: {left:?}");
    stays_closed("unmount");
    // another picture is had all the same
    app.engine.playback.seek(Time::SECOND * 7, false);
    let t = Instant::now();
    while !app.engine.playback.current().is_some_and(|c| c.complete && c.t == Time::SECOND * 7) {
        assert!(t.elapsed() < Duration::from_secs(20), "no picture");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(app);
    std::fs::remove_dir_all(&o).unwrap();
}
/// A disk image of 40 MB with one clip, mounted; gone with it.
struct Card {
    image: PathBuf,
    at: PathBuf,
}
fn tell(cmd: &str, args: &[&str]) -> (bool, String) {
    let o = std::process::Command::new(cmd).args(args).output().unwrap();
    (
        o.status.success(),
        format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).trim().replace('\n', " | "),
    )
}
impl Card {
    fn new(o: &Path) -> Card {
        let name = format!("PNEJECT{}", std::process::id() % 1000);
        let image = o.join("card.dmg");
        let (ok, says) =
            tell("/usr/bin/hdiutil", &["create", "-size", "40m", "-fs", "ExFAT", "-volname", &name, "-o", &image.to_string_lossy()]);
        assert!(ok, "{says}");
        let c = Card { image, at: Path::new("/Volumes").join(name) };
        c.insert();
        c
    }
    fn insert(&self) {
        let (ok, says) = tell("/usr/bin/hdiutil", &["attach", "-noautoopen", "-noverify", &self.image.to_string_lossy()]);
        assert!(ok && self.mounted(), "{says}");
    }
    fn mounted(&self) -> bool {
        sys::mounts().iter().any(|m| Path::new(&m.path) == self.at)
    }
    /// What the Finder does, without telling anybody first.
    fn unmount(&self, force: bool) -> (bool, String) {
        let at = self.at.to_string_lossy().into_owned();
        if force { tell("/usr/sbin/diskutil", &["unmount", "force", &at]) } else { tell("/usr/sbin/diskutil", &["unmount", &at]) }
    }
    /// Unmounted, and the disk of the image with it.
    fn gone(&self) {
        let info = tell("/usr/bin/hdiutil", &["info"]).1;
        let mine = info
            .split("================================================")
            .find(|x| x.contains(&*self.image.to_string_lossy()))
            .map(str::to_string);
        if let Some(dev) = mine.and_then(|x| x.split_whitespace().find(|w| w.starts_with("/dev/disk")).map(str::to_string)) {
            tell("/usr/bin/hdiutil", &["detach", "-force", &dev]);
        }
    }
}
impl Drop for Card {
    fn drop(&mut self) {
        self.gone();
        let _ = std::fs::remove_file(&self.image);
    }
}
/// Run by hand (it mounts a volume): a card is ejected while the playhead is parked on it and while it is played, by Pounce and by others.
#[test]
#[ignore = "mounts a disk image"]
fn a_card_is_ejected() {
    let Some(src) = clip("25") else { return };
    let _alone = ALONE.lock();
    let o = out("card");
    let card = Card::new(&o);
    let f = card.at.join("DCIM_0001.mp4");
    std::fs::copy(src, &f).unwrap();
    assert_eq!(pn_engine::files::volume_of(&f), pn_engine::files::VolumeKind::External);
    let (app, _) = app(&f);
    app.engine.know_volumes();
    app.engine.sound.set_silent();
    let pb = &app.engine.playback;
    pb.set_view(pn_engine::playback::ViewSettings { w: 160, h: 90, ..Default::default() });
    let shows = |at: i64, what: &str| {
        pb.seek(Time::SECOND * at, false);
        let t = Instant::now();
        while !pb.current().is_some_and(|c| c.complete && c.t == Time::SECOND * at) {
            assert!(
                t.elapsed() < Duration::from_secs(30),
                "{what}: no picture: {:?}",
                pb.current().map(|c| (c.t, c.complete, c.faults.clone()))
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let plays = |what: &str| {
        let from = pb.position();
        let t = Instant::now();
        while pb.position() <= from + Time::SECOND / 2 {
            assert!(pb.is_playing() && t.elapsed() < Duration::from_secs(20), "{what}: it does not play on");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let release = |eject: bool| call(&app, "media_release", json!({"volume": card.at, "eject": eject}));
    // parked, some seconds later: nobody has to ask Pounce
    shows(3, "parked");
    let t = Instant::now();
    while handles(&f) > 0 && t.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("parked: {} handles {:.1} s after the picture", handles(&f), t.elapsed().as_secs_f64());
    let (ok, says) = card.unmount(false);
    println!("parked, ejected by somebody else: {ok} {says}");
    assert!(ok && !card.mounted());
    card.gone();
    card.insert();
    // parked, at once, by Pounce
    pn_media::cache::clear();
    shows(5, "back again");
    let t = Instant::now();
    let v = release(true);
    println!("parked, ejected by Pounce at once ({:.2} s): {v}", t.elapsed().as_secs_f64());
    assert!(v["ok"] == true && v["ejected"].is_string() && !card.mounted(), "{v}");
    card.gone();
    card.insert();
    // played, by Pounce
    pn_media::cache::clear();
    shows(0, "back again");
    pb.set_loop(true);
    pb.play(1.0);
    plays("before");
    let v = release(true);
    println!("played, ejected by Pounce: {v}");
    assert!(v["ok"] == false && v["busy"][0]["what"] == "timeline" && card.mounted(), "{v}");
    plays("after the refusal");
    // played, by somebody else
    let (ok, says) = card.unmount(false);
    println!("played, ejected by somebody else: {ok} {says}");
    assert!(!ok && card.mounted());
    plays("after that");
    // what the application asks at the notice of the system: it does not let go
    let v = pn_commands::tools::release::in_use(&app, std::slice::from_ref(&card.at));
    assert!(v.len() == 1 && v[0]["what"] == "timeline", "{v:?}");
    // played, pulled out
    pn_media::cache::clear();
    let (ok, says) = card.unmount(true);
    println!("played, pulled out: {ok} {says}; mounted {}", card.mounted());
    let t = Instant::now();
    while pb.current().is_none_or(|c| c.complete || c.faults.is_empty()) {
        assert!(t.elapsed() < Duration::from_secs(20), "a picture of a card that is gone is called complete");
        std::thread::sleep(Duration::from_millis(50));
    }
    println!(
        "then: incomplete after {:.1} s, playing {}, {:?}",
        t.elapsed().as_secs_f64(),
        pb.is_playing(),
        pb.current().map(|c| c.faults.clone())
    );
    plays("pulled out");
    pb.pause();
    pb.set_loop(false);
    card.gone();
    card.insert();
    shows(7, "put in again");
    println!("put in again: the picture is back");
    drop(app);
    drop(card);
    std::fs::remove_dir_all(&o).unwrap();
}
/// Sound of a file that is shorter than it was is not silence.
#[test]
fn sound_of_a_file_that_was_cut_short() {
    let _alone = ALONE.lock();
    let o = out("cut");
    let f = o.join("tone.wav");
    let x: Vec<f32> = (0..48000 * 8).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    pn_audio::offline::write_wav(&f, 48000, 1, 24, &x).unwrap();
    let (app, s) = app(&f);
    let data = std::fs::read(&f).unwrap();
    std::fs::write(&f, &data[..data.len() / 2]).unwrap();
    let render = |name: &str, till: f64| {
        let set =
            ExportSettings { kind: Kind::AudioOnly, audio: pn_media::AudioCodec::Pcm24, damaged: Damaged::Conceal, ..Default::default() };
        let r = Some((Time::ZERO, s.rate.snap_down(Time::from_secs(till))));
        let id = app.engine.exporter.add(s.id, &o.join(name).to_string_lossy(), set, r).unwrap();
        app.engine.exporter.wait(id, Duration::from_secs(60)).unwrap()
    };
    let st = render("a.wav", 3.0);
    assert_eq!((st.state, st.error.as_str()), (JobState::Done, ""), "what is there can be used");
    let st = render("b.wav", 8.0);
    assert!(st.state == JobState::Failed && !st.can_conceal && st.error.contains("shorter"), "{:?} {}", st.state, st.error);
    std::fs::remove_dir_all(&o).unwrap();
}
/// The system's decoders fail for this file, from now until it is dropped or the time is over.
#[cfg(debug_assertions)]
fn no_decoders(f: &Path, status: i32, ms: u64) -> pn_media::inject::Injected {
    let (f, t) = (f.canonicalize().unwrap(), Instant::now());
    pn_media::inject::rule(move |p, _| {
        (p.canonicalize().is_ok_and(|p| p == f) && t.elapsed() < Duration::from_millis(ms)).then_some(status)
    })
}
#[cfg(debug_assertions)]
struct Patience;
#[cfg(debug_assertions)]
impl Patience {
    fn new(ms: u64) -> Patience {
        pn_media::inject::set_patience(Some(Duration::from_millis(ms)));
        Patience
    }
}
#[cfg(debug_assertions)]
impl Drop for Patience {
    fn drop(&mut self) {
        pn_media::inject::set_patience(None)
    }
}
/// M-4: the decoders of the system fail for a moment: a render waits and goes on, the file has nothing. When they stay away it fails by the name
/// of the file and the cause; there is no talk of damage, and nothing to deliver all the same.
#[test]
#[cfg(debug_assertions)]
fn a_render_waits_for_decoders() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let o = out("away");
    let f = o.join("clip.mp4");
    std::fs::copy(src, &f).unwrap();
    for status in [-8969, -12909, -12913] {
        pn_media::cache::clear();
        let (app, s) = app(&f);
        let _p = Patience::new(400);
        let r = no_decoders(&f, status, 1300);
        let to = out("away-ok");
        let range = Some((s.rate.from_frame(20), s.rate.from_frame(60)));
        let id = app.engine.exporter.add(s.id, &to.join("f.png").to_string_lossy(), png(160), range).unwrap();
        let (t, mut waits) = (Instant::now(), false);
        let st = loop {
            let st = app.engine.exporter.list().into_iter().find(|j| j.id == id).unwrap();
            waits |= st.waiting.contains("clip.mp4");
            if matches!(st.state, JobState::Done | JobState::Failed | JobState::Cancelled) {
                break st;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{:?}", st.state);
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!((st.state, st.error.as_str(), st.waiting.as_str()), (JobState::Done, "", ""), "{status}");
        assert!(waits && t.elapsed() > Duration::from_millis(1200), "{status}: it did not wait");
        let pics: Vec<Vec<u8>> = (20..60).map(|n| std::fs::read(frame_path(&to.join("f.png"), n)).unwrap()).collect();
        assert!(pics.windows(2).all(|w| w[0] != w[1]), "{status}: a picture stands in");
        let (p, c) = (app.engine.project(), s.video[0].clips[0].clone());
        assert!(st.damage.is_empty() && app.engine.clip_health(&p, &c, true).is_none(), "{status}: something was kept about the file");
        drop(r);
        // it stays away, with and without the wish to deliver damage
        for damaged in [Damaged::Fail, Damaged::Conceal] {
            pn_media::cache::clear();
            let r = no_decoders(&f, status, 1_000_000);
            let set = ExportSettings { damaged, ..png(160) };
            let range = Some((s.rate.from_frame(100), s.rate.from_frame(110)));
            let id = app.engine.exporter.add(s.id, &to.join("g.png").to_string_lossy(), set, range).unwrap();
            let st = app.engine.exporter.wait(id, Duration::from_secs(60)).unwrap();
            assert_eq!(st.state, JobState::Failed, "{status}");
            let e = &st.error;
            assert!(
                e.contains("clip.mp4") && e.contains("not available") && e.contains(&status.to_string()) && e.contains("waited"),
                "{e}"
            );
            assert!(!e.contains("damage") && !st.can_conceal && st.damage.is_empty() && st.damage_report.is_empty(), "{e}");
            assert!(matches!(&st.cause, Cause::Media { .. }), "{:?}", st.cause);
            drop(r);
        }
        // it can be cancelled while it waits
        pn_media::cache::clear();
        let r = no_decoders(&f, status, 1_000_000);
        let id = app.engine.exporter.add(s.id, &to.join("h.png").to_string_lossy(), png(160), None).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        let t = Instant::now();
        app.engine.exporter.cancel(id);
        let st = app.engine.exporter.wait(id, Duration::from_secs(30)).unwrap();
        assert!(st.state == JobState::Cancelled && t.elapsed() < Duration::from_secs(1), "{:?} after {:?}", st.state, t.elapsed());
        drop(r);
        // and works again
        let st = render(&app, &s, &to, 100, 104);
        assert_eq!((st.state, st.error.as_str()), (JobState::Done, ""));
        std::fs::remove_dir_all(&to).unwrap();
    }
    std::fs::remove_dir_all(&o).unwrap();
}
/// M-4: the viewer keeps its last picture, with "late" as the fault, and has the right one when there are decoders again.
#[test]
#[cfg(debug_assertions)]
fn the_viewer_keeps_its_picture_when_decoders_fail() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let o = out("late");
    let f = o.join("clip.mp4");
    std::fs::copy(src, &f).unwrap();
    pn_media::cache::clear();
    let (app, s) = app(&f);
    let pb = &app.engine.playback;
    pb.set_view(pn_engine::playback::ViewSettings { w: 160, h: 90, ..Default::default() });
    let shown = |at: i64, ok: &dyn Fn(&pn_engine::playback::ViewerFrame) -> bool| {
        let t = Instant::now();
        loop {
            match pb.current() {
                Some(v) if v.frame == at && ok(&v) => break v,
                v => assert!(t.elapsed() < Duration::from_secs(30), "frame {at}: {:?}", v.map(|v| (v.frame, v.complete, v.faults.clone()))),
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    pb.seek(s.rate.from_frame(10), false);
    let first = shown(10, &|v| v.complete);
    let _p = Patience::new(300);
    for status in [-8969, -12913] {
        let r = no_decoders(&f, status, 1_000_000);
        let at = if status == -8969 { 150 } else { 250 };
        pb.seek(s.rate.from_frame(at), false);
        let v = shown(at, &|v| !v.faults.is_empty());
        assert!(v.faults.iter().all(|f| f.late() && !f.shown && f.fault == pn_media::Fault::Unavailable), "{:?}", v.faults);
        assert!(!v.complete && (status != -8969 || v.tex.ptr_eq(&first.tex)), "the last picture stays");
        let got = call(&app, "frame_get", json!({"op": "frame", "at": format!("{at}f")}));
        assert_eq!(got["frames"][0]["no_picture"][0]["fault"], "unavailable", "{got}");
        drop(r);
        // the next look at it, without anybody asking
        let v = shown(at, &|v| v.faults.is_empty());
        assert!(v.complete);
        let (p, c) = (app.engine.project(), s.video[0].clips[0].clone());
        assert!(app.engine.clip_health(&p, &c, true).is_none());
        assert!(app.engine.frames.source(&f.canonicalize().unwrap().to_string_lossy(), 0).unwrap().damage().is_empty());
    }
    std::fs::remove_dir_all(&o).unwrap();
}
/// M-4: an analysis does not keep what it could not see.
#[test]
#[cfg(debug_assertions)]
fn an_analysis_without_decoders_fails() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let o = out("seen");
    let f = o.join("clip.mp4");
    std::fs::copy(src, &f).unwrap();
    pn_media::cache::clear();
    let (app, _) = app(&f);
    let m = app.engine.project().media.values().next().unwrap().clone();
    let cuts = || pn_engine::analysis::scene_cuts(&app.engine.frames, &app.engine.project(), &m, 0.5, &|_| {}, &|| false);
    let _p = Patience::new(300);
    let r = no_decoders(&f, -8969, 1_000_000);
    let e = cuts().err().map(|e| format!("{e:#}")).unwrap_or_default();
    assert!(e.contains("clip.mp4") && e.contains("not available"), "{e}");
    drop(r);
    cuts().unwrap();
    std::fs::remove_dir_all(&o).unwrap();
}
/// What a person sees of real damage, and how long it takes: the last picture, then another picture with the mark; a render says where.
#[test]
fn what_is_seen_of_damage() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let o = out("seen-damage");
    let f = o.join("clip.mp4");
    let mut d = std::fs::read(src).unwrap();
    let mdat = d.windows(4).position(|w| w == b"mdat").unwrap();
    let a = mdat + (d.len() - mdat) / 2;
    d[a..a + 6000].iter_mut().enumerate().for_each(|(k, b)| *b = (k * 73 % 251) as u8);
    std::fs::write(&f, &d).unwrap();
    pn_media::cache::clear();
    let (app, s) = app(&f);
    let pb = &app.engine.playback;
    pb.set_view(pn_engine::playback::ViewSettings { w: 160, h: 90, ..Default::default() });
    pb.seek(s.rate.from_frame(20), false);
    let t = Instant::now();
    while pb.current().is_none_or(|v| v.frame != 20 || !v.complete) {
        assert!(t.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
    }
    // every state that is shown, with its time
    for at in [152i64, 153, 158, 260] {
        pb.seek(s.rate.from_frame(at), false);
        let t = Instant::now();
        let mut states: Vec<(u128, i64, bool, Vec<String>)> = vec![];
        loop {
            if let Some(v) = pb.current() {
                let now = (v.frame, v.complete, v.faults.iter().map(|f| format!("{:?} shown={}", f.fault, f.shown)).collect::<Vec<_>>());
                if states.last().is_none_or(|l| (l.1, l.2, &l.3) != (now.0, now.1, &now.2)) {
                    states.push((t.elapsed().as_millis(), now.0, now.1, now.2));
                }
                if v.frame == at {
                    break;
                }
            }
            assert!(t.elapsed() < Duration::from_secs(20), "{states:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
        println!("SEEN frame {at}: {states:?}");
        assert!(states.iter().all(|x| x.3.iter().all(|f| f.starts_with("Damaged shown=true"))), "nothing but damage is said: {states:?}");
        assert_eq!(at == 260, states.last().unwrap().3.is_empty());
    }
    pn_media::cache::clear();
    let (t, mut waits) = (Instant::now(), false);
    let id = app.engine.exporter.add(s.id, &o.join("r.png").to_string_lossy(), png(160), None).unwrap();
    let st = loop {
        let st = app.engine.exporter.list().into_iter().find(|j| j.id == id).unwrap();
        waits |= !st.waiting.is_empty();
        if matches!(st.state, JobState::Done | JobState::Failed) {
            break st;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    println!(
        "SEEN render: {:?} after {} ms, waited for decoders: {waits}, can_conceal {}, {} places, {}",
        st.state,
        t.elapsed().as_millis(),
        st.can_conceal,
        st.damage.len(),
        st.error.replace(&*o.to_string_lossy(), "..")
    );
    assert!(st.state == JobState::Failed && st.error.contains("is damaged") && st.can_conceal && !waits);
    let set = ExportSettings { damaged: Damaged::Conceal, ..png(160) };
    let t = Instant::now();
    let id = app.engine.exporter.add(s.id, &o.join("c.png").to_string_lossy(), set, None).unwrap();
    let st = app.engine.exporter.wait(id, Duration::from_secs(120)).unwrap();
    println!(
        "SEEN render anyway: {:?} after {} ms, places {:?}",
        st.state,
        t.elapsed().as_millis(),
        st.damage.iter().map(|d| (d.from, d.to)).collect::<Vec<_>>()
    );
    assert!(st.done_with_damage());
    std::fs::remove_dir_all(&o).unwrap();
}

// ------------------------------------------------------------------ no picture, and why
/// The tools that read pictures, and those that do not (a new one has to be put on one of the lists).
const READ: &[&str] = &[
    "frame_get",
    "cover",
    "frame_save",
    "frame_sheet",
    "scope_read",
    "conform",
    "frame_compare",
    "grade",
    "still",
    "media_analyze",
    "motion_track",
    "stabilize",
    "lens",
    "mask",
    "render",
    "still_export",
    "render_in_place",
    "light_report",
    "qc",
    "privacy",
    "media_search",
    "assemble",
    "report",
    "immersive",
    "photo",
    // (upload: a picture of the movie for the cover)
    "deliver",
];
const DO_NOT: &[&str] = &[
    "device",
    "hook",
    "script",
    "remote",
    "capture",
    "audio_measure",
    "audio_process",
    "color_manage",
    "lut",
    "grade_node",
    "sizing",
    "grade_version",
    "grade_group",
    "media_proxy",
    "media_transcode",
    "timeline",
    "timeline_get",
    "place",
    "edit",
    "trim",
    "track",
    "marker",
    "speed",
    "compound",
    "select",
    "library",
    "media_import",
    "media_get",
    "media_set",
    "media_relink",
    "media_browse",
    "media_ingest",
    "media_release",
    "interchange",
    "prefs",
    "param_get",
    "param_set",
    "keyframe",
    "fx",
    "transition",
    "title",
    "subtitle",
    "app_info",
    "schema_get",
    "command_run",
    "batch",
    "ui_control",
    "ui_snapshot",
    "perf_stats",
    "project",
    "project_get",
    "project_settings",
    "diff",
    "history",
    "job",
    "versions",
    "gap",
    "nudge",
    "duration",
    "replace",
    "match_frame",
    "timeline_build",
    "timeline_compare",
    "flag",
    "crop",
    "fade",
    "pan_zoom",
    "playback",
    "media_table",
    "transcribe",
    "transcript",
    "audio_bus",
    "audio_monitor",
    "audio_automation",
    "audio_record",
    "audio_units",
    "openfx",
    "sound_library",
    "render_preset",
    "media_text",
    "cache",
    "tasks",
    "project_package",
    "snapshot",
    "timeline_backup",
    "project_check",
    "variables",
    "project_manager",
    "bin_file",
    "assistants",
    "chat",
    "project_template",
    "media_location",
    "media_usage",
    "media_subclip",
    "keywords",
    "shared_bin",
    "media_manage",
    "timeline_index",
    "review",
    "macro",
    "vfx",
    "bin_file",
    "diagnostics",
    "help",
    "recipe",
    "variant",
    "collab",
    "media_sync",
    "multicam",
    "take",
    "comp",
    "link",
    "generator",
    // (networks: files of their packages)
    "model",
];
/// No number anywhere in an answer about a picture that is not there.
fn stats(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.contains_key("stats") || o.contains_key("delta_e2000_mean") || o.values().any(stats),
        Value::Array(a) => a.iter().any(stats),
        _ => false,
    }
}
/// What becomes of a file after it was imported, and the word for it.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Gone {
    Forbidden,
    Deleted,
    Unmounted,
}
impl Gone {
    const ALL: [Gone; 3] = [Gone::Forbidden, Gone::Deleted, Gone::Unmounted];
    fn word(self) -> &'static str {
        match self {
            Gone::Forbidden => "forbidden",
            Gone::Deleted => "missing",
            Gone::Unmounted => "not_mounted",
        }
    }
    /// The file of the first item of the project.
    fn happens(self, app: &App, f: &Path, media: Id) {
        match self {
            Gone::Forbidden => std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o000)).unwrap(),
            Gone::Deleted => std::fs::remove_file(f).unwrap(),
            Gone::Unmounted => {
                let path = format!("/Volumes/PounceGone{}/clip.mp4", std::process::id());
                app.engine
                    .doc
                    .edit("another volume", "", |p| {
                        p.media_mut(media)?.path = path.clone();
                        Ok(())
                    })
                    .unwrap()
            }
        }
        app.engine.frames.close_all();
        pn_media::cache::clear();
    }
}
/// A timeline with a clip of a file that goes (at 0 s) and one of a file that stays (at 20 s).
fn half_gone(o: &Path, src: &Path, how: Gone) -> (Arc<App>, SequenceRef, PathBuf, [Id; 2], [Id; 2]) {
    let (f, g) = (o.join("gone.mp4"), o.join("stays.mp4"));
    std::fs::copy(src, &f).unwrap();
    std::fs::copy(src, &g).unwrap();
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [f.to_string_lossy(), g.to_string_lossy()]}));
    let p = app.engine.doc.snapshot();
    let find = |n: &str| p.media.values().find(|m| m.name.starts_with(n)).unwrap().id;
    let media = [find("gone"), find("stays")];
    call(
        &app,
        "timeline",
        json!({"op": "from_media", "name": "T", "media": [format!("media:{}", media[0]), format!("media:{}", media[1])]}),
    );
    let s = app.engine.doc.snapshot().active().unwrap().clone();
    let clips = media.map(|m| s.video[0].clips.iter().find(|c| c.media == m).unwrap().id);
    how.happens(&app, &f, media[0]);
    (app, s, f, media, clips)
}
#[test]
fn every_tool_is_on_a_list() {
    let all: Vec<&str> = pn_commands::tools::all().iter().map(|t| t.name).collect();
    let no: Vec<&&str> = all.iter().filter(|n| !READ.contains(n) && !DO_NOT.contains(n)).collect();
    assert!(no.is_empty(), "does it read pictures? {no:?}");
}
/// Whatever reads numbers from a picture says that there is none, which media it is about and why; from the first time it is asked.
#[test]
fn numbers_of_no_picture() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    for how in Gone::ALL {
        let o = out(&format!("nothing-{how:?}"));
        let (app, s, f, media, clips) = half_gone(&o, &src, how);
        let word = how.word();
        let (gone, stays) = (format!("clip:{}", clips[0]), format!("clip:{}", clips[1]));
        let (mg, ms) = (format!("media:{}", media[0]), format!("media:{}", media[1]));
        let at = |c: usize| {
            let c = s.clip(clips[c]).unwrap();
            (c.start + c.dur / 2).secs()
        };
        let refused = |tool: &str, a: Value| {
            let e = match app.call(&Ctx::none(), tool, a.clone()) {
                Ok(v) => panic!("{how:?} {tool} {a}: {}", v.json),
                Err(e) => format!("{e:#}"),
            };
            assert!(
                e.contains(word) || e.contains("permission") && word == "forbidden" || e.contains("not mounted") && word == "not_mounted",
                "{how:?} {tool} {a}: {e}"
            );
            assert!(!e.contains("damage"), "{how:?} {tool} {a}: {e}");
            e
        };
        // the first answer has the right word, and each after that
        for _ in 0..3 {
            let e = refused("scope_read", json!({"clips": [gone]}));
            assert!(e.contains("no picture") && e.contains(&gone), "{e}");
            let v = call(&app, "frame_get", json!({"op": "frame", "clip": gone, "stats": true}));
            let n = &v["frames"][0]["no_picture"][0];
            assert_eq!(
                (n["fault"].as_str(), n["media"].as_str(), n["clip"].as_str()),
                (Some(word), Some(mg.as_str()), Some(gone.as_str())),
                "{v}"
            );
            assert!(!stats(&v) && v["warnings"][0].as_str().is_some_and(|w| w.contains("no picture")), "{v}");
        }
        refused("scope_read", json!({"clips": [gone], "format": "compact", "histogram": true}));
        refused("scope_read", json!({"at": at(0), "bypass_grades": true}));
        // one has a picture, one has none
        let v = call(&app, "scope_read", json!({"clips": [gone, stays]}));
        assert!(!stats(&v["frames"][0]) && stats(&v["frames"][1]), "{v}");
        assert_eq!((v["frames"][0]["no_picture"][0]["fault"].as_str(), v["frames"][1]["no_picture"].is_null()), (Some(word), true), "{v}");
        let v = call(&app, "scope_read", json!({"clips": [gone, stays], "format": "compact"}));
        assert!(v["frames"][0].as_str().unwrap().contains(word) && v["frames"][1].as_str().unwrap().contains("luma"), "{v}");
        let v = call(&app, "frame_get", json!({"op": "grid", "clips": [gone, stays], "stats": true}));
        assert!(v["frames"][0]["no_picture"][0]["fault"] == word && !stats(&v["frames"][0]) && stats(&v["frames"][1]), "{v}");
        let v = call(&app, "frame_get", json!({"op": "before_after", "clip": gone, "stats": true}));
        assert!(v["frames"][0]["no_picture"][0]["fault"] == word && !stats(&v), "{v}");
        let v = call(&app, "frame_get", json!({"op": "contact_sheet", "count": 4, "stats": true}));
        assert!(v["frames"][0]["no_picture"][0]["fault"] == word && !stats(&v["frames"][0]) && stats(&v["frames"][3]), "{v}");
        let v = call(&app, "frame_get", json!({"op": "media", "ids": [mg, ms]}));
        assert!(v["tiles"][0]["no_picture"][0]["fault"] == word && v["tiles"][1]["no_picture"].is_null(), "{v}");
        let v = call(&app, "frame_sheet", json!({"op": "compare", "clip": stays, "with": "clips", "clips": [gone], "stats": true}));
        assert!(stats(&v["frames"][0]) && v["frames"][1]["no_picture"][0]["fault"] == word && !stats(&v["frames"][1]), "{v}");
        let v = call(&app, "frame_sheet", json!({"op": "compare", "clip": gone, "with": "versions", "stats": true}));
        assert!(v["frames"][0]["no_picture"][0]["fault"] == word && !stats(&v["frames"][0]), "{v}");
        let v = call(&app, "frame_sheet", json!({"op": "lightbox", "filter": "all", "stats": true}));
        assert!(v["frames"][0]["no_picture"][0]["fault"] == word && !stats(&v["frames"][0]) && stats(&v["frames"][v["frames"].as_array().unwrap().len() - 1]), "{v}");
        // nothing is written
        refused("frame_save", json!({"op": "frame", "clip": gone, "path": o.join("f.png")}));
        assert!(!o.join("f.png").exists());
        // a cover is of what can be seen
        refused("cover", json!({"op": "make", "at": at(0)}));
        let v = call(&app, "cover", json!({"op": "find"}));
        let from = s.clip(clips[1]).unwrap().start.secs();
        assert!(v["moments"].as_array().is_some_and(|m| !m.is_empty() && m.iter().all(|m| m["seconds"].as_f64().unwrap() >= from)), "{v}");
        for (a, b) in [(&gone, &stays), (&stays, &gone)] {
            refused("frame_compare", json!({"a": a, "b": b}));
        }
        // grades that come from looking
        refused("grade", json!({"op": "auto", "clips": [gone]}));
        refused("grade", json!({"op": "match", "clips": [stays], "reference": gone}));
        refused("grade", json!({"op": "match", "clips": [gone], "reference": stays}));
        // a still is the grade as well, which there is
        let v = call(&app, "still", json!({"op": "grab", "clip": gone}));
        assert!(v["no_picture"][0]["fault"] == word && v["id"].as_u64().is_some(), "{v}");
        // analyses
        for op in ["scene_cuts", "shots", "quality", "best_frames", "shot_type", "faces", "ocr", "slate", "objects", "reframe"] {
            refused("media_analyze", json!({"op": op, "ids": [mg]}));
        }
        refused("media_analyze", json!({"op": "split_at_cuts", "clips": [gone]}));
        refused("stabilize", json!({"op": "analyze", "clips": [gone]}));
        refused("lens", json!({"op": "analyze", "clips": [gone]}));
        refused("mask", json!({"op": "object", "clip": gone}));
        refused("motion_track", json!({"op": "point", "clip": gone, "points": [[0.5, 0.5]]}));
        // what came later reads
        refused("media_analyze", json!({"op": "palette", "at": at(0)}));
        refused("privacy", json!({"op": "check", "clips": [gone]}));
        refused("media_search", json!({"like": format!("timeline@{}", at(0))}));
        refused("light_report", json!({"from": "0f", "to": "10f"}));
        refused("render_in_place", json!({"op": "start", "clips": [gone], "to": o}));
        let shelf = o.join("stills");
        refused("still_export", json!({"op": "clips", "folder": shelf, "clips": [gone]}));
        let v = call(&app, "still_export", json!({"op": "clips", "folder": shelf, "clips": [gone, stays]}));
        assert!(v["count"] == 1 && v["not_written"][0]["no_picture"][0]["fault"] == word && std::fs::read_dir(&shelf).unwrap().count() == 1, "{v}");
        let v = call(&app, "qc", json!({"op": "visual", "images": false}));
        let x = v["findings"].as_array().unwrap().iter().find(|x| x["what"] == "no_picture").unwrap_or_else(|| panic!("{v}"));
        assert!(v["pass"] == false && x["clips"][0] == gone.as_str() && x.to_string().contains(word), "{v}");
        assert!(v["findings"].as_array().unwrap().iter().all(|x| x["what"] == "no_picture" || !x["clips"].to_string().contains(&gone)), "no numbers of it: {v}");
        // flashes are not judged where there is nothing to see, and a cut is not compared there
        let says = |v: &Value| {
            let t = v["no_picture"][0]["text"].as_str().unwrap_or_default().to_string();
            assert!(t.contains(word) || t.contains("permission") || t.contains("not mounted"), "{v}");
        };
        let v = call(&app, "qc", json!({"op": "flash", "to": "10f"}));
        assert!(v["pass"] == false && v["no_picture"][0]["frames"] == 10 && v["passages"].as_array().unwrap().is_empty(), "{v}");
        says(&v);
        let v = call(&app, "conform", json!({"op": "compare", "path": o.join("stays.mp4"), "to": "10f"}));
        assert!(v["same"] == false && v["no_picture"][0]["frames"] == 10 && v["rows"].as_array().unwrap().is_empty(), "{v}");
        says(&v);
        let v = call(&app, "frame_get", json!({"op": "clip", "clip": gone}));
        assert_eq!(v["not_whole"][0]["no_picture"][0]["fault"].as_str(), Some(word), "{v}");
        // before a render, without and with looking at pictures
        for deep in [false, true] {
            let v = call(&app, "render", json!({"op": "check", "deep": deep}));
            let kind = if how == Gone::Forbidden { "forbidden" } else { "offline" };
            let hit = v["findings"].as_array().unwrap().iter().find(|x| x["kind"] == kind && x["level"] == "error");
            let x = hit.unwrap_or_else(|| panic!("{how:?} deep {deep}: {v}"));
            assert!(v["ok"] == false && x["message"].as_str().unwrap().contains("gone.mp4") && x["count"] == 1, "{v}");
        }
        let v = call(&app, "render", json!({"op": "validate", "path": o.join("r.mov")}));
        assert_eq!((v["ok"].as_bool(), v["offline_media"][0]["fault"].as_str()), (Some(false), Some(word)), "{v}");
        // a render says the same word
        let st = render(&app, &s, &o, 10, 12);
        let says = match how {
            Gone::Forbidden => "must not be read",
            Gone::Deleted => "is missing",
            Gone::Unmounted => "not mounted",
        };
        assert!(st.state == JobState::Failed && st.error.contains(says) && !st.can_conceal, "{how:?} {}", st.error);
        // the same when the project knows already that it is offline: then nothing is even asked of the file
        let offline = |yes: bool| {
            app.engine
                .doc
                .edit("offline", "", |p| {
                    p.media_mut(media[0])?.offline = yes;
                    Ok(())
                })
                .unwrap()
        };
        offline(true);
        refused("scope_read", json!({"clips": [gone]}));
        refused("frame_compare", json!({"a": gone, "b": stays}));
        let v = call(&app, "frame_get", json!({"op": "frame", "clip": gone, "stats": true}));
        assert!(v["frames"][0]["no_picture"][0]["fault"] == word && !stats(&v), "{v}");
        let v = call(&app, "render", json!({"op": "check", "deep": true}));
        assert!(!v.to_string().contains("gamut") || v["ok"] == false, "{v}");
        offline(false);
        // and it is a picture again as soon as the file is there
        match how {
            Gone::Forbidden => std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap(),
            Gone::Deleted => drop(std::fs::copy(&src, &f).unwrap()),
            Gone::Unmounted => app
                .engine
                .doc
                .edit("back", "", |p| {
                    p.media_mut(media[0])?.path = f.canonicalize()?.to_string_lossy().into();
                    Ok(())
                })
                .unwrap(),
        }
        let t = Instant::now();
        while let Err(e) = app.call(&Ctx::none(), "scope_read", json!({"clips": [gone]})) {
            assert!(t.elapsed() < Duration::from_secs(120), "{how:?}: {e:#}");
            std::thread::sleep(Duration::from_millis(200));
        }
        drop(app);
        std::fs::remove_dir_all(&o).unwrap();
    }
}
/// The word for a file that goes while it is in use, and of one that is damaged; all of them differ.
#[test]
fn four_words_from_the_start() {
    let _alone = ALONE.lock();
    let Some(src) = clip("25") else { return };
    let o = out("words");
    for how in Gone::ALL {
        let f = o.join(format!("{how:?}.mp4"));
        std::fs::copy(&src, &f).unwrap();
        let app = App::new(Engine::new());
        call(&app, "media_import", json!({"paths": [f.to_string_lossy()]}));
        let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
        // it was opened and used
        call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
        call(&app, "scope_read", json!({"at": 1}));
        how.happens(&app, &f, media);
        let s = app.engine.doc.snapshot().active().unwrap().clone();
        let plan = |i: i64| pn_render::Plan::build(&app.engine.project(), &s, s.rate.from_frame(i), &pn_render::RenderOpts::new(160, 90));
        for i in 0..4 {
            let set = app.engine.frames.collect(&plan(100 + i));
            let words: Vec<&str> = set.faults.iter().map(|f| f.fault.word()).collect();
            assert_eq!(words, [how.word()], "{how:?}, the {i}. time: {}", set.faults[0].text);
            assert!(set.faults[0].passing() && !set.faults[0].late(), "{how:?}");
            let e = pn_media::open_video(Path::new(&app.engine.project().media[&media].path), 0, Default::default()).err().unwrap();
            assert_eq!(pn_media::MediaError::of(&e).map(|f| f.word()), Some(how.word()), "{e:#}");
            let e = pn_media::open_audio(Path::new(&app.engine.project().media[&media].path), 0, 48000).err().unwrap();
            assert_eq!(pn_media::MediaError::of(&e).map(|f| f.word()), Some(how.word()), "sound: {e:#}");
        }
        if how == Gone::Forbidden {
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
    }
    // damaged, in the same places and from the start
    let f = o.join("damaged.mp4");
    let mut d = std::fs::read(&src).unwrap();
    let mdat = d.windows(4).position(|w| w == b"mdat").unwrap();
    let a = mdat + (d.len() - mdat) / 2;
    d[a..a + 6000].iter_mut().enumerate().for_each(|(k, b)| *b = (k * 73 % 251) as u8);
    std::fs::write(&f, &d).unwrap();
    pn_media::cache::clear();
    let (app, s) = app(&f);
    let frame = (100..200).find(|i| {
        let p = pn_render::Plan::build(&app.engine.project(), &s, s.rate.from_frame(*i), &pn_render::RenderOpts::new(160, 90));
        app.engine.frames.collect(&p).faults.iter().any(|f| f.shown)
    });
    let frame = frame.expect("nothing is damaged");
    let v = call(&app, "scope_read", json!({"at": format!("{frame}f")}));
    let x = &v["frames"][0];
    // the numbers are those of the picture that stands in, which is said with them
    assert_eq!((x["damage"][0]["fault"].as_str(), x["damage"][0]["another_picture_shown"].as_bool()), (Some("damaged"), Some(true)), "{v}");
    let v = call(&app, "frame_compare", json!({"a": format!("{frame}f"), "b": "1f"}));
    assert_eq!(v["damage"]["a"][0]["fault"], "damaged", "{v}");
    // a file whose data makes no sense at all is there and can be read
    let g = o.join("nonsense.mp4");
    std::fs::write(&g, vec![7u8; 40_000]).unwrap();
    let e = pn_media::open_video(&g, 0, Default::default()).err().unwrap();
    assert_eq!(pn_media::MediaError::of(&e).map(|f| f.word()), Some("damaged"), "{e:#}");
    drop(app);
    std::fs::remove_dir_all(&o).unwrap();
}
