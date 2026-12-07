//! Beds and objects (aud-objects): a timeline as a file of the Audio Definition Model (ITU-R BS.2076 in a BW64 of BS.2088, `pn_adm`). Clips that are put into
//! the sound field are its objects, where they are and when; everything else is its bed, on the loudspeakers of the main output. What is heard here is what
//! a renderer makes of the file: the same objects, through the decoders with which the timeline plays (`placed`).
//!
//! An object is the sound of its clips with their volume, fades and effects, and those of their track, behind its fader and in front of its place. Buses and
//! the main output do not work on objects, so they do not on the bed either: the file has the mix as it goes into them.
use crate::offline::{OfflineMix, WavWriter};
use crate::placed::{Place, side_gain, sides};
use crate::{Assets, plan};
use pn_adm::{Block, Content, Item, Kind, Loudness, Scene, Speaker};
use pn_base::{Context, Id, Result, Taken, Time, bail, ensure};
use pn_model::schemas::{self, ca, ta};
use pn_model::{ChannelFormat, Clip, ClipRef, Feed, Heard, ParamSet, Project, Sequence, Track};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// While something moves its place is said so often (seconds).
const STEP: f64 = 0.05;
/// One item of the programme: the timeline that makes its sound, and how many channels of that are its own.
struct Part {
    item: Item,
    seq: Sequence,
    channels: usize,
}
/// What the file of a timeline is made of.
pub struct Objects {
    scene: Scene,
    renders: Vec<(OfflineMix, usize, usize)>,
    from: i64,
}
/// Values that have no meaning where every sound is one channel.
fn plain(p: &mut ParamSet) {
    let sch = schemas::track_audio();
    for (i, v) in [(ta::PAN, 0.0), (ta::WIDTH, 100.0)] {
        let id = sch.defs[i].id;
        p.clear_keys(sch, id, Time::ZERO);
        let _ = p.set(sch, id, [v, 0.0, 0.0, 0.0], None);
    }
}
/// What the roles of clips are called there, and back.
const CONTENTS: [(&str, Content); 3] = [("dialogue", Content::Dialogue), ("music", Content::Music), ("sfx", Content::Effect)];
fn content_of(t: &Track, clips: &[&ClipRef]) -> Content {
    let role = |c: &ClipRef| pn_model::roles::of(t, c).to_string();
    let first = clips.first().map(|c| role(c)).unwrap_or_default();
    // (the sound of a place is an effect there)
    let first = if first == "ambience" { "sfx" } else { &first };
    let one = clips.iter().all(|c| role(c) == first || first == "sfx" && role(c) == "ambience");
    CONTENTS.iter().find(|x| one && x.0 == first).map_or(Content::Unsaid, |x| x.1)
}
/// Nothing that works on the whole mix.
fn bare(s: &Sequence) -> Sequence {
    Sequence { master: Default::default(), master_fx: vec![], master_muted: false, ..s.clone() }
}
/// The timeline in which one track alone is heard, with these clips of it as they are without a place.
fn alone(s: &Sequence, t: &Track, which: &dyn Fn(&ClipRef) -> bool) -> Sequence {
    let mut q = Sequence { main_format: ChannelFormat::Stereo, ..bare(s) };
    q.buses.clear();
    for x in &mut q.audio {
        let x = Arc::make_mut(x);
        x.solo = false;
        if x.id != t.id {
            // (it may be what a gate or a compressor of this one listens to)
            x.feed = Feed { sends_only: true, ..Default::default() };
            continue;
        }
        (x.muted, x.feed) = (
            false,
            Feed {
                vca: x.feed.vca,
                format: if x.feed.format == ChannelFormat::Mono { ChannelFormat::Mono } else { ChannelFormat::Stereo },
                ..Default::default()
            },
        );
        plain(&mut x.audio);
        for c in &mut x.clips {
            let on = which(c);
            let c = Arc::make_mut(c);
            c.enabled &= on;
            let sch = schemas::clip_audio();
            for i in [ca::FIELD_ON, ca::PAN] {
                c.audio.clear_keys(sch, sch.defs[i].id, Time::ZERO);
                let _ = c.audio.set(sch, sch.defs[i].id, [0.0; 4], None);
            }
        }
    }
    q
}
/// Where clips are from `from` up to `to`, in one block after the other. `side`: the left or the right of a sound of two channels.
fn blocks(clips: &[&ClipRef], side: Option<bool>, rate: u32, (from, to): (i64, i64)) -> Vec<Block> {
    let time = |n: i64| Time::from_scale(n, rate as i64);
    let step = ((STEP * rate as f64) as i64).max(2);
    let mut out: Vec<Block> = vec![];
    for (i, c) in clips.iter().enumerate() {
        let place = Place::of(c);
        let at = |n: i64| {
            let [az, el, spread] = place.at(c.local_time(time(n)));
            let (az, el) = match side {
                None => (az as f64, el as f64),
                Some(left) => sides(az as f64, el as f64, spread as f64)[!left as usize],
            };
            Block {
                azimuth: az,
                elevation: el,
                width: if side.is_none() { spread as f64 } else { 0.0 },
                height: if side.is_none() { spread as f64 } else { 0.0 },
                ..Default::default()
            }
        };
        // (it is where its clip begins until that does, and stays where it ended up to the next one)
        let a = if i == 0 { from } else { c.start.to_scale(rate as i64).max(from) };
        let b = clips.get(i + 1).map_or(to, |n| n.start.to_scale(rate as i64)).min(to);
        let end = c.end().to_scale(rate as i64).min(b);
        if a >= b {
            continue;
        }
        let first = at(a.max(c.start.to_scale(rate as i64)));
        out.push(Block { at: (a - from) as u64, dur: (b - a) as u64, jump: Some(0), ..first });
        let mut n = a;
        let mut last = first;
        while n + step < end {
            let next = at(n + step);
            let same = |x: &Block, y: &Block| (x.azimuth, x.elevation, x.width) == (y.azimuth, y.elevation, y.width);
            if !same(&next, &last) {
                if let Some(p) = out.last_mut() {
                    // (the place of the beginning is a moment of its own)
                    let cut = n.max(from + p.at as i64 + step / 10);
                    p.dur = (cut - from) as u64 - p.at;
                    out.push(Block { at: (cut - from) as u64, dur: (b - cut) as u64, jump: None, ..next });
                }
            } else if let Some(p) = out.last_mut().filter(|p| p.jump.is_none() && p.at as i64 + from < n) {
                // it stands still from here on
                p.dur = (n - from) as u64 - p.at;
                out.push(Block { at: (n - from) as u64, dur: (b - n) as u64, jump: Some(0), ..last });
            }
            last = next;
            n += step;
        }
    }
    out
}
fn parts(p: &Project, s: &Sequence, rate: u32, (from, to): (i64, i64)) -> Result<Vec<Part>> {
    let heard = Heard::of(s);
    let mut out = vec![];
    let inside = |c: &ClipRef| c.enabled && c.end().to_scale(rate as i64) > from && c.start.to_scale(rate as i64) < to;
    let object = |t: &Track, c: &ClipRef| inside(c) && heard.sounds(t.id) && plan::put_into_field(p, c);
    for t in &s.audio {
        for one in [true, false] {
            let it = |c: &ClipRef| object(t, c) && plan::is_one(p, c, t.feed.format, rate) == one;
            let clips: Vec<&ClipRef> = t.clips.iter().filter(|c| it(c)).collect();
            let (Some(a), Some(b)) = (clips.first(), clips.iter().map(|c| c.end()).max()) else { continue };
            let (a, b) = (a.start.to_scale(rate as i64).max(from), b.to_scale(rate as i64).min(to));
            let label = if t.name.is_empty() { s.track_label(t.id) } else { t.name.clone() };
            let label = if clips.len() == 1 && !clips[0].name.is_empty() { clips[0].name.clone() } else { label };
            let item = |side: Option<bool>, end: &str, gain: f64| Item {
                name: format!("{label}{end}"),
                start: (a - from) as u64,
                end: (b - from) as u64,
                gain: 1.0,
                importance: 10,
                content: content_of(t, &clips),
                tracks: vec![],
                // (its gain is in its blocks: not every renderer reads that of an object)
                kind: Kind::Object { blocks: blocks(&clips, side, rate, (a, b)).into_iter().map(|x| Block { gain, ..x }).collect() },
            };
            let seq = alone(s, t, &it);
            if one {
                // (a sound in the middle of two loudspeakers is in both: as loud as that)
                out.push(Part { item: item(None, "", std::f64::consts::SQRT_2), seq, channels: 1 });
            } else {
                let spread = Place::of(clips[0]).at(clips[0].local_time(clips[0].start))[2];
                let g = side_gain(spread as f64);
                out.push(Part { item: item(Some(true), " L", g), seq: seq.clone(), channels: 2 });
                out.push(Part { item: item(Some(false), " R", g), seq, channels: 0 });
            }
        }
    }
    let rest = |t: &Track, c: &ClipRef| inside(c) && heard.sounds(t.id) && !plan::put_into_field(p, c);
    // (of a timeline with nothing in it a bed is written all the same: silence)
    if out.is_empty() || s.audio.iter().any(|t| t.clips.iter().any(|c| rest(t, c))) {
        let mut q = bare(s);
        for t in &mut q.audio {
            if t.clips.iter().any(|c| c.enabled && plan::put_into_field(p, c)) {
                let t = Arc::make_mut(t);
                t.clips.iter_mut().filter(|c| plan::put_into_field(p, c)).for_each(|c| Arc::make_mut(c).enabled = false);
            }
        }
        let layout = match s.main_format {
            ChannelFormat::Surround51 => "0+5+0",
            ChannelFormat::Surround71 => "0+7+0",
            ChannelFormat::Mono => "0+1+0",
            _ => "0+2+0",
        };
        let speakers = Speaker::layout(layout).unwrap_or_default();
        let item = Item {
            name: "Bed".into(),
            start: 0,
            end: (to - from) as u64,
            gain: 1.0,
            importance: 10,
            content: Default::default(),
            tracks: vec![],
            kind: Kind::Bed { speakers: speakers.clone() },
        };
        out.insert(0, Part { item, seq: q, channels: speakers.len() });
    }
    Ok(out)
}
impl Objects {
    pub fn new(p: &Arc<Project>, s: &Sequence, rate: u32, range: (i64, i64), assets: Arc<dyn Assets>) -> Result<Objects> {
        ensure!(range.1 > range.0, "empty range");
        let mut scene = Scene { name: s.name.clone(), rate, frames: (range.1 - range.0) as u64, loudness: None, items: vec![] };
        let mut renders = vec![];
        let mut n = 0;
        for x in parts(p, s, rate, range)? {
            let mut item = x.item;
            match (&item.kind, x.channels) {
                // (the right of the one before)
                (_, 0) => item.tracks = vec![n - 1],
                (Kind::Object { .. }, _) => item.tracks = vec![n],
                (Kind::Bed { .. }, c) => item.tracks = (n..n + c).collect(),
            }
            if x.channels > 0 {
                let mut q = (**p).clone();
                q.sequences.insert(s.id, Arc::new(x.seq));
                let q = Arc::new(q);
                let sq = q.seq(s.id).cloned().context("timeline")?;
                let wide = sq.main_format.pairs() * 2;
                renders.push((OfflineMix::new(&q, &sq, rate, assets.clone()), x.channels, wide));
                n += x.channels;
            }
            scene.items.push(item);
        }
        Ok(Objects { scene, renders, from: range.0 })
    }
    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    pub fn channels(&self) -> usize {
        self.renders.iter().map(|r| r.1).sum()
    }
    /// Interleaved frames of all channels, from frame `at` of the programme.
    pub fn render(&mut self, at: u64, out: &mut [f32]) -> Result<()> {
        let all = self.channels();
        let n = out.len() / all;
        let (mut first, mut buf) = (0, vec![]);
        for (m, channels, wide) in &mut self.renders {
            buf.resize(n * *wide, 0.0);
            if *wide > 2 {
                m.render_bed(self.from + at as i64, &mut buf)?
            } else {
                m.render(self.from + at as i64, &mut buf)?
            }
            for (o, i) in out.chunks_exact_mut(all).zip(buf.chunks_exact(*wide)) {
                o[first..first + *channels].copy_from_slice(&i[..*channels]);
            }
            first += *channels;
        }
        Ok(())
    }
}
/// The model as the chunks of a file (ITU-R BS.2088-1 5 and 6), of even length.
pub(crate) fn chunks(scene: &Scene) -> Result<Vec<u8>> {
    let (axml, chna) = pn_adm::write(scene).map_err(|e| pn_base::anyhow!("the beds and objects cannot be written: {e:#}"))?;
    let mut out = vec![];
    for (id, b) in [(b"chna", &chna[..]), (b"axml", axml.as_bytes())] {
        out.extend(id);
        out.extend((b.len() as u32).to_le_bytes());
        out.extend(b);
        out.extend(vec![0; b.len() % 2]);
    }
    Ok(out)
}
/// Writes a range of a timeline as a programme of a bed and objects, whole or not at all. `loudness`: of what the timeline is heard as. `told`: how far it has
/// come, false stops it.
#[allow(clippy::too_many_arguments)]
pub fn write(
    path: &Path,
    p: &Arc<Project>,
    s: &Sequence,
    rate: u32,
    range: (i64, i64),
    bits: u32,
    loudness: Option<Loudness>,
    assets: Arc<dyn Assets>,
    taken: Taken,
    told: &mut dyn FnMut(f64) -> bool,
) -> Result<(PathBuf, Scene)> {
    let mut m = Objects::new(p, s, rate, range, assets)?;
    m.scene.loudness = loudness;
    let c = m.channels();
    let mut w = WavWriter::create(path, rate, c as u32, bits, taken)?;
    w.follow(chunks(&m.scene)?);
    let (mut at, all) = (0, m.scene.frames);
    let mut buf = vec![];
    while at < all {
        let n = (all - at).min(rate as u64 / 4);
        buf.resize(n as usize * c, 0.0);
        m.render(at, &mut buf)?;
        w.write(&buf)?;
        at += n;
        if !told(at as f64 / all as f64) {
            bail!("cancelled");
        }
    }
    Ok((w.finish()?.1, m.scene))
}
/// What a programme is on a timeline: the format of its main output, and a track for every item, with its name, how it is read and its clip. `id` gives new ids.
/// The loudspeakers of a bed that a main output here does not have (those above) are objects that stay where they are. `channels`: of the file.
pub fn tracks(
    scene: &Scene,
    channels: usize,
    media: Id,
    id: &mut dyn FnMut() -> Id,
) -> (ChannelFormat, Vec<(String, ChannelFormat, Clip)>) {
    let time = |n: u64| Time::from_scale(n as i64, scene.rate as i64);
    let layouts = [(ChannelFormat::Stereo, "0+2+0"), (ChannelFormat::Surround51, "0+5+0"), (ChannelFormat::Surround71, "0+7+0")]
        .map(|(f, n)| (f, Speaker::layout(n).unwrap_or_default()));
    // (the smallest one that has all that are not above or below)
    let has = |l: &[Speaker], s: &Speaker| if s.lfe() { l.iter().any(|x| x.lfe()) } else { l.contains(s) };
    let holds = |of: &[Speaker], l: &[Speaker]| of.iter().filter(|s| s.lfe() || s.place().1 == 0.0).all(|s| has(l, s));
    let format_of = |of: &[Speaker]| layouts.iter().find(|l| holds(of, &l.1)).unwrap_or(&layouts[2]);
    // (objects alone say nothing of loudspeakers: they get the most that there are)
    let bed = scene.items.iter().any(|x| matches!(x.kind, Kind::Bed { .. }));
    let mut main = if bed { ChannelFormat::Stereo } else { ChannelFormat::Surround71 };
    let mut out = vec![];
    for x in &scene.items {
        let mut c = Clip {
            id: id(),
            media,
            name: x.name.clone(),
            start: time(x.start),
            dur: time(x.end - x.start),
            src_in: time(x.start),
            ..Default::default()
        };
        c.role = CONTENTS.iter().find(|r| r.1 == x.content).map_or(String::new(), |r| r.0.into());
        match &x.kind {
            Kind::Bed { speakers } => {
                let (f, l) = format_of(speakers);
                if f.channels() > main.channels() {
                    main = *f
                }
                // (the first of two effect channels is the one that there is here)
                let first = speakers.iter().find(|s| s.lfe());
                let channel = |s: &Speaker| {
                    speakers.iter().position(|x| if s.lfe() { Some(x) == first } else { x == s }).and_then(|i| x.tracks.get(i)).map_or(0, |t| (*t + 1).min(u8::MAX as usize) as u8)
                };
                // (and nothing in the places behind them: the other channels of the file are not of this bed)
                c.channel_order = l
                    .iter()
                    .map(channel)
                    .chain(std::iter::repeat(0))
                    .take(channels.max(l.len()).min(pn_model::MOST_CHANNELS as usize))
                    .collect();
                set(&mut c, "volume", db(x.gain));
                out.push((x.name.clone(), *f, c));
                for (s, t) in speakers.iter().zip(&x.tracks).filter(|(s, _)| if s.lfe() { Some(*s) != first } else { !l.contains(s) }) {
                    let (azimuth, elevation) = s.place();
                    if s.lfe() {
                        // the second is heard with it
                        let place = |p: &Speaker| if p.lfe() { (*t + 1).min(u8::MAX as usize) as u8 } else { 0 };
                        let order = l.iter().map(place).chain(std::iter::repeat(0)).take(channels.max(l.len()).min(pn_model::MOST_CHANNELS as usize)).collect();
                        let mut c = Clip { id: id(), media, name: format!("{} {}", x.name, s.label()), start: time(x.start), dur: time(x.end - x.start), src_in: time(x.start), channel_order: order, ..Default::default() };
                        set(&mut c, "volume", db(x.gain));
                        out.push((c.name.clone(), *f, c));
                        continue;
                    }
                    let mut c = Clip {
                        id: id(),
                        media,
                        name: format!("{} {}", x.name, s.label()),
                        start: time(x.start),
                        dur: time(x.end - x.start),
                        src_in: time(x.start),
                        ..Default::default()
                    };
                    object(
                        &mut c,
                        *t,
                        x.gain,
                        &[Block { dur: x.end - x.start, azimuth, elevation, jump: Some(0), ..Default::default() }],
                        &time,
                    );
                    out.push((c.name.clone(), ChannelFormat::Stereo, c));
                }
            }
            Kind::Object { blocks } => {
                object(&mut c, x.tracks.first().copied().unwrap_or(0), x.gain, blocks, &time);
                out.push((x.name.clone(), ChannelFormat::Stereo, c));
            }
        }
    }
    // (what is put into the field is heard on the loudspeakers of its track)
    for (_, f, c) in out.iter_mut().filter(|x| x.2.audio.b(schemas::clip_audio(), ca::FIELD_ON, Time::ZERO)) {
        (*f, c.channel_order) = (main, vec![])
    }
    (main, out)
}
fn db(gain: f64) -> f64 {
    20.0 * gain.max(1e-5).log10()
}
fn set(c: &mut Clip, id: &str, v: f64) {
    let _ = c.audio.set(schemas::clip_audio(), id, [v as f32, 0.0, 0.0, 0.0], None);
}
/// The clip plays that channel of the file and is where the blocks are.
fn object(c: &mut Clip, channel: usize, gain: f64, blocks: &[Block], time: &dyn Fn(u64) -> Time) {
    let sch = schemas::clip_audio();
    c.channel_mode = (4 + channel).min(u8::MAX as usize) as u8;
    // (what is put in the middle of two loudspeakers is in both)
    let gain = gain / std::f64::consts::SQRT_2;
    set(c, sch.defs[ca::FIELD_ON].id, 1.0);
    type Of = fn(&Block) -> f64;
    let of: [(usize, Of); 3] = [
        (ca::FIELD_AZIMUTH, |b| b.azimuth),
        (ca::FIELD_ELEVATION, |b| b.elevation),
        (ca::FIELD_SPREAD, |b| b.width.max(b.height).min(180.0)),
    ];
    for (i, f) in of {
        keys(&mut c.audio, sch.defs[i].id, &places(blocks, f, i == ca::FIELD_AZIMUTH), time)
    }
    let v: Vec<_> = places(blocks, |b| db(b.gain), false).into_iter().map(|(t, v, hold)| (t, v + db(gain), hold)).collect();
    keys(&mut c.audio, "volume", &v, time);
}
/// Values at their times, and whether each stays until the next. `turns`: degrees of a circle, which go the short way round.
fn places(blocks: &[Block], of: fn(&Block) -> f64, turns: bool) -> Vec<(u64, f64, bool)> {
    let mut out: Vec<(u64, f64, bool)> = vec![];
    let mut last: Option<f64> = None;
    for b in blocks {
        let mut v = of(b);
        if let Some(l) = last.filter(|_| turns) {
            v = l + (v - l + 180.0).rem_euclid(360.0) - 180.0;
        }
        match (last, b.jump) {
            (Some(l), None) => {
                // (from where it was, over the whole of the block)
                if out.last().is_none_or(|o| o.0 < b.at) {
                    out.push((b.at, l, false))
                } else if let Some(o) = out.last_mut() {
                    o.2 = false
                }
                out.push((b.at + b.dur, v, true));
            }
            (Some(l), Some(j)) if j > 0 && l != v => {
                if out.last().is_none_or(|o| o.0 < b.at) {
                    out.push((b.at, l, false))
                } else if let Some(o) = out.last_mut() {
                    o.2 = false
                }
                out.push((b.at + j.min(b.dur), v, true));
            }
            _ => {
                if last != Some(v) {
                    out.retain(|o| o.0 < b.at);
                    out.push((b.at, v, true))
                }
            }
        }
        last = Some(v);
    }
    out
}
fn keys(p: &mut ParamSet, id: &str, v: &[(u64, f64, bool)], time: &dyn Fn(u64) -> Time) {
    let sch = schemas::clip_audio();
    match v {
        [] => {}
        [(_, v, _)] => {
            let _ = p.set(sch, id, [*v as f32, 0.0, 0.0, 0.0], None);
        }
        _ => {
            let k = v.iter().map(|(t, v, hold)| {
                let k = pn_model::Keyframe::new(time(*t), *v as f32);
                k.with(if *hold { pn_model::Interp::Hold } else { pn_model::Interp::Linear })
            });
            let _ = p.set_keys(sch, id, k.collect());
        }
    }
}
