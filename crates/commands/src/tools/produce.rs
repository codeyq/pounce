//! Work on sound that takes looking at it first: bouncing, presets by kind, automatic mix, music to length, beats, learning noise.
use super::audio::delivery_target;
use super::params::{Target, with_sets};
use super::*;
use crate::heard::{self, Kind};
use pn_audio::analysis::{measure, retime, rhythm, sections};
use pn_audio::offline;
use pn_engine::loudness;
use pn_model::edit as ed;
use std::path::PathBuf;
use std::sync::Arc;

pub(super) const OPS: &[&str] = &["normalize", "remove_silence", "bounce", "type_preset", "auto_mix", "fit_music", "beats", "key", "learn_noise", "renew", "checkerboard", "match", "zero_crossing", "repair_samples", "field_mix", "separate", "tts", "convert", "voices", "consent", "consent_remove"];
pub(super) fn props(mut o: Value) -> Value {
    for (k, v) in [
        ("ids", strs("renew: media:7 ...")),
        ("type", en(&["dialogue", "music", "sfx", "ambience"], "Kind of sound.")),
        ("clean", num("type_preset: how much noise is taken out, 0..100.")),
        ("dur", dur_s("fit_music: the new length.")),
        ("way", int("fit_music: 0 = best, 1, 2 = other cuts.")),
        ("music", num("auto_mix: LU of the music relative to the dialogue, where nobody speaks.")),
        ("duck", boolean("auto_mix: music goes down under speech.")),
        ("every", en(&["beat", "bar"], "beats: what is marked.")),
        ("mark", boolean("beats: puts markers on the clips (default true).")),
        ("apply", boolean("key: sets the key of the first clip on every pitch correction and harmony of the timeline (default true).")),
        ("fx", st("learn_noise: fx:88.")),
        ("by", en(&["speaker", "shot"], "checkerboard: what parts it.")),
        ("edge", en(&["head", "tail", "both"], "zero_crossing: which (default both).")),
        ("within", num("zero_crossing: seconds that an edge may move (0.01).")),
        ("samples", nums("repair_samples: values of the recording from what is heard at `from` on; without them the range is filled in.")),
        ("channels", en(&["both", "left", "right"], "repair_samples: the channels of the recording heard on that side alone (default: all).")),
        ("ref", st("match: what it is made like, clip:12 or media:7.")),
        ("kinds", strs("match: eq, level, room (default: all).")),
        ("amount", num("match: how much, 0..100.")),
        ("amounts", json!({"type": "object", "properties": {"eq": {"type": "number", "minimum": 0, "maximum": 100}, "level": {"type": "number", "minimum": 0, "maximum": 100}, "room": {"type": "number", "minimum": 0, "maximum": 100}}, "description": "match: how much of each, 0..100."})),
        ("crossfade", dur_s("checkerboard: overlap of the parts (default 20 ms; \"0\" = none).")),
        ("as", en(&["ambix", "5.1.4", "7.1.4"], "field_mix: AmbiX (.caf) or decoded for loudspeakers with height (.wav).")),
        ("order", int("field_mix: of the field, 1 to 3 (default 3).")),
        ("path", st("field_mix: the file.")),
        ("overwrite", boolean("field_mix: replace a file that is there.")),
        ("text", st("tts: what is said.")),
        ("voice", st("tts: a voice of op=voices (default: one of the system); convert: a voice of kind voice; consent: the voice that it is about (default: all of theirs).")),
        ("speed", num("tts: percent of the voice's own speed, 50..200 (100).")),
        ("pitch", num("tts: semitones, -12..12 (0).")),
        ("clip", st("tts: a clip that was said: said again, with what is given in place of what it keeps.")),
        ("at", time_s()),
        ("track", st("tts: A1...; default: the first one that is free there, else a new one.")),
        ("who", st("consent: whose voice, as its package names them.")),
        ("agreed", boolean("consent: they agreed (false: they did not; that is kept too).")),
        ("when", st("consent: the day they said it, 2026-12-06.")),
        ("for", st("consent: what for (the work, the use).")),
        ("id", int("consent_remove: the record.")),
    ] {
        o["properties"][k] = v
    }
    o["properties"]["target"] = st("normalize: master. bounce: track:A1, bus:B1 or master.");
    o
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "bounce" => bounce(app, c, a),
        "type_preset" => type_preset(app, c, a),
        "auto_mix" => auto_mix(app, c, a),
        "fit_music" => fit_music(app, c, a),
        "beats" => beats(app, c, a),
        "key" => key(app, c, a),
        "checkerboard" => super::checkerboard::run(app, a),
        "match" => super::matching::run(app, c, a),
        "zero_crossing" => super::samples::zero_crossing(app, a),
        "repair_samples" => super::samples::repair(app, a),
        "field_mix" => super::field_mix::run(app, c, a),
        "tts" | "convert" | "voices" | "consent" | "consent_remove" => super::voices::run(app, c, a),
        "separate" => super::separate::run(app, c, a),
        _ => learn_noise(app, c, a),
    }
}
pub(super) fn snapped(p: Project, seq: Id) -> Result<(ProjectRef, SequenceRef)> {
    let p = Arc::new(p);
    let s = p.seq(seq).cloned().context("timeline")?;
    Ok((p, s))
}
pub(super) fn cancel(c: &Ctx) -> Result<()> {
    ensure!(!(c.cancelled)(), "cancelled");
    Ok(())
}
/// A timeline on which nothing sounds but these clips, with their own effects and volume.
pub(super) fn only_clips(p: &Project, seq: &Sequence, ids: &[Id]) -> Result<(ProjectRef, SequenceRef)> {
    alone(p, seq, ids, |_| false, |_| true)
}
/// The same with the effects of their tracks and their own that `track` and `clip` keep.
fn alone(p: &Project, seq: &Sequence, ids: &[Id], track: impl Fn(&Effect) -> bool, clip: impl Fn(&Effect) -> bool) -> Result<(ProjectRef, SequenceRef)> {
    let mut q = p.clone();
    let s = q.seq_mut(seq.id)?;
    s.master = Default::default();
    s.master_fx.clear();
    s.master_muted = false;
    s.buses.clear();
    s.vcas.clear();
    for t in &mut s.audio {
        let t = Arc::make_mut(t);
        t.clips.retain(|c| ids.contains(&c.id));
        (t.audio, t.feed, t.muted, t.solo) = (Default::default(), Default::default(), false, false);
        t.afx.retain(&track);
        for c in &mut t.clips {
            let c = Arc::make_mut(c);
            c.enabled = true;
            c.afx.retain(&clip);
        }
    }
    s.audio.retain(|t| !t.clips.is_empty());
    snapped(q, seq.id)
}
pub(super) fn free_wav(dir: &std::path::Path, name: &str) -> Result<PathBuf> {
    pn_base::ground::folder(dir)?;
    let clean: String = name.chars().map(|c| if matches!(c, '/' | ':' | '\\') || c.is_control() { '-' } else { c }).take(80).collect();
    (1..10_000).map(|n| dir.join(format!("{} {n:02}.wav", clean.trim()))).find(|p| !p.exists()).context("no free file name")
}
/// Renders a range to a 32-bit float file and describes it for import.
fn render(app: &App, c: &Ctx, mix: &(ProjectRef, SequenceRef), rate: u32, range: (Time, Time), name: &str) -> Result<MediaItem> {
    pn_engine::plugins::needed(&mix.0, &mix.1).context("nothing was written")?;
    let path = free_wav(&super::record::sound_dir(app, "Bounces"), name)?;
    let r = (range.0.to_scale(rate as i64), range.1.to_scale(rate as i64));
    ensure!(r.1 > r.0, "nothing to bounce: the range is empty");
    // (whatever came under that name while it was made stays)
    let made = offline::bounce_wav((&path, Taken::Number), &mix.0, &mix.1, rate, r, 32, &*app.engine.sound.assets, &mut |x| {
        (c.progress)(x, "bouncing");
        !(c.cancelled)()
    })?;
    let path = made.path;
    let mut m = pn_engine::import::item(&path).map_err(|e| unmade(&[path.to_string_lossy().into_owned()], e))?;
    m.name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(m)
}
/// Nothing came of it: the files that were made for it go again, as long as they are those.
pub(super) fn unmade(files: &[String], e: AnyError) -> AnyError {
    for f in files {
        output::unmake(std::path::Path::new(f));
    }
    e
}
pub(super) fn bin(p: &mut Project, name: &str) -> Id {
    if let Some(b) = p.bins.iter().find(|b| b.name == name && b.parent == 0 && !b.trash) {
        return b.id;
    }
    let id = p.new_id();
    p.bins.push(Bin { id, name: name.into(), ..Default::default() });
    id
}
fn bounce(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let rate = seq.sample_rate;
    let target = a.str("target");
    if target.is_none() {
        let ids = a.need_clips("clips", app, &seq)?;
        let mut made: Vec<(Id, MediaItem)> = vec![];
        // before anything is written
        for id in &ids {
            let (t, _, k) = seq.find(*id).context("clip")?;
            ensure!(!t.locked, "track {} is locked: '{}' stays as it is; nothing was written", seq.track_label(t.id), k.name);
            ensure!(t.kind == TrackKind::Audio, "'{}' is not sound; give the clip on the audio track", k.name);
            ensure!(k.head.is_none() && k.tail.is_none(), "'{}' has a transition: its neighbour would not fit any more (remove it, bounce, add it again)", k.name);
        }
        let files = |made: &[(Id, MediaItem)]| made.iter().map(|m| m.1.path.to_string()).collect::<Vec<_>>();
        for id in &ids {
            let (_, _, k) = seq.find(*id).context("clip")?;
            let one = cancel(c).and_then(|_| render(app, c, &only_clips(&p, &seq, &[*id])?, rate, (k.start, k.end()), &format!("{} bounce", k.name)));
            match one {
                Ok(m) => made.push((*id, m)),
                Err(e) => return Err(unmade(&files(&made), e)),
            }
        }
        let done = app.mutate(a, "Bounce in place", |p| {
            let b = bin(p, "Bounces");
            let mut out = vec![];
            for (id, m) in &made {
                // (it took a while: what was made is of the clip as it was then)
                let sound = |k: &Clip| Clip { start: Time::ZERO, link: 0, name: String::new(), label: Default::default(), flags: vec![], note: String::new(), role: String::new(), markers: vec![], connected: Default::default(), ..k.clone() };
                let (was, now) = (seq.find(*id).map(|x| x.2), p.seq(seq.id).and_then(|s| s.find(*id)).map(|x| x.2));
                ensure!(was.map(|k| sound(k)) == now.map(|k| sound(k)), "'{}' was changed while it was bounced; nothing was replaced: bounce it again", was.map_or("", |k| &k.name));
                let media = p.add_media(MediaItem { bin: b, ..m.clone() });
                let k = p.clip_mut(seq.id, *id)?;
                let was = k.media;
                (k.kind, k.media, k.stream, k.sequence) = (ClipKind::Media, media, 0, 0);
                (k.src_in, k.speed, k.reverse, k.freeze, k.remap) = (Time::ZERO, 1.0, false, false, vec![]);
                (k.audio, k.channel_mode, k.channel_order) = (Default::default(), 0, vec![]);
                k.set_fade_in(Time::ZERO);
                k.set_fade_out(Time::ZERO);
                k.afx.clear();
                out.push(json!({"clip": cid(*id), "media": mid(media), "path": m.path, "was": mid(was)}));
            }
            Ok(out)
        });
        let (out, info) = done.map_err(|e| unmade(&files(&made), e))?;
        return Ok(with(info, json!({"bounced": out, "note": "the effects are in the sound now; undo brings the original clips back"})).into());
    }
    let range = super::audio::range_of(app, a, &seq)?;
    let name = target.unwrap_or("master");
    let mut q = (*p).clone();
    let s = q.seq_mut(seq.id)?;
    let (id, label) = match super::params::resolve(app, &seq, name)? {
        Target::Master => (0, "Mix".to_string()),
        Target::Bus(b) => {
            // nothing but this bus reaches the main output, which does nothing
            for t in &mut s.audio {
                let t = Arc::make_mut(t);
                t.solo = false;
                if t.feed.out == 0 {
                    t.feed.sends_only = true
                }
            }
            for x in &mut s.buses {
                let x = Arc::make_mut(x);
                x.solo = false;
                if x.id == b {
                    (x.muted, x.feed) = (false, Feed { vca: x.feed.vca, ..Default::default() });
                } else if x.feed.out == 0 {
                    x.feed.sends_only = true
                }
            }
            (b, seq.bus(b).map_or(String::new(), |b| b.name.clone()))
        }
        Target::Track(t) => {
            ensure!(seq.audio.iter().any(|x| x.id == t), "'{name}' is not an audio track");
            // ducking needs to hear the others: they stay, but only this track gets to the output
            for x in &mut s.audio {
                let x = Arc::make_mut(x);
                x.solo = false;
                if x.id == t {
                    (x.muted, x.feed) = (false, Feed { vca: x.feed.vca, format: x.feed.format, ..Default::default() });
                } else {
                    x.feed = Feed { sends_only: true, ..Default::default() };
                }
            }
            s.buses.clear();
            (t, seq.track(t).map(|t| if t.name.is_empty() { seq.track_label(t.id) } else { t.name.clone() }).unwrap_or_default())
        }
        _ => bail!("bounce clips, a track, a bus or master"),
    };
    if id != 0 {
        s.master = Default::default();
        s.master_fx.clear();
        s.master_muted = false;
    }
    let mix = snapped(q, seq.id)?;
    let m = render(app, c, &mix, rate, range, &format!("{} {label} bounce", seq.name))?;
    let done = app.mutate(a, "Bounce", |p| {
        let b = bin(p, "Bounces");
        let media = p.add_media(MediaItem { bin: b, ..m.clone() });
        let t = ed::add_track(p, seq.id, TrackKind::Audio, None, &format!("{label} bounce"))?;
        let clip = p.new_id();
        let dur = Time::from_scale(range.1.to_scale(rate as i64) - range.0.to_scale(rate as i64), rate as i64);
        let k = Clip { id: clip, media, name: m.name.clone(), start: range.0, dur, ..Default::default() };
        p.track_mut(seq.id, t)?.clips.push(Arc::new(k));
        // it goes where that went: the bus it feeds and its sends; its fader, and those of its groups, are in the sound
        let was = seq.bus(id).map(|b| (b.feed.clone(), b.muted, b.solo)).or(seq.track(id).map(|x| (x.feed.clone(), x.muted, x.solo)));
        let sends = was.iter().flat_map(|w| &w.0.sends).cloned().map(|x| SendTo { id: p.new_id(), ..x }).collect::<Vec<_>>();
        let s = p.seq_mut(seq.id)?;
        if let (Some((feed, muted, solo)), Some(x)) = (&was, s.track_mut(t)) {
            x.feed = Feed { out: feed.out, sends_only: feed.sends_only, sends, ..Default::default() };
            (x.muted, x.solo) = (*muted, *solo);
        }
        // who ducked under it or had it as a key listens to it as it is now
        let heard = s.audio.iter().map(|x| (x.id, &x.audio)).chain(s.buses.iter().map(|b| (b.id, &b.audio))).filter(|(_, a)| id != 0 && pn_model::duck::LISTENS.iter().any(|l| pn_model::duck::named(a, l.0) == Some(id))).map(|x| x.0).collect::<Vec<_>>();
        pn_model::duck::follow(s, &[(id, t)].into_iter().filter(|_| id != 0).collect());
        if id == 0 {
            // the mix stands beside what it was made of, and is not heard twice
            s.track_mut(t).context("track")?.muted = true
        } else if let Some(x) = s.bus_mut(id) {
            x.muted = true
        } else if let Some(x) = s.track_mut(id) {
            x.muted = true
        }
        Ok((media, t, clip, heard))
    });
    let ((media, track, clip, heard), info) = done.map_err(|e| unmade(&[m.path.to_string()], e))?;
    let label = app.seq(a)?.track_label(track);
    let what = if id == 0 { String::new() } else { super::mixer::strip_name(&seq, id) };
    let pre = |f: &Feed| f.sends.iter().any(|x| x.params.float(schemas::send(), "pre", Time::ZERO) > 0.5);
    if seq.bus(id).is_some_and(|b| pre(&b.feed)) || seq.track(id).is_some_and(|t| pre(&t.feed)) {
        crate::value::warn(format!("{what} has a send before its fader: what it sends now is behind it"));
    }
    if !heard.is_empty() {
        let who: Vec<String> = heard.iter().map(|x| super::mixer::strip_name(&seq, *x)).collect();
        crate::value::warn(format!("{} listened to {what} and listen to track:{label} now, which is behind its fader, equaliser and dynamics", who.join(", ")));
    }
    let outside = |t: &Track| t.clips.iter().any(|k| k.start < range.0 || k.end() > range.1);
    if id != 0 && seq.audio.iter().filter(|t| t.id == id || seq.bus(id).is_some()).any(|t| outside(t)) {
        crate::value::warn(format!("only {} to {} was bounced: outside of it {what} is not heard any more", tc(&seq, range.0), tc(&seq, range.1)));
    }
    Ok(with(info, json!({"media": mid(media), "path": m.path, "track": label, "clip": cid(clip), "muted": if id == 0 { format!("track:{label}") } else { super::mixer::strip_name(&seq, id) }})).into())
}

