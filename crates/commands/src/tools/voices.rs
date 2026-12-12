//! Speech made of text, a voice turned into another, and the word of the people whose voices they are (aud-voice-tools): audio_process op=voices, tts,
//! convert, consent, consent_remove. The voices of macOS speak into memory, never to a loudspeaker; voices that people gave are packages of the catalog of
//! networks (`model`), each with its licence and whose voice it is. A voice that is a real person's speaks only where the project has their word. What
//! comes of it is a recording of its own, a clip of the timeline, one step of undo; the credentials say that a model made or changed a voice.
use super::produce::{bin, free_wav, unmade};
use super::*;
use pn_audio::Assets;
use pn_base::Taken;
use pn_model::decisions::{ACTS, after_all, deciding, same_person};
use pn_model::edit as ed;
use pn_model::voice_words::{self, Said, Voice};
use pn_speech::apple::voices::{self as system, Way};
use pn_speech::made;
use pn_vision::forms;
use pn_vision::nets::{self, For, Package};

/// What a recording that was said keeps of how it was made, among the fields of its media item: so it is made again, and the person sees it.
pub const KEPT: [&str; 4] = ["speech_text", "speech_voice", "speech_speed", "speech_pitch"];
/// Settings: percent of the voice's own speed, semitones.
pub const SPEED: (f64, f64) = (50.0, 200.0);
pub const PITCH: f64 = 12.0;
/// What is taken of a recording on either side of what a clip uses, when its voice is changed: trims stay possible.
const HANDLE: f64 = 1.0;
/// Samples a second of what is changed.
const RATE: u32 = 48000;

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "voices" => Ok(voices(app).into()),
        "tts" => tts(app, c, a),
        "convert" => convert(app, c, a),
        "consent" => consent(app, c, a),
        _ => consent_remove(app, c, a),
    }
}

