//! The registry: tools, resources, templates and prompts as data plus handlers. Thread-safe, and may change while clients are connected.

use crate::content::{Content, ResourceBody, ToolOutput};
use crate::ctx::CallCtx;
use crate::proto::{Icon, Rev, icons_json};
use crate::s::{self, S};
use crate::schema;
use parking_lot::{Mutex, RwLock};
use pn_base::Result;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

pub type ToolFn = Arc<dyn Fn(&CallCtx, Value) -> Result<ToolOutput> + Send + Sync>;
/// Arguments of a prompt, variables of a URI template.
pub type Vars = BTreeMap<String, String>;
/// Returns the contents; an empty list means the resource does not exist.
pub type ReadFn = Arc<dyn Fn(&CallCtx, &str, &Vars) -> Result<Vec<ResourceBody>> + Send + Sync>;
pub type ListFn = Arc<dyn Fn(&CallCtx) -> Result<Vec<Resource>> + Send + Sync>;
pub type PromptFn = Arc<dyn Fn(&CallCtx, &Vars) -> Result<PromptOutput> + Send + Sync>;
/// Ranked values for a partial argument, given the arguments that are already known.
pub type CompleteFn = Arc<dyn Fn(&CallCtx, &str, &Vars) -> Result<Vec<String>> + Send + Sync>;

pub(crate) const MAX_WAIT_MS: u64 = 25_000;
pub(crate) const DEFAULT_WAIT_MS: u64 = 15_000;

