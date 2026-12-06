//! `qc op=verify`: a finished file is decoded again, every picture and every sample, and compared with what it was to be: the job that wrote it, or a
//! timeline, or only itself (out-verify).
use super::qc_scan::{self, Subject, faults};
use super::qc_sound::{self, Tape};
use super::*;
use crate::scan::{self, Fault, Limits, Look};
use pn_engine::Engine;
use pn_engine::export::{self, ExportSettings, Kind, Streams};
use pn_engine::hash::{Sum, Verify};
use pn_interchange as ix;
use pn_engine::job as jobs;

struct Check {
    id: &'static str,
    ok: bool,
    found: Value,
    expected: Value,
    text: String,
    /// Where, when there are several places.
    places: Value,
}
/// What the file was to be.
struct Wanted {
    seq: SequenceRef,
    range: (i64, i64),
    set: Option<ExportSettings>,
}
impl Wanted {
    fn rate(&self) -> FrameRate {
        self.set.as_ref().and_then(|s| s.rate).unwrap_or(self.seq.rate)
    }
    fn secs(&self) -> f64 {
        (self.range.1 - self.range.0) as f64 / self.seq.rate.fps().max(1.0)
    }
    /// Frames of the timeline as the file was to show them.
    fn looks(&self, e: &Engine, p: &ProjectRef, range: (i64, i64)) -> Result<Vec<Look>> {
        match &self.set {
            Some(s) => scan::looks_of(e, p, &self.seq, s, range, &|_| true),
            None => scan::looks(e, p, &self.seq, range, &|_| true),
        }
    }
    /// Frame `i` of the file is a frame of the timeline.
    fn same_rate(&self, file: &Sequence) -> bool {
        self.rate() == self.seq.rate && file.rate == self.seq.rate
    }
}
/// A/V offset up to which nobody notices, seconds.
const APART: f64 = 0.020;
/// Frames that a file is compared by, beside the two at every cut (of as many cuts), and how far off they are looked for.
const PROBES: i64 = 48;
const OFF: i64 = 15;
/// From here on a picture is another one.
const OTHER: f32 = 0.4;
/// So unlike are two pictures beside a cut.
const CUT: f32 = 0.3;
/// Two pictures are told apart when one is unlike by so many times the other, and by so much more.
const SURE: (f32, f32) = (2.5, 2e-4);

