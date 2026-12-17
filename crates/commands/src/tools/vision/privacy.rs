//! `privacy`: faces, number plates and screens are found and followed, shown for review, and covered by ordinary nodes with windows that follow them.
use super::*;
use pn_vision::apple;
use pn_vision::faces::{self, FaceTracker};
use pn_vision::frames::{Order, Want, read};
use pn_vision::geom::Box2;
use pn_vision::object::{BoxSample, BoxTrack};
use pn_vision::small::{Looker, SMALLEST};
use pn_vision::track::{Dof, Status, WindowBase};
use std::collections::BTreeMap;

pub(crate) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "privacy", title: "Cover faces, plates and screens", zh: "隐私打码", core: false, ro: false, destr: false, idem: false, ops: &["find", "apply", "check", "list", "remove"],
            desc: "Makes people, number plates and what screens show unrecognisable, after a review. op=find(clips, kinds: [faces, plates, screens]) looks at every frame (every second one above 40 fps), follows what it finds and returns a review (\"review:2\") with an entry per person, per plate and per screen (a monitor, a telephone, a television set that shows something), when each is seen, and pictures with their names, one for every time that an entry is seen: look at all of them, nothing is changed. person:1 is one person in all clips as far as that is sure; who may be the same one is an entry of its own (may_be). maybe:1 is flat and shows something, and may be a screen without a dark frame, a sheet of paper, a poster or a sign ; apply(review, exclude: [\"person:1\"] leaves every picture of that entry visible, [\"person:1.2\"] its second one alone; only? (what may be a screen is covered when it is named here), style=mosaic|blur, strength 0..100, margin) adds a node per entry and clip whose window follows it and is closed where it is not seen; what no picture of the review shows is covered whatever is named; ordinary nodes, one undoable step ; check(clips, kinds?, review? with exclude?: who was left visible by it is told from who is still seen) judges every finished picture by itself, with places that it reads in the same pictures without the covers: faces, and plates and screens where one is covered, of which something is still seen, and shows a picture of everybody whose face is seen (visible), so that who was not left visible is noticed; pass only when every picture was judged (not_judged says which were not, where and why: also what may be a screen or a plate and is seen; step > 1 is never a pass): do this before delivery ; list(clips) what is covered ; remove(clips) takes these nodes out. Detectors miss things (profiles, small or blurred faces, unusual plates, screens at a flat angle or out of focus), and take a framed picture for a screen: the review says what was found, not what is there.",
            schema: || obj(json!({"clips": clips_s(), "kinds": strs("faces, plates, screens (default faces)."), "review": st("review:<n> of find."), "exclude": strs("What stays visible: person:1, plate:2, screen:1; person:1.2 is one time that it is seen."), "only": strs("Only these entries (also maybe:1, which is left out otherwise)."), "style": en(&["mosaic", "blur"], "How it is covered (default mosaic)."), "strength": num("0..100, default 60."), "margin": num("Room around, share of the size (default 0.45, of screens 0.08)."), "step": int("find and check: every n-th frame."), "images": boolean("find and check: false leaves the pictures out; nothing can stay visible by a review without them."), "timeline": tl_s()})), run }.into(),
    ]
}
const PERSON: &str = "person:";
/// So the nodes of this command are called; what they are says `Node::hides`.
const MARK: &str = ed::COVER;
/// Nodes of one clip.
const MOST: usize = 24;
/// Entries that may be screens: covered when they are named.
const MAYBE: &str = "maybe:";
const WHAT_IT_MAY_BE: &str = "it is flat and shows something: a screen without a dark frame, a sheet of paper, a poster or a sign";
const SEEN_ONCE: &str = "it was seen in one picture alone, and not surely: a face, or a pattern that looks like one; it is covered unless it is left visible";
const NO_FACE: &str = "somebody is seen and no face of theirs was found: turned away, covered, half out of the picture; they are not covered: look";
/// In so many pictures that were looked at something that may be a screen is seen at least: what is there in one or two is a pattern.
const LASTS: usize = 3;

/// Pictures are looked at no larger than this along their longer side: a face that is found as surely as a large one (`SMALLEST`) is 65 points high in them.
const LARGE: u32 = 3840;
/// What is looked for as a whole (screens, writing) is looked at so large.
const WHOLE: u32 = 1920;

