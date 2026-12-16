//! What a provider makes for a film (`model op=generate` and what belongs to it: ai-gen-extend, ai-gen-media): more of a clip at its end or beginning, pictures, films, music,
//! sounds. Pounce has no model of that kind: `providers` runs a program that the person has put on this Mac and allowed. What it costs is said before, and a call that does
//! not say the same makes nothing; what comes of it carries who made it (ai-provenance), and what does not fit is kept in a folder, for it was paid for.
use super::produce::bin;
use super::*;
use crate::providers::{self, Asked, Known, Provider, Work};
use pn_audio::Assets;
use pn_model::decode::Decode;
use pn_model::edit as ed;
use std::path::{Path, PathBuf};

pub(crate) const OPS: [&str; 6] = ["providers", "provider_add", "provider_allow", "provider_key", "provider_remove", "generate"];
pub const KINDS: [&str; 5] = ["extend", "image", "video", "music", "sfx"];
/// Pictures of a recording that it is given to go on from, and seconds of its sound.
const BEFORE: i64 = 8;
const HEARD: f64 = 3.0;
/// No more frames are made at once, and nothing is longer.
const FRAMES: i64 = 600;
const LONGEST: f64 = 600.0;
const RATE: u32 = 48000;
/// What a medium keeps of how it was made, among its fields.
pub const KEPT: [&str; 4] = ["generated_by", "generated_kind", "generated_prompt", "generated_cost"];

