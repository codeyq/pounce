//! Dolby Vision of profile 8.4 (cm-dv84): a render that asks for it, and movies of phones whose pictures are copied.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::dynamic_hdr::{Carry, of_render};
use pn_engine::export::ExportSettings;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pounce-b-dv84-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn run(a: &App, tool: &str, v: Value) -> Result<Value> {
    a.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v).map(|o| o.json)
}
fn call(a: &App, tool: &str, v: Value) -> Value {
    run(a, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
}
/// A timeline in HLG with something that moves.
fn timeline() -> Arc<App> {
    let a = App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() })));
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "30", "size": [1280, 720]}));
    call(&a, "color_manage", json!({"op": "set", "values": {"output": "hlg"}}));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "noise", "duration": "1"}, "mode": "append"}));
    a
}
/// What cannot carry it says what can, before anything is encoded.
#[test]
fn what_it_needs_is_said() {
    let a = timeline();
    let (p, q) = (a.project(), a.engine.active().unwrap());
    let s = ExportSettings { codec: pn_media::VideoCodec::Hevc10, dynamic_hdr: Carry::Dv84, ..Default::default() };
    let r = |transfer| of_render(&p, &q, &s, (0, 30), q.rate, 30, transfer, &|| false).map(|x| x.0.len()).map_err(|e| format!("{e:#}"));
    assert_eq!(r(18), Ok(0));
    for t in [16, 1] {
        assert!(r(t).unwrap_err().contains("Rec.2100 HLG"));
    }
    let has = |codec: pn_media::VideoCodec, ext: &str, words: &str| ExportSettings { codec, ..s.clone() }.problems(&q, ext).iter().any(|x| x.contains(words));
    use pn_media::VideoCodec::*;
    assert!(!has(Hevc10, "mov", "Dolby") && !has(Hevc10, "mp4", "Dolby"));
    assert!(has(Hevc, "mp4", "10 bits") && has(Hevc42210, "mov", "10 bits") && has(Prores422Hq, "mov", "pictures of H.265") && has(Hevc10, "mkv", "pictures of H.265"));
    // it is kept in the settings as it is said
    let back = ExportSettings::from_params(&s.to_params("mov").unwrap()).unwrap();
    assert!(back.dynamic_hdr == Carry::Dv84 && s.to_params("mov").unwrap().text("dynamic_hdr").is_empty());
}
fn render(a: &App, f: &Path, settings: Value) -> Value {
    let mut all = json!({"codec": "hevc10", "bitrate_mbps": 12, "audio": "none"});
    for (k, v) in settings.as_object().unwrap() {
        all[k] = v.clone()
    }
    let j = call(a, "render", json!({"op": "add", "path": f, "settings": all}));
    let end = Instant::now() + Duration::from_secs(180);
    loop {
        let r = call(a, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
        if !matches!(r["state"].as_str(), Some("queued" | "running")) {
            assert_eq!(r["state"], "done", "{r}");
            return r;
        }
        assert!(Instant::now() < end, "{r}");
    }
}
/// The profile that a movie says, and how many of its pictures have metadata (NAL units of type 62).
fn carried(f: &Path) -> (String, usize, usize) {
    let c = pn_demux::open(f).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    let of = |b: Vec<u8>| {
        let mut at = 0;
        while at + 6 <= b.len() {
            if b[at + 4] >> 1 & 63 == 62 {
                return true;
            }
            at += 4 + u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize
        }
        false
    };
    let n = t.samples.iter().filter(|x| of(c.read_sample(t, x).unwrap())).count();
    (pn_media::probe(f).unwrap().meta.get("video.dolby_vision").cloned().unwrap_or_default(), n, t.samples.len())
}
/// HLG renders have the metadata of the system where it is asked for; what was recorded so keeps its own where its pictures are copied, and gets new ones where they are not.
#[test]
#[ignore = "uses the hardware encoder (tools/qa/encoder.py)"]
fn renders_carry_it_and_copies_keep_it() {
    let d = dir("renders");
    let a = timeline();
    let (f, plain, again) = (d.join("dv.mov"), d.join("plain.mov"), d.join("again.mp4"));
    render(&a, &f, json!({"dynamic_hdr": "dv84"}));
    assert_eq!(carried(&f), ("8.4".into(), 30, 30));
    render(&a, &plain, json!({}));
    assert_eq!(carried(&plain), (String::new(), 0, 30));
    // that movie as a recording of a phone
    let b = App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() })));
    call(&b, "timeline", json!({"op": "create", "name": "T", "rate": "30", "size": [1280, 720]}));
    call(&b, "color_manage", json!({"op": "set", "values": {"output": "hlg"}}));
    let m = call(&b, "media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let o = call(&b, "place", json!({"source": {"media": m}, "mode": "append"}));
    for how in ["none", "dv84"] {
        let copied = d.join(format!("copied-{how}.mov"));
        let r = render(&b, &copied, json!({"passthrough": true, "dynamic_hdr": how}));
        assert_eq!(r["copied_frames"], 30, "{r}");
        assert_eq!(carried(&copied), ("8.4".into(), 30, 30), "copied, {how}");
    }
    // graded: its pictures are others, and so is what is said of them
    call(&b, "param_set", json!({"target": format!("node:{}/1", o["video"][0].as_str().unwrap().trim_start_matches("clip:")), "values": {"gain": {"master": 0.7}}}));
    render(&b, &again, json!({"passthrough": true, "dynamic_hdr": "dv84"}));
    assert_eq!(carried(&again), ("8.4".into(), 30, 30));
    std::fs::remove_dir_all(d).unwrap();
}
