//! A scene as `axml` and `chna`. Beds use the fixed loudspeakers (ITU-R BS.2094-1), objects get channels of their own.
use crate::{CONTENT_KINDS, CONTENTS, Item, Kind, Scene, common, limits, time, xml::Writer};
use pn_base::*;
use std::ops::RangeInclusive;

/// IDs up to 0x0fff are those of the common definitions (ITU-R BS.2076-2 6), and there are four digits.
const FIRST: usize = 0x1001;
const MOST: usize = 0xffff - FIRST + 1;

fn check(s: &Scene) -> Result<()> {
    ensure!(s.rate > 0, "the programme has no sample rate");
    ensure!(s.frames / (s.rate as u64) < 100 * 3600, "the programme is longer than 100 hours");
    ensure!(s.items.len() <= MOST, "the programme has {} beds and objects: {MOST} are the most", s.items.len());
    ensure!(s.items.iter().map(|i| i.tracks.len()).sum::<usize>() <= 0xffff, "the programme uses more than 65535 channels");
    for i in &s.items {
        let who = &i.name;
        ensure!(
            i.start < i.end && i.end <= s.frames,
            "\"{who}\" is heard from sample {} to {}, the programme has {}",
            i.start,
            i.end,
            s.frames
        );
        ensure!(i.tracks.iter().all(|t| *t < 0xffff), "\"{who}\" uses a channel above 65535");
        ensure!(i.importance <= 10, "the importance of \"{who}\" is {}: 10 is the most", i.importance);
        let number = |name: &str, v: f64, r: RangeInclusive<f64>| {
            ensure!(r.contains(&v), "{name} of \"{who}\" is {v}: it can be {} to {}", r.start(), r.end());
            Ok(())
        };
        number("the gain", i.gain, limits::GAIN)?;
        match &i.kind {
            Kind::Bed { speakers } => {
                ensure!(
                    !speakers.is_empty() && speakers.len() == i.tracks.len(),
                    "\"{who}\" has {} channels for {} loudspeakers",
                    i.tracks.len(),
                    speakers.len()
                );
                let twice = speakers.iter().enumerate().find(|(n, s)| speakers[..*n].contains(s));
                ensure!(twice.is_none(), "\"{who}\" has two channels for one loudspeaker");
            }
            Kind::Object { blocks } => {
                ensure!(i.tracks.len() == 1, "the object \"{who}\" has {} channels: it has to be one", i.tracks.len());
                ensure!(!blocks.is_empty(), "the object \"{who}\" has no position");
                let mut from = 0;
                for b in blocks {
                    ensure!(b.at >= from, "the positions of \"{who}\" overlap at sample {}", b.at);
                    from = b.at.saturating_add(b.dur);
                    ensure!(from <= i.end - i.start, "a position of \"{who}\" lasts longer than it is heard");
                    ensure!(b.jump.is_none_or(|j| j <= b.dur), "\"{who}\" moves for longer than its position lasts");
                    number("the azimuth", b.azimuth, limits::AZIMUTH)?;
                    number("the elevation", b.elevation, limits::ELEVATION)?;
                    number("the distance", b.distance, limits::DISTANCE)?;
                    number("the gain", b.gain, limits::GAIN)?;
                    number("the width", b.width, limits::ANGLE)?;
                    number("the height", b.height, limits::ANGLE)?;
                    number("the depth", b.depth, limits::PART)?;
                    number("the diffuseness", b.diffuse, limits::PART)?;
                }
            }
        }
    }
    let l = s.loudness.unwrap_or_default();
    for v in [l.integrated, l.range, l.max_true_peak, l.max_momentary, l.max_short].into_iter().flatten() {
        ensure!(limits::LOUDNESS.contains(&v), "a loudness of {v} cannot be written");
    }
    Ok(())
}
/// The chunks `axml` and `chna` (what is in them, without their names and sizes). A scene that cannot be written is an error.
pub fn write(s: &Scene) -> Result<(String, Vec<u8>)> {
    check(s)?;
    let mut w = Writer::default();
    w.open("ebuCoreMain", &[("xmlns", "urn:ebu:metadata-schema:ebuCore_2017")]);
    w.open("coreMetadata", &[]);
    w.open("format", &[]);
    w.open("audioFormatExtended", &[("version", "ITU-R_BS.2076-2")]);
    // (items that follow one another and are of one kind are one content: so their order is kept)
    let runs: Vec<&[Item]> = s.items.chunk_by(|a, b| a.content == b.content).collect();
    let t = |n| time::write(n, s.rate);
    w.open("audioProgramme", &[("audioProgrammeID", "APR_1001"), ("audioProgrammeName", &s.name), ("start", &t(0)), ("end", &t(s.frames))]);
    for n in 0..runs.len() {
        w.leaf("audioContentIDRef", &[], &format!("ACO_{:04x}", FIRST + n));
    }
    if let Some(l) = s.loudness {
        w.open("loudnessMetadata", &[("loudnessMethod", "ITU-R BS.1770")]);
        for (name, v) in LOUDNESS.iter().zip([l.integrated, l.range, l.max_true_peak, l.max_momentary, l.max_short]) {
            if let Some(v) = v {
                w.leaf(name, &[], &v.to_string());
            }
        }
        w.close();
    }
    w.close();
    let mut first = FIRST;
    for (n, run) in runs.iter().enumerate() {
        let kind = CONTENTS.iter().find(|c| c.0 == run[0].content);
        let name = kind.map_or("Programme", |k| k.3);
        w.open("audioContent", &[("audioContentID", &format!("ACO_{:04x}", FIRST + n)), ("audioContentName", name)]);
        for i in 0..run.len() {
            w.leaf("audioObjectIDRef", &[], &format!("AO_{:04x}", first + i));
        }
        if let Some(k) = kind {
            w.leaf("dialogue", &[(CONTENT_KINDS[k.1 as usize], &k.2.to_string())], &k.1.to_string());
        }
        w.close();
        first += run.len();
    }
    let mut rows: Vec<Row> = vec![];
    for (n, i) in s.items.iter().enumerate() {
        let id = FIRST + n;
        let (o, start, dur, importance) = (format!("AO_{id:04x}"), t(i.start), t(i.end - i.start), i.importance.to_string());
        let mut attrs = vec![("audioObjectID", o.as_str()), ("audioObjectName", &i.name), ("start", &start), ("duration", &dur)];
        if i.importance != 10 {
            attrs.push(("importance", &importance));
        }
        w.open("audioObject", &attrs);
        let (pack, tracks): (String, Vec<String>) = match &i.kind {
            Kind::Bed { speakers } => (
                common::pack_of(speakers).map_or_else(|| format!("AP_0001{id:04x}"), |p| format!("AP_000100{p:02x}")),
                speakers.iter().map(|s| format!("AT_000100{:02x}_01", s.id())).collect(),
            ),
            Kind::Object { .. } => (format!("AP_0003{id:04x}"), vec![format!("AT_0003{id:04x}_01")]),
        };
        w.leaf("audioPackFormatIDRef", &[], &pack);
        for (track, format) in i.tracks.iter().zip(tracks) {
            let uid = format!("ATU_{:08x}", rows.len() + 1);
            w.leaf("audioTrackUIDRef", &[], &uid);
            rows.push(Row { track: *track as u16 + 1, uid, format, pack: pack.clone() });
        }
        if i.gain != 1.0 {
            w.leaf("gain", &[], &i.gain.to_string());
        }
        w.close();
    }
    for (n, i) in s.items.iter().enumerate() {
        formats(&mut w, s, FIRST + n, i);
    }
    for r in &rows {
        w.open("audioTrackUID", &[("UID", &r.uid), ("sampleRate", &s.rate.to_string())]);
        w.leaf("audioTrackFormatIDRef", &[], &r.format);
        w.leaf("audioPackFormatIDRef", &[], &r.pack);
        w.close();
    }
    Ok((w.finish(), chna(&rows)))
}
pub const LOUDNESS: [&str; 5] = ["integratedLoudness", "loudnessRange", "maxTruePeak", "maxMomentary", "maxShortTerm"];

