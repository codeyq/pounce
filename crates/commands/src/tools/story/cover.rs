//! Covers of films: pictures that stand for them in lists, with words on them (`pn_story::cover`).
use super::*;
use crate::there::inside;
use crate::tools::produce::bin;
use crate::tools::view;
use pn_media::{Image as Img, ImageFormat};
use pn_model::schemas::{self, TITLE_PRESETS};
use pn_render::RenderOpts;
use pn_story::cover::{self, Seen};
use pn_vision::frames::Picture;
use pn_vision::geom::Box2;
use rayon::prelude::*;

/// Pictures that are looked at, about.
const LOOKS: usize = 72;
/// As wide as they are when they are looked at.
const WIDE: u32 = 960;
/// How long a cover stands on its timeline.
const LONG: i64 = 5;
/// The words of a cover, where no style is named.
const STYLE: &str = "social_headline";

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "cover", title: "Covers", zh: "封面", core: false, ro: false, destr: false, idem: false, ops: &["find", "make"],
            desc: "The picture that stands for a film where it is shown (thumbnail, cover). op=find(timeline?, count=6, from?, to?, mark?) looks through the film as it is rendered, without its subtitles and titles, and returns the moments that make the best covers (faces with open eyes, sharp, colourful, all different), best first, with a sheet of them to look at; mark=true puts markers there, for the person to go through ; make(at? default the best moment, text?, small?, shape: \"16:9\" | \"4:3\" | \"1:1\" | \"3:4\" | \"9:16\" or several of them, default the film's own, style? a title preset, default social_headline, place? top | middle | bottom | left | right, default where no face is) makes a timeline of each shape: the picture of that moment, around what one looks at, and the words over it as large as they fit, an ordinary title that can be changed (title, param_set). small: a second, smaller line. Save one as a file: frame_save op=frame timeline=<the cover> at=0 path=….jpg; render settings.cover takes that file along.",
            schema: || obj(json!({"at": st("make: the moment."), "text": st("make: the words."), "small": st("make: smaller words beside them."), "shape": strs("make: 16:9, 4:3, 1:1, 3:4, 9:16."), "style": st("make: a title preset (schema_get kind=params target=title)."), "place": en(&["auto", "top", "middle", "bottom", "left", "right"], "make: where the words are."), "name": st("make: name of the timeline; find with mark: of the markers."), "mark": boolean("find: put markers on the timeline."), "open": boolean("make: show it (default false)."), "count": int("find: how many."), "from": time_s(), "to": time_s(), "timeline": tl_s()})), run }.into(),
    ]
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "make" => make(app, c, a),
        _ => find(app, c, a),
    }
}
/// The film without what is written on it.
fn bare(s: &SequenceRef) -> SequenceRef {
    let mut q = (**s).clone();
    for t in &mut q.video {
        if t.clips.iter().any(|c| c.kind == ClipKind::Title) {
            Arc::make_mut(t).clips.retain(|c| c.kind != ClipKind::Title)
        }
    }
    Arc::new(q)
}
/// How its pictures are made: for a page, which is no HDR display.
fn opts(p: &Project, s: &Sequence, w: u32, h: u32) -> RenderOpts {
    let hdr = pn_color::is_hdr(pn_color::space(&p.color_of(s).output));
    RenderOpts { hide_subtitles: true, hide_watermark: true, output: hdr.then(|| "rec709".to_string()), ..RenderOpts::new(w, h) }
}
fn size(s: &Sequence, wide: u32) -> (u32, u32) {
    let k = wide as f64 / s.width.max(s.height).max(1) as f64;
    let even = |x: u32| ((x as f64 * k / 2.0).round() as u32 * 2).max(2);
    (even(s.width), even(s.height))
}
fn picture(i: &Img) -> Picture {
    let rgb: Vec<u8> = i.px.iter().flat_map(|c| [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Picture::from_rgb(i.w, i.h, &rgb)
}
/// One moment of a film.
struct Moment {
    frame: i64,
    /// Which of its shots it is of.
    shot: usize,
    seen: Seen,
    img: Img,
}
/// Looks at these frames; what cannot be shown is left out.
fn look(app: &App, c: &Ctx, s: &SequenceRef, at: &[(usize, i64)], part: (f64, f64)) -> Result<Vec<Moment>> {
    let (w, h) = size(s, WIDE);
    let o = opts(&app.project(), s, w, h);
    let mut out = vec![];
    for (i, some) in at.chunks(8).enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        (c.progress)(part.0 + (part.1 - part.0) * (i * 8) as f64 / at.len().max(1) as f64, "looking at the film");
        let shown: Vec<(usize, i64, Img)> = some.iter().filter_map(|(k, f)| view::shot(app, s, s.rate.from_frame(*f), &o).and_then(view::real).ok().map(|i| (*k, *f, i))).collect();
        let seen: Vec<Result<Moment>> = shown.into_par_iter().map(|(shot, frame, img)| Ok(Moment { frame, shot, seen: cover::see(&picture(&img))?, img })).collect();
        for m in seen {
            out.push(m?)
        }
    }
    Ok(out)
}
/// The moments of a film that are looked at: some of every shot, away from its ends, where pictures fade into each other.
fn moments(s: &Sequence, from: i64, to: i64) -> Vec<(usize, i64)> {
    let (all, _) = runs(s, from, to);
    let every = all.len().div_ceil(LOOKS + LOOKS / 3).max(1);
    let total: i64 = all.iter().map(|r| r.end - r.start).sum();
    // (a moment later much the same is seen)
    let step = (total as f64 / LOOKS as f64).max(s.rate.fps() * 0.6);
    let mut v = vec![];
    for (k, r) in all.iter().enumerate().step_by(every) {
        let long = (r.end - r.start) as f64;
        let edge = (long / 5.0).min(s.rate.fps() * 0.5);
        let inner = (long - 2.0 * edge - 1.0).max(0.0);
        let n = (inner / step).round().clamp(1.0, 40.0) as usize;
        v.extend((0..n).map(|i| (k, r.start + (edge + inner * (i as f64 + 0.5) / n as f64).round() as i64)))
    }
    v
}
/// The best moments of a film, best first; how many were looked at.
fn best(app: &App, c: &Ctx, s: &SequenceRef, from: i64, to: i64, n: usize) -> Result<(Vec<Moment>, usize)> {
    let at = moments(s, from, to);
    ensure!(!at.is_empty(), "'{}' has no pictures there", s.name);
    let mut all = look(app, c, s, &at, (0.0, 0.75))?;
    ensure!(!all.is_empty(), "no picture of '{}' can be shown: its media are missing", s.name);
    let pick = |all: &[Moment]| cover::choose(&all.iter().map(|m| (m.shot, m.seen.clone())).collect::<Vec<_>>(), n);
    // a little before and after the best ones eyes may be open that were closed
    let near = (s.rate.fps() * 0.2).round().max(1.0) as i64;
    let last = s.frame_count() - 1;
    let more: Vec<(usize, i64)> = pick(&all).into_iter().flat_map(|i| [-near, near].map(|d| (all[i].shot, (all[i].frame + d).clamp(from, (to - 1).min(last))))).collect();
    let looked = all.len() + more.len();
    all.extend(look(app, c, s, &more, (0.75, 1.0))?);
    let order = pick(&all);
    let mut slots: Vec<Option<Moment>> = all.into_iter().map(Some).collect();
    Ok((order.into_iter().filter_map(|i| slots[i].take()).collect(), looked))
}
fn moment_json(s: &Sequence, m: &Moment) -> Value {
    let t = s.rate.from_frame(m.frame);
    json!({"at": tc(s, t), "seconds": t.secs(), "score": (m.seen.score as f64 * 1000.0).round() / 1000.0, "faces": m.seen.faces, "why": m.seen.why()})
}
fn find(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    ensure!(seq.frame_count() > 0, "'{}' is empty", seq.name);
    let s = bare(&seq);
    let (f, t) = crate::there::range(app, a, &seq)?;
    let all = seq.frame_count();
    let frame = |t: Option<Time>, d: i64| t.map_or(d, |t| seq.rate.to_frame_round(t)).clamp(0, all);
    let (from, to) = (frame(f, 0), frame(t, all));
    ensure!(to > from, "nothing to look at: the range is empty");
    let (v, looked) = best(app, c, &s, from, to, a.i64("count").unwrap_or(6) as usize)?;
    let mut tiles: Vec<Img> = v.iter().map(|m| m.img.clone()).collect();
    for (i, t) in tiles.iter_mut().enumerate() {
        glyphs::draw(t, &format!("{} {}", i + 1, tc(&seq, seq.rate.from_frame(v[i].frame))), 8, 8, 4)
    }
    let mut o = json!({"moments": v.iter().map(|m| moment_json(&seq, m)).collect::<Vec<_>>(), "looked_at": looked});
    if a.bool("mark") == Some(true) {
        let name = a.str("name").unwrap_or("Cover");
        let (n, info) = app.mutate(a, "Mark covers", |p| {
            let mut n = 0;
            for (i, m) in v.iter().enumerate() {
                let t = seq.rate.from_frame(m.frame);
                // (one that is there already is not put there twice)
                if p.seq(seq.id).is_some_and(|s| s.markers.iter().any(|x| x.t == t && x.name.starts_with(name))) {
                    continue;
                }
                ed::add_marker(p, seq.id, Marker { t, name: format!("{name} {}", i + 1), note: m.seen.why(), color: LabelColor::Teal, ..Default::default() })?;
                n += 1
            }
            Ok(n)
        })?;
        o["marked"] = json!(n);
        o = with(info, o)
    }
    let sheet = view::tile(&tiles, if seq.width >= seq.height { 2 } else { 3 }, 8);
    Ok(Out { json: o, images: vec![view::pack(&sheet, a, "covers".into())?] })
}
// ------------------------------------------------------------------ making one
/// Where the words of a text begin, in bytes.
fn starts(text: &str) -> Vec<usize> {
    use pn_render::text_ffi::{self, Unit};
    let mut at = vec![];
    let mut u = 0;
    let of: Vec<(usize, usize)> = text.char_indices().map(|(i, c)| { let k = (u, i); u += c.len_utf16(); k }).collect();
    for r in text_ffi::tokens(text, Unit::Word, &text_ffi::language(text)) {
        at.extend(of.iter().find(|x| x.0 == r.start).map(|x| x.1))
    }
    at
}
/// What is written on a cover.
struct Words {
    big: ParamSet,
    small: Option<ParamSet>,
}
fn norm(r: &Rect, (w, h): (u32, u32)) -> Box2 {
    Box2 { x: r.x / w as f32, y: r.y / h as f32, w: r.w / w as f32, h: r.h / h as f32 }
}
/// The words of a cover as titles: as large as they fit, where they cover the least of what one looks at.
fn words(style: &str, text: &str, small: &str, (w, h): (u32, u32), seen: &Seen, part: &Box2, side: Option<&str>) -> Result<Words> {
    let sc = schemas::title();
    let text = text.trim();
    let begin = starts(text);
    let mut best: Option<(f32, Words)> = None;
    for x in cover::spots(w as f64 / h.max(1) as f64, side) {
        // (lines that were broken by hand stay)
        let all: Vec<String> = if text.contains('\n') { vec![text.into()] } else { (1..=x.lines).filter_map(|n| cover::lines(text, &begin, n)).collect() };
        let mut largest: Option<(f64, ParamSet)> = None;
        for t in all {
            let mut ps = plain_style(style, w, h)?;
            ps.set_text("text", &t);
            for (k, v) in [("align", json!(["left", "center", "right"][x.align as usize])), ("valign", json!(["top", "middle", "bottom"][x.valign as usize])), ("position", json!(x.at)), ("max_width", json!(x.width))] {
                ps.set_json(sc, k, &v, None)?;
            }
            let own = t.lines().count();
            let mut size = 300.0f64;
            loop {
                ps.set_json(sc, "size", &json!(size.round()), None)?;
                let b = pn_render::titles::measure_params(&ps, Time::ZERO, w, h);
                let fits = b.text.w <= x.width * w as f32 + 1.0 && b.text.h <= x.height * h as f32 && b.lines.len() <= own;
                if fits || size <= 30.0 {
                    break;
                }
                size *= 0.95
            }
            if largest.as_ref().is_none_or(|l| size > l.0 * 1.04) {
                largest = Some((size, ps))
            }
        }
        let Some((size, big)) = largest else { continue };
        // (smaller words may miss a face that larger ones would cover)
        for k in [1.0, 0.82, 0.67, 0.55] {
            let mut big = big.clone();
            big.set_json(sc, "size", &json!((size * k).round()), None)?;
            let r = norm(&pn_render::titles::measure_params(&big, Time::ZERO, w, h).outer, (w, h));
            let little = if small.is_empty() { None } else { Some(small_words(&big, small, (w, h), &r, &x)?) };
            let mut cost = cover::cost(seen, part, &r) + x.less - 0.5 * ((size * k) as f32 / 220.0).min(1.2);
            if let Some(l) = &little {
                cost += cover::cost(seen, part, &norm(&pn_render::titles::measure_params(l, Time::ZERO, w, h).outer, (w, h)))
            }
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, Words { big, small: little }))
            }
        }
    }
    Ok(best.context("no place for the words")?.1)
}
/// A style of titles that stands still.
fn plain_style(style: &str, w: u32, h: u32) -> Result<ParamSet> {
    let mut ps = pn_render::titles::preset_for(style, w, h).with_context(|| format!("style: there is no title preset '{style}'. Similar: {}", crate::nearest(style, TITLE_PRESETS.iter().map(|t| t.id)).join(", ")))?;
    for k in ["anim_in", "anim_out", "anim_hold", "roll"] {
        ps.set_json(schemas::title(), k, &json!("none"), None)?;
    }
    Ok(ps)
}
/// The smaller words: beside the large ones, on the side that is away from the edge of the frame.
fn small_words(of: &ParamSet, text: &str, (w, h): (u32, u32), r: &Box2, x: &cover::Spot) -> Result<ParamSet> {
    let sc = schemas::title();
    let mut ps = of.clone();
    ps.set_text("text", text);
    let above = x.valign == 2;
    let y = if above { r.y - 0.012 } else { r.y + r.h + 0.012 };
    for (k, v) in [("valign", json!(if above { "bottom" } else { "top" })), ("position", json!([x.at[0], y])), ("color", json!([1, 1, 1, 1])), ("fill", json!("solid"))] {
        ps.set_json(sc, k, &v, None)?;
    }
    let big = of.float(sc, "size", Time::ZERO) as f64;
    let stroke = of.float(sc, "stroke_width", Time::ZERO) as f64;
    let mut k = 0.45;
    loop {
        let size = (big * k).max(28.0);
        ps.set_json(sc, "size", &json!(size.round()), None)?;
        ps.set_json(sc, "stroke_width", &json!((stroke * 0.6).round()), None)?;
        let b = pn_render::titles::measure_params(&ps, Time::ZERO, w, h);
        if b.lines.len() <= text.lines().count().max(1) || size <= 28.0 {
            return Ok(ps);
        }
        k *= 0.92
    }
}
/// 1080 pixels on the short side.
fn shape_size(s: &str) -> Result<(u32, u32)> {
    let k = crate::tools::vision::look::aspect(s)?;
    let even = |x: f64| (x / 2.0).round() as u32 * 2;
    Ok(if k < 1.0 { (1080, even(1080.0 / k)) } else { (even(1080.0 * k), 1080) })
}
/// The picture of a moment as a file beside the project.
fn kept(app: &App, i: &Img, name: &str) -> Result<MediaItem> {
    let dir = crate::tools::record::sound_dir(app, "Covers");
    pn_base::ground::folder(&dir)?;
    let clean: String = name.chars().map(|c| if matches!(c, '/' | ':' | '\\' | ';') || c.is_control() { '-' } else { c }).take(80).collect();
    let path = (1..10_000).map(|n| dir.join(format!("{} {n:02}.png", clean.trim()))).find(|p| !p.exists()).context("no free file name")?;
    let o = pn_base::output::Output::create(&path, Taken::Number)?;
    o.write_all_at(&pn_media::encode_image(i, ImageFormat::Png16, 1.0)?, 0)?;
    // (whatever came under that name meanwhile stays)
    let path = o.commit()?;
    let mut m = pn_engine::import::item(&path).map_err(|e| crate::tools::produce::unmade(&[path.to_string_lossy().into_owned()], e))?;
    m.name = file_stem(&path.to_string_lossy()).to_string();
    Ok(m)
}
fn make(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    ensure!(seq.frame_count() > 0, "'{}' is empty", seq.name);
    let s = bare(&seq);
    let style = a.str("style").unwrap_or(STYLE);
    plain_style(style, 1920, 1080)?;
    let side = a.str("place").filter(|p| *p != "auto");
    let [text, small] = ["text", "small"].map(|k| a.str(k).map(str::trim).unwrap_or_default().to_string());
    ensure!(small.is_empty() || !text.is_empty(), "small: there are no words beside which it could stand; give text");
    let mut shapes: Vec<(String, (u32, u32))> = a.strings("shape").into_iter().map(|x| Ok((x.to_string(), shape_size(&x)?))).collect::<Result<_>>()?;
    if shapes.is_empty() {
        let k = 1080.0 / seq.width.min(seq.height).max(1) as f64;
        let even = |x: u32| (x as f64 * k / 2.0).round() as u32 * 2;
        shapes.push((String::new(), (even(seq.width), even(seq.height))))
    }
    let t = match a.time("at", app, &seq)? {
        Some(t) => inside(&seq, t)?,
        None => {
            let v = best(app, c, &s, 0, seq.frame_count(), 1)?.0;
            seq.rate.from_frame(v.first().context("no picture")?.frame)
        }
    };
    // (no page shows more than 4K)
    let (w, h) = if s.width.max(s.height) > 3840 { size(&s, 3840) } else { (s.width, s.height) };
    let o = opts(&app.project(), &s, w, h);
    let img = view::shot_for_file(app, &s, t, &o).and_then(view::real).with_context(|| format!("no cover at {}", tc(&seq, t)))?;
    let (sw, sh) = size(&s, WIDE);
    let seen = cover::see(&picture(&view::shot(app, &s, t, &opts(&app.project(), &s, sw, sh)).and_then(view::real)?))?;
    let name = a.str("name").map_or_else(|| format!("{} cover", seq.name), String::from);
    let called = |shape: &str| if shape.is_empty() || shapes.len() == 1 && a.get("name").is_some() { name.clone() } else { format!("{name} {shape}") };
    let film = s.width as f64 / s.height.max(1) as f64;
    // (nothing is written before it is known what it would be)
    let mut planned = vec![];
    for (shape, (w, h)) in &shapes {
        let b = cover::part(film, *w as f64 / (*h).max(1) as f64, &seen);
        let told = if text.is_empty() { None } else { Some(words(style, &text, &small, (*w, *h), &seen, &b, side)?) };
        let (big, little) = told.map_or((None, None), |t| (Some(t.big), t.small));
        planned.push((called(shape), (*w, *h), b, big, little))
    }
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"at": tc(&seq, t), "seconds": t.secs(), "covers": planned.iter().map(|x| json!({"name": x.0, "size": [x.1.0, x.1.1]})).collect::<Vec<_>>(), "why": seen.why(), "dry_run": true, "done": false, "would": format!("a picture of '{}' is written beside the project, and {} of it made", seq.name, if planned.len() == 1 { "a timeline is".into() } else { format!("{} timelines are", planned.len()) })}).into());
    }
    let m = kept(app, &img, &format!("{} {}", seq.name, tc(&seq, t)))?;
    let file = m.path.clone();
    let (made, info) = app
        .mutate(a, "Make cover", |p| {
            let active = p.active_sequence;
            let home = p.seq(seq.id).map_or(0, |s| s.bin);
            let b = bin(p, "Covers");
            let media = p.add_media(MediaItem { bin: b, ..m.clone() });
            let mut made = vec![];
            for (name, (w, h), part, big, little) in &planned {
                let sid = ed::new_sequence(p, name, seq.rate, *w, *h, 1 + big.is_some() as usize + little.is_some() as usize, 0)?;
                p.seq_mut(sid)?.bin = home;
                let tracks: Vec<Id> = p.seq(sid).map(|s| s.video.iter().map(|t| t.id).collect()).unwrap_or_default();
                let long = seq.rate.snap(Time::SECOND * LONG);
                let src = ed::SourceSpec { media, want_video: true, want_audio: false, ..Default::default() };
                let pic = *ed::place(p, sid, &src, ed::PlaceMode::Overwrite, Time::ZERO, Some(tracks[0]), None, Some(long))?.video.first().context("nothing was placed")?;
                let k = p.clip_mut(sid, pic)?;
                k.video.set_json(schemas::clip_video(), "fit", &json!("fill"), None)?;
                // (a picture with bars is larger than fills the frame)
                let z = (film / (*w as f64 / (*h).max(1) as f64)).max(1.0).recip() / part.w as f64;
                let base = k.video.v2(schemas::clip_video(), schemas::cv::ZOOM, Time::ZERO);
                k.video.set_json(schemas::clip_video(), "zoom", &json!([base.x as f64 * z.max(1.0), base.y as f64 * z.max(1.0)]), None)?;
                let off = [(0.5 - part.x - part.w * 0.5) / part.w * *w as f32, (0.5 - part.y - part.h * 0.5) / part.h * *h as f32];
                k.video.set_json(schemas::clip_video(), "position", &json!(off), None)?;
                let mut titles = vec![];
                for (i, ps) in [big, little].into_iter().flatten().enumerate() {
                    let src = ed::SourceSpec { kind: ClipKind::Title, generator: style.into(), ..Default::default() };
                    let id = *ed::place(p, sid, &src, ed::PlaceMode::Overwrite, Time::ZERO, Some(tracks[i + 1]), None, Some(long))?.video.first().context("no title was placed")?;
                    let k = p.clip_mut(sid, id)?;
                    k.gen_params = ps.clone();
                    k.name = ps.text("text").lines().next().unwrap_or_default().into();
                    titles.push(id);
                }
                made.push((sid, name.clone(), (*w, *h), pic, titles))
            }
            p.active_sequence = if a.bool("open") == Some(true) { made.first().map_or(active, |m| m.0) } else { active };
            Ok((media, made))
        })
        .map_err(|e| crate::tools::produce::unmade(std::slice::from_ref(&file), e))?;
    let (media, made) = made;
    let p = app.project();
    let mut images = vec![];
    let mut covers = vec![];
    for (sid, name, (w, h), pic, titles) in &made {
        if let Some(q) = p.seq(*sid).cloned() {
            let (pw, ph) = size(&q, 640);
            images.push(view::pack(&view::shot(app, &q, Time::ZERO, &opts(&p, &q, pw, ph))?.image, a, name.clone())?)
        }
        covers.push(json!({"timeline": format!("timeline:{sid}"), "name": name, "size": [w, h], "picture": cid(*pic), "titles": titles.iter().map(|i| cid(*i)).collect::<Vec<_>>()}))
    }
    let o = json!({"at": tc(&seq, t), "seconds": t.secs(), "covers": covers, "media": mid(media), "file": file, "why": seen.why()});
    Ok(Out { json: with(info, o), images })
}
