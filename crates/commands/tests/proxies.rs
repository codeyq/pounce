//! Proxies and optimised media, end to end: the same frames as the original, used only where they may be (a few short encodes, one after the other).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::export::ExportSettings;
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

fn call(a: &App, tool: &str, v: Value) -> Value {
    a.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
fn done(a: &App, job: &Value) {
    let id: Id = job.as_str().unwrap().trim_start_matches("job:").parse().unwrap();
    let st = a.engine.exporter.wait(id, Duration::from_secs(180)).unwrap();
    assert_eq!(st.state, JobState::Done, "{}", st.error);
}
/// A movie of `n` frames, each another grey: 25 fps. False: the encoder is not to be had in this run (its lock is sealed, or the lid is closed).
fn movie(path: &Path, n: i64) -> bool {
    let rate = FrameRate::new(25, 1);
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let clips = (0..n)
        .map(|i| {
            let mut c = Clip {
                id: p.new_id(),
                kind: ClipKind::Generator,
                generator: "solid".into(),
                start: rate.from_frame(i),
                dur: rate.from_frame(1),
                ..Default::default()
            };
            let v = 0.1 + 0.8 * ((i * 7) % n) as f32 / n as f32;
            c.gen_params.set(schemas::generator("solid").unwrap(), "color", [v, v, v, 1.0], None).unwrap();
            Arc::new(c)
        })
        .collect();
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { width: 640, height: 360, rate, video: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    let set = ExportSettings { codec: pn_media::VideoCodec::Prores422, audio: pn_media::AudioCodec::None, ..Default::default() };
    let id = e.exporter.add(0, &path.to_string_lossy(), set, None).unwrap();
    let st = e.exporter.wait(id, Duration::from_secs(120)).unwrap();
    e.shutdown(false);
    if st.error.contains("POUNCE_ENCODER_LOCK") || st.error.contains("the lid is closed") {
        pn_base::skips::missing("a turn on the encoder");
        return false;
    }
    assert_eq!(st.state, JobState::Done, "{}", st.error);
    true
}
fn grey(a: &App, f: i64, o: &RenderOpts) -> f32 {
    let p = a.project();
    let s = p.active().unwrap().clone();
    let plan = pn_render::Plan::build(&p, &s, s.rate.from_frame(f), o);
    let set = a.engine.frames.collect(&plan);
    assert!(set.faults.is_empty(), "{:?}", set.faults);
    let (img, _) = pn_render::render_image(&pn_gpu::gpu().background, &plan, &a.engine.frames.lookup(&set)).unwrap();
    img.px[(img.h / 2 * img.w + img.w / 2) as usize][1]
}
/// What is optimised is one for the process.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// A movie of 24 frames by a software encoder, of a file or of a picture that is computed (10 bits). False: there is no ffmpeg here.
fn soft(path: &Path, picture: &str, codec: &[&str]) -> bool {
    let tags = ["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"];
    let from = if picture.starts_with('/') { vec!["-i".to_string(), picture.to_string()] } else { vec!["-f".into(), "lavfi".into(), "-i".into(), format!("nullsrc=s=640x360:r=25:d=0.96,format=yuv422p10le,{picture}")] };
    let o = std::process::Command::new("ffmpeg").args(["-y", "-v", "error"]).args(from).args(codec).args(tags).arg(path).output();
    match o {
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
/// Optimised media stands in for its file when it is played and nowhere else, beside the proxies and whether there are any, shows the same within ΔE 0.5,
/// and means nothing when the file becomes another one. (The copies are made by a software encoder here: what Pounce makes is held in `the_same_frames`.)
#[test]
fn optimised_media_is_for_playback_and_goes_with_its_file() {
    use pn_engine::proxies as px;
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let d = std::env::temp_dir().join(format!("pn-optimised-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let pictures = "geq=lum='200+20*N+X/2':cb='512+96*sin(X/90+N/7)':cr='512+96*cos(Y/70)'";
    let (hevc, prores) = (["-c:v", "libx265", "-x265-params", "log-level=error:keyint=24", "-crf", "6", "-tag:v", "hvc1", "-pix_fmt", "yuv422p10le"], ["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"]);
    let clip = d.join("clip.mov");
    if !soft(&clip, pictures, &hevc) {
        return;
    }
    let full = RenderOpts { exact: true, quality: Quality::High, ..RenderOpts::new(640, 360) };
    let (play, small) = (RenderOpts { optimised: true, ..full.clone() }, RenderOpts { optimised: true, proxy: true, ..full.clone() });
    assert!(!RenderOpts::new(640, 360).optimised && !ExportSettings::default().use_proxies);
    let app = || {
        let a = App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() })));
        a.engine.background.pretend(Some((0, false, false)));
        call(&a, "media_import", json!({"paths": [clip]}));
        let m = a.project().media.values().next().unwrap().clone();
        call(&a, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [640, 360]}));
        call(&a, "place", json!({"source": {"media": format!("media:{}", m.id)}, "at": "0f", "mode": "overwrite"}));
        (a, m)
    };
    let path = |a: &App, o: &RenderOpts| {
        let p = a.project();
        let s = p.active().unwrap().clone();
        pn_render::Plan::build(&p, &s, Time::ZERO, o).needs[0].path.clone()
    };
    let optimised = |a: &App| call(a, "media_proxy", json!({"op": "status"}))["items"][0]["optimised"] == true;
    let (a, m) = app();
    let copy = px::optimised_file(&m);
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    let original = clip.to_string_lossy().to_string();
    let light = copy.to_string_lossy().to_string();
    let _ = std::fs::remove_file(&copy);
    assert!(!optimised(&a));
    assert_eq!(path(&a, &play), original);
    // a copy that shows something else: whoever plays sees it, whoever renders does not
    assert!(soft(&copy, "geq=lum='900':cb='512':cr='512'", &prores));
    assert!(optimised(&a));
    assert_eq!((path(&a, &play), path(&a, &full)), (light.clone(), original.clone()));
    let (x, y) = (grey(&a, 3, &full), grey(&a, 3, &play));
    assert!(y - x > 0.2, "{x} {y}");
    let out = d.join("still.png");
    let j = call(&a, "render", json!({"op": "add", "path": out, "settings": {"kind": "still", "image_format": "png16"}, "from": "3f", "to": "4f"}));
    done(&a, &j["job"]);
    let still = pn_media::load_image(&out).unwrap();
    let mid = still.px[(still.h / 2 * still.w + still.w / 2) as usize][1];
    assert!((mid - x).abs() < 0.02, "a render takes the file itself: {mid}, {x}, not {y}");
    assert_eq!(call(&a, "media_proxy", json!({"op": "clear", "ids": [format!("media:{}", m.id)]}))["removed"], 1);
    assert!(!optimised(&a) && path(&a, &play) == original);
    a.engine.shutdown(false);
    // the same pictures: within ΔE 0.5, every frame
    assert!(soft(&copy, &original, &prores));
    let (a, m) = app();
    assert!(optimised(&a));
    let picture = |f: i64, o: &RenderOpts| {
        let p = a.project();
        let s = p.active().unwrap().clone();
        let plan = pn_render::Plan::build(&p, &s, s.rate.from_frame(f), o);
        let set = a.engine.frames.collect(&plan);
        assert!(set.faults.is_empty(), "{:?}", set.faults);
        pn_render::render_image(&pn_gpu::gpu().background, &plan, &a.engine.frames.lookup(&set)).unwrap().0
    };
    let mut worst = 0.0f64;
    for f in 0..24 {
        let (x, y) = (picture(f, &full), picture(f, &play));
        let e = pn_commands::difference::delta_e(&x, &y);
        worst = worst.max(e.max);
        // (two lossy encoders: a pixel here and there may be farther off, no part of the picture is)
        assert!(e.mean <= 0.5 && e.zones.iter().flatten().all(|z| *z <= 0.5) && e.max <= 1.0, "frame {f}: {e:?}");
        if f > 0 {
            assert!(pn_commands::difference::delta_e(&picture(f - 1, &full), &y).mean > 1.0, "frames that cannot be told apart prove nothing");
        }
    }
    println!("largest ΔE of any pixel: {worst:.3}");
    // beside a proxy: neither comes or goes with the other, and who asks for proxies gets them
    let proxy = d.join("small.mov");
    assert!(soft(&proxy, pictures, &["-c:v", "prores_ks", "-profile:v", "0", "-s", "320x180", "-pix_fmt", "yuv422p10le"]));
    call(&a, "media_proxy", json!({"op": "attach", "ids": [format!("media:{}", m.id)], "path": proxy}));
    let p = proxy.to_string_lossy().to_string();
    assert_eq!((path(&a, &small), path(&a, &play), optimised(&a)), (p.clone(), light.clone(), true));
    call(&a, "media_proxy", json!({"op": "remove", "ids": [format!("media:{}", m.id)]}));
    assert_eq!((path(&a, &small), path(&a, &play)), (light.clone(), light.clone()), "the proxy went, what is optimised is there");
    call(&a, "media_proxy", json!({"op": "attach", "ids": [format!("media:{}", m.id)], "path": proxy}));
    call(&a, "media_proxy", json!({"op": "clear", "ids": [format!("media:{}", m.id)]}));
    assert_eq!((path(&a, &small), path(&a, &play)), (p, original.clone()));
    // the file becomes another one while it is open: what was made of it is not played any more
    assert!(soft(&copy, &original, &prores) && optimised(&a));
    assert_eq!(path(&a, &play), light);
    std::thread::sleep(Duration::from_millis(1100));
    assert!(soft(&clip, "geq=lum='240+8*N':cb='512':cr='512'", &hevc));
    a.engine.playback.play(1.0);
    let since = std::time::Instant::now();
    while path(&a, &play) != original && since.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    a.engine.playback.pause();
    assert_eq!(path(&a, &play), original, "playing looks whether the file is still the same");
    assert!(!optimised(&a));
    let e = a.call(&Ctx::none(), "media_proxy", json!({"op": "optimize", "ids": [format!("media:{}", m.id)]})).err().map(|e| format!("{e:#}")).unwrap_or_default();
    let _ = std::fs::remove_file(&copy);
    assert!(e.contains("another file now"), "{e}");
    a.engine.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
/// media-optimized: the copy that Pounce itself makes is the picture of its original, every frame within ΔE 0.5, in the mean, in every zone of the picture: of slow
/// colours, and of a texture of which a lighter codec keeps less.
#[test]
#[ignore = "uses the hardware encoder"]
fn the_copy_that_is_made_is_the_picture() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let slow = "geq=lum='200+20*N+X/2':cb='512+96*sin(X/90+N/7)':cr='512+96*cos(Y/70)'";
    let fine = "geq=lum='450+40*sin(X*1.1+N)*cos(Y*0.9)+40*random(0)':cb='512+96*sin(X/90+N/7)':cr='512+96*cos(Y/70)'";
    for (what, picture) in [("slow", slow), ("fine", fine)] {
        let d = std::env::temp_dir().join(format!("pn-optimised-made-{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let clip = d.join("clip.mov");
        if !soft(&clip, picture, &["-c:v", "libx265", "-x265-params", "log-level=error:keyint=24", "-crf", "6", "-tag:v", "hvc1", "-pix_fmt", "yuv422p10le"]) {
            return;
        }
        let a = App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() })));
        a.engine.background.pretend(Some((0, false, false)));
        call(&a, "media_import", json!({"paths": [clip]}));
        let m = a.project().media.values().next().unwrap().clone();
        call(&a, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [640, 360]}));
        call(&a, "place", json!({"source": {"media": format!("media:{}", m.id)}, "at": "0f", "mode": "overwrite"}));
        let full = RenderOpts { exact: true, quality: Quality::High, ..RenderOpts::new(640, 360) };
        let play = RenderOpts { optimised: true, ..full.clone() };
        let picture = |f: i64, o: &RenderOpts| {
            let p = a.project();
            let s = p.active().unwrap().clone();
            let plan = pn_render::Plan::build(&p, &s, s.rate.from_frame(f), o);
            let set = a.engine.frames.collect(&plan);
            assert!(set.faults.is_empty(), "{:?}", set.faults);
            (plan.needs[0].path.clone(), pn_render::render_image(&pn_gpu::gpu().background, &plan, &a.engine.frames.lookup(&set)).unwrap().0)
        };
        // (of a run that did not come to its end)
        let _ = std::fs::remove_file(pn_engine::proxies::optimised_file(&m));
        let r = call(&a, "media_proxy", json!({"op": "optimize", "ids": [format!("media:{}", m.id)]}));
        done(&a, &r["jobs"][0]["job"]);
        assert_eq!(call(&a, "media_proxy", json!({"op": "status"}))["items"][0]["optimised"], true);
        let mut worst = (0.0f64, 0.0f64);
        for f in 0..24 {
            let ((from, x), (light, y)) = (picture(f, &full), picture(f, &play));
            assert!(from == clip.to_string_lossy() && light != from, "{from} {light}");
            let e = pn_commands::difference::delta_e(&x, &y);
            worst = (worst.0.max(e.mean), worst.1.max(e.max));
            assert!(e.mean <= 0.5 && e.zones.iter().flatten().all(|z| *z <= 0.5), "frame {f}: {e:?}");
        }
        println!("{what}: largest mean ΔE {:.3}, of any pixel {:.3}", worst.0, worst.1);
        a.engine.shutdown(false);
        let _ = std::fs::remove_file(pn_engine::proxies::optimised_file(&m));
        let _ = std::fs::remove_dir_all(&d);
    }
}
#[test]
fn the_same_frames() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let d = std::env::temp_dir().join(format!("pn-proxies-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("M4ROOT/CLIP")).unwrap();
    std::fs::create_dir_all(d.join("M4ROOT/SUB")).unwrap();
    let clip = d.join("M4ROOT/CLIP/C0001.MP4");
    if !movie(&d.join("x.mov"), 24) {
        return;
    }
    std::fs::rename(d.join("x.mov"), &clip).unwrap();
    let a = App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() })));
    a.engine.background.pretend(Some((0, false, false)));
    // a copy beside it with other frames is not its proxy
    let sub = d.join("M4ROOT/SUB/C0001S03.MP4");
    assert!(movie(&d.join("y.mov"), 12));
    std::fs::rename(d.join("y.mov"), &sub).unwrap();
    assert!(pn_engine::import::item(&clip).unwrap().proxy_path.is_empty());
    // one with the same frames is
    std::fs::copy(&clip, &sub).unwrap();
    let i = pn_engine::import::item(&clip).unwrap();
    assert_eq!(i.proxy_path, sub.to_string_lossy());
    std::fs::remove_file(&sub).unwrap();

    call(&a, "media_import", json!({"paths": [clip.to_string_lossy()]}));
    let m = a.project().media.values().next().unwrap().id;
    let media = format!("media:{m}");
    call(&a, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [640, 360]}));
    call(&a, "place", json!({"source": {"media": media}, "at": "0f", "mode": "overwrite"}));
    let s = call(&a, "media_proxy", json!({"op": "status"}));
    assert_eq!(s["items"][0]["state"], "none", "{s}");
    let r = call(&a, "media_proxy", json!({"op": "generate", "ids": [media], "height": 180}));
    done(&a, &r["jobs"][0]["job"]);
    let s = call(&a, "media_proxy", json!({"op": "status"}));
    assert_eq!((s["items"][0]["state"].as_str(), s["attached_now"][0].as_str()), (Some("ready"), Some(&*media)), "{s}");
    // every frame of the proxy is that frame of the original; renders take the original
    let full = RenderOpts { exact: true, quality: Quality::High, ..RenderOpts::new(640, 360) };
    let small = RenderOpts { proxy: true, ..full.clone() };
    let mut of = vec![];
    for f in 0..24 {
        let (x, y) = (grey(&a, f, &full), grey(&a, f, &small));
        assert!((x - y).abs() < 0.012, "frame {f}: {x} and {y}");
        of.push(x);
    }
    assert!(of.windows(2).all(|w| (w[0] - w[1]).abs() > 0.02), "frames that cannot be told apart prove nothing: {of:?}");
    assert!(!ExportSettings::default().use_proxies);
    // gone: said, and found again by name
    let path = std::path::PathBuf::from(a.project().media[&m].proxy_path.clone());
    let other = d.join("Proxy");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::rename(&path, other.join("C0001.mov")).unwrap();
    let s = call(&a, "media_proxy", json!({"op": "status"}));
    assert_eq!(s["items"][0]["state"], "missing", "{s}");
    let r = call(&a, "media_proxy", json!({"op": "relink", "folder": d.to_string_lossy()}));
    assert_eq!(r["attached"][0]["path"], json!(other.join("C0001.mov")), "{r}");
    assert_eq!(call(&a, "media_proxy", json!({"op": "status"}))["items"][0]["state"], "ready");
    // a file with other frames is refused
    assert!(movie(&d.join("z.mov"), 10));
    let e = a.call(&Ctx::none(), "media_proxy", json!({"op": "attach", "ids": [media], "path": d.join("z.mov")})).err().unwrap();
    assert!(format!("{e:#}").contains("10 frames instead of 24"), "{e:#}");
    call(&a, "media_proxy", json!({"op": "mode", "prefer": "proxy"}));
    assert!(a.engine.playback.view().proxy);
    call(&a, "media_proxy", json!({"op": "mode", "prefer": "original"}));
    call(&a, "media_proxy", json!({"op": "remove", "ids": [media]}));

    // optimised media: the whole picture, found by content, used by playback only
    let r = call(&a, "media_proxy", json!({"op": "optimize", "ids": [media]}));
    done(&a, &r["jobs"][0]["job"]);
    let s = call(&a, "media_proxy", json!({"op": "status"}));
    assert_eq!(s["items"][0]["optimised"], true, "{s}");
    let play = RenderOpts { optimised: true, ..full.clone() };
    let p = a.project();
    let q = p.active().unwrap().clone();
    let path = |o: &RenderOpts| pn_render::Plan::build(&p, &q, Time::ZERO, o).needs[0].path.clone();
    assert!(path(&play).contains("optimised") && path(&full) == clip.to_string_lossy());
    for f in 0..24 {
        let (x, y) = (of[f as usize], grey(&a, f, &play));
        assert!((x - y).abs() < 0.004, "frame {f}: {x} and {y}");
    }
    // its identity is another one
    let key = |o: &RenderOpts| pn_render::Plan::build(&p, &q, Time::ZERO, o).identity().unwrap().key;
    assert_ne!(key(&play), key(&full));
    // the file becomes another one: what was made of the old one means nothing
    assert!(movie(&d.join("w.mov"), 24));
    std::fs::rename(d.join("w.mov"), d.join("C0002.mov")).unwrap();
    assert!(call(&a, "media_proxy", json!({"op": "clear", "ids": [media]}))["removed"] == 1);
    assert_eq!(path(&play), clip.to_string_lossy());
    a.engine.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