// ------------------------------------------------------------------ voices
/// Whose voice a package is; None: nobody's.
fn person(p: &Package) -> Option<&str> {
    p.manifest.form.person.as_deref().map(str::trim).filter(|s| !s.is_empty())
}
/// The record by which a voice may be used, or why not, with what to do. The person's last word on this Mac counts first, in whatever film, copy or version
/// (`pn_model::voice_words`: a no holds everywhere); where this Mac has none about it, the record of the film that was written down last (a no after a yes is
/// a no, also where work came home with an older yes: `pn_model::decisions::deciding`).
fn may_use(p: &Project, k: &Package) -> Result<Option<Consent>> {
    let id = &k.manifest.id;
    let v = Voice { who: person(k).unwrap_or(""), id, made_of: &k.manifest.sha256 };
    let word = voice_words::decides(&p.uuid, &v)?;
    let found = person(k).and_then(|who| deciding(&p.consents, |c| same_person(&c.who, who) && (c.voice.is_empty() || c.voice == *id)));
    if let Some(w) = word {
        // (another name of it, or none, is no other voice)
        let who = if person(k).is_some_and(|x| same_person(x, &w.who)) { w.who.clone() } else { format!("{} (the same voice as that of {})", person(k).unwrap_or("nobody"), w.who) };
        let what = if w.film == p.uuid { format!("{}, for {}", w.when, w.purpose) } else { w.when.clone() };
        match w.said {
            Said::Yes => return Ok(Some(found.filter(|c| c.agreed).cloned().unwrap_or_else(|| Consent { who: w.who, agreed: true, when: w.when, purpose: w.purpose, voice: w.voice, ..Default::default() }))),
            Said::No => bail!("{id} is the voice of {who}, who did not agree ({what}): it is not used in any project on this Mac, until the person at it writes down that they agree. Nothing was made"),
            Said::TakenBack => bail!("{id} is the voice of {who}, a real person, whose word was taken back on this Mac: it speaks again when the person at this Mac writes down that they agree ({WRITE}). Nothing was made"),
        }
    }
    let Some(who) = person(k) else { return Ok(None) };
    match found {
        Some(c) if c.agreed => Ok(Some(c.clone())),
        Some(c) => bail!("{id} is the voice of {who}, who did not agree ({}, for {}): it is not used. Nothing was made", c.when, c.purpose),
        None => bail!(
            "{id} is the voice of {who}, a real person: it speaks only where the project has their word: who, that they agreed, when and what for. The person at this Mac writes it down ({WRITE}, or audio_process op=consent who=\"{who}\" agreed=true when=YYYY-MM-DD for=\"…\"). Nothing was made"
        ),
    }
}
const WRITE: &str = "Audio › Voice consents… in the window";
fn told(app: &App, k: &Package) -> Value {
    let m = &k.manifest;
    let mut o = json!({"id": m.id, "name": m.name.en, "kind": k.is_for.id(), "language": m.form.language, "licence": m.licence, "by": m.by});
    match person(k) {
        None => o["voice_of"] = json!("nobody: a made voice"),
        Some(who) => {
            o["voice_of"] = json!(who);
            o["consent"] = match may_use(&app.project(), k) {
                Ok(Some(c)) if c.id == 0 => json!(format!("{who} agreed on {} for {} (written down on this Mac)", c.when, c.purpose)),
                Ok(Some(c)) => json!(format!("{who} agreed on {} for {} (consent {})", c.when, c.purpose, c.id)),
                Ok(None) => Value::Null,
                Err(e) => json!(format!("{e:#}")),
            };
        }
    }
    o
}
fn consent_json(c: &Consent) -> Value {
    json!({"id": c.id, "who": c.who, "agreed": c.agreed, "when": c.when, "for": c.purpose, "voice": c.voice, "written_by": c.written_by, "written": c.written})
}
fn voices(app: &App) -> Value {
    let own: Vec<Value> = system::list().into_iter().map(|v| json!({"id": v.id, "name": v.name, "language": v.language, "quality": v.quality, "kind": "system"})).collect();
    let given: Vec<Value> = [For::Speech, For::Voice].into_iter().flat_map(nets::given_ids).map(|k| told(app, &k)).collect();
    let p = app.project();
    let mut o = json!({"system": own, "given": given, "consents": p.consents.iter().map(consent_json).collect::<Vec<_>>(), "on_this_mac": on_this_mac(&p),
        "note": "system voices say text (op=tts); given voices of kind speech say text, of kind voice change one (op=convert). A voice of a real person needs their word in the project (op=consent); a no holds in every project on this Mac (on_this_mac). Nothing is downloaded: model(op=install) brings a package"});
    if let Err(e) = voice_words::words() {
        o["warning"] = json!(format!("{e:#}"))
    }
    o
}
/// What the person at this Mac said last about the people of whom the project has records, or whose voices are on this Mac, and that is no yes.
fn on_this_mac(p: &Project) -> Vec<Value> {
    let Ok(all) = voice_words::words() else { return vec![] };
    let given: Vec<String> = [For::Speech, For::Voice].into_iter().flat_map(nets::given_ids).filter_map(|k| person(&k).map(str::to_string)).collect();
    let mut seen: Vec<(&str, &str)> = vec![];
    let mut out = vec![];
    for w in all.iter().rev() {
        let of = |x: &str| same_person(x, &w.who);
        if seen.iter().any(|s| of(s.0) && s.1 == w.voice) || !(p.consents.iter().any(|c| of(&c.who)) || given.iter().any(|g| of(g))) {
            continue;
        }
        seen.push((&w.who, &w.voice));
        if w.said != Said::Yes {
            out.push(json!({"who": w.who, "said": w.said, "when": w.when, "voice": w.voice}))
        }
    }
    out
}

