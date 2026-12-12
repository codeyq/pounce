//! `privacy`: faces, number plates and screens are found and followed, shown for review, and covered by ordinary nodes with windows that follow them.
use super::*;
use pn_vision::apple;
use pn_vision::faces::{self, FaceTracker};
use pn_vision::frames::{Order, Want, read};
use pn_vision::geom::Box2;
use pn_vision::object::{BoxSample, BoxTrack};
use pn_vision::track::{Dof, Status, WindowBase};
use std::collections::BTreeMap;

pub(crate) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "privacy", title: "Cover faces, plates and screens", zh: "隐私打码", core: false, ro: false, destr: false, idem: false, ops: &["find", "apply", "check", "list", "remove"],
            desc: "Makes people, number plates and what screens show unrecognisable, after a review. op=find(clips, kinds: [faces, plates, screens]) looks at every frame (every second one above 40 fps), follows what it finds and returns a review (\"review:2\") with one entry per person (person:1 is the same person in all clips, as far as that can be told), per plate and per screen (a monitor, a telephone, a television set that shows something), when each is seen, and a numbered picture of each: look at it, nothing is changed; maybe:1 is flat and shows something, and may be a screen without a dark frame, a sheet of paper, a poster or a sign ; apply(review, exclude: [\"person:1\"], only? (what may be a screen is covered when it is named here), style=mosaic|blur, strength 0..100, margin) adds a node per entry and clip whose window follows it and is closed where it is not seen; ordinary nodes, one undoable step ; check(clips, kinds?) judges every finished picture by itself, with places that it reads in the same pictures without the covers: faces, and plates and screens where one is covered, of which something is still seen; pass only when every picture was judged (not_judged says which were not, where and why: also what may be a screen or a plate and is seen; step > 1 is never a pass): do this before delivery ; list(clips) what is covered ; remove(clips) takes these nodes out. Detectors miss things (profiles, small or blurred faces, unusual plates, screens at a flat angle or out of focus), and take a framed picture for a screen: the review says what was found, not what is there.",
            schema: || obj(json!({"clips": clips_s(), "kinds": strs("faces, plates, screens (default faces)."), "review": st("review:<n> of find."), "exclude": strs("Entries that stay visible: person:1, plate:2, screen:1."), "only": strs("Only these entries (also maybe:1, which is left out otherwise)."), "style": en(&["mosaic", "blur"], "How it is covered (default mosaic)."), "strength": num("0..100, default 60."), "margin": num("Room around, share of the size (default 0.45, of screens 0.08)."), "step": int("find and check: every n-th frame."), "timeline": tl_s()})), run }.into(),
    ]
}
/// Nodes of this command are known by their label.
const MARK: &str = "Privacy: ";
/// Nodes of one clip.
const MOST: usize = 24;
/// Entries that may be screens: covered when they are named.
const MAYBE: &str = "maybe:";
const WHAT_IT_MAY_BE: &str = "it is flat and shows something: a screen without a dark frame, a sheet of paper, a poster or a sign";
/// In so many pictures that were looked at something that may be a screen is seen at least: what is there in one or two is a pattern.
const LASTS: usize = 3;

/// Something that is followed through a clip: places in the source picture by number of the shown frame.
#[derive(Clone)]
struct Seen {
    clip: Id,
    entry: String,
    /// (number of the shown frame, box in the source picture)
    at: Vec<(usize, Box2)>,
    confidence: f32,
    text: String,
}
struct Review {
    n: u64,
    project: String,
    seq: Id,
    seen: Vec<Seen>,
    /// What each clip was when it was looked at.
    clips: BTreeMap<Id, ClipRef>,
    /// And of which recording it was.
    files: BTreeMap<Id, u64>,
}
static REVIEWS: Mutex<(u64, Vec<Arc<Review>>)> = Mutex::new((0, vec![]));

