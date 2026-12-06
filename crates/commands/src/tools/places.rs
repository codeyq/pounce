//! Where things are: the folders a project works in, and the rules of this Mac that say where a volume is now.
use super::*;
use pn_model::places::{Place, Rule, Rules, rename, rules, set_rules, there as lies};
use std::path::Path;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "media_location", title: "Media locations", zh: "媒体位置", core: false, ro: false, destr: false, idem: true, ops: &["get", "set", "map", "unmap", "check", "apply"],
            desc: "Where things are. op=get: the folders of the project and the rules of this Mac ; set(values: {media, proxies, stills, renders, cache}) folders the project works in, relative ones count from the project file, '' = the default place (cache: where the pictures that are kept of its timelines go, instead of the place of this Mac; a drive that is not there: this Mac) ; map(from, to) a rule of this Mac: what lay below one path lies below the other now (volumes with another name, other users' folders); used when projects are opened ; unmap(from) ; check: which files are found, which are missing, which a rule would find ; apply: names of missing files in the open project become those the rules give (one undoable step).",
            schema: || obj(json!({"values": free("Folders."), "from": st("Absolute path."), "to": st("Absolute path.")})), run }.into(),
    ]
}
/// A folder the project works in, absolute; None = the default place.
pub(crate) use pn_model::places::folder;
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    Ok(match a.op() {
        "get" => {
            let f = &p.folders;
            let one = |x: &str| json!({"folder": x, "is": folder(&p, x)});
            // (a project from elsewhere names no place outside of its own folder: until it is chosen here, this Mac's is used)
            let written = |x: &str, at: std::path::PathBuf| json!({"folder": x, "is": folder(&p, x), "used": at});
            json!({"folders": {"media": one(&f.media), "proxies": written(&f.proxies, pn_engine::proxies::folder(&p)), "stills": one(&f.stills), "renders": one(&f.renders), "cache": written(&f.cache, app.engine.cache.dir())}, "rules": rules().map})
        }
        "set" => {
            let v = a.get("values").and_then(Value::as_object).context("'values' is required, e.g. {\"media\": \"Media\"}")?.clone();
            // (what is made by itself goes there from then on)
            for d in v.values().filter_map(Value::as_str).filter_map(|x| folder(&p, x.trim())) {
                if let Some(why) = ground::closed(&d) {
                    bail!("cannot write into {}: {why}; choose another folder", d.display())
                }
            }
            let (_, info) = app.mutate(a, "Folders", |p| {
                for (k, x) in &v {
                    let x = x.as_str().with_context(|| format!("{k} must be a folder"))?.trim().to_string();
                    ensure!(!x.split('/').any(|c| c == ".."), "'{x}' leaves the project's folder; give an absolute path");
                    match k.as_str() {
                        "media" => p.folders.media = x,
                        "proxies" => p.folders.proxies = x,
                        "stills" => p.folders.stills = x,
                        "renders" => p.folders.renders = x,
                        "cache" => p.folders.cache = x,
                        _ => bail!("unknown folder '{k}'. Valid: media, proxies, stills, renders, cache"),
                    }
                }
                Ok(())
            })?;
            // (what a project from elsewhere names is not written into by itself)
            if !v.is_empty() && !DRY.get() && a.bool("dry_run") != Some(true) {
                pn_engine::chosen::choose(&app.engine.doc.snapshot(), v.keys().map(String::as_str), crate::files::by_agent(app))?;
                app.engine.cache.look_again()
            }
            info
        }
        "map" => {
            let trim = |s: &str| without_tilde(s.trim()).trim_end_matches('/').to_string();
            let (from, to) = (trim(a.need("from")?), trim(a.need("to")?));
            ensure!(from != to, "from and to are the same path: {from}");
            let mut r = Rules::clone(&rules());
            r.forget(&from);
            r.map.push(Rule { from, to });
            r.map.sort_by(|a, b| a.from.cmp(&b.from));
            set_rules(&r)?;
            json!({"rules": r.map})
        }
        "unmap" => {
            let from = without_tilde(a.need("from")?.trim()).trim_end_matches('/').to_string();
            let mut r = Rules::clone(&rules());
            let n = r.map.len();
            r.forget(&from);
            ensure!(r.map.len() < n, "there is no rule for '{from}'. Rules: {}", r.map.iter().map(|x| x.from.as_str()).collect::<Vec<_>>().join(", "));
            set_rules(&r)?;
            json!({"rules": r.map})
        }
        "check" => {
            let (mut there, mut missing, mut mapped) = (0, vec![], vec![]);
            for ((k, s), n) in pn_model::places::list(&p) {
                if lies(k, &s) || k == Place::Media && p.media.values().any(|m| m.path == s && pn_engine::carry::files_exist(m)) {
                    there += k.read() as usize;
                } else if let Some(t) = rules().find(k, &s) {
                    mapped.push(json!({"what": k, "path": s, "to": t, "uses": n}));
                } else if k.read() || pn_media::volume_root(Path::new(&s)).is_some_and(|v| !v.exists()) {
                    // (where something is written is made when it is: a volume is not)
                    missing.push(json!({"what": k, "path": s, "uses": n}));
                }
            }
            json!({"found": there, "missing": missing, "a_rule_finds": mapped})
        }
        _ => {
            let r = rules();
            ensure!(!r.is_empty(), "there are no rules: media_location(op=map, from=…, to=…)");
            let find = |k: Place, s: &str| (!lies(k, s)).then(|| r.find(k, s)).flatten();
            let (n, info) = app.mutate(a, "Map locations", |p| {
                let n = rename(p, find);
                for m in p.media.values_mut().filter(|m| m.offline && Path::new(&m.path).exists()) {
                    Arc::make_mut(m).offline = false;
                }
                Ok(n)
            })?;
            with(info, json!({"renamed": n}))
        }
    }
    .into())
}