// ------------------------------------------------------------------ speech
/// A voice that is asked for: a package of a voice that speaks, or one of the system.
enum Speaker {
    Given(Box<Package>),
    System(system::Voice),
}
fn speaker(id: &str) -> Result<Speaker> {
    if let Some(k) = nets::given_ids(For::Speech).into_iter().find(|k| k.manifest.id == id) {
        return Ok(Speaker::Given(Box::new(k)));
    }
    if nets::given_ids(For::Voice).iter().any(|k| k.manifest.id == id) {
        bail!("{id} is a voice that another one is turned into, it says no text: audio_process op=convert clips voice={id}")
    }
    let all = system::list();
    all.iter().find(|v| v.id == id || v.name == id).cloned().map(Speaker::System).with_context(|| {
        format!("there is no voice {id} on this Mac; audio_process op=voices lists them ({} of the system, and those that were given: model op=install). Nothing was made", all.len())
    })
}
/// The less, the more a voice sounds like somebody: those that were fetched, those that macOS comes with, those that read screens out, those that are jokes.
fn natural(v: &system::Voice) -> u8 {
    match (v.quality.as_str(), v.id.as_str()) {
        ("premium", _) => 0,
        ("enhanced", _) => 1,
        (_, id) if id.contains(".voice.") && !id.contains("synthesis") => 2,
        (_, id) if id.contains("siri") => 2,
        (_, id) if id.contains("eloquence") => 3,
        _ => 4,
    }
}
/// The voice of the system that speaks the language of the person, where none is named.
fn first_voice() -> Result<String> {
    let all = system::list();
    // (English first: the language of the interface is the person's, not of what they say)
    let rank = |v: &system::Voice| (!v.language.starts_with("en"), natural(v), v.id.clone());
    all.iter().min_by_key(|v| rank(v)).map(|v| v.id.clone()).context("this Mac has no voices of the system; name one that was given (voice=…)")
}
/// The best voice of the system for a language ("zh").
pub(super) fn voice_for(language: &str) -> Result<String> {
    let all = system::list();
    let usual = match language {
        "zh" => "zh-CN",
        "ja" => "ja-JP",
        "ko" => "ko-KR",
        _ => "en-US",
    };
    let rank = |v: &system::Voice| (natural(v), v.language != usual, v.id.clone());
    all.iter().filter(|v| v.language.starts_with(language)).min_by_key(|v| rank(v)).map(|v| v.id.clone()).map_or_else(first_voice, Ok)
}
/// What is said, as samples, and who said it (for the credentials).
pub(super) fn say(app: &App, c: &Ctx, text: &str, voice: &str, speed: f64, pitch: f64) -> Result<(made::Spoken, String)> {
    let cancelled = || (c.cancelled)();
    match speaker(voice)? {
        Speaker::System(v) => {
            let s = system::say(text, &v.id, Way { speed: (speed / 100.0) as f32, pitch: 2f32.powf(pitch as f32 / 12.0) }, &cancelled)?;
            Ok((made::Spoken { rate: s.rate, samples: s.samples, unsaid: vec![] }, format!("macOS (speech synthesis, {})", v.name)))
        }
        Speaker::Given(k) => {
            may_use(&app.project(), &k)?;
            let f = &k.manifest.form;
            let samples = forms::floats(&k.numbers);
            let s = made::of_units(text, &made::Units { rate: f.rate, units: &f.units, lengths: &f.lengths, samples: &samples });
            ensure!(!s.samples.is_empty(), "the voice {} has no sound for any letter of the text{}; nothing was made", k.manifest.id, if f.language.is_empty() { String::new() } else { format!(" (it speaks {})", f.language) });
            let x = made::faster(&s.samples, s.rate, speed / 100.0);
            let x = made::pitched(&x, s.rate, pitch as f32, true)?;
            Ok((made::Spoken { samples: x, ..s }, format!("{} (voice network)", k.manifest.name.en)))
        }
    }
}
/// Writes it, and makes a media item of it.
pub(super) fn recording(app: &App, sub: &str, name: &str, rate: u32, x: &[f32]) -> Result<MediaItem> {
    let path = free_wav(&super::record::sound_dir(app, sub), name)?;
    let mut w = pn_audio::offline::WavWriter::create(&path, rate, 1, 32, Taken::Number)?;
    w.write(x)?;
    let (_, path) = w.finish()?;
    let mut m = pn_engine::import::item(&path).map_err(|e| unmade(&[path.to_string_lossy().into_owned()], e))?;
    m.name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(m)
}
fn tts(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    // made again: what the clip was said with, where nothing else is given
    let again = match a.str("clip") {
        Some(_) => {
            let id = *a.need_clips("clip", app, &seq)?.first().context("clip")?;
            let (t, _, k) = seq.find(id).context("clip")?;
            let m = p.media.get(&k.media).filter(|m| k.kind == ClipKind::Media && !m.fields.get(KEPT[0]).is_none_or(|t| t.is_empty())).with_context(|| format!("'{}' was not said from a text: nothing is kept to say it again", k.name))?;
            ensure!(!t.locked, "track {} is locked: '{}' stays as it is", seq.track_label(t.id), k.name);
            Some((id, m.fields.clone()))
        }
        None => None,
    };
    let kept = |i: usize| again.as_ref().and_then(|x| x.1.get(KEPT[i]).cloned());
    let text = a.str("text").map(str::to_string).or_else(|| kept(0)).context("text: what is said")?;
    ensure!(!text.trim().is_empty(), "text: there is nothing to say");
    ensure!(text.chars().count() <= system::MOST, "text: {} letters; at most {} are said at once", text.chars().count(), system::MOST);
    let voice = match a.str("voice").map(str::to_string).or_else(|| kept(1)) {
        Some(v) => v,
        None => first_voice()?,
    };
    let speed = a.f64("speed").or_else(|| kept(2).and_then(|s| s.parse().ok())).unwrap_or(100.0);
    let pitch = a.f64("pitch").or_else(|| kept(3).and_then(|s| s.parse().ok())).unwrap_or(0.0);
    ensure!((SPEED.0..=SPEED.1).contains(&speed), "speed: {speed} %; {} to {} % of the voice's own", SPEED.0, SPEED.1);
    ensure!(pitch.abs() <= PITCH, "pitch: {pitch} semitones; at most {PITCH} either way");
    let (mut s, by) = say(app, c, &text, &voice, speed, pitch)?;
    // whole frames of the timeline, so that nothing of what is said is cut off where the clip ends: silence to the end of its last frame
    let r = seq.rate;
    let frames = (s.samples.len() as f64 / s.rate as f64 * r.num as f64 / r.den as f64 - 1e-9).ceil().max(1.0) as i64;
    let whole = (r.from_frame(frames).secs() * s.rate as f64).ceil() as usize;
    s.samples.resize(whole.max(s.samples.len()), 0.0);
    let words: String = text.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
    let mut m = recording(app, "Speech", &format!("Speech {}", words.chars().take(40).collect::<String>()), s.rate, &s.samples)?;
    for (k, v) in KEPT.iter().zip([text.clone(), voice.clone(), format!("{speed}"), format!("{pitch}")]) {
        m.fields.insert(k.to_string(), v);
    }
    let file = m.path.clone();
    // (as long as its file says, to the sample)
    let long = Some(m.info.duration).filter(|d| d.0 > 0).unwrap_or_else(|| Time::from_secs(s.samples.len() as f64 / s.rate as f64));
    let at = match a.time("at", app, &seq)? {
        Some(t) => t,
        None => again.as_ref().and_then(|x| seq.find(x.0)).map_or(app.playhead(&seq), |x| x.2.start),
    };
    let track = a.get("track").map(|v| crate::args::track_of(v, &seq)).transpose()?;
    let done = pn_model::by_ai::with(Some((&by, "speech")), || {
        app.mutate(a, if again.is_some() { "Say again" } else { "Speak text" }, |p| {
            let b = bin(p, "Speech");
            let media = p.add_media(MediaItem { bin: b, ..m.clone() });
            if let Some((id, _)) = &again {
                let k = p.clip_mut(seq.id, *id)?;
                let was = k.media;
                (k.media, k.stream, k.src_in, k.speed, k.reverse, k.remap) = (media, 0, Time::ZERO, 1.0, false, vec![]);
                k.dur = r.snap_down(long);
                // (it stays where it is, and does not reach over the clip after it)
                let (tid, start) = p.seq(seq.id).and_then(|s| s.find(*id)).map(|x| (x.0.id, x.2.start)).context("clip")?;
                let next = p.seq(seq.id).and_then(|s| s.track(tid)).and_then(|t| t.clips.iter().filter(|x| x.id != *id && x.start >= start).map(|x| x.start).min());
                let k = p.clip_mut(seq.id, *id)?;
                let long = r.snap_down(long);
                if let Some(n) = next.filter(|n| *n < start + long) {
                    k.dur = n - start
                }
                return Ok(json!({"clip": cid(*id), "media": mid(media), "was": mid(was), "seconds": k.dur.secs(), "cut": next.is_some_and(|n| n < start + long)}));
            }
            let free = |t: &Track| !t.locked && t.clips.iter().all(|x| x.end() <= at || x.start >= at + long);
            let to = match track {
                Some(t) => t,
                None => match p.seq(seq.id).context("timeline")?.audio.iter().find(|t| free(t)) {
                    Some(t) => t.id,
                    None => ed::add_track(p, seq.id, TrackKind::Audio, None, "")?,
                },
            };
            let src = ed::SourceSpec { media, want_video: false, ..Default::default() };
            let placed = ed::place(p, seq.id, &src, ed::PlaceMode::Overwrite, at, None, Some(to), None)?;
            let id = *placed.audio.first().context("nothing was placed")?;
            let s = p.seq(seq.id).context("timeline")?;
            Ok(json!({"clip": cid(id), "media": mid(media), "track": s.track_label(to), "at": at.secs(), "seconds": long.secs()}))
        })
    });
    let (mut o, info) = done.map_err(|e| unmade(&[file.clone()], e))?;
    o["voice"] = json!(voice);
    o["by"] = json!(by);
    if !s.unsaid.is_empty() {
        o["unsaid"] = json!(s.unsaid.iter().collect::<String>());
        value::warn(format!("the voice has no sound for {}: they are left out", s.unsaid.iter().map(|c| format!("'{c}'")).collect::<Vec<_>>().join(", ")))
    }
    o["note"] = json!("the text, the voice and the settings are kept with its media item: audio_process op=tts clip=… says it again, with what is given in place of them; undo takes it back");
    Ok(with(info, o).into())
}

