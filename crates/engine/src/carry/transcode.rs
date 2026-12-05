//! Recordings in another codec: the pictures in the codes of the camera, and all of its sound as it was recorded.
use crate::export::ExportSettings;
use pn_base::*;
use pn_media::AudioCodec;
use pn_model::{MediaInfo, MediaItem};
use std::path::Path;

/// How `analysis::source_timeline` of a recording becomes a copy of it: every stream of its sound is a stream there, with its channels, its layout and its language.
/// And which of them cannot be read, with the reason: they are not in the copy, which is then none that can take the place of the recording.
pub fn settings(m: &MediaItem, codec: pn_media::VideoCodec) -> (ExportSettings, Vec<String>) {
    let mut left = vec![];
    let mut recorded = vec![];
    for (i, a) in m.info.audio.iter().enumerate() {
        match pn_media::open_audio(Path::new(&m.path), i as u32, a.sample_rate.max(8000)) {
            Ok(_) => recorded.push(i as u32),
            Err(e) => left.push(format!("the sound stream {} ({}, {} channels): {e:#}", i + 1, a.codec, a.channels)),
        }
    }
    if !left.is_empty() {
        output::say(format!("the copy of {} is without {}: it does not take the place of the recording", m.name, left.join("; ")))
    }
    let tags = m.info.video.first().map(|v| v.tags.clone()).unwrap_or_default();
    let deep = recorded.iter().any(|i| m.info.audio[*i as usize].bit_depth > 24);
    let set = ExportSettings {
        codec,
        audio: if recorded.is_empty() { AudioCodec::None } else if deep { AudioCodec::Pcm32f } else { AudioCodec::Pcm24 },
        sample_rate: recorded.iter().map(|i| m.info.audio[*i as usize].sample_rate).max().unwrap_or(48_000).clamp(8000, 384_000),
        recorded,
        raw: true,
        full_range: tags.full_range,
        tags: Some([tags.primaries, tags.transfer, tags.matrix]),
        quality: 0.9,
        ..Default::default()
    };
    (set, left)
}
/// Whether a file can take the place of a recording: clips name its streams of sound by their numbers.
pub fn fits(was: &MediaInfo, new: &MediaInfo) -> Result<()> {
    let of = |i: &MediaInfo| i.audio.iter().map(|a| a.channels.to_string()).collect::<Vec<_>>().join(" + ");
    ensure!(of(was) == of(new), "the copy has {} channels of sound, the recording {}: it is not linked", of(new), of(was));
    Ok(())
}
