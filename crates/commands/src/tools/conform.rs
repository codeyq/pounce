//! Conforming: every event of a timeline is matched with a recording by what is known about both, with a report, by rules that are stated, and
//! by hand where they leave a choice. And the lists that go with it: events without media, the cut against a finished master.
use super::*;
use pn_engine::carry::needs;
use pn_interchange::report::{Kind, Table, col, num};
use pn_interchange::{self as ix, report::lists::source_tc};
use std::collections::BTreeMap;

const FACTS: &[&str] = &["name", "reel", "timecode", "rate", "size", "length"];
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "conform", title: "Conform", zh: "套底", core: false, ro: false, destr: false, idem: true, ops: &["report", "run", "link", "edl", "lock", "conflicts", "resolve", "reconform", "compare"],
            desc: "Matches the events of a timeline with recordings of the project by name, reel, timecode, rate, size and length. op=report: for every event the recordings that fit and which rule chose (reel+timecode+name, then reel+timecode, name+timecode, reel+name, name); two that fit equally well are told apart by rate and size, else the event is ambiguous and nothing is chosen ; run links the events that have one answer, keeping the frames that are shown by timecode (one undoable step) ; link(clip, media, by=timecode|start) by hand ; path writes the report as .csv .html .pdf ; edl(kind=missing|preconformed, path): the events without media, or the cut against a finished master whose timecode is the timeline's ; lock(clips, on=true) settles the recordings of clips: run, link, resolve and reconform leave them ; conflicts(clips?) events that more than one recording fits by the strongest rule, with who fits and which would be taken ; resolve(clips?, prefer?, media?) takes it: by prefer (timecode, rate, size, linked: the one it has, larger, longer, newer, name, in this order when nothing is said; the same whatever order the recordings came in), or media for one event ; reconform(clips?, bin or folder, by) links every event anew with a recording of a bin, or of a folder of a disk (what fits comes into the project) ; compare(path or media, from?, to?, offset?, limit_unlike=0.03) the cut beside a movie of it (an offline reference), frame by frame: where they differ, by which clips, and how many frames a shot was slipped. which=offline (default) | all; require=[facts that have to agree]; bin limits the recordings.",
            schema: || obj(json!({"which": en(&["offline", "all"], "Events."), "require": {"type": "array", "items": {"type": "string", "enum": FACTS}, "description": "Facts that have to agree."}, "bin": st("Only recordings of this bin."), "clip": st("clip id"), "media": st("media id"), "by": en(&["timecode", "start"], "What stays: the timecode that is shown, or the place in the file."), "kind": en(&["missing", "preconformed"], "Which list."), "path": st("File."), "overwrite": boolean("Replace an existing file."), "limit": int("Most rows (default 300)."), "clips": clips_s(), "on": boolean("lock: false unlocks."), "prefer": {"type": "array", "items": {"type": "string", "enum": super::conform_more::PREFER}, "description": "What decides, in this order."}, "folder": st("Folder of a disk."), "from": time_s(), "to": time_s(), "offset": dur_s("Where the movie begins on the timeline, may be negative."), "limit_unlike": super::num("How unlike two pictures are that differ, 0.001 to 1."), "space": st("Output space the timeline is seen in (default: its own)."), "timeline": tl_s()})), run }.into(),
    ]
}
/// What an event says about the recording it wants.
pub(super) struct Want<'a> {
    pub clip: &'a Clip,
    pub media: &'a MediaItem,
    /// Seconds of timecode it shows, when there is one.
    tc: Option<(f64, f64)>,
}
pub(super) fn day(m: &MediaItem, t: Time) -> Option<f64> {
    let r = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate))?;
    // as it is written: two rates that count alike agree
    Some((m.info.start_tc? as f64) / r.nominal() as f64 + t.secs() * r.fps() / r.nominal() as f64)
}
fn stem(s: &str) -> String {
    file_stem(s).to_lowercase()
}
pub(super) fn want<'a>(p: &'a Project, c: &'a Clip) -> Option<Want<'a>> {
    let m = p.media.get(&c.media)?;
    let (a, b) = c.source_range();
    Some(Want { clip: c, media: m, tc: day(m, a).zip(day(m, b)) })
}
/// Which facts agree. Unknown ones agree with nothing.
pub(super) fn facts(w: &Want, m: &MediaItem) -> Vec<&'static str> {
    let mut v = vec![];
    let names = [stem(&w.media.path), stem(&w.media.name), stem(&w.clip.name)];
    let mine = [stem(&m.path), stem(&m.name)];
    if names.iter().any(|n| !n.is_empty() && mine.contains(n)) {
        v.push("name");
    }
    let reel = |m: &MediaItem| m.field("reel").to_lowercase();
    if !reel(m).is_empty() && reel(m) == reel(w.media) {
        v.push("reel");
    }
    let frame = m.info.video.first().map_or(0.04, |v| v.rate.frame_dur().secs());
    if let (Some((a, b)), Some(s), Some(e)) = (w.tc, day(m, Time::ZERO), day(m, needs::length(m))) {
        if a >= s - frame * 0.5 && b <= e + frame * 1.5 {
            v.push("timecode");
        }
    }
    let rate = |m: &MediaItem| m.info.video.first().map(|v| v.rate);
    if rate(m).is_some() && rate(m) == rate(w.media) {
        v.push("rate");
    }
    let size = |m: &MediaItem| m.info.video.first().map(|v| (v.width, v.height));
    if size(m).is_some() && size(m) == size(w.media) {
        v.push("size");
    }
    let (_, used) = w.clip.source_range();
    if needs::length(m).0 > 0 && used <= needs::length(m) + Time::from_secs(frame) {
        v.push("length");
    }
    v
}
pub(super) const RULES: &[&[&str]] = &[&["reel", "timecode", "name"], &["reel", "timecode"], &["name", "timecode"], &["reel", "name", "length"], &["name", "length"]];
pub(super) enum Answer {
    Found(Id, &'static [&'static str]),
    /// The rule that left a choice, and what it left.
    Several(&'static [&'static str], Vec<Id>),
    Nothing,
}
pub(super) fn answer(w: &Want, pool: &[&MediaItem], require: &[String]) -> Answer {
    let all: Vec<(Id, Vec<&str>)> = pool.iter().map(|m| (m.id, facts(w, m))).filter(|(_, f)| require.iter().all(|r| f.contains(&r.as_str()))).collect();
    for rule in RULES {
        let hit: Vec<&(Id, Vec<&str>)> = all.iter().filter(|(_, f)| rule.iter().all(|r| f.contains(r))).collect();
        if hit.is_empty() {
            continue;
        }
        if let [one] = hit[..] {
            return Answer::Found(one.0, rule);
        }
        // told apart by what they look like
        let score = |f: &Vec<&str>| ["rate", "size", "timecode", "length"].iter().filter(|x| f.contains(*x)).count();
        let best = hit.iter().map(|h| score(&h.1)).max().unwrap_or(0);
        let top: Vec<Id> = hit.iter().filter(|h| score(&h.1) == best).map(|h| h.0).collect();
        return if let [one] = top[..] { Answer::Found(one, rule) } else { Answer::Several(rule, top) };
    }
    Answer::Nothing
}
pub(super) fn pool<'a>(p: &'a Project, a: &Args, w: &Want) -> Result<Vec<&'a MediaItem>> {
    let bin = a.get("bin").map(|v| media::bin_of(p, v)).transpose()?;
    let gone = p.trashed_bins();
    let inside = |mut b: Id| {
        let Some(want) = bin else { return true };
        for _ in 0..=p.bins.len() {
            if b == want {
                return true;
            }
            b = p.bins.iter().find(|x| x.id == b).map_or(0, |x| x.parent);
        }
        false
    };
    let video = w.media.info.has_video();
    Ok(p.media.values().map(|m| &**m).filter(|m| m.id != w.media.id && !m.offline && !gone.contains(&m.bin) && inside(m.bin) && (!video || m.info.has_video()) && m.path != w.media.path).collect())
}
/// How a clip reads its recording goes on only with one that is of the same kind; that it does not is said.
pub(super) fn read_on(c: &mut Clip, from: &MediaItem, to: &MediaItem) {
    let left = c.input.onto(from, to);
    if left != c.input {
        crate::value::warn(format!("{} was read in its own way ({}), which was said of '{}': '{}' is read as it says itself", cid(c.id), crate::words::reading(&c.input), from.name, to.name));
        c.input = left
    }
}
/// Links a clip with another recording; what is shown stays by timecode where both have one.
pub(super) fn relink(c: &mut Clip, from: &MediaItem, to: &MediaItem, by_tc: bool) -> Result<()> {
    let shift = match (by_tc, day(from, Time::ZERO), day(to, Time::ZERO)) {
        (true, Some(x), Some(y)) => {
            let r = to.info.tc_rate.or(to.info.video.first().map(|v| v.rate)).unwrap_or_default();
            // whole frames of the recording
            r.from_frame(((x - y) * r.nominal() as f64).round() as i64)
        }
        _ => Time::ZERO,
    };
    ensure!(c.src_in + shift >= Time::ZERO, "{} begins after what {} shows", to.name, c.name);
    c.src_in += shift;
    c.remap.iter_mut().for_each(|p| p.src += shift);
    c.media = to.id;
    read_on(c, from, to);
    let end = needs::length(to);
    let frame = to.info.video.first().map_or(Time::ZERO, |v| v.rate.frame_dur());
    ensure!(end.0 <= 0 || c.source_range().1 <= end + frame * 2, "{} ends before what {} shows", to.name, c.name);
    Ok(())
}
fn rows(p: &Project, s: &Sequence, a: &Args) -> Result<Vec<(Id, Id, Answer, Vec<&'static str>)>> {
    let all = a.str("which") == Some("all");
    let require = a.strings("require");
    let mut out = vec![];
    for t in s.video.iter().chain(&s.audio) {
        for c in t.clips.iter().filter(|c| c.kind == ClipKind::Media) {
            let Some(w) = want(p, c) else { continue };
            if c.conform_lock || !all && !w.media.offline {
                continue;
            }
            let pool = pool(p, a, &w)?;
            let x = answer(&w, &pool, &require);
            let f = match &x {
                Answer::Found(id, _) => p.media.get(id).map(|m| facts(&w, m)).unwrap_or_default(),
                _ => vec![],
            };
            out.push((t.id, c.id, x, f));
        }
    }
    Ok(out)
}
fn table(p: &Project, s: &Sequence, rows: &[(Id, Id, Answer, Vec<&'static str>)]) -> Table {
    let mut t = Table { title: format!("{} · Conform", s.name), ..Default::default() };
    t.columns = vec![num("n", "#", "编号", 4), col("clip", "Clip", "片段", 9), col("track", "Track", "轨道", 5), num("rec_in", "Record In", "录制入点", 11), col("name", "Name", "名称", 16), col("reel", "Reel", "卷号", 8), num("src_in", "Source In", "源入点", 11), num("src_out", "Source Out", "源出点", 11), col("status", "Status", "状态", 9), col("match", "Recording", "素材", 18), col("rule", "Rule", "规则", 20), col("facts", "Agrees", "一致", 24)];
    for (i, (tr, id, x, f)) in rows.iter().enumerate() {
        let Some(c) = s.clip(*id) else { continue };
        let m = p.media.get(&c.media);
        let (a, b) = c.source_range();
        let name = |id: &Id| p.media.get(id).map_or(String::new(), |m| format!("{} ({})", m.name, mid(m.id)));
        let (status, which, rule) = match x {
            Answer::Found(m, r) => ("matched", name(m), r.join("+")),
            Answer::Several(r, v) => ("ambiguous", v.iter().map(name).collect::<Vec<_>>().join(", "), r.join("+")),
            Answer::Nothing => ("missing", String::new(), String::new()),
        };
        let fr = s.rate.to_frame_round(c.start);
        t.rows.push(vec![
            (i + 1).to_string(),
            cid(*id),
            s.track_label(*tr),
            s.rate.timecode(fr + s.rate.to_frame_round(s.start_tc), s.drop_frame),
            c.name.clone(),
            m.map_or(String::new(), |m| m.field("reel").to_string()),
            m.filter(|m| m.info.start_tc.is_some()).map_or(String::new(), |m| source_tc(m, a)),
            m.filter(|m| m.info.start_tc.is_some()).map_or(String::new(), |m| source_tc(m, b)),
            status.into(),
            which,
            rule,
            f.join(" "),
        ]);
    }
    t
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let s = app.seq(a)?;
    // also where no event asks for it
    a.get("bin").map(|v| media::bin_of(&p, v)).transpose()?;
    let count = |r: &[(Id, Id, Answer, Vec<&str>)]| {
        let n = |f: fn(&Answer) -> bool| r.iter().filter(|x| f(&x.2)).count();
        json!({"events": r.len(), "matched": n(|x| matches!(x, Answer::Found(..))), "ambiguous": n(|x| matches!(x, Answer::Several(..))), "missing": n(|x| matches!(x, Answer::Nothing))})
    };
    Ok(match a.op() {
        "report" => {
            let r = rows(&p, &s, a)?;
            let t = table(&p, &s, &r);
            let mut o = count(&r);
            if a.get("path").is_some() {
                o["path"] = json!(save(app, a, &t)?);
            }
            let k = a.i64("limit").unwrap_or(300) as usize;
            o["rows"] = t.rows.iter().take(k).map(|r| t.columns.iter().zip(r).filter(|(_, x)| !x.is_empty()).map(|(c, x)| (c.id.to_string(), json!(x))).collect::<serde_json::Map<_, _>>()).collect::<Vec<_>>().into();
            o
        }
        "run" => {
            let r = rows(&p, &s, a)?;
            let links: BTreeMap<Id, Id> = r.iter().filter_map(|x| if let Answer::Found(m, _) = x.2 { Some((x.1, m)) } else { None }).collect();
            let mut failed = vec![];
            let mut linked = 0;
            let mut o = count(&r);
            if !links.is_empty() {
                let (_, info) = app.mutate(a, "Conform", |q| {
                    for (clip, m) in &links {
                        let (from, to) = (p.media[&p.seq(s.id).and_then(|s| s.clip(*clip)).context("the clip is gone")?.media].clone(), p.media[m].clone());
                        let mut n = Clip::clone(q.clip_mut(s.id, *clip)?);
                        match relink(&mut n, &from, &to, true) {
                            Ok(()) => {
                                *q.clip_mut(s.id, *clip)? = n;
                                linked += 1;
                            }
                            Err(e) => failed.push(json!({"clip": cid(*clip), "error": format!("{e:#}")})),
                        }
                    }
                    pn_model::edit::settle_sequence(q, s.id);
                    Ok(())
                })?;
                o = with(info, o);
            }
            o["linked"] = json!(linked);
            o["failed"] = json!(failed);
            o
        }
        "link" => {
            let (clip, m) = (a.id("clip")?, a.id("media")?);
            let x = s.clip(clip).cloned().with_context(|| format!("no clip:{clip}"))?;
            ensure!(x.kind == ClipKind::Media, "{} is no recording", x.name);
            ensure!(!x.conform_lock, "{} is locked: conform op=lock with on=false lets it go", cid(clip));
            let to = p.media.get(&m).cloned().with_context(|| format!("no media:{m}"))?;
            let from = p.media.get(&x.media).cloned().with_context(|| format!("no media:{}", x.media))?;
            let by_tc = a.str("by") != Some("start");
            let (_, info) = app.mutate(a, "Link event", |q| {
                let mut n = Clip::clone(&x);
                relink(&mut n, &from, &to, by_tc)?;
                *q.clip_mut(s.id, clip)? = n;
                pn_model::edit::settle_sequence(q, s.id);
                Ok(())
            })?;
            info
        }
        "edl" => edl(app, a, &p, &s)?,
        _ => return super::conform_more::run(app, c, a),
    }
    .into())
}
fn save(app: &App, a: &Args, t: &Table) -> Result<std::path::PathBuf> {
    let path = abs_path(a.need("path")?);
    let kind = Kind::of(&file_ext(&path.to_string_lossy())).context("the report is .csv, .tsv, .json, .html or .pdf")?;
    crate::files::put(app, a, &path, &t.write(kind, false, Default::default())?)?;
    Ok(path)
}
/// Lists of other shapes of the cut.
fn edl(app: &App, a: &Args, p: &Project, s: &Sequence) -> Result<Value> {
    let kind = a.need("kind")?;
    let path = crate::files::target(a, crate::files::EDL)?;
    let mut q = p.clone();
    let n;
    let t = q.seq_mut(s.id)?;
    if kind == "missing" {
        let gone = |c: &Clip| c.kind == ClipKind::Media && p.media.get(&c.media).is_none_or(|m| m.offline);
        for t in t.tracks_mut() {
            let t = Arc::make_mut(t);
            t.clips.retain(|c| gone(c));
            // a dissolve needs both sides
            for c in &mut t.clips {
                let c = Arc::make_mut(c);
                (c.head, c.tail) = (None, None);
            }
        }
        n = t.tracks().map(|t| t.clips.len()).sum::<usize>();
        ensure!(n > 0, "no event of {} is without media", s.name);
    } else {
        // one recording: the finished master, whose timecode is the timeline's
        let reel = "MASTER".to_string();
        let dur = s.duration();
        let (rate, start) = (s.rate, s.start_tc);
        let mut info = MediaInfo { duration: dur, start_tc: Some(rate.to_frame_round(start)), tc_rate: Some(rate), drop_frame: s.drop_frame, reel, ..Default::default() };
        info.video.push(VideoStream { rate, width: s.width, height: s.height, frames: s.frame_count(), duration: dur, ..Default::default() });
        for t in t.tracks_mut() {
            let t = Arc::make_mut(t);
            // the master is one picture: the uppermost cuts count
            for c in &mut t.clips {
                let c = Arc::make_mut(c);
                *c = Clip { id: c.id, kind: ClipKind::Media, name: c.name.clone(), start: c.start, dur: c.dur, src_in: c.start, note: c.note.clone(), ..Default::default() };
            }
        }
        t.audio.clear();
        t.subs.clear();
        let flat = flatten(&t.video);
        n = flat.clips.len();
        ensure!(n > 0, "{} has no picture", s.name);
        t.video = vec![Arc::new(flat)];
        let id = q.add_media(MediaItem { name: "MASTER".into(), info, ..Default::default() });
        for c in &mut Arc::make_mut(&mut q.seq_mut(s.id)?.video[0]).clips {
            Arc::make_mut(c).media = id;
        }
    }
    let o = ix::ExportOptions { name: file_stem(&path.to_string_lossy()).into(), ..Default::default() };
    let (files, notes) = ix::export(&q, s.id, ix::Format::Edl, &o)?;
    let dir = path.parent().context("no folder")?;
    let made: Vec<_> = files.iter().map(|(name, _)| if files.len() == 1 { path.clone() } else { dir.join(name) }).collect();
    // all of them or none
    for to in &made {
        crate::files::allowed(app, to, a.bool("overwrite") == Some(true))?
    }
    for (to, (_, b)) in made.iter().zip(&files) {
        crate::files::put(app, a, to, b)?;
    }
    Ok(json!({"files": made, "events": n, "notes": notes.iter().map(|n| n.to_string()).collect::<Vec<_>>()}))
}
/// The cut as it is seen: what lies above wins.
fn flatten(tracks: &[TrackRef]) -> Track {
    let mut cuts: Vec<Time> = tracks.iter().flat_map(|t| &t.clips).flat_map(|c| [c.start, c.end()]).collect();
    cuts.sort();
    cuts.dedup();
    let mut out: Vec<Clip> = vec![];
    for w in cuts.windows(2) {
        let Some(c) = tracks.iter().rev().filter(|t| !t.muted).find_map(|t| t.at(w[0]).map(|x| x.1.clone())) else { continue };
        match out.last_mut().filter(|l| l.id == c.id && l.end() == w[0]) {
            Some(l) => l.dur = w[1] - l.start,
            None => out.push(Clip { start: w[0], dur: w[1] - w[0], src_in: w[0], ..Clip::clone(&c) }),
        }
    }
    Track { id: tracks.first().map_or(1, |t| t.id), clips: out.into_iter().map(Arc::new).collect(), ..Default::default() }
}
