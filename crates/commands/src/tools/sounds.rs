//! Sound library: folders of effects and music, search, tags, listening, putting on the timeline.
use super::*;
use pn_audio::Assets;
use pn_engine::playback::Program;
use pn_engine::sounds::{self, Query, SoundFile};
use pn_model::edit::{self as ed, PlaceMode, SourceSpec};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "sound_library", title: "Sound library", zh: "音效库", core: false, ro: false, destr: false, idem: true, ops: &["state", "index", "search", "tag", "forget", "audition", "stop", "add"],
            desc: "Sound effects and music of this Mac. op=state ; index(paths?) looks through folders (again): names, lengths, broadcast and iXML descriptions; files stay where they are ; search(text, shorter?, longer?, channels?, favourite?, folder?, limit=50): every word must be found in name, tags, folder or description, Chinese and English names of everyday sounds find each other (门 = door) ; tag(paths, add?, remove?, favourite?) ; forget(path) ; audition(path, from?) plays one in the source viewer, stop ends it ; add(path, at=playhead, track?, sync=start|peak|mark, mode=overwrite|insert|top|append, volume?) imports it and puts it on the timeline; sync=peak lays its loudest moment on `at`, sync=mark the place `from`; append puts it behind the last clip of the track.",
            schema: || obj(json!({"paths": strs("Folders (index) or sounds (tag)."), "path": st("A sound, or an indexed folder (forget)."), "text": st("Words."), "shorter": num("Seconds."), "longer": num("Seconds."), "channels": int("1 or 2."), "favourite": boolean("Only favourites (search), or sets the mark (tag)."), "folder": st("Begins with."), "limit": int("At most."), "add": strs("Tags."), "remove": strs("Tags."), "from": num("Seconds into the sound: where audition begins, what sync=mark lays on `at`."), "at": time_s(), "track": st("Audio track; default: the first free one."), "sync": en(&["start", "peak", "mark"], "What lies on `at`."), "mode": en(&["overwrite", "insert", "top", "append"], "top = first free track (default without track)."), "volume": num("dB."), "timeline": tl_s()})), run }.into(),
    ]
}
fn one(s: &SoundFile) -> Value {
    let mut o = json!({"path": s.path, "name": s.name, "folder": s.folder, "seconds": (s.seconds * 100.0).round() / 100.0, "channels": s.channels, "rate": s.rate});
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
    match a.op() {
        "state" => {
            let l = sounds::library();
            let mut tags: std::collections::BTreeMap<&str, usize> = Default::default();
            l.sounds.iter().flat_map(|s| &s.tags).for_each(|t| *tags.entry(t).or_default() += 1);
            Ok(json!({"folders": l.roots, "sounds": l.sounds.len(), "favourites": l.sounds.iter().filter(|s| s.favourite).count(), "tags": tags}).into())
        }
        "index" => {
            let r = sounds::index(&a.strings("paths"), &|x| (c.progress)(x, "looking at sounds"), &|| (c.cancelled)())?;
            Ok(json!({"found": r.found, "added": r.added, "updated": r.updated, "gone": r.gone, "failed": r.failed.iter().take(50).map(|f| json!({"path": f.0, "reason": f.1})).collect::<Vec<_>>(), "failures": r.failed.len()}).into())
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
            let path = abs_path(a.need("path")?);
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
/// The place `from` of a sound.
fn inside(a: &Args, len: Time) -> Result<Time> {
    let from = Time::from_secs(a.f64("from").unwrap_or(0.0));
    ensure!(from >= Time::ZERO && from < len, "from {} is not in the sound: it is {:.3} s long", from.secs(), len.secs());
    Ok(from)
}
fn add(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let path = abs_path(a.need("path")?);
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