enum Of {
    /// Frames before or after a recording. `span`: those of it that are seen there; `inner`: the timeline of a clip that was extended before.
    Picture { seq: Id, clip: Id, media: Id, stream: u32, tail: bool, frames: i64, rate: FrameRate, size: (u32, u32), span: (i64, i64), inner: Option<Id> },
    /// Sound before or after one: samples. `end`: where it ends of which there may be more.
    Sound { seq: Id, clip: Id, media: Id, stream: u32, tail: bool, frames: i64, end: Option<i64>, inner: Option<Id> },
    /// Something new; onto a timeline where one was asked for.
    New { size: (u32, u32), onto: Option<Onto> },
}
/// Where what is made goes, as it was when it was asked for: a run takes as long as a service does, and meanwhile another timeline may be shown, or the playhead moved.
#[derive(Clone, Copy)]
struct Onto {
    seq: Id,
    at: Time,
    track: Option<Id>,
}
pub(crate) struct Plan {
    pub p: Provider,
    kind: String,
    seconds: f64,
    pub cost: Option<(f64, String)>,
    of: Of,
    /// The recording that it goes on from.
    name: String,
}
fn secs(x: f64) -> String {
    let t = format!("{x:.2}");
    t.trim_end_matches('0').trim_end_matches('.').into()
}
/// The timeline of a clip that was extended (`extend`): the recording, and what was made before or after it, on its one track.
fn extended<'a>(p: &'a Project, k: &Clip) -> Option<&'a SequenceRef> {
    let s = p.seq(k.sequence).filter(|_| matches!(k.kind, ClipKind::Multicam | ClipKind::Compound))?;
    let [t] = s.tracks().collect::<Vec<_>>()[..] else { return None };
    t.clips.iter().any(|c| p.media.get(&c.media).is_some_and(|m| m.fields.get(KEPT[1]).is_some_and(|f| f == "extend"))).then_some(s)
}
/// A copy of a film for other applications: every clip that was extended is its recording again, with its reel and time code, as it was before (handles are for what is
/// done to a cut afterwards, also elsewhere; what was made beyond the recording is in no file that they open). Of these, the clips of which more is seen than was recorded:
/// (timeline, name).
pub(crate) fn as_recordings(p: &mut Project) -> Vec<(Id, String)> {
    let mut beyond = vec![];
    for id in p.sequences.keys().copied().collect::<Vec<_>>() {
        let Some(s) = p.seq(id) else { continue };
        let mut now: Vec<(Id, Clip)> = vec![];
        for c in s.tracks().flat_map(|t| &t.clips) {
            let Some(inner) = extended(p, c) else { continue };
            let made = |x: &&ClipRef| p.media.get(&x.media).is_some_and(|m| m.fields.get(KEPT[1]).is_some_and(|f| f == "extend"));
            let Some(r) = inner.tracks().next().and_then(|t| t.clips.iter().find(|x| !made(x))) else { continue };
            let shift = r.src_in - r.start;
            let mut n = Clip::clone(c);
            (n.kind, n.media, n.stream, n.sequence, n.angle, n.angle_grade) = (ClipKind::Media, r.media, r.stream, 0, 0, AngleGrade::default());
            (n.input, n.channel_mode, n.channel_order) = (r.input.clone(), r.channel_mode, r.channel_order.clone());
            n.src_in += shift;
            n.remap.iter_mut().for_each(|x| x.src += shift);
            let (a, b) = c.source_range();
            if a < r.start || b > r.end() {
                beyond.push((id, c.name.clone()))
            }
            now.push((c.id, n));
        }
        if now.is_empty() {
            continue;
        }
        let Ok(q) = p.seq_mut(id) else { continue };
        for t in q.tracks_mut() {
            for c in Arc::make_mut(t).clips.iter_mut() {
                if let Some((_, n)) = now.iter().find(|x| x.0 == c.id) {
                    *c = Arc::new(n.clone())
                }
            }
        }
    }
    beyond
}
/// What a call asks for; nothing is done.
pub(crate) fn plan(app: &App, a: &Args) -> Result<Plan> {
    let kind = a.need("kind")?.to_string();
    let p = providers::for_kind(&kind, a.str("provider"))?;
    let prompt = a.str("prompt").unwrap_or("").trim();
    ensure!(prompt.chars().count() <= 2000, "prompt: up to 2000 letters (the person reads all of it before it leaves this Mac)");
    ensure!(kind == "extend" || !prompt.is_empty(), "prompt: what is made, in words");
    let (seconds, of, name) = if kind == "extend" {
        let seq = app.seq(a)?;
        let id = a.clip("clip", app, &seq)?;
        let (t, _, k) = seq.find(id).with_context(|| format!("{} is not on the timeline", cid(id)))?;
        ensure!(!t.locked, "track {} is locked: '{}' stays as it is", seq.track_label(t.id), k.name);
        let p = app.project();
        let inner = extended(&p, &k);
        ensure!((k.kind == ClipKind::Media || inner.is_some()) && !k.freeze && !k.reverse, "'{}' is no recording that can go on: a title, a frozen picture, a compound clip or one that runs backwards has no more of itself", k.name);
        let tail = a.str("edge") != Some("head");
        ensure!(tail || k.remap.is_empty(), "'{}' has a speed ramp: what comes before it cannot be made; take the ramp off first (speed op=reset)", k.name);
        // (what is at that end of it by now: the recording, or what was made before)
        let at = inner.and_then(|s| s.tracks().next()).and_then(|t| if tail { t.clips.last() } else { t.clips.first() }).unwrap_or(&k).clone();
        let m = p.media.get(&at.media).cloned().with_context(|| format!("'{}': its media is gone", k.name))?;
        ensure!(!m.offline, "'{}' is offline; relink it", m.name);
        let dur = a.dur("dur", seq.rate)?.unwrap_or(Time::SECOND);
        ensure!(dur.0 > 0, "dur: longer than nothing");
        let (x, y) = k.source_range();
        let sound = t.kind == TrackKind::Audio;
        let v = m.info.video.get(at.stream as usize).filter(|_| !sound);
        let end = inner.map_or(v.filter(|v| v.frames > 0).map_or(m.info.duration, |v| v.rate.from_frame(v.frames)), |s| s.duration());
        let have = if tail { end - y } else { x };
        ensure!(have < dur, "'{}' has {} s of its own recording {} what is seen of it: pull its edge there, nothing has to be made", k.name, secs(have.secs()), if tail { "after" } else { "before" });
        let name = plain::name(&m.name, 100);
        if sound {
            let end = inner.map(|_| ((at.src_in + at.dur).secs() * RATE as f64).round() as i64);
            (dur.secs(), Of::Sound { seq: seq.id, clip: id, media: m.id, stream: at.stream, tail, frames: (dur.secs() * RATE as f64).round() as i64, end, inner: inner.map(|s| s.id) }, name)
        } else {
            let v = v.with_context(|| format!("'{}' has no picture", k.name))?;
            ensure!(inner.is_some() || !m.info.is_still(), "'{}' is a still: it is as long as it is pulled", k.name);
            ensure!((v.par - 1.0).abs() < 1e-6, "'{}' has pixels that are not square: frames that a provider makes do not fit to it", m.name);
            let (rate, size) = inner.map_or((v.rate, (v.width, v.height)), |s| (s.rate, (s.width, s.height)));
            let frames = rate.to_frame_round(dur).max(1);
            let all = if v.frames > 0 { v.frames } else { rate.to_frame(m.info.duration) };
            let span = if inner.is_some() { (rate.to_frame_round(at.src_in), rate.to_frame_round(at.src_in + at.dur)) } else { (0, all) };
            ensure!(frames <= FRAMES, "dur: {frames} frames; at most {FRAMES} are made at once");
            (rate.from_frame(frames).secs(), Of::Picture { seq: seq.id, clip: id, media: m.id, stream: at.stream, tail, frames, rate, size, span, inner: inner.map(|s| s.id) }, name)
        }
    } else {
        let seq = app.seq(a).ok();
        // (where it goes is looked at before anything is paid for, and is where it goes)
        let mut onto = None;
        if ["at", "track", "timeline"].iter().any(|k| a.get(k).is_some()) {
            let s = app.seq(a)?;
            let at = a.time("at", app, &s)?;
            let track = a.track("track", &s)?;
            if let Some(t) = track.and_then(|t| s.track(t)) {
                let sound = matches!(kind.as_str(), "music" | "sfx");
                ensure!(t.kind == if sound { TrackKind::Audio } else { TrackKind::Video }, "track: {} is asked for", if sound { "an audio track" } else { "a video track" });
                ensure!(!t.locked, "track {} is locked", s.track_label(t.id))
            }
            if a.get("at").is_some() || track.is_some() {
                onto = Some(Onto { seq: s.id, at: at.unwrap_or_else(|| app.playhead(&s)), track })
            }
        }
        let dur = a.dur("dur", seq.as_ref().map_or(app.project().default_rate, |s| s.rate))?.map(|d| d.secs());
        let seconds = match kind.as_str() {
            "image" => 0.0,
            "music" => dur.unwrap_or(30.0),
            "sfx" => dur.unwrap_or(3.0),
            _ => dur.unwrap_or(5.0),
        };
        ensure!(kind == "image" || (0.1..=LONGEST).contains(&seconds), "dur: 0.1 to {LONGEST} s");
        let size = match &a.list("size")[..] {
            [] => seq.as_ref().map_or((1920, 1080), |s| (s.width, s.height)),
            [w, h] => (w.as_u64().unwrap_or(0) as u32, h.as_u64().unwrap_or(0) as u32),
            _ => bail!("size: width and height, such as [1920, 1080]"),
        };
        ensure!((16..=16384).contains(&size.0) && (16..=16384).contains(&size.1), "size: 16 to 16384 each way");
        (seconds, Of::New { size, onto }, String::new())
    };
    if let Some(most) = p.manifest.kinds.get(&kind).and_then(|k| k.most_seconds) {
        ensure!(seconds <= most, "provider {} makes at most {} s at once, not {} s", p.manifest.id, secs(most), secs(seconds))
    }
    Ok(Plan { cost: providers::cost(&p, &kind, seconds), p, kind, seconds, of, name })
}
impl Plan {
    /// What somebody is asked about.
    fn asked(&self, a: &Args) -> Asked {
        let m = &self.p.manifest;
        let words = plain::line(a.str("prompt").unwrap_or("").trim());
        let (frames, size) = match self.of {
            Of::Picture { frames, size, .. } => (Some(frames), Some(size)),
            Of::New { size, .. } if matches!(self.kind.as_str(), "image" | "video") => (None, Some(size)),
            _ => (None, None),
        };
        Asked {
            id: m.id.clone(),
            name: m.called(),
            to: plain::name(&m.to, 100),
            kind: self.kind.clone(),
            frames,
            seconds: if self.kind == "image" { String::new() } else { secs(self.seconds) },
            size,
            cost: providers::cost_text(&self.cost),
            words,
            of: self.name.clone(),
            movie: String::new(),
        }
    }
}
pub(crate) fn preview(app: &App, a: &Value) -> Result<Asked> {
    let a = Args::new(a.clone())?;
    Ok(plan(app, &a)?.asked(&a))
}
/// What has to be asked before a call of an agent runs, every time: None where it makes nothing (it is refused as it is).
pub(crate) fn asks(app: &App, a: &Value) -> Option<Asked> {
    let a = Args::new(a.clone()).ok()?;
    let p = plan(app, &a).ok()?;
    (a.str("cost") == Some(&providers::cost_text(&p.cost))).then(|| p.asked(&a))
}

