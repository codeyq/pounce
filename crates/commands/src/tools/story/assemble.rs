//! `assemble`: cut lists made by rule from what was measured, previewed, applied as one step, and judged.
use super::*;
use pn_media::Image as Img;
use pn_render::RenderOpts;
use pn_story::judge::{self, Limits, Report};
use pn_story::montage::{self, Order};
use pn_story::moments::{self, Long, Sound};
use pn_story::pace::Pace;
use pn_story::plan::{Bed, Plan};
use pn_story::rough::{self, Line};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "assemble", title: "Assemble a cut", zh: "自动成片", core: false, ro: false, destr: false, idem: false, ops: &["shots", "music", "montage", "rough_cut", "highlights", "script", "plan", "apply", "judge"],
            desc: "Cuts made by rule on this Mac (no model, no service), every cut with its reasons. First look with dry_run=true: it returns plan (\"plan:3\"), one line per cut and a numbered contact sheet, and changes nothing. Without dry_run the same call makes a new timeline as one undoable step; everything on it is an ordinary clip with the reasons in its note. The same seed gives the same cut; another seed gives another one. op=montage(music, secs, seed, pace, order, ids, photos, album, must, shortest, longest, size, rate, title, dissolve): shots on beats of the music, none seen twice; photos are developed and move slowly ; rough_cut(lines or ids with speech, brief, secs, ids): takes chosen, joints covered with footage that shows what is said, lower thirds, markers ; highlights(ids, secs, words): moments of long footage that stand out ; script(text, voice?, speed?, style?, music?, ids?, size?, captions=true): a whole film of a text: a voice of this Mac says it, pictures of the project that show what is said lie over it, with captions, music that is made for it (music=none: none) and the right loudness ; plan(plan, cut?) every reason and alternative of a plan ; apply(plan, swap: [{cut: 4, to: 1}] puts alternative 1 in place of cut 4, name) ; judge(timeline, music?) measures any cut, also one made by hand: cuts on beats, repeats, jump cuts, steps of light and colour, direction, horizon, shake, lengths ; shots(ids) what the footage is like ; music(ids: one) beats and sections. Seconds are numbers (secs: 45), not timeline times. The footage is measured on first use (about real time) and remembered.",
            schema: || obj(json!({"ids": strs("Media ids of the footage and photos (default: all moving pictures that are not in the Trash). op=music: the music."), "music": st("Media id of the music, e.g. media:21 (montage: default the only one in the project; none: an even pulse)."), "secs": num("Wanted length of the film in seconds."), "seed": int("Another number gives another cut (default 1)."), "pace": num("1 = as the music asks, 2 = twice as many cuts, 0.5 = half."), "order": en(&["free", "recorded"], "recorded keeps the order in which the footage was recorded (default of photos alone)."), "shortest": num("Seconds of the shortest shot."), "longest": num("Seconds of the longest shot."), "from": num("Second of the music where the film begins (default: chosen)."), "size": nums("[width, height] (default: the project's)."), "rate": st("Frame rate (default: the project's)."), "must": strs("Media that has to be in it."), "dissolve": num("montage: seconds in which a shot goes over into the next (default 0: cuts)."), "title": st("montage: what is written over its beginning."), "photos": boolean("montage, rough_cut: the photos of the project as well (default: where nothing moves)."), "album": st("montage: the photos of this album (timeline:<id> or its name); without ids of these alone."), "flawed": boolean("Use blurred, badly exposed and utility pictures as well."), "repeat": boolean("montage, highlights: use shots that show the same picture as another one as well."), "nat": num("Keep the sound of the footage at this volume in dB (e.g. -18); left out: only with speech."), "reframe": boolean("Keep the subject in the frame of clips of another shape (default true)."), "brief": st("rough_cut: what the film is about; text in quotes has to be in it."), "lines": objs("rough_cut: [{media, start, end, text, speaker}] in source seconds, e.g. from a transcript; left out: the transcript of the media, else stretches of speech."), "titles": boolean("rough_cut: a lower third when a speaker is seen first (default true)."), "cover": boolean("rough_cut: footage over jumps (default true)."), "text": st("script: what is said; an empty line is a longer pause."), "voice": st("script: id of a voice (audio_process op=voices; default: the best one of this Mac for the language)."), "speed": num("script: per cent of the voice's own pace (default 100)."), "style": en(&["lofi", "piano", "upbeat", "travel", "cinematic", "ambient", "tech"], "script: of the music (default lofi)."), "captions": boolean("script: captions of what is said (default true)."), "words": strs("highlights: words that make a line a highlight."), "plan": st("plan:<n> of an earlier call."), "cut": int("op=plan: only this cut, counted from 1."), "swap": objs("[{cut, to}]: cut counted from 1, to = number of its alternative from 1."), "name": st("Name of the new timeline."), "images": boolean("Contact sheet of the plan (default: with dry_run)."), "limits": free("judge: other limits {light, colour, tilt, shake, shortest, longest, eye, alike, good}."), "render": boolean("judge: measure light and colour of the finished pictures (default true)."), "timeline": tl_s()})), run }.into(),
    ]
}
// ------------------------------------------------------------------ plans that were made
struct Kept {
    n: u64,
    project: String,
    plan: Plan,
    /// How the timeline was going to be made.
    look: apply::Look,
    reframe: bool,
    /// The recordings that it was made of.
    of: Vec<(Id, u64)>,
}
static PLANS: Mutex<(u64, Vec<Arc<Kept>>)> = Mutex::new((0, vec![]));
fn keep(app: &App, plan: Plan, look: apply::Look, reframe: bool) -> Arc<Kept> {
    let mut l = PLANS.lock();
    l.0 += 1;
    let p = app.project();
    let mut ids: Vec<Id> = plan.cuts.iter().map(|c| c.media).chain(plan.beds.iter().map(|b| b.media)).collect();
    ids.sort_unstable();
    ids.dedup();
    let of = ids.into_iter().filter_map(|i| Some((i, p.media.get(&i)?.info.stamp()))).collect();
    let k = Arc::new(Kept { n: l.0, project: p.uuid.clone(), plan, look, reframe, of });
    l.1.push(k.clone());
    if l.1.len() > 40 {
        l.1.remove(0);
    }
    k
}
fn kept(app: &App, a: &Args) -> Result<Arc<Kept>> {
    let s = a.need("plan")?;
    let n: u64 = s.strip_prefix("plan:").unwrap_or(s).parse().ok().with_context(|| format!("'{s}' is no plan; a plan looks like plan:3"))?;
    let l = PLANS.lock();
    let uuid = app.project().uuid.clone();
    let have: Vec<String> = l.1.iter().filter(|k| k.project == uuid).map(|k| format!("plan:{}", k.n)).collect();
    l.1.iter().find(|k| k.n == n && k.project == uuid).cloned().with_context(|| format!("there is no {s}: plans are kept while Pounce runs, the last 40. {}", if have.is_empty() { "Make one with dry_run=true".into() } else { format!("There are {}", have.join(", ")) }))
}

fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "shots" => shots(app, c, a),
        "music" => music_op(app, a),
        "plan" => details(app, a),
        "judge" => judge_op(app, c, a),
        "script" => super::script_film::run(app, c, a),
        "apply" => {
            let k = kept(app, a)?;
            let p = app.project();
            if let Some(m) = k.of.iter().find_map(|(i, s)| p.media.get(i).filter(|m| m.info.stamp() != *s)) {
                bail!("'{}' (media:{}) is another recording than when plan:{} was made: make the plan again", m.name, m.id, k.n)
            }
            let mut plan = k.plan.clone();
            swap(&mut plan, &a.list("swap"))?;
            let look = apply::Look { name: a.str("name").map_or(k.look.name.clone(), String::from), ..k.look.clone() };
            make(app, c, a, plan, look, a.bool("reframe").unwrap_or(k.reframe), vec![])
        }
        _ => {
            let (plan, skipped) = propose(app, c, a)?;
            let kind = match plan.kind.as_str() {
                "montage" => "Montage",
                "rough_cut" => "Rough cut",
                _ => "Highlights",
            };
            let name = a.str("name").map_or_else(|| format!("{kind} {:.0} s, seed {}", plan.secs(), plan.seed), String::from);
            let nat = a.f64("nat").or((plan.kind != "montage").then_some(0.0));
            let dissolve = a.f64("dissolve").unwrap_or(0.0);
            make(app, c, a, plan, apply::Look { name, nat, dissolve }, a.bool("reframe").unwrap_or(true), skipped)
        }
    }
}
fn secs_arg(a: &Args, default: f64) -> Result<f64> {
    let v = a.f64("secs").unwrap_or(default);
    ensure!((1.0..=36_000.0).contains(&v), "secs: {v} is outside 1 to 36000 seconds");
    Ok(v)
}
fn shape(app: &App, a: &Args) -> Result<(FrameRate, [u32; 2])> {
    let p = app.project();
    let rate = match a.str("rate") {
        Some(r) => FrameRate::parse(r).with_context(|| format!("bad frame rate '{r}'"))?,
        None => p.default_rate,
    };
    let (w, h) = match a.get("size") {
        Some(v) => super::super::project::size_of(v)?,
        None => (p.default_w, p.default_h),
    };
    Ok((rate, [w, h]))
}
fn propose(app: &App, c: &Ctx, a: &Args) -> Result<(Plan, Vec<String>)> {
    let p = app.project();
    let (rate, size) = shape(app, a)?;
    let seed = a.i64("seed").unwrap_or(1) as u64;
    match a.op() {
        "montage" => {
            let mut told = vec![];
            let m = match a.str("music") {
                Some("none") => None,
                None => only_music(app, &p, &mut told),
                _ => media_arg(&p, a, "music")?.cloned(),
            };
            let piece = m.as_ref().map(|m| music(app, m)).transpose()?;
            let ids = pictures(&p, a, &mut told)?;
            ensure!(!ids.is_empty(), "there is no picture to cut from; import some, or name ids");
            let (src, skipped) = footage(app, c, &ids, true, 0.0, 0.95)?;
            let pace = Pace { speed: a.f64("pace").unwrap_or(1.0), shortest: a.f64("shortest").unwrap_or(0.7), longest: a.f64("longest").unwrap_or(7.0) };
            ensure!((0.05..=20.0).contains(&pace.speed), "pace: {} is outside 0.05 to 20", pace.speed);
            ensure!(pace.shortest >= 0.1 && pace.longest >= pace.shortest, "shortest {} and longest {} leave no length for a shot", pace.shortest, pace.longest);
            let all = piece.as_ref().map_or(60.0, |m| m.secs);
            // (photos alone are shown in the order in which they were taken, all of them)
            let photos = !src.is_empty() && src.iter().all(|s| s.facts.still);
            let usual = if photos { (src.len() as f64 * 3.0).clamp(4.0, all.max(4.0)) } else { all.min(60.0) };
            let o = montage::Options {
                seed,
                rate,
                size,
                secs: secs_arg(a, usual)?,
                pace,
                order: if a.str("order").map_or(photos, |o| o == "recorded") { Order::Recorded } else { Order::Free },
                from: a.f64("from"),
                must: a.ids("must", "media")?,
                flawed: a.bool("flawed") == Some(true),
                repeat: a.bool("repeat") == Some(true),
            };
            let mut plan = montage::plan(&src, piece.as_deref(), &o)?;
            // (each has a place: as much quicker as it takes)
            if photos && a.get("pace").is_none() {
                let mut q = o.clone();
                while plan.cuts.len() < src.len() && q.pace.speed < 4.0 {
                    q.pace.speed *= 1.2;
                    let more = montage::plan(&src, piece.as_deref(), &q)?;
                    if more.cuts.len() > plan.cuts.len() {
                        plan = more
                    }
                }
            }
            if let (Some(m), Some(x)) = (&m, &piece) {
                plan.beds.push(bed(m, x, &plan, rate));
            }
            if m.is_none() {
                plan.notes.push("no music was given: cuts follow an even pulse of 100 a minute".into());
            }
            plan.notes.extend(told);
            if let Some(text) = a.str("title").map(str::trim).filter(|t| !t.is_empty()) {
                let f = |s: f64| (s * rate.fps()).round() as i64;
                let start = f(0.5).min(plan.frames / 8);
                plan.titles.push(pn_story::plan::Words { start, frames: f(3.5).min(plan.frames - start).max(1), preset: "cinematic".into(), text: text.into() })
            }
            Ok((plan, skipped))
        }
        "rough_cut" => {
            let ids = media_ids(&p, a)?;
            let lines = lines(app, c, a, &ids)?;
            let spoken: std::collections::HashSet<Id> = lines.iter().map(|l| l.media).collect();
            let seen = |ids: &[Id]| ids.iter().copied().filter(|i| p.media[i].info.has_video()).collect::<Vec<_>>();
            // (a voice alone: what there is of pictures lies over it)
            let alone = seen(&ids).is_empty();
            let mut pictures = if alone { seen(&all_footage(&p)) } else { seen(&ids) };
            // (photos where they are wanted, or where there is nothing else)
            if a.bool("photos").unwrap_or(alone && pictures.is_empty()) {
                let more: Vec<Id> = all_photos(&p).into_iter().filter(|i| !pictures.contains(i)).collect();
                pictures.extend(more)
            }
            let (src, skipped) = footage(app, c, &pictures, true, 0.1, 0.95)?;
            let faces = spoken.iter().copied().filter(|i| p.media.get(i).is_some_and(|m| m.info.has_video())).collect();
            let o = rough::Options { seed, rate, size, secs: if a.get("secs").is_some() { secs_arg(a, 60.0)? } else { 0.0 }, brief: a.str("brief").unwrap_or("").into(), faces, titles: a.bool("titles").unwrap_or(true), cover: a.bool("cover").unwrap_or(true) };
            let mut plan = rough::plan(&lines, &src, &o)?;
            if alone && !pictures.is_empty() {
                plan.notes.push("only a voice was named: the pictures are chosen from all that the project has".into())
            }
            if let Some(m) = media_arg(&p, a, "music")? {
                let len = m.info.audio.first().map_or(m.info.duration, |x| x.duration).secs();
                let frames = plan.frames.min((len * rate.fps()) as i64);
                plan.beds.push(Bed { media: m.id, role: "music".into(), frames, fade_out: (2.0 * rate.fps()) as i64, ..Default::default() });
            }
            Ok((plan, skipped))
        }
        _ => {
            let ids = media_ids(&p, a)?;
            ensure!(!ids.is_empty(), "there is no footage; name ids");
            let (src, skipped) = footage(app, c, &ids, false, 0.0, 0.7)?;
            let words = a.strings("words");
            let mut longs = vec![];
            for (i, s) in src.into_iter().enumerate() {
                (c.progress)(0.7 + 0.25 * i as f64 / ids.len() as f64, "listening");
                let m = p.media[&s.media].clone();
                let sound = if m.info.has_audio() { Some(sound(app, &m)?) } else { None };
                let secs = s.facts.frames as f64 / s.facts.fps.max(1.0);
                longs.push(Long { media: s.media, name: s.name, secs, facts: s.facts, sound, lines: spoken(app, s.media) });
            }
            let o = moments::Options { rate, size, secs: secs_arg(a, 60.0)?, shortest: a.f64("shortest").unwrap_or(2.5), longest: a.f64("longest").unwrap_or(12.0), words, flawed: a.bool("flawed") == Some(true), repeat: a.bool("repeat") == Some(true) };
            Ok((moments::plan(&longs, &o)?, skipped))
        }
    }
}
/// The one piece of music that the project has, where none is named.
fn only_music(app: &App, p: &Project, told: &mut Vec<String>) -> Option<Arc<MediaItem>> {
    let quiet = p.quiet_bins();
    let all: Vec<&Arc<MediaItem>> = p.media.values().filter(|m| m.info.has_audio() && !m.info.has_video() && !m.offline && !quiet.contains(&m.bin) && m.info.duration.secs() >= 15.0).collect();
    match all[..] {
        [m] if music(app, m).is_ok_and(|x| x.confidence >= 0.3) => {
            told.push(format!("the music is {} '{}', the only one in the project (music=none: without it)", mid(m.id), m.name));
            Some(m.clone())
        }
        [_, _, ..] => {
            told.push(format!("there are {} recordings of sound in the project: music={} cuts to that one", all.len(), mid(all[0].id)));
            None
        }
        _ => None,
    }
}
/// What a montage is made of: what is named, the photos of an album, or all that moves in the project, and its photos where they are wanted or nothing else is there.
fn pictures(p: &Project, a: &Args, told: &mut Vec<String>) -> Result<Vec<Id>> {
    let mut ids = media_ids(p, a)?;
    let named = !a.ids("ids", "media")?.is_empty();
    if let Some(s) = super::super::photo::named(p, a)? {
        let of: Vec<Id> = s.video.iter().flat_map(|t| &t.clips).filter(|c| c.enabled && c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|m| m.info.is_still())).map(|c| c.media).collect();
        if !named {
            ids.clear()
        }
        ids.extend(of)
    } else if !named {
        let photos = all_photos(p);
        match a.bool("photos") {
            Some(true) => ids.extend(photos),
            None if ids.is_empty() => ids = photos,
            None if !photos.is_empty() => told.push(format!("the {} photos of the project are not in it: photos=true takes them along", photos.len())),
            _ => {}
        }
    }
    let mut seen = std::collections::HashSet::new();
    ids.retain(|i| seen.insert(*i));
    Ok(ids)
}
/// Music from the beat where the film begins to its end, faded out over a bar unless the music itself ends there.
fn bed(m: &MediaItem, x: &Music, plan: &Plan, rate: FrameRate) -> Bed {
    let first = plan.cuts.first().and_then(|c| c.why.iter().find(|r| r.what == "beat")).map_or(0, |r| r.value as usize);
    let at = x.at(first);
    let room = ((x.secs - at) * rate.fps()).floor() as i64;
    let frames = plan.frames.min(room);
    let ends = (x.secs - at) - frames as f64 / rate.fps() < 0.5;
    Bed { media: m.id, role: "music".into(), start: 0, frames, at, fade_out: if ends { 0 } else { (240.0 / x.bpm.max(30.0) * rate.fps()).round() as i64 }, ..Default::default() }
}
fn sound(app: &App, m: &Arc<MediaItem>) -> Result<Sound> {
    let x = mono(app, m)?;
    const HOP: usize = 4800;
    let level = x.chunks(HOP).map(|b| (10.0 * (b.iter().map(|v| (v * v) as f64).sum::<f64>() / b.len().max(1) as f64).max(1e-9).log10()) as f32).collect();
    let speech = pn_audio::analysis::activity::speech(&x, 48000, &Default::default()).iter().map(|s| (s.span.start as f64 / 48000.0, s.span.end as f64 / 48000.0)).collect();
    Ok(Sound { step: HOP as f64 / 48000.0, level, speech })
}
/// What is said in a media item, sentence by sentence, when there is a transcript of the recording that lies there.
pub(super) fn spoken(app: &App, id: Id) -> Vec<Line> {
    use pn_speech::timeline;
    let p = app.project();
    let Some(m) = p.media.get(&id) else { return vec![] };
    if let Some(t) = m.heard().next() {
        let said = timeline::of_transcript(id, t);
        return (timeline::sentences(&said).into_iter())
            .map(|r| &said[r])
            .map(|w| Line {
                media: id,
                start: w[0].start.secs(),
                end: w[w.len() - 1].end.secs(),
                text: timeline::text(w),
                // (who has no name is nobody to introduce)
                speaker: t.speaker(w[0].speaker).map_or(String::new(), |s| s.name.clone()),
                confidence: w.iter().map(|w| w.confidence).sum::<f32>() / w.len() as f32,
            })
            .collect();
    }
    // as earlier versions, and other programs, wrote it down
    let Some(t) = m.info.meta.get("transcript") else { return vec![] };
    serde_json::from_str::<Vec<Line>>(t).unwrap_or_default().into_iter().map(|l| Line { media: id, ..l }).collect()
}
fn lines(app: &App, c: &Ctx, a: &Args, ids: &[Id]) -> Result<Vec<Line>> {
    let p = app.project();
    let given = a.list("lines");
    if !given.is_empty() {
        return given
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let id = id_of(&v["media"]).filter(|id| p.media.contains_key(id)).with_context(|| format!("lines[{i}].media: {} is no media item", v["media"]))?;
                let t = |k: &str| v[k].as_f64().filter(|x| *x >= 0.0).with_context(|| format!("lines[{i}].{k}: source seconds, a number"));
                let (start, end) = (t("start")?, t("end")?);
                let len = p.media[&id].info.duration.max(p.media[&id].info.audio.first().map_or(Time::ZERO, |x| x.duration)).secs();
                ensure!(end > start && start < len, "lines[{i}]: {start} to {end} s is not inside of {} ({len:.2} s)", p.media[&id].name);
                Ok(Line { media: id, start, end: end.min(len), text: v["text"].as_str().unwrap_or("").into(), speaker: v["speaker"].as_str().unwrap_or("").into(), confidence: v["confidence"].as_f64().unwrap_or(0.8) as f32 })
            })
            .collect();
    }
    let mut out = vec![];
    for (i, id) in ids.iter().enumerate() {
        let m = &p.media[id];
        let known = spoken(app, *id);
        if !known.is_empty() || !m.info.has_audio() {
            out.extend(known);
            continue;
        }
        (c.progress)(0.1 * i as f64 / ids.len() as f64, "listening for speech");
        let x = mono(app, m)?;
        let class = pn_audio::analysis::activity::classify(&x, 48000);
        let talk: i64 = class.iter().filter(|s| s.class == pn_audio::analysis::activity::SoundClass::Speech).map(|s| s.span.len()).sum();
        // wind and music are not speech, however they sound for a moment
        if talk * 4 < x.len() as i64 {
            continue;
        }
        for s in pn_audio::analysis::activity::speech(&x, 48000, &Default::default()) {
            out.push(Line { media: *id, start: s.span.start as f64 / 48000.0, end: s.span.end as f64 / 48000.0, confidence: s.confidence, ..Default::default() });
        }
    }
    ensure!(!out.is_empty(), "nobody speaks in the media that was named, as far as can be heard; give lines: [{{media, start, end, text}}]");
    Ok(out)
}
fn swap(plan: &mut Plan, l: &[Value]) -> Result<()> {
    for v in l {
        let (i, k) = (v["cut"].as_u64().unwrap_or(0) as usize, v["to"].as_u64().unwrap_or(0) as usize);
        let n = plan.cuts.len();
        ensure!(i >= 1 && i <= n, "swap: there is no cut {i}; the plan has cuts 1 to {n}");
        let c = &mut plan.cuts[i - 1];
        ensure!(k >= 1 && k <= c.others.len(), "swap: cut {i} has {} alternatives, there is no number {k}", c.others.len());
        let o = c.others.remove(k - 1);
        let was = pn_story::plan::Other { media: c.media, name: c.name.clone(), shot: c.shot, at: c.at, behind: -o.behind, text: "what was chosen by rule".into(), secs: if o.secs > 0.0 { c.frames as f64 / plan.rate.fps() } else { 0.0 } };
        (c.media, c.name, c.shot, c.at) = (o.media, o.name.clone(), o.shot, o.at);
        c.why.insert(0, pn_story::plan::Reason::new("chosen", k as f64, 0.0, format!("put in place of media:{} {} by {}", was.media, was.name, pn_model::actor())));
        c.others.insert(0, was);
    }
    Ok(())
}
// ------------------------------------------------------------------ making and showing
fn make(app: &App, c: &Ctx, a: &Args, plan: Plan, look: apply::Look, reframe: bool, skipped: Vec<String>) -> Result<Out> {
    let dry = a.bool("dry_run") == Some(true);
    let k = keep(app, plan, look, reframe);
    let plan = &k.plan;
    let mut made = 0;
    let still = |p: &Project, i: Id| p.media.get(&i).is_some_and(|m| m.info.is_still());
    let (clips, info) = app.batch(a, &format!("Assemble: {}", k.look.name), || {
        let p = app.project();
        let photos: std::collections::BTreeSet<Id> = plan.cuts.iter().map(|x| x.media).filter(|i| still(&p, *i)).collect();
        if !dry && !photos.is_empty() && let Err(e) = super::super::photo::later::for_film(app, c, &photos) {
            // (the film is there, and they can be developed later)
            crate::value::warn(format!("photos of camera RAW are as their files hold them: {e:#}"))
        }
        let ((sid, clips), _) = app.mutate(&Args::new(json!({}))?, "Assemble", |p| apply::timeline(p, plan, &k.look))?;
        made = sid;
        let of: Vec<(Id, Id)> = plan.cuts.iter().zip(&clips).map(|(x, c)| (*c, x.media)).filter(|x| photos.contains(&x.1)).collect();
        if !of.is_empty() {
            app.mutate(&Args::new(json!({}))?, "Assemble", |p| apply::moves(p, sid, &of))?;
        }
        if k.look.dissolve > 0.0 {
            // (as much of it as the shortest shot has room for)
            let least = plan.cuts.iter().map(|x| x.secs(plan.rate)).fold(f64::MAX, f64::min);
            let d = k.look.dissolve.min(least * 0.6);
            let r = app.call(c, "transition", json!({"op": "add", "track": "V1", "type": "cross_dissolve", "dur": d, "timeline": format!("timeline:{sid}")}));
            if let Err(e) = r {
                crate::value::warn(format!("shots are cut, not dissolved: {e:#}"))
            }
        }
        if k.reframe && !dry {
            let p = app.project();
            let want = plan.size[0] as f64 / plan.size[1].max(1) as f64;
            let other: Vec<String> = plan
                .cuts
                .iter()
                .zip(&clips)
                .filter(|(x, _)| !photos.contains(&x.media) && p.media.get(&x.media).and_then(|m| m.info.video.first()).is_some_and(|v| (v.width.max(1) as f64 / v.height.max(1) as f64 / want).ln().abs() > 0.05))
                .map(|x| cid(*x.1))
                .collect();
            if !other.is_empty() {
                let r = app.call(c, "stabilize", json!({"op": "reframe", "clips": other, "timeline": format!("timeline:{sid}")}));
                if let Err(e) = r {
                    // the film is there; the frame of these clips stays in the middle
                    crate::value::warn(format!("clips of another shape are shown in the middle: {e:#}"));
                }
            }
        }
        Ok(clips)
    })?;
    if !dry && !in_draft() {
        app.engine.playback.set_sequence(app.project().active_sequence);
    }
    let report = report_of(app, plan, Some(&clips));
    let mut o = with(info, brief(&k, &clips, &report, &skipped));
    if !dry {
        o["timeline"] = json!(format!("timeline:{made}"));
    } else {
        o["note"] = json!(format!("Nothing was changed. assemble(op=apply, plan=\"plan:{}\") makes the timeline; swap puts an alternative in place; op=plan shows every reason", k.n));
    }
    // what rests on what was said
    let spoken = plan.cuts.iter().filter(|c| !c.text.is_empty() || c.sound).map(|c| c.media).chain(plan.beds.iter().filter(|b| b.role == "voice").map(|b| b.media));
    crate::foreign_facts::told(&app.project(), spoken, &mut o);
    let images = if a.bool("images").unwrap_or(dry) { sheet(app, c, plan)? } else { vec![] };
    Ok(Out { json: o, images })
}
/// One line per cut, and what there is to know besides.
fn brief(k: &Kept, clips: &[Id], r: &Report, skipped: &[String]) -> Value {
    let plan = &k.plan;
    let lines: Vec<String> = plan
        .cuts
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let what = c.why.iter().filter(|r| !matches!(r.what.as_str(), "beat" | "moment")).max_by(|a, b| a.weight.abs().total_cmp(&b.weight.abs())).map_or("", |r| r.text.as_str());
            let clip = clips.get(i).map(|x| format!(" {}", cid(*x))).unwrap_or_default();
            format!("#{}{clip} V{} [{}..{}) {:.2} s | media:{} {} from {:.2} s{} | {:.2} {what}", i + 1, c.track, c.start, c.end(), c.secs(plan.rate), c.media, c.name, c.at, if c.section.is_empty() { String::new() } else { format!(" | {}", c.section) }, c.score)
        })
        .collect();
    let mut o = json!({"plan": format!("plan:{}", k.n), "kind": plan.kind, "seed": plan.seed, "secs": r3(plan.secs()), "frames": plan.frames, "rate": plan.rate, "size": plan.size, "cuts": lines, "score": r.score, "criteria": r.lines(), "not_measured": r.open});
    if !plan.beds.is_empty() {
        o["sound"] = json!(plan.beds.iter().map(|b| format!("{} media:{} [{}..{}) from {:.2} s", b.role, b.media, b.start, b.start + b.frames, b.at)).collect::<Vec<_>>());
    }
    if !plan.titles.is_empty() {
        o["titles"] = json!(plan.titles.iter().map(|w| format!("[{}..{}) {} \"{}\"", w.start, w.start + w.frames, w.preset, w.text)).collect::<Vec<_>>());
    }
    let mut notes = plan.notes.clone();
    notes.extend(skipped.iter().cloned());
    if !notes.is_empty() {
        o["notes"] = json!(notes);
    }
    if !plan.left.is_empty() {
        let n = plan.left.len();
        let mut l: Vec<String> = plan.left.iter().take(12).map(|l| format!("media:{} {} shot {}: {}", l.media, l.name, l.shot, l.why)).collect();
        if n > 12 {
            l.push(format!("{} more: op=plan lists them", n - 12));
        }
        o["left_out"] = json!(l);
    }
    o
}
/// The judge's view of a plan, from the facts of the footage.
fn report_of(app: &App, plan: &Plan, clips: Option<&[Id]>) -> Report {
    use pn_story::judge::Seen;
    let p = app.project();
    let mut facts: std::collections::HashMap<Id, Option<Facts>> = Default::default();
    for c in &plan.cuts {
        facts.entry(c.media).or_insert_with(|| known(&p, c.media));
    }
    let fps = plan.rate.fps();
    let vis = plan.visible();
    let look = |i: usize, f: i64| {
        let c = &plan.cuts[i];
        let t = c.at + (f - c.start) as f64 / fps;
        let x = facts.get(&c.media)?.as_ref()?;
        let s = x.shots.iter().find(|s| t < s.end).or(x.shots.last())?;
        Some((s, s.near(t)?))
    };
    let mut seen: Vec<Seen> = vec![];
    for (k, (a, b, i)) in vis.iter().enumerate() {
        let c = &plan.cuts[*i];
        let (from, to) = (c.at + (a - c.start) as f64 / fps, c.at + (b - c.start) as f64 / fps);
        let name = clips.and_then(|v| v.get(*i)).map_or_else(|| format!("#{}", i + 1), |id| format!("#{} {}", i + 1, cid(*id)));
        let mut s = Seen { start: *a, end: *b, name, media: c.media, from, to, ..Default::default() };
        if let Some((shot, mid)) = look(*i, (a + b) / 2) {
            s.print = Some(mid.print.clone());
            let v: Vec<&pn_story::facts::Sample> = shot.within(from, to).collect();
            let mean = |f: &dyn Fn(&pn_story::facts::Sample) -> f32| v.iter().map(|x| f(x)).sum::<f32>() / v.len().max(1) as f32;
            (s.good, s.tilt, s.shake) = (Some(0.5 * mean(&|x| x.good) + 0.5 * shot.keeper), shot.tilt, Some(mean(&|x| x.shake)));
        }
        if let Some(q) = k.checked_sub(1).map(|q| &vis[q]).filter(|q| q.1 == *a) {
            s.joint = look(q.2, q.1 - 1).zip(look(*i, *a)).map(|(x, y)| pn_story::plan::joint(x.1, y.1));
        }
        seen.push(s);
    }
    let mut gaps = vec![];
    let mut at = 0;
    for v in &vis {
        if v.0 > at {
            gaps.push((at, v.0));
        }
        at = at.max(v.1);
    }
    if at < plan.frames {
        gaps.push((at, plan.frames));
    }
    let bed = plan.beds.iter().find(|b| b.role == "music" && plan.kind == "montage");
    let beats = bed.and_then(|b| p.media.get(&b.media).and_then(|m| music(app, m).ok()).map(|x| x.beats.iter().map(|t| t - b.at + b.start as f64 / fps).collect::<Vec<f64>>()));
    judge::judge(&seen, plan.rate, beats.as_deref(), &gaps, &Limits::default())
}
/// Numbered pictures of the cuts: the middle of each.
pub(super) fn sheet(app: &App, c: &Ctx, plan: &Plan) -> Result<Vec<Image>> {
    use super::super::view;
    let n = plan.cuts.len();
    if n == 0 {
        return Ok(vec![]);
    }
    let p = app.project();
    let most = 30;
    let pick: Vec<usize> = if n <= most { (0..n).collect() } else { (0..most).map(|i| i * n / most).collect() };
    let cols = if pick.len() <= 4 { 2 } else if pick.len() <= 12 { 4 } else { 6 };
    let shape = plan.size[0] as f64 / plan.size[1].max(1) as f64;
    let w = ((1440 / cols) as u32) & !1;
    let cell = (w, ((w as f64 / shape.max(0.5)).round() as u32 & !1).max(2));
    let mut tiles: Vec<Img> = vec![];
    for (i, k) in pick.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        (c.progress)(0.95 + 0.05 * i as f64 / pick.len() as f64, "pictures");
        let x = &plan.cuts[*k];
        let Some(m) = p.media.get(&x.media) else { continue };
        let v = m.info.video.first().context("no video")?;
        let (pw, ph) = view::within(cell, v.width.max(1) as f64 / v.height.max(1) as f64);
        let t = Time::from_secs(x.at + x.secs(plan.rate) * 0.5);
        let pic = view::media_frame(app, &p, m, t, &RenderOpts::new(pw, ph))?;
        let there = if pic.whole().is_ok() { "" } else { " NO PICTURE" };
        let mut img = view::centred(pic.image, cell);
        let text = format!("#{} {:.1}S{there}", k + 1, x.start as f64 / plan.rate.fps());
        glyphs::draw(&mut img, &text, 0, 0, glyphs::dot_for(cell.1 * 2).max(1));
        tiles.push(img);
    }
    let img = view::tile(&tiles, cols, 4);
    Ok(vec![view::pack(&img, &Args::new(json!({}))?, format!("cuts {} (number, start second), reading order{}", if n <= most { format!("1 to {n}") } else { format!("{most} of {n}") }, ""))?])
}
fn details(app: &App, a: &Args) -> Result<Out> {
    let k = kept(app, a)?;
    if let Some(n) = a.i64("cut") {
        let c = usize::try_from(n - 1).ok().and_then(|i| k.plan.cuts.get(i)).with_context(|| format!("there is no cut {n}; the plan has cuts 1 to {}", k.plan.cuts.len()))?;
        return Ok(json!({"cut": n, "start": c.start, "frames": c.frames, "media": mid(c.media), "name": c.name, "from": c.at, "section": c.section, "score": c.score, "why": c.why, "alternatives": c.others}).into());
    }
    Ok(json!({"plan": format!("plan:{}", k.n), "name": k.look.name, "full": k.plan, "criteria": report_of(app, &k.plan, None)}).into())
}
// ------------------------------------------------------------------ looking
fn shots(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let ids = media_ids(&p, a)?;
    let (src, skipped) = footage(app, c, &ids, true, 0.0, 1.0)?;
    let line = |s: &pn_story::facts::Shot, k: usize| {
        let label = s.labels.iter().take(4).map(|l| format!("{} {:.2}", l.0, l.1)).collect::<Vec<_>>().join(", ");
        let m = s.moves.iter().map(|m| format!("{} {:.1}-{:.1} s", m.kind, m.start, m.end)).collect::<Vec<_>>().join(", ");
        let size = s.size.and_then(|z| serde_json::to_value(z).ok()).and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| "no people".into());
        format!(
            "shot {k} {:.2}-{:.2} s | keeper {:.2} sharp {:.2} exposure {:.2} shake {:.1} px | {size}, people {} | {m} | liveliness {:.2} | horizon {} | {label}{}{}",
            s.start,
            s.end,
            s.keeper,
            s.sharp,
            s.exposure,
            s.shake,
            s.people,
            s.energy(s.start, s.end),
            s.tilt.map_or("-".into(), |t| format!("{t:+.1} deg")),
            if s.flaws.is_empty() { String::new() } else { format!(" | flaws: {}", s.flaws.join(", ")) },
            if s.utility { " | utility picture" } else { "" }
        )
    };
    let media: Vec<Value> = src.iter().map(|s| json!({"media": mid(s.media), "name": s.name, "shots": s.facts.shots.iter().enumerate().map(|(k, x)| line(x, k)).collect::<Vec<_>>()})).collect();
    Ok(json!({"media": media, "skipped": skipped, "scales": "keeper, sharp, exposure, liveliness 0..1; shake in px of a 1080-line picture; horizon: degrees the right end is lower"}).into())
}
fn music_op(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let key = if a.get("music").is_some() { "music" } else { "ids" };
    let m = media_arg(&p, a, key)?.context("op=music needs the music: ids=[\"media:21\"]")?;
    let x = music(app, m)?;
    let sections: Vec<String> = x.sections.iter().map(|s| format!("{:.2}-{:.2} s {} energy {:.2} ({})", s.start, s.end, s.kind, s.energy, s.why)).collect();
    Ok(json!({"media": mid(m.id), "name": m.name, "secs": r3(x.secs), "bpm": (x.bpm * 100.0).round() / 100.0, "confidence": x.confidence, "beats": x.beats.len(), "first_beat": r3(x.at(0)), "first_bar": r3(x.at(x.downbeat)), "beat_seconds": r3(60.0 / x.bpm), "sections": sections}).into())
}
fn judge_op(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    ensure!(seq.frame_count() > 0, "'{}' is empty", seq.name);
    let limits: Limits = match a.get("limits") {
        Some(v) => {
            let known = serde_json::to_value(Limits::default())?;
            for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
                ensure!(known.get(k).is_some(), "limits: there is no '{k}'. Limits: {}", known.as_object().map_or(String::new(), |o| o.keys().cloned().collect::<Vec<_>>().join(", ")));
            }
            serde_json::from_value(v.clone()).context("limits are numbers")?
        }
        None => Limits::default(),
    };
    let p = app.project();
    let end = seq.frame_count();
    let film = seen::film(app, c, &seq, (0, end), a.bool("render").unwrap_or(true))?;
    let wanted = media_arg(&p, a, "music")?.map(|m| m.id);
    let (beats, why) = seen::beats(app, &seq, wanted);
    // a film that a voice leads is cut on words
    let voice = if wanted.is_none() { seen::voice(&p, &seq) } else { None };
    let mut r = judge::judge(&film.seen, seq.rate, beats.as_deref().filter(|_| voice.is_none()), &film.gaps, &limits);
    if let Some(v) = &voice {
        r.open.retain(|o| !o.starts_with("cuts_on_beat"));
        r.open.push(format!("cuts_on_beat: a voice leads ({v}); give music to measure all the same"));
    }
    if !film.unknown.is_empty() {
        r.open.push(format!("{} clips were not looked at ({}): assemble(op=shots, ids) measures their footage", film.unknown.len(), film.unknown.iter().take(5).cloned().collect::<Vec<_>>().join(", ")));
    }
    let failed: Vec<&judge::Criterion> = r.criteria.iter().filter(|c| !c.pass).collect();
    let findings: Vec<String> = failed
        .iter()
        .flat_map(|c| c.findings.iter().take(6).map(move |f| (c, f))).map(|(c, f)| format!("{}: {} at {} {}", c.id, f.text, tc(&seq, seq.rate.from_frame(f.frame)), f.shots.join(" to ")))
        .collect();
    Ok(json!({"timeline": format!("timeline:{}", seq.id), "score": r.score, "pass": r.pass && film.unknown.is_empty(), "shots": r.shots, "secs": r.secs, "criteria": r.lines(), "results": r.criteria.iter().map(|c| (c.id.clone(), json!({"value": c.value, "pass": c.pass, "score": c.score}))).collect::<serde_json::Map<_, _>>(), "findings": findings, "not_measured": r.open, "music": why, "full": if a.bool("images") == Some(true) { json!(r) } else { Value::Null }}).into())
}
