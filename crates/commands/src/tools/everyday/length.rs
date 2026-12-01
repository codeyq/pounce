use super::*;
use pn_model::edit as ed;

pub(super) fn tool() -> D {
    D { name: "duration", title: "Change duration", zh: "修改时长", core: false, ro: false, destr: false, idem: true, ops: &["set", "get"],
        desc: "The length of clips on the timeline, one or many in one undo step. op=set(clips, length | by, keep=speed|source, ripple=true, at_most?) length: \"48f\", \"2s\", \"00:00:02:00\"; by: longer or shorter by this (\"-12f\"). keep=speed (default): the tail is trimmed or extended; keep=source: the same source range at another speed, pictures and linked sound together. ripple=true moves what follows (ripple_tracks), false needs free room. A clip that cannot get there makes the whole edit fail and is named with what it can have; at_most=true takes as much as it can have and says so. Stills, titles and generated pictures have any length. get(clips): lengths, and the longest they can have at their speed.",
        schema: || req(obj(json!({"clips": clips_s(), "length": dur_s("New length."), "by": dur_s("Longer or shorter by this."), "keep": en(&["speed", "source"], "What stays (default speed)."), "ripple": boolean("What follows moves (default true)."), "at_most": boolean("As far as media and room reach."), "linked": boolean("Linked clips too (default true)."), "ripple_tracks": crate::ripple::arg(), "timeline": tl_s()})), &["clips"]), run }
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    let f = |t: Time| seq.rate.to_frame_round(t);
    if a.op() == "get" {
        let p = app.project();
        let rows: Vec<Value> = clips
            .iter()
            .filter_map(|i| seq.clip(*i))
            .map(|c| {
                let room = ed::handle_tail(&p, c);
                let most = if room.0 > i64::MAX / 4 { json!("any") } else { json!(f(c.dur + seq.rate.snap_down(room))) };
                json!({"clip": cid(c.id), "name": c.name, "length": {"f": f(c.dur), "s": c.dur.secs(), "tc": seq.rate.timecode(f(c.dur), seq.drop_frame)}, "longest_f": most, "speed": if c.reverse { -c.speed } else { c.speed }})
            })
            .collect();
        return Ok(json!({"clips": rows}).into());
    }
    let len = match (a.dur("length", seq.rate)?, a.dur("by", seq.rate)?) {
        (Some(t), None) => {
            ensure!(t.0 > 0, "length must be longer than 0");
            ed::Length::To(t)
        }
        (None, Some(d)) => ed::Length::By(d),
        (Some(_), Some(_)) => bail!("give length or by, not both"),
        _ => bail!("set needs length (\"48f\") or by (\"+12f\")"),
    };
    let how = if a.str("keep") == Some("source") { ed::LengthBy::Speed } else { ed::LengthBy::Trim };
    let (ripple, linked, most) = (a.bool("ripple").unwrap_or(true), a.bool("linked").unwrap_or(true), a.bool("at_most") == Some(true));
    let (r, info) = edited(app, a, &seq, "Duration", "", |p| ed::set_lengths(p, seq.id, &clips, len, how, ripple, linked, most))?;
    let rows: Vec<Value> = r
        .iter()
        .map(|x| {
            let mut o = json!({"clip": cid(x.clip), "was_f": f(x.was), "now_f": f(x.now)});
            if x.now != x.want {
                o["requested_f"] = json!(f(x.want));
                o["clamped"] = json!(true)
            }
            o
        })
        .collect();
    let clamped = r.iter().any(|x| x.now != x.want);
    let mut o = with(info, json!({"clips": rows}));
    if clamped {
        o["clamped"] = json!(true)
    }
    Ok(o.into())
}
