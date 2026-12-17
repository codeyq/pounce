//! `grade op=before_after`: shots begin as they were recorded, and a line goes over the picture behind which they are graded.
use super::*;
use pn_model::edit as ed;

/// Nothing shorter is divided, seconds; and how long the line takes at the most.
const SHORTEST: f64 = 1.2;
const LONGEST: f64 = 1.6;

/// The picture of a camera, before anything makes it one for a display.
fn log(p: &Project, c: &Clip) -> bool {
    p.read_by(c).is_some_and(|m| pn_color::find_space(&m.info.color_space).is_some_and(|d| d.cat == pn_color::Category::Camera))
}
/// Why a shot cannot show it; else how it looked before: as it was recorded (true), or without its grade.
fn before(p: &Project, c: &Clip, said: Option<&str>) -> Result<bool, &'static str> {
    if !matches!(c.kind, ClipKind::Media | ClipKind::Compound) {
        return Err("no recording");
    }
    if c.dur.secs() < SHORTEST {
        return Err("too short");
    }
    let graded = c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| n.enabled && *n != Node { id: n.id, inputs: n.inputs.clone(), ..Default::default() }) || g.pipeline != ColorPipeline::default()) || c.group != 0;
    let flat = c.kind == ClipKind::Media && match said { Some("ungraded") => false, Some(_) => true, None => log(p, c) };
    if !graded && !flat {
        return Err("has no grade");
    }
    Ok(flat)
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let chosen = match a.get("clips") {
        Some(_) => a.need_clips("clips", app, &seq)?,
        None => seq.video.iter().find(|t| !t.muted && t.clips.iter().any(|x| x.kind == ClipKind::Media)).map(|t| t.clips.iter().map(|x| x.id).collect()).unwrap_or_default(),
    };
    let said = a.str("before");
    let (mut shots, mut left): (Vec<(ClipRef, bool)>, Vec<Value>) = (vec![], vec![]);
    for id in chosen {
        let Some((t, _, x)) = seq.find(id).filter(|f| f.0.kind == TrackKind::Video) else { continue };
        match before(&p, x, said) {
            Ok(_) if t.locked => left.push(json!({"clip": cid(id), "why": "is on a locked track"})),
            Ok(flat) => shots.push((x.clone(), flat)),
            Err(why) => left.push(json!({"clip": cid(id), "why": why})),
        }
    }
    ensure!(!shots.is_empty(), "no shot of these can show a before and an after{}", left.first().map_or(String::new(), |x| format!(": {} {}", x["clip"].as_str().unwrap_or(""), x["why"].as_str().unwrap_or(""))));
    let words = a.strings("words");
    ensure!(matches!(words.len(), 0 | 2), "words are two: what stands at the picture before, and at the one after");
    let (made, info) = app.batch(a, "Before and after", || {
        let none = Args::new(json!({}))?;
        let mut made = vec![];
        for (x, flat) in &shots {
            ensure!(!(c.cancelled)(), "cancelled");
            let mid = seq.rate.snap(x.start + x.dur / 2);
            let (new, _) = app.mutate(&none, "Split", |p| {
                let new = ed::split_clip(p, seq.id, x.id, mid, false)?;
                let k = p.clip_mut(seq.id, x.id)?;
                // what is before has nothing of its grade, but for what covers somebody
                (k.group, k.versions, k.shared) = (0, vec![], String::new());
                ed::reset_grade(p, seq.id, x.id)?;
                if *flat {
                    ed::mutate_grade(p, seq.id, x.id, |g| {
                        g.pipeline.mode = PipelineMode::Bypass;
                        Ok(())
                    })?
                }
                Ok(new)
            })?;
            let secs = (x.dur.secs() * 0.5).min(LONGEST);
            let tl = format!("timeline:{}", seq.id);
            app.call(c, "transition", json!({"op": "set", "edits": [format!("clip:{new}.head")], "type": "wipe", "dur": secs, "align": "center", "values": {"border": 5, "border_color": "#ffffff", "ease": "smooth"}, "timeline": tl}))?;
            let mut titles = vec![];
            // (the line comes from the left: what is before goes to the right)
            let until = seq.rate.snap(mid + Time::from_secs(secs * 0.25));
            for (i, (w, from, to)) in words.iter().zip([(x.start, until), (mid, x.end())]).map(|(w, t)| (w, t.0, t.1)).enumerate() {
                if w.trim().is_empty() {
                    continue;
                }
                let (side, at) = [("right", 0.95), ("left", 0.05)][i];
                let v = json!({"size": 40, "weight": 600, "align": side, "valign": "bottom", "position": [at, 0.93], "shadow": true, "anim_in": "fade", "anim_in_dur": 0.3, "anim_out": "fade", "anim_out_dur": 0.3});
                let o = app.call(c, "title", json!({"op": "add", "text": w, "at": format!("{}f", seq.rate.to_frame(from)), "dur": format!("{}f", seq.rate.to_frame(to - from)), "values": v, "timeline": tl}))?.json;
                titles.push(o["clip"].clone())
            }
            made.push(json!({"before": cid(x.id), "after": cid(new), "as": if *flat { "recorded" } else { "ungraded" }, "titles": titles}))
        }
        Ok(made)
    })?;
    let mut o = json!({"shots": made});
    if !left.is_empty() {
        o["left"] = json!(left)
    }
    Ok(with(info, o).into())
}
