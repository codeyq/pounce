//! One pixel of a frame as numbers (`frame_get op=pixel`), or the mean of a square around it. On the output side it is the picture that the viewer
//! and files show; on the source side what the recording holds at that place, in the camera's own code values.
use super::view::{media_frame, shot, times, told, warned};
use super::*;
use pn_color as pc;
use pn_media::Image as Img;
use pn_render::viewer::Probe;
use pn_render::{Content, Item, Layer, Plan, Quality, RenderOpts};
use std::sync::Arc;

/// Largest square: 129 pixels.
pub const RADIUS: u32 = 64;
/// The square around a pixel as far as it lies in the picture: mean of the colour where there is any, and the share of it that is covered.
pub fn mean(i: &Img, x: u32, y: u32, radius: u32) -> [f32; 4] {
    let (x0, x1) = (x.saturating_sub(radius), (x + radius).min(i.w - 1));
    let (y0, y1) = (y.saturating_sub(radius), (y + radius).min(i.h - 1));
    let mut s = [0f64; 4];
    for row in y0..=y1 {
        for p in &i.px[(row * i.w + x0) as usize..=(row * i.w + x1) as usize] {
            (0..4).for_each(|c| s[c] += p[c] as f64);
        }
    }
    let n = ((x1 - x0 + 1) * (y1 - y0 + 1)) as f64;
    let a = s[3].max(1e-9);
    // (colour stands in the picture multiplied by its coverage)
    [s[0] / a, s[1] / a, s[2] / a, s[3] / n].map(|v| v as f32)
}
/// Code values that mean scene light, not light of a display.
pub fn scene(s: pc::ColorSpace) -> bool {
    s.scene_referred() && !matches!(s.tf, pc::Transfer::Hlg | pc::Transfer::Rec709Oetf)
}
pub fn space_id(s: pc::ColorSpace) -> Option<&'static str> {
    pc::space_def(s).map(|d| d.id)
}
/// Stops around mid grey; None for what is no light.
pub fn stops(linear: f32) -> Option<f32> {
    (linear > 1e-6).then(|| (linear / 0.18).log2())
}
fn numbers(x: u32, y: u32, c: [f32; 4], sp: pc::ColorSpace, peak: f32) -> Value {
    let p = Probe::new(x, y, c, sp, peak);
    let r = |v: f32| json!((v as f64 * 1e4).round() / 1e4);
    let r3 = |v: [f32; 3]| json!(v.map(r));
    let mut o = json!({"xy": [x, y], "rgb": r3(p.rgb), "code8": p.code8, "code10": p.code10, "hsl": r3(p.hsl), "ycbcr": r3(p.ycbcr)});
    if scene(sp) {
        o["linear"] = r3(p.linear);
        o["stops"] = json!(p.linear.map(|v| stops(v).map(|s| (s as f64 * 1e3).round() / 1e3)))
    } else {
        o["nits"] = r3(p.nits);
        o["luminance_nits"] = r(p.luminance_nits);
        o["cie_xy"] = json!(p.xy.map(|v| v.map(r)))
    }
    o
}
/// Clips that are in the picture at a time, the topmost first.
pub fn layers(p: &ProjectRef, seq: &SequenceRef, t: Time) -> Vec<Id> {
    let plan = Plan::build(p, seq, t, &RenderOpts::new(64, 36));
    let own = |l: &Layer| (!matches!(l.content, Content::Adjustment | Content::Offline)).then_some(l.clip.id);
    let mut v: Vec<Id> = vec![];
    for i in plan.items.iter().rev() {
        match i {
            Item::Layer(l) => v.extend(own(l)),
            Item::Transition { a, b, .. } => v.extend([b, a].into_iter().flatten().filter_map(own)),
        }
    }
    v
}
/// A project in which one clip shows its recording as it is, where it stands in the frame.
pub fn bare(p: &ProjectRef, seq: &SequenceRef, clip: Id) -> Option<(ProjectRef, SequenceRef)> {
    let mut q = Project::clone(p);
    let s = q.seq_mut(seq.id).ok()?;
    s.grade = None;
    let c = s.clip_mut(clip)?;
    c.enabled = true;
    c.fx.clear();
    (c.head, c.tail) = (None, None);
    c.set_fade_in(Time::ZERO);
    c.set_fade_out(Time::ZERO);
    c.video.reset("opacity");
    c.video.reset("blend");
    (c.grade, c.group) = (None, 0);
    let q = Arc::new(q);
    let s = q.seq(seq.id)?.clone();
    Some((q, s))
}
/// How the source side is rendered: that clip alone, in its own code values.
pub fn source_opts(clip: Id, w: u32, h: u32) -> RenderOpts {
    RenderOpts { raw: true, only: Some(clip), bypass_fx: true, transparent: true, hide_subtitles: true, quality: Quality::High, ..RenderOpts::new(w, h) }
}
/// The picture of a clip's recording in its own code values, where it stands in the frame; nothing around it. And what its values mean, where that
/// is one space.
pub fn source(e: &pn_engine::Engine, p: &ProjectRef, seq: &SequenceRef, t: Time, clip: Id, w: u32, h: u32) -> Result<(Img, Option<pc::ColorSpace>)> {
    let (q, s) = bare(p, seq, clip).context("no such clip")?;
    let plan = Plan::build(&q, &s, seq.rate.snap_down(t), &source_opts(clip, w, h));
    let space = plan.items.iter().find_map(|i| match i {
        Item::Layer(l) if l.clip.id == clip && !matches!(l.content, Content::Nested(_)) => Some(l.src_space),
        _ => None,
    });
    let pic = e.picture(&plan)?;
    // numbers of a picture that is not there are none
    pic.whole()?;
    Ok((pic.image, space))
}
/// The same of a media item at a time of its own.
pub fn media(app: &App, p: &ProjectRef, m: &MediaItem, t: Time, w: u32, h: u32) -> Result<(Img, pc::ColorSpace)> {
    let pic = media_frame(app, p, m, t, &RenderOpts { raw: true, quality: Quality::High, ..RenderOpts::new(w, h) })?;
    pic.whole()?;
    Ok((pic.image, pc::space(m.color_space())))
}
fn points(a: &Args) -> Result<Vec<[f64; 2]>> {
    let one = |v: &Value| -> Option<[f64; 2]> {
        let v: Vec<f64> = v.as_array()?.iter().map(Value::as_f64).collect::<Option<_>>()?;
        v.try_into().ok()
    };
    let x = a.get("xy").context("xy is required: [x, y] in pixels of the frame, [0, 0] at the top left, or a list of them")?;
    let list = match one(x) {
        Some(p) => vec![p],
        None => x.as_array().into_iter().flatten().map(one).collect::<Option<Vec<_>>>().filter(|v| !v.is_empty()).with_context(|| format!("xy is [x, y] or a list of them, not {x}"))?,
    };
    ensure!(list.len() <= 64, "at most 64 pixels per call");
    Ok(list)
}
fn inside(list: &[[f64; 2]], w: u32, h: u32) -> Result<Vec<[u32; 2]>> {
    let one = |p: &[f64; 2]| {
        let ok = (0..2).all(|i| p[i] >= 0.0 && p[i].floor() < [w, h][i] as f64);
        ensure!(ok, "xy {p:?} is not in the frame of {w} x {h}: x is 0 to {}, y 0 to {}", w - 1, h - 1);
        Ok(p.map(|v| v as u32))
    };
    list.iter().map(one).collect()
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let raw = a.bool("raw").unwrap_or(false);
    let side = if raw { "source" } else { "output" };
    let radius = match a.get("radius") {
        None => 0,
        Some(v) => a.i64("radius").filter(|r| (0..=RADIUS as i64).contains(r)).with_context(|| format!("radius must be 0 to {RADIUS} pixels, not {v}"))? as u32,
    };
    let list = points(a)?;
    let p = app.project();
    let of = app.seq(a).ok();
    let own = of.as_ref().map_or(std::borrow::Cow::Borrowed(&p.color), |s| p.color_of(s));
    let peak = own.peak_nits;
    let head = |w: u32, h: u32| json!({"side": side, "area": 2 * radius + 1, "size": [w, h]});
    let out = |mut o: Value, v: Vec<Value>| {
        o["pixels"] = json!(v);
        o
    };
    // ---- a media item, in its own pixels
    let ids: Vec<Id> = a.ids("ids", "media")?;
    if !ids.is_empty() {
        crate::there::media(&p, &ids)?;
        ensure!(ids.len() == 1, "pixels of one media item per call");
        let m = p.media.get(&ids[0]).with_context(|| format!("no media:{}", ids[0]))?.clone();
        let v = m.info.video.first().with_context(|| format!("media:{} has no video", m.id))?;
        let (w, h) = (v.width.max(1), v.height.max(1));
        let at = inside(&list, w, h)?;
        let t = match a.list("at").first() {
            Some(t) => {
                let x = parse_dur(t, v.rate).with_context(|| crate::reasons::time("at", t, v.rate, "a time"))?;
                crate::there::of_media(&m, t, x)?
            }
            None => m.info.duration / 2,
        };
        ensure!(a.list("at").len() < 2, "pixels of one frame per call: at has {} times", a.list("at").len());
        let pic = media_frame(app, &p, &m, t, &RenderOpts { raw, quality: Quality::High, ..RenderOpts::new(w, h) })?;
        pic.whole()?;
        let img = &pic.image;
        let sp = pc::space(if raw { m.color_space() } else { &img.color_space });
        let one = |q: &[u32; 2]| {
            let mut o = numbers(q[0], q[1], mean(img, q[0], q[1], radius), sp, peak);
            (o["media"], o["space"]) = (json!(mid(m.id)), json!(space_id(sp)));
            o
        };
        let mut o = head(w, h);
        o["at_s"] = json!((t.secs() * 1e3).round() / 1e3);
        told(&mut o, &pic);
        return Ok(out(o, at.iter().map(one).collect()).into());
    }
    // ---- a frame of the timeline
    let seq = app.seq(a)?;
    let mut ts: Vec<Time> = times(app, a, &seq)?.into_iter().map(|x| x.0).collect();
    if ts.is_empty() {
        ts.push(app.playhead(&seq))
    }
    ensure!(ts.len() == 1, "pixels of one frame per call: at or clip");
    let t = seq.rate.snap_down(ts[0]);
    let (w, h) = (seq.width, seq.height);
    let at = inside(&list, w, h)?;
    let mut o = head(w, h);
    o["at"] = time_json(&seq, t);
    if !raw {
        let opts = RenderOpts { quality: Quality::High, bypass_grades: a.bool("bypass_grades").unwrap_or(false), ..RenderOpts::new(w, h) };
        let pic = shot(app, &seq, t, &opts)?;
        pic.whole()?;
        let img = &pic.image;
        let sp = pc::space(&img.color_space);
        o["space"] = json!(space_id(sp));
        told(&mut o, &pic);
        let v = at.iter().map(|q| numbers(q[0], q[1], mean(img, q[0], q[1], radius), sp, peak)).collect();
        return Ok(warned(out(o, v), pic.info.warnings).into());
    }
    let clips = match a.get("clip") {
        Some(_) => vec![a.clip("clip", app, &seq)?],
        None => layers(&p, &seq, t),
    };
    let mut found: Vec<Option<Value>> = vec![None; at.len()];
    for id in clips {
        if found.iter().all(Option::is_some) {
            break;
        }
        let (img, sp) = source(&app.engine, &p, &seq, t, id, w, h)?;
        for (q, f) in at.iter().zip(&mut found).filter(|x| x.1.is_none()) {
            // the pixel itself says whose it is
            if mean(&img, q[0], q[1], 0)[3] < 0.5 {
                continue;
            }
            let mut v = numbers(q[0], q[1], mean(&img, q[0], q[1], radius), sp.unwrap_or(pc::space(&own.output)), peak);
            v["clip"] = json!(cid(id));
            v["space"] = json!(sp.and_then(space_id));
            if let Some(m) = seq.clip(id).map(|c| c.media).filter(|m| p.media.contains_key(m)) {
                v["media"] = json!(mid(m))
            }
            *f = Some(v)
        }
    }
    let v = found.into_iter().zip(&at).map(|(f, q)| f.unwrap_or_else(|| json!({"xy": q, "clip": null}))).collect();
    Ok(out(o, v).into())
}
