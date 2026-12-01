//! Tool results: content items, and their conversion for a given client and revision (mcp-spec.md 1.4, 6.8, 6.9, 14).

use crate::proto::{Client, Config, Rev};
use crate::registry::Tool;
use crate::schema;
use pn_base::base64_encode;
use serde_json::{Map, Value, json};
use std::path::Path;

/// One content item with optional annotations.
#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    pub body: Body,
    pub annotations: Map<String, Value>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Text(String),
    Image { data: Vec<u8>, mime: String },
    Audio { data: Vec<u8>, mime: String },
    Link { uri: String, name: String, title: String, description: String, mime: String, size: Option<u64> },
    Resource(ResourceBody),
}
/// Contents of a resource, text or binary.
#[derive(Clone, Debug, PartialEq)]
pub struct ResourceBody {
    pub uri: String,
    pub mime: String,
    pub data: Data,
    pub meta: Map<String, Value>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Text(String),
    Blob(Vec<u8>),
}
impl ResourceBody {
    pub fn text(uri: impl Into<String>, mime: impl Into<String>, text: impl Into<String>) -> Self {
        ResourceBody { uri: uri.into(), mime: mime.into(), data: Data::Text(text.into()), meta: Map::new() }
    }
    pub fn blob(uri: impl Into<String>, mime: impl Into<String>, data: Vec<u8>) -> Self {
        ResourceBody { uri: uri.into(), mime: mime.into(), data: Data::Blob(data), meta: Map::new() }
    }
    pub fn json(uri: impl Into<String>, v: &Value) -> Self {
        Self::text(uri, "application/json", v.to_string())
    }
    pub fn meta(mut self, k: &str, v: Value) -> Self {
        self.meta.insert(k.into(), v);
        self
    }
    pub(crate) fn to_json(&self) -> Value {
        let mut m = json!({"uri": self.uri, "mimeType": self.mime});
        match &self.data {
            Data::Text(t) => m["text"] = t.as_str().into(),
            Data::Blob(b) => m["blob"] = base64_encode(b).into(),
        }
        if !self.meta.is_empty() {
            m["_meta"] = self.meta.clone().into();
        }
        m
    }
}
impl Content {
    fn new(body: Body) -> Content {
        Content { body, annotations: Map::new() }
    }
    pub fn text(t: impl Into<String>) -> Content {
        Content::new(Body::Text(t.into()))
    }
    /// JPEG or PNG bytes. Keep the long edge at or below 1280 px and the size near 100 KB (mcp-spec.md 14.2).
    pub fn image(data: Vec<u8>, mime: impl Into<String>) -> Content {
        Content::new(Body::Image { data, mime: mime.into() })
    }
    pub fn audio(data: Vec<u8>, mime: impl Into<String>) -> Content {
        Content::new(Body::Audio { data, mime: mime.into() })
    }
    pub fn resource(r: ResourceBody) -> Content {
        Content::new(Body::Resource(r))
    }
    pub fn link(uri: impl Into<String>, name: impl Into<String>, mime: impl Into<String>) -> Content {
        Content::new(Body::Link {
            uri: uri.into(),
            name: name.into(),
            title: String::new(),
            description: String::new(),
            mime: mime.into(),
            size: None,
        })
    }
    /// Link to a file on disk. Mention the path in text too: not every client opens links.
    pub fn file(path: &Path, mime: &str, about: &str) -> Content {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (title, description, size) = (String::new(), about.to_string(), std::fs::metadata(path).ok().map(|m| m.len()));
        Content::new(Body::Link { uri: file_uri(path), name, title, description, mime: mime.into(), size })
    }
    pub fn annotate(mut self, key: &str, v: impl Into<Value>) -> Content {
        self.annotations.insert(key.into(), v.into());
        self
    }
    /// "user" and/or "assistant". Advisory: do not use it to hide anything from the model.
    pub fn audience(self, who: &[&str]) -> Content {
        self.annotate("audience", who.to_vec())
    }
    pub fn priority(self, p: f64) -> Content {
        self.annotate("priority", p)
    }
    /// Rough size on the wire.
    fn weight(&self) -> usize {
        match &self.body {
            Body::Text(t) => t.len(),
            Body::Image { data, .. } | Body::Audio { data, .. } => data.len() * 4 / 3,
            Body::Link { .. } => 1000,
            Body::Resource(ResourceBody { data: Data::Text(t), .. }) => t.len() * 2,
            Body::Resource(ResourceBody { data: Data::Blob(b), .. }) => b.len() * 4 / 3,
        }
    }
    pub(crate) fn to_json(&self, rev: Rev) -> Value {
        let mut m = match &self.body {
            Body::Text(t) => json!({"type": "text", "text": t}),
            Body::Image { data, mime } => json!({"type": "image", "data": base64_encode(data), "mimeType": mime}),
            Body::Audio { data, mime } if rev < Rev::V2025_03_26 => {
                json!({"type": "text", "text": format!("[audio {mime}, {} bytes, not supported by this client]", data.len())})
            }
            Body::Audio { data, mime } => json!({"type": "audio", "data": base64_encode(data), "mimeType": mime}),
            Body::Link { uri, name, .. } if rev < Rev::V2025_06_18 => json!({"type": "text", "text": format!("{name} ({uri})")}),
            Body::Link { uri, name, title, description, mime, size } => {
                let mut m = json!({"type": "resource_link", "uri": uri, "name": name});
                for (k, v) in [("title", title), ("description", description), ("mimeType", mime)].into_iter().filter(|x| !x.1.is_empty()) {
                    m[k] = v.as_str().into();
                }
                if let Some(n) = size {
                    m["size"] = (*n).into();
                }
                m
            }
            Body::Resource(r) => json!({"type": "resource", "resource": r.to_json()}),
        };
        if !self.annotations.is_empty() {
            m["annotations"] = self.annotations.clone().into();
        }
        m
    }
}
pub fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let enc = |b: &u8| if b.is_ascii_alphanumeric() || b"/-._~".contains(b) { (*b as char).to_string() } else { format!("%{b:02X}") };
    format!("file://{}", path.as_os_str().as_bytes().iter().map(enc).collect::<String>())
}

