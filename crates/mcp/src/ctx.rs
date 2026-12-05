//! What a handler sees of its call: the client, cancellation, progress, questions to the user, jobs.

use crate::call::Call;
use crate::content::ToolOutput;
use crate::jobs::{JobCtx, JobInfo, Jobs};
use crate::proto::{Client, LOG_LEVELS, Rev};
use crate::registry::{MAX_WAIT_MS, Tool};
use crate::s;
use crate::schema;
use crate::server::Core;
use crate::util::{b64url, b64url_strict, canonical, ct_eq, hex, hmac_sha256, sha256};
use crate::wire::{self, Id, RpcError};
use crossbeam_channel::{RecvTimeoutError, bounded};
use parking_lot::Mutex;
use pn_base::Result;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Lifetime of a sealed `requestState`.
const STATE_TTL: u64 = 600;

/// A question for the client. The modern era carries it inside an `input_required` result, the legacy era as a request.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub method: String,
    pub params: Value,
    bound: bool,
}
impl Ask {
    /// Form elicitation; `form` is a flat object schema of strings, numbers, booleans and choices.
    pub fn form(message: &str, form: impl Into<Value>) -> Ask {
        let mut f = form.into();
        if let Some(m) = f.as_object_mut() {
            m.shift_remove("additionalProperties");
        }
        Ask::raw("elicitation/create", json!({"mode": "form", "message": message, "requestedSchema": f}))
    }
    /// Any other client request, e.g. `roots/list`.
    pub fn raw(method: &str, params: Value) -> Ask {
        Ask { method: method.into(), params, bound: false }
    }
    /// Modern era: an answer counts only together with the sealed state of this very question, which ties it to the arguments of the call and expires.
    pub fn bound(self) -> Ask {
        Ask { bound: true, ..self }
    }
    pub(crate) fn capability(&self) -> &str {
        self.method.split('/').next().unwrap_or("")
    }
    pub(crate) fn to_json(&self, mode: bool) -> Value {
        let mut p = self.params.clone();
        if let Some(m) = p.as_object_mut().filter(|_| !mode) {
            m.shift_remove("mode");
        }
        json!({"method": self.method, "params": p})
    }
    fn supported(&self, c: &Client) -> bool {
        if self.method == "elicitation/create" && self.params["mode"] == "form" { c.can_elicit() } else { c.has(self.capability()) }
    }
}

/// Answer to a form.
#[derive(Clone, Debug, PartialEq)]
pub enum Elicited {
    Accept(Value),
    Decline,
    Cancel,
    /// This client cannot show a question. Fall back to an argument.
    Unsupported,
}

/// Internal error value that makes the dispatcher answer `input_required`. Pass it on with `?`.
#[derive(Debug)]
pub(crate) struct NeedInput;
impl std::fmt::Display for NeedInput {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("more input is required from the user")
    }
}
impl std::error::Error for NeedInput {}

#[derive(Default)]
struct Input {
    /// Answers of this and of earlier rounds, and whether the new ones came with the state of their questions.
    answers: Map<String, Value>,
    sealed: bool,
    state: Value,
    pending: BTreeMap<String, Ask>,
}

