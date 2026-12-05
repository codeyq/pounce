//! Camera originals of a multicam timeline (fast-switcher-project): what the cameras recorded on their own cards, beside what a switcher recorded of
//! their inputs (ISO recordings), is found and linked to its angle; the timeline can then show the originals, or the switcher's recordings again, in every
//! angle at once.
//!
//! `multicam op=originals(timeline | clip, paths, shift?)`: every movie of the paths (folders are looked through, four deep) is a candidate of every angle
//! whose recordings it overlaps for at least a second (or half of the shorter of the two). Its timecode says about where it lies, but nobody sets the clocks of
//! cameras to a frame: what it heard is compared with what the recordings heard, then (where it has no sound) how its picture moves with how that of the
//! angle does, and that says the frame. Sound says it only where it fits at one place: music of a machine repeats itself, and fits at many. One without timecode, or whose clock
//! was hours off, is looked for by its sound in all that was recorded. Where neither can tell, it lies by its timecode (`shift` seconds later), and that is said. It belongs to the angle whose pictures are most like its own at three moments:
//! pictures of 16 × 9, compared by their correlation, which another exposure, size or codec does not change (plain pictures by their colour). One that is like
//! none (less than `LIKE`) is not linked, and said. Where an original covers a recording of its angle it becomes a take of that recording's clip in the
//! multicam timeline, noted "camera original"; where it begins or ends inside the clip, the clip is cut there first (nothing changes in what is seen). Its sound
//! stays that of the switcher. Linked again, it lies where it is found then. `op=use_originals(timeline | clip, on=true)` chooses those takes in every angle as
//! one step, or (on=false) the recordings of the switcher. Linking is one step of undo too.
use super::super::sync::{Heard, Whole, heard};
use super::*;
use pn_model::edit::{SourceSpec, TakeLength};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ORIGINAL as NOTE;
/// How alike the pictures of an original and its angle are at least (correlation, 1 = the same).
const LIKE: f64 = 0.6;
const MOVIES: [&str; 6] = ["mov", "mp4", "mxf", "m4v", "mts", "avi"];

