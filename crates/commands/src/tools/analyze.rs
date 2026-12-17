use super::*;
use pn_engine::{analysis, export::ExportSettings};
use pn_model::edit as ed;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "media_analyze", title: "Analyse media", zh: "素材分析", core: false, ro: false, destr: false, idem: true, ops: &["scene_cuts", "shots", "split_at_cuts", "subclips", "quality", "best_frames", "shot_type", "faces", "ocr", "slate", "objects", "look", "takes", "reframe", "palette", "sound", "ltc"],
            desc: "Analysis of pictures and sound. op=scene_cuts(ids, sensitivity 0..1) hard cuts and dissolves in source seconds (kind; of a dissolve its middle, from, to, frames) ; shots(ids, sensitivity) splits into shots and rates exposure, sharpness, motion, clipping and an overall keeper score (rough-cut material) ; split_at_cuts(clips, sensitivity, handles=open|freeze, cuts?) blades timeline clips at detected cuts, or at those of them that cuts names (source seconds, as scene_cuts gave them: the list that was looked through); freeze: every piece is a subclip of its scene, so that trims stop there and transitions hold its first and last frame in place of the next scene ; subclips(ids, sensitivity, cuts?, bin?) every scene a subclip of its own, in a bin named after the recording. These look at what is in the picture and take ids (with from, to in source seconds) or clips, and step (every n-th frame): quality per shot: sharpness, exposure, shake in px of a 1080-line picture, closed eyes, flaws, keeper 0..1, best frame ; best_frames(count) that differ from each other ; shot_type per shot: size (extreme_wide .. extreme_close), people, camera moves (pan, tilt, zoom, push, truck, handheld), colors (up to five dominant ones with their share of its pictures) ; faces(names?: {\"1\": \"Anna\"}) followed and grouped by person across all the footage; names, by the numbers that it gave for the same ids, are kept with the media and found by person:Anna, and bin_auto makes bins of them; who is not among them keeps the name they have, \"\" takes one away, named says what changed ; ocr(languages, write) text on screen with its time and place ; slate(languages, window seconds at head and tail) scene, take, roll ; objects(count, write) things with their times and places, and what the pictures are of ; look is both in one ; takes(ids?, lines?) ranks the readings of every line that is said more than once (or of lines), by how it is said (words, begun again, fillers), focus, where they look and sound, each with its reasons and with what could not be judged; needs transcripts ; write=true of ocr, objects and look keeps them with the media: media_search(mode=seen), the search of the pool and smart bins (seen:exit) find them ; reframe(aspect: [\"9:16\", \"1:1\", \"4:5\"], margin, max_zoom, pan, tilt) position and zoom keyframes that keep the subject in frames of other shapes. palette(at? = playhead, count = 5, add?, dur?) the colours that stand for the frame of the timeline, with their share; add=true lays them over it as a palette. sound(ids or clips, from, to, write) what is heard: speech, music, crowd (people who say nothing: applause, laughter, a hall), effects, silence, by parts with how sure it is and what it is like, the share of each, and what it is in the main; write=true keeps that with the media (metadata sound.*), for searches and smart bins: sound:speech. ltc(ids, channel?, from, to, write) the time code (SMPTE LTC) that a channel of the sound carries, at 23.976 to 60 frames (above 30 a word is a pair), drop frame too: its rate and what decided it, the start timecode of the recording, where it could not be read (dropouts) and where it jumps; channel counts the channels of all streams from 1, none: the one with code; write=true makes it the start timecode of the media.",
            schema: || obj(json!({"ids": strs("media ids"), "clips": clips_s(), "sensitivity": num("0 strict .. 1 sensitive, default 0.5"), "names": free("faces: {number: name}."), "cuts": nums("split_at_cuts, subclips: seconds of the source; only there."), "bin": st("subclips: bin."), "handles": en(&["open", "freeze"], "split_at_cuts: what lies beyond a piece (default open: the next scene)."), "from": dur_s("Start in the source."), "to": dur_s("End in the source."), "step": int("Every n-th frame."), "write": boolean("quality, best_frames, shot_type, slate, sound of ids: keep the result with the media (metadata quality.*, shot.*, slate.*, sound.*); ocr, objects, look: keep what is seen."), "count": int("How many."), "lines": strs("takes: lines that are looked for; none: what is said again."), "languages": strs("zh-Hans, zh-Hant, en-US (default all three), ..."), "window": num("slate: seconds at head and tail, default 15."), "aspect": strs("Shapes, width:height."), "margin": num("reframe: space around the subject, 0..0.45."), "max_zoom": num("reframe: how close it may go, default 1."), "pan": boolean("reframe: may move sideways."), "tilt": boolean("reframe: may move up and down."), "timeline": tl_s(), "at": time_s(), "add": boolean("palette: place it on the timeline."), "channel": int("ltc: channel of the sound, from 1 over all streams; none: the one with code."), "dur": dur_s("palette: how long it stands, default 5 s.")})), run: analyze }.into(),
        D { name: "media_proxy", title: "Proxies", zh: "代理", core: false, ro: false, destr: false, idem: true, ops: super::proxies::OPS,
            desc: super::proxies::DESC, schema: super::proxies::schema, run: super::proxies::run }.into(),
        D { name: "media_transcode", title: "Transcode media", zh: "转码", core: false, ro: false, destr: false, idem: false, ops: &["start", "status"],
            desc: "Full-size copies in an editing codec, camera code values, timecode and sound kept; the original file is not touched. op=start(ids, codec=prores422, to?=folder, beside the original by default in 'Transcoded', replace?) returns jobs ; with deblur (how long the shutter was open, % of a frame) the copy is one in which the blur of what moves is taken back along its motion, in 'Deblurred' (no model: what is gone stays gone; the effect motion_deblur does the same on a clip) ; status adds finished files to the bin of their original, or with replace makes the original item use the new file, and lists what still renders.",
            schema: || obj(json!({"ids": strs("media ids"), "codec": en(&["prores422_proxy", "prores422_lt", "prores422", "prores422_hq", "prores4444", "hevc10"], "Codec."), "to": st("Folder."), "deblur": num("start: takes back motion blur; how long the shutter was open, 5 to 100 % of a frame."), "replace": boolean("Use the new file in place of the original.")})), run: transcode }.into(),
    ]
}
/// Transcodes that are being rendered: what each becomes when it is done.
struct Pending {
    /// The application that started it (`App::session`): the list is of the process, and another application in it, with a copy of the project
    /// perhaps, has nothing to do with it.
    app: u64,
    /// The project whose media it is (`Document::opened`, and its name): numbers of media mean nothing in another one, also not in a copy of
    /// it, or in the same file opened again.
    opened: u64,
    uuid: String,
    project: String,
    job: Id,
    media: Id,
    path: std::path::PathBuf,
    replace: bool,
    /// What of the recording is not in it.
    left: Vec<String>,
}
static PENDING: std::sync::Mutex<Vec<Pending>> = std::sync::Mutex::new(vec![]);
fn transcode(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    if a.op() == "start" {
        // a copy in which the blur of what moves is taken back along its motion
        let fx = match a.f64("deblur") {
            Some(shutter) => {
                let mut f = Effect::new(1, "motion_deblur");
                let d = schemas::video_fx("motion_deblur").context("effect")?;
                f.params.set_json(d, "shutter", &json!(shutter), None)?;
                f.params.set_json(d, "steps", &json!(12), None)?;
                Some(f)
            }
            None => None,
        };
        let (codec, folder) = if fx.is_some() { ("prores422_hq", "Deblurred") } else { ("prores422", "Transcoded") };
        let jobs = copies(app, a, &p, codec, folder, fx.as_ref())?;
        return Ok(json!({"jobs": jobs, "note": "call media_transcode(op=status) when done to add the files"}).into());
    }
    let (mut added, mut failed, mut rendering, mut elsewhere) = (vec![], vec![], vec![], vec![]);
    let mut list: Vec<Pending> = {
        let mut all = PENDING.lock().unwrap();
        let (mine, others) = std::mem::take(&mut *all).into_iter().partition(|x: &Pending| x.app == app.session);
        *all = others;
        mine
    };
    list.retain_mut(|x| {
        let st = app.engine.exporter.status(x.job);
        // of another project: nothing is done here, and it is said where its file is
        if Some(x.opened) != bound::opened() || x.uuid != p.uuid {
            let state = st.as_ref().map_or("gone", |s| if s.live() { "rendering" } else if s.state == JobState::Done { "done" } else { "failed" });
            elsewhere.push(json!({"project": x.project, "path": st.as_ref().map(|s| s.path.clone()).filter(|p| !p.is_empty()).unwrap_or_else(|| x.path.to_string_lossy().into_owned()), "state": state, "reason": "it was started for a project that is not open any more: media_import(paths) brings the file in where it is wanted"}));
            return true;
        }
        if let Some(s) = st.as_ref().filter(|s| s.state == JobState::Done && !s.path.is_empty()) {
            // the name may have got a number
            x.path = s.path.clone().into();
        }
        match st {
            Some(s) if s.live() => {
                rendering.push(json!({"media": mid(x.media), "path": x.path}));
                true
            }
            Some(s) if s.state != JobState::Done => {
                failed.push(json!({"media": mid(x.media), "path": x.path, "error": s.error}));
                false
            }
            _ => {
                let r = take_transcode(app, c, a, x);
                match r {
                    Ok(v) => added.push(v),
                    Err(e) => failed.push(json!({"media": mid(x.media), "path": x.path, "error": format!("{e:#}")})),
                }
                false
            }
        }
    });
    PENDING.lock().unwrap().extend(list);
    let mut o = json!({"added": added, "failed": failed, "rendering": rendering});
    if !elsewhere.is_empty() {
        o["not_applied"] = json!(elsewhere)
    }
    Ok(o.into())
}
/// Copies of media in their own codes, with an effect or without one: jobs that are waited for (`transcode` op=status).
fn copies(app: &App, a: &Args, p: &ProjectRef, codec: &str, folder: &str, fx: Option<&Effect>) -> Result<Vec<Value>> {
    let ids: Vec<Id> = a.ids("ids", "media")?;
    ensure!(!ids.is_empty(), "'ids' is required (media:7, ...)");
    // before the first of them begins
    crate::there::media(p, &ids)?;
    let codec = serde_json::from_value(json!(a.str("codec").unwrap_or(codec)))?;
    let mut jobs = vec![];
    for id in ids {
        let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
        ensure!(m.info.has_video() && !m.info.is_still(), "{} has no moving picture", m.name);
        let (proj, seq) = analysis::source_timeline(p, m);
        let seq = match fx {
            Some(f) => {
                let mut s = (*seq).clone();
                s.video.iter_mut().for_each(|t| Arc::make_mut(t).clips.iter_mut().for_each(|c| Arc::make_mut(c).fx.push(f.clone())));
                Arc::new(s)
            }
            None => seq,
        };
        let (set, left) = pn_engine::carry::transcode::settings(m, codec);
        let src = std::path::Path::new(&m.path);
        let dir = match a.str("to") {
            Some(t) => abs_path(t),
            None => src.parent().unwrap_or(std::path::Path::new("/")).join(folder),
        };
        let path = pn_engine::job::free_path(&dir.join(format!("{}.mov", file_stem(&m.path))));
        crate::files::allowed(app, &path, false)?;
        let job = app.engine.exporter.add_snapshot(proj, seq, &path, set, false)?;
        let mut o = json!({"media": mid(id), "job": format!("job:{job}"), "path": path});
        if !left.is_empty() {
            o["left_out"] = json!(left)
        }
        jobs.push(o);
        PENDING.lock().unwrap().push(Pending { app: app.session, opened: bound::opened().unwrap_or_default(), uuid: p.uuid.clone(), project: p.name.clone(), job, media: id, path, replace: a.bool("replace") == Some(true), left });
    }
    Ok(jobs)
}
fn take_transcode(app: &App, _c: &Ctx, a: &Args, x: &Pending) -> Result<Value> {
    let mut m = pn_engine::import::item(&x.path)?;
    let old = app.project().media.get(&x.media).cloned().with_context(|| format!("no media:{}", x.media))?;
    if x.replace {
        ensure!(x.left.is_empty(), "the copy has not all of the recording and is not linked: {}", x.left.join("; "));
        pn_engine::carry::transcode::fits(&old.info, &m.info)?
    }
    // the picture still has the camera's code values
    m.info.color_space = old.info.color_space.clone();
    m.info.color_confidence = old.info.color_confidence;
    m.info.color_reason = old.info.color_reason.clone();
    // and what the camera wrote about the take
    for (k, v) in old.info.meta.iter().filter(|(k, _)| !k.starts_with("ftyp") && !k.starts_with("video.") && k.as_str() != "encoder") {
        m.info.meta.entry(k.clone()).or_insert_with(|| v.clone());
    }
    if x.replace {
        let link = |p: &mut Project| {
            let was = p.clone();
            let k = p.media_mut(x.media)?;
            k.path = m.path.clone();
            k.info = m.info.clone();
            k.proxy_path.clear();
            pn_engine::carry::tied::keep(&was, p, x.media, Time::ZERO);
            Ok(())
        };
        super::manage::go_along(app, std::iter::once((x.media, Time::ZERO)), &link);
        app.mutate(a, "Transcode", &link)?;
        return Ok(json!({"media": mid(x.media), "from": mid(x.media), "path": x.path}));
    }
    let (id, _) = app.mutate(a, "Transcode", |p| {
        m.bin = old.bin;
        m.color_space_override = old.color_space_override.clone();
        m.range_override = old.range_override;
        m.pipeline = old.pipeline.clone();
        Ok(p.add_media(m.clone()))
    })?;
    Ok(json!({"media": mid(id), "from": mid(x.media), "path": x.path}))
}
fn analyze(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "palette" {
        return super::palette::run(app, a);
    }
    if a.op() == "sound" {
        return super::sound_kinds::run(app, c, a);
    }
    if a.op() == "ltc" {
        return super::ltc::run(app, c, a);
    }
    if super::vision::look::OPS.contains(&a.op()) {
        return super::vision::look::run(app, c, a);
    }
    let p = app.project();
    let sens = a.f64("sensitivity").unwrap_or(0.5) as f32;
    let fs = &app.engine.frames;
    let prog = |x: f64| (c.progress)(x, "analysing");
    let chosen: Option<Vec<f64>> = a.get("cuts").map(|_| a.list("cuts").iter().filter_map(Value::as_f64).collect());
    ensure!(chosen.is_none() || a.op() == "subclips" || a.op() == "split_at_cuts", "cuts is for split_at_cuts and subclips");
    // where the scenes of a recording change: those that somebody chose, else what is found
    let changes = |m: &MediaItem| -> Result<Vec<f64>> {
        match &chosen {
            Some(v) => {
                let end = pn_engine::carry::needs::length(m).secs();
                if let Some(t) = v.iter().find(|t| **t <= 0.0 || **t >= end) {
                    bail!("cuts: {t:.3} s is not inside of '{}' ({end:.3} s)", m.name)
                }
                Ok(v.clone())
            }
            None => Ok(analysis::scene_cuts(fs, &p, m, sens, &prog, &|| (c.cancelled)())?.into_iter().map(|x| x.t).collect()),
        }
    };
    if a.op() == "subclips" {
        return subclips(app, a, &p, &changes);
    }
    if a.op() == "split_at_cuts" {
        let seq = app.seq(a)?;
        let clips = a.need_clips("clips", app, &seq)?;
        let freeze = a.str("handles") == Some("freeze");
        let mut at: Vec<(Id, Time)> = vec![];
        // of every recording where its scenes begin and end, in its own frames
        let mut scenes: std::collections::HashMap<Id, Vec<Time>> = Default::default();
        for id in &clips {
            let k = seq.clip(*id).unwrap();
            let Some(m) = p.media.get(&k.media).filter(|m| m.info.has_video()) else { continue };
            let found = changes(m)?;
            let [lo, hi] = m.limit.unwrap_or([Time::ZERO, pn_engine::carry::needs::length(m)]);
            let mut ends = vec![lo, hi];
            ends.extend(found.iter().map(|x| m.info.video[0].rate.snap(Time::from_secs(*x))).filter(|t| *t > lo && *t < hi));
            ends.sort();
            scenes.insert(k.media, ends);
            for cut in found {
                // the first picture of the next scene: the frame on it or behind it
                let first = |t: Time| seq.rate.snap_down(t + seq.rate.frame_dur() - Time(1));
                at.extend(k.moments(Time::from_secs(cut)).into_iter().map(|t| (*id, first(t))));
            }
        }
        let n = at.len();
        let mut left = bound::Left::default();
        let r = app.mutate(a, "Split at cuts", |p| {
            let mut v = vec![];
            at.sort_by_key(|x| x.1);
            for id in &clips {
                if at.iter().any(|x| x.0 == *id) && left.clip(p, &seq, *id, bound::Same::Place).is_none() {
                    at.retain(|x| x.0 != *id)
                }
            }
            left.some(at.len())?;
            let mut cur: std::collections::HashMap<Id, Id> = Default::default();
            let mut whole: Vec<Id> = vec![];
            for (id, t) in &at {
                let now = *cur.get(id).unwrap_or(id);
                if p.seq(seq.id).and_then(|s| s.clip(now)).is_some_and(|k| *t > k.start && *t < k.end()) {
                    let r = ed::split_clip(p, seq.id, now, *t, true)?;
                    cur.insert(*id, r);
                    v.push(cid(r));
                    whole.extend([now, r]);
                }
            }
            if freeze {
                whole.sort();
                whole.dedup();
                for id in &whole {
                    within_scene(p, seq.id, *id, &scenes)?
                }
            }
            Ok(v)
        });
        let (ids, info) = bound::kept(r, || format!("{n} cuts were found; media_analyze(op=scene_cuts) of the media says where"))?;
        let mut o = with(info, json!({"cuts": n, "new_clips": ids}));
        left.say(&mut o);
        return Ok(o.into());
    }
    let ids: Vec<Id> = a.ids("ids", "media")?;
    ensure!(!ids.is_empty(), "ids is required");
    crate::there::media(&p, &ids)?;
    let mut out = vec![];
    for id in ids {
        let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
        ensure!(m.info.has_video(), "media:{id} has no video");
        out.push(if a.op() == "shots" {
            json!({"media": mid(id), "name": m.name, "shots": analysis::shots(fs, &p, m, sens, &prog, &|| (c.cancelled)())?})
        } else {
            json!({"media": mid(id), "name": m.name, "cuts": analysis::scene_cuts(fs, &p, m, sens, &prog, &|| (c.cancelled)())?})
        });
    }
    Ok(json!({"results": out}).into())
}
/// Every scene of a recording becomes a subclip, all of them in one bin.
fn subclips(app: &App, a: &Args, p: &ProjectRef, changes: &dyn Fn(&MediaItem) -> Result<Vec<f64>>) -> Result<Out> {
    let ids: Vec<Id> = a.ids("ids", "media")?;
    ensure!(!ids.is_empty(), "ids is required");
    crate::there::media(p, &ids)?;
    ensure!(a.get("cuts").is_none() || ids.len() == 1, "cuts are those of one recording");
    let home = a.get("bin").map(|v| super::media::place_of(p, v)).transpose()?;
    let mut all: Vec<(Arc<MediaItem>, Vec<Time>)> = vec![];
    for id in &ids {
        let m = p.media.get(id).with_context(|| format!("no media:{id}"))?;
        let v = m.info.video.first().filter(|_| !m.info.is_still()).with_context(|| format!("media:{id} has no video"))?;
        let [lo, hi] = m.limit.unwrap_or([Time::ZERO, pn_engine::carry::needs::length(m)]);
        let mut ends = vec![lo, hi];
        ends.extend(changes(m)?.into_iter().map(|t| v.rate.snap(Time::from_secs(t))).filter(|t| *t > lo && *t < hi));
        ends.sort();
        ends.dedup();
        if ends.len() > 2 {
            all.push((m.clone(), ends))
        }
    }
    ensure!(!all.is_empty(), "no cuts were found: it is one scene");
    let (r, info) = app.mutate(a, "Subclips of scenes", |p| {
        let mut out = vec![];
        let mut made = home.unwrap_or(0);
        for (m, ends) in &all {
            let m = p.media.get(&m.id).cloned().with_context(|| format!("media:{} is gone", m.id))?;
            let bin = match home {
                Some(b) => b,
                None => {
                    let id = p.new_id();
                    p.bins.push(Bin { id, name: file_stem(&m.name).to_string(), parent: m.bin, ..Default::default() });
                    made = id;
                    id
                }
            };
            let digits = (ends.len() - 1).to_string().len().max(2);
            for (k, w) in ends.windows(2).enumerate() {
                let mut n = MediaItem::clone(&m);
                (n.id, n.name, n.bin, n.limit, n.order) = (p.new_id(), format!("{} · {:0digits$}", m.name, k + 1), bin, Some([w[0], w[1]]), 0.0);
                (n.mark_in, n.mark_out, n.sound_in, n.sound_out) = (None, None, None, None);
                out.push(json!({"media": mid(p.add_media(n)), "in_s": super::packages::round(w[0]), "out_s": super::packages::round(w[1])}));
            }
        }
        Ok((out, made))
    })?;
    Ok(with(info, json!({"subclips": r.0, "bin": format!("bin:{}", r.1)})).into())
}
/// A piece becomes one of a subclip of its scene, its sound with it: one that is there already, or a new one.
fn within_scene(p: &mut Project, seq: Id, id: Id, scenes: &std::collections::HashMap<Id, Vec<Time>>) -> Result<()> {
    let s = p.seq(seq).cloned().context("the timeline is gone")?;
    let Some(c) = s.clip(id).cloned() else { return Ok(()) };
    let (Some(ends), Some(m)) = (scenes.get(&c.media), p.media.get(&c.media).cloned()) else { return Ok(()) };
    // (a frame of it: at its edges the rounding of a speed decides)
    let mid = c.source_time(s.rate.snap_down(c.start + c.dur / 2));
    let i = ends.partition_point(|t| *t <= mid).clamp(1, ends.len() - 1) - 1;
    let limit = Some([ends[i], ends[i + 1]]);
    if m.limit == limit {
        return Ok(());
    }
    let same = |x: &MediaItem| x.limit == limit && MediaItem { id: m.id, name: m.name.clone(), bin: m.bin, order: m.order, limit: m.limit, mark_in: m.mark_in, mark_out: m.mark_out, sound_in: m.sound_in, sound_out: m.sound_out, ..x.clone() } == *m;
    let there = p.media.values().find(|x| x.path == m.path && same(x)).map(|x| x.id);
    let item = match there {
        Some(i) => i,
        None => {
            let taken = |n: &str| p.media.values().any(|m| m.name == n);
            let name = (i + 1..).map(|k| format!("{} · {k}", m.name)).find(|n| !taken(n)).unwrap_or_default();
            let mut n = MediaItem::clone(&m);
            (n.id, n.name, n.limit, n.order) = (p.new_id(), name, limit, 0.0);
            (n.mark_in, n.mark_out, n.sound_in, n.sound_out) = (None, None, None, None);
            p.add_media(n)
        }
    };
    for t in p.seq_mut(seq)?.tracks_mut() {
        let of = |x: &ClipRef| x.id == id || c.link != 0 && x.link == c.link && x.kind == ClipKind::Media && x.media == c.media;
        if t.clips.iter().any(of) {
            for x in Arc::make_mut(t).clips.iter_mut().filter(|x| of(x)) {
                Arc::make_mut(x).media = item
            }
        }
    }
    pn_model::edit::settle_sequence(p, seq);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A transcode belongs to the project whose media it is, by identity: a copy with the same ids, or the same file opened again, is another one.
    /// Its `status` leaves the transcode alone and says where the file is.
    #[test]
    fn transcodes_belong_to_their_project() {
        let app = App::new(pn_engine::Engine::new());
        let here = |x: u64| Pending { app: app.session, opened: x, uuid: app.project().uuid.clone(), project: format!("film {}", std::process::id()), job: 6, media: 1, path: "/no/such.mov".into(), replace: true, left: vec![] };
        let ours = |r: &Value| r["not_applied"].as_array().map_or(0, |v| v.iter().filter(|x| x["project"] == format!("film {}", std::process::id())).count());
        PENDING.lock().unwrap().push(here(app.engine.doc.opened()));
        // the same project, and the same file, opened again
        app.engine.doc.reset((*app.project()).clone());
        for _ in 0..2 {
            let r = app.call(&Ctx::none(), "media_transcode", json!({"op": "status"})).map(|o| o.json).unwrap();
            assert!(r["added"].as_array().unwrap().is_empty() && r["failed"].as_array().unwrap().is_empty() && ours(&r) == 1, "{r}");
            assert!(r["not_applied"].to_string().contains("/no/such.mov") && r["not_applied"].to_string().contains("media_import"), "{r}");
        }
        // its own project takes it, and says that the file is not there
        PENDING.lock().unwrap().retain(|x| x.uuid != app.project().uuid);
        PENDING.lock().unwrap().push(here(app.engine.doc.opened()));
        let r = app.call(&Ctx::none(), "media_transcode", json!({"op": "status"})).map(|o| o.json).unwrap();
        assert!(r["failed"].as_array().unwrap().len() == 1 && ours(&r) == 0, "{r}");
    }
    /// Two applications in one process with copies of one project (the same uuid, ids and opening): the status of the one says nothing of what the
    /// other started, and leaves it for that one.
    #[test]
    fn a_transcode_is_of_the_application_that_started_it() {
        let _home = Home::new();
        let p = Project { uuid: new_uuid(), ..Default::default() };
        let (one, other) = (App::new(pn_engine::Engine::with(Document::new(p.clone()))), App::new(pn_engine::Engine::with(Document::new(p))));
        let path = format!("/no/such/{}-{}.mov", one.session, std::process::id());
        PENDING.lock().unwrap().push(Pending { app: one.session, opened: one.engine.doc.opened(), uuid: one.project().uuid.clone(), project: "copy".into(), job: 6, media: 1, path: path.clone().into(), replace: true, left: vec![] });
        let status = |a: &App| a.call(&Ctx::none(), "media_transcode", json!({"op": "status"})).map(|o| o.json).unwrap().to_string();
        let said = status(&other);
        assert!(!said.contains(&path), "the other application took it: {said}");
        let said = status(&one);
        assert!(said.contains(&path) && said.contains("failed"), "{said}");
    }
}