pub struct CallCtx {
    pub(crate) core: Arc<Core>,
    pub(crate) call: Arc<Call>,
    pub(crate) tool: Option<Arc<Tool>>,
    pub(crate) wait_ms: u64,
    /// What a sealed state is bound to: method, name and arguments.
    binding: String,
    input: Mutex<Input>,
}
impl CallCtx {
    /// `subject`: what the request is about (name and arguments), so that a `requestState` cannot be used for something else.
    pub(crate) fn new(core: &Arc<Core>, call: &Arc<Call>, subject: &Value, params: &Map<String, Value>) -> Result<CallCtx, RpcError> {
        let binding = hex(&sha256(format!("{} {}", call.method, canonical(subject)).as_bytes())[..16]);
        let mut input = Input::default();
        if call.client.rev.modern() {
            let given = |k: &str| params.get(k).filter(|v| !v.is_null());
            if let Some(s) = given("requestState") {
                (input.answers, input.state) = s
                    .as_str()
                    .and_then(|s| unseal(&core.key, s, &binding))
                    .ok_or_else(|| RpcError::params("requestState failed integrity verification"))?;
                input.sealed = true;
            }
            if let Some(r) = given("inputResponses") {
                let r = r.as_object().ok_or_else(|| RpcError::params("inputResponses must be an object"))?;
                // Every answer is an object; anything else is none, so the question is asked again.
                input.answers.extend(r.iter().filter(|(_, v)| v.is_object()).map(|(k, v)| (k.clone(), v.clone())));
            }
        }
        Ok(CallCtx { core: core.clone(), call: call.clone(), tool: None, wait_ms: 0, binding, input: Mutex::new(input) })
    }
    pub fn client(&self) -> &Client {
        &self.call.client
    }
    /// Name of the called tool.
    pub fn tool(&self) -> &str {
        self.tool.as_ref().map_or("", |t| &t.name)
    }
    pub fn rev(&self) -> Rev {
        self.call.client.rev
    }
    /// `_meta` of the request, e.g. `claudecode/toolUseId`.
    pub fn meta(&self) -> &Map<String, Value> {
        &self.call.meta
    }
    pub fn jobs(&self) -> &Jobs {
        &self.core.jobs
    }
    pub fn registry(&self) -> &crate::Registry {
        &self.core.reg
    }
    /// The request was cancelled or its client is gone. Stop, or finish atomically: nobody sees the result.
    pub fn is_cancelled(&self) -> bool {
        self.call.is_cancelled()
    }
    pub fn life(&self) -> &std::sync::Arc<pn_base::life::Life> {
        &self.call.life
    }
    /// The connection that it came over.
    pub fn session(&self) -> u64 {
        self.call.peer.serial
    }
    pub fn check(&self) -> Result<()> {
        pn_base::ensure!(!self.is_cancelled(), "Cancelled by request");
        Ok(())
    }
    /// Reports `done` of `total` (0 = unknown). Does nothing unless the client asked for progress; rate-limited.
    pub fn progress(&self, done: f64, total: f64, message: &str) {
        self.call.progress(done, total, message, self.core.cfg.progress_interval)
    }
    /// Writes to the app log, and to the client if the deprecated `logging` capability is on and the client wants this level.
    pub fn log(&self, level: &str, message: impl Into<Value>) {
        let (n, v) = (LOG_LEVELS.iter().position(|l| *l == level).unwrap_or(1), message.into());
        pn_base::log_write([0, 1, 1, 2, 3, 3, 3, 3][n], "mcp", format_args!("{}: {v}", self.call.method));
        if self.core.cfg.logging && self.call.log_level.is_some_and(|min| n >= min) {
            let p = json!({"level": LOG_LEVELS[n], "logger": self.core.info.name, "data": v});
            self.call.notify(wire::notification("notifications/message", Some(&p)), true);
        }
    }
    /// Answers -32021 unless the client declared the capabilities, e.g. `json!({"sampling": {}})`.
    pub fn require(&self, caps: Value) -> Result<(), RpcError> {
        fn within(need: &Value, have: &Value) -> bool {
            need.as_object().is_none_or(|m| have.is_object() && m.iter().all(|(k, v)| within(v, &have[k])))
        }
        if within(&caps, &self.call.client.capabilities) { Ok(()) } else { Err(RpcError::missing_capability(caps)) }
    }

