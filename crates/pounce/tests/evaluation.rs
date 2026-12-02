//! The evaluation set against the real server (mcp-eval): `pounce mcp` in a home of its own, spoken to over its pipe like any client; a scripted agent solves
//! every task with the calls that come with it, and the program scores what the project is afterwards. No model is asked, nothing is fetched.
mod client;
use client::Session;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn home(n: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/evaluation").join(format!("{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}
fn tasks() -> Vec<Value> {
    serde_json::from_str(include_str!("../../story/tasks.json")).unwrap()
}
/// What the agent knows of the project: the address of every clip by the name that the task gave it, and of what was made for the task.
fn known(s: &mut Session, t: &Value, made: &Value) -> Map<String, Value> {
    let mut v: Map<String, Value> = made.as_object().cloned().unwrap_or_default();
    if !t["setup"].as_array().is_some_and(|l| l.iter().any(|x| x["tool"] == "place")) {
        return v;
    }
    let o = s.call("timeline_get", json!({"format": "full"}));
    let mut by: BTreeMap<String, String> = BTreeMap::new();
    for c in o["tracks"].as_array().into_iter().flatten().flat_map(|t| t["clips"].as_array().into_iter().flatten()) {
        by.insert(c["name"].as_str().unwrap_or("").to_string(), c["id"].as_str().map_or_else(|| format!("clip:{}", c["id"]), String::from));
    }
    for step in t["setup"].as_array().into_iter().flatten().filter(|x| x["tool"] == "place") {
        let name = step["args"]["source"]["name"].as_str().unwrap_or("");
        if let Some(id) = by.get(name) {
            v.insert(step["id"].as_str().unwrap().to_string(), json!({"video": [id], "audio": [id]}));
        }
    }
    v
}
fn filled(v: &Value, k: &Map<String, Value>) -> Value {
    match v {
        Value::String(s) if s.starts_with("${") && s.ends_with('}') => {
            let mut at = &Value::Object(k.clone());
            for p in s[2..s.len() - 1].split('.') {
                at = match p.parse::<usize>() {
                    Ok(i) if at.is_array() => &at[i],
                    _ => &at[p],
                };
            }
            assert!(!at.is_null(), "{s} is not known: {k:?}");
            at.clone()
        }
        Value::Array(a) => a.iter().map(|x| filled(x, k)).collect(),
        Value::Object(o) => o.iter().map(|(n, x)| (n.clone(), filled(x, k))).collect::<Map<_, _>>().into(),
        v => v.clone(),
    }
}
/// Every scripted task, over the wire: the project scores less than one before the agent did anything and exactly one afterwards; every tool that it uses is
/// one that the client was shown or can find.
#[test]
fn every_task_is_solved_over_the_wire() {
    let home = home("wire");
    let mut s = Session::with(&home, "evaluation", &[]);
    let listed: Vec<String> = s.ask("tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    let all: Vec<String> = s.call("schema_get", json!({"kind": "tools"}))["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert!(listed.contains(&"schema_get".to_string()) && listed.contains(&"command_run".to_string()), "{listed:?}");
    let there = s.call("recipe", json!({"op": "tasks"}));
    let mut report = vec![];
    for t in tasks() {
        let name = t["task"].as_str().unwrap();
        assert!(there["tasks"].as_array().unwrap().iter().any(|x| x["task"] == name), "{name}: {there}");
        let o = s.call("recipe", json!({"op": "setup", "task": name}));
        assert!(o["prompt"]["en"].as_str().is_some_and(|p| p.len() > 20), "{o}");
        let before = s.call("recipe", json!({"op": "score", "task": name}))["score"].as_f64().unwrap();
        if t["scripted"] == json!(false) {
            report.push((name.to_string(), before, None));
            continue;
        }
        let k = known(&mut s, &t, &o["made"]);
        for x in ["solution", "calls"].iter().flat_map(|l| t[*l].as_array().into_iter().flatten()) {
            let tool = x["tool"].as_str().unwrap();
            assert!(listed.iter().chain(&all).any(|n| n == tool), "{name}: nobody tells of {tool}");
            // (a step that is for each of a list is as many calls)
            let each = match &x["each"] {
                Value::String(e) if !e.is_empty() => filled(&x["each"], &k).as_array().unwrap().clone(),
                _ => vec![Value::Null],
            };
            for (i, item) in each.into_iter().enumerate() {
                let mut k = k.clone();
                k.insert("index".into(), json!(i));
                k.insert("item".into(), item);
                let args = if x["args"].get("recipe").is_some() { x["args"].clone() } else { filled(&x["args"], &k) };
                s.call(tool, args);
            }
        }
        let after = s.call("recipe", json!({"op": "score", "task": name}));
        println!("{name:>24} {before:.2} -> {}", after["score"]);
        assert!(after["score"] == 1.0 && before < 0.7, "{name}: {before} {after}");
        // the calls of the agent are counted, none failed
        assert!(after["calls"].as_u64().unwrap() >= 1 && after["failed_calls"] == 0, "{name}: {after}");
        report.push((name.to_string(), before, after["score"].as_f64()));
    }
    assert!(report.iter().filter(|r| r.2.is_some()).count() >= 13, "{report:?}");
    for suite in ["rough_cut", "match", "qc"] {
        assert!(there["tasks"].as_array().unwrap().iter().any(|x| x["suite"] == suite), "{suite}");
    }
    s.end("client gone");
    // all that was written lies in its home
    assert!(home.join("Evaluation").exists() || walk(&home).iter().any(|f| f.to_string_lossy().contains("Evaluation")), "{:?}", walk(&home));
    let _ = std::fs::remove_dir_all(home);
}
fn walk(d: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { v.extend(walk(&p)) } else { v.push(p) }
    }
    v
}
/// The whole suite with one call, without a window and from the command line: scores of the tasks and of the texts, and nothing worse than it was.
#[test]
fn the_suite_reports_scores() {
    let home = home("suite");
    let run = |args: Value| {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_pounce"))
            .args(["call", "recipe", &args.to_string()])
            .env("POUNCE_HOME", &home)
            .env("POUNCE_AUDIO", "null")
            .env("POUNCE_ENCODER_LOCK", "/nonexistent/none")
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<Value>(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stdout)))
    };
    let o = run(json!({"op": "eval", "suite": "qc"}));
    let t = &o["tasks"][0];
    assert!(t["task"] == "find_and_mend" && t["score"] == 1.0 && t["without_work"].as_f64().unwrap() < 0.7 && t["told"] == 1.0, "{o}");
    assert!(o["worse_than_before"].as_array().unwrap().is_empty(), "{o}");
    let _ = std::fs::remove_dir_all(home);
}