// ------------------------------------------------------------------ kinds of sound
/// Chain, loudness (LUFS) and whether the peaks are watched.
fn chain(kind: &str, clean: f64) -> Vec<(&'static str, Vec<(&'static str, f32)>)> {
    match kind {
        "dialogue" => {
            let mut v = vec![("filter", vec![("type", 1.0), ("freq", 75.0), ("slope", 1.0)])];
            if clean > 0.0 {
                v.push(("noise_reduction", vec![("reduction", (clean * 0.18) as f32)]));
            }
            v.push(("de_esser", vec![("detect", 1.0), ("threshold", -9.0), ("range", 6.0)]));
            v.push(("compressor", vec![("threshold", -24.0), ("ratio", 2.5), ("knee", 8.0), ("attack", 8.0), ("release", 140.0)]));
            v
        }
        "music" => vec![("compressor", vec![("threshold", -18.0), ("ratio", 1.5), ("knee", 12.0), ("attack", 25.0), ("release", 250.0)])],
        "sfx" => vec![("limiter", vec![("ceiling", -3.0)])],
        _ => vec![("filter", vec![("type", 1.0), ("freq", 60.0), ("slope", 0.0)]), ("compressor", vec![("threshold", -30.0), ("ratio", 2.0), ("attack", 40.0), ("release", 500.0)])],
    }
}
/// LU relative to the delivery target.
fn place_of(kind: &str) -> f64 {
    match kind {
        "dialogue" => 0.0,
        "music" => -4.0,
        "sfx" => -5.0,
        _ => -14.0,
    }
}
fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
fn type_preset(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let kind = a.str("type").context("type is required: dialogue, music, sfx or ambience")?;
    let clean = a.f64("clean").unwrap_or(40.0);
    let ids = a.need_clips("clips", app, &seq)?;
    let (lufs, _) = delivery_target(&p, &seq);
    let level = a.f64("level").unwrap_or(lufs + place_of(kind));
    ensure!((-70.0..=0.0).contains(&level), "level {level} is outside -70 to 0");
    let spec = chain(kind, clean);
    let ca = schemas::clip_audio();
    let dress = |p: &mut Project, id: Id| -> Result<()> {
        let mut fx = vec![];
        for (k, values) in &spec {
            let s = schemas::audio_fx(k).context("effect")?;
            let mut e = Effect::new(p.new_id(), k);
            for (n, v) in values {
                e.params.set_f(s, n, *v)?
            }
            fx.push(e);
        }
        p.clip_mut(seq.id, id)?.afx = fx;
        Ok(())
    };
    let (mut done, mut skipped, mut gains) = (vec![], vec![], vec![]);
    for (i, id) in ids.iter().enumerate() {
        cancel(c)?;
        let k = seq.clip(*id).context("clip")?;
        let go = || -> Result<(f64, f64)> {
            ensure!(seq.find(*id).is_some_and(|f| f.0.kind == TrackKind::Audio), "it is not sound");
            ensure!(!k.audio.animated("volume"), "its volume has keyframes");
            let mut q = (*p).clone();
            dress(&mut q, *id)?;
            q.clip_mut(seq.id, *id)?.audio.set_f(ca, "volume", 0.0)?;
            let s = q.seq(seq.id).cloned().context("timeline")?;
            let mix = only_clips(&q, &s, &[*id])?;
            let m = loudness::measure(&app.engine.sound.assets, &mix.0, &mix.1, (k.start, k.end()), &|_| {}, &|| (c.cancelled)())?.measure;
            let g = loudness::gain_to(&m, level).context("it is silent")?;
            let d = ca.def("volume").context("volume")?;
            Ok((g.clamp(d.min as f64, d.max as f64), m.loudness.integrated as f64))
        };
        match go() {
            Ok((g, was)) => {
                gains.push((*id, g));
                let mut o = json!({"clip": cid(*id), "volume_db": round(g), "before_lufs": round(was), "lufs": round(was + g)});
                // what stood there goes: the chain is the whole of it
                if !k.afx.is_empty() {
                    o["replaced"] = json!(k.afx.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>())
                }
                done.push(o);
            }
            Err(e) => skipped.push(json!({"clip": cid(*id), "name": k.name, "reason": format!("{e:#}")})),
        }
        (c.progress)((i + 1) as f64 / ids.len() as f64, "listening");
    }
    ensure!(!gains.is_empty(), "none of the clips can be treated: {}", skipped.first().map_or("", |s| s["reason"].as_str().unwrap_or("")));
    let ((), info) = app.mutate(a, "Audio type", |p| {
        for (id, g) in &gains {
            dress(p, *id)?;
            p.clip_mut(seq.id, *id)?.audio.set_f(ca, "volume", round(*g) as f32)?
        }
        Ok(())
    })?;
    Ok(with(info, json!({"type": kind, "target_lufs": round(level), "clips": done, "skipped": skipped, "chain": spec.iter().map(|s| s.0).collect::<Vec<_>>()})).into())
}

