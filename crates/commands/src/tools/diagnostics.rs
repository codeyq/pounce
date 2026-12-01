//! Reports of faults and the diagnostics bundle (`crate::diagnostics`).
use super::*;
use crate::diagnostics::{self, Bundle, SECTIONS};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "diagnostics", title: "Diagnostics", zh: "诊断", core: false, ro: false, destr: false, idem: true, ops: &["list", "get", "save"],
            desc: "Why Pounce failed, without anything of the person: no names, words, media or paths. Nothing is sent anywhere. op=list: reports (faults of Pounce, crashes that the system wrote down) and the sections of the bundle; get(report | section) reads one; save(path .json, sections?, bundle?) writes the bundle that was listed (bundle: its id) to a file.",
            schema: || obj(json!({"report": st("Id of a report."), "section": en(&SECTIONS, "Section of the bundle."), "sections": strs("Only these sections."), "bundle": st("Id of the bundle that was read."), "path": st("File to write (.json)."), "overwrite": boolean("Replace an existing file.")})), run }.into(),
    ]
}
pub(super) fn list(app: &App) -> Value {
    let b = diagnostics::bundle(app);
    let r: Vec<Value> = diagnostics::reports()
        .iter()
        .map(|r| json!({"id": r.id, "kind": if r.crash { "crash" } else { "fault" }, "when": r.when, "what": r.what}))
        .collect();
    json!({"reports": r, "bundle": b.id, "made": b.made, "sections": b.sections.iter().map(|s| json!({"id": s.id, "items": s.items, "bytes": s.text().len()})).collect::<Vec<_>>(),
        "note": "Nothing is sent anywhere. The bundle holds what is listed here and nothing else; diagnostics(op=get) reads it, diagnostics(op=save, path) writes it to a file."})
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let of = |id: Option<&str>| -> Result<std::sync::Arc<Bundle>> {
        match id {
            Some(i) => diagnostics::made(i).with_context(|| format!("no bundle '{i}': diagnostics(op=list) makes one")),
            None => Ok(diagnostics::bundle(app)),
        }
    };
    Ok(match a.op() {
        "list" => list(app),
        "get" => match (a.str("report"), a.str("section")) {
            (Some(r), _) => {
                let all = diagnostics::reports();
                let r = all.iter().find(|x| x.id == r).with_context(|| {
                    format!("no report '{r}'. Reports: {}", all.iter().map(|x| x.id.as_str()).collect::<Vec<_>>().join(", "))
                })?;
                json!({"report": r.id, "content": r.value})
            }
            (None, Some(s)) => {
                let b = of(a.str("bundle"))?;
                let x = b.sections.iter().find(|x| x.id == s).context("section")?;
                json!({"bundle": b.id, "section": s, "content": x.value})
            }
            _ => bail!("give a report or a section"),
        },
        _ => {
            let path = abs_path(a.need("path")?);
            let b = of(a.str("bundle"))?;
            let text = b.file(&a.strings("sections"))?;
            crate::files::put(app, a, &path, text.as_bytes())?;
            json!({"saved": path, "bundle": b.id, "bytes": text.len()})
        }
    }
    .into())
}