// ------------------------------------------------------------------ tools
#[derive(Clone)]
pub struct Tool {
    pub name: String,
    pub title: String,
    pub description: String,
    pub input: Value,
    /// What tools/list shows instead of `input`, against which arguments are checked all the same.
    pub shown: Option<Value>,
    pub output: Option<Value>,
    /// Changes nothing, not even selection or playhead. Runs in parallel; other tools run one at a time, in arrival order.
    pub read_only: bool,
    /// May lose something that undo does not bring back.
    pub destructive: bool,
    pub idempotent: bool,
    /// Reaches beyond the project (network, other applications).
    pub open_world: bool,
    /// Starts a job, see `CallCtx::job`. Adds the argument `wait_ms`; without it a job is waited for 15 s.
    pub long_running: bool,
    /// Expected upper bound of a call. Documentation, and slower calls are logged.
    pub timeout_hint: Option<Duration>,
    pub icons: Vec<Icon>,
    pub meta: Map<String, Value>,
    /// Former names: callable, not listed.
    pub aliases: Vec<String>,
    pub(crate) parallel: bool,
    pub(crate) handler: ToolFn,
}
impl Tool {
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Tool {
        Tool {
            name: name.into(),
            title: String::new(),
            description: description.into(),
            input: s::obj().into(),
            shown: None,
            output: None,
            read_only: false,
            destructive: false,
            idempotent: false,
            open_world: false,
            long_running: false,
            timeout_hint: None,
            icons: vec![],
            meta: Map::new(),
            aliases: vec![],
            parallel: false,
            handler: Arc::new(|_, _| Err(pn_base::anyhow!("This tool has no handler."))),
        }
    }
    pub fn title(mut self, t: impl Into<String>) -> Tool {
        self.title = t.into();
        self
    }
    pub fn input(mut self, schema: S) -> Tool {
        self.input = schema.into();
        self
    }
    /// Any JSON Schema. Checked as far as the subset of `s` goes.
    pub fn input_raw(mut self, schema: Value) -> Tool {
        self.input = schema;
        self
    }
    /// A shorter schema for tools/list: the same arguments, less said about them.
    pub fn shown(mut self, schema: Value) -> Tool {
        self.shown = Some(schema);
        self
    }
    /// Declares structured results. Left open, so that members can be added later.
    pub fn output(mut self, schema: S) -> Tool {
        fn open(v: &mut Value) {
            if let Some(m) = v.as_object_mut() {
                m.shift_remove("additionalProperties");
                m.values_mut().for_each(open);
            }
        }
        let mut v = schema.into();
        open(&mut v);
        self.output = Some(v);
        self
    }
    pub fn read_only(mut self) -> Tool {
        (self.read_only, self.idempotent, self.parallel) = (true, true, true);
        self
    }
    pub fn destructive(mut self) -> Tool {
        self.destructive = true;
        self
    }
    pub fn idempotent(mut self) -> Tool {
        self.idempotent = true;
        self
    }
    pub fn open_world(mut self) -> Tool {
        self.open_world = true;
        self
    }
    /// Runs beside other calls although it is not read-only.
    pub fn parallel(mut self) -> Tool {
        self.parallel = true;
        self
    }
    pub fn long_running(mut self) -> Tool {
        self.long_running = true;
        self
    }
    pub fn timeout_hint(mut self, d: Duration) -> Tool {
        self.timeout_hint = Some(d);
        self
    }
    pub fn icon(mut self, i: Icon) -> Tool {
        self.icons.push(i);
        self
    }
    pub fn alias(mut self, old_name: &str) -> Tool {
        self.aliases.push(old_name.into());
        self
    }
    /// `_meta` member of the listed tool, e.g. `ui`.
    pub fn meta(mut self, k: &str, v: impl Into<Value>) -> Tool {
        self.meta.insert(k.into(), v.into());
        self
    }
    /// Loaded upfront by Claude Code instead of found by search. For the 3 to 6 most used tools.
    pub fn always_load(self) -> Tool {
        self.meta("anthropic/alwaysLoad", true)
    }
    /// Raises the text limit of this tool (at most 500,000 characters in Claude Code).
    pub fn max_chars(self, n: u64) -> Tool {
        self.meta("anthropic/maxResultSizeChars", n)
    }
    /// Claude Code asks the user before every call. For irreversible actions.
    pub fn ask_user(self) -> Tool {
        self.meta("anthropic/requiresUserInteraction", true)
    }
    /// The arguments have been checked against the input schema, converted and completed with defaults.
    /// An error becomes an `isError` result with its text, an `RpcError` a protocol error.
    pub fn handler<R: Into<ToolOutput>>(mut self, f: impl Fn(&CallCtx, Value) -> Result<R> + Send + Sync + 'static) -> Tool {
        self.handler = Arc::new(move |c, a| f(c, a).map(Into::into));
        self
    }
    pub fn handler_fn(mut self, f: ToolFn) -> Tool {
        self.handler = f;
        self
    }
    /// Handler with typed arguments.
    pub fn typed<A: serde::de::DeserializeOwned, R: Into<ToolOutput>>(
        self,
        f: impl Fn(&CallCtx, A) -> Result<R> + Send + Sync + 'static,
    ) -> Tool {
        self.handler(move |c, v| f(c, serde_json::from_value(v).map_err(|e| pn_base::anyhow!("Invalid arguments: {e}"))?))
    }
    fn finished(mut self) -> Tool {
        if self.long_running && self.input["properties"].get("wait_ms").is_none() {
            let about = "How long to wait for the result before returning a job id that can be waited on later.";
            let wait: Value = s::int(about).range(0, MAX_WAIT_MS).default(DEFAULT_WAIT_MS).into();
            if let Some(p) = self.input["properties"].as_object_mut() {
                p.insert("wait_ms".into(), wait);
            }
        }
        self
    }
    pub(crate) fn to_json(&self, rev: Rev) -> Value {
        let mut m = Map::from_iter([("name".to_string(), json!(self.name))]);
        let mut put = |k: &str, v: Value| m.insert(k.into(), v);
        if !self.title.is_empty() && rev >= Rev::V2025_06_18 {
            put("title", json!(self.title));
        }
        put("description", json!(self.description));
        put("inputSchema", self.shown.as_ref().unwrap_or(&self.input).clone());
        if let Some(o) = self.output.as_ref().filter(|_| rev >= Rev::V2025_06_18) {
            put("outputSchema", o.clone());
        }
        // "(This property is meaningful only when `readOnlyHint == false`)", the specification says of destructiveHint and idempotentHint (ToolAnnotations):
        // tools that only read leave them out
        let mut a = match self.read_only {
            true => json!({"readOnlyHint": true, "openWorldHint": self.open_world}),
            false => json!({"readOnlyHint": false, "destructiveHint": self.destructive, "idempotentHint": self.idempotent, "openWorldHint": self.open_world}),
        };
        // since 2025-06-18 it stands beside the name, which counts before this one
        if !self.title.is_empty() && rev < Rev::V2025_06_18 {
            a["title"] = json!(self.title);
        }
        put("annotations", a);
        if !self.icons.is_empty() && rev >= Rev::V2025_11_25 {
            put("icons", icons_json(&self.icons));
        }
        if !self.meta.is_empty() {
            put("_meta", self.meta.clone().into());
        }
        Value::Object(m)
    }
}