/// What a tool returns: text and images, or structured data (which the layer repeats as text), never half of the information in each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolOutput {
    pub content: Vec<Content>,
    pub structured: Option<Value>,
    pub is_error: bool,
    pub meta: Map<String, Value>,
    /// The call only read, whatever its tool can do: it may be repeated.
    pub reads: bool,
    /// Answer with this job as a task.
    pub(crate) task: Option<String>,
}
impl ToolOutput {
    pub fn text(t: impl Into<String>) -> Self {
        Content::text(t).into()
    }
    pub fn json(v: impl Into<Value>) -> Self {
        ToolOutput { structured: Some(v.into()), ..Default::default() }
    }
    pub fn image(data: Vec<u8>, mime: impl Into<String>) -> Self {
        Content::image(data, mime).into()
    }
    /// A failure the model can act on: what was wrong, the valid range or values, the next call to make.
    pub fn error(t: impl Into<String>) -> Self {
        ToolOutput { is_error: true, ..Self::text(t) }
    }
    pub fn and(mut self, c: Content) -> Self {
        self.content.push(c);
        self
    }
    pub fn and_text(self, t: impl Into<String>) -> Self {
        self.and(Content::text(t))
    }
    pub fn and_json(mut self, v: impl Into<Value>) -> Self {
        self.structured = Some(v.into());
        self
    }
    pub fn meta(mut self, k: &str, v: Value) -> Self {
        self.meta.insert(k.into(), v);
        self
    }
    fn image_tokens(&self) -> usize {
        self.content.iter().map(|c| if let Body::Image { data, .. } = &c.body { image_tokens(data) } else { 0 }).sum()
    }
    /// All text items, one per line.
    pub fn all_text(&self) -> String {
        let texts: Vec<&str> =
            self.content.iter().filter_map(|c| if let Body::Text(t) = &c.body { Some(t.as_str()) } else { None }).collect();
        texts.join("\n")
    }
}
impl From<Content> for ToolOutput {
    fn from(c: Content) -> Self {
        ToolOutput { content: vec![c], ..Default::default() }
    }
}
impl From<Vec<Content>> for ToolOutput {
    fn from(content: Vec<Content>) -> Self {
        ToolOutput { content, ..Default::default() }
    }
}
impl From<Value> for ToolOutput {
    fn from(v: Value) -> Self {
        ToolOutput::json(v)
    }
}
impl From<String> for ToolOutput {
    fn from(t: String) -> Self {
        ToolOutput::text(t)
    }
}
impl From<&str> for ToolOutput {
    fn from(t: &str) -> Self {
        ToolOutput::text(t)
    }
}

