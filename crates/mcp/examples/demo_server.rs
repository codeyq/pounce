//! Demo and conformance fixture.
//!
//! `demo_server stdio | unix [PATH] | shim [PATH] | http PORT [--token T] | doc` with `--fixture` for the tools of the official conformance suite.

use pn_base::{Result, anyhow, bail};
use pn_mcp::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// 1x1 PNG.
const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 0x90, 0x77, 0x53,
    0xde, 0, 0, 0, 12, b'I', b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0, 0, 3, 1, 1, 0, 0xc9, 0xfe, 0x92, 0xef, 0, 0, 0, 0,
    b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
];
/// Empty WAV file.
const WAV: &[u8] = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\0\0\0\0";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned());
    let fixture = args.iter().any(|a| a == "--fixture");
    let reg = Registry::new();
    let cfg = if fixture {
        Config {
            logging: true,
            progress_interval: Duration::ZERO,
            list_interval: Duration::from_millis(20),
            update_interval: Duration::from_millis(20),
            ..Config::default()
        }
    } else {
        Config::default()
    };
    let mut info = ServerInfo::new("pounce-demo", "0.1.0");
    info.title = "Pounce demo".into();
    info.description = "Demo of the Pounce MCP layer".into();
    info.instructions = "Demo server. Clips are named c1 to c9, times are seconds. Start with clip_list.".into();
    let srv = Server::new(info, &reg, cfg);
    demo_tools(&reg);
    srv.register_job_tools();
    if fixture {
        fixture_tools(&reg);
    }
    let path = args.get(1).filter(|a| !a.starts_with('-')).map(std::path::PathBuf::from);
    match args.first().map(String::as_str) {
        Some("stdio") => serve_stdio(&srv),
        Some("unix") => {
            let s = UnixServer::at(&srv, &path.unwrap_or_else(socket_path))?;
            eprintln!("listening on {}", s.path().display());
            loop {
                std::thread::park();
            }
        }
        Some("shim") => {
            let path = path.unwrap_or_else(socket_path);
            let p = path.clone();
            Shim::new(path)
                .start_with(move || {
                    std::process::Command::new(std::env::current_exe()?)
                        .arg("unix")
                        .arg(&p)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .spawn()?;
                    Ok(())
                })
                .serve(&srv)
        }
        Some("http") => {
            let port: u16 = args.get(1).and_then(|p| p.parse().ok()).unwrap_or(8765);
            let s = HttpServer::start(
                &srv,
                HttpConfig { addr: ([127, 0, 0, 1], port).into(), token: option("--token"), ..HttpConfig::default() },
            )?;
            eprintln!("listening on {}", s.url());
            loop {
                std::thread::park();
            }
        }
        Some("doc") => {
            print!("{}", reg.doc());
            Ok(())
        }
        _ => bail!("usage: demo_server stdio | unix [PATH] | shim [PATH] | http PORT [--token T] | doc  [--fixture]"),
    }
}

