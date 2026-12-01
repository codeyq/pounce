//! Render in place: a clip becomes the movie of what it shows (its effects, grade, transform, speed), with handles; the clip it was comes back when
//! asked. What it was is kept with the new media item, so it survives saving and every edit of the new clip.
use super::*;
use pn_engine::export::ExportSettings;
use pn_model::edit as ed;
use pn_render::{Quality, RenderOpts};
use std::path::PathBuf;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "render_in_place", title: "Render in place", zh: "原位渲染", core: false, ro: false, destr: false, idem: false, ops: &["start", "status", "revert"],
            desc: "Bakes clips to new media. op=start(clips, codec=prores422_hq|prores4444|prores422, handles=frames at both ends (default 24), to?=folder, beside the project by default) renders each clip as it looks in its frame (effects, grade, stabilisation, transform, speed; not its opacity, blend mode, fades and transitions, which stay on the clip) and returns jobs ; status puts the finished ones in the place of their clips, as one step ; revert(clips) brings the clips back as they were, at the place and length the rendered ones have now. Clips that do not fill the frame, and projects with a look for everything, are refused with the reason.",
            schema: || obj(json!({"clips": clips_s(), "codec": en(&["prores422", "prores422_hq", "prores4444"], "Codec."), "handles": int("Frames before and after."), "to": st("Folder."), "timeline": tl_s()})), run }.into(),
    ]
}
struct Pending {
    project: String,
    seq: Id,
    job: Id,
    path: PathBuf,
    handle: Time,
    /// The clip as it was rendered.
    clip: ClipRef,
    /// And the recordings it showed.
    of: u64,
}
static PENDING: std::sync::Mutex<Vec<Pending>> = std::sync::Mutex::new(vec![]);
fn pending() -> std::sync::MutexGuard<'static, Vec<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}
/// What stays on the clip.
fn bare(c: &Clip) -> Clip {
    let mut x = Clip {
        fade_in: Time::ZERO,
        fade_out: Time::ZERO,
        fade_in_part: Default::default(),
        fade_out_part: Default::default(),
        head: None,
        tail: None,
        link: 0,
        markers: vec![],
        versions: vec![],
        afx: vec![],
        audio: ParamSet::default(),
        ..c.clone()
    };
    for k in ["opacity", "blend", "fade_curve"] {
        x.video.reset(k);
    }
    x
}
fn plain(c: &Clip) -> bool {
    !c.reverse && !c.freeze && c.remap.len() < 2 && c.speed > 0.0
}
/// The clip alone on a timeline of its own, with handles as far as there is material.
fn alone(p: &Project, seq: &Sequence, c: &Clip, want: i64) -> (Project, SequenceRef, Time) {
    let fd = seq.rate.frame_dur();
    let mut h = Time::ZERO;
    if plain(c) && c.kind == ClipKind::Media && want > 0 {
        let head = ed::handle_head(p, c);
        let tail = ed::handle_tail(p, c);
        let n = [want, seq.rate.to_frame(head), seq.rate.to_frame(tail)].into_iter().min().unwrap_or(0).max(0);
        h = fd * n;
    }
    let mut x = bare(c);
    (x.start, x.dur) = (Time::ZERO, c.dur + h + h);
    if h.0 > 0 {
        x.src_in = c.src_in - h.mul_f64(c.speed);
        x.key_origin = c.key_origin - h;
    }
    let mut q = p.clone();
    let t = Track { id: q.new_id(), clips: vec![Arc::new(x)], ..Default::default() };
    let s = Sequence {
        id: 0,
        name: c.name.clone(),
        video: vec![Arc::new(t)],
        audio: vec![],
        subs: vec![],
        markers: vec![],
        mark_in: None,
        mark_out: None,
        grade: None,
        ..seq.clone()
    };
    let id = q.add_sequence(s);
    let s = q.seq(id).expect("just added").clone();
    (q, s, h)
}
fn fills_the_frame(app: &App, p: &ProjectRef, s: &SequenceRef) -> Result<bool> {
    let (w, h) = pn_engine::Engine::fit_size(s, 160, 160);
    let o = RenderOpts { transparent: true, exact: true, quality: Quality::Normal, ..RenderOpts::new(w, h) };
    let n = s.frame_count();
    for f in [0, n / 3, 2 * n / 3, n - 1] {
        let plan = pn_render::Plan::build(p, s, s.rate.from_frame(f), &o);
        let pic = app.engine.picture(&plan)?;
        pic.whole()?;
        let img = &pic.image;
        // the outermost pixels are mixed with what is beside them
        let inner = |i: usize| {
            let (x, y) = (i % w as usize, i / w as usize);
            x > 0 && y > 0 && x + 1 < w as usize && y + 1 < h as usize
        };
        if img.px.iter().enumerate().any(|(i, p)| inner(i) && p[3] < 0.999) {
            return Ok(false);
        }
    }
    Ok(true)
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    match a.op() {
        "start" => start(app, c, a, &p),
        "revert" => revert(app, a, &p),
        _ => status(app, a, &p),
    }
}
fn start(app: &App, _c: &Ctx, a: &Args, p: &ProjectRef) -> Result<Out> {
    let seq = app.seq(a)?;
    let ids = a.need_clips("clips", app, &seq)?;
    let codec = serde_json::from_value(json!(a.str("codec").unwrap_or("prores422_hq")))?;
    let dir = match a.str("to") {
        Some(t) => abs_path(t),
        None if !p.path.is_empty() => PathBuf::from(&p.path).parent().unwrap_or(std::path::Path::new("/")).join("Render in Place"),
        None => bail!("the project has no place yet: save it, or say where with 'to'"),
    };
    let mut plans = vec![];
    for id in ids {
        let (t, _, k) = seq.find(id).with_context(|| format!("no clip:{id}"))?;
        ensure!(t.kind == TrackKind::Video, "clip:{id} is no picture");
        ensure!(k.kind != ClipKind::Adjustment, "clip:{id} changes what is below it; there is nothing of its own to render");
        let m = MediaItem {
            pipeline: ColorPipeline { mode: PipelineMode::Managed, ..Default::default() },
            color_space_override: p.color_of(&seq).output.clone(),
            ..Default::default()
        };
        ensure!(
            p.resolve_pipeline(None, Some(&m)).look.is_empty(),
            "the project has a look for everything ({}): it would be applied twice. Set it on the clips, or on an adjustment clip",
            p.resolve_pipeline(None, Some(&m)).look
        );
        let (proj, s, h) = alone(p, &seq, k, a.i64("handles").unwrap_or(24));
        let proj = Arc::new(proj);
        ensure!(
            fills_the_frame(app, &proj, &s)?,
            "clip:{id} ('{}') does not fill the frame: what is below it would be lost. Put it into a compound clip with its background",
            k.name
        );
        plans.push((k.clone(), proj, s, h));
    }
    let mut jobs = vec![];
    for (k, proj, s, h) in plans {
        let safe: String = k.name.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '-' }).collect();
        let path =
            pn_engine::job::free_path(&dir.join(format!("{} {}.mov", if safe.trim().is_empty() { "clip" } else { safe.trim() }, k.id)));
        let set = ExportSettings { codec, audio: pn_media::AudioCodec::None, timecode_track: false, ..Default::default() };
        let job = app.engine.exporter.add_snapshot(proj, s, &path, set, false)?;
        jobs.push(json!({"clip": cid(k.id), "job": format!("job:{job}"), "path": path, "handles": seq.rate.to_frame(h)}));
        let of = pn_engine::reached::made_of(p, &k, TrackKind::Video);
        pending().push(Pending { project: p.uuid.clone(), seq: seq.id, job, path, handle: h, clip: k, of });
    }
    Ok(json!({"jobs": jobs, "note": "call render_in_place(op=status) when done to put them in place"}).into())
}
/// The clip that plays the movie in the place of `c`.
fn baked(c: &Clip, media: Id, handle: Time) -> Clip {
    let mut video = ParamSet::default();
    for k in ["opacity", "blend", "fade_curve"] {
        if let Some(v) = c.video.find(k) {
            let s = schemas::clip_video();
            let _ = match &v.keys {
                Some(keys) if !keys.is_empty() => video.set_keys(s, k, keys.to_vec()).and_then(|()| video.set_around(s, k, v.around)),
                _ => video.set(s, k, v.v, None),
            };
            let _ = video.set_off(s, k, c.video.is_off(k));
        }
    }
    Clip {
        kind: ClipKind::Media,
        media,
        sequence: 0,
        stream: 0,
        angle: 0,
        src_in: handle,
        speed: 1.0,
        reverse: false,
        freeze: false,
        remap: vec![],
        retime: RetimeMode::Nearest,
        video,
        fx: vec![],
        grade: None,
        versions: vec![],
        group: 0,
        gen_params: ParamSet::default(),
        generator: String::new(),
        // how the recording was read is in the picture
        input: Default::default(),
        stabilization: None,
        ..c.clone()
    }
}
fn status(app: &App, a: &Args, p: &ProjectRef) -> Result<Out> {
    let (mut done, mut failed, mut rendering) = (vec![], vec![], vec![]);
    let mut ready = vec![];
    let mut list = std::mem::take(&mut *pending());
    list.retain_mut(|x| {
        if x.project != p.uuid {
            return true;
        }
        let st = app.engine.exporter.status(x.job);
        if let Some(s) = st.as_ref().filter(|s| s.state == JobState::Done && !s.path.is_empty()) {
            x.path = s.path.clone().into();
        }
        match st {
            Some(s) if s.live() => {
                rendering.push(json!({"clip": cid(x.clip.id), "progress": s.progress}));
                return true;
            }
            Some(s) if s.state != JobState::Done => failed.push(json!({"clip": cid(x.clip.id), "error": s.error})),
            _ => {
                let now = p.seq(x.seq).and_then(|s| s.clip(x.clip.id).cloned());
                match now {
                    None => failed.push(json!({"clip": cid(x.clip.id), "error": "the clip is gone", "path": x.path})),
                    // where it is and how long does not matter to what was rendered
                    Some(n) if bare(&Clip { start: x.clip.start, ..(*n).clone() }) != bare(&x.clip) => failed
                        .push(json!({"clip": cid(x.clip.id), "error": "the clip was changed meanwhile; render it again", "path": x.path})),
                    Some(n) if pn_engine::reached::made_of(p, &n, TrackKind::Video) != x.of => failed
                        .push(json!({"clip": cid(x.clip.id), "error": "its media was replaced meanwhile; render it again", "path": x.path})),
                    Some(n) => match pn_engine::import::item(&x.path) {
                        Ok(m) => ready.push((x.seq, n, m, x.handle)),
                        Err(e) => failed.push(json!({"clip": cid(x.clip.id), "error": format!("{e:#}")})),
                    },
                }
            }
        }
        false
    });
    let dry = a.bool("dry_run") == Some(true);
    if !dry {
        pending().extend(list);
    }
    let mut out = json!({});
    if !ready.is_empty() {
        let (ids, info) = app.mutate(a, "Render in place", |p| {
            let mut v = vec![];
            for (seq, c, m, h) in &ready {
                let mut m = m.clone();
                m.name = format!("{} (rendered)", c.name);
                m.color_space_override = p.seq(*seq).map_or_else(|| p.color.output.clone(), |s| p.color_of(s).output.clone());
                m.pipeline = ColorPipeline { mode: PipelineMode::Managed, ..Default::default() };
                m.original = Some(c.clone());
                m.bin = p.media.get(&c.media).map_or(0, |o| o.bin);
                let id = p.add_media(m);
                *p.clip_mut(*seq, c.id)? = baked(c, id, *h);
                v.push(json!({"clip": cid(c.id), "media": mid(id)}));
            }
            Ok(v)
        })?;
        done = ids;
        out = info;
    }
    Ok(with(out, json!({"done": done, "failed": failed, "rendering": rendering})).into())
}
/// The clip that was rendered, where the rendered one is now.
fn original(p: &Project, seq: &Sequence, c: &Clip) -> Result<Clip> {
    let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
    let o = m.and_then(|m| m.original.clone()).with_context(|| format!("clip:{} ('{}') was not rendered in place", c.id, c.name))?;
    let o = (*o).clone();
    ensure!(!o.has_source() || o.media == 0 || p.media.contains_key(&o.media), "its media is not in the project any more");
    ensure!(o.sequence == 0 || p.sequences.contains_key(&o.sequence), "its timeline is not in the project any more");
    ensure!(plain(c) && c.speed == 1.0, "the rendered clip has another speed; set it back to 100 % first");
    // how far its ends were moved since: the handles say where the old ones are
    let handle = m.map_or(Time::ZERO, |m| seq.rate.snap((m.info.duration - o.dur) / 2)).max(Time::ZERO);
    let head = seq.rate.snap(c.src_in - handle);
    let tail = (c.dur + head) - o.dur;
    let mut x = o.clone();
    (x.start, x.dur) = (c.start, c.dur);
    x.key_origin = o.key_origin + head;
    if plain(&o) {
        x.src_in = o.src_in + head.mul_f64(o.speed);
    } else if o.reverse && o.remap.len() < 2 {
        // backwards the end of the clip is the beginning of the source
        x.src_in = o.src_in - tail.mul_f64(o.speed);
    }
    ensure!(x.src_in.0 >= 0, "the rendered clip is longer than the original's material; shorten it first");
    // what was done to the rendered clip meanwhile stays
    (x.id, x.link, x.enabled, x.label, x.note, x.name) = (c.id, c.link, c.enabled, c.label, c.note.clone(), c.name.clone());
    (x.fade_in, x.fade_out, x.head, x.tail, x.markers) = (c.fade_in, c.fade_out, c.head.clone(), c.tail.clone(), c.markers.clone());
    (x.fade_in_part, x.fade_out_part) = (c.fade_in_part, c.fade_out_part);
    for k in ["opacity", "blend", "fade_curve"] {
        x.video.reset(k);
        if let Some(v) = c.video.find(k) {
            let s = schemas::clip_video();
            match &v.keys {
                Some(keys) if !keys.is_empty() => {
                    x.video.set_keys(s, k, keys.to_vec())?;
                    x.video.set_around(s, k, v.around)?
                }
                _ => x.video.set(s, k, v.v, None)?,
            }
            x.video.set_off(s, k, c.video.is_off(k))?;
        }
    }
    Ok(x)
}
fn revert(app: &App, a: &Args, p: &ProjectRef) -> Result<Out> {
    let seq = app.seq(a)?;
    let ids = a.need_clips("clips", app, &seq)?;
    let back: Vec<Clip> =
        ids.iter().map(|i| original(p, &seq, seq.clip(*i).with_context(|| format!("no clip:{i}"))?)).collect::<Result<_>>()?;
    let (_, info) = app.mutate(a, "Revert to original", |p| {
        for mut c in back {
            if !p.groups.iter().any(|g| g.id == c.group) {
                c.group = 0
            }
            // numbers may have been given again meanwhile
            let used: std::collections::HashSet<Id> = p
                .sequences
                .values()
                .flat_map(|s| {
                    s.tracks().flat_map(|t| t.clips.iter().flat_map(|k| k.fx.iter().chain(&k.afx).map(|f| f.id)).collect::<Vec<_>>())
                })
                .collect();
            for i in 0..c.fx.len() {
                if used.contains(&c.fx[i].id) {
                    c.fx[i].id = p.new_id()
                }
            }
            let id = c.id;
            *p.clip_mut(seq.id, id)? = c;
        }
        Ok(())
    })?;
    Ok(with(info, json!({"reverted": ids.iter().map(|i| cid(*i)).collect::<Vec<_>>()})).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    use std::time::Duration;
    fn call(a: &App, tool: &str, v: Value) -> Value {
        a.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    fn picture(a: &App, f: i64) -> pn_media::Image {
        let s = a.project().active().unwrap().clone();
        a.engine
            .render_frame(
                &s,
                s.rate.from_frame(f),
                &RenderOpts { exact: true, quality: Quality::High, ..RenderOpts::new(s.width, s.height) },
            )
            .unwrap()
    }
    /// A small clip is baked (one short ProRes render), looks the same, can be trimmed, and comes back as it was.
    #[test]
    fn baked_and_back() {
        let dir = std::env::temp_dir().join(format!("pn-inplace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { uuid: new_uuid(), ..Default::default() };
        let rate = FrameRate::new(25, 1);
        let (cid_, fx, tid) = (p.new_id(), p.new_id(), p.new_id());
        let mut c = Clip {
            id: cid_,
            name: "Shot 1".into(),
            kind: ClipKind::Generator,
            generator: "gradient".into(),
            start: rate.from_frame(5),
            dur: rate.from_frame(12),
            fade_in: rate.from_frame(3),
            ..Default::default()
        };
        c.fx.push(Effect::new(fx, "vignette"));
        c.video.set_f(schemas::clip_video(), "rotation", 180.0).unwrap();
        let t = Track { id: tid, clips: vec![Arc::new(c.clone())], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { width: 320, height: 180, rate, video: vec![Arc::new(t)], ..Default::default() });
        let a = App::new(Engine::with(Document::new(p)));
        let before = picture(&a, 11);
        let r =
            call(&a, "render_in_place", json!({"op": "start", "clips": [cid(cid_)], "codec": "prores4444", "to": dir.to_string_lossy()}));
        let job: Id = r["jobs"][0]["job"].as_str().unwrap().trim_start_matches("job:").parse().unwrap();
        let st = a.engine.exporter.wait(job, Duration::from_secs(120)).unwrap();
        if st.error.contains("POUNCE_ENCODER_LOCK") || st.error.contains("the lid is closed") {
            pn_base::skips::missing("a turn on the encoder");
            return;
        }
        assert_eq!(st.state, JobState::Done, "{}", st.error);
        let r = call(&a, "render_in_place", json!({"op": "status"}));
        assert_eq!(r["done"][0]["clip"], json!(cid(cid_)), "{r}");
        let k = a.project().active().unwrap().clip(cid_).unwrap().clone();
        assert!(k.kind == ClipKind::Media && k.fx.is_empty() && k.fade_in == c.fade_in && (k.start, k.dur) == (c.start, c.dur));
        // codec tolerance
        let after = picture(&a, 11);
        let worst = before.px.iter().zip(&after.px).flat_map(|(x, y)| (0..3).map(|i| (x[i] - y[i]).abs())).fold(0f32, f32::max);
        assert!(worst < 0.02, "{worst}");
        // trimmed, and back: the rest of what it was
        call(&a, "trim", json!({"op": "resize", "clip": cid(cid_), "edge": "head", "delta": "2f"}));
        call(&a, "render_in_place", json!({"op": "revert", "clips": [cid(cid_)]}));
        let k = a.project().active().unwrap().clip(cid_).unwrap().clone();
        assert_eq!((k.kind, k.generator.as_str(), k.fx.len(), k.fx[0].id), (ClipKind::Generator, "gradient", 1, fx));
        assert_eq!((k.dur, k.start, k.key_origin), (c.dur - rate.from_frame(2), c.start + rate.from_frame(2), rate.from_frame(2)));
        let bad = |v: Value| a.call(&Ctx::none(), "render_in_place", v).err().map(|e| format!("{e:#}")).unwrap_or_default();
        assert!(bad(json!({"op": "revert", "clips": [cid(cid_)]})).contains("not rendered in place"));
        // half a frame is no picture of its own
        call(&a, "param_set", json!({"target": cid(cid_), "values": {"zoom": [0.5, 0.5]}}));
        assert!(bad(json!({"op": "start", "clips": [cid(cid_)], "to": dir.to_string_lossy()})).contains("does not fill the frame"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