/// What `path` or `job` names, and what it was to be.
fn wanted(app: &App, a: &Args) -> Result<(std::path::PathBuf, Option<Wanted>)> {
    let p = app.project();
    if let Some(v) = a.get("job") {
        let id = super::super::render::job_id(v).with_context(|| format!("cannot read {v} as a job; use job:<id>"))?;
        let j = jobs::job(&p, id).with_context(|| format!("no job:{id}"))?;
        let set = ExportSettings::from_params(&j.params)?;
        ensure!(matches!(set.kind, Kind::Movie | Kind::AudioOnly), "job:{id} writes pictures; movies and sound files are verified");
        ensure!(set.mode == pn_engine::export::Mode::Single, "job:{id} writes a file for every clip; name one of them with path");
        let seq = jobs::sequence(&p, &j).with_context(|| format!("the timeline of job:{id} is not there any more"))?.clone();
        let path = match a.str("path") {
            Some(f) => abs_path(f),
            None => app.engine.exporter.status(id).map(|s| s.path).filter(|f| !f.is_empty()).map_or_else(|| jobs::output_path(&j, &p, &seq), Into::into),
        };
        return Ok((path, Some(Wanted { range: jobs::range(&j, &seq)?, seq, set: Some(set) })));
    }
    let path = abs_path(a.str("path").context("path or job is required: the file that is verified")?);
    let of = match a.get("timeline") {
        None => None,
        Some(_) => {
            let seq = app.seq(a)?;
            ensure!(seq.frame_count() > 0, "'{}' is empty", seq.name);
            let f = |t: Option<Time>, d: i64| t.map_or(d, |t| seq.rate.to_frame_round(t)).clamp(0, seq.frame_count());
            let (from, to) = crate::there::range(app, a, &seq)?;
            let range = (f(from, 0), f(to, seq.frame_count()));
            ensure!(range.1 > range.0, "the range of the timeline is empty");
            Some(Wanted { seq, range, set: None })
        }
    };
    Ok((path, of))
}
/// The sounds that a file was to have, one after another: the mix, or a track or bus alone, or several.
fn heard_of(app: &App, w: &Wanted, path: &std::path::Path) -> Result<Vec<(String, ProjectRef, SequenceRef)>> {
    let p = app.project();
    let Some(s) = w.set.as_ref() else { return Ok(vec![(String::new(), p, w.seq.clone())]) };
    if s.audio_tracks == Streams::Main {
        let (p, q) = export::alone::of(&p, &w.seq, &s.audio_of)?;
        return Ok(vec![(String::new(), p, q)]);
    }
    let all = export::streams::sounds(&p, &w.seq, s);
    if s.kind == Kind::Movie {
        return Ok(all);
    }
    // a file of its own for every one, with its name behind that of the render
    let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let ends = |n: &str| export::streams::stem_path(std::path::Path::new(&format!("x.{}", path.extension().unwrap_or_default().to_string_lossy())), n).to_string_lossy()[1..].to_string();
    let own = all.iter().position(|x| !x.0.is_empty() && file.ends_with(&ends(&x.0))).or_else(|| all.iter().position(|x| x.0.is_empty()));
    Ok(all.into_iter().skip(own.unwrap_or(0)).take(1).collect())
}
/// xxHash64 and MD5 of a file.
fn sums(path: &std::path::Path, told: &dyn Fn(f64) -> bool) -> Result<[String; 2]> {
    use std::io::Read;
    let (mut f, all) = pn_base::bounded::open(path).with_context(|| format!("{} cannot be read", path.display()))?;
    let all = all.max(1) as f64;
    let (mut x, mut m, mut b, mut done) = (Sum::new(Verify::Xxh64), Sum::new(Verify::Md5), vec![0u8; 1 << 20], 0f64);
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            return Ok([x.hex(), m.hex()]);
        }
        x.update(&b[..n]);
        m.update(&b[..n]);
        done += n as f64;
        ensure!(told(done / all), "cancelled")
    }
}
/// The index of a movie lies before its pictures: it can be played while it comes. (MP4, MOV: moov before mdat; Matroska, RFC 9559: Cues before the first Cluster.)
fn index_first(path: &std::path::Path) -> Result<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = pn_base::bounded::open(path)?.0;
    let (mut at, mut h) = (0u64, [0u8; 16]);
    f.read_exact(&mut h[..4])?;
    if h[..4] == [0x1a, 0x45, 0xdf, 0xa3] {
        // an element: a number, whose first byte says how long it is and is kept with it, and a length, whose first byte is not (RFC 8794)
        loop {
            f.seek(SeekFrom::Start(at))?;
            let mut h = [0u8; 12];
            let n = f.by_ref().take(12).read(&mut h)?;
            let id = h[0].leading_zeros() as usize + 1;
            ensure!(id <= 4 && n > id, "no boxes of a movie");
            let name = h[..id].iter().fold(0u64, |v, b| v << 8 | *b as u64);
            let long = h[id].leading_zeros() as usize + 1;
            ensure!(long <= 8 && n >= id + long, "no boxes of a movie");
            let size = h[id + 1..id + long].iter().fold(h[id] as u64 & ((1 << (8 - long)) - 1), |v, b| v << 8 | *b as u64);
            at += (id + long) as u64;
            match name {
                0x1c53_bb6b => return Ok(true),
                0x1f43_b675 => return Ok(false),
                // (what is in the segment)
                0x1853_8067 => {}
                _ => at = at.saturating_add(size),
            }
        }
    }
    loop {
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut h[..8])?;
        let mut n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        if n == 1 {
            f.read_exact(&mut h[8..])?;
            n = u64::from_be_bytes([h[8], h[9], h[10], h[11], h[12], h[13], h[14], h[15]])
        }
        match &h[4..8] {
            b"moov" => return Ok(true),
            b"mdat" => return Ok(false),
            _ => {}
        }
        ensure!(n >= 8, "no boxes of a movie");
        at += n
    }
}
/// Frames by which pictures of the file are late, where in the file that was looked at; and frames that are like none near.
struct Places {
    at: Vec<(i64, i64)>,
    other: Vec<(i64, f32)>,
    /// How many were looked at.
    all: usize,
}
fn places(app: &App, w: &Wanted, l: &[Look], told: &dyn Fn(f64) -> bool) -> Result<Places> {
    let n = (w.range.1 - w.range.0).min(l.len() as i64);
    let step = (n / PROBES).max(1);
    let p = app.project();
    let mut out = Places { at: vec![], other: vec![], all: 0 };
    // (place, shift, how unlike what is there is to what belongs there)
    let mut at: Vec<(i64, i64, f32)> = vec![];
    // at a cut a frame is like no other: there it is seen to one whether the file is in its place
    let f = |t: Time| w.seq.rate.to_frame_round(t) - w.range.0;
    let mut cuts: Vec<i64> = w.seq.video.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).flat_map(|c| [f(c.start), f(c.end())]).filter(|x| (1..n).contains(x)).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let every = cuts.len().div_ceil(PROBES as usize).max(1);
    let mut all: Vec<i64> = (step / 2..n).step_by(step as usize).chain(cuts.into_iter().step_by(every).flat_map(|c| [c - 1, c])).collect();
    all.sort_unstable();
    all.dedup();
    out.all = all.len();
    for i in all {
        ensure!(told(i as f64 / n as f64), "cancelled");
        let own = &w.looks(&app.engine, &p, (w.range.0 + i, w.range.0 + i + 1))?[0];
        // what is missing from being alike
        let d = |k: i64| usize::try_from(i + k).ok().and_then(|x| l.get(x)).and_then(|x| scan::alike(x, own)).map(|c| 1.0 - c);
        let Some(best) = (-OFF..=OFF).filter_map(&d).min_by(f32::total_cmp) else {
            // a flat picture is like every other one; instead of one that is not it is another
            if l.get(i as usize).is_some_and(|x| scan::alike(own, own).is_some() && scan::unlike(x, own) > 0.06) {
                out.other.push((i, 1.0))
            }
            continue;
        };
        if best > OTHER {
            out.other.push((i, best));
            continue;
        }
        // the least shift by which the picture is explained: one that is as good within what a coder does
        let good = |k: i64| d(k).is_some_and(|x| x <= SURE.0 * best + SURE.1);
        let Some(k) = (-OFF..=OFF).filter(|k| good(*k)).min_by_key(|k| k.abs()) else { continue };
        // it is this one and no other: where nothing moves nothing is said
        if k == 0 {
            let cut = [-1, 1].iter().any(|s| d(*s).is_some_and(|x| x > 0.05));
            if cut || !good(-1) && !good(1) {
                at.push((i, 0, 0.0))
            }
            continue;
        }
        let picture = |i: i64| -> Result<Option<Look>> { if (0..w.range.1 - w.range.0).contains(&i) { Ok(w.looks(&app.engine, &p, (w.range.0 + i, w.range.0 + i + 1))?.pop()) } else { Ok(None) } };
        let off = |x: &Look| l.get(i as usize).and_then(|is| scan::alike(is, x)).map(|c| 1.0 - c);
        // what is there is the timeline's picture of that shift, and not the one that belongs there: a coder that makes the same picture now better and now worse
        // moves nothing, whichever of them is the most alike
        let here = off(own);
        let away = picture(i - k)?.and_then(|x| off(&x)).zip(here).is_some_and(|(a, b)| b > SURE.0 * a + SURE.1);
        if away {
            // (a smaller one is not as good; behind a cut what stands is like itself, there the cut tells)
            let cut = || -> Result<bool> { Ok(picture(i - k.signum())?.is_some_and(|x| scan::alike(&x, own).is_some_and(|c| c < 0.95))) };
            if !good(k + k.signum()) || cut()? {
                at.push((i, k, here.unwrap_or(0.0)))
            }
        } else if here.is_some_and(|b| b > OTHER) {
            out.other.push((i, here.unwrap_or(1.0)))
        }
    }
    // what is shifted is so for a while: one place among others that are right is a coder that shows what it had a moment longer (a number that counts); where
    // another picture altogether is seen one place is enough
    let stands = |j: usize| {
        let (_, k, b) = at[j];
        let run = at[..j].iter().rev().take_while(|x| x.1 == k).count() + at[j..].iter().take_while(|x| x.1 == k).count();
        k == 0 || b > CUT || run >= 3 || 2 * at.iter().filter(|x| x.1 == k).count() > at.len()
    };
    out.at = (0..at.len()).filter(|j| stands(*j)).map(|j| (at[j].0, at[j].1)).collect();
    Ok(out)
}
/// Faults of pictures that the timeline has too are meant.
fn meant(app: &App, w: &Wanted, f: &Fault, lim: &Limits) -> Result<bool> {
    // (whether a picture comes again by a rule is seen over many of them)
    let more = if f.rule == "duplicate" { 24 + 12 * (f.to - f.from).min(20) } else { 0 };
    let (a, b) = (w.range.0 + (f.from - 2 - more).max(0), (w.range.0 + (f.to + 4).min(f.from + 240) + more).min(w.range.1));
    if b <= a {
        return Ok(false);
    }
    let p = app.project();
    let l = w.looks(&app.engine, &p, (a, b))?;
    let mut lim = *lim;
    lim.frozen_s = lim.frozen_s.min((b - a - 6).max(2) as f64 / w.seq.rate.fps().max(1.0)).max(2.0 / w.seq.rate.fps().max(1.0));
    let fps = w.seq.rate.fps();
    let mut own = scan::seen(&l, a - w.range.0, fps, &lim, &|_| false);
    own.extend(scan::repeated(&l, a - w.range.0, &lim));
    Ok(own.iter().any(|x| x.rule == f.rule && x.from < f.to && x.to > f.from))
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let lim = qc_scan::limits(a)?;
    let (path, want) = wanted(app, a)?;
    ensure!(path.is_file(), "{} is not there", path.display());
    let told = |from: f64, to: f64, what: &'static str| {
        move |x: f64| {
            (c.progress)(from + (to - from) * x, what);
            !(c.cancelled)()
        }
    };
    let mut v: Vec<Check> = vec![];
    let mut say = |id, ok, found: Value, expected: Value, text: String| v.push(Check { id, ok, found, expected, text, places: Value::Null });
    let [xxh, md5] = sums(&path, &told(0.0, 0.05, "reading the file"))?;
    if let Some(x) = a.str("checksum") {
        let x = x.trim().to_lowercase();
        ensure!([16, 32].contains(&x.len()) && x.bytes().all(|b| b.is_ascii_hexdigit()), "checksum: an xxHash64 (16 hex digits) or an MD5 (32)");
        let own = if x.len() == 16 { &xxh } else { &md5 };
        say("checksum", *own == x, json!(own), json!(x), if *own == x { "the file is the one that was written".into() } else { "the file is not the one that was written".into() })
    }
    let file = json!({"path": path, "bytes": std::fs::metadata(&path)?.len(), "xxh64": xxh, "md5": md5});
    // a list of segments is looked at as the movie that they are
    let whole = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u8")) { Some(pn_media::WholeHls::of(&path)?) } else { None };
    let path = whole.as_ref().map_or(path.clone(), |w| w.path().to_path_buf());
    let report = |v: Vec<Check>, f: Vec<Value>, file: Value, looked: Value| -> Out {
        let pass = v.iter().all(|c| c.ok) && f.iter().all(|f| f["meant"] == true);
        let list: Vec<Value> = v.iter().map(|c| {
            let mut o = json!({"check": c.id, "ok": c.ok, "found": c.found, "text": c.text});
            if !c.expected.is_null() {
                o["expected"] = c.expected.clone()
            }
            if !c.places.is_null() {
                o["places"] = c.places.clone()
            }
            o
        }).collect();
        json!({"pass": pass, "file": file, "looked_at": looked, "checks": list, "faults": f}).into()
    };
    let (m, project, seq) = match scan::file(app, &path) {
        Ok(x) => x,
        Err(e) => {
            say("opens", false, json!(false), json!(true), format!("it cannot be opened: {e:#}"));
            return Ok(report(v, vec![], file, json!({"not": ["anything inside: it cannot be opened"]})));
        }
    };
    let h = seq.duration().secs() / 3600.0;
    ensure!(h <= qc_scan::HOURS, "{h:.1} hours are too much to be verified, at most {}", qc_scan::HOURS);
    let s = Subject { project, range: (0, seq.frame_count()), seq, file: Some(m.clone()) };
    let (video, sound) = (m.info.video.first().cloned(), m.info.audio.first().cloned());
    let movie = want.as_ref().is_none_or(|w| w.set.as_ref().is_none_or(|s| s.kind == Kind::Movie && s.video));
    let heard = want.as_ref().is_none_or(|w| !w.seq.audio.iter().all(|t| t.clips.is_empty()) && w.set.as_ref().is_none_or(|s| s.kind == Kind::AudioOnly || s.audio != pn_media::AudioCodec::None));
    say("opens", video.is_some() || sound.is_some(), json!(m.info.container), Value::Null, "it opens".into());
    let r2 = |x: f64| (x * 1e4).round() / 1e4;
    // ---- what it says of itself
    if want.is_some() {
        say("picture", video.is_some() == movie, json!(video.is_some()), json!(movie), if movie { "there is a picture".into() } else { "there is no picture".into() });
        say("sound", sound.is_some() == heard, json!(sound.is_some()), json!(heard), if heard { "there is sound".into() } else { "there is no sound".into() });
    }
    if let (Some(x), Some(w)) = (&video, &want) {
        if let Some(set) = &w.set {
            let (codec, bits, chroma) = pn_engine::export::coding_of(set.codec);
            let ok = x.codec == codec && (bits == 0 || (x.bit_depth, x.chroma) == (bits, chroma)) && (!set.all_intra || x.intra_only);
            let own = json!({"codec": x.codec, "profile": x.profile, "bits": x.bit_depth, "chroma": x.chroma, "intra": x.intra_only});
            let asked = if bits == 0 { json!({"codec": codec}) } else { json!({"codec": codec, "bits": bits, "chroma": chroma, "intra": set.all_intra}) };
            say("codec", ok, own, asked, format!("{} {}", x.codec, x.profile).trim().to_string());
            if set.bitrate_mbps > 0.0 && bits != 0 {
                let m = x.bitrate / 1e6;
                // (what is easy takes less; a platform that asks for so much takes a little more)
                say("bit_rate", m <= set.bitrate_mbps * 1.25, json!(r2(m)), json!(set.bitrate_mbps), format!("{m:.2} Mb/s"))
            }
            let size = set.frame_size(&w.seq);
            say("size", (x.width, x.height) == size, json!([x.width, x.height]), json!([size.0, size.1]), format!("{} x {}", x.width, x.height));
            let t = pn_engine::export::tags_of(&app.project(), &w.seq, set);
            let own = [x.tags.primaries, x.tags.transfer, x.tags.matrix];
            say("tags", own == t && x.tags.full_range == set.full_range, json!({"primaries": own[0], "transfer": own[1], "matrix": own[2], "full_range": x.tags.full_range}), json!({"primaries": t[0], "transfer": t[1], "matrix": t[2], "full_range": set.full_range}), "colour tags of the stream".into());
            if set.timecode_track && path.extension().is_some_and(|e| e == "mov") {
                let tc = jobs::start_timecode(&w.seq, w.range.0, w.rate());
                say("timecode", m.info.start_tc == tc.map(|t| t.0), json!(m.info.start_tc), json!(tc.map(|t| t.0)), "timecode of the first frame, in frames".into())
            }
        }
        say("rate", x.rate == w.rate() && !x.vfr, json!(x.rate.to_string()), json!(w.rate().to_string()), format!("{} frames a second{}", x.rate, if x.vfr { ", not evenly" } else { "" }));
    }
    if let Some(set) = want.as_ref().and_then(|w| w.set.as_ref()) {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if set.kind == Kind::Movie {
            let of = match ext.as_str() {
                "mov" | "webm" | "mkv" => ext.as_str(),
                _ => "mp4",
            };
            say("container", m.info.container == of, json!(m.info.container), json!(of), format!("it is a {} inside", m.info.container));
            if set.faststart {
                let first = index_first(&path).unwrap_or(false);
                say("fast_start", first, json!(first), json!(true), if first { "its index is at the beginning".into() } else { "its index is behind the pictures".into() })
            }
        }
        if set.closed_captions() && let Some(w) = &want {
            let asked = pn_engine::subtitles::tracks(&w.seq, w.range);
            let own = pn_media::words(&path).map(|w| w.streams).unwrap_or_default();
            let kinds = ["cea-608", "cea-608 cc3"];
            let mut off = vec![];
            for (t, kind) in asked.iter().zip(kinds) {
                let Some(k) = own.iter().position(|x| x.codec == kind) else {
                    off.push(format!("{} ({}) is not in it", kind, t.language));
                    continue;
                };
                let is = pn_media::cues(&path, k as u32).unwrap_or_default();
                // (in the letters that they have, and within two pictures: captions are sent before they are seen)
                let words = ix::subtitle::closed::words;
                let near = |a: Time, b: Time| (a - b).abs() <= w.rate().frame_dur() * 2;
                let cues: Vec<_> = t.cues.iter().filter(|c| !words(&c.2).is_empty()).collect();
                let bad = (0..cues.len().max(is.len())).find(|i| cues.get(*i).zip(is.get(*i)).is_none_or(|(a, b)| !near(a.0, b.0) || words(&a.2) != words(&b.2)));
                if let Some(i) = bad {
                    let say = |v: Option<(Time, &str)>| v.map_or("nothing".into(), |c| format!("'{}' at {:.2} s", c.1.replace('\n', " / "), c.0.secs()));
                    off.push(format!("{kind}: {} where {} should be", say(is.get(i).map(|c| (c.0, &*c.2))), say(cues.get(i).map(|c| (c.0, &*c.2)))))
                }
            }
            let n = asked.len().min(kinds.len());
            let text = if off.is_empty() { format!("{n} as closed captions, every text at its time") } else { off.join("; ") };
            say("subtitles", off.is_empty(), json!(own.iter().map(|x| json!({"codec": x.codec})).collect::<Vec<_>>()), json!(asked.iter().zip(kinds).map(|(t, k)| json!({"language": t.language, "codec": k})).collect::<Vec<_>>()), text)
        } else if set.kind == Kind::Movie && set.embed_subtitles && let Some(w) = &want {
            let asked = pn_engine::subtitles::tracks(&w.seq, w.range);
            let codec = if set.embed_as == pn_engine::export::EmbedAs::Webvtt { "webvtt" } else { "timed text" };
            let own = pn_media::words(&path).map(|w| w.streams).unwrap_or_default();
            let mut off = vec![];
            for (k, t) in asked.iter().enumerate() {
                let Some(x) = own.get(k) else {
                    off.push(format!("track {} ({}) is not in it", k + 1, t.language));
                    continue;
                };
                if x.codec != codec {
                    off.push(format!("track {} is {}", k + 1, x.codec))
                }
                if !pn_media::same_language(&x.language, &t.language) {
                    off.push(format!("track {} is in {}", k + 1, x.language))
                }
                // (as long as the movie is, and within half a picture)
                let near = |a: Time, b: Time| (a - b).abs() <= w.rate().frame_dur();
                let is = if x.readable { pn_media::cues(&path, k as u32).unwrap_or_default() } else { vec![] };
                let flat = |t: &str| t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
                let same = |a: &(Time, Time, String), b: &(Time, Time, String)| near(a.0, b.0) && near(a.1, b.1) && flat(&a.2) == flat(&b.2);
                let cues: Vec<_> = t.cues.iter().filter(|c| !c.2.trim().is_empty()).cloned().collect();
                if let Some(i) = (0..cues.len().max(is.len())).find(|i| cues.get(*i).zip(is.get(*i)).is_none_or(|(a, b)| !same(a, b))) {
                    let say = |v: Option<&(Time, Time, String)>| v.map_or("nothing".into(), |c| format!("'{}' at {:.2} s", c.2.replace('\n', " / "), c.0.secs()));
                    off.push(format!("track {}: {} where {} should be", k + 1, say(is.get(i)), say(cues.get(i))))
                }
            }
            if own.len() > asked.len() {
                off.push(format!("{} more", own.len() - asked.len()))
            }
            let text = if off.is_empty() { format!("{} of them, every text at its time", asked.len()) } else { off.join("; ") };
            say("subtitles", off.is_empty(), json!(own.iter().map(|x| json!({"language": x.language, "codec": x.codec})).collect::<Vec<_>>()), json!(asked.iter().map(|t| json!({"language": t.language, "codec": codec})).collect::<Vec<_>>()), text)
        }
        let known = |k: &str| Some(match k { "title" => "title", "artist" | "author" => "artist", "copyright" => "copyright", "comment" | "description" => "comment", _ => return None });
        let lost: Vec<String> = set.metadata.iter().filter_map(|(k, v)| Some((known(k)?, k, v))).filter(|(a, _, v)| !v.is_empty() && m.info.meta.get(*a) != Some(v)).map(|x| x.1.clone()).collect();
        if set.metadata.iter().any(|(k, v)| known(k).is_some() && !v.is_empty()) {
            say("texts", lost.is_empty(), json!({"lost": lost}), json!(set.metadata), if lost.is_empty() { "title and the like are in it".into() } else { format!("{} is not in it", lost.join(", ")) })
        }
        if let (Some(x), Some((codec, bits))) = (&sound, pn_engine::export::sound_of(set)) {
            let ok = x.codec == codec && (bits == 0 || x.bit_depth == bits);
            say("sound_codec", ok, json!({"codec": x.codec, "bits": x.bit_depth}), json!({"codec": codec, "bits": bits}), format!("{} {} bit", x.codec, x.bit_depth))
        }
    }
    if let (Some(x), Some(set)) = (&sound, want.as_ref().and_then(|w| w.set.as_ref())) {
        let set = &*set.heard(&s.seq);
        let ok = x.sample_rate == set.sample_rate && (x.channels == set.audio_channels || set.audio_tracks != pn_engine::export::Streams::Main);
        say("sound_format", ok, json!([x.sample_rate, x.channels]), json!([set.sample_rate, set.audio_channels]), format!("{} Hz, {} channels", x.sample_rate, x.channels))
    }
    // ---- every picture and every sample
    // (a file with several sounds is heard one by one: they are not played together)
    let sounds = m.info.audio.len();
    let stream = |k: usize| -> (ProjectRef, SequenceRef) {
        let mut q = (*s.seq).clone();
        q.audio = q.audio.get(k).cloned().into_iter().collect();
        // (what begins late in the file ends later than it is long)
        if let (Some(x), Some(t)) = (m.info.audio.get(k), q.audio.first_mut()) {
            for c in &mut Arc::make_mut(t).clips {
                let c = Arc::make_mut(c);
                c.dur = c.dur.max(x.start + x.duration)
            }
        }
        let q = Arc::new(q);
        let mut p = (*s.project).clone();
        p.sequences.insert(q.id, q.clone());
        (Arc::new(p), q)
    };
    let (p0, q0) = stream(0);
    let shown = if video.is_some() { scan::looks(&app.engine, &s.project, &s.seq, s.range, &told(0.05, 0.6, "decoding every picture"))? } else { vec![] };
    let hear = if sound.is_some() { scan::sounds(&app.engine, &p0, &q0, s.times(), &mut |_| {}, &told(0.6, 0.75, "decoding every sample")) } else { Ok(vec![]) };
    let hear = match hear {
        Ok(h) => h,
        Err(e) => {
            say("decodes_sound", false, json!(format!("{e:#}")), Value::Null, "its sound cannot be decoded".into());
            vec![]
        }
    };
    if let Some(x) = &video {
        let bad = shown.iter().filter(|l| l.lacks.is_some()).count() as i64;
        let n = x.frames.min(shown.len() as i64);
        say("decodes", bad == 0, json!(n - bad), json!(n), if bad == 0 { "every picture decodes".into() } else { format!("{bad} of {n} pictures cannot be decoded") });
        if let Some(w) = &want {
            let t = (w.secs() * w.rate().fps()).round() as i64;
            say("frames", x.frames == t, json!(x.frames), json!(t), format!("{} pictures", x.frames))
        }
    }
    let secs = |x: &Option<VideoStream>| x.as_ref().map(|x| x.frames as f64 / x.rate.fps().max(1.0));
    let (vs, as_) = (secs(&video), sound.as_ref().map(|x| x.duration.secs()));
    let frame = 1.0 / s.fps();
    if let Some(w) = &want {
        let t = vs.or(as_).unwrap_or(0.0);
        // (a coder of sound rounds up to its packets)
        say("duration", (t - w.secs()).abs() <= frame.max(0.06), json!(r2(t)), json!(r2(w.secs())), format!("{t:.3} s"))
    }
    if let (Some(x), Some(y)) = (vs, as_) {
        say("lengths", (x - y).abs() <= frame.max(0.06), json!({"picture_s": r2(x), "sound_s": r2(y)}), Value::Null, format!("sound is {:+.0} ms longer than the picture", (y - x) * 1e3));
        let st = sound.as_ref().map_or(0.0, |x| x.start.secs());
        say("starts", st.abs() <= APART, json!(r2(st)), json!(0), format!("sound begins {:+.0} ms after the picture", st * 1e3))
    }
    // ---- against what it was to show and to sound
    let mut off: [Option<f64>; 2] = [None, None];
    let mut looked = json!({"pictures": {"decoded": shown.len(), "compared": 0}, "sounds": [], "not": []});
    let mut not = vec![];
    match &want {
        None => not.push("what it was to show and to sound like: neither a job nor a timeline was given".to_string()),
        Some(w) if w.set.is_none() => not.push("how it is coded, its size and its colour tags: a timeline does not say them, a job does".into()),
        _ => {}
    }
    if let Some(w) = want.as_ref().filter(|w| video.is_some() && !w.same_rate(&s.seq)) {
        not.push(format!("its pictures against those of the timeline: it has {} a second, the timeline {}", s.seq.rate, w.seq.rate))
    }
    if let Some(w) = want.as_ref().filter(|w| video.is_some() && w.same_rate(&s.seq)) {
        let pl = places(app, w, &shown, &told(0.75, 0.85, "comparing pictures"))?;
        looked["pictures"]["compared"] = json!(pl.all);
        if pl.at.is_empty() && pl.other.is_empty() {
            not.push("that its pictures are in their places: none that was compared can be told from those beside it".into())
        }
        let list: Vec<i64> = pl.at.iter().map(|x| x.1).collect();
        // the offset that most places have
        let most = list.iter().copied().max_by_key(|k| (list.iter().filter(|x| *x == k).count(), -k.abs())).unwrap_or(0);
        off[0] = (!list.is_empty()).then_some(most as f64 * frame);
        // beside a place where pictures are lost one is the nearest of those that are left: what is told is what most places say
        let shifted: Vec<i64> = list.iter().copied().filter(|k| *k != 0).collect();
        let by = shifted.iter().copied().max_by_key(|k| (shifted.iter().filter(|x| *x == k).count(), -k.abs()));
        let first = pl.at.iter().find(|x| Some(x.1) == by);
        let ok = list.iter().all(|k| *k == 0) && pl.other.is_empty();
        let text = match (first, pl.other.first()) {
            _ if ok => format!("the pictures of the timeline, at {} places; at {} of them they are like none beside them", pl.all, pl.at.len()),
            (_, Some((i, d))) if pl.at.iter().all(|x| x.1 == 0) => format!("{} places show something else, the first at frame {i} (unlike by {d:.3})", pl.other.len()),
            (Some((i, k)), _) => format!("from about frame {i} on the picture is {} frames {}", k.abs(), if *k > 0 { "late" } else { "early" }),
            _ => "other pictures".into(),
        };
        say("content", ok, json!({"places": pl.at.len(), "off_by": most, "other": pl.other.len()}), Value::Null, text)
    }
    // what its sounds were to be, one after another
    let asked: Vec<(String, ProjectRef, SequenceRef)> = match &want {
        Some(w) => heard_of(app, w, &path)?,
        None => vec![],
    };
    let mixed = asked.first().is_none_or(|x| x.0.is_empty());
    if let Some(w) = &want
        && w.set.as_ref().is_some_and(|s| s.kind == Kind::Movie && s.audio_tracks != Streams::Main)
        && heard
    {
        say("streams", sounds == asked.len(), json!(sounds), json!(asked.len()), format!("{sounds} sounds: {}", asked.iter().map(|x| if x.0.is_empty() { "the mix" } else { &x.0 }).collect::<Vec<_>>().join(", ")))
    }
    let mut level = None;
    let one = sound.as_ref().is_some_and(|s| s.channels == 1);
    if sound.is_some() && !hear.is_empty() {
        // a file of one channel is one loudspeaker
        let k = pn_engine::loudness::measure_as(&app.engine.sound.assets, &p0, &q0, s.times(), one, &|x| _ = told(0.85, 0.9, "measuring loudness")(x), &|| (c.cancelled)())?.measure;
        level = Some((k.loudness.integrated, k.true_peak));
        let set = want.as_ref().and_then(|w| w.set.as_ref());
        if let Some(t) = set.and_then(|s| s.loudness_lufs).filter(|_| mixed) {
            let peak = set.map_or(-1.0, |s| s.true_peak);
            let ok = (k.loudness.integrated as f64 - t).abs() <= 1.0 && k.true_peak as f64 <= peak + 0.3;
            say("loudness", ok, json!({"lufs": r3(k.loudness.integrated as f64), "true_peak": r3(k.true_peak as f64)}), json!({"lufs": t, "true_peak": peak}), format!("{:.1} LUFS, {:.1} dBTP", k.loudness.integrated, k.true_peak))
        }
    }
    let (mut same, mut spots, mut unknown) = (vec![], Value::Null, None);
    if let Some(w) = want.as_ref().filter(|_| !hear.is_empty()) {
        for (k, (name, p, q)) in asked.iter().enumerate().take(sounds.min(s.seq.audio.len())) {
            let x = &m.info.audio[k];
            let coded = !["pcm", "alac", "flac"].contains(&x.codec.as_str());
            let set = ExportSettings { sample_rate: x.sample_rate, loudness_lufs: w.set.as_ref().and_then(|s| s.loudness_lufs).filter(|_| name.is_empty()), ..w.set.clone().unwrap_or_default() };
            let go_on = || -> Result<()> { ensure!(!(c.cancelled)(), "cancelled"); Ok(()) };
            let own = match app.engine.exporter.sound_as_written(p, q, w.range, &set, &|_| {}, &go_on) {
                Ok(x) => x,
                Err(e) if (c.cancelled)() => return Err(e),
                // (a unit that is not on this Mac: what the timeline sounds like is not known here)
                Err(e) => {
                    unknown = Some(format!("{e:#}"));
                    break;
                }
            };
            let part = |k: usize| 0.9 + 0.05 * k as f64 / asked.len() as f64;
            let at = |f: i64| q.rate.from_frame(f).to_scale(x.sample_rate as i64);
            // a main output of more than two channels: every one by itself
            let many = w.set.as_ref().map_or(q.main_format, |s| s.heard(q).sound_format());
            let many = Some(many).filter(|f| f.pairs() > 1 && q.main_format == *f && x.channels as usize == f.channels());
            if let Some(f) = many {
                let a = app.engine.sound.assets.get(&m, k as u32, x.sample_rate).context("its sound cannot be opened")?;
                let range = (at(w.range.0), at(w.range.1) - at(w.range.0));
                let begins = x.start.to_scale(x.sample_rate as i64);
                let found = qc_sound::compare_bed(f, &|| own.open(), range, &a, (begins, (x.start + x.duration).to_scale(x.sample_rate as i64)), x.sample_rate, coded, &told(part(k), part(k + 1), "comparing sound"))?;
                let windows = found.iter().map(|s| s.windows).max().unwrap_or(0);
                let silent = found.iter().map(|s| s.silent).min().unwrap_or(0);
                looked["sounds"].as_array_mut().unwrap().push(json!({"sound": if name.is_empty() { "the mix" } else { name }, "channels": x.channels, "each": pn_audio::bed::names(f), "windows": windows, "window_ms": 50, "silent": silent, "every_sample": !coded}));
                if coded {
                    not.push(format!("sound that {} changes by itself: pops below {}, windows that are up to {} dB louder or softer", x.codec, qc_sound::PEAK[1], qc_sound::LEVEL[1]))
                }
                same.extend(found.into_iter().map(|s| (name.clone(), false, s)));
                continue;
            }
            if x.channels > 2 {
                not.push(format!("its channels by themselves: it has {}, what it was to sound like {}; the stereo that is made of them was compared", x.channels, q.main_format.channels()))
            }
            let (fp, fq) = stream(k);
            let file = app.engine.exporter.sound_as_written(&fp, &fq, s.range, &ExportSettings { sample_rate: x.sample_rate, ..Default::default() }, &|_| {}, &go_on)?;
            let (own, file) = (|| own.open(), || file.open());
            let own = Tape { make: &own, from: at(w.range.0), n: at(w.range.1) - at(w.range.0) };
            let file = Tape { make: &file, from: 0, n: (x.start + x.duration).to_scale(x.sample_rate as i64) };
            let one = x.channels == 1;
            let found = qc_sound::compare(&own, &file, x.sample_rate, one, coded, &told(part(k), part(k + 1), "comparing sound"))?;
            looked["sounds"].as_array_mut().unwrap().push(json!({"sound": if name.is_empty() { "the mix" } else { name }, "channels": x.channels, "windows": found.windows, "window_ms": 50, "silent": found.silent, "every_sample": !coded}));
            if coded {
                not.push(format!("sound that {} changes by itself: pops below {}, windows that are up to {} dB louder or softer", x.codec, qc_sound::PEAK[1], qc_sound::LEVEL[1]))
            }
            same.push((name.clone(), one, found))
        }
        if sounds.min(asked.len()) > s.seq.audio.len() {
            not.push(format!("sounds after the first {}", s.seq.audio.len()))
        }
        if sounds > asked.len() {
            not.push(format!("{} more sounds that it has", sounds - asked.len()))
        }
        off[1] = same.iter().find_map(|x| x.2.late);
        if let Some(why) = &unknown {
            not.push(format!("its sound against that of the timeline: {why}"))
        }
        let all: Vec<(&String, bool, &qc_sound::Off)> = same.iter().flat_map(|(n, one, s)| s.off.iter().map(move |o| (n, *one, o))).collect();
        if let Some(why) = unknown {
            say("same_sound", false, Value::Null, json!(0), format!("it cannot be compared with the timeline: {why}"))
        } else if same.iter().any(|x| x.2.windows > 0) {
            let alike = same.iter().filter(|x| x.2.late.is_some()).map(|x| x.2.alike.abs()).fold(1.0, f32::min);
            let windows: usize = same.iter().map(|x| x.2.windows).sum();
            let text = match all.first() {
                Some((n, one, o)) => {
                    let of = if n.is_empty() { String::new() } else { format!("{n}: ") };
                    format!("{of}at {:.2} s {}{}; alike by {alike:.2} as a whole", o.at, o.text(*one), match all.len() { 1 => String::new(), n => format!(", and {} more places", n - 1) })
                }
                None => format!("alike by {alike:.2}, in all of {windows} windows of 50 ms{}", off[1].filter(|l| l.abs() > APART).map_or(String::new(), |l| format!(", {:+.0} ms late", l * 1e3))),
            };
            let list: Vec<Value> = all.iter().take(50).map(|(n, one, o)| {
                let mut o = o.json(*one);
                if !n.is_empty() {
                    o["sound"] = json!(n)
                }
                o
            }).collect();
            say("same_sound", alike > 0.6 && all.is_empty(), json!(all.len()), json!(0), text);
            spots = json!(list)
        }
        let (p, q) = asked.first().map(|x| (x.1.clone(), x.2.clone())).unwrap_or_else(|| (app.project(), w.seq.clone()));
        let t = (w.seq.rate.from_frame(w.range.0), w.seq.rate.from_frame(w.range.1));
        if (!mixed || w.set.as_ref().is_none_or(|s| s.loudness_lufs.is_none())) && let Some((i, _)) = level {
            let k = pn_engine::loudness::measure_as(&app.engine.sound.assets, &p, &q, t, one, &|_| {}, &|| (c.cancelled)())?.measure.loudness.integrated;
            let ok = (i - k).abs() <= 0.5 || i <= -70.0 && k <= -70.0;
            say("loudness", ok, json!({"lufs": r3(i as f64)}), json!({"lufs": r3(k as f64)}), format!("{i:.1} LUFS, the timeline {k:.1}"))
        }
        if let Some(l) = off[1] {
            let d = l - off[0].unwrap_or(0.0);
            say("av_offset", d.abs() <= APART.max(if video.is_some() { frame * 0.5 } else { 0.0 }), json!(r2(d)), json!(0), format!("sound is {:+.0} ms late against the picture", d * 1e3))
        }
    }
    if !not.is_empty() {
        looked["not"] = json!(not)
    }
    if let Some(c) = v.iter_mut().find(|c| c.id == "same_sound") {
        c.places = spots
    }
    // ---- faults of what is seen and heard
    let want_rules = ["black", "flash", "frozen", "levels", "offline", "duplicate", "clipping", "silence", "phase"];
    let mut found = vec![];
    {
        let never = shown.iter().skip(1).all(|x| x.change < lim.still);
        found.extend(scan::seen(&shown, 0, s.fps(), &lim, &|_| never));
        found.extend(scan::repeated(&shown, 0, &lim));
        found.extend(scan::listened(&hear, 0, s.fps(), &lim, heard));
        found.retain(|f| want_rules.contains(&f.rule));
        found = scan::settled(found)
    }
    let mut list = vec![];
    let own: Vec<Fault> = match &want {
        // what the timeline sounds like with the same rules
        Some(w) if found.iter().any(|f| ["clipping", "silence", "phase"].contains(&f.rule)) => {
            let t = Subject { project: app.project(), seq: w.seq.clone(), range: w.range, file: None };
            let l = faults(app, &t, &lim, &["clipping", "silence", "phase"], &|_, _| !(c.cancelled)())?;
            l.into_iter().map(|f| Fault { from: f.from - w.range.0, to: f.to - w.range.0, ..f }).collect()
        }
        _ => vec![],
    };
    for (f, mut o) in found.iter().zip(qc_scan::list(&s, &found).as_array().cloned().unwrap_or_default()) {
        ensure!(!(c.cancelled)(), "cancelled");
        let is = match (&want, f.rule) {
            (Some(w), "black" | "flash" | "frozen" | "levels" | "duplicate") if w.same_rate(&s.seq) => meant(app, w, f, &lim)?,
            (Some(_), _) => own.iter().any(|x| x.rule == f.rule && x.from <= f.to && x.to >= f.from),
            _ => false,
        };
        if is {
            o["meant"] = json!(true);
            o["text"] = json!(format!("{}; the timeline is like that", f.text))
        }
        list.push(o)
    }
    let mut file = file;
    file["container"] = json!(m.info.container);
    if let Some(x) = &video {
        file["video"] = json!({"codec": x.codec, "size": [x.width, x.height], "rate": x.rate.to_string(), "frames": x.frames, "seconds": r2(vs.unwrap_or(0.0))})
    }
    if let Some(x) = &sound {
        file["audio"] = json!({"codec": x.codec, "rate": x.sample_rate, "channels": x.channels, "seconds": r2(as_.unwrap_or(0.0))})
    }
    if let Some((i, t)) = level {
        (file["lufs"], file["true_peak"]) = (json!(r3(i as f64)), json!(r3(t as f64)))
    }
    Ok(report(v, list, file, looked))
}
