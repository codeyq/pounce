//! b-mend66, out-encoder-advanced: a constant rate and "highest quality" in one job. The rate is kept; that the other has no effect is said before anything is rendered. (What the encoder makes
//! of it: judge48b_rate, on the hardware encoder.)
mod common;
use common::*;
use pn_engine::export::ExportSettings;
use serde_json::{Value, json};

fn film(name: &str) -> Kit {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1280, 720]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1", "params": {"color": [0.0, 0.0, 0.0, 1.0]}}, "mode": "append"}));
    k
}
fn both(codec: &str, control: &str, best: bool) -> Value {
    json!({"codec": codec, "bitrate_mbps": 4, "rate_control": control, "best_quality": best, "audio": "none"})
}
/// What the encoder of a job in the queue is asked.
fn asked(k: &Kit, job: &Value) -> pn_media::WriterSettings {
    let p = k.p();
    let id: u64 = job.as_str().unwrap()[4..].parse().unwrap();
    let j = p.queue.iter().find(|j| j.id == id).unwrap();
    ExportSettings::from_params(&j.params).unwrap().asked(p.active().unwrap())
}
/// Every codec with a rate, constant and not, with it and without it: where the rate is constant the encoder of this Mac does not look ahead; everywhere else it does as it is told.
#[test]
fn a_constant_rate_comes_first() {
    let k = film("bm66-first");
    for codec in ["h264", "hevc", "hevc10", "av1", "vp9"] {
        for control in ["variable", "constant"] {
            for best in [false, true] {
                let ext = if codec == "vp9" { "webm" } else { "mp4" };
                let set: ExportSettings = serde_json::from_value(both(codec, control, best)).unwrap();
                let left_out = control == "constant" && !matches!(codec, "av1" | "vp9");
                let w = set.asked(k.p().active().unwrap());
                assert_eq!((w.multi_pass, w.constant, w.bitrate), (best && !left_out, control == "constant", 4_000_000), "{codec} {control} {best}");
                // the answer of the job says it, and only where it is so
                let o = k.ok("render", json!({"op": "add", "start": false, "path": k.dir.join(format!("{codec}-{control}-{best}.{ext}")), "settings": both(codec, control, best)}));
                let said = o["warnings"].as_array().is_some_and(|w| w.iter().any(|w| w.as_str().unwrap().contains("best_quality has no effect")));
                assert_eq!((said, o["delivery"]["best_quality"]["used"].as_bool()), (best && left_out, (best && left_out).then_some(false)), "{codec} {control} {best}: {o}");
                assert_eq!(asked(&k, &o["job"]).multi_pass, best && !left_out);
            }
        }
    }
}
/// A job that has both says so however it came to them: by its settings, one after the other, by a preset of one's own; in the check, in the rehearsal and in the list.
#[test]
fn it_is_said_by_every_way() {
    let _home = pn_base::Home::new();
    let k = film("bm66-ways");
    let found = |v: &Value| v["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "best_quality").map(|f| f["level"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let check = || k.ok("render", json!({"op": "check", "job": "job:0"}));
    k.ok("render", json!({"op": "set", "job": "job:0", "values": {"container": "mp4", "codec": "h264", "bitrate_mbps": 4, "best_quality": true, "audio": "none"}}));
    assert!(found(&check()).is_empty());
    k.ok("param_set", json!({"target": "job:0", "values": {"rate_control": "constant"}}));
    let c = check();
    assert!(found(&c) == ["warning"] && c["ok"] == true && c["delivery"]["best_quality"]["used"] == false, "{c}");
    // a preset of both, and a job of it
    let preset = k.ok("render_preset", json!({"op": "save", "name": "bm66 both"}))["id"].clone();
    k.ok("param_set", json!({"target": "job:0", "values": {"rate_control": "variable"}}));
    assert!(found(&check()).is_empty());
    let o = k.ok("render", json!({"op": "add", "start": false, "path": k.dir.join("p.mp4"), "preset": preset}));
    assert!(o["warnings"].to_string().contains("best_quality has no effect"), "{o}");
    let w = asked(&k, &o["job"]);
    assert!(w.constant && !w.multi_pass && w.bitrate == 4_000_000);
    let c = k.ok("render", json!({"op": "check", "job": o["job"]}));
    assert_eq!(found(&c), ["warning"], "{c}");
    let g = k.ok("job", json!({"op": "get", "job": o["job"]}));
    assert!(g.to_string().contains("best_quality has no effect"), "{g}");
    let v = k.ok("render", json!({"op": "validate", "path": k.dir.join("v.mp4"), "settings": both("hevc", "constant", true)}));
    assert!(v["delivery"]["best_quality"]["why"].as_str().unwrap().contains("rate_control=variable"), "{v}");
}
