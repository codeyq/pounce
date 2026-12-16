//! Waiting for a render. What fails is standing still, not being slow on a busy Mac; and `job op=wait` answers after 25 s at the latest, whatever it is asked.
#![allow(dead_code)]
use pn_commands::{App, Ctx};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// For so long nothing new comes of a render that stands still.
pub const STILL: Duration = Duration::from_secs(120);
/// The job when it is over, however it ended.
#[track_caller]
pub fn over(app: &App, job: &Value) -> Value {
    let (mut since, mut last) = (Instant::now(), Value::Null);
    loop {
        let ask = json!({"op": "wait", "job": job, "timeout": 5});
        let w = pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "job", ask)).unwrap_or_else(|e| panic!("{job}: {e:#}")).json;
        if !matches!(w["state"].as_str(), Some("queued" | "waiting" | "running")) {
            return w;
        }
        let now = json!([w["state"], w["stage"], w["progress"], w["frames_done"]]);
        if now != last {
            (since, last) = (Instant::now(), now)
        }
        assert!(since.elapsed() < STILL, "it stands still for {} s: {w}", since.elapsed().as_secs());
    }
}