// ------------------------------------------------------------------ automatic mix
use pn_model::mixing::role as name_hint;
/// A timeline with one track by itself, through its strip, and nothing behind it.
fn only_track(p: &Project, seq: &Sequence, t: Id, plain: bool) -> Result<(ProjectRef, SequenceRef)> {
    let mut q = p.clone();
    let s = q.seq_mut(seq.id)?;
    s.audio.retain(|x| x.id == t);
    s.master = Default::default();
    s.master_fx.clear();
    s.master_muted = false;
    s.buses.clear();
    s.vcas.clear();
    let x = s.track_mut(t).context("track")?;
    (x.muted, x.solo) = (false, false);
    x.feed = Feed { format: x.feed.format, ..Default::default() };
    if plain {
        x.audio = Default::default();
        x.afx.clear();
    }
    snapped(q, seq.id)
}
fn mono(app: &App, c: &Ctx, mix: &(ProjectRef, SequenceRef), range: (Time, Time)) -> Result<Vec<f32>> {
    let (f, t) = (range.0.to_scale(48000), range.1.to_scale(48000));
    let mut m = pn_audio::Mixer::new(48000);
    let o = pn_audio::RenderOpts { meters: false, ..pn_audio::RenderOpts::offline() };
    let mut out = Vec::with_capacity((t - f) as usize);
    let mut buf = vec![0f32; 96000];
    let mut at = f;
    while at < t {
        cancel(c)?;
        let n = (t - at).min(48000) as usize;
        m.render(&mix.0, &mix.1, at, &mut buf[..n * 2], &*app.engine.sound.assets, &o);
        if let Some(e) = m.take_fault() {
            bail!("{e}")
        }
        out.extend(buf[..n * 2].as_chunks::<2>().0.iter().map(|x| (x[0] + x[1]) * 0.5));
        at += n as i64;
    }
    Ok(out)
}
/// Sound (mono at 48 kHz) of a place: it goes on for seconds at one level, where hits and steps come and go.
fn steady(x: &[f32]) -> bool {
    let levels: Vec<f64> = x.chunks(24000).map(|w| 10.0 * (w.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / w.len() as f64).max(1e-12).log10()).collect();
    let on: Vec<bool> = levels.iter().map(|l| *l > -65.0).collect();
    let runs = on.iter().zip(std::iter::once(&false).chain(&on)).filter(|x| *x.0 && !*x.1).count();
    let mut heard: Vec<f64> = levels.into_iter().filter(|l| *l > -65.0).collect();
    heard.sort_by(f64::total_cmp);
    let at = |q: f64| heard[((heard.len() - 1) as f64 * q) as usize];
    // four seconds at a time, at least, and as much as gusts of wind from the quiet to the loud of it, at most
    runs > 0 && heard.len() >= 8 * runs && at(0.9) - at(0.1) <= 18.0
}
fn auto_mix(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let range = super::audio::range_of(app, a, &seq)?;
    let (lufs, tp) = delivery_target(&p, &seq);
    let level = a.f64("level").unwrap_or(lufs);
    ensure!((-70.0..=-5.0).contains(&level), "level {level} is outside -70 to -5");
    let music = a.f64("music").unwrap_or(-6.0);
    let duck = a.bool("duck").unwrap_or(true);
    let st = schemas::track_audio();
    struct Heard {
        id: Id,
        index: usize,
        kind: &'static str,
        sure: f32,
        lufs: f64,
    }
    let mut heard: Vec<Heard> = vec![];
    let audible: Vec<usize> = seq.audio.iter().enumerate().filter(|(_, t)| !t.muted && t.clips.iter().any(|k| k.enabled && k.start < range.1 && k.end() > range.0)).map(|x| x.0).collect();
    for (n, i) in audible.iter().enumerate() {
        cancel(c)?;
        let t = &seq.audio[*i];
        (c.progress)(n as f64 / audible.len() as f64 * 0.7, "listening to the tracks");
        let mix = only_track(&p, &seq, t.id, true)?;
        let m = loudness::measure(&app.engine.sound.assets, &mix.0, &mix.1, range, &|_| {}, &|| (c.cancelled)())?.measure;
        if m.loudness.integrated <= -69.0 {
            continue;
        }
        let (kind, sure) = match name_hint(&t.name) {
            Some(k) => (k, 1.0),
            None => {
                // at most three minutes, from the first sound on
                let first = t.clips.iter().find(|k| k.enabled && k.end() > range.0).map_or(range.0, |k| k.start.max(range.0));
                let x = mono(app, c, &mix, (first, range.1.min(first + Time::SECOND * 180)))?;
                let y = pn_audio::MemAsset::mono(48000, x.clone());
                let mut w = [0.0f64; 4];
                for s in heard::listen(&y, 0.0, x.len() as f64 / 48000.0, &|_| !(c.cancelled)())? {
                    let k = match s.kind {
                        Kind::Speech => 0,
                        Kind::Music => 1,
                        Kind::Effects => 2,
                        Kind::Crowd => 3,
                        // (what is not heard says nothing about what it is)
                        Kind::Silence => continue,
                    };
                    w[k] += (s.to - s.from) * s.sure as f64;
                }
                let total: f64 = w.iter().sum::<f64>().max(1e-9);
                let k = (0..4).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap_or(2);
                (["dialogue", "music", if k == 2 && steady(&x) { "ambience" } else { "sfx" }, "ambience"][k], (w[k] / total) as f32)
            }
        };
        heard.push(Heard { id: t.id, index: *i, kind, sure, lufs: m.loudness.integrated as f64 });
    }
    ensure!(!heard.is_empty(), "nothing is heard in this range");
    let speech = heard.iter().find(|h| h.kind == "dialogue").map(|h| h.id);
    let place = |k: &str| if k == "music" && speech.is_some() { music } else if k == "music" { 0.0 } else { place_of(k) };
    let build = |p: &mut Project, trim: &[f64]| -> Result<()> {
        for (h, trim) in heard.iter().zip(trim) {
            let t = p.track_mut(seq.id, h.id)?;
            let mut set = |k: &str, v: f32| t.audio.set_f(st, k, v);
            // voices are brought up behind their compressor, so that their fader stays free
            let gain = level + place(h.kind) - h.lufs + trim;
            let makeup = if h.kind == "dialogue" { round(gain.clamp(0.0, 24.0)) } else { 0.0 };
            set("volume", round((gain - makeup).clamp(-40.0, 12.0)) as f32)?;
            if h.kind == "dialogue" {
                // rumble out, a little presence, peaks held
                for (k, v) in [("eq_on", 1.0), ("eq1_type", 1.0), ("eq1_freq", 75.0), ("eq4_freq", 3200.0), ("eq4_gain", 1.5), ("comp_on", 1.0), ("comp_threshold", (h.lufs + 4.0).clamp(-50.0, -6.0) as f32), ("comp_ratio", 2.5), ("comp_attack", 8.0), ("comp_release", 140.0), ("comp_makeup", makeup as f32)] {
                    set(k, v)?
                }
            }
            if let Some(d) = speech.filter(|_| duck && h.kind == "music") {
                for (k, v) in [("duck_on", 1.0), ("duck_amount", 10.0), ("duck_threshold", (level - 14.0) as f32), ("duck_attack", 120.0), ("duck_release", 700.0)] {
                    set(k, v)?
                }
                pn_model::duck::set_source(&mut t.audio, Some(d));
            }
        }
        Ok(())
    };
    // what the processing of a strip takes away is given back at its fader
    let mut trim = vec![0.0; heard.len()];
    let mut q = (*p).clone();
    build(&mut q, &trim)?;
    for (h, trim) in heard.iter().zip(&mut trim).filter(|x| x.0.kind == "dialogue") {
        cancel(c)?;
        let mix = only_track(&q, q.seq(seq.id).context("timeline")?, h.id, false)?;
        let m = loudness::measure(&app.engine.sound.assets, &mix.0, &mix.1, range, &|_| {}, &|| (c.cancelled)())?.measure;
        *trim = (level + place(h.kind) - m.loudness.integrated as f64).clamp(-12.0, 12.0);
    }
    let mut q = (*p).clone();
    build(&mut q, &trim)?;
    q.seq_mut(seq.id)?.master.reset("volume");
    let mut cur = snapped(q, seq.id)?;
    let (mut gain, mut reached) = (0.0f64, 0.0f64);
    let base = cur.clone();
    for k in 0..8 {
        (c.progress)(0.7 + 0.035 * k as f64, "bringing the mix to its target");
        let m = loudness::measure_main(&app.engine.sound.assets, &cur.0, &cur.1, range, &|_| {}, &|| (c.cancelled)())?;
        reached = m.loudness.integrated as f64;
        let d = loudness::gain_to(&m, level).context("the mix is silent")?;
        let next = (gain + d).clamp(-30.0, 12.0);
        if d.abs() < 0.05 || (next - gain).abs() < 0.02 {
            break;
        }
        gain = next;
        cur = loudness::with_gain(&base.0, &base.1, gain, tp)?;
    }
    let ((), info) = app.mutate(a, "Automatic mix", |p| {
        build(p, &trim)?;
        let m = &mut p.seq_mut(seq.id)?.master;
        m.set_f(st, "volume", round(gain) as f32)?;
        m.set_f(st, "lim_on", 1.0)?;
        m.set_f(st, "lim_ceiling", tp as f32)
    })?;
    let tracks: Vec<Value> = heard.iter().map(|h| json!({"track": seq.track_label(h.id), "kind": h.kind, "confidence": round(h.sure as f64), "before_lufs": round(h.lufs), "place_lu": place(h.kind), "ducked": h.kind == "music" && duck && speech.is_some()})).collect();
    let mut o = with(info, json!({"tracks": tracks, "target_lufs": round(level), "reached_lufs": round(reached), "main_gain_db": round(gain)}));
    if (reached - level).abs() > 0.5 {
        o["warning"] = json!(format!("{reached:.1} instead of {level:.1}: the faders are at the end of their travel or the peaks meet the limit; raise the clips (normalize) and run it again"))
    } else if heard.iter().any(|h| h.sure < 0.5) {
        o["warning"] = json!("some tracks are hard to tell apart; name them (dialogue, music, sfx, ambience) and run it again")
    }
    Ok(o.into())
}

