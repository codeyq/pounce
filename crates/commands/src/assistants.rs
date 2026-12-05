//! Assistants on this Mac that speak MCP: which are there, what their settings say of Pounce, writing that into them once the person has seen what will be
//! written, and whether it works. Only the entry of Pounce is touched: everything else in the file stays byte for byte, a copy of it as it was is kept
//! beside it, and what cannot be read for certain is left alone. Nothing is sent anywhere. In a sandbox (`POUNCE_HOME`, `Home`: tests, agents) the home
//! that is looked into is a folder of the sandbox, never the person's.
use crate::*;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Name of the entry.
const NAME: &str = "pounce";
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum How {
    /// JSON: an object of servers under this name; the second: entries say that they are programs.
    Json(&'static str, bool),
    /// TOML: a table per server.
    Toml,
}
pub struct Assistant {
    pub id: &'static str,
    pub name: &'static str,
    /// Its settings, from the home folder.
    pub file: &'static str,
    how: How,
    /// It is here when one of these is.
    marks: &'static [&'static str],
}
pub const ALL: [Assistant; 7] = [
    Assistant { id: "claude_desktop", name: "Claude Desktop", file: "Library/Application Support/Claude/claude_desktop_config.json", how: How::Json("mcpServers", false), marks: &["Library/Application Support/Claude", "/Applications/Claude.app"] },
    Assistant { id: "claude_code", name: "Claude Code", file: ".claude.json", how: How::Json("mcpServers", false), marks: &[".claude.json", ".claude"] },
    Assistant { id: "cursor", name: "Cursor", file: ".cursor/mcp.json", how: How::Json("mcpServers", false), marks: &[".cursor", "/Applications/Cursor.app"] },
    Assistant { id: "vscode", name: "VS Code", file: "Library/Application Support/Code/User/mcp.json", how: How::Json("servers", true), marks: &["Library/Application Support/Code", "/Applications/Visual Studio Code.app"] },
    Assistant { id: "windsurf", name: "Windsurf", file: ".codeium/windsurf/mcp_config.json", how: How::Json("mcpServers", false), marks: &[".codeium/windsurf", "/Applications/Windsurf.app"] },
    Assistant { id: "gemini", name: "Gemini CLI", file: ".gemini/settings.json", how: How::Json("mcpServers", false), marks: &[".gemini"] },
    Assistant { id: "codex", name: "Codex", file: ".codex/config.toml", how: How::Toml, marks: &[".codex"] },
];
/// The home that is looked into.
pub fn root() -> PathBuf {
    sandbox().map_or_else(home_dir, |h| h.join("Assistants"))
}
fn place(p: &str) -> PathBuf {
    match p.strip_prefix('/') {
        // programs of everybody on this Mac: of the sandbox, in one
        Some(rest) if sandbox().is_some() => root().join(rest),
        Some(_) => p.into(),
        None => root().join(p),
    }
}
/// What the settings of an assistant say of Pounce.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Nothing.
    Absent,
    /// This program.
    Connected,
    /// Another one by that name.
    Other(String),
    /// They cannot be read, or not for certain; why.
    Unreadable(String),
}
impl State {
    fn word(&self) -> &'static str {
        match self {
            State::Absent => "not_connected",
            State::Connected => "connected",
            State::Other(_) => "other",
            State::Unreadable(_) => "unreadable",
        }
    }
}
pub fn exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "pounce".into())
}
impl Assistant {
    pub fn find(id: &str) -> Result<&'static Assistant> {
        ALL.iter().find(|a| a.id == id).with_context(|| format!("there is no assistant '{id}'. Known: {}", ALL.iter().map(|a| a.id).collect::<Vec<_>>().join(", ")))
    }
    pub fn path(&self) -> PathBuf {
        place(self.file)
    }
    pub fn installed(&self) -> bool {
        self.marks.iter().any(|m| place(m).exists())
    }
    fn entry(&self) -> Value {
        match self.how {
            How::Json(_, true) => json!({"type": "stdio", "command": exe(), "args": ["mcp"]}),
            _ => json!({"command": exe(), "args": ["mcp"]}),
        }
    }
    /// The entry as it stands in the file.
    pub fn text(&self) -> String {
        match self.how {
            How::Json(k, _) => serde_json::to_string_pretty(&json!({k: {NAME: self.entry()}})).unwrap_or_default(),
            How::Toml => table(),
        }
    }
    fn read(&self) -> Result<Option<String>> {
        match std::fs::read_to_string(self.path()) {
            Ok(t) => Ok(Some(t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => bail!("{} cannot be read: {e}", self.path().display()),
        }
    }
    fn state_of(&self, text: Option<&str>) -> State {
        let said = match self.how {
            How::Json(k, _) => Doc::new(text.unwrap_or("")).map(|d| d.value[k][NAME]["command"].as_str().map(String::from).or(d.value[k].get(NAME).map(|_| String::new()))),
            How::Toml => toml(text.unwrap_or("")).map(|t| t.map(|(a, b)| command_of(&text.unwrap_or("")[a..b]))),
        };
        match said {
            Err(e) => State::Unreadable(format!("{e:#}")),
            Ok(None) => State::Absent,
            Ok(Some(c)) if c == exe() => State::Connected,
            Ok(Some(c)) => State::Other(c),
        }
    }
    pub fn state(&self) -> State {
        match self.read() {
            Ok(t) => self.state_of(t.as_deref()),
            Err(e) => State::Unreadable(format!("{e:#}")),
        }
    }
    /// The file with the entry, or without it.
    fn composed(&self, text: Option<&str>, with: bool) -> Result<String> {
        let old = text.unwrap_or("");
        let new = match self.how {
            How::Json(k, _) => Doc::new(old)?.with(k, with.then(|| self.entry()))?,
            How::Toml => {
                let mut t = old.to_string();
                match toml(old)? {
                    Some((a, b)) => t.replace_range(a..b, &if with { format!("{}\n", table()) } else { String::new() }),
                    None if with => {
                        if !t.is_empty() && !t.ends_with('\n') {
                            t.push('\n')
                        }
                        if !t.is_empty() {
                            t.push('\n')
                        }
                        t += &format!("{}\n", table())
                    }
                    None => {}
                }
                t
            }
        };
        // what was made says what it should, and nothing else in it is another
        let want = if with { State::Connected } else { State::Absent };
        ensure!(self.state_of(Some(&new)) == want, "{} could not be composed", self.path().display());
        if let How::Json(k, _) = self.how {
            let (mut a, mut b) = (Doc::new(old)?.value, Doc::new(&new)?.value);
            for v in [&mut a, &mut b] {
                if let Some(o) = v[k].as_object_mut() {
                    o.remove(NAME);
                }
                if v[k].as_object().is_some_and(|o| o.is_empty()) || v[k].is_null() {
                    v.as_object_mut().map(|o| o.remove(k));
                }
            }
            ensure!(a == b, "{} could not be composed", self.path().display());
        }
        Ok(new)
    }
    /// Writes the entry into its settings, or takes it out; the copy of what was there. None: it was so already.
    fn write(&self, with: bool) -> Result<Option<(PathBuf, Option<PathBuf>)>> {
        // settings that are kept elsewhere and linked to are written where they are
        let at = std::fs::canonicalize(self.path()).unwrap_or_else(|_| self.path());
        let seen = Seen::of(&at);
        let text = self.read()?;
        let state = self.state_of(text.as_deref());
        if state == if with { State::Connected } else { State::Absent } {
            return Ok(None);
        }
        if let State::Unreadable(why) = &state {
            bail!("the settings of {} are not changed: {why}. Nothing was written", self.name)
        }
        let new = self.composed(text.as_deref(), with)?;
        let mode = std::fs::metadata(&at).ok().map(|m| m.permissions());
        ensure!(mode.as_ref().is_none_or(|m| !m.readonly()), "{} is read-only. Nothing was written", at.display());
        if let Some(d) = at.parent() {
            std::fs::create_dir_all(d)?;
        }
        let put = |to: &Path, bytes: &[u8], taken: Taken| -> Result<PathBuf> {
            let mut o = Output::create(to, taken)?;
            if let Some(m) = &mode {
                // (it may hold keys of other servers)
                std::fs::set_permissions(o.temporary(), m.clone())?;
            }
            o.write_all(bytes)?;
            o.commit()
        };
        let copy = match &text {
            Some(t) => Some(put(&at.with_file_name(format!("{}.before-pounce", file_name(&at.to_string_lossy()))), t.as_bytes(), Taken::Number)?),
            None => None,
        };
        let done = put(&at, new.as_bytes(), Taken::OnlyOrFail(seen)).with_context(|| format!("{} was changed meanwhile", at.display()))?;
        Ok(Some((done, copy)))
    }
}
// ------------------------------------------------------------------ JSON, byte for byte
/// A JSON object with the places of its parts.
struct Doc<'a> {
    text: &'a str,
    value: Value,
}
/// A member of an object: where its name begins, its value and its end.
struct Member {
    key: String,
    from: usize,
    value: (usize, usize),
}
impl<'a> Doc<'a> {
    fn new(text: &'a str) -> Result<Doc<'a>> {
        if text.trim().is_empty() {
            return Ok(Doc { text: "", value: json!({}) });
        }
        // (comments, and whatever else is no JSON, are not guessed at)
        let value: Value = serde_json::from_str(text).map_err(|e| anyhow!("it is no plain JSON ({e})"))?;
        ensure!(value.is_object(), "it is no JSON object");
        Ok(Doc { text, value })
    }
    /// Members of the object that begins at a place, and the place of its closing bracket.
    fn members(&self, at: usize) -> Result<(Vec<Member>, usize)> {
        let b = self.text.as_bytes();
        let blank = |mut i: usize| {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1
            }
            i
        };
        let string = |mut i: usize| -> Result<usize> {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 }
            }
            ensure!(i < b.len(), "it ends inside of a text");
            Ok(i + 1)
        };
        ensure!(b.get(at) == Some(&b'{'), "it is no JSON object");
        let (mut out, mut i) = (vec![], blank(at + 1));
        while b.get(i) == Some(&b'"') {
            let end = string(i)?;
            let key: String = serde_json::from_str(&self.text[i..end])?;
            let v = blank(end);
            ensure!(b.get(v) == Some(&b':'), "it is no JSON object");
            let v = blank(v + 1);
            // to the comma or the bracket behind it
            let (mut e, mut deep) = (v, 0usize);
            while e < b.len() {
                match b[e] {
                    b'"' => {
                        e = string(e)?;
                        continue;
                    }
                    b'{' | b'[' => deep += 1,
                    b'}' | b']' if deep == 0 => break,
                    b'}' | b']' => deep -= 1,
                    b',' if deep == 0 => break,
                    _ => {}
                }
                e += 1
            }
            let last = v + self.text[v..e].trim_end().len();
            out.push(Member { key, from: i, value: (v, last) });
            i = blank(e);
            if b.get(i) == Some(&b',') {
                i = blank(i + 1)
            }
        }
        ensure!(b.get(i) == Some(&b'}'), "it is no JSON object");
        Ok((out, i))
    }
    /// The text with the entry of Pounce in the object `k`, or without it.
    fn with(&self, k: &str, entry: Option<Value>) -> Result<String> {
        let unit = self.text.lines().find_map(|l| { let n = l.len() - l.trim_start().len(); (n > 0 && n < l.len()).then(|| l[..n].to_string()) }).unwrap_or_else(|| "  ".into());
        let pretty = |v: &Value, depth: usize| -> String {
            let mut out = vec![];
            let f = serde_json::ser::PrettyFormatter::with_indent(unit.as_bytes());
            let mut s = serde_json::Serializer::with_formatter(&mut out, f);
            let _ = serde::Serialize::serialize(v, &mut s);
            String::from_utf8_lossy(&out).replace('\n', &format!("\n{}", unit.repeat(depth)))
        };
        if self.text.is_empty() {
            return Ok(match entry {
                Some(e) => pretty(&json!({k: {NAME: e}}), 0) + "\n",
                None => String::new(),
            });
        }
        let top = self.text.find('{').context("it is no JSON object")?;
        let (all, end) = self.members(top)?;
        ensure!(all.iter().filter(|m| m.key == k).count() < 2, "it has {k} twice");
        let mut t = self.text.to_string();
        // behind the last member of an object, or as its first
        let add = |t: &mut String, (list, end): (&[Member], usize), key: &str, v: &str, depth: usize| match list.last() {
            Some(m) => t.insert_str(m.value.1, &format!(",\n{}{}: {v}", unit.repeat(depth), json!(key))),
            None => {
                let open = t[..end].rfind('{').unwrap_or(0) + 1;
                t.replace_range(open..end, &format!("\n{}{}: {v}\n{}", unit.repeat(depth), json!(key), unit.repeat(depth - 1)))
            }
        };
        let Some(own) = all.iter().find(|m| m.key == k) else {
            if let Some(e) = entry {
                add(&mut t, (&all, end), k, &pretty(&json!({NAME: e}), 1), 1)
            }
            return Ok(t);
        };
        ensure!(self.value[k].is_object(), "its {k} is no object");
        let (list, end) = self.members(own.value.0)?;
        ensure!(list.iter().filter(|m| m.key == NAME).count() < 2, "it has {NAME} twice");
        match (list.iter().position(|m| m.key == NAME), entry) {
            (Some(i), Some(e)) => t.replace_range(list[i].value.0..list[i].value.1, &pretty(&e, 2)),
            (None, Some(e)) => add(&mut t, (&list, end), NAME, &pretty(&e, 2), 2),
            (Some(i), None) => match (i + 1 < list.len(), i > 0) {
                (true, _) => t.replace_range(list[i].from..list[i + 1].from, ""),
                (false, true) => t.replace_range(list[i - 1].value.1..list[i].value.1, ""),
                (false, false) => t.replace_range(own.value.0 + 1..end, ""),
            },
            (None, None) => {}
        }
        Ok(t)
    }
}
// ------------------------------------------------------------------ TOML, by its lines
fn table() -> String {
    format!("[mcp_servers.{NAME}]\ncommand = {}\nargs = [\"mcp\"]", Value::String(exe()))
}
/// Where the table of Pounce stands.
fn toml(t: &str) -> Result<Option<(usize, usize)>> {
    let head = format!("[mcp_servers.{NAME}]");
    let sub = format!("[mcp_servers.{NAME}.");
    let (mut from, mut to, mut at, mut section) = (None, t.len(), 0, String::new());
    for l in t.split_inclusive('\n') {
        let x = l.trim();
        if x.starts_with('[') {
            section = x.to_string();
            if x == head {
                ensure!(from.is_none(), "it has {head} twice");
                from = Some(at)
            } else if from.is_some() && to == t.len() && !x.starts_with(&sub) {
                to = at
            }
        }
        // the same said in another way
        let other = section.is_empty() && x.starts_with("mcp_servers") || section == "[mcp_servers]" && x.trim_start_matches(['"', '\'']).starts_with(NAME) || x.starts_with("[mcp_servers.\"pounce") || x.starts_with("[ mcp_servers");
        ensure!(!other, "it names its servers in a way that is not understood here: \"{x}\"");
        at += l.len();
    }
    let Some(from) = from else { return Ok(None) };
    ensure!(!t[from..].contains("\"\"\"") && !t[from..].contains("'''"), "it has texts of several lines, which are not understood here");
    // blank lines before the next table belong to it
    let own = t[from..to].trim_end().len();
    let keep = from + own + t[from + own..to].find('\n').map_or(to - from - own, |n| n + 1);
    Ok(Some((from, keep.min(to))))
}
fn command_of(t: &str) -> String {
    let line = t.lines().find_map(|l| l.trim().strip_prefix("command")?.trim_start().strip_prefix('=').map(|v| v.trim().to_string())).unwrap_or_default();
    serde_json::from_str::<String>(&line).unwrap_or_else(|_| line.trim_matches('\'').to_string())
}
// ------------------------------------------------------------------ the connection
/// What answered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub name: String,
    pub version: String,
    pub protocol: String,
    pub tools: usize,
    pub ms: u64,
}
/// Starts a server as an assistant does, says hello, asks for its commands and lets it go.
pub fn handshake(command: &str, args: &[&str], patience: Duration) -> Result<Answer> {
    use std::process::{Command, Stdio};
    let t0 = Instant::now();
    let mut child = Command::new(command).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().with_context(|| format!("{command} cannot be started"))?;
    let (mut to, from) = (child.stdin.take().context("no way in")?, child.stdout.take().context("no way out")?);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for l in BufReader::new(from).lines() {
            let Ok(l) = l else { return };
            if tx.send(l).is_err() {
                return;
            }
        }
    });
    let left = || patience.saturating_sub(t0.elapsed());
    let mut ask = |id: u64, method: &str, params: Value| -> Result<Value> {
        if id > 1 {
            writeln!(to, "{}", json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).context("it does not listen")?;
        }
        writeln!(to, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).context("it does not listen")?;
        to.flush()?;
        loop {
            let l = rx.recv_timeout(left()).map_err(|e| match e {
                std::sync::mpsc::RecvTimeoutError::Timeout => anyhow!("it did not answer in {:.0} s", patience.as_secs_f64()),
                _ => anyhow!("it ended without an answer"),
            })?;
            // (what it says besides)
            let Ok(v) = serde_json::from_str::<Value>(&l) else { bail!("what it says is no MCP: \"{}\"", l.chars().take(80).collect::<String>()) };
            if v["id"] == json!(id) {
                ensure!(v["error"].is_null(), "it refuses: {}", v["error"]["message"].as_str().unwrap_or("no reason"));
                return Ok(v["result"].clone());
            }
        }
    };
    let r = (|| -> Result<Answer> {
        let hello = ask(1, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "pounce-setup", "version": env!("CARGO_PKG_VERSION")}}))?;
        let list = ask(2, "tools/list", json!({}))?;
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        Ok(Answer { name: text(&hello["serverInfo"]["name"]), version: text(&hello["serverInfo"]["version"]), protocol: text(&hello["protocolVersion"]), tools: list["tools"].as_array().map_or(0, Vec::len), ms: t0.elapsed().as_millis() as u64 })
    })();
    // it ends when nobody speaks to it any more
    drop(to);
    let end = Instant::now();
    while end.elapsed() < Duration::from_secs(10) && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(10));
    }
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
        let _ = child.wait();
    }
    r
}
// ------------------------------------------------------------------ the command
fn told(a: &Assistant) -> Value {
    let s = a.state();
    let mut o = json!({"id": a.id, "name": a.name, "installed": a.installed(), "state": s.word(), "config": a.path()});
    match s {
        State::Other(c) => o["command"] = json!(c),
        State::Unreadable(why) => o["why"] = json!(why),
        _ => {}
    }
    o
}
/// What a person at the terminal is asked for: this, once.
pub fn consent(op: &str, id: &str) -> String {
    format!("assistants {op} {id}")
}
impl Assistant {
    /// An agent of this name is this program, as far as names say: they speak as "claude-code", "cursor-vscode", "Visual Studio Code".
    pub fn speaks(&self, client: &str) -> bool {
        let plain = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
        let also = match self.id {
            "claude_desktop" => "claudeai",
            "vscode" => "visualstudiocode",
            _ => self.id,
        };
        [self.id, also].iter().any(|n| plain(client).starts_with(&plain(n)))
    }
}
pub(crate) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let one = || Assistant::find(a.need("id")?);
    Ok(match a.op() {
        "list" => {
            let v: Vec<Value> = ALL.iter().map(told).collect();
            let rights: serde_json::Map<String, Value> = rights::ALL.iter().map(|r| (r.id().to_string(), json!(rights::state(app, "", *r)))).collect();
            json!({"assistants": v, "command": exe(), "args": ["mcp"], "permissions": rights})
        }
        "show" => {
            let x = one()?;
            let mut o = told(x);
            o["writes"] = json!(x.text());
            o["exists"] = json!(x.path().exists());
            o
        }
        op @ ("connect" | "disconnect") => {
            let x = one()?;
            // the settings of other programs are the person's, and an agent does not let itself in
            let agreed = a.bool("agreed") == Some(true);
            let agent = c.actor.starts_with("agent:") || pn_model::actor().starts_with("agent:") || c.actor == "person" && !crate::doors::person(app, c) || app.activity.driver().is_some();
            ensure!(!agent, "the settings of other programs are changed by the person at this Mac only: in Pounce, the agent mark in the top bar > Connect. Nothing was written");
            if DRY.get() {
                let with = op == "connect";
                let text = x.read()?;
                let done = x.state_of(text.as_deref()) == if with { State::Connected } else { State::Absent };
                return Ok(json!({"id": x.id, "config": x.path(), "would_write": if done { Value::Null } else { json!(x.composed(text.as_deref(), with)?) }}).into());
            }
            ensure!(agreed, "op={op} writes into {}: look at op=show first, then agreed=true. Nothing was written", x.path().display());
            // who types says it at the terminal, or began the session with that word; a list of operations, a batch and another command say it for nobody
            if c.actor != "person" {
                let here = DEPTH.get() <= 1;
                let said = crate::doors::typed(app, c, &app.may_connect, &consent(op, x.id));
                ensure!(
                    here && said,
                    "agreed=true is the word of a person: at a terminal pounce call asks for it, otherwise it is pounce call --allow assistants assistants '...', by itself and not in a batch, a macro or a list of \
                     operations; or in Pounce, the agent mark in the top bar > Connect. Nothing was written"
                );
            }
            ensure!(op == "disconnect" || x.installed(), "{} is not on this Mac: there is nothing to connect. Nothing was written", x.name);
            // (the person has seen where it goes)
            let done = ground::by(ground::Hand::Person, || x.write(op == "connect"))?;
            // who is removed has no reach any more
            if op == "disconnect" && done.is_some() {
                app.agents().iter().filter(|n| x.speaks(n)).for_each(|n| app.forget_agent(n))
            }
            let mut o = told(x);
            o["written"] = json!(done.is_some());
            if let Some((_, Some(copy))) = done {
                o["kept"] = json!(copy);
            }
            o
        }
        _ => {
            let x = one()?;
            let s = x.state();
            ensure!(s == State::Connected, "{} is not connected to this Pounce: op=connect, by the person", x.name);
            let r = handshake(&exe(), &["mcp"], Duration::from_secs(20)).with_context(|| format!("{} cannot reach Pounce", x.name))?;
            json!({"id": x.id, "answers": true, "server": r.name, "version": r.version, "protocol": r.protocol, "tools": r.tools, "ms": r.ms})
        }
    }
    .into())
}
