//! Files with sound alone (out-audio-only): what the path, the settings and the names in a call say together.
use crate::*;
use pn_engine::export::{ExportSettings, Kind};
use pn_media::{AudioCodec, SoundFormat};
use std::path::Path;

/// What `audio_of` takes: the main output, an audio track or a bus, however it is named, as it is kept: "", "track:12", "bus:5".
pub(crate) fn source(seq: &Sequence, v: &Value) -> Result<String> {
    let names = || {
        let t = seq.audio.iter().map(|t| seq.track_label(t.id));
        t.chain(seq.buses.iter().map(|b| format!("bus:{}", if b.name.is_empty() { seq.bus_label(b.id) } else { b.name.clone() }))).collect::<Vec<_>>().join(", ")
    };
    let none = || anyhow!("audio_of: {v} is not an audio track or bus of '{}'; use main (the main output), {}", seq.name, names());
    let t = v.as_str().with_context(none)?.trim();
    if t.is_empty() || t == "main" || t == "master" {
        return Ok(String::new());
    }
    if let Some(b) = t.strip_prefix("bus:") {
        return Ok(format!("bus:{}", tools::mixer::bus_of(b, seq).map_err(|_| none())?));
    }
    let track = crate::track_of(v, seq).ok().filter(|id| seq.audio.iter().any(|t| t.id == *id));
    match track {
        Some(id) => Ok(format!("track:{id}")),
        None if t.starts_with("track:") => Err(none()),
        None => tools::mixer::bus_of(t, seq).map(|b| format!("bus:{b}")).map_err(|_| none()),
    }
}
/// As it is told.
pub(crate) fn shown(seq: &Sequence, v: &str) -> String {
    match pn_engine::export::alone::label(seq, v) {
        Ok(l) if l.is_empty() => "main".into(),
        Ok(l) => l,
        Err(_) => format!("{v} (gone)"),
    }
}
/// The codec that a call names is one that the file holds.
fn holds(s: &ExportSettings) -> Result<()> {
    let mut x = pn_engine::export::alone::settings(s, vec![], vec![], Default::default());
    x.codec = s.audio;
    if let (false, Some(e)) = (s.audio_file.takes(s.audio), pn_media::sound_problem(&x)) {
        bail!("{e} (audio_file and audio go together in one call)")
    }
    Ok(())
}
/// What `matte_of` of a render takes: the picture ("none"), a node, or a window of it, as it is kept: "", "node:12/1".
pub(crate) fn matte_of(q: &Sequence, v: &Value) -> Result<String> {
    let t = v.as_str().with_context(|| format!("matte_of: {v} is no address; use none or a node (node:<clip>/<node>)"))?.trim();
    if t.is_empty() || t == "none" {
        return Ok(String::new());
    }
    let of_window = t.strip_prefix("window:").and_then(parse_id).and_then(|w| {
        let in_grade = |g: &Option<Arc<Grade>>| g.iter().flat_map(|g| &g.nodes).find(|n| n.windows.iter().any(|x| x.id == w)).map(|n| n.id);
        q.video.iter().flat_map(|t| &t.clips).find_map(|c| Some((c.id, in_grade(&c.grade)?))).or_else(|| Some((q.id, in_grade(&q.grade)?)))
    });
    let t = of_window.map_or(t.to_string(), |(k, n)| format!("node:{k}/{n}"));
    pn_engine::export::matte_of(q, &t)?;
    Ok(t)
}
/// The same of a job whose parameters were set.
pub(crate) fn set<'a>(p: &ParamSet, names: impl Iterator<Item = &'a String>) -> Result<()> {
    let names: Vec<&String> = names.collect();
    let named = |k: &str| names.iter().any(|x| *x == k);
    if !named("audio") && !named("burn_track") && !named("embed_as") {
        return Ok(());
    }
    let s = ExportSettings::from_params(p)?;
    ensure!(!named("embed_as") || s.embed_as == Default::default() || s.embed_subtitles, "embed_as is of subtitle tracks in the file, and embed_subtitles is off; set embed_subtitles too");
    ensure!(!named("burn_track") || s.burn_track.is_empty() || s.burn_subtitles, "burn_track names a subtitle track, and burn_subtitles is off; set burn_subtitles too");
    if !named("audio") {
        return Ok(());
    }
    if s.kind == Kind::AudioOnly { holds(&s) } else { Ok(()) }
}
/// Completes settings that were given in a call: names become ids, the kind of file is that of the path, and the codec one that it holds, where
/// nothing was said about them. What was said stays, and is checked with the rest.
pub(crate) fn complete(a: &Args, s: &mut ExportSettings, seq: &Sequence, path: Option<&Path>) -> Result<()> {
    let given = |k: &str| a.get("settings").and_then(|x| x.get(k)).is_some();
    if given("audio_of") {
        s.audio_of = source(seq, &a.get("settings").unwrap()["audio_of"])?;
    }
    if given("matte_of") {
        s.matte_of = matte_of(seq, &a.get("settings").unwrap()["matte_of"])?;
        ensure!(s.matte_of.is_empty() || s.kind != Kind::AudioOnly, "matte_of: sound alone has no picture");
    }
    if given("burn_track") {
        s.burn_track = tools::burn_track(seq, &a.get("settings").unwrap()["burn_track"])?;
        if !s.burn_track.is_empty() {
            ensure!(s.burn_subtitles || !given("burn_subtitles"), "burn_track names a subtitle track, and burn_subtitles is off; leave one of them out");
            ensure!(s.kind != Kind::AudioOnly, "burn_track: sound alone has no picture");
            s.burn_subtitles = true;
        }
    }
    if given("embed_as") && s.embed_as != Default::default() {
        ensure!(s.embed_subtitles || !given("embed_subtitles"), "embed_as is of subtitle tracks in the file, and embed_subtitles is off; leave one of them out");
        ensure!(s.kind == Kind::Movie, "embed_as: only a movie has subtitle tracks in it");
        s.embed_subtitles = true;
    }
    if s.kind != Kind::AudioOnly {
        ensure!(!given("audio_file"), "audio_file is of files with sound alone: kind is audio_only, or leave it out");
        return Ok(());
    }
    let preset = a.str("preset").is_some();
    let ext = path.map(|p| file_ext(&p.to_string_lossy())).unwrap_or_default();
    if let Some(f) = SoundFormat::of_ext(&ext).filter(|_| !given("audio_file") && !preset) {
        s.audio_file = f;
    }
    if !given("audio") && !s.audio_file.takes(s.audio) {
        s.audio = s.audio_file.usual();
    }
    if given("audio") {
        holds(s)?
    }
    let coded = s.audio == AudioCodec::Aac || s.audio_file == SoundFormat::Mp3;
    if given("audio_bitrate_kbps") && !coded {
        value::warn(format!("audio_bitrate_kbps has no effect: {} is lossless; AAC in .m4a has a bit rate", s.audio_file.name()));
    }
    Ok(())
}
