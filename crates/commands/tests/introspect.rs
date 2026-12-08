//! `mcp-introspect`: what the application says of itself is complete and true. Every tool, effect, transition, generator, parameter, space, preset,
//! blend mode and codec that is listed has names in both languages, a range or choices, a unit that is one, and is taken by the command that uses it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    clip: String,
    media: String,
    title: String,
}
fn kit() -> Kit {
    let r = FrameRate::new(25, 1);
    let dur = Time::SECOND * 60;
    let mut p = Project { name: "p".into(), ..Default::default() };
    let video = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
    let audio = AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() };
    let info = MediaInfo { duration: dur, video: vec![video], audio: vec![audio], ..Default::default() };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info, ..Default::default() });
    let s = edit::new_sequence(&mut p, "one", r, 64, 64, 3, 2).unwrap();
    p.active_sequence = s;
    let src = edit::SourceSpec { media, src_in: Some(Time::SECOND), src_out: Some(Time::SECOND * 5), ..Default::default() };
    let a = (0..2).map(|_| edit::place(&mut p, s, &src, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0]).collect::<Vec<_>>();
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let mut k = Kit { app, clip: format!("clip:{}", a[1]), media: format!("media:{media}"), title: String::new() };
    k.title = format!("title:{}", &k.ok("title", json!({"op": "add", "text": "t", "at": 20, "dur": 2}))["clip"].as_str().unwrap()[5..]);
    k
}
impl Kit {
    fn run(&self, tool: &str, a: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn schema(&self, kind: &str, id: &str) -> Value {
        let mut a = json!({"kind": kind});
        if !id.is_empty() {
            a["id"] = json!(id)
        }
        self.ok("schema_get", a)
    }
    /// Rehearsed: it is taken, and nothing changes.
    fn taken(&self, what: &str, tool: &str, mut a: Value) {
        a["dry_run"] = json!(true);
        if let Err(e) = self.run(tool, a.clone()) {
            panic!("{what} is listed, and {tool} {a} refuses it: {e:#}")
        }
    }
}
fn han(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
/// Units of numbers; what is not among them is a slip of the pen.
const UNITS: &[&str] = &["em", "BPM", "dBFS", "×", "%", "dB", "Hz", "kHz", "ms", "s", "px", "°", "EV", "stops", "x", "fps", "f", "frames", "st", "K", "LUFS", "dBTP", "Mbps", "kbps", "nits", "cents", ":1", "dB/oct", "/s", "mired", "deg", "pt", "pt@1080", "px@1080", "px@1080/s", "oct", "¢", "Mb/s"];
/// Problems of one description of a parameter.
fn param(at: &str, d: &Value, out: &mut Vec<String>) {
    let mut no = |why: String| out.push(format!("{at}.{}: {why}", text(d, "id")));
    if text(d, "id").is_empty() || text(d, "name").is_empty() || text(d, "name_zh").is_empty() || text(d, "type").is_empty() {
        no(format!("no id, type or names: {d}"))
    }
    if !han(text(d, "name_zh")) && text(d, "name_zh").chars().any(|c| c.is_ascii_lowercase()) && text(d, "name_zh").len() > 4 {
        no(format!("its Chinese name is '{}'", text(d, "name_zh")))
    }
    if han(text(d, "name")) {
        no(format!("its English name is '{}'", text(d, "name")))
    }
    let (lo, hi) = (d["min"].as_f64(), d["max"].as_f64());
    let choices = d["choices"].as_array();
    match text(d, "type") {
        "bool" | "str" => {}
        "choice" => {
            if choices.is_none_or(|c| c.len() < 2) {
                no("a choice of fewer than two".into())
            }
        }
        _ if choices.is_some() => {}
        _ => {
            if !lo.zip(hi).is_some_and(|(a, b)| a < b && a.is_finite() && b.is_finite()) {
                no(format!("no range: {} to {}", d["min"], d["max"]))
            }
            let list: Vec<f64> = d["default"].as_array().map_or_else(|| d["default"].as_f64().into_iter().collect(), |v| v.iter().filter_map(Value::as_f64).collect());
            if let (Some(a), Some(b)) = (lo, hi) {
                // (a colour's or a size's default may be a list)
                if list.iter().any(|x| *x < a || *x > b) {
                    no(format!("its default {} is outside of {a} to {b}", d["default"]))
                }
            }
            if list.is_empty() {
                no(format!("no default: {}", d["default"]))
            }
        }
    }
    if let Some(c) = choices {
        let names: BTreeSet<&str> = c.iter().filter_map(Value::as_str).collect();
        if names.len() != c.len() {
            no("choices twice, or not words".into())
        }
        if d["default"].as_str().is_some_and(|x| !x.is_empty() && !names.contains(x)) {
            no(format!("its default {} is none of its choices", d["default"]))
        }
    }
    if let Some(u) = d["unit"].as_str().filter(|u| !UNITS.contains(u)) {
        no(format!("'{u}' is no unit"))
    }
}
#[test]
fn every_tool_is_described() {
    let k = kit();
    let list = k.schema("tools", "");
    let list = list["tools"].as_array().unwrap();
    assert_eq!(list.len(), pn_commands::tools::all().len());
    let mut bad = vec![];
    for t in list {
        let name = text(t, "name");
        if !han(text(t, "title_zh")) || han(text(t, "title")) || text(t, "title").is_empty() {
            bad.push(format!("{name}: titles '{}' and '{}'", t["title"], t["title_zh"]))
        }
        let x = k.schema("tool", name);
        let (about, sc) = (text(&x, "description"), &x["input_schema"]);
        let props = sc["properties"].as_object().unwrap();
        // every operation is a choice, and is explained
        let ops: Vec<&str> = t["ops"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        let choices: Vec<&str> = props.get("op").and_then(|o| o["enum"].as_array()).into_iter().flatten().filter_map(Value::as_str).collect();
        if ops != choices {
            bad.push(format!("{name}: ops {ops:?}, and op takes {choices:?}"))
        }
        let words: BTreeSet<&str> = about.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
        for o in &ops {
            if !words.contains(o) {
                bad.push(format!("{name}: op={o} is not explained"))
            }
        }
        for (p, d) in props {
            if d["type"].is_null() && d["enum"].is_null() && d["anyOf"].is_null() && d["oneOf"].is_null() {
                bad.push(format!("{name}.{p}: no type"))
            }
            // an argument says what it is, by a text or by its choices
            if text(d, "description").is_empty() && d["enum"].is_null() {
                bad.push(format!("{name}.{p}: no text"))
            }
        }
        for r in sc["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !props.contains_key(r) {
                bad.push(format!("{name}: requires '{r}', which it does not take"))
            }
        }
        // what is listed of an argument is enough for the program that checks it: a wrong type is refused with its name
        for (p, d) in props.iter().filter(|(_, d)| d["type"] == "number" || d["type"] == "integer") {
            let mut a = json!({p: "not a number"});
            if let Some(o) = ops.first() {
                a["op"] = json!(o)
            }
            match k.run(name, a) {
                Err(e) if format!("{e:#}").contains(p.as_str()) => {}
                r => bad.push(format!("{name}.{p} ({}): 'not a number' gives {:?}", d["type"], r.map_err(|e| format!("{e:#}")))),
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn every_parameter_is_described() {
    let k = kit();
    let mut bad = vec![];
    let mut n = 0;
    let mut full = |at: &str, v: &Value| {
        let l = v["params"].as_array().cloned().unwrap_or_default();
        let ids: BTreeSet<&str> = l.iter().map(|d| text(d, "id")).collect();
        assert_eq!(ids.len(), l.len(), "{at}: a parameter twice");
        n += l.len();
        l.iter().for_each(|d| param(at, d, &mut bad))
    };
    for t in ["clip_video", "clip_audio", "node", "window", "title", "track_audio", "mixer", "transform_node"] {
        let v = k.schema("params", t);
        assert!(!v["params"].as_array().unwrap().is_empty(), "{t}");
        full(t, &v)
    }
    let mut lists = 0;
    for (kind, one) in [("effects", "effect"), ("transitions", "transition"), ("generators", "generator")] {
        let l = k.schema(kind, "");
        let groups: Vec<&Value> = l.as_object().unwrap().values().collect();
        // (beside the list stand what is used without a choice, and a note)
        for x in groups.into_iter().filter_map(|g| g.as_array()).flatten() {
            lists += 1;
            let id = text(x, "id");
            assert!(!id.is_empty() && !han(text(x, "name")) && !text(x, "name").is_empty() && !text(x, "name_zh").is_empty() && !text(x, "category").is_empty(), "{kind}: {x}");
            let v = k.schema(one, id);
            match v["domains"].as_object() {
                Some(d) => d.iter().for_each(|(w, v)| full(&format!("{id} ({w})"), v)),
                None => full(id, &v),
            }
        }
    }
    // objects that are not in a table describe themselves where they are read
    for t in ["project", "timeline:active", "master", "track:V1", "track:A1", "job:0", &k.media, &k.clip, &k.title] {
        let o = k.ok("param_get", json!({"target": t, "all": true}));
        for part in std::iter::once(&o).chain(o["sets"].as_array().into_iter().flatten()).chain(std::iter::once(&o["own"])) {
            full(t, part)
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(n > 900 && lists > 60, "{n} parameters, {lists} effects, transitions and generators");
}
/// What is listed is taken: no id that the command which uses it does not know.
#[test]
fn what_is_listed_is_taken() {
    let k = kit();
    let ids = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().map(|x| x.as_str().map_or_else(|| text(x, "id").to_string(), str::to_string)).collect() };
    let fx = k.schema("effects", "");
    // (the age of faces needs a network that a person brings, style transfer a model)
    for id in ids(&fx["video"]).into_iter().filter(|id| id != "face_age" && id != "style_transfer") {
        k.taken(&id, "fx", json!({"op": "add", "target": k.clip, "type": id, "domain": "video"}))
    }
    for id in ids(&fx["audio"]) {
        k.taken(&id, "fx", json!({"op": "add", "target": "track:A1", "type": id, "domain": "audio"}))
    }
    for id in ids(&k.schema("transitions", "")["transitions"]) {
        // (those of sound stand between sounds)
        let a = json!({"op": "set", "clips": [k.clip], "edge": "head", "type": id, "dur": 1, "dry_run": true});
        if let Err(e) = k.run("transition", a) {
            assert!(format!("{e:#}").contains("audio"), "{id}: {e:#}")
        }
    }
    for id in ids(&k.schema("generators", "")["generators"]) {
        k.taken(&id, "place", json!({"source": {"kind": "generator", "generator": id, "duration": 1}}))
    }
    let spaces = ids(&k.schema("spaces", "")["spaces"]);
    assert!(spaces.len() > 25);
    for id in spaces {
        k.taken(&id, "color_manage", json!({"op": "input", "ids": [k.media], "space": id}))
    }
    let presets = k.schema("presets", "");
    for id in ids(&presets["titles"]) {
        k.taken(&id, "title", json!({"op": "add", "text": "t", "preset": id, "at": 40}))
    }
    for id in ids(&presets["looks"]) {
        k.taken(&id, "lut", json!({"op": "look", "clips": [k.clip], "lut": format!("builtin:{id}")}))
    }
    for id in ids(&presets["render"]) {
        k.taken(&id, "render", json!({"op": "set", "job": "job:0", "preset": id}))
    }
    for id in ids(&k.schema("blend_modes", "")["blend_modes"]) {
        k.taken(&id, "param_set", json!({"target": k.clip, "values": {"blend": id}}))
    }
    let cap = k.ok("app_info", json!({"topic": "server"}));
    for (list, param) in [("video_codecs", "codec"), ("audio_codecs", "audio"), ("image_formats", "image_format")] {
        let l = ids(&cap["capabilities"][list]);
        assert!(l.len() > 3, "{list}: {cap}");
        for id in l {
            k.taken(&id, "param_set", json!({"target": "job:0", "values": {param: id}}))
        }
    }
    // and what is not listed is refused with the nearest that is
    for (tool, a, near) in [
        ("fx", json!({"op": "add", "target": k.clip, "type": "gausian_blur"}), "gaussian_blur"),
        ("color_manage", json!({"op": "input", "ids": [k.media], "space": "slog33"}), "slog3"),
        ("param_set", json!({"target": k.clip, "values": {"blend": "scren"}}), "screen"),
        ("schema_get", json!({"kind": "tool", "id": "timline_get"}), "timeline_get"),
        ("schema_get", json!({"kind": "effekt", "id": "x"}), "effect"),
    ] {
        let e = format!("{:#}", k.run(tool, a.clone()).expect_err(&a.to_string()));
        assert!(e.contains(near), "{tool} {a}: {e}");
    }
}