fn movies(p: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if p.is_file() {
        if p.extension().is_some_and(|e| MOVIES.contains(&e.to_string_lossy().to_ascii_lowercase().as_str())) {
            out.push(p.to_path_buf())
        }
        return;
    }
    let Ok(rd) = std::fs::read_dir(p) else { return };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    v.sort();
    for x in v {
        if x.is_file() || depth < 4 {
            movies(&x, depth + 1, out)
        }
    }
}
/// A small picture (`k` times 16 × 9) at a time of the media, as numbers of its three colours.
fn thumb(app: &App, m: &MediaItem, t: Time, k: u32) -> Result<Vec<f64>> {
    let o = pn_render::RenderOpts::new(16 * k, 9 * k);
    let pic = pn_gpu::autorelease(|| super::super::view::media_frame(app, &app.project(), m, t, &o))?;
    Ok(pic.image.px.iter().flat_map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect())
}
/// How alike two pictures are: their correlation, colour by colour; of plain ones (where there is nothing to correlate) how near their colours are.
fn likeness(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    if n < 3 {
        return 0.0;
    }
    let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
    let mut flat = 0.0;
    for c in 0..3 {
        let xs: Vec<f64> = (c..n).step_by(3).map(|i| a[i]).collect();
        let ys: Vec<f64> = (c..n).step_by(3).map(|i| b[i]).collect();
        let (ma, mb) = (xs.iter().sum::<f64>() / xs.len() as f64, ys.iter().sum::<f64>() / ys.len() as f64);
        flat += (ma - mb).abs() / 3.0;
        for (x, y) in xs.iter().zip(&ys) {
            num += (x - ma) * (y - mb);
            da += (x - ma) * (x - ma);
            db += (y - mb) * (y - mb);
        }
    }
    let k = (n / 3) as f64;
    if da / k < 1e-4 || db / k < 1e-4 {
        // nothing to correlate: as alike as their colours are
        return if da / k < 1e-4 && db / k < 1e-4 { (1.0 - 4.0 * flat).max(0.0) } else { 0.0 };
    }
    num / (da.sqrt() * db.sqrt())
}
/// A recording of an angle in the multicam timeline: its clip, where that lies, and its media.
struct Held {
    clip: Id,
    from: Time,
    to: Time,
    media: Arc<MediaItem>,
    src_in: Time,
}
impl Held {
    /// Where its time 0 lies.
    fn zero(&self) -> Time {
        self.from - self.src_in
    }
}
/// How it is known where an original lies.
#[derive(Copy, Clone, Debug, PartialEq)]
enum By {
    Timecode,
    Sound,
    Picture,
}
/// Where an original lies in the multicam timeline: its time 0, its seconds per second of the timeline.
#[derive(Copy, Clone, Debug)]
struct Place {
    at: Time,
    speed: f64,
    by: By,
    /// How far its timecode is from that.
    off: Option<Time>,
}
impl Place {
    fn end(&self, m: &MediaItem) -> Time {
        self.at + m.info.duration.mul_f64(1.0 / self.speed)
    }
    fn source(&self, t: Time) -> Time {
        if self.speed == 1.0 { t - self.at } else { (t - self.at).mul_f64(self.speed) }
    }
}
/// The stretch of a recording that something at [a, b) shares with it, where that is long enough to say anything.
fn shared(h: &Held, a: Time, b: Time) -> Option<(Time, Time)> {
    let (x, y) = (h.from.max(a), h.to.min(b));
    (y > x && y - x >= Time::SECOND.min((b - a).min(h.to - h.from) / 2)).then_some((x, y))
}
/// How far a camera's clock may be off before it is looked for everywhere.
const REACH: Time = Time(Time::SECOND.0 * 120);
/// The place of an original by what it heard: near where its timecode says (`near`), in what was recorded then, else anywhere. A camera hears its own angle best.
/// `repeats`: the sound fits at several places, and says nothing.
fn by_sound(app: &App, it: &MediaItem, near: &[(&Held, Time)], all: &[Held], whole: &mut HashMap<Id, Option<Whole>>, repeats: &mut bool) -> Option<Place> {
    let place = |h: &Held, x: Heard| Place { at: h.zero() + x.at, speed: 1.0, by: By::Sound, off: None };
    for (h, at) in near.iter().take(6) {
        match heard(app, &h.media, it, *at - h.zero(), REACH, None) {
            Some(x) if x.alone => return Some(place(h, x)),
            x => *repeats |= x.is_some(),
        }
    }
    if *repeats {
        return None;
    }
    // each stretch of time once: what was recorded at the same time heard the same
    let mut looked: Vec<(Time, Time)> = vec![];
    for h in all {
        if looked.iter().any(|l| h.from < l.1 && l.0 < h.to) {
            continue;
        }
        let w = whole.entry(h.media.id).or_insert_with(|| Whole::of(app, &h.media));
        let Some(w) = w else { continue };
        looked.push((h.from, h.to));
        match w.find(app, it) {
            Some(x) if x.alone => return Some(place(h, x)),
            x => *repeats |= x.is_some(),
        }
    }
    None
}
/// Where the clock of the camera ran otherwise than that of the recordings by more than half a frame: how fast.
fn drift(app: &App, it: &MediaItem, h: &Held, p: Place, fd: Time) -> Place {
    let Some((x, y)) = shared(h, p.at, p.end(it)).filter(|s| s.1 - s.0 > Time::SECOND * 240) else { return p };
    let at = |t: Time| heard(app, &h.media, it, p.at - h.zero(), Time::SECOND * 2, Some(t - p.at)).filter(|r| r.alone).map(|r| (t - p.at, h.zero() + r.at + (t - p.at)));
    let (Some((s0, t0)), Some((s1, t1))) = (at(x + Time::SECOND * 45), at(y - Time::SECOND * 45)) else { return p };
    let speed = (s1 - s0).0 as f64 / (t1 - t0).0.max(1) as f64;
    if (speed - 1.0).abs() > 5e-4 || (it.info.duration.mul_f64(speed - 1.0)).abs() < fd / 2 {
        return p;
    }
    Place { at: t0 - s0.mul_f64(1.0 / speed), speed, ..p }
}
/// The highest of what comes after the side of a peak.
fn beyond<'a>(top: f64, side: impl Iterator<Item = &'a (i64, f64)>) -> f64 {
    let (mut last, mut falls, mut most) = (top, true, 0.0f64);
    for (_, x) in side {
        falls &= *x < last + 0.02;
        last = last.min(*x);
        if !falls {
            most = most.max(*x)
        }
    }
    most
}
/// The place of an original by how its picture moves, beside that of its angle: None where nothing moves, or nothing moves alike.
fn by_picture(app: &App, it: &MediaItem, h: &Held, at: Time, rate: FrameRate) -> Result<Option<Place>> {
    let Some((x, y)) = shared(h, at, at + it.info.duration) else { return Ok(None) };
    let fd = rate.frame_dur();
    let n = (rate.nominal() * 2).min(rate.to_frame(y - x) - 1);
    let reach = rate.nominal() * 2;
    if n < 12 {
        return Ok(None);
    }
    let first = x + (y - x - fd * n) / 2;
    let steps = |m: &MediaItem, from: Time, n: i64| -> Result<Vec<Option<Vec<f64>>>> {
        let mut last: Option<Vec<f64>> = None;
        let mut out = vec![];
        for i in 0..=n {
            let t = from + fd * i + fd / 2;
            let now = if t >= Time::ZERO && t < m.info.duration { Some(thumb(app, m, t, 3)?) } else { None };
            if i > 0 {
                out.push(last.as_ref().zip(now.as_ref()).map(|(a, b)| b.iter().zip(a).map(|(b, a)| b - a).collect()))
            }
            last = now
        }
        Ok(out)
    };
    let a = steps(&h.media, first - h.zero(), n)?;
    let b = steps(it, first - at - fd * reach, n + 2 * reach)?;
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let energy: f64 = a.iter().flatten().map(|v| dot(v, v)).sum();
    // (a picture that stands still says nothing)
    if energy / (a.len() as f64) < 1e-2 {
        return Ok(None);
    }
    let like: Vec<(i64, f64)> = (0..=2 * reach)
        .map(|k| {
            let (mut num, mut da, mut db, mut both) = (0.0, 0.0, 0.0, 0);
            for (i, v) in a.iter().enumerate() {
                if let (Some(v), Some(w)) = (v, &b[i + k as usize]) {
                    (num, da, db, both) = (num + dot(v, w), da + dot(v, v), db + dot(w, w), both + 1)
                }
            }
            (k - reach, if both * 2 > a.len() && da > 0.0 && db > 0.0 { num / (da * db).sqrt() } else { 0.0 })
        })
        .collect();
    let Some(best) = like.iter().copied().max_by(|x, y| x.1.total_cmp(&y.1)) else { return Ok(None) };
    // what moves slowly is nearly as like a frame later: how much better it is than anything beyond that peak says how sure it is
    let (before, behind) = like.split_at((best.0 + reach) as usize);
    let next = beyond(best.1, before.iter().rev()).max(beyond(best.1, behind[1..].iter()));
    Ok((best.1 > 0.5 && best.1 - next > 0.1).then(|| Place { at: at - fd * best.0, speed: 1.0, by: By::Picture, off: None }))
}
/// op=originals.
pub(super) fn link(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let (m, _) = target(app, a)?;
    let paths = a.strings("paths");
    ensure!(!paths.is_empty(), "paths is required: folders or files of the cameras' own recordings (their cards)");
    let shift = Time::from_secs(a.f64("shift").unwrap_or(0.0));
    let p = app.project();
    let mut files = vec![];
    for x in &paths {
        let f = abs_path(x);
        ensure!(f.exists(), "{} is not there", f.display());
        movies(&f, 0, &mut files);
    }
    ensure!(!files.is_empty(), "no movies in {}", paths.join(", "));
    ensure!(files.len() <= 2000, "{} movies: at most 2000 at a time", files.len());
    // the recordings of every angle (the switcher's, whichever take is shown), and everything that was heard
    let n = ed::angles(&m).min(m.video.len());
    let mut held: Vec<Vec<Held>> = (0..n).map(|_| vec![]).collect();
    let recorded = |cl: &Clip| -> Option<Held> {
        let own = cl.takes.iter().find(|t| t.note != NOTE && t.kind == ClipKind::Media);
        let (media, src_in) = own.filter(|_| cl.takes.get(cl.take as usize).is_some_and(|t| t.note == NOTE)).map_or((cl.media, cl.src_in), |t| (t.media, t.src_in + (cl.key_origin - t.key_origin)));
        (cl.kind == ClipKind::Media).then_some(())?;
        Some(Held { clip: cl.id, from: cl.start, to: cl.end(), media: p.media.get(&media)?.clone(), src_in })
    };
    for (k, tr) in m.video.iter().take(n).enumerate() {
        held[k].extend(tr.clips.iter().filter_map(|c| recorded(c)))
    }
    ensure!(held.iter().any(|h| !h.is_empty()), "'{}' has no recordings with pictures", m.name);
    let mut ears: Vec<Held> = m.audio.iter().flat_map(|t| &t.clips).filter_map(|c| recorded(c)).filter(|h| h.media.info.has_audio() && !h.media.offline).collect();
    ears.sort_by_key(|h| (std::cmp::Reverse(h.to - h.from), h.clip));
    let no_code: Vec<&str> = held.iter().flatten().filter(|h| code(&h.media).is_none()).map(|h| h.media.name.as_str()).collect();
    ensure!(no_code.is_empty() || !ears.is_empty(), "{} have neither timecode nor sound: camera originals are found by them", no_code.join(", "));
    // what the files are; what is in the pool already is taken from there
    (c.progress)(0.05, "reading the originals");
    let mut items: Vec<MediaItem> = vec![];
    let mut not = vec![];
    for f in &files {
        let path = f.to_string_lossy().into_owned();
        if held.iter().flatten().any(|h| h.media.path == path) {
            continue;
        }
        let it = match p.media.values().find(|x| x.path == path) {
            Some(x) => MediaItem::clone(x),
            None => match pn_engine::import::item(f) {
                Ok(x) => x,
                Err(e) => {
                    not.push(json!({"file": path, "why": format!("{e:#}")}));
                    continue;
                }
            },
        };
        if !it.info.has_video() || it.info.is_still() {
            continue;
        }
        if code(&it).is_none() && (!it.info.has_audio() || ears.is_empty()) {
            not.push(json!({"file": path, "why": if it.info.has_audio() { "it has no timecode, and the recordings have no sound to find it by" } else { "it has neither timecode nor sound" }}));
            continue;
        }
        items.push(it);
    }
    // where its timecode says that an original lies, by the clock of a recording
    let coded = |h: &Held, it: &MediaItem| -> Option<Time> {
        let (a, b) = (code(&h.media)?, code(it)?);
        let (t, _) = clock_times(&[&a, &b]);
        Some(h.zero() + (t[1] - t[0]) + shift)
    };
    // candidates: (likeness, original, angle, where)
    let mut pairs: Vec<(f64, usize, usize, Place)> = vec![];
    let mut whole: HashMap<Id, Option<Whole>> = HashMap::new();
    for (j, it) in items.iter().enumerate() {
        if (c.cancelled)() {
            bail!("cancelled");
        }
        (c.progress)(0.1 + 0.8 * j as f64 / items.len() as f64, "comparing sound and pictures");
        let end = |t: Time| t + it.info.duration;
        let mut near: Vec<(&Held, Time)> = held.iter().flatten().filter_map(|h| coded(h, it).filter(|t| shared(h, *t, end(*t)).is_some()).map(|t| (h, t))).collect();
        near.sort_by_key(|(h, t)| std::cmp::Reverse(shared(h, *t, end(*t)).map(|s| s.1 - s.0)));
        // (what the microphones and the program heard at that time, too)
        let mut listen: Vec<(&Held, Time)> = near.iter().filter(|x| x.0.media.info.has_audio()).copied().collect();
        if let Some((_, t)) = near.first() {
            listen.extend(ears.iter().filter(|e| shared(e, *t, end(*t)).is_some() && near.iter().all(|x| x.0.media.id != e.media.id)).map(|e| (e, *t)))
        }
        let mut repeats = false;
        let found = if it.info.has_audio() { by_sound(app, it, &listen, &ears, &mut whole, &mut repeats) } else { None };
        let mut best: Option<(f64, usize)> = None;
        for (k, hs) in held.iter().enumerate() {
            let of = |h: &Held| found.or_else(|| coded(h, it).map(|at| Place { at, speed: 1.0, by: By::Timecode, off: None }));
            // the longest stretch that it shares with a recording of the angle
            let Some((h, mut place, (x, y))) = hs.iter().filter_map(|h| of(h).and_then(|p| Some((h, p, shared(h, p.at, p.end(it))?)))).max_by_key(|(_, _, s)| s.1 - s.0) else { continue };
            let mut sum = 0.0;
            for q in [1, 2, 3] {
                let t = x + (y - x) * q / 4;
                sum += likeness(&thumb(app, &h.media, t - h.zero(), 1)?, &thumb(app, it, place.source(t), 1)?);
            }
            let l = sum / 3.0;
            place.off = coded(h, it).map(|t| t - place.at);
            pairs.push((l, j, k, place));
            if best.is_none_or(|b| l > b.0) {
                best = Some((l, k));
            }
        }
        match best {
            None if code(it).is_none() && repeats => not.push(json!({"file": it.path, "why": "it has no timecode, and its sound repeats itself: it fits at several places of the recordings"})),
            None if code(it).is_none() => not.push(json!({"file": it.path, "why": "it has no timecode, and nothing in its sound matches the recordings"})),
            None => not.push(json!({"file": it.path, "why": "its timecode lies over no recording of an angle (for a second at least)"})),
            Some((l, k)) if l < LIKE => not.push(json!({"file": it.path, "why": format!("its pictures are like none of the angles (most like {}: {l:.2}, {LIKE} at least)", ed::angle_name(&m, k))})),
            _ => {}
        }
    }
    // the most alike first; an original goes to one angle, and of two that cover the same time of an angle the more alike one
    pairs.retain(|x| x.0 >= LIKE);
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut chosen: Vec<(usize, usize, f64, Place)> = vec![];
    for (l, j, k, mut place) in pairs {
        if chosen.iter().any(|o| o.0 == j) {
            continue;
        }
        let over = |o: &&(usize, usize, f64, Place)| o.1 == k && o.3.at < place.end(&items[j]) && place.at < o.3.end(&items[o.0]);
        if let Some(o) = chosen.iter().find(over) {
            not.push(json!({"file": items[j].path, "why": format!("{} covers the same time of {} and is more like it", items[o.0].name, ed::angle_name(&m, k))}));
            continue;
        }
        // to the frame: by what its own angle heard, where that has sound of its own, else by how the picture moves
        let (it, fd) = (&items[j], m.rate.frame_dur());
        let own = held[k].iter().filter_map(|h| Some((h, shared(h, place.at, place.end(it))?))).max_by_key(|(_, s)| s.1 - s.0).map(|x| x.0);
        if let Some(h) = own {
            let was = place.at;
            match place.by {
                By::Sound if h.media.info.has_audio() => {
                    if let Some(x) = heard(app, &h.media, it, place.at - h.zero(), Time::SECOND / 2, None).filter(|x| x.alone) {
                        place.at = h.zero() + x.at
                    }
                    place = drift(app, it, h, place, fd)
                }
                By::Timecode => {
                    if let Some(x) = by_picture(app, it, h, place.at, m.rate)? {
                        place = Place { off: place.off, ..x }
                    }
                }
                _ => {}
            }
            place.off = place.off.map(|o| o + (was - place.at))
        }
        chosen.push((j, k, l, place));
    }
    chosen.sort_by_key(|x| (x.1, x.3.at));
    ensure!(!chosen.is_empty(), "none of {} movies is a camera original of an angle of '{}': {}", files.len(), m.name, not.iter().map(|x| format!("{}: {}", file_name(x["file"].as_str().unwrap_or("")), x["why"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("; "));
    (c.progress)(0.9, "linking");
    let rate = m.rate;
    let ((rows, pieces), info) = app.mutate(a, "Link camera originals", |p| {
        let mut rows = vec![];
        let mut pieces = 0;
        for (j, k, l, place) in &chosen {
            let it = &items[*j];
            let id = match p.media.values().find(|x| x.path == it.path) {
                Some(x) => x.id,
                None => p.add_media(MediaItem { id: 0, ..it.clone() }),
            };
            let (a0, b0) = (place.at, place.end(it));
            let track = m.video[*k].id;
            let mut covered = vec![];
            for h in &held[*k] {
                let (x, y) = (h.from.max(a0), h.to.min(b0));
                if y <= x {
                    continue;
                }
                // where it begins and ends (as the recording lay before anything was cut), in whole frames inside of both
                let (from, to) = (rate.from_frame(rate.to_frame(x - Time(1)) + 1), rate.snap_down(y));
                if to - from < rate.frame_dur() {
                    continue;
                }
                // the parts of the recording's clip there (an earlier original may have cut it)
                let parts: Vec<Id> = p.seq(m.id).and_then(|s| s.track(track)).map(|t| t.clips.iter().filter(|c| c.start < to && c.end() > from && c.start >= h.from && c.end() <= h.to).map(|c| c.id).collect()).unwrap_or_default();
                for part in parts {
                    let cl = p.seq(m.id).and_then(|s| s.clip(part)).cloned().context("clip")?;
                    let mut piece = part;
                    if from > cl.start {
                        piece = ed::split_clip(p, m.id, piece, from, true)?;
                    }
                    let end = p.seq(m.id).and_then(|s| s.clip(piece)).map_or(to, |c| c.end());
                    if to < end {
                        ed::split_clip(p, m.id, piece, to, true)?;
                    }
                    let shown = unlink(p, m.id, piece, id)?;
                    let c = p.seq(m.id).and_then(|s| s.clip(piece)).cloned().context("clip")?;
                    // the original's own time at the head of the piece (it is laid on the frame of it that is nearest: what was heard does not say where its frames begin)
                    let src = place.source(c.start).max(Time::ZERO);
                    let spec = SourceSpec { media: id, src_in: Some(src), src_out: Some((src + c.dur).min(it.info.duration)), want_audio: false, ..Default::default() };
                    let n = ed::add_take(p, m.id, piece, &spec, false)?;
                    ed::rate_take(p, m.id, piece, n, None, Some(NOTE))?;
                    let take = &mut p.clip_mut(m.id, piece)?.takes[n];
                    take.speed = place.speed;
                    let src = take.src_in;
                    if shown {
                        ed::select_take(p, m.id, piece, n, TakeLength::Keep)?
                    }
                    covered.push(json!({"clip": cid(piece), "from_s": c.start.secs(), "to_s": c.end().secs(), "original_s": src.secs()}));
                    pieces += 1;
                }
            }
            let by = match place.by {
                By::Timecode => "timecode",
                By::Sound => "sound",
                By::Picture => "picture",
            };
            let mut row = json!({"angle": k, "name": ed::angle_name(&m, *k), "media": mid(id), "file": it.path, "likeness": (l * 1000.0).round() / 1000.0, "offset_s": (a0 - held[*k].first().map_or(a0, |h| h.from)).secs(), "by": by, "clips": covered});
            if let Some(o) = place.off.filter(|_| place.by != By::Timecode) {
                row["timecode_off_s"] = json!((o.secs() * 1e4).round() / 1e4)
            }
            if place.speed != 1.0 {
                row["drift_ppm"] = json!(((1.0 / place.speed - 1.0) * 1e8).round() / 100.0)
            }
            rows.push(row);
        }
        Ok((rows, pieces))
    })?;
    let left = not.len();
    let mut o = with(info, json!({"timeline": tl(m.id), "originals": rows, "takes": pieces, "not_linked": not}));
    if left > 0 {
        warn(&mut o, Some(format!("{} movies are not linked (not_linked says why)", left)));
    }
    let unsure: Vec<&str> = chosen.iter().filter(|x| x.3.by == By::Timecode).map(|x| items[x.0].name.as_str()).collect();
    if !unsure.is_empty() {
        warn(&mut o, Some(format!("{} lie by their timecode alone: neither sound nor motion says whether the clock of the camera was right to the frame. Linked again with shift=seconds they lie later", unsure.join(", "))));
    }
    o["next"] = json!(format!("multicam(op=use_originals, timeline=\"{}\") shows them", tl(m.id)));
    Ok(o.into())
}
/// Takes an original away that a piece has already. Whether it was shown.
fn unlink(p: &mut Project, seq: Id, piece: Id, media: Id) -> Result<bool> {
    let c = p.seq(seq).and_then(|s| s.clip(piece)).cloned().context("clip")?;
    let Some(i) = c.takes.iter().position(|t| t.note == NOTE && t.media == media) else { return Ok(false) };
    let shown = c.take as usize == i;
    if shown {
        let other = c.takes.iter().position(|t| t.note != NOTE).context("take")?;
        ed::select_take(p, seq, piece, other, TakeLength::Keep)?
    }
    ed::remove_take(p, seq, piece, i)?;
    Ok(shown)
}
/// op=use_originals: the camera originals (on, the default) or the switcher's recordings in every angle that has them.
pub(super) fn use_(app: &App, a: &Args) -> Result<Out> {
    let (m, _) = target(app, a)?;
    let on = a.bool("on").unwrap_or(true);
    let want = |c: &Clip| c.takes.iter().position(|t| (t.note == NOTE) == on);
    let all: Vec<(Id, usize)> = m.video.iter().flat_map(|t| &t.clips).filter(|c| c.takes.iter().any(|t| t.note == NOTE)).filter_map(|c| want(c).map(|i| (c.id, i))).collect();
    ensure!(!all.is_empty(), "no camera originals are linked to '{}': link them with multicam(op=originals, paths)", m.name);
    let label = if on { "Use camera originals" } else { "Use switcher recordings" };
    let (n, info) = app.mutate(a, label, |p| {
        let mut n = 0;
        for (id, i) in &all {
            let now = p.seq(m.id).and_then(|s| s.clip(*id)).map(|c| c.take as usize);
            if now != Some(*i) {
                ed::select_take(p, m.id, *id, *i, TakeLength::Keep)?;
                n += 1;
            }
        }
        Ok(n)
    })?;
    Ok(with(info, json!({"timeline": tl(m.id), "originals": on, "clips": all.len(), "switched": n})).into())
}
