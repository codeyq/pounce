//! out-encoder-advanced: a constant rate at low rates, on the hardware encoder (through tools/qa/encoder.py alone).
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{Document, Project};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_raw7_rate").join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn call(a: &App, tool: &str, v: Value) -> Value {
    a.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
fn film() -> Arc<App> {
    let a = App::new(Engine::with(Document::new(Project::default())));
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1280, 720]}));
    for g in ["noise", "gradient", "zone_plate", "noise"] {
        call(&a, "place", json!({"source": {"kind": "generator", "generator": g, "duration": "2"}, "mode": "append"}));
    }
    a
}
fn render(a: &App, v: Value) -> Value {
    let j = call(a, "render", v);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(240);
    loop {
        let r = call(a, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
        if !matches!(r["state"].as_str(), Some("queued" | "running")) {
            assert_eq!(r["state"], "done", "{r}");
            return r;
        }
        assert!(std::time::Instant::now() < end, "{r}");
    }
}
/// A rate that is too low for what is seen (a tenth of a bit for a pixel of noise and of a zone plate) is kept on the whole: H.264 made a third more of it before, and H.265 a twentieth. How far ahead of it the encoder
/// is where something else begins is said by the job.
#[test]
#[ignore = "uses the hardware encoder"]
fn a_low_constant_rate_is_kept_on_the_whole() {
    let d = dir("low");
    let a = film();
    let mut bad = vec![];
    for (codec, ahead) in [("h264", 1.8), ("hevc", 1.2)] {
        for k in 0..3 {
            let f = d.join(format!("{codec}-{k}.mp4"));
            let r = render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "bitrate_mbps": 2, "rate_control": "constant", "audio": "none"}}));
            println!("constant {codec} {k}: {}", r["rate"]);
            let of = |k: &str| r["rate"][k].as_f64().unwrap();
            if of("mean") > 2.2 || of("mean") < 1.6 || of("ahead") > ahead {
                bad.push(format!("{codec}: {}", r["rate"]))
            }
            std::fs::remove_file(&f).unwrap()
        }
    }
    std::fs::remove_dir(&d).unwrap();
    assert!(bad.is_empty(), "{bad:#?}");
}