// ------------------------------------------------------------------ the command
fn shown(k: &Known, whole: bool, texts: bool) -> Value {
    let mut o = json!({"id": k.id, "allowed": k.allowed});
    match &k.provider {
        Err(e) => o["damaged"] = json!(e),
        Ok(p) => {
            let m = &p.manifest;
            let w = |x: &providers::Words| json!({"en": plain::shown(&x.en), "zh": plain::shown(&x.zh)});
            let kinds: serde_json::Map<String, Value> = m.kinds.iter().map(|(k, v)| (k.clone(), match &v.price { None => json!("unknown"), Some(x) => json!({"currency": x.currency, "each": x.each, "second": x.second}) })).collect();
            let spent = providers::today(&k.id).unwrap_or_default();
            for (key, v) in [("name", json!(m.called())), ("name_zh", json!(plain::name(&m.name.zh, 60))), ("by", json!(plain::name(&m.by, 100))), ("price", Value::Object(kinds)), ("sends", w(&m.sends)), ("to", json!(plain::name(&m.to, 100))), ("hash", json!(p.hash)), ("spent_today", json!(spent))] {
                o[key] = v
            }
            if !m.key.en.trim().is_empty() {
                o["key"] = json!({"has": providers::has_key(&k.id, &p.hash), "about": w(&m.key)})
            }
            if !k.allowed {
                o["why"] = json!("it was not allowed on this Mac as it is now: the person reads it and allows it (Pounce > Settings, Providers); until then nothing of it runs")
            }
            if whole {
                let parts: Vec<providers::Part> = p.parts.iter().map(|x| providers::Part { text: x.text.clone().filter(|_| texts), ..x.clone() }).collect();
                (o["files"], o["program"]) = (json!(parts), json!(m.program))
            }
        }
    }
    o
}
/// The person at this Mac, in the window: nobody else puts a provider here, allows one, gives it a key or takes it away. (At a terminal nobody knows who types.)
fn only_the_person(app: &App, c: &Ctx) -> Result<()> {
    ensure!(
        crate::doors::person(app, c),
        "only the person at this Mac puts a provider here, allows it, gives it a key or takes it away: Pounce > Settings, Providers. An agent cannot, and cannot ask for it. Nothing was done"
    );
    Ok(())
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let dry = app.rehearsing(a);
    let would = |w: String| Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": w}).into());
    Ok(match a.op() {
        "providers" => match a.str("id") {
            // (its files are read by the person: some keep a key of their own in them)
            Some(id) => shown(&providers::find(id)?, true, crate::doors::person(app, c)),
            None => {
                let v: Vec<Value> = providers::list()?.iter().map(|k| shown(k, false, false)).collect();
                let spent: Vec<providers::Spent> = providers::spent()?.into_iter().rev().take(20).collect();
                json!({"providers": v, "spent": spent, "note": "Pounce has no model for pictures, films or music and talks to no service: a provider is a program that the person has put on this Mac and allowed"})
            }
        },
        "provider_add" => {
            let dir = abs_path(a.need("path")?);
            only_the_person(app, c)?;
            if dry {
                let p = providers::read(&dir)?;
                return would(format!("provider {} is put on this Mac; nothing of it runs before it is allowed", p.manifest.id));
            }
            let p = providers::add(&dir)?;
            shown(&providers::find(&p.manifest.id)?, true, true)
        }
        "provider_allow" => {
            let (id, hash) = (a.need("id")?, a.need("hash")?);
            only_the_person(app, c)?;
            if dry {
                return would(format!("provider {id} may run from now on, as it is now"));
            }
            providers::allow(id, hash)?;
            shown(&providers::find(id)?, false, false)
        }
        "provider_key" => {
            let id = a.need("id")?;
            only_the_person(app, c)?;
            // (for the one that is here: another one with its id has none)
            let hash = providers::find(id)?.provider.map_err(|e| anyhow!("{id}: {e}"))?.hash;
            let key = a.str("key").map(str::trim).filter(|k| !k.is_empty());
            ensure!(key.is_none_or(|k| k.len() <= 4096 && !k.contains(['\n', '\r', '\0'])), "key: one line of up to 4096 letters");
            if dry {
                return would(format!("the key of provider {id} is {}", if key.is_some() { "kept in the keychain" } else { "taken out of the keychain" }));
            }
            providers::keep_key(id, &hash, key)?;
            json!({"id": id, "key": {"has": key.is_some()}, "note": "it is in the keychain of this Mac, and goes to the program of the provider and nowhere else"})
        }
        "provider_remove" => {
            let id = a.need("id")?;
            only_the_person(app, c)?;
            if dry {
                providers::find(id)?;
                return would(format!("provider {id} is not on this Mac any more, and neither is its key"));
            }
            providers::remove(id)?;
            json!({"removed": id})
        }
        _ => return generate(app, c, a, dry),
    }
    .into())
}
/// At a terminal nobody knows who types, and any program of this Mac can: a provider is run by the person's own hand in the window, or by an agent of whose call they are asked.
pub(super) fn by_whom(app: &App, c: &Ctx, does: &str) -> Result<()> {
    ensure!(c.actor != "cli" || app.activity.own_script(), "only the person {does}, in the window of Pounce, where they are asked: a call of the command line cannot. Nothing was done");
    Ok(())
}
fn generate(app: &App, c: &Ctx, a: &Args, dry: bool) -> Result<Out> {
    let p = plan(app, a)?;
    let cost = providers::cost_text(&p.cost);
    if dry {
        let q = p.asked(a);
        return Ok(json!({"dry_run": true, "done": false, "undoable": false, "provider": q.id, "cost": cost, "would": format!("run {q}"), "note": format!("cost=\"{cost}\" in the call has it made; the person is asked in the window when an agent calls, each time")}).into());
    }
    match a.str("cost") {
        Some(x) if x == cost => {}
        Some(x) => bail!("it costs {cost}, and the call says '{}': cost=\"{cost}\" has it made. Nothing was made", plain::line(x)),
        None => bail!("it costs {cost}: cost=\"{cost}\" in the call says that this is known, and has it made (dry_run=true shows what is sent). Nothing was made"),
    }
    by_whom(app, c, "pays for it")?;
    // (the person's own hand, or their yes to exactly this run, with what it costs: nothing else pays)
    let own = crate::makers::own(&crate::doors::maker(app, c));
    ensure!(own || crate::rights::provider_agreed(&p.asked(a)), "the person at this Mac did not say yes to this run of provider {}: they are asked for each in the window, with what it costs. Nothing was made", p.p.manifest.id);
    let work = Work::new()?;
    let (job, name) = job(app, c, a, &p, &work)?;
    (c.progress)(0.0, "generating");
    let said = providers::generate(&p.p, &p.kind, job, &work, &p.cost, c)?;
    // (what was made was paid for: what cannot be used is kept, and said)
    let kept = |e: AnyError| match put_aside(app, &work.all(), &name) {
        Ok(d) if !work.all().is_empty() => anyhow!("provider {}: {e:#}. Nothing was put into the film; what it made lies in {}", p.p.manifest.id, d.display()),
        _ => anyhow!("provider {}: {e:#}. Nothing was made of it", p.p.manifest.id),
    };
    let files = work.made(&said).map_err(kept)?;
    let model = plain::name(said["model"].as_str().unwrap_or(""), 60);
    let by = if model.is_empty() { format!("{} (provider)", p.p.manifest.called()) } else { format!("{}, {model} (provider)", p.p.manifest.called()) };
    let m = checked(&p, &files).and_then(|_| taken(app, &p, &files, &name)).map_err(kept)?;
    let mut m = m;
    let paid = providers::said_cost(&said).zip(p.cost.as_ref()).map(|(x, k)| (x, k.1.clone())).or(p.cost.clone());
    for (k, v) in KEPT.iter().zip([by.clone(), p.kind.clone(), a.str("prompt").unwrap_or("").trim().to_string(), providers::cost_text(&paid)]) {
        if !v.is_empty() {
            m.fields.insert(k.to_string(), v);
        }
    }
    // (every clip of it says so, wherever it goes: ai-provenance)
    m.by_ai.entry(by.clone()).or_default().insert(if p.kind == "extend" { "extended" } else { "generated" }.into());
    let file = m.path.clone();
    let mut o = match &p.of {
        Of::New { onto, .. } => place(app, a, m, *onto),
        _ => extend(app, a, &p, m),
    }
    .map_err(|e| anyhow!("{e:#}. What was made lies in {file}"))?;
    for (k, v) in [("provider", json!(p.p.manifest.id)), ("by", json!(by)), ("cost", json!(providers::cost_text(&paid))), ("path", json!(file))] {
        o[k] = v
    }
    if let Some((x, y)) = paid.as_ref().zip(p.cost.as_ref())
        && x.0 > y.0 + 1e-9
    {
        value::warn(format!("it says that it cost {}, and {cost} was agreed to", providers::cost_text(&paid)))
    }
    if !said["cost"].is_null() && providers::said_cost(&said).is_none() {
        value::warn(format!("it says that it cost {}, which is no amount; {} is noted", plain::line(&said["cost"].to_string()), providers::cost_text(&paid)))
    }
    if let Of::New { size, .. } = p.of
        && let Some(v) = app.project().media.values().find(|m| m.path == file).and_then(|m| m.info.video.first().map(|v| (v.width, v.height)))
        && matches!(p.kind.as_str(), "image" | "video")
        && v != size
    {
        value::warn(format!("it is {} x {}, and {} x {} was asked for", v.0, v.1, size.0, size.1))
    }
    Ok(o.into())
}
/// What the program is told, with the files that it is given; and what the result is called.
fn job(app: &App, c: &Ctx, a: &Args, p: &Plan, work: &Work) -> Result<(Value, String)> {
    let prompt = a.str("prompt").unwrap_or("").trim();
    let mut j = json!({"prompt": prompt, "seconds": p.seconds});
    if let Some(n) = a.i64("seed") {
        j["seed"] = json!(n)
    }
    let words: String = prompt.split_whitespace().take(6).collect::<Vec<_>>().join(" ").chars().take(40).collect();
    let mut name = if words.is_empty() { p.kind.clone() } else { words };
    let q = app.project();
    match &p.of {
        Of::New { size, onto } => {
            if matches!(p.kind.as_str(), "image" | "video") {
                (j["width"], j["height"]) = (json!(size.0), json!(size.1))
            }
            if p.kind == "video" {
                let r = match onto {
                    Some(o) => q.seq(o.seq).map_or(q.default_rate, |s| s.rate),
                    None => app.seq(a).map_or(q.default_rate, |s| s.rate),
                };
                j["rate"] = json!([r.num, r.den])
            }
        }
        Of::Picture { media, stream, tail, frames, rate, size, span, .. } => {
            let m = q.media.get(media).context("media")?;
            let n = BEFORE.min(span.1 - span.0);
            let mut given = vec![];
            for i in 0..n {
                cancelled(c)?;
                let f = if *tail { span.1 - n + i } else { span.0 + i };
                // (code values as the file has them: what comes back is read as the recording is)
                let t = rate.from_frame(f) + Time(rate.frame_dur().0 / 2);
                let (w, h, px) = pn_gpu::autorelease(|| pn_media::thumbnail_as(Path::new(&m.path), *stream, t, size.0, size.1, true, &m.decode.source())).with_context(|| format!("a picture of '{}' cannot be read", m.name))?;
                let img = pn_media::Image { w, h, px: px.chunks_exact(4).map(|b| [b[2] as f32 / 255.0, b[1] as f32 / 255.0, b[0] as f32 / 255.0, 1.0]).collect(), color_space: String::new() };
                given.push(work.give(&format!("{:04}.png", i + 1), &pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0)?)?)
            }
            for (key, v) in [("edge", json!(if *tail { "tail" } else { "head" })), ("frames", json!(frames)), ("rate", json!([rate.num, rate.den])), ("width", json!(size.0)), ("height", json!(size.1)), ("in", json!(given))] {
                j[key] = v
            }
            name = format!("{} {}", file_stem(&m.name), if *tail { "after" } else { "before" })
        }
        Of::Sound { media, stream, tail, frames, end, .. } => {
            let m = q.media.get(media).context("media")?;
            let asset = app.engine.sound.assets.get(m, *stream, RATE).with_context(|| format!("cannot read the sound of {}", m.name))?;
            let ch = asset.channels().max(1) as usize;
            let end = end.unwrap_or(i64::MAX).min(asset.frames());
            let n = ((HEARD * RATE as f64) as i64).min(end).max(1);
            let from = if *tail { end - n } else { 0 };
            asset.wait_until(from + n, &|| (c.cancelled)()).with_context(|| format!("cannot read the sound of {}", m.name))?;
            let mut x = vec![0.0f32; n as usize * ch];
            asset.read(from, &mut x);
            let f = work.give("0001.wav", &[])?;
            let mut w = pn_audio::offline::WavWriter::create(&f, RATE, ch as u32, 32, pn_base::Taken::Replace)?;
            w.write(&x)?;
            let (_, f) = w.finish()?;
            for (key, v) in [("edge", json!(if *tail { "tail" } else { "head" })), ("frames", json!(frames)), ("rate", json!([RATE, 1])), ("channels", json!(ch)), ("in", json!([f]))] {
                j[key] = v
            }
            name = format!("{} {}", file_stem(&m.name), if *tail { "after" } else { "before" })
        }
    }
    Ok((j, name))
}
fn cancelled(c: &Ctx) -> Result<()> {
    ensure!(!(c.cancelled)(), "cancelled; nothing was made");
    Ok(())
}
const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "tif", "tiff", "heic"];
const MOVIES: [&str; 3] = ["mp4", "mov", "m4v"];
const SOUNDS: [&str; 7] = ["wav", "aif", "aiff", "m4a", "mp3", "flac", "caf"];
fn ext(f: &Path) -> String {
    file_ext(&f.to_string_lossy())
}
/// What came is what was asked for: as many, as large, of the kind.
fn checked(p: &Plan, files: &[PathBuf]) -> Result<()> {
    ensure!(!files.is_empty(), "it gave no file");
    let all = |of: &[&str]| files.iter().all(|f| of.contains(&ext(f).as_str()));
    let one = |of: &[&str], what: &str| -> Result<()> {
        ensure!(files.len() == 1, "it gave {} files, and one is asked for", files.len());
        ensure!(all(of), "it gave '{}', and {what} is asked for ({})", plain::line(file_name(&files[0].to_string_lossy())), of.join(", "));
        Ok(())
    };
    let probe = |f: &Path| pn_gpu::autorelease(|| pn_media::probe(f)).map_err(|e| anyhow!("'{}' cannot be read: {e:#}", plain::line(file_name(&f.to_string_lossy()))));
    match (&p.of, p.kind.as_str()) {
        (Of::Picture { frames, rate, size, .. }, _) => {
            let fits = |w: u32, h: u32, f: &Path| -> Result<()> {
                ensure!((w, h) == *size, "'{}' is {w} x {h}, and the recording is {} x {}", plain::line(file_name(&f.to_string_lossy())), size.0, size.1);
                Ok(())
            };
            if files.len() == 1 && all(&MOVIES) {
                let i = probe(&files[0])?;
                let v = i.video.first().context("the movie that it gave has no picture")?;
                fits(v.width, v.height, &files[0])?;
                ensure!((v.rate.fps() - rate.fps()).abs() < 0.01, "the movie that it gave has {} frames a second, and the recording has {rate}", v.rate);
                let n = if v.frames > 0 { v.frames } else { rate.to_frame_round(i.duration) };
                ensure!(n >= *frames, "it gave {n} frames, and {frames} were asked for");
                return Ok(());
            }
            ensure!(all(&PICTURES), "it gave files that are neither pictures ({}) nor one movie", PICTURES.join(", "));
            ensure!(files.len() as i64 == *frames, "it gave {} frames, and {frames} were asked for", files.len());
            ensure!(files.iter().all(|f| ext(f) == ext(&files[0])), "the pictures that it gave are of several kinds");
            for f in files {
                let v = probe(f)?;
                let v = v.video.first().with_context(|| format!("'{}' is no picture", plain::line(file_name(&f.to_string_lossy()))))?;
                fits(v.width, v.height, f)?
            }
        }
        (Of::Sound { frames, .. }, _) => {
            one(&SOUNDS, "a sound")?;
            let i = probe(&files[0])?;
            ensure!(!i.audio.is_empty(), "the file that it gave has no sound");
            let n = (i.duration.secs() * RATE as f64).round() as i64;
            ensure!(n + 2 >= *frames, "it gave {} s of sound, and {} s were asked for", secs(n as f64 / RATE as f64), secs(*frames as f64 / RATE as f64))
        }
        (_, "image") => {
            one(&PICTURES, "a picture")?;
            ensure!(probe(&files[0])?.has_video(), "the file that it gave is no picture")
        }
        (_, "video") => {
            one(&MOVIES, "a movie")?;
            let i = probe(&files[0])?;
            ensure!(i.has_video() && !i.is_still(), "the file that it gave has no moving picture");
            if i.duration.secs() + 0.1 < p.seconds {
                value::warn(format!("it is {} s long, and {} s were asked for", secs(i.duration.secs()), secs(p.seconds)))
            }
        }
        _ => {
            one(&SOUNDS, "a sound")?;
            let i = probe(&files[0])?;
            ensure!(!i.audio.is_empty(), "the file that it gave has no sound");
            if i.duration.secs() + 0.1 < p.seconds {
                value::warn(format!("it is {} s long, and {} s were asked for", secs(i.duration.secs()), secs(p.seconds)))
            }
        }
    }
    Ok(())
}
fn clean(name: &str) -> String {
    let t: String = plain::name(name, 60).chars().map(|c| if matches!(c, '/' | ':' | '\\') { '-' } else { c }).collect();
    let t = t.trim().trim_start_matches('.').to_string();
    if t.is_empty() { "generated".into() } else { t }
}
fn dir(app: &App) -> PathBuf {
    super::record::sound_dir(app, "Generated")
}
fn copy(from: &Path, to: &Path) -> Result<PathBuf> {
    pn_base::output::Output::clone_of(to, from, pn_base::Taken::Number)?.commit()
}
/// A folder of its own for files that belong together.
fn folder(app: &App, name: &str) -> Result<PathBuf> {
    let d = dir(app);
    pn_base::ground::folder(&d)?;
    let f = (1..10_000).map(|n| d.join(format!("{} {n:02}", clean(name)))).find(|p| !p.exists()).context("no free name")?;
    pn_base::ground::folder(&f)?;
    Ok(f)
}
/// What was made and is not used.
fn put_aside(app: &App, files: &[PathBuf], name: &str) -> Result<PathBuf> {
    let d = folder(app, &format!("{} (not used)", clean(name)))?;
    for f in files {
        copy(f, &d.join(f.file_name().context("no name")?))?;
    }
    Ok(d)
}
/// The files lie beside the project, as a medium of it.
fn taken(app: &App, p: &Plan, files: &[PathBuf], name: &str) -> Result<MediaItem> {
    if let (Of::Picture { rate, media, .. }, true) = (&p.of, files.len() > 1 || PICTURES.contains(&ext(&files[0]).as_str())) {
        let d = folder(app, name)?;
        let mut first = None;
        for (i, f) in files.iter().enumerate() {
            let x = copy(f, &d.join(format!("{}_{:04}.{}", clean(name), i + 1, ext(f))))?;
            first.get_or_insert(x);
        }
        let first = first.context("no file")?;
        let run = if files.len() > 1 { Pictures::Run { first: 1, frames: files.len() as u32, rate: Some(*rate), shape: (0, 0) } } else { Pictures::One };
        let mut m = pn_engine::import::item_as(&first, Decode { pictures: run, rate: Some(*rate), ..Default::default() })?;
        (m.name, m.path) = (clean(name), m.path);
        of_the_recording(app, *media, &mut m);
        return Ok(m);
    }
    let d = dir(app);
    pn_base::ground::folder(&d)?;
    let to = (1..10_000).map(|n| d.join(format!("{} {n:02}.{}", clean(name), ext(&files[0])))).find(|f| !f.exists()).context("no free name")?;
    let path = copy(&files[0], &to)?;
    let mut m = pn_engine::import::item(&path)?;
    m.name = file_stem(&path.to_string_lossy()).to_string();
    if let Of::Picture { media, .. } = p.of {
        of_the_recording(app, media, &mut m)
    }
    Ok(m)
}
/// What goes on from a recording is read as that is: its colours are of the same kind.
fn of_the_recording(app: &App, media: Id, m: &mut MediaItem) {
    if let Some(r) = app.project().media.get(&media) {
        m.color_space_override = match (r.color_space_override.as_str(), r.info.color_space.as_str()) {
            ("", "") => "rec709".into(),
            ("", s) => s.into(),
            (s, _) => s.into(),
        };
        (m.exposure, m.pipeline) = (r.exposure, r.pipeline.clone());
    }
}
/// Into the bin Generated; with `at` or `track` onto the timeline that was asked for, wherever the person is by now (`Onto`).
fn place(app: &App, a: &Args, m: MediaItem, onto: Option<Onto>) -> Result<Value> {
    let sound = !m.info.has_video();
    let (o, info) = app.mutate(a, "Generate", |p| {
        let b = bin(p, "Generated");
        let media = p.add_media(MediaItem { bin: b, ..m.clone() });
        let Some(Onto { seq, at, track }) = onto else { return Ok(json!({"media": mid(media)})) };
        let long = if m.info.is_still() { Time::SECOND * 5 } else { m.info.duration };
        let kind = if sound { TrackKind::Audio } else { TrackKind::Video };
        // (over nothing: above what is there. Each of its sounds goes onto a track of its own that has nothing there, beside its picture as alone)
        let sounds = m.info.audio.len();
        let (to, beside) = {
            let q = p.seq(seq).context("the timeline that it was asked for is not there any more")?;
            if let Some(t) = track {
                ensure!(q.track(t).is_some_and(|t| t.kind == kind), "track: {} is asked for", if sound { "an audio track" } else { "a video track" })
            }
            let free = |t: &Track| !t.locked && t.clips.iter().all(|x| x.end() <= at || x.start >= at + long);
            // (the first of so many tracks in a row that are free: those that are not there yet are)
            let run = |l: &[TrackRef], n: usize| (0..l.len()).find(|i| l[*i..(*i + n).min(l.len())].iter().all(|t| free(t))).map(|i| l[i].id);
            let to = match track {
                Some(t) => Some(t),
                None if sound => run(&q.audio, sounds.max(1)),
                None => run(&q.video, 1),
            };
            (to, (!sound && sounds > 0).then(|| run(&q.audio, sounds)))
        };
        let to = match to {
            Some(t) => t,
            None => ed::add_track(p, seq, kind, None, "")?,
        };
        let beside = match beside {
            Some(Some(t)) => Some(t),
            Some(None) => Some(ed::add_track(p, seq, TrackKind::Audio, None, "")?),
            None => None,
        };
        let src = ed::SourceSpec { media, want_video: !sound, want_audio: true, ..Default::default() };
        let (v, au) = if sound { (None, Some(to)) } else { (Some(to), beside) };
        let placed = ed::place(p, seq, &src, ed::PlaceMode::Overwrite, at, v, au, None)?;
        let q = p.seq(seq).context("timeline")?;
        let clips: Vec<String> = placed.video.iter().chain(&placed.audio).map(|i| cid(*i)).collect();
        Ok(json!({"media": mid(media), "clips": clips, "track": q.track_label(to), "at": at.secs()}))
    })?;
    Ok(with(info, o))
}
/// The clip shows the recording with what was made before or after it, in its place, at the same frames, with all that was done to it: its edge can be pulled into what was
/// made, and a transition has it. A picture becomes a multicam clip of one angle, which is graded where the recording is (`AngleGrade::Replace`; a compound clip is graded in
/// the output space, where much of a log recording is gone), a sound a compound clip.
fn extend(app: &App, a: &Args, pl: &Plan, m: MediaItem) -> Result<Value> {
    let (seq, clip, media, tail, before) = match pl.of {
        Of::Picture { seq, clip, media, tail, inner, .. } | Of::Sound { seq, clip, media, tail, inner, .. } => (seq, clip, media, tail, inner),
        Of::New { .. } => bail!("nothing to go on from"),
    };
    let ((inner, frames, held, made), info) = app.mutate(a, "Extend clip", |p| {
        let b = bin(p, "Generated");
        let made = p.add_media(MediaItem { bin: b, ..m.clone() });
        let k = p.seq(seq).and_then(|s| s.clip(clip).cloned()).context("the clip is gone")?;
        if let Some(inner) = before {
            ensure!(k.sequence == inner && extended(p, &k).is_some(), "the clip shows something else by now");
            let (long, frames) = match pl.of {
                Of::Picture { rate, frames, .. } => (rate.from_frame(frames), frames),
                Of::Sound { frames, .. } => (Time::from_secs(frames as f64 / RATE as f64), frames),
                Of::New { .. } => bail!("nothing to go on from"),
            };
            further(p, inner, made, long, tail)?;
            return Ok((inner, frames, held(p, seq, clip, tail)?, made));
        }
        ensure!(k.kind == ClipKind::Media && k.media == media, "the clip shows something else by now");
        let r = p.media.get(&media).cloned().context("its media is gone")?;
        let name = format!("{} extended", k.name);
        let (inner, shift, frames) = match pl.of {
            Of::Picture { rate, size, frames, .. } => {
                let q = ed::new_sequence(p, &name, rate, size.0, size.1, 1, 0)?;
                let t = p.seq(q).context("timeline")?.video[0].id;
                let long = rate.from_frame(frames);
                let v = r.info.video.get(k.stream as usize).context("picture")?;
                let all = rate.from_frame(if v.frames > 0 { v.frames } else { rate.to_frame(r.info.duration) });
                let (own, new) = if tail { (Time::ZERO, all) } else { (long, Time::ZERO) };
                let src = ed::SourceSpec { media, src_in: Some(Time::ZERO), src_out: Some(all), want_audio: false, video_stream: k.stream, ..Default::default() };
                let x = ed::place(p, q, &src, ed::PlaceMode::Overwrite, own, Some(t), None, None)?;
                // (how the clip read its recording is how that is read in here)
                p.clip_mut(q, *x.video.first().context("nothing was placed")?)?.input = k.input.clone();
                let (from, to) = joining(p, made, long, tail);
                let src = ed::SourceSpec { media: made, src_in: Some(from), src_out: Some(to), want_audio: false, ..Default::default() };
                ed::place(p, q, &src, ed::PlaceMode::Overwrite, new, Some(t), None, None)?;
                (q, if tail { Time::ZERO } else { long }, frames)
            }
            Of::Sound { frames, stream, .. } => {
                let rate = p.seq(seq).context("timeline")?.rate;
                let q = ed::new_sequence(p, &name, rate, 64, 64, 0, 1)?;
                let t = p.seq(q).context("timeline")?.audio[0].id;
                let long = Time::from_secs(frames as f64 / RATE as f64);
                let (own, new) = if tail { (Time::ZERO, r.info.duration) } else { (long, Time::ZERO) };
                let src = ed::SourceSpec { media, want_video: false, sound_streams: Some(vec![stream]), ..Default::default() };
                let x = ed::place(p, q, &src, ed::PlaceMode::Overwrite, own, None, Some(t), None)?;
                let c = p.clip_mut(q, *x.audio.first().context("nothing was placed")?)?;
                (c.channel_mode, c.channel_order) = (k.channel_mode, k.channel_order.clone());
                let (from, to) = joining(p, made, long, tail);
                let src = ed::SourceSpec { media: made, src_in: Some(from), src_out: Some(to), want_video: false, ..Default::default() };
                ed::place(p, q, &src, ed::PlaceMode::Overwrite, new, None, Some(t), None)?;
                (q, if tail { Time::ZERO } else { long }, frames)
            }
            Of::New { .. } => bail!("nothing to go on from"),
        };
        let picture = matches!(pl.of, Of::Picture { .. });
        let q = p.seq_mut(inner)?;
        (q.bin, q.multicam) = (b, picture);
        let c = p.clip_mut(seq, clip)?;
        (c.kind, c.sequence, c.media, c.stream) = (if picture { ClipKind::Multicam } else { ClipKind::Compound }, inner, 0, 0);
        (c.angle, c.angle_grade) = (0, if picture { AngleGrade::Replace } else { AngleGrade::Over });
        c.input = Default::default();
        (c.channel_mode, c.channel_order) = (0, vec![]);
        c.src_in = c.src_in + shift;
        Ok((inner, frames, held(p, seq, clip, tail)?, made))
    })?;
    let o = json!({"clip": cid(clip), "media": mid(made), "timeline": format!("timeline:{inner}"), "edge": if tail { "tail" } else { "head" }, "frames": frames,
        "note": format!("the clip is as it was; its edge can be pulled into what was made, and a transition there has it.{held} Undo takes it back")});
    Ok(with(info, o))
}
/// What is linked to a clip goes with its edge; where that has nothing more the edge would stay where it is: said.
fn held(p: &Project, seq: Id, clip: Id, tail: bool) -> Result<String> {
    let q = p.seq(seq).context("timeline")?;
    let held: Vec<String> = ed::expand_linked(q, &[clip]).into_iter().filter(|i| *i != clip).filter_map(|i| q.clip(i)).filter(|c| (if tail { ed::handle_tail(p, c) } else { ed::handle_head(p, c) }) < q.rate.from_frame(1)).map(|c| cid(c.id)).collect();
    Ok(if held.is_empty() { String::new() } else { format!(" {} is linked to it and has no more: pull without it (trim linked=false), or extend it too.", held.join(", ")) })
}
/// A clip that was extended is extended further, or at its other end: what was made comes onto the timeline that it shows. Before its beginning all of that begins later, and so do
/// the clips that show it: each is as it was.
fn further(p: &mut Project, inner: Id, made: Id, long: Time, tail: bool) -> Result<()> {
    let s = p.seq(inner).context("timeline")?;
    let (picture, end, t) = (!s.video.is_empty(), s.duration(), s.tracks().next().context("track")?.id);
    if !tail {
        for t in p.seq_mut(inner)?.tracks_mut() {
            Arc::make_mut(t).clips.iter_mut().for_each(|c| Arc::make_mut(c).start += long)
        }
        let later = |c: &ClipRef| c.sequence == inner && matches!(c.kind, ClipKind::Multicam | ClipKind::Compound);
        for id in p.sequences.keys().copied().collect::<Vec<_>>() {
            if !p.seq(id).is_some_and(|s| s.tracks().any(|t| t.clips.iter().any(later))) {
                continue;
            }
            for t in p.seq_mut(id)?.tracks_mut().filter(|t| t.clips.iter().any(later)) {
                for c in Arc::make_mut(t).clips.iter_mut().filter(|c| later(c)) {
                    let c = Arc::make_mut(c);
                    c.src_in += long;
                    c.remap.iter_mut().for_each(|r| r.src += long)
                }
            }
        }
    }
    let (from, to) = joining(p, made, long, tail);
    let src = ed::SourceSpec { media: made, src_in: Some(from), src_out: Some(to), want_video: picture, want_audio: !picture, ..Default::default() };
    ed::place(p, inner, &src, ed::PlaceMode::Overwrite, if tail { end } else { Time::ZERO }, picture.then_some(t), (!picture).then_some(t), None)?;
    Ok(())
}
/// Of what was made, the part that joins the recording: its beginning after the recording's end, its end before the recording's beginning. A movie or a sound may be
/// longer than was asked for: before a clip, its first frames would meet the recording with a jump.
fn joining(p: &Project, made: Id, long: Time, tail: bool) -> (Time, Time) {
    if tail {
        return (Time::ZERO, long);
    }
    let end = p.media.get(&made).map_or(long, |m| match m.info.video.first().filter(|_| !m.info.is_still()) {
        Some(v) => v.rate.from_frame(if v.frames > 0 { v.frames } else { v.rate.to_frame_round(m.info.duration) }),
        None => m.info.duration,
    });
    let from = (end - long).max(Time::ZERO);
    (from, from + long)
}
