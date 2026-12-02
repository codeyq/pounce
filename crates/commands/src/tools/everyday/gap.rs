use super::*;
use pn_model::edit as ed;

pub(super) fn tool() -> D {
    D { name: "gap", title: "Gaps", zh: "空隙", core: false, ro: false, destr: true, idem: false, ops: &["list", "trim", "set", "close", "fill", "copy", "cut", "paste"],
        desc: "Gaps as things of their own: the empty time in front of a clip (what lies behind the last clip is none). A gap is named by its track and any time in it, gaps: [\"V1@120f\", \"A2@00:00:05:00\"], as op=list writes them. op=list(tracks?, from?, to?, longer?, shorter?) ; trim(gaps:[one], edge=head|tail, delta, ripple=true) an edge later or earlier: with ripple the gap gets shorter or longer and everything behind moves (ripple_tracks), without the clip on that side is trimmed instead ; set(gaps, length) this long, what follows moves; 0 closes ; close(gaps) all in one step, those at the same time on several tracks together ; fill(gaps, source, how=trim|speed) puts a source exactly into it, nothing moves: source as in place (\"media:7\", {media, in, out}, a title, a generator); one gap gets the picture or the sound that its track is for, a gap on a video and one on an audio track with the same times get both, linked; trim (default): from the source in point for as long as the gap is, refused when there are not enough media; speed: the whole source range at the speed that fits ; copy(gaps:[one]) its length to the clipboard ; cut(gaps:[one]) and close ; paste(at, tracks?) the length on the clipboard: named tracks are divided there, without tracks nothing is and everything that begins later moves. Lengths on the timeline; what could not go as far as asked is reported with what stopped it.",
        schema: || obj(json!({"gaps": strs("\"V1@120f\": track @ a time in the gap."), "tracks": strs("V1, A1..."), "from": time_s(), "to": time_s(), "longer": dur_s("list: at least this long."), "shorter": dur_s("list: at most this long."), "edge": en(&["head", "tail"], "Which edge."), "delta": dur_s("Signed amount, + = later."), "length": dur_s("New length."), "ripple": boolean("trim: what follows moves (default true)."), "source": json!({"description": "fill: \"media:7\" or an object.", "anyOf": [{"type": "string"}, {"type": "object", "additionalProperties": true}]}), "how": en(&["trim", "speed"], "fill: cut the source to length (default), or change its speed."), "linked": boolean("trim without ripple: linked clips too (default true)."), "at": time_s(), "merge": boolean("trim: key repeats, joins the same trim of the last second in one undo step."), "ripple_tracks": crate::ripple::arg(), "timeline": tl_s()})), run }
}
fn name(s: &Sequence, g: &ed::Gap) -> String {
    format!("{}@{}f", s.track_label(g.track), s.rate.to_frame_round(g.from))
}
fn one(s: &Sequence, g: &ed::Gap) -> Value {
    json!({"gap": name(s, g), "track": s.track_label(g.track), "from": time_json(s, g.from), "to": time_json(s, g.to), "length_f": s.rate.to_frame_round(g.dur())})
}
fn named(app: &App, a: &Args, s: &Sequence) -> Result<Vec<ed::Gap>> {
    let v = a.list("gaps");
    ensure!(!v.is_empty(), "'gaps' is required: [\"V1@120f\"], as gap(op=list) writes them");
    v.iter()
        .map(|x| {
            let t = x.as_str().map(|x| x.strip_prefix("gap:").unwrap_or(x)).and_then(|x| x.split_once('@')).with_context(|| format!("{x} is not a gap: use \"V1@120f\" (track @ a time in the gap)"))?;
            let track = track_of(&json!(t.0.trim()), s)?;
            let at = parse_time(&json!(t.1.trim()), app, s)?;
            ed::gap_at(s, track, at).with_context(|| {
                let near = ed::gaps_of(s, &[track]).iter().min_by_key(|g| (g.from - at).abs()).map_or(String::new(), |g| format!("; the nearest is {}", name(s, g)));
                format!("there is no gap at {} on {}{near}", tc(s, at), s.track_label(track))
            })
        })
        .collect()
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let single = || -> Result<ed::Gap> {
        let v = named(app, a, &seq)?;
        ensure!(v.len() == 1, "op={} takes one gap, {} were given", a.op(), v.len());
        Ok(v[0])
    };
    let clip = |g: &ed::Gap| json!({"pounce": "gap", "flicks": g.dur().0, "length_s": g.dur().secs()});
    Ok(match a.op() {
        "list" => {
            let tracks = a.tracks("tracks", &seq)?;
            let (from, to) = crate::there::range(app, a, &seq)?;
            let (from, to) = (from.unwrap_or_default(), to.unwrap_or(Time::MAX));
            let (lo, hi) = (a.dur("longer", seq.rate)?.unwrap_or_default(), a.dur("shorter", seq.rate)?.unwrap_or(Time::MAX));
            ensure!(lo <= hi, "'longer' ({}) is more than 'shorter' ({}): no gap is both", tc(&seq, lo), tc(&seq, hi));
            let v: Vec<Value> = ed::gaps_of(&seq, &tracks).iter().filter(|g| g.to > from && g.from < to && g.dur() >= lo && g.dur() <= hi).map(|g| one(&seq, g)).collect();
            json!({"count": v.len(), "gaps": v})
        }
        "trim" => {
            let g = single()?;
            let head = a.need("edge")? == "head";
            let want = seq.rate.snap(a.dur("delta", seq.rate)?.context("trim needs delta")?);
            let ripple = a.bool("ripple").unwrap_or(true);
            let key = if a.bool("merge") == Some(true) { format!("gap:{}:{head}", g.track) } else { String::new() };
            let (got, info) = edited(app, a, &seq, "Trim gap", &key, |p| ed::trim_gap(p, sid, g.track, g.from, head, want, ripple, a.bool("linked").unwrap_or(true)))?;
            let mut o = info;
            applied(&seq, &mut o, want, got, if ripple { "the gap is closed" } else { "the media or the neighbours of the clip that was trimmed end there" });
            o["length_f"] = json!(seq.rate.to_frame_round(g.dur() + if head { -got } else { got }));
            o
        }
        "set" => {
            let v = named(app, a, &seq)?;
            let len = seq.rate.snap(a.dur("length", seq.rate)?.context("set needs length")?);
            ensure!(len.0 >= 0, "a gap cannot be shorter than 0");
            let ((), info) = edited(app, a, &seq, "Gap length", "", |p| {
                // from the last to the first: earlier gaps stay where they are
                let mut v = v.clone();
                v.sort_by_key(|g| std::cmp::Reverse(g.from));
                for g in &v {
                    let now = p.seq(sid).and_then(|s| ed::gap_at(s, g.track, g.from));
                    ensure!(now.is_some_and(|n| n.from == g.from), "{} went with the ripple of another gap: set them one by one, or with ripple_tracks=same", name(&seq, g));
                    ed::set_gap(p, sid, g.track, g.from, len)?;
                }
                Ok(())
            })?;
            with(info, json!({"gaps": v.len(), "length_f": seq.rate.to_frame_round(len)}))
        }
        "close" => {
            let v: Vec<(Id, Time)> = named(app, a, &seq)?.iter().map(|g| (g.track, g.from)).collect();
            let (n, info) = edited(app, a, &seq, "Close gaps", "", |p| ed::close_gaps(p, sid, &v))?;
            with(info, json!({"gaps_closed": n}))
        }
        "fill" => {
            let v = named(app, a, &seq)?;
            let spec = super::super::edit::spec(app, a.get("source").context("fill needs source: \"media:7\" or {\"media\": \"media:7\", \"in\": \"2s\"}")?, &seq)?;
            let speed = a.str("how") == Some("speed");
            let (r, info) = edited(app, a, &seq, "Fill gap", "", |p| {
                let spec = super::super::graphics::filled(p, &spec)?;
                ed::fill_gap(p, sid, &v, &spec, speed)
            })?;
            with(info, json!({"video": r.video.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "audio": r.audio.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "start": time_json(&seq, r.start), "end": time_json(&seq, r.end)}))
        }
        "copy" => {
            let g = single()?;
            app.set_clipboard(clip(&g));
            json!({"copied": one(&seq, &g)})
        }
        "cut" => {
            let g = single()?;
            let (_, info) = edited(app, a, &seq, "Cut gap", "", |p| ed::close_gaps(p, sid, &[(g.track, g.from)]))?;
            app.set_clipboard(clip(&g));
            with(info, json!({"cut": one(&seq, &g)}))
        }
        _ => {
            let at = a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq));
            let tracks = a.tracks("tracks", &seq)?;
            ensure!(at < seq.duration(), "{} is beyond the end of '{}' ({}): nothing is there that a gap would move", tc(&seq, at), seq.name, tc(&seq, seq.duration()));
            let c = app.clipboard();
            ensure!(c["pounce"] == "gap", "the clipboard does not hold a gap: gap(op=copy) first, or edit(op=insert_gap, at, dur)");
            let d = Time(c["flicks"].as_i64().unwrap_or(0));
            let ((), info) = edited(app, a, &seq, "Paste gap", "", |p| ed::paste_gap(p, sid, at, d, &tracks))?;
            with(info, json!({"at": time_json(&seq, seq.rate.snap(at)), "length_f": seq.rate.to_frame_round(d)}))
        }
    }
    .into())
}