// ------------------------------------------------------------------ conversion
/// Pessimistic token estimate: digits and punctuation of JSON take about 2.5 characters, CJK about one.
fn tokens(s: &str) -> usize {
    let wide = s.chars().filter(|c| !c.is_ascii()).count();
    (s.len() - s.chars().filter(|c| !c.is_ascii()).map(char::len_utf8).sum::<usize>()) * 2 / 5 + wide * 11 / 10
}
fn head(s: &str, chars: usize) -> &str {
    s.char_indices().nth(chars).map_or(s, |(i, _)| &s[..i])
}
/// Keeps the beginning, cut at a line end when one is near.
fn cut(s: &str, chars: usize) -> &str {
    let h = head(s, chars);
    if h.len() == s.len() {
        return s;
    }
    h.rfind('\n').filter(|i| *i + 2000 > h.len() && *i > h.len() / 2).map_or(h, |i| &h[..i])
}
/// Error texts keep the first and the last part.
fn middle_out(s: &str, chars: usize) -> String {
    let n = s.chars().count();
    if n <= chars {
        return s.to_string();
    }
    let (a, b) = (chars * 2 / 3, chars / 3);
    let tail: String = s.chars().skip(n - b).collect();
    format!("{}\n[… {} characters omitted …]\n{tail}", head(s, a), n - a - b)
}
fn kilo(n: usize) -> String {
    if n >= 1_000_000 { format!("{:.1} MB", n as f64 / 1e6) } else { format!("{} KB", n.div_ceil(1000)) }
}

/// Pixel size of a PNG or JPEG.
fn image_size(d: &[u8]) -> Option<(usize, usize)> {
    let be = |i: usize, n: usize| d.get(i..i + n).map(|b| b.iter().fold(0, |v, x| v << 8 | *x as usize));
    if d.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((be(16, 4)?, be(20, 4)?));
    }
    let mut i = if d.starts_with(&[0xff, 0xd8]) { 2 } else { return None };
    loop {
        match be(i, 2)? {
            0xffc4 | 0xffc8 | 0xffcc => {}
            0xffc0..=0xffcf => return Some((be(i + 7, 2)?, be(i + 5, 2)?)),
            0xff01..=0xfffe => {}
            _ => return None,
        }
        i += 2 + be(i + 2, 2)?;
    }
}
/// Tokens of an image, which the API scales down to 4,784 at most.
fn image_tokens(d: &[u8]) -> usize {
    image_size(d).map_or(1600, |(w, h)| w.div_ceil(28).saturating_mul(h.div_ceil(28)).min(4784))
}

