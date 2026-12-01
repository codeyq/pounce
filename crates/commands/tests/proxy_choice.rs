//! `media-proxy`: what playback shows is the proxy or the file, as it is preferred; what is rendered is the file, whatever is preferred, unless its job says
//! otherwise. (The proxy here is of other pictures, so that it is seen which one it was. Software encoders; no encode of Pounce's own.)
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn call(a: &App, tool: &str, v: Value) -> Value {
    a.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
/// A movie of 24 frames of one grey. False: there is no ffmpeg here.
fn grey(path: &Path, size: &str, luma: u32, profile: &str) -> bool {
    let from = format!("nullsrc=s={size}:r=25:d=0.96,format=yuv422p10le,geq=lum={luma}:cb=512:cr=512");
    let o = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i", &from, "-c:v", "prores_ks", "-profile:v", profile, "-pix_fmt", "yuv422p10le", "-threads", "4"])
        .args(["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"])
        .arg(path)
        .output();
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
/// The middle of what the viewer of the timeline shows at frame `n`, once it has come to rest.
fn shown(a: &App, n: i64) -> f32 {
    let pb = &a.engine.playback;
    let r = FrameRate::new(25, 1);
    pb.seek(r.from_frame(n + 1), false);
    pb.seek(r.from_frame(n), false);
    let t = Instant::now();
    loop {
        if let Some(f) = pb.current().filter(|f| f.frame == n && f.complete) {
            let one = f.serial;
            std::thread::sleep(Duration::from_millis(150));
            if pb.current().is_some_and(|f| f.serial == one) {
                let i = pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap();
                return i.px[(i.h / 2 * i.w + i.w / 2) as usize][1];
            }
        }
        assert!(t.elapsed() < Duration::from_secs(60), "the picture never came: {:?}", pb.error());
        std::thread::sleep(Duration::from_millis(4));
    }
}
#[test]
fn playback_shows_what_is_preferred_and_renders_take_the_file() {
    let d = std::env::temp_dir().join(format!("pn-proxy-choice-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (clip, proxy) = (d.join("clip.mov"), d.join("small.mov"));
    if !grey(&clip, "640x360", 300, "3") || !grey(&proxy, "320x180", 700, "0") {
        return;
    }
    let a: Arc<App> = App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() })));
    a.engine.background.pretend(Some((0, false, false)));
    let m = call(&a, "media_import", json!({"paths": [clip]}))["imported"][0]["id"].as_str().unwrap().to_string();
    call(&a, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [640, 360]}));
    call(&a, "place", json!({"source": {"media": m}, "at": "0f", "mode": "overwrite"}));
    call(&a, "media_proxy", json!({"op": "attach", "ids": [m], "path": proxy}));
    assert_eq!(call(&a, "media_proxy", json!({"op": "status"}))["items"][0]["state"], "ready");
    let mut view = a.engine.playback.view();
    (view.w, view.h) = (320, 180);
    a.engine.playback.set_view(view);
    let (dark, light) = ((300.0 - 64.0) / 876.0, (700.0 - 64.0) / 876.0);
    let is = |v: f32, want: f32, what: &str| assert!((v - want).abs() < 0.015, "{what}: {v:.3}, the file is {dark:.3}, the proxy {light:.3}");
    let out = d.join("still.png");
    // a still and a sequence: every picture that a render takes goes the same way
    let rendered = |settings: Value| {
        let mut s = json!({"kind": "still", "image_format": "png16"});
        s.as_object_mut().unwrap().extend(settings.as_object().unwrap().clone());
        let j = call(&a, "render", json!({"op": "add", "path": out, "overwrite": true, "from": "5f", "to": "6f", "settings": s}));
        let id: Id = j["job"].as_str().unwrap().trim_start_matches("job:").parse().unwrap();
        let st = a.engine.exporter.wait(id, Duration::from_secs(120)).unwrap();
        assert_eq!(st.state, JobState::Done, "{}", st.error);
        let i = pn_media::load_image(&out).unwrap();
        i.px[(i.h / 2 * i.w + i.w / 2) as usize][1]
    };
    for (prefer, want) in [("proxy", light), ("original", dark), ("proxy", light)] {
        assert_eq!(call(&a, "media_proxy", json!({"op": "mode", "prefer": prefer}))["prefer"], prefer);
        is(shown(&a, 5), want, &format!("the viewer, {prefer} preferred"));
        is(rendered(json!({})), dark, &format!("a render, {prefer} preferred"));
        is(rendered(json!({"use_proxies": true})), light, &format!("a render that says proxies, {prefer} preferred"));
    }
    // without its proxy there is the file
    call(&a, "media_proxy", json!({"op": "remove", "ids": [m]}));
    is(shown(&a, 5), dark, "the viewer, proxies preferred, none there");
    is(rendered(json!({"use_proxies": true})), dark, "a render that says proxies, none there");
    a.engine.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
