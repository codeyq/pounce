//! `model`: the networks that Pounce has, those that people give it, and which of them a project uses (ai-models).
use super::*;
use pn_vision::nets::{self, For, Given, Package};

/// What files of packages are called.
pub const ENDING: &str = nets::ENDING;
/// The networks; and what is made by providers, as long as this version has them (`doors::HELD`).
const NETWORKS: &str = "Networks on this Mac, and which the project uses. op=list: those that come with Pounce and those that people gave: what each is for, whose it is, size, SHA-256, licence, whether it runs on this Mac and is used, and those that the project asks for and that are not here ; check(id?) reads the numbers again and says whether they are what they were, with the text of the licence ; install(path, overwrite?) puts a package (.pouncenet, one file; how one is made: write), or a Core ML model that makes a picture of a picture (.mlmodel: a style for the effect style_transfer), into the library: one that was changed, has no licence or is for something else is refused; another one of its id stays, with overwrite=true it is kept aside ; use(id) the project uses it, undoable (that of Pounce: its id) ; remove(id) keeps a package aside, Pounce's own stands in for it ; write(id, path) one as a package, for another Mac. Nothing is downloaded: there is no place that networks are loaded from.";
const WITH_PROVIDERS: &str = "Networks on this Mac, and which the project uses. op=list: those that come with Pounce and those that people gave: what each is for, whose it is, size, SHA-256, licence, whether it runs on this Mac and is used, and those that the project asks for and that are not here ; check(id?) reads the numbers again and says whether they are what they were, with the text of the licence ; install(path, overwrite?) puts a package (.pouncenet, one file; how one is made: write), or a Core ML model that makes a picture of a picture (.mlmodel: a style for the effect style_transfer), into the library: one that was changed, has no licence or is for something else is refused; another one of its id stays, with overwrite=true it is kept aside ; use(id) the project uses it, undoable (that of Pounce: its id) ; remove(id) keeps a package aside, Pounce's own stands in for it ; write(id, path) one as a package, for another Mac. Nothing is downloaded: there is no place that networks are loaded from. Pictures, films, music and sounds from words, and more of a clip than was recorded, are made by providers: programs that the person has put on this Mac and allowed, with their own key and at their cost; Pounce has none of its own. providers(id?) which there are, what each makes, for how much, what it sends where ; generate(kind: extend|image|video|music|sfx, prompt, provider?, dur?, size?, seed?, at?, track?: onto the timeline, else into the bin Generated; kind=extend: clip, edge=tail|head, dur: frames or room tone beyond its recording, as handles, prompt may be left out; cost: as dry_run=true told it, or nothing is made): the person is asked, with what it costs and what leaves this Mac. Every clip of it says who made it. provider_add(path: a folder with provider.json), provider_allow(id, hash, per_day?: what it may spend in a day without asking), provider_key(id, key), provider_remove(id): only the person at this Mac, never an agent.";
pub(super) fn tools() -> Vec<ToolDef> {
    vec![D {
        name: "model", title: "Networks", zh: "模型管理", core: false, ro: false, destr: false, idem: false, ops: &["list", "check", "install", "use", "remove", "write", "providers", "provider_add", "provider_allow", "provider_key", "provider_remove", "generate"],
        desc: WITH_PROVIDERS,
        schema: || obj(json!({"id": st("Id of a network (op=list) or of a provider."), "path": st("Package to install, or to write; provider_add: the folder."), "overwrite": boolean("Replace an existing file."), "kind": en(&super::generate::KINDS, "generate: what."), "prompt": st("generate: in words."), "provider": st("generate: which (default: the first that makes it)."), "dur": dur_s("generate: how long."), "size": json!({"type": "array", "items": {"type": "integer"}, "minItems": 2, "maxItems": 2, "description": "generate: width and height (default: those of the timeline)."}), "seed": int("generate: the same number, the same result, where the provider can."), "cost": st("generate: what it costs, as dry_run=true told it (\"0.25 USD\", \"unknown\")."), "clip": st("extend: the clip."), "edge": en(&["tail", "head"], "extend: which end (tail)."), "at": time_s(), "track": st("generate: V2, A1..."), "timeline": tl_s(), "hash": st("provider_allow: the mark of what was read."), "per_day": num("provider_allow: what it may spend in a day without the person being asked (0)."), "key": secret("provider_key: the key; without it the key is taken away.")})),
        run,
    }.into()]
}
/// The command as this version tells of it where it holds providers back.
pub(super) fn networks() -> ToolDef {
    D {
        name: "model", title: "Networks", zh: "模型管理", core: false, ro: false, destr: false, idem: false, ops: &["list", "check", "install", "use", "remove", "write"],
        desc: NETWORKS,
        schema: || obj(json!({"id": st("Id of a network (op=list)."), "path": st("Package to install, or to write."), "overwrite": boolean("Replace an existing file.")})),
        run,
    }
    .into()
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if super::generate::OPS.contains(&a.op()) {
        return super::generate::run(app, c, a);
    }
    let dry = a.bool("dry_run") == Some(true);
    Ok(match a.op() {
        "install" => {
            let path = abs_path(a.need("path")?);
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": "the package comes into the library", "network": facts(app, &nets::look(&path)?, None)}).into());
            }
            let p = nets::install(&path, a.bool("overwrite") == Some(true))?;
            app.engine.playback.invalidate();
            json!({"installed": facts(app, &p, None), "note": format!("model(op=use, id={}) uses it in this project", p.manifest.id)})
        }
        "use" => {
            let id = a.need("id")?;
            let (own, f) = match nets::OWN.into_iter().find(|f| nets::own_id(*f) == id) {
                Some(f) => (None, f),
                None => {
                    let p = found(id)?;
                    let (f, m) = (p.is_for, p.manifest);
                    ensure!(!matches!(f, For::Speech | For::Voice), "{id} is a voice: it is chosen where it speaks, audio_process op=tts or op=convert with voice={id}; a project has no voice of its own");
                    if let Some(why) = nets::unfit(&m.needs) {
                        bail!("{id} does not run here: {why}")
                    }
                    (Some(Network { id: m.id, name: m.name.en, sha256: m.sha256 }), f)
                }
            };
            let (_, info) = app.mutate(a, "Choose a network", |p| {
                match own {
                    Some(n) => _ = p.networks.insert(f.id().into(), n),
                    None => _ = p.networks.remove(f.id()),
                }
                Ok(())
            })?;
            with(info, json!({"uses": id, "for": f.id()}))
        }
        "remove" => {
            let id = a.need("id")?;
            let used = app.project().networks.values().any(|n| n.id == id);
            if dry {
                ensure!(nets::given().iter().any(|g| name_of(g) == id), "there is no package {id} on this Mac");
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "used_here": used, "would": format!("{id} is kept aside")}).into());
            }
            let aside = nets::remove(id)?;
            app.engine.playback.invalidate();
            json!({"removed": id, "kept_aside": aside, "used_here": used, "note": if used { "the project asks for it: Pounce's own stands in for it" } else { "" }})
        }
        "write" => {
            let id = a.need("id")?;
            let (p, file) = match nets::OWN.into_iter().find(|f| nets::own_id(*f) == id) {
                Some(f) => (nets::own(f), nets::own(f).write()?),
                None => (found(id)?, nets::file_of(id)?),
            };
            let to = crate::files::target(a, &[nets::ENDING])?;
            crate::files::put(app, a, &to, &file)?;
            json!({"path": to, "network": facts(app, &p, None)})
        }
        "check" => {
            let one = a.str("id");
            let mut v: Vec<Value> = vec![];
            for f in nets::OWN {
                if one.is_none_or(|i| i == nets::own_id(f)) {
                    let p = nets::own(f);
                    // (as it would be read from a file)
                    let r = p.write().and_then(|b| Package::read(&b)).map(|_| ()).map_err(|e| format!("{e:#}"));
                    v.push(judged(&p.manifest.id, r, Some(&p.licence)))
                }
            }
            for g in nets::given().into_iter().filter(|g| one.is_none_or(|i| i == name_of(g))) {
                v.push(judged(&name_of(&g), g.package.as_ref().map(|_| ()).map_err(Clone::clone), g.package.as_ref().ok().map(|p| &*p.licence)))
            }
            ensure!(!v.is_empty(), "there is no network {} on this Mac; model(op=list) tells which there are", one.unwrap_or_default());
            json!({"checked": v})
        }
        _ => list(app),
    }
    .into())
}
fn judged(id: &str, r: Result<(), String>, licence: Option<&str>) -> Value {
    let mut o = json!({"id": id, "sound": r.is_ok()});
    if let Err(e) = r {
        o["why"] = json!(e)
    }
    if let Some(l) = licence {
        o["licence_text"] = json!(l.trim())
    }
    o
}
/// A package of the person whose place this one would take.
pub(crate) fn replaces(app: &App, a: &Value) -> Option<String> {
    let f = nets::other(&nets::look(&abs_path(a["path"].as_str()?)).ok()?)?;
    (!pn_base::output::is_agents(&f, app.session)).then(|| f.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned()))
}
/// Its file is called by its id.
fn name_of(g: &Given) -> String {
    g.file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}
