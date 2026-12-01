//! The journal of the window (7.10): what is not in the project's file, for the next start after a crash. The thread of `pn_model::keeper` writes
//! it, beside everything else that touches the disk: saving, opening and archiving may take their time.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(super) struct Journal {
    /// Nothing is written: the project is only read here, or the window keeps none (tests).
    pub off: AtomicBool,
    g: Mutex<Kept>,
}
#[derive(Default)]
struct Kept {
    /// The session has ended in order.
    ended: bool,
    /// The folder that the next start looks into after a crash.
    marked: PathBuf,
    /// Work without a file that nobody wants.
    unwanted: Option<ProjectRef>,
    /// Why it could not be written; said once.
    failed: Option<String>,
    /// The journal of this opening of the project. Nobody else writes it, and it writes no other one.
    own: Option<Own>,
}
#[derive(Clone)]
struct Own {
    opening: String,
    home: PathBuf,
    file: PathBuf,
}
impl Kept {
    /// The journal of the project that is open now.
    fn own(&self, opening: &str, home: &Path) -> Option<PathBuf> {
        let o = self.own.as_ref().filter(|o| o.opening == opening)?;
        if o.home == home {
            return Some(o.file.clone());
        }
        // its folder came along when the project got a place, or another one
        let f = home.join(o.file.file_name()?);
        (pn_model::identity::journal(&f)?["session"] == o.opening.as_str()).then_some(f)
    }
    /// Of what is open now, which is in its file; not that of a project that was open before.
    fn remove(&mut self, doc: &Document) {
        let opening = doc.opening();
        let moved = self.own(&opening, &versions::home(&doc.snapshot()));
        if let Some(o) = self.own.take_if(|o| o.opening == opening) {
            fault::step("journal");
            for f in std::iter::once(o.file).chain(moved) {
                let _ = std::fs::remove_file(f);
            }
        }
    }
}
/// The whole state. The file says at its beginning where the project belongs, who made what is not in its file, and which session has it.
fn bytes(s: &pn_model::Unkept) -> Result<Vec<u8>> {
    let mut v = serde_json::Map::from_iter([("journal".to_string(), s.header())]);
    if let Value::Object(m) = serde_json::from_str(&serialize::project_bytes(&s.p, None)?)? {
        v.extend(m)
    }
    Ok(Value::Object(v).to_string().into_bytes())
}
fn session(p: &Project, clean: bool, journal: Option<&Path>) {
    let mut v = json!({"path": p.path, "home": versions::home(p), "clean": clean, "at": unix_now()});
    if !clean {
        (v["pid"], v["boot"]) = (json!(std::process::id()), json!(sys::boot_id()));
    }
    if let Some(j) = journal {
        v["journal"] = json!(j)
    }
    let _ = write_atomic(&support_dir().join("session.json"), v.to_string().as_bytes());
}
impl Journal {
    /// From now on every change is kept.
    pub fn begin(self: &Arc<Self>, doc: &Arc<Document>, st: &Arc<Mutex<State>>, wake: &Arc<Mutex<Waker>>) {
        let (me, st, wake) = (self.clone(), st.clone(), wake.clone());
        doc.keep(move |doc, _| {
            let r = me.write(doc);
            if let Some(why) = me.news(&r) {
                push(&st, FileEvent::Unkept(why));
                wake.lock().clone().wake();
            }
            r
        });
    }
    /// Why it failed, unless that was said and has not worked since.
    pub fn news(&self, r: &Result<()>) -> Option<String> {
        let why = r.as_ref().err().map(|e| format!("{e:#}"));
        let was = std::mem::replace(&mut self.g.lock().failed, why.clone());
        why.filter(|w| was.as_ref() != Some(w))
    }
    pub fn write(&self, doc: &Document) -> Result<()> {
        let mut g = self.g.lock();
        // (of one moment: another project may take its place at any time)
        let (now, untouched, dirty) = doc.unsaved_state();
        let p = &now.p;
        if self.off.load(Ordering::Acquire) || g.unwanted.as_ref().is_some_and(|u| Arc::ptr_eq(u, p)) {
            return Ok(());
        }
        versions::settle(p);
        let home = versions::home(p);
        let own = g.own(&now.opening, &home);
        // in no file: changed since it was written, or never written and not empty. Nobody changed what was only opened
        if untouched.is_some() || !dirty && (!p.path.is_empty() || p.media.is_empty() && p.sequences.is_empty()) {
            // what was taken back is not offered after a crash
            if !dirty && let Some(f) = own {
                g.own = None;
                fault::step("journal");
                let _ = std::fs::remove_file(f);
            }
            return Ok(());
        }
        // another session may have left one: that stays what it is
        let first = own.is_none();
        let at = own.unwrap_or_else(|| home.join("journal.pounce"));
        // (the work is kept also when that cannot be written: all folders are looked into once a day)
        if let Err(e) = pn_model::unsaved::point(&home) {
            logw!("files", "{e:#}")
        }
        let file = write_output(&at, &bytes(&now)?, if first { Taken::Number } else { Taken::Replace })?;
        fault::step("journal");
        doc.kept_to(&now.opening, now.rev);
        // the project was opened by somebody else (an agent): the next start has to find it
        if !g.ended && (first || g.marked != home) {
            g.marked = home.clone();
            session(p, false, Some(&file));
        }
        // of this opening before it had a place, or had another one
        let before = g.own.replace(Own { opening: now.opening.clone(), home, file: file.clone() });
        if let Some(b) = before.filter(|b| b.opening == now.opening && b.file != file) {
            let _ = std::fs::remove_file(b.file);
        }
        if first && p.path.is_empty() && doc.opening() == now.opening {
            // a person goes on with work that has no file: it is all in here
            doc.superseded()
        }
        Ok(())
    }
    /// Which project this session works on.
    pub fn mark(&self, p: &Project) {
        let mut g = self.g.lock();
        (g.ended, g.marked) = (false, versions::home(p));
        let own = g.own.as_ref().filter(|o| o.home == g.marked).map(|o| o.file.clone());
        session(p, false, own.as_deref());
    }
    /// The project was written into its file. What was edited meanwhile is not in it.
    pub fn saved(&self, doc: &Document) {
        let mut g = self.g.lock();
        if !doc.dirty() {
            g.remove(doc)
        }
    }
    /// A person does not want it: it is not written any more. Where it is, to be put aside.
    pub fn unwanted(&self, doc: &Document, p: &ProjectRef) -> Option<PathBuf> {
        let mut g = self.g.lock();
        g.unwanted = Some(p.clone());
        g.own(&doc.opening(), &versions::home(p))
    }
    /// It could not be left: it is as it was.
    pub fn wanted(&self) {
        self.g.lock().unwanted = None
    }
    /// The session ends in order: nothing to recover. Untitled work stays in the journal, to its last edit, and is offered on the start panel.
    pub fn end(&self, doc: &Document) {
        let p = doc.snapshot();
        if let Err(e) = self.write(doc) {
            logw!("files", "cannot write the journal: {e:#}");
        }
        let mut g = self.g.lock();
        if !doc.dirty() && !p.path.is_empty() {
            g.remove(doc)
        }
        session(&p, true, None);
        g.ended = true;
    }
}