// ------------------------------------------------------------------ music
/// The clip's own sound before its volume, mono at 48 kHz: its whole media, so that cuts can use all of it.
fn song(app: &App, p: &Project, k: &Clip) -> Result<Vec<f32>> {
    ensure!(k.kind == ClipKind::Media, "'{}' has no media of its own", k.name);
    let m = p.media.get(&k.media).context("its media is gone")?;
    ensure!(!m.offline, "'{}' is offline; relink it", m.name);
    let x = app.engine.sound.assets.get(m, k.stream, 48000).with_context(|| format!("the sound of '{}' cannot be read", m.name))?;
    x.wait_ready(x.frames())?;
    ensure!(x.frames() < 48000 * 3600, "longer than an hour");
    pn_audio::analysis::read_mono(&*x, 0, x.frames() as usize)
}
use pn_audio::Assets;
fn fit_music(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let ids = a.need_clips("clips", app, &seq)?;
    ensure!(ids.len() == 1, "give one clip");
    let (t, i, k) = seq.find(ids[0]).context("clip")?;
    ensure!(t.kind == TrackKind::Audio, "'{}' is not sound; give the clip on the audio track", k.name);
    ensure!(k.speed == 1.0 && !k.reverse && k.remap.is_empty() && !k.freeze, "'{}' was retimed; reset its speed first", k.name);
    let dur = seq.rate.snap(a.dur("dur", seq.rate)?.context("dur is required: the new length")?);
    let target = dur.to_scale(48000);
    (c.progress)(0.1, "listening");
    let x = song(app, &p, k)?;
    cancel(c)?;
    let r = retime::recut(&x, 48000, target, a.u32("way").unwrap_or(0) as usize).with_context(|| format!("'{}' cannot be cut to {:.2} s at its beats (it has no steady beat, or the length is too far away)", k.name, dur.secs()))?;
    let next = t.clips.get(i + 1).map(|n| n.start);
    let (track, start, seam) = (t.id, k.start, Time(FLICKS / 25));
    let old = k.clone();
    let (out, info) = app.mutate(a, "Music to length", |p| {
        let end = start + dur;
        ensure!(next.is_none_or(|n| n >= end), "there is no room: the next clip begins before the new end");
        let mut clips: Vec<Clip> = vec![];
        let mut at = start;
        for (n, s) in r.pieces.iter().enumerate() {
            let last = n + 1 == r.pieces.len();
            let span = Time::from_scale(s.to - s.from, 48000);
            let d = if last { end - at } else { Time((span.0 as f64 / r.speed).round() as i64) };
            // keyframes go on as they were on the timeline, markers where what they mark is heard
            let origin = old.key_origin + (at - start);
            let mut x = Clip { id: p.new_id(), start: at, dur: d, src_in: Time::from_scale(s.from, 48000), key_origin: origin, speed: r.speed, link: 0, ..(*old).clone() };
            let heard = |m: &Marker| old.src_in + (m.t - old.key_origin);
            let (from, to) = (Time::from_scale(s.from, 48000), Time::from_scale(s.to, 48000));
            x.markers.retain(|m| heard(m) >= from && heard(m) < to);
            for m in &mut x.markers {
                (m.t, m.dur) = (origin + Time(((heard(m) - from).0 as f64 / r.speed).round() as i64), Time((m.dur.0 as f64 / r.speed).round() as i64));
            }
            (x.head, x.tail) = (None, None);
            x.set_fade_in(Time::ZERO);
            x.set_fade_out(Time::ZERO);
            if n == 0 {
                x.id = old.id;
                x.set_fade_in(old.fade_in.min(d))
            } else {
                x.head = Some(Transition { kind: "audio_fade".into(), dur: seam, align: 0.5, ..Default::default() });
                x.markers.iter_mut().for_each(|m| m.id = p.new_id());
                x.afx.iter_mut().for_each(|e| e.id = p.new_id());
            }
            if last {
                x.fade_out = if r.cut > 0 { Time::SECOND.min(d / 2) } else { old.fade_out.min(d) }
            }
            at = at + d;
            clips.push(x);
        }
        let t = p.track_mut(seq.id, track)?;
        t.clips.retain(|c| c.id != old.id);
        t.clips.extend(clips.iter().cloned().map(Arc::new));
        t.clips.sort_by_key(|c| c.start);
        Ok(clips.iter().map(|c| json!({"clip": cid(c.id), "start": time_json(&seq, c.start), "from_s": round(c.src_in.secs())})).collect::<Vec<_>>())
    })?;
    Ok(with(info, json!({"clips": out, "length_s": dur.secs(), "seams": r.pieces.len() - 1, "roughness": round(r.roughness as f64), "speed": r.speed, "cut_at_end_s": round(r.cut as f64 / 48000.0), "bpm": round(r.bpm)})).into())
}
/// Effects that follow the key: what Find the key sets.
fn follows_key(e: &Effect) -> bool {
    matches!(e.kind.as_str(), "pitch_correct" | "harmony")
}
/// What a clip sounds like where it is, alone, mono at 48 kHz: what it plays with its speed and its pitch, through its own effects and those of its track.
/// Pitch corrections and harmonies are left out (they follow the key, they do not make it), and so is what comes after the track (buses, the main
/// output), which moves a voice that is corrected as it moves the music. A clip of a picture is heard by the sound that is linked to it.
fn heard_alone(app: &App, c: &Ctx, p: &Project, seq: &Sequence, k: &Clip) -> Result<Vec<f32>> {
    let on_audio = |id: Id| seq.find(id).is_some_and(|f| f.0.kind == TrackKind::Audio);
    let ids: Vec<Id> = if on_audio(k.id) {
        vec![k.id]
    } else {
        seq.audio.iter().flat_map(|t| t.clips.iter()).filter(|x| k.link != 0 && x.link == k.link).map(|x| x.id).collect()
    };
    ensure!(!ids.is_empty(), "'{}' has no sound: give a clip of sound, or one of a picture whose sound is linked to it", k.name);
    let clips: Vec<&ClipRef> = ids.iter().filter_map(|id| seq.clip(*id)).collect();
    for x in &clips {
        if x.kind == ClipKind::Media {
            let m = p.media.get(&x.media).context("its media is gone")?;
            ensure!(!m.offline, "'{}' is offline; relink it", m.name);
        }
    }
    let (from, to) = (clips.iter().map(|x| x.start).min().unwrap_or_default(), clips.iter().map(|x| x.end()).max().unwrap_or_default());
    ensure!(to - from < Time::SECOND * 3600, "longer than an hour");
    mono(app, c, &alone(p, seq, &ids, |e| !follows_key(e), |e| !follows_key(e))?, (from, to))
}
/// The key of music clips, by what notes are heard of them; it is set on every pitch correction and harmony of the timeline.
fn key(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    use pn_audio::analysis::key;
    let seq = app.seq(a)?;
    let p = app.project();
    let ids = a.need_clips("clips", app, &seq)?;
    let (mut out, mut skipped, mut first) = (vec![], vec![], None);
    for id in ids {
        cancel(c)?;
        let k = seq.clip(id).context("clip")?;
        let heard = heard_alone(app, c, &p, &seq, k).and_then(|x| key::key(&x, 48000).context("no key stands out in it (too short, no notes or no key)"));
        match heard {
            Ok(g) => {
                first.get_or_insert(g);
                out.push(json!({"clip": cid(id), "name": k.name, "key": g.name(), "tonic": pn_audio::fx::KEYS[g.tonic as usize], "scale": if g.minor { "minor" } else { "major" }, "confidence": round(g.confidence as f64)}))
            }
            Err(e) => skipped.push(json!({"clip": cid(id), "name": k.name, "reason": format!("{e:#}")})),
        }
    }
    let g = first.with_context(|| format!("no key: {}", skipped.first().map_or("", |s| s["reason"].as_str().unwrap_or(""))))?;
    let mut o = json!({"clips": out, "skipped": skipped, "key": g.name()});
    if a.bool("apply").unwrap_or(true) {
        let is = follows_key;
        let set = |e: &mut Effect| -> Result<()> {
            let s = schemas::audio_fx(&e.kind).context("effect")?;
            let scale = s.find("scale").and_then(|i| s.defs[i].choices.iter().position(|c| *c == if g.minor { "minor" } else { "major" })).context("scale")?;
            e.params.set_f(s, "tonic", g.tonic as f32)?;
            e.params.set_f(s, "scale", scale as f32)
        };
        // every one of the timeline: of its tracks and their clips, of its buses and of the main output
        let any = |fx: &[Effect]| fx.iter().any(is);
        let track = |t: &Track| any(&t.afx) || t.clips.iter().any(|c| any(&c.afx));
        if seq.audio.iter().any(|t| track(t)) || seq.buses.iter().any(|b| any(&b.afx)) || any(&seq.master_fx) {
            let (n, info) = app.mutate(a, "Key", |p| {
                let mut n = 0;
                let mut all = |fx: &mut Vec<Effect>| -> Result<()> {
                    for e in fx.iter_mut().filter(|e| is(e)) {
                        set(e)?;
                        n += 1
                    }
                    Ok(())
                };
                let s = p.seq_mut(seq.id)?;
                for t in s.audio.iter_mut().filter(|t| track(t)) {
                    let t = Arc::make_mut(t);
                    all(&mut t.afx)?;
                    for c in t.clips.iter_mut().filter(|c| any(&c.afx)) {
                        all(&mut Arc::make_mut(c).afx)?;
                    }
                }
                for b in s.buses.iter_mut().filter(|b| any(&b.afx)) {
                    all(&mut Arc::make_mut(b).afx)?;
                }
                all(&mut s.master_fx)?;
                Ok(n)
            })?;
            o = with(with(info, o), json!({"set": n}));
        } else {
            o["set"] = json!(0);
        }
    }
    Ok(o.into())
}
fn beats(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let ids = a.need_clips("clips", app, &seq)?;
    let bars = a.str("every") == Some("bar");
    let (mut out, mut marks, mut skipped) = (vec![], vec![], vec![]);
    for id in ids {
        cancel(c)?;
        let k = seq.clip(id).context("clip")?;
        let heard = song(app, &p, k).and_then(|x| {
            let g = rhythm::beats(&x, 48000).context("it has no steady beat")?;
            let parts = sections::sections(&x, 48000, &g);
            Ok((g, parts))
        });
        let (g, parts) = match heard {
            Ok(g) => g,
            Err(e) => {
                skipped.push(json!({"clip": cid(id), "name": k.name, "reason": format!("{e:#}")}));
                continue;
            }
        };
        let (lo, hi) = k.source_range();
        let list: Vec<(usize, Time)> = g.beats.iter().enumerate().map(|(i, b)| (i, Time::from_scale(*b, 48000))).filter(|(_, t)| *t >= lo && *t < hi).collect();
        out.push(json!({"clip": cid(id), "bpm": round(g.bpm), "beats_per_bar": g.meter, "confidence": round(g.confidence as f64), "downbeat_confidence": round(g.downbeat_confidence as f64), "beats": list.len(), "first_beat_s": list.first().map(|x| round(x.1.secs())), "sections": parts.iter().map(|s| json!({"part": ((b'A' + s.label) as char).to_string(), "from_s": round(s.start as f64 / 48000.0), "to_s": round(s.end as f64 / 48000.0)})).collect::<Vec<_>>()}));
        if g.tempi.len() > 1 && let Some(o) = out.last_mut() {
            o["tempo_changes"] = g.tempi.iter().map(|(at, bpm)| json!({"from_s": round(*at as f64 / 48000.0), "bpm": round(*bpm)})).collect()
        }
        // where a moment of the source is in the clip; a speed ramp is searched
        let local = |src: Time| -> Option<Time> {
            let (mut a, mut b) = (k.start, k.end());
            if k.remap.len() < 2 && !k.reverse && !k.freeze {
                return Some(k.key_origin + Time(((src - k.src_in).0 as f64 / k.speed).round() as i64));
            }
            let up = k.source_time(a) < k.source_time(b - Time(1));
            for _ in 0..48 {
                let m = a + (b - a) / 2;
                if (k.source_time(m) < src) == up { a = m } else { b = m }
            }
            Some(k.local_time(a))
        };
        for (i, t) in list {
            let beat = g.bar[i];
            if (!bars || beat == 0) && let Some(l) = local(t) {
                // a bar on which a part begins carries its letter
                let part = parts.iter().find(|s| beat == 0 && (Time::from_scale(s.start, 48000) - t).abs() < Time(FLICKS / 5)).filter(|_| parts.len() > 1);
                marks.push((id, l, beat, part.map(|s| (b'A' + s.label) as char)));
            }
        }
    }
    ensure!(!out.is_empty(), "no beats: {}", skipped.first().map_or("", |s| s["reason"].as_str().unwrap_or("")));
    let mut o = json!({"clips": out, "skipped": skipped});
    if a.bool("mark").unwrap_or(true) {
        ensure!(marks.len() <= 4000, "{} beats are too many to mark; use every=bar", marks.len());
        let (n, info) = app.mutate(a, "Beats", |p| {
            // beats that were marked before are replaced
            for id in marks.iter().map(|m| m.0) {
                p.clip_mut(seq.id, id)?.markers.retain(|m| m.note != "beat")
            }
            for (id, t, beat, part) in &marks {
                let name = part.map_or_else(|| if *beat == 0 { "1".into() } else { String::new() }, |c| c.to_string());
                let m = Marker { id: p.new_id(), t: *t, name, note: "beat".into(), color: if *beat == 0 { LabelColor::Orange } else { LabelColor::Beige }, ..Default::default() };
                p.clip_mut(seq.id, *id)?.markers.push(m)
            }
            for id in marks.iter().map(|m| m.0) {
                p.clip_mut(seq.id, id)?.markers.sort_by_key(|m| (m.t, m.id))
            }
            Ok(marks.len())
        })?;
        o = with(with(info, o), json!({"markers": n}));
    }
    Ok(o.into())
}

