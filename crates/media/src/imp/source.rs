//! Opening containers: pn-demux, then AVI, then whatever AVFoundation can read (MPEG program streams, DV).
use super::track::{FileId, VTrack};
use super::{avf, avi};
use pn_base::*;
use pn_demux::{Container, Kind, Reader, Track};
use pn_model::{AudioStream, MediaInfo};
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct Opened {
    pub c: Container,
    /// Files that sample offsets refer to, one after the other: the movie itself (a recording may be several), or a copy of its compressed samples.
    pub data: Vec<PathBuf>,
}
pub fn open(path: &Path) -> Result<Opened> {
    let r = Reader::open(path)?;
    let e = if foreign(&r, path) {
        anyhow!("unsupported container: {}", path.display())
    } else {
        match pn_demux::open(path) {
            Ok(c) => {
                let joined = c.meta.contains_key("segments") || c.meta.contains_key("sound_files");
                let data = if joined { pn_demux::spans::spans(path).files() } else { vec![path.into()] };
                return Ok(Opened { c, data });
            }
            Err(e) => e,
        }
    };
    if avi::is_avi(&r) {
        return Ok(Opened { c: avi::open(path)?, data: vec![path.into()] });
    }
    avf::open(path).map_err(|f| {
        logd!("media", "{}: AVFoundation: {f:#}", path.display());
        e
    })
}
/// DV streams (no header) and MPEG program streams can look like MPEG audio to pn-demux.
pub fn foreign(r: &Reader, path: &Path) -> bool {
    file_ext(&path.to_string_lossy()) == "dv" || r.read_some(0, 4) == [0, 0, 1, 0xba]
}
/// Import facts of a container pn-demux could not open.
pub fn info(path: &Path) -> Result<MediaInfo> {
    let o = open(path)?;
    let id = FileId::of(path)?;
    let mut m = MediaInfo {
        container: o.c.format.clone(),
        duration: o.c.duration,
        file_size: id.size,
        mtime_ns: id.mtime_ns,
        fingerprint: pn_demux::fingerprint(&Reader::open(path)?),
        range_hint: -1,
        ..Default::default()
    };
    let mut n = 0;
    for t in &o.c.tracks {
        match t.kind {
            Kind::Video => {
                m.video.push(VTrack::open(path, n)?.info);
                n += 1
            }
            Kind::Audio => m.audio.push(audio_stream(t)),
            _ => {}
        }
    }
    let d = pn_demux::detect(&o.c, path);
    (m.color_space, m.color_reason, m.color_confidence, m.range_hint) = (d.id.into(), d.reason, d.confidence, d.range_hint);
    m.meta = o.c.meta;
    Ok(m)
}
fn audio_stream(t: &Track) -> AudioStream {
    let a = t.audio.clone().unwrap_or_default();
    let layout = match a.channels {
        1 => "mono".into(),
        2 => "stereo".into(),
        6 => "5.1".into(),
        n => format!("{n} channels"),
    };
    AudioStream {
        track: t.id,
        codec: t.codec.clone(),
        sample_rate: a.sample_rate.round() as u32,
        channels: a.channels,
        bit_depth: a.bits.min(255) as u8,
        duration: t.duration,
        start: t.start,
        language: t.language.clone(),
        layout,
    }
}

// ------------------------------------------------------------------ copies of compressed data
/// Disk space copies may use.
const BUDGET: u64 = 20 << 30;
/// A file derived from `path`, written by `make` once and kept in the cache until the original changes or space is needed.
pub fn spool(path: &Path, suffix: &str, make: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<PathBuf> {
    let dir = cache_dir().join("spool");
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let p = dir.join(format!("{:016x}{suffix}", FileId::of(path)?.hash()));
    if let Ok(f) = std::fs::File::open(&p) {
        // recently used copies survive cleaning
        // (its modification date is part of what open readers check)
        let _ = f.set_times(std::fs::FileTimes::new().set_accessed(std::time::SystemTime::now()));
        return Ok(p);
    }
    clean(BUDGET);
    let tmp = dir.join(format!("{:016x}.{}.tmp", FileId::of(path)?.hash(), std::process::id()));
    let made = std::fs::File::create(&tmp).context("cannot write to the cache").and_then(|f| {
        let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
        make(&mut w)?;
        w.flush().context("cannot write to the cache")
    });
    match made.and_then(|()| std::fs::rename(&tmp, &p).context("cannot write to the cache")) {
        Ok(()) => Ok(p),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}
/// Remove abandoned temporary files and the least recently used copies beyond `budget` bytes. Only what Pounce made in its own folder.
fn clean(budget: u64) {
    pn_base::cache::trim("spool", budget, &|n| vec![n.to_string()])
}
/// Compressed audio that is not stored packet by packet, as a file its decoder can open.
pub fn elementary(path: &Path, stream: u32) -> Result<PathBuf> {
    // the extension is part of the name and known only after reading: one probe without writing
    let ext = avi::elementary(path, stream, |_| Ok(()))?;
    spool(path, &format!("-{stream}.{ext}"), |w| avi::elementary(path, stream, |d| Ok(w.write_all(d)?)).map(|_| ()))
}
