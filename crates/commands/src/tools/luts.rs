//! LUT files that a project names and that are not there: which, where they are used, and what they are called now (`lut op=missing, relink`);
//! what a clip looks like with a LUT, without changing anything (`lut op=preview`).
use super::view::pack;
use super::*;
use pn_color as pc;
use pn_model::places::{self, Place};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A LUT file with the number of places that name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub lut: String,
    pub uses: usize,
}
/// Every LUT file that a project names, in the order of their paths.
pub fn named(p: &Project) -> Vec<Named> {
    let mut m: BTreeMap<String, usize> = BTreeMap::new();
    let mut q = p.clone();
    places::visit(&mut q, &mut |k, s| {
        if k == Place::Lut {
            *m.entry(s.to_string()).or_default() += 1
        }
        None
    });
    m.into_iter().map(|(lut, uses)| Named { lut, uses }).collect()
}
/// Those that are not there.
pub fn missing(p: &Project) -> Vec<Named> {
    named(p).into_iter().filter(|n| !Path::new(&n.lut).is_file()).collect()
}
/// Nodes of clips that use a LUT file, as addresses (at most `most`).
fn nodes(p: &Project, lut: &str, most: usize) -> Vec<String> {
    let clips = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips);
    clips.flat_map(|c| c.grade.iter().flat_map(|g| &g.nodes).filter(|n| n.lut == lut).map(|n| format!("node:{}/{}", c.id, n.id))).take(most).collect()
}
fn lut_file(p: &Path) -> bool {
    pc::lut_text::FILES.contains(&file_ext(&p.to_string_lossy()).as_str())
}
/// Files in a folder (and those in it) that carry a name, whatever its capitals; the one that lies least deep first.
fn called(dir: &Path, name: &str) -> Option<PathBuf> {
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..7 {
        let mut next = vec![];
        for d in &level {
            let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
            v.sort();
            for f in v {
                let n = file_name(&f.to_string_lossy()).to_string();
                if n.starts_with('.') {
                    continue;
                }
                if f.is_dir() {
                    next.push(f)
                } else if n.eq_ignore_ascii_case(name) && lut_file(&f) {
                    return Some(f);
                }
            }
        }
        level = next
    }
    None
}
pub(super) fn missing_list(app: &App) -> Result<Out> {
    let p = app.project();
    let dirs = color::library_dirs(&p.lut_dirs);
    let one = |n: &Named| {
        let found = dirs.iter().find_map(|d| called(d, file_name(&n.lut)));
        json!({"lut": n.lut, "name": file_name(&n.lut), "uses": n.uses, "nodes": nodes(&p, &n.lut, 20), "found": found})
    };
    Ok(json!({"missing": missing(&p).iter().map(one).collect::<Vec<_>>()}).into())
}
/// A LUT file becomes another one everywhere in the project, in one step. With a folder: those that are missing and lie in it by the same name.
pub(super) fn relink(app: &App, a: &Args) -> Result<Out> {
    let to = abs_path(a.need("path")?);
    let p = app.project();
    let all = named(&p);
    let gone = missing(&p);
    let names = |v: &[Named]| v.iter().map(|n| n.lut.clone()).collect::<Vec<_>>().join(", ");
    let wanted: Vec<Named> = match a.str("lut") {
        Some(l) => {
            let n = all.iter().find(|n| n.lut == l || Path::new(&n.lut) == abs_path(l)).with_context(|| format!("the project uses no LUT file '{l}'. It uses: {}", if all.is_empty() { "none".into() } else { names(&all) }))?;
            vec![n.clone()]
        }
        None => gone.clone(),
    };
    ensure!(!wanted.is_empty(), "no LUT file is missing; lut= names the one to point to another file");
    let map: BTreeMap<String, String> = if to.is_dir() {
        let m: BTreeMap<String, String> = wanted.iter().filter_map(|n| Some((n.lut.clone(), called(&to, file_name(&n.lut))?.to_string_lossy().into_owned()))).collect();
        ensure!(!m.is_empty(), "{} holds none of: {}", to.display(), wanted.iter().map(|n| file_name(&n.lut)).collect::<Vec<_>>().join(", "));
        m
    } else {
        ensure!(to.is_file(), "there is no file {}", to.display());
        ensure!(wanted.len() == 1, "{} LUT files are missing ({}): lut= names one, or path= is the folder that holds them", wanted.len(), names(&wanted));
        BTreeMap::from([(wanted[0].lut.clone(), to.to_string_lossy().into_owned())])
    };
    // a file that is no LUT is not put in the place of one
    for f in map.values() {
        pc::Lut::load(Path::new(f)).with_context(|| format!("{f} cannot be used as a LUT"))?;
    }
    let (_, info) = app.mutate(a, "Relink LUT", |p| {
        places::visit(p, &mut |k, s| if k == Place::Lut { map.get(s).cloned() } else { None });
        // what they hold there is what is meant
        pn_engine::luts::choose(p, &map.values().cloned().collect::<Vec<_>>());
        Ok(())
    })?;
    app.engine.looks.refresh(&app.project());
    let uses = |l: &str| all.iter().find(|n| n.lut == l).map_or(0, |n| n.uses);
    let done: Vec<Value> = map.iter().map(|(f, t)| json!({"from": f, "to": t, "uses": uses(f)})).collect();
    let left: Vec<&str> = gone.iter().filter(|n| !map.contains_key(&n.lut)).map(|n| n.lut.as_str()).collect();
    Ok(with(info, json!({"relinked": done, "still_missing": left})).into())
}
/// The picture that applying would give (`op=apply` with its stage or node, or `look=true`), made from a draft that is thrown away.
pub(super) fn preview(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let id = a.clip(if a.get("clip").is_some() { "clip" } else { "clips" }, app, &seq)?;
    let clip = seq.clip(id).context("no such clip")?.clone();
    let mut args = a.raw().clone();
    let op = if a.str("stage") == Some("look") { "look" } else { "apply" };
    let o = args.as_object_mut().context("arguments")?;
    o.retain(|k, _| matches!(k.as_str(), "lut" | "mix" | "node" | "stage" | "lut_input" | "timeline"));
    if op == "look" {
        o.remove("stage");
    }
    o.insert("op".into(), json!(op));
    o.insert("clips".into(), json!([cid(id)]));
    let base = app.engine.doc.snapshot();
    let inner = Args::new(args)?;
    let (_, p) = app.on_draft(&base, || color::lut(app, c, &inner))?;
    let p = std::sync::Arc::new(p);
    let q = p.seq(seq.id).cloned().context("no such timeline")?;
    let t = match a.time("at", app, &seq)? {
        Some(t) => {
            ensure!(clip.contains(t), "at {} is outside of clip:{id} ({} to {})", tc(&seq, t), tc(&seq, clip.start), tc(&seq, clip.end()));
            t
        }
        None => clip.start + clip.dur / 2,
    };
    let width = a.u32("width").unwrap_or(1280);
    let (w, h) = pn_engine::Engine::fit_size(&q, width, 4096);
    let plan = pn_render::Plan::build(&p, &q, seq.rate.snap_down(t), &pn_render::RenderOpts { quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(w, h) });
    let set = app.engine.frames.collect(&plan);
    let look = app.engine.frames.lookup(&set);
    let (img, info) = pn_render::render_image(&pn_gpu::gpu().background, &plan, &look)?;
    let mut o = json!({"clip": cid(id), "lut": a.str("lut"), "at": time_json(&seq, t), "size": [img.w, img.h]});
    if !info.warnings.is_empty() {
        o["warnings"] = json!(info.warnings)
    }
    Ok(Out { json: o, images: vec![pack(&img, a, "preview".into())?] })
}
/// A LUT of any kind that is read, as a file of a kind that is written.
pub(super) fn convert(app: &App, a: &Args) -> Result<Out> {
    let path = crate::files::target(a, &pc::lut_text::WRITTEN)?;
    let id = color::lut_at(a.need("lut")?)?;
    let l = pn_render::luts::LutStore::global().lut(&id)?;
    let note = if id.starts_with("builtin:") { None } else { pc::Lut::load_noted(Path::new(&id))?.1 };
    let text = l.write_as(&file_ext(&path.to_string_lossy()))?;
    crate::files::put(app, a, &path, text.as_bytes())?;
    let mut o = json!({"path": path, "from": id, "size_3d": l.n, "size_1d": l.shaper.len()});
    if let Some(n) = note {
        o["note"] = json!(n)
    }
    Ok(o.into())
}
