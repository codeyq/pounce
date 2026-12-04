//! Plug-ins of pictures (`fx op=install` and what belongs to it): what there is, putting one into the library, a person's review of it. They become effects,
//! transitions and generators, and are added and set as those are.
use super::*;
use pn_engine::plug as lib;
use pn_model::plug::{self, Kind, Package};
use std::path::PathBuf;

pub(super) const OPS: [&str; 5] = ["install", "uninstall", "review", "seal", "new"];
/// The type of `fx op=add` that is a file with kernels.
pub(super) const SHADER: &str = "shader";

fn plain(key: &str) -> &str {
    key.trim_start_matches(plug::PLUG)
}
fn words(w: &plug::Words) -> Value {
    json!({"en": w.en, "zh": w.zh})
}
/// What it is, without its kernels.
fn facts(p: &Package) -> Value {
    let m = &p.manifest;
    let mut o = json!({"type": m.key(), "id": m.id, "version": m.version, "kind": m.kind.word(), "name": m.name.en, "name_zh": m.name.zh, "category": m.category, "params": m.params.len(), "passes": m.passes.len(), "work": p.cost.work, "reads": p.cost.reads});
    for (k, v) in [("author", &m.author), ("license", &m.license)] {
        if !v.is_empty() {
            o[k] = json!(v)
        }
    }
    if !m.about.en.is_empty() {
        o["about"] = words(&m.about)
    }
    if !p.sealed.is_empty() {
        o["sealed"] = json!(true)
    }
    o
}
fn known(k: &lib::Known) -> Value {
    let mut o = match &k.plugin {
        Some(p) => {
            let mut o = facts(&p.package);
            o["reviewed"] = json!(p.reviewed);
            o["drawn"] = json!(p.runs());
            o["hash"] = json!(lib::hash(&p.package));
            if !p.reviewed && !p.shut {
                o["compiled"] = json!(UNSEEN)
            }
            if plug::compiling(&k.key) {
                o["drawn"] = json!(false);
                o["compiling"] = json!("reviewed, and compiled apart now that the program began (a library of before, or another version of macOS): drawn when it is ready");
            } else if let Some(w) = p.why() {
                o["why"] = json!(format!("the plug-in {} {w}", plain(&k.key)))
            }
            o
        }
        None => json!({"type": k.key, "drawn": false}),
    };
    if let Some(f) = &k.follows {
        o["follows"] = json!(f)
    }
    if !k.problem.is_empty() {
        o["problem"] = json!(k.problem)
    }
    o
}
/// Those of the library, for `op=list`.
pub(super) fn list(text: &str) -> Vec<Value> {
    settled(text);
    let has = |k: &lib::Known| text.is_empty() || k.key.contains(text) || k.plugin.as_ref().is_some_and(|p| { let m = &p.package.manifest; m.name.en.to_lowercase().contains(text) || m.name.zh.contains(text) || m.kind.word().contains(text) });
    lib::list().iter().filter(|k| has(k)).map(known).collect()
}
/// One of them, with all that a person reviews.
/// One that is asked for by its name and is compiled apart now, after the program began: what it is when that is done.
fn settled(name: &str) {
    if let Some(k) = plug::named(name).filter(|k| plug::compiling(k)) {
        plug::when_compiled(&k, std::time::Duration::from_secs(60));
    }
}
pub(super) fn get(name: &str) -> Result<Value> {
    lib::refresh();
    settled(name);
    let key = found(name)?;
    let k = lib::known(&key).with_context(|| format!("there is no plug-in {} on this Mac", plain(name)))?;
    let mut o = known(&k);
    if let Some(p) = &k.plugin {
        o["plugin"] = serde_json::to_value(&p.package.manifest)?;
        o["kernels"] = match &p.package.files {
            Some(f) if p.package.sealed.is_empty() => json!(f),
            _ => json!("sealed: nobody reads them here"),
        };
    }
    Ok(o)
}
/// `plug:id` is the newest version of it.
pub(super) fn found(name: &str) -> Result<String> {
    let full = if name.starts_with(plug::PLUG) { name.to_string() } else { format!("{}{name}", plug::PLUG) };
    plug::named(&full).with_context(|| format!("there is no plug-in {} on this Mac; fx(op=list) tells which there are, fx(op=install, path) brings one", plain(&full)))
}
fn source(a: &Args) -> Result<PathBuf> {
    Ok(abs_path(a.need("path")?))
}
fn how<'a>(a: &'a Args) -> lib::How<'a> {
    lib::How { follow: a.bool("follow") == Some(true), overwrite: a.bool("overwrite") == Some(true), password: a.str("password").filter(|p| !p.is_empty()) }
}
const UNSEEN: &str = "not yet: its kernels were read and bounded here, the compiler sees them when a person reviews it (in a process of its own, 15 s and 1 GB at most)";
const UNREAD: &str = "was not reviewed on this Mac as it is now: what a plug-in says of itself counts for nothing. With the window open the person is asked when it is used, by its name and with what it is; until then it is kept and not drawn";

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let dry = a.bool("dry_run") == Some(true);
    Ok(match a.op() {
        "install" => {
            let path = source(a)?;
            if dry {
                let p = lib::plan(&path, &how(a))?;
                let mut o = facts(&p.package);
                if p.package.files.is_some() {
                    o["compiled"] = json!(UNSEEN)
                }
                o["dry_run"] = json!(true);
                o["done"] = json!(false);
                o["undoable"] = json!(false);
                o["replaces"] = json!(p.replaces);
                o["breaks"] = json!(p.breaks);
                o["would"] = json!(format!("plug-in {} {} is put into the library", p.package.manifest.id, p.package.manifest.version));
                return Ok(o.into());
            }
            let (p, k) = lib::install(&path, &how(a))?;
            app.plugs_changed();
            let mut o = known(&k);
            o["installed"] = json!(k.key);
            if let Some(v) = p.replaces {
                o["replaces"] = json!(v)
            }
            if !p.breaks.is_empty() {
                o["breaks"] = json!(p.breaks)
            }
            if k.plugin.as_ref().is_some_and(|p| !p.reviewed) {
                o["note"] = json!(format!("plug-in {} {UNREAD}", plain(&k.key)))
            }
            o
        }
        "uninstall" => {
            let key = found(a.need("type")?)?;
            ensure!(lib::known(&key).is_some() || lib::list().iter().any(|k| k.key == key), "there is no plug-in {} on this Mac", plain(&key));
            let used = uses(&app.project()).remove(&key).unwrap_or(0);
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "used_here": used, "would": format!("plug-in {} of the library is kept aside", plain(&key))}).into());
            }
            let aside = lib::uninstall(&key)?;
            app.plugs_changed();
            json!({"uninstalled": key, "kept_aside": aside, "used_here": used, "note": if used > 0 { "what uses it here keeps it and is shown without it" } else { "" }})
        }
        "review" => {
            let key = found(a.need("type")?)?;
            let k = lib::list().into_iter().find(|k| k.key == key).with_context(|| format!("there is no plug-in {} on this Mac", plain(&key)))?;
            let p = k.plugin.clone().with_context(|| format!("there is nothing sound to review: {}", k.problem))?;
            ensure!(
                person(app, c) || c.actor == "cli" && app.activity.granted("cli", &lib::token(&p.package)),
                "only the person at this Mac reviews plug-ins: with the window open they are asked when '{}' is used, by its name and with what it is. Nothing was done",
                plain(&key)
            );
            if let Some(pw) = a.str("password").filter(|p| !p.is_empty() && !dry) {
                lib::unseal(&key, pw)?;
            }
            if dry {
                ensure!(a.str("hash").is_none_or(|h| h == lib::hash(&p.package)), "plug-in {} is another one than the one that was read: read it again. Nothing was done", plain(&key));
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("plug-in {} is reviewed on this Mac, as it is now", plain(&key)), "hash": lib::hash(&p.package)}).into());
            }
            let k = lib::review(&key, a.str("hash"), a.bool("follow") == Some(true), "person", a.str("text").unwrap_or(""))?;
            app.plugs_changed();
            let mut o = known(&k);
            o["on"] = json!("this Mac");
            o
        }
        "seal" => {
            let (path, to) = (source(a)?, abs_path(a.need("to")?));
            let pw = a.str("password").filter(|p| p.chars().count() >= 4).context("password: at least four characters, which open the copy")?;
            ensure!(!to.exists(), "{} is there already", to.display());
            if dry {
                let p = lib::read(&path, None)?;
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "writes": [{"path": to, "there": false}], "would": format!("a sealed copy of plug-in {} is written", p.manifest.id)}).into());
            }
            let p = lib::seal(&path, &to, pw)?;
            json!({"sealed": p.manifest.id, "path": to, "note": "its kernels are not read without the password; who has it installs the copy with op=install, path, password"})
        }
        _ => {
            let to = abs_path(a.need("to")?);
            let kind: Kind = match a.str("kind") {
                None => Kind::Effect,
                Some(k) => serde_json::from_value(json!(k)).with_context(|| format!("kind is effect, transition or generator, not '{k}'"))?,
            };
            let name = a.str("name").map_or_else(|| to.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), str::to_string);
            let word: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
            let (m, kernels) = lib::starter(kind, &format!("own.{}", match word.trim_matches('-') { "" => "untitled", w => w }), &name);
            Package::parse(&m.to_string(), Some([("kernels.metal".to_string(), kernels.clone())].into()), String::new()).map_err(|e| anyhow!("{}", e.join("; ")))?;
            ensure!(!to.exists(), "{} is there already", to.display());
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "writes": [{"path": to, "there": false}], "would": "a plug-in to begin with is written"}).into());
            }
            std::fs::create_dir_all(&to).with_context(|| format!("cannot make {}", to.display()))?;
            write_atomic(&to.join(plug::MANIFEST), &serde_json::to_vec_pretty(&m)?)?;
            write_atomic(&to.join("kernels.metal"), kernels.as_bytes())?;
            json!({"path": to, "plugin": m, "kernels": kernels, "note": "change these two files and bring it in with op=install, path, follow=true: what is changed is seen at once"})
        }
    }
    .into())
}
/// The plug-in of `fx op=add type=shader path`: put into the library when it is not there as it is.
pub(super) fn shader(app: &App, a: &Args) -> Result<String> {
    let path = source(a)?;
    let p = lib::read(&path, a.str("password").filter(|p| !p.is_empty()))?;
    ensure!(p.manifest.kind == Kind::Effect, "{} is a {}, not an effect", p.manifest.id, p.manifest.kind.word());
    let key = p.manifest.key();
    let here = lib::list().into_iter().find(|k| k.key == key);
    let same = here.as_ref().is_some_and(|k| k.plugin.as_ref().is_some_and(|x| x.package.text() == p.text()) && (a.bool("follow") != Some(true) || k.follows.is_some()));
    if !same && a.bool("dry_run") != Some(true) && !crate::DRY.get() {
        lib::install(&path, &how(a))?;
        app.plugs_changed();
    }
    Ok(key)
}
/// The person at this Mac, or the CLI that they allowed to review.
pub(crate) fn person(app: &App, c: &Ctx) -> bool {
    c.actor == "person" && app.activity.driver().is_none() || c.actor == "cli" && app.may_review.load(std::sync::atomic::Ordering::Relaxed)
}
/// How often each plug-in is used in a project.
pub fn uses(p: &Project) -> std::collections::BTreeMap<String, usize> {
    let mut v = std::collections::BTreeMap::new();
    let mut add = |k: &str| {
        let k = k.strip_prefix("fx.").or(k.strip_prefix("gen.")).unwrap_or(k);
        if k.starts_with(plug::PLUG) {
            *v.entry(k.to_string()).or_insert(0) += 1
        }
    };
    let grades = |g: &Grade, add: &mut dyn FnMut(&str)| g.nodes.iter().for_each(|n| add(&n.fx));
    for s in p.sequences.values() {
        s.fx.iter().for_each(|e| add(&e.kind));
        s.grade.iter().for_each(|g| grades(g, &mut add));
        for t in &s.video {
            t.fx.iter().for_each(|e| add(&e.kind));
            for c in &t.clips {
                c.fx.iter().for_each(|e| add(&e.kind));
                add(&c.generator);
                c.head.iter().chain(&c.tail).for_each(|t| add(&t.kind));
                c.grade.iter().chain(&c.versions).for_each(|g| grades(g, &mut add));
            }
        }
    }
    for g in &p.groups {
        g.fx.iter().for_each(|e| add(&e.kind));
        g.pre.iter().chain(&g.post).for_each(|g| grades(g, &mut add));
    }
    for c in p.comps.values() {
        c.all_nodes().iter().for_each(|n| add(&n.kind))
    }
    v
}
// ------------------------------------------------------------------ what a person is asked about
/// A plug-in that a call uses and that nobody has reviewed on this Mac.
#[derive(Clone, Debug)]
pub struct Unread {
    /// What the person's answer is for: exactly this.
    pub token: String,
    pub key: String,
    pub hash: String,
    pub name: [String; 2],
    /// What it is, in lines.
    pub what: Vec<String>,
}
const PREFIXES: [&str; 5] = ["fx.", "gen.", "fx:", "transition:", "generator:"];
/// What is called without the number of its version is the newest one that is here.
pub(crate) fn full(v: Value) -> Value {
    match v {
        Value::String(s) => {
            let cut = PREFIXES.iter().find(|p| s.starts_with(**p)).map_or(0, |p| p.len());
            let (head, name) = s.split_at(cut);
            match plug::named(name) {
                Some(k) if k != name => json!(format!("{head}{k}")),
                _ => Value::String(s),
            }
        }
        Value::Array(l) => l.into_iter().map(full).collect(),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, x)| (k, full(x))).collect()),
        v => v,
    }
}
fn mentioned(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => {
            let s = PREFIXES.iter().find_map(|p| s.strip_prefix(p)).unwrap_or(s);
            if let Some(k) = s.strip_prefix(plug::PLUG).and_then(|_| plug::named(s)).filter(|k| !out.contains(k)) {
                out.push(k)
            }
        }
        Value::Array(l) => l.iter().for_each(|x| mentioned(x, out)),
        Value::Object(o) => o.values().for_each(|x| mentioned(x, out)),
        _ => {}
    }
}
/// Plug-ins that a call would use and that nobody has reviewed on this Mac: the person is asked about each by its name (the window), and nobody else.
pub fn unread_plugins(tool: &str, args: &Value) -> Vec<Unread> {
    let of = |tool: &str, a: &Value| find(tool).is_some_and(|t| t.read_only) || tool == "fx" && matches!(a["op"].as_str(), Some("list" | "install" | "uninstall" | "review" | "seal" | "new")) || a["dry_run"] == true;
    if of(tool, args) || !plug::any() {
        return vec![];
    }
    let mut keys = vec![];
    mentioned(args, &mut keys);
    keys.iter().filter_map(|k| plug::find(k)).filter(|p| !p.reviewed).map(|p| unread(&p)).collect()
}
/// The one that a call reviews.
pub fn unread_one(name: &str) -> Option<Unread> {
    lib::refresh();
    found(name).ok().and_then(|k| plug::find(&k)).filter(|p| !p.reviewed).map(|p| unread(&p))
}
fn unread(p: &plug::Plugin) -> Unread {
    let m = &p.package.manifest;
    let lines = p.package.files.as_ref().map_or(0, |f| f.values().map(|t| t.lines().count()).sum::<usize>());
    let mut what = vec![format!("{} {}", m.kind.word(), m.version)];
    if !m.author.is_empty() {
        what.push(m.author.clone())
    }
    what.push(if p.package.sealed.is_empty() { format!("{lines} lines, {} operations and {} readings a pixel", p.package.cost.work, p.package.cost.reads) } else { "sealed kernels".into() });
    if !m.about.en.is_empty() {
        what.push(m.about.en.clone())
    }
    Unread { token: lib::token(&p.package), key: p.key.clone(), hash: lib::hash(&p.package), name: [m.name.en.clone(), m.name.zh.clone()], what }
}
/// The person was asked about exactly this, by its name and with what it is: that is their review.
pub fn agreed(app: &App, client: &str, tool: &str, args: &Value) {
    for u in unread_plugins(tool, args) {
        if app.activity.granted(client, &u.token) {
            match lib::review(&u.key, Some(&u.hash), false, "person", &format!("asked when {client} used it")) {
                Ok(_) => app.plugs_changed(),
                Err(e) => logw!("plug", "{e:#}"),
            }
        }
    }
}
/// What is said beside the answer of a call that uses some that are not drawn.
pub fn told(args: &Value) -> Vec<String> {
    let mut keys = vec![];
    mentioned(args, &mut keys);
    keys.iter()
        .filter_map(|k| match plug::find(k) {
            None => Some(format!("plug-in {} is not on this Mac: what uses it is kept, and shown without it", plain(k))),
            Some(p) if !p.reviewed && !p.problem.is_empty() => Some(format!("plug-in {} is kept and not drawn: {}", plain(k), p.problem)),
            Some(p) => p.why().map(|w| if p.reviewed { format!("plug-in {} {w}", plain(k)) } else { format!("plug-in {} {UNREAD}", plain(k)) }),
        })
        .collect()
}
impl App {
    /// `f` is called when a plug-in of pictures came, went or was reviewed.
    pub fn on_plugs(&self, f: impl Fn() + Send + Sync + 'static) {
        self.plugs_told.write().push(Box::new(f))
    }
    pub(crate) fn plugs_changed(&self) {
        self.plugs_told.read().iter().for_each(|f| f())
    }
}
