//! What agents did, on disk: one line per call with its arguments, what it changed and how long it took. Append only; it outlives the session and
//! can be read, filtered, exported, played again, and made into a recipe.
use crate::*;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

/// Beyond this the file is put aside as `.old` and a new one begins.
const MOST: u64 = 48 << 20;
/// Longest text of one value in the log; pictures and long lists are not kept.
const LONG: usize = 4000;

pub fn file(p: &Project) -> PathBuf {
    versions::home(p).join("calls.jsonl")
}
pub struct Call<'a> {
    pub n: u64,
    pub actor: &'a str,
    pub tool: &'a ToolDef,
    pub args: &'a Value,
    pub rev: (u64, u64),
    pub serial: (u64, u64),
    pub took_ms: u64,
    pub result: std::result::Result<&'a Value, String>,
}
fn cut(v: &Value) -> Value {
    match v {
        Value::String(s) if s.len() > LONG => json!(format!("{}… ({} characters)", s.chars().take(200).collect::<String>(), s.chars().count())),
        Value::Array(a) => Value::Array(a.iter().map(cut).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), cut(x))).collect()),
        x => x.clone(),
    }
}
/// Elements of one list of what was changed that are kept; the rest is counted.
const MANY: usize = 200;
/// What was changed, so far as a reader of the log can use it.
fn told(v: &Value) -> Value {
    match v {
        Value::Array(a) if a.len() > MANY => {
            let mut l: Vec<Value> = a[..MANY].iter().map(told).collect();
            l.push(json!(format!("… and {} more", a.len() - MANY)));
            Value::Array(l)
        }
        Value::Array(a) => Value::Array(a.iter().map(told).collect()),
        Value::Object(o) if o.len() > MANY => {
            let mut m: serde_json::Map<String, Value> = o.iter().take(MANY).map(|(k, x)| (k.clone(), told(x))).collect();
            m.insert("…".into(), json!(format!("{} more", o.len() - MANY)));
            Value::Object(m)
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), told(x))).collect()),
        x => cut(x),
    }
}
/// About how many characters an answer has, without writing it.
fn said(v: &Value) -> usize {
    match v {
        Value::Null => 4,
        Value::Bool(b) => 5 - *b as usize,
        Value::Number(_) => 5,
        Value::String(s) => s.len() + 2,
        Value::Array(a) => a.iter().map(|x| said(x) + 1).sum::<usize>() + 2,
        Value::Object(o) => o.iter().map(|(k, x)| k.len() + said(x) + 4).sum::<usize>() + 2,
    }
}
static WRITES: Mutex<()> = Mutex::new(());
/// A line as it is kept: of a project that is locked with a key, sealed as its file is.
fn as_kept(p: &Project, v: &Value) -> Result<String> {
    match &p.sealed {
        Some(id) => pn_model::sealed::line(&v.to_string(), id, &p.uuid),
        None => Ok(v.to_string()),
    }
}
/// The project was locked with a key: what its log says already is sealed as well. What cannot be is not kept.
pub(crate) fn seal(p: &Project) {
    let _one = WRITES.lock();
    let now = file(p);
    for f in [now.with_extension("old.jsonl"), now] {
        let Ok(text) = pn_base::bounded::text(&f, 4 * MOST) else { continue };
        let lines: Option<String> = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).map(|v| if v["sealed"].is_object() { Some(format!("{v}\n")) } else { as_kept(p, &v).ok().map(|l| l + "\n") }).collect();
        if lines.and_then(|l| write_atomic(&f, l.as_bytes()).ok()).is_none() {
            let _ = std::fs::remove_file(&f);
        }
    }
}
/// Arguments, as the log has them.
pub(crate) fn short_args(a: &Value) -> Value {
    cut(a)
}
/// What was changed, as the log has it.
pub(crate) fn shortened(d: &Value) -> Value {
    told(d)
}
/// Writes a call down. A log that cannot be written stops nobody's work; it is said once in the program's log.
pub fn record(app: &App, c: &Call) {
    // (what is tried on a copy of the project was not done)
    if app.is_copy() {
        return;
    }
    let p = app.engine.doc.snapshot();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    // a password is written down nowhere, nor the code of a project that is locked or of a pairing (`secrets`)
    let mut v = json!({"n": c.n, "at": (at * 1000.0).round() / 1000.0, "actor": c.actor, "tool": c.tool.name, "args": cut(&crate::secrets::masked(c.tool.name, c.args)), "ms": c.took_ms, "rev": [c.rev.0, c.rev.1]});
    if c.serial.0 != c.serial.1 {
        v["serial"] = json!(c.serial.1);
    }
    match &c.result {
        Ok(r) => {
            // what it changed; of readings only how much was said
            if let Some(d) = r.get("diff").filter(|d| d.as_object().is_some_and(|o| !o.is_empty())) {
                v["diff"] = told(d);
            }
            if let Some(w) = r.get("warnings") {
                v["warnings"] = cut(w);
            }
            v["said"] = json!(said(r));
        }
        Err(e) => v["error"] = json!(e),
    }
    let path = file(&p);
    let go = || -> Result<()> {
        // the folder of a project is looked after once
        static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);
        let mut last = LAST.lock();
        if last.as_ref() != Some(&path) {
            versions::settle(&p);
            if let Some(d) = path.parent() {
                std::fs::create_dir_all(d)?;
            }
            *last = Some(path.clone());
        }
        drop(last);
        if std::fs::metadata(&path).map_or(0, |m| m.len()) > MOST {
            std::fs::rename(&path, path.with_extension("old.jsonl"))?;
        }
        let line = as_kept(&p, &v)?;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        // one write: lines of several threads do not mix
        f.write_all(format!("{line}\n").as_bytes())?;
        Ok(())
    };
    let _one = WRITES.lock();
    if let Err(e) = go() {
        // a folder that was taken away is made again
        if std::fs::create_dir_all(path.parent().unwrap_or(&path)).is_ok() && go().is_ok() {
            return;
        }
        logw!("audit", "{}: {e:#}", path.display());
    }
}
/// Calls on disk, oldest first; a damaged line is left out.
pub fn read(p: &Project) -> Vec<Value> {
    let Ok(f) = std::fs::File::open(file(p)) else { return vec![] };
    let open = |v: Value| match v["sealed"].is_object() {
        true => pn_model::sealed::line_opened(&v).and_then(|t| serde_json::from_str(&t).ok()),
        false => Some(v),
    };
    BufReader::new(f).lines().map_while(std::result::Result::ok).filter_map(|l| serde_json::from_str(&l).ok().and_then(open)).collect()
}
/// Filter of `history op=log`.
pub fn select(app: &App, a: &Args) -> Vec<Value> {
    let mut v = read(&app.engine.doc.snapshot());
    if let Some(w) = a.str("actor") {
        v.retain(|c| c["actor"].as_str().is_some_and(|x| undo::is(x, w)));
    }
    if let Some(t) = a.str("tool") {
        v.retain(|c| c["tool"] == t);
    }
    if a.bool("changes") == Some(true) {
        v.retain(|c| c.get("diff").is_some());
    }
    if a.bool("failed") == Some(true) {
        v.retain(|c| c.get("error").is_some());
    }
    v
}
fn line(c: &Value) -> String {
    let s = |k: &str| c[k].as_str().unwrap_or("").to_string();
    let args = c["args"].to_string();
    let args: String = args.chars().take(160).collect();
    let what = if let Some(e) = c["error"].as_str() { format!("FAILED {}", e.chars().take(120).collect::<String>()) } else if c.get("diff").is_some() { format!("rev {}", c["rev"][1]) } else { format!("{} characters", c["said"]) };
    format!("#{} {} {} {args} | {} ms | {what}", c["n"], s("actor"), s("tool"), c["ms"])
}
/// The tool that is asked for is one.
fn known_tool(a: &Args) -> Result<()> {
    match a.str("tool").filter(|t| crate::find(t).is_none()) {
        Some(t) => bail!("tool: there is no '{t}'. Similar: {}", crate::nearest(t, crate::tools::all().iter().map(|t| t.name)).join(", ")),
        None => Ok(()),
    }
}
pub fn log(app: &App, a: &Args) -> Result<Out> {
    known_tool(a)?;
    let v = select(app, a);
    let total = v.len();
    let n = a.i64("limit").unwrap_or(30) as usize;
    let from = match a.i64("before") {
        Some(b) => v.partition_point(|c| c["n"].as_i64().unwrap_or(0) < b),
        None => total,
    };
    let part = &v[from.saturating_sub(n)..from];
    let mut o = json!({"calls": total, "shown": part.len()});
    if a.str("format") == Some("full") { o["entries"] = json!(part) } else { o["entries"] = json!(part.iter().map(line).collect::<Vec<_>>()) }
    if from > n {
        o["more"] = json!(format!("before={} lists older calls", part.first().map_or(0, |c| c["n"].as_i64().unwrap_or(0))));
    }
    Ok(o.into())
}
pub fn export(app: &App, a: &Args) -> Result<Out> {
    known_tool(a)?;
    let path = files::target(a, files::JSONL)?;
    let v = select(app, a);
    let text: String = v.iter().map(|c| format!("{c}\n")).collect();
    files::put(app, a, &path, text.as_bytes())?;
    Ok(json!({"path": path, "calls": v.len()}).into())
}
/// Calls that changed something, in the order they were made: what a replay runs.
pub fn steps(v: &[Value]) -> Vec<(String, Value)> {
    v.iter().filter(|c| c.get("diff").is_some() && c.get("error").is_none()).filter_map(|c| Some((c["tool"].as_str()?.to_string(), c["args"].clone()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What a call costs its agent on top: budget 1 ms at p95, also for a long answer.
    #[test]
    #[ignore = "timing: run alone on an idle machine, --release"]
    fn writing_a_call_down_takes_no_time() {
        let app = App::new(Engine::new());
        let t = crate::find("param_set").unwrap();
        let clip = |i: usize| json!({"id": format!("clip:{i}"), "name": format!("A001_C{i:03}.mov"), "start": i * 50, "dur": 50, "source": [i, i + 50], "flags": ["linked"]});
        let short = json!({"rev": 7, "diff": {"changed": [{"id": "clip:1", "what": "opacity 100→40 %"}]}});
        let long = json!({"clips": (0..5000).map(clip).collect::<Vec<_>>()});
        let wide = json!({"rev": 8, "diff": {"changed": (0..5000).map(|i| json!({"id": format!("clip:{i}"), "what": "start 0f→50f"})).collect::<Vec<_>>()}});
        let mut over = vec![];
        for (what, r) in [("one change", &short), ("5,000 clips read", &long), ("5,000 clips changed", &wide)] {
            let mut v: Vec<f64> = (0..400)
                .map(|n| {
                    let at = std::time::Instant::now();
                    record(&app, &Call { n, actor: "agent:t", tool: t, args: &json!({"target": "clip:1", "values": {"opacity": 40}}), rev: (n, n + 1), serial: (n, n + 1), took_ms: 1, result: Ok(r) });
                    at.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            v.sort_by(f64::total_cmp);
            println!("{what:24} median {:.3} ms, p95 {:.3} ms, max {:.3} ms", v[200], v[380], v[399]);
            if v[380] > 1.0 {
                over.push(what);
            }
        }
        let _ = std::fs::remove_dir_all(versions::home(&app.engine.doc.snapshot()));
        assert!(over.is_empty(), "over budget: {over:?}");
    }
    #[test]
    fn the_log_of_a_session_plays_to_the_same_project() {
        let session = |app: &App| {
            let c = |who: &str, tool: &str, a: Value| app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a);
            c("agent:x", "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]})).unwrap();
            let id = c("agent:x", "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}})).unwrap().json["video"][0].clone();
            c("agent:x", "project_get", json!({})).unwrap();
            assert!(c("agent:x", "param_set", json!({"target": id, "values": {"nothing": 1}})).is_err());
            c("agent:y", "param_set", json!({"target": id, "values": {"opacity": 40}})).unwrap();
            c("agent:y", "batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1", "name": "m"}}, {"tool": "track", "args": {"op": "add", "kind": "audio"}}]})).unwrap();
        };
        let app = App::new(Engine::new());
        session(&app);
        let all = read(&app.engine.doc.snapshot());
        assert_eq!(all.len(), 6, "{all:#?}");
        assert!(all[3]["error"].as_str().unwrap().contains("nothing") && all[2].get("diff").is_none() && all[4]["diff"].to_string().contains("opacity"), "{all:#?}");
        let l = app.call(&Ctx::none(), "history", json!({"op": "log", "actor": "y"})).unwrap().json;
        assert_eq!(l["calls"], 2, "{l}");
        let l = app.call(&Ctx::none(), "history", json!({"op": "log", "failed": true, "format": "full"})).unwrap().json;
        assert_eq!((l["calls"].as_u64(), l["entries"][0]["tool"].as_str()), (Some(1), Some("param_set")), "{l}");
        // the same again, in an empty project, each step by whoever made it (what an AI did is part of the project)
        let other = App::new(Engine::new());
        let who = all.iter().filter(|c| c.get("diff").is_some() && c.get("error").is_none()).map(|c| c["actor"].as_str().unwrap().to_string());
        for ((tool, a), who) in steps(&all).into_iter().zip(who) {
            other.call(&Ctx { actor: &who, ..Ctx::none() }, &tool, a).unwrap();
        }
        let hash = |app: &App| {
            let mut v = serde_json::to_value(&*app.engine.doc.snapshot()).unwrap();
            // (names that every opening takes by chance)
            v["uuid"] = Value::Null;
            v["origins"] = Value::Null;
            hash64(v.to_string().as_bytes(), 0)
        };
        assert_eq!(hash(&app), hash(&other));
        let path = std::env::temp_dir().join(format!("pn-calls-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let o = app.call(&Ctx::none(), "history", json!({"op": "export_log", "path": path, "changes": true})).unwrap().json;
        assert_eq!(o["calls"], 4);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 4);
        assert!(app.call(&Ctx::none(), "history", json!({"op": "export_log", "path": path})).is_err(), "a file that is there is not written over");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(versions::home(&app.engine.doc.snapshot()));
    }
}
