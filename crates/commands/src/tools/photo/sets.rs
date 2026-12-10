//! Photographs that are developed together: op=group finds those that belong together and puts each set into a grade group; what op=edit says of a look then
//! goes to the grade that the group has after its photos, so that all of them change. What is of one photo (its crop, what it alone differs by) stays its own.
use super::*;
use pn_vision::alike::{self, Shot};
use pn_vision::frames::Picture;
use rayon::prelude::*;
use std::sync::Arc;

/// The node that evens the exposure of a photo, known by its label.
pub(crate) const EVEN: &str = "Even exposure";
/// The node that makes camera RAW as bright as the camera showed it, known by its label. (Values of a person begin at nothing, beside it.)
pub(crate) const START: &str = pn_engine::photos::CAMERA;
/// Longest side of the pictures that are compared.
const SIDE: u32 = 448;
/// White balances as shot that are further apart than this, in kelvin, become one.
pub(super) const WHITE: f64 = 50.0;

/// A number that the file says.
pub(super) fn number(m: &MediaItem, k: &str) -> Option<f64> {
    m.info.meta.get(k).and_then(|v| v.trim_start_matches("f/").parse::<f64>().ok()).filter(|v| *v > 0.0)
}
pub(super) fn camera(m: &MediaItem) -> String {
    let says = |k: &str| m.info.meta.get(k).map(String::as_str).unwrap_or("");
    format!("{} {}", says("camera.make"), says("camera.model"))
}
/// Stops of light that the camera let in.
pub(super) fn exposure(m: &MediaItem) -> Option<f64> {
    let seconds = m.info.meta.get("shutter").and_then(|v| match v.trim_end_matches('s').trim().split_once('/') {
        Some((a, b)) => Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?),
        None => v.trim_end_matches('s').trim().parse().ok(),
    });
    seconds.zip(number(m, "aperture")).zip(number(m, "iso")).and_then(|((t, n), i)| Shot::stops(t, n, i))
}
/// What the file says of how it was taken, and what it shows.
fn shot(m: &MediaItem) -> Result<Shot> {
    let img = pn_media::preview(std::path::Path::new(&m.path), SIDE)?;
    let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Ok(Shot {
        time: m.info.meta.get("date").and_then(|d| pn_engine::lapse::seconds(d)),
        // (two of one model take turns)
        camera: format!("{} {}", camera(m), m.info.meta.get("camera.serial").map_or("", String::as_str)),
        exposure: exposure(m),
        kelvin: number(m, "raw.kelvin"),
        bright: bright(&img).with_context(|| format!("'{}' has no picture", m.name))?,
        print: pn_vision::search::describe(0, 0, &Picture::from_rgb(img.w, img.h, &rgb), false)?.print,
    })
}
/// Two photos that came one after the other are of one group.
pub(super) fn of_one(a: &MediaItem, b: &MediaItem) -> Result<bool> {
    let all = [a, b];
    let people = |i: usize| somebody(all[i]).unwrap_or(false);
    Ok(alike::sets(&[shot(a)?, shot(b)?], 0.5, &people).len() == 1)
}
/// The photo is of somebody: a face is seen, or a person who is more than a part of the view.
fn somebody(m: &MediaItem) -> Result<bool> {
    use pn_vision::apple;
    let img = pn_media::preview(std::path::Path::new(&m.path), 1600)?;
    let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    let p = Picture::from_rgb(img.w, img.h, &rgb);
    Ok(apple::faces(&p, false, false)?.iter().any(|f| f.confidence > 0.5 && f.bounds.h > 0.04) || apple::people(&p, false)?.iter().any(|b| b.1 > 0.5 && b.0.h > 0.35))
}
/// Light of the middle of a picture in sRGB, in stops.
pub(super) fn bright(img: &pn_media::Image) -> Option<f64> {
    let mut y: Vec<f32> = img.px.iter().filter(|p| p[3] >= 0.5).map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).filter(|v| v.is_finite()).collect();
    let mid = y.len() / 2;
    (!y.is_empty()).then(|| pn_color::Transfer::Srgb.decode(*y.select_nth_unstable_by(mid, f32::total_cmp).1 as f64).max(1e-4).log2())
}
/// What the node of a photo that has a label does to it, before everything else.
type Basic = [f32; 5];
const BASIC: [&str; 5] = ["exposure", "temp", "tint", "contrast", "saturation"];
const NOTHING: Basic = [0.0, 0.0, 0.0, 1.0, 1.0];
pub(super) fn labelled(p: &mut Project, album: Id, clip: Id, label: &str, f: impl Fn(&mut Node) -> Result<()>) -> Result<()> {
    ed::mutate_grade(p, album, clip, |_| Ok(()))?;
    let g = p.seq(album).and_then(|s| s.clip(clip)).and_then(|c| c.grade.clone()).context("no grade")?;
    let of = |label: &str| g.nodes.iter().find(|n| n.label == label && n.kind == NodeType::Corrector && n.shared.is_empty()).map(|n| n.id);
    let n = match of(label) {
        Some(n) => n,
        // (light is evened before a tone curve bends it)
        None => ed::add_node(p, album, clip, NodeType::Corrector, if label == START { of(EVEN).unwrap_or(0) } else { 0 }, false, false)?,
    };
    ed::mutate_graph(p, album, clip, n, |g| {
        let n = crate::there::node(g, n)?;
        n.label = label.into();
        f(n)
    })
}
fn basic(n: &mut Node, v: &Basic) -> Result<()> {
    BASIC.iter().zip(v).try_for_each(|(k, x)| n.params.set_f(schemas::node(), k, *x))
}
/// An effect that camera RAW begins with: the edges of its lens, taken back, and nothing else. (Moved by hand they are too small to be seen in a small picture.)
pub(super) fn began(c: &Clip, e: &Effect) -> bool {
    e.kind == "chromatic_correction" && has(c, START).is_some() && ["purple_fringe", "green_fringe"].iter().all(|k| effects::value(std::slice::from_ref(e), k) == 0.0)
}
pub(super) fn has(c: &Clip, label: &str) -> Option<Node> {
    c.grade.as_ref()?.nodes.iter().find(|n| n.label == label).cloned()
}
/// The node does what that one does.
pub(super) fn same(n: &mut Node, of: &Node) -> Result<()> {
    (n.params, n.curves, n.late_blue) = (of.params.clone(), of.curves.clone(), of.late_blue);
    Ok(())
}
/// Camera RAW becomes what the picture is that the camera made of it. A set is judged by one of its photos: they stay alike.
pub(super) fn auto(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    auto_in(app, c, a, app.begun(), c.actor == "person" || later::inside())
}
/// What was found for a set: its tone, the edges that its lens leaves, and how much detail its camera gave it.
type Began = (like::Fitted, Option<effects::Lens>, f32);
/// So many photos begin before the rest of them, then four times as many each time.
const FIRST: usize = 16;
/// For so long they wait for a drag that is open, and for what was undone and may be done again.
const PATIENT: std::time::Duration = std::time::Duration::from_secs(20);
/// The same in a project that this call has changed already. `soon`: each is there as soon as a part of them is, those that are looked at before all others, and what is done meanwhile
/// stays.
pub(super) fn auto_in(app: &App, c: &Ctx, a: &Args, p0: ProjectRef, soon: bool) -> Result<Out> {
    let mut list = photos(&p0, a)?;
    list.extend(mates(&p0, &list));
    let raw = |x: &Photo| p0.media.get(&x.1.media).filter(|m| m.is_raw_photo() && !m.offline).cloned();
    let mut sets: Vec<Vec<Photo>> = vec![];
    let mut of_group: std::collections::HashMap<(Id, Id), usize> = Default::default();
    for x in list.iter().filter(|x| raw(x).is_some()) {
        let i = if x.1.group == 0 { sets.len() } else { *of_group.entry((x.0.id, x.1.group)).or_insert(sets.len()) };
        match sets.get_mut(i) {
            Some(s) => s.push(x.clone()),
            None => sets.push(vec![x.clone()]),
        }
    }
    ensure!(!sets.is_empty(), "none of these photos is camera RAW: the others look as they were made");
    // the one that the others were evened to
    let by = |s: &Vec<Photo>| -> Result<(Photo, Arc<MediaItem>)> {
        let x = s.iter().find(|x| has(&x.1, EVEN).is_none()).unwrap_or(&s[0]);
        Ok((x.clone(), raw(x).context("no camera RAW")?))
    };
    let by: Vec<(Photo, Arc<MediaItem>)> = sets.iter().map(by).collect::<Result<_>>()?;
    // what a lens does to colours at edges is looked for once for each of its focal lengths: in the first set of it
    let lens = |m: &MediaItem| ["camera.model", "lens", "focal_length"].map(|k| m.info.meta.get(k).map_or("", String::as_str)).join("\n");
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    let first: Vec<usize> = by.iter().enumerate().map(|(i, (_, m))| { let k = lens(m); if k.contains("\n\n") { i } else { *seen.entry(k).or_insert(i) } }).collect();
    let look = |i: usize| -> Result<Began> {
        let (x, m) = &by[i];
        let plain = Plain::of(&p0, x, m)?;
        let cam = shown_small(m)?;
        let known = if first[i] == i { effects::lens_known(m, plain.size) } else { Some(None) };
        std::thread::scope(|sc| {
            // (the whole photo that its lens is looked at in is developed meanwhile: it needs nothing of the rest)
            let whole = known.is_none().then(|| sc.spawn(|| crate::part::once(|| plain.whole(app))));
            // (what the camera's picture is compared with is developed once for both)
            let (like, detail) = crate::part::together(&app.engine, || -> Result<_> {
                let like = plain.like(app, &cam, m)?;
                let detail = plain.detail(app, &cam, &like.like).unwrap_or(0.0);
                Ok((like, detail))
            })?;
            let edges = match whole {
                Some(w) => effects::lens_found(m, plain.size, Plain::fringes(w.join().map_err(|_| anyhow!("internal error"))??, &like.like)),
                None => known.flatten(),
            };
            Ok((like, edges, detail))
        })
    };
    // (each once: of the first of a lens others need what it leaves, also where they are looked at before)
    let found: Vec<std::sync::OnceLock<Result<Began, String>>> = sets.iter().map(|_| Default::default()).collect();
    let of = |i: usize| -> Result<&Began> { found[i].get_or_init(|| crate::part::once(|| look(i)).map_err(|e| format!("{e:#}"))).as_ref().map_err(|e| anyhow!("{e}")) };
    let edges = |i: usize| found[first[i]].get().and_then(|f| f.as_ref().ok()?.1);
    // what somebody waits for or looks at comes next, then what lies beside it
    let left = parking_lot::Mutex::new((0..sets.len()).collect::<Vec<usize>>());
    let here = || app.engine.playback.sequence().map(|s| (s.id, app.engine.playback.position()));
    let next = |_: usize| -> Result<usize> {
        let at = here();
        let waits = |i: &usize| !later::wanted(app, sets[*i].iter().map(|x| x.1.id));
        let far = |i: &usize| sets[*i].iter().filter(|x| at.is_some_and(|a| a.0 == x.0.id)).map(|x| (moment(&x.0, &x.1) - at.map_or(Time::ZERO, |a| a.1)).0.abs()).min().unwrap_or(i64::MAX);
        let i = {
            let mut g = left.lock();
            let k = (0..g.len()).min_by_key(|k| (waits(&g[*k]), far(&g[*k]), *k)).context("internal error")?;
            g.remove(k)
        };
        // (that the first photo of its lens cannot be read is no fault of this one)
        let _ = (of(first[i]), of(i));
        Ok(i)
    };
    let soon = soon && !App::on_a_draft() && !app.rehearsing(a) && a.get("expect_rev").is_none();
    static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let pass = format!("{PASS}{}", RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    // photos that came into a set meanwhile: that one is judged by one of them
    let other = parking_lot::Mutex::new(std::collections::BTreeSet::new());
    let put = |of: &[usize]| -> Result<Value> {
        let all = |p: &mut Project| {
            for i in of {
                let moved = |x: &Photo| p.seq(x.0.id).and_then(|q| q.clip(x.1.id)).is_some_and(|c| c.group != x.1.group);
                if sets[*i].iter().any(moved) {
                    other.lock().insert(*i);
                    continue;
                }
                let Some(Ok((e, _, detail))) = found[*i].get() else { continue };
                begin(p, &sets[*i], e, edges(*i).unwrap_or_default(), *detail)?
            }
            Ok(())
        };
        let put = || app.mutate_key(a, "As the camera showed it", &pass, all);
        let (_, info) = if soon { app.drafts.behind(put) } else { put() }?;
        let o = other.lock();
        later::came(app, &of.iter().filter(|i| !o.contains(i)).flat_map(|i| sets[*i].iter().map(|x| x.1.id)).collect::<Vec<_>>());
        Ok(info)
    };
    let doc = &app.engine.doc;
    let (mut ready, mut done, mut part, mut info, mut last) = (vec![], 0, FIRST, json!({}), std::time::Instant::now());
    let n = sets.len();
    let all = pn_engine::photos::in_turn(n, 4, &next, c.cancelled, |k, made| {
        (c.progress)(k as f64 / n as f64, "developing");
        let i = made();
        ensure!(!(c.cancelled)(), "cancelled");
        let i = i?;
        // (one that cannot be read keeps none of the others waiting)
        if let Some(Err(e)) = found[i].get()
            && (!soon || n == 1)
        {
            bail!("{e}")
        }
        ready.push(i);
        let seen = || here().is_some_and(|(s, t)| sets[i].iter().any(|x| x.0.id == s && x.1.contains(t))) || later::wanted(app, sets[i].iter().map(|x| x.1.id));
        // (a drag that is open would end with it, and what was undone could not be done again)
        let in_the_way = || (doc.gesture_base().is_some() || doc.can_redo()) && last.elapsed() < PATIENT;
        if soon && (ready.len() >= part || seen()) && !in_the_way() {
            part = if ready.len() >= part { part * 4 } else { part };
            info = put(&std::mem::take(&mut ready))?;
            (done, last) = (k + 1, std::time::Instant::now())
        }
        Ok(())
    });
    if let Err(e) = all {
        ensure!((c.cancelled)(), "{e:#}");
        ensure!(done > 0, "cancelled; nothing was changed");
        bail!("cancelled; {done} of {n} begin as their cameras showed them")
    }
    if !ready.is_empty() {
        info = put(&ready)?
    }
    let bad: Vec<Value> = sets.iter().zip(&found).filter_map(|(s, f)| Some(json!({"photos": s.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>(), "why": f.get()?.as_ref().err()?}))).collect();
    ensure!(bad.len() < n, "{}", bad[0]["why"].as_str().unwrap_or_default());
    let other = other.into_inner();
    let mut rows: Vec<Value> = sets
        .iter()
        .zip(&found)
        .enumerate()
        .filter(|(i, _)| !other.contains(i))
        .filter_map(|(i, (s, f))| {
            let (e, _, _) = f.get()?.as_ref().ok()?;
            let mut o = json!({"photos": s.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>(), "exposure": round(e.like.exposure as f64, 2), "colours_apart": e.apart.map(|x| round(x, 1))});
            if let Some(x) = edges(i) {
                (o["aberration_red"], o["aberration_blue"]) = (json!(x.edges[0]), json!(x.edges[1]))
            }
            if e.grey {
                o["note"] = json!("the camera showed it in black and white, or in one colour: values {black_and_white: 0} brings its colours back")
            }
            Some(o)
        })
        .collect();
    let p = app.project();
    let again: Vec<String> = other.iter().flat_map(|i| &sets[*i]).filter(|x| p.seq(x.0.id).is_some_and(|q| q.clip(x.1.id).is_some())).map(|x| cid(x.1.id)).collect();
    if !again.is_empty() {
        let mut v = json!({"op": "auto", "ids": again});
        if let Some(l) = a.str("label") {
            v["label"] = json!(l)
        }
        let o = auto_in(app, c, &Args::new(v)?, p, soon)?;
        rows.extend(o.json["developed"].as_array().into_iter().flatten().cloned())
    }
    let mut o = json!({"developed": rows, "not_raw": list.len() - sets.iter().map(Vec::len).sum::<usize>()});
    if !bad.is_empty() {
        o["not_developed"] = json!(bad)
    }
    Ok(with(info, o).into())
}
/// The photos of a set begin as their camera showed them; those that are gone by now do not. What somebody set meanwhile (since `x.1`, the photo as it was
/// looked at: its profile, the red and blue edges, black and white) stays theirs.
fn begin(p: &mut Project, s: &[Photo], e: &like::Fitted, edges: effects::Lens, detail: f32) -> Result<()> {
    let s: Vec<&Photo> = s.iter().filter(|x| p.seq(x.0.id).is_some_and(|q| q.clip(x.1.id).is_some())).collect();
    for x in &s {
        let now = p.seq(x.0.id).and_then(|q| q.clip(x.1.id)).cloned().context("clip")?;
        let bw = |c: &Clip| effects::value(&c.fx, "black_and_white");
        let (profile, lens, grey) = (profile::now(&now).0 != profile::now(&x.1).0, effects::lens(&now.fx).edges != effects::lens(&x.1.fx).edges, bw(&now) != bw(&x.1));
        labelled(p, x.0.id, x.1.id, START, |n| { e.like.put(n)?; n.params.set_f(schemas::node(), "mid_detail", detail) })?;
        if !profile {
            profile::begin(p, x.0.id, x.1.id, &profile::Profile::Camera)?;
        }
        // (of each photo, as its tones are: what a set is given comes after it)
        let ids = [p.new_id(), p.new_id()];
        if !lens {
            effects::put_lens(&mut p.clip_mut(x.0.id, x.1.id)?.fx, &ids, &edges)?;
        }
        // what the camera showed in black and white begins so (and goes back to it); the switch is that of the tab
        if e.grey != settings::grey(p, &x.1) && !grey {
            let meta = &mut p.media_mut(x.1.media)?.info.meta;
            if e.grey { meta.insert(settings::GREY.into(), "yes".into()) } else { meta.remove(settings::GREY) };
        }
    }
    if let (true, Some(x)) = (e.grey, s.first()) {
        let (k, v, ids) = ("black_and_white".to_string(), json!(100), [p.new_id()]);
        match p.groups.iter_mut().find(|g| x.1.group != 0 && g.id == x.1.group) {
            Some(g) => effects::set(&mut g.fx, &ids, &[(&k, &v)])?,
            None => effects::set(&mut p.clip_mut(x.0.id, x.1.id)?.fx, &ids, &[(&k, &v)])?,
        }
    }
    Ok(())
}
/// What makes a photo look like the picture that is in its file.
pub(super) fn begins(app: &App, p: &Project, x: &Photo, m: &MediaItem) -> Result<like::Fitted> {
    Plain::of(p, x, m)?.like(app, &shown_small(m)?, m)
}
/// The picture that a camera made, as large as it is compared.
fn shown_small(m: &MediaItem) -> Result<pn_media::Image> {
    pn_media::preview(std::path::Path::new(&m.path), 640)
}
/// A photo without anything that is done to it, in a frame of its own shape: what lies beside it in an album of upright and lying ones is no part of it.
struct Plain {
    p: ProjectRef,
    s: SequenceRef,
    c: ClipRef,
    size: (f64, f64),
}
impl Plain {
    fn of(p0: &Project, x: &Photo, m: &MediaItem) -> Result<Plain> {
        let mut p = p0.clone();
        let c = p.clip_mut(x.0.id, x.1.id)?;
        (c.group, c.grade, c.video, c.enabled) = (0, None, Default::default(), true);
        c.fx.clear();
        let size = Lies::of(&x.0, &x.1, m).size;
        let k = (2048.0 / size.0.max(size.1)).min(1.0);
        ed::resize(&mut p, x.0.id, (size.0 * k).round() as u32, (size.1 * k).round() as u32)?;
        let p: ProjectRef = Arc::new(p);
        let s = p.seq(x.0.id).context("album")?.clone();
        let c = s.video.iter().flat_map(|t| &t.clips).find(|c| c.id == x.1.id).context("photo")?.clone();
        Ok(Plain { p, s, c, size })
    }
    /// What makes it look like the picture that its camera made of it.
    fn like(&self, app: &App, cam: &pn_media::Image, m: &MediaItem) -> Result<like::Fitted> {
        let mut d = shown(&self.p, &self.s, &self.c).context("there is no picture to go by")?;
        d.drt.late_blue = true;
        let seen = white::Seen::of(app, &self.p, &white::Unit { photos: vec![(self.s.clone(), self.c.clone())], group: 0 }, None)?;
        let ours = like::Grid { w: seen.w as usize, h: seen.h as usize, at: &|i| seen.px[i] };
        // (a telephone stores its pictures in P3)
        let of = pn_color::space(&cam.color_space);
        let to = of.gamut.to(pn_color::Gamut::Rec709);
        let theirs = like::Grid { w: cam.w as usize, h: cam.h as usize, at: &|i| to.apply([0, 1, 2].map(|k| of.tf.decode(cam.px[i][k] as f64))).map(|v| v as f32) };
        let patches = like::patches(&ours, &theirs, d.space);
        ensure!(patches.len() > 100, "'{}' has no picture to go by", m.name);
        Ok(like::fit(&patches, &d))
    }
    /// Midtone detail with which what is fine has about as much contrast as in the picture of its camera (a drone's is made so; most cameras' have no more than this one).
    fn detail(&self, app: &App, cam: &pn_media::Image, like: &like::Like) -> Result<f32> {
        let mut p = Project::clone(&self.p);
        labelled(&mut p, self.s.id, self.c.id, START, |n| like.put(n))?;
        // (as it was developed to be compared with: it is there)
        p.media_mut(self.c.media)?.decode.raw.reduce = 4;
        let p: ProjectRef = Arc::new(p);
        let s = p.seq(self.s.id).context("album")?;
        let (long, k) = (cam.w.max(cam.h), self.size.0.max(self.size.1));
        let o = RenderOpts { transparent: true, ..RenderOpts::new(((self.size.0 / k * long as f64).round() as u32).max(2), ((self.size.1 / k * long as f64).round() as u32).max(2)) };
        let o = RenderOpts { output: Some("srgb".into()), ..o };
        let ours = view::exact(app.engine.picture(&Plan::build(&p, s, s.rate.snap_down(moment(s, &self.c)), &o))?)?;
        let more = contrast(cam).zip(contrast(&ours)).map_or(0.0, |(a, b)| a / b.max(1e-6) - 1.0);
        Ok((((more - MORE) * 260.0).clamp(0.0, 40.0)).round() as f32)
    }
    /// The whole of it, as large as edges are looked at in, as codes of the light of each of its colours (`Whole::N` is white).
    fn whole(&self, app: &App) -> Result<Whole> {
        let q = crate::part::part(&self.p, &self.s, self.c.id, self.s.rate.snap_down(moment(&self.s, &self.c)), 0, true, |g| crate::part::graph_input(g, 0)).context("there is no picture to go by")?;
        // (a fringe of half a pixel is seen at 24 megapixels; more of them are looked at smaller)
        let k = (MOST / self.size.0.max(self.size.1)).min(1.0);
        let (w, h) = ((self.size.0 * k).round() as u32, (self.size.1 * k).round() as u32);
        // (whole photos are large: so many megapixels of them at a time, rows of what is seen as they come, and what they were drawn in goes at once)
        static ROOM: parking_lot::Mutex<f64> = parking_lot::Mutex::new(0.0);
        static LEFT: parking_lot::Condvar = parking_lot::Condvar::new();
        struct Room(f64);
        impl Drop for Room {
            fn drop(&mut self) {
                pn_gpu::gpu().background.shrink_pool(256 << 20);
                *ROOM.lock() -= self.0;
                LEFT.notify_all();
            }
        }
        let _room = {
            let (own, most) = (self.size.0 * self.size.1 / 1e6, if sys::physical_memory() >= 30 << 30 { 75.0 } else { 30.0 });
            let mut g = ROOM.lock();
            LEFT.wait_while(&mut g, |n| *n > 0.5 && *n + own > most);
            *g += own;
            Room(own)
        };
        let mut all = pn_media::Pages::new(w as usize * h as usize * 6)?;
        let px = all.of::<[u16; 3]>();
        let code = |c: &[f32; 4]| [0, 1, 2].map(|i| (c[i].clamp(0.0, 1.0) * Whole::N as f32) as u16);
        q.rows(&app.engine, w, h, &mut |from, rows| px[from * w as usize..][..rows.len()].par_iter_mut().zip(rows).for_each(|(o, c)| *o = code(c)))?;
        Ok(Whole { w: w as usize, h: h as usize, px: all, space: q.space })
    }
    /// Red and blue edges that its lens has left in it, as values of `photo op=edit`. None: there are none that are seen.
    fn fringes(mut whole: Whole, like: &like::Like) -> Option<effects::Lens> {
        // edges are as steep as they are seen, and the colours near those of the sensor
        const N: usize = Whole::N;
        let (bright, to) = ((like.exposure as f64).exp2() as f32, whole.space.gamut.to(pn_color::Gamut::Rec709).0.map(|v| v as f32));
        let light: Vec<f32> = (0..=N).map(|i| whole.space.tf.decode(i as f64 / N as f64) as f32 * bright).collect();
        let seen = |c: [u16; 3]| -> [u16; 3] {
            let l = [0, 1, 2].map(|i| light[c[i] as usize]);
            std::array::from_fn(|r| {
                let v = (0..3).map(|k| to[r * 3 + k] * l[k]).sum::<f32>().max(0.0);
                ((v * 1.3 / (v + 0.3)).min(1.0).powf(1.0 / 2.4) * 65535.0 + 0.5) as u16
            })
        };
        let (w, h) = (whole.w, whole.h);
        let px = whole.px.of::<[u16; 3]>();
        px.par_iter_mut().for_each(|c| *c = seen(*c));
        let at = |x: usize, y: usize| px[y * w + x].map(|v| v as f32 / 65535.0);
        let f = pn_vision::fringes::find(w, h, &at)?;
        let v = [f.red, f.blue];
        (v.iter().any(|x| x.abs() > SEEN)).then(|| effects::Lens { edges: v.map(|x| effects::aberration(x, h as f64)), center: f.center.map(|v| v as f32) })
    }
}
/// A photo as large as edges are looked at in: codes of its light, in its own colours.
struct Whole {
    w: usize,
    h: usize,
    px: pn_media::Pages,
    space: pn_color::ColorSpace,
}
impl Whole {
    const N: usize = 4096;
}
/// So much more contrast is nothing that is seen.
const MORE: f64 = 0.12;
/// How far places of a picture differ from what is around them: not edges, and not what is nearly white or black. None: nothing is there.
fn contrast(i: &pn_media::Image) -> Option<f64> {
    let (w, h) = (i.w as usize, i.h as usize);
    let y: Vec<f32> = i.px.iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).collect();
    let (mut s, mut n) = (0f64, 0usize);
    for r in (4..h.saturating_sub(4)).step_by(3) {
        for x in (4..w.saturating_sub(4)).step_by(3) {
            let mean = (0..25).map(|k| y[(r + k / 5 * 2 - 4) * w + x + k % 5 * 2 - 4]).sum::<f32>() / 25.0;
            let e = y[r * w + x] - mean;
            if e.abs() < 0.12 && (0.04..0.96).contains(&mean) {
                s += (e * e) as f64;
                n += 1
            }
        }
    }
    (n > 1000).then(|| (s / n as f64).sqrt())
}
/// Longest side of the picture in which edges are looked at, and how many of its pixels nobody sees.
const MOST: f64 = 6000.0;
const SEEN: f64 = 0.3;
impl like::Like {
    pub(super) fn put(&self, n: &mut Node) -> Result<()> {
        n.params = Default::default();
        n.params.set_f(schemas::node(), "exposure", self.exposure)?;
        let tone = |c: &Vec<[f32; 2]>| if c.iter().all(|p| (p[0] - p[1]).abs() < 1e-3) { vec![] } else { c.clone() };
        let hue = |c: &Vec<[f32; 2]>| if c.iter().all(|p| (p[1] - 0.5).abs() < 1e-3) { vec![] } else { c.clone() };
        // (what the curves of hue go by was found with it)
        n.params.set_f(schemas::node(), "hue_bright", 1.0)?;
        n.late_blue = true;
        n.curves = Curves { y: self.y.clone(), r: tone(&self.r), g: tone(&self.g), b: tone(&self.b), hue_hue: hue(&self.hue_hue), hue_sat: hue(&self.hue_sat), hue_lum: hue(&self.hue_lum), lum_sat: hue(&self.lum_sat), ..Default::default() };
        Ok(())
    }
}
/// What is done to a set: its photos, why they are one, the stops each is evened by, and the white balance that they get.
struct Found {
    photos: Vec<Photo>,
    set: alike::Set,
    stops: Vec<f64>,
    white: Option<(f64, f64)>,
    start: Option<Node>,
}
/// White balance of the photo that the others are evened to, where those of a set of camera RAW differ and nobody chose one.
fn white(p: &Project, photos: &[Photo], like: usize) -> Option<(f64, f64)> {
    let of = |x: &Photo| {
        let m = p.media.get(&x.1.media).filter(|m| m.is_raw_photo() && m.decode.raw.kelvin == 0)?;
        let n = |k: &str| m.info.meta.get(k)?.parse::<f64>().ok();
        n("raw.kelvin").filter(|k| (2000.0..=50_000.0).contains(k)).map(|k| (k, n("raw.tint").unwrap_or(0.0)))
    };
    let all: Vec<(f64, f64)> = photos.iter().map(of).collect::<Option<_>>()?;
    let (lo, hi) = all.iter().fold((f64::MAX, 0f64), |(l, h), x| (l.min(x.0), h.max(x.0)));
    (hi - lo > WHITE).then(|| all[like])
}
pub(super) fn group(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let list = photos(&p0, a)?;
    let album = list.first().context("there is no photo in it")?.0.clone();
    ensure!(list.iter().all(|x| x.0.id == album.id), "the photos are in several albums: group those of one album at a time");
    let were = list.iter().filter(|x| x.1.group != 0).count();
    let free: Vec<Photo> = list.into_iter().filter(|x| x.1.group == 0).collect();
    ensure!(free.len() > 1, "{}", if were > 0 { "all of these photos are in a group already: grade_group(op=remove, clips) takes them out" } else { "it takes two photos to make a group" });
    let (done, of) = (std::sync::atomic::AtomicUsize::new(0), free.len() as f64);
    let read: Vec<(Photo, Result<Shot>)> = free
        .into_par_iter()
        .map(|x| {
            ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
            let m = p0.media.get(&x.1.media).cloned().with_context(|| format!("media:{}", x.1.media))?;
            let s = shot(&m);
            (c.progress)(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f64 / of, "comparing");
            Ok((x, s))
        })
        .collect::<Result<_>>()?;
    let (mut row, mut unread) = (vec![], vec![]);
    for (x, s) in read {
        match s {
            Ok(s) => row.push((x, s)),
            Err(e) => unread.push(json!({"clip": cid(x.1.id), "why": format!("{e:#}")})),
        }
    }
    // as they were taken, those of each camera by themselves; by their names where that is not known
    let name = |x: &Photo| p0.media.get(&x.1.media).map(|m| m.name.clone()).unwrap_or_default();
    row.sort_by_cached_key(|(x, s)| (s.camera.clone(), s.time.is_none(), s.time, name(x), x.1.id));
    let (all, shots): (Vec<Photo>, Vec<Shot>) = row.into_iter().unzip();
    let even = a.bool("even") != Some(false);
    // (asked of the few that are alike and minutes apart)
    let people = |i: usize| p0.media.get(&all[i].1.media).is_some_and(|m| somebody(m).unwrap_or(false));
    let found: Vec<Found> = alike::sets(&shots, a.f64("alike").unwrap_or(0.5) as f32, &people)
        .into_iter()
        .map(|set| {
            let (photos, s) = (all[set.from..set.to].to_vec(), &shots[set.from..set.to]);
            let like = alike::middle(s);
            let mut stops = if even { alike::evened(s, like) } else { vec![0.0; s.len()] };
            // (a camera has bent the tones of a finished picture: it gets as much lighter or darker as it is seen to differ)
            for (i, v) in stops.iter_mut().enumerate().filter(|(i, v)| **v != 0.0 && p0.media.get(&photos[*i].1.media).is_some_and(|m| !m.is_raw_photo())) {
                let seen = s[like].bright - s[i].bright;
                let more = if (0.6..1.7).contains(&(seen / *v)) { seen } else { *v };
                *v = round(pn_render::pictures::stops(s[i].bright.exp2(), more), 2)
            }
            let white = if even { white(&p0, &photos, like) } else { None };
            let start = has(&photos[like].1, START);
            Found { photos, set, stops, white, start }
        })
        .collect();
    let grouped: usize = found.iter().map(|f| f.photos.len()).sum();
    let mut rest = json!({"alone": all.len() - grouped});
    if were > 0 {
        rest["in_a_group_before"] = json!(were)
    }
    if !unread.is_empty() {
        rest["not_read"] = json!(unread)
    }
    if found.is_empty() {
        rest["groups"] = json!([]);
        rest["note"] = json!("no two of them belong together; alike below 0.5 asks for less");
        return Ok(rest.into());
    }
    let (ids, info) = app.mutate(a, "Group photos", |p| found.iter().map(|f| put(p, album.id, f)).collect::<Result<Vec<Id>>>())?;
    let groups: Vec<Value> = found
        .iter()
        .zip(&ids)
        .map(|(f, g)| {
            let mut o = json!({"group": format!("group:{g}"), "photos": f.photos.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>(), "alike": round(f.set.alike as f64, 2)});
            if let Some(s) = f.set.pause_s {
                o["longest_pause_s"] = json!(s)
            }
            let by: serde_json::Map<String, Value> = f.photos.iter().zip(&f.stops).filter(|x| *x.1 != 0.0).map(|(x, s)| (cid(x.1.id), json!(s))).collect();
            if !by.is_empty() {
                o["evened_stops"] = json!(by)
            }
            if let Some(w) = f.white {
                o["white_balance_k"] = json!(w.0)
            }
            o
        })
        .collect();
    let mut o = with(info, json!({"groups": groups}));
    o.as_object_mut().into_iter().for_each(|m| m.extend(rest.as_object().cloned().unwrap_or_default()));
    Ok(o.into())
}
fn put(p: &mut Project, album: Id, f: &Found) -> Result<Id> {
    let ids: Vec<Id> = f.photos.iter().map(|x| x.1.id).collect();
    let g = ed::group_clips(p, album, &ids, None, "")?;
    shared(p, g)?;
    if let Some(x) = p.groups.iter_mut().find(|x| x.id == g) {
        x.white = f.white.map(|w| [w.0 as f32, w.1 as f32])
    }
    for (x, stops) in f.photos.iter().zip(&f.stops) {
        if *stops != 0.0 {
            labelled(p, album, x.1.id, EVEN, |n| basic(n, &[*stops as f32, NOTHING[1], NOTHING[2], NOTHING[3], NOTHING[4]]))?
        }
        // what each began with becomes what all of them begin with
        if let Some(s) = f.start.as_ref().filter(|_| has(&x.1, START).is_some()) {
            labelled(p, album, x.1.id, START, |n| same(n, s))?
        }
        if let Some((k, t)) = f.white {
            let m = p.media_mut(x.1.media)?;
            decode::set_json(m, "raw_temperature", &json!(k))?;
            decode::set_json(m, "raw_tint", &json!(t))?;
        }
    }
    Ok(g)
}
/// The corrector that a group has after its photos, made where there is none.
pub(super) fn shared(p: &mut Project, group: Id) -> Result<Id> {
    let has = |g: &GradeGroup| g.post.as_ref().and_then(|g| g.nodes.iter().find(|n| n.kind == NodeType::Corrector)).map(|n| n.id);
    let i = p.groups.iter().position(|g| g.id == group).with_context(|| format!("no group:{group}"))?;
    if let Some(n) = has(&p.groups[i]) {
        return Ok(n);
    }
    ensure!(p.groups[i].post.is_none(), "the grade of group:{group} after its clips has no corrector: grade_node(op=add) makes one");
    p.groups[i].post = Some(Arc::new(ed::default_grade(p)));
    has(&p.groups[i]).context("the grade has no corrector")
}
/// Values of a look, for everything in the group of a photo.
pub(super) fn set_shared(p: &mut Project, album: Id, group: Id, values: &[(&String, &Value)]) -> Result<()> {
    let n = shared(p, group)?;
    ed::mutate_graph(p, album, group, n, |g| {
        let n = crate::there::node(g, n)?;
        values.iter().try_for_each(|(k, x)| values::set(n, k, x))
    })
}
/// The other photos of the groups that these are in, each once, in whichever albums they are.
pub(super) fn mates(p: &Project, list: &[Photo]) -> Vec<Photo> {
    let groups: std::collections::HashSet<Id> = list.iter().map(|x| x.1.group).filter(|g| *g != 0).collect();
    let mut seen: std::collections::HashSet<Id> = list.iter().map(|x| x.1.media).collect();
    let own = list.first().map_or(0, |x| x.0.id);
    // (those of the album that is meant are named by their place in it)
    let (here, others): (Vec<&SequenceRef>, Vec<&SequenceRef>) = albums(p).partition(|s| s.id == own);
    here.into_iter()
        .chain(others)
        .flat_map(|s| s.video.iter().flat_map(|t| &t.clips).map(move |c| (s.clone(), c.clone())))
        .filter(|x| groups.contains(&x.1.group) && seen.insert(x.1.media))
        .collect()
}
