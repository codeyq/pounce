//! Projects to begin with, and settings to begin with: templates hold bins, timelines, tracks, rules and jobs; presets hold project settings.
use super::*;
use pn_engine::carry::{clean, package};
use pn_model::places::rename;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "project_template", title: "Templates and presets", zh: "模板与预设", core: false, ro: false, destr: false, idem: false, ops: &["save", "list", "new", "remove", "export", "import", "preset_save", "preset_list", "preset_apply", "preset_default", "preset_remove", "preset_export", "preset_import"],
            desc: "What projects begin with. Templates: op=save(name, clips=false, note?) keeps the open project without media: bins, timelines with their tracks and mixer, colour settings, camera rules, render queue, words, smart bins; clips=true keeps titles, generators and adjustment clips too ; list ; new(template, name?, path?) starts a project from one, everything else like project(op=new) ; remove, export(template, path), import(path). Presets of project settings (rate, size, colour, camera rules, folders): preset_save(name) from the open project, preset_list, preset_apply(name), preset_default(name, '' for none) is used by project(op=new), preset_remove, preset_export(name, path), preset_import(path).",
            schema: || obj(json!({"name": st("Name."), "template": st("Template name."), "note": st("Note."), "clips": boolean("Keep titles, generators and adjustment clips."), "path": st("File."), "overwrite": boolean("Replace an existing file."), "discard": boolean("new: do not autosave the open project first.")})), run }.into(),
    ]
}
fn folder() -> PathBuf {
    support_dir().join("Templates")
}
fn template_file(name: &str) -> PathBuf {
    folder().join(format!("{}.pounce", clean(name)))
}
/// What a template keeps of a project.
pub(super) fn template_of(p: &Project, name: &str, clips: bool) -> Project {
    let mut q = p.clone();
    package::strip_private(&mut q);
    q.ui = p.ui.clone();
    q.name = name.into();
    (q.path, q.uuid, q.sealed) = (String::new(), String::new(), None);
    q.snapshots.clear();
    q.handoffs.clear();
    q.stills.clear();
    q.media.clear();
    q.bins.retain(|b| !b.trash);
    // a template decides rate and size, not the first footage
    q.default_chosen = true;
    let ids: Vec<Id> = q.sequences.keys().copied().collect();
    for id in ids {
        let Ok(s) = q.seq_mut(id) else { continue };
        s.comments.clear();
        (s.mark_in, s.mark_out) = (None, None);
        for t in s.tracks_mut() {
            let t = Arc::make_mut(t);
            t.clips.retain(|c| clips && matches!(c.kind, ClipKind::Title | ClipKind::Generator | ClipKind::Adjustment | ClipKind::Comp));
            for c in &mut t.clips {
                Arc::make_mut(c).link = 0;
            }
        }
    }
    // compositions stay with the clips that show them; the media they loaded are none of a template
    let shown: std::collections::BTreeSet<Id> = q.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).flat_map(|c| pn_model::merge::comps_of(c)).collect();
    q.comps.retain(|id, _| shown.contains(id));
    q.comps.values_mut().for_each(pn_model::merge::unload);
    q
}
/// A project that begins as a template does: an identity of its own.
fn from_template(mut q: Project, name: &str) -> Project {
    q.uuid = pn_model::new_uuid();
    q.name = name.into();
    q.path = String::new();
    q
}
// ------------------------------------------------------------------ presets
fn is_fit(scaling: &u8) -> bool {
    *scaling == 0
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preset {
    pub rate: FrameRate,
    pub size: [u32; 2],
    /// Pixels of new timelines that are not square.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixels: Option<pn_model::pixels::Pixels>,
    /// Audio rate of new timelines; 0 in presets that do not say it.
    pub sample_rate: u32,
    #[serde(skip_serializing_if = "is_fit")]
    pub scaling: u8,
    pub color: ColorSettings,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub camera_rules: Vec<CameraRule>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lut_dirs: Vec<String>,
    pub folders: Folders,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, String>,
    /// What the meters aim at: LUFS and dB of true peak. None in presets that do not say it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monitoring: Option<[f64; 2]>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Shelf {
    presets: BTreeMap<String, Preset>,
    default: String,
}
fn presets_file() -> PathBuf {
    support_dir().join("ProjectPresets.json")
}
fn shelf() -> Result<Shelf> {
    match std::fs::read(presets_file()) {
        Ok(b) => serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", presets_file().display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Shelf::default()),
        Err(e) => Err(e.into()),
    }
}
static WRITING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
fn change<R>(f: impl FnOnce(&mut Shelf) -> Result<R>) -> Result<R> {
    let _one = WRITING.lock();
    let mut s = shelf()?;
    let before = s.clone();
    let r = f(&mut s)?;
    write_atomic(&presets_file(), serde_json::to_string_pretty(&s)?.as_bytes())?;
    // whoever keeps a preset, or makes one the default of new projects, has made it (`makers::library_kept`)
    for x in s.presets.iter().filter(|(n, x)| before.presets.get(*n) != Some(*x)).map(|x| x.1) {
        crate::makers::library_kept(PRESETS, &crate::makers::entry(x), &[])
    }
    if s.default != before.default && !s.default.is_empty() {
        crate::makers::library_kept(PRESETS, &crate::makers::entry(&json!(["default", s.default])), &[])
    }
    Ok(r)
}
const PRESETS: &str = "ProjectPresets.json";
/// The agents who made a preset, or made it the default of new projects (`default`).
fn makers_of(x: &Preset, default: Option<&str>) -> Vec<String> {
    let mut v = crate::makers::library_agents(PRESETS, &crate::makers::entry(x));
    if let Some(d) = default {
        v.extend(crate::makers::library_agents(PRESETS, &crate::makers::entry(&json!(["default", d]))))
    }
    v.sort();
    v.dedup();
    v
}
fn preset_of(p: &Project) -> Preset {
    Preset { rate: p.default_rate, size: [p.default_w, p.default_h], pixels: p.default_pixels, sample_rate: p.default_sample_rate, scaling: p.default_scaling, color: p.color.clone(), camera_rules: p.camera_rules.clone(), lut_dirs: p.lut_dirs.clone(), folders: Folders { shots: vec![], ..p.folders.clone() }, vars: p.vars.clone(), monitoring: Some(super::audio::project_target(p).into()) }
}
fn apply(p: &mut Project, x: &Preset) {
    p.default_rate = x.rate;
    (p.default_w, p.default_h) = (x.size[0], x.size[1]);
    p.default_pixels = x.pixels.and_then(|q| q.mended(x.size[0]));
    if x.sample_rate > 0 {
        p.default_sample_rate = x.sample_rate;
    }
    p.default_scaling = x.scaling.min(pn_model::schemas::FIT.len() as u8 - 1);
    // whoever keeps settings for new projects chose them: the first footage does not change them
    p.default_chosen = true;
    p.color = x.color.clone();
    p.camera_rules = x.camera_rules.clone();
    p.lut_dirs = x.lut_dirs.clone();
    p.folders = x.folders.clone();
    p.vars = x.vars.clone();
    if let Some([lufs, peak]) = x.monitoring
        && x.monitoring != Some(super::audio::project_target(p).into())
        && let Ok(d) = super::render::find_job(p, 0)
    {
        for (k, v) in [("loudness_lufs", lufs), ("true_peak", peak)] {
            if let Err(e) = d.params.set_f(schemas::job(), k, v as f32) {
                logw!("preset", "{k}: {e:#}");
            }
        }
    }
}
/// What a new project begins with: the default preset, if there is one. What an agent made of it, or made the default, is noted on the project as
/// that agent's (its defaults, its colour: `by_ai`), as a step of theirs would be.
pub(super) fn begin(p: &mut Project) {
    if let Ok(s) = shelf() {
        if let Some(x) = s.presets.get(&s.default) {
            let before = p.clone();
            apply(p, x);
            let agents = makers_of(x, Some(&s.default));
            if !agents.is_empty() {
                pn_model::by_ai::behind(&agents, || pn_model::by_ai::note(&before, p));
            }
        }
    }
}
/// The empty project that a start begins with is a new one like every other.
pub(crate) fn at_start(doc: &pn_model::Document) {
    let was = doc.snapshot();
    let mut p = Project::clone(&was);
    begin(&mut p);
    if p != *was && was.path.is_empty() && was.media.is_empty() && was.sequences.is_empty() && doc.position().0 == 0 && !doc.dirty() {
        doc.reset(p)
    }
}
fn known<'a>(s: &'a Shelf, name: &str) -> Result<&'a Preset> {
    s.presets.get(name).with_context(|| format!("no preset '{name}'. Presets: {}", s.presets.keys().cloned().collect::<Vec<_>>().join(", ")))
}
fn checked(x: &Preset) -> Result<()> {
    ensure!(x.rate.num > 0 && x.rate.den > 0, "the preset has no frame rate");
    ensure!(x.sample_rate == 0 || (8000..=384_000).contains(&x.sample_rate), "the preset has no usable sample rate");
    ensure!(x.size.iter().all(|s| (16..=16384).contains(s)), "the preset has no usable frame size");
    ensure!(pn_color::find_space(&x.color.working).is_some(), "the preset names a working space that is not known: {}", x.color.working);
    Ok(())
}
fn in_preset(mut x: Preset, f: &dyn Fn(&str) -> String) -> Preset {
    for l in x.camera_rules.iter_mut().map(|r| &mut r.pipeline).chain([&mut x.color.defaults]) {
        (l.lut, l.look) = (f(&l.lut), f(&l.look));
    }
    x.lut_dirs.iter_mut().for_each(|d| *d = f(d));
    for d in [&mut x.folders.media, &mut x.folders.proxies, &mut x.folders.stills, &mut x.folders.renders, &mut x.folders.cache] {
        *d = f(d);
    }
    x
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let name = || -> Result<String> {
        let n = a.need("name")?.trim().to_string();
        ensure!(!n.is_empty(), "'name' is empty");
        Ok(n)
    };
    Ok(match a.op() {
        "save" => {
            let n = name()?;
            let f = template_file(&n);
            ensure!(!f.exists(), "there is a template '{n}' already; remove it first");
            let mut q = template_of(&app.project(), &n, a.bool("clips").unwrap_or(false));
            q.notes = a.str("note").unwrap_or(&q.notes).to_string();
            let problems = pn_model::validate::validate(&q);
            ensure!(problems.is_empty(), "the project cannot be a template: {}", problems.join("; "));
            std::fs::create_dir_all(folder())?;
            let text = pn_model::serialize::project_bytes(&q, None)?;
            write_own(&f, text.as_bytes(), Taken::Fail)?;
            pn_model::older::note_written(&f, text.as_bytes(), q.next_id);
            crate::makers::library_kept("Templates", text.as_bytes(), &[]);
            json!({"saved": n, "timelines": q.sequences.len(), "bins": q.bins.len()})
        }
        "list" => {
            let mut v = vec![];
            for f in std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pounce")) {
                match pn_model::serialize::load_project(&f) {
                    Ok(q) => v.push(json!({"name": q.name, "note": q.notes, "timelines": q.sequences.values().map(|s| s.name.clone()).collect::<Vec<_>>(), "bins": q.bins.len(), "size": [q.default_w, q.default_h], "rate": q.default_rate})),
                    Err(e) => v.push(json!({"name": file_stem(&f.to_string_lossy()), "problem": format!("{e:#}")})),
                }
            }
            v.sort_by_key(|x| x["name"].as_str().unwrap_or("").to_lowercase());
            json!({"templates": v})
        }
        "new" => {
            let t = a.need("template").or_else(|_| a.need("name"))?;
            let f = template_file(t);
            ensure!(f.is_file(), "there is no template '{t}'; project_template(op=list) shows them");
            let q = pn_model::serialize::load_project(&f)?;
            let n = a.str("name").filter(|n| *n != t).unwrap_or("Untitled").to_string();
            let mut q = from_template(q, &n);
            // (a template that an agent made: what the project is made of is that agent's, as if it had made it here)
            let agents = std::fs::read(&f).map(|b| crate::makers::library_agents("Templates", &b)).unwrap_or_default();
            if !agents.is_empty() {
                let bare = Project { sequences: Default::default(), media: Default::default(), ..q.clone() };
                let bare = Project { by_ai: Default::default(), groups: vec![], queue: vec![], ..bare };
                pn_model::by_ai::behind(&agents, || pn_model::by_ai::note(&bare, &mut q));
            }
            // like every other new project: what was open is kept, players stop
            let mut args = json!({"op": "new", "name": n, "discard": a.bool("discard").unwrap_or(false)});
            if let Some(p) = a.str("path") {
                args["path"] = json!(p);
                args["overwrite"] = json!(a.bool("overwrite") == Some(true));
            }
            let o = app.call(c, "project", args)?;
            // it is the project that was just made, with what the template holds
            let made = app.engine.doc.snapshot();
            let (path, mut q) = (made.path.clone(), q);
            (q.path, q.uuid) = (path.clone(), made.uuid.clone());
            app.engine.doc.reset(q);
            crate::bound::moved_on(&app.engine.doc);
            if !path.is_empty() {
                app.engine.doc.save(Some(std::path::Path::new(&path)))?;
            }
            let p = app.project();
            let mut v = json!({"name": p.name, "path": p.path, "timelines": p.sequences.len(), "rev": app.engine.doc.revision()});
            crate::unsaved::passed_on(&o.json, &mut v);
            v
        }
        "remove" => {
            let t = a.need("template").or_else(|_| a.need("name"))?;
            let f = template_file(t);
            ensure!(f.is_file(), "there is no template '{t}'");
            let kept = folder().join(".Removed");
            std::fs::create_dir_all(&kept)?;
            let to = kept.join(format!("{}-{}", crate::versions::unix_now(), f.file_name().unwrap_or_default().to_string_lossy()));
            let to = pn_engine::job::free_path(&to);
            sys::rename_new(&f, &to)?;
            json!({"removed": t, "kept": to})
        }
        "export" => {
            let t = a.need("template")?;
            let f = template_file(t);
            ensure!(f.is_file(), "there is no template '{t}'");
            let to = crate::files::target(a, crate::files::PROJECT)?;
            let mut q = pn_model::serialize::load_project(&f)?;
            // (the home folder has no name in a file for others)
            rename(&mut q, |_, s| Some(with_tilde(s)));
            let text = pn_model::serialize::project_bytes(&q, None)?;
            crate::files::put(app, a, &to, text.as_bytes())?;
            pn_model::older::note_written(&to, text.as_bytes(), q.next_id);
            super::ograf::not_along(&q);
            json!({"exported": to})
        }
        "import" => {
            let from = abs_path(a.need("path")?);
            let mut q = pn_model::serialize::load_project(&from)?;
            // "~" was taken for a folder beside the file
            let beside = from.parent().map(|d| d.join("~").to_string_lossy().into_owned()).unwrap_or_default();
            rename(&mut q, |_, s| s.strip_prefix(&beside).map(|r| abs_path(&format!("~{r}")).to_string_lossy().into_owned()));
            let n = a.str("name").map(str::to_string).unwrap_or_else(|| q.name.clone());
            let f = template_file(&n);
            ensure!(!f.exists(), "there is a template '{n}' already; give another name");
            // any project may become one; media do not come along
            let q = template_of(&q, &n, a.bool("clips").unwrap_or(true));
            std::fs::create_dir_all(folder())?;
            let text = pn_model::serialize::project_bytes(&q, None)?;
            write_own(&f, text.as_bytes(), Taken::Fail)?;
            pn_model::older::note_written(&f, text.as_bytes(), q.next_id);
            crate::makers::library_kept("Templates", text.as_bytes(), &[]);
            json!({"imported": n})
        }
        "preset_save" => {
            let n = name()?;
            let x = preset_of(&app.project());
            let over = a.bool("overwrite") == Some(true);
            change(|s| {
                ensure!(over || !s.presets.contains_key(&n), "there is a preset '{n}' already; overwrite=true replaces it, or give another name");
                s.presets.insert(n.clone(), x);
                Ok(())
            })?;
            json!({"saved": n})
        }
        "preset_list" => {
            let s = shelf()?;
            json!({"presets": s.presets.iter().map(|(n, x)| json!({"name": n, "default": *n == s.default, "settings": x})).collect::<Vec<_>>()})
        }
        "preset_apply" => {
            let x = known(&shelf()?, a.need("name")?)?.clone();
            // (what is made of a preset of the library is also of the agents who made it)
            pn_model::by_ai::made_with(&makers_of(&x, None));
            let (_, info) = app.mutate(a, &format!("Preset {}", a.need("name")?), |p| {
                apply(p, &x);
                Ok(())
            })?;
            info
        }
        "preset_default" => {
            let n = a.need("name")?.to_string();
            change(|s| {
                if !n.is_empty() {
                    known(s, &n)?;
                }
                s.default = n.clone();
                Ok(())
            })?;
            json!({"default": n})
        }
        "preset_remove" => {
            let n = name()?;
            change(|s| {
                known(s, &n)?;
                s.presets.remove(&n);
                if s.default == n {
                    s.default.clear();
                }
                Ok(())
            })?;
            json!({"removed": n})
        }
        "preset_export" => {
            let n = name()?;
            let x = known(&shelf()?, &n)?.clone();
            let to = crate::files::target(a, crate::files::JSON)?;
            crate::files::put(app, a, &to, serde_json::to_string_pretty(&json!({"format": "pounce-project-preset", "version": 1, "name": n, "settings": in_preset(x, &with_tilde)}))?.as_bytes())?;
            json!({"exported": to})
        }
        _ => {
            let from = abs_path(a.need("path")?);
            let v: Value = serde_json::from_slice(&pn_base::bounded::read(&from, pn_base::bounded::DOCUMENT).with_context(|| format!("cannot read {}", from.display()))?).with_context(|| format!("{} is no preset", from.display()))?;
            ensure!(v["format"] == "pounce-project-preset", "{} is no preset of project settings", from.display());
            let x: Preset = serde_json::from_value(v["settings"].clone()).with_context(|| format!("{} is damaged", from.display()))?;
            checked(&x)?;
            let x = in_preset(x, &|s| if s.starts_with('~') { abs_path(s).to_string_lossy().into_owned() } else { s.to_string() });
            let n = a.str("name").or(v["name"].as_str()).unwrap_or("Preset").to_string();
            change(|s| {
                ensure!(!s.presets.contains_key(&n), "there is a preset '{n}' already; give another name");
                s.presets.insert(n.clone(), x);
                Ok(())
            })?;
            json!({"imported": n})
        }
    }
    .into())
}
