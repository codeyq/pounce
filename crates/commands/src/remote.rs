//! Agents of other machines (mcp-remote), as the commands know them: who is paired, who waits, and what a paired device may do. The server itself is the
//! application's (`RemoteHost`): it listens only while the person has switched it on (`doors`).
use crate::scopes::Scope;
use crate::*;
use std::collections::BTreeSet;

/// Names of paired devices begin so.
pub const PREFIX: &str = "remote ";
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paired {
    pub id: String,
    pub name: String,
    pub from: String,
    pub scopes: Vec<String>,
    pub paired: u64,
    pub used: u64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waiting {
    pub id: String,
    pub name: String,
    pub from: String,
    pub scopes: Vec<String>,
    pub seconds_left: u64,
    /// The host that the key to this Mac is sent to; empty: the device that asks.
    pub to: String,
}
/// The server for agents of other machines.
pub trait RemoteHost: Send + Sync {
    /// Address, fingerprint of the certificate, the file of it; none while it does not listen.
    fn place(&self) -> Option<(String, String, String)>;
    /// Those that are paired, while it listens: what they may do, they may then.
    fn devices(&self) -> Vec<Paired>;
    /// The same while it does not listen as well: to be seen, and to be taken off.
    fn kept(&self) -> Vec<Paired> {
        self.devices()
    }
    fn waiting(&self) -> Vec<Waiting>;
    fn approve(&self, code: &str, scopes: &[String]) -> Result<String>;
    fn refuse(&self, id: &str) -> bool;
    fn forget(&self, id: &str) -> bool;
}
/// What an agent may do because of where it is: of a device of another machine what it was paired for, and nothing when it is not known.
pub(crate) fn limit(app: &App, client: &str) -> Option<BTreeSet<Scope>> {
    if !client.starts_with(PREFIX) {
        return None;
    }
    // (two devices may be called the same here: then it is what both of them may do)
    let s = called(app, client).into_iter().map(|d| d.scopes).reduce(|a, b| a.into_iter().filter(|s| b.contains(s)).collect()).unwrap_or_default();
    Some(scopes::ALL.into_iter().filter(|x| s.iter().any(|n| n == x.id())).collect())
}
/// The paired devices whose name is this one, as their calls have it (`doors::agent_name`).
fn called(app: &App, client: &str) -> Vec<Paired> {
    let h = app.remote.read().clone();
    h.map(|h| h.devices()).unwrap_or_default().into_iter().filter(|d| d.name == client || doors::agent_name(&d.name) == client).collect()
}
/// Which paired device comes under a name at this moment (two may have had it, one after the other). None: none, or it is no device of another machine.
pub fn identity(app: &App, client: &str) -> Option<String> {
    if !client.starts_with(PREFIX) {
        return None;
    }
    let mut ids: Vec<String> = called(app, client).into_iter().map(|d| d.id).collect();
    ids.sort();
    (!ids.is_empty()).then(|| ids.join(" "))
}
/// A name is no device: another one that comes under it has nothing of the first, whose things came from elsewhere from then on. (Whoever removes a device says so at
/// once; this is for whatever way it went, also while Pounce was not open.) True: it is another one than before.
pub(crate) fn know(app: &App, client: &str) -> bool {
    let Some(id) = identity(app, client).filter(|id| app.known.lock().get(client) != Some(id)) else { return false };
    let new = makers::device(client).is_some_and(|was| was != id);
    if new {
        app.forget_agent(client)
    }
    app.known.lock().insert(client.into(), id);
    new
}
/// Something is made by these: which device that is, it is known by.
pub(crate) fn makes(app: &App, by: &str) {
    for w in by.strip_prefix("agent:").into_iter().flat_map(activity::each).filter(|w| w.starts_with(PREFIX)) {
        know(app, w);
        if let Some(Err(e)) = identity(app, w).map(|id| makers::is_device(w, &id)) {
            logw!("remote", "'{w}': {e:#}")
        }
    }
}
/// Who made something, as it is today: of a device that is another one by now, nobody.
pub(crate) fn as_paired<'a>(app: &App, by: &'a str) -> std::borrow::Cow<'a, str> {
    let Some(who) = by.strip_prefix("agent:").filter(|w| w.contains(PREFIX)) else { return by.into() };
    match activity::each(who).filter(|w| w.starts_with(PREFIX)).find(|w| know(app, w)) {
        Some(w) => makers::without(by, w, "what it left", "").unwrap_or_else(|| by.into()).into(),
        None => by.into(),
    }
}
impl App {
    /// An agent that is removed has no reach any more: what was allowed to it, what it has put on controls, what the settings say of it, what it has begun and what it
    /// listens to ends; what else it has made came from elsewhere from then on. Another one may come under its name, and has nothing of it.
    pub fn forget_agent(&self, client: &str) {
        self.known.lock().remove(client);
        self.activity.forget(client);
        let its = |by: &str| activity::each(by.strip_prefix("agent:").unwrap_or(by)).any(|w| w == client);
        if its(&self.engine.voice.agent()) {
            self.engine.voice.let_go()
        }
        if its(&self.engine.chase.agent()) {
            self.engine.chase.stop()
        }
        self.engine.exporter.cancel_by(&|by| its(by));
        self.scripts.stop_by(&its);
        let gone = |by: &str, name: &str, hash: &str| makers::without(by, client, name, hash);
        let all: [(&str, Result<()>); 7] = [
            ("what it put on controls", self.control.forget(client)),
            ("its macros", tools::macros::orphaned(&gone)),
            ("its scripts", scripts::orphaned(&gone)),
            ("its hooks", hooks::orphaned(&gone)),
            // (known by who wrote them: before that is forgotten)
            ("its workflows", tools::recipes_forgotten(&its)),
            ("its texts", makers::orphaned(client)),
            ("what the settings say of it", scopes::forgotten(self, client)),
        ];
        for (what, e) in all.into_iter().filter_map(|x| Some((x.0, x.1.err()?))) {
            logw!("remote", "'{client}' was removed, but not {what}: {e:#}")
        }
    }
    /// The agents that have done or left something here.
    pub(crate) fn agents(&self) -> BTreeSet<String> {
        let mut by: Vec<String> = self.activity.log().into_iter().map(|o| format!("agent:{}", o.client)).collect();
        by.extend(makers::all());
        by.extend(tools::macros::makers());
        by.extend(scripts::list().into_iter().flatten().map(|k| k.by));
        by.extend(hooks::all().unwrap_or_default().into_iter().map(|h| h.by));
        by.extend(self.control.kept().unwrap_or_default().profiles.into_iter().flat_map(|p| p.bindings).map(|b| b.by));
        by.iter().filter_map(|b| b.strip_prefix("agent:")).flat_map(activity::each).map(str::to_string).collect()
    }
    pub fn set_remote(&self, h: Option<Arc<dyn RemoteHost>>) {
        *self.remote.write() = h
    }
}
