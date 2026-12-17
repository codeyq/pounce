//! What `media_analyze` says about what footage shows: quality, best frames, kind of shot, people, text, things, other frame shapes.
use super::stabilize::{KEY_PX, reframe_options, seen};
use super::*;
use pn_model::Keyframe;
use pn_model::seen::{Place, Seen, Sight, What};
use pn_vision::camera::{CameraOptions, CameraPath};
use pn_vision::quality::{self, QualityOptions};
use pn_vision::reframe::ReframePath;
use pn_vision::frames::{Order, Pixels, Want, read as read_frames};
use pn_vision::{faces, palette, search, shot, text};
use std::collections::BTreeMap;

pub(crate) const OPS: [&str; 10] = ["quality", "best_frames", "shot_type", "faces", "ocr", "slate", "objects", "look", "takes", "reframe"];

pub(crate) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "takes" {
        return super::best::run(app, c, a);
    }
    let list = footage(app, a)?;
    if a.op() == "faces" {
        return people(app, c, a, &list);
    }
    let write = a.bool("write") == Some(true);
    let (mut out, mut found): (Vec<Value>, Vec<(Id, Facts)>) = (vec![], vec![]);
    // what is seen, and between which times was looked
    let mut seen: Vec<(Id, Seen, Time, Time)> = vec![];
    let share = shares(list.iter().map(|s| (s.last - s.first + 1) as f64 / s.f.fps()));
    for (s, (from, to)) in list.iter().zip(share) {
        let part = Part { c, what: format!("{} of {}", a.op().replace('_', " "), s.f.media.name), from, to };
        let mut sights = vec![];
        let r = match a.op() {
            "quality" => shots(s, a, &part)?,
            "best_frames" => best(s, a, &part)?,
            "shot_type" => kinds(s, a, &part)?,
            "ocr" => read(s, a, &part, &mut sights)?,
            "slate" => slate(s, a, &part)?,
            "objects" => things(s, a, &part, &mut sights)?,
            "look" => {
                let half = (from + to) * 0.5;
                let t = read(s, a, &Part { c, what: part.what.clone(), from, to: half }, &mut sights)?;
                with(t, things(s, a, &Part { c, what: part.what.clone(), from: half, to }, &mut sights)?)
            }
            _ => shapes(s, a, &part)?,
        };
        if write {
            seen.extend(sights.into_iter().map(|x| (s.f.media.id, x, s.f.src.frame_pts(s.first), after(&s.f, s.last))));
        }
        part.report(1.0);
        if write && s.clip.is_none() {
            found.push((s.f.media.id, facts(a.op(), &r)));
        }
        let r = with(s.name(), r);
        crate::partial::tell(&r);
        out.push(r);
    }
    if !seen.is_empty() {
        return keep(app, a, seen, out);
    }
    if found.iter().all(|k| k.1.is_empty()) {
        return Ok(json!({"results": out}).into());
    }
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Judge quality", |p| {
        let mut n = 0;
        for (id, f) in &found {
            let name = list.iter().find(|s| s.f.media.id == *id).map_or("", |s| s.f.media.name.as_str());
            let Some(m) = left.media(p, *id, name) else { continue };
            for (k, v) in f {
                m.info.meta.insert(k.to_string(), v.clone());
            }
            n += 1;
        }
        left.some(n)
    });
    let (_, info) = bound::kept(r, || format!("What was found is not kept with the media, it is: {}", json!(out)))?;
    let mut o = with(info, json!({"results": out}));
    left.say(&mut o);
    Ok(o.into())
}
/// The time behind a frame.
fn after(f: &Footage, frame: i64) -> Time {
    if frame + 1 < f.src.frame_count() { f.src.frame_pts(frame + 1) } else { f.src.frame_pts(frame) + f.rate().frame_dur() }
}
fn list_of(f: &Footage, kind: What, sights: Vec<Sight>) -> Seen {
    Seen { kind, source: "apple".into(), fingerprint: f.media.pictured(), sights }
}
fn sight(f: &Footage, first: i64, last: i64, text: String, sure: f32, places: &[(i64, geom::Box2)]) -> Sight {
    let at = |p: &(i64, geom::Box2)| Place { t: f.src.frame_pts(p.0), at: [p.1.x, p.1.y, p.1.w, p.1.h] };
    Sight { from: f.src.frame_pts(first), to: after(f, last), text, sure, places: places.iter().map(at).collect() }
}
/// The clap of the slate at the head of a recording, or at its tail.
pub(crate) struct Clapped {
    pub at: Time,
    /// A frame of it.
    pub frame: Time,
    pub sure: f32,
    pub slate: String,
}
pub(crate) fn clap_of(m: &Arc<MediaItem>, progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<Option<Clapped>> {
    let f = Footage::open(m, 0)?;
    let last = f.src.frame_count() - 1;
    let near = (15.0 * f.fps()) as i64;
    let step = 1.max((f.fps() / 4.0).round() as u32);
    let parts = [(0, last.min(near)), (last - near, last)];
    for (i, (a, b)) in parts.into_iter().enumerate().filter(|(i, p)| *i == 0 || p.0 > near) {
        let at = |x: f64| progress((i as f64 + x) / 2.0);
        let ctl = |from: f64| move |x: f64| at(from + 0.5 * x);
        let (one, two) = (ctl(0.0), ctl(0.5));
        let Some(s) = text::find_slate(&f.src, a, b, step, f.view(), &text::LANGUAGES, &Ctl { progress: &one, cancelled })? else { continue };
        // (it is read best when it is held still: a few seconds to both sides)
        let reach = (8.0 * f.fps()) as i64;
        if let Some(k) = pn_vision::clap::find(&f.src, &s, (s.frame - reach).max(0), (s.frame + reach).min(last), &Ctl { progress: &two, cancelled })? {
            let slate = [("scene", &s.scene), ("shot", &s.shot), ("take", &s.take), ("roll", &s.roll)].iter().filter(|x| !x.1.is_empty()).map(|x| format!("{} {}", x.0, x.1)).collect::<Vec<_>>().join(", ");
            return Ok(Some(Clapped { at: f.src.frame_pts(k.frame), frame: f.rate().frame_dur(), sure: k.confidence, slate }));
        }
    }
    Ok(None)
}
/// What is seen is kept with the media: searches find it (`media_search mode=seen`, the pool, smart bins), and the source viewer shows where it is.
fn keep(app: &App, a: &Args, seen: Vec<(Id, Seen, Time, Time)>, out: Vec<Value>) -> Result<Out> {
    let p = app.project();
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Find text and things", |q| {
        let (mut n, mut kept, mut gone) = (0, 0, 0);
        for (id, s, from, to) in &seen {
            let name = p.media.get(id).map_or("", |m| m.name.as_str());
            let Some(m) = left.media(q, *id, name) else { continue };
            kept += s.sights.len();
            gone += m.see(s.clone(), *from, *to);
            n += 1;
        }
        left.some(n)?;
        Ok((kept, gone))
    });
    let ((kept, gone), info) = bound::kept(r, || format!("What was found is not kept with the media, it is: {}", json!(out)))?;
    let mut o = with(info, json!({"results": out, "kept": kept.saturating_sub(gone)}));
    if gone > 0 {
        o["left_out"] = json!(format!("{gone} of the least sure: a recording keeps {} of a kind", pn_model::seen::MOST))
    }
    left.say(&mut o);
    Ok(o.into())
}
type Facts = Vec<(&'static str, String)>;
/// What is kept with a media item: facts like those of its camera, found by searching and shown in the Inspector.
fn facts(op: &str, r: &Value) -> Facts {
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);
    match op {
        "quality" => {
            let shots = r["shots"].as_array().cloned().unwrap_or_default();
            let mean = |k: &str| {
                let w = |s: &Value| n(&s["end"]) - n(&s["start"]);
                shots.iter().map(|s| n(&s[k]) * w(s)).sum::<f64>() / shots.iter().map(w).sum::<f64>().max(1e-9)
            };
            let mut flaws: Vec<String> = shots
                .iter()
                .flat_map(|s| s["flaws"].as_array().cloned().unwrap_or_default())
                .filter_map(|f| f.as_str().map(str::to_string))
                .collect();
            flaws.sort();
            flaws.dedup();
            vec![
                ("quality.score", format!("{:.0}", n(&r["score"]) * 100.0)),
                ("quality.sharpness", format!("{:.0}", mean("sharpness") * 100.0)),
                ("quality.exposure", format!("{:.0}", mean("exposure") * 100.0)),
                ("quality.shake", format!("{:.1} px", mean("shake_px"))),
                ("quality.flaws", if flaws.is_empty() { "none".into() } else { flaws.join(", ") }),
            ]
        }
        "best_frames" => {
            let mut t: Vec<f64> = r["frames"].as_array().into_iter().flatten().map(|f| n(&f["s"])).collect();
            t.sort_by(f64::total_cmp);
            vec![("quality.best_frames", t.iter().map(|t| format!("{t:.3}")).collect::<Vec<_>>().join(" "))]
        }
        // of the whole recording: the sizes that it has, the most people in a shot, the colours that cover most of it
        "shot_type" => {
            let shots = r["shots"].as_array().cloned().unwrap_or_default();
            let mut sizes: Vec<String> = vec![];
            for s in shots.iter().filter_map(|s| s["size"]["size"].as_str().or(s["size"].as_str())) {
                if !sizes.iter().any(|x| x == s) {
                    sizes.push(s.to_string());
                }
            }
            let people = shots.iter().filter_map(|s| s["people"].as_u64()).max().unwrap_or(0);
            // (each once, as long as it is seen in all of them together)
            let mut colors: Vec<([f32; 3], f32)> = vec![];
            for s in &shots {
                let w = n(&s["end"]) - n(&s["start"]);
                for c in s["colors"].as_array().into_iter().flatten() {
                    colors.extend(c["color"].as_str().and_then(palette::of_hex).map(|x| (x, (n(&c["share"]) * w) as f32)));
                }
            }
            let colors: Vec<String> = palette::together(&colors).iter().take(COLORS).map(|c| c.hex()).collect();
            let mut v = vec![("shot.people", people.to_string()), ("shot.colors", colors.join(" "))];
            if !sizes.is_empty() {
                v.push(("shot.size", sizes.join(", ")));
            }
            v
        }
        "slate" => {
            let f = [
                ("slate.production", "production"),
                ("slate.roll", "roll"),
                ("slate.scene", "scene"),
                ("slate.shot", "shot"),
                ("slate.take", "take"),
                ("slate.camera", "camera"),
            ];
            f.iter().filter_map(|(k, x)| Some((*k, r["slate"][*x].as_str().filter(|v| !v.is_empty())?.to_string()))).collect()
        }
        _ => vec![],
    }
}
/// Camera motion, in frame numbers of the source.
fn camera(f: &Footage, first: i64, last: i64, depth: bool, ctl: &Ctl) -> Result<CameraPath> {
    let o = CameraOptions { size: 960, features: 200, depth, ..Default::default() };
    pn_vision::camera::analyze(&f.src, first, last, &o, ctl)
}
/// First and last source frame of each shot.
fn parts(p: &CameraPath) -> Vec<(i64, i64)> {
    p.shots().iter().map(|s| (p.first + s.0 as i64, p.first + s.1 as i64 - 1)).collect()
}
fn r3(v: f32) -> f64 {
    round(v as f64, 3)
}
fn shots(x: &Stretch, a: &Args, part: &Part) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let path = part.step(0.0, 0.5, |ctl| camera(f, first, last, false, ctl))?;
    let o = QualityOptions { step: f.step(a, 3.0), prints: false, ..Default::default() };
    let v = part.step(0.5, 1.0, |ctl| quality::analyze(&f.src, first, last, f.space(), &o, ctl))?;
    let jolt = quality::shake(&path, f.fps());
    let s = quality::shots(&v, &parts(&path), Some((&path, &jolt)), &[]);
    let len = |s: &quality::ShotQuality| (s.last - s.first + 1) as f64;
    let score = s.iter().map(|s| s.keeper as f64 * len(s)).sum::<f64>() / s.iter().map(len).sum::<f64>().max(1.0);
    Ok(json!({"score": round(score, 3), "shots": s.iter().map(|s| with(f.span(s.first, s.last), json!({
        "keeper": r3(s.keeper), "sharpness": r3(s.sharpness), "exposure": r3(s.exposure), "shake_px": r3(s.shake), "eyes_closed": r3(s.eyes_closed),
        "flaws": s.flaws, "best": f.at(s.best_frame),
    }))).collect::<Vec<_>>()}))
}
fn best(x: &Stretch, a: &Args, part: &Part) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let o = QualityOptions { step: f.step(a, 3.0), ..Default::default() };
    let v = part.run(|ctl| quality::analyze(&f.src, first, last, f.space(), &o, ctl))?;
    let n = a.i64("count").unwrap_or(5) as usize;
    let frames = quality::best_frames(&v, n, (f.fps() * 0.5) as i64, |_| 0.0);
    let of = |i: i64| v.iter().find(|q| q.frame == i);
    Ok(json!({"frames": frames.iter().filter_map(|i| of(*i)).map(|q| with(f.at(q.frame), json!({
        "score": r3(q.total(0.0)), "sharpness": r3(q.face_sharpness.unwrap_or(q.sharpness.score)), "exposure": r3(q.exposure),
        "eyes": q.eyes.map(r3), "aesthetics": q.aesthetics.map(r3), "flaws": q.flaws(),
    }))).collect::<Vec<_>>()}))
}
/// Colours of a shot, and how large the pictures are that they are taken of.
const COLORS: usize = 5;
const COLOR_PX: u32 = 96;
fn kinds(x: &Stretch, a: &Args, part: &Part) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let path = part.step(0.0, 0.6, |ctl| camera(f, first, last, true, ctl))?;
    let moves = shot::camera_moves(&path, f.fps());
    let mut sizes: Vec<(i64, Option<(shot::ShotSize, f32)>, usize)> = vec![];
    // (small: the colours of a shot are those of all its pictures together)
    let mut small: Vec<(i64, Vec<[f32; 3]>)> = vec![];
    part.step(0.6, 1.0, |ctl| {
        pn_vision::frames::read(
            &f.src,
            pn_vision::frames::Order::new(first, last).every(f.step(a, 2.0)),
            &pn_vision::frames::Want { pixels: Some((COLOR_PX, f.view())), ..pn_vision::frames::Want::picture(1280, f.view()) },
            ctl,
            |v| {
                let p = v.picture.context("no picture")?;
                let faces = pn_vision::apple::faces(&p, false, false)?;
                let people: Vec<geom::Box2> = pn_vision::apple::people(&p, false)?.into_iter().map(|b| b.0).collect();
                small.push((v.index, v.pixels.map(|x| x.px).unwrap_or_default()));
                sizes.push((v.index, shot::shot_size(&faces, &people), faces.len().max(people.len())));
                Ok(true)
            },
        )
    })?;
    let list = parts(&path)
        .into_iter()
        .map(|(a, b)| {
            let own: Vec<_> = sizes.iter().filter(|s| s.0 >= a && s.0 <= b).collect();
            let size = shot::typical_size(&own.iter().map(|s| s.1).collect::<Vec<_>>());
            let mut n: Vec<usize> = own.iter().map(|s| s.2).collect();
            n.sort_unstable();
            let m: Vec<Value> = moves
                .iter()
                .filter(|m| m.first <= b && m.last >= a)
                .map(|m| {
                    with(
                        f.span(m.first, m.last),
                        json!({"move": m.kind, "speed": r3(m.speed), "shake_px": r3(m.shake), "confidence": r3(m.confidence)}),
                    )
                })
                .collect();
            let px: Vec<[f32; 3]> = small.iter().filter(|s| s.0 >= a && s.0 <= b).flat_map(|s| s.1.iter().copied()).collect();
            let colors: Vec<Value> = palette::dominant(&Pixels { w: px.len() as u32, h: 1, px }, COLORS).iter().map(|c| json!({"color": c.hex(), "share": r3(c.share)})).collect();
            with(f.span(a, b), json!({"size": size, "people": n.get(n.len() / 2).copied().unwrap_or(0), "camera": m, "colors": colors}))
        })
        .collect::<Vec<_>>();
    Ok(json!({"shots": list}))
}
/// Everybody in all the footage at once: the same person has the same number everywhere.
/// Everybody in a recording: those whom the picture shows as a whole, and those who are so small in it that only a part of it does, whose faces say too little about who they are to be put together.
fn tracks_of(f: &Footage, media: u64, (first, last): (i64, i64), step: u32, ctl: &Ctl) -> Result<(Vec<faces::FaceTrack>, Vec<faces::FaceTrack>)> {
    let (mut large, mut small) = (faces::FaceTracker::closely(media, faces::HALF_A_SECOND), faces::FaceTracker::new(media));
    let mut look = pn_vision::small::Looker::new(f.fps() / step.max(1) as f64);
    read_frames(&f.src, Order::new(first, last).every(step), &Want::picture(1920, f.view()), ctl, |x| {
        let p = x.picture.context("no picture")?;
        let l = look.look(&p, true)?;
        let (a, b): (Vec<_>, Vec<_>) = l.faces.into_iter().zip(l.small).partition(|x| !x.1);
        let face = |v: Vec<(pn_vision::apple::Face, bool)>| v.into_iter().map(|x| x.0).collect::<Vec<_>>();
        large.add(x.index, &p, &face(a))?;
        small.add(x.index, &p, &face(b))?;
        Ok(true)
    })?;
    let large = faces::by_person(&large.pieces());
    // (somebody who comes nearer is one of both for a while)
    let near = 3 * step.max(1) as i64;
    let known = |t: &faces::FaceTrack| t.samples.iter().any(|s| large.iter().flat_map(|l| &l.samples).any(|l| (l.frame - s.frame).abs() <= near && l.bounds.iou(&s.bounds) > 0.2));
    let small = small.finish().into_iter().filter(|t| !known(t)).collect();
    Ok((large, small))
}
fn people(app: &App, c: &Ctx, a: &Args, list: &[Stretch]) -> Result<Out> {
    let names: BTreeMap<usize, String> = match a.get("names") {
        None => BTreeMap::new(),
        Some(v) => v
            .as_object()
            .context("names: {\"1\": \"Anna\"}, the number of a person as op=faces gave it, and what they are called")?
            .iter()
            .map(|(k, v)| Ok((k.trim().parse::<usize>().with_context(|| format!("names: '{k}' is no number of a person"))?, v.as_str().context("names: a name is a text")?.trim().replace([',', ';'], " "))))
            .collect::<Result<_>>()?,
    };
    let mut tracks: Vec<(usize, faces::FaceTrack)> = vec![];
    let mut small: Vec<Value> = vec![];
    let share = shares(list.iter().map(|s| (s.last - s.first + 1) as f64 / s.f.fps()));
    for ((i, Stretch { f, first, last, .. }), (from, to)) in list.iter().enumerate().zip(share) {
        let part = Part { c, what: format!("faces in {}", f.media.name), from, to };
        // (by its number: whoever is in two copies of a file, or in two clips of it, is one person)
        let (t, s) = part.run(|ctl| tracks_of(f, i as u64, (*first, *last), f.step(a, 6.0), ctl))?;
        tracks.extend(t.into_iter().map(|t| (i, t)));
        small.extend(s.into_iter().filter(|t| t.samples.len() > 1 || f.src.frame_count() == 1).map(|t| with(f.span(t.first(), t.last()), json!({"media": mid(f.media.id), "samples": t.samples.len(), "best": t.best().map(|b| with(f.at(b.frame), json!({"bounds": b.bounds})))}))));
    }
    let who = faces::group(&tracks.iter().map(|t| t.1.clone()).collect::<Vec<_>>(), &Default::default());
    let mut by: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    let count = who.iter().max().map_or(0, |n| n + 1);
    if let Some(n) = names.keys().find(|n| **n == 0 || **n > count) {
        bail!("names: there is no person {n}; {}", if count == 0 { "nobody was found".to_string() } else { format!("there are 1 to {count}") })
    }
    // whose face each track is, by the name it had, and by the one that is given now; names of a recording that no track of this call has stay with it
    let before: Vec<Option<String>> = had(list, &tracks, &who);
    let now: Vec<Option<String>> = before.iter().zip(&who).map(|(had, p)| names.get(&(p + 1)).map_or_else(|| had.clone(), |n| Some(n.clone()).filter(|n| !n.is_empty()))).collect();
    let mut called: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
    for (n, p) in now.iter().zip(&who) {
        let l = called.entry(p + 1).or_default();
        if let Some(n) = n.as_deref().filter(|n| !l.contains(n)) {
            l.push(n)
        }
    }
    for ((i, t), p) in tracks.iter().zip(&who) {
        let f = &list[*i].f;
        let eyes: Vec<f32> = t.samples.iter().filter_map(|s| s.eyes).collect();
        let best = t.best().map(|b| with(f.at(b.frame), json!({"bounds": b.bounds, "quality": r3(b.quality)})));
        by.entry(*p).or_default().push(with(
            f.span(t.first(), t.last()),
            json!({
                "media": mid(f.media.id), "samples": t.samples.len(), "best": best,
                "eyes_closed": (!eyes.is_empty()).then(|| r3(eyes.iter().filter(|e| **e < 0.45).count() as f32 / eyes.len() as f32)),
            }),
        ));
    }
    let people: Vec<Value> = by
        .into_iter()
        .map(|(p, t)| {
            let mut o = json!({"person": p + 1, "tracks": t});
            if let Some(n) = called.get(&(p + 1)).filter(|n| !n.is_empty()) {
                o["name"] = json!(n.join(", "))
            }
            o
        })
        .collect();
    let mut o = json!({"people": people, "note": "grouping by person is a suggestion: look at the best frames before relying on it"});
    if !small.is_empty() {
        o["small"] = json!({"tracks": small, "what": "somebody whose face is small in the picture: it says too little about who it is to be put together with others, and has no number"})
    }
    let o = o;
    if a.get("names").is_none() {
        return Ok(o.into());
    }
    // names are of the recordings: searches and smart bins find them (person:Anna). Who is not in this call keeps theirs
    let media: std::collections::BTreeSet<Id> = list.iter().map(|s| s.f.media.id).collect();
    let mut left = bound::Left::default();
    let mut changed: Vec<Value> = vec![];
    let r = app.mutate(a, "Name people", |p| {
        let mut n = 0;
        for id in &media {
            let name = list.iter().find(|s| s.f.media.id == *id).map_or("", |s| s.f.media.name.as_str());
            let Some(m) = left.media(p, *id, name) else { continue };
            let was = Named::of(&m.info.meta);
            let placed = |k: usize| was.faces.iter().any(|x| before[k].as_deref() == Some(&x.name) && x.is(&list[tracks[k].0].f, &tracks[k].1));
            let own = || tracks.iter().enumerate().filter(|t| list[t.1.0].f.media.id == *id && (before[t.0] != now[t.0] || before[t.0].is_some() && !placed(t.0)));
            // what is written of the tracks whose name is another one now (or whose place was not known) is written anew
            let mut is = was.clone();
            let told: Vec<(&str, usize)> = own().filter_map(|(k, _)| Some((before[k].as_deref()?, k))).collect();
            is.faces.retain(|x| !told.iter().any(|(n, k)| *n == x.name && x.is(&list[tracks[*k].0].f, &tracks[*k].1)));
            is.unplaced.retain(|x| !told.iter().any(|(n, _)| n == x));
            is.faces.extend(own().filter_map(|(k, (i, t))| Face::at(now[k].as_deref()?, &list[*i].f, t)));
            if is.names() != was.names() {
                changed.push(json!({"media": mid(*id), "people": is.names(), "was": was.names()}))
            }
            if is != was {
                is.write(&mut m.info.meta)
            }
            n += 1
        }
        left.some(n)
    });
    let (_, info) = bound::kept(r, || format!("The names are not kept with the media; what was found is: {o}"))?;
    let mut o = with(info, o);
    o["named"] = json!(changed);
    left.say(&mut o);
    Ok(o.into())
}
/// A face that has a name: where in its recording it is seen best.
#[derive(Clone, Debug, PartialEq)]
struct Face {
    name: String,
    /// Seconds, and the middle of the face as shares of the picture.
    s: f64,
    at: [f32; 2],
}
impl Face {
    fn at(name: &str, f: &Footage, t: &faces::FaceTrack) -> Option<Face> {
        t.best().map(|b| Face { name: name.into(), s: f.secs(b.frame), at: b.bounds.center().map(|v| (v * 1e3).round() / 1e3) })
    }
    /// How long before or after the nearest moment at which this track was looked at it was seen.
    fn off(&self, f: &Footage, t: &faces::FaceTrack) -> f64 {
        t.samples.iter().map(|s| (f.secs(s.frame) - self.s).abs()).fold(f64::MAX, f64::min)
    }
    /// It is the one that this track follows.
    fn is(&self, f: &Footage, t: &faces::FaceTrack) -> bool {
        let off = |s: &faces::FaceSample| (f.secs(s.frame) - self.s).abs();
        t.samples.iter().min_by(|a, b| off(a).total_cmp(&off(b))).is_some_and(|s| off(s) < 0.6 && s.bounds.scaled(1.4).contains(self.at))
    }
}
/// The names of people in a recording: `faces.people` ("Anna, Berta"), which is searched, and `faces.places` ("Anna@2.48 0.31 0.42; ..."), which says whose face each is.
#[derive(Clone, Debug, Default, PartialEq)]
struct Named {
    faces: Vec<Face>,
    /// Names of which no place is known: earlier versions wrote none.
    unplaced: Vec<String>,
}
const PEOPLE: &str = "faces.people";
const PLACES: &str = "faces.places";
impl Named {
    fn of(meta: &BTreeMap<String, String>) -> Named {
        let face = |x: &str| {
            let (name, at) = x.rsplit_once('@')?;
            let v: Vec<f64> = at.split(' ').filter_map(|v| v.parse().ok()).collect();
            let [s, x, y] = v[..] else { return None };
            Some(Face { name: name.into(), s, at: [x as f32, y as f32] })
        };
        let faces: Vec<Face> = meta.get(PLACES).into_iter().flat_map(|v| v.split("; ")).filter_map(face).collect();
        let unplaced = meta.get(PEOPLE).into_iter().flat_map(|v| v.split(", ")).filter(|n| !n.is_empty() && !faces.iter().any(|f| f.name == *n)).map(String::from).collect();
        Named { faces, unplaced }
    }
    fn names(&self) -> Vec<&str> {
        let v: std::collections::BTreeSet<&str> = self.faces.iter().map(|f| f.name.as_str()).chain(self.unplaced.iter().map(String::as_str)).collect();
        v.into_iter().collect()
    }
    fn write(&self, meta: &mut BTreeMap<String, String>) {
        let mut put = |k: &str, v: String| if v.is_empty() { meta.remove(k) } else { meta.insert(k.into(), v) };
        put(PEOPLE, self.names().join(", "));
        put(PLACES, self.faces.iter().map(|f| format!("{}@{} {} {}", f.name, f.s, f.at[0], f.at[1])).collect::<Vec<_>>().join("; "));
    }
}
/// The name that each track has already: by the place that was written down with it; of a name without one it is the person who is in all the recordings of that name and in no other, where
/// that is one person.
fn had(list: &[Stretch], tracks: &[(usize, faces::FaceTrack)], who: &[usize]) -> Vec<Option<String>> {
    let named: BTreeMap<Id, Named> = list.iter().map(|s| (s.f.media.id, Named::of(&s.f.media.info.meta))).collect();
    let of = |i: usize| list[i].f.media.id;
    // (of two who are in one place one after the other, as a cut makes them, it is the one who is there then)
    let mine = |f: &Face, i: usize, t: &faces::FaceTrack| f.is(&list[i].f, t) && !tracks.iter().any(|(j, o)| *j == i && f.is(&list[i].f, o) && f.off(&list[i].f, o) < f.off(&list[i].f, t));
    let mut out: Vec<Option<String>> = tracks.iter().map(|(i, t)| named[&of(*i)].faces.iter().find(|f| mine(f, *i, t)).map(|f| f.name.clone())).collect();
    let mut in_which: BTreeMap<usize, std::collections::BTreeSet<Id>> = BTreeMap::new();
    for ((i, _), p) in tracks.iter().zip(who) {
        in_which.entry(*p).or_default().insert(of(*i));
    }
    let mut unplaced: BTreeMap<&str, std::collections::BTreeSet<Id>> = BTreeMap::new();
    for (id, n) in named.iter().flat_map(|(id, n)| n.unplaced.iter().map(move |n| (id, n))) {
        unplaced.entry(n).or_default().insert(*id);
    }
    for (n, own) in &unplaced {
        let mut p = in_which.iter().filter(|x| x.1 == own && who.iter().zip(&out).all(|(p, o)| p != x.0 || o.is_none()));
        if let (Some((p, _)), None, true) = (p.next(), p.next(), unplaced.values().filter(|o| *o == own).count() == 1) {
            out.iter_mut().zip(who).filter(|x| x.1 == p).for_each(|(o, _)| *o = Some(n.to_string()))
        }
    }
    out
}
fn languages(a: &Args) -> Vec<String> {
    let v = a.strings("languages");
    if v.is_empty() { text::LANGUAGES.map(String::from).to_vec() } else { v }
}
fn read(x: &Stretch, a: &Args, part: &Part, all: &mut Vec<Seen>) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let l = languages(a);
    let l: Vec<&str> = l.iter().map(String::as_str).collect();
    let v = part.run(|ctl| text::read_screen(&f.src, first, last, f.step(a, 2.0), f.view(), &l, ctl))?;
    all.push(list_of(f, What::Text, v.iter().map(|t| sight(f, t.first, t.last, t.text.clone(), t.confidence, &t.places)).collect()));
    Ok(
        json!({"text": v.iter().map(|t| with(f.span(t.first, t.last), json!({"text": t.text, "confidence": r3(t.confidence), "bounds": t.bounds}))).collect::<Vec<_>>()}),
    )
}
fn slate(x: &Stretch, a: &Args, part: &Part) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let l = languages(a);
    let l: Vec<&str> = l.iter().map(String::as_str).collect();
    // at the head of a take or at its tail
    let near = (a.f64("window").unwrap_or(15.0) * f.fps()) as i64;
    let step = f.step(a, 4.0);
    let head = part.step(0.0, 0.5, |ctl| text::find_slate(&f.src, first, last.min(first + near), step, f.view(), &l, ctl))?;
    let tail = if last - near > first + near {
        part.step(0.5, 1.0, |ctl| text::find_slate(&f.src, last - near, last, step, f.view(), &l, ctl))?
    } else {
        None
    };
    let s = head.into_iter().chain(tail).max_by(|a, b| a.confidence.total_cmp(&b.confidence));
    Ok(json!({"slate": s.map(|s| with(json!(s), json!({"at": f.at(s.frame), "confidence": r3(s.confidence)})))}))
}
fn things(x: &Stretch, a: &Args, part: &Part, all: &mut Vec<Seen>) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let step = f.step(a, 2.0);
    let (v, found) = part.run(|ctl| search::look(&f.src, first, last, step, f.view(), ctl))?;
    // samples that agree follow each other
    let mut spans: BTreeMap<String, Vec<(i64, i64, f32)>> = BTreeMap::new();
    for (frame, labels) in &v {
        for (l, k) in labels {
            let s = spans.entry(l.clone()).or_default();
            match s.last_mut().filter(|s| frame - s.1 <= 2 * step as i64) {
                Some(s) => (s.1, s.2) = (*frame, s.2.max(*k)),
                None => s.push((*frame, *frame, *k)),
            }
        }
    }
    let mut sights: Vec<Sight> = found.iter().map(|t| sight(f, t.first, t.last, t.labels.join(", "), t.confidence, &t.places)).collect();
    // (what the whole picture is of is everywhere in it)
    for (l, s) in &spans {
        sights.extend(s.iter().map(|s| sight(f, s.0, s.1, l.clone(), s.2, &[(s.0, geom::Box2::FULL)])));
    }
    all.push(list_of(f, What::Things, sights));
    let mut rows: Vec<(f32, Value)> = spans
        .into_iter()
        .map(|(l, s)| {
            let most = s.iter().map(|s| s.2).fold(0.0, f32::max);
            (most, json!({"label": l, "confidence": r3(most), "spans": s.iter().map(|s| f.span(s.0, s.1)).collect::<Vec<_>>()}))
        })
        .collect();
    rows.sort_by(|x, y| y.0.total_cmp(&x.0));
    let most = a.i64("count").unwrap_or(40) as usize;
    let mut found = found;
    found.sort_by(|a, b| (b.last - b.first).cmp(&(a.last - a.first)).then(b.confidence.total_cmp(&a.confidence)));
    let things: Vec<Value> = found.iter().take(most).map(|t| with(f.span(t.first, t.last), json!({"is": t.labels, "confidence": r3(t.confidence), "bounds": t.places.first().map(|p| p.1)}))).collect();
    Ok(json!({"labels": rows.into_iter().take(most).map(|r| r.1).collect::<Vec<_>>(), "things": things}))
}
/// "9:16", "4:5", "1.85" -> width / height.
pub(crate) fn aspect(s: &str) -> Result<f64> {
    let v = match s.split_once([':', '/', 'x']) {
        Some((w, h)) => w.trim().parse::<f64>().ok().zip(h.trim().parse::<f64>().ok()).map(|(w, h)| w / h),
        None => s.trim().parse().ok(),
    };
    v.filter(|v| (0.1..=10.0).contains(v)).with_context(|| format!("aspect: '{s}' is not a shape; use 9:16, 1:1, 4:5 or a number"))
}
/// Keyframes as `param_set` takes them, in content seconds.
fn keys(k: &[Keyframe]) -> Value {
    let v: Vec<Value> = k
        .iter()
        .map(|k| {
            let mut o = json!({"t": round(k.t.secs(), 6), "v": [round(k.v[0] as f64, 4), round(k.v[1] as f64, 4)], "interp": k.interp});
            if k.interp == Interp::Bezier {
                o["ease"] = json!(k.ease)
            }
            o
        })
        .collect();
    json!({"keys": v})
}
/// Proposals for frames of other shapes. For media the keys are those of a clip that shows the stretch at normal speed.
fn shapes(x: &Stretch, a: &Args, part: &Part) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let (seen, cuts) = seen(f, a, first, last, part)?;
    let (sw, sh) = f.size();
    let wish = a.strings("aspect");
    let wish = if wish.is_empty() { ["9:16", "1:1", "4:5"].map(String::from).to_vec() } else { wish };
    let clip = x.clip.as_deref().cloned().unwrap_or_default();
    let mut out = vec![];
    for w in &wish {
        let k = aspect(w)?;
        // 1080 pixels on the short side
        let seq = if k < 1.0 { (1080.0, (1080.0 / k / 2.0).round() * 2.0) } else { ((1080.0 * k / 2.0).round() * 2.0, 1080.0) };
        let plan = ReframePath::plan(&seen, first, last, &cuts, sw / sh, &reframe_options(a, k))?;
        let p = plan.keys(&clip, (sw, sh), seq, &x.at, KEY_PX)?;
        out.push(json!({
            "aspect": w, "timeline": [seq.0, seq.1], "subject_fits_with_margin": round(plan.kept(), 3),
            "values": {"position": keys(&p.position), "zoom": keys(&p.zoom)},
        }));
    }
    let found = seen.iter().filter(|s| !s.interests.is_empty()).count();
    Ok(
        json!({"samples": seen.len(), "samples_with_subject": found, "cuts": cuts.iter().map(|c| f.at(*c)).collect::<Vec<_>>(), "proposals": out,
        "hint": "param_set(target=clip, values=proposal.values) on a timeline of that size, or stabilize(op=reframe) there"}),
    )
}
