//! color_manage op=hdr10plus and op=hdrvivid (cm-hdr10plus, cm-hdrvivid): the dynamic HDR metadata of a movie, a medium or a file of it, read and shown
//! scene by scene, and written as the file in which it is exchanged. A render carries it with its settings dynamic_hdr (source | file) and
//! dynamic_hdr_file. Making it from pictures is not there (`pn_model::dynamic_hdr::making`), and says why.
use super::*;
use pn_model::dynamic_hdr::{self as dh, Kind};

/// Runs of frames that are alike, at most so many in an answer.
const MOST: usize = 200;

pub(super) fn run(app: &App, c: &Ctx, a: &Args, k: Kind) -> Result<Out> {
    if a.bool("analyze") == Some(true) {
        ensure!(dh::making(k).is_some(), "{}", dh::not_made(k));
    }
    let p = app.project();
    let from: std::path::PathBuf = match (a.str("media"), a.str("path")) {
        (Some(_), Some(_)) => bail!("reads a medium or a file: media or path, not both"),
        (Some(m), None) => {
            let id = crate::args::parse_id(m).with_context(|| format!("media is media:<id>, not '{m}'"))?;
            let m = p.media.get(&id).with_context(|| format!("there is no media:{id}; media_get lists them"))?;
            abs_path(&m.path)
        }
        (None, Some(f)) => abs_path(f),
        (None, None) => bail!("which metadata: path (a movie, or a .{} file of it) or media", k.extension()),
    };
    ensure!(from.is_file(), "{} is not there", from.display());
    let ext = file_ext(&from.to_string_lossy());
    let (frames, times, without) = if ext == k.extension() {
        let (kind, f) = pn_engine::dynamic_hdr::load(&from)?;
        ensure!(kind == k, "{} is a file of {}, not of {}", from.display(), kind.name(), k.name());
        (f, None, 0)
    } else {
        let found = pn_engine::dynamic_hdr::read(&from, &|| (c.cancelled)())?;
        let without = found.without.iter().find(|w| w.0 == k).map_or(if found.kinds().contains(&k) { 0 } else { found.frames.len() }, |w| w.1);
        (found.of(k), Some((found.times.clone(), found.rate)), without)
    };
    let carried = frames.iter().filter(|f| !f.is_empty()).count();
    let runs = dh::runs(frames.iter().map(|f| if f.is_empty() { vec![] } else { vec![f.clone()] }));
    let shown: Vec<Value> = runs
        .iter()
        .take(MOST)
        .map(|r| {
            let mut o = dh::describe(&r.payloads[0]);
            o["from"] = json!(r.from);
            o["frames"] = json!(r.count);
            if let Some((t, _)) = &times {
                o["at"] = json!(t.get(r.from as usize).map(|x| x.secs()));
            }
            o
        })
        .collect();
    let mut out = json!({"format": k.name(), "frames": frames.len(), "with_metadata": carried, "without": without, "scenes": runs.len(), "runs": shown, "making": dh::making(k).map_or_else(|| json!(dh::not_made(k)), |w| json!(w))});
    if runs.len() > MOST {
        out["more"] = json!(format!("{} more runs: write them to a file (to)", runs.len() - MOST));
    }
    if carried == 0 {
        out["note"] = json!(format!("{} carries no metadata of {}", from.display(), k.name()));
    }
    if let Some(to) = a.str("to") {
        ensure!(carried == frames.len() || k == Kind::Vivid, "the JSON file has every frame: {} of {} frames have metadata of {}", carried, frames.len(), k.name());
        let f = crate::files::ended(abs_path(to), &[k.extension()]);
        ensure!(file_ext(&f.to_string_lossy()) == k.extension(), "metadata of {} is written as a .{} file", k.name(), k.extension());
        let bytes = pn_engine::dynamic_hdr::save(k, &frames)?;
        crate::files::put(app, a, &f, &bytes)?;
        out["to"] = json!(f);
    }
    Ok(out.into())
}