    // -------------------------------------------------------------- questions
    /// Shows a form to the user. Ask before any side effect: in the modern era the handler is left with an error (pass it on with `?`) and runs again from
    /// the start when the answer is there. Always offer an argument that does the same for clients that cannot show forms.
    pub fn elicit(&self, key: &str, message: &str, form: impl Into<Value>) -> Result<Elicited> {
        self.ask_form(key, Ask::form(message, form))
    }
    fn ask_form(&self, key: &str, ask: Ask) -> Result<Elicited> {
        for _ in 0..3 {
            let Some(a) = self.ask(&[(key, ask.clone())])?.remove(0) else { return Ok(Elicited::Unsupported) };
            match a["action"].as_str() {
                Some("decline") => return Ok(Elicited::Decline),
                Some("cancel") => return Ok(Elicited::Cancel),
                Some("accept") => {
                    let mut v = a.get("content").cloned().unwrap_or_else(|| json!({}));
                    if v.is_object() && schema::coerce(&ask.params["requestedSchema"], &mut v).is_empty() {
                        return Ok(Elicited::Accept(v));
                    }
                }
                _ => {}
            }
            // Not what the form asked for: ask again.
            self.input.lock().answers.shift_remove(key);
        }
        Ok(Elicited::Cancel)
    }
    /// Asks for consent. `fallback` tells the model what to do where that is impossible, e.g. "Pass overwrite: true to replace it."
    pub fn confirm(&self, key: &str, question: &str, fallback: &str) -> Result<()> {
        let form = s::obj().must("confirm", s::boolean("Confirm").title("Confirm").default(false));
        match self.ask_form(key, Ask::form(question, form).bound())? {
            Elicited::Accept(v) if v["confirm"] == true => Ok(()),
            Elicited::Unsupported => Err(pn_base::anyhow!("{question} {fallback}")),
            _ => Err(pn_base::anyhow!("The user did not confirm: {question} Nothing was changed.")),
        }
    }
    /// Asks several things at once; `None` for those the client does not support.
    pub fn ask(&self, asks: &[(&str, Ask)]) -> Result<Vec<Option<Value>>> {
        let client = &self.call.client;
        if client.rev.modern() {
            let mut st = self.input.lock();
            let out: Vec<_> = asks.iter().map(|(k, a)| st.answers.get(*k).filter(|_| st.sealed || !a.bound).cloned()).collect();
            let missing = asks.iter().zip(&out).filter(|((_, a), o)| o.is_none() && a.supported(client));
            st.pending = missing.map(|((k, a), _)| (k.to_string(), a.clone())).collect();
            return if st.pending.is_empty() { Ok(out) } else { Err(NeedInput.into()) };
        }
        let held = self.release_lane();
        let out = asks.iter().map(|(_, a)| if a.supported(client) { self.request(a) } else { Ok(None) }).collect();
        if held {
            self.core.lane.reenter();
            self.call.lane.store(true, Ordering::SeqCst);
        }
        out
    }
    /// Value kept in the sealed `requestState` between the rounds of a modern call.
    pub fn state(&self) -> Value {
        self.input.lock().state.clone()
    }
    pub fn set_state(&self, v: Value) {
        self.input.lock().state = v
    }
    pub(crate) fn input_required(&self) -> Map<String, Value> {
        let st = self.input.lock();
        let reqs: Map<String, Value> = st.pending.iter().map(|(k, a)| (k.clone(), a.to_json(true))).collect();
        let mut m = Map::from_iter([("resultType".to_string(), json!("input_required"))]);
        if !reqs.is_empty() {
            m.insert("inputRequests".into(), reqs.into());
        }
        m.insert("requestState".into(), seal(&self.core.key, &self.binding, &st.answers, &st.state).into());
        m
    }
    /// Legacy server-to-client request. `None` if it cannot be delivered, a `cancel` answer if the client refuses or nobody answers in time.
    fn request(&self, ask: &Ask) -> Result<Option<Value>> {
        let (peer, call) = (&self.call.peer, &self.call);
        if !call.sink.can_ask() || !peer.initialized() {
            return Ok(None);
        }
        let id = format!("srv-{}", self.core.ask_ids.fetch_add(1, Ordering::Relaxed) + 1);
        let (tx, rx) = bounded(1);
        peer.expect(&id, &call.id, tx);
        let body = ask.to_json(call.client.rev >= Rev::V2025_11_25);
        call.notify(wire::request(&Id::Str(id.clone()), &ask.method, Some(&body["params"])), false);
        if call.is_cancelled() {
            // Too late to be found by the cancellation.
            peer.unexpect(&id);
        }
        // Disconnected: the client refused, the call was cancelled or the connection is gone.
        let answer = rx.recv_timeout(self.core.cfg.elicit_timeout);
        if answer == Err(RecvTimeoutError::Timeout) {
            call.notify(
                wire::notification("notifications/cancelled", Some(&json!({"requestId": id, "reason": "no answer in time"}))),
                false,
            );
        }
        peer.unexpect(&id);
        self.check()?;
        Ok(Some(answer.unwrap_or_else(|_| json!({"action": "cancel"}))))
    }

