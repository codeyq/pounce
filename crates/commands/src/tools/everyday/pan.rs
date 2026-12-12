use super::*;
use pn_model::schemas::cv;

pub(super) fn tool() -> D {
    D { name: "pan_zoom", title: "Pan and zoom", zh: "平移缩放", core: false, ro: false, destr: false, idem: true, ops: &["set", "swap", "clear", "get", "punch", "beats", "depth"],
        desc: "op=beats(clips? default the lowest track with recordings, kind=zoom|shake, strength 0..1 (default 0.4: 8 % closer, a shake by 2 % of the width)): the pictures go with the music of the timeline: on its beats (every second or fourth one where they come fast) they come closer for a moment or shake, and between them they are as they were; clips that move already are left alone. op=punch(clips? default the lowest track with recordings, amount=1.15, split=true, longest=8): somebody speaks, and every other shot of the same recording comes closer around their face, so that jump cuts look meant; shots longer than `longest` seconds are cut where a sentence begins first (subtitles or a transcript say where); shots that move are left alone. op=depth(clips: photos, preset=zoom_in|zoom_out|pan_left|pan_right, amount=1.1): a photo with depth: who or what is in front is cut out onto the track above, what is behind is filled in, and both move at their own pace; amount: how much more the front grows. The other ops: Moves over a picture: the part of it that fills the frame at the first frame of the clip (start) and at the last (end), written as keyframes of position and zoom. A part: {x, y, w, h} of the frame as the fitted picture fills it, in percent (\"25%\") or px of the timeline; w alone (or h) gives the shape of the frame; or {zoom: 1.2, cx, cy} (centre, 0..1). op=set(clips, start, end, ease) or set(clips, preset, amount?) presets: zoom_in, zoom_out, pan_left, pan_right, pan_up, pan_down, push_in_left, push_in_right; amount: 1.15 = the picture is enlarged by 15 %. ease: linear, ease_in, ease_out, ease_both (default: as the move of the clip is, else ease_both). In between zoom and position follow the same curve, so every point of the picture moves on a straight line. lock=false allows parts of another shape than the frame (the picture is stretched). ; swap(clips) exchanges start and end ; clear(clips) takes the move away ; get(clips) both parts.",
        schema: || obj(json!({"clips": clips_s(), "start": free("Part at the first frame."), "end": free("Part at the last frame."), "preset": en(PRESETS, "Ready-made move."), "kind": en(crate::tools::pulse::KINDS, "op=beats: what a beat does (default zoom)."), "strength": num("op=beats: how far it goes, 0..1 (default 0.4)."), "amount": num("Presets: enlargement, 1.01 to 4 (default 1.15)."), "ease": en(EASES, "How it begins and ends (default: as it is)."), "lock": boolean("Parts have the shape of the frame (default true)."), "split": boolean("punch: cut long shots first (default true)."), "longest": num("punch: seconds that a shot may last."), "timeline": tl_s()})), run }
}
const PRESETS: &[&str] = &["zoom_in", "zoom_out", "pan_left", "pan_right", "pan_up", "pan_down", "push_in_left", "push_in_right"];
const EASES: &[&str] = &["linear", "ease_in", "ease_out", "ease_both"];
/// A part of the frame in px: left, top, width, height.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Part {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl Part {
    fn about(cx: f64, cy: f64, w: f64, h: f64) -> Part {
        Part { x: cx - w / 2.0, y: cy - h / 2.0, w, h }
    }
    /// (position, zoom) that bring it to the whole frame, for an anchor in px from the middle.
    fn look(self, fw: f64, fh: f64, anchor: (f64, f64)) -> ([f32; 4], [f32; 4]) {
        let (zx, zy) = (fw / self.w, fh / self.h);
        let (cx, cy) = (self.x + self.w / 2.0 - fw / 2.0, self.y + self.h / 2.0 - fh / 2.0);
        ([(-(cx - anchor.0) * zx) as f32, (-(cy - anchor.1) * zy) as f32, 0.0, 0.0], [zx as f32, zy as f32, 0.0, 0.0])
    }
    fn of(pos: [f32; 4], zoom: [f32; 4], fw: f64, fh: f64, anchor: (f64, f64)) -> Part {
        let (zx, zy) = (zoom[0] as f64, zoom[1] as f64);
        Part::about(fw / 2.0 + anchor.0 - pos[0] as f64 / zx, fh / 2.0 + anchor.1 - pos[1] as f64 / zy, fw / zx, fh / zy)
    }
    fn json(self) -> Value {
        let r = |x: f64| (x * 1e3).round() / 1e3;
        json!({"x": r(self.x), "y": r(self.y), "w": r(self.w), "h": r(self.h)})
    }
}
fn number(v: &Value, of: f64, k: &str) -> Result<f64> {
    let bad = || format!("'{k}': cannot read {v}; use px or \"25%\"");
    let x = match v {
        Value::Number(n) => n.as_f64().with_context(bad)?,
        Value::String(s) => match s.trim().strip_suffix('%') {
            Some(x) => x.trim().parse::<f64>().ok().with_context(bad)? / 100.0 * of,
            None => s.trim().trim_end_matches("px").trim().parse::<f64>().ok().with_context(bad)?,
        },
        _ => bail!("{}", bad()),
    };
    ensure!(x.is_finite(), bad());
    Ok(x)
}
fn part(v: &Value, name: &str, fw: f64, fh: f64, lock: bool) -> Result<Part> {
    let o = v.as_object().with_context(|| format!("'{name}' is a part of the frame: {{x, y, w, h}} or {{zoom, cx, cy}}"))?;
    for k in o.keys() {
        ensure!(["x", "y", "w", "h", "zoom", "cx", "cy"].contains(&k.as_str()), "'{name}': unknown key '{k}'; use x, y, w, h or zoom, cx, cy");
    }
    let (by_zoom, by_place) = (["zoom", "cx", "cy"].iter().find(|k| o.contains_key(**k)), ["x", "y", "w", "h"].iter().find(|k| o.contains_key(**k)));
    if let (Some(z), Some(p)) = (by_zoom, by_place) {
        bail!("'{name}': {z} and {p} are two ways to say it: give zoom, cx, cy or x, y, w, h")
    }
    let n = |k: &str, of: f64| o.get(k).map(|v| number(v, of, k)).transpose();
    let p = if o.contains_key("zoom") {
        let z = n("zoom", 1.0)?.unwrap_or(1.0);
        ensure!((0.05..=50.0).contains(&z), "'{name}': zoom is out of range: 0.05 to 50");
        let (cx, cy) = (n("cx", 1.0)?.unwrap_or(0.5), n("cy", 1.0)?.unwrap_or(0.5));
        Part::about(cx * fw, cy * fh, fw / z, fh / z)
    } else {
        let (w, h) = match (n("w", fw)?, n("h", fh)?) {
            (Some(w), Some(h)) => {
                ensure!(!lock || (w * fh / (h * fw) - 1.0).abs() < 2e-3, "'{name}': {w:.1} x {h:.1} px is not the shape of the frame ({fw:.0} x {fh:.0}): give w alone, or lock=false to stretch the picture");
                (w, h)
            }
            (Some(w), None) => (w, w * fh / fw),
            (None, Some(h)) => (h * fw / fh, h),
            _ => bail!("'{name}' needs w (or h), or zoom"),
        };
        Part { x: n("x", fw)?.unwrap_or((fw - w) / 2.0), y: n("y", fh)?.unwrap_or((fh - h) / 2.0), w, h }
    };
    ensure!(p.w >= fw / 50.0 && p.h >= fh / 50.0, "'{name}': a part is at least 2 % of the frame");
    Ok(p)
}
fn preset(id: &str, amount: f64, fw: f64, fh: f64) -> (Part, Part) {
    let whole = Part { x: 0.0, y: 0.0, w: fw, h: fh };
    let (w, h) = (fw / amount, fh / amount);
    let at = |x: f64, y: f64| Part { x: (fw - w) * x, y: (fh - h) * y, w, h };
    match id {
        "zoom_out" => (at(0.5, 0.5), whole),
        "pan_left" => (at(1.0, 0.5), at(0.0, 0.5)),
        "pan_right" => (at(0.0, 0.5), at(1.0, 0.5)),
        "pan_up" => (at(0.5, 1.0), at(0.5, 0.0)),
        "pan_down" => (at(0.5, 0.0), at(0.5, 1.0)),
        "push_in_left" => (whole, at(0.0, 0.5)),
        "push_in_right" => (whole, at(1.0, 0.5)),
        _ => (whole, at(0.5, 0.5)),
    }
}
fn ends(seq: &Sequence, c: &Clip) -> (Time, Time) {
    (c.key_origin, c.key_origin + (c.dur - seq.rate.frame_dur()).max(Time::ZERO))
}
fn both(seq: &Sequence, c: &Clip) -> (Part, Part) {
    let sc = schemas::clip_video();
    let v = c.video.v2(sc, cv::ANCHOR, c.key_origin);
    let (t0, t1) = ends(seq, c);
    let at = |t: Time| Part::of(c.video.get(sc, cv::POSITION, t), c.video.get(sc, cv::ZOOM, t), seq.width as f64, seq.height as f64, (v.x as f64, v.y as f64));
    (at(t0), at(t1))
}
/// The parts of the frame that fill it at the first and at the last picture of a clip: left, top, width, height in px.
pub fn parts(seq: &Sequence, c: &Clip) -> [[f64; 4]; 2] {
    let (a, b) = both(seq, c);
    [a, b].map(|p| [p.x, p.y, p.w, p.h])
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "punch" {
        return crate::tools::punch::run(app, c, a);
    }
    if a.op() == "beats" {
        return crate::tools::pulse::run(app, a);
    }
    if a.op() == "depth" {
        return crate::tools::vision::front::depth(app, c, a);
    }
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    let sc = schemas::clip_video();
    let (fw, fh) = (seq.width as f64, seq.height as f64);
    for i in &clips {
        let (t, _, c) = seq.find(*i).context("clip")?;
        ensure!(t.kind == TrackKind::Video, "{} '{}' is not a picture", cid(*i), c.name);
        let turned = ["rotation", "pitch", "yaw", "flip_h", "flip_v"].into_iter().find(|k| !c.video.is_default(k));
        ensure!(a.op() != "set" || turned.is_none(), "{} '{}' is turned ({}): a move over the picture needs it upright, reset that first", cid(*i), c.name, turned.unwrap_or(""));
        ensure!(!c.video.animated("anchor"), "{} '{}' has a moving anchor: the parts of the picture are not fixed, reset it first", cid(*i), c.name);
    }
    let anchor = |c: &Clip| {
        let v = c.video.v2(sc, cv::ANCHOR, c.key_origin);
        (v.x as f64, v.y as f64)
    };
    let parts = |c: &Clip| both(&seq, c);
    let op = a.op();
    if op == "get" {
        let rows: Vec<Value> = clips.iter().filter_map(|i| seq.clip(*i)).map(|c| { let (x, y) = parts(c); json!({"clip": cid(c.id), "start": x.json(), "end": y.json(), "moves": c.video.animated("zoom") || c.video.animated("position"), "frame": [seq.width, seq.height]}) }).collect();
        return Ok(json!({"clips": rows}).into());
    }
    let lock = a.bool("lock").unwrap_or(true);
    let wanted = match op {
        "set" => Some(match a.str("preset") {
            Some(id) => {
                ensure!(a.get("start").is_none() && a.get("end").is_none(), "give preset, or start and end, not both");
                let k = a.f64("amount").unwrap_or(1.15);
                ensure!((1.01..=4.0).contains(&k), "'amount' is out of range: 1.01 to 4");
                preset(id, k, fw, fh)
            }
            None => (part(a.get("start").context("set needs start and end, or preset")?, "start", fw, fh, lock)?, part(a.get("end").context("set needs end")?, "end", fw, fh, lock)?),
        }),
        _ => None,
    };
    let kept = a.str("ease").is_none();
    let ease = match a.str("ease").unwrap_or("ease_both") {
        "linear" => None,
        "ease_in" => Some([0.42, 0.0, 1.0, 1.0]),
        "ease_out" => Some([0.0, 0.0, 0.58, 1.0]),
        _ => Some(pn_model::EASE_DEFAULT),
    };
    let (r, info) = app.mutate(a, "Pan and zoom", |p| {
        let mut out = vec![];
        for i in &clips {
            let now = seq.clip(*i).context("clip")?;
            let (x, y) = match &wanted {
                Some(w) => *w,
                None => {
                    let (x, y) = parts(now);
                    (y, x)
                }
            };
            let (t0, t1) = ends(&seq, now);
            let had = ["zoom", "position"].into_iter().find(|k| now.video.animated(k));
            let c = p.clip_mut(seq.id, *i)?;
            if op == "clear" {
                c.video.reset("position");
                c.video.reset("zoom");
                continue;
            }
            if op == "swap" {
                ensure!(had.is_some(), "{} '{}' has no move to swap", cid(*i), c.name);
            }
            let (a0, a1) = (x.look(fw, fh, anchor(now)), y.look(fw, fh, anchor(now)));
            for (id, v0, v1) in [("position", a0.0, a1.0), ("zoom", a0.1, a1.1)] {
                // how it goes now: both as the zoom (else the position) does, or every axis in a way of its own
                let of = if op == "swap" || kept { had.map(|h| if now.video.split(id) { id } else { h }) } else { None };
                let first = |l: &[Keyframe]| l.first().map(|k| (k.interp, k.ease));
                let axes: Option<Vec<(Interp, [f32; 4])>> = of.and_then(|o| {
                    let l: Vec<_> = now.video.axes(o)?.iter().map(|l| first(l)).collect();
                    let any = l.iter().flatten().next().copied()?;
                    Some(l.into_iter().map(|x| x.unwrap_or(any)).collect())
                });
                let whole = match (&axes, of.and_then(|o| now.video.keys(o)), ease) {
                    (Some(l), ..) => Some(l[0]),
                    (_, Some(k), _) => first(k),
                    (.., Some(e)) => Some((Interp::Bezier, e)),
                    _ => None,
                };
                c.video.reset(id);
                let mut k = Keyframe::vec(t0, v0);
                if let Some((i, e)) = whole {
                    (k.interp, k.ease) = (i, e)
                }
                if t1 > t0 {
                    c.video.set_keys(sc, id, vec![k, Keyframe::vec(t1, v1)])?;
                    if let Some(l) = axes {
                        c.video.separate(sc, id)?;
                        c.video.change_keys(sc, id, |c, k| {
                            let mut k = k.to_vec();
                            (k[0].interp, k[0].ease) = l[c.unwrap_or(0)];
                            Ok(k)
                        })?;
                    }
                } else {
                    c.video.set(sc, id, v0, None)?
                }
            }
            out.push(json!({"clip": cid(*i), "start": x.json(), "end": y.json()}))
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"clips": r})).into())
}
