//! More of conforming: events for which several recordings fit (conflicts), and how they are decided, the same whatever the order in which recordings came;
//! events whose recording is settled (the lock); events that take their recording from a bin or from a folder of a disk; and the cut against a movie of it.
use super::conform::{Answer, RULES, Want, answer, facts, pool, relink, want};
use super::*;
use crate::scan::{self, Look};
use pn_engine::carry::needs;
use std::collections::{BTreeMap, HashSet};

/// What decides between recordings that fit equally well, in this order when nothing is said.
pub(super) const PREFER: &[&str] = &["timecode", "rate", "size", "linked", "larger", "longer", "newer", "name"];
/// Files of a folder that are looked at, at most.
const FILES: usize = 20_000;

/// Picture and sound clips of recordings, those that were asked for; what is locked is told apart.
fn events(app: &App, a: &Args, s: &Sequence) -> Result<(Vec<Id>, Vec<Id>)> {
    let asked: Option<Vec<Id>> = if a.get("clips").is_some() { Some(a.need_clips("clips", app, s)?) } else { None };
    let all = s.video.iter().chain(&s.audio).flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Media && asked.as_ref().is_none_or(|v| v.contains(&c.id)));
    let (locked, open): (Vec<&ClipRef>, Vec<&ClipRef>) = all.partition(|c| c.conform_lock);
    Ok((open.iter().map(|c| c.id).collect(), locked.iter().map(|c| c.id).collect()))
}
/// Of recordings that fit equally well the one that is taken, and what decided: an order that does not depend on when they came into the project.
fn decided<'a>(w: &Want, of: &[&'a MediaItem], prefer: &[String]) -> Option<(&'a MediaItem, &'static str)> {
    let px = |m: &MediaItem| m.info.video.first().map_or(0, |v| v.width as u64 * v.height as u64);
    let file = |m: &MediaItem| std::fs::metadata(&m.path).and_then(|f| f.modified()).ok();
    let order: Vec<&'static str> = if prefer.is_empty() { PREFER.to_vec() } else { PREFER.iter().copied().filter(|p| prefer.iter().any(|x| x == p)).collect::<Vec<_>>() };
    // as they were asked for
    let order: Vec<&'static str> = if prefer.is_empty() { order } else { prefer.iter().filter_map(|x| order.iter().copied().find(|o| o == x)).collect() };
    let mut left: Vec<&MediaItem> = of.to_vec();
    for how in order {
        if left.len() < 2 {
            break;
        }
        let keep: Vec<&MediaItem> = match how {
            "timecode" | "rate" | "size" => {
                let v: Vec<&MediaItem> = left.iter().copied().filter(|m| facts(w, m).contains(&how)).collect();
                if v.is_empty() { left.clone() } else { v }
            }
            // the one that it has, where that is there
            "linked" => {
                let v: Vec<&MediaItem> = left.iter().copied().filter(|m| m.id == w.media.id).collect();
                if v.is_empty() { left.clone() } else { v }
            }
            "larger" => {
                let top = left.iter().map(|m| px(m)).max().unwrap_or(0);
                left.iter().copied().filter(|m| px(m) == top).collect()
            }
            "longer" => {
                let top = left.iter().map(|m| needs::length(m)).max().unwrap_or_default();
                left.iter().copied().filter(|m| needs::length(m) == top).collect()
            }
            "newer" => {
                let top = left.iter().map(|m| file(m)).max().flatten();
                left.iter().copied().filter(|m| file(m) == top).collect()
            }
            _ => {
                let first = left.iter().map(|m| (sys::nfc(&m.name).to_lowercase(), sys::nfc(&m.path))).min();
                left.iter().copied().filter(|m| Some((sys::nfc(&m.name).to_lowercase(), sys::nfc(&m.path))) == first).collect()
            }
        };
        if keep.len() == 1 {
            return Some((keep[0], how));
        }
        left = keep;
    }
    if let [one] = left[..] { Some((one, "the only one")) } else { None }
}
/// An event with every recording of the project that fits it as well as any other, its own included.
struct Fit<'a> {
    clip: Id,
    rule: &'static [&'static str],
    of: Vec<&'a MediaItem>,
    /// The one it has is among them.
    own: bool,
}
/// Events for which more than one recording fits by the strongest rule that any of them keeps (their own, where it is there, keeps every one that can be kept).
fn conflicts<'a>(p: &'a Project, s: &'a Sequence, a: &Args, ids: &[Id]) -> Result<Vec<(Fit<'a>, Want<'a>)>> {
    let require = a.strings("require");
    let mut out = vec![];
    for id in ids {
        let Some(c) = s.clip(*id) else { continue };
        let Some(w) = want(p, c) else { continue };
        let others = pool(p, a, &w)?;
        // what the event has stands among the others, as they do
        let mine = (!w.media.offline).then_some(w.media);
        let all: Vec<&MediaItem> = others.into_iter().chain(mine).collect();
        let fits = |m: &MediaItem, rule: &[&str]| {
            let f = facts(&w, m);
            rule.iter().all(|r| f.contains(r)) && require.iter().all(|r| f.contains(&r.as_str()))
        };
        let Some((rule, of)) = RULES.iter().find_map(|r| {
            let v: Vec<&MediaItem> = all.iter().copied().filter(|m| fits(m, r)).collect();
            (!v.is_empty()).then_some((*r, v))
        }) else {
            continue;
        };
        let own = mine.is_some_and(|m| of.iter().any(|x| x.id == m.id));
        if of.len() > 1 {
            out.push((Fit { clip: *id, rule, of, own }, w));
        }
    }
    Ok(out)
}
fn row(app: &App, s: &Sequence, f: &Fit, w: &Want, prefer: &[String], linked: Option<Id>) -> Value {
    let d = decided(w, &f.of, prefer);
    let mut of: Vec<&&MediaItem> = f.of.iter().collect();
    of.sort_by_key(|m| (sys::nfc(&m.name).to_lowercase(), sys::nfc(&m.path)));
    let c = s.clip(f.clip);
    let _ = app;
    json!({
        "clip": cid(f.clip), "name": c.map_or("", |c| c.name.as_str()), "at": c.map_or(Value::Null, |c| time_json(s, c.start)), "rule": f.rule.join("+"), "has": mid(w.media.id), "its_own_fits": f.own,
        "fit": of.iter().map(|m| json!({"media": mid(m.id), "name": m.name, "agrees": facts(w, m)})).collect::<Vec<_>>(),
        "decided": d.map(|x| json!({"media": mid(x.0.id), "by": x.1})), "linked": linked.map(mid),
    })
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let s = app.seq(a)?;
    let p = app.project();
    a.get("bin").map(|v| media::bin_of(&p, v)).transpose()?;
    match a.op() {
        "lock" => {
            let on = a.bool("on").unwrap_or(true);
            let ids: Vec<Id> = a.need_clips("clips", app, &s)?.into_iter().filter(|i| s.clip(*i).is_some_and(|c| c.kind == ClipKind::Media)).collect();
            ensure!(!ids.is_empty(), "no clip of a recording was given");
            let (n, info) = app.mutate(a, if on { "Lock conform" } else { "Unlock conform" }, |q| {
                let mut n = 0;
                for id in &ids {
                    let c = q.clip_mut(s.id, *id)?;
                    n += (c.conform_lock != on) as usize;
                    c.conform_lock = on;
                }
                Ok(n)
            })?;
            Ok(with(info, json!({"clips": ids.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "on": on, "changed": n})).into())
        }
        "conflicts" | "resolve" => {
            let prefer = a.strings("prefer");
            for x in &prefer {
                ensure!(PREFER.contains(&x.as_str()), "prefer: there is no '{x}'; it is {}", PREFER.join(", "));
            }
            let (ids, locked) = events(app, a, &s)?;
            let v = conflicts(&p, &s, a, &ids)?;
            let lock: Vec<Value> = locked.iter().map(|i| json!(cid(*i))).collect();
            if a.op() == "conflicts" {
                let rows: Vec<Value> = v.iter().map(|(f, w)| row(app, &s, f, w, &prefer, None)).collect();
                return Ok(json!({"conflicts": rows.len(), "rows": rows, "locked": lock}).into());
            }
            // by hand for one event, or by what is preferred for all
            let chosen = a.get("media").map(|_| a.id("media")).transpose()?;
            if let Some(m) = chosen {
                ensure!(v.len() == 1, "media decides one event: {} are in conflict, say which with clips", v.len());
                ensure!(v[0].0.of.iter().any(|x| x.id == m), "media:{m} does not fit {} as well as the others: {}", cid(v[0].0.clip), v[0].0.of.iter().map(|m| format!("{} ({})", m.name, mid(m.id))).collect::<Vec<_>>().join(", "));
            }
            let mut links: Vec<(Id, Id)> = vec![];
            let mut undecided = vec![];
            for (f, w) in &v {
                match chosen.or_else(|| decided(w, &f.of, &prefer).map(|d| d.0.id)) {
                    Some(m) => links.push((f.clip, m)),
                    None => undecided.push(json!(cid(f.clip))),
                }
            }
            let rows: Vec<Value> = v.iter().map(|(f, w)| row(app, &s, f, w, &prefer, links.iter().find(|l| l.0 == f.clip).map(|l| l.1))).collect();
            let links: Vec<(Id, Id)> = links.into_iter().filter(|(c, m)| s.clip(*c).is_some_and(|c| c.media != *m)).collect();
            let mut o = json!({"conflicts": rows.len(), "rows": rows, "undecided": undecided, "locked": lock, "linked": 0});
            if !links.is_empty() {
                let (failed, info) = link_all(app, a, &p, &s, &links, &[], "Resolve conflicts")?;
                o["linked"] = json!(links.len() - failed.len());
                o["failed"] = json!(failed);
                o = with(info, o);
            }
            Ok(o.into())
        }
        "reconform" => reconform(app, c, a, &p, &s),
        _ => compare(app, c, a, &p, &s),
    }
}
/// Links clips with recordings; those of `new` come into the project with it.
fn link_all(app: &App, a: &Args, p: &ProjectRef, s: &Sequence, links: &[(Id, Id)], new: &[MediaItem], label: &str) -> Result<(Vec<Value>, Value)> {
    let mut failed = vec![];
    let by_tc = a.str("by") != Some("start");
    let (_, info) = app.mutate(a, label, |q| {
        let mut ids: BTreeMap<Id, Id> = BTreeMap::new();
        for m in new {
            let mut x = m.clone();
            let was = x.id;
            (x.id, x.bin) = (0, 0);
            let id = q.add_media(x);
            ids.insert(was, id);
        }
        for (clip, m) in links {
            let m = ids.get(m).copied().unwrap_or(*m);
            let of = s.clip(*clip).context("the clip is gone")?.media;
            let from = p.media.get(&of).cloned().context("its recording is gone")?;
            let to = q.media.get(&m).cloned().context("the recording is gone")?;
            let mut n = Clip::clone(q.clip_mut(s.id, *clip)?);
            match relink(&mut n, &from, &to, by_tc) {
                Ok(()) => *q.clip_mut(s.id, *clip)? = n,
                Err(e) => failed.push(json!({"clip": cid(*clip), "error": format!("{e:#}")})),
            }
        }
        // (what nobody was linked with does not come)
        let used: HashSet<Id> = q.seq(s.id).into_iter().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).map(|c| c.media).collect();
        let idle: Vec<Id> = ids.values().copied().filter(|i| !used.contains(i)).collect();
        idle.iter().for_each(|i| {
            q.media.remove(i);
        });
        pn_model::edit::settle_sequence(q, s.id);
        Ok(())
    })?;
    Ok((failed, info))
}
/// Every event anew: from the recordings of a bin, or from what lies in a folder. The same rules as a conform; what is locked stays.
fn reconform(app: &App, c: &Ctx, a: &Args, p: &ProjectRef, s: &Sequence) -> Result<Out> {
    let folder = a.str("folder");
    ensure!(folder.is_some() != a.get("bin").is_some(), "reconform takes its recordings from a bin or from a folder: give one of them");
    let (ids, locked) = events(app, a, s)?;
    let require = a.strings("require");
    let mut found: Vec<MediaItem> = vec![];
    let mut missed = vec![];
    let mut looked = 0;
    if let Some(d) = folder {
        ensure!(abs_path(d).is_dir(), "{d} is no folder");
        // only what is called like a recording that an event wants, or may be one by its reel and timecode
        let (files, gone) = pn_engine::import::expand_all(&[d.to_string()], &|| (c.cancelled)());
        ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
        ensure!(files.len() <= FILES, "{} files lie in {d}, at most {FILES} are looked at: name a folder inside of it", files.len());
        missed = gone.iter().map(|m| json!({"file": m.0, "why": m.1})).collect();
        let here: HashSet<&str> = p.media.values().filter(|m| !m.offline).map(|m| m.path.as_str()).collect();
        for (i, f) in files.iter().enumerate() {
            ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
            (c.progress)(i as f64 / files.len().max(1) as f64, "looking at files");
            let path = f.to_string_lossy();
            looked += 1;
            if here.contains(&*path) {
                // it is in the project: that one is meant
                continue;
            }
            match pn_engine::import::item(f) {
                Ok(mut m) => {
                    // a number that no recording of the project has
                    m.id = Id::MAX - 1 - found.len() as Id;
                    found.push(m)
                }
                Err(e) => missed.push(json!({"file": path, "why": format!("{e:#}")})),
            }
        }
    }
    let dir = folder.map(abs_path);
    let mut links = vec![];
    let mut rows = vec![];
    for id in &ids {
        let Some(k) = s.clip(*id) else { continue };
        let Some(w) = want(p, k) else { continue };
        let video = w.media.info.has_video();
        let of: Vec<&MediaItem> = match &dir {
            None => pool(p, a, &w)?.into_iter().chain((!w.media.offline && in_bin(p, a, w.media)?).then_some(w.media)).collect(),
            Some(d) => {
                let inside = |m: &MediaItem| std::path::Path::new(&m.path).starts_with(d) && !m.offline;
                found.iter().chain(p.media.values().map(|m| &**m).filter(|m| inside(m))).filter(|m| !video || m.info.has_video()).collect()
            }
        };
        let name = |m: Id| found.iter().find(|x| x.id == m).map(|x| json!({"file": x.path, "name": x.name})).unwrap_or_else(|| json!({"media": mid(m), "name": p.media.get(&m).map(|x| x.name.clone())}));
        let mut r = json!({"clip": cid(*id), "name": k.name});
        match answer(&w, &of, &require) {
            Answer::Found(m, rule) if m == k.media => r["state"] = json!(format!("as it was ({})", rule.join("+"))),
            Answer::Found(m, rule) => {
                links.push((*id, m));
                (r["state"], r["rule"], r["with"]) = (json!("linked"), json!(rule.join("+")), name(m));
            }
            Answer::Several(rule, v) => {
                let list: Vec<&MediaItem> = of.iter().copied().filter(|m| v.contains(&m.id)).collect();
                match decided(&w, &list, &[]) {
                    Some((m, by)) if m.id == k.media => r["state"] = json!(format!("as it was (decided by {by})")),
                    Some((m, by)) => {
                        links.push((*id, m.id));
                        (r["state"], r["rule"], r["decided_by"], r["with"]) = (json!("linked"), json!(rule.join("+")), json!(by), name(m.id));
                    }
                    None => (r["state"], r["fit"]) = (json!("undecided"), json!(v.iter().map(|m| name(*m)).collect::<Vec<_>>())),
                }
            }
            Answer::Nothing => r["state"] = json!("nothing fits"),
        }
        rows.push(r)
    }
    let mut o = json!({"rows": rows, "locked": locked.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "linked": 0});
    if folder.is_some() {
        (o["files_looked_at"], o["not_read"]) = (json!(looked), json!(missed));
    }
    if !links.is_empty() {
        let new: Vec<MediaItem> = found.iter().filter(|m| links.iter().any(|l| l.1 == m.id)).cloned().collect();
        let (failed, info) = link_all(app, a, p, s, &links, &new, "Reconform")?;
        (o["linked"], o["failed"]) = (json!(links.len() - failed.len()), json!(failed));
        o = with(info, o);
    }
    Ok(o.into())
}
fn in_bin(p: &Project, a: &Args, m: &MediaItem) -> Result<bool> {
    let want = match a.get("bin") {
        Some(v) => media::bin_of(p, v)?,
        None => return Ok(true),
    };
    let mut b = m.bin;
    for _ in 0..=p.bins.len() {
        if b == want {
            return Ok(true);
        }
        b = p.bins.iter().find(|x| x.id == b).map_or(0, |x| x.parent);
    }
    Ok(false)
}