// ------------------------------------------------------------------ resources
#[derive(Clone)]
pub struct Resource {
    pub uri: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub mime: String,
    pub size: Option<u64>,
    pub annotations: Map<String, Value>,
    pub meta: Map<String, Value>,
    pub(crate) read: ReadFn,
}
impl Resource {
    pub fn new(uri: impl Into<String>, name: impl Into<String>, mime: impl Into<String>) -> Resource {
        let (title, description, size, annotations, meta) = (String::new(), String::new(), None, Map::new(), Map::new());
        Resource {
            uri: uri.into(),
            name: name.into(),
            title,
            description,
            mime: mime.into(),
            size,
            annotations,
            meta,
            read: Arc::new(|_, _, _| Ok(vec![])),
        }
    }
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = t.into();
        self
    }
    pub fn describe(mut self, t: impl Into<String>) -> Self {
        self.description = t.into();
        self
    }
    pub fn size(mut self, n: u64) -> Self {
        self.size = Some(n);
        self
    }
    pub fn annotate(mut self, k: &str, v: impl Into<Value>) -> Self {
        self.annotations.insert(k.into(), v.into());
        self
    }
    pub fn meta(mut self, k: &str, v: impl Into<Value>) -> Self {
        self.meta.insert(k.into(), v.into());
        self
    }
    pub fn read(mut self, f: impl Fn(&CallCtx) -> Result<Vec<ResourceBody>> + Send + Sync + 'static) -> Self {
        self.read = Arc::new(move |c, _, _| f(c));
        self
    }
    pub(crate) fn to_json(&self, rev: Rev) -> Value {
        let mut m = described("uri", &self.uri, &self.name, &self.title, &self.description, &self.mime, rev);
        if let Some(n) = self.size {
            m["size"] = n.into();
        }
        extras(&mut m, &self.annotations, &self.meta);
        m
    }
}
/// A family of resources, e.g. `pounce://sequence/{sequence_id}`. `{x}` matches one path segment, `{+x}` any text.
#[derive(Clone)]
pub struct Template {
    pub uri: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub mime: String,
    pub annotations: Map<String, Value>,
    pub meta: Map<String, Value>,
    pub(crate) read: ReadFn,
    pub(crate) list: Option<ListFn>,
    pub(crate) complete: BTreeMap<String, CompleteFn>,
}
impl Template {
    pub fn new(uri: impl Into<String>, name: impl Into<String>, mime: impl Into<String>) -> Template {
        let (title, description, annotations, meta) = (String::new(), String::new(), Map::new(), Map::new());
        Template {
            uri: uri.into(),
            name: name.into(),
            title,
            description,
            mime: mime.into(),
            annotations,
            meta,
            read: Arc::new(|_, _, _| Ok(vec![])),
            list: None,
            complete: BTreeMap::new(),
        }
    }
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = t.into();
        self
    }
    pub fn describe(mut self, t: impl Into<String>) -> Self {
        self.description = t.into();
        self
    }
    pub fn read(mut self, f: impl Fn(&CallCtx, &str, &Vars) -> Result<Vec<ResourceBody>> + Send + Sync + 'static) -> Self {
        self.read = Arc::new(f);
        self
    }
    /// Instances to show in `resources/list`.
    pub fn list(mut self, f: impl Fn(&CallCtx) -> Result<Vec<Resource>> + Send + Sync + 'static) -> Self {
        self.list = Some(Arc::new(f));
        self
    }
    pub fn complete(mut self, var: &str, f: impl Fn(&CallCtx, &str, &Vars) -> Result<Vec<String>> + Send + Sync + 'static) -> Self {
        self.complete.insert(var.into(), Arc::new(f));
        self
    }
    pub fn vars(&self) -> Vec<String> {
        self.uri.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0.trim_start_matches('+').to_string()).collect()
    }
    pub(crate) fn matches(&self, uri: &str) -> Option<Vars> {
        match_template(&self.uri, uri)
    }
    pub(crate) fn to_json(&self, rev: Rev) -> Value {
        let mut m = described("uriTemplate", &self.uri, &self.name, &self.title, &self.description, &self.mime, rev);
        extras(&mut m, &self.annotations, &self.meta);
        m
    }
}
fn described(key: &str, uri: &str, name: &str, title: &str, description: &str, mime: &str, rev: Rev) -> Value {
    let mut m = json!({key: uri, "name": name});
    let title = if rev >= Rev::V2025_06_18 { title } else { "" };
    for (k, v) in [("title", title), ("description", description), ("mimeType", mime)].into_iter().filter(|x| !x.1.is_empty()) {
        m[k] = v.into();
    }
    m
}
fn extras(m: &mut Value, annotations: &Map<String, Value>, meta: &Map<String, Value>) {
    for (k, v) in [("annotations", annotations), ("_meta", meta)].into_iter().filter(|x| !x.1.is_empty()) {
        m[k] = v.clone().into();
    }
}
fn match_template(t: &str, uri: &str) -> Option<Vars> {
    let Some((lit, rest)) = t.split_once('{') else { return (t == uri).then(Vars::new) };
    let uri = uri.strip_prefix(lit)?;
    let (var, rest) = rest.split_once('}')?;
    let (name, deep) = (var.trim_start_matches('+'), var.starts_with('+'));
    let end = if deep { uri.len() } else { uri.find('/').unwrap_or(uri.len()) };
    uri.char_indices().map(|c| c.0).chain([uri.len()]).filter(|i| *i > 0 && *i <= end).find_map(|i| {
        let mut vars = match_template(rest, &uri[i..])?;
        let v = percent_decode(&uri[..i])?;
        // A decoded segment must not smuggle in a path.
        if !deep && (v.contains(['/', '\\', '\0']) || v == "." || v == "..") {
            return None;
        }
        vars.insert(name.into(), v);
        Some(vars)
    })
}
fn percent_decode(s: &str) -> Option<String> {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

// ------------------------------------------------------------------ prompts
#[derive(Clone)]
pub struct Prompt {
    pub name: String,
    pub title: String,
    pub description: String,
    pub args: Vec<PromptArg>,
    pub(crate) get: PromptFn,
}
#[derive(Clone)]
pub struct PromptArg {
    pub name: String,
    pub description: String,
    pub required: bool,
    pub(crate) complete: Option<CompleteFn>,
}
/// Messages as (role, content); roles are "user" and "assistant".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptOutput {
    pub description: String,
    pub messages: Vec<(&'static str, Content)>,
}
impl PromptOutput {
    pub fn user(t: impl Into<String>) -> Self {
        PromptOutput::default().and("user", Content::text(t))
    }
    pub fn and(mut self, role: &'static str, c: Content) -> Self {
        self.messages.push((role, c));
        self
    }
}
impl Prompt {
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Prompt {
        Prompt {
            name: name.into(),
            title: String::new(),
            description: description.into(),
            args: vec![],
            get: Arc::new(|_, _| Ok(PromptOutput::default())),
        }
    }
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = t.into();
        self
    }
    pub fn arg(mut self, name: &str, description: &str, required: bool) -> Self {
        self.args.push(PromptArg { name: name.into(), description: description.into(), required, complete: None });
        self
    }
    /// Completion for the argument added last.
    pub fn complete(mut self, f: impl Fn(&CallCtx, &str, &Vars) -> Result<Vec<String>> + Send + Sync + 'static) -> Self {
        if let Some(a) = self.args.last_mut() {
            a.complete = Some(Arc::new(f));
        }
        self
    }
    pub fn get(mut self, f: impl Fn(&CallCtx, &Vars) -> Result<PromptOutput> + Send + Sync + 'static) -> Self {
        self.get = Arc::new(f);
        self
    }
    pub(crate) fn to_json(&self, rev: Rev) -> Value {
        let mut m = json!({"name": self.name});
        if !self.title.is_empty() && rev >= Rev::V2025_06_18 {
            m["title"] = json!(self.title);
        }
        m["description"] = json!(self.description);
        if !self.args.is_empty() {
            m["arguments"] =
                self.args.iter().map(|a| json!({"name": a.name, "description": a.description, "required": a.required})).collect();
        }
        m
    }
}

