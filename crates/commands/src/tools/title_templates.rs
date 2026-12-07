//! Templates of titles and compositions as files (title-templates): published parameters, drop zones, a beginning and an end that stay as they are. A
//! template has an id of its own and versions counted from 1; the library keeps the older ones, and what was made of one can be brought to another.
use super::graphics::{put, values};
use super::*;
use pn_model::comp::{Comp, CompRole, FromTemplate};
use pn_model::edit as ed;
use std::sync::Arc;

/// The newest format of the files.
const FORMAT: u64 = 3;
/// That of titles, and of compositions as pictures.
const PICTURES: u64 = 2;
/// What a template of a composition is used as.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Use {
    /// A title or a generator: a clip.
    Picture,
    Effect,
    Transition,
}
impl Use {
    pub fn word(self) -> &'static str {
        ["generator", "effect", "transition"][self as usize]
    }
}
pub(super) fn used_as(t: &Value) -> Use {
    match t["kind"].as_str() {
        Some("effect") => Use::Effect,
        Some("transition") => Use::Transition,
        _ => Use::Picture,
    }
}

fn shelf() -> std::path::PathBuf {
    support_dir().join("Templates")
}
fn file(a: &Args) -> Result<std::path::PathBuf> {
    if a.get("path").is_some() {
        return crate::files::target(a, crate::files::TEMPLATE);
    }
    let name = a.need("name")?;
    ensure!(!name.is_empty() && !name.contains(['/', ':']) && !name.starts_with('.') && name.len() < 120, "'{name}' cannot be the name of a file");
    Ok(shelf().join(format!("{name}.pouncetemplate")))
}
/// Where the older versions of a template of the library are.
fn older(id: &str, n: u32) -> std::path::PathBuf {
    shelf().join("Versions").join(id).join(format!("{n}.pouncetemplate"))
}
/// An id as a file name: what `new_uuid` makes, whatever a file says.
fn id_in(t: &Value) -> Option<&str> {
    t["id"].as_str().filter(|i| !i.is_empty() && i.len() <= 64 && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}
/// Which version of a template a file holds. (Files of before they were counted are the first.)
fn version_in(t: &Value) -> u32 {
    t["revision"].as_u64().map_or(1, |n| n.clamp(1, u32::MAX as u64) as u32)
}
/// Every template of the library that can be read, by its path.
fn all() -> Vec<(std::path::PathBuf, Result<Value>)> {
    let Ok(d) = std::fs::read_dir(shelf()) else { return vec![] };
    let mut files: Vec<_> = d.filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "pouncetemplate")).collect();
    files.sort();
    files.into_iter().map(|f| (f.clone(), read(&f))).collect()
}
/// Versions that the library has of a template whose newest one is `now`.
fn versions(id: &str, now: u32) -> Vec<u32> {
    let mut v: Vec<u32> = std::fs::read_dir(shelf().join("Versions").join(id)).into_iter().flatten().flatten().filter_map(|e| e.path().file_stem()?.to_str()?.parse().ok()).filter(|n| *n != now && *n > 0).collect();
    v.push(now);
    v.sort();
    v
}
/// The file of a version of a template.
fn read_version(t: Value, version: Option<u32>) -> Result<Value> {
    let Some(n) = version.filter(|n| *n != version_in(&t)) else { return Ok(t) };
    let id = id_in(&t).with_context(|| format!("{} has one version", t["name"].as_str().unwrap_or("the template")))?;
    let f = older(id, n);
    ensure!(f.exists(), "the template {} has no version {n}; it has {}", t["name"], versions(id, version_in(&t)).iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", "));
    read(&f)
}
/// `title op=template_save`: a title or a graphic as a file that other projects can use.
pub(super) fn template_save(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let id = a.clip(if a.get("clips").is_some() { "clips" } else { "clip" }, app, &seq)?;
    let c = seq.clip(id).cloned().with_context(|| format!("no clip:{id}"))?;
    let p = app.project();
    let path = file(a)?;
    // over a template it is the next version of that
    let before = read(&path).ok();
    let own = before.as_ref().and_then(|t| id_in(t)).map_or_else(pn_model::new_uuid, str::to_string);
    let version = before.as_ref().map_or(1, |t| version_in(t) + 1);
    let name = a.str("name").map_or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), str::to_string);
    let secs = |k: &str| -> Result<Option<Time>> { a.dur(k, seq.rate) };
    let mut v = json!({"pounce": "template", "version": 1, "name": name, "duration": c.dur, "id": own, "revision": version, "frame": [seq.width, seq.height]});
    ensure!(matches!(c.kind, ClipKind::Title | ClipKind::Comp), "clip:{id} is no title and no composition: templates are made of these (make a composition of it with comp op=create)");
    let (mut look, lost) = ed::look_of(&p, seq.id, id)?;
    let mut later = false;
    match c.kind {
        ClipKind::Title => {
            for k in ["intro", "outro"] {
                ensure!(a.get(k).is_none(), "{k}: a title has no part that is not stretched, only a composition has")
            }
            v["title"] = json!({"params": std::mem::take(&mut look.own), "runs": std::mem::take(&mut look.runs), "video": std::mem::take(&mut look.video)});
        }
        _ => {
            let g = p.comp(c.comp).context("its composition is missing")?;
            // What was set on this clip is what the template starts with. Keyframes that count otherwise than its graph does (a clip that was trimmed, of a composition
            // that is fitted into it) stay those of the clip, and so do its expressions.
            let same = g.duration.0 == 0 || c.key_origin == c.life.before && c.life_run().1 == g.duration;
            let all: Vec<String> = look.own.iter().map(|x| x.id.to_string()).chain(look.own.links().map(|x| x.0.to_string())).collect();
            let mut set = look.own.clone();
            for x in &all {
                let of_clip = look.own.link(x).is_some() || look.own.animated(x) && !same;
                // (what is off is what its graph says)
                if of_clip || look.own.is_off(x) {
                    set.reset(x)
                }
                if !of_clip {
                    look.own.reset(x)
                }
            }
            let mut g = g.with_published(&set).unwrap_or_else(|| Comp::clone(g));
            (g.id, g.bin, g.name, g.template) = (0, 0, name.clone(), None);
            if g.duration.0 == 0 {
                // it has the length of the clip from now on, and begins where that does
                (g.duration, g.start) = (c.life_run().1, c.key_origin - c.life.before)
            }
            later = g.start.0 != 0;
            g.intro = secs("intro")?.unwrap_or(g.intro);
            g.outro = secs("outro")?.unwrap_or(g.outro);
            ensure!(g.intro + g.outro <= g.duration, "the beginning and the end are longer than the template");
            // media is asked for where the template is used; where it was is kept beside
            let mut media = serde_json::Map::new();
            for n in g.all_nodes() {
                if let Some(m) = p.media.get(&n.media) {
                    media.insert(n.id.to_string(), json!({"name": m.name, "path": m.path, "drop_zone": n.drop_zone}));
                }
                ensure!(n.sequence == 0, "node {} shows a timeline: a template cannot bring one along", n.title())
            }
            emptied(&mut g);
            v["graph"] = json!(g);
            v["media"] = Value::Object(media);
            v["video"] = json!(std::mem::take(&mut look.video))
        }
    }
    if later || !look.plain() || !look.own.is_empty() {
        // (a program that does not know of these would show something else)
        v["version"] = json!(PICTURES);
        v["look"] = json!(look)
    }
    if !lost.is_empty() {
        value::warn(format!("the template of clip:{id} does not have {}", lost.iter().map(ed::Behind::text).collect::<Vec<_>>().join(", ")))
    }
    written(app, a, &path, &v, before)?;
    let mut o = json!({"name": name, "path": path, "version": version});
    if !lost.is_empty() {
        o["left_out"] = lost.iter().map(|x| json!({"what": x.id(), "name": x.name()})).collect()
    }
    Ok(o.into())
}
/// Into a file, or into the library, which keeps the one before.
fn written(app: &App, a: &Args, path: &std::path::Path, v: &Value, before: Option<Value>) -> Result<()> {
    if a.get("path").is_some() {
        return crate::files::put(app, a, path, serde_json::to_string_pretty(v)?.as_bytes()).map(|_| ());
    }
    ensure!(a.bool("overwrite") == Some(true) || !path.exists(), "the library has a template {}; overwrite=true replaces it", v["name"]);
    if let Some(mut b) = before {
        // (one that had no id has it from now on, its old version as well)
        b["id"] = v["id"].clone();
        keep(&older(v["id"].as_str().unwrap_or(""), version_in(&b)), &b, Taken::Replace)?
    }
    keep(path, v, Taken::said(a.bool("overwrite") == Some(true)))?;
    // (who made it: what is made of it later is theirs too)
    crate::makers::library_kept("Templates", &crate::makers::entry(v), &[]);
    Ok(())
}
/// Inputs of a graph by their number.
fn inputs(g: &Comp) -> Vec<u32> {
    let mut v: Vec<u32> = g.nodes.iter().filter(|n| n.kind == "input").map(|n| n.stream).collect();
    v.sort_unstable();
    v.dedup();
    v
}
/// `comp op=template_save`: a composition as a template of a title, a generator, an effect or a transition. Its loaders that are drop zones are asked for where it is
/// used; its beginning and its end stay as they are, whatever length it is given.
pub(super) fn comp_save(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let id = super::comp::comp_id(app, a)?;
    let g = p.comp(id).with_context(|| format!("no comp:{id}"))?;
    let rate = p.active().map_or(FrameRate::new(25, 1), |s| s.rate);
    let kind = a.str("kind").unwrap_or(match g.role {
        CompRole::Effect => "effect",
        CompRole::Transition => "transition",
        CompRole::Picture => "generator",
    });
    let mut a2 = a.raw().clone();
    if a.get("name").is_none() && a.get("path").is_none() {
        a2["name"] = json!(g.name.to_string())
    }
    let b = Args::new(a2)?;
    let path = file(&b)?;
    let before = read(&path).ok();
    let own = before.as_ref().and_then(|t| id_in(t)).map_or_else(pn_model::new_uuid, str::to_string);
    let version = before.as_ref().map_or(1, |t| version_in(t) + 1);
    let name = b.str("name").map_or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), str::to_string);
    let mut g = Comp::clone(g);
    (g.id, g.bin, g.name, g.template) = (0, 0, name.clone(), None);
    let (have, outs) = (inputs(&g), g.output);
    ensure!(outs != 0, "comp:{id} has no output: there is nothing to keep");
    let role = match kind {
        "effect" => {
            ensure!(have == [0], "an effect has one input (comp op=add, kind=input): the picture that it works on; comp:{id} has {}", have.len());
            CompRole::Effect
        }
        "transition" => {
            ensure!(have == [0, 1], "a transition has two inputs (comp op=add, kind=input; comp op=set, values={{\"stream\": 1}} for the second): the picture before and the one after; comp:{id} has {}", have.len());
            CompRole::Transition
        }
        "title" | "generator" => {
            ensure!(have.is_empty(), "a {kind} is a picture of its own and has no input; comp:{id} has {}", have.len());
            if kind == "title" {
                ensure!(g.all_nodes().iter().any(|n| n.kind == "text"), "a title has a text node; comp:{id} has none")
            }
            CompRole::Picture
        }
        k => bail!("kind is title, generator, effect or transition, not '{k}'"),
    };
    g.role = role;
    let time = |k: &str| a.dur(k, rate);
    if let Some(d) = time("dur")? {
        g.duration = d
    }
    if g.duration.0 == 0 && role != CompRole::Effect {
        // a picture that nobody gave a length is five seconds long, a transition one
        g.duration = if role == CompRole::Transition { Time::SECOND } else { Time::SECOND * 5 }
    }
    g.intro = time("intro")?.unwrap_or(g.intro);
    g.outro = time("outro")?.unwrap_or(g.outro);
    ensure!(g.duration.0 > 0 || g.intro.0 == 0 && g.outro.0 == 0, "intro and outro are parts of a length: give dur");
    ensure!(g.intro + g.outro <= g.duration, "the beginning and the end are longer than the template");
    let mut media = serde_json::Map::new();
    for n in g.all_nodes() {
        if n.drop_zone || n.media != 0 {
            let m = p.media.get(&n.media);
            media.insert(n.id.to_string(), json!({"name": m.map_or(n.title(), |m| &m.name), "path": m.map_or("", |m| &m.path), "drop_zone": n.drop_zone}));
        }
        ensure!(n.sequence == 0, "node {} shows a timeline: a template cannot bring one along", n.title())
    }
    emptied(&mut g);
    let frame = p.active().map_or([1920, 1080], |s| [s.width, s.height]);
    // (0.4.x shares the library: what it reads of the expressions is said in its numbers, `now` beside it, as in a film)
    let graph = pn_model::older_numbers::Apart::of(&p).comps([&g]).write(|| serde_json::to_value(&g))?;
    let mut v = json!({"pounce": "template", "version": if role == CompRole::Picture { PICTURES } else { FORMAT }, "name": name, "duration": g.duration, "id": own, "revision": version, "frame": frame, "graph": graph, "media": media, "video": ParamSet::default()});
    if role != CompRole::Picture {
        v["kind"] = json!(kind)
    }
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"dry_run": true, "done": false, "undoable": false, "writes": [{"path": path, "there": path.exists()}], "would": format!("a template of kind {kind} is saved")}).into());
    }
    written(app, &b, &path, &v, before)?;
    Ok(json!({"name": name, "path": path, "version": version, "kind": kind, "published": g.published.iter().map(|x| x.id.clone()).collect::<Vec<_>>()}).into())
}
/// The template that a call names: one of the library, or a file (where the argument is one that files are named in: `files::PATHS`); of this use.
pub(super) fn of_use(name: &str, file: bool, want: Use) -> Result<Value> {
    let path = if file && (name.contains('/') || name.ends_with(".pouncetemplate")) { abs_path(name) } else { of_the_library(name)? };
    ensure!(path.is_file(), "there is no template '{name}'; title(op=template_list) tells which there are");
    let t = read(&path)?;
    let a = |u: Use| if u == Use::Effect { "an" } else { "a" };
    ensure!(used_as(&t) == want, "the template '{}' is {} {}, not {} {}", t["name"].as_str().unwrap_or(name), a(used_as(&t)), if is_title(&t) { "title" } else { used_as(&t).word() }, a(want), want.word());
    Ok(t)
}
/// `fx op=add type=template:<name>` (or `type=template path=...`): a composition that is an effect, made of a template.
pub(super) fn effect_add(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let t = match a.need("type")?.strip_prefix("template:") {
        Some(n) => of_use(n, false, Use::Effect)?,
        None => of_use(a.need("path")?, true, Use::Effect)?,
    };
    let mut clips = a.clips("clips", app, &seq)?;
    if let Some(c) = a.str("target") {
        clips.push(a.clip("target", app, &seq).with_context(|| format!("'{c}': a composition as an effect is of clips only"))?)
    }
    ensure!(!clips.is_empty(), "give target or clips");
    super::comp::pictures(&seq, &clips)?;
    let given = a.get("media").and_then(Value::as_object).cloned().unwrap_or_default();
    let vals = values(a);
    let index = a.i64("index");
    let (r, info) = app.mutate(a, "Template", |p| {
        let id = comp_of(p, &t, &given)?;
        let s = p.comp(id).map(|g| g.published_schema()).context("composition")?;
        let mut out = vec![];
        for c in &clips {
            let mut e = Effect { comp: id, ..Effect::new(p.new_id(), "comp") };
            for (k, v) in &vals {
                value::set(&mut e.params, s, k, v, None, Some(&seq))?
            }
            out.push(format!("fx:{}", e.id));
            let k = p.clip_mut(seq.id, *c)?;
            let at = index.map_or(k.fx.len(), |i| (i.max(0) as usize).min(k.fx.len()));
            k.fx.insert(at, e);
        }
        // a composition that shows this timeline cannot be in it
        ed::mutate_comp(p, id, |_, _| Ok(()))?;
        Ok(json!({"fx": out, "comp": format!("comp:{id}"), "template": t["name"]}))
    })?;
    Ok(with(info, r).into())
}
/// Where templates are that were taken out of the library: `<when>-<name>.pouncetemplate` (beside those of projects).
fn aside() -> std::path::PathBuf {
    shelf().join(".Removed")
}
fn of_the_library(name: &str) -> Result<std::path::PathBuf> {
    file(&Args::new(json!({"name": name}))?)
}
fn changed() {
    *cache().lock().unwrap_or_else(|e| e.into_inner()) = None
}
/// `library op=remove`: is it there?
pub(super) fn has(name: &str) -> Result<()> {
    ensure!(of_the_library(name)?.is_file(), "the library has no template '{name}'");
    Ok(())
}
/// It is kept aside. (What was made of it stays as it is, and its older versions wait for it.)
pub(super) fn take_out(name: &str) -> Result<()> {
    let f = of_the_library(name)?;
    std::fs::create_dir_all(aside())?;
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_nanos());
    sys::rename_new(&f, &aside().join(format!("{when:024}-{name}.pouncetemplate"))).with_context(|| format!("{} cannot be taken out", f.display()))?;
    changed();
    Ok(())
}
/// `library op=restore`: what was taken out last under these names; under every name that is free when none is given.
pub(super) fn bring_back(names: Option<&[&str]>) -> Result<Vec<String>> {
    let mut there: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(aside()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "pouncetemplate")).filter_map(|p| Some((p.file_stem()?.to_str()?.split_once('-')?.1.to_string(), p))).collect();
    // (the last one of a name first)
    there.sort_by(|a, b| b.1.cmp(&a.1));
    let mut todo = vec![];
    for n in names.unwrap_or_default() {
        let to = of_the_library(n)?;
        ensure!(!to.exists(), "the library has another template '{n}'");
        let f = there.iter().find(|x| x.0 == *n).with_context(|| format!("no template '{n}' was taken out of the library"))?;
        todo.push((n.to_string(), f.1.clone(), to))
    }
    if names.is_none() {
        for (n, f) in &there {
            let Ok(to) = of_the_library(n) else { continue };
            if !to.exists() && !todo.iter().any(|x: &(String, _, _)| x.0 == *n) {
                todo.push((n.clone(), f.clone(), to))
            }
        }
    }
    for (_, f, to) in &todo {
        sys::rename_new(f, to).with_context(|| format!("{} cannot be put back", to.display()))?
    }
    changed();
    Ok(todo.into_iter().map(|x| x.0).collect())
}
/// A template in the library.
fn keep(path: &std::path::Path, t: &Value, taken: Taken) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("library")?)?;
    write_own(path, serde_json::to_string_pretty(t)?.as_bytes(), taken)?;
    changed();
    Ok(())
}
/// `title op=template_import`: a template that somebody sent is one of the library. A newer version of one that is there becomes its newest one, an older one
/// joins the older ones.
pub(super) fn template_import(a: &Args) -> Result<Out> {
    let path = crate::files::target(a, crate::files::TEMPLATE)?;
    let mut t = read(&path)?;
    // (what no version knows how to read is not kept)
    if t["title"].is_object() {
        serde_json::from_value::<ParamSet>(t["title"]["params"].clone()).context("the template has no readable title")?;
    } else {
        serde_json::from_value::<Comp>(t["graph"].clone()).context("the template has no readable composition")?;
    }
    let had = id_in(&t).and_then(|id| all().into_iter().find(|x| x.1.as_ref().is_ok_and(|x| id_in(x) == Some(id))));
    let n = version_in(&t);
    let mut taken = Taken::Fail;
    let to = match had {
        Some((f, Ok(b))) => {
            let id = id_in(&t).context("id")?.to_string();
            let now = version_in(&b);
            let name = b["name"].clone();
            ensure!(!versions(&id, now).contains(&n), "the library has version {n} of {name} already");
            t["name"] = name;
            if n > now {
                keep(&older(&id, now), &b, Taken::Replace)?;
                taken = Taken::Replace;
                f
            } else {
                older(&id, n)
            }
        }
        _ => {
            let own = Args::new(json!({"name": a.str("name").or(t["name"].as_str()).unwrap_or("").trim()}))?;
            let f = file(&own)?;
            ensure!(!f.exists(), "the library has another template '{}': give it another name", own.str("name").unwrap_or(""));
            t["name"] = json!(own.str("name"));
            f
        }
    };
    keep(&to, &t, taken)?;
    crate::makers::library_kept("Templates", &crate::makers::entry(&t), &[]);
    Ok(json!({"name": t["name"], "path": to, "version": n}).into())
}
fn emptied(g: &mut Comp) {
    g.made.iter_mut().flat_map(|m| Arc::make_mut(m)).for_each(|n| n.media = 0);
    for n in &mut g.nodes {
        n.media = 0;
        if let Some(i) = &mut n.inner {
            emptied(Arc::make_mut(i))
        }
    }
}
fn read(path: &std::path::Path) -> Result<Value> {
    let t = pn_base::bounded::text(path, 64 << 20).with_context(|| format!("cannot read {}", path.display()))?;
    let v: Value = serde_json::from_str(&t).with_context(|| format!("{} is not a template", path.display()))?;
    ensure!(v["pounce"] == "template", "{} is not a template of Pounce", path.display());
    ensure!(v["version"].as_u64().is_some_and(|v| v <= FORMAT), "{} was made by a later version", path.display());
    // (what a call makes of a template is also of the agents who made it)
    crate::makers::library_used("Templates", &crate::makers::entry(&v));
    Ok(v)
}
pub(super) fn template_list(app: &App) -> Result<Out> {
    let mut v = vec![];
    let p = app.project();
    for (f, t) in all() {
        match t {
            Ok(t) => {
                let zones: Vec<Value> = t["media"].as_object().into_iter().flatten().map(|(k, m)| json!({"node": k, "name": m["name"], "drop_zone": m["drop_zone"]})).collect();
                let now = version_in(&t);
                let mut o = json!({"name": t["name"], "path": f, "kind": if t["title"].is_object() { "title" } else if used_as(&t) == Use::Picture { "composition" } else { used_as(&t).word() }, "media": zones, "version": now});
                if let Some(id) = id_in(&t) {
                    o["versions"] = json!(versions(id, now));
                    let used: Vec<Value> = made_of(&p).into_iter().filter(|u| u.1.id == id).map(|u| json!({"clip": cid(u.0), "version": u.1.version, "newer": u.1.version < now})).collect();
                    if !used.is_empty() {
                        o["used"] = json!(used)
                    }
                }
                v.push(o)
            }
            Err(e) => v.push(json!({"path": f, "error": format!("{e:#}")})),
        }
    }
    Ok(json!({"templates": v}).into())
}
/// Clips of the project whose composition was made of a template.
fn made_of(p: &Project) -> Vec<(Id, Arc<FromTemplate>)> {
    let comps = p.comps.values().filter_map(|c| Some((c.id, c.template.clone()?)));
    comps.flat_map(|(c, t)| p.comp_users(c).into_iter().map(move |u| (u.1, t.clone()))).collect()
}
/// `title op=template_update`: what was made of a template becomes another version of it, with the values and the media that it has.
pub(super) fn template_update(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let version = a.u32("version");
    // the composition of a clip, those that are its effects, and those of its transitions
    let made = |c: &Clip| -> Vec<(Id, Arc<FromTemplate>)> {
        let own = (c.kind == ClipKind::Comp).then_some(c.comp);
        let all = own.into_iter().chain(c.fx.iter().map(|f| f.comp)).chain(c.transition_comps());
        all.filter_map(|i| Some((i, p.comp(i)?.template.clone()?))).collect()
    };
    let ids: Vec<Id> = match a.get("clips") {
        Some(_) => a.need_clips("clips", app, &seq)?,
        None => seq.video.iter().flat_map(|t| &t.clips).filter(|c| !made(c).is_empty()).map(|c| c.id).collect(),
    };
    ensure!(!ids.is_empty(), "nothing on timeline '{}' was made of a template", seq.name);
    let shelf: Vec<Value> = all().into_iter().filter_map(|t| t.1.ok()).collect();
    let mut todo: Vec<(Id, Value, u32)> = vec![];
    for id in &ids {
        let c = seq.clip(*id).with_context(|| format!("no clip:{id}"))?;
        let of = made(c);
        ensure!(!of.is_empty(), "clip:{id} '{}' was not made of a template, and has no effect or transition that was", c.name);
        for (comp, t) in of {
            let now = shelf.iter().find(|x| id_in(x) == Some(&t.id)).with_context(|| format!("the template '{}' is not in the library", t.name))?;
            let x = read_version(now.clone(), version)?;
            if version_in(&x) != t.version && !todo.iter().any(|y| y.0 == comp) {
                todo.push((comp, x, t.version))
            }
        }
    }
    if todo.is_empty() {
        return Ok(json!({"updated": [], "note": "they are of that version already"}).into());
    }
    let (r, info) = app.mutate(a, "Template version", |p| {
        let mut out = vec![];
        for (id, t, was) in &todo {
            let old = p.comp(*id).context("the composition is gone")?.clone();
            let g: Comp = serde_json::from_value(t["graph"].clone()).context("the template has no readable composition")?;
            let mut g = pn_model::comp::fresh_comp(p, &g);
            // what a loader showed the loader of that name shows
            let had: Vec<(String, Id)> = old.all_nodes().iter().filter(|n| n.media != 0).map(|n| (n.title().to_string(), n.media)).collect();
            let loaders: Vec<(Id, String)> = g.all_nodes().iter().filter(|n| n.kind == "media").map(|n| (n.id, n.title().to_string())).collect();
            for (n, title) in loaders {
                if let (Some((_, m)), Some(x)) = (had.iter().find(|h| h.0 == title), g.find_mut(n)) {
                    x.media = *m
                }
            }
            g.template = from_template(t);
            (g.id, g.bin, g.name) = (*id, old.bin, old.name.clone());
            let s = g.published_schema();
            ed::mutate_comp(p, *id, |_, c| {
                *c = g;
                Ok(())
            })?;
            // values of settings that this version does not have go, and it is said
            let mut lost: Vec<String> = vec![];
            for (q, c) in p.comp_users(*id) {
                let c = p.clip_mut(q, c)?;
                let own = (c.kind == ClipKind::Comp && c.comp == *id).then_some(&mut c.gen_params);
                let joins = c.head.iter_mut().chain(&mut c.tail).filter(|t| t.comp == *id).map(|t| &mut t.params);
                for set in own.into_iter().chain(c.fx.iter_mut().filter(|f| f.comp == *id).map(|f| &mut f.params)).chain(joins) {
                    let gone: Vec<String> = set.iter().map(|v| v.id.to_string()).chain(set.links().map(|l| l.0.to_string())).filter(|k| s.def(k).is_none() && !(pn_model::exact::is_digits(k) && s.def(k.trim_end_matches('#')).is_some())).collect();
                    for k in gone {
                        set.unlink(&k);
                        set.reset(&k);
                        if !lost.contains(&k) {
                            lost.push(k)
                        }
                    }
                }
            }
            out.push(json!({"comp": format!("comp:{id}"), "template": t["name"], "from": was, "to": version_in(t), "lost": lost}))
        }
        Ok(out)
    })?;
    for x in &r {
        let lost: Vec<&str> = x["lost"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !lost.is_empty() {
            value::warn(format!("{}: version {} has no {}: what was set there is gone", x["template"].as_str().unwrap_or(""), x["to"], lost.join(", ")))
        }
    }
    Ok(with(info, json!({"updated": r})).into())
}
fn from_template(t: &Value) -> Option<Arc<FromTemplate>> {
    Some(Arc::new(FromTemplate { id: id_in(t)?.to_string(), name: t["name"].as_str().unwrap_or("").to_string(), version: version_in(t) }))
}
/// `title op=template_apply`: a clip of a template; `media` fills its loaders.
pub(super) fn template_apply(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let t = read_version(read(&file(a)?)?, a.u32("version"))?;
    ensure!(used_as(&t) == Use::Picture, "the template {} is a {}: {}", t["name"], used_as(&t).word(), if used_as(&t) == Use::Effect { "fx(op=add, type=\"template:<name>\") puts it on a clip" } else { "transition(op=set, type=custom, template) puts it on an edit" });
    let vals = values(a);
    let given = a.get("media").and_then(Value::as_object).cloned().unwrap_or_default();
    let at = a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq));
    let dur = a.dur("dur", seq.rate)?.or_else(|| serde_json::from_value(t["duration"].clone()).ok()).unwrap_or(Time::SECOND * 5);
    let track = a.track("track", &seq)?;
    let (r, info) = app.mutate(a, "Template", |p| {
        if t["title"].is_object() {
            ensure!(given.is_empty(), "media: the template is a title, it has no loaders");
            let spec = ed::SourceSpec { kind: ClipKind::Title, generator: "basic".into(), src_in: Some(Time::ZERO), src_out: Some(dur), ..Default::default() };
            let mode = if track.is_some() { ed::PlaceMode::Overwrite } else { ed::PlaceMode::PlaceOnTop };
            let r = ed::place(p, seq.id, &spec, mode, at, track, None, None)?;
            let id = *r.video.first().context("nothing was placed")?;
            dress(p, seq.id, id, &t)?;
            let c = p.clip_mut(seq.id, id)?;
            for (k, v) in &vals {
                match v.as_str().filter(|_| k == "text") {
                    Some(text) => super::titles::set_text(c, text),
                    None => value::set(&mut c.gen_params, schemas::title(), k, v, None, Some(&seq))?,
                }
            }
            return Ok(json!({"clip": cid(id), "start": time_json(&seq, r.start), "end": time_json(&seq, r.end)}));
        }
        let id = comp_of(p, &t, &given)?;
        let out = put(app, a, p, &seq, id, &vals, Some(length(&t)))?;
        if let Some(c) = out["clip"].as_str().and_then(|c| c[5..].parse().ok()) {
            dress(p, seq.id, c, &t)?
        }
        Ok(out)
    })?;
    let mut out = with(info, r);
    out["template"] = t["name"].clone();
    out["version"] = json!(version_in(&t));
    Ok(out.into())
}
/// A template of a transition, put into a project that shows what it looks like.
pub fn transition_of(p: &mut Project, name: &str) -> Option<Transition> {
    let t = of_use(name, false, Use::Transition).ok()?;
    Some(Transition { kind: pn_model::transition::COMP.into(), comp: comp_of(p, &t, &Default::default()).ok()?, dur: Time::SECOND, ..Default::default() })
}
/// The composition of a template in a project: its loaders show what is given, else the same files where they are in this project (drop zones wait for theirs).
pub(super) fn comp_of(p: &mut Project, t: &Value, given: &serde_json::Map<String, Value>) -> Result<Id> {
    let mut g: Comp = serde_json::from_value(t["graph"].clone()).context("the template has no readable composition")?;
    let mut fill: Vec<(Id, Id)> = vec![];
    for (node, m) in t["media"].as_object().into_iter().flatten() {
        let n: Id = node.parse().context("the template names a node that is not a number")?;
        let name = g.find(n).map(|x| x.title().to_string()).unwrap_or_default();
        let said = given.get(node).or_else(|| given.get(&name)).or_else(|| given.get(m["name"].as_str().unwrap_or("")));
        let id = match said {
            Some(v) => {
                let i = id_of(v).context("media: {node: media:7}")?;
                ensure!(p.media.contains_key(&i), "no media:{i}");
                i
            }
            None if m["drop_zone"] == true => 0,
            None => p.media.values().find(|x| Some(&*x.path) == m["path"].as_str()).map_or(0, |x| x.id),
        };
        fill.push((n, id))
    }
    for (k, _) in given {
        ensure!(t["media"].as_object().is_some_and(|m| m.iter().any(|(n, v)| n == k || v["name"] == k.as_str() || n.parse().ok().and_then(|n| g.find(n)).is_some_and(|x| x.title() == k))), "the template has no loader '{k}'")
    }
    for (n, id) in &fill {
        if let Some(x) = g.find_mut(*n) {
            x.media = *id
        }
    }
    let mut fresh = pn_model::comp::fresh_comp(p, &g);
    fresh.template = from_template(t);
    Ok(p.add_comp(fresh))
}
/// What a template looks like beside its composition, and of which frame its places are.
fn look(t: &Value) -> Result<(ed::Look, Option<(u32, u32)>)> {
    let mut l: ed::Look = match &t["look"] {
        Value::Null => Default::default(),
        v => serde_json::from_value(v.clone()).context("the template has no readable look")?,
    };
    if is_title(t) {
        l.own = serde_json::from_value(t["title"]["params"].clone()).context("the template has no readable title")?;
        l.runs = serde_json::from_value(t["title"]["runs"].clone()).unwrap_or_default();
        l.runs.retain(|r| r.problem().is_none());
        l.runs.truncate(pn_model::rich::MOST_RUNS);
        l.video = serde_json::from_value(t["title"]["video"].clone()).unwrap_or_default()
    } else {
        l.video = serde_json::from_value(t["video"].clone()).unwrap_or_default()
    }
    // (files of before it was written have none: their places are what they are)
    let frame = t["frame"].as_array().and_then(|f| Some((u32::try_from(f.first()?.as_u64()?).ok()?, u32::try_from(f.get(1)?.as_u64()?).ok()?)));
    Ok((l, frame.filter(|f| [f.0, f.1].iter().all(|x| (1..=65536).contains(x)))))
}
/// What a clip has of a template beside its composition: where its picture lies, what is done to it, of a title its look and its words too.
pub(super) fn dress(p: &mut Project, seq: Id, clip: Id, t: &Value) -> Result<()> {
    let (l, frame) = look(t)?;
    ed::put_look(p, seq, clip, &l, frame)?;
    if is_title(t) {
        let c = p.clip_mut(seq, clip)?;
        c.name = c.gen_params.text("text").lines().next().unwrap_or("").chars().take(40).collect()
    }
    Ok(())
}
/// The same for the library, in a frame of 1920 by 1080.
pub(super) fn dressed(p: &mut Project, c: &mut Clip, t: &Value) -> Result<()> {
    let (l, frame) = look(t)?;
    ed::looked(p, c, &l)?;
    if let Some(f) = frame {
        *c = ed::clip_into(p, c, f, &Sequence { width: 1920, height: 1080, ..Default::default() })
    }
    Ok(())
}
/// A template of the library, by its name.
pub(super) fn named(name: &str) -> Result<Value> {
    read(&file(&Args::new(json!({"name": name}))?)?)
}
pub(super) fn is_title(t: &Value) -> bool {
    t["title"].is_object()
}
/// How long a clip of a template is when nothing is said (`template_apply`).
pub(super) fn usual(a: &Args) -> Result<Time> {
    let t = read(&file(a)?)?;
    Ok(if is_title(&t) { serde_json::from_value(t["duration"].clone()).unwrap_or(Time::SECOND * 5) } else { length(&t) })
}
pub(super) fn length(t: &Value) -> Time {
    serde_json::from_value(t["duration"].clone()).ok().filter(|d: &Time| d.0 > 0).unwrap_or(Time::SECOND * 5)
}

// ------------------------------------------------------------------ for the window
/// A template of the library as it is listed.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub title: bool,
    pub used: Use,
    pub version: u32,
}
/// (of which folder)
type Cache = std::sync::Mutex<Option<(std::path::PathBuf, Arc<Vec<Listed>>)>>;
fn cache() -> &'static Cache {
    static C: Cache = std::sync::Mutex::new(None);
    &C
}
/// The templates of the library. The folder is read once, and again after this program has written into it.
pub fn listed() -> Arc<Vec<Listed>> {
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    let here = shelf();
    if c.as_ref().is_none_or(|c| c.0 != here) {
        let v = all().into_iter().filter_map(|(f, t)| {
            let (t, name) = (t.ok()?, f.file_stem()?.to_str()?.to_string());
            Some(Listed { id: id_in(&t).unwrap_or("").to_string(), title: is_title(&t), used: used_as(&t), version: version_in(&t), name })
        });
        *c = Some((here, Arc::new(v.collect())))
    }
    c.as_ref().map(|c| c.1.clone()).unwrap_or_default()
}