/// The pack and the channel of an item, where no common definition has them.
fn formats(w: &mut Writer, s: &Scene, id: usize, i: &Item) {
    let direct = [("typeLabel", "0001"), ("typeDefinition", "DirectSpeakers")];
    let objects = [("typeLabel", "0003"), ("typeDefinition", "Objects")];
    match &i.kind {
        Kind::Bed { speakers } if common::pack_of(speakers).is_some() => {}
        Kind::Bed { speakers } => {
            w.open(
                "audioPackFormat",
                &[("audioPackFormatID", &format!("AP_0001{id:04x}")), ("audioPackFormatName", &i.name), direct[0], direct[1]],
            );
            for s in speakers {
                w.leaf("audioChannelFormatIDRef", &[], &format!("AC_000100{:02x}", s.id()));
            }
            w.close();
        }
        Kind::Object { blocks } => {
            let n = format!("0003{id:04x}");
            let (pack, channel, stream, track) = (format!("AP_{n}"), format!("AC_{n}"), format!("AS_{n}"), format!("AT_{n}_01"));
            w.open("audioPackFormat", &[("audioPackFormatID", &pack), ("audioPackFormatName", &i.name), objects[0], objects[1]]);
            w.leaf("audioChannelFormatIDRef", &[], &channel);
            w.close();
            w.open(
                "audioChannelFormat",
                &[("audioChannelFormatID", &channel), ("audioChannelFormatName", &i.name), objects[0], objects[1]],
            );
            let t = |n| time::write(n, s.rate);
            for (k, b) in blocks.iter().enumerate() {
                let (id, at, dur) = (format!("AB_{n}_{:08x}", k + 1), t(b.at), t(b.dur));
                let mut attrs = vec![("audioBlockFormatID", id.as_str())];
                // 5.4.1: what never changes has no times
                if blocks.len() > 1 || (b.at, b.dur) != (0, i.end - i.start) {
                    attrs.extend([("rtime", at.as_str()), ("duration", &dur)]);
                }
                w.open("audioBlockFormat", &attrs);
                for (axis, v) in [("azimuth", b.azimuth), ("elevation", b.elevation), ("distance", b.distance)] {
                    w.leaf("position", &[("coordinate", axis)], &v.to_string());
                }
                let others = [
                    ("width", b.width, 0.0),
                    ("height", b.height, 0.0),
                    ("depth", b.depth, 0.0),
                    ("gain", b.gain, 1.0),
                    ("diffuse", b.diffuse, 0.0),
                ];
                for (name, v, usual) in others {
                    if v != usual {
                        w.leaf(name, &[], &v.to_string());
                    }
                }
                if let Some(j) = b.jump {
                    w.leaf("jumpPosition", &[("interpolationLength", &(j as f64 / s.rate as f64).to_string())], "1");
                }
                w.close();
            }
            w.close();
            // (readers of the first edition of the model need the two that stand between a track and its channel)
            let pcm = [("formatLabel", "0001"), ("formatDefinition", "PCM")];
            w.open("audioStreamFormat", &[("audioStreamFormatID", &stream), ("audioStreamFormatName", &i.name), pcm[0], pcm[1]]);
            w.leaf("audioChannelFormatIDRef", &[], &channel);
            w.leaf("audioTrackFormatIDRef", &[], &track);
            w.close();
            w.open("audioTrackFormat", &[("audioTrackFormatID", &track), ("audioTrackFormatName", &i.name), pcm[0], pcm[1]]);
            w.leaf("audioStreamFormatIDRef", &[], &stream);
            w.close();
        }
    }
}
/// What `chna` says of a channel of the file, which is counted from 1 there.
pub struct Row {
    pub track: u16,
    pub uid: String,
    pub format: String,
    pub pack: String,
}
/// ITU-R BS.2088-1 8.1: the tracks and the UIDs that are used, then 40 bytes for each UID.
fn chna(rows: &[Row]) -> Vec<u8> {
    let mut tracks: Vec<u16> = rows.iter().map(|r| r.track).collect();
    tracks.sort_unstable();
    tracks.dedup();
    let mut o = Vec::with_capacity(4 + 40 * rows.len());
    o.extend((tracks.len() as u16).to_le_bytes());
    o.extend((rows.len() as u16).to_le_bytes());
    for r in rows {
        o.extend(r.track.to_le_bytes());
        for (text, n) in [(&r.uid, 12), (&r.format, 14), (&r.pack, 11 + 1)] {
            let end = o.len() + n;
            o.extend(text.as_bytes());
            o.resize(end, 0);
        }
    }
    o
}
