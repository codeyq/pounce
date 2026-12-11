//! `variant op=shorts`: short films out of a long one, each a passage of what is said in it, in the shape that phones are held in.
use super::*;
use pn_model::edit as ed;
use pn_story::shorts::{self, Passage, Sentence};

const MOST: usize = 20;

/// One that is to be made.
struct Part {
    from: Time,
    to: Time,
    name: String,
    why: Vec<String>,
    score: Option<f32>,
}
/// What is said in a timeline, sentence by sentence.
fn sentences(p: &Project, s: &Sequence) -> Vec<Sentence> {
    use pn_speech::timeline;
    let said = timeline::said(p, s, true);
    timeline::sentences(&said).into_iter().map(|r| &said[r]).map(|w| Sentence { start: w[0].start.secs(), end: w[w.len() - 1].end.secs(), text: timeline::text(w) }).collect()
}
/// Those that were named, or the ones that are found.
fn parts(app: &App, a: &Args, p: &Project, m: &Sequence) -> Result<Vec<Part>> {
    let at = |v: &Value, i: usize, k: &str| -> Result<Time> {
        ensure!(!v[k].is_null(), "parts[{i}] has no {k}: where it begins and ends in the timeline");
        Ok(m.rate.snap(crate::args::parse_time(&v[k], app, m).with_context(|| format!("parts[{i}].{k}"))?))
    };
    let given = a.list("parts");
    if !given.is_empty() {
        ensure!(given.len() <= MOST, "parts: at most {MOST} at once");
        return (given.iter().enumerate())
            .map(|(i, v)| {
                let (from, to) = (at(v, i, "from")?, at(v, i, "to")?);
                ensure!(from >= Time::ZERO && to > from && from < m.duration(), "parts[{i}]: {} to {} is not in the timeline", tc(m, from), tc(m, to));
                let name = v["name"].as_str().map(str::trim).filter(|x| !x.is_empty()).map_or_else(|| format!("{} {}", m.name, i + 1), String::from);
                Ok(Part { from, to: to.min(m.duration()), name, why: vec![], score: None })
            })
            .collect();
    }
    let d = shorts::Options::default();
    let o = shorts::Options { count: a.u32("count").map_or(d.count, |n| n as usize), shortest: a.f64("shortest").unwrap_or(d.shortest), longest: a.f64("longest").unwrap_or(d.longest), words: a.strings("words") };
    ensure!((1..=MOST).contains(&o.count), "count: 1 to {MOST}");
    ensure!(o.shortest >= 3.0 && o.longest >= o.shortest * 1.2 && o.longest <= 600.0, "shortest and longest: from 3 to 600 seconds, the longest at least a fifth longer");
    let s = sentences(p, m);
    ensure!(!s.is_empty(), "nothing that is said in '{}' is written down: transcribe(op=create) first, or say which parts", m.name);
    let v = shorts::find(&s, &o);
    ensure!(!v.is_empty(), "nothing that is said in '{}' stands by itself for {} to {} seconds", m.name, o.shortest, o.longest);
    let made = |x: Passage| Part {
        from: m.rate.snap_down(Time::from_secs(x.from)).max(Time::ZERO),
        to: m.rate.snap(Time::from_secs(x.to)).min(m.duration()),
        name: x.title,
        why: x.why.iter().map(|w| w.to_string()).collect(),
        score: Some(x.score),
    };
    Ok(v.into_iter().map(made).filter(|x| x.to > x.from).collect())
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let (p, m) = (app.project(), app.seq(a)?);
    ensure!(!p.story.variants.contains_key(&m.id), "'{}' is itself a variant; make them of its master", m.name);
    let size = match (a.get("size"), a.str("shape")) {
        (None, None) => super::variant::shaped(&m, "9:16")?,
        _ => super::variant::size_of(a, &m)?,
    };
    let list = parts(app, a, &p, &m)?;
    let told = |x: &Part| {
        let mut o = json!({"name": x.name, "from": time_json(&m, x.from), "to": time_json(&m, x.to), "duration_s": r3((x.to - x.from).secs())});
        if let Some(s) = x.score {
            o["score"] = json!(r3(s as f64));
            o["why"] = json!(x.why)
        }
        o
    };
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"shorts": list.iter().map(told).collect::<Vec<_>>(), "size": size, "note": "Nothing was changed."}).into());
    }
    let captions = a.bool("captions").unwrap_or(true);
    let mut notes: Vec<String> = vec![];
    let (made, info) = app.batch(a, "Cut into shorts", || {
        let active = app.project().active_sequence;
        let mut made = vec![];
        for (i, x) in list.iter().enumerate() {
            ensure!(!(c.cancelled)(), "cancelled");
            (c.progress)(i as f64 / list.len() as f64, &x.name);
            let of = format!("timeline:{}", m.id);
            let sid = if size == [m.width, m.height] {
                app.mutate(&Args::new(json!({}))?, "Cut into shorts", |p| ed::duplicate_sequence(p, m.id, &x.name))?.0
            } else {
                let o = app.call(c, "variant", json!({"op": "create", "timeline": of, "size": size, "name": x.name, "reframe": false}))?.json;
                let sid = o["timeline"].as_str().and_then(|t| t.strip_prefix("timeline:")?.parse::<Id>().ok()).context("no timeline was made")?;
                app.call(c, "variant", json!({"op": "detach", "timeline": format!("timeline:{sid}")}))?;
                sid
            };
            app.mutate(&Args::new(json!({}))?, "Cut into shorts", |p| only(p, sid, x.from, x.to))?;
            let p = app.project();
            let s = p.seq(sid).cloned().context("timeline")?;
            let of = format!("timeline:{sid}");
            let other: Vec<String> = s.video.iter().flat_map(|t| &t.clips).filter(|x| super::variant::framed(&p, x, size)).map(|x| cid(x.id)).collect();
            if !other.is_empty()
                && let Err(e) = crate::value::quietly(|| app.call(c, "stabilize", json!({"op": "reframe", "clips": other, "timeline": of})))
            {
                ensure!(!(c.cancelled)(), "cancelled");
                notes.push(format!("'{}': the frame stays in the middle: {e:#}", x.name))
            }
            if captions
                && s.subs.iter().all(|t| t.clips.is_empty())
                && let Err(e) = crate::value::quietly(|| app.call(c, "subtitle", json!({"op": "from_speech", "timeline": of})))
            {
                notes.push(format!("'{}' has no captions: {e:#}", x.name))
            }
            let mut o = told(x);
            o["timeline"] = json!(of);
            made.push(o)
        }
        app.mutate(&Args::new(json!({}))?, "Cut into shorts", |p| {
            p.active_sequence = active;
            Ok(())
        })?;
        Ok(made)
    })?;
    let mut o = with(info, json!({"shorts": made, "size": size}));
    if !notes.is_empty() {
        o["warnings"] = json!(notes)
    }
    Ok(o.into())
}
/// Nothing of a timeline but what lies from here to there, which begins it.
fn only(p: &mut Project, sid: Id, from: Time, to: Time) -> Result<()> {
    let s = p.seq_mut(sid)?;
    let mut tracks = vec![];
    for t in s.video.iter_mut().chain(&mut s.audio).chain(&mut s.subs) {
        let t = std::sync::Arc::make_mut(t);
        // (it is a copy: nobody locked this one)
        t.locked = false;
        t.position_lock = false;
        tracks.push(t.id)
    }
    s.position_lock = false;
    s.mark_in = None;
    s.mark_out = None;
    let end = s.duration();
    if to < end {
        ed::extract(p, sid, to, end, &tracks)?
    }
    if from > Time::ZERO {
        ed::extract(p, sid, Time::ZERO, from, &tracks)?
    }
    Ok(())
}
