//! `lens`: the distortion of a lens from the edges of a picture, and profiles of lenses by what files say of themselves.
use super::*;
use pn_engine::library as lib;
use pn_model::{Effect, ParamSet};
use pn_vision::frames::{Want, grab};

pub(super) fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "analyze" => analyze(app, a),
        "save" => save(app, a),
        "apply" => apply(app, a),
        _ => list(a),
    }
}
/// What the edges of some frames of a clip say together.
fn look(s: &Shot, frames: &[i64]) -> Result<pn_vision::lens::Lens> {
    let mut found = vec![];
    for f in frames {
        let p = grab(&s.f.src, *f, &Want::picture(1280, s.f.view()))?.picture.context("no picture")?;
        found.extend(pn_vision::lens::find(&p.luma()));
    }
    ensure!(!found.is_empty(), "there is nothing long and straight in the picture of clip:{} that says how its lens bends: at= a moment with walls, frames or a horizon, or param_set distort by eye", s.clip.id);
    // the one in the middle: a frame that is misled does not count
    found.sort_by(|a, b| a.distort.total_cmp(&b.distort));
    Ok(found.swap_remove(found.len() / 2))
}
fn analyze(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    let mut rows = vec![];
    for id in &clips {
        let s = Shot::open(app, &seq, *id)?;
        let n = s.shows.len();
        let frames = match a.get("at") {
            Some(_) => vec![s.shows[s.index(app, a, "at")?].2],
            None => [n / 6, n / 2, n - 1 - n / 6].map(|i| s.shows[i].2).to_vec(),
        };
        let l = look(&s, &frames)?;
        rows.push((*id, l))
    }
    let (_, info) = app.mutate(a, "Straighten lines", |p| {
        for (id, l) in &rows {
            let (s, c) = (schemas::clip_video(), p.clip_mut(seq.id, *id)?);
            c.video.set_f(s, "distort", round(l.distort, 4) as f32)?;
            // the second term where the edges ask for one, and none of one that was there before
            let e = round(l.edge, 4);
            if e == 0.0 { c.video.reset("distort_edge") } else { c.video.set_f(s, "distort_edge", e as f32)? }
        }
        Ok(())
    })?;
    let out: Vec<Value> = rows
        .iter()
        .map(|(id, l)| json!({"clip": cid(*id), "distort": round(l.distort, 4), "distort_edge": round(l.edge, 4), "edges": l.lines, "bend_before": round(l.before, 5), "bend_after": round(l.after, 5)}))
        .collect();
    Ok(with(info, json!({"clips": out})).into())
}
/// Camera, lens and focal length (mm), as the file of a clip names them, and how it was recorded.
struct Named {
    camera: String,
    lens: String,
    focal: Option<f64>,
    mode: Option<Mode>,
}
/// The size of a recording, and its pictures a second (of a photo none): a camera can record another part of its sensor in each.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Mode {
    size: [u32; 2],
    rate: Option<f64>,
}
impl Mode {
    fn of(m: &MediaItem) -> Option<Mode> {
        let v = m.info.video.first()?;
        Some(Mode { size: [v.width, v.height], rate: Some(v.rate.fps()).filter(|_| !m.info.is_still()) })
    }
    fn says(&self) -> String {
        let [w, h] = self.size;
        self.rate.map_or(format!("{w} x {h}"), |r| format!("{w} x {h} at {}", round(r, 2)))
    }
    /// The share of the width of the sensor that a camera records in it. None: nobody here knows.  1.1: of the Z f 3840 x 2160 at 60p and 50p is the DX crop, two
    /// thirds of the width; its other sizes and rates have none.)
    fn part(&self, camera: &str) -> Option<f64> {
        let name: String = camera.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        let fast = self.rate? > 48.0;
        (name.ends_with("nikonzf")).then_some(if self.size == [3840, 2160] && fast { 1.0 / 1.5 } else { 1.0 })
    }
    /// So many times as far from the middle its corners lie on the sensor as those of another one.
    fn reach(&self, camera: &str, of: &Mode) -> Option<f64> {
        let far = |m: &Mode| Some(m.part(camera)? * (1.0 + (m.size[1] as f64 / m.size[0].max(1) as f64).powi(2)).sqrt());
        Some(far(self)? / far(of)?)
    }
    /// The same part of the sensor, as far as can be told: the same size, and rates of one kind (up to 30, up to 60, faster). `None`: they may differ, and nobody knows.
    fn same(&self, camera: &str, o: &Mode) -> Option<bool> {
        if let Some(k) = self.reach(camera, o) {
            return Some((k - 1.0).abs() < 0.02);
        }
        let kind = |m: &Mode| m.rate.map(|r| (r > 31.0) as u8 + (r > 61.0) as u8);
        (self.size == o.size && kind(self) == kind(o)).then_some(true)
    }
}
fn named(app: &App, c: &Clip) -> Option<Named> {
    let p = app.begun();
    let m = p.media.get(&c.media)?;
    let of = |k: &str| m.info.meta.get(k).map(|x| x.trim().to_string()).unwrap_or_default();
    let camera = format!("{} {}", of("camera.make"), of("camera.model")).trim().to_string();
    let focal = of("focal_length").split_whitespace().next().and_then(|x| x.parse::<f64>().ok()).filter(|x| *x > 0.0);
    Some(Named { camera, lens: of("lens"), focal, mode: Mode::of(m) })
}
fn save(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let id = a.clip("clip", app, &seq)?;
    let c = seq.clip(id).context("clip")?;
    let n = named(app, c).filter(|n| !n.lens.is_empty() || !n.camera.is_empty()).with_context(|| format!("the file of {} '{}' names neither a lens nor a camera: a profile would fit nothing (library op=save, kind=section, section=lens keeps the values)", cid(id), c.name))?;
    let sc = schemas::clip_video();
    let at = c.local_time(c.start);
    let mut v = serde_json::Map::new();
    let d = c.video.f(sc, schemas::cv::DISTORT, at);
    v.insert("distort".into(), json!((d as f64 * 1e4).round() / 1e4));
    let edge = c.video.f(sc, schemas::cv::DISTORT_EDGE, at);
    if edge != 0.0 {
        v.insert("distort_edge".into(), json!((edge as f64 * 1e4).round() / 1e4));
    }
    if let (Some(e), Some(s)) = (c.fx.iter().find(|e| e.enabled && e.kind == "chromatic_correction"), schemas::video_fx("chromatic_correction")) {
        for k in ["red", "blue", "purple", "green", "radius"] {
            if !e.params.is_default(k) {
                v.insert(k.into(), json!((e.params.float(s, k, at) as f64 * 1e4).round() / 1e4));
            }
        }
    }
    ensure!(d != 0.0 || v.len() > 1, "{} '{}' has nothing to keep: no distort, no distort_edge and no chromatic_correction", cid(id), c.name);
    for (k, x) in [("camera", &n.camera), ("lens", &n.lens)] {
        if !x.is_empty() {
            v.insert(k.into(), json!(x));
        }
    }
    if let Some(f) = n.focal {
        v.insert("focal_length".into(), json!(format!("{f} mm")));
    }
    // (which part of the sensor it is of goes by how it was recorded)
    if let Some(m) = n.mode {
        v.insert("frame_size".into(), json!(format!("{} x {}", m.size[0], m.size[1])));
        if let Some(r) = m.rate {
            v.insert("frame_rate".into(), json!(format!("{}", round(r, 3))));
        }
    }
    let mut name = if n.lens.is_empty() { n.camera.clone() } else { n.lens.clone() };
    if let Some(f) = n.focal {
        name = format!("{name} {f} mm")
    }
    let name = a.str("name").map_or(name, String::from);
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"name": name, "values": v}).into());
    }
    // one that such a recording was given until now stays in the library, and is not given any more
    let before = lib::shelf().own.iter().filter(|o| of(o).is_some_and(|o| (o.lens.to_lowercase(), o.camera.to_lowercase(), o.focal) == (n.lens.to_lowercase(), n.camera.to_lowercase(), n.focal) && n.other(&o) == Other::No)).max_by_key(|o| o.id).map(|o| (o.key(), o.name.clone()));
    let key = super::super::library::edit(|s| s.add("lens", "", &name, v.clone()))?;
    let mut o = json!({"key": key, "name": name, "values": v});
    if let Some((k, was)) = before {
        o["instead_of"] = json!({"key": k, "name": was});
    }
    if n.unknown() {
        o["note"] = json!(format!("{LENGTH}: it fits the length that this recording was zoomed to, and is given to every recording of the lens that does not name its own"));
    }
    Ok(o.into())
}
const LENGTH: &str = "the file names a zoom lens and not its focal length";
/// A zoom by its name: "24-70mm", "FE 100-400mm F4.5", "24–105 mm".
fn zoom(lens: &str) -> bool {
    let c: Vec<char> = lens.chars().collect();
    let number = |i: &mut usize| {
        let from = *i;
        while c.get(*i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
            *i += 1
        }
        c[from..*i].iter().collect::<String>().parse::<f64>().ok()
    };
    (0..c.len()).filter(|i| c[*i].is_ascii_digit() && (*i == 0 || !c[*i - 1].is_ascii_digit() && c[*i - 1] != '.')).any(|from| {
        let mut i = from;
        let Some(a) = number(&mut i) else { return false };
        // ("24mm-70mm" too)
        if c[i..].starts_with(&['m', 'm']) {
            i += 2
        }
        if !matches!(c.get(i), Some('-' | '\u{2013}')) {
            return false;
        }
        i += 1;
        let Some(b) = number(&mut i) else { return false };
        while c.get(i) == Some(&' ') {
            i += 1
        }
        b > a && c.get(i).is_some_and(|c| c.eq_ignore_ascii_case(&'m')) && c.get(i + 1).is_some_and(|c| c.eq_ignore_ascii_case(&'m'))
    })
}
/// Whether a profile is of another part of the sensor than a recording.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Other {
    No,
    /// The corners of the recording lie so many times as far from the middle of the sensor as those of what the profile is of.
    By(f64),
    /// It is of another size or rate, and nobody knows what of the sensor is in it.
    Perhaps,
    /// The profile does not say what it is of (those of before), and the camera is one that records a part of its sensor at times.
    Unsaid,
}
impl Named {
    /// What a profile is of against this.
    fn other(&self, o: &Named) -> Other {
        let Some(m) = self.mode else { return Other::No };
        let Some(p) = o.mode else { return if m.part(&self.camera).is_some() { Other::Unsaid } else { Other::No } };
        match (m.same(&self.camera, &p), m.reach(&self.camera, &p)) {
            (Some(true), _) => Other::No,
            (_, Some(k)) => Other::By(k),
            _ => Other::Perhaps,
        }
    }
    /// It can be zoomed, and how far it was nobody says.
    fn unknown(&self) -> bool {
        self.focal.is_none() && zoom(&self.lens)
    }
}
/// What a profile is for.
fn of(o: &lib::Own) -> Option<Named> {
    let text = |k: &str| o.values.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    (o.kind == "lens").then(|| Named { camera: text("camera"), lens: text("lens"), focal: text("focal_length").split_whitespace().next().and_then(|x| x.parse().ok()), mode: mode(&o.values) })
}
fn mode(v: &serde_json::Map<String, Value>) -> Option<Mode> {
    let (w, h) = v.get("frame_size")?.as_str()?.split_once(" x ")?;
    Some(Mode { size: [w.parse().ok()?, h.parse().ok()?], rate: v.get("frame_rate").and_then(Value::as_str).and_then(|r| r.parse().ok()) })
}
/// The profile for what a file names. Of several that fit as well as each other it is one of the same part of the sensor, and of those the one that was kept last: whoever measures a lens again means
/// the new one.
fn fitting<'a>(all: &'a [lib::Own], n: &Named) -> Option<&'a lib::Own> {
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let off = |o: &Named| match (o.focal, n.focal) {
        (Some(a), Some(b)) => (a / b).ln().abs(),
        (None, None) => 0.0,
        // of a lens with one focal length it may not be said
        _ => 0.05,
    };
    let fits = |o: &Named| same(&o.lens, &n.lens) && (!o.lens.is_empty() || !o.camera.is_empty()) && (o.camera.is_empty() || n.camera.is_empty() || same(&o.camera, &n.camera));
    let part = |o: &Named| match n.other(o) {
        Other::No => 0,
        Other::By(_) => 1,
        Other::Unsaid => 2,
        Other::Perhaps => 3,
    };
    all.iter().filter_map(|o| of(o).filter(fits).map(|x| (off(&x), part(&x), o))).filter(|x| x.0 <= 0.1).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(b.2.id.cmp(&a.2.id))).map(|x| x.2)
}
fn apply(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    let shelf = lib::shelf();
    let (mut todo, mut without) = (vec![], vec![]);
    for id in &clips {
        let c = seq.clip(*id).context("clip")?;
        let n = named(app, c);
        match n.as_ref().and_then(|n| fitting(&shelf.own, n)) {
            Some(o) => {
                let other = n.as_ref().zip(of(o)).map_or(Other::No, |(n, o)| n.other(&o));
                todo.push((*id, o.clone(), n.as_ref().is_some_and(Named::unknown), other, n.and_then(|n| n.mode)))
            }
            None => {
                let why = match &n {
                    Some(n) if !n.lens.is_empty() || !n.camera.is_empty() => format!("no profile for {}", [n.camera.clone(), n.lens.clone(), n.focal.map_or(String::new(), |f| format!("{f} mm"))].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")),
                    _ => "its file names no lens".into(),
                };
                without.push(json!({"clip": cid(*id), "why": why}))
            }
        }
    }
    ensure!(!todo.is_empty(), "none of the clips has a profile: {}", without.iter().map(|w| format!("{} ({})", w["clip"].as_str().unwrap_or(""), w["why"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", "));
    todo.iter().for_each(|x| super::super::library::used(&x.1));
    let (done, info) = app.mutate(a, "Lens profile", |p| {
        let mut done = vec![];
        for (id, o, unknown, other, mode) in &todo {
            // (the terms of a lens go with r² and r⁴, r = 1 at the corners)
            let k = if let Other::By(k) = other { *k } else { 1.0 };
            let num = |k: &str| o.values.get(k).and_then(Value::as_f64);
            let new = p.new_id();
            let c = p.clip_mut(seq.id, *id)?;
            c.video.reset("distort");
            c.video.set_f(schemas::clip_video(), "distort", (num("distort").unwrap_or(0.0) * k.powi(2)) as f32)?;
            // the second term of the profile: one that has none (as those that were kept before there was one) leaves none
            c.video.reset("distort_edge");
            if let Some(e) = num("distort_edge").filter(|e| *e != 0.0) {
                c.video.set_f(schemas::clip_video(), "distort_edge", (e * k.powi(4)) as f32)?
            }
            let fringe: Vec<(&str, f64)> = ["red", "blue", "purple", "green", "radius"].into_iter().filter_map(|k| Some((k, num(k)?))).collect();
            if !fringe.is_empty() {
                let s = schemas::video_fx("chromatic_correction").context("effect")?;
                let i = match c.fx.iter().position(|e| e.kind == "chromatic_correction") {
                    Some(i) => i,
                    None => {
                        // what a lens did comes first
                        c.fx.insert(0, Effect::new(new, "chromatic_correction"));
                        0
                    }
                };
                let e = &mut c.fx[i];
                e.params = ParamSet::default();
                schemas::begin(&e.kind, &mut e.params);
                for (k, v) in fringe {
                    e.params.set_f(s, k, v as f32)?
                }
            }
            let mut row = json!({"clip": cid(*id), "profile": o.key(), "name": o.name});
            let mut notes = vec![];
            let is = mode.map_or(String::new(), |m| m.says());
            let was = self::mode(&o.values).map_or(String::new(), |m| m.says());
            match other {
                Other::No => {}
                Other::By(k) => {
                    row["sensor"] = json!("fitted");
                    notes.push(format!("the profile is of {was}, this recording is {is}, for which the camera uses another part of its sensor, {} times as far to the corners: what the profile says was worked out for that", round(*k, 3)))
                }
                Other::Perhaps => {
                    row["sensor"] = json!("unknown");
                    notes.push(format!("the profile is of {was} and this recording is {is}: where the camera records another part of its sensor the profile is too strong or too weak, look whether lines are straight, or lens op=analyze"))
                }
                Other::Unsaid => {
                    row["sensor"] = json!("unknown");
                    notes.push(format!("the profile does not say of which size and rate it is, and this camera records a part of its sensor in some (this recording is {is}): look whether lines are straight, or lens op=analyze and op=save"))
                }
            }
            if *unknown {
                let length = o.values.get("focal_length").and_then(Value::as_str).map_or("a length that was not named either".to_string(), String::from);
                row["zoom"] = json!("unknown");
                notes.push(format!("{LENGTH}: this profile is of {length}, look whether lines are straight, or lens op=analyze"))
            }
            if !notes.is_empty() {
                row["note"] = json!(notes.join("; "))
            }
            done.push(row)
        }
        Ok(done)
    })?;
    Ok(with(info, json!({"applied": done, "without": without})).into())
}
fn list(a: &Args) -> Result<Out> {
    let text = a.str("text").unwrap_or("").to_lowercase();
    let shelf = lib::shelf();
    let rows: Vec<Value> = shelf.own.iter().filter(|o| o.kind == "lens" && (text.is_empty() || o.name.to_lowercase().contains(&text))).map(|o| json!({"key": o.key(), "name": o.name, "values": o.values})).collect();
    Ok(json!({"profiles": rows}).into())
}
