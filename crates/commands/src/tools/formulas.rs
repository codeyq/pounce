//! Formulas of parameters: `keyframe op=expression | modifier | measure | midi`, and what `link` shares with them. A formula is one text; modifiers are its parts
//! behind `|` (`pn_model::expr`).
use super::comp::{eval, given_at, slot};
use super::produce::cancel;
use super::params::{Target, with_sets};
use super::*;
use pn_audio::Assets;
use pn_model::expr::{ArgKind, Expr, MODS, Mod, Ref, Stage, Stages, Val, Who};
use pn_model::heard::{self, Heard};
use pn_model::links::{self, Owner};
use pn_model::score::Score;

pub(super) fn shown(v: &Val) -> Value {
    match v {
        Val::Num(x, 1) => json!(x[0]),
        Val::Num(x, n) => json!(x[..*n].to_vec()),
        Val::Text(t) => json!(t),
    }
}
/// Tracks by their labels: they are kept by their numbers.
pub(super) fn named(text: &str, seq: &Sequence) -> Result<String> {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(i) = rest.find('@') {
        let (head, tail) = rest.split_at(i + 1);
        out.push_str(head);
        let n = tail.find(|c: char| !(c.is_ascii_alphanumeric() || c == ':')).unwrap_or(tail.len());
        let word = tail[..n].strip_prefix("track:").unwrap_or(&tail[..n]);
        if is_track_label(word) {
            out.push_str(&format!("track:{}", track_of(&json!(word), seq)?))
        } else {
            out.push_str(&tail[..n])
        }
        rest = &tail[n..]
    }
    Ok(out + rest)
}
/// What a formula of `o` listens to.
fn listens(p: &Project, seq: &Sequence, o: Owner, refs: &[Ref]) -> Vec<heard::Source> {
    let own = || -> Vec<heard::Source> {
        match o {
            Owner::Clip(c) | Owner::Own(c) | Owner::Node(c, _) => vec![heard::Source::Clip(c)],
            Owner::Fx(f) => seq.video.iter().flat_map(|t| &t.clips).filter(|c| c.fx.iter().any(|x| x.id == f)).map(|c| heard::Source::Clip(c.id)).collect(),
            Owner::Comp(c, _) => p.comp_users(c).into_iter().filter(|u| u.0 == seq.id).map(|u| heard::Source::Clip(u.1)).collect(),
        }
    };
    refs.iter()
        .filter(|r| r.is_signal())
        .flat_map(|r| match r.who {
            Who::Track(t) => vec![heard::Source::Track(t)],
            Who::Timeline => vec![heard::Source::Timeline],
            Who::Clip(c) => vec![heard::Source::Clip(c)],
            Who::OwnClip => own(),
            _ => vec![],
        })
        .collect()
}
/// Recordings of a source that nobody has measured.
fn unmeasured(p: &Project, seq: &Sequence, of: heard::Source, deep: u32, out: &mut Vec<(Id, u32)>) -> Result<()> {
    for c in heard::clips(seq, of, None).map_err(|e| anyhow!("{e}"))? {
        if heard::unmeasured(p, c) && !out.contains(&(c.media, c.stream)) {
            out.push((c.media, c.stream))
        }
        if let Some(s) = p.seq(c.sequence).filter(|_| c.is_nested() && deep < 8) {
            unmeasured(p, s, heard::Source::Timeline, deep + 1, out)?
        }
    }
    Ok(())
}
/// Levels and beats of recordings. Those that cannot be read are said, with why.
fn measure(app: &App, c: &Ctx, p: &Project, list: &[(Id, u32)]) -> Result<(Vec<(Id, Heard)>, Vec<Value>)> {
    const RATE: u32 = 48_000;
    let (mut out, mut no) = (vec![], vec![]);
    for (i, (id, stream)) in list.iter().enumerate() {
        (c.progress)(i as f64 / list.len() as f64, "listening");
        let Some(m) = p.media.get(id) else { continue };
        let one = || -> Result<Heard> {
            ensure!(!m.offline, "it is offline");
            let x = app.engine.sound.assets.get(m, *stream, RATE).context("its sound cannot be read")?;
            x.wait_ready(x.frames())?;
            let ch = x.channels().max(1) as usize;
            ensure!(x.frames() < RATE as i64 * 86_400, "it is longer than a day");
            // (a second at a time: the levels of an hour are small, its sound is not)
            let mut h = Heard { stream: *stream, fingerprint: m.info.fingerprint, ..Default::default() };
            let mut buf = vec![0.0f32; RATE as usize * ch];
            let mut at = 0;
            while at < x.frames() {
                cancel(c)?;
                let n = (x.frames() - at).min(RATE as i64) as usize;
                x.read(at, &mut buf[..n * ch]);
                let parts: Vec<Vec<f32>> = (0..ch).map(|k| buf[..n * ch].iter().skip(k).step_by(ch).copied().collect()).collect();
                h.levels.extend(Heard::of(&parts.iter().map(|v| &v[..]).collect::<Vec<_>>(), RATE).levels);
                at += n as i64
            }
            if x.frames() < RATE as i64 * 3600 {
                let mono = pn_audio::analysis::read_mono(&*x, 0, x.frames() as usize)?;
                if let Some(g) = pn_audio::analysis::rhythm::beats(&mono, RATE) {
                    h.beats = g.beats.iter().zip(&g.bar).map(|(b, k)| (Time::from_scale(*b, RATE as i64), *k)).filter(|b| b.0.0 >= 0).collect();
                    h.beats.dedup_by_key(|b| b.0)
                }
            }
            Ok(h)
        };
        match one() {
            Ok(h) => out.push((*id, h)),
            Err(e) => {
                cancel(c)?;
                no.push(json!({"media": mid(*id), "name": m.name, "reason": format!("{e:#}")}))
            }
        }
    }
    Ok((out, no))
}
fn keep(p: &mut Project, list: &[(Id, Heard)]) -> Result<()> {
    for (id, h) in list {
        let m = p.media_mut(*id)?;
        m.measured.retain(|o| o.stream != h.stream);
        m.measured.push(Arc::new(h.clone()))
    }
    Ok(())
}
fn told(list: &[(Id, Heard)], p: &Project) -> Vec<Value> {
    let name = |id: &Id| p.media.get(id).map(|m| m.name.clone());
    list.iter().map(|(id, h)| json!({"media": mid(*id), "name": name(id), "seconds": h.levels.len() as f64 / heard::RATE as f64, "beats": h.beats.len()})).collect()
}
pub(super) struct Put {
    pub value: Val,
    pub info: Option<Value>,
    pub measured: Vec<Value>,
    pub unheard: Vec<Value>,
}
/// A parameter is made by a formula from now on (`check`: only what that would make). What it listens to is measured, in the same step.
pub(super) fn put(app: &App, c: &Ctx, a: &Args, seq: &Sequence, at: &Place, text: &str, label: &str, check: bool) -> Result<Put> {
    put_with(app, c, a, seq, at, text, label, check, None)
}
type Place = (Owner, String, Target);
#[allow(clippy::too_many_arguments)]
fn put_with(app: &App, c: &Ctx, a: &Args, seq: &Sequence, (o, param, t): &Place, text: &str, label: &str, check: bool, score: Option<&Score>) -> Result<Put> {
    let p = app.project();
    let at = given_at(app, a, seq)?.unwrap_or(app.playhead(seq));
    crate::applies::check(&p, seq, t, param)?;
    let text = named(text, seq)?;
    let e = Expr::new(text.trim());
    let mut need = vec![];
    for s in listens(&p, seq, *o, e.refs()) {
        unmeasured(&p, seq, s, 0, &mut need)?
    }
    let (heard, unheard) = measure(app, c, &p, &need)?;
    let write = |p: &mut Project| -> Result<()> {
        let mut done = false;
        keep(p, &heard)?;
        if let Some(s) = score {
            ensure!(p.new_id() == s.id, "the project was changed meanwhile: once more");
            Arc::make_mut(&mut p.scores).push(s.clone())
        }
        with_sets(p, seq.id, t, |ps, s| {
            if s.def(param).is_some() && !done {
                links::linkable(s)?;
                ps.set_link(s, param, &text)?;
                done = true
            }
            Ok(())
        })?;
        ensure!(done, "{} has no parameter '{param}'", o.address());
        if let Some(c) = links::circles(p).first() {
            bail!("{c}")
        }
        tidy(p);
        Ok(())
    };
    let mut draft = (*p).clone();
    write(&mut draft)?;
    let q = draft.seq(seq.id).cloned().unwrap_or_default();
    let ev = eval(&draft, &q, *o, at);
    let value = ev.value(*o, param, at).map(|v| ev.shown(*o, param, v)).map_err(|e| anyhow!("{e}"))?;
    let problems: Vec<String> = ev.problems();
    // (what cannot be listened to now is said; the formula stands and hears it when it is there)
    if unheard.is_empty() {
        ensure!(problems.is_empty(), "{}", problems.join("; "))
    }
    let info = if check { None } else { Some(app.mutate(a, label, |p| write(p))?.1) };
    Ok(Put { value, info, measured: told(&heard, &p), unheard })
}
impl Put {
    pub(super) fn json(self) -> Value {
        let mut o = with(self.info.unwrap_or_else(|| json!({})), json!({"value": shown(&self.value)}));
        if !self.measured.is_empty() {
            o["measured"] = json!(self.measured)
        }
        if !self.unheard.is_empty() {
            o["not_heard"] = json!(self.unheard)
        }
        o
    }
}
/// The formula of a parameter as it stands.
fn standing(p: &Project, seq: Id, t: &Target, param: &str) -> Result<Option<Arc<Expr>>> {
    let (mut known, mut e) = (false, None);
    with_sets(&mut p.clone(), seq, t, |ps, s| {
        if s.def(param).is_some() && !known {
            known = true;
            e = ps.link(param).cloned()
        }
        Ok(())
    })?;
    ensure!(known, "there is no parameter '{param}'");
    Ok(e)
}
fn stage_json(i: usize, s: &Stage) -> Value {
    let args: serde_json::Map<String, Value> = s.args.iter().map(|(k, t)| (s.def().params[*k].id.to_string(), t.parse::<f64>().map_or_else(|_| json!(t), |x| json!(x)))).collect();
    json!({"index": i, "type": s.def().id, "params": args})
}
fn state(app: &App, a: &Args, seq: &Sequence, s: &Place) -> Result<Value> {
    let p = app.project();
    let at = given_at(app, a, seq)?.unwrap_or(app.playhead(seq));
    let e = standing(&p, seq.id, &s.2, &s.1)?;
    let mut o = json!({"param": format!("{}.{}", s.0.address(), s.1), "expression": e.as_ref().map(|e| e.text.to_string())});
    if let Some(e) = e {
        let st = e.stages();
        o["base"] = json!(st.base);
        o["modifiers"] = json!(st.mods.iter().enumerate().map(|(i, m)| stage_json(i, m)).collect::<Vec<_>>());
        let ev = eval(&p, seq, s.0, at);
        let mut problems: Vec<String> = e.error().into_iter().map(String::from).collect();
        match ev.value(s.0, &s.1, at) {
            Ok(v) => o["value"] = shown(&ev.shown(s.0, &s.1, v)),
            Err(w) => problems.push(w),
        }
        problems.extend(ev.problems());
        if !problems.is_empty() {
            o["problems"] = json!(problems)
        }
    }
    Ok(o)
}
/// The address of `target`, with `param` where it names none itself.
fn place(app: &App, seq: &Sequence, a: &Args) -> Result<Place> {
    let t = a.need("target")?;
    let (_, inside, _) = super::params::split_param(t);
    match (a.str("param"), inside) {
        (Some(p), None) => slot(app, seq, &format!("{t}.{p}")),
        (Some(p), Some(q)) if p != q => bail!("target names {q} and param {p}"),
        _ => slot(app, seq, t),
    }
}
pub(super) fn expression(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let s = place(app, &seq, a)?;
    let said = a.get("expr");
    if a.bool("remove") == Some(true) {
        ensure!(said.is_none(), "remove takes the expression away: give expr, or remove");
        return remove(app, a, &seq, &s).map(Out::from);
    }
    match said {
        None => Ok(state(app, a, &seq, &s)?.into()),
        Some(Value::String(t)) => Ok(put(app, c, a, &seq, &s, t, "Expression", a.bool("check") == Some(true))?.json().into()),
        Some(x) => bail!("expr is a text, not {x}"),
    }
}
/// Notes that no formula plays any more are gone.
fn tidy(p: &mut Project) {
    if p.scores.is_empty() {
        return;
    }
    let played: Vec<Id> = links::all(p).iter().flat_map(|x| x.3.refs().iter().filter_map(|r| if let Who::Score(i) = r.who { Some(i) } else { None }).collect::<Vec<_>>()).collect();
    if p.scores.iter().any(|s| !played.contains(&s.id)) {
        Arc::make_mut(&mut p.scores).retain(|s| played.contains(&s.id))
    }
}
fn read_score(app: &App, path: &str) -> Result<Score> {
    let path = abs_path(path);
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = pn_base::bounded::read(&path, pn_model::score::MAX_BYTES).with_context(|| format!("cannot read {}", path.display()))?;
    let s = Score::read(&name, &bytes).with_context(|| format!("{} cannot be read", path.display()))?;
    ensure!(!s.notes.is_empty() || !s.controls.is_empty(), "{} has no notes and no controllers", path.display());
    // one that the project has already is played again
    let p = app.project();
    if let Some(o) = p.scores.iter().find(|o| o.notes == s.notes && o.controls == s.controls) {
        return Ok(o.clone());
    }
    Ok(Score { id: p.next_id.max(1), ..s })
}
fn remove(app: &App, a: &Args, seq: &Sequence, (o, param, t): &Place) -> Result<Value> {
    ensure!(a.bool("check") != Some(true), "check asks what a formula would make: there is none to ask about");
    let ((), info) = app.mutate(a, "Remove expression", |p| {
        let mut done = false;
        with_sets(p, seq.id, t, |ps, s| {
            done |= s.def(param).is_some() && ps.unlink(param);
            Ok(())
        })?;
        ensure!(done, "{}.{param} has no expression", o.address());
        tidy(p);
        Ok(())
    })?;
    Ok(info)
}
fn kind(d: &Mod) -> Value {
    let args: Vec<Value> = d
        .params
        .iter()
        .map(|x| match x.kind {
            ArgKind::Number => {
                let mut o = json!({"id": x.id, "default": x.def, "range": x.range});
                if !x.unit.is_empty() {
                    o["unit"] = json!(x.unit)
                }
                o
            }
            k => json!({"id": x.id, "needed": x.need, "is": match k { ArgKind::Param => "a parameter: @clip:12.position", ArgKind::Sound => "@clip, @clip:12, @A1 or @timeline", _ => "@midi:4, or file: a MIDI file" }}),
        })
        .collect();
    json!({"type": d.id, "does": d.does, "params": args})
}
/// Arguments of a modifier as they are written: numbers, texts of the language, null for the default.
fn arguments(seq: &Sequence, s: &mut Stage, v: &Value) -> Result<()> {
    let d = s.def();
    let m = v.as_object().context("params: {\"amount\": 10, ...}")?;
    for (k, x) in m {
        let i = d.params.iter().position(|p| p.id == k).with_context(|| format!("{} has no '{k}'; it has {}", d.id, d.params.iter().map(|p| p.id).collect::<Vec<_>>().join(", ")))?;
        let p = &d.params[i];
        let text = match x {
            Value::Null => None,
            Value::Number(x) if p.kind == ArgKind::Number => {
                let x = x.as_f64().unwrap_or(0.0);
                ensure!(x >= p.range[0] && x <= p.range[1], "{}: {k} is {} to {}", d.id, p.range[0], p.range[1]);
                Some(format!("{x}"))
            }
            Value::Array(l) if p.kind == ArgKind::Number => {
                let l: Vec<String> = l.iter().map(|x| x.as_f64().map(|x| format!("{x}")).context("numbers are needed")).collect::<Result<_>>()?;
                Some(format!("vec({})", l.join(", ")))
            }
            Value::String(t) if p.kind == ArgKind::Number => Some(t.trim().to_string()),
            Value::String(t) => {
                // (an address with or without its sign)
                let t = t.trim();
                Some(if t.starts_with('@') { t.to_string() } else { format!("@{t}") })
            }
            x => bail!("{}: {k} cannot be {x}", d.id),
        };
        s.set(i, text.map(|t| named(&t, seq)).transpose()?)
    }
    Ok(())
}
pub(super) fn modifier(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let (given, index, gone) = (a.str("type"), a.get("index").and_then(Value::as_u64).map(|i| i as usize), a.bool("remove") == Some(true));
    if given.is_none() && index.is_none() && !gone {
        let kinds: Vec<Value> = MODS.iter().map(kind).collect();
        if a.get("target").is_none() {
            return Ok(json!({"kinds": kinds}).into());
        }
        let seq = app.seq(a)?;
        let s = place(app, &seq, a)?;
        return Ok(with(state(app, a, &seq, &s)?, json!({"kinds": kinds})).into());
    }
    let seq = app.seq(a)?;
    let s = place(app, &seq, a)?;
    let old = standing(&app.project(), seq.id, &s.2, &s.1)?;
    if let Some(w) = old.as_ref().and_then(|e| e.error()) {
        bail!("a formula that is wrong has no modifiers to change: {w}")
    }
    let mut st = old.as_ref().map_or(Stages { base: "value".into(), mods: vec![] }, |e| e.stages());
    let there = st.mods.len();
    let of = |i: usize| -> Result<usize> {
        ensure!(i < there, "there is no modifier {i}: {}.{} has {}", s.0.address(), s.1, if there == 0 { "no modifiers".to_string() } else { format!("modifiers 0 to {}", there - 1) });
        Ok(i)
    };
    let mut values = a.get("params").cloned().unwrap_or_else(|| json!({}));
    let (label, at) = match (given, index, gone) {
        (_, None, true) => bail!("index says which one is taken away"),
        (_, Some(i), true) => {
            st.mods.remove(of(i)?);
            ("Remove modifier", None)
        }
        (None, Some(i), false) => ("Modifier", Some(of(i)?)),
        (Some(k), i, false) => {
            let kind = MODS.iter().position(|m| m.id == k).with_context(|| format!("there is no modifier '{k}'; there are {}", MODS.iter().map(|m| m.id).collect::<Vec<_>>().join(", ")))?;
            let i = i.unwrap_or(there);
            ensure!(i <= there, "index is 0 to {there}");
            st.mods.insert(i, Stage { kind, args: vec![] });
            ("Add modifier", Some(i))
        }
        (None, None, false) => unreachable!("read above"),
    };
    // a MIDI file that is named is read into the project
    let file = match (at, a.str("file")) {
        (Some(i), Some(path)) => {
            ensure!(st.mods[i].def().id == "midi", "file is of midi, not of {}", st.mods[i].def().id);
            Some(read_score(app, path)?)
        }
        (None, Some(_)) => bail!("file is of a midi modifier that is added or changed"),
        _ => None,
    };
    if let Some(i) = at {
        if let Some(s) = &file {
            ensure!(values.is_object(), "params: {{\"amount\": 10, ...}}");
            values["source"] = json!(format!("@midi:{}", s.id))
        }
        arguments(&seq, &mut st.mods[i], &values)?;
        let d = st.mods[i].def();
        // what nothing else could be meant by
        for (k, p) in d.params.iter().enumerate() {
            if p.need && st.mods[i].arg(k).is_none() {
                match p.kind {
                    ArgKind::Sound => st.mods[i].set(k, Some("@timeline".into())),
                    ArgKind::Score => {
                        let l = &app.project().scores;
                        ensure!(l.len() == 1, "{}: source is needed: {}", d.id, if l.is_empty() { "file, a MIDI file".to_string() } else { l.iter().map(|s| format!("@midi:{} {}", s.id, s.name)).collect::<Vec<_>>().join(", ") });
                        st.mods[i].set(k, Some(format!("@midi:{}", l[0].id)))
                    }
                    _ => bail!("{}: {} is needed: a parameter, e.g. @clip:12.position", d.id, p.id),
                }
            }
        }
        if d.id == "beat" && st.mods[i].arg(0).is_none() && st.mods[i].arg(5).is_none() {
            st.mods[i].set(0, Some("@timeline".into()))
        }
    }
    let seat = at.map(|i| json!({"index": i}));
    if st.mods.is_empty() && st.base == "value" {
        return Ok(remove(app, a, &seq, &s)?.into());
    }
    let text = st.text();
    let new = file.as_ref().filter(|f| !app.project().scores.iter().any(|s| s.id == f.id));
    let o = put_with(app, c, a, &seq, &s, &text, label, a.bool("check") == Some(true), new)?.json();
    let o = with(o, json!({"expression": text, "modifiers": st.mods.iter().enumerate().map(|(i, m)| stage_json(i, m)).collect::<Vec<_>>()}));
    Ok(match seat {
        Some(s) => with(o, s),
        None => o,
    }
    .into())
}
/// Levels and beats of what formulas of the timeline listen to (or of a clip, a track, the timeline), where nobody has measured them.
pub(super) fn measured(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let mut need = vec![];
    match a.str("target") {
        Some(t) => {
            let of = match super::params::resolve(app, &seq, t)? {
                Target::Clip(c) => heard::Source::Clip(c),
                Target::Track(t) => heard::Source::Track(t),
                Target::Timeline(_) | Target::Master => heard::Source::Timeline,
                _ => bail!("{t} is nothing that is heard: give a clip, a sound track or timeline"),
            };
            unmeasured(&p, &seq, of, 0, &mut need)?
        }
        None => {
            for (sid, o, _, e) in links::all(&p) {
                let s = p.seq(sid).unwrap_or(&seq);
                for of in listens(&p, s, o, e.refs()) {
                    // (one whose source is gone says so itself)
                    let _ = unmeasured(&p, s, of, 0, &mut need);
                }
            }
        }
    }
    let (heard, unheard) = measure(app, c, &p, &need)?;
    let o = json!({"measured": told(&heard, &p), "not_heard": unheard});
    if heard.is_empty() {
        return Ok(o.into());
    }
    let ((), info) = app.mutate(a, "Measure sound", |p| keep(p, &heard))?;
    Ok(with(info, o).into())
}
