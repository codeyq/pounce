//! `frame_get` with op=clip: a stretch of a timeline or of a media item for somebody who looks at pictures and pays for them: a film strip with
//! burnt-in timecode, or a small movie, inside of a budget.
use super::*;
use pn_engine::export::ExportSettings;
use pn_render::RenderOpts;

/// Tokens of a picture, as vision models count them: an estimate, about one per 750 pixels.
pub(super) fn tokens(w: u32, h: u32) -> u64 {
    (w as u64 * h as u64).div_ceil(750)
}
/// What is shown.
enum What {
    Timeline(SequenceRef, Time, Time),
    Media(Arc<MediaItem>, Time, Time),
}
impl What {
    fn range(&self) -> (Time, Time) {
        match self {
            What::Timeline(_, a, b) | What::Media(_, a, b) => (*a, *b),
        }
    }
    fn rate(&self) -> FrameRate {
        match self {
            What::Timeline(s, ..) => s.rate,
            What::Media(m, ..) => m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0).unwrap_or_default(),
        }
    }
    fn shape(&self) -> f64 {
        match self {
            What::Timeline(s, ..) => s.width.max(1) as f64 / s.height.max(1) as f64,
            What::Media(m, ..) => m.info.video.first().map_or(16.0 / 9.0, |v| v.width.max(1) as f64 / v.height.max(1) as f64),
        }
    }
    fn tc(&self, t: Time) -> String {
        match self {
            What::Timeline(s, ..) => tc(s, t),
            What::Media(m, ..) => {
                let r = self.rate();
                let zero = m.info.start_tc.map_or(0, |f| m.info.tc_rate.filter(|x| x.num > 0).map_or(f, |x| r.to_frame_round(x.from_frame(f))));
                r.timecode(zero + r.to_frame_round(t), m.info.drop_frame)
            }
        }
    }
    fn picture(&self, app: &App, t: Time, w: u32, h: u32) -> Result<pn_engine::Picture> {
        match self {
            What::Timeline(s, ..) => super::super::view::shot(app, s, t, &RenderOpts::new(w, h)),
            What::Media(m, ..) => super::super::view::media_frame(app, &app.project(), m, t, &RenderOpts::new(w, h)),
        }
    }
}
fn what(app: &App, a: &Args) -> Result<What> {
    let ids: Vec<Id> = a.ids("ids", "media")?;
    if !ids.is_empty() {
        crate::there::media(&app.project(), &ids)?;
        ensure!(ids.len() == 1, "op=clip shows one media item at a time");
        let m = app.project().media.get(&ids[0]).cloned().with_context(|| format!("no media:{}", ids[0]))?;
        let v = m.info.video.first().with_context(|| format!("'{}' has no picture", m.name))?;
        ensure!(!m.info.is_still(), "'{}' is a still; frame_get(op=media) shows it", m.name);
        let (f, t) = crate::there::range_of_media(a, &m, v.rate)?;
        let (f, t) = (f.unwrap_or(Time::ZERO), t.unwrap_or(m.info.duration));
        ensure!(t > f, "from {:.3} and to {:.3} s leave nothing of '{}' ({:.3} s)", f.secs(), t.secs(), m.name, m.info.duration.secs());
        return Ok(What::Media(m, f, t));
    }
    let s = app.seq(a)?;
    let (f, t) = if a.get("clip").is_some() {
        let id = a.clip("clip", app, &s)?;
        let c = s.clip(id).context("clip")?;
        (c.start, c.end())
    } else {
        let (f, t) = crate::there::range(app, a, &s)?;
        (f.unwrap_or(Time::ZERO), t.unwrap_or(s.duration()))
    };
    ensure!(t > f, "nothing to show: the range is empty");
    Ok(What::Timeline(s, f, t))
}
pub(crate) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let w = what(app, a)?;
    if a.str("as") == Some("video") { movie(app, c, a, &w) } else { strip(app, c, a, &w) }
}
/// Frames of a stretch and the size of their tiles, inside of a budget of tokens.
pub(super) fn layout(secs: f64, fps: f64, shape: f64, budget: u64) -> (usize, usize, u32, u32) {
    let want = ((secs * fps).ceil() as usize).clamp(2, 64);
    let mut best = (1, 1, 64, 36);
    // as many frames as were asked for, unless they get too small to see anything
    for n in (1..=want).rev() {
        let cols = [1usize, 2, 3, 4, 5, 6, 8].into_iter().filter(|c| *c <= n).min_by(|x, y| {
            let long = |c: usize| {
                let r = n.div_ceil(c);
                let k = c as f64 * shape / r as f64;
                k.max(1.0 / k)
            };
            long(*x).total_cmp(&long(*y))
        });
        let cols = cols.unwrap_or(1);
        let rows = n.div_ceil(cols);
        let px = budget as f64 * 750.0 * 0.95;
        // the gaps count too; long sides beyond 1568 are scaled down by models
        let tw = ((px / (cols * rows) as f64 * shape).sqrt()).min(1568.0 / cols as f64 - 4.0).min((1568.0 / rows as f64 - 4.0) * shape);
        let tw = (tw as u32 & !1).max(2);
        let th = ((tw as f64 / shape) as u32 & !1).max(2);
        best = (n, cols, tw, th);
        if tw.min(th) >= 90 || n <= 4 {
            break;
        }
    }
    best
}
fn strip(app: &App, c: &Ctx, a: &Args, w: &What) -> Result<Out> {
    use super::super::view;
    let (f, t) = w.range();
    let secs = (t - f).secs();
    let budget = a.i64("max_tokens").unwrap_or(1200) as u64;
    let fps = a.f64("fps").unwrap_or_else(|| (24.0 / secs.max(1.0)).clamp(0.25, 4.0));
    let (n, cols, tw, th) = layout(secs, fps, w.shape(), budget);
    let rate = w.rate();
    let mut tiles = vec![];
    let mut at = vec![];
    let mut lacks = vec![];
    for i in 0..n {
        ensure!(!(c.cancelled)(), "cancelled");
        (c.progress)(i as f64 / n as f64, "frames");
        let x = f + Time(mul_div((t - f).0, 2 * i as i64 + 1, 2 * n as i64));
        let x = rate.snap_down(x).max(f);
        let pic = w.picture(app, x, tw, th)?;
        let label = w.tc(x);
        if !pic.lacks.is_empty() {
            let mut o = json!({"at": label});
            view::told(&mut o, &pic);
            lacks.push(o);
        }
        let mut img = pic.image;
        // the plate takes a sixth of the tile at most
        let dot = (tw / 6 / (label.len() as u32 * 2)).clamp(1, 4);
        glyphs::draw(&mut img, &label, 0, th.saturating_sub(glyphs::size(&label, dot).1), dot);
        tiles.push(img);
        at.push(label);
    }
    let img = view::tile(&tiles, cols, 4);
    let picture = view::pack(&img, a, "strip".into())?;
    let mut images = vec![picture];
    let mut o = json!({"frames": n, "every_s": r3(secs / n as f64), "from_tc": w.tc(f), "to_tc": w.tc(t), "at": at, "size": [img.w, img.h], "layout": format!("{cols} columns, reading order, timecode at the lower left"), "tokens_estimate": tokens(img.w, img.h), "max_tokens": budget});
    if !lacks.is_empty() {
        o["not_whole"] = json!(lacks)
    }
    if a.bool("embed") == Some(true) {
        let most = a.i64("max_bytes").unwrap_or(2_000_000) as u64;
        let mine = images[0].bytes.len() as u64;
        ensure!(mine < most, "the strip alone is {mine} bytes, more than {most}: give a smaller max_tokens or a larger max_bytes");
        match listened(app, c, w, most - mine)? {
            None => o["sound"] = Value::Null,
            Some((bytes, kbps)) => {
                o["sound"] = json!({"format": "mp3", "seconds": r3(secs), "kbps": kbps, "bytes": bytes.len()});
                images.push(Image { bytes, mime: "audio/mpeg", label: "sound".into() })
            }
        }
        let all: u64 = images.iter().map(|i| i.bytes.len() as u64).sum();
        (o["bytes"], o["max_bytes"]) = (json!(all), json!(most));
    }
    Ok(Out { json: o, images })
}
/// The sound of a stretch, in one channel, inside of so many bytes: MP3 and its kb/s. None: there is none.
fn listened(app: &App, c: &Ctx, w: &What, most: u64) -> Result<Option<(Vec<u8>, u32)>> {
    const RATE: u32 = 48000;
    let (f, t) = w.range();
    let secs = (t - f).secs();
    ensure!(secs <= LONGEST, "{secs:.0} s is too long for a preview with sound ({LONGEST:.0} s at most): give from and to");
    let (p, q) = stretch(app, w)?;
    if !heard(&q) {
        return Ok(None);
    }
    let n = (t - f).to_scale(RATE as i64);
    let x = pn_audio::offline::render_range(&p, &q, RATE, (0, n), &*app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| !(c.cancelled)())?;
    ensure!(!(c.cancelled)(), "cancelled");
    let mono: Vec<f32> = x.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect();
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = cache_dir().join("previews");
    std::fs::create_dir_all(&dir)?;
    for kbps in [96u32, 64, 48, 32] {
        // (a frame more at both ends, and the first one that says what is in it)
        if ((secs + 0.2) * kbps as f64 * 125.0) as u64 > most {
            continue;
        }
        let path = dir.join(format!("sound-{}-{}.mp3", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let set = pn_media::SoundSettings { format: pn_media::SoundFormat::Mp3, codec: pn_media::AudioCodec::Aac, rate: RATE, channels: 1, bitrate: kbps * 1000, ..Default::default() };
        let bytes = (|| {
            let mut s = pn_media::create_sound(&path, &set)?;
            s.write(&mono)?;
            Ok::<_, AnyError>(std::fs::read(s.finish()?.1)?)
        })();
        let _ = std::fs::remove_file(&path);
        let bytes = bytes?;
        if bytes.len() as u64 <= most {
            return Ok(Some((bytes, kbps)));
        }
    }
    bail!("{secs:.1} s of sound do not go into {most} bytes: give a shorter stretch or a larger max_bytes")
}
/// Seconds of a movie, or of sound, at most.
const LONGEST: f64 = 120.0;
/// Only what is shown: a timeline that begins where the stretch does, with the timecode that it has there.
fn stretch(app: &App, w: &What) -> Result<(ProjectRef, SequenceRef)> {
    let (f, t) = w.range();
    let (p, seq) = match w {
        What::Timeline(s, ..) => (app.project(), s.clone()),
        What::Media(m, ..) => pn_engine::analysis::source_timeline(&app.project(), m),
    };
    let mut q = (*seq).clone();
    for tr in q.tracks_mut() {
        // the preview is nobody's edit: locks do not hold it up
        Arc::make_mut(tr).locked = false;
    }
    let mut x = (*p).clone();
    let (id, end) = (q.id, q.duration());
    x.sequences.insert(id, Arc::new(q));
    if t < end {
        ed::extract(&mut x, id, t, end, &[])?;
    }
    if f.0 > 0 {
        ed::extract(&mut x, id, Time::ZERO, f, &[])?;
    }
    let mut q = (**x.seq(id).context("timeline")?).clone();
    q.start_tc += f;
    (q.mark_in, q.mark_out) = (None, None);
    ensure!(q.frame_count() > 0, "nothing is seen in this stretch");
    let q = Arc::new(q);
    x.sequences.insert(q.id, q.clone());
    Ok((Arc::new(x), q))
}
/// Slow enough to be small, a whole part of the rate so that no frame stands twice as long as another.
fn slower(rate: FrameRate) -> FrameRate {
    let part = (rate.fps() / 12.0).floor().max(1.0);
    FrameRate::new(rate.num, rate.den * part as i32)
}
fn settings(w: &What, q: &Sequence, height: u32, mbps: f64) -> ExportSettings {
    ExportSettings {
        codec: pn_media::VideoCodec::H264,
        width: ((height as f64 * w.shape()) as u32 / 2 * 2).max(2),
        height,
        rate: Some(slower(w.rate())),
        bitrate_mbps: mbps,
        audio: if heard(q) { pn_media::AudioCodec::Aac } else { pn_media::AudioCodec::None },
        audio_bitrate_kbps: 64,
        audio_channels: 1,
        burn_timecode: true,
        timecode_track: false,
        color_space: "rec709".into(),
        gop_secs: 4.0,
        damaged: pn_engine::damage::Damaged::Conceal,
        ..Default::default()
    }
}
fn heard(q: &Sequence) -> bool {
    q.audio.iter().any(|t| !t.clips.is_empty())
}
/// Megabits a second for `secs` seconds in `most` bytes with room for sound.
fn first_guess(most: u64, secs: f64, sound: bool) -> f64 {
    ((most as f64 * 8.0 * 0.85 / secs.max(0.5) / 1e6) - if sound { 0.064 } else { 0.0 }).clamp(0.08, 4.0)
}
/// Makes it until it is small enough, each time with less; what is too large after four times is refused.
fn within(most: u64, first: f64, make: &mut dyn FnMut(f64) -> Result<u64>) -> Result<u64> {
    let mut mbps = first;
    let mut n = 0;
    for _ in 0..4 {
        n = make(mbps)?;
        if n <= most {
            return Ok(n);
        }
        mbps = (mbps * 0.85 * most as f64 / n as f64).max(0.04);
    }
    bail!("{n} bytes are more than {most}: give a shorter stretch, a smaller width or a larger max_bytes")
}
fn movie(app: &App, c: &Ctx, a: &Args, w: &What) -> Result<Out> {
    let (f, t) = w.range();
    let secs = (t - f).secs();
    ensure!(secs <= LONGEST, "{secs:.0} s is too long for a preview ({LONGEST:.0} s at most): give from and to");
    let most = a.i64("max_bytes").unwrap_or(2_000_000) as u64;
    let asked = a.u32("width").map(|x| (x as f64 / w.shape()) as u32);
    let height = asked.unwrap_or(360).clamp(120, 1080) & !1;
    if asked.is_some_and(|h| !(120..=1080).contains(&h)) {
        crate::value::warn(format!("a preview is 120 to 1080 pixels high: it is {height}"))
    }
    let (p, q) = stretch(app, w)?;
    let dir = cache_dir().join("previews");
    std::fs::create_dir_all(&dir)?;
    let name = format!("preview-{:016x}.mp4", hash64(format!("{:?}{}{}{height}{most}", w.range(), q.id, app.engine.doc.revision()).as_bytes(), std::process::id() as u64));
    let path = dir.join(name);
    let sound = heard(&q);
    let mut tries = 0;
    let bytes = within(most, first_guess(most, secs, sound), &mut |mbps| {
        tries += 1;
        let job = app.engine.exporter.add_snapshot(p.clone(), q.clone(), &path, settings(w, &q, height, mbps), true)?;
        let s = loop {
            if (c.cancelled)() {
                app.engine.exporter.cancel(job);
                bail!("cancelled")
            }
            let s = app.engine.exporter.wait(job, std::time::Duration::from_millis(200)).context("the preview job is gone")?;
            (c.progress)(s.progress as f64, "preview");
            if !s.live() {
                break s;
            }
        };
        ensure!(s.state == JobState::Done, "the preview could not be made: {}", s.error);
        app.engine.exporter.forget(job);
        Ok(std::fs::metadata(&path)?.len())
    })
    // (what is too large is nothing to keep)
    .inspect_err(|_| drop(std::fs::remove_file(&path)))?;
    let set = settings(w, &q, height, 1.0);
    let o = json!({"path": path, "bytes": bytes, "max_bytes": most, "from_tc": w.tc(f), "to_tc": w.tc(t), "seconds": r3(secs), "fps": r3(slower(w.rate()).fps()), "size": [set.width, set.height], "sound": sound, "burnt_in": "timecode"});
    let images = if a.bool("embed") == Some(true) { vec![Image { bytes: std::fs::read(&path)?, mime: "video/mp4", label: "preview".into() }] } else { vec![] };
    Ok(Out { json: o, images })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    /// 25 fps: a countdown, a grid and bars of 4 s each over a sound that is never the same twice.
    fn film(name: &str) -> (Arc<App>, PathBuf) {
        let d = std::env::temp_dir().join(format!("pn-preview-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let app = App::new(pn_engine::Engine::new());
        let c = |t: &str, a: Value| app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        let mut r = pn_audio::dsp::math::Rng(5);
        let x: Vec<f32> = (0..12 * 48000 * 2).map(|_| r.gauss() * 0.1).collect();
        pn_audio::offline::write_wav(&d.join("sound.wav"), 48000, 2, 24, &x).unwrap();
        c("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
        for g in ["countdown", "grid", "smpte_bars"] {
            c("place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}));
        }
        c("media_import", json!({"paths": [d.join("sound.wav")]}));
        c("place", json!({"source": {"media": "sound.wav"}, "mode": "overwrite", "at": "0", "audio_track": "A1"}));
        (app, d)
    }
    fn plain(w: u32, h: u32, px: impl Iterator<Item = [f32; 4]>) -> pn_vision::frames::Picture {
        let rgb: Vec<u8> = px.flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
        pn_vision::frames::Picture::from_rgb(w, h, &rgb)
    }
    fn picture(app: &App, p: &ProjectRef, q: &SequenceRef, t: Time) -> Vec<[f32; 4]> {
        let plan = pn_render::Plan::build(p, q, t, &RenderOpts { exact: true, ..RenderOpts::new(320, 180) });
        let set = app.engine.frames.collect(&plan);
        pn_render::render_image(&pn_gpu::gpu().background, &plan, &app.engine.frames.lookup(&set)).unwrap().0.px
    }
    fn sound(app: &App, p: &ProjectRef, q: &SequenceRef, a: f64, b: f64) -> Vec<f32> {
        let s = |x: f64| (x * 48000.0).round() as i64;
        pn_audio::offline::render_range(p, q, 48000, (s(a), s(b)), &*app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap()
    }
    /// What is made into a movie is the stretch that was asked for: its pictures, its sound and its timecode, with locked tracks and whatever lies before it.
    #[test]
    fn a_stretch_is_the_part_that_was_asked_for() {
        let (app, d) = film("stretch");
        app.call(&Ctx::none(), "timeline", json!({"op": "settings", "values": {"start_timecode": "01:00:00:00"}})).unwrap();
        app.call(&Ctx::none(), "track", json!({"op": "set", "track": "A1", "values": {"locked": true}})).unwrap();
        let w = what(&app, &Args::new(json!({"op": "clip", "as": "video", "from": "2", "to": "6"})).unwrap()).unwrap();
        let (p, q) = stretch(&app, &w).unwrap();
        let (p0, q0) = (app.project(), app.project().active().unwrap().clone());
        assert_eq!((q.frame_count(), w.tc(w.range().0).as_str(), tc(&q, Time::ZERO).as_str(), tc(&q, q.rate.from_frame(99)).as_str()), (100, "01:00:02:00", "01:00:02:00", "01:00:05:24"));
        let r = q.rate;
        for k in [0, 1, 49, 50, 51, 99] {
            assert!(picture(&app, &p, &q, r.from_frame(k)) == picture(&app, &p0, &q0, r.from_frame(50 + k)), "frame {k}");
        }
        assert!(picture(&app, &p, &q, Time::ZERO) != picture(&app, &p0, &q0, Time::ZERO), "pictures that are the same prove nothing");
        let (x, y) = (sound(&app, &p, &q, 0.0, 4.0), sound(&app, &p0, &q0, 2.0, 6.0));
        // (but for the instant in which a cut is made without a click, at both ends)
        let edge = 48 * 2 * 5;
        let e = x.iter().zip(&y).skip(edge).take(x.len() - 2 * edge).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(x.len() == y.len() && e < 1e-4 && x.iter().any(|v| v.abs() > 0.05), "the sound of it: {e}");
        assert!(*app.project() == *p0, "nothing of the project changes");
        // how it is written
        let s = settings(&w, &q, 360, 1.0);
        assert!(s.burn_timecode && s.codec == pn_media::VideoCodec::H264 && s.audio == pn_media::AudioCodec::Aac && s.audio_channels == 1);
        assert_eq!((s.width, s.height, s.rate), (640, 360, Some(FrameRate::new(25, 2))), "every second frame");
        // without sound there is none
        app.call(&Ctx::none(), "track", json!({"op": "set", "track": "A1", "values": {"locked": false}})).unwrap();
        app.call(&Ctx::none(), "edit", json!({"op": "delete", "clips": ["track:A1"]})).unwrap();
        let w = what(&app, &Args::new(json!({"op": "clip", "from": "2", "to": "6"})).unwrap()).unwrap();
        let (_, q) = stretch(&app, &w).unwrap();
        assert!(settings(&w, &q, 360, 1.0).audio == pn_media::AudioCodec::None);
        app.engine.shutdown(true);
        let _ = std::fs::remove_dir_all(d);
    }
    /// The frames that are written, with the settings of the movie but as pictures (no encoder): as many as the range has at the slower rate, each with
    /// the timecode of its place in the timeline burnt in.
    #[test]
    fn the_frames_of_a_preview_have_their_timecode() {
        let (app, d) = film("frames");
        let w = what(&app, &Args::new(json!({"op": "clip", "as": "video", "from": "2", "to": "6"})).unwrap()).unwrap();
        let (p, q) = stretch(&app, &w).unwrap();
        let q0 = app.project().active().unwrap().clone();
        let set = ExportSettings { kind: pn_engine::export::Kind::Animation, animation: pn_engine::export::AnimationFormat::Apng, audio: pn_media::AudioCodec::None, ..settings(&w, &q, 360, 1.0) };
        let job = app.engine.exporter.add_snapshot(p, q, &d.join("f.png"), set, true).unwrap();
        let s = app.engine.exporter.wait(job, std::time::Duration::from_secs(60)).unwrap();
        assert_eq!(s.state, JobState::Done, "{}", s.error);
        let i = pn_media::probe(std::path::Path::new(&s.path)).unwrap();
        let v = &i.video[0];
        assert_eq!((v.width, v.height, v.frames), (640, 360, 50), "4 s at 12.5 frames a second");
        assert!((v.duration.secs() - 4.0).abs() < 1e-3 && (v.rate.fps() - 12.5).abs() < 1e-3, "{v:?}");
        let src = pn_media::open_video(std::path::Path::new(&s.path), 0, Default::default()).unwrap();
        use pn_vision::frames::{View, Want, grab};
        let mut unread = 0;
        for (i, want) in (0..50i64).map(|i| (i, tc(&q0, q0.rate.from_frame(50 + 2 * i)))) {
            let x = grab(&src, i, &Want::picture(1280, View::Display(pn_color::space("rec709")))).unwrap().picture.unwrap();
            let text: String = pn_vision::apple::text(&x, &["en-US"], true, None).unwrap().into_iter().map(|t| t.text).collect::<Vec<_>>().join(" ");
            let digits: String = text.chars().filter(char::is_ascii_digit).collect();
            let want: String = want.chars().filter(char::is_ascii_digit).collect();
            // the reader takes a digit for a letter now and then: that is no other timecode
            if text.chars().all(|c| c.is_ascii_digit() || c == ':' || c == ' ') {
                assert!(digits.ends_with(&want), "frame {i}: {want} in '{text}'");
            } else {
                unread += 1;
            }
        }
        println!("{unread} of 50 could not be read");
        assert!(unread <= 4);
        app.engine.shutdown(true);
        let _ = std::fs::remove_dir_all(d);
    }
    /// Whatever an encoder makes of a number of bits: what comes back is inside of the budget, or it is refused; never more than four times, each time with less.
    #[test]
    fn a_movie_stays_inside_of_its_budget() {
        // (bytes that are there whatever is asked for, how much more than asked it takes)
        for (fixed, over) in [(0.0, 1.0), (0.0, 1.6), (30e3, 1.0), (30e3, 2.5), (120e3, 1.0), (0.0, 9.0), (900e3, 1.0)] {
            for (most, secs) in [(150_000u64, 4.0), (60_000, 4.0), (2_000_000, 60.0), (500_000, 1.0)] {
                for sound in [false, true] {
                    let mut asked = vec![];
                    let r = within(most, first_guess(most, secs, sound), &mut |m| {
                        asked.push(m);
                        Ok((fixed + m * 1e6 / 8.0 * secs * over + if sound { 8000.0 * secs } else { 0.0 }) as u64)
                    });
                    assert!(asked.len() <= 4 && asked.windows(2).all(|w| w[1] < w[0] || w[1] == 0.04), "{asked:?}");
                    match r {
                        Ok(n) => assert!(n <= most, "{n} of {most}"),
                        Err(e) => assert!(asked.len() == 4 && e.to_string().contains("shorter stretch"), "{e}"),
                    }
                    if fixed == 0.0 && over <= 1.6 && !(sound && secs * 8000.0 > most as f64 * 0.5) && most as f64 * 8.0 / secs > 0.2e6 {
                        assert!(asked.len() <= 3, "it gets there: {asked:?}");
                    }
                }
            }
        }
        assert!(within(10, 1.0, &mut |_| bail!("no turn")).unwrap_err().to_string().contains("no turn"), "a failure is said as it is");
    }
    /// Every tile of a strip is the frame of its time, and the time is burnt into it.
    #[test]
    fn tiles_are_the_frames_of_their_times() {
        let (app, d) = film("tiles");
        let o = app.call(&Ctx::none(), "frame_get", json!({"op": "clip", "from": "1", "to": "11", "max_tokens": 2400, "fps": 0.6})).unwrap();
        let at: Vec<String> = o.json["at"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_string()).collect();
        assert_eq!(at.len(), 6, "{}", o.json);
        let f = d.join("strip.jpg");
        std::fs::write(&f, &o.images[0].bytes).unwrap();
        let img = pn_media::load_image(&f).unwrap();
        let cols: usize = o.json["layout"].as_str().unwrap().split(' ').next().unwrap().parse().unwrap();
        let rows = at.len().div_ceil(cols);
        let (tw, th) = ((img.w as usize + 4) / cols - 4, (img.h as usize + 4) / rows - 4);
        let seq = app.project().active().unwrap().clone();
        let frames: Vec<i64> = at.iter().map(|t| { let v: Vec<i64> = t.split(':').map(|x| x.parse().unwrap()).collect(); (v[0] * 3600 + v[1] * 60 + v[2]) * 25 + v[3] }).collect();
        assert!(frames.iter().enumerate().all(|(i, x)| { let part = 250 / 6; (*x - 25) / part == i as i64 || (*x - 25 - 1) / part == i as i64 }), "{frames:?}");
        // a tile against the frame of a time with the words of a time
        let off = |i: usize, k: i64, label: &str| -> (f32, f32) {
            let mut p = super::super::super::view::shot(&app, &seq, seq.rate.from_frame(k), &RenderOpts::new(tw as u32, th as u32)).unwrap().image;
            let dot = (tw as u32 / 6 / (label.len() as u32 * 2)).clamp(1, 4);
            let plate = glyphs::size(label, dot);
            glyphs::draw(&mut p, label, 0, (th as u32).saturating_sub(plate.1), dot);
            let (x0, y0) = ((i % cols) * (tw + 4), (i / cols) * (th + 4));
            let mut d = [0.0f32; 2];
            let mut n = [0.0f32; 2];
            for y in 0..th {
                for x in 0..tw {
                    let (a, b) = (img.px[(y0 + y) * img.w as usize + x0 + x], p.px[y * p.w as usize + x]);
                    let k = ((x as u32) < plate.0 && y as u32 + plate.1 >= th as u32) as usize;
                    d[k] += (0..3).map(|c| (a[c] - b[c]).abs()).sum::<f32>();
                    n[k] += 3.0;
                }
            }
            (d[0] / n[0], d[1] / n[1])
        };
        for i in 0..6 {
            let own = off(i, frames[i], &at[i]);
            println!("tile {i}: {own:?}");
            assert!(own.0 < 0.02 && own.1 < 0.08, "tile {i} is its frame with its time: {own:?}");
            for j in (0..6).filter(|j| *j != i) {
                assert!(off(i, frames[i], &at[j]).1 > own.1 * 1.3, "tile {i} could say {}", at[j]);
                if frames[j] / 100 != frames[i] / 100 {
                    assert!(off(i, frames[j], &at[i]).0 > own.0 * 2.0 + 0.01, "tile {i} could be frame {}", frames[j]);
                }
            }
        }
        app.engine.shutdown(true);
        let _ = std::fs::remove_dir_all(d);
    }
    /// A strip has the sound of its stretch when it is asked for: that of the timeline, as long as it, inside of the bytes that there are; and none where there is none.
    #[test]
    fn a_strip_has_the_sound_of_its_stretch() {
        let (app, d) = film("sound");
        let call = |a: Value| app.call(&Ctx::none(), "frame_get", a);
        let (p0, q0) = (app.project(), app.project().active().unwrap().clone());
        let alone = call(json!({"op": "clip", "from": "2", "to": "6", "max_tokens": 300})).unwrap().images[0].bytes.len() as u64;
        for (most, kbps) in [(2_000_000u64, 96), (alone + 36_000, 64), (alone + 18_000, 32)] {
            let o = call(json!({"op": "clip", "from": "2", "to": "6", "max_tokens": 300, "embed": true, "max_bytes": most})).unwrap();
            let (pic, snd) = (&o.images[0], &o.images[1]);
            assert!(o.images.len() == 2 && pic.mime == "image/jpeg" && snd.mime == "audio/mpeg", "{}", o.json);
            let all = (pic.bytes.len() + snd.bytes.len()) as u64;
            assert!(all <= most && o.json["bytes"].as_u64() == Some(all) && o.json["sound"]["bytes"].as_u64() == Some(snd.bytes.len() as u64) && o.json["sound"]["kbps"] == kbps, "{}", o.json);
            let f = d.join(format!("s{most}.mp3"));
            std::fs::write(&f, &snd.bytes).unwrap();
            let i = pn_media::probe(&f).unwrap();
            assert!((i.audio[0].duration.secs() - 4.0).abs() < 1e-3 && i.audio[0].channels == 1, "{:?}", i.audio[0]);
            // what is heard of it is what the timeline has there, and nowhere else
            let a = pn_media::open_audio(&f, 0, 48000).unwrap();
            a.wait_ready(a.frames()).unwrap();
            let mut x = vec![0f32; a.frames() as usize];
            a.read(0, &mut x);
            let of = |a: f64| -> Vec<f32> { sound(&app, &p0, &q0, a, a + 4.0).chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect() };
            let alike = |y: &[f32]| -> f32 {
                let (n, mut xy, mut xx, mut yy) = (x.len().min(y.len()), 0.0, 1e-9, 1e-9);
                (0..n).for_each(|i| (xy, xx, yy) = (xy + x[i] * y[i], xx + x[i] * x[i], yy + y[i] * y[i]));
                xy / f32::sqrt(xx * yy)
            };
            assert!(x.len() == 4 * 48000 && alike(&of(2.0)) > 0.3 && alike(&of(3.0)).abs() < 0.05, "{} {} {}", x.len(), alike(&of(2.0)), alike(&of(3.0)));
        }
        let e = |a: Value| format!("{:#}", call(a).err().unwrap());
        for most in [60_000, alone + 9_000] {
            let e = e(json!({"op": "clip", "from": "2", "to": "6", "max_tokens": 300, "embed": true, "max_bytes": most}));
            assert!(e.contains("larger max_bytes"), "{most}: {e}");
        }
        assert!(e(json!({"op": "clip", "from": "2", "to": "6", "max_bytes": 90_000})).contains("embed=true"));
        // without sound there is none, and that is said
        app.call(&Ctx::none(), "edit", json!({"op": "delete", "clips": ["track:A1"]})).unwrap();
        let o = call(json!({"op": "clip", "from": "2", "to": "6", "max_tokens": 300, "embed": true})).unwrap();
        assert!(o.images.len() == 1 && o.json["sound"].is_null() && o.json.get("sound").is_some(), "{}", o.json);
        assert_eq!(call(json!({"op": "clip", "from": "2", "to": "6", "max_tokens": 300})).unwrap().images.len(), 1);
        app.engine.shutdown(true);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn strips_stay_inside_of_their_budget() {
        for secs in [0.5, 3.0, 20.0, 600.0] {
            for shape in [16.0 / 9.0, 9.0 / 16.0, 1.0, 2.39] {
                for budget in [100u64, 400, 1200, 4000] {
                    let (n, cols, w, h) = layout(secs, 2.0, shape, budget);
                    let rows = n.div_ceil(cols);
                    let (tw, th) = (cols as u32 * w + 4 * (cols as u32 - 1), rows as u32 * h + 4 * (rows as u32 - 1));
                    let t = tokens(tw, th);
                    assert!(t as f64 <= budget as f64 + 8.0 || n <= 4, "{secs} s {shape:.2} {budget}: {n} frames of {w}x{h}, {t} tokens");
                    assert!(tw <= 1600 && th <= 1600 && n >= 1);
                }
            }
        }
        // more tokens, more to see
        assert!(layout(20.0, 2.0, 16.0 / 9.0, 4000).0 >= layout(20.0, 2.0, 16.0 / 9.0, 400).0);
    }
}