/// What is left of a client's limits.
struct Budget {
    chars: usize,
    tokens: usize,
}
impl Budget {
    fn of(out: &ToolOutput, tool: &Tool, client: &Client, cfg: &Config) -> Budget {
        let l = cfg.limits_for(&client.name);
        // A tool that declares its own limit is measured in characters only, as Claude Code does.
        match tool.meta.get("anthropic/maxResultSizeChars").and_then(Value::as_u64) {
            Some(n) => Budget { chars: (n as usize).min(l.max_chars), tokens: usize::MAX },
            None => Budget { chars: l.chars, tokens: l.tokens.saturating_sub(out.image_tokens()) },
        }
    }
    /// How many characters of `s` fit.
    fn room(&self, s: &str) -> usize {
        let (n, t) = (s.chars().count(), tokens(s));
        if t <= self.tokens { n.min(self.chars) } else { (n as u128 * self.tokens as u128 / t as u128) as usize }.min(self.chars)
    }
    fn spend(&mut self, s: &str) {
        self.chars = self.chars.saturating_sub(s.chars().count());
        self.tokens = self.tokens.saturating_sub(tokens(s));
    }
}

/// The `CallToolResult` body of `out` for one client, within its limits.
pub(crate) fn tool_result(mut out: ToolOutput, tool: &Tool, client: &Client, cfg: &Config) -> Map<String, Value> {
    if !out.is_error {
        merge_text(&mut out);
        if let Some(e) = schema_fault(&out, tool).or_else(|| oversize(&out, tool, client, cfg)) {
            out = e;
        }
    }
    let mut structured = out.structured.take();
    if out.is_error {
        let text = middle_out(&out.all_text(), cfg.error_chars);
        // what a program reads of a refusal, beside its words
        if structured.is_none() {
            structured = (cfg.refusal)(&tool.name, &text)
        }
        out.content = vec![Content::text(if text.is_empty() { "The tool failed without a message.".into() } else { text })];
    } else {
        fit_text(&mut out, tool, client, cfg);
        if let Some(v) = &structured {
            out.content.push(Content::text(v.to_string()));
        }
        if out.content.is_empty() {
            out.content.push(Content::text("Done."));
        }
        fit_line(&mut out, structured.as_ref().map_or(0, |v| v.to_string().len()), cfg);
    }
    let content: Vec<Value> = out.content.iter().map(|c| c.to_json(client.rev)).collect();
    let mut r = Map::from_iter([("content".into(), content.into())]);
    if let Some(v) = structured.filter(|v| client.rev.modern() || (client.rev >= Rev::V2025_06_18 && v.is_object())) {
        r.insert("structuredContent".into(), v);
    }
    r.insert("isError".into(), out.is_error.into());
    if !out.meta.is_empty() {
        r.insert("_meta".into(), out.meta.into());
    }
    r
}
/// Clients show either the text or the structured half. Text beside structured data therefore moves into it.
fn merge_text(out: &mut ToolOutput) {
    if let Some(Value::Object(m)) = &mut out.structured {
        let is_text = |c: &Content| matches!(c.body, Body::Text(_));
        if out.content.iter().any(is_text) && !m.contains_key("summary") {
            let text: Vec<String> =
                out.content.iter().filter_map(|c| if let Body::Text(t) = &c.body { Some(t.clone()) } else { None }).collect();
            m.insert("summary".into(), text.join("\n").into());
            out.content.retain(|c| !is_text(c));
        }
    }
}
/// Claude Code refuses a result that does not match the declared output schema, so it is delivered as an explained error instead.
fn schema_fault(out: &ToolOutput, tool: &Tool) -> Option<ToolOutput> {
    let sc = tool.output.as_ref()?;
    let why = match &out.structured {
        None => "no structured content".into(),
        Some(v) => Some(schema::violations(sc, v)).filter(|p| !p.is_empty())?.join("; "),
    };
    pn_base::loge!("mcp", "{}: result does not match its output schema: {why}", tool.name);
    let raw = out.structured.as_ref().map(Value::to_string).unwrap_or_else(|| out.all_text());
    Some(ToolOutput::error(format!(
        "{} ran, but its result does not match its declared output schema ({why}). This is a bug in the server; do not repeat the call. Raw result: {raw}",
        tool.name
    )))
}
/// Structured data and images cannot be cut, so too much of them is an error that says what to ask for instead.
fn oversize(out: &ToolOutput, tool: &Tool, client: &Client, cfg: &Config) -> Option<ToolOutput> {
    let max = cfg.limits_for(&client.name);
    let fail = |why: String, advice: &str| {
        let t = if tool.read_only || out.reads {
            format!("{why} {advice}")
        } else {
            format!("{} was carried out, but its result cannot be shown: {why} Do not repeat the call.", tool.name)
        };
        Some(ToolOutput { is_error: tool.read_only || out.reads || tool.output.is_some(), ..ToolOutput::text(t) })
    };
    if let Some(v) = &out.structured {
        let s = v.to_string();
        let n = s.chars().count();
        if Budget::of(out, tool, client, cfg).room(&s) < n {
            let why = format!(
                "The result has {n} characters (about {} tokens), more than the limit of {} characters or {} tokens.",
                tokens(&s),
                max.chars,
                max.tokens
            );
            return fail(why, "Ask for less: fewer clips or ids, a shorter range, a smaller limit, fewer fields or the next page with cursor.");
        }
    }
    if out.image_tokens() > max.tokens {
        return fail(
            format!("The images take about {} tokens, more than the limit of {}.", out.image_tokens(), max.tokens),
            "Ask for fewer or smaller images, or one contact sheet.",
        );
    }
    let big = out.content.iter().find_map(|c| match &c.body {
        Body::Image { data, mime } if data.len() > cfg.image_bytes => Some((data.len(), mime)),
        _ => None,
    });
    big.and_then(|(n, mime)| {
        fail(
            format!("The image is {} ({mime}), more than the limit of {}.", kilo(n), kilo(cfg.image_bytes)),
            "Ask for a smaller max_edge, a crop or format jpeg.",
        )
    })
}
fn fit_text(out: &mut ToolOutput, tool: &Tool, client: &Client, cfg: &Config) {
    let mut left = Budget::of(out, tool, client, cfg);
    let total: usize = out.content.iter().map(|c| if let Body::Text(t) = &c.body { t.chars().count() } else { 0 }).sum();
    let (mut shown, mut full) = (0, false);
    out.content.retain_mut(|c| {
        let Body::Text(t) = &mut c.body else { return true };
        let room = if full { 0 } else { left.room(t) };
        if room < t.chars().count() {
            *t = cut(t, room).to_string();
            full = true;
        }
        left.spend(t);
        shown += t.chars().count();
        !t.is_empty()
    });
    if full {
        let note = format!(
            "[Truncated: {shown} of {total} characters shown. Ask for less: a shorter range, a smaller limit, filters, or the next page with cursor.]"
        );
        out.content.push(Content::text(note));
    }
}
/// Drops the largest binary items until the whole message fits on one line.
fn fit_line(out: &mut ToolOutput, reserved: usize, cfg: &Config) {
    let max = cfg.max_reply.saturating_sub(64 << 10).saturating_sub(reserved);
    while out.content.iter().map(Content::weight).sum::<usize>() > max {
        let Some(c) = out.content.iter_mut().filter(|c| !matches!(c.body, Body::Text(_))).max_by_key(|c| c.weight()) else { return };
        let (n, what) = match &c.body {
            Body::Image { data, mime } | Body::Audio { data, mime } => (data.len(), mime.clone()),
            Body::Resource(r) => (c.weight(), r.mime.clone()),
            _ => (c.weight(), "link".into()),
        };
        *c = Content::text(format!(
            "[{what}, {}, omitted: the result would exceed {}. Ask for fewer or smaller items, or write them to a file.]",
            kilo(n),
            kilo(cfg.max_reply)
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Transport;
    use crate::s;

    fn client(rev: Rev) -> Client {
        Client::new(&json!({"name": "claude-code"}), json!({}), rev, Transport::Stdio, None)
    }
    fn go(out: impl Into<ToolOutput>, tool: &Tool, rev: Rev) -> Value {
        tool_result(out.into(), tool, &client(rev), &Config::default()).into()
    }
    const NEW: Rev = Rev::V2026_07_28;

    #[test]
    fn mirrors_structured() {
        let t = Tool::new("t", "").read_only();
        let r = go(json!({"a": 1}), &t, NEW);
        assert_eq!(r, json!({"content": [{"type": "text", "text": "{\"a\":1}"}], "structuredContent": {"a": 1}, "isError": false}));
        let r = go(ToolOutput::json(json!({"a": 1})).and_text("hello").and(Content::image(vec![1], "image/png")), &t, NEW);
        assert_eq!(r["structuredContent"], json!({"a": 1, "summary": "hello"}));
        assert_eq!(r["content"][0]["type"], "image");
        assert_eq!(serde_json::from_str::<Value>(r["content"][1]["text"].as_str().unwrap()).unwrap(), r["structuredContent"]);
        assert!(go(json!({"a": 1}), &t, Rev::V2025_03_26).get("structuredContent").is_none());
        assert!(go(json!([1]), &t, Rev::V2025_11_25).get("structuredContent").is_none());
        assert_eq!(go(json!([1]), &t, NEW)["structuredContent"], json!([1]));
        assert_eq!(go(ToolOutput::default(), &t, NEW)["content"][0]["text"], "Done.");
    }
    #[test]
    fn down_conversion() {
        let t = Tool::new("t", "");
        let out = ToolOutput::from(vec![
            Content::audio(vec![0; 4], "audio/wav"),
            Content::link("file:///a%20b.mov", "a b.mov", "video/quicktime").priority(1.0),
        ]);
        let r = go(out.clone(), &t, Rev::V2024_11_05);
        assert_eq!(r["content"][0]["text"], "[audio audio/wav, 4 bytes, not supported by this client]");
        assert_eq!(r["content"][1]["text"], "a b.mov (file:///a%20b.mov)");
        assert_eq!(go(out.clone(), &t, Rev::V2025_03_26)["content"][0]["type"], "audio");
        let r = go(out, &t, NEW);
        assert_eq!(
            r["content"][1],
            json!({"type": "resource_link", "uri": "file:///a%20b.mov", "name": "a b.mov", "mimeType": "video/quicktime", "annotations": {"priority": 1.0}})
        );
        assert_eq!(file_uri(Path::new("/Users/é x/a#1.mov")), "file:///Users/%C3%A9%20x/a%231.mov");
    }
    #[test]
    fn caps() {
        let (ro, rw) = (Tool::new("t", "").read_only(), Tool::new("w", ""));
        let lines: String = (0..20_000).map(|i| format!("clip c{i}\n")).collect();
        let r = go(lines.as_str(), &ro, NEW);
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(text.chars().count() <= 50_000 && text.ends_with(|c: char| c.is_ascii_digit()));
        assert!(r["content"][1]["text"].as_str().unwrap().contains("Ask for less"), "{r:?}");
        assert_eq!(go(lines.as_str(), &ro.clone().max_chars(500_000), NEW)["content"].as_array().unwrap().len(), 1);
        // CJK text reaches the token limit long before the character limit.
        let cjk = "剪辑".repeat(20_000);
        assert!(go(cjk.as_str(), &ro, NEW)["content"][0]["text"].as_str().unwrap().chars().count() < 25_000);
        let big = json!({"rows": vec!["x".repeat(100); 2000]});
        let r = go(big.clone(), &ro, NEW);
        assert!(
            r["isError"] == true && r["content"][0]["text"].as_str().unwrap().contains("cursor") && r.get("structuredContent").is_none()
        );
        let r = go(big.clone(), &rw, NEW);
        assert!(r["isError"] == false && r["content"][0]["text"].as_str().unwrap().contains("Do not repeat"));
        // a tool that can do more, asked for what there is: nothing was carried out, and how to ask for less is said
        let r = go(ToolOutput { reads: true, ..ToolOutput::json(big) }, &rw, NEW);
        let t = r["content"][0]["text"].as_str().unwrap();
        assert!(r["isError"] == true && t.contains("fewer clips") && !t.contains("Do not repeat") && !t.contains("carried out"), "{r}");
        let r = go(ToolOutput::image(vec![0; 4_000_000], "image/png"), &ro, NEW);
        assert!(
            r["isError"] == true
                && r["content"][0]["text"].as_str().unwrap().contains("The image is 4.0 MB (image/png), more than the limit of 3.8 MB"),
            "{r}"
        );
        let r = go(ToolOutput::error("x".repeat(40_000)), &ro, NEW);
        assert!(r["content"][0]["text"].as_str().unwrap().chars().count() < 10_100);
        // Four allowed images that do not fit on one line together.
        let r = go(vec![Content::image(vec![0; 3_000_000], "image/png"); 4], &ro, NEW);
        assert!(r.to_string().len() < 8_000_000 && r.to_string().contains("omitted"));
        // Claude Desktop takes longer results, but a tool cannot raise its limit further.
        let desktop = Client::new(&json!({"name": "claude-ai"}), json!({}), NEW, Transport::Stdio, None);
        let cut = |t: &Tool| {
            tool_result(lines.as_str().into(), t, &desktop, &Config::default())["content"][0]["text"].as_str().unwrap().chars().count()
        };
        assert!((100_000..=140_000).contains(&cut(&ro)) && cut(&ro.clone().max_chars(500_000)) <= 140_000);
        // Images count: their tokens are known from their size.
        let png = |w: u32, h: u32| [&b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR"[..], &w.to_be_bytes(), &h.to_be_bytes()].concat();
        assert_eq!(image_tokens(&png(1280, 720)), 1196);
        assert_eq!(image_tokens(&png(7680, 4320)), 4784);
        let jpeg = [
            &[0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc4, 0, 3, 0, 0xff, 0xc2, 0, 17, 8][..],
            &720u16.to_be_bytes(),
            &1280u16.to_be_bytes(),
        ]
        .concat();
        assert_eq!(image_tokens(&jpeg), 1196);
        assert!(
            [&b"\xff\xd8"[..], b"\xff\xd8\xff\xe0\xff", b"\xff\xd8\x00\x00\x00\x00", b"", b"GIF89a"]
                .iter()
                .all(|d| image_tokens(d) == 1600)
        );
        let r = go(vec![Content::image(png(3840, 2160), "image/png"); 6], &ro, NEW);
        assert!(r["isError"] == true && r["content"][0]["text"].as_str().unwrap().contains("28704 tokens"), "{r}");
        let mut v = vec![Content::image(png(3840, 2160), "image/png"); 4];
        v.push(Content::text(lines.as_str()));
        assert!(go(v, &ro, NEW)["content"][4]["text"].as_str().unwrap().len() < 20_000, "less room for text");
        // Images never appear in errors.
        let r = go(ToolOutput { is_error: true, ..ToolOutput::image(vec![1], "image/png") }.and_text("why"), &ro, NEW);
        assert_eq!(r["content"], json!([{"type": "text", "text": "why"}]));
    }
    #[test]
    fn output_schema() {
        let t = Tool::new("t", "").output(s::obj().must("n", s::int("N")));
        assert_eq!(go(json!({"n": 1, "extra": 2}), &t, NEW)["isError"], false);
        for bad in [ToolOutput::json(json!({"n": "x"})), ToolOutput::text("x")] {
            let r = go(bad, &t, NEW);
            assert!(r["isError"] == true && r["content"][0]["text"].as_str().unwrap().contains("output schema"));
        }
        assert_eq!(go(ToolOutput::error("no"), &t, NEW)["content"][0]["text"], "no");
    }
}