/// A line of text that looks like a number plate: a few letters and digits, wider than high.
fn plate(t: &apple::TextLine, aspect: f32) -> bool {
    let s: String = t.text.chars().filter(|c| c.is_alphanumeric()).collect();
    let n = s.chars().count();
    let digits = s.chars().filter(|c| c.is_ascii_digit()).count();
    let letters = s.chars().filter(|c| c.is_alphabetic()).count();
    let upper = !t.text.chars().any(|c| c.is_ascii_lowercase());
    let k = t.bounds.w * aspect / t.bounds.h.max(1e-4);
    (5..=9).contains(&n) && digits >= 2 && letters >= 1 && upper && (1.6..9.0).contains(&k)
}
fn kinds_of(a: &Args) -> Result<Vec<String>> {
    let kinds = a.strings("kinds");
    for k in &kinds {
        ensure!(matches!(k.as_str(), "faces" | "plates" | "screens"), "kinds: there is no '{k}'; faces, plates and screens can be found");
    }
    Ok(kinds)
}
fn find(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let ids = a.need_clips("clips", app, &seq)?;
    let kinds = kinds_of(a)?;
    let on = |k: &str| kinds.is_empty() && k == "faces" || kinds.iter().any(|x| x == k);
    let mut shots = vec![];
    let mut skipped = vec![];
    for id in &ids {
        // sound and titles have no faces of their own
        if let Some(f) = seq.find(*id).filter(|f| f.0.kind != TrackKind::Video) {
            skipped.push(format!("clip:{id} on {} is no picture (sound and subtitles have no faces)", seq.track_label(f.0.id)));
            continue;
        }
        match Shot::seen(app, &seq, *id) {
            Ok(s) => shots.push(s),
            Err(e) => skipped.push(format!("{e:#}")),
        }
    }
    ensure!(!shots.is_empty(), "none of the clips shows footage: {}", skipped.join("; "));
    let mut tracks: Vec<(usize, faces::FaceTrack)> = vec![];
    let mut read_plates: Vec<(usize, covering::Path)> = vec![];
    let mut glass: Vec<(usize, covering::Path, bool)> = vec![];
    let work = shares(shots.iter().map(|s| {
        let (first, last) = s.used();
        (last - first) as f64
    }));
    for ((i, s), (from, to)) in shots.iter().enumerate().zip(work) {
        let part = Part { c, what: format!("looking for {} in {}", if kinds.is_empty() { "faces".into() } else { kinds.join(" and ") }, s.f.media.name), from, to };
        let (first, last) = s.used();
        let step = a.u32("step").unwrap_or(if s.f.fps() > 40.0 { 2 } else { 1 });
        let mut t = FaceTracker::new(s.f.media.pictured());
        let mut text: Vec<(i64, Vec<apple::TextLine>)> = vec![];
        let mut lit: Vec<(i64, Vec<apple::TextLine>)> = vec![];
        let aspect = (s.f.size().0 / s.f.size().1) as f32;
        part.run(|ctl| {
            read(&s.f.src, Order::new(first, last).every(step), &Want::picture(1920, s.f.view()), ctl, |f| {
                let p = f.picture.context("no picture")?;
                if on("faces") {
                    t.add(f.index, &p, &apple::faces(&p, true, true)?)?;
                }
                // every text: a part of a plate, at the edge of the picture or behind something, is no plate by itself
                if on("plates") {
                    text.push((f.index, apple::text(&p, &["en-US", "zh-Hans"], true, None)?));
                }
                if on("screens") {
                    lit.push((f.index, pn_vision::screens::offered(&p)?.iter().map(covering::screen).collect()));
                }
                Ok(true)
            })
        })?;
        tracks.extend(t.finish().into_iter().map(|t| (i, t)));
        for o in covering::paths(s.f.fps(), &text, |l| plate(l, aspect)) {
            // one reading of little confidence is a pattern
            if o.at.len() > 1 || o.sure >= 0.5 {
                read_plates.push((i, o));
            }
        }
        // what looks like one in a single picture is a pattern, if it does not look much like one
        for o in covering::paths(s.f.fps(), &lit, |_| true) {
            let is = o.is_screen();
            if is && (o.at.len() > 1 || o.sure >= 0.8) || !is && o.at.len() >= lit.len().min(LASTS) {
                glass.push((i, o, is));
            }
        }
    }
    // the same person everywhere
    let who = faces::group(&tracks.iter().map(|t| t.1.clone()).collect::<Vec<_>>(), &Default::default());
    let mut seen: Vec<Seen> = vec![];
    let ctl = Ctl { progress: &|_| {}, cancelled: &|| (c.cancelled)() };
    for ((i, t), p) in tracks.iter().zip(&who) {
        let s = &shots[*i];
        // one sighting of little confidence is a pattern in the leaves (a photo has no more than one)
        let sure = if s.f.media.info.is_still() { 0.4 } else { 0.75 };
        if t.samples.is_empty() || t.samples.len() < 2 && t.samples.iter().all(|x| x.confidence < sure) {
            continue;
        }
        let at = on_clip(s, &covering::complete(s, &t.samples.iter().map(|x| (x.frame, x.bounds)).collect::<Vec<_>>(), &ctl)?);
        if at.is_empty() {
            continue;
        }
        let confidence = t.samples.iter().map(|x| x.confidence).sum::<f32>() / t.samples.len().max(1) as f32;
        seen.push(Seen { clip: s.clip.id, entry: format!("person:{}", p + 1), at, confidence, text: String::new() });
    }
    for (i, o) in read_plates {
        let s = &shots[i];
        let at = on_clip(s, &covering::complete(s, &o.at, &ctl)?);
        if !at.is_empty() {
            let n = seen.iter().filter(|x| x.entry.starts_with("plate:")).count() + 1;
            seen.push(Seen { clip: s.clip.id, entry: format!("plate:{n}"), at, confidence: o.sure, text: o.text });
        }
    }
    for (i, o, is) in glass {
        let s = &shots[i];
        let at = on_clip(s, &covering::complete(s, &o.at, &ctl)?);
        if !at.is_empty() {
            let of = if is { "screen:" } else { MAYBE };
            let n = seen.iter().filter(|x| x.entry.starts_with(of)).count() + 1;
            seen.push(Seen { clip: s.clip.id, entry: format!("{of}{n}"), at, confidence: o.sure, text: String::new() });
        }
    }
    let images = sheet(&shots, &seen)?;
    let mut by: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for x in &seen {
        let s = shots.iter().find(|s| s.clip.id == x.clip).context("clip")?;
        let (f, l) = (x.at.first().map_or(0, |v| v.0), x.at.last().map_or(0, |v| v.0));
        // the largest view of it, for whoever looks at it
        let best = x.at.iter().max_by(|p, q| (p.1.w * p.1.h).total_cmp(&(q.1.w * q.1.h))).copied().unwrap_or((f, Box2::FULL));
        let b = best.1;
        let shown = json!({"media": mid(s.f.media.id), "s": s.f.secs(s.shows[best.0].2), "at": s.time(best.0), "box": [round(b.x as f64, 4), round(b.y as f64, 4), round(b.w as f64, 4), round(b.h as f64, 4)]});
        let mut o = json!({"clip": cid(x.clip), "best": shown, "from": s.time(f), "to": s.time(l), "seen_in_frames": x.at.len(), "confidence": round(x.confidence as f64, 2)});
        if !x.text.is_empty() {
            o["text"] = json!(x.text);
        }
        by.entry(x.entry.clone()).or_default().push(o);
    }
    let entries: Vec<Value> = by.into_iter().map(|(k, v)| if maybe(&k) { json!({"entry": k, "seen": v, "what": WHAT_IT_MAY_BE}) } else { json!({"entry": k, "seen": v}) }).collect();
    let covers: std::collections::BTreeSet<String> = seen.iter().map(|x| x.entry.clone()).filter(|e| !maybe(e)).collect();
    let entries_maybe = seen.iter().any(|x| maybe(&x.entry));
    let n = {
        let mut l = REVIEWS.lock();
        l.0 += 1;
        let r = Review { n: l.0, project: app.project().uuid.clone(), seq: seq.id, seen, clips: shots.iter().map(|s| (s.clip.id, s.clip.clone())).collect(), files: shots.iter().map(|s| (s.clip.id, s.f.media.info.stamp())).collect() };
        let n = r.n;
        l.1.push(Arc::new(r));
        if l.1.len() > 20 {
            l.1.remove(0);
        }
        n
    };
    let mut o = json!({"review": format!("review:{n}"), "entries": entries, "covers": covers, "clips": shots.len(), "note": "Nothing was changed. Look at the pictures; privacy(op=apply, review, exclude) covers the entries. Grouping by person is a suggestion: what is covered is decided per entry."});
    if entries_maybe {
        o["note"] = json!(format!("{} What may be a screen (maybe:1) is covered when only names it.", o["note"].as_str().unwrap_or_default()));
    }
    if !skipped.is_empty() {
        o["skipped"] = json!(skipped);
    }
    Ok(Out { json: o, images })
}
/// Places by source frame -> by number of the shown frame.
pub(super) fn on_clip(s: &Shot, v: &[(i64, Box2)]) -> Vec<(usize, Box2)> {
    s.shows.iter().enumerate().filter_map(|(i, x)| v.binary_search_by_key(&x.2, |y| y.0).ok().map(|k| (i, v[k].1))).collect()
}
/// One picture of every entry, numbered with its name.
fn sheet(shots: &[Shot], seen: &[Seen]) -> Result<Vec<Image>> {
    let mut tiles = vec![];
    let mut done: Vec<&str> = vec![];
    for x in seen {
        if done.contains(&x.entry.as_str()) || tiles.len() >= 24 {
            continue;
        }
        done.push(&x.entry);
        let Some(s) = shots.iter().find(|s| s.clip.id == x.clip) else { continue };
        // the largest view of it
        let Some((i, b)) = x.at.iter().max_by(|p, q| (p.1.w * p.1.h).total_cmp(&(q.1.w * q.1.h))) else { continue };
        let p = pn_vision::frames::grab(&s.f.src, s.shows[*i].2, &Want::picture(1280, s.f.view()))?.picture.context("no picture")?;
        let k = p.w as f32 / p.h as f32;
        // a square around it
        let side = (b.w * k).max(b.h) * 2.2;
        let c = b.center();
        let crop = p.crop(&Box2::new(c[0] - side / k / 2.0, c[1] - side / 2.0, side / k, side));
        const N: u32 = 160;
        let rgb = crop.rgb();
        let px = (0..N * N)
            .map(|q| {
                let (u, v) = (((q % N) * crop.w / N).min(crop.w - 1), ((q / N) * crop.h / N).min(crop.h - 1));
                let o = ((v * crop.w + u) * 3) as usize;
                [rgb[o] as f32 / 255.0, rgb[o + 1] as f32 / 255.0, rgb[o + 2] as f32 / 255.0, 1.0]
            })
            .collect();
        let mut img = pn_media::Image { w: N, h: N, px, color_space: "rec709".into() };
        super::super::story::glyphs::draw(&mut img, &x.entry, 0, 0, 1);
        tiles.push(img);
    }
    if tiles.is_empty() {
        return Ok(vec![]);
    }
    let cols = tiles.len().min(6);
    let img = super::super::view::tile(&tiles, cols, 4);
    Ok(vec![Image { bytes: pn_media::encode_image(&img, pn_media::ImageFormat::Jpeg, 0.88)?, mime: "image/jpeg", label: "entries by name".into() }])
}
fn reviewed(app: &App, a: &Args) -> Result<Arc<Review>> {
    let s = a.need("review")?;
    let n: u64 = s.strip_prefix("review:").unwrap_or(s).parse().ok().with_context(|| format!("'{s}' is no review; find gives one (review:1)"))?;
    let uuid = app.project().uuid.clone();
    REVIEWS.lock().1.iter().find(|r| r.n == n && r.project == uuid).cloned().with_context(|| format!("there is no {s} (reviews are kept while Pounce runs): privacy(op=find) makes one"))
}
/// What a window has to do: box in the timeline's frame per shown frame.
fn boxes(s: &Shot, x: &Seen, margin: f32) -> Vec<(usize, Box2)> {
    x.at.iter()
        .map(|(i, b)| {
            let b = b.scaled(1.0 + 2.0 * margin);
            let m = geom::inverse(&s.to_source(*i));
            let c: Vec<P2> = [(b.x, b.y), (b.r(), b.y), (b.r(), b.b()), (b.x, b.b())].iter().map(|p| geom::apply(&m, [p.0 as f64, p.1 as f64])).collect();
            let q = geom::bounds(&c);
            (*i, Box2::new(q[0] as f32, q[1] as f32, (q[2] - q[0]) as f32, (q[3] - q[1]) as f32))
        })
        .collect()
}
/// A stretch in which something is seen without a break.
fn stretches(v: &[(usize, Box2)], gap: usize) -> Vec<Vec<(usize, Box2)>> {
    let mut out: Vec<Vec<(usize, Box2)>> = vec![];
    for x in v {
        match out.last_mut().filter(|l| l.last().is_some_and(|y| x.0 - y.0 <= gap)) {
            Some(l) => l.push(*x),
            None => out.push(vec![*x]),
        }
    }
    out
}
fn apply(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let r = reviewed(app, a)?;
    let p = app.project();
    let seq = p.seq(r.seq).cloned().context("the timeline of the review is gone")?;
    let have: Vec<String> = { let mut v: Vec<String> = r.seen.iter().map(|x| x.entry.clone()).collect(); v.sort(); v.dedup(); v };
    let (out, only) = (a.strings("exclude"), a.strings("only"));
    for x in out.iter().chain(&only) {
        ensure!(have.contains(x), "the review has no entry '{x}'. It has {}", if have.is_empty() { "none".into() } else { have.join(", ") });
    }
    let strength = a.f64("strength").unwrap_or(60.0);
    ensure!((0.0..=100.0).contains(&strength), "strength: {strength} is outside 0 to 100");
    let margin = a.f64("margin");
    ensure!(margin.is_none_or(|m| (0.0..=3.0).contains(&m)), "margin: {} is outside 0 to 3", margin.unwrap_or(0.0));
    let margin = |entry: &str| margin.unwrap_or(if screen(entry) { 0.08 } else { 0.45 }) as f32;
    let blur = a.str("style") == Some("blur");
    let todo: Vec<&Seen> = r.seen.iter().filter(|x| !out.contains(&x.entry) && if only.is_empty() { !maybe(&x.entry) } else { only.contains(&x.entry) }).collect();
    let left: std::collections::BTreeSet<&String> = r.seen.iter().map(|x| &x.entry).filter(|e| maybe(e) && only.is_empty() && !out.contains(e)).collect();
    let named = left.iter().map(|e| e.as_str()).collect::<Vec<_>>().join(", ");
    ensure!(!todo.is_empty() || !left.is_empty(), "nothing is left to cover");
    ensure!(!todo.is_empty(), "nothing is left to cover but what may be a screen: look at the pictures of the review, and name in only what is one ({named})");
    let mut notes = vec![];
    if !left.is_empty() {
        notes.push(format!("{named}: {WHAT_IT_MAY_BE}; not covered, only=[…] covers what is named"));
    }
    // what is written, worked out before anything is touched
    struct Make {
        clip: Id,
        name: String,
        windows: Vec<(Window, f32)>,
    }
    let mut make: Vec<Make> = vec![];
    for (id, was) in &r.clips {
        let own: Vec<&&Seen> = todo.iter().filter(|x| x.clip == *id).collect();
        if own.is_empty() {
            continue;
        }
        ensure!(!(c.cancelled)(), "cancelled");
        let s = Shot::seen(app, &seq, *id).with_context(|| format!("clip:{id} of the review"))?;
        let same = (s.clip.media, s.clip.src_in, s.clip.dur, s.clip.speed.to_bits(), s.clip.reverse) == (was.media, was.src_in, was.dur, was.speed.to_bits(), was.reverse);
        let same = same && r.files.get(id).is_none_or(|f| *f == s.f.media.info.stamp());
        ensure!(same, "clip:{id} shows something else than when it was reviewed: find again");
        let mut by: BTreeMap<&str, Vec<(Window, f32)>> = BTreeMap::new();
        for x in own {
            let b = boxes(&s, x, margin(&x.entry));
            for part in stretches(&b, (s.seq.rate.fps() * 0.7) as usize) {
                let w = window(&s, &part, screen(&x.entry))?;
                by.entry(x.entry.as_str()).or_default().push(w);
            }
        }
        for (k, w) in by {
            make.push(Make { clip: *id, name: format!("{MARK}{k}"), windows: w });
        }
    }
    let count = |id: Id| make.iter().filter(|m| m.clip == id).map(|m| m.windows.len()).sum::<usize>();
    for id in r.clips.keys() {
        ensure!(count(*id) <= MOST, "clip:{id} would get {} nodes, {MOST} are the most: cover fewer entries (only), or cut the clip", count(*id));
    }
    let mut nodes = 0;
    let (_, info) = app.mutate(a, "Cover for privacy", |p| {
        for m in &make {
            // once more: what was there of this entry goes
            strip(p, seq.id, m.clip, Some(&m.name))?;
            for (w, size) in &m.windows {
                let after = p.seq(seq.id).and_then(|s| s.clip(m.clip)).and_then(|c| c.grade.as_ref()).map_or(0, |g| g.output);
                let id = ed::add_node(p, seq.id, m.clip, if blur { NodeType::Corrector } else { NodeType::Fx }, after, false, false)?;
                let wid = p.new_id();
                ed::mutate_graph(p, seq.id, m.clip, id, |g| {
                    let n = g.node_mut(id).context("node")?;
                    n.label = m.name.clone();
                    if blur {
                        n.params.set_f(schemas::node(), "blur", (20.0 + 1.8 * strength as f32).min(200.0))?;
                    } else {
                        n.fx = "mosaic".into();
                        let fx = schemas::video_fx("mosaic").context("there is no mosaic")?;
                        // about five blocks across a face at 60, and a block as large as two signs of a plate: smaller ones happen to lie like them
                        let of = if m.name[MARK.len()..].starts_with("plate:") { 2.0 } else { 1.0 };
                        let cell = (of * size * 1080.0 * (0.08 + 0.0022 * strength as f32)).clamp(4.0, 400.0);
                        n.params.set_f(fx, "size", cell)?;
                    }
                    n.windows = vec![Window { id: wid, ..w.clone() }];
                    Ok(())
                })?;
                nodes += 1;
            }
        }
        Ok(())
    })?;
    if make.iter().any(|m| m.windows.len() > 1) {
        notes.push("an entry that comes and goes has a node for every time it is seen".to_string());
    }
    notes.push("check the finished pictures: privacy(op=check, clips)".to_string());
    Ok(with(info, json!({"nodes": nodes, "entries": todo.iter().map(|x| x.entry.clone()).collect::<std::collections::BTreeSet<_>>(), "left_visible": out.iter().chain(left).collect::<Vec<_>>(), "notes": notes})).into())
}
fn screen(entry: &str) -> bool {
    entry.starts_with("screen:") || maybe(entry)
}
fn maybe(entry: &str) -> bool {
    entry.starts_with(MAYBE)
}
/// A circle (of a screen a rectangle) that follows a stretch of boxes, open a moment before it and after it; with the greatest height of what it covers.
fn window(s: &Shot, v: &[(usize, Box2)], flat: bool) -> Result<(Window, f32)> {
    let (first, last) = (v[0].0, v[v.len() - 1].0);
    let (from, to) = (first, last);
    let at = |i: usize| -> Box2 {
        let k = v.partition_point(|x| x.0 < i);
        match (k.checked_sub(1).map(|j| v[j]), v.get(k)) {
            (_, Some(n)) if n.0 == i => n.1,
            (Some(p), Some(n)) => p.1.lerp(&n.1, (i - p.0) as f32 / (n.0 - p.0).max(1) as f32),
            (Some(p), None) => p.1,
            (None, Some(n)) => n.1,
            _ => Box2::FULL,
        }
    };
    let raw: Vec<Box2> = (from..=to).map(at).collect();
    // where it is, as large as the largest of the neighbours: a detector that shrinks for a frame uncovers nothing
    let near = |i: usize| &raw[i.saturating_sub(3)..(i + 4).min(raw.len())];
    let big: Vec<(f32, f32)> = (0..raw.len()).map(|i| (near(i).iter().map(|b| b.w).fold(0.0, f32::max), near(i).iter().map(|b| b.h).fold(0.0, f32::max))).collect();
    // the window keeps its shape: what has to grow in one direction grows in both
    let shape = big[raw.len() / 2];
    let wide: Vec<Box2> = raw
        .iter()
        .zip(&big)
        .map(|(b, (w, h))| {
            let k = (w / shape.0.max(1e-6)).max(h / shape.1.max(1e-6));
            Box2::centered(b.center(), shape.0 * k, shape.1 * k)
        })
        .collect();
    let mid = wide.len() / 2;
    let track = BoxTrack {
        reference: (from + mid) as i64,
        aspect: s.aspect(),
        samples: wide.iter().enumerate().map(|(k, b)| BoxSample { frame: (from + k) as i64, bounds: *b, status: Status::Tracked, confidence: 1.0 }).collect(),
    };
    let plane = track.plane().context("no box")?;
    let keys: Vec<(Time, i64)> = (from..=to).map(|i| (s.shows[i].1, i as i64)).collect();
    let keys = plane.window_keys(&keys, WindowBase::default(), 2e-3);
    let b = wide[mid];
    let sc = schemas::window();
    let mut w = Window { kind: if flat { WindowType::Linear } else { WindowType::Circle }, ..Default::default() };
    let c = b.center();
    w.params.set(sc, "center", [c[0], c[1], 0.0, 0.0], None)?;
    // a circle around the box
    let (around, soft) = if flat { (1.0, 0.02) } else { (1.2, 0.12) };
    w.params.set(sc, "size", [b.w * 0.5 * around, b.h * 0.5 * around, 0.0, 0.0], None)?;
    w.params.set(sc, "softness", [soft; 4], None)?;
    keys.apply(&mut w, Dof { rotate: false, ..Dof::SIMILARITY })?;
    if from > 0 || to + 1 < s.shows.len() {
        let hold = |t: Time, v: f32| Keyframe::new(t, v).with(Interp::Hold);
        let full = sc.def("opacity").map_or(1.0, |d| d.max);
        let mut k = vec![];
        if from > 0 {
            k.push(hold(s.shows[0].1, 0.0));
        }
        k.push(hold(s.shows[from].1, full));
        if let Some(x) = s.shows.get(to + 1) {
            k.push(hold(x.1, 0.0));
        }
        w.params.set_keys(sc, "opacity", k)?;
    }
    // what comes nearer is not seen through blocks that were large enough when it was far
    Ok((w, v.iter().map(|x| x.1.h).fold(0.0, f32::max)))
}
/// Takes the nodes of this command out of a clip; `name`: only this one. Returns how many.
fn strip(p: &mut Project, seq: Id, clip: Id, name: Option<&str>) -> Result<usize> {
    let ids: Vec<Id> = p
        .seq(seq)
        .and_then(|s| s.clip(clip))
        .and_then(|c| c.grade.clone())
        .map_or(vec![], |g| g.nodes.iter().filter(|n| n.label.starts_with(MARK) && name.is_none_or(|x| n.label == x)).map(|n| n.id).collect());
    for id in &ids {
        ed::remove_node(p, seq, clip, *id)?;
    }
    Ok(ids.len())
}
fn covered(c: &Clip) -> Vec<String> {
    c.grade.iter().flat_map(|g| &g.nodes).filter(|n| n.label.starts_with(MARK)).map(|n| n.label[MARK.len()..].to_string()).collect()
}
/// A text that could be a plate, for who judges what another has found: shorter and longer than `plate`, of any form.
fn perhaps_plate(t: &apple::TextLine, aspect: f32) -> bool {
    let s: String = t.text.chars().filter(|c| c.is_alphanumeric()).collect();
    let digits = s.chars().filter(|c| c.is_ascii_digit()).count();
    let upper = !t.text.chars().any(|c| c.is_ascii_lowercase());
    let k = t.bounds.w * aspect / t.bounds.h.max(1e-4);
    plate(t, aspect) || (4..=14).contains(&s.chars().count()) && digits >= 2 && digits < s.chars().count() && upper && (1.0..16.0).contains(&k)
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Kind {
    Face,
    Plate,
    Screen,
    /// What may be a screen.
    Maybe,
}
/// What is not judged: the clip, the first and the last of its frames, why, and where (thousandths, as none has a name).
type Open = (Id, i64, i64, String, Option<[i32; 4]>);
const MAY_BE_A_SCREEN: &str = "something flat that shows something is seen: a screen without a dark frame, a sheet of paper, a poster or a sign; look at it";
const WRITING: &str = "lines of writing are seen: a page or a screen of which not all sides are in the picture; look at it";
/// Something that is seen in frames and that nobody can say what it is.
fn seen_in(id: Id, at: impl Iterator<Item = (i64, Box2)>, why: &str) -> Vec<Open> {
    at.map(|(f, b)| (id, f, f, why.to_string(), Some([b.x, b.y, b.w, b.h].map(|v| (v * 1000.0).round() as i32)))).collect()
}
/// The finished pictures are judged by themselves: what is to be covered is read in the same pictures without the covers, in every one of them, and
/// where it is there the finished picture must show nothing of it. Nothing that `find` wrote down is used.
fn check(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let ids = a.need_clips("clips", app, &seq)?;
    let kinds = kinds_of(a)?;
    // without a word: faces, and plates where one is covered
    let covers = |kind: &str| ids.iter().filter_map(|i| seq.clip(*i)).any(|k| covered(k).iter().any(|e| e.starts_with(kind)));
    let (faces, plates) = (kinds.is_empty() || kinds.iter().any(|k| k == "faces"), kinds.iter().any(|k| k == "plates") || kinds.is_empty() && covers("plate:"));
    let screens = kinds.iter().any(|k| k == "screens") || kinds.is_empty() && (covers("screen:") || covers(MAYBE));
    let (w, h) = pn_engine::Engine::fit_size(&seq, 1280, 1280);
    let step = a.i64("step").unwrap_or(1);
    let bare = {
        let mut p = (*app.project()).clone();
        for id in &ids {
            strip(&mut p, seq.id, *id, None)?;
        }
        p.seq(seq.id).cloned().context("the timeline is gone")?
    };
    let (mut found, mut read, mut shown, mut looked_at) = (vec![], vec![], vec![], 0);
    let mut open: Vec<Open> = vec![];
    let sparse = format!("only one picture of {step} was looked at");
    let place = |b: &Box2| json!([round(b.x as f64, 3), round(b.y as f64, 3), round(b.w as f64, 3), round(b.h as f64, 3)]);
    let picture = |img: &pn_media::Image| {
        let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        pn_vision::frames::Picture::from_rgb(img.w, img.h, &rgb)
    };
    let fps = seq.rate.fps();
    for (k, id) in ids.iter().enumerate() {
        let Some((t, _, clip)) = seq.find(*id) else { continue };
        if t.kind != TrackKind::Video {
            continue;
        }
        let n = seq.rate.to_frame_round(clip.dur);
        let at = |f: i64| clip.start + seq.rate.from_frame(f);
        let hidden = !covered(clip).is_empty();
        // where media are missing nobody is hidden: it is refused
        let shot = |s: &SequenceRef, f: i64| super::super::view::real(super::super::view::shot(app, s, at(f), &pn_render::RenderOpts::new(w, h))?);
        let said = |f: i64, whole: f64| {
            (c.progress)((k as f64 + whole + 0.5 * f as f64 / n.max(1) as f64) / ids.len() as f64, "looking at the finished pictures");
        };
        // what there is to cover, and what can still be read
        let mut texts: Vec<(i64, Vec<apple::TextLine>)> = vec![];
        let mut heads: Vec<(i64, Vec<apple::TextLine>)> = vec![];
        let mut lit: Vec<(i64, Vec<apple::TextLine>)> = vec![];
        let mut wrote: Vec<(i64, Box2)> = vec![];
        let mut told: Vec<(i64, Kind, Box2)> = vec![];
        for f in (0..n).step_by(step as usize) {
            ensure!(!(c.cancelled)(), "cancelled");
            said(f, 0.0);
            let img = shot(&seq, f)?;
            looked_at += 1;
            let (aspect, done) = (img.w as f32 / img.h.max(1) as f32, picture(&img));
            let plain = if hidden { picture(&shot(&bare, f)?) } else { done.clone() };
            if plates {
                for x in apple::text(&done, &["en-US", "zh-Hans"], true, None)?.into_iter().filter(|x| plate(x, aspect)) {
                    told.push((f, Kind::Plate, x.bounds));
                    read.push(json!({"clip": cid(*id), "at": time_json(&seq, at(f)), "text": x.text, "box": place(&x.bounds)}));
                }
                texts.push((f, apple::text(&plain, &["en-US", "zh-Hans"], true, None)?));
            }
            if screens {
                lit.push((f, pn_vision::screens::flats(&plain)?.iter().map(covering::screen).collect()));
                wrote.extend(pn_vision::screens::writing(&done).into_iter().map(|b| (f, b)));
            }
            if faces {
                for x in apple::faces(&done, false, false)?.into_iter().filter(|x| x.confidence >= 0.5) {
                    told.push((f, Kind::Face, x.bounds));
                    found.push(json!({"clip": cid(*id), "at": time_json(&seq, at(f)), "box": place(&x.bounds), "confidence": round(x.confidence as f64, 2)}));
                }
                // (a head is told from another by its place)
                let l = apple::faces(&plain, false, false)?.into_iter().filter(|x| x.confidence >= 0.5);
                heads.push((f, l.map(|x| apple::TextLine { text: String::new(), confidence: x.confidence, bounds: x.bounds, ..Default::default() }).collect()));
            }
        }
        if step > 1 {
            open.push((*id, 0, n - 1, sparse.clone(), None));
        }
        let glass = covering::paths(fps, &lit, |_| true);
        // writing in the finished picture, but for what is told or judged as a flat thing anyway
        let within = |o: &Box2, b: &Box2| o.intersect(b).area() > 0.6 * b.area();
        let judged = |f: i64, b: &Box2| {
            glass.iter().filter(|p| p.at.len() >= lit.len().min(2)).any(|p| p.at.iter().any(|x| x.0 == f && within(&x.1, b)))
                || !hidden && lit.iter().any(|l| l.0 == f && l.1.iter().any(|x| x.confidence >= pn_vision::screens::SURE && within(&x.bounds, b)))
        };
        open.extend(seen_in(*id, wrote.into_iter().filter(|x| !judged(x.0, &x.1)), WRITING));
        if !hidden {
            // (nothing is covered here: what is seen is seen, and what may be what is looked for is named)
            for (f, x) in lit.iter().flat_map(|l| l.1.iter().map(move |x| (l.0, x))).filter(|x| x.1.confidence >= pn_vision::screens::SURE) {
                shown.push(json!({"clip": cid(*id), "at": time_json(&seq, at(f)), "box": place(&x.bounds), "confidence": round(x.confidence as f64, 2)}));
            }
            for p in glass.iter().filter(|p| p.at.len() >= lit.len().min(2)) {
                let own = p.at.iter().filter(|x| !lit.iter().any(|l| l.0 == x.0 && l.1.iter().any(|y| y.bounds == x.1 && y.confidence >= pn_vision::screens::SURE))).copied();
                open.extend(seen_in(*id, own, MAY_BE_A_SCREEN));
            }
            let aspect = w as f32 / h.max(1) as f32;
            for p in covering::paths(fps, &texts, |x| perhaps_plate(x, aspect)) {
                let own = p.at.iter().filter(|x| texts.iter().any(|l| l.0 == x.0 && l.1.iter().any(|y| y.bounds == x.1 && !plate(y, aspect)))).copied();
                open.extend(seen_in(*id, own, &format!("a text that may be a number plate is read: {}", p.text)));
            }
            continue;
        }
        // where it is, whoever found it
        let aspect = w as f32 / h.max(1) as f32;
        let mut things: Vec<(Kind, covering::Path)> = covering::paths(fps, &texts, |x| perhaps_plate(x, aspect)).into_iter().map(|p| (Kind::Plate, p)).collect();
        things.extend(covering::paths(fps, &heads, |_| true).into_iter().map(|p| (Kind::Face, p)));
        things.extend(glass.into_iter().filter(|p| p.at.len() >= lit.len().min(2)).map(|p| (if p.is_screen() { Kind::Screen } else { Kind::Maybe }, p)));
        struct Thing {
            kind: Kind,
            at: Vec<(i64, Box2, bool, i64)>,
            speed: [f32; 2],
            floor: f32,
            look: Vec<f32>,
            text: String,
        }
        let mut things: Vec<Thing> = things.into_iter().map(|(kind, p)| Thing { kind, speed: covering::fastest(&p.at), at: covering::to_judge(&p, n, fps, step), floor: 0.0, look: vec![], text: p.text }).collect();
        let grey = |i: &pn_media::Image| -> Vec<f32> { i.px.iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).collect() };
        let pair = |f: i64| -> Result<covering::Pair> {
            let (a, b) = (shot(&bare, f)?, shot(&seq, f)?);
            Ok(covering::Pair { w: a.w as usize, h: a.h as usize, plain: grey(&a), shown: grey(&b) })
        };
        // how it looks where it is seen first: before that it is looked for backward
        for x in &mut things {
            if let Some(y) = x.at.iter().find(|y| y.2) {
                let p = pair(y.0)?;
                let floor = if matches!(x.kind, Kind::Screen | Kind::Maybe) { 0.35 * p.fine().contrast(&y.1) } else { 0.35 * p.contrast(&y.1) };
                (x.floor, x.look) = (floor.max(0.012), p.look(&y.1));
            }
        }
        for f in (0..n).step_by(step as usize) {
            if !things.iter().any(|x| x.at.iter().any(|y| y.0 == f)) {
                continue;
            }
            ensure!(!(c.cancelled)(), "cancelled");
            said(f, 0.5);
            let p = pair(f)?;
            let fine = things.iter().any(|x| matches!(x.kind, Kind::Screen | Kind::Maybe)).then(|| p.fine());
            for x in &mut things {
                let Some((_, b, seen, far)) = x.at.iter().find(|y| y.0 == f).copied() else { continue };
                if seen {
                    let l = p.look(&b);
                    if !l.is_empty() {
                        x.look = l
                    }
                }
                let of = covering::Subject { plate: x.kind == Kind::Plate, fine: fine.as_ref().filter(|_| matches!(x.kind, Kind::Screen | Kind::Maybe)), floor: x.floor, look: &x.look, speed: x.speed };
                let b = match p.judge(&of, &b, aspect, seen, far) {
                    covering::Verdict::Covered => continue,
                    covering::Verdict::Unknown => {
                        open.push((*id, f, f, "something that was seen before or after was not recognised here, and not all of where it can be is covered".into(), None));
                        continue;
                    }
                    covering::Verdict::Shown(b) => b,
                };
                if x.kind == Kind::Maybe {
                    open.extend(seen_in(*id, [(f, b)].into_iter(), MAY_BE_A_SCREEN));
                    continue;
                }
                // what a reader told already is not told twice
                if told.iter().any(|y| y.0 == f && y.1 == x.kind && y.2.intersect(&b).area() > 0.2 * y.2.area().min(b.area())) {
                    continue;
                }
                let mut o = json!({"clip": cid(*id), "at": time_json(&seq, at(f)), "box": place(&b), "part": "the picture shows some of it"});
                match x.kind {
                    Kind::Plate => {
                        o["text"] = json!(x.text);
                        read.push(o)
                    }
                    Kind::Face => found.push(o),
                    Kind::Screen | Kind::Maybe => shown.push(o),
                }
            }
        }
    }
    open.sort();
    open.dedup();
    // frame after frame, as ranges; of something that is followed with the place of where it is largest
    let mut ranges: Vec<Open> = vec![];
    for x in open {
        match ranges.iter_mut().rev().find(|y| y.0 == x.0 && y.3 == x.3 && x.1 <= y.2 + step) {
            Some(y) => {
                y.2 = y.2.max(x.2);
                y.4 = [y.4, x.4].into_iter().flatten().max_by_key(|b| b[2] as i64 * b[3] as i64);
            }
            None => ranges.push(x),
        }
    }
    // (of one picture of so many the others are not judged)
    let unjudged: std::collections::BTreeSet<(Id, i64)> = ranges.iter().flat_map(|x| { let thin = x.3 == sparse; (x.1..=x.2).filter(move |f| !thin || f % step != 0).map(move |f| (x.0, f)) }).collect();
    let list: Vec<Value> = ranges
        .iter()
        .take(20)
        .filter_map(|(id, a, b, why, at)| {
            let s = seq.clip(*id)?.start;
            let mut o = json!({"clip": cid(*id), "from": time_json(&seq, s + seq.rate.from_frame(*a)), "to": time_json(&seq, s + seq.rate.from_frame(*b)), "why": why});
            if let Some(b) = at {
                o["box"] = json!(b.map(|v| round(v as f64 / 1000.0, 3)));
            }
            Some(o)
        })
        .collect();
    let n = found.len();
    let mut o = json!({"pass": n == 0 && read.is_empty() && shown.is_empty() && ranges.is_empty(), "faces_found": n, "pictures_looked_at": looked_at, "faces": found.into_iter().take(20).collect::<Vec<_>>(), "not_judged": list, "frames_not_judged": unjudged.len(), "note": "Entries that were left visible on purpose are found as well. What is not judged is no pass: look at those frames"});
    if plates {
        (o["plates_found"], o["plates"]) = (json!(read.len()), json!(read.into_iter().take(20).collect::<Vec<_>>()));
    }
    if screens {
        (o["screens_found"], o["screens"]) = (json!(shown.len()), json!(shown.into_iter().take(20).collect::<Vec<_>>()));
    }
    Ok(o.into())
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "find" => find(app, c, a),
        "apply" => apply(app, c, a),
        "check" => check(app, c, a),
        "list" => {
            let seq = app.seq(a)?;
            let ids = if a.get("clips").is_some() { a.need_clips("clips", app, &seq)? } else { seq.video.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect() };
            let l: Vec<Value> = ids.iter().filter_map(|i| seq.clip(*i)).map(|k| (k.id, covered(k))).filter(|x| !x.1.is_empty()).map(|(i, e)| json!({"clip": cid(i), "covered": e})).collect();
            Ok(json!({"clips": l}).into())
        }
        _ => {
            let seq = app.seq(a)?;
            let ids = a.need_clips("clips", app, &seq)?;
            let (n, info) = app.mutate(a, "Uncover", |p| {
                let mut n = 0;
                for id in &ids {
                    n += strip(p, seq.id, *id, None)?
                }
                Ok(n)
            })?;
            ensure!(n > 0 || a.bool("dry_run") == Some(true), "nothing is covered in these clips");
            Ok(with(info, json!({"removed": n})).into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plates_are_told_from_other_text() {
        let t = |s: &str, w: f32, h: f32| apple::TextLine { text: s.into(), confidence: 0.9, bounds: Box2::new(0.4, 0.5, w, h), ..Default::default() };
        for s in ["京A·12345", "AB 123 CD", "8XYZ 246", "粤B12345"] {
            assert!(plate(&t(s, 0.08, 0.035), 1.78), "{s}");
        }
        for s in ["Exit 24", "STOP", "2026-11-25", "Hello World", "12345678"] {
            assert!(!plate(&t(s, 0.08, 0.035), 1.78), "{s}");
        }
        assert!(!plate(&t("AB123CD", 0.05, 0.2), 1.78), "higher than wide");
    }
    #[test]
    fn stretches_break_where_nothing_is_seen() {
        let b = Box2::new(0.1, 0.1, 0.1, 0.1);
        let v: Vec<(usize, Box2)> = (0..10).chain(40..50).map(|i| (i, b)).collect();
        assert_eq!(stretches(&v, 15).iter().map(Vec::len).collect::<Vec<_>>(), [10, 10]);
        assert_eq!(stretches(&v, 40).len(), 1);
    }
}
