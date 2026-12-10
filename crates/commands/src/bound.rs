//! A call belongs to the project that was open when it began, by identity: not by its file, which may hold a copy with the same ids by now, and not
//! by ids. What a long call has found out is not written into whatever else is open when it ends (V-6).
use crate::*;
use pn_model::doc::Elsewhere;

/// A project that is open: which opening it is, and how it looked.
#[derive(Clone)]
pub struct Here {
    opened: u64,
    then: ProjectRef,
    /// Who operated the interface then (`Activity::operated_by`): what begins later is still theirs.
    by: Option<String>,
}
impl Here {
    fn now(doc: &Document) -> Here {
        let (opened, then) = doc.here();
        Here { opened, then, by: None }
    }
    /// Whether it is still open.
    pub fn is(&self, doc: &Document) -> bool {
        self.opened == doc.here().0
    }
    /// The identity and the file of the project.
    pub fn film(&self) -> (&str, &str) {
        (&self.then.uuid, &self.then.path)
    }
    /// What it is called.
    pub fn name(&self) -> String {
        Elsewhere::which(&self.then)
    }
    /// Why what was begun for it is not done now.
    pub fn gone(&self, doc: &Document) -> Option<AnyError> {
        doc.snapshot_in(Some(self.opened)).err().and_then(|e| e.downcast::<Elsewhere>().ok()).map(|x| self.not_applied(&x))
    }
    fn not_applied(&self, x: &Elsewhere) -> AnyError {
        anyhow!("not applied: {}, for which this was started, is not open any more; {x}", Elsewhere::which(&self.then))
    }
}
thread_local! {
    /// That of the running call.
    static OF: RefCell<Option<Here>> = const { RefCell::new(None) };
    /// Set by whoever makes calls for a project that was open before.
    static WITHIN: RefCell<Option<Here>> = const { RefCell::new(None) };
}
pub(crate) struct Scope;
impl Drop for Scope {
    fn drop(&mut self) {
        OF.set(None)
    }
}
/// The outermost call of a thread begins.
pub(crate) fn enter(doc: &Document, within: Option<Here>) -> Scope {
    let now = Here::now(doc);
    // what is open now, unless it is for another one
    OF.set(Some(WITHIN.with_borrow(Clone::clone).or(within).filter(|w| w.opened != now.opened).unwrap_or(now)));
    Scope
}
/// The call itself has opened another project: from now on it is about that one.
pub(crate) fn moved_on(doc: &Document) {
    OF.with_borrow_mut(|o| {
        if let Some(o) = o {
            *o = Here::now(doc)
        }
    })
}
/// The call has waited for what was still being done to its project: it begins with that.
pub(crate) fn waited(doc: &Document) {
    OF.with_borrow_mut(|o| {
        if let Some(o) = o
            && let Ok(p) = doc.snapshot_in(Some(o.opened))
        {
            o.then = p
        }
    })
}
/// Calls on an application of its own, made within a call on another one: each is about its own project.
pub(crate) fn apart<R>(doc: &Document, f: impl FnOnce() -> R) -> R {
    struct Back(Option<Here>);
    impl Drop for Back {
        fn drop(&mut self) {
            OF.set(self.0.take())
        }
    }
    let _back = Back(OF.replace(Some(Here::now(doc))));
    f()
}
/// `Document::opened` of the project of the running call.
pub(crate) fn opened() -> Option<u64> {
    OF.with_borrow(|o| o.as_ref().map(|o| o.opened))
}
/// How the project of the running call looked when the call began: what a long call has looked at is not missing because it was deleted since.
pub(crate) fn begun() -> Option<ProjectRef> {
    OF.with_borrow(|o| o.as_ref().map(|o| o.then.clone()))
}
/// The project of the running call as it is now; as it was when the call began when another one is open by now.
pub(crate) fn project(doc: &Document) -> ProjectRef {
    OF.with_borrow(|o| match o {
        Some(o) => doc.snapshot_in(Some(o.opened)).unwrap_or_else(|_| o.then.clone()),
        None => doc.snapshot(),
    })
}
/// Refused when another project is open by now (rehearsals; edits are refused under the lock of the document).
pub(crate) fn still_here(doc: &Document) -> Result<()> {
    doc.snapshot_in(opened()).map(drop).map_err(told)
}
/// The refusal with the name of the project that it was for.
pub(crate) fn told(e: AnyError) -> AnyError {
    let told = e.downcast_ref::<Elsewhere>().and_then(|x| OF.with_borrow(|o| o.as_ref().map(|o| o.not_applied(x))));
    told.unwrap_or(e)
}
impl App {
    /// The project that is open now, for work that begins later or takes several calls.
    pub fn here(&self) -> Here {
        Here { by: Some(self.activity.operated_by()), ..Here::now(&self.engine.doc) }
    }
    /// Calls for a project that was open before: when another one has taken its place, they read it as it was and change nothing.
    pub fn for_project<R>(&self, here: &Here, f: impl FnOnce() -> R) -> R {
        struct Back(Option<Here>);
        impl Drop for Back {
            fn drop(&mut self) {
                WITHIN.set(self.0.take())
            }
        }
        let _back = Back(WITHIN.replace(Some(here.clone())));
        match &here.by {
            Some(who) => self.activity.for_driver(who.clone(), f),
            None => f(),
        }
    }
}
/// A long call could not end as it should: where what it has found out is all the same.
pub(crate) fn kept<R>(r: Result<R>, place: impl FnOnce() -> String) -> Result<R> {
    r.map_err(|e| anyhow!("{e:#}. {}", place()))
}
/// How much of a clip has to be as it was when it was looked at.
#[derive(Copy, Clone, PartialEq)]
pub(crate) enum Same {
    /// What it shows at all.
    Media,
    /// And which part of it, how fast.
    Part,
    /// And where it lies.
    Place,
}
/// What a long call has found out about some clips, when it ends: those that are still what was looked at, and why the others are left alone.
#[derive(Default)]
pub(crate) struct Left(Vec<Value>);
impl Left {
    /// The clip as it is now, or None: it is named in the result.
    pub fn clip<'a>(&mut self, p: &'a mut Project, seq: &Sequence, id: Id, same: Same) -> Option<&'a mut Clip> {
        let then = seq.clip(id)?;
        match changed(p, seq.id, then, same) {
            Some(why) => {
                self.0.push(json!({"clip": format!("clip:{}", id), "name": then.name, "reason": why}));
                None
            }
            None => p.clip_mut(seq.id, id).ok(),
        }
    }
    /// The media item, the same.
    pub fn media<'a>(&mut self, p: &'a mut Project, id: Id, name: &str) -> Option<&'a mut MediaItem> {
        if !p.media.contains_key(&id) {
            self.0.push(json!({"media": format!("media:{}", id), "name": name, "reason": "it was removed meanwhile"}));
            return None;
        }
        p.media_mut(id).ok()
    }
    /// Whether it was left alone.
    pub fn has(&self, id: Id) -> bool {
        self.0.iter().any(|v| v["clip"] == format!("clip:{}", id) || v["media"] == format!("media:{}", id))
    }
    /// Nothing is left to change: an error with the reasons.
    pub fn some(&self, done: usize) -> Result<()> {
        let why = || self.0.iter().take(5).map(|v| format!("{} {}", v["clip"].as_str().or(v["media"].as_str()).unwrap_or(""), v["reason"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("; ");
        ensure!(done > 0 || self.0.is_empty(), "nothing was changed: {}", why());
        Ok(())
    }
    /// Says in a result what was left alone.
    pub fn say(self, o: &mut Value) {
        if !self.0.is_empty() {
            o["not_applied"] = json!(self.0)
        }
    }
}
/// The same where there is one clip.
pub(crate) fn same(p: &Project, seq: Id, then: &Clip, same: Same) -> Result<()> {
    match changed(p, seq, then, same) {
        Some(why) => bail!("clip:{} '{}': {why}; nothing was changed", then.id, then.name),
        None => Ok(()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A call is for what is open when it begins; when it opens another project itself, for that one.
    #[test]
    fn a_call_that_opens_a_project_goes_on_with_it() {
        let doc = Document::new(Project { name: "one".into(), ..Default::default() });
        assert!(opened().is_none() && still_here(&doc).is_ok());
        let call = enter(&doc, None);
        assert!(still_here(&doc).is_ok() && project(&doc).name == "one");
        doc.reset(Project { name: "two".into(), ..Default::default() });
        let e = still_here(&doc).unwrap_err().to_string();
        assert!(e.contains("'one'") && e.contains("'two'") && project(&doc).name == "one", "{e}");
        moved_on(&doc);
        assert!(still_here(&doc).is_ok() && project(&doc).name == "two" && begun().is_some_and(|p| p.name == "two"));
        drop(call);
        assert!(opened().is_none());
    }
}
fn changed(p: &Project, seq: Id, then: &Clip, same: Same) -> Option<&'static str> {
    let Some(s) = p.seq(seq) else { return Some("its timeline was deleted meanwhile") };
    let Some(now) = s.clip(then.id) else { return Some("it was deleted meanwhile") };
    let shows = |c: &Clip| (c.kind, c.media, c.sequence, c.stream);
    if shows(now) != shows(then) {
        return Some("it shows something else by now");
    }
    let part = |c: &Clip| (c.src_in, c.speed.to_bits(), c.reverse, c.freeze, c.remap.clone(), c.key_origin);
    if same != Same::Media && part(now) != part(then) {
        return Some("it was slipped or retimed meanwhile");
    }
    (same == Same::Place && (now.start, now.dur) != (then.start, then.dur)).then_some("it was moved or trimmed meanwhile")
}