    // -------------------------------------------------------------- jobs
    /// Lets the next mutating call run while this one waits. Returns whether this call held the lane.
    pub(crate) fn release_lane(&self) -> bool {
        let held = self.call.lane.swap(false, Ordering::SeqCst);
        if held {
            self.core.lane.leave();
        }
        held
    }
    /// Runs something that waits for a person. Other mutating calls may run meanwhile.
    pub fn waiting<R>(&self, f: impl FnOnce() -> R) -> R {
        let held = self.release_lane();
        let r = f();
        if held {
            self.core.lane.reenter();
            self.call.lane.store(true, Ordering::SeqCst);
        }
        r
    }
    /// Runs `f` as a job and answers in the way this client can follow: a task, the final result if it is there within `wait_ms`, or a job id to wait on.
    /// Once the answer has named it the job does not depend on this call or connection: it goes on when they end. A call that is cancelled before
    /// takes its job with it: nobody would know of it.
    pub fn job(&self, title: &str, f: impl FnOnce(&JobCtx) -> Result<ToolOutput> + Send + 'static) -> Result<ToolOutput> {
        self.check()?;
        let name = self.tool();
        let tasks = self.call.client.has_tasks();
        let id = self.core.jobs.launch(&self.call.client.name, name, title, if tasks { self.call.client.capabilities.clone() } else { Value::Null }, f);
        let jobs = self.core.jobs.clone();
        let own = id.clone();
        self.call.life.owns(move || _ = jobs.abandon(&own));
        self.release_lane();
        if tasks {
            return Ok(ToolOutput { task: Some(id), ..Default::default() });
        }
        let Some(info) = self.wait_job(&id, self.wait_ms) else { pn_base::bail!("The job disappeared.") };
        if info.state.done() {
            return Ok(self.core.jobs.output(&id).unwrap_or_else(|| Ok(ToolOutput::error("The job left no result.")))?);
        }
        let (summary, how) = (info.summary(), self.core.cfg.job_hint(&id));
        // for who reads values as for who reads texts: what there is now is a job, and no result
        let mut m = info.to_json();
        m["next"] = json!(format!("{how} to wait for the result."));
        Ok(ToolOutput::text(format!(
            "{title} is still running: job_id {id}, {summary}. {how} to wait for the result. The job goes on if you do something else."
        ))
        .and_json(m))
    }
    fn wait_job(&self, id: &str, ms: u64) -> Option<JobInfo> {
        let (mut last, mut told) = (0.0, 0);
        self.core.jobs.wait(id, Duration::from_millis(ms.min(MAX_WAIT_MS)), &|| self.is_cancelled(), &mut |i| {
            if i.progress > last {
                last = i.progress;
                let mut text = i.summary();
                // what was found since the last time is part of the news
                if let Some(r) = i.partial.last().filter(|_| i.partial.len() > told) {
                    told = i.partial.len();
                    let r: String = r.to_string().chars().take(400).collect();
                    text += &format!("; {told} results so far, the last: {r}");
                }
                self.progress(i.progress, 1.0, &text);
            }
        })
    }
    /// Long poll: the state of a job, and its result once it is there. Returns early when the job ends.
    pub fn job_wait(&self, id: &str, wait_ms: u64) -> Result<ToolOutput> {
        let Some(info) = self.wait_job(id, wait_ms) else { return no_job(id) };
        let mut m = info.to_json();
        let mut out = ToolOutput::default();
        match self.core.jobs.output(id) {
            Some(Ok(o)) if info.state.done() && !o.is_error => {
                let text = o.all_text();
                let v = o.structured.unwrap_or_else(|| if text.is_empty() { json!("Done.") } else { text.into() });
                m["result"] = v;
                out.content = o.content;
                out.content.retain(|c| !matches!(c.body, crate::content::Body::Text(_)));
            }
            _ if !info.state.done() => m["next"] = json!(format!("{} to keep waiting.", self.core.cfg.job_hint(id))),
            _ => {}
        }
        Ok(out.and_json(m))
    }
    pub fn job_list(&self, limit: usize) -> ToolOutput {
        let all = self.core.jobs.list();
        if all.is_empty() {
            return "No jobs.".into();
        }
        let line = |i: &JobInfo| {
            let more = if i.state.done() { i.message.clone() } else { i.summary() };
            format!("{} {} {}{}{more}", i.id, i.state.as_str(), i.title, if more.is_empty() { "" } else { ": " })
        };
        let shown: Vec<String> = all.iter().take(limit).map(line).collect();
        format!("{} of {} jobs, newest first:\n{}", shown.len(), all.len(), shown.join("\n")).into()
    }
    /// Asks a job to stop and waits a moment for it to do so.
    pub fn job_cancel(&self, id: &str) -> Result<ToolOutput> {
        self.core.jobs.cancel(id);
        match self.core.jobs.wait(id, Duration::from_secs(2), &|| self.is_cancelled(), &mut |_| {}) {
            Some(i) => Ok(i.to_json().into()),
            None => no_job(id),
        }
    }
}
fn no_job<T>(id: &str) -> Result<T> {
    pn_base::bail!(
        "No job {id:?}. Finished jobs are forgotten after 24 hours or when the app restarts. List the jobs to find the right id."
    )
}

