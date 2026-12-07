//! Making transcripts: which media, in which language, and what is kept.
use super::*;

const RATE: u32 = 48000;

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let media = media_of(app, a)?;
    match a.op() {
        "create" => create(app, c, a, &media),
        _ => tell_apart(app, c, a, &media),
    }
}
/// Media named by ids or used by clips, each with the audio stream that is meant.
fn media_of(app: &App, a: &Args) -> Result<Vec<(Id, u32)>> {
    let p = app.project();
    let mut out: Vec<(Id, u32)> = vec![];
    for id in a.ids("ids", "media")? {
        ensure!(p.media.contains_key(&id), "no media:{id}");
        out.push((id, a.u32("stream").unwrap_or(0)))
    }
    if a.get("clips").is_some() {
        let seq = app.seq(a)?;
        for id in a.need_clips("clips", app, &seq)? {
            let Some(k) = seq.clip(id).filter(|k| k.kind == ClipKind::Media) else {
                crate::value::warn(format!("clip:{id} plays no recording and is left out"));
                continue;
            };
            // a picture clip stands for the first stream of its media
            let own = seq.audio.iter().any(|t| t.index_of(id).is_some());
            out.push((k.media, a.u32("stream").unwrap_or(if own { k.stream } else { 0 })))
        }
        ensure!(!out.is_empty(), "clips: none of them plays a recording");
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|x| seen.insert(*x));
    ensure!(!out.is_empty(), "give ids (media:7, …) or clips");
    Ok(out)
}
/// The sound of a media item as the analysis hears it: the mean of its channels.
fn sound(app: &App, m: &Arc<MediaItem>, stream: u32) -> Result<Arc<dyn AudioAsset>> {
    ensure!(!m.offline, "'{}' is offline; relink it with media_relink", m.name);
    ensure!(m.info.has_audio(), "'{}' has no sound", m.name);
    ensure!((stream as usize) < m.info.audio.len(), "'{}' has no audio stream {stream}; it has {}", m.name, m.info.audio.len());
    app.engine.sound.assets.get(m, stream, RATE).with_context(|| format!("the sound of '{}' cannot be read", m.name))
}
fn create(app: &App, c: &Ctx, a: &Args, media: &[(Id, u32)]) -> Result<Out> {
    let r = pn_speech::recogniser();
    let wish = match a.str("language").filter(|l| *l != "auto" && !l.is_empty()) {
        Some(l) => Some(Language::find(l).with_context(|| {
            format!(
                "language: '{l}' is not known; use one of {}",
                Language::all().iter().map(|l| l.id.clone()).collect::<Vec<_>>().join(", ")
            )
        })?),
        None => None,
    };
    let hints = a.strings("hints");
    let again = a.bool("again") == Some(true);
    let p = app.project();
    // everything that can be known to fail fails before the first minute is listened to
    for (id, stream) in media {
        let m = &p.media[id];
        sound(app, m, *stream)?;
        let edited = m
            .transcripts
            .iter()
            .filter(|t| t.stream == *stream && wish.as_ref().is_none_or(|w| w.id == t.language))
            .flat_map(|t| &t.words)
            .filter(|w| w.edited)
            .count();
        ensure!(again || edited == 0, "the transcript of '{}' has {edited} corrected words; again=true replaces them", m.name);
    }
    // (what macOS has not given yet is asked for now)
    let names: Vec<String> = media.iter().map(|(id, _)| p.media[id].name.clone()).collect();
    match &wish {
        Some(l) => permit::listen(app, c, &*r, &names, &|| vec![l.clone()])?,
        None => media.iter().try_for_each(|(id, stream)| permit::listen(app, c, &*r, &names, &|| candidates(&*r, &p.media[id], *stream)))?,
    }
    let total: f64 = media.iter().map(|(id, s)| p.media[id].info.audio[*s as usize].duration.secs().max(0.1)).sum();
    let mut before = 0.0;
    let mut done: Vec<(Id, u64, Transcript, f64, bool)> = vec![];
    let mut nothing = std::collections::HashMap::new();
    for (id, stream) in media {
        let m = &p.media[id];
        let asset = sound(app, m, *stream)?;
        let frames = asset.frames();
        let len = m.info.audio[*stream as usize].duration.secs().max(0.1);
        let stop = || (c.cancelled)();
        let read = |at: i64, n: usize| -> Result<Vec<f32>> {
            asset.wait_until((at + n as i64).min(frames), &stop)?;
            pn_audio::analysis::read_mono(&*asset, at, n)
        };
        let name = format!("listening to {}", m.name);
        let progress = |x: f64| (c.progress)((before + len * x) / total, &name);
        let ctl = recognise::Ctl { progress: &progress, cancelled: &stop };
        let started = std::time::Instant::now();
        let language = match &wish {
            Some(l) => l.clone(),
            None => recognise::detect(&*r, &read, frames, RATE, &candidates(&*r, m, *stream), &ctl)?,
        };
        let file = store::path(m.info.fingerprint, *stream, &language, &r.name(), &hints);
        // what is kept is of this content; without knowing it nothing is
        let known = m.info.fingerprint != 0;
        let kept = if again || !known { Default::default() } else { store::load(&file) };
        let cached = kept.to >= frames;
        let mut keep = |p: &recognise::Progress| {
            // (what was heard of another recording is not kept as of this one)
            if known && pn_media::still(std::path::Path::new(&m.path), &m.info) && let Err(e) = store::save(&file, p) {
                logw!("speech", "{e:#}")
            }
        };
        let heard = recognise::transcribe(&*r, &read, frames, RATE, &language, &hints, kept, &mut keep, &ctl)?;
        let mut t = Transcript {
            stream: *stream,
            language: language.id,
            source: if r.name().starts_with("script") { "script".into() } else { "apple".into() },
            fingerprint: m.info.fingerprint,
            speakers: vec![],
            words: recognise::words(&heard),
        };
        t.tidy();
        if t.words.is_empty() {
            nothing.insert((*id, *stream), why_nothing(&*r, &*asset, &t.language, &stop)?);
        }
        done.push((*id, m.info.fingerprint, t, started.elapsed().as_secs_f64(), cached));
        before += len
    }
    let told: Vec<Value> = done
        .iter()
        .map(|(id, _, t, took, cached)| {
            let low = t.words.iter().filter(|w| w.confidence > 0.0 && w.confidence < 0.5).count();
            let len = p.media[id].info.audio[t.stream as usize].duration.secs();
            let mut o = json!({"media": mid(*id), "name": p.media[id].name, "language": t.language, "words": t.words.len(), "unsure": low, "seconds": (len * 10.0).round() / 10.0,
                "times_realtime": (len / took.max(0.001)).round(), "from_cache": cached, "text": pn_speech::captions::plain(&timeline::of_transcript(*id, t)).chars().take(160).collect::<String>()});
            if let Some(Value::Object(why)) = nothing.get(&(*id, t.stream)) {
                o.as_object_mut().expect("an object").extend(why.clone())
            }
            let estimated = t.words.iter().filter(|w| w.estimated).count();
            if estimated > 0 {
                o["estimated_times"] = json!(estimated)
            }
            o
        })
        .collect();
    let (gone, info) = app.mutate(a, "Transcribe", |p| {
        let mut gone = vec![];
        for (id, print, t, ..) in &done {
            // the project went on meanwhile
            match p.media.get(id) {
                Some(m) if m.info.fingerprint == *print && pn_media::still(std::path::Path::new(&m.path), &m.info) => {
                    let m = p.media_mut(*id)?;
                    let old = m.transcripts.iter().position(|x| (x.stream, &x.language) == (t.stream, &t.language));
                    old.map(|i| m.transcripts.remove(i));
                    m.transcripts.insert(0, Arc::new(t.clone()))
                }
                _ => gone.push(mid(*id)),
            }
        }
        Ok(gone)
    })?;
    let mut o = with(info, json!({"transcripts": told}));
    if !gone.is_empty() {
        o["warnings"] = json!([format!("{} changed or went while it was listened to; its words are in the cache", gone.join(", "))])
    }
    Ok(o.into())
}
/// Seconds of speech that are more than a mistake of the classifier.
const SPEECH: f64 = 1.0;
/// Seconds of a recording that are listened to for it.
const LOOKED: f64 = 900.0;
/// Why a recording has no words: nobody speaks in it, or somebody does and not in that language. With what to do next.
fn why_nothing(r: &dyn pn_speech::Recogniser, a: &dyn AudioAsset, language: &str, stop: &(dyn Fn() -> bool + Sync)) -> Result<Value> {
    let parts = crate::heard::listen(a, 0.0, LOOKED, &|_| !stop());
    ensure!(!stop(), "cancelled");
    let spoken: f64 = parts.unwrap_or_default().iter().filter(|p| p.kind == crate::heard::Kind::Speech).map(|p| p.to - p.from).sum();
    if spoken < SPEECH {
        return Ok(json!({"reason": "no_speech", "say": "nobody speaks in it, as far as its sound tells: there is nothing to write down"}));
    }
    let name = |l: &Language| l.id.clone();
    let others: Vec<Language> = r.languages().into_iter().filter(|l| l.id != language).collect();
    let (here, not): (Vec<_>, Vec<_>) = others.iter().partition(|l| r.installed(l) == State::Ready);
    let (here, not): (Vec<String>, Vec<String>) = (here.into_iter().map(name).collect(), not.into_iter().filter(|l| r.installed(l) == State::NotInstalled).map(name).collect());
    let next = if here.is_empty() { "ask the person which language it is in and call transcribe(op=create, language=that one): where it is not on this Mac they are asked for it".to_string() } else { format!("call transcribe(op=create, language={}); if it is in one of not_installed, call it with that: the person is asked for it", here.join(" or ")) };
    Ok(json!({"reason": "not_understood", "speech_seconds": spoken.round(), "installed": here, "not_installed": not,
        "say": format!("somebody speaks in it for about {spoken:.0} s and nothing was understood in {language}: it is probably in another language"), "next": next}))
}
/// Languages that a recording may be in: what its file says, else those on this Mac that are most likely here.
fn candidates(r: &dyn pn_speech::Recogniser, m: &MediaItem, stream: u32) -> Vec<Language> {
    let tag = m.info.audio.get(stream as usize).map_or("", |s| s.language.as_str());
    if let Some(l) = Language::find(tag).filter(|_| !tag.is_empty() && tag != "und") {
        return vec![l];
    }
    let usual: Vec<Language> = ["zh-Hans", "en", "ja", "yue", "zh-Hant"].iter().filter_map(|l| Language::find(l)).collect();
    let mut v: Vec<Language> = usual.iter().filter(|l| r.state(l) == State::Ready).cloned().collect();
    if v.is_empty() {
        v = r.languages().into_iter().filter(|l| r.state(l) == State::Ready).take(4).collect()
    }
    // none: the first says why
    if v.is_empty() { usual } else { v }
}
fn tell_apart(app: &App, c: &Ctx, a: &Args, media: &[(Id, u32)]) -> Result<Out> {
    let count = a.u32("count").map(|n| n as usize);
    ensure!(count.is_none_or(|n| (1..=32).contains(&n)), "count: between 1 and 32 speakers");
    let p = app.project();
    let mut done = vec![];
    for (i, (id, stream)) in media.iter().enumerate() {
        let m = &p.media[id];
        let at = m
            .transcripts
            .iter()
            .position(|t| t.stream == *stream && t.is_of(&m.info))
            .with_context(|| format!("'{}' has no transcript; make one with transcribe(op=create)", m.name))?;
        let t = m.transcripts[at].clone();
        let asset = sound(app, m, *stream)?;
        let stop = || (c.cancelled)();
        let read = |x: i64, n: usize| -> Result<Vec<f32>> {
            asset.wait_until((x + n as i64).min(asset.frames()), &stop)?;
            pn_audio::analysis::read_mono(&*asset, x, n)
        };
        let name = format!("telling the voices of {} apart", m.name);
        let progress = |x: f64| (c.progress)((i as f64 + x) / media.len() as f64, &name);
        let who = speakers::find(&t.words, &read, RATE, count, &recognise::Ctl { progress: &progress, cancelled: &stop })?;
        done.push((*id, at, t, who))
    }
    let told: Vec<Value> = done
        .iter()
        .map(|(id, _, t, who)| {
            let n = who.iter().max().copied().unwrap_or(0);
            let part = |k: u32| t.words.iter().zip(who).filter(|w| *w.1 == k).map(|w| w.0.dur().secs()).sum::<f64>();
            json!({"media": mid(*id), "speakers": (1..=n).map(|k| json!({"speaker": k, "seconds": (part(k) * 10.0).round() / 10.0})).collect::<Vec<_>>()})
        })
        .collect();
    const COLORS: [LabelColor; 8] = [
        LabelColor::Teal,
        LabelColor::Orange,
        LabelColor::Violet,
        LabelColor::Lime,
        LabelColor::Pink,
        LabelColor::Navy,
        LabelColor::Yellow,
        LabelColor::Brown,
    ];
    let ((), info) = app.mutate(a, "Speakers", |p| {
        for (id, at, t, who) in &done {
            let m = p.media_mut(*id)?;
            let now = m
                .transcripts
                .get(*at)
                .filter(|x| Arc::ptr_eq(x, t) || x.words.len() == t.words.len())
                .with_context(|| format!("the transcript of media:{id} changed meanwhile; try again"))?;
            let mut t = Transcript::clone(now);
            let n = who.iter().max().copied().unwrap_or(0);
            // names that were given stay with their numbers
            t.speakers = (1..=n)
                .map(|k| {
                    t.speakers.iter().find(|s| s.id == k).cloned().unwrap_or(Speaker {
                        id: k,
                        name: String::new(),
                        label: COLORS[(k as usize - 1) % COLORS.len()],
                    })
                })
                .collect();
            t.words.iter_mut().zip(who).for_each(|(w, k)| w.speaker = *k);
            m.transcripts[*at] = Arc::new(t)
        }
        Ok(())
    })?;
    Ok(with(info, json!({"transcripts": told})).into())
}
/// The system's question, for a person in front of the interface.
pub(super) fn allow(app: &App, c: &Ctx) -> Result<Out> {
    ensure!(
        crate::doors::person(app, c),
        "only a person at this Mac can allow speech recognition: transcribe(op=create) asks them in the window of Pounce"
    );
    let r = pn_speech::recogniser();
    r.ask(Box::new(|_| {}))?;
    Ok(json!({"permission": permit::permission(&*r)}).into())
}