// ------------------------------------------------------------------ registry
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Change {
    Tools,
    Prompts,
    Resources,
    /// Contents of one resource.
    Updated(String),
}
pub(crate) type Listener = dyn Fn(Change) + Send + Sync;

#[derive(Clone, Default)]
pub(crate) struct Tables {
    pub tools: BTreeMap<String, Arc<Tool>>,
    pub aliases: BTreeMap<String, String>,
    pub resources: BTreeMap<String, Arc<Resource>>,
    pub templates: BTreeMap<String, Arc<Template>>,
    pub prompts: BTreeMap<String, Arc<Prompt>>,
}
impl Tables {
    pub fn tool(&self, name: &str) -> Option<&Arc<Tool>> {
        self.tools.get(name).or_else(|| self.tools.get(self.aliases.get(name)?))
    }
    /// The reader of a URI and the template variables.
    pub fn resource(&self, uri: &str) -> Option<(ReadFn, Vars)> {
        let exact = self.resources.get(uri).map(|r| (r.read.clone(), Vars::new()));
        exact.or_else(|| self.templates.values().find_map(|t| Some((t.read.clone(), t.matches(uri)?))))
    }
}

/// Cheap handle; clones share one registry. Lists are sorted by name and byte-identical between calls.
#[derive(Clone, Default)]
pub struct Registry(Arc<Inner>);
#[derive(Default)]
struct Inner {
    tables: RwLock<Arc<Tables>>,
    listeners: Mutex<Vec<Weak<Listener>>>,
    /// Brings the prompts up to what they are made of.
    fresh: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}