// ------------------------------------------------------------------ the cut against a movie of it
/// A stretch of the cut that is not what the movie shows.
#[derive(Debug, PartialEq)]
pub(super) struct Differs {
    pub from: i64,
    pub to: i64,
    /// Mean difference of its pictures, 0 to 1.
    pub by: f32,
    /// Frames by which the movie is later (or earlier) there and the same.
    pub slipped: Option<i64>,
}
/// Pictures of the cut beside those of the movie, frame by frame. `limit`: how unlike two pictures are that are not the same.
pub(super) fn differences(cut: &[Look], movie: &[Look], limit: f32, reach: usize) -> Vec<Differs> {
    let n = cut.len().max(movie.len());
    let off = |i: usize, k: i64| -> Option<f32> {
        let j = usize::try_from(i as i64 + k).ok()?;
        Some(scan::unlike(cut.get(i)?, movie.get(j)?))
    };
    let bad = |i: usize| off(i, 0).is_none_or(|d| d > limit);
    let mut out: Vec<Differs> = vec![];
    let mut i = 0;
    while i < n {
        if !bad(i) {
            i += 1;
            continue;
        }
        let from = i;
        // a frame that happens to be alike does not end it
        let mut last = i;
        while i < n && i <= last + 2 {
            if bad(i) {
                last = i
            }
            i += 1;
        }
        i = last + 1;
        // a stretch may hold several shots, each slipped by its own: it is cut where the shift changes
        let same = |a: usize, b: usize, k: i64| (a..b).all(|x| off(x, k).is_some_and(|d| d <= limit));
        let shift = |a: usize, b: usize| -> Option<i64> { (1..=reach as i64).flat_map(|k| [k, -k]).find(|k| same(a, b, *k)) };
        let mut a = from;
        while a < i {
            let k = (1..=reach as i64).flat_map(|k| [k, -k]).map(|k| (k, (a..i).take_while(|x| off(*x, k).is_some_and(|d| d <= limit)).count())).max_by_key(|x| x.1).filter(|x| x.1 >= 4.min(i - a));
            let b = match k {
                Some((_, len)) => a + len,
                None => (a + 1..i).find(|x| (1..=reach as i64).flat_map(|k| [k, -k]).any(|k| same(*x, (*x + 4).min(i), k) && i - *x >= 4)).unwrap_or(i),
            };
            let by = (a..b).map(|x| off(x, 0).unwrap_or(1.0)).sum::<f32>() / (b - a) as f32;
            out.push(Differs { from: a as i64, to: b as i64, by, slipped: if k.is_some() { shift(a, b) } else { None } });
            a = b;
        }
    }
    out
}
fn compare(app: &App, c: &Ctx, a: &Args, p: &ProjectRef, s: &SequenceRef) -> Result<Out> {
    let limit = a.f64("limit_unlike").unwrap_or(0.03) as f32;
    let (from, to) = crate::there::range(app, a, s)?;
    let path = match (a.str("path"), a.get("media")) {
        (Some(f), None) => abs_path(f),
        (None, Some(_)) => {
            let id = a.id("media")?;
            std::path::PathBuf::from(&p.media.get(&id).with_context(|| format!("no media:{id}"))?.path)
        }
        _ => bail!("compare needs the movie: path, or media"),
    };
    ensure!(path.is_file(), "{} is not there", path.display());
    let (m, fp, fs) = scan::file(app, &path).with_context(|| format!("{} cannot be read", path.display()))?;
    let v = m.info.video.first().with_context(|| format!("{} has no picture", path.display()))?;
    ensure!(v.rate == s.rate, "the movie has {} frames a second, the timeline {}: frames cannot be laid beside each other", v.rate, s.rate);
    let f = |t: Option<Time>, d: i64| t.map_or(d, |t| s.rate.to_frame_round(t)).clamp(0, s.frame_count());
    let (from, to) = (f(from, 0), f(to, s.frame_count()));
    ensure!(to > from, "nothing to compare: the range is empty");
    // by their timecodes where both have one, else from the beginning of both; or as it is said
    let tc = m.info.start_tc.filter(|_| s.start_tc != Time::ZERO).map(|t| t - s.rate.to_frame_round(s.start_tc));
    let offset = match a.get("offset") {
        Some(_) => s.rate.to_frame_round(a.dur("offset", s.rate)?.unwrap_or_default()),
        None => tc.unwrap_or(0),
    };
    let n = fs.frame_count();
    // frame f of the cut is frame f - offset of the movie
    let (lo, hi) = ((from - offset).clamp(0, n), (to - offset).clamp(0, n));
    ensure!(hi > lo, "the movie shows nothing of this part: it has frames {} to {} of the timeline", offset, offset + n);
    let stop = |x: f64, what: &str| {
        (c.progress)(x, what);
        !(c.cancelled)()
    };
    let space = a.str("space").unwrap_or("");
    let mut cut = scan::looks_in(&app.engine, p, s, (from, to), space, &|_| None, &|x| stop(x * 0.5, "looking at the cut"))?;
    let mut movie = scan::looks(&app.engine, &fp, &fs, (lo, hi), &|x| stop(0.5 + x * 0.5, "looking at the movie"))?;
    // where the movie begins later or ends earlier there is nothing to lay beside
    let (skip, miss) = ((lo + offset - from) as usize, (to - (hi + offset)) as usize);
    // (where one of them has no picture nothing is compared, and that is said)
    let body = cut.len() - miss;
    let mut gone: Vec<(i64, i64, String)> = vec![];
    for (k, (a, b)) in cut[skip..body].iter_mut().zip(&mut movie).enumerate() {
        let Some(why) = a.lacks.as_deref().or(b.lacks.as_deref()).map(str::to_string) else { continue };
        let f = k as i64 + lo + offset;
        match gone.last_mut().filter(|g| g.1 == f && g.2 == why) {
            Some(g) => g.1 = f + 1,
            None => gone.push((f, f + 1, why)),
        }
        if a.lacks.is_some() { *a = b.clone() } else { *b = a.clone() }
    }
    let d = differences(&cut[skip..body], &movie, limit, (s.rate.fps() * 2.0) as usize);
    let (runs, _) = super::story::runs(s, from, to);
    let place = |f: i64| tc_of(s, f);
    let rows: Vec<Value> = d
        .iter()
        .map(|x| {
            let (u, w) = (x.from + lo + offset, x.to + lo + offset);
            let clips: Vec<Value> = runs.iter().filter(|r| r.start < w && u < r.end).map(|r| json!(cid(r.clip.id))).collect();
            let text = match x.slipped {
                Some(k) => format!("the movie shows these pictures {} frame{} {}", k.abs(), if k.abs() == 1 { "" } else { "s" }, if k > 0 { "later" } else { "earlier" }),
                None => "the movie shows other pictures".to_string(),
            };
            json!({"at": place(u), "frame": u, "frames": w - u, "unlike": (x.by as f64 * 1000.0).round() / 1000.0, "slipped": x.slipped, "clips": clips, "text": text})
        })
        .collect();
    let same = d.is_empty() && skip == 0 && miss == 0 && gone.is_empty();
    let lost: Vec<Value> = gone.iter().take(300).map(|g| json!({"at": place(g.0), "frame": g.0, "frames": g.1 - g.0, "text": g.2})).collect();
    Ok(json!({
        "no_picture": if lost.is_empty() { Value::Null } else { json!(lost) },
        "same": same, "differences": rows.len(), "rows": rows.iter().take(300).collect::<Vec<_>>(), "compared": hi - lo, "offset": offset, "by": if a.get("offset").is_some() { "offset" } else if tc.is_some() { "timecode" } else { "beginning" },
        "not_in_the_movie": if skip + miss > 0 { json!({"before": skip, "behind": miss}) } else { Value::Null }, "movie": path, "limit_unlike": limit,
    }).into())
}
fn tc_of(s: &Sequence, f: i64) -> Value {
    json!(tc(s, s.rate.from_frame(f)))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn look(v: usize) -> Look {
        // another picture for every number
        let mut grid = [0u16; scan::GRID.0 * scan::GRID.1];
        for (i, g) in grid.iter_mut().enumerate() {
            let mut h = (v as u32 * 977 + 1).wrapping_mul(2_654_435_761) ^ (i as u32 + 1).wrapping_mul(0x9e37_79b9);
            h = (h ^ h >> 15).wrapping_mul(0x85eb_ca6b);
            *g = ((h ^ h >> 13) % 60000) as u16;
        }
        Look { mean: 0.5, top: 0.9, change: 0.1, illegal: 0.0, grid, lacks: None }
    }
    fn film(v: impl IntoIterator<Item = usize>) -> Vec<Look> {
        v.into_iter().map(look).collect()
    }
    fn told(cut: &[Look], movie: &[Look]) -> Vec<(i64, i64, Option<i64>)> {
        differences(cut, movie, 0.02, 20).iter().map(|d| (d.from, d.to, d.slipped)).collect()
    }
    #[test]
    fn stretches_and_slips() {
        let m = film(0..100);
        assert_eq!(told(&m, &m), []);
        // another shot of ten frames
        assert_eq!(told(&film((0..40).chain(500..510).chain(50..100)), &m), [(40, 50, None)]);
        // a shot that was slipped by three
        assert_eq!(told(&film((0..40).chain(43..53).chain(50..100)), &m), [(40, 50, Some(3))]);
        assert_eq!(told(&film((0..40).chain(35..45).chain(50..100)), &m), [(40, 50, Some(-5))]);
        // two beside each other, each by its own
        assert_eq!(told(&film((0..40).chain(42..52).chain(46..56).chain(60..100)), &m), [(40, 50, Some(2)), (50, 60, Some(-4))]);
        // a single frame
        assert_eq!(told(&film((0..40).chain([900]).chain(41..100)), &m), [(40, 41, None)]);
        // a cut that is longer, and one that is shorter
        assert_eq!(told(&film((0..100).chain(700..705)), &m).last().map(|x| (x.0, x.1)), Some((100, 105)));
        assert_eq!(told(&film(0..95), &m).last().map(|x| (x.0, x.1)), Some((95, 100)));
        // pictures that are nearly the same are the same
        let mut near = m.clone();
        near.iter_mut().for_each(|l| l.grid.iter_mut().for_each(|g| *g += 300));
        assert_eq!(told(&near, &m), []);
    }
}