// ------------------------------------------------------------------ another voice
fn convert(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let ids = a.need_clips("clips", app, &seq)?;
    let id = a.need("voice")?;
    let pkg = nets::given_for(For::Voice, id).map_err(|e| {
        if nets::given_ids(For::Speech).iter().any(|k| k.manifest.id == id) || system::list().iter().any(|v| v.id == id) {
            anyhow!("{id} is a voice that says text, it changes none: a voice of kind voice is needed (audio_process op=voices)")
        } else {
            e
        }
    })?;
    let p = app.project();
    may_use(&p, &pkg)?;
    let f = &pkg.manifest.form;
    let numbers = forms::floats(&pkg.numbers);
    let b = f.bands as usize;
    let voice = made::Voice { bands: b, matrix: &numbers[..b * b], added: &numbers[b * b..], semitones: f.semitones };
    let mut made = vec![];
    for (n, id) in ids.iter().enumerate() {
        let (t, _, k) = seq.find(*id).with_context(|| format!("{} is not on the timeline", cid(*id)))?;
        ensure!(t.kind == TrackKind::Audio, "'{}' is not sound; give the clip on the audio track", k.name);
        ensure!(!t.locked, "track {} is locked: '{}' stays as it is; nothing was changed", seq.track_label(t.id), k.name);
        ensure!(k.kind == ClipKind::Media && !k.freeze, "'{}' has no recording of a voice", k.name);
        let m = p.media.get(&k.media).with_context(|| format!("'{}': its media is gone", k.name))?;
        ensure!(!m.offline, "'{}' is offline; relink it", m.name);
        let asset = app.engine.sound.assets.get(m, k.stream, RATE).with_context(|| format!("cannot read the sound of {}", m.name))?;
        let (x, y) = k.source_range();
        let (h0, h1) = (x.secs().min(HANDLE), HANDLE);
        let from = (x.secs() - h0) * RATE as f64;
        let n_frames = (((y.secs() + h1).min(asset.frames() as f64 / RATE as f64) - (x.secs() - h0)) * RATE as f64).max(1.0) as usize;
        asset.wait_until(from as i64 + n_frames as i64, &|| (c.cancelled)()).with_context(|| format!("cannot read the sound of {}", m.name))?;
        let ch = asset.channels().max(1) as usize;
        let mut inter = vec![0.0f32; n_frames * ch];
        asset.read(from as i64, &mut inter);
        let mono: Vec<f32> = inter.chunks_exact(ch).map(|s| s.iter().sum::<f32>() / ch as f32).collect();
        (c.progress)(n as f64 / ids.len() as f64, "changing voices");
        let y = made::convert(&mono, RATE, &voice, &|| (c.cancelled)()).map_err(|e| unmade(&files(&made), e))?;
        let r = recording(app, "Voices", &format!("{} as {}", k.name, pkg.manifest.name.en), RATE, &y).map_err(|e| unmade(&files(&made), e));
        made.push((*id, r?, Time::from_secs(h0)));
    }
    let by = format!("{} (voice network)", pkg.manifest.name.en);
    let done = pn_model::by_ai::with(Some((&by, "voice_converted")), || {
        app.mutate(a, "Change voice", |p| {
            let bn = bin(p, "Voices");
            let mut out = vec![];
            for (id, m, head) in &made {
                let media = p.add_media(MediaItem { bin: bn, ..m.clone() });
                let k = p.clip_mut(seq.id, *id)?;
                let was = k.media;
                // (the same moment of the voice: the new recording begins a handle before what the clip used)
                let (x, _) = k.source_range();
                let shift = x - *head;
                (k.media, k.stream, k.channel_mode, k.channel_order) = (media, 0, 0, vec![]);
                k.src_in = k.src_in - shift;
                out.push(json!({"clip": cid(*id), "media": mid(media), "was": mid(was), "path": m.path}));
            }
            Ok(out)
        })
    });
    let (out, info) = done.map_err(|e| unmade(&files(&made), e))?;
    let mut o = json!({"changed": out, "voice": pkg.manifest.id, "by": by, "note": "the clips play the voice that they were turned into; undo brings their recordings back"});
    if let Some(who) = person(&pkg) {
        o["voice_of"] = json!(who)
    }
    Ok(with(info, o).into())
}
fn files(made: &[(Id, MediaItem, Time)]) -> Vec<String> {
    made.iter().map(|m| m.1.path.clone()).collect()
}

