//! Protocol vocabulary: revisions, client and server identity, configuration.

use serde_json::{Map, Value, json};
use std::time::Duration;

pub(crate) const PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
pub(crate) const CLIENT_INFO: &str = "io.modelcontextprotocol/clientInfo";
pub(crate) const CLIENT_CAPS: &str = "io.modelcontextprotocol/clientCapabilities";
pub(crate) const LOG_LEVEL: &str = "io.modelcontextprotocol/logLevel";
pub(crate) const SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";
pub(crate) const SUBSCRIPTION: &str = "io.modelcontextprotocol/subscriptionId";
pub(crate) const TASKS: &str = "io.modelcontextprotocol/tasks";
pub(crate) const LOG_LEVELS: [&str; 8] = ["debug", "info", "notice", "warning", "error", "critical", "alert", "emergency"];

/// Protocol revision. `V2026_07_28` is the modern, stateless era; everything older is legacy (`initialize` handshake).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rev {
    V2024_11_05,
    V2025_03_26,
    V2025_06_18,
    V2025_11_25,
    V2026_07_28,
}
impl Rev {
    pub const ALL: [(&'static str, Rev); 5] = [
        ("2024-11-05", Rev::V2024_11_05),
        ("2025-03-26", Rev::V2025_03_26),
        ("2025-06-18", Rev::V2025_06_18),
        ("2025-11-25", Rev::V2025_11_25),
        ("2026-07-28", Rev::V2026_07_28),
    ];
    pub const LATEST_LEGACY: Rev = Rev::V2025_11_25;
    pub fn parse(s: &str) -> Option<Rev> {
        Rev::ALL.iter().find(|r| r.0 == s).map(|r| r.1)
    }
    pub fn as_str(self) -> &'static str {
        Rev::ALL[self as usize].0
    }
    pub fn modern(self) -> bool {
        self >= Rev::V2026_07_28
    }
    /// Names of the modern (or of the legacy) revisions.
    pub(crate) fn names(modern: bool) -> Vec<&'static str> {
        Rev::ALL.iter().filter(|r| r.1.modern() == modern).map(|r| r.0).collect()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Transport {
    Stdio,
    Unix,
    Http,
    InProcess,
}

/// Who is calling, as declared by the request (modern) or by `initialize` (legacy).
#[derive(Clone, Debug)]
pub struct Client {
    pub name: String,
    pub version: String,
    pub capabilities: Value,
    pub rev: Rev,
    pub transport: Transport,
    /// Working directory of the process behind the connection, when known (shim, stdio). A good base for relative paths.
    pub cwd: Option<String>,
    /// Its name was given to it by whoever runs this server, and proved by a token or a key: it is not what it calls itself.
    pub given: bool,
}
impl Client {
    pub(crate) fn new(info: &Value, capabilities: Value, rev: Rev, transport: Transport, cwd: Option<String>) -> Client {
        let s = |k: &str| info[k].as_str().unwrap_or("").to_string();
        Client { name: s("name"), version: s("version"), capabilities, rev, transport, cwd, given: false }
    }
    pub fn has(&self, capability: &str) -> bool {
        self.capabilities[capability].is_object()
    }
    /// Form elicitation. `elicitation: {}` means form only.
    pub fn can_elicit(&self) -> bool {
        let e = &self.capabilities["elicitation"];
        self.rev >= Rev::V2025_06_18 && e.as_object().is_some_and(|m| m.is_empty() || m.contains_key("form") || !m.contains_key("url"))
    }
    /// Accepts a task in place of a result.
    pub fn has_tasks(&self) -> bool {
        self.rev.modern() && self.capabilities["extensions"][TASKS].is_object()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    pub src: String,
    pub mime: String,
    pub sizes: Vec<String>,
}
impl Icon {
    pub fn new(src: impl Into<String>, mime: impl Into<String>, size: &str) -> Icon {
        Icon { src: src.into(), mime: mime.into(), sizes: vec![size.into()] }
    }
}
pub(crate) fn icons_json(icons: &[Icon]) -> Value {
    icons.iter().map(|i| json!({"src": i.src, "mimeType": i.mime, "sizes": i.sizes})).collect()
}

/// Identity of this server and the text every client shows its model.
#[derive(Clone, Debug, Default)]
pub struct ServerInfo {
    pub name: String,
    pub title: String,
    pub version: String,
    pub description: String,
    pub website: String,
    pub icons: Vec<Icon>,
    /// The first 512 characters must stand alone, everything stays under 4,096 (mcp-spec.md 6.11).
    pub instructions: String,
}
impl ServerInfo {
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> ServerInfo {
        ServerInfo { name: name.into(), version: version.into(), ..Default::default() }
    }
    pub(crate) fn short(&self) -> Value {
        json!({"name": self.name, "version": self.version})
    }
    pub(crate) fn full(&self, rev: Rev) -> Value {
        let mut m = Map::from_iter([("name".into(), json!(self.name)), ("version".into(), json!(self.version))]);
        let mut put = |k: &str, v: &str, since: Rev| {
            if rev >= since && !v.is_empty() {
                m.insert(k.into(), v.into());
            }
        };
        put("title", &self.title, Rev::V2025_06_18);
        put("description", &self.description, Rev::V2025_11_25);
        put("websiteUrl", &self.website, Rev::V2025_11_25);
        if rev >= Rev::V2025_11_25 && !self.icons.is_empty() {
            m.insert("icons".into(), icons_json(&self.icons));
        }
        Value::Object(m)
    }
}

/// Size of one result. The default is that of Claude Code and safe elsewhere.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Limits {
    /// Characters of text.
    pub chars: usize,
    /// Estimated tokens of text and images together.
    pub tokens: usize,
    /// Ceiling for tools that raise `chars` with `Tool::max_chars`.
    pub max_chars: usize,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Longest inbound line.
    pub max_message: usize,
    /// Longest outbound line. The TypeScript SDK closes the connection above 10 MB.
    pub max_reply: usize,
    /// What one result may contain, and exceptions by client name.
    pub limits: Limits,
    pub client_limits: Vec<(String, Limits)>,
    /// Text of an error result; longer ones keep head and tail.
    pub error_chars: usize,
    /// One image, before Base64.
    pub image_bytes: usize,
    pub page_items: usize,
    pub page_bytes: usize,
    /// Calls running at the same time per connection, and requests waiting behind them before its reader pauses.
    pub max_inflight: usize,
    pub max_queued: usize,
    /// Upper bound of the worker pool, which grows on demand.
    pub threads: usize,
    /// Advertise the deprecated `logging` capability.
    pub logging: bool,
    pub elicit_timeout: Duration,
    pub progress_interval: Duration,
    /// Change notifications are sent at once, then at most one per interval.
    pub list_interval: Duration,
    pub update_interval: Duration,
    /// Time for calls in flight to finish after the client closed its sending side.
    pub eof_grace: Duration,
    /// A socket client that does not read for this long is dropped.
    pub write_timeout: Duration,
    pub ttl_ms: u64,
    /// Extensions to advertise besides Tasks, e.g. `io.modelcontextprotocol/ui`.
    pub extensions: Map<String, Value>,
    /// Tool that waits for jobs, see `Server::register_job_tools`.
    pub job_wait_tool: String,
    /// How a tool that is not listed is reached, for the error of a direct call; true: it exists.
    pub elsewhere: fn(&str) -> Option<(bool, String)>,
    /// Puts the arguments of a call into the tool's own words before they are checked.
    pub prepare: fn(&str, &mut Value),
    /// What a program reads of an error, besides its text: (tool, text), as the structured half of the result.
    pub refusal: fn(&str, &str) -> Option<Value>,
    /// How a model waits for job `{id}`, if that takes more than `job_wait_tool` with the id: "Call job with op=wait and job={id}".
    pub job_hint: Option<String>,
    /// Compared between shim and engine; they reload the tool list when it differs.
    pub build: String,
}
impl Config {
    pub(crate) fn job_hint(&self, id: &str) -> String {
        match &self.job_hint {
            Some(h) => h.replace("{id}", id),
            None => format!("Call {} with job_id {id}", self.job_wait_tool),
        }
    }
    pub fn limits_for(&self, client: &str) -> Limits {
        self.client_limits.iter().find(|l| l.0 == client).map_or(self.limits, |l| l.1)
    }
}
impl Default for Config {
    fn default() -> Self {
        Config {
            max_message: 64 << 20,
            max_reply: 8_000_000,
            limits: Limits { chars: 50_000, tokens: 25_000, max_chars: 500_000 },
            client_limits: vec![("claude-ai".into(), Limits { chars: 140_000, tokens: 50_000, max_chars: 140_000 })],
            error_chars: 10_000,
            image_bytes: 3_750_000,
            page_items: usize::MAX,
            page_bytes: 1_000_000,
            max_inflight: 16,
            max_queued: 1024,
            threads: 256,
            logging: false,
            elicit_timeout: Duration::from_secs(120),
            progress_interval: Duration::from_millis(250),
            list_interval: Duration::from_secs(1),
            update_interval: Duration::from_millis(500),
            eof_grace: Duration::from_millis(120),
            write_timeout: Duration::from_secs(30),
            ttl_ms: 300_000,
            extensions: Map::new(),
            job_wait_tool: "job_wait".into(),
            elsewhere: |_| None,
            prepare: |_, _| {},
            refusal: |_, _| None,
            job_hint: None,
            build: String::new(),
        }
    }
}
