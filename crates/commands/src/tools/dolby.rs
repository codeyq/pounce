//! color_manage op=dolby (cm-dv-master): metadata of Dolby Vision that other tools made are kept with a timeline and handed on byte for byte. Nothing of them is
//! made, changed or trimmed here: that is in Dolby's own module, which Pounce does not have.
use super::*;
use pn_model::came::{Carried, MOST};
use std::sync::Arc;

const NOT_MADE: &str = "metadata of Dolby Vision are made from pictures and trimmed by Dolby's own module, which Pounce does not have: a document of them is kept with the timeline and handed on as it is";

/// What it says, and what of it does not fit the timeline.
fn told(s: &Sequence, c: &Carried) -> Value {
    let m = c.metadata();
    let mut o = json!({"name": c.name, "bytes": c.text.len(), "version": m.version, "shots": m.shots, "frames": m.frames, "rate": m.rate.map(|r| FrameRate::new(r.0 as i32, r.1 as i32).to_string())});
    let mut odd = vec![];
    if let Some(r) = m.rate.filter(|r| (r.0 as f64 / r.1 as f64 - s.rate.fps()).abs() > 0.005) {
        odd.push(format!("the metadata count {:.3} frames a second, the timeline {}", r.0 as f64 / r.1 as f64, s.rate))
    }
    if m.frames > 0 && m.frames != s.frame_count().max(0) as u64 {
        odd.push(format!("the metadata are of {} frames, the timeline has {}", m.frames, s.frame_count()))
    }
    o["differs"] = json!(odd);
    odd.into_iter().for_each(crate::value::warn);
    o
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    ensure!(a.bool("analyze") != Some(true), "{NOT_MADE}");
    let seq = app.seq(a)?;
    let mut held = seq.dolby.clone();
    let mut info = json!({});
    ensure!(a.get("path").is_none() || a.bool("remove") != Some(true), "path brings metadata, remove takes them away: one of them");
    if let Some(f) = a.str("path").map(abs_path) {
        ensure!(f.is_file(), "{} is not there", f.display());
        let name = file_name(&f.to_string_lossy()).to_string();
        let size = std::fs::metadata(&f).map_or(0, |m| m.len());
        ensure!(size <= MOST as u64, "{name} has {size} bytes: a project carries up to {MOST}");
        let bytes = pn_base::bounded::read(&f, MOST as u64).with_context(|| format!("cannot read {}", f.display()))?;
        let c = Arc::new(Carried::new(&name, &bytes)?);
        held = Some(c.clone());
        info = app.mutate(a, "Import Dolby Vision metadata", |p| Ok(p.seq_mut(seq.id)?.dolby = Some(c)))?.1;
    } else if a.bool("remove") == Some(true) {
        ensure!(held.take().is_some(), "'{}' has no metadata of Dolby Vision", seq.name);
        info = app.mutate(a, "Remove Dolby Vision metadata", |p| Ok(p.seq_mut(seq.id)?.dolby = None))?.1;
    }
    let mut o = with(info, json!({"timeline": format!("timeline:{}", seq.id), "metadata": held.as_ref().map(|c| told(&seq, c)), "making": NOT_MADE}));
    if let Some(to) = a.str("to") {
        let c = held.with_context(|| format!("'{}' has no metadata of Dolby Vision: path brings a document of them", seq.name))?;
        let f = crate::files::ended(abs_path(to), &["xml"]);
        ensure!(file_ext(&f.to_string_lossy()) == "xml", "metadata of Dolby Vision are written as an .xml file");
        crate::files::put(app, a, &f, c.text.as_bytes())?;
        o["to"] = json!(f);
    }
    Ok(o.into())
}
