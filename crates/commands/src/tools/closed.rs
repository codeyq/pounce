//! Footage whose curve has no published formula (`pn_color::UNPUBLISHED`): it is read as that curve, goes through the maker's own LUT in the codes of the
//! camera where that LUT is installed, and the answer says so.
use super::*;
use pn_color as pc;
use pn_engine::looks;
use pn_model::edit as ed;
use std::path::Path;

/// What is said of one recording as it is read (`read`), None where its curve has a formula. `pl`: what it goes through.
pub(super) fn said(read: &MediaItem, pl: &ColorPipeline) -> Option<Value> {
    let u = pc::closed(read.color_space())?;
    let through = pl.mode == PipelineMode::Lut && !pl.lut.is_empty();
    let native = matches!(pl.lut_input.as_str(), "native" | "");
    let lut = through.then(|| file_name(&pl.lut).to_string());
    let text = match (&lut, native) {
        (Some(l), false) => format!("{} has no published formula: {l} is fed with {}, which it was said to expect", u.name, pl.lut_input),
        (l, _) => u.told(l.as_deref()),
    };
    Some(json!({"curve": u.id, "name": u.name, "formula": "not published", "why": u.why, "lut": through.then_some(&pl.lut), "codes": if through && native { "native" } else { "" }, "text": text}))
}
fn of_media(p: &Project, id: Id) -> Option<Value> {
    let m = p.media.get(&id)?;
    let mut o = said(m, &p.resolve_pipeline(None, Some(m)))?;
    o["media"] = json!(mid(id));
    Some(o)
}
/// Recordings that are read in another way now; `was`: as what each was read before. What was chosen because of the curve before goes with it.
pub(super) fn settle(p: &mut Project, was: &[(Id, String)], lut: Option<&str>) -> Vec<Value> {
    let mut lib = None;
    for (id, was) in was {
        let Some(m) = p.media.get(id).cloned() else { continue };
        let now = m.color_space().to_string();
        let mut pl = m.pipeline.clone();
        let chosen = pl.mode == PipelineMode::Lut && pl.lut_input == "native" && pc::closed(was).is_some_and(|u| looks::LutFile::read(Path::new(&pl.lut)).input == u.id);
        if *was != now && chosen {
            pl = ColorPipeline { look: pl.look, look_mix: pl.look_mix, ..Default::default() }
        }
        if pc::closed(&now).is_some() {
            if let Some(l) = lut {
                pl = ColorPipeline { mode: PipelineMode::Lut, lut: l.into(), lut_input: "native".into(), look: pl.look, look_mix: pl.look_mix, ..Default::default() }
            } else if pl.mode == PipelineMode::Inherit && p.rule_of(&m).is_none_or(|r| r.pipeline.mode == PipelineMode::Inherit) {
                let lib = lib.get_or_insert_with(|| looks::scan(&looks::roots(p)));
                pl = looks::closed_pipeline(lib, &m).unwrap_or(pl)
            }
        }
        if pl != m.pipeline {
            if let Ok(m) = p.media_mut(*id) {
                m.pipeline = pl
            }
        }
    }
    tell(was.iter().filter_map(|x| of_media(p, x.0)).collect())
}
/// Clips that are read so by themselves: the LUT is theirs, too.
pub(super) fn settle_clips(p: &mut Project, seq: Id, clips: &[Id], lut: Option<&str>) -> Result<Vec<Value>> {
    let mut lib = None;
    let mut out = vec![];
    for id in clips {
        let Some(c) = p.seq(seq).and_then(|s| s.clip(*id)).cloned() else { continue };
        let Some(read) = p.read_by(&c) else { continue };
        if c.input.space.is_empty() || pc::closed(&c.input.space).is_none() {
            continue;
        }
        let now = p.resolve_pipeline(c.grade.as_deref(), Some(&read));
        let pl = match lut {
            Some(l) => Some(ColorPipeline { mode: PipelineMode::Lut, lut: l.into(), lut_input: "native".into(), ..Default::default() }),
            None if now.mode == PipelineMode::Lut => None,
            None => looks::closed_pipeline(lib.get_or_insert_with(|| looks::scan(&looks::roots(p))), &read),
        };
        if let Some(pl) = pl {
            ed::mutate_grade(p, seq, *id, |g| {
                g.pipeline = ColorPipeline { look: g.pipeline.look.clone(), look_mix: g.pipeline.look_mix, hdr: g.pipeline.hdr, ..pl.clone() };
                Ok(())
            })?
        }
        let g = p.seq(seq).and_then(|s| s.clip(*id)).and_then(|c| c.grade.clone());
        if let Some(mut o) = said(&read, &p.resolve_pipeline(g.as_deref(), Some(&read))) {
            o["clip"] = json!(cid(*id));
            out.push(o)
        }
    }
    Ok(tell(out))
}
/// What goes through no LUT says what to do.
fn tell(v: Vec<Value>) -> Vec<Value> {
    if pn_model::actor() != "person" {
        for o in v.iter().filter(|o| o["lut"].is_null()) {
            crate::value::warn(format!("{}. Put the maker's LUT into the library (lut(op=import, paths)) and say the space again, or name it: color_manage(op=input, ids, space={}, lut=<file>)", o["text"].as_str().unwrap_or(""), o["curve"].as_str().unwrap_or("")))
        }
    }
    v
}
