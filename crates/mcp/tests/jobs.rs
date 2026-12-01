//! A command that takes longer than its caller waits answers with a job: a value (mcp-spec 6.1, 12.1), never a text that reads as no value. What
//! the job comes to is the same as the direct answer.
mod common;
use common::*;
use pn_mcp::testing::{CallResult, Setup};
use pn_mcp::*;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

/// `measure` answers when it is let go. In every form that answers have: values alone, with a picture, with a text, a text alone, an error.
fn measuring() -> (Server, Arc<AtomicBool>) {
    watchdog();
    let (reg, go) = (Registry::new(), Arc::new(AtomicBool::new(false)));
    let srv = Server::new(ServerInfo::new("test", "1.0"), &reg, fast());
    srv.register_job_tools();
    let g = go.clone();
    reg.tool(
        Tool::new("measure", "Test tool that takes as long as the test says, used by the tests of jobs.")
            .title("Measure")
            .read_only()
            .long_running()
            .input(s::obj().must("form", s::string("Form of the answer")))
            .handler(move |c, a| {
                let (g, form) = (g.clone(), a["form"].as_str().unwrap_or("").to_string());
                c.job("Measure", move |j| {
                    j.progress(0.25, 1.0, "measuring");
                    while !g.load(SeqCst) {
                        j.check()?;
                        std::thread::sleep(ms(1));
                    }
                    let v = json!({"peak_dbfs": -6.0, "integrated_lufs": null, "from": {"s": 2.0}, "damaged": [[1.0, 2.0]], "empty": {}, "text": "with \"quotes\"\n"});
                    Ok(match form.as_str() {
                        "values" => ToolOutput::json(v),
                        "picture" => ToolOutput::json(v).and(Content::image(PNG.to_vec(), "image/png")),
                        "text" => ToolOutput::text("six decibels below"),
                        _ => pn_base::bail!("cannot read the sound of tone.wav"),
                    })
                })
            }),
    );
    (srv, go)
}
/// Keys of a value, inner ones too, with what they hold.
fn flat(v: &Value) -> Vec<(String, Value)> {
    fn walk(at: &str, v: &Value, out: &mut Vec<(String, Value)>) {
        match v {
            Value::Object(m) if !m.is_empty() => m.iter().for_each(|(k, v)| walk(&format!("{at}/{k}"), v, out)),
            _ => out.push((at.to_string(), v.clone())),
        }
    }
    let mut o = vec![];
    walk("", v, &mut o);
    o
}
#[test]
fn a_job_is_a_value_and_comes_to_the_same() {
    let (srv, go) = measuring();
    for setup in [Setup::legacy(), Setup::modern()] {
        let c = TestClient::with(&srv, setup);
        for form in ["values", "picture", "text", "error"] {
            go.store(true, SeqCst);
            let direct = c.call("measure", json!({"form": form, "wait_ms": 25000})).unwrap();
            go.store(false, SeqCst);
            let late = c.call("measure", json!({"form": form, "wait_ms": 0})).unwrap();
            // not an error, not a result, and not only a text
            assert!(!late.is_error, "{form}");
            let v = late.structured.clone().unwrap_or_else(|| panic!("{form}: no value, only the text {:?}", late.text()));
            let id = v["job_id"].as_str().unwrap_or_else(|| panic!("{form}: {v}")).to_string();
            assert!(id.starts_with("job_") && ["queued", "running"].contains(&v["state"].as_str().unwrap()) && v["progress"].is_number(), "{form}: {v}");
            assert!(v["next"].as_str().unwrap().contains(&id) && late.text().contains(&id), "{form}: {v}");
            for k in ["peak_dbfs", "integrated_lufs", "result"] {
                assert!(v.get(k).is_none(), "{form}: {k} in {v}");
            }
            // while it goes on, waiting answers the same, without a result
            let w = c.call("job_wait", json!({"job_id": id, "wait_ms": 0})).unwrap().structured.unwrap();
            assert!(["queued", "running"].contains(&w["state"].as_str().unwrap()) && w.get("result").is_none() && w["job_id"] == v["job_id"], "{form}: {w}");
            go.store(true, SeqCst);
            let done = c.call("job_wait", json!({"job_id": id, "wait_ms": 25000})).unwrap();
            let w = done.structured.clone().unwrap();
            match form {
                "error" => {
                    assert!(direct.is_error && direct.text().contains("tone.wav"));
                    assert!(w["state"] == "failed" && w["message"].as_str().unwrap().contains("cannot read the sound of tone.wav") && w.get("result").is_none(), "{w}");
                }
                "text" => assert!(w["state"] == "completed" && w["result"] == json!(direct.text()), "{w}"),
                _ => {
                    assert_eq!(w["state"], "completed");
                    assert_eq!(flat(&w["result"]), flat(direct.structured.as_ref().unwrap()), "{form}: what the job came to");
                    assert_eq!(direct.structured.as_ref().unwrap().as_object().unwrap().len(), 6, "all of it");
                    let pictures = |r: &CallResult| r.content.iter().filter(|c| c["type"] == "image").count();
                    assert_eq!(pictures(&done), pictures(&direct), "{form}");
                }
            }
        }
    }
}
