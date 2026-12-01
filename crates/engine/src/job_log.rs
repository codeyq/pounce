//! What happened to a job of a queue, line by line: kept beside the results of the project, through further tries and through a restart.
use parking_lot::Mutex;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::*};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// It was given to the renderer: what it writes, by whom.
    Queued,
    Started,
    Loudness,
    Rendering,
    Checking,
    /// It waits for something that is not its own work.
    Waits,
    Paused,
    Resumed,
    Warning,
    Done,
    Failed,
    Cancelled,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// Unix seconds.
    pub at: i64,
    pub what: What,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}
/// Lines that are kept of a job; the oldest go.
pub const MOST: usize = 400;

type Jobs = BTreeMap<Id, Vec<Line>>;
/// The logs of the projects of this session, as their files have them.
#[derive(Default)]
pub struct Logs {
    all: Mutex<BTreeMap<Arc<str>, Jobs>>,
    lines: AtomicUsize,
}
fn file(uuid: &str) -> PathBuf {
    let safe: String = uuid.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    support_dir().join("Renders").join(format!("{safe}.log.json"))
}
fn with<R>(g: &mut BTreeMap<Arc<str>, Jobs>, uuid: &Arc<str>, f: impl FnOnce(&mut Jobs) -> R) -> R {
    f(g.entry(uuid.clone()).or_insert_with(|| std::fs::read(file(uuid)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()))
}
impl Logs {
    pub fn add(&self, uuid: &Arc<str>, job: Id, what: What, text: String) {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let mut g = self.all.lock();
        with(&mut g, uuid, |m| {
            let v = m.entry(job).or_default();
            v.push(Line { at, what, text });
            let over = v.len().saturating_sub(MOST);
            v.drain(..over);
        });
        // what a job comes to is on disk; the steps between are written with it
        if matches!(what, What::Queued | What::Started | What::Done | What::Failed | What::Cancelled) {
            let b = with(&mut g, uuid, |m| serde_json::to_vec(m));
            let f = file(uuid);
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Err(e) = b.map_err(AnyError::from).and_then(|b| write_atomic(&f, &b)) {
                logw!("export", "{e:#}")
            }
        }
        self.lines.fetch_add(1, Release);
    }
    pub fn of(&self, uuid: &Arc<str>, job: Id) -> Vec<Line> {
        with(&mut self.all.lock(), uuid, |m| m.get(&job).cloned().unwrap_or_default())
    }
    /// Lines that were added in this session: whether what is shown is the present state.
    pub fn stamp(&self) -> usize {
        self.lines.load(Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_last_lines_stay_and_others_are_not_touched() {
        let _home = pn_base::Home::new();
        let (a, b): (Arc<str>, Arc<str>) = ("one-1".into(), "two-2".into());
        let logs = Logs::default();
        logs.add(&b, 7, What::Queued, "b".into());
        for i in 0..MOST + 50 {
            logs.add(&a, 7, What::Warning, i.to_string());
        }
        logs.add(&a, 8, What::Done, "c".into());
        let v = logs.of(&a, 7);
        assert_eq!((v.len(), v[0].text.as_str(), v[MOST - 1].text.as_str()), (MOST, "50", "449"));
        assert_eq!((logs.of(&b, 7).len(), logs.of(&a, 8).len(), logs.of(&a, 9).len()), (1, 1, 0));
        // what is on disk is all of it, for another start
        let next = Logs::default();
        assert_eq!((next.of(&a, 7), next.of(&a, 8), next.of(&b, 7)), (v, logs.of(&a, 8), logs.of(&b, 7)));
        // a file that is none is no log, and the next line makes it one
        std::fs::write(file("two-2"), b"nothing").unwrap();
        let next = Logs::default();
        assert!(next.of(&b, 7).is_empty());
        next.add(&b, 7, What::Started, String::new());
        assert_eq!(Logs::default().of(&b, 7).len(), 1);
    }
}
