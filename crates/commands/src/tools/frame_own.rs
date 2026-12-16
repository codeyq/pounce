//! One frame as it was asked for (mcp-frame): a part of it, in another colour space, as it comes out of a node, with guides on it. The picture itself is
//! the one that `frame_get` and `frame_save` show without these.
use super::pictures::Pic;
use super::view::{self, key_of};
use super::*;
use pn_color as pc;
use pn_engine::Engine;
use pn_media::Image as Img;
use pn_render::text_ffi::{Canvas, Face};
use pn_render::{Quality, RenderOpts};

/// What can lie over a frame.
pub(super) const OVERLAYS: &[&str] = &["safe", "thirds", "center", "timecode", "gamut_rec709", "gamut_p3", "illegal", "crushed", "clipped"];
/// Is there one of the arguments that only a single frame takes?
pub(super) fn asked(a: &Args) -> bool {
    a.op() == "frame" && ["crop", "space", "overlays", "node", "channel"].iter().any(|k| a.get(k).is_some())
}
/// One channel as grey.
pub(super) const CHANNELS: &[&str] = &["red", "green", "blue", "alpha", "luma"];
fn only_channel(i: &mut Img, c: &str) {
    let l = pc::space(&i.color_space).gamut.luma().map(|v| v as f32);
    for p in &mut i.px {
        let v = match c {
            "red" => p[0],
            "green" => p[1],
            "blue" => p[2],
            "alpha" => p[3],
            _ => p[0] * l[0] + p[1] * l[1] + p[2] * l[2],
        };
        *p = [v, v, v, 1.0]
    }
}
/// The clip of a timeline that shows a composition, at a moment: that, and the effect it is, where it is one.
fn shows(p: &Project, s: &Sequence, comp: Id, t: Time) -> Result<(Id, Option<Id>)> {
    let users: Vec<Id> = p.comp_users(comp).into_iter().filter(|u| u.0 == s.id).map(|u| u.1).collect();
    let c = users.iter().filter_map(|c| s.clip(*c)).find(|c| c.contains(t)).with_context(|| match users.first().and_then(|c| s.clip(*c)) {
        Some(c) => format!("comp:{comp} is not shown at {}: clip:{} shows it from {} to {}", tc(s, t), c.id, tc(s, c.start), tc(s, c.end())),
        None => format!("no clip of this timeline shows comp:{comp}: place(source={{comp}}) or comp(op=effect)"),
    })?;
    let fx = if c.kind == ClipKind::Comp && c.comp == comp { None } else { c.fx.iter().find(|f| f.comp == comp).map(|f| f.id) };
    Ok((c.id, fx))
}
/// [x, y, width, height], 0..1 of the frame.
fn crop(a: &Args) -> Result<[f64; 4]> {
    let l = a.list("crop");
    if l.is_empty() {
        return Ok([0.0, 0.0, 1.0, 1.0]);
    }
    let v: Vec<f64> = l.iter().filter_map(Value::as_f64).collect();
    ensure!(v.len() == 4 && l.len() == 4, "crop is [x, y, width, height], 0..1 of the frame from its top left");
    let inside = v.iter().all(|x| (0.0..=1.0).contains(x)) && v[2] > 0.0 && v[3] > 0.0 && v[0] + v[2] <= 1.0 + 1e-9 && v[1] + v[3] <= 1.0 + 1e-9;
    ensure!(inside, "crop {} is outside of the frame: x, y, width and height are 0..1, x + width and y + height at most 1", json!(v));
    Ok([v[0], v[1], v[2], v[3]])
}
/// A picture can be had in the spaces that a display has.
fn space(a: &Args) -> Result<Option<String>> {
    let Some(s) = a.str("space") else { return Ok(None) };
    let all = || pc::spaces().into_iter().filter(|d| d.cat == pc::Category::Display).map(|d| d.id).collect::<Vec<_>>();
    let d = pc::find_space(s).with_context(|| format!("space: there is no colour space '{s}'. Did you mean {}?", nearest(s, all().into_iter()).join(", ")))?;
    ensure!(d.cat == pc::Category::Display, "space: {} is no space of a display; use one of: {}", d.id, all().join(", "));
    Ok(Some(d.id.to_string()))
}
/// A line of one point and its shadow, so that it is seen on every ground.
fn line(i: &mut Img, at: f64, across: bool, from: f64, to: f64) {
    let (w, h) = (i.w as usize, i.h as usize);
    let (len, side) = if across { (w, h) } else { (h, w) };
    let k = (i.h / 720).max(1) as usize;
    let p = ((at * side as f64).round() as usize).min(side.saturating_sub(1));
    let (a, b) = ((from * len as f64).round() as usize, ((to * len as f64).round() as usize).min(len));
    for n in 0..2 * k {
        let q = p + n;
        if q >= side {
            break;
        }
        let v = if n < k { 0.85 } else { 0.15 };
        for x in a..b {
            let j = if across { q * w + x } else { x * w + q };
            i.px[j][..3].fill(v)
        }
    }
}
fn boxed(i: &mut Img, share: f64) {
    let m = (1.0 - share) / 2.0;
    for x in [m, 1.0 - m] {
        line(i, x, true, m, 1.0 - m);
        line(i, x, false, m, 1.0 - m);
    }
}
fn overlays(a: &Args, i: &mut Img) -> Result<bool> {
    let l = a.strings("overlays");
    for o in &l {
        match o.as_str() {
            // EBU R 95: action 93 %, graphics 90 %
            "safe" => {
                boxed(i, 0.93);
                boxed(i, 0.9)
            }
            "thirds" => {
                for x in [1.0 / 3.0, 2.0 / 3.0] {
                    line(i, x, true, 0.0, 1.0);
                    line(i, x, false, 0.0, 1.0)
                }
            }
            "center" => {
                let shape = i.w as f64 / i.h.max(1) as f64;
                line(i, 0.5, true, 0.5 - 0.03 / shape, 0.5 + 0.03 / shape);
                line(i, 0.5, false, 0.47, 0.53)
            }
            "timecode" | "gamut_rec709" | "gamut_p3" | "illegal" | "crushed" | "clipped" => {}
            o => bail!("overlays: '{o}' is not one of {}", OVERLAYS.join(", ")),
        }
    }
    Ok(l.iter().any(|o| o == "timecode"))
}
/// Pixels that are flagged as the viewer's warnings flag them, and how many of each: what is under them is what the numbers are of.
fn flags(a: &Args, i: &mut Img, peak: f32) -> Option<Value> {
    use pn_render::scopes::{ILLEGAL, limits};
    let l = a.strings("overlays");
    let has = |k: &str| l.iter().any(|o| o == k);
    let sp = pc::space(&i.color_space);
    let [crushed, clipped] = limits(sp, peak);
    // (of white, as bright as the white of a page)
    let white = match sp.tf {
        pc::Transfer::Pq => 0.58,
        pc::Transfer::Hlg => 0.75,
        _ => 1.0,
    };
    let gamut = [("gamut_rec709", pc::Gamut::Rec709), ("gamut_p3", pc::Gamut::P3D65)].map(|(k, g)| (k, has(k).then(|| sp.gamut.to(g))));
    let mut n = [0u64; 5];
    let checker = (i.h / 540).max(1) * 2;
    for (k, p) in i.px.iter_mut().enumerate() {
        let c = [p[0], p[1], p[2]];
        let most = c[0].max(c[1]).max(c[2]);
        let mut ink = None;
        for (j, m) in gamut.iter().enumerate() {
            let Some(m) = &m.1 else { continue };
            let light = c.map(|v| sp.tf.decode(v as f64));
            let far = 1e-3 * light.iter().fold(1.0f64, |a, v| a.max(v.abs()));
            if m.apply(light).iter().any(|v| *v < -far) {
                n[j] += 1;
                let (x, y) = (k as u32 % i.w / checker, k as u32 / i.w / checker);
                ink = Some([if (x + y) % 2 == 1 { 0.376 } else { 0.5 }; 3])
            }
        }
        for (j, on, color) in [(2, has("crushed") && most <= crushed, [0.2, 0.46, 1.0]), (3, has("clipped") && most >= clipped, [1.0, 0.27, 0.22]), (4, has("illegal") && c.iter().any(|v| *v < -ILLEGAL || *v > 1.0 + ILLEGAL), [0.93, 0.22, 0.93])] {
            if on {
                n[j] += 1;
                ink = Some(color)
            }
        }
        if let Some(x) = ink {
            p[..3].copy_from_slice(&x.map(|v| v * white))
        }
    }
    let told: serde_json::Map<String, Value> = ["gamut_rec709", "gamut_p3", "crushed", "clipped", "illegal"].iter().zip(n).filter(|(k, _)| has(k)).map(|(k, n)| (k.to_string(), json!(n))).collect();
    (!told.is_empty()).then(|| told.into())
}
/// The timecode at the lower left of what is shown.
fn stamp(i: &mut Img, text: &str) {
    let h = (i.h / 14).clamp(14, 60).min(i.h);
    let size = h as f32 * 0.62;
    let w = ((text.len() as f32 * size * 0.62) as u32 + h / 2).min(i.w);
    let mut c = Canvas::new(w, h, [0.05, 0.05, 0.05, 1.0]);
    c.draw(|p| _ = p.text(text, size * 0.3, h as f32 * 0.5 + size * 0.36, &Face::ui(600, size), [0.95, 0.95, 0.95, 1.0], 0.0));
    let c = c.image();
    let top = i.h - h;
    for y in 0..h {
        let (d, s) = (((top + y) * i.w) as usize, (y * c.w) as usize);
        let n = (c.w.min(i.w)) as usize;
        i.px[d..d + n].copy_from_slice(&c.px[s..s + n])
    }
}
fn cut(i: Img, r: [f64; 4]) -> Img {
    if r == [0.0, 0.0, 1.0, 1.0] {
        return i;
    }
    let at = |v: f64, n: u32| ((v * n as f64).round() as u32).min(n);
    let (x0, y0) = (at(r[0], i.w).min(i.w - 1), at(r[1], i.h).min(i.h - 1));
    let (x1, y1) = (at(r[0] + r[2], i.w).max(x0 + 1), at(r[1] + r[3], i.h).max(y0 + 1));
    let (w, h) = (x1 - x0, y1 - y0);
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in y0..y1 {
        let d = (y * i.w + x0) as usize;
        px.extend_from_slice(&i.px[d..d + w as usize])
    }
    Img { w, h, px, color_space: i.color_space }
}
pub(super) fn run(app: &App, a: &Args, path: Option<std::path::PathBuf>) -> Result<Out> {
    let seq = app.seq(a)?;
    let (part, space) = (crop(a)?, space(a)?);
    overlays(a, &mut Img { w: 2, h: 2, px: vec![[0.0; 4]; 4], color_space: String::new() })?;
    let t = match &view::times(app, a, &seq)?[..] {
        [] => app.playhead(&seq),
        [t] => t.0,
        l => bail!("crop, space, node and overlays are of one frame; at names {}", l.len()),
    };
    view::set_key(key_of(app, a, &seq)?);
    let _done = view::Unset;
    // as it comes out of a node
    let channel = a.str("channel");
    let mut alone: Option<Id> = None;
    let shown: (ProjectRef, SequenceRef) = match a.str("node") {
        None => (app.project(), seq.clone()),
        Some(n) => {
            let p = match params::resolve(app, &seq, n)? {
                params::Target::Node(owner, node) => pn_model::edit::at_node(&app.project(), seq.id, owner, node)?,
                params::Target::CompNode(comp, node) => {
                    let (clip, fx) = shows(&app.project(), &seq, comp, t)?;
                    alone = Some(clip);
                    pn_model::edit::at_comp_node(&app.project(), seq.id, clip, fx, comp, node)?
                }
                _ => bail!("node is the address of a node: node:<clip>/<node>, or comp:<comp>/<node> of a composition"),
            };
            let p = std::sync::Arc::new(p);
            let s = p.seq(seq.id).cloned().context("timeline")?;
            (p, s)
        }
    };
    // as large as was asked for, of the part that is shown; a file without a width is the timeline's own size
    let own = path.is_some() && a.get("width").is_none();
    let (w, h) = if own {
        (seq.width, seq.height)
    } else {
        let width = a.i64("width").unwrap_or(1280);
        ensure!((64..=4096).contains(&width), "width must be 64 to 4096");
        Engine::fit_size(&seq, ((width as f64 / part[2]).round() as u32).min(16384), 16384)
    };
    let o = RenderOpts { exact: true, quality: if own { Quality::High } else { Quality::default() }, output: space, beyond: super::sheet::exr(path.as_ref().and_then(|p| p.to_str())), ..view::opts(a, w, h) };
    // of a node of a composition only what is asked for is made
    let o = match alone {
        Some(c) => RenderOpts { only: Some(c), roi: (part != [0.0, 0.0, 1.0, 1.0]).then(|| part.map(|v| v as f32)), ..o },
        None => o,
    };
    let o = RenderOpts { transparent: o.transparent || channel == Some("alpha"), ..o };
    let pic = Pic::of(app, &shown.0, &shown.1, t, &o)?;
    if path.is_some() {
        pic.whole()?;
        pic.drawn()?
    }
    let mut v = json!({"at": time_json(&seq, t), "timeline": format!("timeline:{}", seq.id)});
    pic.told(&mut v);
    let mut warnings = pic.warnings.clone();
    warnings.extend(pic.whole().err().map(|e| e.to_string()));
    let mut img = pic.image;
    if let Some(c) = channel {
        only_channel(&mut img, c);
        v["channel"] = json!(c)
    }
    // numbers are of the picture, not of what lies over it
    let bare = a.bool("stats").unwrap_or(false).then(|| cut(img.clone(), part));
    let flagged = flags(a, &mut img, app.project().color_of(&seq).peak_nits);
    let stamped = overlays(a, &mut img)?;
    let mut img = cut(img, part);
    if stamped {
        stamp(&mut img, &tc(&seq, t))
    }
    v["size"] = json!([img.w, img.h]);
    v["space"] = json!(img.color_space);
    if let Some(n) = flagged {
        v["flagged_px"] = n
    }
    if part != [0.0, 0.0, 1.0, 1.0] {
        v["crop"] = json!(part)
    }
    if let Some(n) = a.str("node") {
        v["node"] = json!(n)
    }
    if let Some(path) = &path {
        let b = pn_media::encode_image(&img, super::sheet::file_format(path), 0.95)?;
        crate::makers::frames_of(app, &seq, &[t], || crate::files::put(app, a, path, &b))?;
        v["path"] = json!(path);
        return Ok(view::warned(v, warnings).into());
    }
    if let Some(i) = &bare {
        v["stats"] = view::stats_json(&view::stats_of(app, i)?, false)
    }
    Ok(Out { json: view::warned(v, warnings), images: vec![view::pack(&img, a, "frame".into())?] })
}
