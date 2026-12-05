use super::*;
use pn_model::edit as ed;

pub(super) fn tool() -> D {
    D { name: "nudge", title: "Nudge", zh: "微移", core: false, ro: false, destr: false, idem: false, ops: &["clips", "cuts", "sound", "frames"],
        desc: "Small moves by steps. by: a signed amount, \"1f\", \"-5f\", \"0.5s\"; or steps (integer) times step (default 1f: any length). op=clips(clips, by) as edit(op=nudge): overwrites what lies there, linked clips follow ; cuts(cuts, by, how) edit points: cuts: [\"clip:12.head\", \"clip:12.tail\"]; how=roll (default, the cut moves and nothing else), ripple (the named edge, what follows moves), trim (the named edge alone, as far as there is room) ; sound(clips, by, how=move|slip|head|tail|roll) clips on audio tracks by less than a frame: \"0.1f\", \"3ms\", \"480smp\"; move takes the edges along, slip keeps them and moves what is heard between them, head and tail move one edge and leave what is heard where it is, roll the cut with the clip before; frames(clips) puts edges that lie between frames back onto them, what is heard stays (a clip between frames is listed as [25+657smp..75)); linked pictures stay, and sync_changed says by how much sound and picture now differ. Every result has what was applied; what stopped it when that is less.",
        schema: || obj(json!({"clips": clips_s(), "cuts": strs("\"clip:12.head\" or \"clip:12.tail\"."), "by": st("Signed amount, + = later: frames \"2f\" (sound also \"0.1f\"), \"3ms\", \"0.5s\", samples \"480smp\" (sound)."), "steps": int("Steps, may be negative."), "step": st("One step (default 1f)."), "how": en(&["roll", "ripple", "trim", "move", "slip", "head", "tail"], "cuts: roll | ripple | trim ; sound: move | slip | head | tail | roll."), "linked": boolean("Linked clips too (default true; sound never)."), "merge": boolean("Key repeats: joins the same edit of the last second in one undo step."), "ripple_tracks": crate::ripple::arg(), "timeline": tl_s()})), run }
}
fn by(a: &Args, seq: &Sequence, whole: bool) -> Result<Time> {
    let read = |k: &str| a.get(k).map(|v| fine(v, seq).with_context(|| format!("'{k}': cannot read {v} as an amount; use \"2f\", \"0.1f\", \"3ms\", \"480smp\" or seconds"))).transpose();
    let t = match (read("by")?, a.i64("steps")) {
        (Some(_), Some(_)) => bail!("give by, or steps with step, not both"),
        (Some(t), None) => t,
        (None, Some(n)) => {
            let one = read("step")?.unwrap_or(seq.rate.frame_dur());
            ensure!(n.abs() <= 1_000_000, "steps must be within 1000000");
            one * n
        }
        _ => bail!("nudge needs by (\"1f\"), or steps"),
    };
    ensure!(t.0 != 0, "the amount is 0");
    ensure!(!whole || seq.rate.snap(t) == t, "{} is not a whole number of frames at {}: pictures and their edit points move by frames; sound moves by less with op=sound", amount(seq, t).as_str().unwrap_or(""), seq.rate);
    Ok(t)
}
fn edge(app: &App, seq: &Sequence, v: &Value) -> Result<(Id, bool)> {
    let s = v.as_str().with_context(|| format!("{v} is not an edit point: use \"clip:12.head\" or \"clip:12.tail\""))?;
    let (c, e) = s.trim().strip_prefix("clip:").unwrap_or(s.trim()).split_once('.').with_context(|| format!("'{s}' names no edge: use \"clip:12.head\" or \"clip:12.tail\""))?;
    let id: Id = c.parse().ok().with_context(|| format!("'{s}': there is no clip '{c}'"))?;
    ensure!(seq.clip(id).is_some(), no_clip(&app.project(), seq, id));
    Ok((id, match e {
        "head" | "start" | "in" => true,
        "tail" | "end" | "out" => false,
        _ => bail!("'{s}': the edge is head or tail"),
    }))
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let linked = a.bool("linked").unwrap_or(true);
    let key = |what: String| if a.bool("merge") == Some(true) { format!("nudge:{}:{what}", a.op()) } else { String::new() };
    Ok(match a.op() {
        "clips" => {
            let clips = a.need_clips("clips", app, &seq)?;
            let d = by(a, &seq, true)?;
            let first = |s: &Sequence| clips.iter().filter_map(|c| s.clip(*c)).map(|c| c.start).min().unwrap_or_default();
            let (got, info) = edited(app, a, &seq, "Nudge", &key(format!("{clips:?}")), |p| {
                ed::move_clips(p, sid, &clips, d, 0, ed::PlaceMode::Overwrite, false, linked)?;
                Ok(p.seq(sid).map(|s| first(s)).unwrap_or_default() - first(&seq))
            })?;
            let mut o = info;
            applied(&seq, &mut o, d, got, super::super::edit::stays(&seq, &clips));
            o
        }
        "cuts" => {
            let cuts = a.list("cuts").iter().map(|v| edge(app, &seq, v)).collect::<Result<Vec<_>>>()?;
            ensure!(!cuts.is_empty(), "'cuts' is required: [\"clip:12.head\"]");
            let d = by(a, &seq, true)?;
            let how = a.str("how").unwrap_or("roll");
            ensure!(matches!(how, "roll" | "ripple" | "trim"), "how={how} is for op=sound; edit points take roll, ripple or trim");
            let by = match how {
                "roll" => ed::TrimBy::Roll,
                "ripple" => ed::TrimBy::Ripple,
                _ => ed::TrimBy::Edge,
            };
            let (r, info) = edited(app, a, &seq, "Nudge edit points", &key(format!("{how}:{cuts:?}")), |p| ed::trim_set(p, sid, &cuts, by, d, linked))?;
            let why = r.stop.map_or(String::new(), |x| super::super::takes::stopped(&seq, x));
            let rows: Vec<Value> = r
                .led
                .iter()
                .map(|(id, head)| {
                    let mut o = json!({"cut": format!("clip:{id}.{}", if *head { "head" } else { "tail" })});
                    // a head that ripples goes against the tails
                    let k = if r.edges.iter().any(|x| (x.0, x.1, x.2) == (*id, *head, true)) { -1 } else { 1 };
                    applied(&seq, &mut o, d * k, r.by * k, &why);
                    o
                })
                .collect();
            let got = r.by;
            let clamped = got != d;
            let mut o = with(info, json!({"cuts": rows}));
            if clamped {
                o["clamped"] = json!(true)
            }
            o
        }
        "frames" => {
            let clips = a.need_clips("clips", app, &seq)?;
            let (changed, info) = app.mutate(a, "Sound onto frames", |p| ed::whole_frames(p, sid, &clips))?;
            with(info, json!({"changed": changed.iter().map(|i| cid(*i)).collect::<Vec<_>>()}))
        }
        _ => {
            let clips = a.need_clips("clips", app, &seq)?;
            let d = by(a, &seq, false)?;
            let how = match a.str("how").unwrap_or("move") {
                "move" => ed::SoundBy::Move,
                "slip" => ed::SoundBy::Slip,
                "head" => ed::SoundBy::Head,
                "tail" => ed::SoundBy::Tail,
                "roll" => ed::SoundBy::Roll,
                x => bail!("how={x} is for op=cuts; sound takes move, slip, head, tail or roll"),
            };
            let ((got, sync), info) = app.mutate_key(a, "Nudge sound", &key(format!("{how:?}:{clips:?}")), |p| {
                let got = ed::nudge_sound(p, sid, &clips, d, how)?;
                Ok((got, sync_change(&seq, p.seq(sid).map(|s| &**s))))
            })?;
            let mut o = info;
            let why = match how {
                ed::SoundBy::Move => "the next clip is there, or the timeline starts there (how=slip keeps the edges)",
                ed::SoundBy::Slip => "the media of the sound end there",
                _ => "the media or the next clip are there, or the clip would be shorter than one frame",
            };
            applied(&seq, &mut o, d, got, why);
            o["sync_changed"] = json!(sync);
            o
        }
    }
    .into())
}
