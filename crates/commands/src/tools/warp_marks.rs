//! Warp markers of clips of sound: `keyframe` with param=warp.
use super::params::Target;
use super::*;
use pn_model::edit::warp;

pub(crate) const PARAM: &str = "warp";
pub(super) fn run(app: &App, a: &Args, seq: &SequenceRef, t: &Target) -> Result<Out> {
    let &Target::Clip(id) = t else { bail!("warp markers are of clips of sound: target=clip:<id>") };
    let sid = seq.id;
    if a.op() == "list" {
        let c = seq.clip(id).context("clip")?;
        let m: Vec<Value> = warp::markers(c).iter().map(|(t, src)| json!({"at": time_json(seq, *t), "at_s": t.secs(), "holds_s": src.secs()})).collect();
        return Ok(json!({"param": PARAM, "markers": m, "stretch": schemas::STRETCH[(c.audio.i(schemas::clip_audio(), schemas::ca::STRETCH, Time::ZERO) as usize).min(2)]}).into());
    }
    let need = |k: &str| a.time(k, app, seq)?.with_context(|| format!("{k} is required: a time of the timeline inside of the clip"));
    let (label, at, to) = match a.op() {
        "add" => ("Add warp marker", need("at")?, None),
        "move" => ("Move warp marker", need("at")?, Some(need("to")?)),
        "remove" => ("Remove warp marker", need("at")?, None),
        "clear" => ("Clear warp markers", Time::ZERO, None),
        op => bail!("op={op} is not for warp markers: add(at), move(at, to), remove(at), clear, list"),
    };
    let (n, info) = app.mutate(a, label, |p| {
        Ok(match a.op() {
            "add" => {
                ensure!(["value", "v", "vec", "interp", "ease", "handles", "preset"].iter().all(|k| a.get(k).is_none()), "a warp marker holds what is heard at that moment: op=move puts it somewhere else");
                warp::add(p, sid, id, at)?;
                None
            }
            "move" => {
                warp::shift(p, sid, id, at, to.unwrap_or(at))?;
                None
            }
            "remove" => {
                warp::remove(p, sid, id, at)?;
                None
            }
            _ => Some(warp::clear(p, sid, id)?),
        })
    })?;
    let mut o = info;
    if let Some(n) = n {
        o["removed"] = json!(n)
    }
    Ok(o.into())
}
