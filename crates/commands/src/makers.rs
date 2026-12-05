//! Who has made what runs later (a workflow, a script, a macro, a job of the queue): it is held to what its maker may do (`Activity::for_all`). A text is known by its mark
//! and never by what it says of itself or where it lies. Kept in Pounce's own folder, where no program writes, and beside each thing that has a place for it.
//!
//! **Nothing is nobody's.** What is not known here, was forgotten, or whose maker was removed, came from elsewhere (`unknown`), and that has the least rights of all: it
//! looks at the project and edits it, and nothing else (`scopes`). It is never whoever's who runs it.
use crate::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Texts that are kept of everybody but the person; the oldest go, and come from elsewhere then. Those of the person are not driven out by others.
const MOST: usize = 4000;
const MOST_OWN: usize = 20_000;
static ONE: Mutex<()> = Mutex::new(());
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Book {
    /// (who, when: seconds since 1970)
    texts: BTreeMap<String, (String, u64)>,
    /// Which device of another machine was behind a name when it last did something here.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    devices: BTreeMap<String, String>,
}
fn file() -> PathBuf {
    support_dir().join("Makers.json")
}
/// The book as it lies there; read again when it is another one.
fn read() -> Arc<Book> {
    static KEPT: Mutex<Option<(PathBuf, Seen, Arc<Book>)>> = Mutex::new(None);
    let f = file();
    let Some(now) = Seen::of(&f) else { return Default::default() };
    if let Some(k) = KEPT.lock().as_ref().filter(|k| k.0 == f && k.1 == now) {
        return k.2.clone();
    }
    let b: Arc<Book> = Arc::new(std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| logw!("makers", "{}: {e}", f.display())).ok()).unwrap_or_default());
    *KEPT.lock() = Some((f, now, b.clone()));
    b
}
fn change(f: impl FnOnce(&mut Book) -> bool) -> Result<()> {
    let _one = ONE.lock();
    let mut b = (*read()).clone();
    if !f(&mut b) {
        return Ok(());
    }
    for (own, most) in [(false, MOST), (true, MOST_OWN)] {
        let its = |b: &Book| b.texts.iter().filter(|x| self::own(&x.1.0) == own).count();
        for _ in most..its(&b) {
            let Some(k) = b.texts.iter().filter(|x| self::own(&x.1.0) == own).min_by_key(|x| x.1.1).map(|x| x.0.clone()) else { break };
            b.texts.remove(&k);
        }
    }
    std::fs::create_dir_all(support_dir())?;
    write_atomic(&file(), &serde_json::to_vec_pretty(&b)?)
}
/// The person, with their own hand or at the terminal.
pub(crate) fn own(by: &str) -> bool {
    matches!(by, "person" | "cli")
}
/// The mark of a text.
pub fn hash(text: &str) -> String {
    plain::mark(text.as_bytes())
}
/// The mark of a thing at a place (a workflow of a project, a job of its queue): who has put it there is another question than who has written it.
pub(crate) fn at(place: &str, what: &str) -> String {
    hash(&json!([place, what]).to_string())
}
/// `by` (as `doors::maker` says it) wrote this text here. What the person has written stays theirs, and what they write as well becomes theirs; two agents have
/// both made it.
pub(crate) fn made(hash: &str, by: &str) -> Result<()> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    change(|b| {
        let who = match b.texts.get(hash) {
            Some((w, _)) if own(w) || w == by => return false,
            Some((w, _)) if !own(by) => doors::both(w, by),
            _ => by.to_string(),
        };
        b.texts.insert(hash.into(), (who, now));
        true
    })
}
/// The same of what is said anew each time: whoever says it now has made it.
pub(crate) fn put(hash: &str, by: &str) -> Result<()> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    change(|b| b.texts.insert(hash.into(), (by.into(), now)).is_none_or(|w| w.0 != by))
}
pub(crate) fn of(hash: &str) -> Option<String> {
    read().texts.get(hash).map(|x| x.0.clone())
}
/// Everybody who has made something here.
pub(crate) fn all() -> Vec<String> {
    let mut v: Vec<String> = read().texts.values().map(|x| x.0.clone()).collect();
    v.sort();
    v.dedup();
    v
}
/// It came from elsewhere, and nobody knows from whom: its name, and the mark of what is in it.
pub(crate) fn unknown(name: &str, hash: &str) -> String {
    format!("import:{}{} ({hash})", doors::UNKNOWN, plain_name(name))
}
/// `by` without an agent that is gone; None: it has nothing to do with them.
pub(crate) fn without(by: &str, agent: &str, name: &str, hash: &str) -> Option<String> {
    let who: Vec<&str> = by.strip_prefix("agent:").map(|w| activity::each(w).collect()).unwrap_or_default();
    if !who.contains(&agent) {
        return None;
    }
    let left = who.into_iter().filter(|w| *w != agent).fold(String::new(), |by, w| doors::both(&by, &format!("agent:{w}")));
    Some(doors::both(&left, &unknown(name, hash)))
}
/// This agent is gone: what it made here came from elsewhere, for whoever runs it and for the next one of its name.
pub(crate) fn orphaned(agent: &str) -> Result<()> {
    change(|b| {
        let mut any = b.devices.remove(agent).is_some();
        for (h, x) in b.texts.iter_mut() {
            if let Some(w) = without(&x.0, agent, "a text", h) {
                x.0 = w;
                any = true
            }
        }
        any
    })
}
/// The device of another machine that was behind this name when something was made under it.
pub(crate) fn device(name: &str) -> Option<String> {
    read().devices.get(name).cloned()
}
pub(crate) fn is_device(name: &str, id: &str) -> Result<()> {
    if device(name).as_deref() == Some(id) { Ok(()) } else { change(|b| b.devices.insert(name.into(), id.into()).is_none_or(|w| w != id)) }
}
fn plain_name(name: &str) -> String {
    plain::name(&name.replace('+', " "), 60)
}
/// Who stands for what came in a file: the file, by its name and by what it holds. Another one under the same name is another one. Whoever takes it in (`by`, an agent)
/// stands behind it as well: a file is no way round what they may do.
pub(crate) fn of_file(name: &str, hash: &str, by: &str) -> String {
    doors::both(&format!("import:{} ({hash})", plain_name(name)), by)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_text_has_its_maker() {
        let _home = Home::new();
        let (a, b) = (hash("a"), hash("b"));
        assert!(of(&a).is_none() && a != b && a.len() == 64);
        made(&a, "agent:x").unwrap();
        made(&a, "agent:x").unwrap();
        assert_eq!(of(&a).as_deref(), Some("agent:x"));
        made(&a, "agent:y").unwrap();
        assert_eq!(of(&a).as_deref(), Some("agent:x + y"));
        made(&a, "person").unwrap();
        made(&a, "agent:z").unwrap();
        assert!(of(&a).as_deref() == Some("person") && of(&b).is_none());
        assert_eq!(of_file("one\n + two", &a, "person"), format!("import:one two ({a})"));
        assert_eq!(of_file("one", &a, "agent:x"), format!("agent:{}one ({a}) + x", doors::IMPORTED));
    }
    /// What an agent made that is gone is from elsewhere; what others made with it is theirs and from elsewhere.
    #[test]
    fn who_is_gone_leaves_nothing_of_their_own() {
        let _home = Home::new();
        let [a, b, c] = ["a", "b", "c"].map(hash);
        made(&a, "agent:pad").unwrap();
        made(&b, "agent:pad").unwrap();
        made(&b, "agent:x").unwrap();
        made(&c, "agent:pads").unwrap();
        orphaned("pad").unwrap();
        assert!(of(&a).unwrap().starts_with(&format!("import:{}", doors::UNKNOWN)), "{:?}", of(&a));
        let both = of(&b).unwrap();
        assert!(both.starts_with("agent:x + ") && both.contains(doors::UNKNOWN), "{both}");
        assert_eq!(of(&c).as_deref(), Some("agent:pads"));
        is_device("remote Pad", "1").unwrap();
        assert_eq!(device("remote Pad").as_deref(), Some("1"));
        orphaned("remote Pad").unwrap();
        assert!(device("remote Pad").is_none());
    }
    /// An agent that writes thousands of texts drives out its own, and none of the person's.
    #[test]
    fn nobody_is_driven_out_by_others() {
        let _home = Home::new();
        made(&hash("mine"), "person").unwrap();
        let mut texts: BTreeMap<String, (String, u64)> = read().texts.clone();
        texts.extend((0..MOST).map(|i| (hash(&i.to_string()), ("agent:x".to_string(), u32::MAX as u64 + i as u64))));
        std::fs::write(file(), json!({"texts": texts}).to_string()).unwrap();
        made(&hash("one more"), "agent:x").unwrap();
        assert!(of(&hash("mine")).is_some() && read().texts.len() == MOST + 1, "{}", read().texts.len());
        assert!(of(&hash("one more")).is_none() && of(&hash("0")).is_some(), "the oldest of theirs went");
    }
}
