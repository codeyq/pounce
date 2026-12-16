use super::*;
use pn_model::schemas::cv;

pub(super) fn tool() -> D {
    D { name: "crop", title: "Crop", zh: "裁切", core: false, ro: false, destr: false, idem: true, ops: &["set", "aspect", "reset", "get"],
        desc: "The crop of pictures by sides. Pixels are pixels of the timeline, percent are of the picture as it is fitted into the frame before position, zoom and rotation; a side may be given as \"10%\", \"120px\" or a number (px), each clip gets its own pixels. op=set(clips, left?, right?, top?, bottom?, soft?, stays?, at?) sides that are not given stay; soft: width of the soft edge in px, a straight ramp centred on the crop edge (half of it inside, half outside); stays=true keeps the cropped area in its place in the frame while the picture moves and zooms inside it, false (default) lets it move with the picture. A crop with keyframes gets one at at (default: the playhead). ; aspect(clips, ratio, x?, y?) what is left has this shape (\"2.39\", \"2.39:1\", \"9:16\"), x and y 0..1 say where (default 0.5, the middle) ; reset(clips) ; get(clips, at?) px, percent and the size of the fitted picture.",
        schema: || obj(json!({"clips": clips_s(), "left": side("left"), "right": side("right"), "top": side("top"), "bottom": side("bottom"), "soft": num("Soft edge, px of the timeline (0..1000)."), "stays": boolean("The area stays in the frame."), "ratio": st("\"2.39:1\", \"16:9\", \"1.85\"."), "x": num("0 left .. 1 right."), "y": num("0 top .. 1 bottom."), "at": time_s(), "timeline": tl_s()})), run }
}
fn side(s: &str) -> Value {
    json!({"description": format!("Cut off at the {s}: \"10%\", \"120px\" or px."), "anyOf": [{"type": "string"}, {"type": "number"}]})
}
/// Size of a clip's own picture (of its recording, of the timeline that it holds), px.
pub(crate) fn source(p: &Project, s: &Sequence, c: &Clip) -> (f64, f64) {
    let (w, h) = match c.kind {
        ClipKind::Media => p.media.get(&c.media).and_then(|m| m.info.video.get(c.stream as usize).or(m.info.video.first())).map_or((s.width, s.height), |v| (v.width, v.height)),
        ClipKind::Compound | ClipKind::Multicam => p.seq(c.sequence).map_or((s.width, s.height), |q| (q.width, q.height)),
        _ => (s.width, s.height),
    };
    (w.max(1) as f64, h.max(1) as f64)
}
/// Size of a clip's picture as it is fitted into the frame, before its transform.
pub(crate) fn fitted(p: &Project, s: &Sequence, c: &Clip, lt: Time) -> (f64, f64) {
    let (w, h) = source(p, s, c);
    let sc = schemas::clip_video();
    let mut plain = Clip::default();
    let _ = plain.video.set_f(sc, "fit", s.scaling_of(c, lt) as f32);
    pn_render::geometry(&plain, Time::ZERO, w, h, s, s.width, s.height).size
}
/// A side in px of the timeline.
fn px(v: &Value, of: f64, name: &str) -> Result<f64> {
    let bad = || format!("'{name}': cannot read {v}; use \"10%\", \"120px\" or a number of px");
    let x = match v {
        Value::Number(n) => n.as_f64().with_context(bad)?,
        Value::String(s) => {
            let s = s.trim();
            match (s.strip_suffix('%'), s.strip_suffix("px")) {
                (Some(x), _) => x.trim().parse::<f64>().ok().with_context(bad)? / 100.0 * of,
                (_, Some(x)) => x.trim().parse::<f64>().ok().with_context(bad)?,
                _ => s.parse::<f64>().ok().with_context(bad)?,
            }
        }
        _ => bail!("{}", bad()),
    };
    ensure!(x.is_finite() && x >= 0.0 && x <= of + 1e-6, "'{name}': {v} is out of range: 0 to {of:.0} px (0 to 100 %)");
    Ok(x)
}
pub(crate) fn ratio(s: &str) -> Result<f64> {
    let num = |x: &str| x.trim().parse::<f64>().ok().filter(|x| x.is_finite() && *x > 0.0);
    let r = match s.split_once([':', '/', 'x']) {
        Some((a, b)) => num(a).zip(num(b)).map(|(a, b)| a / b),
        None => num(s),
    };
    r.filter(|r| (0.05..=20.0).contains(r)).with_context(|| format!("'{s}' is not a shape: use \"2.39:1\", \"16:9\" or \"1.85\""))
}
fn write(c: &mut Clip, v: [f32; 4], key: Option<Time>) -> Result<()> {
    let s = schemas::clip_video();
    if v == [0.0; 4] && !c.video.animated("crop") {
        c.video.reset("crop");
        return Ok(());
    }
    c.video.set(s, "crop", v, key)
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    let sc = schemas::clip_video();
    let p0 = app.project();
    let mut at = a.time("at", app, &seq)?;
    for i in &clips {
        let (t, _, c) = seq.find(*i).context("clip")?;
        ensure!(t.kind == TrackKind::Video, "{} '{}' is not a picture", cid(*i), c.name);
        // a time that was asked for is one of each clip
        if let Some(t) = at {
            at = Some(crate::there::within(&seq, c, t)?)
        }
    }
    // the time of a keyframe: what was asked for, else the playhead
    let key = |c: &Clip| -> Result<Option<Time>> {
        if !c.video.animated("crop") {
            return Ok(None);
        }
        let t = seq.rate.snap_down(at.unwrap_or(app.playhead(&seq)));
        ensure!(c.contains(t), "the crop of {} has keyframes: give at, a time inside of it ({} to {})", cid(c.id), tc(&seq, c.start), tc(&seq, c.end()));
        Ok(Some(c.local_time(t)))
    };
    let lt = |c: &Clip| c.local_time(seq.rate.snap_down(at.unwrap_or(app.playhead(&seq))).clamp(c.start, c.end() - Time(1)));
    if a.op() == "get" {
        let rows: Vec<Value> = clips
            .iter()
            .filter_map(|i| seq.clip(*i))
            .map(|c| {
                let (w, h) = fitted(&p0, &seq, c, lt(c));
                let v = c.video.get(sc, cv::CROP, lt(c)).map(|x| x as f64);
                let pc = |x: f64, of: f64| (x / of.max(1.0) * 1e4).round() / 100.0;
                json!({"clip": cid(c.id), "picture_px": [w.round(), h.round()], "px": {"left": v[0], "right": v[1], "top": v[2], "bottom": v[3]}, "percent": {"left": pc(v[0], w), "right": pc(v[1], w), "top": pc(v[2], h), "bottom": pc(v[3], h)}, "soft": c.video.f(sc, cv::CROP_SOFT, lt(c)), "stays": c.video.b(sc, cv::CROP_STAYS, lt(c)), "animated": c.video.animated("crop")})
            })
            .collect();
        return Ok(json!({"clips": rows}).into());
    }
    let mut new: Vec<(Id, Option<[f32; 4]>, Option<Time>)> = vec![];
    for i in &clips {
        let c = seq.clip(*i).context("clip")?;
        let (w, h) = fitted(&p0, &seq, c, lt(c));
        match a.op() {
            "set" => {
                let mut v = c.video.get(sc, cv::CROP, lt(c)).map(|x| x as f64);
                let mut any = false;
                for (k, name, of) in [(0, "left", w), (1, "right", w), (2, "top", h), (3, "bottom", h)] {
                    if let Some(x) = a.get(name) {
                        v[k] = px(x, of, name)?;
                        any = true
                    }
                }
                for (k, of, what) in [(0, w, "left and right"), (2, h, "top and bottom")] {
                    ensure!(!any || v[k] + v[k + 1] < of, "{}: {what} cut off {:.1} of {of:.0} px: nothing would be left", cid(*i), v[k] + v[k + 1]);
                }
                new.push((*i, any.then_some(v.map(|x| x as f32)), key(c)?))
            }
            "aspect" => {
                let r = ratio(a.need("ratio")?)?;
                let at01 = |k: &str| -> Result<f64> {
                    let x = a.f64(k).unwrap_or(0.5);
                    ensure!((0.0..=1.0).contains(&x), "'{k}' is out of range: 0 to 1");
                    Ok(x)
                };
                let (x, y) = (at01("x")?, at01("y")?);
                let mut v = [0.0f64; 4];
                if w / h > r {
                    let cut = w - h * r;
                    (v[0], v[1]) = (cut * x, cut * (1.0 - x))
                } else {
                    let cut = h - w / r;
                    (v[2], v[3]) = (cut * y, cut * (1.0 - y))
                }
                new.push((*i, Some(v.map(|x| x as f32)), key(c)?))
            }
            _ => new.push((*i, None, None)),
        }
    }
    let soft = a.f64("soft");
    if let Some(x) = soft {
        ensure!((0.0..=1000.0).contains(&x), "'soft' is out of range: 0 to 1000 px")
    }
    let reset = a.op() == "reset";
    let (r, info) = app.mutate(a, "Crop", |p| {
        let mut out = vec![];
        for (i, v, k) in &new {
            let c = p.clip_mut(seq.id, *i)?;
            if reset {
                for id in ["crop", "crop_soft", "crop_stays"] {
                    c.video.reset(id)
                }
            }
            if let Some(v) = v {
                write(c, *v, *k)?;
                out.push(json!({"clip": cid(*i), "px": {"left": v[0], "right": v[1], "top": v[2], "bottom": v[3]}}))
            }
            if let Some(x) = soft {
                c.video.set(sc, "crop_soft", [x as f32, 0.0, 0.0, 0.0], k.filter(|_| c.video.animated("crop_soft")))?
            }
            if let Some(b) = a.bool("stays") {
                c.video.set(sc, "crop_stays", [b as u8 as f32, 0.0, 0.0, 0.0], None)?
            }
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"clips": r})).into())
}
