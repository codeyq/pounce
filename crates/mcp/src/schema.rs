//! Argument checking against the schema subset of `s`: lenient where the intent is unambiguous, otherwise a message that tells the model what to fix.

use crate::pattern::Pattern;
use crate::util::{nearest, squash};
use serde_json::{Map, Value, json};

const MAX_PROBLEMS: usize = 8;

/// Converts obvious near misses in place (number in a string, `null` for an absent option, one item for a list, enum spelling), fills defaults and lists what is wrong.
pub fn coerce(schema: &Value, args: &mut Value) -> Vec<String> {
    run(schema, args, true)
}
/// Strict check without conversion.
pub fn violations(schema: &Value, v: &Value) -> Vec<String> {
    run(schema, &mut v.clone(), false)
}
/// The text of an `isError` result for bad arguments.
pub fn explain(tool: &str, problems: &[String]) -> String {
    format!(
        "Invalid arguments for {tool}:\n- {}\nFix {} and call {tool} again.",
        problems.join("\n- "),
        if problems.len() == 1 { "this" } else { "these" }
    )
}

fn run(schema: &Value, v: &mut Value, lenient: bool) -> Vec<String> {
    let mut ck = Check { lenient, out: vec![] };
    ck.value(schema, v, "");
    ck.out.truncate(MAX_PROBLEMS);
    ck.out
}
struct Check {
    lenient: bool,
    out: Vec<String>,
}
impl Check {
    fn fail(&mut self, path: &str, msg: impl std::fmt::Display) {
        if self.out.len() <= MAX_PROBLEMS {
            self.out.push(format!("{}: {msg}", if path.is_empty() { "arguments" } else { path }));
        }
    }
    fn value(&mut self, sc: &Value, v: &mut Value, path: &str) {
        if sc == &Value::Bool(false) {
            return self.fail(path, "not allowed");
        }
        let types: Vec<&str> = match &sc["type"] {
            Value::String(t) => vec![t],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        if !types.is_empty() && !types.iter().any(|t| is(t, v)) {
            match types.iter().find_map(|t| convert(t, sc, v)).filter(|_| self.lenient) {
                Some(c) => *v = c,
                None => return self.fail(path, format!("expected {}, got {}.", expected(sc), brief(v))),
            }
        }
        if let Some(c) = v.as_f64().filter(|f| types == ["integer"] && !v.is_i64() && !v.is_u64() && f.fract() == 0.0) {
            *v = json!(c as i64);
        }
        self.choice(sc, v, path);
        self.limits(sc, v, path);
        match v {
            Value::Object(m) => self.object(sc, m, path),
            Value::Array(a) => {
                let items = &sc["items"];
                for (i, x) in a.iter_mut().enumerate().filter(|_| items.is_object()) {
                    self.value(items, x, &format!("{path}[{i}]"));
                }
            }
            _ => {}
        }
    }
    fn choice(&mut self, sc: &Value, v: &mut Value, path: &str) {
        let one = sc.get("const").map(std::slice::from_ref);
        let Some(opts) = sc["enum"].as_array().map(Vec::as_slice).or(one).filter(|o| !o.contains(v)) else { return };
        let word = v.as_str().unwrap_or("");
        let same: Vec<&Value> = opts.iter().filter(|o| o.as_str().is_some_and(|o| !word.is_empty() && squash(o) == squash(word))).collect();
        if let ([c], true) = (&same[..], self.lenient) {
            *v = (*c).clone();
            return;
        }
        let hint = nearest(word, opts.iter().filter_map(Value::as_str)).map(|n| format!(" Did you mean \"{n}\"?")).unwrap_or_default();
        self.fail(path, format!("expected {}, got {}.{hint}", expected(sc), brief(v)));
    }
    fn limits(&mut self, sc: &Value, v: &Value, path: &str) {
        let num = |k: &str| sc[k].as_f64();
        if let Some(x) = v.as_f64() {
            let low = num("minimum").is_some_and(|m| x < m) || num("exclusiveMinimum").is_some_and(|m| x <= m);
            let high = num("maximum").is_some_and(|m| x > m) || num("exclusiveMaximum").is_some_and(|m| x >= m);
            if low || high {
                self.fail(path, format!("expected {}, got {v}.", expected(sc)));
            }
        }
        if let Some(s) = v.as_str() {
            let n = s.chars().count() as f64;
            if num("minLength").is_some_and(|m| n < m) || num("maxLength").is_some_and(|m| n > m) {
                self.fail(path, format!("expected {}, got {n} characters.", expected(sc)));
            }
            if let Some(re) = sc["pattern"].as_str().filter(|re| Pattern::parse(re).is_some_and(|p| !p.matches(s))) {
                let about = sc["description"].as_str().map(|d| format!(" ({d})")).unwrap_or_default();
                self.fail(path, format!("{} does not match the pattern {re}{about}.", brief(v)));
            }
        }
        if let Some(a) = v.as_array() {
            let n = a.len() as f64;
            if num("minItems").is_some_and(|m| n < m) || num("maxItems").is_some_and(|m| n > m) {
                self.fail(path, format!("expected {}, got {n} items.", expected(sc)));
            }
        }
    }
    fn object(&mut self, sc: &Value, m: &mut Map<String, Value>, path: &str) {
        let none = Map::new();
        let props = sc["properties"].as_object().unwrap_or(&none);
        let required: Vec<&str> = sc["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let at = |k: &str| if path.is_empty() { k.to_string() } else { format!("{path}.{k}") };
        if self.lenient {
            m.retain(|k, v| !(v.is_null() && props.get(k).is_some_and(|p| !admits_null(p))));
        }
        for (k, v) in m.iter_mut() {
            match (props.get(k), &sc["additionalProperties"]) {
                (Some(p), _) => self.value(p, v, &at(k)),
                (None, Value::Bool(false)) => {
                    let hint = nearest(k, props.keys().map(String::as_str)).map(|n| format!(" Did you mean \"{n}\"?")).unwrap_or_default();
                    let names: Vec<&str> = props.keys().map(String::as_str).take(24).collect();
                    let valid =
                        if names.is_empty() { "It takes no arguments.".to_string() } else { format!("Valid: {}.", names.join(", ")) };
                    self.fail(&at(k), format!("unknown argument.{hint} {valid}"));
                }
                (None, p @ Value::Object(_)) => self.value(p, v, &at(k)),
                _ => {}
            }
        }
        for k in required.iter().filter(|k| !m.contains_key(**k)) {
            let p = props.get(*k).unwrap_or(&Value::Null);
            let about = p["description"].as_str().map(|d| format!(": {d}")).unwrap_or_else(|| ".".into());
            self.fail(&at(k), format!("missing, required {}{about}", expected(p)));
        }
        for (k, p) in props {
            if let (Some(d), true, false) = (p.get("default"), self.lenient, m.contains_key(k)) {
                m.insert(k.clone(), d.clone());
            }
        }
    }
}

fn admits_null(sc: &Value) -> bool {
    sc["type"] == "null"
        || sc["type"].as_array().is_some_and(|a| a.contains(&json!("null")))
        || sc["enum"].as_array().is_some_and(|a| a.contains(&Value::Null))
}
fn is(t: &str, v: &Value) -> bool {
    match t {
        "string" => v.is_string(),
        "integer" => v.as_f64().is_some_and(|f| f.fract() == 0.0 && f.abs() < 1e18),
        "number" => v.is_number(),
        "boolean" => v.is_boolean(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        "null" => v.is_null(),
        _ => true,
    }
}
/// What a value of the wrong type unambiguously means.
fn convert(t: &str, sc: &Value, v: &Value) -> Option<Value> {
    let text = v.as_str().map(str::trim);
    let parsed = || serde_json::from_str::<Value>(text?).ok();
    let number =
        || text?.parse::<i64>().map(Value::from).ok().or_else(|| text?.parse::<f64>().ok().filter(|f| f.is_finite()).map(Value::from));
    match t {
        "number" | "integer" => number().filter(|n| is(t, n)),
        "boolean" => match text.map(str::to_ascii_lowercase).as_deref() {
            Some("true") => Some(true.into()),
            Some("false") => Some(false.into()),
            _ => None,
        },
        "string" => v.is_number().then(|| v.to_string().into()),
        "object" => parsed().filter(Value::is_object),
        "array" => parsed().filter(Value::is_array).or_else(|| {
            let mut one = v.clone();
            (!v.is_null() && sc["items"].is_object() && run(&sc["items"], &mut one, true).is_empty()).then(|| json!([one]))
        }),
        _ => None,
    }
}
/// "an integer from 160 to 2576", "one of \"jpeg\", \"png\"", "a list of strings".
fn expected(sc: &Value) -> String {
    if let Some(c) = sc.get("const") {
        return c.to_string();
    }
    if let Some(e) = sc["enum"].as_array() {
        return format!("one of {}", e.iter().take(40).map(Value::to_string).collect::<Vec<_>>().join(", "));
    }
    let span = |lo: &str, hi: &str, unit: &str| match (sc[lo].as_f64(), sc[hi].as_f64()) {
        (Some(a), Some(b)) => format!(" from {a} to {b}{unit}"),
        (Some(a), None) => format!(" of at least {a}{unit}"),
        (None, Some(b)) => format!(" of at most {b}{unit}"),
        _ => String::new(),
    };
    match sc["type"].as_str().unwrap_or("a value") {
        "string" => format!("string{}", span("minLength", "maxLength", " characters")),
        t @ ("integer" | "number") => format!("{t}{}", span("minimum", "maximum", "")),
        "boolean" => "true or false".into(),
        "array" => format!(
            "list{} of {}",
            span("minItems", "maxItems", " items"),
            sc["items"]["type"].as_str().map(|t| format!("{t}s")).unwrap_or("values".into())
        ),
        "object" => {
            let keys: Vec<&str> = sc["properties"].as_object().into_iter().flatten().map(|(k, _)| k.as_str()).take(12).collect();
            if keys.is_empty() { "object".into() } else { format!("object with {}", keys.join(", ")) }
        }
        t => t.into(),
    }
}
fn brief(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() <= 60 { s } else { format!("{}…", s.chars().take(60).collect::<String>()) }
}

// ------------------------------------------------------------------ lint
/// Reports constructs outside the subset that every client understands.
pub fn lint(schema: &Value, path: &str, out: &mut Vec<String>) {
    lint_at(schema, path, 0, out)
}
fn lint_at(sc: &Value, path: &str, depth: usize, out: &mut Vec<String>) {
    const KNOWN: [&str; 16] = [
        "type",
        "title",
        "description",
        "enum",
        "properties",
        "required",
        "additionalProperties",
        "items",
        "minItems",
        "maxItems",
        "minimum",
        "maximum",
        "minLength",
        "maxLength",
        "pattern",
        "default",
    ];
    let mut bad = |m: String| out.push(format!("{path}: {m}"));
    let Some(m) = sc.as_object() else { return bad("schema must be an object".into()) };
    for k in m.keys().filter(|k| !KNOWN.contains(&k.as_str())) {
        bad(format!("keyword {k} is not understood by every client"));
    }
    let t = sc["type"].as_str().unwrap_or("");
    if !["object", "array", "string", "integer", "number", "boolean"].contains(&t) {
        bad("type must be one of object, array, string, integer, number, boolean".into());
    }
    if depth > 0 && sc["description"].as_str().is_none_or(str::is_empty) {
        bad("description is missing".into());
    }
    if m.contains_key("enum") && (t != "string" || sc["enum"].as_array().is_none_or(|a| a.is_empty() || !a.iter().all(Value::is_string))) {
        bad("enum must be a list of strings on a string".into());
    }
    if sc["pattern"].as_str().is_some_and(|p| Pattern::parse(p).is_none()) {
        bad("pattern uses unsupported syntax".into());
    }
    if let Some(d) = m.get("default") {
        if !violations(sc, d).is_empty() {
            bad("default does not satisfy its own schema".into());
        }
    }
    if m.contains_key("additionalProperties") && sc["additionalProperties"] != false {
        bad("additionalProperties may only be false or absent".into());
    }
    if depth > 3 {
        bad("nested too deeply".into());
    }
    let none = Map::new();
    let props = sc["properties"].as_object().unwrap_or(&none);
    for r in sc["required"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|r| !props.contains_key(*r)) {
        bad(format!("required property {r} is not declared"));
    }
    if t == "array" && !sc["items"].is_object() {
        bad("items is missing".into());
    }
    for (k, p) in props {
        if k.is_empty() || k.len() > 64 || !k.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)) {
            out.push(format!("{path}: property name {k:?} is not portable"));
        }
        lint_at(p, &format!("{path}.{k}"), depth + 1, out);
    }
    if let Some(i) = sc.get("items") {
        lint_at(i, &format!("{path}[]"), depth + if i["type"] == "object" { 1 } else { 0 }, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::s;

    fn frame() -> Value {
        s::obj()
            .prop("time", s::string("Seconds (\"12.5\") or timecode"))
            .prop("max_edge", s::int("Longest side").range(160, 2576).default(1280))
            .prop("format", s::choice("Image format", &["jpeg", "png"]).default("jpeg"))
            .prop("gain", s::num("Gain"))
            .prop("loop", s::boolean("Loop"))
            .prop("ids", s::list("Clips", s::id("Clip id like c12").pattern("^c[0-9]+$")).max_items(3))
            .prop("crop", s::obj().must("left", s::num("Left edge")).prop("right", s::num("Right edge")).desc("Crop"))
            .req(&["time"])
            .into()
    }
    fn fix(v: Value) -> Value {
        let mut v = v;
        assert_eq!(coerce(&frame(), &mut v), Vec::<String>::new());
        v
    }
    fn err(mut v: Value) -> String {
        coerce(&frame(), &mut v).join(" | ")
    }

    #[test]
    fn lenient_conversions() {
        assert_eq!(fix(json!({"time": "1"})), json!({"time": "1", "max_edge": 1280, "format": "jpeg"}));
        assert_eq!(fix(json!({"time": 12.5, "max_edge": "640", "gain": " 1.5 ", "loop": "True"}))["time"], "12.5");
        let v = fix(json!({"time": "1", "max_edge": 640.0, "format": "PNG", "gain": null, "ids": "c1", "crop": "{\"left\": \"0.5\"}"}));
        assert_eq!(v, json!({"time": "1", "max_edge": 640, "format": "png", "ids": ["c1"], "crop": {"left": 0.5}}));
        assert!(v["max_edge"].is_i64());
        assert_eq!(fix(json!({"time": "1", "ids": "[\"c1\",\"c2\"]"}))["ids"], json!(["c1", "c2"]));
        assert_eq!(fix(json!({"time": 5}))["time"], "5");
    }
    #[test]
    fn messages() {
        let e = err(json!({}));
        assert!(e.contains("time: missing, required string: Seconds"), "{e}");
        let e = err(json!({"tiem": "1", "time": "1"}));
        assert!(e.contains("tiem: unknown argument. Did you mean \"time\"? Valid: time, max_edge, format"), "{e}");
        let e = err(json!({"time": "1", "format": "jpg"}));
        assert!(e.contains("format: expected one of \"jpeg\", \"png\", got \"jpg\". Did you mean \"jpeg\"?"), "{e}");
        let e = err(json!({"time": "1", "max_edge": 99999}));
        assert!(e.contains("max_edge: expected integer from 160 to 2576, got 99999."), "{e}");
        let e = err(json!({"time": "1", "max_edge": "big", "gain": [1], "crop": {"left": true, "top": 1}}));
        assert!(e.contains("max_edge: expected integer from 160 to 2576, got \"big\"."), "{e}");
        assert!(e.contains("gain: expected number, got [1]."), "{e}");
        assert!(e.contains("crop.left: expected number, got true."), "{e}");
        assert!(e.contains("crop.top: unknown argument. Valid: left, right."), "{e}");
        let e = err(json!({"time": "1", "ids": ["c1", "x2"], "crop": {}}));
        assert!(e.contains("ids[1]: \"x2\" does not match the pattern ^c[0-9]+$ (Clip id like c12)."), "{e}");
        assert!(e.contains("crop.left: missing, required number: Left edge"), "{e}");
        let e = err(json!({"time": "1", "ids": ["c1", "c2", "c3", "c4"], "loop": "maybe"}));
        assert!(e.contains("ids: expected list of at most 3 items of strings, got 4 items."), "{e}");
        assert!(e.contains("loop: expected true or false, got \"maybe\"."), "{e}");
        let e = err(json!({"time": ""})) + &err(json!({"time": null}));
        assert!(e.contains("time: missing"), "{e}");
        let many: Map<String, Value> = (0..50).map(|i| (format!("k{i}"), json!(1))).collect();
        let mut v = Value::Object(many);
        assert_eq!(coerce(&frame(), &mut v).len(), MAX_PROBLEMS);
        assert!(explain("frame_render", &["a".into()]).contains("Fix this and call frame_render again."));
        let e = coerce(&s::obj().into(), &mut json!({"x": 1}));
        assert_eq!(e, ["x: unknown argument. It takes no arguments."]);
    }
    #[test]
    fn strict() {
        let sc: Value = s::obj().open().must("n", s::int("N")).into();
        assert!(violations(&sc, &json!({"n": 1, "more": 2})).is_empty());
        assert_eq!(violations(&sc, &json!({"n": "1"})).len(), 1);
        assert_eq!(violations(&sc, &json!([])).len(), 1);
        // Raw schemas with keywords outside the subset are checked as far as the subset goes.
        assert!(violations(&json!({"type": ["string", "null"], "$ref": "#/x"}), &Value::Null).is_empty());
        assert!(violations(&json!(true), &json!(1)).is_empty());
        assert_eq!(violations(&json!({"const": 5}), &json!(6)).len(), 1);
    }
    #[test]
    fn linting() {
        let mut out = vec![];
        lint(&frame(), "t", &mut out);
        assert_eq!(out, Vec::<String>::new());
        let bad = json!({"type": "object", "$defs": {}, "required": ["z"], "additionalProperties": {}, "properties": {
            "a b": {"type": "string", "description": "x"}, "c": {"type": ["string", "null"], "description": "x"}, "d": {"type": "array", "description": "x"},
            "e": {"type": "integer", "default": "x", "description": "x"}, "f": {"type": "string"}, "g": {"type": "integer", "enum": [1], "description": "x"},
            "h": {"type": "string", "pattern": "(?=x)", "description": "x"}, "i": {}}});
        lint(&bad, "t", &mut out);
        for want in [
            "keyword $defs",
            "property z",
            "additionalProperties",
            "\"a b\"",
            "t.c: type",
            "t.d: items",
            "t.e: default",
            "t.f: description",
            "t.g: enum",
            "t.h: pattern",
            "t.i: type",
        ] {
            assert!(out.iter().any(|o| o.contains(want)), "{want} not in {out:?}");
        }
    }
    #[test]
    fn builder_order() {
        let a: Value = s::obj().req(&["b"]).prop("b", s::int("B").max(5).min(1)).into();
        assert_eq!(
            a.to_string(),
            r#"{"type":"object","properties":{"b":{"type":"integer","description":"B","minimum":1,"maximum":5}},"required":["b"],"additionalProperties":false}"#
        );
    }
}
