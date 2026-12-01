//! Files with sound alone: what is in them (the mix, one track or one bus), and how they are written.
use super::*;
use pn_media::{SoundFormat, SoundSettings, SoundWriter};

/// What `audio_of` names.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Of {
    Main,
    Track(Id),
    Bus(Id),
}
pub fn parse(text: &str) -> Option<Of> {
    let id = |t: &str| t.parse::<Id>().ok().filter(|n| *n != 0);
    match text.split_once(':') {
        None => text.is_empty().then_some(Of::Main),
        Some(("track", n)) => id(n).map(Of::Track),
        Some(("bus", n)) => id(n).map(Of::Bus),
        _ => None,
    }
}
/// Its name in a timeline; an error says that it is not there.
pub fn label(seq: &Sequence, text: &str) -> Result<String> {
    Ok(match parse(text) {
        Some(Of::Main) => String::new(),
        Some(Of::Track(t)) if seq.audio.iter().any(|x| x.id == t) => seq.track_label(t),
        Some(Of::Bus(b)) if seq.bus(b).is_some() => seq.bus_label(b),
        _ => bail!("audio_of: {text} is not an audio track or a bus of '{}'", seq.name),
    })
}
/// A timeline that sounds like one track or bus of it: its own effects, fader, group and the buses it goes through, and nothing of the main output.
/// What it ducks under, and what its gate and compressor listen to, is listened to and not heard.
pub fn of(p: &ProjectRef, seq: &SequenceRef, text: &str) -> Result<(ProjectRef, SequenceRef)> {
    label(seq, text)?;
    let what = parse(text).unwrap_or(Of::Main);
    if what == Of::Main {
        return Ok((p.clone(), seq.clone()));
    }
    let mut one = (**seq).clone();
    solo(&mut one, what);
    let one = Arc::new(one);
    let mut proj = (**p).clone();
    proj.sequences.insert(one.id, one.clone());
    Ok((Arc::new(proj), one))
}
pub fn solo(one: &mut Sequence, what: Of) {
    for x in &mut one.audio {
        let x = Arc::make_mut(x);
        x.solo = what == Of::Track(x.id);
        x.muted &= !x.solo;
    }
    for b in &mut one.buses {
        let b = Arc::make_mut(b);
        b.solo = what == Of::Bus(b.id);
        b.muted &= !b.solo;
    }
    (one.master, one.master_muted) = (ParamSet::default(), false);
    one.master_fx.clear();
}
/// The same of several tracks together.
pub fn solo_all(one: &mut Sequence, tracks: &[Id]) {
    solo(one, Of::Main);
    for x in one.audio.iter_mut().filter(|x| tracks.contains(&x.id)) {
        let x = Arc::make_mut(x);
        (x.solo, x.muted) = (true, false);
    }
}
/// What is wrong with the file and what it is to hold, with what would do.
pub fn wrong(s: &ExportSettings, ext: &str) -> Vec<String> {
    let f = s.audio_file;
    let other = (SoundFormat::of_ext(ext) != Some(f)).then(|| format!("{} files need a .{} file, not .{ext}: audio_file is wav, aiff, m4a, flac or mp3", f.name(), f.ext()));
    other.into_iter().chain(pn_media::sound_problem(&settings(s, vec![], vec![], Default::default()))).collect()
}
pub(super) enum Writer {
    Wav(Box<pn_audio::offline::WavWriter>),
    Other(Box<dyn SoundWriter>),
}
/// What a file with sound alone holds. A WAV whose codec is AAC, the one of movies that jobs have when nothing is said of it (and that jobs and presets
/// from before there were other kinds of sound files kept), is PCM of 24 bit, as it always was.
pub fn codec(s: &ExportSettings) -> AudioCodec {
    if (s.audio_file, s.audio) == (SoundFormat::Wav, AudioCodec::Aac) { AudioCodec::Pcm24 } else { s.audio }
}
/// What the writer of a file is told.
pub fn settings(s: &ExportSettings, cover: Vec<u8>, chapters: Vec<(Time, String)>, taken: Taken) -> SoundSettings {
    SoundSettings {
        format: s.audio_file,
        codec: codec(s),
        rate: s.sample_rate,
        channels: s.audio_channels.clamp(1, 2),
        bitrate: s.audio_bitrate_kbps * 1000,
        tags: s.metadata.clone(),
        cover,
        chapters,
        taken,
    }
}
impl Writer {
    pub fn create(path: &std::path::Path, s: &ExportSettings, cover: Vec<u8>, chapters: Vec<(Time, String)>, taken: Taken) -> Result<Writer> {
        let x = settings(s, cover, chapters, taken);
        if let Some(e) = wrong(s, &file_ext(&path.to_string_lossy())).into_iter().next() {
            bail!("{e}")
        }
        if x.format != SoundFormat::Wav {
            return Ok(Writer::Other(pn_media::create_sound(path, &x)?));
        }
        let bits = match x.codec {
            AudioCodec::Pcm16 => 16,
            AudioCodec::Pcm32f => 32,
            _ => 24,
        };
        let mut w = pn_audio::offline::WavWriter::laid_out(path, x.rate, s.sound_format(), bits, taken)?;
        w.follow(pn_media::wav_tags(&x.tags, &x.cover));
        Ok(Writer::Wav(Box::new(w)))
    }
    pub fn write(&mut self, x: &[f32]) -> Result<()> {
        match self {
            Writer::Wav(w) => w.write(x),
            Writer::Other(w) => w.write(x),
        }
    }
    pub fn finish(self) -> Result<PathBuf> {
        Ok(match self {
            Writer::Wav(w) => w.finish()?.1,
            Writer::Other(w) => w.finish()?.1,
        })
    }
}