impl Registry {
    pub fn new() -> Registry {
        Registry::default()
    }
    /// Adds or replaces. Connected clients are told that the list changed.
    pub fn tool(&self, t: Tool) -> &Self {
        self.tools([t])
    }
    pub fn tools(&self, tools: impl IntoIterator<Item = Tool>) -> &Self {
        self.change(Change::Tools, |x| {
            for t in tools {
                if !name_ok(&t.name) {
                    pn_base::loge!("mcp", "tool {:?} refused: names are 1 to 128 characters of A-Z a-z 0-9 _ . -", t.name);
                    continue;
                }
                x.aliases.extend(t.aliases.iter().map(|a| (a.clone(), t.name.clone())));
                x.tools.insert(t.name.clone(), Arc::new(t.finished()));
            }
            true
        })
    }
    pub fn remove_tool(&self, name: &str) -> &Self {
        self.change(Change::Tools, |x| {
            x.aliases.retain(|_, t| t != name);
            x.tools.remove(name).is_some()
        })
    }
    pub fn resource(&self, r: Resource) -> &Self {
        self.change(Change::Resources, |x| {
            x.resources.insert(r.uri.clone(), Arc::new(r));
            true
        })
    }
    pub fn remove_resource(&self, uri: &str) -> &Self {
        self.change(Change::Resources, |x| x.resources.remove(uri).is_some())
    }
    pub fn template(&self, t: Template) -> &Self {
        self.change(Change::Resources, |x| {
            x.templates.insert(t.uri.clone(), Arc::new(t));
            true
        })
    }
    pub fn prompt(&self, p: Prompt) -> &Self {
        self.change(Change::Prompts, |x| {
            x.prompts.insert(p.name.clone(), Arc::new(p));
            true
        })
    }
    pub fn remove_prompt(&self, name: &str) -> &Self {
        self.change(Change::Prompts, |x| x.prompts.remove(name).is_some())
    }
    /// Called before prompts are listed or given: they may be made of what others change (files, the open project).
    pub fn refresh(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.0.fresh.lock() = Some(Arc::new(f))
    }
    /// Has the prompts brought up to date now.
    pub fn refreshed(&self) -> &Self {
        let f = self.0.fresh.lock().clone();
        if let Some(f) = f {
            f()
        }
        self
    }
    /// Tells subscribers that the contents of a resource changed. Cheap: coalesced per URI.
    pub fn resource_updated(&self, uri: impl Into<String>) {
        self.announce(Change::Updated(uri.into()))
    }
    /// The instances behind a template's lister changed.
    pub fn resources_changed(&self) {
        self.announce(Change::Resources)
    }
    pub fn announce(&self, c: Change) {
        let l: Vec<_> = self.0.listeners.lock().iter().filter_map(Weak::upgrade).collect();
        l.iter().for_each(|l| l(c.clone()));
    }
    fn change(&self, c: Change, f: impl FnOnce(&mut Tables) -> bool) -> &Self {
        if f(Arc::make_mut(&mut self.0.tables.write())) {
            self.announce(c);
        }
        self
    }
    pub(crate) fn listen(&self, l: &Arc<Listener>) {
        let mut v = self.0.listeners.lock();
        v.retain(|l| l.strong_count() > 0);
        v.push(Arc::downgrade(l));
    }
    pub(crate) fn tables(&self) -> Arc<Tables> {
        self.0.tables.read().clone()
    }
    pub fn tool_names(&self) -> Vec<String> {
        self.tables().tools.keys().cloned().collect()
    }
    pub fn get_tool(&self, name: &str) -> Option<Arc<Tool>> {
        self.tables().tool(name).cloned()
    }
    pub fn get_prompt(&self, name: &str) -> Option<Arc<Prompt>> {
        self.tables().prompts.get(name).cloned()
    }
    pub fn all_resources(&self) -> Vec<Arc<Resource>> {
        self.tables().resources.values().cloned().collect()
    }
    pub fn all_templates(&self) -> Vec<Arc<Template>> {
        self.tables().templates.values().cloned().collect()
    }
    pub fn all_prompts(&self) -> Vec<Arc<Prompt>> {
        self.tables().prompts.values().cloned().collect()
    }
    pub fn all_tools(&self) -> Vec<Arc<Tool>> {
        self.tables().tools.values().cloned().collect()
    }
    /// Hash of everything that clients see listed. Differs between builds whose tools differ.
    pub fn fingerprint(&self) -> String {
        let (t, rev) = (self.tables(), Rev::V2026_07_28);
        let all: Vec<Value> = t
            .tools
            .values()
            .map(|x| x.to_json(rev))
            .chain(t.templates.values().map(|x| x.to_json(rev)))
            .chain(t.prompts.values().map(|x| x.to_json(rev)))
            .collect();
        format!("{:016x}", pn_base::hash64(Value::from(all).to_string().as_bytes(), 1))
    }
    /// Deviations from what works with every client (mcp-spec.md 6). Meant for a unit test over the product registry.
    pub fn lint(&self, max_tools: usize) -> Vec<String> {
        let (t, mut out) = (self.tables(), vec![]);
        for x in t.tools.values() {
            let mut bad = |m: &str| out.push(format!("{}: {m}", x.name));
            if x.name.len() > 40 || !x.name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
                bad("names are at most 40 characters of a-z 0-9 _");
            }
            if x.title.is_empty() {
                bad("title is missing");
            }
            if !(40..=2048).contains(&x.description.chars().count()) {
                bad("the description must have 40 to 2048 characters");
            }
            if x.read_only && x.destructive {
                bad("cannot be read-only and destructive");
            }
            if x.long_running && x.output.is_some() {
                bad("a long-running tool cannot declare an output schema: it may answer with a job");
            }
            if x.input["type"] != "object" || x.output.as_ref().is_some_and(|o| o["type"] != "object") {
                bad("schema root must be an object");
            }
            schema::lint(&x.input, &format!("{} input", x.name), &mut out);
            if let Some(o) = &x.output {
                schema::lint(o, &format!("{} output", x.name), &mut out);
            }
        }
        let size = Value::from(t.tools.values().map(|x| x.to_json(Rev::V2026_07_28)).collect::<Vec<_>>()).to_string().len();
        if t.tools.len() > max_tools || size > 100_000 {
            out.push(format!("{} tools, {size} bytes: keep to {max_tools} tools and 100,000 bytes", t.tools.len()));
        }
        for p in t.prompts.values().filter(|p| !name_ok(&p.name)) {
            out.push(format!("prompt {:?}: bad name", p.name));
        }
        out
    }
    /// Markdown reference of everything registered.
    pub fn doc(&self) -> String {
        crate::doc::registry_doc(self)
    }
}
fn name_ok(n: &str) -> bool {
    (1..=128).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates() {
        let v =
            |t: &str, u: &str| match_template(t, u).map(|m| m.into_iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(","));
        assert_eq!(v("pounce://sequence/{id}", "pounce://sequence/seq_1").as_deref(), Some("id=seq_1"));
        assert_eq!(v("test://template/{id}/data", "test://template/1 2/data").as_deref(), Some("id=1 2"));
        assert_eq!(v("a://{x}-{y}", "a://1-2-3").as_deref(), Some("x=1,y=2-3"));
        assert_eq!(v("a://{+p}", "a://b/c/d").as_deref(), Some("p=b/c/d"));
        assert_eq!(v("a://{x}", "a://%E5%89%AA").as_deref(), Some("x=剪"));
        for u in [
            "pounce://sequence/",
            "pounce://sequence/a/b",
            "pounce://sequence/..",
            "pounce://sequence/%2e%2e",
            "pounce://sequence/a%2Fb",
            "pounce://sequence/%zz",
            "file:///etc/passwd",
            "",
        ] {
            assert_eq!(v("pounce://sequence/{id}", u), None, "{u}");
        }
        assert_eq!(Template::new("a://{x}/{+y}", "t", "").vars(), ["x", "y"]);
    }
    #[test]
    fn registry_basics() {
        let r = Registry::new();
        let seen = Arc::new(Mutex::new(vec![]));
        let s2 = seen.clone();
        let l: Arc<Listener> = Arc::new(move |c| s2.lock().push(c));
        r.listen(&l);
        r.tool(Tool::new("b", "B").alias("old_b")).tool(Tool::new("a", "A")).tool(Tool::new("bad name", "x"));
        assert_eq!(r.tool_names(), ["a", "b"]);
        assert_eq!(r.get_tool("old_b").unwrap().name, "b");
        let f = r.fingerprint();
        r.remove_tool("zzz").remove_tool("b").resource_updated("x://y");
        assert!(r.get_tool("old_b").is_none() && r.fingerprint() != f);
        assert_eq!(*seen.lock(), [Change::Tools, Change::Tools, Change::Tools, Change::Tools, Change::Updated("x://y".into())]);
        assert!(r.lint(40).iter().any(|l| l.contains("a: title is missing")));
        r.tool(
            Tool::new("render", "Render the sequence to a file and wait for the result as long as asked.").title("Render").long_running(),
        );
        assert_eq!(r.get_tool("render").unwrap().input["properties"]["wait_ms"]["default"], 15000);
    }
    #[test]
    fn tool_json_per_revision() {
        let t = Tool::new("t", "D")
            .title("T")
            .read_only()
            .output(s::obj().must("n", s::int("N")))
            .icon(Icon::new("data:,", "image/png", "16x16"))
            .always_load();
        let j = t.to_json(Rev::V2026_07_28);
        assert_eq!(
            j["annotations"],
            json!({"readOnlyHint": true, "openWorldHint": false})
        );
        let a = Tool::new("w", "D").to_json(Rev::V2026_07_28)["annotations"].clone();
        assert!(["readOnlyHint", "destructiveHint", "idempotentHint", "openWorldHint"].iter().all(|h| a[h].is_boolean()) && a["readOnlyHint"] == false, "{a}");
        assert_eq!(j["title"], "T");
        assert!(
            j["outputSchema"].get("additionalProperties").is_none() && j["icons"].is_array() && j["_meta"]["anthropic/alwaysLoad"] == true
        );
        let j = t.to_json(Rev::V2025_03_26);
        assert!(j.get("outputSchema").is_none() && j.get("icons").is_none() && j.get("title").is_none());
        assert_eq!(
            Tool::new("x", "").to_json(Rev::V2026_07_28)["inputSchema"],
            json!({"type": "object", "properties": {}, "additionalProperties": false})
        );
    }
}
