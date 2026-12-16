//! A catalogue comes in: its photos where they lie, its albums with the sets that they lie in, what was said of photos and what was done to them.
use super::catalogue::{Album, Catalogue, Image};
use super::*;
use pn_interchange::xmp::Xmp;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// As many of a list as an answer tells.
const TOLD: usize = 50;

/// Albums of the photos that are in none, one for each of their folders.
fn folders(images: &[Image], within: &[Album]) -> Vec<Album> {
    let mut have: HashSet<i64> = within.iter().flat_map(|a| a.images.iter().copied()).collect();
    // (a copy lies beside its photo)
    have.extend(images.iter().filter(|i| i.copy_of.is_some_and(|m| have.contains(&m))).map(|i| i.id).collect::<Vec<_>>());
    let mut out: Vec<([String; 2], Vec<i64>)> = vec![];
    for i in images.iter().filter(|i| !have.contains(&i.id)) {
        match out.iter_mut().find(|o| o.0 == i.folder) {
            Some(o) => o.1.push(i.id),
            None => out.push((i.folder.clone(), vec![i.id])),
        }
    }
    let names: Vec<String> = out.iter().map(|o| o.0[0].clone()).collect();
    let name = |f: &[String; 2]| if names.iter().filter(|n| **n == f[0]).count() > 1 && !f[1].is_empty() { format!("{} / {}", f[1], f[0]) } else { f[0].clone() };
    out.iter().map(|(f, v)| Album { within: vec![], name: name(f), images: v.clone() }).collect()
}
/// The bin for albums of this name, made where there is none.
fn bin(p: &mut Project, name: &str, parent: Id) -> Id {
    if let Some(b) = p.bins.iter().find(|b| b.name == name && b.parent == parent && b.query.is_empty() && !b.trash) {
        return b.id;
    }
    let id = p.new_id();
    p.bins.push(Bin { id, name: name.into(), parent, ..Default::default() });
    id
}
pub(super) fn take(app: &App, c: &Ctx, a: &Args, f: &Path) -> Result<Out> {
    let name = f.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    (c.progress)(0.0, "reading the catalogue");
    let cat = Catalogue::open(f)?;
    let folder = a.str("folder").map(abs_path);
    let x = cat.contents(folder.as_deref(), &*c.cancelled)?;
    ensure!(!x.images.is_empty(), "there are no photos in {}", f.display());
    let (there, missing): (Vec<&Image>, Vec<&Image>) = x.images.iter().partition(|i| i.there);
    let mut albums = x.albums.clone();
    albums.extend(folders(&x.images, &albums));
    let mut told = json!({"catalogue": f, "photos": x.images.iter().filter(|i| i.copy_of.is_none()).count(), "virtual_copies": x.images.iter().filter(|i| i.copy_of.is_some()).count(), "there": there.len(), "albums_count": albums.len(), "stacks": x.stacks.len()});
    let files: std::collections::BTreeSet<&PathBuf> = missing.iter().map(|i| &i.path).collect();
    if !files.is_empty() {
        told["missing"] = json!({"files": files.len(), "first": files.iter().take(TOLD).collect::<Vec<_>>(), "hint": "folder says where they lie now; connect the disk that they are on, or leave them: what is there comes in, and a second time brings what was missing"})
    }
    if !x.smart.is_empty() {
        told["smart_albums_not_taken_over"] = json!(x.smart.iter().take(TOLD).collect::<Vec<_>>())
    }
    if x.films > 0 {
        told["films_not_taken_over"] = json!(x.films)
    }
    if app.rehearsing(a) {
        (told["dry_run"], told["done"]) = (json!(true), json!(false));
        return Ok(told.into());
    }
    ensure!(!there.is_empty(), "none of the {} photos of {} is where the catalogue says (the first: {}). folder says where they lie now", x.images.len(), f.display(), missing[0].path.display());
    // ------------------------------------------------ files that are not here yet (a second copy of one is none of it)
    let p0 = app.project();
    let mut known: HashMap<PathBuf, Id> = HashMap::new();
    p0.media.values().filter(|m| m.info.is_still()).for_each(|m| drop(known.entry(PathBuf::from(&m.path)).or_insert(m.id)));
    let mut seen = HashSet::new();
    let new: Vec<&PathBuf> = there.iter().map(|i| &i.path).filter(|p| !known.contains_key(*p) && seen.insert(*p)).collect();
    let done = std::sync::atomic::AtomicUsize::new(0);
    let probe = |p: &&PathBuf| -> Result<Result<MediaItem>> {
        ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
        let m = pn_engine::import::item(p).and_then(|m| { ensure!(m.info.is_still(), "it is no photo"); Ok(m) });
        (c.progress)(0.02 + 0.3 * done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f64 / new.len() as f64, "reading photos");
        Ok(m)
    };
    let read: Vec<Result<MediaItem>> = new.par_iter().map(probe).collect::<Result<_>>()?;
    let failed: Vec<Value> = new.iter().zip(&read).filter_map(|(p, r)| Some(json!({"path": p, "error": format!("{:#}", r.as_ref().err()?)}))).collect();
    // ------------------------------------------------ what was said of them and done to them (what is here already stays as it is, unless it is asked for again)
    let again = a.bool("again") == Some(true);
    let fresh: HashMap<i64, &Image> = there.iter().filter(|i| again && i.copy_of.is_none() || !known.contains_key(&i.path)).map(|i| (i.id, *i)).collect();
    let (mut words, mut edits): (HashMap<i64, Xmp>, HashMap<i64, (said::Said, Option<u8>)>) = Default::default();
    (c.progress)(0.33, "reading edits");
    cat.said(&mut |id, w, e| {
        ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
        let Some(i) = fresh.get(&id) else { return Ok(()) };
        w.map(|w| words.insert(id, w));
        if let Some(e) = e {
            let s = said::read(&e.settings, pn_media::is_raw_photo(&i.path));
            edits.insert(id, (s, i.orientation.or(e.orientation)));
        }
        Ok(())
    })?;
    let mut odd: std::collections::BTreeSet<&String> = Default::default();
    (c.progress)(0.4, "making albums");
    let begins = a.bool("plain") != Some(true);
    let mut whites: HashMap<Id, [f64; 2]> = HashMap::new();
    let items = std::cell::RefCell::new(read.into_iter().flatten().collect::<Vec<MediaItem>>());
    struct Came {
        albums: Vec<Id>,
        new: usize,
        put: Option<Put>,
        edits: usize,
        sets: usize,
    }
    let (came, info) = app.batch(a, "Take over a catalogue", || {
        // image of the catalogue: item here
        let ((of, albums, sets), _) = app.mutate(a, "Photos and albums", |p| {
            let mut at = known.clone();
            for m in items.borrow_mut().drain(..) {
                let f = PathBuf::from(&m.path);
                at.insert(f, p.add_media(m));
            }
            let mut of: HashMap<i64, Id> = there.iter().filter(|i| i.copy_of.is_none()).filter_map(|i| Some((i.id, *at.get(&i.path)?))).collect();
            let copies: Vec<(i64, Id)> = there.iter().filter(|i| i.copy_of.is_some() && fresh.contains_key(&i.id)).filter_map(|i| Some((i.id, *at.get(&i.path)?))).collect();
            for (i, m) in copies {
                of.insert(i, ed::second(p, m));
            }
            for (id, i) in &fresh {
                let Some(m) = of.get(id) else { continue };
                let m = p.media_mut(*m)?;
                let w = words.get(id).cloned().unwrap_or_default();
                info::take(m, &Xmp { rating: Some(i.rating), label: i.label.clone().or(w.label), keywords: Some(i.keywords.clone()).filter(|k| !k.is_empty()).or(w.keywords), ..w });
                if i.pick > 0 {
                    m.flags = pn_model::flags_of(m.flags.iter().copied().chain([pn_model::LabelColor::Green]))
                }
            }
            // (all of one frame: what lies over a photo goes by it)
            let all: Vec<Arc<MediaItem>> = of.values().filter_map(|m| p.media.get(m).cloned()).collect();
            let size = frame(a, &all)?;
            let top = bin(p, &name, 0);
            let mut out = vec![];
            for x in &albums {
                let mut within = top;
                for s in &x.within {
                    within = bin(p, s, within)
                }
                let there = p.sequences.glances().find(|q| q.album && q.bin == within && q.name == x.name).map(|q| q.id);
                let has: HashSet<Id> = there.and_then(|s| p.seq(s)).iter().flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).map(|c| c.media).collect();
                let mut once = HashSet::new();
                // (copies follow their photo where only that one is named)
                let ids: Vec<Id> = x.images.iter().filter_map(|i| of.get(i).copied()).filter(|m| !has.contains(m) && once.insert(*m)).collect();
                let photos: Vec<Arc<MediaItem>> = ids.iter().filter_map(|m| p.media.get(m).cloned()).collect();
                if photos.is_empty() {
                    out.extend(there);
                    continue;
                }
                let s = there.unwrap_or_else(|| made(p, &x.name, size));
                p.seq_mut(s)?.bin = within;
                lay(p, s, &photos)?;
                out.push(s)
            }
            // rejected photos are not shown, and keep their stars
            let off: HashSet<Id> = fresh.values().filter(|i| i.pick < 0).filter_map(|i| of.get(&i.id).copied()).collect();
            let hidden: Vec<(Id, Id)> = out.iter().filter_map(|s| p.seq(*s)).flat_map(|s| s.video.iter().flat_map(|t| &t.clips).filter(|c| off.contains(&c.media)).map(move |c| (s.id, c.id))).collect();
            for (s, c) in hidden {
                p.clip_mut(s, c)?.enabled = false
            }
            // what lay on each other is a set, and each photo keeps its own edit
            let mut sets = 0;
            for v in x.stacks.iter().filter(|v| v.iter().all(|i| fresh.contains_key(i) || !of.contains_key(i))) {
                let ids: Vec<Id> = v.iter().filter_map(|i| of.get(i).copied()).collect();
                let best = out.iter().filter_map(|s| p.seq(*s)).map(|s| (s.id, s.video.iter().flat_map(|t| &t.clips).filter(|c| ids.contains(&c.media)).map(|c| c.id).collect::<Vec<_>>())).max_by_key(|x| x.1.len());
                if let Some((s, clips)) = best.filter(|b| b.1.len() > 1) {
                    let g = ed::group_clips(p, s, &clips, None, "")?;
                    sets::shared(p, g)?;
                    sets += 1
                }
            }
            Ok((of, out, sets))
        })?;
        (c.progress)(0.5, "taking over edits");
        let p = app.project();
        let mut photo: HashMap<Id, Photo> = HashMap::new();
        for s in albums.iter().filter_map(|s| p.seq(*s)) {
            s.video.iter().flat_map(|t| &t.clips).for_each(|k| drop(photo.entry(k.media).or_insert_with(|| (s.clone(), k.clone()))))
        }
        // camera RAW is made like the picture of its camera as it was shot: the light that it is developed for comes after that, or it would be taken back
        let later = |m: &Id| begins && p.media.get(m).is_some_and(|m| m.is_raw_photo()) && photo.get(m).is_some_and(|x| sets::has(&x.1, sets::START).is_none());
        let n = edits.iter().filter(|e| of.contains_key(e.0) && !e.1.0.is_nothing()).count();
        for (i, (said, _)) in &mut edits {
            if let Some(m) = of.get(i).filter(|m| later(m)) {
                whites.extend(said.white.take().map(|w| (*m, w)))
            }
        }
        let all: Vec<Edit> = std::mem::take(&mut edits).into_iter().filter(|e| !e.1.0.is_nothing()).filter_map(|(i, (said, orientation))| Some(Edit { photo: photo.get(of.get(&i)?)?.clone(), said, orientation })).collect();
        let put = if all.is_empty() { None } else { Some(put(app, c, a, "Take over edits", all)?) };
        Ok(Came { albums, new: of.keys().filter(|i| fresh.contains_key(i)).count(), put, edits: n, sets })
    })?;
    // (the white balance of each photo as it came in: what a person gives one meanwhile is theirs)
    let came_as: HashMap<Id, (u16, i16)> = app.project().media.values().map(|m| (m.id, (m.decode.raw.kelvin, m.decode.raw.tint))).collect();
    for i in fresh.values() {
        odd.extend(i.label.iter().filter(|l| info::label(l).is_none()))
    }
    // ------------------------------------------------ what takes its time, with everything there already
    let p = app.project();
    let raw: Vec<String> = {
        let mut once = HashSet::new();
        let is = |k: &&ClipRef| sets::has(k, sets::START).is_none() && p.media.get(&k.media).is_some_and(|m| m.is_raw_photo() && !m.offline);
        came.albums.iter().filter_map(|s| p.seq(*s)).flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).filter(is).filter(|k| once.insert(k.media)).map(|k| cid(k.id)).collect()
    };
    // the step that the light is put into
    let mut last = info["rev"].as_u64();
    let (mut begun, mut not_begun) = (0, None);
    if begins {
        for part in raw.chunks(500) {
            let (from, n) = (begun as f64, raw.len() as f64);
            let progress = |x: f64, t: &str| (c.progress)(0.55 + 0.4 * (from + x * part.len() as f64) / n, t);
            let inner = Ctx { progress: &progress, ..*c };
            match Args::new(json!({"op": "auto", "ids": part})).and_then(|a| sets::auto_in(app, &inner, &a, app.project(), false)) {
                Ok(o) => {
                    begun += part.len();
                    last = o.json["rev"].as_u64().or(last)
                }
                Err(e) => {
                    not_begun = Some(format!("{e:#}"));
                    break;
                }
            }
        }
    }
    // (also where that was stopped)
    if !whites.is_empty() {
        let light = |p: &mut Project| -> Result<()> {
            for (m, [k, t]) in &whites {
                if p.media.get(m).is_none_or(|x| came_as.get(m) != Some(&(x.decode.raw.kelvin, x.decode.raw.tint))) {
                    continue;
                }
                let m = p.media_mut(*m)?;
                decode::set_json(m, "raw_temperature", &json!(k))?;
                decode::set_json(m, "raw_tint", &json!(t))?
            }
            Ok(())
        };
        // it is no step of its own, unless something else was done meanwhile
        let same = last.is_some_and(|rev| app.engine.doc.amend(rev, light).is_ok_and(|done| done));
        if !same {
            app.mutate(a, "White balance", light)?;
        }
    }
    let masked = came.put.as_ref().map_or(vec![], |p| p.masked.clone());
    if !masked.is_empty() && !(c.cancelled)() {
        (c.progress)(0.96, "looking for what masks are of");
        parts::find(app, c, &masked)
    }
    let p = app.project();
    let rows: Vec<Value> = came.albums.iter().filter_map(|s| p.seq(*s)).take(TOLD).map(|s| json!({"album": format!("timeline:{}", s.id), "name": s.name, "photos": of_album(&p, s).len()})).collect();
    let mut o = with(told, json!({"albums": rows, "came": came.new, "were_there": there.len() - fresh.len(), "edits": came.edits, "sets": came.sets, "as_the_camera_showed_it": begun}));
    if let Some(x) = &came.put {
        o["not_taken_over"] = left(&x.not)
    }
    if let Some(e) = not_begun {
        o["not_developed"] = json!(format!("{} photos of camera RAW do not begin as their camera showed them: {e}. photo(op=auto) does it", raw.len() - begun))
    }
    if !odd.is_empty() {
        o["labels_not_known"] = json!(odd)
    }
    if !failed.is_empty() {
        (o["failed_count"], o["failed"]) = (json!(failed.len()), json!(failed.into_iter().take(TOLD).collect::<Vec<_>>()))
    }
    Ok(with(info, o).into())
}
