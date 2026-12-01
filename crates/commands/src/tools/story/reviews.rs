//! What a person has read and found good on this Mac (mcp-recipes): the whole text of a recipe, by whom and when, in Pounce's own library. What a recipe says
//! of itself counts for nothing: one that comes with a project, or from a file, is new here, and one that differs in a sign is another one.
use super::*;
use pn_story::recipe::Recipe;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    pub hash: String,
    /// All of it: parameters, steps, checks, what is said of it. A hash alone could be met by another text.
    pub text: String,
    pub by: String,
    /// Seconds since 1970.
    pub at: u64,
    pub note: String,
}
/// Reviews that are kept; the oldest go.
const MOST: usize = 500;
static ONE: Mutex<()> = Mutex::new(());
fn file() -> PathBuf {
    support_dir().join("Reviews.json")
}
fn read() -> Vec<Entry> {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| logw!("recipe", "{}: {e}", file().display())).ok()).unwrap_or_default()
}
fn text(r: &Recipe) -> String {
    serde_json::to_string(&Recipe { review: None, ..r.clone() }).unwrap_or_default()
}
/// The review of exactly this text on this Mac.
pub fn of(r: &Recipe) -> Option<Entry> {
    let t = text(r);
    read().into_iter().rev().find(|e| e.text == t && !e.by.is_empty())
}
pub fn keep(r: &Recipe, by: &str, note: &str) -> Result<Entry> {
    let _one = ONE.lock();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let e = Entry { id: r.id.clone(), hash: r.hash(), text: text(r), by: by.into(), at, note: note.into() };
    let mut v = read();
    v.retain(|x| x.text != e.text);
    v.push(e.clone());
    let n = v.len().saturating_sub(MOST);
    v.drain(..n);
    write_atomic(&file(), &serde_json::to_vec_pretty(&v)?)?;
    Ok(e)
}
/// A recipe that nobody has reviewed here, and that a call would run.
pub struct Unread {
    /// What the person's answer is for: exactly this text.
    pub token: String,
    pub id: String,
    pub name: String,
    /// Of the open project, else of the library.
    pub of_project: bool,
    /// What it does, step by step.
    pub steps: Vec<String>,
}
pub fn token(r: &Recipe) -> String {
    format!("recipe {} {}", r.id, text(r))
}
impl Unread {
    pub fn of(r: &Recipe, of_project: bool) -> Unread {
        let op = |s: &pn_story::recipe::Step| s.args["op"].as_str().map_or(s.tool.clone(), |o| format!("{} {o}", s.tool));
        let steps = r.steps.iter().map(|s| format!("{}{}", op(s), if s.about.is_empty() { String::new() } else { format!(" ({})", s.about) })).collect();
        let name = if r.name.en.is_empty() { &r.name.zh } else { &r.name.en };
        Unread { token: token(r), id: r.id.clone(), name: name.clone(), of_project, steps }
    }
}
