//! Notes and controllers of a Standard MIDI File, for parameters that follow them. The file format: The MIDI Association, RP-001 "Standard MIDI Files 1.0" (chunks,
//! delta times, running status, the meta events 2F end of track and 51 tempo); the messages: MIDI 1.0 Detailed Specification, table I (8n, 9n, Bn, and the lengths
//! of the others). A file is of a stranger: everything in it is checked and counted.
use crate::expr::{Ask, Hit, PLAYED, Told};
use pn_base::*;
use serde::{Deserialize, Serialize};

pub const MAX_BYTES: u64 = 16 << 20;
pub const MAX_EVENTS: usize = 200_000;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Score {
    pub id: Id,
    pub name: String,
    /// In the order they begin.
    pub notes: Vec<Note>,
    pub controls: Vec<Control>,
}
/// `[start, length, channel, note, velocity]`
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "(Time, Time, u8, u8, u8)", into = "(Time, Time, u8, u8, u8)")]
pub struct Note {
    pub t: Time,
    pub dur: Time,
    pub channel: u8,
    pub note: u8,
    pub velocity: u8,
}
impl From<(Time, Time, u8, u8, u8)> for Note {
    fn from((t, dur, channel, note, velocity): (Time, Time, u8, u8, u8)) -> Note {
        Note { t, dur, channel, note, velocity }
    }
}
impl From<Note> for (Time, Time, u8, u8, u8) {
    fn from(n: Note) -> Self {
        (n.t, n.dur, n.channel, n.note, n.velocity)
    }
}
/// `[when, channel, number, value]`
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "(Time, u8, u8, u8)", into = "(Time, u8, u8, u8)")]
pub struct Control {
    pub t: Time,
    pub channel: u8,
    pub number: u8,
    pub value: u8,
}
impl From<(Time, u8, u8, u8)> for Control {
    fn from((t, channel, number, value): (Time, u8, u8, u8)) -> Control {
        Control { t, channel, number, value }
    }
}
impl From<Control> for (Time, u8, u8, u8) {
    fn from(c: Control) -> Self {
        (c.t, c.channel, c.number, c.value)
    }
}
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(n <= self.0.len(), "it ends too early");
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn be(&mut self, n: usize) -> Result<u32> {
        Ok(self.take(n)?.iter().fold(0u32, |a, b| a << 8 | *b as u32))
    }
    /// A variable-length quantity: at most four bytes.
    fn number(&mut self) -> Result<u32> {
        let mut x = 0u32;
        for _ in 0..4 {
            let b = self.byte()?;
            x = x << 7 | (b & 0x7f) as u32;
            if b & 0x80 == 0 {
                return Ok(x);
            }
        }
        bail!("a number of more than four bytes")
    }
}
impl Score {
    pub fn read(name: &str, file: &[u8]) -> Result<Score> {
        ensure!(file.len() as u64 <= MAX_BYTES, "a MIDI file has at most {} MB here", MAX_BYTES >> 20);
        let mut f = Bytes(file);
        ensure!(f.take(4).is_ok_and(|x| x == b"MThd"), "it is no Standard MIDI File");
        let long = f.be(4)? as usize;
        ensure!(long >= 6, "its header is too short");
        let mut h = Bytes(f.take(long)?);
        let (format, tracks, division) = (h.be(2)?, h.be(2)?, h.be(2)?);
        ensure!(format <= 1, "MIDI files of independent patterns (format 2) are not read");
        // quarter notes, or frames and parts of them
        let ticks = if division & 0x8000 == 0 {
            ensure!(division > 0, "its clock stands still");
            Err(division as f64)
        } else {
            let frames = match (division >> 8) as u8 as i8 {
                -24 => 24.0,
                -25 => 25.0,
                -29 => 30_000.0 / 1001.0,
                -30 => 30.0,
                x => bail!("its clock counts {} frames a second, which there is not", -(x as i32)),
            };
            ensure!(division & 0xff != 0, "its clock stands still");
            Ok(frames * (division & 0xff) as f64)
        };
        // (tick, channel, kind, a, b) of all tracks; tempi: (tick, microseconds of a quarter note)
        let mut all: Vec<(u64, u8, u8, u8, u8)> = vec![];
        let mut tempi: Vec<(u64, u32)> = vec![];
        let mut seen = 0;
        while seen < tracks && !f.0.is_empty() {
            let (kind, long) = (f.take(4)?, f.be(4)? as usize);
            let mut t = Bytes(f.take(long)?);
            // (chunks of other kinds are skipped)
            if kind != b"MTrk" {
                continue;
            }
            seen += 1;
            let (mut at, mut status) = (0u64, 0u8);
            while !t.0.is_empty() {
                at += t.number()? as u64;
                ensure!(all.len() + tempi.len() <= MAX_EVENTS, "it has more than {MAX_EVENTS} events");
                let b = t.0.first().copied().context("it ends too early")?;
                if b & 0x80 != 0 {
                    t.byte()?;
                    status = b
                }
                match status {
                    0xff => {
                        let (kind, n) = (t.byte()?, t.number()? as usize);
                        let d = t.take(n)?;
                        match kind {
                            0x2f => break,
                            0x51 if n == 3 => tempi.push((at, Bytes(d).be(3)?.max(1))),
                            _ => {}
                        }
                        status = 0
                    }
                    0xf0 | 0xf7 => {
                        let n = t.number()? as usize;
                        t.take(n)?;
                        status = 0
                    }
                    0x80..=0xbf | 0xe0..=0xef => {
                        let (a, b) = (t.byte()? & 0x7f, t.byte()? & 0x7f);
                        if matches!(status & 0xf0, 0x80 | 0x90 | 0xb0) {
                            all.push((at, status & 0xf, status & 0xf0, a, b))
                        }
                    }
                    0xc0..=0xdf => {
                        t.byte()?;
                    }
                    _ => bail!("a message without a status"),
                }
            }
        }
        ensure!(seen > 0, "it has no track");
        tempi.sort_by_key(|t| t.0);
        all.sort_by_key(|e| e.0);
        // where each tempo begins, in seconds
        let mut runs: Vec<(u64, f64, f64)> = vec![(0, 0.0, 500_000.0)];
        for (tick, us) in tempi {
            let (from, secs, was) = runs[runs.len() - 1];
            runs.push((tick, secs + ticks.map_or_else(|q| (tick - from) as f64 / q * was / 1e6, |s| (tick - from) as f64 / s), us as f64));
        }
        let secs = |tick: u64| {
            let (from, secs, us) = runs[runs.partition_point(|r| r.0 <= tick) - 1];
            secs + ticks.map_or_else(|q| (tick - from) as f64 / q * us / 1e6, |s| (tick - from) as f64 / s)
        };
        let end = all.last().map_or(0, |e| e.0);
        ensure!(secs(end) <= 86_400.0, "it is longer than a day");
        let time = |tick: u64| Time::from_secs(secs(tick));
        let mut out = Score { name: name.into(), ..Default::default() };
        let mut held: std::collections::HashMap<(u8, u8), usize> = Default::default();
        for (tick, channel, kind, a, b) in all {
            match kind {
                0xb0 => out.controls.push(Control { t: time(tick), channel, number: a, value: b }),
                _ => {
                    // (a note on without velocity is an off; one that comes again ends the one before)
                    if let Some(i) = held.remove(&(channel, a)) {
                        out.notes[i].dur = time(tick) - out.notes[i].t
                    }
                    if kind == 0x90 && b > 0 {
                        held.insert((channel, a), out.notes.len());
                        out.notes.push(Note { t: time(tick), dur: Time::ZERO, channel, note: a, velocity: b })
                    }
                }
            }
        }
        for i in held.into_values() {
            out.notes[i].dur = time(end) - out.notes[i].t
        }
        Ok(out)
    }
    /// As it can be kept; what is wrong goes.
    pub(crate) fn repair(&mut self) {
        self.notes.retain(|n| n.t.0 >= 0 && n.dur.0 >= 0 && n.channel < 16 && n.note < 128 && n.velocity < 128);
        self.controls.retain(|c| c.t.0 >= 0 && c.channel < 16 && c.number < 128 && c.value < 128);
        self.notes.sort_by_key(|n| n.t);
        self.controls.sort_by_key(|c| c.t);
        self.notes.truncate(MAX_EVENTS);
        self.controls.truncate(MAX_EVENTS);
    }
    pub(crate) fn errors(&self) -> bool {
        let mut fine = self.clone();
        fine.repair();
        fine != *self
    }
    /// The loudest of the notes that sound at a moment, else the last one that did.
    fn note(&self, t: Time, note: i64, channel: i64) -> Option<(Hit, u8)> {
        let end = self.notes.partition_point(|n| n.t <= t);
        let mine = |n: &&Note| (note < 0 || n.note as i64 == note) && (channel < 0 || n.channel as i64 == channel);
        let mut best: Option<(Hit, u8)> = None;
        // (no note that matters is further back: at 60 s of a fade nothing is left of it)
        for n in self.notes[..end].iter().rev().take(4096).filter(mine) {
            let over = (t >= n.t + n.dur).then(|| (t - n.t - n.dur).secs());
            let h = Hit { since: (t - n.t).secs(), strength: n.velocity as f64 / 127.0, over };
            let better = match (&best, over) {
                (None, _) => true,
                (Some((b, _)), None) => b.over.is_some() || h.strength > b.strength,
                (Some((b, _)), Some(o)) => b.over.is_some_and(|x| o < x),
            };
            if better {
                best = Some((h, n.note))
            }
        }
        best
    }
    pub fn ask(&self, t: Time, a: Ask) -> std::result::Result<Told, String> {
        Ok(match a {
            Ask::Note { note, channel, at } => Told::Hit(self.note(t - Time::from_secs(at), note, channel).map(|x| x.0)),
            Ask::Controller { number, channel, at } => {
                let t = t - Time::from_secs(at);
                let end = self.controls.partition_point(|c| c.t <= t);
                let mine = |c: &&Control| c.number as i64 == number && (channel < 0 || c.channel as i64 == channel);
                Told::Number(self.controls[..end].iter().rev().find(mine).map_or(0.0, |c| c.value as f64 / 127.0))
            }
            _ => return Err("a score has no level and no beats: use a clip, a track or the timeline".into()),
        })
    }
    /// What a formula asks by a word of `PLAYED`.
    pub fn word(&self, t: Time, word: &str) -> std::result::Result<f64, String> {
        let n = self.note(t, -1, -1);
        Ok(match word {
            "velocity" => n.filter(|n| n.0.over.is_none()).map_or(0.0, |n| n.0.strength),
            "gate" => n.is_some_and(|n| n.0.over.is_none()) as u8 as f64,
            "note" => n.map_or(0.0, |n| n.1 as f64),
            "since" => n.map_or(1e6, |n| n.0.since),
            w => return Err(format!("there is no '{w}' of a MIDI file: there are {}", PLAYED.join(", "))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A file of one track: 480 ticks a quarter note.
    fn file(events: &[u8]) -> Vec<u8> {
        let mut f = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
        f.extend((events.len() as u32).to_be_bytes());
        f.extend(events);
        f
    }
    #[test]
    fn notes_come_when_they_are_played() {
        // 120 a minute: a C4 of a quarter, with running status an E4 that ends by velocity 0; the tempo halves; a controller; a held G4
        let f = file(&[
            0, 0x90, 60, 100, 0x83, 0x60, 0x80, 60, 0, 0, 0x90, 64, 127, 0x83, 0x60, 64, 0, 0, 0xff, 0x51, 3, 0x0f, 0x42, 0x40, 0, 0xb2, 1, 64, 0x83, 0x60, 0x90, 67,
            50, 0x83, 0x60, 0xff, 0x2f, 0,
        ]);
        let s = Score::read("a", &f).unwrap();
        let n: Vec<_> = s.notes.iter().map(|n| (n.t.secs(), n.dur.secs(), n.note, n.velocity)).collect();
        assert_eq!(n, [(0.0, 0.5, 60, 100), (0.5, 0.5, 64, 127), (2.0, 0.0, 67, 50)]);
        assert_eq!(s.controls, [Control { t: Time::from_secs(1.0), channel: 2, number: 1, value: 64 }]);
        let at = |t: f64, w: &str| s.word(Time::from_secs(t), w).unwrap();
        assert_eq!([at(0.25, "note"), at(0.25, "gate"), at(0.75, "velocity"), at(1.5, "gate"), at(1.5, "note"), at(1.5, "since")], [60.0, 1.0, 1.0, 0.0, 64.0, 1.0]);
        assert_eq!(s.word(Time::from_secs(-1.0), "gate").unwrap(), 0.0);
        let ask = |t: f64, a| s.ask(Time::from_secs(t), a).unwrap();
        assert_eq!(ask(1.2, Ask::Controller { number: 1, channel: -1, at: 0.0 }), Told::Number(64.0 / 127.0));
        assert_eq!(ask(1.2, Ask::Controller { number: 1, channel: 3, at: 0.0 }), Told::Number(0.0));
        assert_eq!(ask(10.25, Ask::Note { note: 60, channel: -1, at: 10.0 }), Told::Hit(Some(Hit { since: 0.25, strength: 100.0 / 127.0, over: None })));
        assert_eq!(ask(0.25, Ask::Note { note: 64, channel: -1, at: 0.0 }), Told::Hit(None));
    }
    #[test]
    fn a_clock_of_frames() {
        // -25 frames, 40 parts: a thousand a second
        let mut f = file(&[0x83, 0x74, 0x90, 60, 100, 0x83, 0x74, 0x80, 60, 0]);
        (f[12], f[13]) = (0xe7, 40);
        let s = Score::read("a", &f).unwrap();
        assert!((s.notes[0].t.secs() - 0.5).abs() < 1e-9 && (s.notes[0].dur.secs() - 0.5).abs() < 1e-9, "{:?}", s.notes);
    }
    #[test]
    fn damaged_files_are_refused_or_read() {
        let good = file(&[0, 0x90, 60, 100, 0x83, 0x60, 0x80, 60, 0, 0, 0xff, 0x2f, 0]);
        assert!(Score::read("", &good).is_ok());
        for n in 0..good.len() {
            let _ = Score::read("", &good[..n]);
            for b in [0u8, 0x7f, 0x80, 0xff] {
                let mut f = good.clone();
                f[n] = b;
                let _ = Score::read("", &f);
            }
        }
        for (f, says) in [(&b"RIFF"[..], "no Standard"), (b"MThd\0\0\0\x06\0\x02\0\x01\x01\xe0", "format 2"), (b"MThd\0\0\0\x06\0\0\0\x01\0\0", "stands still"), (b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0", "no track")] {
            let e = format!("{:#}", Score::read("", f).unwrap_err());
            assert!(e.contains(says), "{e}");
        }
        let e = format!("{:#}", Score::read("", &file(&[0, 60, 100])).unwrap_err());
        assert!(e.contains("without a status"), "{e}");
    }
}
