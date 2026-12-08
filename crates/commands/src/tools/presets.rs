//! Render presets of a person's own.
use super::*;
use pn_engine::job as jobs;
use pn_engine::render_presets as own;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![D {
        name: "render_preset", title: "Render presets", zh: "渲染预设", core: false, ro: false, destr: true, idem: false,
        ops: &["list", "get", "save", "update", "remove", "restore", "export", "import", "apply"],
        desc: "Presets of your own for renders, kept in the library for all projects. op=list: Pounce's and your own ; get(id) its values ; save(name, job? (job:0 = draft, default) or values?, icon?, note?, replace?, only? burn: the burn-ins alone, which are put over what a job has) keeps the settings of a job ; update(id, job? | values?, name?, icon?, note?) changes one ; remove(id) takes it off the list, restore(id) brings it back ; export(ids, path: file or folder) ; import(path) ; apply(id, job? = draft) sets a waiting job to it. Own ids begin with user: and work wherever a preset is asked for. File name, place, range and cover belong to jobs, not to presets. Values of newer versions stay in the file.",
        schema: || obj(json!({"id": st("Preset id (user:..., or one of Pounce's)."), "ids": strs("Presets to export."), "name": st("Name."), "job": st("job:<id>, job:0 = draft"), "values": free("Job parameters."), "icon": st("Icon name."), "note": st("Note."), "replace": boolean("Replace a preset of this name."), "only": en(&["burn"], "save: the burn-ins alone."), "path": st("File (export: of one preset)."), "folder": st("export: folder for the files of several."), "overwrite": boolean("Replace an existing file.")})),
        run,
    }.into()]
}
/// A render preset of one's own that a call takes: what it makes of it is also of the agents who made it (`makers::library_used`).
pub(super) fn used(id: &str) {
    if let Some(p) = own::get(id) {
        crate::makers::library_used("Render Presets", &crate::makers::entry(&p.params))
    }
}
/// The person has kept this preset, with the hooks that it names: as it is, and nobody else.
pub(super) fn hooks_theirs(id: &str) -> bool {
    own::get(id).is_some_and(|p| !render::names_some(&p.params) || crate::makers::library_own("Render Presets", &crate::makers::entry(&p.params)))
}
/// Kept by whoever calls, with the agents of the job that it was made of.
fn kept(app: &App, a: &Args, p: own::UserPreset) -> own::UserPreset {
    let job = a.get("job").and_then(render::job_id).unwrap_or(0);
    let p0 = app.project();
    let j = if job == 0 { Some(&p0.draft) } else { p0.queue.iter().find(|j| j.id == job) };
    let of = j.map(|j| crate::makers::agents_of(&j.by_ai, &pn_model::by_ai::KINDS)).unwrap_or_default();
    crate::makers::library_kept("Render Presets", &crate::makers::entry(&p.params), &of);
    p
}
fn shown(p: &own::UserPreset) -> Value {
    let mut o = json!({"id": p.id, "name": p.name, "group": "user", "extension": jobs::extension(&p.params)});
    for (k, v) in [("icon", &p.icon), ("note", &p.note), ("only", &p.only)] {
        if !v.is_empty() {
            o[k] = json!(v);
        }
    }
    if !p.unknown.is_empty() {
        o["unknown_values"] = json!(p.unknown);
    }
    o
}
/// Own presets as `render(op=presets)` lists them.
pub(super) fn listed() -> Vec<Value> {
    let full = |p: &own::UserPreset| {
        let mut o = shown(p);
        o["values"] = p.params.to_view(schemas::job(), None);
        o
    };
    own::shelf().presets.iter().map(full).collect()
}
/// The parameters that are meant: those of a job, with values on top.
fn params(app: &App, a: &Args, base: Option<ParamSet>) -> Result<ParamSet> {
    let p = app.project();
    let mut out = match (a.get("job"), base) {
        (None, Some(b)) => b,
        (j, _) => {
            let id = j.map(|v| render::job_id(v).with_context(|| format!("cannot read {v} as a job"))).transpose()?.unwrap_or(0);
            let mut v = jobs::job(&p, id).with_context(|| format!("no job:{id}"))?.params;
            // (what somebody else has named is not named by whoever keeps it)
            if !render::hooks_of_person(app, id) {
                render::unnamed(&mut v);
            }
            v
        }
    };
    if let Some(v) = a.get("values").and_then(|v| v.as_object()) {
        for (k, x) in v {
            value::set(&mut out, schemas::job(), k, x, None, None)?
        }
    }
    Ok(out)
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let id = || a.need("id");
    Ok(match a.op() {
        "list" => {
            let s = own::shelf();
            let broken: Vec<Value> = s.broken.iter().map(|b| json!({"file": b.0, "error": b.1})).collect();
            let mut all: Vec<Value> = pn_engine::export::PRESETS.iter().map(|p| json!({"id": p.id, "name": p.en, "name_zh": p.zh, "group": p.group, "extension": p.ext})).collect();
            all.extend(s.presets.iter().map(shown));
            json!({"presets": all, "broken": broken, "folder": own::folder()})
        }
        "get" => {
            let i = id()?;
            let p = jobs::preset_params(i).with_context(|| format!("unknown preset '{i}'. Presets: {}", jobs::preset_ids().join(", ")))?;
            json!({"id": i, "values": p.to_view(schemas::job(), None)})
        }
        "save" => {
            let v = params(app, a, None)?;
            shown(&kept(app, a, own::save_of(a.need("name")?, &v, a.str("icon").unwrap_or(""), a.str("note").unwrap_or(""), a.bool("replace") == Some(true), a.str("only").unwrap_or(""))?))
        }
        "update" => {
            let i = id()?;
            let mut had = own::get(i).map(|p| p.params);
            let gone = had.as_mut().is_some_and(|v| !render::of_preset(v, i).is_empty());
            let v = if a.get("job").is_some() || a.get("values").is_some() { Some(params(app, a, had)?) } else { had.filter(|_| gone) };
            shown(&kept(app, a, own::update(i, a.str("name"), a.str("icon"), a.str("note"), v.as_ref())?))
        }
        "remove" => json!({"removed": id()?, "kept_in": own::remove(id()?)?}),
        "restore" => shown(&own::restore(id()?)?),
        "export" => {
            let ids = if a.get("ids").is_some() { a.strings("ids") } else { vec![id()?.to_string()] };
            let mut made = vec![];
            if a.get("folder").is_some() {
                let d = abs_path(a.need("folder")?);
                ensure!(a.bool("overwrite") != Some(true), "a folder gets files of new names only; overwrite is for one file (path)");
                // all of them or none
                let all: Vec<_> = ids.iter().map(|i| own::text(i).map(|(name, text)| (d.join(name), text))).collect::<Result<_>>()?;
                for (f, _) in &all {
                    crate::files::allowed(app, f, false)?
                }
                for (f, text) in all {
                    crate::files::put(app, a, &f, &text)?;
                    made.push(f)
                }
            } else {
                ensure!(ids.len() == 1, "path is the file of one preset; several go into a folder");
                let f = crate::files::target(a, crate::files::PRESET)?;
                crate::files::put(app, a, &f, &own::text(&ids[0])?.1)?;
                made.push(f)
            }
            json!({"files": made})
        }
        "import" => {
            let mut p = own::import(&abs_path(a.need("path")?))?;
            // (hooks are of this Mac, and a file from elsewhere names none of them)
            let mut v = p.params.clone();
            if !render::of_preset(&mut v, &p.id).is_empty() {
                p = own::update(&p.id, None, None, None, Some(&v))?
            }
            shown(&kept(app, a, p))
        }
        _ => {
            let i = id()?.to_string();
            used(&i);
            let job = a.get("job").map(|v| render::job_id(v).with_context(|| format!("cannot read {v} as a job"))).transpose()?.unwrap_or(0);
            let (r, info) = app.mutate(a, "Render job", |p| {
                let j = render::find_job(p, job)?;
                jobs::apply_preset(j, &i)?;
                render::of_preset(&mut j.params, &i);
                Ok(json!({"job": format!("job:{job}"), "preset": i}))
            })?;
            if !app.rehearsing(a) {
                render::hooks_by_preset(app, job, &i)
            }
            with(info, r)
        }
    }
    .into())
}
