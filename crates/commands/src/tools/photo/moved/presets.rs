//! Presets of Adobe's programs (.xmp): each becomes a saved look, in an album with the name of its group. What a preset says nothing of is as the photo has it when it
//! begins: a saved look is all of what is done to a photo.
use super::*;

/// The presets that a file or a folder has, in order.
fn files(f: &Path) -> Result<Vec<PathBuf>> {
    if f.is_file() {
        return Ok(vec![f.into()]);
    }
    let (mut out, mut dirs) = (vec![], vec![(f.to_path_buf(), 0)]);
    while let Some((d, deep)) = dirs.pop() {
        for e in std::fs::read_dir(&d).with_context(|| format!("cannot read {}", d.display()))?.flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) && deep < 8 {
                dirs.push((p, deep + 1))
            } else if pn_base::file_ext(&p.to_string_lossy()) == "xmp" {
                out.push(p)
            }
        }
        ensure!(out.len() <= 20_000, "{} has more than 20,000 presets", f.display())
    }
    out.sort();
    Ok(out)
}
/// How curves are seen: by a photo of this project, camera RAW if there is one.
fn by_a_photo(p: &ProjectRef) -> Option<like::Display> {
    let mut v: Vec<Photo> = albums(p).flat_map(|s| of_album(p, s).into_iter().take(200).map(move |c| (s.clone(), c))).take(1000).collect();
    v.sort_by_key(|x| !p.media.get(&x.1.media).is_some_and(|m| m.is_raw_photo()));
    v.first().and_then(|x| shown(p, &x.0, &x.1))
}
pub(super) fn take(app: &App, c: &Ctx, a: &Args, f: &Path) -> Result<Out> {
    let all = files(f)?;
    ensure!(!all.is_empty(), "there are no presets (.xmp) in {}", f.display());
    let p = app.project();
    let mut seen: Option<Option<like::Display>> = None;
    let (mut rows, mut nots, mut failed) = (vec![], vec![], vec![]);
    for (i, f) in all.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled after {} of {} presets; those are kept", rows.len(), all.len());
        (c.progress)(i as f64 / all.len() as f64, "reading presets");
        let mut one = || -> Result<Value> {
            let s = crs::read(&pn_base::bounded::read(f, 64 << 20)?)?.context("it has no settings of photos")?.settings;
            // (of camera RAW: only what the preset says is more than the usual)
            let mut said = said::read(&s, true);
            if said.white.take().is_some() || said.crop.take().is_some() {
                said.not.insert("of_one");
            }
            let name = s.get("Name").and_then(Value::as_str).filter(|n| !n.trim().is_empty()).map_or_else(|| f.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), str::to_string);
            let group = s.get("Group").and_then(Value::as_str).filter(|n| !n.trim().is_empty()).unwrap_or("Lightroom").to_string();
            let mut q = Project::clone(&p);
            let mut g = ed::default_grade(&mut q);
            let (n, fx) = built(&said)?;
            let first = g.nodes.first_mut().context("node")?;
            first.params = n.params;
            if said.curves.iter().any(|c| !c.is_empty()) {
                let d = seen.get_or_insert_with(|| by_a_photo(&p)).as_ref().context("its curve goes by how photos are seen: make an album with a photo first")?;
                first.curves = curves(d, &said.curves)
            }
            let photo = MediaItem { info: pn_model::MediaInfo { video: vec![pn_model::VideoStream { width: 3000, height: 2000, ..Default::default() }], ..Default::default() }, ..Default::default() };
            for mut m in masks::nodes(&said.masks, &photo, Lie(1))? {
                m.windows.iter_mut().for_each(|w| w.id = q.new_id());
                ed::as_photographs(&mut m)?;
                let last = g.output;
                let at = g.node(last).map_or([0.0; 2], |n| n.pos);
                (m.id, m.inputs, m.pos) = (q.new_id(), vec![last], [at[0] + 160.0, at[1]]);
                g.output = m.id;
                g.nodes.push(m)
            }
            ensure!(!said.is_nothing(), "nothing of what it changes is a setting here");
            let path = if app.rehearsing(a) { None } else { Some(super::super::super::color::keep_look(&group, &name, &g, &fx, &p.color.working)?) };
            let mut o = json!({"name": name, "album": group, "path": path, "from": f});
            if !said.not.is_empty() {
                o["not_taken_over"] = json!(said::NOT.iter().filter(|x| said.not.contains(x.0)).map(|x| x.1).collect::<Vec<_>>())
            }
            nots.push(said.not);
            Ok(o)
        };
        match one() {
            Ok(o) => rows.push(o),
            Err(e) => failed.push(json!({"path": f, "error": format!("{e:#}")})),
        }
    }
    ensure!(!rows.is_empty(), "{}", failed.first().map_or(String::new(), |f| format!("{}: {}", f["path"].as_str().unwrap_or(""), f["error"].as_str().unwrap_or(""))));
    let mut o = json!({"presets": rows.len(), "kept": rows.iter().take(200).collect::<Vec<_>>(), "not_taken_over": left(&nots)});
    if app.rehearsing(a) {
        (o["dry_run"], o["done"]) = (json!(true), json!(false))
    }
    if !failed.is_empty() {
        (o["failed_count"], o["failed"]) = (json!(failed.len()), json!(failed.iter().take(50).collect::<Vec<_>>()))
    }
    Ok(o.into())
}