// ------------------------------------------------------------------ the word of people
/// Only the person at this Mac writes down or takes back what another person said: an agent cannot vouch for it.
fn by_the_person(app: &App, c: &Ctx, what: &str) -> Result<()> {
    ensure!(
        crate::doors::person(app, c),
        "the word of a person whose voice is used is written down and taken back by the person at this Mac only (Audio › Voice consents… in the window): an agent cannot say that somebody agreed. Nothing was {what}"
    );
    Ok(())
}
/// Days since 1970-01-01 of a day of the Gregorian calendar (the arithmetic of days of the proleptic calendar, ISO 8601), or none.
fn day(s: &str) -> Option<i64> {
    let v: Vec<&str> = s.trim().split('-').collect();
    let [y, m, d] = v[..] else { return None };
    let (y, m, d): (i64, i64, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1900..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > days[(m - 1) as usize] {
        return None;
    }
    // (years from March on, so that the leap day is the last of a year)
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    Some(365 * y + y / 4 - y / 100 + y / 400 + (153 * (m - 3) + 2) / 5 + d - 719_469)
}
fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
fn consent(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    by_the_person(app, c, "written down")?;
    let who = a.need("who")?.trim().to_string();
    ensure!(!who.is_empty() && who.chars().count() <= 200 && !who.chars().any(char::is_control), "who: the name of the person whose voice it is, at most 200 letters");
    let agreed = a.bool("agreed").context("agreed: true where they agreed, false where they did not (that is kept too)")?;
    let when = a.need("when")?.trim().to_string();
    let today = (now() + sys::zone_offset(now())) / 86400;
    let d = day(&when).with_context(|| format!("when: '{when}' is no day; as 2026-12-06"))?;
    ensure!(d <= today, "when: {when} is after today; a word is written down once it was given");
    let purpose = a.need("for")?.trim().to_string();
    ensure!(!purpose.is_empty() && purpose.chars().count() <= 500, "for: what they agreed to (the work, the use), at most 500 letters");
    let voice = a.str("voice").unwrap_or("").trim().to_string();
    let written_by = if c.actor.is_empty() { "person".to_string() } else { c.actor.to_string() };
    // (what the voices are made of that it is about, as they are on this Mac)
    let made_of: Vec<String> = [For::Speech, For::Voice].into_iter().flat_map(nets::given_ids).filter(|k| if voice.is_empty() { person(k).is_some_and(|w| same_person(w, &who)) } else { k.manifest.id == voice }).map(|k| k.manifest.sha256).collect();
    let dry = app.rehearsing(a);
    voice_words::words()?;
    let ((id, rec), info) = app.mutate(a, ACTS[0], |p| {
        let id = p.new_id();
        let rec = Consent { id, who: who.clone(), agreed, when: when.clone(), purpose: purpose.clone(), voice: voice.clone(), written_by: written_by.clone(), written: after_all(p, now()) };
        p.consents.push(rec.clone());
        Ok((id, rec))
    })?;
    if !dry {
        voice_words::said(&app.project(), &rec, &made_of).context("the record is in the project")?
    }
    let holds = if agreed { "may be used in this project from now on" } else { "are not used in any project on this Mac from now on, until you write down that they agree" };
    let mut o = json!({"consent": consent_json(&rec), "note": format!("voices of {who} {holds}; undo takes the record back")});
    o["id"] = json!(id);
    Ok(with(info, o).into())
}
fn consent_remove(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    by_the_person(app, c, "taken back")?;
    let id = a.f64("id").context("id: of the record (audio_process op=voices lists them)")? as Id;
    let dry = app.rehearsing(a);
    voice_words::words()?;
    let (gone, info) = app.mutate(a, ACTS[1], |p| {
        let i = p.consents.iter().position(|x| x.id == id).with_context(|| format!("there is no record {id} of consent in this project"))?;
        Ok(p.consents.remove(i))
    })?;
    if !dry {
        voice_words::taken_out(&app.project(), &gone).context("the record is out of the project")?
    }
    Ok(with(info, json!({"removed": consent_json(&gone), "note": "voices that were made with it stay as they are; new ones need a word again"})).into())
}
