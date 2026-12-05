//! Plug-ins of other makers (Audio Units, VST3): what is installed, looking at them, presets, state, notes of instruments.
use super::params::{Target, with_sets};
use super::*;
use pn_audio::{au, vst3};
use pn_model::plugins::hosted;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "audio_units", title: "Audio Units", zh: "音频单元", core: false, ro: false, destr: false, idem: true, ops: &["list", "look", "presets", "preset", "state", "window", "keep", "scan", "notes"],
            desc: "Audio Units (plug-in effects of versions 2 and 3) and VST3 plug-ins (effects and instruments), hosted in a helper process of their own. Each is a program of another maker and may open connections to the network itself (Pounce does not). op=list(text?) what is installed and what is known about it ; look(id, again?) opens one in the helper, reads its parameters and lets it process sound; a plug-in that crashes or hangs is remembered as unusable (nothing else is affected) ; presets(id) ; preset(fx, number) puts a factory preset into an effect ; state(fx?) problems of plug-ins and the method voice isolation uses ; window(fx, show=true) opens or closes the plug-in's own window on this Mac (of an effect on a track, a bus or the main output; on a clip while it plays); what is turned in it is set in the project ; keep(fx, state) what a plug-in remembers (base64) ; scan(again?) looks at the VST3 folders, which nothing does unasked (new or changed bundles, which list names in vst3_new, each in a helper; one that crashes or hangs is blocked) ; notes(fx, score) the notes that an instrument plays: those of a MIDI file of the project (@midi:4), at the times of the timeline; none: silent. A VST3 plug-in that crashes is blocked until look(again=true). Add one with fx(op=add, target, type=\"au:aufx:lpas:appl\" or \"vst3:<class id>\"); its parameters are then set, animated and shown like those of any effect. Latency is compensated; when a plug-in fails while playing, its effect passes the sound unchanged and state says so; a render fails instead.",
            schema: || obj(json!({"id": st("\"aufx:lpas:appl\", \"au:aufx:lpas:appl\" or \"vst3:<class id>\"."), "score": st("notes: @midi:4; empty: none."), "text": st("Filter by name or maker."), "again": boolean("Look even when it is known."), "fx": st("Effect id fx:88."), "number": int("Number of the factory preset."), "show": boolean("window: open (default) or close."), "state": st("keep: base64."), "timeline": tl_s()})), run }.into(),
    ]
}
fn known_json(k: &au::Known) -> Value {
    json!({"id": k.component.id, "effect": k.effect(), "name": k.component.name, "maker": k.component.maker, "usable": k.problem.is_empty(), "problem": k.problem, "latency_s": k.latency, "tail_s": k.tail, "instrument": k.instrument, "params": k.params.iter().filter(|p| p.writable).map(|p| json!({"id": format!("p{}", p.id), "name": p.name, "unit": p.unit, "min": pn_model::num(p.min), "max": pn_model::num(p.max), "default": pn_model::num(p.def), "choices": p.choices})).collect::<Vec<_>>(), "presets": k.presets.len()})
}
/// The table of a plug-in effect, looking at the plug-in first when it is new (before an effect of this type is made).
pub(crate) fn prepare(kind: &str) -> Result<()> {
    if kind == "voice_isolation" {
        // known ahead, so that playback does not have to wait for it
        if au::available() {
            let _ = au::probe(pn_audio::fx::voice::APPLE, false);
        }
        return Ok(());
    }
    if kind.starts_with(pn_model::plugins::OFX) {
        return super::openfx::prepare(kind, pn_model::plug::Kind::Effect);
    }
    if !hosted(kind) {
        return Ok(());
    }
    let k = au::probe(kind, false)?;
    ensure!(k.problem.is_empty(), "{} cannot be used: {}", k.component.name, k.problem);
    Ok(())
}
fn effect<'a>(p: &'a Project, seq: &Sequence, a: &Args) -> Result<(Id, &'a Effect)> {
    let Target::Fx(id) = resolve_fx(a)? else { bail!("fx is required (fx:88)") };
    let s = p.seq(seq.id).context("timeline")?;
    let all = s.mix_fx().chain(s.tracks().flat_map(|t| t.afx.iter().chain(t.clips.iter().flat_map(|c| c.afx.iter()))));
    Ok((id, all.into_iter().find(|e| e.id == id).with_context(|| format!("no sound effect fx:{id}"))?))
}
fn resolve_fx(a: &Args) -> Result<Target> {
    Ok(Target::Fx(a.id("fx")?))
}
/// The window of a plug-in that is open in the player.
fn window(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    use au::control;
    let seq = app.seq(a)?;
    let p = app.project();
    let (id, e) = effect(&p, &seq, a)?;
    ensure!(hosted(&e.kind), "fx:{id} is no Audio Unit or VST3 plug-in");
    if a.bool("show") == Some(false) {
        if control::shown(id) {
            control::hide(id)?
        }
        return Ok(json!({"fx": format!("fx:{id}"), "shown": false}).into());
    }
    ensure!(e.enabled, "fx:{id} is off: switch it on first");
    let k = au::probe(&e.kind, false)?;
    ensure!(k.problem.is_empty(), "{} cannot be used: {}", k.component.name, k.problem);
    let wait = |secs: u32, is: &dyn Fn() -> bool| (0..secs * 50).any(|_| { let y = is() || (c.cancelled)(); if !y { std::thread::sleep(std::time::Duration::from_millis(20)) } y }) && is();
    if !control::ready(id) {
        let was = control::failures(id);
        ensure!(app.engine.sound.open_units(&p, &seq), "there is no audio output");
        // its helper is there at once; the plug-in in it takes as long as it takes, up to what it is given to open
        wait(8, &|| control::ready(id) || control::opening(id) || control::failures(id) > was);
        wait(au::OPEN.as_secs() as u32, &|| !control::opening(id));
        ensure!(!control::opening(id), "{} of fx:{id} is still being opened; ask again when it is", k.component.name);
        ensure!(control::ready(id) || control::failures(id) == 0, "{} of fx:{id} could not be opened; op=look says more", k.component.name);
        ensure!(control::ready(id), "{} of fx:{id} is not open: one on a clip is open while the clip plays; stop what plays in another timeline", k.component.name);
    }
    control::show(id)?;
    let said = wait(8, &|| control::shown(id) || control::without(id));
    ensure!(said, "{} does not open its window", k.component.name);
    ensure!(!control::without(id), "{} has no window of its own; its parameters are set with param_set target=fx:{id}", k.component.name);
    Ok(json!({"fx": format!("fx:{id}"), "shown": true}).into())
}
fn class_json(c: &vst3::Class) -> Value {
    let k = au::known(&c.effect());
    json!({"id": c.cid, "effect": c.effect(), "name": c.name, "maker": c.vendor, "version": c.version, "instrument": c.instrument(), "known": k.is_some(), "usable": k.as_ref().map(|k| k.problem.is_empty()), "problem": k.map(|k| k.problem.clone()).filter(|p| !p.is_empty())})
}
fn blocked_json() -> Value {
    json!(vst3::blocked().into_iter().map(|(what, why)| json!({"what": what, "why": why})).collect::<Vec<_>>())
}
/// The notes that an instrument plays: those of a score of the project, as they are when it is chosen.
fn notes(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let (id, e) = effect(&p, &seq, a)?;
    ensure!(hosted(&e.kind), "fx:{id} is no Audio Unit or VST3 plug-in");
    let k = au::probe(&e.kind, false)?;
    ensure!(k.instrument, "{} of fx:{id} plays no notes: it is an effect", k.component.name);
    let score = a.str("score").unwrap_or("").trim();
    let (text, which) = if score.is_empty() {
        (String::new(), String::new())
    } else {
        let n: Id = score.strip_prefix("@midi:").unwrap_or(score).parse().ok().with_context(|| format!("score is @midi:4, not '{score}'"))?;
        let all: Vec<String> = p.scores.iter().map(|s| format!("@midi:{} {}", s.id, s.name)).collect();
        let s = p.scores.iter().find(|s| s.id == n).with_context(|| format!("there is no @midi:{n}: {}", if all.is_empty() { "the project has no MIDI file (keyframe op=modifier type=midi file=… brings one in)".to_string() } else { all.join(", ") }))?;
        (serde_json::to_string(&s.notes)?, format!("@midi:{}", s.id))
    };
    let ((), info) = app.mutate(a, "Notes of an instrument", |p| {
        with_sets(p, seq.id, &Target::Fx(id), |ps, _| {
            ps.set_text("notes", &text);
            ps.set_text("score", &which);
            Ok(())
        })
        .map(|_| ())
    })?;
    Ok(info.into())
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "list" => {
            au::load_known();
            let text = a.str("text").unwrap_or("").to_lowercase();
            let list: Vec<Value> = au::installed()
                .into_iter()
                .filter(|c| text.is_empty() || c.name.to_lowercase().contains(&text) || c.maker.to_lowercase().contains(&text) || c.id.contains(&text))
                .map(|c| {
                    let k = au::known(&c.id).filter(|k| k.component.version == c.version);
                    json!({"id": c.id, "effect": format!("au:{}", c.id), "name": c.name, "maker": c.maker, "version": c.version, "v3": c.v3, "known": k.is_some(), "usable": k.as_ref().map(|k| k.problem.is_empty()), "problem": k.map(|k| k.problem.clone()).filter(|p| !p.is_empty())})
                })
                .collect();
            vst3::load_known();
            let v: Vec<Value> = vst3::installed().iter().filter(|c| text.is_empty() || c.name.to_lowercase().contains(&text) || c.vendor.to_lowercase().contains(&text) || c.cid.to_lowercase().contains(&text)).map(class_json).collect();
            Ok(json!({"hosting": au::available(), "units": list, "hosting_vst3": vst3::available(), "vst3": v, "vst3_new": vst3::unseen(), "blocked": blocked_json()}).into())
        }
        "look" => Ok(known_json(&*au::probe(a.need("id")?, a.bool("again").unwrap_or(false))?).into()),
        "scan" => {
            let list = vst3::scan(a.bool("again").unwrap_or(false))?;
            Ok(json!({"vst3": list.iter().map(class_json).collect::<Vec<_>>(), "blocked": blocked_json(), "folders": vst3::folders()}).into())
        }
        "notes" => notes(app, a),
        "window" => window(app, c, a),
        "keep" => {
            let seq = app.seq(a)?;
            let p = app.project();
            let (id, e) = effect(&p, &seq, a)?;
            ensure!(hosted(&e.kind), "fx:{id} is no Audio Unit or VST3 plug-in");
            let state = a.need("state")?;
            ensure!(state.len() <= 32 << 20 && pn_base::base64_decode(state).is_ok(), "state is base64, at most 32 MB");
            let ((), info) = app.mutate(a, "Plug-in settings", |p| {
                with_sets(p, seq.id, &Target::Fx(id), |ps, _| {
                    ps.set_text("state", state);
                    Ok(())
                })
                .map(|_| ())
            })?;
            Ok(info.into())
        }
        "presets" => {
            let k = au::probe(a.need("id")?, false)?;
            Ok(json!({"presets": k.presets.iter().map(|(n, s)| json!({"number": n, "name": s})).collect::<Vec<_>>()}).into())
        }
        "preset" => {
            let seq = app.seq(a)?;
            let p = app.project();
            let (id, e) = effect(&p, &seq, a)?;
            ensure!(hosted(&e.kind), "fx:{id} is no Audio Unit or VST3 plug-in");
            let n = a.i64("number").context("number is required (op=presets)")? as i32;
            let state = au::preset_state(&e.kind, n)?;
            let values = au::state_values(&e.kind, &state)?;
            let ((), info) = app.mutate(a, "Plug-in preset", |p| {
                with_sets(p, seq.id, &Target::Fx(id), |ps, s| {
                    for d in s.defs.iter().filter(|d| d.id != "mix") {
                        ps.reset(d.id)
                    }
                    for v in &values {
                        let pid = format!("p{}", v.id);
                        if let Some(d) = s.def(&pid) {
                            ps.set_f(s, &pid, if d.choices.len() > 1 && d.ty == ParamType::Choice { v.value - v.min } else { v.value })?
                        }
                    }
                    ps.set_text("state", &state);
                    Ok(())
                })
                .map(|_| ())
            })?;
            Ok(info.into())
        }
        _ => {
            let mut o = json!({"hosting": au::available(), "problems": au::fx::faults(false)});
            if a.get("fx").is_some() {
                let seq = app.seq(a)?;
                let p = app.project();
                let (_, e) = effect(&p, &seq, a)?;
                if e.kind == "voice_isolation" {
                    o["method"] = json!(pn_audio::fx::voice::method(&e.params))
                } else if let Some(k) = au::known(&e.kind) {
                    o["unit"] = known_json(&k)
                }
            }
            Ok(o.into())
        }
    }
}
