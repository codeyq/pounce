//! What `media_analyze` says about what footage shows: quality, best frames, kind of shot, people, text, things, other frame shapes.
use super::stabilize::{KEY_PX, reframe_options, seen};
use super::*;
use pn_model::Keyframe;
use pn_vision::camera::{CameraOptions, CameraPath};
use pn_vision::quality::{self, QualityOptions};
use pn_vision::reframe::ReframePath;
use pn_vision::{faces, search, shot, text};
use std::collections::BTreeMap;

pub(crate) const OPS: [&str; 8] = ["quality", "best_frames", "shot_type", "faces", "ocr", "slate", "objects", "reframe"];

pub(crate) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let list = footage(app, a)?;
    if a.op() == "faces" {
        return people(c, a, &list);
    }
    let write = a.bool("write") == Some(true);
    let (mut out, mut found): (Vec<Value>, Vec<(Id, Facts)>) = (vec![], vec![]);
    let share = shares(list.iter().map(|s| (s.last - s.first + 1) as f64 / s.f.fps()));
    for (s, (from, to)) in list.iter().zip(share) {
        let part = Part { c, what: format!("{} of {}", a.op().replace('_', " "), s.f.media.name), from, to };
        let r = match a.op() {
            "quality" => shots(s, a, &part)?,
            "best_frames" => best(s, a, &part)?,
            "shot_type" => kinds(s, a, &part)?,
            "ocr" => read(s, a, &part)?,
            "slate" => slate(s, a, &part)?,
            "objects" => things(s, a, &part)?,
            _ => shapes(s, a, &part)?,
        };
        part.report(1.0);
        if write && s.clip.is_none() {
            found.push((s.f.media.id, facts(a.op(), &r)));
        }
        let r = with(s.name(), r);
        crate::partial::tell(&r);
        out.push(r);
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
fn kinds(x: &Stretch, a: &Args, part: &Part) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let path = part.step(0.0, 0.6, |ctl| camera(f, first, last, true, ctl))?;
    let moves = shot::camera_moves(&path, f.fps());
    let mut sizes: Vec<(i64, Option<(shot::ShotSize, f32)>, usize)> = vec![];
    part.step(0.6, 1.0, |ctl| {
        pn_vision::frames::read(
            &f.src,
            pn_vision::frames::Order::new(first, last).every(f.step(a, 2.0)),
            &pn_vision::frames::Want::picture(1280, f.view()),
            ctl,
            |v| {
                let p = v.picture.context("no picture")?;
                let faces = pn_vision::apple::faces(&p, false, false)?;
                let people: Vec<geom::Box2> = pn_vision::apple::people(&p, false)?.into_iter().map(|b| b.0).collect();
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
            with(f.span(a, b), json!({"size": size, "people": n.get(n.len() / 2).copied().unwrap_or(0), "camera": m}))
        })
        .collect::<Vec<_>>();
    Ok(json!({"shots": list}))
}
/// Everybody in all the footage at once: the same person has the same number everywhere.
fn people(c: &Ctx, a: &Args, list: &[Stretch]) -> Result<Out> {
    let mut tracks: Vec<(usize, faces::FaceTrack)> = vec![];
    let share = shares(list.iter().map(|s| (s.last - s.first + 1) as f64 / s.f.fps()));
    for ((i, Stretch { f, first, last, .. }), (from, to)) in list.iter().enumerate().zip(share) {
        let part = Part { c, what: format!("faces in {}", f.media.name), from, to };
        let t = part.run(|ctl| faces::analyze(&f.src, f.media.info.fingerprint, *first, *last, f.step(a, 6.0), f.view(), &[], ctl))?;
        tracks.extend(t.into_iter().map(|t| (i, t)));
    }
    let who = faces::group(&tracks.iter().map(|t| t.1.clone()).collect::<Vec<_>>(), &Default::default());
    let mut by: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    for ((i, t), p) in tracks.iter().zip(who) {
        let f = &list[*i].f;
        let eyes: Vec<f32> = t.samples.iter().filter_map(|s| s.eyes).collect();
        let best = t.best().map(|b| with(f.at(b.frame), json!({"bounds": b.bounds, "quality": r3(b.quality)})));
        by.entry(p).or_default().push(with(
            f.span(t.first(), t.last()),
            json!({
                "media": mid(f.media.id), "samples": t.samples.len(), "best": best,
                "eyes_closed": (!eyes.is_empty()).then(|| r3(eyes.iter().filter(|e| **e < 0.45).count() as f32 / eyes.len() as f32)),
            }),
        ));
    }
    let people: Vec<Value> = by.into_iter().map(|(p, t)| json!({"person": p + 1, "tracks": t})).collect();
    Ok(json!({"people": people, "note": "grouping by person is a suggestion: look at the best frames before relying on it"}).into())
}
fn languages(a: &Args) -> Vec<String> {
    let v = a.strings("languages");
    if v.is_empty() { text::LANGUAGES.map(String::from).to_vec() } else { v }
}
fn read(x: &Stretch, a: &Args, part: &Part) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let l = languages(a);
    let l: Vec<&str> = l.iter().map(String::as_str).collect();
    let v = part.run(|ctl| text::read_screen(&f.src, first, last, f.step(a, 2.0), f.view(), &l, ctl))?;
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
fn things(x: &Stretch, a: &Args, part: &Part) -> Result<Value> {
    let (f, first, last) = (&x.f, x.first, x.last);
    let step = f.step(a, 2.0);
    let v = part.run(|ctl| search::index(&f.src, f.media.info.fingerprint, first, last, step, f.view(), true, ctl))?;
    // samples that agree follow each other
    let mut spans: BTreeMap<String, Vec<(i64, i64, f32)>> = BTreeMap::new();
    for e in &v {
        for (l, k) in &e.labels {
            let s = spans.entry(l.clone()).or_default();
            match s.last_mut().filter(|s| e.frame - s.1 <= 2 * step as i64) {
                Some(s) => (s.1, s.2) = (e.frame, s.2.max(*k)),
                None => s.push((e.frame, e.frame, *k)),
            }
        }
    }
    let mut rows: Vec<(f32, Value)> = spans
        .into_iter()
        .map(|(l, s)| {
            let most = s.iter().map(|s| s.2).fold(0.0, f32::max);
            (most, json!({"label": l, "confidence": r3(most), "spans": s.iter().map(|s| f.span(s.0, s.1)).collect::<Vec<_>>()}))
        })
        .collect();
    rows.sort_by(|x, y| y.0.total_cmp(&x.0));
    Ok(json!({"labels": rows.into_iter().take(a.i64("count").unwrap_or(40) as usize).map(|r| r.1).collect::<Vec<_>>()}))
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
