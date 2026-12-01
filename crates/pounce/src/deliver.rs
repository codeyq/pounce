//! `pounce render`: what a film delivers, without a window. Every step is one of the commands (`render`, `job`); the film itself is not written.
use super::*;
use pn_engine::export::JobStatus;
use pn_model::JobState;

pub const HELP: &str = "  pounce render -p film.pounce    render without a window; the film is not written
      --out FILE  --preset ID  --settings '{json}'  --values '{json}'  --timeline NAME  --from T  --to T  --overwrite  one render, as render(op=add)
      --queue                     the renders that wait in the film, in their order
      --json                      a line of JSON for every change: {\"event\": \"job\" | \"progress\" | \"done\" | \"failed\", \"job\", \"state\", \"stage\", \"frame\",
                                  \"frames\", \"percent\", \"fps\", \"eta_s\", \"path\", \"bytes\", \"error\"}
      exit codes: 0 everything is there; 1 nothing was begun (arguments, the film, what render refuses); 2 a render failed or was cancelled
";
/// An error that says itself what the process ends with.
#[derive(Debug)]
pub struct Exit(pub i32, pub String);
impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}
impl std::error::Error for Exit {}

pub fn render(mut a: Vec<String>, which: &Which) -> Result<()> {
    let json = flag(&mut a, "--json");
    let queue = flag(&mut a, "--queue");
    let overwrite = flag(&mut a, "--overwrite");
    let mut add = json!({"op": "add"});
    for (name, key) in [("--preset", "preset"), ("--timeline", "timeline"), ("--from", "from"), ("--to", "to")] {
        if let Some(v) = opt(&mut a, name)? {
            add[key] = json!(v);
        }
    }
    for (name, key) in [("--settings", "settings"), ("--values", "values")] {
        if let Some(v) = opt(&mut a, name)? {
            add[key] = serde_json::from_str(&v).with_context(|| format!("{name} takes a JSON object"))?;
        }
    }
    if let Some(f) = opt(&mut a, "--out")? {
        add["path"] = json!(abs_path(&f));
    }
    if overwrite {
        add["overwrite"] = json!(true);
    }
    rest("render", a, "no other arguments", 0, "--out FILE, --preset ID, --settings JSON, --values JSON, --timeline NAME, --from T, --to T, --overwrite, --queue, --json, ")?;
    ensure!(which.film.is_some(), "render takes the film of -p, and none is named");
    let one = add.as_object().is_some_and(|o| o.len() > 1);
    ensure!(queue != one, "{}", if queue { "--queue renders what waits in the film: it takes no other settings" } else { "say what to render: --out, --preset or --settings for one, or --queue for what waits in the film" });
    let mut s = Session::new(which)?;
    let number = |v: &Value| v["job"].as_str().and_then(|j| j.strip_prefix("job:")?.parse::<u64>().ok());
    let (jobs, refused): (Vec<u64>, Vec<String>) = if queue {
        let o = s.call("render", json!({"op": "start"}))?.json;
        let all = |k: &str| o[k].as_array().cloned().unwrap_or_default();
        let no = all("refused").iter().map(|r| format!("{} was not started: {}", r["job"].as_str().unwrap_or(""), r["reason"].as_str().unwrap_or(""))).collect();
        (all("started").iter().filter_map(number).collect(), no)
    } else {
        (vec![number(&s.call("render", add)?.json).context("the render was not queued")?], vec![])
    };
    let mut answers = Answers::default();
    let mut failed = follow(&s.app, &jobs, json, &mut answers);
    failed.extend(refused);
    // (what was done is not kept in the film: it may be open elsewhere)
    if !failed.is_empty() {
        return Err(Exit(2, failed.join("\n")).into());
    }
    match answers.0 {
        Some(e) => bail!("the answers could not be written ({e}); everything that was asked for was done"),
        None => Ok(()),
    }
}
/// Waits for jobs and says what they do; what went wrong.
fn follow(app: &App, jobs: &[u64], json: bool, answers: &mut Answers) -> Vec<String> {
    let mut failed = vec![];
    for id in jobs {
        let now = || app.engine.exporter.list().into_iter().find(|s| s.id == *id);
        let mut last = Value::Null;
        loop {
            let Some(s) = now() else {
                failed.push(format!("job:{id} is gone"));
                break;
            };
            let over = !s.live();
            let v = said(&s, if over { if s.state == JobState::Done { "done" } else { "failed" } } else if last.is_null() { "job" } else { "progress" });
            // (a line for every change that somebody can see: a frame, a step, the end)
            let seen = |v: &Value| ["state", "stage", "frame", "path"].map(|k| v[k].clone());
            if last.is_null() || over || seen(&v) != seen(&last) {
                if json {
                    answers.line(&v);
                } else if over {
                    note(format_args!("job:{id} {:?} {:.1} fps {} {}", s.state, s.fps, s.path, s.error));
                }
                last = v;
            }
            if over {
                if s.state != JobState::Done {
                    failed.push(format!("job:{id} {:?}: {}", s.state, s.error));
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    // asked to end while waiting: what was cancelled is not told as if it were the result
    sys::yield_to_end();
    failed
}
fn said(s: &JobStatus, event: &str) -> Value {
    let word = |v: serde_json::Result<Value>| v.unwrap_or(Value::Null);
    let mut o = json!({
        "event": event, "job": format!("job:{}", s.id), "name": s.name, "state": word(serde_json::to_value(s.state)), "stage": word(serde_json::to_value(s.stage)), "frame": s.frames_done, "frames": s.frames_total,
        "percent": (s.progress as f64 * 1000.0).round() / 10.0, "fps": (s.fps * 10.0).round() / 10.0, "eta_s": (s.eta * 10.0).round() / 10.0, "path": s.path,
    });
    if !s.error.is_empty() {
        o["error"] = json!(s.error);
    }
    if event == "done" {
        o["bytes"] = json!(s.size);
        if !s.warnings.is_empty() {
            o["warnings"] = json!(s.warnings);
        }
    }
    o
}
