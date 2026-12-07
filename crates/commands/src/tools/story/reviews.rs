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
    /// Who had written it when it was reviewed: known for as long as the review.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub maker: String,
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
    let mut v: Vec<Entry> = std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| logw!("recipe", "{}: {e}", file().display())).ok()).unwrap_or_default();
    v.iter_mut().for_each(|e| e.maker = crate::activity::apart(std::mem::take(&mut e.maker)));
    v
}
fn text(r: &Recipe) -> String {
    serde_json::to_string(&Recipe { review: None, ..r.clone() }).unwrap_or_default()
}
/// The mark of exactly this text.
pub fn mark(r: &Recipe) -> String {
    crate::makers::hash(&text(r))
}
/// The review of exactly this text on this Mac.
pub fn of(r: &Recipe) -> Option<Entry> {
    let t = text(r);
    read().into_iter().rev().find(|e| e.text == t && !e.by.is_empty())
}
/// Reviews of what somebody has written who is gone.
pub fn drop_by(its: &dyn Fn(&str) -> bool) -> Result<()> {
    let _one = ONE.lock();
    let mut v = read();
    let n = v.len();
    v.retain(|e| !its(&e.maker) && !crate::makers::of(&crate::makers::hash(&e.text)).is_some_and(|b| its(&b)));
    if v.len() == n { Ok(()) } else { write_atomic(&file(), &serde_json::to_vec_pretty(&v)?) }
}
pub fn keep(r: &Recipe, by: &str, note: &str) -> Result<Entry> {
    let _one = ONE.lock();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let m = mark(r);
    // (what came with a project or in a file, and the person has read and found good: they have taken it in)
    let maker = crate::makers::of(&m).unwrap_or_else(|| crate::makers::of_file(&r.id, &m, "person"));
    let e = Entry { id: r.id.clone(), maker, hash: r.hash(), text: text(r), by: by.into(), at, note: note.into() };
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
    /// The calls of the same lines, where they are some: command, arguments, and what is said beside.
    pub calls: Vec<Option<(String, Value, String)>>,
}
pub fn token(r: &Recipe) -> String {
    format!("recipe {} {}", r.id, text(r))
}
impl Unread {
    /// `given`: the values of its parameters that come with the call.
    pub fn of(r: &Recipe, of_project: bool, given: Option<&serde_json::Map<String, Value>>) -> Unread {
        let op = |s: &pn_story::recipe::Step| s.args["op"].as_str().map_or(s.tool.clone(), |o| format!("{} {o}", s.tool));
        // (what a step says of itself is beside what it does, not in its place)
        let args = |s: &pn_story::recipe::Step| {
            let mut a = s.args.clone();
            a.as_object_mut().map(|o| o.shift_remove("op"));
            let mut t = if a.is_null() || a == json!({}) { String::new() } else { format!(" {a}") };
            for (k, v) in [("when", &s.when), ("each", &s.each)] {
                if !v.is_empty() {
                    t += &format!(" {k} {v}")
                }
            }
            t
        };
        // all that runs: what its parameters are, every step with what is looked at after it, and what is looked at in the end
        let value = |p: &pn_story::recipe::Param| given.and_then(|g| g.get(&p.id)).or(Some(&p.default)).filter(|v| !v.is_null()).map_or("…".to_string(), Value::to_string);
        let look = |c: &pn_story::recipe::Check| format!("  ? {} {}{}", c.tool, if c.args.is_null() { String::new() } else { c.args.to_string() }, if c.about.is_empty() { String::new() } else { format!(" ({})", c.about) });
        let mut steps: Vec<String> = r.params.iter().map(|p| format!("${{{}}} = {}", p.id, value(p))).collect();
        let mut calls = vec![None; steps.len()];
        let looked = |c: &pn_story::recipe::Check| Some((c.tool.clone(), c.args.clone(), c.about.clone()));
        for s in &r.steps {
            steps.push(format!("{}{}{}", op(s), if s.about.is_empty() { String::new() } else { format!(" ({})", s.about) }, args(s)));
            let more = [s.about.clone(), if s.when.is_empty() { String::new() } else { format!("when {}", s.when) }, if s.each.is_empty() { String::new() } else { format!("each {}", s.each) }];
            calls.push(Some((s.tool.clone(), s.args.clone(), more.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "))));
            for c in s.expect.iter().filter(|c| !c.tool.is_empty()) {
                steps.push(look(c));
                calls.push(looked(c))
            }
        }
        for c in r.checks.iter().filter(|c| !c.tool.is_empty()) {
            steps.push(look(c));
            calls.push(looked(c))
        }
        let name = if r.name.en.is_empty() { &r.name.zh } else { &r.name.en };
        Unread { token: token(r), id: r.id.clone(), name: name.clone(), of_project, steps, calls }
    }
}
