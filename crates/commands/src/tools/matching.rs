//! One clip of sound made like another: spectrum, loudness, and what is heard in the pauses (`audio_process op=match`). All that it sets are ordinary effects and the
//! volume of the clip.
use super::produce::only_clips;
use super::*;
use pn_audio::analysis::tone::{self, Tone};
use pn_audio::fx::NoiseProfile;
use pn_audio::{Mixer, RenderOpts};
use pn_engine::loudness;

const KINDS: [&str; 3] = ["eq", "level", "room"];
/// Effects that this makes: a second match takes the place of the first.
const MADE: [&str; 2] = ["match_eq", "room_tone"];
const RATE: u32 = 48000;

/// The sound of a range, both sides, with everything on it.
fn sound(app: &App, c: &Ctx, mix: &(ProjectRef, SequenceRef), range: (Time, Time)) -> Result<Vec<f32>> {
    let (a, b) = (range.0.to_scale(RATE as i64), range.1.to_scale(RATE as i64));
    ensure!(b - a <= RATE as i64 * 600, "longer than ten minutes; a part of it is enough");
    ensure!(b > a, "the range is empty");
    let (mut m, o) = (Mixer::new(RATE), RenderOpts { meters: false, ..RenderOpts::offline() });
    let mut out = vec![0f32; (b - a) as usize * 2];
    for (i, x) in out.chunks_mut(RATE as usize * 2).enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        m.render(&mix.0, &mix.1, a + i as i64 * RATE as i64, x, &*app.engine.sound.assets, &o);
        if let Some(e) = m.take_fault() {
            bail!("cannot read the sound of {e}")
        }
    }
    Ok(out)
}
fn lufs(app: &App, c: &Ctx, mix: &(ProjectRef, SequenceRef), range: (Time, Time)) -> Result<f64> {
    let m = loudness::measure(&app.engine.sound.assets, &mix.0, &mix.1, range, &|_| {}, &|| (c.cancelled)())?.measure;
    ensure!(m.loudness.integrated > -70.0, "it is silent");
    Ok(m.loudness.integrated as f64)
}
/// What is matched to: a clip as it sounds, or a medium.
struct Model {
    tone: Tone,
    lufs: f64,
    name: String,
}
fn model(app: &App, c: &Ctx, a: &Args, p: &ProjectRef, seq: &SequenceRef) -> Result<Model> {
    let r = a.need("ref")?;
    let (mix, range, name) = match r.strip_prefix("media:") {
        Some(id) => {
            let id = parse_id(id).with_context(|| format!("bad media id in '{r}'"))?;
            let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
            ensure!(!m.offline, "'{}' is offline; relink it", m.name);
            ensure!(!m.info.audio.is_empty(), "'{}' has no sound", m.name);
            let (p, s) = super::audio::alone(p, id)?;
            let range = (Time::ZERO, s.duration());
            ((p, s), range, m.name.clone())
        }
        None => {
            let id = parse_id(r.strip_prefix("clip:").unwrap_or(r)).with_context(|| format!("ref is a clip of sound (clip:12) or a medium (media:7), not '{r}'"))?;
            let k = seq.clip(id).with_context(|| format!("no clip:{id} in this timeline"))?;
            ensure!(seq.find(id).is_some_and(|f| f.0.kind == TrackKind::Audio), "clip:{id} is not sound; give the clip on the audio track");
            (only_clips(p, seq, &[id])?, (k.start, k.end()), k.name.clone())
        }
    };
    let x = sound(app, c, &mix, range)?;
    let tone = tone::describe(&x, RATE).with_context(|| format!("'{name}' is too short to be matched to (170 ms at least)"))?;
    Ok(Model { tone, lufs: lufs(app, c, &mix, range)?, name })
}
/// Power that has to be added to one profile to come to another, per band; none: there is nothing to add.
fn missing(is: Option<&NoiseProfile>, want: &NoiseProfile, gain_db: f32) -> Option<NoiseProfile> {
    let pw = |db: f32| 10f32.powf(db / 10.0);
    let mut any = false;
    let db = std::array::from_fn(|i| {
        let d = pw(want.db[i]) - is.map_or(0.0, |p| pw(p.db[i]));
        // (less than half a decibel of what is wanted is nothing)
        if d > 0.1 * pw(want.db[i]) {
            any = true;
            10.0 * d.max(1e-17).log10() - gain_db
        } else {
            -170.0
        }
    });
    any.then_some(NoiseProfile { db })
}
fn mean(p: &NoiseProfile) -> f32 {
    // where rooms are heard: 100 Hz to 8 kHz
    let v = &p.db[15..54];
    v.iter().sum::<f32>() / v.len() as f32
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let (p, seq) = (app.project(), app.seq(a)?);
    let ids = a.need_clips("clips", app, &seq)?;
    let mut kinds = a.strings("kinds");
    if kinds.is_empty() {
        ensure!(a.get("kinds").is_none(), "kinds is empty: {}", KINDS.join(", "));
        kinds = KINDS.map(String::from).to_vec();
    }
    for k in &kinds {
        ensure!(KINDS.contains(&&**k), "kinds: '{k}' is none of {}", KINDS.join(", "));
    }
    // how much of each, 0 to 1
    let all = a.f64("amount").unwrap_or(100.0);
    let own = a.get("amounts").and_then(|v| v.as_object());
    for k in own.into_iter().flat_map(|o| o.keys()) {
        ensure!(KINDS.contains(&&**k), "amounts: '{k}' is none of {}", KINDS.join(", "));
    }
    let amount = |k: &str| -> Result<f64> {
        if !kinds.iter().any(|x| x == k) {
            return Ok(0.0);
        }
        let v = match own.and_then(|o| o.get(k)) {
            Some(v) => v.as_f64().with_context(|| format!("amounts: {k} is a number from 0 to 100"))?,
            None => all,
        };
        ensure!((0.0..=100.0).contains(&v), "amounts: {k} is from 0 to 100, not {v}");
        Ok(v / 100.0)
    };
    let (eq, level, room) = (amount("eq")?, amount("level")?, amount("room")?);
    let want = model(app, c, a, &p, &seq)?;
    let ca = schemas::clip_audio();
    let top = ca.def("volume").context("volume")?.max;
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let (mut made, mut done, mut skipped) = (vec![], vec![], vec![]);
    for (i, id) in ids.iter().enumerate() {
        let k = seq.clip(*id).context("clip")?;
        let mut go = || -> Result<(Vec<Effect>, Option<f32>, Value)> {
            ensure!(!(c.cancelled)(), "cancelled");
            let (t, _, _) = seq.find(*id).context("clip")?;
            ensure!(t.kind == TrackKind::Audio, "it is not sound; give the clip on the audio track");
            ensure!(!t.locked, "track {} is locked", seq.track_label(t.id));
            let range = (k.start, k.end());
            // as it would be with these effects and this volume
            let with = |fx: &[Effect], volume: Option<f32>| -> Result<(ProjectRef, SequenceRef)> {
                let mut q = (*p).clone();
                let x = q.clip_mut(seq.id, *id)?;
                x.afx = fx.to_vec();
                if let Some(v) = volume {
                    x.audio.set_f(ca, "volume", v)?
                }
                let s = q.seq(seq.id).cloned().context("timeline")?;
                only_clips(&q, &s, &[*id])
            };
            let mut fx: Vec<Effect> = k.afx.iter().filter(|e| !MADE.contains(&&*e.kind)).cloned().collect();
            let plain = with(&fx, None)?;
            let is = tone::describe(&sound(app, c, &plain, range)?, RATE).context("it is too short to be matched (170 ms at least)")?;
            let before = lufs(app, c, &plain, range)?;
            let mut o = json!({"clip": cid(*id), "name": k.name});
            // a pause that is noisier than the other's: its noise goes first
            if room > 0.0
                && let (Some((_, n)), Some((_, r))) = (&is.rest, &want.tone.rest)
            {
                let over = (mean(n) - before as f32) - (mean(r) - want.lufs as f32);
                if over > 3.0 {
                    let mut e = Effect::new(0, "noise_reduction");
                    let s = schemas::audio_fx("noise_reduction").context("effect")?;
                    e.params.set_f(s, "reduction", (over as f64 * room).min(24.0) as f32)?;
                    e.params.set_f(s, "adaptive", 0.0)?;
                    e.params.set_text("profile", &n.to_text());
                    o["noise_reduced_db"] = json!(round((over as f64 * room).min(24.0)));
                    fx.insert(0, e);
                }
            }
            if eq > 0.0 {
                let from = if fx.len() == k.afx.len() { is.clone() } else { tone::describe(&sound(app, c, &with(&fx, None)?, range)?, RATE).context("too short")? };
                let curve = tone::curve(&from.bands, &want.tone.bands);
                let mut e = Effect::new(0, "match_eq");
                let s = schemas::audio_fx("match_eq").context("effect")?;
                e.params.set_text("curve", &tone::curve_text(&curve));
                e.params.set_f(s, "amount", (eq * 100.0) as f32)?;
                fx.push(e);
            }
            let now = lufs(app, c, &with(&fx, None)?, range)?;
            let mut volume = None;
            let mut gain = 0.0f64;
            if level > 0.0 {
                if k.audio.animated("volume") {
                    o["level_left"] = json!("its volume has keyframes");
                } else {
                    let was = k.audio.float(ca, "volume", Time::ZERO);
                    let asked = was as f64 + (want.lufs - now) * level;
                    let v = asked.clamp(-60.0, top as f64) as f32;
                    let short = asked - v as f64;
                    if short.abs() > 0.05 {
                        // (E-3: what is cut off at the end of a fader is said)
                        o["level_short_db"] = json!(round(short));
                        crate::value::warn(format!("'{}' ({}) stays {:.1} LU too {}: its volume ends at {:+.0} dB", k.name, cid(*id), short.abs(), if short > 0.0 { "soft" } else { "loud" }, v))
                    }
                    gain = (v - was) as f64;
                    volume = Some(v);
                }
            }
            if room > 0.0 {
                match &want.tone.rest {
                    None => o["room_left"] = json!(format!("'{}' has no pauses in which its room could be heard", want.name)),
                    Some((_, r)) => {
                        let there = tone::describe(&sound(app, c, &with(&fx, volume)?, range)?, RATE).and_then(|t| t.rest).map(|r| r.1);
                        // (the volume of the clip comes behind its effects)
                        let v = volume.unwrap_or_else(|| k.audio.float(ca, "volume", Time::ZERO));
                        if let Some(m) = missing(there.as_ref(), r, v) {
                            let mut e = Effect::new(0, "room_tone");
                            let s = schemas::audio_fx("room_tone").context("effect")?;
                            e.params.set_text("profile", &m.to_text());
                            e.params.set_f(s, "amount", (room * 100.0) as f32)?;
                            fx.push(e);
                        }
                    }
                }
            }
            // what came of it
            let mix = with(&fx, volume)?;
            let after = tone::describe(&sound(app, c, &mix, range)?, RATE).context("too short")?;
            o["spectrum_apart_db"] = json!([round(tone::distance(&is.bands, &want.tone.bands) as f64), round(tone::distance(&after.bands, &want.tone.bands) as f64)]);
            o["lufs"] = json!([round(before), round(lufs(app, c, &mix, range)?)]);
            if let (Some(a), Some(b), Some(r)) = (&is.rest, &after.rest, &want.tone.rest) {
                o["pauses_apart_db"] = json!([round(tone::apart(&a.0, &r.0) as f64), round(tone::apart(&b.0, &r.0) as f64)]);
            }
            o["volume_db"] = json!(round(gain));
            o["effects"] = json!(fx.iter().filter(|e| e.id == 0).map(|e| e.kind.as_str()).collect::<Vec<_>>());
            Ok((fx, volume, o))
        };
        match go() {
            Ok((fx, v, o)) => {
                made.push((*id, fx, v));
                done.push(o);
            }
            Err(e) => skipped.push(json!({"clip": cid(*id), "name": k.name, "reason": format!("{e:#}")})),
        }
        (c.progress)((i + 1) as f64 / ids.len() as f64, "listening");
    }
    ensure!(!made.is_empty(), "none of the clips can be matched: {}", skipped.first().map_or("", |s| s["reason"].as_str().unwrap_or("")));
    let ((), info) = app.mutate(a, "Match sound", |p| {
        for (id, fx, v) in &made {
            let fx: Vec<Effect> = fx.iter().map(|e| Effect { id: if e.id == 0 { p.new_id() } else { e.id }, ..e.clone() }).collect();
            let x = p.clip_mut(seq.id, *id)?;
            x.afx = fx;
            if let Some(v) = v {
                x.audio.set_f(ca, "volume", *v)?
            }
        }
        Ok(())
    })?;
    Ok(with(info, json!({"ref": want.name, "ref_lufs": round(want.lufs), "kinds": kinds, "clips": done, "skipped": skipped})).into())
}
