//! Previews for readers that pay for what they see: strips inside of a budget of tokens, small movies inside of a budget of bytes.
use pn_base::*;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_vision::frames::{View, Want, grab};
use serde_json::{Value, json};
use std::sync::Arc;

fn film() -> Arc<App> {
    let app = App::new(Engine::new());
    let c = |t: &str, a: Value| app.call(&Ctx::none(), t, a).unwrap();
    c("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    for g in ["countdown", "grid", "smpte_bars"] {
        c("place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}));
    }
    app
}
fn call(app: &Arc<App>, a: Value) -> Result<Out> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "frame_get", a))
}
#[test]
fn strips_cost_what_was_said() {
    let app = film();
    for budget in [200, 600, 1200, 3000] {
        let o = call(&app, json!({"op": "clip", "from": "0", "to": "12", "max_tokens": budget})).unwrap();
        let (w, h) = (o.json["size"][0].as_u64().unwrap(), o.json["size"][1].as_u64().unwrap());
        assert!((w * h).div_ceil(750) <= budget + 10 && o.json["tokens_estimate"].as_u64().unwrap() <= budget + 10, "{}", o.json);
        assert_eq!(o.json["at"].as_array().unwrap().len() as u64, o.json["frames"].as_u64().unwrap());
        assert!(o.images.len() == 1 && o.images[0].mime == "image/jpeg");
        // every frame is of its part of the range, in order
        let at: Vec<&str> = o.json["at"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]) && at[0] >= "00:00:00:00" && *at.last().unwrap() < "00:00:12:00", "{at:?}");
    }
    let e = |a: Value| format!("{:#}", call(&app, a).err().unwrap());
    assert!(e(json!({"op": "clip", "from": "5", "to": "5"})).contains("empty"));
    assert!(e(json!({"op": "clip", "ids": ["media:9"]})).contains("no media:9"));
}
/// The encoder is not to be had in this run (its lock is sealed, or the lid is closed): nothing is said about it.
fn no_turn(e: &str) -> bool {
    let none = e.contains("POUNCE_ENCODER_LOCK") || e.contains("the lid is closed");
    if none {
        pn_base::skips::missing("a turn on the encoder")
    }
    none
}
#[test]
fn a_movie_is_of_its_range_and_inside_of_its_budget() {
    let app = film();
    let o = match call(&app, json!({"op": "clip", "as": "video", "from": "2", "to": "6", "max_bytes": 150_000, "embed": true})) {
        Err(e) if no_turn(&format!("{e:#}")) => return app.engine.shutdown(true),
        o => o.unwrap(),
    };
    let j = &o.json;
    let path = std::path::PathBuf::from(j["path"].as_str().unwrap());
    let n = std::fs::metadata(&path).unwrap().len();
    assert!(n <= 150_000 && j["bytes"].as_u64() == Some(n) && o.images[0].mime == "video/mp4" && o.images[0].bytes.len() as u64 == n, "{j}");
    let i = pn_media::probe(&path).unwrap();
    let v = &i.video[0];
    assert_eq!((v.width, v.height), (640, 360));
    assert!((v.duration.secs() - 4.0).abs() < 0.1 && (v.rate.fps() - 12.5).abs() < 0.01 && v.frames == 50, "{v:?}");
    // the burnt-in timecode is the timeline's
    let src = pn_media::open_video(&path, 0, Default::default()).unwrap();
    let p = grab(&src, 0, &Want::picture(1280, View::Display(pn_color::space("rec709")))).unwrap().picture.unwrap();
    let text: String = pn_vision::apple::text(&p, &["en-US"], true, None).unwrap().into_iter().map(|t| t.text).collect::<Vec<_>>().join(" ");
    println!("{n} bytes, reads: {text}");
    // the reader of text puts spaces and its own signs between digits
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    assert!(digits.contains("000002"), "{text}");
    let e = format!("{:#}", call(&app, json!({"op": "clip", "as": "video", "from": "0", "to": "500"})).err().unwrap_or_else(|| anyhow!("accepted")));
    assert!(e.contains("accepted") || e.contains("beyond") || e.contains("too long"), "{e}");
    let _ = std::fs::remove_file(path);
    app.engine.shutdown(true);
}
