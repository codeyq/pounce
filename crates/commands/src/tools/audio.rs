//! Sound: measuring (levels, loudness) and processing (normalise).
use super::*;
use pn_audio::analysis::activity;
use pn_audio::analysis::measure::{self, Measure};
use pn_audio::Assets;
use pn_media::AudioAsset;
use pn_engine::loudness;
const PROCESS: &str = concat!(
    "op=normalize(clips | target=master, mode=lufs|true_peak|peak, level, max_true_peak=-1, relative?) sets the volume of clips (or the main fader) so that the measured level meets the target: lufs (integrated loudness, default level -23 for clips, the delivery target of the next render job for master), true_peak (dBTP, default -1), peak (dBFS, default -1). Clips are measured one by one; relative=true gives all the same gain. For master the main limiter is switched on at max_true_peak when the peaks would pass it. Clips with volume keyframes or without sound are skipped and reported.",
    " ; remove_silence(clips, threshold?, min_silence=0.5, pad=0.1, action=preview|delete|lift|mark) finds where the recordings of clips are silent and takes it out with picture and sound (delete ripples, lift leaves gaps), but for pad seconds at both ends of each (pad_s in the answer); preview (default) lists only. Without a threshold the gate lies between the noise of the recording and what is said, however loud the noise is (gate_dbfs).",
    " ; field_mix(path, as=ambix|5.1.4|7.1.4, order=1..3 (3), from?, to?, overwrite?) writes the recordings of sound fields of the timeline mixed into one field, each as it is heard (volume, fades, effects, turned as its clip says; tracks without pan, width and dynamics): AmbiX (ACN, SN3D) as a .caf file whose channel layout says so, or decoded for 5.1.4 or 7.1.4 (ITU-R BS.2051) as a .wav; sound that is no field is not in it (left_out)",
    " ; separate(clips) takes the sound of clips apart into dialogue and the rest (sound isolation of macOS): each clip plays its dialogue, the rest lies under it on a track of its own, and both together are the sound as it was",
    " ; voices lists the voices that say text (of the system, and those that were given: model op=install) and those that another voice is turned into, whose voice each is, and the consents of the project ; tts(text, voice?, speed=100, pitch=0, at=playhead, track?) says a text into a recording of its own, a clip at the playhead on a track that is free there (else a new one), one step of undo; the text, voice and settings are kept with its media item, and tts(clip, …) says it again with what is given instead ; convert(clips, voice) turns the voice of clips into a voice that was given (kind voice): each clip plays a new recording of it ; a voice that is a real person's is used only where the project has their word: consent(who, agreed, when, for, voice?) writes it down, consent_remove(id) takes it back, both by the person at this Mac only. Nothing is sent or downloaded; the credentials of a movie say that a model made or changed the voice",
    " ; bounce(clips | target=track:A1|bus:B1|master, from?, to?) renders with everything on it (clips: their effects and volume, in place; tracks and buses: with their strips, to a new track that goes where they went, the original muted; master: to a new track) ; type_preset(clips, type=dialogue|music|sfx|ambience, level?, clean=0..100) puts a tuned chain on clips, instead of the effects they have (replaced; clean: how much noise dialogue loses), and brings each to the loudness of its kind ; auto_mix(level?, music=-6, duck=true) listens to every track, balances dialogue, music and effects, ducks music under speech and brings the main output to the delivery target; everything it sets is an ordinary parameter ; fit_music(clips: one, dur, way=0) re-cuts a song to a length with seams on beats, keeping its beginning and end; way=1, 2, ... other cuts ; beats(clips, every=beat|bar, mark=true) finds the beats and puts them on the clip as markers, which edits snap to ; key(clips, apply=true) names the key of the music of the clips (tonic, major or minor, how sure) and sets it on every pitch_correct and harmony of the timeline; learn_noise(fx, from, to) learns the noise of a place without signal for a noise_reduction effect ; checkerboard(clips, by=speaker|shot, crossfade?) parts mixed dialogue: what each speaker says (as the transcript tells them apart) goes to a track of its own, or shot by shot to two tracks in turn, at the time at which it is, with crossfades that add up to what was there; new tracks have the strip of the one they come from ; match(clips, ref: clip:12 | media:7, kinds=[eq, level, room], amount=100, amounts? {eq, level, room}) makes clips sound like another recording: its spectrum in thirds of an octave (effect match_eq), its loudness (volume of the clip), and what is heard in its pauses (effect room_tone under it, or the noise of the clip taken out); told: how far apart they were and are ; zero_crossing(clips, edge=both, within=0.01) moves the edges of clips of sound, by less than a frame, to the nearest place where the wave goes through zero: a cut there does not click ; repair_samples(clips: one, from, to | samples, channels?) makes single samples of the recording anew, to the sample: filled in from what is around them (at most 20 ms), or the values that are given; they are an effect of the clip (sample_repair) and stay on its content ; renew(ids) throws away what is kept of the sound of media items (conformed sound, waveform) and makes it again in the background, see tasks"
);
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "audio_measure", title: "Measure sound", zh: "测量音频", core: false, ro: true, destr: false, idem: true, ops: &["loudness", "clips", "spectrum", "spectrogram", "phase", "silence", "picture", "excerpt", "state"],
            desc: "Levels and loudness (BS.1770-4 / EBU R128). op=loudness(target?, from?, to?, history?) measures the mix of the timeline, one track (track:A1) or clip (clip:12) by itself or a media item (media:7): integrated LUFS, loudness range, maximum momentary and short-term, true peak, sample peak, RMS, phase correlation, clipped runs; history=true adds momentary, short-term and true peak every 0.1 s ; clips(clips) measures the used part of each clip's media before its volume ; spectrum(target?, from?, to?, size?) average level in dB of 60 bands, 20 Hz to 20 kHz, and the strongest tones; with size (1024 to 65536) every line of a spectrum of that many samples, a full-scale sine is 0 dB ; spectrogram(target?, from?, to?, width?, height?) as a picture, time to the right, 20 Hz to 20 kHz upwards (equal steps per octave) ; phase(target?, from?, to?, width?) correlation of left and right, as a whole and every 0.1 s, levels of left, right, middle and side, and a goniometer as a picture (the same on both sides: straight up) ; silence(target?, from?, to?, threshold?, min_silence=0.35) lists silent spans in seconds, to the sample and without a pad, and the gate (dBFS RMS in 10 ms): given as threshold, else found, never above -50; sounds under 60 ms do not end a silence ; picture(target?, from?, to?, width?, height?) the waveform as a picture: extent and RMS of every column, full scale red ; excerpt(target?, from, to, channels?, rate?) up to 10 seconds of it to listen to, a WAV of 16 bit ; state = what the meters show now (playback). Times of a media item are seconds from its start. Long programmes take about a second per minute.",
            schema: || obj(json!({"target": st("master (default), track:A1, clip:12 (as it sounds where it lies) or media:7."), "from": time_s(), "to": time_s(), "history": boolean("Include the curves."), "clips": clips_s(), "threshold": num("dBFS below which it is silent; chosen from the material when left out."), "min_silence": num("Seconds; shorter pauses do not count."), "width": int("picture, spectrogram: pixels (1200); phase: 300."), "height": int("picture, spectrogram: pixels (300)."), "size": int("spectrum: samples, a power of two."), "channels": en(&["mono", "stereo"], "excerpt: mono by default."), "rate": int("excerpt: 16000 (default), 24000 or 48000."), "timeline": tl_s()})), run: measure_run }.into(),
        D { name: "audio_process", title: "Process sound", zh: "处理音频", core: false, ro: false, destr: false, idem: true, ops: super::produce::OPS,
            desc: PROCESS,
            schema: || super::produce::props(obj(json!({"clips": clips_s(), "target": en(&["master"], "Normalise the main fader instead of clips."), "mode": en(&["lufs", "true_peak", "peak"], "What is brought to the level."), "level": num("LUFS, dBTP or dBFS."), "max_true_peak": num("dBTP that lufs mode does not pass (default -1)."), "relative": boolean("One gain for all clips."), "threshold": num("remove_silence: dBFS below which it is silent; chosen from the material when left out."), "min_silence": num("Seconds; shorter pauses stay."), "pad": num("Seconds kept on both sides of every sound."), "action": en(&["preview", "delete", "lift", "mark"], "Default preview."), "ripple_tracks": crate::ripple::arg(), "from": time_s(), "to": time_s(), "timeline": tl_s()}))), run: process }.into(),
    ]
}
pub(super) fn range_of(app: &App, a: &Args, seq: &Sequence) -> Result<(Time, Time)> {
    let (f, t) = crate::there::range(app, a, seq)?;
    let (f, t) = (f.or(seq.mark_in).unwrap_or(Time::ZERO), t.or(seq.mark_out).unwrap_or(seq.duration()));
    ensure!(t > f, "nothing to measure: the range is empty, {} to {}", tc(seq, f), tc(seq, t));
    Ok((f, t))
}
/// What lies in a part of the timeline and is not in its mix: switched off at the main output, at its track, or by a solo of another one. (said, is it
/// more than a track that is off)
pub(crate) fn unheard(seq: &Sequence, range: (Time, Time)) -> Vec<(String, bool)> {
    let label = |t: &TrackRef| format!("{}{}", seq.track_label(t.id), if t.name.is_empty() { String::new() } else { format!(" {}", t.name) });
    let used: Vec<&TrackRef> = seq.audio.iter().filter(|t| t.clips.iter().any(|c| c.enabled && c.start < range.1 && c.end() > range.0)).collect();
    let list = |l: &[&TrackRef]| l.iter().map(|t| label(t)).collect::<Vec<_>>().join(", ");
    let mut out = vec![];
    if seq.master_muted {
        out.push(("the main output is muted: nothing of the timeline is heard (track op=set, track=master, values {muted: false})".to_string(), true));
    }
    let solo: Vec<&TrackRef> = seq.audio.iter().filter(|t| t.solo).collect();
    if !solo.is_empty() {
        let (_, rest): (Vec<&TrackRef>, Vec<&TrackRef>) = used.iter().partition(|t| t.solo);
        out.push((format!("only {} is heard, it is solo{}", list(&solo), if rest.is_empty() { String::new() } else { format!("; not heard: {}", list(&rest)) }), true));
    }
    let off: Vec<&TrackRef> = used.iter().copied().filter(|t| t.muted && (solo.is_empty() || t.solo)).collect();
    if !off.is_empty() {
        out.push((format!("{} is muted and not in the mix", list(&off)), false));
    }
    out
}
fn round(x: f32) -> Value {
    if x <= -119.0 { Value::Null } else { json!((x as f64 * 100.0).round() / 100.0) }
}
fn numbers(m: &Measure) -> Value {
    json!({"integrated_lufs": round(m.loudness.integrated), "range_lu": round(m.loudness.range), "max_momentary_lufs": round(m.loudness.max_momentary), "max_short_term_lufs": round(m.loudness.max_short_term),
        "true_peak_dbtp": round(m.true_peak), "peak_dbfs": round(m.peak), "rms_dbfs": round(m.rms), "correlation": round(m.correlation), "clipped_runs": m.clipped})
}
/// The sound of media, or why there is none.
fn sound_of(app: &App, m: &MediaItem, stream: u32) -> Result<std::sync::Arc<dyn AudioAsset>> {
    let all = &app.engine.sound.assets;
    all.get(m, stream, 48000).with_context(|| format!("cannot read the sound of {}: {}", m.name, all.why(m, stream, 48000).unwrap_or_else(|| "it cannot be opened".into())))
}
fn unread(m: &MediaItem, e: &AnyError) -> AnyError {
    anyhow!("cannot read the sound of {}: {e:#}", m.name)
}
/// Level of the used part of a clip's media, before its volume; None for clips without a file.
fn clip_measure(app: &App, p: &Project, c: &Clip) -> Result<(Measure, Vec<Value>)> {
    ensure!(c.kind == ClipKind::Media, "'{}' has no media of its own", c.name);
    let m = p.media.get(&c.media).with_context(|| format!("'{}': its media is gone", c.name))?;
    ensure!(!m.offline, "'{}' is offline; relink it", m.name);
    let st = m.info.audio.get(c.stream as usize).or(m.info.audio.first()).with_context(|| format!("'{}' has no sound", m.name))?;
    let a = sound_of(app, m, c.stream)?;
    let (x, y) = c.source_range();
    let (from, n) = (x.to_scale(48000), (y - x).to_scale(48000).max(1));
    let r = measure::measure_asset(&*a, &st.layout, from, n).map_err(|e| unread(m, &e))?;
    Ok((r, holes(&*a, from, from + n)))
}
/// Seconds of media, between two samples, that are silent because their data cannot be decoded.
fn holes(a: &dyn AudioAsset, from: i64, to: i64) -> Vec<Value> {
    let s = |n: i64| (n as f64 / 48.0).round() / 1000.0;
    a.damage().iter().filter(|d| d.from < to && d.to > from).map(|d| json!([s(d.from.max(from)), s(d.to.min(to))])).collect()
}
/// The same in a mix, in seconds of the timeline.
fn holes_in(app: &App, p: &ProjectRef, s: &SequenceRef, range: (Time, Time)) -> Vec<Value> {
    let r = (range.0.to_scale(48000), range.1.to_scale(48000));
    let t = |t: Time| (t.secs() * 1000.0).round() / 1000.0;
    pn_audio::offline::damaged_media(p, s, 48000, r, &*app.engine.sound.assets)
        .into_iter()
        .map(|d| json!({"media": mid(d.media), "from_s": t(d.from), "to_s": t(d.to)}))
        .collect()
}
/// A number of a range that is not all there says so.
pub(super) fn damaged(mut o: Value, at: Vec<Value>) -> Value {
    if !at.is_empty() {
        o["damaged"] = json!(at);
        o["note"] = json!("parts of the sound are damaged and were measured as silence, see damaged");
    }
    o
}
fn measure_run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "state" {
        let f = app.engine.sound.meters();
        // at rest the meters have no sound to show: their zeros are no measure of anything
        let playing = app.engine.sound.opened().is_some_and(|p| p.is_playing());
        let mut o = json!({"meters": f, "playing": playing});
        if !playing {
            o["note"] = json!("nothing plays: the meters show no sound. op=loudness measures without playing");
        }
        return Ok(o.into());
    }
    // a medium is what it is, on a timeline or not
    let of_media = a.str("target").is_some_and(|t| t.starts_with("media:")) && a.op() != "clips" && a.get("timeline").or(a.get("seq")).is_none();
    let seq = if of_media { app.project().active().cloned().unwrap_or_default() } else { app.seq(a)? };
    let p = app.project();
    if a.op() == "clips" {
        let ids = a.need_clips("clips", app, &seq)?;
        let mut out = vec![];
        for (i, id) in ids.iter().enumerate() {
            if (c.cancelled)() {
                bail!("cancelled")
            }
            let k = seq.clip(*id).context("clip")?;
            out.push(match clip_measure(app, &p, k) {
                Ok((m, hurt)) => damaged(with(json!({"clip": cid(*id), "name": k.name}), numbers(&m)), hurt),
                Err(e) => json!({"clip": cid(*id), "name": k.name, "skipped": format!("{e:#}")}),
            });
            (c.progress)((i + 1) as f64 / ids.len() as f64, "measuring");
        }
        return Ok(json!({"clips": out}).into());
    }
    let what = source_of(app, a, &p, &seq)?;
    if let Sound::Mix(_, s, r) = &what {
        // (a track that is measured by itself is heard, whatever it is set to)
        if matches!(a.str("target").unwrap_or("master"), "master" | "timeline") {
            unheard(s, *r).into_iter().for_each(|x| crate::value::warn(x.0))
        }
    }
    if a.op() == "picture" {
        return super::soundings::picture(app, c, a, &what, what.part(&seq));
    }
    if a.op() == "excerpt" {
        return super::soundings::excerpt(app, c, a, &what, what.part(&seq));
    }
    if a.op() == "silence" {
        // (a medium at its own rate: converted, its edges would lie beside their samples)
        let (x, rate, start) = what.own(app, c)?;
        let min = a.f64("min_silence").unwrap_or(0.35);
        let (v, gate) = activity::silence_map(&x, rate, a.f64("threshold").map(|v| v as f32), min);
        let at = |n: i64| ((start + n as f64 / rate as f64) * 1e6).round() / 1e6;
        let spans: Vec<Value> = v.iter().map(|s| json!([at(s.start), at(s.end)])).collect();
        let rule = if gate.found {
            format!("35 % of the way from the quietest tenth of the levels to the loudest, at least 6 dB above the former, from -65 to {:.0} dBFS: noise louder than that is not silence", activity::NOT_SILENCE)
        } else {
            "given by threshold".to_string()
        };
        let gate = json!({"dbfs_rms": round(gate.threshold), "is": if gate.found { "found" } else { "chosen" }, "rule": rule, "quietest_tenth_dbfs": round(gate.floor), "loudest_tenth_dbfs": round(gate.loud)});
        return Ok(damaged(with(what.part(&seq), json!({"silence_s": spans, "of_s": x.len() as f64 / rate as f64, "gate": gate, "min_silence_s": min, "pad_s": 0})), what.holes(app)).into());
    }
    match a.op() {
        "spectrum" => return super::soundings::spectrum(app, c, a, &what, what.part(&seq)),
        "spectrogram" => return super::soundings::spectrogram(app, c, a, &what, what.part(&seq)),
        "phase" => return super::soundings::phase(app, c, a, &what, what.part(&seq)),
        _ => {}
    }
    if let Sound::Media(asset, layout, range, item) = &what
        && let Some((f, b)) = measure::measure_asset_bed(&**asset, layout, range.0, range.1 - range.0).map_err(|e| unread(item, &e))?
    {
        ensure!(a.bool("history") != Some(true), "history is of stereo; a sound of {} is measured as a whole, channel by channel", f.id());
        return Ok(damaged(with(what.part(&seq), bed_numbers(f, &b)), what.holes(app)).into());
    }
    if let Sound::Media(asset, layout, range, item) = &what {
        let m = measure::measure_asset(&**asset, layout, range.0, range.1 - range.0).map_err(|e| unread(item, &e))?;
        let s = |n: i64| n as f64 / 48000.0;
        let mut o = with(json!({"from": {"s": s(range.0)}, "to": {"s": s(range.1)}, "from_s": s(range.0), "to_s": s(range.1)}), numbers(&m));
        // one channel is one loudspeaker as a file, and two on a timeline of stereo: both are told
        if asset.channels() == 1
            && let Some(l) = o["integrated_lufs"].as_f64()
        {
            o["as_mono_file_lufs"] = json!(((l - 20.0 * 2f64.sqrt().log10()) * 100.0).round() / 100.0);
        }
        if a.bool("history") == Some(true) {
            // as it sounds on a timeline
            let (mp, ms) = alone(&p, a.str("target").and_then(|t| parse_id(t.strip_prefix("media:")?)).context("media")?)?;
            let mut mixer = pn_audio::Mixer::new(48000);
            let opts = pn_audio::RenderOpts { meters: false, ..pn_audio::RenderOpts::offline() };
            let mut render = |at: i64, buf: &mut [f32]| -> Result<()> {
                mixer.render(&mp, &ms, at, buf, &*app.engine.sound.assets, &opts);
                mixer.take_fault().map_or(Ok(()), |e| bail!("cannot read the sound of {e}"))
            };
            let r = loudness::measure_with(48000, *range, false, &mut render, &|x| (c.progress)(x, "measuring loudness"), &|| (c.cancelled)())?;
            o["history"] = curves(&r.history);
        }
        return Ok(damaged(o, what.holes(app)).into());
    }
    let Sound::Mix(mp, ms, (f, t)) = what else { bail!("nothing to measure") };
    if ms.main_format.pairs() > 1 && a.str("target").is_none_or(|t| matches!(t, "master" | "timeline")) {
        ensure!(a.bool("history") != Some(true), "history is of stereo; a main output of {} is measured as a whole, channel by channel", ms.main_format.id());
        return bed_loudness(app, c, &seq, &mp, &ms, (f, t));
    }
    let r = loudness::measure(&app.engine.sound.assets, &mp, &ms, (f, t), &|x| (c.progress)(x, "measuring loudness"), &|| (c.cancelled)())?;
    let mut o = with(json!({"timeline": format!("timeline:{}", seq.id), "from": time_json(&seq, f), "to": time_json(&seq, t)}), numbers(&r.measure));
    if a.bool("history") == Some(true) {
        o["history"] = curves(&r.history)
    }
    // known now that it was read
    Ok(damaged(o, holes_in(app, &mp, &ms, (f, t))).into())
}
/// More than two channels: as a whole, channel by channel, and what of it is left in stereo and in mono.
fn bed_numbers(f: ChannelFormat, m: &measure::BedMeasure) -> Value {
    let channels: Vec<Value> = m
        .channels
        .iter()
        .zip(pn_audio::bed::names(f))
        .map(|(c, n)| json!({"channel": n, "peak_dbfs": round(c.peak), "true_peak_dbtp": round(c.true_peak), "rms_dbfs": round(c.rms), "kept_in_stereo": round(c.kept_stereo), "kept_in_mono": round(c.kept_mono)}))
        .collect();
    let mut o = with(json!({"format": f.id()}), numbers(&m.all));
    if let Some(x) = o.as_object_mut() {
        x.remove("correlation");
    }
    o["channels"] = json!(channels);
    o["stereo"] = with(numbers(&m.stereo), json!({"lost": m.lost(f, false)}));
    o["mono"] = with(numbers(&m.mono), json!({"lost": m.lost(f, true)}));
    o
}
/// A main output of more than two channels: as a whole, channel by channel, and what of it is left in stereo and in mono.
fn bed_loudness(app: &App, c: &Ctx, seq: &Sequence, p: &ProjectRef, s: &SequenceRef, (f, t): (Time, Time)) -> Result<Out> {
    let m = loudness::measure_bed(&app.engine.sound.assets, p, s, (f, t), &|x| (c.progress)(x, "measuring loudness"), &|| (c.cancelled)())?.context("the main output has two channels")?;
    let o = with(json!({"timeline": format!("timeline:{}", seq.id), "from": time_json(seq, f), "to": time_json(seq, t)}), bed_numbers(s.main_format, &m));
    Ok(damaged(o, holes_in(app, p, s, (f, t))).into())
}
/// A timeline with the sound of one media item and nothing else.
pub(super) fn alone(p: &ProjectRef, media: Id) -> Result<(ProjectRef, SequenceRef)> {
    let mut q = (**p).clone();
    let m = q.media.get(&media).cloned().with_context(|| format!("no media:{media}"))?;
    let c = Clip { id: q.new_id(), media, name: m.name.clone(), dur: m.info.audio.first().map_or(m.info.duration, |a| a.duration.max(m.info.duration)), ..Default::default() };
    let t = Track { id: q.new_id(), kind: TrackKind::Audio, clips: vec![std::sync::Arc::new(c)], ..Default::default() };
    let id = q.add_sequence(Sequence { audio: vec![std::sync::Arc::new(t)], width: 64, height: 64, ..Default::default() });
    let q = std::sync::Arc::new(q);
    let s = q.seq(id).cloned().context("timeline")?;
    Ok((q, s))
}
fn curves(h: &loudness::History) -> Value {
    let v = |x: &[f32]| x.iter().map(|x| round(*x)).collect::<Vec<_>>();
    json!({"start_s": h.start, "step_s": loudness::STEP, "momentary": v(&h.momentary), "short_term": v(&h.short_term), "true_peak": v(&h.true_peak)})
}
/// What is measured.
pub(super) enum Sound {
    Mix(ProjectRef, SequenceRef, (Time, Time)),
    /// Asset, channel layout, samples [from, to) at 48 kHz, and whose it is.
    Media(std::sync::Arc<dyn AudioAsset>, String, (i64, i64), std::sync::Arc<MediaItem>),
}
pub(super) fn source_of(app: &App, a: &Args, p: &ProjectRef, seq: &SequenceRef) -> Result<Sound> {
    let target = a.str("target").unwrap_or("master");
    if let Some(id) = target.strip_prefix("media:") {
        let id = parse_id(id).with_context(|| format!("bad media id in '{target}'"))?;
        let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
        ensure!(!m.offline, "'{}' is offline; relink it", m.name);
        let st = m.info.audio.first().with_context(|| format!("'{}' has no sound", m.name))?;
        let x = sound_of(app, m, 0)?;
        let n = x.frames();
        let rate = m.info.video.first().map_or(seq.rate, |v| v.rate);
        let at = |k: &str, d: i64| -> Result<i64> {
            let Some(t) = a.dur(k, rate)? else { return Ok(d) };
            let s = t.secs();
            ensure!(s >= 0.0 && s * 48000.0 <= n as f64 + 1.0, "{k}: {s} is not within the media, which has {:.3} seconds of sound", n as f64 / 48000.0);
            Ok(((s * 48000.0) as i64).min(n))
        };
        let r = (at("from", 0)?, at("to", n)?);
        ensure!(r.1 > r.0, "nothing to measure: the range is empty, {:.3} to {:.3} s", r.0 as f64 / 48000.0, r.1 as f64 / 48000.0);
        return Ok(Sound::Media(x, st.layout.clone(), r, m.clone()));
    }
    // a clip where it lies, as it sounds there; of a picture the sound that goes with it
    let clip = match target.strip_prefix("clip:") {
        None => None,
        Some(id) => {
            let id = parse_id(id).with_context(|| format!("bad clip id in '{target}'"))?;
            let Some(c) = seq.clip(id) else { return Err(no_clip(p, seq, id)) };
            let sounds = seq.audio.iter().flat_map(|t| t.clips.iter().map(move |x| (t.id, x))).filter(|(_, x)| x.id == c.id || c.link != 0 && x.link == c.link);
            Some(sounds.min_by_key(|(_, x)| x.id != c.id).with_context(|| format!("'{}' has no sound", c.name))?)
        }
    };
    let range = match clip {
        Some((_, c)) => {
            let (f, t) = crate::there::range(app, a, seq)?;
            let (f, t) = (f.unwrap_or(c.start).max(c.start), t.unwrap_or(c.end()).min(c.end()));
            ensure!(t > f, "nothing to measure: the range is empty, {} to {}", tc(seq, f), tc(seq, t));
            (f, t)
        }
        None => range_of(app, a, seq)?,
    };
    if matches!(target, "master" | "timeline") {
        return Ok(Sound::Mix(p.clone(), seq.clone(), range));
    }
    let id = match clip {
        Some((t, _)) => t,
        None => track_of(&json!(target.strip_prefix("track:").unwrap_or(target)), seq)?,
    };
    let mut q = (**p).clone();
    let s = q.seq_mut(seq.id)?;
    ensure!(s.audio.iter().any(|t| t.id == id), "'{target}' is not an audio track");
    // by itself: the main output does nothing to it
    s.audio.retain(|t| t.id == id);
    s.master = Default::default();
    s.master_muted = false;
    s.master_fx.clear();
    let t = s.track_mut(id).context("track")?;
    t.muted = false;
    if let Some((_, c)) = clip {
        t.clips.retain(|x| x.id == c.id)
    }
    let q = std::sync::Arc::new(q);
    let s = q.seq(seq.id).cloned().context("timeline")?;
    Ok(Sound::Mix(q, s, range))
}
impl Sound {
    /// What of it was measured.
    pub(super) fn part(&self, seq: &Sequence) -> Value {
        match self {
            Sound::Mix(_, _, (f, t)) => json!({"from": time_json(seq, *f), "to": time_json(seq, *t)}),
            Sound::Media(_, _, (f, t), _) => json!({"from": {"s": *f as f64 / 48000.0}, "to": {"s": *t as f64 / 48000.0}}),
        }
    }
    /// Where it is silent because of damaged data, as far as it was read.
    pub(super) fn holes(&self, app: &App) -> Vec<Value> {
        match self {
            Sound::Mix(p, s, r) => holes_in(app, p, s, *r),
            Sound::Media(a, _, r, _) => holes(&**a, r.0, r.1),
        }
    }
    /// Mono, its rate (of a medium its own, else 48 kHz) and the second it starts at.
    fn own(&self, app: &App, c: &Ctx) -> Result<(Vec<f32>, u32, f64)> {
        if let Sound::Media(x, _, (f, t), item) = self {
            let rate = item.info.audio.first().map_or(48000, |s| s.sample_rate).max(1);
            if rate != 48000 {
                let a = app.engine.sound.assets.get(item, 0, rate).with_context(|| format!("cannot read the sound of {}", item.name))?;
                let at = |n: i64| if n >= x.frames() { a.frames() } else { pn_base::mul_div(n, rate as i64, 48000).min(a.frames()) };
                let (f, t) = (at(*f), at(*t));
                ensure!(t - f <= rate as i64 * 3600, "longer than an hour; give from and to");
                ensure!(t > f, "nothing to measure: the range is empty");
                return Ok((pn_audio::analysis::read_mono(&*a, f, (t - f) as usize).map_err(|e| unread(item, &e))?, rate, f as f64 / rate as f64));
            }
        }
        let (x, start) = self.mono(app, c)?;
        Ok((x, 48000, start))
    }
    /// Mono at 48 kHz and the second it starts at.
    pub(super) fn mono(&self, app: &App, c: &Ctx) -> Result<(Vec<f32>, f64)> {
        const LONGEST: i64 = 48000 * 3600;
        match self {
            Sound::Media(x, _, (f, t), item) => {
                ensure!(t - f <= LONGEST, "longer than an hour; give from and to");
                Ok((pn_audio::analysis::read_mono(&**x, *f, (t - f) as usize).map_err(|e| unread(item, &e))?, *f as f64 / 48000.0))
            }
            Sound::Mix(p, s, (f, t)) => {
                let (a, b) = (f.to_scale(48000), t.to_scale(48000));
                ensure!(b - a <= LONGEST, "longer than an hour; give from and to");
                let mut m = pn_audio::Mixer::new(48000);
                let o = pn_audio::RenderOpts { meters: false, ..pn_audio::RenderOpts::offline() };
                let mut out = Vec::with_capacity((b - a) as usize);
                let mut buf = vec![0f32; 48000 * 2];
                let mut at = a;
                while at < b {
                    ensure!(!(c.cancelled)(), "cancelled");
                    let n = (b - at).min(48000) as usize;
                    m.render(p, s, at, &mut buf[..n * 2], &*app.engine.sound.assets, &o);
                    if let Some(e) = m.take_fault() {
                        bail!("cannot read the sound of {e}")
                    }
                    out.extend(buf[..n * 2].as_chunks::<2>().0.iter().map(|x| (x[0] + x[1]) * 0.5));
                    at += n as i64;
                    (c.progress)((at - a) as f64 / (b - a) as f64, "rendering the mix");
                }
                Ok((out, f.secs()))
            }
        }
    }
}
/// Loudness target and true-peak limit of a timeline: its own, else the project's.
pub(crate) fn delivery_target(p: &Project, s: &Sequence) -> (f64, f64) {
    let (lufs, peak) = project_target(p);
    (s.loudness.map_or(lufs, |v| v as f64), s.true_peak.map_or(peak, |v| v as f64))
}
/// Those of the next render job.
pub(crate) fn project_target(p: &Project) -> (f64, f64) {
    let j = pn_engine::job::draft(p);
    let v = |id: &str| j.params.float(schemas::job(), id, Time::ZERO) as f64;
    (v("loudness_lufs"), v("true_peak"))
}
fn process(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "normalize" => {}
        "remove_silence" => return speech::cut::silence(app, c, a),
        "renew" => return crate::peaks::renew(app, a),
        _ => return super::produce::run(app, c, a),
    }
    let seq = app.seq(a)?;
    let p = app.project();
    let mode = a.str("mode").unwrap_or("lufs");
    let master = a.str("target") == Some("master");
    ensure!(master || a.get("target").is_none(), "normalize takes target=master, the main output, or clips: there is no target {}", a.get("target").map_or(String::new(), |t| t.to_string()));
    let (lufs, tp) = delivery_target(&p, &seq);
    let cap = a.f64("max_true_peak").unwrap_or(if master { tp } else { -1.0 }) as f32;
    let level = a.f64("level").unwrap_or(match mode {
        "lufs" if master => lufs,
        "lufs" => -23.0,
        _ => -1.0,
    }) as f32;
    ensure!((-70.0..=0.0).contains(&level), "level {level} is outside -70 to 0");
    let target = match mode {
        "peak" => measure::Target::Peak(level),
        "true_peak" => measure::Target::TruePeak(level),
        _ => measure::Target::Lufs { lufs: level, max_true_peak: cap },
    };
    let st = schemas::track_audio();
    if master {
        let range = range_of(app, a, &seq)?;
        unheard(&seq, range).into_iter().for_each(|x| crate::value::warn(x.0));
        let sound = &app.engine.sound.assets;
        let mut cur = (p.clone(), seq.clone());
        let mut gain = 0.0f64;
        // how far the main fader still goes
        let top = st.def("volume").map_or(12.0, |d| d.max) as f64;
        let loudest = seq.master.keys("volume").filter(|k| !k.is_empty()).map(|k| k.iter().map(|k| k.v[0]).fold(f32::MIN, f32::max));
        let room = top - loudest.unwrap_or_else(|| seq.master.float(st, "volume", Time::ZERO)) as f64;
        // peaks are the limiter's business on the main bus; it takes a little loudness away, so look again
        let passes = if mode == "lufs" { 4 } else { 1 };
        let (mut first, mut off) = (None, 0.0f64);
        for k in 0..passes {
            let m = loudness::measure_main(sound, &cur.0, &cur.1, range, &|x| (c.progress)((k as f64 + x) / passes as f64, "measuring loudness"), &|| (c.cancelled)())?;
            first = first.or(Some(m));
            let d = match target {
                measure::Target::Lufs { lufs, .. } => loudness::gain_to(&m, lufs as f64),
                t => measure::normalize(&m, t).map(|n| n.gain as f64),
            };
            let d = d.with_context(|| {
                let why: Vec<String> = unheard(&seq, range).into_iter().map(|x| x.0).collect();
                format!("the timeline is silent from {} to {}{}", tc(&seq, range.0), tc(&seq, range.1), if why.is_empty() { String::new() } else { format!(": {}", why.join("; ")) })
            })?;
            off = d;
            let next = (gain + d).min(room);
            if k > 0 && (d.abs() < 0.1 || k + 1 == passes || (next - gain).abs() < 0.05) {
                break;
            }
            off -= next - gain;
            gain = next;
            if mode == "lufs" {
                cur = loudness::with_gain(&p, &seq, gain, cap as f64)?;
            }
        }
        let first = first.context("nothing measured")?;
        let need = mode == "lufs" && first.true_peak + gain as f32 > cap;
        let key = |v: f32| -> f32 { (v + gain as f32).clamp(-100.0, top as f32) };
        let ((), info) = app.mutate(a, "Normalise main", |p| {
            let m = &mut p.seq_mut(seq.id)?.master;
            match m.keys("volume").filter(|k| !k.is_empty()).cloned() {
                Some(k) => {
                    let k = k.iter().map(|k| Keyframe { v: [key(k.v[0]), 0.0, 0.0, 0.0], ..*k }).collect();
                    m.set_keys(st, "volume", k)?
                }
                None => {
                    let v = m.float(st, "volume", Time::ZERO);
                    m.set_f(st, "volume", (key(v) * 100.0).round() / 100.0)?
                }
            }
            if need {
                m.set_f(st, "lim_on", 1.0)?;
                let old = m.float(st, "lim_ceiling", Time::ZERO);
                m.set_f(st, "lim_ceiling", old.min(cap))?
            }
            Ok(())
        })?;
        let reached = level as f64 - off;
        let mut o = with(info, json!({"target": level, "reached": (reached * 100.0).round() / 100.0, "mode": mode, "gain_db": (gain * 100.0).round() / 100.0, "before": numbers(&first), "limiter": need}));
        let given = a.get("from").is_some() || a.get("to").is_some();
        let marked = seq.mark_in.is_some() && a.get("from").is_none() || seq.mark_out.is_some() && a.get("to").is_none();
        let what = if marked { "between the in and out marks" } else if given { "from and to" } else { "the whole timeline" };
        o["measured"] = json!({"from": time_json(&seq, range.0), "to": time_json(&seq, range.1), "what": format!("the mix, {what}")});
        if off.abs() > 0.5 {
            let why = if gain >= room - 0.01 { "the main fader is at the end of its travel; raise the tracks, or let the render normalise" } else { "the peaks meet the limit; treat them or lower the target" };
            o["warning"] = json!(format!("{reached:.1} instead of {level:.1}: {why}"))
        }
        return Ok(o.into());
    }
    let ids = a.need_clips("clips", app, &seq)?;
    let mut gains: Vec<(Id, f32, bool)> = vec![];
    let mut skipped = vec![];
    let mut hurt = vec![];
    for (i, id) in ids.iter().enumerate() {
        if (c.cancelled)() {
            bail!("cancelled")
        }
        let k = seq.clip(*id).context("clip")?;
        // the picture of a clip has no volume, also where its file has sound
        if let Some(why) = crate::applies::idle(&p, &seq, &crate::tools::params::Target::Clip(*id), "volume") {
            skipped.push(json!({"clip": cid(*id), "name": k.name, "reason": why}));
            continue;
        }
        let r = if k.audio.animated("volume") { Err(anyhow!("its volume has keyframes")) } else { clip_measure(app, &p, k) };
        match r.and_then(|(m, at)| Ok((measure::normalize(&m, target).context("it is silent")?, at))) {
            Ok((n, at)) => {
                gains.push((*id, n.gain, n.limited_by_peak));
                if !at.is_empty() {
                    hurt.push(json!({"clip": cid(*id), "at_s": at}))
                }
            }
            Err(e) => skipped.push(json!({"clip": cid(*id), "name": k.name, "reason": format!("{e:#}")})),
        }
        (c.progress)((i + 1) as f64 / ids.len() as f64, "measuring");
    }
    ensure!(!gains.is_empty(), "none of the {} clips can be normalised: {}", ids.len(), skipped.first().map_or("", |s| s["reason"].as_str().unwrap_or("")));
    if a.bool("relative") == Some(true) {
        let g = gains.iter().map(|g| g.1).fold(f32::INFINITY, f32::min);
        gains.iter_mut().for_each(|x| x.1 = g);
    }
    let ca = schemas::clip_audio();
    let (lo, hi) = ca.def("volume").map_or((-100.0, 30.0), |d| (d.min, d.max));
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Normalise", |p| {
        let mut n = 0;
        for (id, g, _) in &gains {
            let Some(k) = left.clip(p, &seq, *id, bound::Same::Part) else { continue };
            let v = (g * 100.0).round() / 100.0;
            k.audio.set_f(ca, "volume", v.clamp(lo, hi))?;
            n += 1;
        }
        left.some(n)
    });
    let measured = || gains.iter().map(|(id, g, _)| format!("{} {:.2} dB", cid(*id), g)).collect::<Vec<_>>().join(", ");
    let ((), info) = bound::kept(r, || format!("The gains that were measured: {}", measured()))?;
    let done: Vec<Value> = gains
        .iter()
        .filter(|g| !left.has(g.0))
        .map(|(id, g, l)| {
            let mut o = json!({"clip": cid(*id), "volume_db": (g.clamp(lo, hi) as f64 * 100.0).round() / 100.0, "limited_by_peak": l});
            if !(lo..=hi).contains(g) {
                o["missed_db"] = json!(((g - g.clamp(lo, hi)) as f64 * 100.0).round() / 100.0);
            }
            o
        })
        .collect();
    let mut o = damaged(with(info, json!({"clips": done, "skipped": skipped, "target": level, "mode": mode, "measured": "the used part of the media of each clip by itself, before its volume, its track and the mix"})), hurt);
    left.say(&mut o);
    Ok(o.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    use std::sync::Arc;
    #[test]
    fn targets_and_errors() {
        let mut p = Project { next_id: 100, ..Default::default() };
        let t = |id: Id| Arc::new(Track { id, kind: TrackKind::Audio, ..Default::default() });
        let v = Track { id: 5, clips: vec![Arc::new(Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 2, ..Default::default() })], ..Default::default() };
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], audio: vec![t(60), t(61)], ..Default::default() });
        p.active_sequence = id;
        let a = App::new(Engine::with(Document::new(p)));
        let call = |tool: &str, v: Value| a.call(&Ctx::none(), tool, v);
        // silence has no loudness, and says so instead of a number
        for target in ["master", "track:A2"] {
            let r = call("audio_measure", json!({"op": "loudness", "target": target, "history": true})).unwrap().json;
            assert!(r["integrated_lufs"].is_null() && r["history"]["momentary"].as_array().unwrap().len() == 20, "{r}");
        }
        let r = call("audio_measure", json!({"op": "spectrum"})).unwrap().json;
        assert_eq!(r["db"].as_array().unwrap().len(), 60);
        let r = call("audio_measure", json!({"op": "silence"})).unwrap().json;
        assert_eq!(r["silence_s"][0][0], 0.0, "{r}");
        assert!(r["pad_s"] == 0 && r["gate"]["is"] == "found" && r["gate"]["rule"].as_str().unwrap().contains("-50") && r["min_silence_s"] == 0.35, "{r}");
        let r = call("audio_measure", json!({"op": "silence", "threshold": -42.5})).unwrap().json;
        assert!(r["gate"]["is"] == "chosen" && r["gate"]["dbfs_rms"] == -42.5, "{r}");
        for (x, words) in [(json!({"op": "loudness", "target": "media:9"}), "no media:9"), (json!({"op": "loudness", "target": "track:V1"}), "not an audio track"), (json!({"op": "loudness", "from": 1.0, "to": 0.5}), "empty")] {
            let e = format!("{:#}", call("audio_measure", x).err().unwrap());
            assert!(e.contains(words), "{e}");
        }
        let e = format!("{:#}", call("audio_process", json!({"op": "normalize", "target": "master"})).err().unwrap());
        assert!(e.contains("silent"), "{e}");
        // the target of the main output is the next job's
        call("param_set", json!({"target": "job:0", "values": {"loudness_lufs": -23}})).unwrap();
        assert_eq!(project_target(&a.engine.doc.snapshot()), (-23.0, -1.0));
    }
}