// ------------------------------------------------------------------ sealed request state
fn seal(key: &[u8; 32], binding: &str, answers: &Map<String, Value>, state: &Value) -> String {
    let body = json!({"v": 1, "b": binding, "e": now() + STATE_TTL, "a": answers, "s": state}).to_string();
    let mac = hmac_sha256(key, body.as_bytes());
    format!("{}.{}", b64url(body.as_bytes()), b64url(&mac))
}
fn unseal(key: &[u8; 32], s: &str, binding: &str) -> Option<(Map<String, Value>, Value)> {
    let (body, mac) = s.split_once('.')?;
    let body = b64url_strict(body)?;
    if !ct_eq(&b64url_strict(mac)?, &hmac_sha256(key, &body)) {
        return None;
    }
    let mut v: Value = serde_json::from_slice(&body).ok()?;
    let fresh = v["v"] == 1 && v["b"] == binding && v["e"].as_u64()? >= now();
    let Value::Object(answers) = v["a"].take() else { return None };
    fresh.then(|| (answers, v["s"].take()))
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sealing() {
        let (key, a) = ([7; 32], Map::from_iter([("k".to_string(), json!(1))]));
        let s = seal(&key, "tool", &a, &json!({"round": 2}));
        assert_eq!(unseal(&key, &s, "tool"), Some((a, json!({"round": 2}))));
        assert!(unseal(&key, &s, "other").is_none() && unseal(&[8; 32], &s, "tool").is_none());
        let cut = &s[..s.len() - 1];
        for bad in [
            format!("{s}A"),
            format!("{s}="),
            cut.to_string(),
            format!("A{s}"),
            s.replace('.', ""),
            String::new(),
            ".".into(),
            s.replacen('e', "f", 1),
        ] {
            assert!(unseal(&key, &bad, "tool").is_none(), "{bad}");
        }
        for i in 0..s.len() {
            let mut b = s.clone().into_bytes();
            b[i] = if b[i] == b'A' { b'B' } else { b'A' };
            assert!(unseal(&key, std::str::from_utf8(&b).unwrap(), "tool").is_none());
        }
        let body = json!({"v": 1, "b": "tool", "e": 5, "a": {}, "s": null}).to_string();
        let old = format!("{}.{}", b64url(body.as_bytes()), b64url(&hmac_sha256(&key, body.as_bytes())));
        assert!(unseal(&key, &old, "tool").is_none(), "expired");
    }
}
