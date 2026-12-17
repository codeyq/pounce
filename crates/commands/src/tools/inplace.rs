//! Render in place: a clip becomes the movie of what it shows (its effects, grade, transform, speed), with handles; the clip it was comes back when
//! asked. What it was is kept with the new media item, so it survives saving and every edit of the new clip.
//!
//! The movie is put in the place of the clip only when it is seen to be what the clip shows (`seen`): whatever this module does not know of a clip,
//! a render that looks otherwise stays a file and the clip stays what it is.
use super::*;
use pn_engine::export::{Alpha, ExportSettings};
use pn_model::edit as ed;
use pn_render::{Quality, RenderOpts};
use std::path::{Path, PathBuf};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "render_in_place", title: "Render in place", zh: "原位渲染", core: false, ro: false, destr: false, idem: false, ops: &["start", "status", "revert"],
            desc: "Bakes clips to new media. op=start(clips, codec=prores422_hq|prores422|prores422_lt|prores4444|prores4444_xq, handles=frames at both ends (default 24, as far as there is material, never less than transitions use), to?=folder, beside the project by default) renders each clip as it looks in its frame (effects, grade, stabilisation, transform, speed; not its opacity, blend mode, fades and transitions, which stay on the clip) and returns jobs ; status puts the finished ones in the place of their clips, as one step, when they look as the clips do ; revert(clips) brings the clips back as they were, at the place and length the rendered ones have now; a rendered item that nothing uses then leaves the pool, its file stays. prores4444 and prores4444_xq keep what is transparent; with the others clips that do not fill the frame are refused. Projects with a look for everything are refused with the reason.",
            schema: || obj(json!({"clips": clips_s(), "codec": en(&CODECS, "Codec."), "handles": int("Frames before and after."), "to": st("Folder."), "timeline": tl_s()})), run }.into(),
    ]
}
const CODECS: [&str; 5] = ["prores422_lt", "prores422", "prores422_hq", "prores4444", "prores4444_xq"];
/// What a render may be from what the clip shows, code values of pictures that are looked at small: the mean, and what all but one in a hundred are within.
const NEAR: (f32, f32) = (0.006, 0.03);
#[derive(Clone)]
struct Pending {
    /// The application that started it (`App::session`): the list is of the process, and another application in it may have a copy of the
    /// project, of the same uuid and ids.
    app: u64,
    project: String,
    seq: Id,
    job: Id,
    path: PathBuf,
    /// Where the clip begins in the movie.
    head: Time,
    alpha: bool,
    /// The clip as it was rendered.
    clip: ClipRef,
    /// And the recordings it showed.
    of: u64,
    /// And every picture of it that was rendered (`made_of`), with so many frames of handles asked for; or why it is not put in place (it does not fill the
    /// frame). Found while it renders: whoever starts it is answered at once.
    checked: Arc<std::sync::OnceLock<std::result::Result<Pictures, String>>>,
    want: i64,
}
/// What pictures of a clip are made of: how many lie before its beginning, and all of them.
#[derive(Clone, Debug)]
struct Pictures {
    before: i64,
    of: Vec<u64>,
}
impl Pictures {
    /// What is seen of the clip now was rendered, and is what it was.
    fn hold(&self, now: &Pictures) -> bool {
        let n = |p: &Pictures| p.of.len() as i64 - p.before;
        now.before <= self.before && n(now) <= n(self) && (-now.before..n(now)).all(|k| self.of[(k + self.before) as usize] == now.of[(k + now.before) as usize])
    }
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
        enabled: true,
        off_with: 0,
        link: 0,
        name: String::new(),
        label: Default::default(),
        flags: vec![],
        note: String::new(),
        role: String::new(),
        conform_lock: false,
        burn: Default::default(),
        markers: vec![],
        versions: vec![],
        takes: vec![],
        take: 0,
        afx: vec![],
        audio: ParamSet::default(),
        channel_mode: 0,
        channel_order: vec![],
        ..c.clone()
    };
    for k in ON_THE_CLIP {
        x.video.reset(k);
    }
    x
}
const ON_THE_CLIP: [&str; 3] = ["opacity", "blend", "fade_curve"];
/// Source position and time run together.
fn plain(c: &Clip) -> bool {
    !c.reverse && !c.freeze && c.remap.len() < 2 && c.speed > 0.0
}
/// Frames that its transitions show before its beginning and after its end.
fn overhang(seq: &Sequence, t: &Track, i: usize) -> (i64, i64) {
    let part = |h: &Transition, before: bool| {
        let share = h.align.clamp(0.0, 1.0) as f64;
        let d = h.dur.0 as f64 * if before { share } else { 1.0 - share };
        (d / seq.rate.frame_dur().0 as f64).ceil() as i64
    };
    let on = |h: &&Transition| !h.off && h.dur.0 > 0;
    let before = t.adjacent_prev(i).and(t.clips[i].head.as_ref()).filter(on).map_or(0, |h| part(h, true));
    let after = t.adjacent_next(i).and_then(|n| n.head.as_ref()).filter(on).map_or(0, |h| part(h, false));
    (before, after)
}
/// The clip alone on its timeline, with handles as far as there is material: the project, the timeline, the frames of it that are rendered, and where
/// the clip begins in them. Everything else of the timeline stays where it is and is not seen: links and expressions find what they ask for.
fn alone(p: &Project, seq: &Sequence, id: Id, want: i64) -> Result<(Project, SequenceRef, (i64, i64), Time)> {
    let (track, i, c) = seq.find(id).with_context(|| format!("no clip:{id}"))?;
    let rate = seq.rate;
    let start = rate.to_frame(c.start);
    let need = overhang(seq, track, i);
    let room = |t: Time| if t == Time::MAX { i64::MAX } else { rate.to_frame(t) };
    let mut h = need.0.max(want).min(room(ed::handle_head(p, c))).max(0);
    let mut t = need.1.max(want).min(room(ed::handle_tail(p, c))).max(0);
    // (who is covered in a clip is covered as far as somebody looked at it: no further goes its file, in which nothing covers anybody any more)
    let known = pn_model::looked::beyond(p, c, rate, (h, t));
    (h, t) = (known.0.max(need.0.min(h)), known.1.max(need.1.min(t)));
    // what shows the time, or asks others at it, is where it is
    let placed = !c.has_source() || pn_model::links::linked(c) || c.fx.iter().any(|f| f.comp != 0);
    if placed {
        h = h.min(start)
    }
    let later = rate.from_frame((h - start).max(0));
    let (head, tail) = (rate.from_frame(h), rate.from_frame(t));
    let mut x = bare(c);
    (x.start, x.dur) = (c.start - head + later, c.dur + head + tail);
    x.key_origin = c.key_origin - head;
    if c.remap.len() < 2 && !c.freeze {
        x.src_in = c.src_in - if c.reverse { tail } else { head }.mul_f64(c.speed.abs());
    }
    // (what it is a part of is as long as it was)
    x.life.before -= head;
    x.life.after -= tail;
    let mut q = p.clone();
    let mut s = seq.clone();
    for k in &mut s.video {
        let k = Arc::make_mut(k);
        (k.muted, k.solo) = (true, false);
        if k.id == track.id {
            k.clips.remove(i);
        }
    }
    s.video.push(Arc::new(Track { id: q.new_id(), clips: vec![Arc::new(x)], ..Default::default() }));
    (s.grade, s.fx, s.sizing, s.subs, s.pixels) = (None, vec![], ParamSet::default(), vec![], None);
    (s.mark_in, s.mark_out, s.sound_in, s.sound_out) = (None, None, None, None);
    s.start_tc = (s.start_tc - later).max(Time::ZERO);
    let from = start - h + rate.to_frame(later);
    q.sequences.insert(s.id, Arc::new(s));
    let s = q.seq(seq.id).context("no timeline")?.clone();
    Ok((q, s, (from, from + h + t + rate.to_frame(c.dur)), head))
}
/// What every picture of a clip is made of, whatever it reaches into: timelines and compositions inside of it, what it follows, what it shares. (The clip is
/// alone on its timeline, as it is rendered.)
fn made_of(p: &Project, seq: &Sequence, id: Id, want: i64) -> Result<Pictures> {
    let (q, s, (from, to), head) = alone(p, seq, id, want)?;
    let q = Arc::new(q);
    let (w, h) = pn_engine::Engine::fit_size(&s, 640, 640);
    let o = RenderOpts { exact: true, quality: Quality::High, ..RenderOpts::new(w, h) };
    let of = (from..to).map(|f| pn_render::Plan::build(&q, &s, s.rate.from_frame(f), &o).said().0[0]).collect();
    Ok(Pictures { before: s.rate.to_frame(head), of })
}
/// Pictures of a timeline, small: all of them when somebody may change between two that are looked at, else a few.
fn looked(from: i64, to: i64, most: i64) -> Vec<i64> {
    let n = to - from;
    let mut v: Vec<i64> = if n <= most { (from..to).collect() } else { (0..most).map(|i| from + i * (n - 1) / (most - 1)).collect() };
    v.dedup();
    v
}
/// Whether the clip covers all of the frame, all the time: of `most` of its pictures.
fn fills_the_frame(engine: &pn_engine::Engine, p: &ProjectRef, s: &SequenceRef, range: (i64, i64), most: i64) -> Result<bool> {
    let (w, h) = pn_engine::Engine::fit_size(s, 160, 160);
    let o = RenderOpts { transparent: true, exact: true, quality: Quality::Normal, ..RenderOpts::new(w, h) };
    for f in looked(range.0, range.1, most) {
        let plan = pn_render::Plan::build(p, s, s.rate.from_frame(f), &o);
        let pic = engine.picture(&plan)?;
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
        "revert" => revert(app, a),
        _ => status(app, a, &p, &|j| app.engine.exporter.status(j)),
    }
}
fn start(app: &App, _c: &Ctx, a: &Args, p: &ProjectRef) -> Result<Out> {
    let seq = app.seq(a)?;
    let ids = a.need_clips("clips", app, &seq)?;
    let codec: pn_media::VideoCodec = serde_json::from_value(json!(a.str("codec").unwrap_or("prores422_hq")))?;
    let alpha = matches!(codec, pn_media::VideoCodec::Prores4444 | pn_media::VideoCodec::Prores4444Xq);
    let dir = match a.str("to") {
        Some(t) => abs_path(t),
        None if !p.path.is_empty() => PathBuf::from(&p.path).parent().unwrap_or(Path::new("/")).join("Render in Place"),
        None => bail!("the project has no place yet: save it, or say where with 'to'"),
    };
    let mut plans = vec![];
    let want = a.i64("handles").unwrap_or(24);
    for id in ids {
        let (t, _, k) = seq.find(id).with_context(|| format!("no clip:{id}"))?;
        ensure!(t.kind == TrackKind::Video, "clip:{id} is no picture");
        ensure!(k.kind != ClipKind::Adjustment, "clip:{id} changes what is below it; there is nothing of its own to render");
        let m = rendered(p, &seq);
        let look = p.resolve_pipeline(None, Some(&m)).look;
        ensure!(look.is_empty(), "the project has a look for everything ({look}): it would be applied twice. Set it on the clips, or on an adjustment clip");
        let (proj, s, range, head) = alone(p, &seq, id, want)?;
        let proj = Arc::new(proj);
        pn_engine::needs::plug_ins(&proj, &s, s.rate.from_frame(range.0), s.rate.from_frame(range.1))?;
        // (a look at its ends and middle now; at all of it while it renders)
        ensure!(alpha || fills_the_frame(&app.engine, &proj, &s, range, 3)?, "{}", unfilled(id, &k.name));
        plans.push((k.clone(), proj, s, range, head));
    }
    let mut jobs = vec![];
    for (k, proj, s, range, head) in plans {
        let safe: String = k.name.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '-' }).collect();
        let safe = safe.trim().trim_start_matches('.').chars().take(80).collect::<String>();
        let path = pn_engine::job::free_path(&dir.join(format!("{} {}.mov", if safe.is_empty() { "clip" } else { &safe }, k.id)));
        let set = settings(codec, alpha);
        let handles = (s.rate.to_frame(head), range.1 - range.0 - s.rate.to_frame(head) - s.rate.to_frame(k.dur));
        let job = app.engine.exporter.add_snapshot_range(proj.clone(), s.clone(), &path, set, range)?;
        jobs.push(json!({"clip": cid(k.id), "job": format!("job:{job}"), "path": path, "handles": [handles.0, handles.1]}));
        let of = pn_engine::reached::made_of(p, &k, TrackKind::Video);
        let checked: Arc<std::sync::OnceLock<std::result::Result<Pictures, String>>> = Default::default();
        let (engine, was, at, mine, id, name) = (app.engine.clone(), p.clone(), seq.clone(), checked.clone(), k.id, k.name.clone());
        // what takes long is found beside the render: other calls go on meanwhile
        let check = move || {
            let fills = || if alpha { Ok(true) } else { fills_the_frame(&engine, &proj, &s, range, 600) };
            let r = match (made_of(&was, &at, id, want), fills()) {
                (Ok(x), Ok(true)) => Ok(x),
                (Ok(_), Ok(false)) => Err(unfilled(id, &name)),
                (Err(e), _) | (_, Err(e)) => Err(format!("{e:#}")),
            };
            if r.is_err() {
                engine.exporter.cancel(job);
            }
            let _ = mine.set(r);
        };
        if let Err(e) = std::thread::Builder::new().name("in place, looked at".into()).spawn(check) {
            app.engine.exporter.cancel(job);
            return Err(e.into());
        }
        pending().push(Pending { app: app.session, project: p.uuid.clone(), seq: seq.id, job, path, head, alpha, clip: k, of, checked, want });
    }
    Ok(json!({"jobs": jobs, "note": "call render_in_place(op=status) when done to put them in place"}).into())
}
/// How long status waits for the look at a clip that is rendered already.
const LOOKED: std::time::Duration = std::time::Duration::from_secs(20);
/// What was found of a clip that is rendered: it was looked at meanwhile, as a rule; what is left of that is waited for a while.
fn found(x: &Pending) -> Option<&std::result::Result<Pictures, String>> {
    let until = std::time::Instant::now() + LOOKED;
    while x.checked.get().is_none() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(10))
    }
    x.checked.get()
}
fn unfilled(id: Id, name: &str) -> String {
    format!("clip:{id} ('{name}') does not fill the frame: what is below it would be lost. Choose codec=prores4444, which keeps what is transparent, or put it into a compound clip with its background")
}
/// How a movie of what a timeline shows is read: its pictures are seen as they are.
fn rendered(p: &Project, seq: &Sequence) -> MediaItem {
    MediaItem { pipeline: ColorPipeline { mode: PipelineMode::Managed, ..Default::default() }, color_space_override: p.color_of(seq).output.clone(), ..Default::default() }
}
/// The clip that plays the movie in the place of `c`.
fn baked(c: &Clip, media: Id, head: Time) -> Clip {
    let mut video = ParamSet::default();
    for k in ON_THE_CLIP {
        video.take(k, &c.video)
    }
    Clip {
        kind: ClipKind::Media,
        media,
        sequence: 0,
        comp: 0,
        runs: vec![],
        words: vec![],
        stream: 0,
        angle: 0,
        angle_grade: Default::default(),
        grade_off: false,
        src_in: head,
        speed: 1.0,
        reverse: false,
        freeze: false,
        remap: vec![],
        retime: RetimeMode::Nearest,
        flow: Default::default(),
        life: Default::default(),
        video,
        fx: vec![],
        grade: None,
        versions: vec![],
        shared: String::new(),
        group: 0,
        gen_params: ParamSet::default(),
        generator: String::new(),
        // how the recording was read is in the picture
        input: Default::default(),
        stabilization: None,
        ..c.clone()
    }
}
/// A movie that is there as a media item, and the clip that plays it.
fn place(p: &mut Project, x: &Pending, now: &ClipRef, m: &MediaItem) -> Result<Id> {
    let seq = p.seq(x.seq).context("no timeline")?.clone();
    let as_ = rendered(p, &seq);
    let mut m = MediaItem { name: format!("{} (rendered)", now.name), color_space_override: as_.color_space_override, pipeline: as_.pipeline, ..m.clone() };
    (m.original, m.original_in) = (Some(now.clone()), Some(x.head));
    m.bin = p.media.get(&now.media).map_or(0, |o| o.bin);
    if x.alpha {
        m.decode.alpha = AlphaMode::Premultiplied
    }
    let id = p.add_media(m);
    *p.clip_mut(x.seq, now.id)? = baked(now, id, x.head);
    Ok(id)
}
/// How far the pictures of two timelines are from each other where the clip is: None, they are the same; a word where they are not.
fn seen(app: &App, was: &ProjectRef, now: &ProjectRef, seq: Id, clip: Id) -> Result<Option<String>> {
    let (Some(a), Some(b)) = (was.seq(seq), now.seq(seq)) else { bail!("the timeline is gone") };
    let Some(c) = a.clip(clip) else { bail!("the clip is gone") };
    let (w, h) = pn_engine::Engine::fit_size(a, 640, 640);
    let o = RenderOpts { exact: true, quality: Quality::High, ..RenderOpts::new(w, h) };
    for f in looked(a.rate.to_frame(c.start), a.rate.to_frame(c.end() - Time(1)) + 1, 7) {
        let t = a.rate.from_frame(f);
        let picture = |p: &ProjectRef, s: &SequenceRef| pn_gpu::autorelease(|| app.engine.picture(&pn_render::Plan::build(p, s, t, &o)));
        let (x, y) = (picture(was, a)?, picture(now, b)?);
        y.whole()?;
        // (what cannot be seen of the clip any more says nothing)
        if x.whole().is_err() {
            continue;
        }
        let (mean, most) = off(&x.image, &y.image);
        if !(mean <= NEAR.0 && most <= NEAR.1) {
            return Ok(Some(format!("what was rendered does not look as the clip does at {} (mean {mean:.3}, {most:.3} off): the clip stays as it is", tc(a, t))));
        }
    }
    Ok(None)
}
/// How far a picture is from what is rendered of it: of brightness (four points square, as it is seen: what is darker than black or brighter than white is that)
/// and of colour (sixteen points square: the codec has fewer colours than points), the larger of the means and of what all but one in a hundred are within.
fn off(a: &pn_media::Image, b: &pn_media::Image) -> (f32, f32) {
    if (a.w, a.h) != (b.w, b.h) || a.px.is_empty() {
        return (f32::MAX, f32::MAX);
    }
    let luma = |p: &[f32; 4]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    // (no farther than the codec holds light)
    let held = |p: &[f32; 4]| p.map(|v| v.clamp(-0.1, 1.1));
    let squares = |i: &pn_media::Image, side: usize, of: &dyn Fn(&[f32; 4]) -> [f32; 2]| -> Vec<f32> {
        let (w, h) = ((i.w as usize).div_ceil(side), (i.h as usize).div_ceil(side));
        let mut sum = vec![[0f32; 3]; w * h];
        for (k, p) in i.px.iter().enumerate() {
            let s = &mut sum[k / i.w as usize / side * w + k % i.w as usize / side];
            let v = of(&held(p));
            (s[0], s[1], s[2]) = (s[0] + v[0], s[1] + v[1], s[2] + 1.0);
        }
        sum.iter().flat_map(|s| [s[0] / s[2], s[1] / s[2]]).collect()
    };
    let away = |side: usize, of: &dyn Fn(&[f32; 4]) -> [f32; 2]| -> (f32, f32) {
        let mut v: Vec<f32> = squares(a, side, of).iter().zip(squares(b, side, of)).map(|(x, y)| (x - y).abs()).collect();
        let k = (v.len() - 1) * 99 / 100;
        (v.iter().sum::<f32>() / v.len() as f32, *v.select_nth_unstable_by(k, f32::total_cmp).1)
    };
    let light = away(4, &|p| [luma(p).clamp(0.0, 1.0); 2]);
    let colour = away(16, &|p| [p[0] - luma(p), p[2] - luma(p)]);
    (light.0.max(colour.0), light.1.max(colour.1))
}
type States<'a> = &'a dyn Fn(Id) -> Option<pn_engine::export::JobStatus>;
fn status(app: &App, a: &Args, p: &ProjectRef, of: States) -> Result<Out> {
    let (mut failed, mut rendering, mut ready, mut over) = (vec![], vec![], vec![], vec![]);
    let ours = |x: &Pending| x.app == app.session && x.project == p.uuid;
    let list: Vec<Pending> = pending().iter().filter(|x| ours(x)).cloned().collect();
    for mut x in list {
        let st = of(x.job);
        if let Some(s) = st.as_ref().filter(|s| s.state == JobState::Done && !s.path.is_empty()) {
            x.path = s.path.clone().into();
        }
        let mut no = |e: String| failed.push(json!({"clip": cid(x.clip.id), "error": e}));
        let live = st.as_ref().is_some_and(|s| s.live() || s.state != JobState::Done);
        match (st, if live { x.checked.get() } else { found(&x) }) {
            (_, Some(Err(why))) => no(why.clone()),
            (Some(s), _) if s.live() => {
                rendering.push(json!({"clip": cid(x.clip.id), "progress": s.progress}));
                continue;
            }
            (Some(s), _) if s.state != JobState::Done => no(if s.error.is_empty() { "cancelled".into() } else { s.error }),
            // (rendered, and still being looked at)
            (_, None) => {
                rendering.push(json!({"clip": cid(x.clip.id), "progress": 1.0, "note": "rendered; what it shows is still being looked at"}));
                continue;
            }
            (_, Some(Ok(pictures))) => match fit(app, p, &x, pictures) {
                Ok((n, m)) => {
                    ready.push((x, n, m));
                    continue;
                }
                Err(e) => no(format!("{e:#}; the movie is {}", x.path.display())),
            },
        }
        over.push(x.job);
    }
    let dry = a.bool("dry_run") == Some(true);
    let (mut out, mut done) = (json!({}), vec![]);
    if !ready.is_empty() {
        // (the pictures of all of them are as they were: each was looked at alone)
        let (ids, info) = app.mutate(a, "Render in place", |p| {
            ready.iter().map(|(x, n, m)| Ok(json!({"clip": cid(n.id), "media": mid(place(p, x, n, m)?)}))).collect::<Result<Vec<Value>>>()
        })?;
        over.extend(ready.iter().map(|r| r.0.job));
        (done, out) = (ids, info);
    }
    if !dry {
        pending().retain(|x| !ours(x) || !over.contains(&x.job));
    }
    Ok(with(out, json!({"done": done, "failed": failed, "rendering": rendering})).into())
}
/// A movie that was rendered, if it may take the place of its clip.
fn fit(app: &App, p: &ProjectRef, x: &Pending, pictures: &Pictures) -> Result<(ClipRef, MediaItem)> {
    let now = p.seq(x.seq).and_then(|s| s.clip(x.clip.id).cloned()).context("the clip is gone")?;
    // where it is and how long does not matter to what was rendered
    ensure!(bare(&Clip { start: x.clip.start, ..(*now).clone() }) == bare(&x.clip), "the clip was changed meanwhile; render it again");
    ensure!(pn_engine::reached::made_of(p, &now, TrackKind::Video) == x.of, "its media was replaced meanwhile; render it again");
    let s = p.seq(x.seq).context("no timeline")?;
    ensure!(pictures.hold(&made_of(p, s, now.id, x.want)?), "what the clip shows was changed meanwhile; render it again");
    let m = pn_engine::import::item(&x.path)?;
    let mut draft = (**p).clone();
    place(&mut draft, x, &now, &m)?;
    if let Some(why) = seen(app, p, &Arc::new(draft), x.seq, now.id)? {
        bail!("{why}")
    }
    Ok((now, m))
}
/// How it is rendered: what lies beyond black and white of the video range is kept, and what a finished picture ends with is left out, for the timeline goes on
/// from there.
fn settings(codec: pn_media::VideoCodec, alpha: bool) -> ExportSettings {
    let kind = if alpha { Alpha::Premultiplied } else { Alpha::None };
    ExportSettings { codec, audio: pn_media::AudioCodec::None, timecode_track: false, excursions: !alpha, alpha: kind, burn_subtitles: false, unfinished: true, ..Default::default() }
}
/// The clip that was rendered, where the rendered one is now.
fn original(p: &Project, seq: &Sequence, c: &Clip) -> Result<Clip> {
    let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
    let (o, at) = m.and_then(|m| m.rendered_from()).with_context(|| format!("clip:{} ('{}') was not rendered in place", c.id, c.name))?;
    let o = (**o).clone();
    ensure!(!o.has_source() || o.media == 0 || p.media.contains_key(&o.media), "its media is not in the project any more");
    ensure!(o.sequence == 0 || p.sequences.contains_key(&o.sequence), "its timeline is not in the project any more");
    ensure!(o.kind != ClipKind::Comp || p.comps.contains_key(&o.comp), "its composition is not in the project any more");
    ensure!(plain(c) && c.speed == 1.0, "the rendered clip has another speed; set it back to 100 % first");
    // how far its ends were moved since: the handles say where the old ones are
    let head = seq.rate.snap(c.src_in - at);
    let tail = (c.dur + head) - o.dur;
    let mut x = o.clone();
    (x.start, x.dur) = (c.start, c.dur);
    x.key_origin = o.key_origin + head;
    // what shows its own time stays the part that it was of what it is a part of
    if seq.find(c.id).is_some_and(|(t, _, _)| ed::lives(t, &o)) {
        (x.life.before, x.life.after) = ((o.life.before + head).max(Time::ZERO), (o.life.after - tail).max(Time::ZERO));
    }
    if o.freeze {
    } else if plain(&o) {
        x.src_in = o.src_in + head.mul_f64(o.speed);
    } else if o.reverse && o.remap.len() < 2 {
        // backwards the end of the clip is the beginning of the source
        x.src_in = o.src_in - tail.mul_f64(o.speed.abs());
    }
    ensure!(x.src_in.0 >= 0, "the rendered clip is longer than the original's material; shorten it first");
    // a title, a generator or a template that is as long as it was is a whole one
    if head == Time::ZERO && tail == Time::ZERO {
        x.life = o.life
    }
    // what was done to the rendered clip meanwhile stays
    (x.id, x.link, x.enabled, x.off_with, x.label, x.flags, x.note, x.role, x.name) = (c.id, c.link, c.enabled, c.off_with, c.label, c.flags.clone(), c.note.clone(), c.role.clone(), c.name.clone());
    (x.fade_in, x.fade_out, x.head, x.tail, x.markers) = (c.fade_in, c.fade_out, c.head.clone(), c.tail.clone(), c.markers.clone());
    (x.fade_in_part, x.fade_out_part) = (c.fade_in_part, c.fade_out_part);
    (x.conform_lock, x.burn, x.keys_go, x.others, x.by_ai) = (c.conform_lock, c.burn.clone(), c.keys_go, c.others.clone(), c.by_ai.clone());
    (x.takes, x.take, x.audio, x.afx) = (c.takes.clone(), c.take, c.audio.clone(), c.afx.clone());
    (x.channel_mode, x.channel_order, x.preserve_pitch) = (c.channel_mode, c.channel_order.clone(), c.preserve_pitch);
    for k in ON_THE_CLIP {
        x.video.take(k, &c.video)
    }
    Ok(x)
}
/// Nothing needs a rendered item, and nobody has written anything on it.
fn left_over(p: &Project, id: Id) -> bool {
    let Some(m) = p.media.get(&id).filter(|m| m.original.is_some()) else { return false };
    let written = m.rating != 0 || m.good || !m.notes.is_empty() || !m.keywords.is_empty() || !m.fields.is_empty() || !m.transcripts.is_empty() || !m.flags.is_empty();
    let marked = m.mark_in.is_some() || m.mark_out.is_some() || m.limit.is_some() || !m.grades.is_empty() || !m.synced.is_empty() || !m.mattes.is_empty() || m.label != LabelColor::None;
    let used = pn_engine::carry::needs::uses(p, &[]).contains_key(&id)
        || p.media.values().any(|x| x.original.as_ref().is_some_and(|o| o.all_media().any(|m| m == id)) || x.synced.iter().any(|s| s.media == id) || x.mattes.iter().any(|s| s.media == id))
        || p.comps.values().any(|g| g.sources().0.contains(&id))
        || p.story.variants.values().any(|v| v.made.values().any(|c| c.media == id));
    !written && !marked && !used
}
fn revert(app: &App, a: &Args) -> Result<Out> {
    app.of_what_is(|| reverted(app, a, &app.project()))
}
fn reverted(app: &App, a: &Args, p: &ProjectRef) -> Result<Out> {
    let seq = app.seq(a)?;
    let ids = a.need_clips("clips", app, &seq)?;
    let now: Vec<ClipRef> = ids.iter().map(|i| seq.clip(*i).cloned().with_context(|| format!("no clip:{i}"))).collect::<Result<_>>()?;
    let back: Vec<Clip> = now.iter().map(|c| original(p, &seq, c)).collect::<Result<_>>()?;
    pn_base::fault::step("read");
    let (gone, info) = app.mutate(a, "Revert to original", |p| {
        crate::as_read(now.iter().all(|c| p.seq(seq.id).and_then(|q| q.clip(c.id)).is_some_and(|x| *x == *c)))?;
        for mut c in back {
            if !p.groups.iter().any(|g| g.id == c.group) {
                c.group = 0
            }
            // a version of the recording that is not there any more: the grade is one of its own
            if !c.shared.is_empty() && !p.media.get(&c.media).is_some_and(|m| m.grades.iter().any(|g| g.name == c.shared)) {
                c.shared.clear()
            }
            // numbers may have been given again meanwhile
            ed::fresh_where_taken(p, &mut c);
            let id = c.id;
            *p.clip_mut(seq.id, id)? = c;
        }
        // items that were made for them
        let mut gone = vec![];
        for m in now.iter().map(|c| c.media) {
            if left_over(p, m)
                && let Some(x) = p.media.remove(&m)
            {
                gone.push(json!({"media": mid(m), "file": x.path}))
            }
        }
        Ok(gone)
    })?;
    Ok(with(info, json!({"reverted": ids.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "left_the_pool": gone})).into())
}

#[cfg(test)]
mod tests;