fn found(id: &str) -> Result<Package> {
    let g = nets::given().into_iter().find(|g| name_of(g) == id).with_context(|| format!("there is no network {id} on this Mac; model(op=list) tells which there are, model(op=install, path) brings one"))?;
    g.package.map_err(|e| anyhow!("{id} cannot be used: {e}"))
}
/// What somebody asks before they use it.
fn facts(app: &App, p: &Package, from: Option<&str>) -> Value {
    let (m, q) = (&p.manifest, app.project());
    let used = match q.networks.get(p.is_for.id()) {
        Some(n) => n.sha256.eq_ignore_ascii_case(&m.sha256),
        None => nets::own_id(p.is_for) == m.id,
    };
    let mut o = json!({"id": m.id, "name": m.name.en, "name_zh": m.name.zh, "for": p.is_for.id(), "what": what(p.is_for), "version": m.version, "by": m.by, "made_of": m.made_of, "licence": m.licence, "bytes": m.bytes, "sha256": m.sha256, "used": used, "runs_here": nets::unfit(&m.needs).is_none()});
    if let Some(w) = nets::unfit(&m.needs) {
        o["why"] = json!(w)
    }
    // whose voice it is, and what is asked before it speaks
    if let Some(who) = m.form.person.as_ref().filter(|_| matches!(p.is_for, For::Speech | For::Voice)) {
        o["voice_of"] = json!(if who.trim().is_empty() { "nobody: a made voice" } else { who.trim() });
        if !who.trim().is_empty() {
            o["consent"] = json!(format!("{} is a real person: it speaks only where the project has a record that they agreed (audio_process op=consent)", who.trim()))
        }
    }
    if let Some(f) = from {
        o["from"] = json!(f)
    }
    o
}
fn what(f: For) -> &'static str {
    match f {
        For::FilmNoise => "nr_net of a node (Neural NR)",
        For::Detail => "the effect detail_recovery, method=network",
        For::FaceAge => "the effect face_age (apparent age of faces)",
        For::Speech => "audio_process op=tts, voice=its id",
        For::Voice => "audio_process op=convert, voice=its id",
        For::Style => "the effect style_transfer",
    }
}
fn list(app: &App) -> Value {
    let mut v: Vec<Value> = nets::OWN.into_iter().map(|f| facts(app, &nets::own(f), Some("comes with Pounce"))).collect();
    v.extend(nets::FIXED.iter().map(|f| json!({"id": f.id, "name": f.en, "name_zh": f.zh, "bytes": f.bytes, "sha256": f.sha256, "licence": "MIT with the Commons Clause", "by": "Pounce", "from": "comes with Pounce", "used": true, "runs_here": true, "replaceable": false})));
    for g in nets::given() {
        v.push(match &g.package {
            Ok(p) => facts(app, p, Some("installed")),
            Err(e) => json!({"id": name_of(&g), "from": "installed", "used": false, "damaged": e}),
        })
    }
    let q = app.project();
    let missing: Vec<Value> = q
        .networks
        .iter()
        .filter_map(|(f, n)| {
            let f = For::find(f)?;
            if !f.has_own() {
                let why = nets::given_for(f, &n.sha256).err()?;
                return Some(json!({"id": n.id, "name": n.name, "for": f.id(), "sha256": n.sha256, "why": format!("{why:#}"), "instead": "nothing: what asks for it does nothing until it is there", "help": "model(op=install, path=its package), or model(op=use, id) with another one"}));
            }
            let why = nets::get(f, Some(&n.sha256)).map_or_else(|e| Some(format!("{e:#}")), |c| c.instead)?;
            Some(json!({"id": n.id, "name": n.name, "for": f.id(), "sha256": n.sha256, "why": why, "instead": nets::own_id(f), "help": "model(op=install, path=its package), or model(op=use, id) with another one"}))
        })
        .collect();
    json!({"networks": v, "missing": missing, "download": "none: there is no place that networks are loaded from"})
}
