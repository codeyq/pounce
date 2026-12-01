//! A recording that nothing on this Mac decodes: the import says so, and so does every picture of it; never black without a word.
mod common;
use common::*;
use serde_json::json;
use std::process::Command;

#[test]
fn no_decoder_is_said() {
    let k = empty("b-decoder");
    let made = |name: &str, fmt: &str| {
        let f = k.dir.join(name);
        let src = format!("testsrc2=s=320x180:r=25:d=2,format={fmt}");
        let o = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-f", "lavfi", "-i", "sine=1000:d=2:r=48000", "-c:v", "libvpx-vp9", "-threads", "4", "-deadline", "realtime", "-cpu-used", "8", "-c:a", "libopus", "-shortest"]).arg(&f).output();
        o.is_ok_and(|o| o.status.success()).then_some(f)
    };
    let (Some(good), Some(bad)) = (made("good.webm", "yuv420p"), made("bad.webm", "yuv422p10le")) else { return pn_base::skips::missing("ffmpeg with VP9") };
    let o = k.ok("media_import", json!({"paths": [good, bad]}));
    assert_eq!(o["imported"].as_array().unwrap().len(), 2, "{o}");
    let none = o["no_decoder"].as_array().map_or(vec![], |v| v.iter().map(|x| x["path"].as_str().unwrap().to_string()).collect());
    let i = pn_media::probe(&bad).unwrap();
    if pn_media::undecoded(&bad, &i, Default::default()).is_none() {
        assert!(none.is_empty(), "{o}");
        return println!("VP9 of 4:2:2 is decoded here");
    }
    assert_eq!(none, [bad.to_str().unwrap()], "{o}");
    assert!(o["notes"].to_string().contains("bad.webm cannot be decoded on this Mac") && o["no_decoder"][0]["why"].as_str().unwrap().len() > 20, "{o}");
    // a picture of it
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let id = o["imported"].as_array().unwrap().iter().find(|m| m["name"] == "bad.webm").unwrap()["id"].clone();
    k.ok("place", json!({"source": {"media": id}, "mode": "append"}));
    let q = k.app.engine.active().unwrap();
    let plan = pn_render::Plan::build(&k.app.project(), &q, pn_base::Time::from_secs(0.5), &pn_render::RenderOpts::new(320, 180));
    let p = pn_gpu::autorelease(|| k.app.engine.picture(&plan).unwrap());
    assert!(p.lacks.iter().any(|l| l.path.ends_with("bad.webm") && l.text.contains("decode")), "{:?}", p.lacks);
    let text = match k.run("frame_get", json!({"op": "frame", "at": ["0.5s"]})) { Ok(o) => o.to_string(), Err(e) => format!("{e:#}") };
    assert!(text.contains("bad.webm") || text.contains("decode"), "{text}");
    // and no render of it as if it were whole
    let j = k.ok("render", json!({"op": "add", "path": k.dir.join("x.png"), "settings": {"kind": "still", "image_format": "png8"}}));
    let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert!(r["state"] == "failed" && r["error"].as_str().unwrap_or("").contains("decode"), "{r}");
}