// ------------------------------------------------------------------ noise
fn learn_noise(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let id = a.id("fx")?;
    let (from, to) = crate::there::range(app, a, &seq)?;
    let (from, to) = (from.context("from is required: where nothing but the noise is heard")?, to.context("to is required")?);
    ensure!((to - from).secs() >= 0.3 && (to - from).secs() <= 120.0, "0.3 to 120 s of nothing but the noise are needed");
    // the sound as it comes to the effect: what is behind it is taken away
    let mut q = (*p).clone();
    let s = q.seq_mut(seq.id)?;
    let cut = |l: &mut Vec<Effect>| -> bool {
        let Some(i) = l.iter().position(|e| e.id == id) else { return false };
        let is = l[i].kind == "noise_reduction";
        l.truncate(i);
        is
    };
    s.master = Default::default();
    s.master_muted = false;
    let mut found = cut(&mut s.master_fx);
    if !found {
        s.master_fx.clear();
        s.vcas.clear();
        let on_track = s.audio.iter().position(|t| t.afx.iter().any(|e| e.id == id));
        let on_clip = s.audio.iter().position(|t| t.clips.iter().any(|k| k.afx.iter().any(|e| e.id == id)));
        if let Some(b) = s.buses.iter().find(|b| b.afx.iter().any(|e| e.id == id)).map(|b| b.id) {
            let x = s.bus_mut(b).context("bus")?;
            (x.audio, x.feed, x.muted) = (Default::default(), Default::default(), false);
            found = cut(&mut x.afx);
            for t in s.audio.iter_mut().map(Arc::make_mut) {
                t.solo = false;
                if t.feed.out == 0 {
                    t.feed.sends_only = true
                }
            }
        } else if let Some(i) = on_track.or(on_clip) {
            let t = s.audio[i].id;
            s.audio.retain(|x| x.id == t);
            s.buses.clear();
            let x = s.track_mut(t).context("track")?;
            (x.audio, x.feed, x.muted, x.solo) = (Default::default(), Feed { format: x.feed.format, ..Default::default() }, false, false);
            if on_track.is_some() {
                found = cut(&mut x.afx)
            } else {
                x.afx.clear();
                for k in x.clips.iter_mut().map(Arc::make_mut) {
                    k.audio = Default::default();
                    if k.afx.iter().any(|e| e.id == id) {
                        found = cut(&mut k.afx)
                    } else {
                        k.enabled = false
                    }
                }
            }
        }
    }
    ensure!(found, "fx:{id} is no noise_reduction effect of this timeline");
    let mix = snapped(q, seq.id)?;
    let r = (from.to_scale(48000), to.to_scale(48000));
    let x = offline::render_range(&mix.0, &mix.1, 48000, r, &*app.engine.sound.assets, &pn_audio::RenderOpts { meters: false, ..pn_audio::RenderOpts::offline() }, &mut |_| !(c.cancelled)())?;
    let m = measure::measure(&x, 48000);
    ensure!(m.rms > -110.0, "it is silent there: nothing to learn");
    let profile = pn_audio::fx::learn_noise_profile(&x, 48000).context("too short to learn from")?;
    let ((), info) = app.mutate(a, "Learn noise", |p| {
        with_sets(p, seq.id, &Target::Fx(id), |ps, s| {
            ps.set_text("profile", &profile.to_text());
            ps.set_f(s, "adaptive", 0.0)
        })
        .map(|_| ())
    })?;
    Ok(with(info, json!({"fx": format!("fx:{id}"), "noise_rms_dbfs": round(m.rms as f64), "of_s": (to - from).secs()})).into())
}
#[cfg(test)]
mod steady_tests {
    use super::steady;
    fn noise(n: usize) -> Vec<f32> {
        let mut r = pn_audio::dsp::math::Rng(9);
        (0..n).map(|_| r.gauss() * 0.02).collect()
    }
    /// A place goes on for seconds; hits of one level (steps, which are all alike) come and go, and so do a short sound and what swings by more than wind.
    #[test]
    fn a_place_goes_on_and_steps_come_and_go() {
        const R: usize = 48000;
        let x = noise(R * 30);
        assert!(steady(&x));
        let gust: Vec<f32> = x.iter().enumerate().map(|(i, v)| v * 10f32.powf(0.35 * (i as f32 / R as f32 * 0.8).sin())).collect();
        assert!(steady(&gust), "wind");
        let steps: Vec<f32> = x.iter().enumerate().map(|(i, v)| if (i % (R * 3 / 2)) < R / 2 { *v } else { 0.0 }).collect();
        assert!(!steady(&steps), "steps of one level");
        let mut once = vec![0.0; R * 20];
        once[..R * 2].copy_from_slice(&x[..R * 2]);
        assert!(!steady(&once), "two seconds");
        let swing: Vec<f32> = x.iter().enumerate().map(|(i, v)| v * 10f32.powf(1.5 * (i as f32 / R as f32 * 0.8).sin())).collect();
        assert!(!steady(&swing), "thirty decibels up and down");
        assert!(!steady(&vec![0.0; R * 10]) && !steady(&[]));
    }
}