fn demo_tools(reg: &Registry) {
    let clip = || s::id("Clip id like c12, from clip_list").pattern("^c[0-9]+$");
    let gain = Arc::new(AtomicU64::new(0));
    let g2 = gain.clone();
    reg.tool(
        Tool::new("clip_list", "List the clips of the active sequence in timeline order, one per line, with id, start and duration in seconds. Read this first to learn the clip ids.")
            .title("List clips")
            .input(s::obj().prop("limit", s::int("How many clips to return").range(1, 500).default(50)))
            .read_only()
            .always_load()
            .handler(|_, a| Ok((1..=9.min(a["limit"].as_i64().unwrap_or(50))).map(|i| format!("c{i} start {} duration 10", (i - 1) * 10)).collect::<Vec<_>>().join("\n"))),
    )
    .tool(
        Tool::new("clip_gain", "Set the audio gain of one clip in decibels. The change can be undone. Returns the clip id and the number of edits made so far.")
            .title("Set clip gain")
            .input(s::obj().prop("clip", clip()).prop("db", s::num("Gain in decibels").range(-60, 24)).req(&["clip", "db"]))
            .output(s::obj().must("clip", s::string("Clip id")).must("edits", s::int("Edits made so far")))
            .idempotent()
            .handler(move |_, a| Ok(json!({"clip": a["clip"], "edits": gain.fetch_add(1, Ordering::SeqCst) + 1}))),
    )
    .tool(
        Tool::new("frame_render", "Render one frame of the sequence as an image so that you can look at it. Returns the picture followed by a line with frame number and timecode.")
            .title("Render frame")
            .input(s::obj().must("time", s::string("Seconds (\"12.5\") or timecode (\"00:00:12:12\")")).prop("format", s::choice("Image format", &["jpeg", "png"]).default("png")))
            .read_only()
            .handler(|_, a| {
                let t: f64 = a["time"].as_str().unwrap_or("").parse().map_err(|_| anyhow!("Cannot read time {}. Pass seconds such as \"12.5\".", a["time"]))?;
                pn_base::ensure!((0.0..90.0).contains(&t), "time {t} is past the end of the sequence (90 s). Pass a time from 0 to 89.96.");
                Ok(ToolOutput::image(PNG.to_vec(), "image/png").and_text(format!("Frame {} at {t} s, 1x1.", (t * 25.0) as u64)))
            }),
    )
    .tool(
        Tool::new("export_run", "Export the sequence to a movie file in the background. Waits up to wait_ms for the result; a longer export goes on as a job that job_wait can follow.")
            .title("Export")
            .input(s::obj().must("path", s::string("Output file")).prop("seconds", s::num("How long the demo export takes").range(0, 600).default(1)).prop("overwrite", s::boolean("Replace an existing file").default(false)))
            .destructive()
            .long_running()
            .handler(|c, a| {
                let (path, secs) = (a["path"].as_str().unwrap_or("").to_string(), a["seconds"].as_f64().unwrap_or(1.0));
                if path.ends_with("exists.mov") && a["overwrite"] != true {
                    c.confirm("overwrite", "exists.mov already exists. Replace it?", "Pass overwrite: true to replace it.")?;
                }
                c.job("Export", move |j| {
                    let n = (secs * 50.0) as u64;
                    for i in 0..n {
                        j.check()?;
                        j.progress(i as f64, n as f64, format!("frame {i} of {n}"));
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Ok(ToolOutput::text(format!("Exported {path}.")).and(Content::link(file_uri(path.as_ref()), "export", "video/quicktime")))
                })
            }),
    );
    reg.resource(
        Resource::new("demo://edits", "edits", "application/json")
            .describe("Number of edits")
            .read(move |_| Ok(vec![ResourceBody::json("demo://edits", &json!({"edits": g2.load(Ordering::SeqCst)}))])),
    );
    reg.template(
        Template::new("demo://clip/{clip}", "clip", "application/json")
            .describe("One clip")
            .read(|_, uri, v| {
                Ok(if v["clip"].len() == 2 && v["clip"].starts_with('c') {
                    vec![ResourceBody::json(uri, &json!({"id": v["clip"]}))]
                } else {
                    vec![]
                })
            })
            .complete("clip", |_, prefix, _| Ok((1..10).map(|i| format!("c{i}")).filter(|c| c.starts_with(prefix)).collect())),
    );
    reg.prompt(
        Prompt::new("rough_cut", "Assemble selects into a first cut")
            .title("Rough cut")
            .arg("target_seconds", "Target duration in seconds", true)
            .complete(|_, p, _| Ok(["30", "60", "90"].iter().filter(|x| x.starts_with(p)).map(|s| s.to_string()).collect()))
            .get(|_, a| Ok(PromptOutput::user(format!("Build a {} second rough cut. Start with clip_list.", a["target_seconds"])))),
    );
}

// ------------------------------------------------------------------ official conformance suite
type R = Result<ToolOutput>;
fn fixture_tools(reg: &Registry) {
    let add = |name: &str, f: fn(&CallCtx, Value) -> R| {
        _ = reg.tool(Tool::new(name, format!("Conformance fixture {name}")).input_raw(json!({"type": "object"})).parallel().handler(f))
    };
    add("test_simple_text", |_, _| Ok("This is a simple text response for testing.".into()));
    add("test_image_content", |_, _| Ok(ToolOutput::image(PNG.to_vec(), "image/png")));
    add("test_audio_content", |_, _| Ok(Content::audio(WAV.to_vec(), "audio/wav").into()));
    add("test_embedded_resource", |_, _| {
        Ok(Content::resource(ResourceBody::text("test://embedded-resource", "text/plain", "This is an embedded resource content.")).into())
    });
    add("test_multiple_content_types", |_, _| {
        let r = ResourceBody::text("test://mixed-content-resource", "application/json", "{\"test\":\"data\",\"value\":123}");
        Ok(ToolOutput::text("Multiple content types test:").and(Content::image(PNG.to_vec(), "image/png")).and(Content::resource(r)))
    });
    add("test_error_handling", |_, _| bail!("This tool intentionally returns an error for testing"));
    add("test_tool_with_progress", |c, _| {
        for v in [0.0, 50.0, 100.0] {
            c.progress(v, 100.0, &format!("Completed step {v} of 100"));
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok("progress complete".into())
    });
    fn logging(c: &CallCtx, _: Value) -> R {
        for s in ["Tool execution started", "Tool processing data", "Tool execution completed"] {
            c.log("info", s);
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok("Tool with logging executed successfully".into())
    }
    add("test_tool_with_logging", logging);
    add("test_logging_tool", logging);
    add("test_trigger_tool_change", |c, _| {
        c.registry().announce(Change::Tools);
        Ok("ok".into())
    });
    add("test_trigger_prompt_change", |c, _| {
        c.registry().announce(Change::Prompts);
        Ok("ok".into())
    });
    add("test_missing_capability", |c, _| {
        c.require(json!({"sampling": {}}))?;
        Ok("ok".into())
    });
    // Questions to the client.
    fn form(message: &str, props: Value, required: &[&str]) -> Ask {
        Ask::form(message, json!({"type": "object", "properties": props, "required": required}))
    }
    fn sample(text: &str, max: u64) -> Ask {
        Ask::raw(
            "sampling/createMessage",
            json!({"messages": [{"role": "user", "content": {"type": "text", "text": text}}], "maxTokens": max}),
        )
    }
    fn one(c: &CallCtx, key: &str, a: Ask) -> Result<Value> {
        c.ask(&[(key, a)])?.remove(0).ok_or_else(|| anyhow!("client does not support this"))
    }
    fn name_form(message: &str) -> Ask {
        form(message, json!({"name": {"type": "string"}}), &["name"])
    }
    fn answer(prefix: &str, r: &Value) -> R {
        Ok(format!("{prefix}: action={}, content={}", r["action"].as_str().unwrap_or(""), r["content"]).into())
    }
    add("test_sampling", |c, a| {
        Ok(format!("LLM response: {}", one(c, "s", sample(a["prompt"].as_str().unwrap_or("hi"), 100))?["content"]).into())
    });
    add("test_elicitation", |c, a| {
        let p = json!({"username": {"type": "string", "description": "User's response"}, "email": {"type": "string", "description": "User's email address"}});
        answer("User response", &one(c, "e", form(a["message"].as_str().unwrap_or("?"), p, &["username", "email"]))?)
    });
    add("test_elicitation_sep1034_defaults", |c, _| {
        let p = json!({
            "name": {"type": "string", "default": "John Doe"}, "age": {"type": "integer", "default": 30}, "score": {"type": "number", "default": 95.5},
            "status": {"type": "string", "enum": ["active", "inactive", "pending"], "default": "active"}, "verified": {"type": "boolean", "default": true}
        });
        answer("Elicitation completed", &one(c, "e", form("Please review", p, &[]))?)
    });
    add("test_elicitation_sep1330_enums", |c, _| {
        let titled = |v: [&str; 3]| json!([{"const": "value1", "title": v[0]}, {"const": "value2", "title": v[1]}, {"const": "value3", "title": v[2]}]);
        let p = json!({
            "untitledSingle": {"type": "string", "enum": ["option1", "option2", "option3"]},
            "titledSingle": {"type": "string", "oneOf": titled(["First Option", "Second Option", "Third Option"])},
            "legacyEnum": {"type": "string", "enum": ["opt1", "opt2", "opt3"], "enumNames": ["Option One", "Option Two", "Option Three"]},
            "untitledMulti": {"type": "array", "items": {"type": "string", "enum": ["option1", "option2", "option3"]}},
            "titledMulti": {"type": "array", "items": {"anyOf": titled(["First Choice", "Second Choice", "Third Choice"])}}
        });
        answer("Elicitation completed", &one(c, "e", form("Choose", p, &[]))?)
    });
    fn hello(c: &CallCtx, _: Value) -> R {
        c.require(json!({"elicitation": {}}))?;
        match c.elicit(
            "user_name",
            "What is your name?",
            json!({"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]}),
        )? {
            Elicited::Accept(v) => Ok(format!("Hello, {}!", v["name"].as_str().unwrap_or("")).into()),
            e => bail!("no name: {e:?}"),
        }
    }
    add("test_input_required_result_elicitation", hello);
    add("test_streaming_elicitation", hello);
    add("test_input_required_result_sampling", |c, _| {
        c.require(json!({"sampling": {}}))?;
        Ok(format!("Answer: {}", one(c, "capital_question", sample("What is the capital of France?", 100))?["content"]).into())
    });
    add("test_input_required_result_list_roots", |c, _| {
        c.require(json!({"roots": {}}))?;
        Ok(format!("Roots: {}", one(c, "client_roots", Ask::raw("roots/list", json!({})))?["roots"]).into())
    });
    fn state(c: &CallCtx, _: Value) -> R {
        one(c, "confirm", form("Please confirm", json!({"ok": {"type": "boolean"}}), &["ok"]))?;
        Ok("state-ok".into())
    }
    add("test_input_required_result_request_state", state);
    add("test_input_required_result_tampered_state", state);
    add("test_input_required_result_multiple_inputs", |c, _| {
        c.ask(&[
            ("user_name", name_form("What is your name?")),
            ("greeting", sample("Generate a greeting", 50)),
            ("client_roots", Ask::raw("roots/list", json!({}))),
        ])?;
        Ok("all inputs received".into())
    });
    add("test_input_required_result_multi_round", |c, _| {
        one(c, "step1", name_form("Step 1: What is your name?"))?;
        one(c, "step2", form("Step 2: What is your favorite color?", json!({"color": {"type": "string"}}), &["color"]))?;
        Ok("multi round complete".into())
    });
    add("test_input_required_result_capabilities", |c, _| {
        c.ask(&[("e", name_form("Name?")), ("s", sample("hi", 100))])?;
        Ok("ok".into())
    });
    // Tasks.
    fn tasks(c: &CallCtx) -> Result<()> {
        Ok(c.require(json!({"extensions": {"io.modelcontextprotocol/tasks": {}}}))?)
    }
    add("greet", |_, a| Ok(format!("Hello, {}!", a["name"].as_str().unwrap_or("")).into()));
    add("slow_compute", |c, a| {
        let secs = a["seconds"].as_f64().unwrap_or(0.0);
        let work = move |stop: &dyn Fn() -> Result<()>| -> R {
            let end = std::time::Instant::now() + Duration::from_secs_f64(secs);
            while std::time::Instant::now() < end {
                stop()?;
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(format!("computed in {secs}s").into())
        };
        if c.client().has_tasks() { c.job("Compute", move |j| work(&|| j.check())) } else { work(&|| c.check()) }
    });
    add("failing_job", |c, _| {
        tasks(c)?;
        c.job("Fail", |_| bail!("job failed: bad codec"))
    });
    add("protocol_error_job", |c, _| {
        tasks(c)?;
        c.job("Fail", |_| Err(RpcError::internal("internal failure").into()))
    });
    add("confirm_delete", |c, a| {
        tasks(c)?;
        c.require(json!({"elicitation": {}}))?;
        c.job("Delete", move |j| {
            let q = form(&format!("Delete {}?", a["filename"]), json!({"confirm": {"type": "boolean"}}), &["confirm"]);
            Ok(format!("confirm: {}", json!(j.ask(&[("c1", q)])?)).into())
        })
    });
    add("multi_input", |c, _| {
        tasks(c)?;
        c.require(json!({"elicitation": {}}))?;
        c.job("Ask", |j| Ok(json!(j.ask(&[("q1", name_form("One?")), ("q2", name_form("Two?"))])?).to_string().into()))
    });
    add("test_tool_with_task", |c, a| {
        tasks(c)?;
        let Value::String(name) = hello(c, a)?.all_text().into() else { bail!("unreachable") };
        c.job("Greet", move |_| Ok(format!("Task done for {name}").into()))
    });
    reg.tool(
        Tool::new("test_x_mcp_header", "Conformance fixture x-mcp-header")
            .input_raw(json!({"type": "object", "properties": {"region": {"type": "string", "x-mcp-header": "Region"}}}))
            .parallel()
            .handler(|_, a| Ok(format!("region={}", a["region"]))),
    );
    reg.tool(Tool::new("json_schema_2020_12_tool", "Tool with JSON Schema 2020-12 features").parallel().handler(|_, _| Ok("ok")).input_raw(json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema", "type": "object",
        "$defs": {"address": {"$anchor": "addressDef", "type": "object", "properties": {"street": {"type": "string"}, "city": {"type": "string"}}}},
        "properties": {"name": {"type": "string"}, "address": {"$ref": "#/$defs/address"}, "contactMethod": {"type": "string", "enum": ["phone", "email"]}, "phone": {"type": "string"}, "email": {"type": "string"}},
        "allOf": [{"anyOf": [{"required": ["phone"]}, {"required": ["email"]}]}],
        "if": {"properties": {"contactMethod": {"const": "phone"}}, "required": ["contactMethod"]}, "then": {"required": ["phone"]}, "else": {"required": ["email"]},
        "additionalProperties": false
    })));
    // Resources and prompts.
    let text = |uri: &'static str, t: &'static str| {
        Resource::new(uri, uri, "text/plain").describe("fixture").read(move |_| Ok(vec![ResourceBody::text(uri, "text/plain", t)]))
    };
    reg.resource(text("test://static-text", "This is the content of the static text resource."))
        .resource(text("test://watched-resource", "watched"));
    let png = || ResourceBody::blob("test://static-binary", "image/png", PNG.to_vec());
    reg.resource(Resource::new("test://static-binary", "static-binary", "image/png").describe("fixture").read(move |_| Ok(vec![png()])));
    reg.template(Template::new("test://template/{id}/data", "tpl", "application/json").describe("fixture").read(|_, uri, v| {
        Ok(vec![ResourceBody::json(uri, &json!({"id": v["id"], "templateTest": true, "data": format!("Data for ID: {}", v["id"])}))])
    }));
    let cities = |_: &CallCtx, p: &str, _: &Vars| {
        Ok(["paris", "park", "party"].iter().filter(|c| c.starts_with(p)).map(|s| s.to_string()).collect())
    };
    reg.prompt(Prompt::new("test_simple_prompt", "simple").get(|_, _| Ok(PromptOutput::user("This is a simple prompt for testing."))));
    reg.prompt(
        Prompt::new("test_prompt_with_arguments", "args")
            .arg("arg1", "a", true)
            .complete(cities)
            .arg("arg2", "b", true)
            .complete(cities)
            .get(|_, a| Ok(PromptOutput::user(format!("Prompt with arguments: arg1='{}', arg2='{}'", a["arg1"], a["arg2"])))),
    );
    reg.prompt(Prompt::new("test_prompt_with_embedded_resource", "emb").arg("resourceUri", "u", true).get(|_, a| {
        let r = ResourceBody::text(a["resourceUri"].clone(), "text/plain", "Embedded resource content for testing.");
        Ok(PromptOutput::default()
            .and("user", Content::resource(r))
            .and("user", Content::text("Please process the embedded resource above.")))
    }));
    reg.prompt(Prompt::new("test_prompt_with_image", "img").get(|_, _| {
        Ok(PromptOutput::default()
            .and("user", Content::image(PNG.to_vec(), "image/png"))
            .and("user", Content::text("Please analyze the image above.")))
    }));
    reg.prompt(Prompt::new("test_input_required_result_prompt", "mrtr").get(|c, _| {
        let r = one(c, "user_context", form("What context should the prompt use?", json!({"context": {"type": "string"}}), &["context"]))?;
        Ok(PromptOutput::user(format!("context: {}", r["content"])))
    }));
}
