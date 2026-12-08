//! Opening containers: pn-demux, then AVI, then whatever AVFoundation can read (MPEG program streams, DV).
use super::track::{FileId, VTrack};
use super::{avf, avi};
use pn_base::*;
use pn_demux::{Container, Kind, Reader, Track};
use pn_model::{AudioStream, MediaInfo};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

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
    avf::open(path).map(|o| with_dts(&r, o)).map_err(|f| {
        logd!("media", "{}: AVFoundation: {f:#}", path.display());
        e
    })
}
/// The same with the sound in DTS that a program stream has, which AVFoundation does not know: nothing decodes it, and that is said.
fn with_dts(r: &Reader, mut o: Opened) -> Opened {
    let next = o.c.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    for (i, _) in dts_in_program(&r.read_some(0, 8 << 20)).into_iter().enumerate() {
        let mut t = avi::track(next + i as u32, Kind::Audio, *b"dtsc", "dts", 48000, vec![], o.c.duration);
        t.audio = Some(pn_demux::AudioDesc { sample_rate: 48000., channels: 2, ..Default::default() });
        o.c.tracks.push(t)
    }
    o
}
/// The streams of sound in DTS of an MPEG program stream, by the numbers that they have inside of private stream 1 (ISO/IEC 13818-1, 2.5.3.1 and 2.4.3.6: packs and PES
/// packets). Each of its packets begins with that number, how many frames begin in it and where the first one does, counted from there: one of DTS begins with the word of
/// its core (ETSI TS 102 114).
fn dts_in_program(b: &[u8]) -> std::collections::BTreeSet<u8> {
    let mut all = std::collections::BTreeSet::new();
    if !b.starts_with(&[0, 0, 1, 0xba]) {
        return all;
    }
    let mut at = 0;
    while let Some(n) = b[at..].windows(4).position(|w| w == [0, 0, 1, 0xbd]) {
        let p = at + n;
        at = p + 4;
        let Some(head) = b.get(p + 6..p + 9).filter(|h| h[0] >> 6 == 2) else { continue };
        let own = p + 9 + head[2] as usize;
        let Some(&[id, _, x, y]) = b.get(own..own + 4) else { continue };
        let first = own + 3 + u16::from_be_bytes([x, y]) as usize;
        if b.get(first..first + 4) == Some(&[0x7f, 0xfe, 0x80, 0x01]) {
            all.insert(id);
        }
    }
    all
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
    // DV by itself: the time code lies beside its pictures, which AVFoundation does not tell
    if file_ext(&path.to_string_lossy()) == "dv"
        && let (Some((n, drop)), Some(rate)) = (Reader::open(path)?.read_vec(0, 480).ok().and_then(|b| pn_demux::dv_header(&b)).and_then(|x| x.timecode), m.video.first().map(|v| v.rate))
    {
        (m.start_tc, m.tc_rate, m.drop_frame) = (Some(n), Some(rate), drop)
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
    let tmp = dir.join(format!("{:016x}.{}.tmp", FileId::of(path)?.hash(), std::process::id()));
    // (several who want something of the same file at once: one makes it, the others wait for it)
    static MAKING: Mutex<BTreeMap<PathBuf, Weak<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    let one = {
        let mut all = MAKING.lock();
        all.retain(|_, w| w.strong_count() > 0);
        let one = all.get(&tmp).and_then(Weak::upgrade).unwrap_or_default();
        all.insert(tmp.clone(), Arc::downgrade(&one));
        one
    };
    let _made = one.lock();
    if let Ok(f) = std::fs::File::open(&p) {
        // recently used copies survive cleaning
        // (its modification date is part of what open readers check)
        let _ = f.set_times(std::fs::FileTimes::new().set_accessed(std::time::SystemTime::now()));
        return Ok(p);
    }
    clean(BUDGET);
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
