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
    let known = |l: &str| {
        Language::find(l).with_context(|| {
            format!(
                "language: '{l}' is not known; use one of {}",
                Language::all().iter().map(|l| l.id.clone()).collect::<Vec<_>>().join(", ")
            )
        })
    };
    let wish = a.str("language").filter(|l| *l != "auto" && !l.is_empty()).map(known).transpose()?;
    let instead = a.str("instead").map(known).transpose()?.map(|l| l.id);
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
        Some(l) => permit::listen(app, c, &r, &names, &|| vec![l.clone()])?,
        None => media.iter().try_for_each(|(id, stream)| permit::listen(app, c, &r, &names, &|| which::ready(&*r, &may_be(&*r, &p, *id, *stream))))?,
    }
    // which language each is in, before the first minute of any is listened to
    let mut tongues: Vec<Tongue> = vec![];
    for (i, (id, stream)) in media.iter().enumerate() {
        tongues.push(match &wish {
            Some(l) => Tongue { language: l.clone(), found: None, left: None },
            None => {
                (c.progress)(0.02 * i as f64 / media.len() as f64, &format!("finding out the language of {}", p.media[id].name));
                found_out(app, c, &r, &p, *id, *stream, media.len() > 1)?
            }
        })
    }
    let total: f64 = media.iter().map(|(id, s)| p.media[id].info.audio[*s as usize].duration.secs().max(0.1)).sum();
    let mut before = 0.0;
    let mut done: Vec<(Id, u64, Transcript, f64, bool)> = vec![];
    let mut nothing = std::collections::HashMap::new();
    for ((id, stream), tongue) in media.iter().zip(&tongues) {
        let m = &p.media[id];
        if tongue.left.is_some() {
            continue;
        }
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
        let language = tongue.language.clone();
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
        if let Some(ear) = read::ear(app, m, *stream) {
            text::settle(&mut t.words, &*ear)
        }
        t.tidy();
        if t.words.is_empty() {
            nothing.insert((*id, *stream), why_nothing(&*r, &*asset, &t.language, &stop)?);
        }
        done.push((*id, m.info.fingerprint, t, started.elapsed().as_secs_f64(), cached));
        before += len
    }
    let mut told: Vec<Value> = done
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
            let found = media.iter().zip(&tongues).find(|(m, _)| **m == (*id, t.stream)).and_then(|(_, g)| g.found.as_ref());
            if let Some(v) = found {
                o["auto"] = found_json(v, &permit::here(&*r))
            }
            o
        })
        .collect();
    // what was not listened to, with why
    for ((id, _), g) in media.iter().zip(&tongues) {
        if let Some(why) = &g.left {
            told.push(json!({"media": mid(*id), "name": p.media[id].name, "language": g.language.id, "words": 0, "reason": "another_language", "say": why}))
        }
    }
    if let (true, Some(why)) = (done.is_empty(), tongues.iter().find_map(|g| g.left.as_ref())) {
        bail!("{why}")
    }
    let (opened, guessed) = (app.engine.doc.opened(), &app.heard_as);
    let ((gone, stay), info) = app.mutate(a, "Transcribe", |p| {
        let (mut gone, mut stay) = (vec![], vec![]);
        for (id, print, t, ..) in &done {
            // (what was corrected while it was listened to is not written over)
            let corrected = |m: &MediaItem| m.transcripts.iter().any(|x| x.stream == t.stream && x.language == t.language && x.words.iter().any(|w| w.edited));
            if !again && p.media.get(id).is_some_and(|m| corrected(m)) {
                stay.push(p.media[id].name.clone());
                continue;
            }
            // the project went on meanwhile
            match p.media.get(id) {
                Some(m) if m.info.fingerprint == *print && pn_media::still(std::path::Path::new(&m.path), &m.info) => {
                    let m = p.media_mut(*id)?;
                    // (and the one that it stands for, where nobody has corrected it)
                    m.transcripts.retain(|x| x.stream != t.stream || x.language != t.language && (instead.as_ref() != Some(&x.language) || x.words.iter().any(|w| w.edited)));
                    m.transcripts.insert(0, Arc::new(t.clone()))
                }
                _ => gone.push(mid(*id)),
            }
        }
        Ok((gone, stay))
    })?;
    if !app.rehearsing(a) {
        guessed.note(opened, done.iter().map(|(id, _, t, ..)| {
            let v = media.iter().zip(&tongues).find(|(m, _)| **m == (*id, t.stream)).and_then(|(_, g)| g.found.as_ref());
            let next = |v: &which::Verdict| v.mixed.as_ref().or(v.tried.iter().map(|t| &t.language).find(|l| **l != v.language)).map(|l| l.id.clone());
            (*id, t.stream, t.language.clone(), v.map(next))
        }))
    }
    let mut o = with(info, json!({"transcripts": told}));
    let mut warnings = vec![];
    if !gone.is_empty() {
        warnings.push(format!("{} changed or went while it was listened to; its words are in the cache", gone.join(", ")))
    }
    if !stay.is_empty() {
        warnings.push(format!("words of '{}' were corrected while it was listened to: they stay; again=true replaces them", stay.join("', '")))
    }
    if !warnings.is_empty() {
        o["warnings"] = json!(warnings)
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
/// Languages that a recording may be in, the likeliest first.
fn may_be(r: &dyn pn_speech::Recogniser, p: &Project, media: Id, stream: u32) -> Vec<which::Likely> {
    let tag = p.media.get(&media).and_then(|m| m.info.audio.get(stream as usize)).map_or("", |s| s.language.as_str());
    // what the others are in, the most frequent first
    let mut count: std::collections::BTreeMap<&str, usize> = Default::default();
    for (_, t) in timeline::transcripts(p).filter(|(m, t)| (m.id, t.stream) != (media, stream) && t.words.len() > 2) {
        *count.entry(&t.language).or_default() += 1
    }
    let mut v: Vec<(&str, usize)> = count.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    which::likely(r, &v.into_iter().map(|x| x.0.to_string()).collect::<Vec<_>>(), tag)
}
/// The language of one recording.
struct Tongue {
    language: Language,
    /// How it was found out; None: it was asked for.
    found: Option<which::Verdict>,
    /// It is not listened to, and why.
    left: Option<String>,
}
/// Finds it out. One that is in none of the languages of this Mac is not written down as nonsense: the person is asked for the language that it probably is. `others`: are
/// listened to all the same.
fn found_out(app: &App, c: &Ctx, r: &Arc<dyn pn_speech::Recogniser>, p: &Project, media: Id, stream: u32, others: bool) -> Result<Tongue> {
    let m = &p.media[&media];
    let asset = sound(app, m, stream)?;
    let stop = || (c.cancelled)();
    let read = |at: i64, n: usize| -> Result<Vec<f32>> {
        asset.wait_until((at + n as i64).min(asset.frames()), &stop)?;
        pn_audio::analysis::read_mono(&*asset, at, n)
    };
    let ctl = recognise::Ctl { progress: &|_| {}, cancelled: &stop };
    let mut asked = false;
    loop {
        let v = which::choose(&**r, &read, asset.frames(), RATE, &may_be(&**r, p, media, stream), &ctl)?;
        let Some(Some(missing)) = v.unlike.clone().filter(|_| !asked) else { return Ok(Tongue { language: v.language.clone(), found: Some(v), left: None }) };
        asked = true;
        match permit::another(app, c, r, &m.name, &missing, &v.language) {
            Ok(()) => {}
            Err(e) if others => return Ok(Tongue { language: missing, found: None, left: Some(format!("{e:#}")) }),
            Err(e) => return Err(e),
        }
    }
}
/// What an agent is told of a language that was found out.
fn found_json(v: &which::Verdict, here: &[Language]) -> Value {
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    let mut o = json!({"by": v.how.id(), "why": v.say(), "others": here.iter().filter(|l| l.id != v.language.id).map(|l| l.id.clone()).collect::<Vec<_>>()});
    if !v.tried.is_empty() {
        o["tried"] = json!(v.tried.iter().map(|t| json!({"language": t.language.id, "score": r2(t.score()), "heard": r2(t.heard()), "sure": t.sure().map(r2)})).collect::<Vec<_>>())
    }
    if let Some(m) = &v.mixed {
        o["mixed"] = json!(m.id);
        o["say"] = json!(format!("{} is spoken in it too: what is said in it may be written down wrong. transcribe(op=create, language={}) writes the whole of it down in that as well, with instead={} in place of this", m.en, m.id, v.language.id))
    }
    if v.unlike.is_some() {
        o["doubtful"] = json!(true);
        o["say"] = json!(format!("it hardly sounds like {}: read it before you use it, and ask the person which language it is in", v.language.en))
    }
    o
}
/// A recording whose language was found out (`language=auto`), and its transcript is in that.
#[derive(Clone, Debug, PartialEq)]
pub struct As {
    opened: u64,
    pub media: Id,
    pub stream: u32,
    pub language: String,
    /// The one that it would be if it is not that.
    pub next: Option<String>,
    /// Those of one call have one number, later ones a higher.
    pub call: u64,
}
/// Those of this session.
#[derive(Default)]
pub struct HeardAs(Mutex<Vec<As>>);
impl HeardAs {
    /// Of a project that is open (`Document::opened`).
    pub fn of(&self, opened: u64, media: Id, stream: u32) -> Option<As> {
        self.0.lock().iter().find(|a| (a.opened, a.media, a.stream) == (opened, media, stream)).cloned()
    }
    /// The person has seen it.
    pub fn forget(&self, opened: u64, media: Id, stream: u32) {
        self.0.lock().retain(|a| (a.opened, a.media, a.stream) != (opened, media, stream))
    }
    /// What was listened to: recording, stream, language, and where that was found out, what it would be else.
    fn note(&self, opened: u64, all: impl Iterator<Item = (Id, u32, String, Option<Option<String>>)>) {
        let mut v = self.0.lock();
        let call = v.iter().map(|a| a.call).max().unwrap_or(0) + 1;
        for (media, stream, language, found) in all {
            v.retain(|a| (a.opened, a.media, a.stream) != (opened, media, stream));
            if let Some(next) = found {
                v.push(As { opened, media, stream, language, next, call })
            }
        }
    }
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
    let mut told: Vec<Value> = done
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