/// One time that something is seen in a clip: places in the source picture by number of the shown frame.
#[derive(Clone)]
struct Seen {
    clip: Id,
    entry: String,
    /// Which of the times that the entry is seen, from 1, and of how many.
    nth: usize,
    of: usize,
    /// (number of the shown frame, box in the source picture)
    at: Vec<(usize, Box2)>,
    /// Where it is seen best, and in which picture of the source.
    best: (usize, Box2),
    frame: i64,
    confidence: f32,
    text: String,
    /// Persons: the number of those that may be the same one.
    like: usize,
    /// It was seen in one picture alone, and not surely: a face, or a pattern that looks like one.
    once: bool,
    /// Its picture in the review: which image, which of its tiles, from 0. None: there was no room for it.
    picture: Option<(usize, usize)>,
}
impl Seen {
    /// `v`: where it is, by frame of the source; as far as those are shown (`of`: the numbers among which it is looked for). None: none of them is.
    fn new(s: &Shot, entry: String, v: &[(i64, Box2)], confidence: f32) -> Option<Seen> {
        let at = on_clip(s, v);
        let mut shown: BTreeMap<i64, usize> = BTreeMap::new();
        at.iter().for_each(|x| s.frames_of(x.0).for_each(|f| _ = shown.entry(f).or_insert(x.0)));
        // the largest view of it
        let best = v.iter().filter(|y| shown.contains_key(&y.0)).max_by(|p, q| (p.1.w * p.1.h).total_cmp(&(q.1.w * q.1.h)))?;
        Some(Seen { clip: s.clip.id, entry, nth: 1, of: 1, at, best: (shown[&best.0], best.1), frame: best.0, confidence, text: String::new(), like: 0, once: false, picture: None })
    }
    /// "person:1"; "person:1.2" where the entry is seen more than once.
    fn name(&self) -> String {
        if self.of > 1 { format!("{}.{}", self.entry, self.nth) } else { self.entry.clone() }
    }
    /// It is in a list of entries: by its entry, which is every time that it is seen, or by itself.
    fn named(&self, l: &[String]) -> bool {
        l.iter().any(|x| *x == self.entry || x.strip_prefix(&self.entry).and_then(|n| n.strip_prefix('.')).is_some_and(|n| n.parse() == Ok(self.nth)))
    }
}
struct Review {
    n: u64,
    project: String,
    seq: Id,
    seen: Vec<Seen>,
    /// What each clip showed when it was looked at.
    clips: BTreeMap<Id, Looked>,
    /// Where what was looked for in each of them: of what was really read, also where a clip does not show it.
    read: BTreeMap<Id, pn_model::looked::Looked>,
    /// Every clip that the timeline had then, also those that were not chosen: one that is none of them came later.
    had: std::collections::BTreeSet<Id>,
}
/// Everything that was looked at of a clip. As long as it shows this, and nothing else, the review is of what is seen; whatever makes it show more or otherwise (a trim, a transition, a speed, another
/// angle, something that was changed inside of it) changes this.
#[derive(Clone, PartialEq)]
struct Looked {
    /// The time of its keyframes and the frame, for every picture, and what is mixed with them.
    shows: Vec<(Time, i64)>,
    mixed: Vec<(usize, i64)>,
    /// The recording and how it is read; the timelines and compositions inside of it.
    media: (Id, u32, u64, pn_model::decode::Decode),
    inside: Vec<u64>,
}
impl Looked {
    fn of(app: &App, s: &Shot) -> Looked {
        let m = &s.f.media;
        Looked { shows: s.shows.iter().map(|x| (x.1, x.2)).collect(), mixed: s.mixed.clone(), media: (m.id, s.f.stream, m.info.stamp(), m.decode), inside: played::inside(&app.begun(), &s.clip) }
    }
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
    let mut skipped: Vec<Unseen> = vec![];
    for id in &ids {
        // sound and titles have no faces of their own
        if let Some(f) = seq.find(*id).filter(|f| f.0.kind != TrackKind::Video) {
            skipped.push(Unseen { clip: *id, name: name_of(app, f.2), of: "sound", why: format!("clip:{id} on {} is no picture (sound and subtitles have no faces)", seq.track_label(f.0.id)) });
            continue;
        }
        match Shot::whole(app, &seq, *id) {
            Ok(s) => shots.push(s),
            Err(e) => skipped.extend(seq.clip(*id).map(|c| Unseen::of(app, c, &e))),
        }
    }
    ensure!(!shots.is_empty(), "none of the clips shows footage: {}", skipped.iter().map(|x| x.why.as_str()).collect::<Vec<_>>().join("; "));
    // pictures of others that are drawn over a clip are in none of its own
    skipped.extend(shots.iter().filter_map(|s| {
        let m = s.clip.fx.iter().filter(|f| f.enabled).find_map(pn_model::mattes::second).or_else(|| s.drawn.as_ref()?.others().first().copied())?;
        Some(Unseen { clip: s.clip.id, name: name_of(app, &s.clip), of: "second", why: format!("clip:{}: an effect draws a second picture ({}), which was not looked at", s.clip.id, mid(m)) })
    }));
    let mut pieces: Vec<faces::Piece> = vec![];
    let mut read_plates: Vec<(usize, covering::Path)> = vec![];
    let mut bodies: Vec<(usize, i64, Box2)> = vec![];
    let mut glass: Vec<(usize, covering::Path, bool)> = vec![];
    let mut looked: BTreeMap<Id, pn_model::looked::Looked> = BTreeMap::new();
    let work = shares(shots.iter().map(|s| {
        let (first, last) = s.used();
        (last - first) as f64
    }));
    for ((i, s), (from, to)) in shots.iter().enumerate().zip(work) {
        let part = Part { c, what: format!("looking for {} in {}", if kinds.is_empty() { "faces".into() } else { kinds.join(" and ") }, s.f.media.name), from, to };
        let (first, last) = s.within(&app.begun());
        let step = a.u32("step").unwrap_or(if s.f.fps() > 40.0 { 2 } else { 1 });
        let mut until = None;
        // (each clip by itself: two that show the same part of a recording show the same person; who it is is looked at twice a second)
        let mut t = FaceTracker::closely(i as u64, (0.5 * s.f.fps() / step as f64).round() as usize);
        let rate = s.f.fps() / step as f64;
        let mut small = Looker::new(rate).with_bodies(rate);
        let mut reader = letters::Reader::new(rate);
        let mut text: Vec<(i64, Vec<apple::TextLine>)> = vec![];
        let mut lit: Vec<(i64, Vec<apple::TextLine>)> = vec![];
        let aspect = (s.f.size().0 / s.f.size().1) as f32;
        let read = part.run(|ctl| {
            read(&s.f.src, Order::new(first, last).every(step), &Want::picture(LARGE, s.f.view()), ctl, |f| {
                let p = f.picture.context("no picture")?;
                until = Some(f.index);
                if on("faces") {
                    let l = small.look(&p, true)?;
                    t.add(f.index, &p, &l.faces)?;
                    bodies.extend(l.bodies.into_iter().flatten().map(|b| (i, f.index, b)))
                }
                // every text: a part of a plate, at the edge of the picture or behind something, is no plate by itself
                if on("plates") {
                    text.push((f.index, reader.lines(&p)?));
                }
                if on("screens") {
                    lit.push((f.index, pn_vision::screens::offered(&p.shrunk(WHOLE))?.iter().map(covering::screen).collect()));
                }
                Ok(true)
            })
        });
        // (a damaged picture is passed over: there is none to look at)
        if let Some(until) = if read.is_ok() { Some(last) } else { until } {
            let kinds: Vec<&str> = pn_model::looked::KINDS.into_iter().filter(|k| on(k)).collect();
            looked.extend(pn_model::looked::Looked::at(&app.begun(), &seq, s.clip.id, &kinds, &s.parts(first, until, step)).map(|l| (s.clip.id, l)))
        }
        if let Err(e) = read {
            ensure!(!(c.cancelled)(), "cancelled");
            // (what was found before that is found)
            skipped.push(Unseen { of: "broken", ..Unseen::of(app, &s.clip, &e.context(format!("clip:{} was not looked at to its end", s.clip.id))) })
        }
        pieces.extend(t.pieces());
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
    let mut seen = people(&shots, &pieces, &Ctl { progress: &|_| {}, cancelled: &|| (c.cancelled)() })?;
    let ctl = Ctl { progress: &|_| {}, cancelled: &|| (c.cancelled)() };
    for (i, o) in read_plates {
        let s = &shots[i];
        // (one that was read once stands where it was read; it is followed close up before that says where it goes)
        let o = letters::closer(s, o, &ctl)?;
        let at = covering::complete(s, &o.at, &ctl)?;
        let n = seen.iter().filter(|x| x.entry.starts_with("plate:")).count() + 1;
        seen.extend(Seen::new(s, format!("plate:{n}"), &at, o.sure).map(|x| Seen { text: o.text, ..x }));
    }
    for (i, o, is) in glass {
        let s = &shots[i];
        let at = covering::complete(s, &o.at, &ctl)?;
        let of = if is { "screen:" } else { MAYBE };
        let n = seen.iter().filter(|x| x.entry.starts_with(of)).count() + 1;
        seen.extend(Seen::new(s, format!("{of}{n}"), &at, o.sure));
    }
    let faceless = without_a_face(&shots, &seen, &bodies);
    in_order(&mut seen, &ids);
    let person = c.actor == "person";
    // (who wants no pictures can leave nobody visible)
    let most = if a.bool("images") == Some(false) { 0 } else if person { SHEETS_OF_THE_WINDOW } else { SHEETS };
    let images = sheets(&shots, &mut seen, !person, most, &ctl)?;
    let several = images.len() > 1;
    let mut entries: Vec<Value> = vec![];
    for of in seen.chunk_by(|a, b| a.entry == b.entry) {
        let mut rows = vec![];
        for x in of {
            let s = shots.iter().find(|s| s.clip.id == x.clip).context("clip")?;
            let (f, l) = (x.at.first().map_or(0, |v| v.0), x.at.last().map_or(0, |v| v.0));
            let b = x.best.1;
            let shown = json!({"media": (s.f.media.id != 0).then(|| mid(s.f.media.id)), "s": s.f.secs(x.frame), "at": s.time(x.best.0), "box": [round(b.x as f64, 4), round(b.y as f64, 4), round(b.w as f64, 4), round(b.h as f64, 4)]});
            let mut o = json!({"clip": cid(x.clip), "best": shown, "from": s.time(f), "to": s.time(l), "seen_in_frames": x.at.len(), "confidence": round(x.confidence as f64, 2)});
            if x.of > 1 {
                o["name"] = json!(x.name());
            }
            match x.picture {
                Some((i, n)) if several || person => o["picture"] = json!([i + 1, n + 1]),
                Some(_) => {}
                None if most == 0 => {}
                None => o["picture"] = json!("none: there are too many; it cannot be left visible"),
            }
            if !x.text.is_empty() {
                o["text"] = json!(x.text);
            }
            rows.push(o);
        }
        let e = &of[0].entry;
        let mut o = json!({"entry": e, "seen": rows});
        if maybe(e) {
            o["what"] = json!(WHAT_IT_MAY_BE);
        }
        if of.iter().all(|x| x.once) {
            (o["once"], o["what"]) = (json!(true), json!(SEEN_ONCE))
        }
        let like = alike(&seen, &of[0]);
        if !like.is_empty() {
            o["may_be"] = json!(like);
        }
        entries.push(o);
    }
    let covers: std::collections::BTreeSet<String> = seen.iter().map(|x| x.entry.clone()).filter(|e| !maybe(e)).collect();
    let entries_once: std::collections::BTreeSet<String> = seen.iter().filter(|x| x.once).map(|x| x.entry.clone()).collect();
    let entries_maybe = seen.iter().any(|x| maybe(&x.entry));
    let n = {
        let mut l = REVIEWS.lock();
        l.0 += 1;
        let r = Review { n: l.0, project: app.project().uuid.clone(), seq: seq.id, seen, clips: shots.iter().map(|s| (s.clip.id, Looked::of(app, s))).collect(), read: looked, had: seq.video.iter().flat_map(|t| &t.clips).map(|c| c.id).collect() };
        let n = r.n;
        l.1.push(Arc::new(r));
        if l.1.len() > 20 {
            l.1.remove(0);
        }
        n
    };
    let mut o = json!({"review": format!("review:{n}"), "entries": entries, "covers": covers, "clips": shots.len(), "note": "Nothing was changed. Look at every picture; privacy(op=apply, review, exclude) covers the entries. An entry is one person as far as that is sure: who may be the same one (may_be) is an entry of its own. Whoever leaves an entry visible leaves every picture of it visible; person:1.2 is one of them alone."});
    if entries_maybe {
        o["note"] = json!(format!("{} What may be a screen (maybe:1) is covered when only names it.", o["note"].as_str().unwrap_or_default()));
    }
    let once: Vec<&str> = entries_once.iter().map(String::as_str).collect();
    if !once.is_empty() {
        o["seen_once"] = json!({"count": once.len(), "entries": once, "what": SEEN_ONCE});
    }
    if on("faces") {
        o["faces_from"] = looked_from();
    }
    tell_sizes(&mut o, shots.iter().map(|s| s.f.size().0).fold(LARGE as f64, f64::min), on("plates"), on("screens"));
    if !faceless.is_empty() {
        o["no_face_found"] = json!(faceless.iter().map(|(s, a, b, at)| json!({"clip": cid(shots[*s].clip.id), "name": name_of(app, &shots[*s].clip), "from": shots[*s].time(*a), "to": shots[*s].time(*b), "box": place(at), "what": NO_FACE})).collect::<Vec<_>>());
    }
    if !skipped.is_empty() {
        tell_unseen(&mut o, &skipped)
    }
    Ok(Out { json: o, images })
}
/// A clip (or something in it) that nobody looked at, for who has to look there: what it is by a word that the window knows (sound, title, made, below, away, broken, second), and why.
struct Unseen {
    clip: Id,
    name: String,
    of: &'static str,
    why: String,
}
impl Unseen {
    fn of(app: &App, c: &Clip, e: &pn_base::AnyError) -> Unseen {
        let away = app.begun().media.get(&c.media).is_some_and(|m| m.offline || !std::path::Path::new(&m.path).exists());
        let of = match c.kind {
            ClipKind::Title => "title",
            ClipKind::Generator => "made",
            ClipKind::Adjustment => "below",
            ClipKind::Media if away => "away",
            _ => "broken",
        };
        Unseen { clip: c.id, name: name_of(app, c), of, why: format!("{e:#}") }
    }
}
fn tell_unseen(o: &mut Value, l: &[Unseen]) {
    o["skipped"] = json!(l.iter().map(|x| &x.why).collect::<Vec<_>>());
    o["not_looked_at"] = json!(l.iter().map(|x| json!({"clip": cid(x.clip), "name": x.name, "is": x.of})).collect::<Vec<_>>())
}
fn name_of(app: &App, c: &Clip) -> String {
    let p = app.begun();
    let own = if c.name.is_empty() { None } else { Some(c.name.clone()) };
    own.or_else(|| p.media.get(&c.media).map(|m| m.name.clone())).or_else(|| p.seq(c.sequence).map(|s| s.name.clone())).unwrap_or_default()
}
/// Places by source frame -> by number of the shown frame; of pictures between two frames where it is in either.
pub(super) fn on_clip(s: &Shot, v: &[(i64, Box2)]) -> Vec<(usize, Box2)> {
    let at = |f: i64| v.binary_search_by_key(&f, |y| y.0).ok().map(|k| v[k].1);
    (0..s.shows.len()).filter_map(|i| Some((i, s.frames_of(i).filter_map(at).reduce(|a, b| a.union(&b))?))).collect()
}
/// Down to which size faces are looked for, for whoever has to know what no look has seen.
fn looked_from() -> Value {
    json!({"share_of_the_height": SMALLEST, "what": format!("faces are looked for from {:.0} % of the height of the picture on; whoever is smaller is found sometimes, or not: look at wide shots yourself", SMALLEST * 100.0)})
}
/// The same of plates and screens.
fn tell_sizes(o: &mut Value, wide: f64, plates: bool, screens: bool) {
    if plates {
        let least = letters::narrowest(wide);
        o["plates_from"] = json!({"share_of_the_width": least, "what": format!("plates are looked for from {:.1} % of the width of the picture on ({:.0} points); narrower ones are read sometimes, or not: look yourself", least * 100.0, least * wide.min(LARGE as f64))})
    }
    if screens {
        o["screens_from"] = json!({"share": pn_vision::screens::SMALLEST, "what": format!("screens are looked for from {:.0} % of the smaller side of the picture on: look yourself at smaller ones", pn_vision::screens::SMALLEST * 100.0)})
    }
}
/// Where somebody is seen of whom no face is an entry: (number of the shot, the first and the last shown frame, where they are largest). As whoever turns round is the same one, those that are covered
/// there, or left visible, are none of them.
fn without_a_face(shots: &[Shot], seen: &[Seen], bodies: &[(usize, i64, Box2)]) -> Vec<(usize, usize, usize, Box2)> {
    let mut out: Vec<(usize, usize, usize, Box2)> = vec![];
    for (k, s) in shots.iter().enumerate() {
        let mut by: BTreeMap<i64, Vec<Box2>> = BTreeMap::new();
        for x in seen.iter().filter(|x| x.clip == s.clip.id && x.entry.starts_with(PERSON)) {
            x.at.iter().for_each(|(i, b)| by.entry(s.shows[*i].2).or_default().push(*b))
        }
        let shown: BTreeMap<i64, usize> = s.shows.iter().enumerate().rev().map(|(i, x)| (x.2, i)).collect();
        let gap = (s.seq.rate.fps() * 1.2) as usize;
        let mut of: Vec<(usize, Box2)> = bodies.iter().filter(|b| b.0 == k).filter_map(|b| Some((*shown.get(&b.1)?, b.1, b.2))).filter(|(_, f, b)| !by.get(f).is_some_and(|l| l.iter().any(|x| theirs(b, x)))).map(|x| (x.0, x.2)).collect();
        of.sort_by_key(|x| x.0);
        for (i, b) in of {
            match out.last_mut().filter(|l| l.0 == k && i <= l.2 + gap) {
                Some(l) => (l.2, l.3) = (i, if b.area() > l.3.area() { b } else { l.3 }),
                None => out.push((k, i, i, b)),
            }
        }
    }
    out
}
/// A face that is found is that of this body: its middle lies on it, or above it (a body can begin at its shoulders).
fn theirs(body: &Box2, face: &Box2) -> bool {
    Box2::new(body.x - 0.1 * body.w, body.y - 0.4 * body.h, 1.2 * body.w, 1.5 * body.h).contains(face.center())
}
fn place(b: &Box2) -> Value {
    json!([round(b.x as f64, 3), round(b.y as f64, 3), round(b.w as f64, 3), round(b.h as f64, 3)])
}
/// Everybody that was followed. What is covered is a whole track, as it was found; who it shows can change on the way (a cut in the footage, somebody who comes in front of another): each
/// part that surely shows one person is one time that this person is seen. What looked like a face once and hardly is one too, and says so: rather one cover too many than somebody unseen.
fn people(shots: &[Shot], pieces: &[faces::Piece], ctl: &Ctl) -> Result<Vec<Seen>> {
    // (where what is seen looks otherwise from one picture to the next it is another time, with a picture of its own, also where no print tells the two apart: a cut to somebody who looks like them)
    let sights: Vec<faces::Sighting> = faces::sightings(pieces)
        .into_iter()
        .flat_map(|x| {
            let mut from = vec![x.pieces.start];
            from.extend((x.pieces.start + 1..x.pieces.end).filter(|i| !pieces[*i].goes_on));
            let to: Vec<usize> = from.iter().skip(1).copied().chain([x.pieces.end]).collect();
            from.into_iter().zip(to).map(move |(a, b)| faces::Sighting { pieces: a..b, ..x.clone() })
        })
        .collect();
    let track = |x: &faces::Sighting| { let t = &pieces[x.pieces.start].track; (t.media, t.id) };
    let mut seen = vec![];
    for of in sights.chunk_by(|a, b| track(a) == track(b)) {
        let s = &shots[track(&of[0]).0 as usize];
        let own = |x: &faces::Sighting| pieces[x.pieces.clone()].iter().flat_map(|p| &p.track.samples).cloned().collect::<Vec<_>>();
        let parts: Vec<Vec<faces::FaceSample>> = of.iter().map(own).collect();
        let all: Vec<&faces::FaceSample> = parts.iter().flatten().collect();
        // one sighting of little confidence is a pattern in the leaves (a photo has no more than one)
        let sure = if s.f.media.info.is_still() { 0.4 } else { 0.75 };
        if all.is_empty() {
            continue;
        }
        let once = all.len() < 2 && all[0].confidence < sure;
        let path = covering::complete(s, &all.iter().map(|x| (x.frame, x.bounds)).collect::<Vec<_>>(), ctl)?;
        for (k, (x, v)) in of.iter().zip(&parts).enumerate() {
            // between the last picture of one and the first of the next nobody knows which of them it is: it is both. Where the one became the other without a break (pictures that go over into
            // each other) it happened somewhere in the piece before
            let drifts = |x: &faces::Sighting| pieces[x.pieces.start].goes_on;
            let from = match k.checked_sub(1) {
                None => i64::MIN,
                Some(_) if drifts(x) => pieces[x.pieces.start - 1].track.first(),
                Some(k) => parts[k][parts[k].len() - 1].frame + 1,
            };
            let to = parts.get(k + 1).map_or(i64::MAX, |n| n[0].frame - 1);
            let part: Vec<(i64, Box2)> = path.iter().copied().filter(|y| (from..=to).contains(&y.0)).collect();
            let confidence = v.iter().map(|x| x.confidence).sum::<f32>() / v.len().max(1) as f32;
            let Some(mut o) = Seen::new(s, format!("{PERSON}{}", x.person + 1), &part, confidence) else { continue };
            // the picture of who it is: where the face was found and not where it may be, as well as it is seen, and not where it becomes another
            let own = x.pieces.len() - (x.pieces.len() > 1 && of.get(k + 1).is_some_and(drifts)) as usize;
            let own = pieces[x.pieces.clone()][..own].iter().flat_map(|p| &p.track.samples);
            let shown = faces::FaceTrack { samples: own.filter(|y| part.iter().any(|z| z.0 == y.frame) && o.at.iter().any(|z| s.frames_of(z.0).any(|f| f == y.frame))).cloned().collect(), ..Default::default() };
            if let Some(b) = shown.best()
                && let Some(i) = o.at.iter().find(|z| s.frames_of(z.0).any(|f| f == b.frame))
            {
                (o.best, o.frame) = ((i.0, b.bounds), b.frame)
            }
            (o.like, o.once) = (x.like, once);
            seen.push(o)
        }
    }
    Ok(seen)
}
/// Entries of a kind by their number, persons numbered as they appear with those that may be the same one beside them, and each time that an entry is seen by clip and time.
fn in_order(seen: &mut [Seen], clips: &[Id]) {
    let mut numbers: Vec<(usize, String)> = vec![];
    for x in seen.iter().filter(|x| x.entry.starts_with(PERSON)) {
        if !numbers.iter().any(|n| n.1 == x.entry) {
            numbers.push((x.like, x.entry.clone()))
        }
    }
    let first: Vec<usize> = numbers.iter().map(|n| n.0).collect();
    numbers.sort_by_key(|n| first.iter().position(|l| *l == n.0));
    for x in seen.iter_mut() {
        if let Some(i) = numbers.iter().position(|n| n.1 == x.entry) {
            x.entry = format!("{PERSON}{}", i + 1)
        }
    }
    let place = |e: &str| {
        let (kind, n) = e.split_once(':').unwrap_or((e, ""));
        (["person", "plate", "screen", "maybe"].iter().position(|k| *k == kind), n.parse::<usize>().unwrap_or(0))
    };
    seen.sort_by_key(|x| (place(&x.entry), clips.iter().position(|c| *c == x.clip), x.at[0].0));
    for of in seen.chunk_by_mut(|a, b| a.entry == b.entry) {
        let n = of.len();
        of.iter_mut().enumerate().for_each(|(i, x)| (x.nth, x.of) = (i + 1, n));
    }
}
/// Other entries that may be the same person.
fn alike<'a>(seen: &'a [Seen], x: &Seen) -> Vec<&'a str> {
    let mut v: Vec<&str> = seen.iter().filter(|y| x.entry.starts_with(PERSON) && y.entry.starts_with(PERSON) && y.like == x.like && y.entry != x.entry).map(|y| y.entry.as_str()).collect();
    v.dedup();
    v
}
/// A picture of what is found, with what is around it, and its name where somebody reads it there.
fn tile(p: &pn_vision::frames::Picture, b: &Box2, name: Option<&str>) -> pn_media::Image {
    let k = p.w as f32 / p.h as f32;
    // a square around it
    let side = (b.w * k).max(b.h) * 2.2;
    let c = b.center();
    let crop = p.crop(&Box2::new(c[0] - side / k / 2.0, c[1] - side / 2.0, side / k, side));
    let rgb = crop.rgb();
    let px = (0..N * N)
        .map(|q| {
            let (u, v) = (((q % N) * crop.w / N).min(crop.w - 1), ((q / N) * crop.h / N).min(crop.h - 1));
            let o = ((v * crop.w + u) * 3) as usize;
            [rgb[o] as f32 / 255.0, rgb[o + 1] as f32 / 255.0, rgb[o + 2] as f32 / 255.0, 1.0]
        })
        .collect();
    let mut img = pn_media::Image { w: N, h: N, px, color_space: "rec709".into() };
    if let Some(n) = name {
        super::super::story::glyphs::draw(&mut img, n, 0, 0, 1)
    }
    img
}
/// Tiles of a picture of the review, in rows of `COLUMNS`, their side and what is between them; and so many pictures at most: for an agent, and for the window, which shows them in a list.
const TILES: usize = 24;
const COLUMNS: usize = 6;
const N: u32 = 160;
const GAP: u32 = 4;
const SHEETS: usize = 8;
const SHEETS_OF_THE_WINDOW: usize = 60;
/// Where a tile (from 0) is in a picture of the review of this size: left, top, right, bottom as shares of it.
pub fn tile_at(i: usize, (w, h): (u32, u32)) -> [f32; 4] {
    let (x, y) = ((i % COLUMNS) as u32 * (N + GAP), (i / COLUMNS) as u32 * (N + GAP));
    [x as f32 / w as f32, y as f32 / h as f32, (x + N) as f32 / w as f32, (y + N) as f32 / h as f32]
}
fn joined(tiles: &[pn_media::Image], label: String) -> Result<Image> {
    let img = super::super::view::tile(tiles, COLUMNS, GAP);
    Ok(Image { bytes: pn_media::encode_image(&img, pn_media::ImageFormat::Jpeg, 0.88)?, mime: "image/jpeg", label })
}
/// Pictures of everything that was found, in its order: each time that an entry is seen has its own, as who is left visible is left visible every time.
fn sheets(shots: &[Shot], seen: &mut [Seen], named: bool, most: usize, ctl: &Ctl) -> Result<Vec<Image>> {
    let of = seen.len().div_ceil(TILES).min(most);
    let mut out = vec![];
    for (i, part) in seen.chunks_mut(TILES).take(most).enumerate() {
        let mut tiles = vec![];
        for (j, x) in part.iter_mut().enumerate() {
            ctl.check()?;
            let s = shots.iter().find(|s| s.clip.id == x.clip).context("clip")?;
            let p = pn_vision::frames::grab(&s.f.src, x.frame, &Want::picture(LARGE, s.f.view()))?.picture.context("no picture")?;
            tiles.push(tile(&p, &x.best.1, Some(x.name()).filter(|_| named).as_deref()));
            x.picture = Some((i, j));
        }
        out.push(joined(&tiles, if of > 1 { format!("entries by name, {} of {of}", i + 1) } else { "entries by name".into() })?)
    }
    Ok(out)
}
fn reviewed(app: &App, a: &Args) -> Result<Arc<Review>> {
    let s = a.need("review")?;
    let n: u64 = s.strip_prefix("review:").unwrap_or(s).parse().ok().with_context(|| format!("'{s}' is no review; find gives one (review:1)"))?;
    let uuid = app.project().uuid.clone();
    REVIEWS.lock().1.iter().find(|r| r.n == n && r.project == uuid).cloned().with_context(|| format!("there is no {s} (reviews are kept while Pounce runs): privacy(op=find) makes one"))
}
/// What a window has to do: box in the timeline's frame per shown frame, where the renderer has it (`Lies`): through its transform, its lens, its stabiliser, its sizing.
fn boxes(s: &Shot, x: &Seen, margin: f32) -> Vec<(usize, Box2)> {
    let round = |i: usize, b: &Box2| -> Option<Box2> {
        let b = b.scaled(1.0 + 2.0 * margin);
        let [l, t, r, b] = s.lies(i)?.holds([b.x, b.y, b.r(), b.b()].map(|v| v as f64))?;
        Some(Box2::new(l as f32, t as f32, (r - l) as f32, (b - t) as f32))
    };
    x.at.iter().filter_map(|(i, b)| Some((*i, round(*i, b)?))).collect()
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
    let have: Vec<&str> = r.seen.iter().map(|x| x.entry.as_str()).collect::<Vec<_>>().chunk_by(|a, b| a == b).map(|v| v[0]).collect();
    let (out, only) = (a.strings("exclude"), a.strings("only"));
    for x in out.iter().chain(&only) {
        ensure!(r.seen.iter().any(|y| y.named(std::slice::from_ref(x))), "the review has no entry '{x}'. It has {}", if have.is_empty() { "none".into() } else { have.join(", ") });
    }
    let strength = a.f64("strength").unwrap_or(60.0);
    ensure!((0.0..=100.0).contains(&strength), "strength: {strength} is outside 0 to 100");
    let margin = a.f64("margin");
    ensure!(margin.is_none_or(|m| (0.0..=3.0).contains(&m)), "margin: {} is outside 0 to 3", margin.unwrap_or(0.0));
    let margin = |entry: &str| margin.unwrap_or(if screen(entry) { 0.08 } else { 0.45 }) as f32;
    let blur = a.str("style") == Some("blur");
    // what no picture of the review shows nobody has looked at: it is covered, whoever is named
    let unseen = |x: &Seen| x.picture.is_none() && !maybe(&x.entry);
    let covers = |x: &Seen| unseen(x) || !x.named(&out) && if only.is_empty() { !maybe(&x.entry) } else { x.named(&only) };
    // somebody said what becomes of it
    let decided = |x: &Seen| covers(x) || x.named(&out) || only.is_empty() && !maybe(&x.entry);
    let todo: Vec<&Seen> = r.seen.iter().filter(|x| covers(x)).collect();
    let left: std::collections::BTreeSet<&String> = r.seen.iter().map(|x| &x.entry).filter(|e| maybe(e) && only.is_empty() && !out.contains(e)).collect();
    let named = left.iter().map(|e| e.as_str()).collect::<Vec<_>>().join(", ");
    // (where nobody was found that is written down: what comes to be seen later nobody has looked at)
    let nobody = r.seen.is_empty();
    ensure!(nobody || !todo.is_empty() || !left.is_empty(), "nothing is left to cover");
    ensure!(nobody || !todo.is_empty(), "nothing is left to cover but what may be a screen: look at the pictures of the review, and name in only what is one ({named})");
    let mut notes = vec![];
    if !left.is_empty() {
        notes.push(format!("{named}: {WHAT_IT_MAY_BE}; not covered, only=[…] covers what is named"));
    }
    let unshown = shown_by_name(r.seen.iter().filter(|x| unseen(x) && (x.named(&out) || !only.is_empty() && !x.named(&only))));
    if !unshown.is_empty() {
        notes.push(format!("{}: no picture of the review shows it, so it is covered; find with fewer clips shows it", unshown.join(", ")));
    }
    // a copy of a clip that was reviewed, or the other half of one that was cut, shows the same people, and the review knows nothing of it
    for c in seq.video.iter().flat_map(|t| &t.clips).filter(|c| c.has_source() && !r.had.contains(&c.id)) {
        let of = r.clips.keys().filter_map(|i| seq.clip(*i)).find(|k| (k.kind, k.media, k.sequence) == (c.kind, c.media, c.sequence));
        ensure!(of.is_none(), "clip:{} came after the review and shows the recording of clip:{}, which was reviewed: find again, with both", c.id, of.map_or(0, |k| k.id));
    }
    // what is written, worked out before anything is touched
    struct Make {
        clip: Id,
        name: String,
        windows: Vec<(Window, f32)>,
        /// One node has all of them.
        together: bool,
    }
    let mut make: Vec<Make> = vec![];
    // covers that were there: what they hide is decided anew here, or they stay
    let mut gone: Vec<(Id, Id)> = vec![];
    let mut still: Vec<(Id, String, Vec<usize>)> = vec![];
    for (id, was) in &r.clips {
        let here: Vec<usize> = (0..r.seen.len()).filter(|i| r.seen[*i].clip == *id).collect();
        let own: Vec<&Seen> = here.iter().map(|i| &r.seen[*i]).filter(|x| covers(x)).collect();
        let old: Vec<&Node> = seq.clip(*id).and_then(|c| c.grade.as_ref()).into_iter().flat_map(|g| &g.nodes).filter(|n| ed::is_cover(n)).collect();
        // (a clip that is gone shows nobody)
        if own.is_empty() && seq.clip(*id).is_none() {
            continue;
        }
        ensure!(!(c.cancelled)(), "cancelled");
        let s = Shot::whole(app, &seq, *id).with_context(|| format!("clip:{id} of the review"))?;
        // whoever was seen in it, and also where nobody was: what it shows now and did not then nobody has looked at
        ensure!(Looked::of(app, &s) == *was, "clip:{id} shows something else than when it was reviewed: find again");
        // (a cover is a part of the grade of the clip)
        ensure!(own.is_empty() || !(s.clip.grade_off && s.clip.kind == ClipKind::Multicam), "clip:{id}: its own grade is set aside, and a cover in it would not be seen: multicam(op=grade, clips, per=over) first");
        if p.groups.iter().any(|g| s.clip.group != 0 && g.id == s.clip.group && g.pre.as_ref().is_some_and(|g| g.nodes.iter().any(ed::moves_picture))) {
            notes.push(format!("clip:{id}: the grade of its group moves the picture before the covers are drawn, and they do not go along: look whether they lie right"))
        }
        for n in old {
            let (hides, all) = hidden(&s, n, &r.seen, &here);
            // (one of a kind that was not looked for stays, also where what it hides is not shown now)
            let asked = pn_model::looked::kinds_of(n).all(|k| r.read.get(id).is_some_and(|l| l.kind(k).is_some()));
            if all && asked && hides.iter().all(|i| decided(&r.seen[*i])) { gone.push((*id, n.id)) } else { still.push((*id, n.hides.clone(), hides)) }
        }
        // (what is seen without a break is one window, also where it is several times that somebody is seen)
        let mut by: BTreeMap<&str, Vec<(Window, f32)>> = BTreeMap::new();
        let goes_on = |a: &Seen, b: &Seen| a.entry == b.entry && a.at.last().zip(b.at.first()).is_some_and(|(l, f)| f.0 <= l.0 + 1 && near(&l.1, &f.1));
        for of in own.chunk_by(|a, b| goes_on(a, b)) {
            let mut at: BTreeMap<usize, Box2> = BTreeMap::new();
            for (i, b) in of.iter().flat_map(|x| &x.at) {
                at.entry(*i).and_modify(|o| *o = o.union(b)).or_insert(*b);
            }
            let x = Seen { at: at.into_iter().collect(), ..of[0].clone() };
            let b = boxes(&s, &x, margin(&x.entry));
            // (it is outside of what is seen of the picture all the time)
            if b.is_empty() {
                continue;
            }
            for part in stretches(&b, (s.seq.rate.fps() * 0.7) as usize) {
                let w = window(&s, &part, screen(&x.entry))?;
                by.entry(of[0].entry.as_str()).or_default().push(w);
            }
        }
        for (k, w) in by {
            make.push(Make { clip: *id, name: format!("{MARK}{k}"), windows: w, together: false });
        }
    }
    // a street full of people: more windows than a graph has nodes for share some of them, those of about the same size together (what hides the largest of them hides them all)
    for id in r.clips.keys() {
        let n: usize = make.iter().filter(|m| m.clip == *id).map(|m| m.windows.len()).sum();
        if n > MOST {
            let (own, rest): (Vec<Make>, Vec<Make>) = std::mem::take(&mut make).into_iter().partition(|m| m.clip == *id);
            make = rest;
            let mut all: Vec<(String, Window, f32)> = own.into_iter().flat_map(|m| m.windows.into_iter().map(move |(w, h)| (m.name[MARK.len()..].to_string(), w, h))).collect();
            // (plates and screens are hidden by blocks of another size than faces)
            all.sort_by(|a, b| a.0.starts_with("plate:").cmp(&b.0.starts_with("plate:")).then(a.2.total_cmp(&b.2)));
            let each = n.div_ceil(MOST - 1);
            for of in all.chunk_by(|a, b| a.0.starts_with("plate:") == b.0.starts_with("plate:")).flat_map(|v| v.chunks(each)) {
                let mut names: Vec<&str> = of.iter().map(|x| x.0.as_str()).collect();
                names.sort();
                names.dedup();
                make.push(Make { clip: *id, name: format!("{MARK}{}", names.join(", ")), windows: of.iter().map(|x| (x.1.clone(), x.2)).collect(), together: true })
            }
        }
    }
    let mut nodes = 0;
    let (_, info) = app.mutate(a, "Cover for privacy", |p| {
        for (clip, n) in &gone {
            ed::remove_node(p, seq.id, *clip, *n)?;
        }
        for m in &make {
            for of in if m.together { vec![&m.windows[..]] } else { m.windows.chunks(1).collect() } {
                let g = p.seq(seq.id).and_then(|s| s.clip(m.clip)).and_then(|c| c.grade.clone());
                // behind everything that is done to the picture; but where some of that moves it, or shows it more than once, in front of it all: it goes with what it hides then
                let after = g.as_ref().filter(|g| !g.nodes.iter().any(|n| !ed::is_cover(n) && ed::moves_picture(n))).map_or(0, |g| g.output);
                let size = of.iter().map(|w| w.1).fold(0.0, f32::max);
                let far = radius(size, strength as f32);
                let own = blur && far <= schemas::node().def("blur").map_or(0.0, |d| d.max);
                let id = ed::add_node(p, seq.id, m.clip, if own { NodeType::Corrector } else { NodeType::Fx }, after, false, false)?;
                let ids: Vec<Id> = of.iter().map(|_| p.new_id()).collect();
                ed::mutate_graph(p, seq.id, m.clip, id, |g| {
                    let n = g.node_mut(id).context("node")?;
                    (n.label, n.hides) = (m.name.clone(), m.name[MARK.len()..].into());
                    if own {
                        n.params.set_f(schemas::node(), "blur", far)?;
                    } else if blur {
                        // (a face that fills the picture: farther than the blur of a node reaches)
                        n.fx = "gaussian_blur".into();
                        n.params.set_f(schemas::video_fx("gaussian_blur").context("there is no blur")?, "radius", far)?;
                    } else {
                        n.fx = "mosaic".into();
                        let fx = schemas::video_fx("mosaic").context("there is no mosaic")?;
                        // a block as large as two signs of a plate: smaller ones happen to lie like them
                        let of = if m.name[MARK.len()..].starts_with("plate:") { 2.0 } else { 1.0 };
                        let cell = (of * size * 1080.0 * block(strength as f32)).clamp(4.0, 400.0);
                        n.params.set_f(fx, "size", cell)?;
                    }
                    n.windows = of.iter().zip(&ids).map(|(w, id)| Window { id: *id, ..w.0.clone() }).collect();
                    Ok(())
                })?;
                nodes += 1;
            }
        }
        // (what was looked at, also where nobody was: whoever makes one of them show others is told, `pn_model::looked`)
        for (id, now) in &r.read {
            let Some(c) = p.seq(seq.id).and_then(|s| s.clip(*id)) else { continue };
            let now = c.looked.as_ref().map_or_else(|| now.clone(), |l| l.and(now));
            if c.looked.as_deref() != Some(&now) {
                p.clip_mut(seq.id, *id)?.looked = Some(Arc::new(now))
            }
        }
        Ok(())
    })?;
    if make.iter().any(|m| m.windows.len() > 1 && !m.together) {
        notes.push("an entry that comes and goes has a node for every time it is seen".to_string());
    }
    if nobody {
        notes.push("nobody was found: nothing is covered, and it is written down what was looked at".to_string())
    }
    notes.push("check the finished pictures: privacy(op=check, clips)".to_string());
    let hid: Vec<usize> = still.iter().flat_map(|x| x.2.iter().copied()).collect();
    let open: Vec<(usize, &Seen)> = r.seen.iter().enumerate().filter(|x| !covers(x.1)).collect();
    let visible = shown_by_name(open.iter().filter(|x| !hid.contains(&x.0)).map(|x| x.1));
    for (e, like) in have.iter().filter(|e| todo.iter().any(|x| x.entry == **e)).filter_map(|e| Some((e, alike(&r.seen, r.seen.iter().find(|x| x.entry == **e)?)))) {
        let like: Vec<&str> = like.into_iter().filter(|l| open.iter().any(|x| x.1.entry == *l)).collect();
        if !like.is_empty() {
            notes.insert(0, format!("{e} may be {}, and is covered: look at its picture, and exclude it too if it shows the same person", like.join(", ")))
        }
    }
    if !still.is_empty() {
        let l: std::collections::BTreeSet<String> = still.iter().map(|x| format!("{} of {}", x.1, cid(x.0))).collect();
        notes.push(format!("covers that were there stay, as this review does not say what becomes of all that they hide: {}. privacy(op=remove, clips) takes them out", l.into_iter().collect::<Vec<_>>().join(", ")));
    }
    Ok(with(info, json!({"nodes": nodes, "entries": shown_by_name(todo.iter().copied()), "left_visible": visible, "notes": notes})).into())
}
/// Entries, and where not all of one is meant, the times of it that are.
fn shown_by_name<'a>(v: impl Iterator<Item = &'a Seen>) -> Vec<String> {
    let v: Vec<&Seen> = v.collect();
    v.chunk_by(|a, b| a.entry == b.entry).flat_map(|of| if of.len() == of[0].of { vec![of[0].entry.clone()] } else { of.iter().map(|x| x.name()).collect() }).collect()
}
/// The same thing in the next picture.
fn near(a: &Box2, b: &Box2) -> bool {
    a.iou(b) > 0.3
}
/// What a cover that is there hides of what was found in its clip (`here`: which of `seen` are), and whether that is all that it hides: in every picture in which it is open its middle lies on
/// one of them.
fn hidden(s: &Shot, n: &Node, seen: &[Seen], here: &[usize]) -> (Vec<usize>, bool) {
    let kind = |e: &str| (e.starts_with(PERSON), e.starts_with("plate:"));
    let mine = kind(&n.hides);
    let at: Vec<(usize, BTreeMap<usize, Box2>)> = here.iter().filter(|i| kind(&seen[**i].entry) == mine).map(|i| (*i, boxes(s, &seen[*i], 0.0).into_iter().collect())).collect();
    let sc = schemas::window();
    let (mut hides, mut all) = (std::collections::BTreeSet::new(), true);
    for w in &n.windows {
        for (i, x) in s.shows.iter().enumerate() {
            if w.params.float(sc, "opacity", x.1) <= 0.0 {
                continue;
            }
            let v = |k: &str| w.params.value(sc, k, x.1);
            let (c, d, size, k) = (v("center"), v("track_pos"), v("size"), w.params.float(sc, "track_scale", x.1));
            let b = Box2::centered([c[0] + d[0], c[1] + d[1]], 2.0 * size[0] * k, 2.0 * size[1] * k);
            // (of several there the one whose place it has)
            let best = at.iter().filter_map(|(j, v)| v.get(&i).filter(|o| o.contains(b.center())).map(|o| (o.iou(&b), *j))).max_by(|a, b| a.0.total_cmp(&b.0));
            match best {
                Some((_, j)) => _ = hides.insert(j),
                None => all = false,
            }
        }
    }
    (hides.into_iter().collect(), all)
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
    // and where it is in the pictures beside it: who runs is further on when the half of a picture between two is shown, or the other of two fields
    let raw: Vec<Box2> = (0..raw.len()).map(|i| raw[i.saturating_sub(1)..(i + 2).min(raw.len())].iter().fold(raw[i], |a, b| a.union(b))).collect();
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
/// How large a block is, as a share of the height of what it hides: about five across a face at 60, and no strength at which there are so many that somebody who knows them knows them.
fn block(strength: f32) -> f32 {
    if strength < 60.0 { 0.17 + 0.0007 * strength } else { 0.212 + 0.0022 * (strength - 60.0) }
}
/// How far a blur has to reach so that nobody is known any more, in pixels of 1080 lines: with the size of the face.
fn radius(size: f32, strength: f32) -> f32 {
    let face = size * 1080.0;
    (20.0 + 1.8 * strength).min(200.0).max(face * (0.16 + 0.0016 * strength)).min(500.0)
}
/// Takes the nodes of this command out of a clip; `name`: only this one. Returns how many.
fn strip(p: &mut Project, seq: Id, clip: Id, name: Option<&str>) -> Result<usize> {
    let ids: Vec<Id> = p
        .seq(seq)
        .and_then(|s| s.clip(clip))
        .and_then(|c| c.grade.clone())
        .map_or(vec![], |g| g.nodes.iter().filter(|n| ed::is_cover(n) && name.is_none_or(|x| n.label == x)).map(|n| n.id).collect());
    for id in &ids {
        ed::remove_node(p, seq, clip, *id)?;
    }
    Ok(ids.len())
}
fn covered(c: &Clip) -> Vec<String> {
    c.grade.iter().flat_map(|g| &g.nodes).filter(|n| ed::is_cover(n)).map(|n| n.hides.clone()).collect()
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
/// The same by a word, for who says it in the language of the window.
fn kind_of(why: &str) -> &'static str {
    match why {
        MAY_BE_A_SCREEN => "perhaps_a_screen",
        WRITING => "writing",
        NO_FACE => "no_face",
        w if w.starts_with("a text") => "perhaps_a_plate",
        w if w.starts_with("only one") => "left_out",
        _ => "lost",
    }
}
/// Something that is seen in frames and that nobody can say what it is.
fn seen_in(id: Id, at: impl Iterator<Item = (i64, Box2)>, why: &str) -> Vec<Open> {
    at.map(|(f, b)| (id, f, f, why.to_string(), Some([b.x, b.y, b.w, b.h].map(|v| (v * 1000.0).round() as i32)))).collect()
}
/// Who was left visible by a review, by frame of the timeline: where they are in the finished picture, and what they are called.
fn left_visible(app: &App, seq: &SequenceRef, a: &Args) -> Result<BTreeMap<i64, Vec<(Box2, String)>>> {
    let mut out: BTreeMap<i64, Vec<(Box2, String)>> = BTreeMap::new();
    if a.str("review").is_none() {
        ensure!(a.strings("exclude").is_empty(), "exclude names entries of a review: say which one it is");
        return Ok(out);
    }
    let (r, names) = (reviewed(app, a)?, a.strings("exclude"));
    ensure!(r.seq == seq.id, "the review is of another timeline");
    let mut shots: BTreeMap<Id, Shot> = BTreeMap::new();
    // (who has no picture in the review was covered, whatever was said)
    for x in r.seen.iter().filter(|x| x.named(&names) && x.picture.is_some() && seq.clip(x.clip).is_some()) {
        if let std::collections::btree_map::Entry::Vacant(v) = shots.entry(x.clip) {
            let s = v.insert(Shot::whole(app, seq, x.clip)?);
            ensure!(r.clips.get(&x.clip).is_none_or(|was| *was == Looked::of(app, s)), "clip:{} shows something else than when it was reviewed: find again", x.clip);
        }
        let s = &shots[&x.clip];
        for (i, b) in boxes(s, x, 0.0) {
            out.entry(seq.rate.to_frame(s.shows[i].0)).or_default().push((b, x.name()))
        }
    }
    Ok(out)
}
fn aspect_of(w: u32, h: u32) -> f32 {
    w as f32 / h.max(1) as f32
}
/// The finished pictures are judged by themselves: what is to be covered is read in the same pictures without the covers, in every one of them, and
/// where it is there the finished picture must show nothing of it. Nothing that `find` wrote down is used.
fn check(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let begun = app.begun();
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
    let left = left_visible(app, &seq, a)?;
    // whose face it is, of those that were left visible on purpose
    let on_purpose = |f: i64, b: &Box2| left.get(&f).and_then(|l| l.iter().filter(|x| x.0.scaled(1.4).contains(b.center())).min_by(|x, y| (x.0.area() - b.area()).abs().total_cmp(&(y.0.area() - b.area()).abs()))).map(|x| x.1.as_str());
    let (mut found, mut read, mut shown, mut looked_at) = (vec![], vec![], vec![], 0);
    let mut open: Vec<Open> = vec![];
    let mut begins: BTreeMap<Id, i64> = BTreeMap::new();
    // everybody whose face is seen, with a picture: who was left visible on purpose is told from who was not by looking
    let (mut visible, mut tiles): (Vec<Value>, Vec<pn_media::Image>) = (vec![], vec![]);
    let mut still: Vec<String> = vec![];
    let person = c.actor == "person";
    let most = if person { SHEETS_OF_THE_WINDOW } else { 2 };
    let sparse = format!("only one picture of {step} was looked at");
    let picture = |img: &pn_media::Image| {
        let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        pn_vision::frames::Picture::from_rgb(img.w, img.h, &rgb)
    };
    let fps = seq.rate.fps();
    let (mut skipped, mut judged_some): (Vec<Unseen>, bool) = (vec![], false);
    for (k, id) in ids.iter().enumerate() {
        let one = (|| -> Result<()> {
            let Some((t, _, clip)) = seq.find(*id) else { return Ok(()) };
            if t.kind != TrackKind::Video {
                return Ok(());
            }
            // (with the transitions at its ends, as it is drawn)
            let Some(alone) = pn_render::lies::Alone::of(&app.begun(), &seq, *id) else { return Ok(()) };
            let (first, n) = (*alone.frames.start(), if seq.album { 1 } else { alone.frames.clone().count() as i64 });
            let at = |f: i64| seq.rate.from_frame(first + f).max(Time::ZERO);
            begins.insert(*id, first);
            let hidden = !covered(clip).is_empty();
            // where media are missing nobody is hidden: it is refused
            let shot = |s: &SequenceRef, f: i64| super::super::view::real(super::super::view::shot(app, s, at(f), &pn_render::RenderOpts::new(w, h))?);
            // as large as the film, where that is larger than what is judged
            let fine = Some(pn_engine::Engine::fit_size(&seq, LARGE, LARGE)).filter(|x| plates && x.0 > w);
            let large = |s: &SequenceRef, f: i64| { let (w, h) = fine.unwrap_or((w, h)); super::super::view::real(super::super::view::shot(app, s, at(f), &pn_render::RenderOpts::new(w, h))?) };
            let every = letters::every(fps / step as f64) as i64;
            let mut close = [(); 2].map(|_| letters::Reader::new(fps / step as f64));
            let said = |f: i64, whole: f64| {
                (c.progress)((k as f64 + whole + 0.5 * f as f64 / n.max(1) as f64) / ids.len() as f64, "looking at the finished pictures");
            };
            // what there is to cover, and what can still be read
            let mut texts: Vec<(i64, Vec<apple::TextLine>)> = vec![];
            let mut tiny: Vec<(i64, Vec<apple::TextLine>)> = vec![];
            let mut heads: Vec<(i64, Vec<apple::TextLine>)> = vec![];
            let mut lit: Vec<(i64, Vec<apple::TextLine>)> = vec![];
            let mut wrote: Vec<(i64, Box2)> = vec![];
            let mut told: Vec<(i64, Kind, Box2)> = vec![];
            let mut seen = FaceTracker::closely(k as u64, usize::MAX);
            let mut small = [Looker::new(fps / step as f64), Looker::new(fps / step as f64).with_bodies(fps / step as f64)];
            let mut nobody: Vec<(i64, Box2)> = vec![];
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
                    // what is too small for a picture of this size is read in one as large as the film, in parts
                    if fine.is_some() && (f / step) % every == 0 {
                        let (mut done, mut plain) = (vec![], vec![]);
                        close[0].small(&picture(&large(&seq, f)?), &mut done)?;
                        for x in done.iter().filter(|x| plate(x, aspect) && !told.iter().any(|t| t.0 == f && t.1 == Kind::Plate && t.2.intersect(&x.bounds).area() > 0.3 * x.bounds.area())).cloned().collect::<Vec<_>>() {
                            told.push((f, Kind::Plate, x.bounds));
                            read.push(json!({"clip": cid(*id), "at": time_json(&seq, at(f)), "text": x.text, "box": place(&x.bounds)}));
                        }
                        if hidden { close[1].small(&picture(&large(&bare, f)?), &mut plain)? } else { plain = done }
                        let seen = texts.last().map_or(&[][..], |l| &l.1[..]);
                        plain.retain(|x| !seen.iter().any(|o| o.bounds.intersect(&x.bounds).area() > 0.3 * x.bounds.area()));
                        tiny.push((f, plain))
                    }
                }
                if screens {
                    lit.push((f, pn_vision::screens::flats(&plain)?.iter().map(covering::screen).collect()));
                    wrote.extend(pn_vision::screens::writing(&done).into_iter().map(|b| (f, b)));
                }
                if faces {
                    let l: Vec<apple::Face> = small[0].faces(&done, false)?.into_iter().filter(|x| x.confidence >= 0.5).collect();
                    seen.add(f, &done, &l)?;
                    for x in l {
                        told.push((f, Kind::Face, x.bounds));
                        if on_purpose(first + f, &x.bounds).is_some() {
                            continue;
                        }
                        found.push(json!({"clip": cid(*id), "at": time_json(&seq, at(f)), "box": place(&x.bounds), "confidence": round(x.confidence as f64, 2)}));
                    }
                    // (a head is told from another by its place)
                    let l = small[1].look(&plain, false)?;
                    let found: Vec<apple::Face> = l.faces.into_iter().filter(|x| x.confidence >= 0.5).collect();
                    nobody.extend(l.bodies.into_iter().flatten().filter(|b| !found.iter().any(|x| theirs(b, &x.bounds))).map(|b| (f, b)));
                    heads.push((f, found.into_iter().filter(|x| on_purpose(first + f, &x.bounds).is_none()).map(|x| apple::TextLine { text: String::new(), confidence: x.confidence, bounds: x.bounds, ..Default::default() }).collect()));
                }
            }
            for t in seen.pieces().into_iter().map(|p| p.track) {
                // (a face that is found a moment longer than it was in the review is that one; what is not it for longer is somebody)
                let (known, other): (Vec<_>, Vec<_>) = t.samples.iter().cloned().partition(|x| on_purpose(first + x.frame, &x.bounds).is_some());
                let whose = known.first().filter(|_| other.len() <= 2).and_then(|x| on_purpose(first + x.frame, &x.bounds));
                let t = if whose.is_some() || other.is_empty() { t } else { faces::FaceTrack { samples: other, ..t } };
                let Some(b) = t.best() else { continue };
                let name = format!("face:{}", visible.len() + 1);
                let mut o = json!({"name": name, "clip": cid(*id), "from": time_json(&seq, at(t.first())), "to": time_json(&seq, at(t.last()))});
                match whose {
                    Some(w) => o["left_visible"] = json!(w),
                    None if a.str("review").is_some() => still.push(name.clone()),
                    None => {}
                }
                if a.bool("images") != Some(false) && tiles.len() < most * TILES {
                    o["picture"] = json!([tiles.len() / TILES + 1, tiles.len() % TILES + 1]);
                    tiles.push(tile(&picture(&shot(&seq, b.frame)?), &b.bounds, Some(&name).filter(|_| !person).map(|n| n.as_str())));
                }
                visible.push(o);
            }
            // of what is that small the finished picture is read close up, in every one in which it can be
            if hidden {
                for p in covering::paths(fps, &tiny, |x| plate(x, aspect_of(w, h))) {
                    for (f, b, _, _) in covering::to_judge(&p, n, fps, step) {
                        ensure!(!(c.cancelled)(), "cancelled");
                        if told.iter().any(|t| t.0 == f && t.1 == Kind::Plate && t.2.intersect(&b).area() > 0.2 * b.area()) {
                            continue;
                        }
                        if let Some(x) = letters::near(&picture(&large(&seq, f)?), &p.text, &b, [0.0; 2])? {
                            told.push((f, Kind::Plate, x.bounds));
                            read.push(json!({"clip": cid(*id), "at": time_json(&seq, at(f)), "text": x.text, "box": place(&x.bounds)}))
                        }
                    }
                }
            }
            // whoever has a face a moment before or after, in that place, has been looked at by it
            let known = |f: i64, b: &Box2| {
                let near = |g: i64| (g - f).abs() as f64 <= fps;
                heads.iter().filter(|h| near(h.0)).any(|h| h.1.iter().any(|x| theirs(b, &x.bounds))) || told.iter().filter(|t| near(t.0) && t.1 == Kind::Face).any(|t| theirs(b, &t.2))
            };
            open.extend(nobody.iter().filter(|x| !known(x.0, &x.1)).flat_map(|x| seen_in(*id, [(x.0, x.1)].into_iter(), NO_FACE)));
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
                return Ok(());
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
            Ok(())
        })();
        match one {
            Ok(()) => judged_some = true,
            Err(e) => {
                ensure!(!(c.cancelled)(), "cancelled");
                // (the others are judged all the same, and it is no pass)
                skipped.extend(seq.clip(*id).map(|c| Unseen::of(app, c, &e)))
            }
        }
    }
    if let Some(x) = skipped.first().filter(|_| !judged_some) {
        bail!("{}", x.why)
    }
    open.sort();
    open.dedup();
    // frame after frame, as ranges; of something that is followed with the place of where it is largest
    let mut ranges: Vec<Open> = vec![];
    for x in open {
        match ranges.iter_mut().rev().find(|y| y.0 == x.0 && y.3 == x.3 && x.1 <= y.2 + if x.3 == NO_FACE { (seq.rate.fps() * 1.2) as i64 } else { step }) {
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
            let s = begins.get(id).copied().unwrap_or(0);
            let mut o = json!({"clip": cid(*id), "from": time_json(&seq, seq.rate.from_frame(s + a)), "to": time_json(&seq, seq.rate.from_frame(s + b)), "why": why, "is": kind_of(why)});
            if let Some(b) = at {
                o["box"] = json!(b.map(|v| round(v as f64 / 1000.0, 3)));
            }
            Some(o)
        })
        .collect();
    // (what was looked at now, and shows nobody who is not meant to be seen, was looked at)
    let seen: std::collections::BTreeSet<String> = found.iter().chain(&read).chain(&shown).filter_map(|x| x["clip"].as_str().map(String::from)).collect();
    let clear: Vec<Id> = ids.iter().copied().filter(|i| !seen.contains(&cid(*i)) && !skipped.iter().any(|x| x.clip == *i)).collect();
    let looked_for: Vec<&str> = pn_model::looked::KINDS.into_iter().zip([faces, plates, screens]).filter(|x| x.1).map(|x| x.0).collect();
    keep_checked(app, &begun, &seq, &clear, &looked_for, step);
    let n = found.len();
    let mut o = json!({"pass": n == 0 && read.is_empty() && shown.is_empty() && ranges.is_empty() && skipped.is_empty(), "faces_found": n, "pictures_looked_at": looked_at, "faces": found.into_iter().take(20).collect::<Vec<_>>(), "not_judged": list, "frames_not_judged": unjudged.len(), "note": "Entries that were left visible on purpose are found as well: visible says whose faces are seen, each with its picture; whoever is in one and was not left visible is not covered. What is not judged is no pass: look at those frames"});
    if !skipped.is_empty() {
        tell_unseen(&mut o, &skipped)
    }
    tell_sizes(&mut o, seq.width as f64, plates, screens);
    if faces {
        o["faces_from"] = looked_from();
        let more = visible.len().saturating_sub(most * TILES);
        visible.truncate(most * TILES);
        o["visible"] = json!(visible);
        if a.str("review").is_some() {
            // (in this answer the faces that were found are those of nobody who was left visible)
            o["still_seen"] = json!(still)
        }
        if more > 0 {
            o["visible_more"] = json!(format!("{more} more times that a face is seen are not shown here: check fewer clips at a time"))
        }
    }
    if plates {
        (o["plates_found"], o["plates"]) = (json!(read.len()), json!(read.into_iter().take(20).collect::<Vec<_>>()));
    }
    if screens {
        (o["screens_found"], o["screens"]) = (json!(shown.len()), json!(shown.into_iter().take(20).collect::<Vec<_>>()));
    }
    let images = tiles.chunks(TILES).map(|t| joined(t, "faces that are seen, by name".into())).collect::<Result<_>>()?;
    Ok(Out { json: o, images })
}
/// What a check has looked at is written into the step that is there: nothing was changed by looking. A clip that was changed meanwhile was not looked at as it is now.
fn keep_checked(app: &App, begun: &ProjectRef, seq: &SequenceRef, clips: &[Id], kinds: &[&str], every: i64) {
    let new: Vec<(Id, pn_model::looked::Looked)> = clips.iter().filter_map(|i| {
        let c = seq.clip(*i).filter(|c| pn_model::looked::concerns(c))?;
        let now = pn_model::looked::Looked::finished(begun, seq, *i, kinds, every)?;
        let all = c.looked.as_ref().map_or_else(|| now.clone(), |l| l.more(&now));
        (c.looked.as_deref() != Some(&all)).then_some((*i, all))
    }).collect();
    if new.is_empty() {
        return;
    }
    let put = |p: &mut Project| {
        for (i, l) in &new {
            if p.seq(seq.id).and_then(|s| s.clip(*i)).zip(seq.clip(*i)).is_some_and(|(a, b)| Arc::ptr_eq(a, b)) {
                p.clip_mut(seq.id, *i)?.looked = Some(Arc::new(l.clone()))
            }
        }
        Ok(())
    };
    let doc = &app.engine.doc;
    // (a look takes minutes: another film may be open by now, and that one was not looked at)
    let opened = crate::bound::opened();
    if opened.is_some_and(|o| o != doc.opened()) {
        return;
    }
    let amended = doc.amend(doc.revision(), put);
    if !matches!(amended, Ok(true)) {
        // (there is no step that it belongs to: a film that was just opened)
        if let Err(e) = doc.edit_in(opened, None, "Cover for privacy", "", put) {
            pn_base::logw!("privacy", "what was looked at is not kept: {e:#}")
        }
    }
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
                    n += strip(p, seq.id, *id, None)?;
                    if p.seq(seq.id).and_then(|s| s.clip(*id)).is_some_and(|c| c.looked.is_some()) {
                        p.clip_mut(seq.id, *id)?.looked = None
                    }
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
