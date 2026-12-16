//! Sound library: folders of effects and music, search, tags, listening, putting on the timeline.
use super::*;
use pn_audio::{Assets, sfx};
use pn_engine::playback::Program;
use pn_engine::sounds::{self, Query, SoundFile};
use pn_model::edit::{self as ed, PlaceMode, SourceSpec};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "sound_library", title: "Sound library", zh: "音效库", core: false, ro: false, destr: false, idem: true, ops: &["state", "index", "search", "tag", "forget", "audition", "stop", "add", "accent", "compose"],
            desc: "Sound effects and music of this Mac. Some come with Pounce and are there from the start, free to use: swish, whoosh, whoosh_deep, riser, fall, hit, boom, braam, pop, bubbles, click, ding, chime, success, error, sparkle, beep, shutter, typing, clock, heart, glitch, static, rewind, stop, thunder, wind, rain, waves, fire, crickets (add and audition take them as sound=whoosh). op=accent(on?=[transitions, titles], volume=-10) lays such sounds on the transitions and titles of the timeline that move, on a track of their own, loudest where they do; dissolves and fades stay silent; what has one already is left alone. op=compose(style, secs?, at?=the start, seed?, bpm?, volume?, place?) makes music on this Mac, free to use, as long as the timeline, with an end; style: lofi (everyday life, food), piano (family, memories), upbeat (openings, products, sports), travel (trips, vlogs), cinematic (landscapes, drones), ambient (no beat, under a voice), tech (devices, cities); it lies on the track Music, quieter where something else is heard, and one that was made before for that place goes; another seed is another piece; place=false: it comes into the pool alone, for assemble(op=montage, music). op=state ; index(paths?) looks through folders (again): names, lengths, broadcast and iXML descriptions; files stay where they are ; search(text, shorter?, longer?, channels?, favourite?, folder?, limit=50): every word must be found in name, tags, folder or description, Chinese and English names of everyday sounds find each other (门 = door) ; tag(paths, add?, remove?, favourite?) ; forget(path) ; audition(path, from?) plays one in the source viewer, stop ends it ; add(path, at=playhead, track?, sync=start|peak|mark, mode=overwrite|insert|top|append, volume?) imports it and puts it on the timeline; sync=peak lays its loudest moment on `at`, sync=mark the place `from`; append puts it behind the last clip of the track.",
            schema: || obj(json!({"paths": strs("Folders (index) or sounds (tag)."), "path": st("A sound, or an indexed folder (forget)."), "sound": st("add, audition: one that comes with Pounce, instead of path."), "on": strs("accent: transitions, titles (default both)."), "text": st("Words."), "shorter": num("Seconds."), "longer": num("Seconds."), "channels": int("1 or 2."), "favourite": boolean("Only favourites (search), or sets the mark (tag)."), "folder": st("Begins with."), "limit": int("At most."), "add": strs("Tags."), "remove": strs("Tags."), "from": num("Seconds into the sound: where audition begins, what sync=mark lays on `at`."), "at": time_s(), "track": st("Audio track; default: the first free one."), "sync": en(&["start", "peak", "mark"], "What lies on `at`."), "mode": en(&["overwrite", "insert", "top", "append"], "top = first free track (default without track)."), "volume": num("dB."), "style": en(STYLES, "compose: what it is like."), "secs": num("compose: how long (default: to the end of the timeline)."), "seed": int("compose: another number is another piece."), "bpm": num("compose: a tempo (default: that of the style, so that it ends in time)."), "place": boolean("compose: false = into the pool alone."), "timeline": tl_s()})), run }.into(),
    ]
}
/// What music can be like (`pn_audio::score`).
const STYLES: &[&str] = &["lofi", "piano", "upbeat", "travel", "cinematic", "ambient", "tech"];
fn one(s: &SoundFile) -> Value {
    let own = sounds::own_of(std::path::Path::new(&s.path));
    let mut o = json!({"path": s.path, "name": s.name, "folder": s.folder, "seconds": (s.seconds * 100.0).round() / 100.0, "channels": s.channels, "rate": s.rate});
    if let Some(x) = own {
        o["sound"] = json!(x.id)
    }
    if !s.text.is_empty() {
        o["text"] = json!(s.text)
    }
    if !s.tags.is_empty() {
        o["tags"] = json!(s.tags)
    }
    if s.favourite {
        o["favourite"] = json!(true)
    }
    o
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    // (a library that cannot be written to is as it was)
    if matches!(a.op(), "state" | "search") && a.bool("dry_run") != Some(true) && let Err(e) = sounds::with_own() {
        logw!("sounds", "the sounds that come with Pounce are not there: {e:#}")
    }
    match a.op() {
        "accent" => accent(app, a),
        "compose" => super::score::compose(app, c, a),
        "state" => {
            let l = sounds::library();
            let mut tags: std::collections::BTreeMap<&str, usize> = Default::default();
            l.sounds.iter().flat_map(|s| &s.tags).for_each(|t| *tags.entry(t).or_default() += 1);
            Ok(json!({"folders": l.roots, "sounds": l.sounds.len(), "favourites": l.sounds.iter().filter(|s| s.favourite).count(), "tags": tags}).into())
        }
        "index" => {
            let r = sounds::index(&a.strings("paths"), &|x| (c.progress)(x, "looking at sounds"), &|| (c.cancelled)())?;
            let mut o = json!({"found": r.found, "added": r.added, "updated": r.updated, "gone": r.gone, "failed": r.failed.iter().take(50).map(|f| json!({"path": f.0, "reason": f.1})).collect::<Vec<_>>(), "failures": r.failed.len()});
            if !r.away.is_empty() {
                o["warnings"] = json!(r.away.iter().map(|f| format!("{f} is not there now: its sounds stay in the list")).collect::<Vec<_>>())
            }
            Ok(o.into())
        }
        "search" => {
            let q = Query { text: a.str("text").unwrap_or("").into(), longer: a.f64("longer"), shorter: a.f64("shorter"), channels: a.u32("channels"), favourite: a.bool("favourite").unwrap_or(false), folder: a.str("folder").unwrap_or("").into() };
            if let (Some(x), Some(y)) = (q.longer, q.shorter) {
                ensure!(x <= y, "longer {x} is above shorter {y}: no sound is both")
            }
            let l = sounds::library();
            let hits = sounds::search(&l, &q);
            let n = a.u32("limit").unwrap_or(50) as usize;
            Ok(json!({"of": hits.len(), "sounds": hits.iter().take(n).map(one).collect::<Vec<_>>(), "note": if l.sounds.is_empty() { "nothing is indexed yet: sound_library(op=index, paths=[folder])" } else { "" }}).into())
        }
        "tag" => {
            let mut p = a.strings("paths");
            p.extend(a.str("path").map(String::from));
            ensure!(!p.is_empty(), "paths is required");
            p.iter_mut().for_each(|p| *p = without_tilde(p));
            let (add, remove) = (a.strings("add"), a.strings("remove"));
            if let Some(t) = add.iter().find(|t| remove.contains(t)) {
                bail!("'{t}' stands in add and in remove")
            }
            let n = sounds::tag(&p, &add, &remove, a.bool("favourite"))?;
            Ok(json!({"tagged": n}).into())
        }
        "forget" => Ok(json!({"removed": sounds::forget(&without_tilde(a.need("path")?))?}).into()),
        "stop" => {
            app.engine.source.pause();
            Ok(json!({"playing": false}).into())
        }
        "audition" => {
            let path = match own(a)? {
                Some(s) => sounds::own_ready(s)?,
                None => abs_path(a.need("path")?),
            };
            let m = MediaItem { id: 1, ..pn_engine::import::item(&path)? };
            ensure!(!m.info.audio.is_empty(), "there is no sound in {}", path.display());
            let (project, seq) = pn_engine::analysis::source_timeline(&app.project(), &m);
            let from = inside(a, m.info.audio[0].duration)?;
            app.engine.source.set_program(Some(Program { project, seq: seq.id }));
            app.engine.source.set_sequence(seq.id);
            app.engine.source.seek(from, false);
            app.engine.source.play(1.0);
            Ok(json!({"playing": m.name, "seconds": m.info.audio[0].duration.secs()}).into())
        }
        _ => add(app, a),
    }
}
/// The sound that comes with Pounce which is meant, if one is.
fn own(a: &Args) -> Result<Option<&'static sfx::Sound>> {
    match (a.str("sound"), a.str("path")) {
        (Some(n), _) => sounds::own_named(n).with_context(|| format!("sound: none that comes with Pounce is called '{n}'. They are: {}", sfx::SOUNDS.iter().map(|s| s.id).collect::<Vec<_>>().join(", "))).map(Some),
        (None, Some(p)) => Ok(sounds::own_of(&abs_path(p))),
        _ => Ok(None),
    }
}
/// A copy of it beside the project, which goes where that goes.
pub(super) fn beside(app: &App, a: &Args, s: &sfx::Sound) -> Result<std::path::PathBuf> {
    if a.bool("dry_run") == Some(true) {
        return sounds::own_for_now(s);
    }
    let f = sounds::own_ready(s)?;
    let dir = super::record::sound_dir(app, "Sounds");
    pn_base::ground::folder(&dir)?;
    let to = dir.join(f.file_name().context("no name")?);
    let size = |f: &std::path::Path| std::fs::metadata(f).map(|m| m.len()).ok();
    if to.is_file() && size(&to) == size(&f) {
        return Ok(to);
    }
    pn_base::output::Output::clone_of(&to, &f, pn_base::Taken::Number)?.commit()
}
/// The name of the track that accents are on.
pub(super) const TRACK: &str = "SFX";
/// The sound of a transition of this kind: what moves is heard, what fades is not.
fn of_transition(kind: &str, secs: f64) -> Option<&'static str> {
    match schemas::transition(kind)?.category {
        "motion" if secs >= 0.6 => Some("whoosh"),
        "motion" | "wipe" => Some("swish"),
        "stylize" if kind.contains("glitch") => Some("glitch"),
        "stylize" => Some("whoosh"),
        _ => None,
    }
}
/// The sound of a title that comes in this way.
fn of_title(anim: &str) -> Option<&'static str> {
    Some(match anim {
        "pop" | "word_pop" | "scale" | "bounce" | "rubber" | "spin" => "pop",
        "impact" | "word_impact" | "drop" | "squash" => "hit",
        "typewriter" | "typewriter_cursor" => "typing",
        "glitch" | "decode" | "flicker" => "glitch",
        "slide_left" | "slide_right" | "slide_up" | "slide_down" | "wipe" | "wipe_center" | "wipe_up" | "reveal_up" | "reveal_down" | "swing" | "stretch" | "alternate" | "flip" => "swish",
        _ => return None,
    })
}
struct Wanted {
    sound: &'static sfx::Sound,
    /// Where it is loudest, or where it begins (typing).
    at: Time,
    /// As long as that, at most.
    most: Option<Time>,
    of: String,
}
fn wanted(s: &Sequence, on: &[String]) -> Vec<Wanted> {
    let has = |k: &str| on.is_empty() || on.iter().any(|x| x == k);
    let sound = |id: &str| sfx::SOUNDS.iter().find(|s| s.id == id);
    let mut v = vec![];
    for c in s.video.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(|c| c.enabled) {
        if let Some(h) = c.head.as_ref().filter(|h| has("transitions") && !h.off && h.dur.0 > 0)
            && let Some(x) = of_transition(&h.kind, h.dur.secs()).and_then(sound)
        {
            let at = c.start + h.dur.mul_f64(0.5 - h.align as f64);
            v.push(Wanted { sound: x, at: at.max(Time::ZERO), most: None, of: format!("{} at clip:{}", h.kind, c.id) })
        }
        if c.kind == ClipKind::Title && has("titles") {
            let sc = schemas::title();
            let anim = schemas::TITLE_ANIMS.get(c.gen_params.float(sc, "anim_in", Time::ZERO) as usize).map_or("none", |x| x.id);
            let secs = c.gen_params.float(sc, "anim_in_dur", Time::ZERO) as f64;
            if let Some(x) = of_title(anim).and_then(sound) {
                let typed = x.id == "typing";
                let at = c.start + if typed { Time::ZERO } else { Time::from_secs((secs * 0.35).min(0.3)) };
                v.push(Wanted { sound: x, at, most: typed.then(|| Time::from_secs(secs.max(0.2)).min(c.dur)), of: format!("{anim} of clip:{}", c.id) })
            }
        }
    }
    v.sort_by_key(|w| w.at);
    v
}
/// Seconds into a sound that comes with Pounce where it is loudest.
fn loudest(s: &sfx::Sound) -> Time {
    Time::from_secs(sounds::loudest(sfx::make(s.id).unwrap_or_default().as_flattened(), 2, sfx::RATE))
}
fn accent(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let on = a.strings("on");
    for x in &on {
        ensure!(matches!(x.as_str(), "transitions" | "titles"), "on: '{x}' is neither transitions nor titles")
    }
    let volume = a.f64("volume").unwrap_or(-10.0);
    let all = wanted(&seq, &on);
    let p = app.project();
    // what is there already: sounds that come with Pounce, by the names of their files
    let names: Vec<(String, Time)> = sfx::SOUNDS.iter().map(|s| (format!("{} {}", s.en, s.zh), loudest(s))).collect();
    let there: Vec<Time> = seq.audio.iter().flat_map(|t| &t.clips).filter_map(|c| {
        let n = file_stem(&p.media.get(&c.media)?.path).to_string();
        let peak = names.iter().find(|x| n == x.0)?.1;
        Some(c.start + (if n.starts_with("Typing") { Time::ZERO } else { peak } - c.src_in).max(Time::ZERO))
    }).collect();
    let near = Time::from_secs(0.3);
    let new: Vec<&Wanted> = all.iter().filter(|w| !there.iter().any(|t| (*t - w.at).abs() < near)).collect();
    let mut files: std::collections::BTreeMap<&str, (MediaItem, Time)> = Default::default();
    for w in &new {
        if !files.contains_key(w.sound.id) {
            files.insert(w.sound.id, (pn_engine::import::item(&beside(app, a, w.sound)?)?, if w.sound.id == "typing" { Time::ZERO } else { loudest(w.sound) }));
        }
    }
    let had = all.len() - new.len();
    if new.is_empty() {
        return Ok(json!({"placed": [], "had": had, "note": if had > 0 { "every transition and title that moves has its sound already" } else { "no transition and no title of the timeline moves: dissolves and fades stay silent" }}).into());
    }
    let (placed, info) = app.mutate(a, "Add sounds", |p| {
        let gone = p.trashed_bins();
        let mut ids: std::collections::BTreeMap<&str, Id> = Default::default();
        for (k, (item, _)) in &files {
            let id = match p.media.values().find(|m| m.path == item.path && !gone.contains(&m.bin)).map(|m| m.id) {
                Some(id) => id,
                None => {
                    let b = super::produce::bin(p, "Sounds");
                    p.add_media(MediaItem { bin: b, ..item.clone() })
                }
            };
            ids.insert(k, id);
        }
        let mut out = vec![];
        for w in &new {
            let (item, peak) = &files[w.sound.id];
            let len = item.info.audio.first().map(|x| x.duration).context("no sound")?;
            let (start, head) = if w.at >= *peak { (w.at - *peak, Time::ZERO) } else { (Time::ZERO, *peak - w.at) };
            let end = w.most.map_or(len, |m| (head + m).min(len));
            let free = |t: &Track| !t.locked && t.name == TRACK && t.clips.iter().all(|x| x.end() <= start || x.start >= start + (end - head) + seq.rate.frame_dur());
            let track = p.seq(seq.id).context("timeline")?.audio.iter().find(|t| free(t)).map(|t| t.id);
            let track = match track {
                Some(t) => t,
                None => ed::add_track(p, seq.id, TrackKind::Audio, None, TRACK)?,
            };
            let src = SourceSpec { media: ids[w.sound.id], want_video: false, src_in: Some(head), src_out: Some(end), ..Default::default() };
            let id = *ed::place(p, seq.id, &src, PlaceMode::Overwrite, start, None, Some(track), None)?.audio.first().context("the sound was not placed")?;
            let k = p.clip_mut(seq.id, id)?;
            if w.most.is_some() {
                k.fade_out = Time::from_secs(0.06).min(k.dur)
            }
            crate::value::set(&mut k.audio, schemas::clip_audio(), "volume", &json!(volume), None, None)?;
            out.push(json!({"clip": cid(id), "sound": w.sound.id, "at": tc(&seq, w.at), "for": w.of}))
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"placed": placed, "had": had})).into())
}
/// The place `from` of a sound.
fn inside(a: &Args, len: Time) -> Result<Time> {
    let from = Time::from_secs(a.f64("from").unwrap_or(0.0));
    ensure!(from >= Time::ZERO && from < len, "from {} is not in the sound: it is {:.3} s long", from.secs(), len.secs());
    Ok(from)
}
fn add(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let path = match own(a)? {
        Some(s) => beside(app, a, s)?,
        None => abs_path(a.need("path")?),
    };
    let at = a.time("at", app, &seq)?.unwrap_or_else(|| app.playhead(&seq));
    let item = pn_engine::import::item(&path)?;
    let len = item.info.audio.first().map(|x| x.duration).with_context(|| format!("there is no sound in {}", path.display()))?;
    let sync = a.str("sync").unwrap_or("start");
    let peak = if sync == "mark" {
        inside(a, len)?
    } else if sync == "peak" {
        let m = MediaItem { id: u64::MAX >> 12, ..item.clone() };
        let x = app.engine.sound.assets.get(&m, 0, 48000).with_context(|| format!("{} cannot be read", path.display()))?;
        let n = x.frames().min(48000 * 600);
        x.wait_ready(n)?;
        let ch = x.channels() as usize;
        let mut buf = vec![0.0f32; n as usize * ch];
        x.read(0, &mut buf);
        Time::from_secs(sounds::loudest(&buf, ch, 48000))
    } else {
        Time::ZERO
    };
    let track = a.track("track", &seq)?;
    let mode = match a.str("mode") {
        Some("insert") => PlaceMode::Insert,
        Some("top") => PlaceMode::PlaceOnTop,
        Some("append") => PlaceMode::Append,
        Some(_) => PlaceMode::Overwrite,
        None if track.is_some() => PlaceMode::Overwrite,
        None => PlaceMode::PlaceOnTop,
    };
    // the loudest moment lies on `at`; what would be before the beginning of the timeline is trimmed
    let (start, head) = if at >= peak { (at - peak, Time::ZERO) } else { (Time::ZERO, peak - at) };
    let (placed, info) = app.mutate(a, "Add sound", |p| {
        // (what lies in the trash is not used again)
        let gone = p.trashed_bins();
        let media = match p.media.values().find(|m| m.path == item.path && !gone.contains(&m.bin)).map(|m| m.id) {
            Some(id) => id,
            None => {
                let b = match p.bins.iter().find(|b| b.name == "Sounds" && b.parent == 0 && !b.trash) {
                    Some(b) => b.id,
                    None => {
                        let id = p.new_id();
                        p.bins.push(Bin { id, name: "Sounds".into(), ..Default::default() });
                        id
                    }
                };
                p.add_media(MediaItem { bin: b, ..item.clone() })
            }
        };
        let src = SourceSpec { media, want_video: false, src_in: Some(head), src_out: Some(len), ..Default::default() };
        let placed = ed::place(p, seq.id, &src, mode, start, None, track, None)?;
        let id = *placed.audio.first().context("the sound was not placed")?;
        let k = p.clip_mut(seq.id, id)?;
        // frames are too coarse for a sound that has to hit a moment; on sound tracks a clip may begin anywhere it is free
        if sync != "start" {
            let off = start - k.start;
            // (it was laid on the frame before and nothing of it is in front: then it begins between frames)
            let late = (off - k.src_in).max(Time::ZERO);
            (k.start, k.key_origin, k.dur) = (k.start + late, k.key_origin + late, k.dur - late);
            k.src_in = (k.src_in - off).max(Time::ZERO);
            k.dur = k.dur.min(len - k.src_in);
        }
        if let Some(v) = a.f64("volume") {
            crate::value::set(&mut k.audio, schemas::clip_audio(), "volume", &json!(v), None, None)?
        }
        let s = p.seq(seq.id).context("timeline")?;
        let (t, _, k) = s.find(id).context("clip")?;
        Ok(json!({"media": mid(media), "clip": cid(id), "track": s.track_label(t.id), "start": time_json(s, k.start), "peak_s": if sync == "peak" { peak.secs() } else { 0.0 }}))
    })?;
    Ok(with(info, placed).into())
}
