//! What Claude Code writes, line by line (stream-json), read as the words of a stranger: a line may be too long, no JSON, nested without end, or of a kind
//! that is not known; none of that stops Pounce, and nothing in it is a command. The messages are those that Anthropic documents for its Agent SDK
//! (`SDKMessage`: system/init, stream_event, assistant, user, result, rate_limit_event, system/api_retry, control_request and control_response); whatever
//! else comes is passed over.
use super::program::{Model, is_name, plain};
use serde_json::Value;
use std::io::BufRead;

/// The longest line that is read. The picture of a frame comes back in one, as Base64.
pub const LONGEST: usize = 16 << 20;
/// Of one text, of what a step was given, and of what it answered: what is longer is cut.
pub const TEXT: usize = 200_000;
pub const ARGS: usize = 64_000;
pub const SAID: usize = 4_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A turn begins: which model answers, where the key comes from that it is billed to, the tools that there are, and the servers with their state.
    Init { session: String, model: String, key: String, tools: Vec<String>, servers: Vec<(String, String)> },
    /// The models that there are for this person, in answer to `initialize`.
    Models(Vec<Model>),
    /// Who is signed in, in answer to `initialize`. Nothing of it is kept but where the key and the token come from, the kind of provider and the kind of plan.
    Account { key: String, provider: String, token: String, plan: String },
    /// The answer to a request of ours that has no more in it.
    Answered { id: String, error: Option<String> },
    /// Letters of the answer, as they come.
    Delta(String),
    /// A whole piece of the answer. `error`: it is the program's own word that something is wrong.
    Text { text: String, error: Option<String> },
    /// The assistant calls a tool.
    Tool { id: String, name: String, args: Value },
    /// A tool has answered.
    Answer { id: String, error: bool, text: String },
    /// The turn is over.
    Done { error: bool, text: String, denied: Vec<String> },
    /// A request to the service failed and is made again.
    Retry { error: String, status: Option<u64>, again_ms: u64 },
    /// What the plan has left: "allowed", "allowed_warning" or "rejected"; when it begins anew (seconds since 1970); beyond the plan, paid by credits.
    Limit { status: String, resets: Option<u64>, paid: bool },
    /// The program asks its host something (whether a tool may be used, a hook, a question): its number, what, the tool, and what that would be given.
    Asks { id: String, what: String, tool: String, args: Value },
}
fn cut(s: &str, most: usize) -> String {
    let mut n = s.len().min(most);
    while !s.is_char_boundary(n) {
        n -= 1
    }
    s[..n].into()
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").into()
}
/// The text of what a tool answered: its parts that are text.
fn said(v: &Value) -> String {
    let t = match v {
        Value::String(s) => s.clone(),
        Value::Array(l) => l.iter().filter(|x| x["type"] == "text").filter_map(|x| x["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    };
    cut(&t, TEXT)
}
/// The events of one line. Err: it is none that can be read.
pub fn read(line: &[u8]) -> Result<Vec<Event>, &'static str> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Ok(vec![]);
    }
    // (serde_json gives up at 128 levels)
    let v: Value = serde_json::from_slice(line).map_err(|_| "no JSON")?;
    let kind = v["type"].as_str().ok_or("no type")?;
    // what helpers of the assistant say among themselves is not for the person
    if v["parent_tool_use_id"].is_string() {
        return Ok(vec![]);
    }
    Ok(match kind {
        "system" => match v["subtype"].as_str().unwrap_or("") {
            "init" => {
                let list = |k: &str| v[k].as_array().into_iter().flatten().take(2000);
                vec![Event::Init {
                    session: text(&v["session_id"]),
                    model: v["model"].as_str().filter(|m| is_name(m)).unwrap_or("").into(),
                    key: text(&v["apiKeySource"]),
                    tools: list("tools").filter_map(Value::as_str).map(String::from).collect(),
                    servers: list("mcp_servers").map(|s| (text(&s["name"]), text(&s["status"]))).collect(),
                }]
            }
            "api_retry" => vec![Event::Retry { error: text(&v["error"]), status: v["error_status"].as_u64(), again_ms: v["retry_delay_ms"].as_f64().unwrap_or(0.0) as u64 }],
            _ => vec![],
        },
        "stream_event" => {
            let e = &v["event"];
            match (e["type"].as_str(), e["delta"]["type"].as_str(), e["delta"]["text"].as_str()) {
                (Some("content_block_delta"), Some("text_delta"), Some(t)) => vec![Event::Delta(cut(t, TEXT))],
                _ => vec![],
            }
        }
        "assistant" => {
            let error = v["error"].as_str().map(String::from);
            let blocks = v["message"]["content"].as_array().into_iter().flatten().take(200);
            blocks
                .filter_map(|b| match b["type"].as_str()? {
                    "text" => Some(Event::Text { text: cut(b["text"].as_str()?, TEXT), error: error.clone() }),
                    "tool_use" => {
                        let args = if b["input"].to_string().len() > ARGS { Value::Null } else { b["input"].clone() };
                        Some(Event::Tool { id: text(&b["id"]), name: text(&b["name"]), args })
                    }
                    _ => None,
                })
                .collect()
        }
        "user" => {
            let blocks = v["message"]["content"].as_array().into_iter().flatten().take(200);
            blocks.filter(|b| b["type"] == "tool_result").map(|b| Event::Answer { id: text(&b["tool_use_id"]), error: b["is_error"] == true, text: said(&b["content"]) }).collect()
        }
        "result" => {
            let errors = v["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
            let t = v["result"].as_str().map_or(errors, String::from);
            let denied = v["permission_denials"].as_array().into_iter().flatten().take(50).map(|d| text(&d["tool_name"])).collect();
            vec![Event::Done { error: v["is_error"] == true || v["subtype"].as_str().is_some_and(|s| s != "success"), text: cut(&t, SAID), denied }]
        }
        "rate_limit_event" => {
            let l = &v["rate_limit_info"];
            let resets = l["resetsAt"].as_f64().filter(|t| t.is_finite() && *t > 0.0).map(|t| t as u64);
            vec![Event::Limit { status: text(&l["status"]), resets, paid: l["isUsingOverage"] == true }]
        }
        "control_response" => {
            let r = &v["response"];
            let a = &r["response"]["account"];
            let mut l = vec![Event::Answered { id: text(&r["request_id"]), error: (r["subtype"] == "error").then(|| cut(r["error"].as_str().unwrap_or(""), SAID)) }];
            if a.is_object() {
                l.insert(0, Event::Account { key: text(&a["apiKeySource"]), provider: text(&a["apiProvider"]), token: text(&a["tokenSource"]), plan: text(&a["subscriptionType"]) })
            }
            let one = |m: &Value| {
                let value = m["value"].as_str().filter(|v| is_name(v))?;
                let name = pn_base::plain::name(m["displayName"].as_str().unwrap_or(""), 40);
                let efforts = m["supportedEffortLevels"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|e| is_name(e)).take(8).map(String::from).collect();
                Some(Model { value: value.into(), name: if name.is_empty() { plain(value) } else { name }, is: m["resolvedModel"].as_str().filter(|m| is_name(m)).unwrap_or("").into(), efforts })
            };
            let models: Vec<Model> = r["response"]["models"].as_array().into_iter().flatten().take(40).filter_map(one).collect();
            if !models.is_empty() {
                l.insert(0, Event::Models(models))
            }
            l
        }
        "control_request" => vec![Event::Asks { id: text(&v["request_id"]), what: text(&v["request"]["subtype"]), tool: text(&v["request"]["tool_name"]), args: v["request"]["input"].clone() }],
        _ => vec![],
    })
}
/// The next line, without its end; None: there is no more. A line that is longer than `most` is passed over: `Some(None)`.
pub fn line(r: &mut impl BufRead, most: usize) -> std::io::Result<Option<Option<Vec<u8>>>> {
    let (mut l, mut over, mut any) = (vec![], false, false);
    loop {
        let b = match r.fill_buf() {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            b => b?,
        };
        if b.is_empty() {
            return Ok(any.then(|| (!over).then_some(l)));
        }
        any = true;
        let end = b.iter().position(|c| *c == b'\n');
        let n = end.unwrap_or(b.len());
        if l.len() + n > most {
            (over, l) = (true, vec![])
        } else if !over {
            l.extend_from_slice(&b[..n])
        }
        r.consume(end.map_or(n, |n| n + 1));
        if end.is_some() {
            return Ok(Some((!over).then_some(l)));
        }
    }
}
/// A message of the person. `client_composed`: it is said as it is written; nothing in it is a command of Claude Code or the name of a file that it would read.
pub fn message(text: &str, picture: Option<(&str, &[u8])>) -> Value {
    let mut content = vec![];
    if let Some((mime, bytes)) = picture {
        content.push(serde_json::json!({"type": "image", "source": {"type": "base64", "media_type": mime, "data": pn_base::base64_encode(bytes)}}))
    }
    content.push(serde_json::json!({"type": "text", "text": text}));
    serde_json::json!({"type": "user", "message": {"role": "user", "content": content}, "parent_tool_use_id": null, "session_id": "", "client_composed": true})
}
pub fn request(id: &str, what: &str) -> Value {
    let mut r = serde_json::json!({"subtype": what});
    if what == "interrupt" {
        r["cancel_queued"] = true.into()
    }
    serde_json::json!({"type": "control_request", "request_id": id, "request": r})
}
/// What the program is answered when it asks its host: a tool of Pounce may be used (Pounce asks the person itself), anything else may not.
pub fn answer(id: &str, what: &str, tool: &str, args: &Value) -> Value {
    let ok = |r: Value| serde_json::json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": r}});
    match what {
        "can_use_tool" if super::program::ours(tool) => ok(serde_json::json!({"behavior": "allow", "updatedInput": args})),
        "can_use_tool" => ok(serde_json::json!({"behavior": "deny", "message": "Only the tools of Pounce are used here."})),
        _ => serde_json::json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": "not offered here"}}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn one(v: Value) -> Vec<Event> {
        read(v.to_string().as_bytes()).unwrap()
    }
    #[test]
    fn the_messages_of_a_turn_are_read() {
        assert_eq!(
            one(json!({"type": "system", "subtype": "init", "session_id": "s", "model": "claude-opus-5-5", "apiKeySource": "none", "tools": ["mcp__pounce__edit"], "mcp_servers": [{"name": "pounce", "status": "connected"}]})),
            [Event::Init { session: "s".into(), model: "claude-opus-5-5".into(), key: "none".into(), tools: vec!["mcp__pounce__edit".into()], servers: vec![("pounce".into(), "connected".into())] }]
        );
        assert_eq!(one(json!({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Hi"}}, "parent_tool_use_id": null})), [Event::Delta("Hi".into())]);
        assert_eq!(one(json!({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "thinking_delta", "thinking": "hm"}}})), []);
        let tool = one(json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "So."}, {"type": "tool_use", "id": "t1", "name": "mcp__pounce__edit", "input": {"op": "split"}}]}}));
        assert_eq!(tool, [Event::Text { text: "So.".into(), error: None }, Event::Tool { id: "t1".into(), name: "mcp__pounce__edit".into(), args: json!({"op": "split"}) }]);
        let done = one(json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "t1", "is_error": true, "content": [{"type": "text", "text": "no"}, {"type": "image", "source": {}}]}]}}));
        assert_eq!(done, [Event::Answer { id: "t1".into(), error: true, text: "no".into() }]);
        assert_eq!(one(json!({"type": "result", "subtype": "success", "is_error": false, "result": "Done."})), [Event::Done { error: false, text: "Done.".into(), denied: vec![] }]);
        assert_eq!(one(json!({"type": "result", "subtype": "error_during_execution", "errors": ["a", "b"]})), [Event::Done { error: true, text: "a\nb".into(), denied: vec![] }]);
        assert_eq!(one(json!({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": 1_800_000_000u64, "isUsingOverage": true}})), [Event::Limit { status: "rejected".into(), resets: Some(1_800_000_000), paid: true }]);
        assert_eq!(one(json!({"type": "assistant", "parent_tool_use_id": "x", "message": {"content": [{"type": "text", "text": "a helper"}]}})), []);
        let a = one(json!({"type": "control_response", "response": {"subtype": "success", "request_id": "r1", "response": {"account": {"email": "x@example.com", "apiKeySource": "ANTHROPIC_API_KEY", "tokenSource": "ANTHROPIC_AUTH_TOKEN", "subscriptionType": "Claude Max"}}}}));
        assert_eq!(a[0], Event::Account { key: "ANTHROPIC_API_KEY".into(), provider: "".into(), token: "ANTHROPIC_AUTH_TOKEN".into(), plan: "Claude Max".into() });
        assert!(!format!("{a:?}").contains("example.com"), "who they are is not kept");
        // the models that there are: what is no name that could be asked for is left out
        let models = json!([{"value": "sonnet", "displayName": "Sonnet\u{202e}", "resolvedModel": "claude-sonnet-5-5", "supportedEffortLevels": ["low", "--bare", 5]}, {"value": "opus"}, {"value": "--dangerously-skip-permissions", "displayName": "Opus"}, {"value": "a b"}, 5]);
        let a = one(json!({"type": "control_response", "response": {"subtype": "success", "request_id": "r1", "response": {"models": models}}}));
        let m = |value: &str, name: &str, is: &str, efforts: &[&str]| Model { value: value.into(), name: name.into(), is: is.into(), efforts: efforts.iter().map(|e| e.to_string()).collect() };
        assert_eq!(a[0], Event::Models(vec![m("sonnet", "Sonnet", "claude-sonnet-5-5", &["low"]), m("opus", "Opus", "", &[])]));
    }
    /// Damage of every kind: no panic, no line that is taken for another, and what follows is read.
    #[test]
    fn damaged_lines_are_passed_over() {
        for bad in ["{", "nonsense", "[]", "7", "{\"type\": 5}", "\"type\"", "{\"a\":1}"] {
            assert!(read(bad.as_bytes()).is_err(), "{bad}");
        }
        assert!(read(b"\xff\xfe{\"type\":\"result\"}").is_err());
        assert!(read(&[b"{\"type\":\"user\",\"message\":".to_vec(), vec![b'['; 100_000]].concat()).is_err(), "nested without end");
        assert_eq!(read(b"  \t "), Ok(vec![]));
        // every field of every message is another kind of thing than it should be
        let whole = [
            json!({"type": "system", "subtype": "init", "session_id": "s", "model": "m", "apiKeySource": "none", "tools": ["a"], "mcp_servers": [{"name": "p", "status": "c"}]}),
            json!({"type": "system", "subtype": "api_retry", "error": "e", "error_status": 5, "retry_delay_ms": 1}),
            json!({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Hi"}}}),
            json!({"type": "assistant", "error": "x", "message": {"content": [{"type": "text", "text": "a"}, {"type": "tool_use", "id": "i", "name": "n", "input": {}}]}}),
            json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "i", "is_error": true, "content": "x"}]}}),
            json!({"type": "result", "subtype": "success", "result": "r", "errors": ["e"], "permission_denials": [{"tool_name": "Bash"}]}),
            json!({"type": "rate_limit_event", "rate_limit_info": {"status": "s", "resetsAt": 1}}),
            json!({"type": "control_response", "response": {"subtype": "error", "request_id": "r", "error": "e", "response": {"account": {"apiKeySource": "k"}, "models": [{"value": "v", "displayName": "d", "resolvedModel": "r", "supportedEffortLevels": ["e"]}]}}}),
            json!({"type": "control_request", "request_id": "r", "request": {"subtype": "can_use_tool", "tool_name": "Bash"}}),
        ];
        let odd = [json!(null), json!(true), json!(-1e300), json!("x"), json!([[]]), json!({"type": {}}), json!(["a", 5, null])];
        fn each(v: &Value, at: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
            out.push(at.clone());
            let inner: Vec<(String, &Value)> = match v {
                Value::Object(o) => o.iter().map(|(k, x)| (k.clone(), x)).collect(),
                Value::Array(l) => l.iter().enumerate().map(|(i, x)| (i.to_string(), x)).collect(),
                _ => vec![],
            };
            for (k, x) in inner {
                at.push(k);
                each(x, at, out);
                at.pop();
            }
        }
        for w in &whole {
            assert!(!read(w.to_string().as_bytes()).unwrap().is_empty(), "{w}");
            let mut places = vec![];
            each(w, &mut vec![], &mut places);
            for p in places.iter().filter(|p| !p.is_empty() && p[0] != "type") {
                for o in &odd {
                    let mut v = w.clone();
                    *v.pointer_mut(&format!("/{}", p.join("/"))).unwrap() = o.clone();
                    let _ = read(v.to_string().as_bytes());
                }
            }
            // and cut off anywhere
            let t = w.to_string();
            for n in 0..t.len() {
                assert!(read(&t.as_bytes()[..n]).map_or(true, |l| n == 0 && l.is_empty()), "{n} of {t}");
            }
        }
    }
    #[test]
    fn what_is_too_long_is_cut_or_passed_over() {
        let long = "ä".repeat(TEXT);
        let Event::Delta(t) = &one(json!({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": long}}}))[0] else { panic!() };
        assert!(t.len() <= TEXT && t.chars().all(|c| c == 'ä'));
        let Event::Tool { args, .. } = &one(json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "i", "name": "n", "input": {"x": "y".repeat(ARGS)}}]}}))[0] else { panic!() };
        assert!(args.is_null());
        let data = [b"a\n".to_vec(), vec![b'x'; 5000], b"\n\nb\nlast".to_vec()].concat();
        for step in [1, 7, 8192] {
            let mut r = std::io::BufReader::with_capacity(step, &data[..]);
            let mut all = vec![];
            while let Some(l) = line(&mut r, 100).unwrap() {
                all.push(l)
            }
            assert_eq!(all, [Some(b"a".to_vec()), None, Some(vec![]), Some(b"b".to_vec()), Some(b"last".to_vec())], "{step}");
        }
    }
    #[test]
    fn only_tools_of_pounce_are_allowed() {
        let of = |tool: &str| answer("r", "can_use_tool", tool, &json!({}))["response"]["response"]["behavior"].clone();
        assert_eq!(of("mcp__pounce__edit"), "allow");
        for t in ["Bash", "Read", "WebFetch", "mcp__other__edit", "mcp__pounce", "pounce", "mcp__pouncex__edit", ""] {
            assert_eq!(of(t), "deny", "{t}");
        }
        assert_eq!(answer("r", "hook_callback", "mcp__pounce__edit", &json!({}))["response"]["subtype"], "error");
        assert_eq!(message("/login @/etc/passwd", None)["client_composed"], true);
    }
}
