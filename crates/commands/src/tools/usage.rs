//! What is used and what is not, the same file twice, parts of media as items of their own, keywords, and media that every project shares.
use super::*;
use pn_engine::carry::needs;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "media_usage", title: "Use of media", zh: "媒体使用情况", core: false, ro: false, destr: true, idem: true, ops: &["list", "unused", "duplicates", "remove", "unite"],
            desc: "What is used. op=list(ids?, timeline?) clips, timelines, used source ranges and how much of each item is used ; unused: items no timeline uses (not in the trash), with their sizes ; duplicates: items of the same file, or of files with the same contents ; remove(what=unused | ids) moves them to the trash bin in one step ; unite(ids) clips of the others use the first item, the others go to the trash (only items that are used alike: colour, range, channels).",
            schema: || obj(json!({"ids": strs("media ids"), "what": en(&["unused"], "What to remove."), "timeline": tl_s(), "limit": int("Most items (default 500).")})), run: usage }.into(),
        D { name: "media_subclip", title: "Subclips", zh: "子片段", core: false, ro: false, destr: false, idem: false, ops: &["create", "set", "lift"],
            desc: "Parts of media as items of their own; edits stay inside the range. op=create(id, in?, out?, name?; default: the source marks) or create(clip, from?, to?) from what a clip uses, all of it or between two times of the timeline ; set(ids, in?, out?) another range ; lift(ids) the whole file again. Clips that are on timelines stay as they are.",
            schema: || obj(json!({"id": st("media id"), "ids": strs("media ids"), "clip": st("clip id"), "in": st("Source in (seconds, frames, timecode)."), "out": st("Source out."), "from": time_s(), "to": time_s(), "name": st("Name."), "bin": st("Bin."), "timeline": tl_s()})), run: subclip }.into(),
        D { name: "keywords", title: "Keywords and ratings", zh: "关键词与评分", core: false, ro: false, destr: false, idem: true, ops: &["list", "suggest", "add", "remove", "favourite", "rename", "apply", "rate"],
            desc: "The dictionary of keywords is the same for every project. op=list: the dictionary, favourites, and how often each is used here ; suggest(text) completions, favourites and used ones first ; add(names), remove(names) to and from the dictionary ; favourite(names, on=true) ; rename(name, to) in the project and the dictionary ; apply(ids, names, off?: names to take away) ; rate(ids, rating?: 0..5, -1 rejects, good?) stars and the good take. Search: key:sea rating:>=4 good:yes; a smart bin shows every match.",
            schema: || obj(json!({"text": st("Beginning of a word."), "names": strs("Keywords."), "off": strs("Keywords to take away."), "name": st("Keyword."), "to": st("New name."), "on": boolean("Favourite or not."), "ids": strs("media ids"), "rating": int("-1..5"), "good": boolean("Good take.")})), run: keywords }.into(),
        D { name: "shared_bin", title: "Shared bins", zh: "共享素材箱", core: false, ro: false, destr: false, idem: true, ops: &["list", "create", "add", "use", "remove", "delete"],
            desc: "Bins that every project sees (music, logos, LUTs, templates): they remember media with everything that is known about them, and LUTs and presets by their keys (as in library: lut:<path>, lut:builtin:<id>, own:<n>, title:<preset>, fx:<effect> ...); the files stay where they are. op=list(bin?, text?) ; create(bin) ; add(bin, ids?, keys?) items of this project, LUTs and presets ; use(bin, items?: names or numbers) puts media into the open project, with the same metadata; what is there already is used again; a LUT is in the list of LUTs then and a preset in the library, also one that was removed: the answer has their keys, for lut op=apply (lut: what follows \"lut:\"), fx, title, transition, place ; remove(bin, items) takes items out ; delete(bin).",
            schema: || obj(json!({"bin": st("Name of the shared bin."), "ids": strs("media ids"), "keys": strs("add: LUTs and presets, by their keys in library."), "items": strs("Names, or numbers from op=list."), "text": st("Search.")})), run: shared }.into(),
    ]
}
fn ids_or_all(p: &Project, a: &Args) -> Result<Vec<Id>> {
    let v: Vec<Id> = a.ids("ids", "media")?;
    for i in &v {
        ensure!(p.media.contains_key(i), "no media:{i}");
    }
    Ok(v)
}
fn trashed(p: &Project) -> BTreeSet<Id> {
    let t = p.trashed_bins();
    p.media.values().filter(|m| t.contains(&m.bin)).map(|m| m.id).collect()
}
/// Items of the same contents, in groups; the first of each is used most.
pub(super) fn duplicates(p: &Project) -> Vec<Vec<Id>> {
    let gone = trashed(p);
    let used = needs::uses(p, &[]);
    let mut by: HashMap<String, Vec<Id>> = HashMap::new();
    for m in p.media.values().filter(|m| !gone.contains(&m.id) && m.limit.is_none()) {
        let key = if m.info.fingerprint != 0 { format!("{:x}-{}", m.info.fingerprint, m.info.file_size) } else { m.path.clone() };
        by.entry(key).or_default().push(m.id);
    }
    // (a photo that is developed otherwise is a second copy: it was made to be another one)
    let looks = pn_model::edit::PhotoLooks::new(p);
    let mut v: Vec<Vec<Id>> = vec![];
    for g in by.into_values().filter(|v| v.len() > 1) {
        let mut parts: Vec<(Option<pn_model::edit::PhotoLook>, Vec<Id>)> = vec![];
        let mut plain = vec![];
        for i in g {
            match looks.get(i) {
                None => plain.push(i),
                Some(l) => match parts.iter_mut().find(|x| x.0.as_ref().is_some_and(|o| o.is(&l))) {
                    Some(x) => x.1.push(i),
                    None => parts.push((Some(l), vec![i])),
                },
            }
        }
        match parts.first_mut() {
            Some(x) => x.1.extend(plain),
            None => parts.push((None, plain)),
        }
        v.extend(parts.into_iter().map(|x| x.1).filter(|x| x.len() > 1))
    }
    for g in &mut v {
        g.sort_by_key(|i| (std::cmp::Reverse(used.get(i).map_or(0, |u| u.clips)), *i));
    }
    v.sort();
    v
}
fn usage(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let limit = a.i64("limit").unwrap_or(500) as usize;
    let size = |m: &MediaItem| needs::files_of(m).iter().filter_map(|f| std::fs::metadata(f).ok()).map(|x| x.len()).sum::<u64>();
    let unused = || {
        let (u, t) = (needs::uses(&p, &[]), trashed(&p));
        p.media.values().filter(|m| !u.contains_key(&m.id) && !t.contains(&m.id)).cloned().collect::<Vec<_>>()
    };
    let to_trash = |p: &mut Project, ids: &[Id]| -> Result<()> {
        let bin = match p.bins.iter().find(|b| b.trash) {
            Some(b) => b.id,
            None => {
                let id = p.new_id();
                p.bins.push(Bin { id, name: "Trash".into(), trash: true, ..Default::default() });
                id
            }
        };
        for i in ids {
            p.media_mut(*i)?.bin = bin;
        }
        Ok(())
    };
    Ok(match a.op() {
        "list" => {
            let one = a.get("timeline").map(|_| app.seq(a)).transpose()?;
            let u = needs::uses(&p, &one.map(|s| vec![s.id]).unwrap_or_default());
            let want = ids_or_all(&p, a)?;
            let all: Vec<&Arc<MediaItem>> = p.media.values().filter(|m| want.is_empty() || want.contains(&m.id)).collect();
            let rows: Vec<Value> = all
                .iter()
                .take(limit)
                .map(|m| {
                    let x = u.get(&m.id);
                    let len = needs::length(m);
                    let total = x.map_or(Time::ZERO, |x| Time(x.shown.iter().map(|(a, b)| (*b - *a).0).sum()));
                    json!({"id": mid(m.id), "name": m.name, "clips": x.map_or(0, |x| x.clips), "timelines": x.map(|x| x.timelines.iter().map(|t| format!("timeline:{t}")).collect::<Vec<_>>()).unwrap_or_default(),
                        "ranges_s": x.map(|x| x.shown.iter().map(|r| [packages::round(r.0), packages::round(r.1)]).collect::<Vec<_>>()).unwrap_or_default(),
                        "used_part": if len.0 > 0 { (total.secs() / len.secs() * 1e3).round() / 1e3 } else { 0.0 }})
                })
                .collect();
            json!({"count": all.len(), "media": rows})
        }
        "unused" => {
            let v = unused();
            let bytes: u64 = v.iter().map(|m| size(m)).sum();
            json!({"count": v.len(), "bytes": bytes, "media": v.iter().take(limit).map(|m| json!({"id": mid(m.id), "name": m.name, "bytes": size(m), "rating": m.rating})).collect::<Vec<_>>()})
        }
        "duplicates" => {
            let d = duplicates(&p);
            let one = |i: &Id| p.media.get(i).map(|m| json!({"id": mid(*i), "name": m.name, "path": m.path}));
            json!({"groups": d.iter().take(limit).map(|g| g.iter().filter_map(one).collect::<Vec<_>>()).collect::<Vec<_>>()})
        }
        "remove" => {
            let ids: Vec<Id> = if a.str("what") == Some("unused") { unused().iter().map(|m| m.id).collect() } else { ids_or_all(&p, a)? };
            ensure!(!ids.is_empty(), "there is nothing to remove (what=unused, or ids)");
            let (_, info) = app.mutate(a, "Move to the Trash", |p| to_trash(p, &ids))?;
            with(info, json!({"to_trash": ids.iter().map(|i| mid(*i)).collect::<Vec<_>>(), "note": "in the Trash bin: media_set(op=restore) takes them out, media_set(op=trash_empty) removes them for good"}))
        }
        _ => {
            let ids = ids_or_all(&p, a)?;
            ensure!(ids.len() > 1, "'ids' needs two items or more; the first one stays");
            let first = p.media[&ids[0]].clone();
            let looks = pn_model::edit::PhotoLooks::new(&p);
            for i in &ids[1..] {
                let m = &p.media[i];
                let same = if m.info.fingerprint != 0 { (m.info.fingerprint, m.info.file_size) == (first.info.fingerprint, first.info.file_size) } else { m.path == first.path };
                ensure!(same, "{} and {} are not the same recording", m.name, first.name);
                let alike = (m.limit, m.range_override, m.exposure, (m.channel_mode, &m.channel_order), &m.color_space_override, &m.pipeline, &m.decode) == (first.limit, first.range_override, first.exposure, (first.channel_mode, &first.channel_order), &first.color_space_override, &first.pipeline, &first.decode);
                ensure!(alike, "{} and {} are used differently (colour, range, channels); make them alike first", m.name, first.name);
                ensure!(looks.get(m.id).zip(looks.get(first.id)).is_none_or(|(a, b)| a.is(&b)), "{} and {} are developed differently: they are copies of one photo", m.name, first.name);
            }
            let n = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).filter(|c| media_of(&p, c).iter().any(|m| ids[1..].contains(m))).count();
            let (_, info) = app.mutate(a, "Unite media", |p| {
                pn_model::merge::redirect_media(p, &ids[1..].iter().map(|i| (*i, ids[0])).collect());
                to_trash(p, &ids[1..])
            })?;
            with(info, json!({"clips": n, "stays": mid(ids[0])}))
        }
    }
    .into())
}
/// The part of its media that a clip shows between two times of the timeline; what is not given ends with the clip.
fn part_of(p: &Project, s: &Sequence, c: &ClipRef, from: Option<Time>, to: Option<Time>) -> Result<(Time, Time)> {
    let (x, y) = (s.rate.snap(from.unwrap_or(c.start)).max(c.start), s.rate.snap(to.unwrap_or(c.end())).min(c.end()));
    if (x, y) == (c.start, c.end()) {
        return Ok(c.source_range());
    }
    // as a trim would leave it, whatever its speed is
    let mut p = p.clone();
    pn_model::edit::trim(&mut p, s.id, c.id, true, x - c.start, false, false)?;
    pn_model::edit::trim(&mut p, s.id, c.id, false, y - c.end(), false, false)?;
    Ok(p.seq(s.id).and_then(|s| s.clip(c.id)).context("the clip is gone")?.source_range())
}
fn subclip(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let rate = |m: &MediaItem| m.info.video.first().map(|v| v.rate).unwrap_or(p.default_rate);
    // whole frames, inside the file
    let fit = |m: &MediaItem, x: Time, y: Time| -> Result<[Time; 2]> {
        let end = needs::length(m);
        let r = rate(m);
        let on = |t: Time| if m.info.has_video() { r.snap(t) } else { t };
        let (x, y) = (on(x).max(Time::ZERO), on(y));
        ensure!(x < y, "the out point must be after the in point");
        ensure!(end.0 <= 0 || y <= end + r.frame_dur(), "the out point {} lies behind the end of {} ({})", y.clock(), m.name, end.clock());
        Ok([x, if end.0 > 0 { y.min(end) } else { y }])
    };
    // what was asked for is a time of the file
    let inside = |m: &MediaItem| -> Result<()> {
        for k in ["in", "out"] {
            if let (Some(v), Some(t)) = (a.get(k), a.dur(k, rate(m))?) {
                crate::there::of_media(m, v, t).with_context(|| format!("'{k}'"))?;
            }
        }
        Ok(())
    };
    Ok(match a.op() {
        "create" => {
            let (id, span) = match a.opt_id("clip")? {
                Some(c) => {
                    let s = app.seq(a)?;
                    let c = s.clip(c).cloned().with_context(|| format!("no clip:{c}"))?;
                    ensure!(c.kind == ClipKind::Media, "{} is no recording", c.name);
                    let (from, to) = crate::there::range_of_clip(app, a, &s, &c)?;
                    (c.media, Some(part_of(&p, &s, &c, from, to)?))
                }
                None => (a.id("id")?, None),
            };
            let m = p.media.get(&id).cloned().with_context(|| format!("no media:{id}"))?;
            ensure!(!m.info.is_still(), "{} is a still picture: it has no range", m.name);
            let r = rate(&m);
            inside(&m)?;
            let whole = m.limit.unwrap_or([Time::ZERO, needs::length(&m)]);
            let (x, y) = span.unwrap_or((m.mark_in.unwrap_or(whole[0]), m.mark_out.unwrap_or(whole[1])));
            let (x, y) = (a.dur("in", r)?.unwrap_or(x), a.dur("out", r)?.unwrap_or(y));
            let limit = fit(&m, x, y)?;
            ensure!(limit != [Time::ZERO, needs::length(&m)], "that is all of {}; give in and out, or set source marks", m.name);
            let bin = a.get("bin").map(|v| media::place_of(&p, v)).transpose()?.unwrap_or(m.bin);
            let taken = |n: &str| p.media.values().any(|m| m.name == n);
            let name = a.str("name").map(str::to_string).unwrap_or_else(|| (1..).map(|k| format!("{} · {k}", m.name)).find(|n| !taken(n)).unwrap_or_default());
            let (new, info) = app.mutate(a, "Subclip", |p| {
                let mut n = MediaItem::clone(&m);
                (n.id, n.name, n.bin, n.limit, n.order) = (p.new_id(), name.clone(), bin, Some(limit), 0.0);
                (n.mark_in, n.mark_out, n.sound_in, n.sound_out) = (None, None, None, None);
                Ok(p.add_media(n))
            })?;
            with(info, json!({"id": mid(new), "name": name, "in_s": packages::round(limit[0]), "out_s": packages::round(limit[1])}))
        }
        op => {
            let mut ids = ids_or_all(&p, a)?;
            ids.extend(a.opt_id("id")?);
            ensure!(!ids.is_empty(), "'ids' is required (media:7, ...)");
            let mut new = vec![];
            for i in &ids {
                let m = p.media.get(i).with_context(|| format!("no media:{i}"))?;
                let [x, y] = m.limit.with_context(|| format!("{} is no subclip", m.name))?;
                inside(m)?;
                new.push((*i, if op == "lift" { None } else { Some(fit(m, a.dur("in", rate(m))?.unwrap_or(x), a.dur("out", rate(m))?.unwrap_or(y))?) }));
            }
            let (_, info) = app.mutate(a, if op == "lift" { "Lift limits" } else { "Subclip range" }, |p| {
                for (i, l) in &new {
                    p.media_mut(*i)?.limit = *l;
                }
                Ok(())
            })?;
            info
        }
    }
    .into())
}
// ------------------------------------------------------------------ keywords
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Dictionary {
    /// Word → favourite.
    words: BTreeMap<String, bool>,
}
fn dictionary_file() -> PathBuf {
    support_dir().join("Keywords.json")
}
fn dictionary() -> Result<Dictionary> {
    match std::fs::read(dictionary_file()) {
        Ok(b) => serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", dictionary_file().display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Dictionary::default()),
        Err(e) => Err(e.into()),
    }
}
static WRITING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
fn learn<R>(f: impl FnOnce(&mut Dictionary) -> Result<R>) -> Result<R> {
    let _one = WRITING.lock();
    let mut d = dictionary()?;
    let r = f(&mut d)?;
    write_atomic(&dictionary_file(), serde_json::to_string_pretty(&d)?.as_bytes())?;
    Ok(r)
}
fn word(s: &str) -> Result<String> {
    let s = s.trim().to_string();
    ensure!(!s.is_empty() && s.chars().count() <= 60 && !s.contains([',', ';']) && !s.chars().any(char::is_control), "'{s}' cannot be a keyword (1 to 60 characters, no comma)");
    Ok(s)
}
fn keywords(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    for k in p.media.values().flat_map(|m| &m.keywords) {
        *used.entry(k.clone()).or_default() += 1;
    }
    let names = || a.strings("names").iter().map(|s| word(s)).collect::<Result<Vec<_>>>();
    Ok(match a.op() {
        "list" => {
            let d = dictionary()?;
            let all: BTreeSet<&String> = d.words.keys().chain(used.keys()).collect();
            json!({"keywords": all.iter().map(|k| json!({"name": k, "used": used.get(*k).copied().unwrap_or(0), "favourite": d.words.get(*k).copied().unwrap_or(false), "in_dictionary": d.words.contains_key(*k)})).collect::<Vec<_>>()})
        }
        "suggest" => {
            let t = a.need("text")?.trim().to_lowercase();
            let d = dictionary()?;
            let all: BTreeSet<&String> = d.words.keys().chain(used.keys()).collect();
            let mut v: Vec<(bool, bool, std::cmp::Reverse<usize>, &String)> = all
                .into_iter()
                .filter(|k| k.to_lowercase().contains(&t))
                .map(|k| (!k.to_lowercase().starts_with(&t), !d.words.get(k).copied().unwrap_or(false), std::cmp::Reverse(used.get(k).copied().unwrap_or(0)), k))
                .collect();
            v.sort();
            json!({"suggestions": v.iter().take(12).map(|x| x.3).collect::<Vec<_>>()})
        }
        op @ ("add" | "remove" | "favourite") => {
            let n = names()?;
            ensure!(!n.is_empty(), "'names' is required");
            learn(|d| {
                if let Some(k) = n.iter().find(|k| op == "remove" && !d.words.contains_key(*k)) {
                    bail!("the dictionary has no keyword '{k}'{}", if used.contains_key(k) { "; media have it: keywords(op=apply, ids, off) takes it away" } else { "" })
                }
                for k in &n {
                    match op {
                        "add" => {
                            d.words.entry(k.clone()).or_insert(false);
                        }
                        "remove" => drop(d.words.remove(k)),
                        _ => drop(d.words.insert(k.clone(), a.bool("on").unwrap_or(true))),
                    }
                }
                Ok(())
            })?;
            json!({"names": n})
        }
        "rename" => {
            let (from, to) = (word(a.need("name")?)?, word(a.need("to")?)?);
            ensure!(used.contains_key(&from) || dictionary()?.words.contains_key(&from), "there is no keyword '{from}'; keywords(op=list) shows what there is");
            let info = if used.contains_key(&from) {
                app.mutate(a, "Rename keyword", |p| {
                    let ids: Vec<Id> = p.media.values().filter(|m| m.keywords.contains(&from)).map(|m| m.id).collect();
                    for i in ids {
                        let m = p.media_mut(i)?;
                        let has = m.keywords.contains(&to);
                        m.keywords.retain(|k| *k != from || !has);
                        m.keywords.iter_mut().filter(|k| **k == from).for_each(|k| *k = to.clone());
                    }
                    Ok(())
                })?
                .1
            } else {
                json!({})
            };
            if a.bool("dry_run") != Some(true) {
                learn(|d| {
                    if let Some(f) = d.words.remove(&from) {
                        let e = d.words.entry(to.clone()).or_insert(false);
                        *e |= f;
                    }
                    Ok(())
                })?;
            }
            with(info, json!({"items": used.get(&from).copied().unwrap_or(0)}))
        }
        "apply" => {
            let (on, off) = (names()?, a.strings("off"));
            let ids = ids_or_all(&p, a)?;
            ensure!(!ids.is_empty() && (!on.is_empty() || !off.is_empty()), "'ids' and 'names' (or 'off') are required");
            if let Some(k) = off.iter().find(|k| !ids.iter().any(|i| p.media[i].keywords.contains(*k))) {
                bail!("none of these media has the keyword '{k}'")
            }
            let (_, info) = app.mutate(a, "Keywords", |p| {
                for i in &ids {
                    let m = p.media_mut(*i)?;
                    m.keywords.retain(|k| !off.contains(k));
                    for k in &on {
                        if !m.keywords.contains(k) {
                            m.keywords.push(k.clone());
                        }
                    }
                }
                Ok(())
            })?;
            if a.bool("dry_run") != Some(true) && !on.is_empty() {
                // a word that is used is in the dictionary
                learn(|d| {
                    for k in &on {
                        d.words.entry(k.clone()).or_insert(false);
                    }
                    Ok(())
                })?;
            }
            info
        }
        _ => {
            let ids = ids_or_all(&p, a)?;
            let (r, g) = (a.i64("rating"), a.bool("good"));
            ensure!(!ids.is_empty() && (r.is_some() || g.is_some()), "'ids' and 'rating' or 'good' are required");
            ensure!(r.is_none_or(|r| (-1..=5).contains(&r)), "rating is 0 to 5, -1 rejects");
            let (_, info) = app.mutate(a, "Rating", |p| {
                for i in &ids {
                    let m = p.media_mut(*i)?;
                    if let Some(r) = r {
                        m.rating = r as i8;
                    }
                    if let Some(g) = g {
                        m.good = g;
                    }
                }
                Ok(())
            })?;
            info
        }
    }
    .into())
}
// ------------------------------------------------------------------ shared bins
fn shared_file() -> PathBuf {
    support_dir().join("SharedBins.json")
}
/// An item as it is kept: no project has numbered it, so the sound that is kept with it is known by its file.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Shared {
    #[serde(flatten)]
    item: MediaItem,
    /// Of every one of `synced`, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sounds: Vec<String>,
    /// No media: a LUT or a preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kept: Option<Kept>,
}
/// A LUT or a preset in a shared bin, with everything the library knows about it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Kept {
    key: String,
    /// A preset of one's own, as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    own: Option<pn_engine::library::Own>,
    /// Its name and strength there.
    item: pn_engine::library::Item,
    /// What the file of a LUT held.
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<u64>,
}
impl Kept {
    /// A key of the library, with its name.
    fn of(app: &App, key: &str) -> Result<(Kept, String)> {
        let s = pn_engine::library::shelf();
        let mut k = Kept { key: key.into(), item: s.item(key).cloned().unwrap_or_default(), ..Default::default() };
        let name = match key.strip_prefix("lut:") {
            Some(b) if b.starts_with("builtin:") => {
                let l = pn_color::looks::builtin(&b["builtin:".len()..]).with_context(|| format!("there is no built-in look {}", &b["builtin:".len()..]))?;
                l.title
            }
            Some(path) => {
                // (one that the library or the project names already)
                let p = app.project();
                let known = pn_engine::luts::files(&p, true).contains(path) || super::color::lut_files(app).iter().any(|f| f.to_string_lossy() == path);
                ensure!(known, "{path} is no LUT of the library or of this project: lut op=import brings it there");
                k.content = Some(pn_engine::luts::content(path).with_context(|| format!("the file of the LUT is missing: {path}"))?);
                file_stem(path).to_string()
            }
            None => match s.own(key) {
                Some(o) if o.delivered.is_none() => {
                    k.own = Some(o.clone());
                    o.name.clone()
                }
                _ => super::library::delivered(key)?.2,
            },
        };
        let name = if k.item.name.is_empty() { name } else { k.item.name.clone() };
        Ok((k, name))
    }
    fn kind(&self) -> &'static str {
        if self.key.starts_with("lut:") { "lut" } else { "preset" }
    }
    fn file(&self) -> Option<&str> {
        self.key.strip_prefix("lut:").filter(|f| !f.starts_with("builtin:"))
    }
    fn there(&self) -> bool {
        self.file().is_none_or(|f| std::path::Path::new(f).exists())
    }
    /// It is in the lists that every project has; its key there.
    fn bring(&self) -> Result<String> {
        if let Some(f) = self.file() {
            ensure!(self.there(), "the file of the LUT is missing: {f}");
            if super::library::in_library(std::path::Path::new(f)) {
                return Ok(self.key.clone());
            }
            let now = pn_engine::luts::content(f);
            if self.content.is_some() && now != self.content {
                crate::value::warn(format!("{f} holds something else than when it came into the shared bin"))
            }
            // the same file is there from before
            let dir = support_dir().join("LUTs");
            let had = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).find(|x| x.is_file() && pn_engine::luts::content(&x.to_string_lossy()) == now && now.is_some());
            let to = match had {
                Some(x) => x,
                None => super::library::copy_lut(f, None)?,
            };
            let key = format!("lut:{}", to.to_string_lossy());
            if self.item != Default::default() {
                pn_engine::library::edit(|s| {
                    s.items.entry(key.clone()).or_insert_with(|| self.item.clone());
                    Ok(())
                })?
            }
            return Ok(key);
        }
        let Some(o) = &self.own else { return Ok(self.key.clone()) };
        let s = pn_engine::library::shelf();
        let same = |x: &pn_engine::library::Own| (&x.kind, &x.base, &x.values, &x.parts, &x.name) == (&o.kind, &o.base, &o.values, &o.parts, &o.name);
        if let Some(x) = s.own.iter().find(|x| same(x)) {
            return Ok(x.key());
        }
        pn_engine::library::edit(|s| {
            let key = s.add(&o.kind, &o.base, &o.name, o.values.clone())?;
            s.own_mut(&key)?.parts = o.parts.clone();
            Ok(key)
        })
    }
}
impl std::ops::Deref for Shared {
    type Target = MediaItem;
    fn deref(&self) -> &MediaItem {
        &self.item
    }
}
impl Shared {
    fn of(p: &Project, m: &MediaItem) -> Shared {
        let mut item = m.clone();
        (item.id, item.bin, item.order) = (0, 0, 0.0);
        item.synced.retain(|s| p.media.contains_key(&s.media));
        let sounds = item.synced.iter().map(|s| p.media[&s.media].path.clone()).collect();
        item.synced.iter_mut().for_each(|s| s.media = 0);
        // (a shelf of one's own has no pool that they could be found in)
        item.mattes.clear();
        Shared { item, sounds, kept: None }
    }
}
type Shelf = BTreeMap<String, Vec<Shared>>;
fn shelf() -> Result<Shelf> {
    match std::fs::read(shared_file()) {
        Ok(b) => serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", shared_file().display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Shelf::default()),
        Err(e) => Err(e.into()),
    }
}
fn shelve<R>(f: impl FnOnce(&mut Shelf) -> Result<R>) -> Result<R> {
    let _one = WRITING.lock();
    let mut s = shelf()?;
    let r = f(&mut s)?;
    write_atomic(&shared_file(), serde_json::to_string_pretty(&s)?.as_bytes())?;
    Ok(r)
}
fn no_bin(s: &Shelf, n: &str) -> String {
    format!("no shared bin '{n}'. Shared bins: {}", s.keys().cloned().collect::<Vec<_>>().join(", "))
}
/// Numbers (from 1) or names.
fn chosen(v: &[Shared], items: &[String]) -> Result<Vec<usize>> {
    if items.is_empty() {
        return Ok((0..v.len()).collect());
    }
    items.iter().map(|x| x.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).filter(|n| *n < v.len()).or_else(|| v.iter().position(|m| m.name == *x)).with_context(|| format!("there is no '{x}' in this bin"))).collect()
}
fn shared(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    Ok(match a.op() {
        "list" => {
            let s = shelf()?;
            let q = pn_engine::query::Query::parse(a.str("text").unwrap_or(""));
            let one = |v: &[Shared]| v.iter().enumerate().filter(|(_, m)| q.matches(m, &Default::default())).map(|(i, m)| match &m.kept {
                Some(k) => json!({"number": i + 1, "name": m.name, "kind": k.kind(), "key": k.key, "there": k.there(), "about": k.item, "preset": k.own}),
                None => json!({"number": i + 1, "name": m.name, "path": m.path, "there": std::path::Path::new(&m.path).exists(), "duration_s": packages::round(needs::length(m)), "keywords": m.keywords, "rating": m.rating}),
            }).collect::<Vec<_>>();
            match a.str("bin") {
                Some(b) => json!({"bin": b, "items": one(s.get(b).with_context(|| no_bin(&s, b))?)}),
                None if q.is_empty() => json!({"bins": s.iter().map(|(k, v)| json!({"bin": k, "items": v.len()})).collect::<Vec<_>>()}),
                None => json!({"bins": s.iter().map(|(k, v)| json!({"bin": k, "found": one(v)})).filter(|x| x["found"].as_array().is_some_and(|f| !f.is_empty())).collect::<Vec<_>>()}),
            }
        }
        "create" => {
            let n = word(a.need("bin")?)?;
            shelve(|s| {
                ensure!(!s.contains_key(&n), "there is a shared bin '{n}' already");
                s.insert(n.clone(), vec![]);
                Ok(())
            })?;
            json!({"bin": n})
        }
        "add" => {
            let b = a.need("bin")?.to_string();
            let keys = a.strings("keys").iter().map(|k| Kept::of(app, k)).collect::<Result<Vec<_>>>()?;
            let ids = if keys.is_empty() || a.get("ids").is_some() { ids_or_all(&p, a)? } else { vec![] };
            ensure!(!ids.is_empty() || !keys.is_empty(), "'ids' is required (media:7, ...), or keys of the library");
            let n = shelve(|s| {
                let known = no_bin(s, &b);
                let v = s.get_mut(&b).context(known)?;
                let mut n = 0;
                for i in &ids {
                    let m = Shared::of(&p, &p.media[i]);
                    match v.iter().position(|x| x.kept.is_none() && x.path == m.path && x.limit == m.limit && x.name == m.name) {
                        Some(k) => v[k] = m,
                        None => {
                            v.push(m);
                            n += 1
                        }
                    }
                }
                for (k, name) in keys.clone() {
                    let at = v.iter().position(|x| x.kept.as_ref().is_some_and(|x| x.key == k.key));
                    let m = Shared { item: MediaItem { name, path: k.file().unwrap_or("").into(), ..Default::default() }, sounds: vec![], kept: Some(k) };
                    match at {
                        Some(i) => v[i] = m,
                        None => {
                            v.push(m);
                            n += 1
                        }
                    }
                }
                Ok(n)
            })?;
            json!({"bin": b, "added": n, "updated": ids.len() + keys.len() - n})
        }
        "use" => {
            let b = a.need("bin")?;
            let s = shelf()?;
            let v = s.get(b).with_context(|| no_bin(&s, b))?;
            let pick: Vec<Shared> = chosen(v, &a.strings("items"))?.into_iter().map(|i| v[i].clone()).collect();
            ensure!(!pick.is_empty(), "the shared bin '{b}' is empty");
            let (pick, kept): (Vec<Shared>, Vec<Shared>) = pick.into_iter().partition(|m| m.kept.is_none());
            // all of them are there before anything is done
            if let Some(m) = kept.iter().find(|m| m.kept.as_ref().is_some_and(|k| !k.there())) {
                bail!("the file of the LUT is missing: {}", m.path)
            }
            let keys = if a.bool("dry_run") == Some(true) { vec![] } else { kept.iter().filter_map(|m| m.kept.as_ref()).map(Kept::bring).collect::<Result<Vec<_>>>()? };
            if pick.is_empty() {
                return Ok(json!({"keys": keys}).into());
            }
            let (ids, info) = app.mutate(a, &format!("From {b}"), |p| {
                let bin = match p.bins.iter().find(|x| x.name == b && x.parent == 0 && !x.trash && x.query.is_empty()) {
                    Some(x) => x.id,
                    None => {
                        let id = p.new_id();
                        p.bins.push(Bin { id, name: b.into(), ..Default::default() });
                        id
                    }
                };
                let mut out = vec![];
                let mut sounds: Vec<(Id, SyncedSound, String)> = vec![];
                for m in &pick {
                    if let Some(x) = p.media.values().find(|x| x.path == m.path && x.limit == m.limit && x.name == m.name) {
                        out.push((x.id, false));
                        continue;
                    }
                    let (files, mut m) = (&m.sounds, m.item.clone());
                    // (what one of another version kept has the numbers of its project, which are nobody's here)
                    let kept = std::mem::take(&mut m.synced);
                    m.offline = !std::path::Path::new(&m.path).exists();
                    m.bin = bin;
                    m.id = 0;
                    let id = p.add_media(m);
                    sounds.extend(kept.into_iter().enumerate().map(|(i, s)| (id, s, files.get(i).cloned().unwrap_or_default())));
                    out.push((id, true));
                }
                // the sound that is kept with a picture may have come after it, or be there
                for (id, s, file) in sounds {
                    let other = p.media.values().find(|x| !file.is_empty() && x.path == file && x.id != id).map(|x| x.id);
                    match other {
                        Some(o) => pn_model::edit::attach_sound(p, id, SyncedSound { media: o, ..s })?,
                        None => {
                            let name = p.media_item(id).map_or("", |m| m.name.as_str()).to_string();
                            let of = if file.is_empty() { "its sound".to_string() } else { file_name(&file).to_string() };
                            crate::value::warn(format!("'{name}' came without {of}, which was kept with it: that is neither in the shared bin nor in this project"))
                        }
                    }
                }
                Ok(out)
            })?;
            let o = with(info, json!({"added": ids.iter().filter(|x| x.1).map(|x| mid(x.0)).collect::<Vec<_>>(), "there_already": ids.iter().filter(|x| !x.1).map(|x| mid(x.0)).collect::<Vec<_>>()}));
            if keys.is_empty() { o } else { with(o, json!({"keys": keys})) }
        }
        "remove" => {
            let b = a.need("bin")?.to_string();
            let items = a.strings("items");
            ensure!(!items.is_empty(), "'items' is required");
            let n = shelve(|s| {
                let known = no_bin(s, &b);
                let v = s.get_mut(&b).context(known)?;
                let mut k = chosen(v, &items)?;
                k.sort_unstable();
                k.dedup();
                k.iter().rev().for_each(|i| drop(v.remove(*i)));
                Ok(k.len())
            })?;
            json!({"removed": n})
        }
        _ => {
            let b = a.need("bin")?.to_string();
            let n = shelve(|s| {
                let known = no_bin(s, &b);
                Ok(s.remove(&b).context(known)?.len())
            })?;
            json!({"deleted": b, "items": n, "note": "the files and the items in projects stay"})
        }
    }
    .into())
}
