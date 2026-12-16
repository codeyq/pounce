//! Kept pictures (the render cache) and the list of what works in the background.
use super::*;
use pn_engine::cache::{Format, Mode, Scale, Status, What};
use pn_render::parts::PartOf;
use std::time::{Duration, Instant};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "cache", title: "Render cache", zh: "渲染缓存", core: false, ro: false, destr: true, idem: true,
            ops: &["status", "set", "render", "mark", "unmark", "keep", "let_go", "measure", "verify", "list", "clear"],
            desc: "Pictures that are rendered ahead and kept: in memory (what was played plays again without being drawn) and on disk (half float, lossless, bit for bit what rendering gives). Nothing stale is ever shown: a picture is found by everything it was made from. op=status(timeline?) mode, sizes, and which frames are kept, missing (wanted, being rendered while nobody plays) or never (why) ; set(mode: off | smart (what cannot be drawn as fast as it plays, and marked ranges) | manual (only marked ranges), scale: auto|full|half|quarter, format: half_float (default, bit for bit) | 10_bit | 8_bit (smaller on disk, no value farther off than half a step of that; renders of the queue take only half_float), days: throw away what was not used for so long (0 never), on_battery, folder: \"\" = default; the limit of the size is the application setting cache_gb) ; mark/unmark(from, to | clips | of: the time that effects, nodes of grades and tracks are in: [\"fx:88\", \"node:12/3\", \"track:V2\"]) choose ranges for this Mac ; keep(of, timeout ≤ 25) keeps the pictures of these parts by themselves (a node where no effect of its clip works behind it): what comes after an effect or a node, beside a clip or above a track can then be changed and plays on the kept one (status: parts), in modes smart and manual ; let_go(of) ; render(from, to | clips | of, timeout ≤ 25) marks a range and renders it now; what is left goes on in the background ; measure(from, to) how long its pictures take ; verify(from, to, samples) renders frames again and compares them in every bit ; list sizes of all caches and by project ; clear(what: all | range (from, to) | project (project: id of op=list) | unused (days)). Renders of the queue never use it unless their job says so (kept) and it proves equal.",
            schema: || obj(json!({"mode": en(&["off", "smart", "manual"], "What is rendered ahead."), "scale": en(&["auto", "full", "half", "quarter"], "Size of kept pictures."), "format": en(&["half_float", "10_bit", "8_bit"], "How they are written."), "days": int("Days."), "on_battery": boolean("Also without a power supply."), "folder": st("Folder on a fast disk."), "from": time_s(), "to": time_s(), "clips": clips_s(), "of": strs("fx:88, node:12/3, track:V2, clip:12: the time that they are in."), "timeout": num("Seconds to wait (max 25)."), "samples": int("Frames to compare (default 12)."), "what": en(&["all", "range", "project", "unused"], "What to throw away."), "project": st("Project id of op=list."), "timeline": tl_s()})), run: cache }.into(),
        D { name: "tasks", title: "Background work", zh: "后台任务", core: false, ro: false, destr: false, idem: true, ops: &["list", "pause", "resume", "cancel"],
            desc: "Everything that works in the background in one list: renders, proxies, sound that is conformed, analysis, the render cache. It waits by itself while somebody plays or records, on a hot machine, on battery (proxies, cache) and for work that is wanted more; each line says why it waits. op=list ; pause/resume(id, or all=true) ; cancel(id).",
            schema: || obj(json!({"id": st("task:12 or job:3."), "all": boolean("Everything.")})), run: tasks }.into(),
    ]
}
type Frames = std::ops::Range<i64>;
/// What is kept by itself, by its address.
/// `kept`: what is let go of, which may be gone (none: what is kept, and is there).
fn parts_named(app: &App, seq: &Sequence, of: &[String], kept: Option<&[PartOf]>) -> Result<Vec<PartOf>> {
    use super::params::{Target, resolve};
    let one = |s: &String| -> Result<PartOf> {
        let on_video = |c: Id| seq.find(c).is_some_and(|x| x.0.kind == TrackKind::Video && x.2.kind != ClipKind::Adjustment);
        Ok(match resolve(app, seq, s)? {
            Target::Clip(c) if on_video(c) => PartOf::Clip(c),
            Target::Clip(_) => bail!("{s} has no picture of its own"),
            Target::Fx(f) if seq.video.iter().flat_map(|t| &t.clips).any(|c| c.fx.iter().any(|e| e.id == f)) => PartOf::Fx(f),
            Target::Fx(_) => bail!("{s} is no effect of a clip's picture on this timeline; of a track with effects the track is kept"),
            Target::Node(c, n) if on_video(c) => {
                let have = seq.clip(c).and_then(|x| x.own_grade()).map_or(vec![], |g| g.nodes.iter().map(|x| x.id).collect::<Vec<_>>());
                ensure!(!have.is_empty(), "{s}: clip:{c} has no grade, and no node to keep");
                ensure!(have.contains(&n), "{s}: clip:{c} has no such node; it has {}", have.iter().map(|n| format!("node:{c}/{n}")).collect::<Vec<_>>().join(", "));
                PartOf::Node(c, n)
            }
            Target::Node(..) => bail!("{s} is not in the grade of a clip; what a group or the timeline grades is kept with mark"),
            Target::Track(t) => {
                ensure!(seq.track(t).is_some_and(|t| t.kind == TrackKind::Video), "{s} has no picture of its own");
                PartOf::Track(t)
            }
            _ => bail!("of takes effects (fx:88), nodes (node:12/3), tracks (track:V2) and clips (clip:12), not {s}"),
        })
    };
    of.iter().map(|s| one(s).or_else(|e| kept.into_iter().flatten().find(|x| part_address(seq, **x) == *s).copied().ok_or(e))).collect()
}
fn part_address(seq: &Sequence, of: PartOf) -> String {
    match of {
        PartOf::Track(t) => format!("track:{}", seq.track_label(t)),
        PartOf::Clip(c) => cid(c),
        PartOf::Fx(f) => format!("fx:{f}"),
        PartOf::Node(c, n) => format!("node:{c}/{n}"),
    }
}
/// Where effects, nodes, tracks and clips are, as stretches that do not touch.
fn where_(app: &App, seq: &Sequence, of: &[String]) -> Result<Vec<Frames>> {
    use super::params::{Target, resolve};
    let span = |c: &Clip| seq.rate.to_frame(c.start)..seq.rate.to_frame(c.end() - Time(1)) + 1;
    let clips = |f: &dyn Fn(&Clip) -> bool| seq.video.iter().flat_map(|t| &t.clips).filter(|c| f(c)).map(|c| span(c)).collect::<Vec<Frames>>();
    let mut v: Vec<Frames> = vec![];
    for s in of {
        let here = match resolve(app, seq, s)? {
            Target::Clip(c) => seq.find(c).map(|x| span(x.2)).into_iter().collect(),
            Target::Fx(f) if seq.master_fx.iter().any(|e| e.id == f) => bail!("{s} is of the sound; there are no pictures of it to keep"),
            Target::Fx(f) => clips(&|c| c.fx.iter().any(|e| e.id == f)),
            Target::Node(o, _) if o == seq.id => vec![0..seq.frame_count()],
            Target::Node(o, _) => clips(&|c| c.id == o || c.group == o),
            Target::Track(t) => {
                let t = seq.track(t).with_context(|| format!("there is no {s}"))?;
                ensure!(t.kind != TrackKind::Audio, "{s} has sound and no pictures to keep");
                t.clips.iter().map(|c| span(c)).collect()
            }
            _ => bail!("of takes effects (fx:88), nodes (node:12/3), tracks (track:V2) and clips (clip:12), not {s}"),
        };
        ensure!(!here.is_empty(), "there are no pictures with {s} in '{}'", seq.name);
        v.extend(here)
    }
    v.sort_by_key(|r| r.start);
    let mut out: Vec<Frames> = vec![];
    for r in v.into_iter().filter(|r| r.end > r.start) {
        match out.last_mut() {
            Some(l) if r.start <= l.end => l.end = l.end.max(r.end),
            _ => out.push(r),
        }
    }
    Ok(out)
}
/// Frames [from, to) that the arguments name; None: none.
fn stretch(app: &App, a: &Args, seq: &Sequence) -> Result<Option<Vec<Frames>>> {
    let end = seq.frame_count();
    if a.get("of").is_some() {
        return where_(app, seq, &a.strings("of")).map(Some);
    }
    let clips = if a.get("clips").is_some() { a.need_clips("clips", app, seq)? } else { vec![] };
    let r = if clips.is_empty() {
        let (from, to) = crate::there::range(app, a, seq)?;
        if from.is_none() && to.is_none() {
            return Ok(None);
        }
        seq.rate.to_frame(from.unwrap_or(Time::ZERO))..to.map_or(end, |t| seq.rate.to_frame(t - Time(1)) + 1)
    } else {
        let of: Vec<&ClipRef> = clips.iter().filter_map(|c| seq.clip(*c)).collect();
        let (from, to) = (of.iter().map(|c| c.start).min().unwrap_or_default(), of.iter().map(|c| c.end()).max().unwrap_or_default());
        seq.rate.to_frame(from)..seq.rate.to_frame(to - Time(1)) + 1
    };
    let r = r.start.max(0)..r.end.min(end);
    ensure!(r.end > r.start, "there are no frames in that range; the timeline has {end}");
    Ok(Some(vec![r]))
}
fn need(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<Frames>> {
    match stretch(app, a, seq)? {
        Some(r) => Ok(r),
        None => {
            let (i, o) = (seq.mark_in.unwrap_or_default(), seq.mark_out.unwrap_or(seq.duration()));
            let r = seq.rate.to_frame(i)..(seq.rate.to_frame(o - Time(1)) + 1).min(seq.frame_count());
            ensure!(r.end > r.start, "the timeline is empty");
            Ok(vec![r])
        }
    }
}
fn shown(seq: &Sequence, s: &Status) -> Value {
    let at = |f: i64| tc(seq, seq.rate.from_frame(f));
    let spans: Vec<Value> = s
        .spans
        .iter()
        .take(400)
        .map(|x| {
            let mut v = json!({"from": at(x.from), "to": at(x.to), "frames": x.to - x.from, "state": x.what});
            if let Some(f) = x.fps {
                v["draws_at_fps"] = json!((f * 10.0).round() / 10.0)
            }
            if let Some(w) = &x.why {
                v["why"] = json!(w)
            }
            v
        })
        .collect();
    let mut v = json!({"timeline": format!("timeline:{}", s.timeline), "picture_size": [s.size.0, s.size.1], "wanted": s.wanted, "kept": s.kept, "missing": s.spans.iter().filter(|x| x.what == What::Missing).map(|x| x.to - x.from).sum::<i64>(), "spans": spans});
    if s.unmeasured > 0 {
        v["not_measured_yet"] = json!(s.unmeasured)
    }
    if let Some(f) = &s.full {
        v["full"] = json!(f)
    }
    v
}
fn cache(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let cache = &app.engine.cache;
    let p = app.project();
    let seq = || app.seq(a);
    Ok(match a.op() {
        "status" => {
            let s = cache.settings();
            let mut v = json!({"mode": s.mode, "scale": s.scale, "format": s.format, "on_battery": s.on_battery, "days": s.days, "folder": cache.dir(), "stats": cache.stats()});
            if let Ok(q) = seq() {
                let st = cache.status_now(&q);
                v["frames"] = shown(&q, &st);
                v["marked"] = json!(s.ranges_of(&p.uuid, q.id).iter().map(|r| json!({"from": tc(&q, q.rate.from_frame(r[0])), "to": tc(&q, q.rate.from_frame(r[1]))})).collect::<Vec<_>>());
            }
            if let Ok(q) = seq()
                && s.parts_of(&p.uuid, q.id).is_some()
            {
                let one = |x: pn_engine::cache::parts::PartStatus| {
                    let mut o = json!(x);
                    o["of"] = json!(x.of.map(|of| part_address(&q, of)));
                    o
                };
                v["parts"] = cache.parts_status(&q).into_iter().map(one).collect()
            }
            let waits = app.engine.background.list().into_iter().find(|i| i.class == Some(pace::Class::Cache));
            if let Some(i) = waits {
                v["task"] = json!(i)
            }
            v
        }
        "set" => {
            let read = |k: &str| a.get(k).cloned();
            let s = cache.set(|s| {
                if let Some(m) = read("mode") {
                    s.mode = serde_json::from_value::<Mode>(m)?
                }
                if let Some(x) = read("scale") {
                    s.scale = serde_json::from_value::<Scale>(x)?
                }
                if let Some(x) = read("format") {
                    s.format = serde_json::from_value::<Format>(x)?
                }
                if let Some(d) = a.u32("days") {
                    s.days = d
                }
                if let Some(b) = a.bool("on_battery") {
                    s.on_battery = b
                }
                if let Some(f) = a.str("folder") {
                    s.folder = if f.is_empty() { String::new() } else { abs_path(f).to_string_lossy().into_owned() }
                }
                Ok(())
            })?;
            json!({"mode": s.mode, "scale": s.scale, "format": s.format, "on_battery": s.on_battery, "days": s.days, "folder": cache.dir()})
        }
        "keep" | "let_go" => {
            let q = seq()?;
            let on = a.op() == "keep";
            let had: Vec<PartOf> = cache.settings().parts_of(&p.uuid, q.id).into_iter().flatten().copied().collect();
            let of = parts_named(app, &q, &a.strings("of"), (!on).then_some(&had[..]))?;
            for x in of.iter().filter(|_| on) {
                if let PartOf::Node(c, _) = x {
                    ensure!(cache.keeps_nodes(&p, &q, *c), "{} cannot be kept by itself: {}", part_address(&q, *x), pn_render::parts::BEHIND)
                }
            }
            let gone = if on { Default::default() } else { cache.forget_parts(&q, &of) };
            let s = cache.set(|s| {
                s.keep(&p.uuid, q.id, &of, on);
                Ok(())
            })?;
            let now: Vec<String> = s.parts_of(&p.uuid, q.id).into_iter().flatten().map(|x| part_address(&q, *x)).collect();
            let mut v = json!({"parts": now, "mode": s.mode});
            if !on {
                (v["removed"], v["bytes"]) = (json!(gone.pictures), json!(gone.bytes));
            } else if s.mode == Mode::Off {
                v["note"] = json!("the render cache is off: nothing is kept; op=set mode=smart or manual")
            } else {
                let end = Instant::now() + Duration::from_secs_f64(crate::value::capped("timeout", a.f64("timeout").unwrap_or(if c.actor == "cli" { 25.0 } else { 0.0 }), 25.0));
                let m = cache.render_parts(&q, 0..q.frame_count(), &|n, of| (c.progress)(n as f64 / of.max(1) as f64, "rendering"), &|| Instant::now() < end && !(c.cancelled)());
                (v["rendered"], v["were_there"], v["failed"]) = (json!(m.made), json!(m.had), json!(m.failed));
                if let Some(w) = &m.why {
                    v["why"] = json!(w)
                }
                if let Some(f) = &m.full {
                    v["full"] = json!(f)
                }
            }
            v
        }
        "mark" | "unmark" => {
            let q = seq()?;
            let r = need(app, a, &q)?;
            let s = cache.set(|s| {
                r.iter().for_each(|r| s.mark(&p.uuid, q.id, [r.start, r.end], a.op() == "mark"));
                Ok(())
            })?;
            json!({"marked": s.ranges_of(&p.uuid, q.id), "mode": s.mode})
        }
        "render" => {
            let q = seq()?;
            let r = need(app, a, &q)?;
            let s = cache.set(|s| {
                r.iter().for_each(|r| s.mark(&p.uuid, q.id, [r.start, r.end], true));
                Ok(())
            })?;
            let limit = if a.get("timeout").is_none() && c.actor == "cli" { Duration::from_secs(1 << 30) } else { Duration::from_secs_f64(crate::value::capped("timeout", a.f64("timeout").unwrap_or(20.0), 25.0)) };
            let end = Instant::now() + limit;
            let all: i64 = r.iter().map(|r| r.end - r.start).sum();
            let mut m = None;
            for r in &r {
                let before = m.as_ref().map_or(0, pn_engine::cache::Made::done);
                let one = cache.render(&q, r.clone(), &|n, _| (c.progress)((before + n) as f64 / all.max(1) as f64, "rendering"), &|| Instant::now() < end && !(c.cancelled)());
                let full = one.full.is_some();
                m = Some(match m.take() {
                    None => one,
                    Some(x) => x.and(one),
                });
                if full {
                    break;
                }
            }
            let m = m.context("there is nothing to render")?;
            let left = all - m.made - m.had - m.failed;
            let mut v = json!({"rendered": m.made, "were_there": m.had, "failed": m.failed, "left": left, "mode": s.mode});
            if let Some(w) = &m.why {
                v["why"] = json!(w)
            }
            if let Some(f) = &m.full {
                v["full"] = json!(f)
            }
            if left > 0 && s.mode == Mode::Off {
                v["note"] = json!("the render cache is off: what is left is not rendered, and what is there is not shown; op=set mode=smart or manual")
            } else if left > 0 {
                v["note"] = json!("what is left is rendered in the background; op=status says how far it is")
            }
            v
        }
        "measure" => {
            let q = seq()?;
            let r = need(app, a, &q)?;
            // the hardest of them
            let x = r.into_iter().filter_map(|r| cache.measure_now(&q, r)).min_by(|a, b| a.fps().total_cmp(&b.fps())).context("its pictures cannot be rendered")?;
            json!({"gpu_ms": x.gpu_ms, "decode_ms": x.decode_ms, "frame_ms": x.frame_ms, "fps": x.fps(), "keeps_up": !x.heavy()})
        }
        "verify" => {
            let q = seq()?;
            let r = need(app, a, &q)?;
            let samples = a.i64("samples").unwrap_or(12);
            let all: i64 = r.iter().map(|r| r.end - r.start).sum();
            let (mut n, mut bad) = (0, vec![]);
            for r in r {
                let part = (samples * (r.end - r.start)).div_euclid(all.max(1)).max(1);
                let (k, b) = cache.verify(&q, r, part, &|| !(c.cancelled)())?;
                n += k;
                bad.extend(b)
            }
            json!({"compared": n, "of": all, "equal": n - bad.len() as i64, "different": bad.iter().map(|f| tc(&q, q.rate.from_frame(*f))).collect::<Vec<_>>()})
        }
        "list" => {
            let store = cache.store();
            store.look();
            json!({"pictures": store.size(), "limit": store.limit(), "folder": store.dir(), "projects": store.owners(), "other": pn_engine::cache::others()})
        }
        _ => {
            let s = match a.str("what").unwrap_or("all") {
                "range" => {
                    let q = seq()?;
                    let mut s = pn_engine::cache::store::Size::default();
                    for r in need(app, a, &q)? {
                        let one = cache.forget(&q, r);
                        (s.pictures, s.bytes) = (s.pictures + one.pictures, s.bytes + one.bytes);
                    }
                    s
                }
                "project" => cache.disown(a.need("project")?)?,
                "unused" => cache.clean(Some(Duration::from_secs(a.u32("days").unwrap_or(30) as u64 * 86_400))),
                _ => cache.clean(None),
            };
            json!({"removed": s.pictures, "bytes": s.bytes})
        }
    }
    .into())
}
const DECODE: [(&str, u8); 3] = [("full", 1), ("half", 2), ("quarter", 4)];
/// How small it decodes while playing, by its word.
pub(super) fn decode_of(d: &str) -> Result<u8> {
    Ok(DECODE.iter().find(|x| x.0 == d).with_context(|| format!("decode is full, half or quarter, not '{d}'"))?.1)
}
/// Of the project that is open, on this Mac. What is rendered never asks for it.
pub(super) fn set_decode(app: &App, n: u8) -> Result<()> {
    let p = app.project();
    app.engine.cache.set(|s| {
        match n {
            1 => drop(s.decode.remove(&p.uuid)),
            n => drop(s.decode.insert(p.uuid.clone(), n)),
        }
        Ok(())
    })?;
    app.engine.playback.set_decode(n);
    Ok(())
}
pub(super) fn decode_now(app: &App) -> &'static str {
    let now = app.engine.cache.settings().decode.get(&app.project().uuid).copied().unwrap_or(1);
    DECODE.iter().find(|x| x.1 == now).map_or("full", |x| x.0)
}
/// What playback may give up, and how it does (`playback`, op get and set).
pub(super) fn quality(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    if a.op() == "set" {
        set_decode(app, decode_of(a.need("decode")?)?)?
    }
    let s = app.engine.playback.stats();
    let v = app.engine.playback.view();
    let small = p.media.values().filter(|m| m.decodes_smaller()).count();
    Ok(json!({"decode": decode_now(app), "media_that_can": small, "proxy": v.proxy, "picture": [v.w, v.h], "shown": s.shown, "dropped": s.dropped, "fps": s.fps, "gpu_ms": s.gpu_ms, "kept": app.engine.cache.stats()}).into())
}
fn tasks(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let b = &app.engine.background;
    let all = a.bool("all") == Some(true);
    match a.op() {
        "list" => {}
        "cancel" => b.cancel(a.need("id")?)?,
        op if all => b.pause_all(op == "pause"),
        op => b.pause(a.need("id")?, op == "pause")?,
    }
    // (whoever resumes or cancels is there: nothing waits any more for a wake that nobody heard. The person's resume at once; a cancel, and a program's
    // resume, once the clocks have seen a sleep or no sleep came: what is let go seconds after the notice would go on into the sleep)
    match a.op() {
        "resume" => _ = app.engine.resumed("background work was resumed or cancelled"),
        "cancel" => _ = app.engine.sign_of_life("background work was resumed or cancelled"),
        _ => {}
    }
    Ok(json!({"tasks": b.list(), "all_paused": b.all_paused()}).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    use std::sync::Arc;
    fn app() -> Arc<App> {
        let mut p = Project { uuid: new_uuid(), ..Default::default() };
        p.next_id = 100;
        let c = Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 2, ..Default::default() };
        let t = Track { id: 50, clips: vec![Arc::new(c)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence {
            width: 320,
            height: 180,
            rate: FrameRate::new(25, 1),
            video: vec![Arc::new(t)],
            ..Default::default()
        });
        App::new(Engine::with(Document::new(p)))
    }
    fn call(a: &App, tool: &str, v: Value) -> Value {
        // as the command line does: what it starts has ended when it answers, however long that takes
        a.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    /// Pictures in a folder, as files.
    fn files(d: &std::path::Path) -> i64 {
        let sub = std::fs::read_dir(d).into_iter().flatten().flatten();
        sub.flat_map(|e| std::fs::read_dir(e.path()).into_iter().flatten().flatten()).filter(|e| e.path().extension().is_some_and(|x| x == "pnpic")).count() as i64
    }
    #[test]
    fn a_range_is_rendered_and_kept() {
        let dir = std::env::temp_dir().join(format!("pn-cache-tool-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = app();
        // other engines of this process read the settings that are kept, and throw away what is in the folder they name
        a.engine.cache.pretend(|s| s.mode = Mode::Off);
        let d = dir.to_string_lossy().into_owned();
        let s = call(&a, "cache", json!({"op": "set", "mode": "manual", "scale": "full", "folder": d}));
        assert_eq!((s["mode"].as_str(), s["folder"].as_str().is_some_and(|f| f.starts_with(&*d))), (Some("manual"), true));
        let at = a.engine.cache.store().dir().to_path_buf();
        let r = call(&a, "cache", json!({"op": "render", "from": "10f", "to": "20f"}));
        assert_eq!((r["rendered"].as_i64().unwrap() + r["were_there"].as_i64().unwrap(), r["left"].as_i64(), files(&at)), (10, Some(0), 10), "{r}");
        let r = call(&a, "cache", json!({"op": "render", "from": "15f", "to": "25f"}));
        assert!(r["were_there"].as_i64().unwrap() >= 5 && r["failed"] == 0 && r["left"] == 0, "{r}");
        // what it says is what the folder holds
        assert_eq!(files(&at), 15);
        let s = call(&a, "cache", json!({"op": "status"}));
        assert_eq!(
            (s["frames"]["kept"].as_i64(), s["frames"]["missing"].as_i64(), s["marked"][0]["from"].as_str()),
            (Some(15), Some(0), Some("00:00:00:10")),
            "{s}"
        );
        let v = call(&a, "cache", json!({"op": "verify", "from": "10f", "to": "25f", "samples": 15}));
        assert_eq!((v["compared"].as_i64(), v["equal"].as_i64()), (Some(15), Some(15)), "{v}");
        let l = call(&a, "cache", json!({"op": "list"}));
        assert_eq!((l["pictures"]["pictures"].as_i64(), l["projects"][0]["pictures"].as_i64()), (Some(15), Some(15)), "{l}");
        let m = call(&a, "cache", json!({"op": "measure"}));
        assert!(m["keeps_up"] == true && m["frame_ms"].as_f64() == Some(40.0), "{m}");
        // what is marked is rendered again in the background: 14 were there once where 13 were left
        call(&a, "cache", json!({"op": "unmark", "from": "0f"}));
        assert_eq!(call(&a, "cache", json!({"op": "clear", "what": "range", "from": "12f", "to": "14f"}))["removed"], 2);
        assert_eq!(call(&a, "cache", json!({"op": "clear", "what": "project", "project": a.project().uuid}))["removed"], 13);
        assert_eq!((call(&a, "cache", json!({"op": "status"}))["frames"]["wanted"].as_i64(), files(&at)), (Some(0), 0));
        let bad = |v: Value| a.call(&Ctx::none(), "cache", v).err().map(|e| format!("{e:#}")).unwrap_or_default();
        assert!(bad(json!({"op": "mark", "from": "90s"})).contains("is not before the end"));
        assert!(bad(json!({"op": "set", "folder": "/no/such/folder"})).contains("not a folder"));
        assert_eq!(call(&a, "cache", json!({"op": "render", "dry_run": true}))["done"], false);
        call(&a, "cache", json!({"op": "set", "mode": "smart", "folder": ""}));
        let r = call(&a, "playback", json!({"op": "set", "decode": "half"}));
        assert_eq!((r["decode"].as_str(), a.engine.playback.view().decode), (Some("half"), 2));
        call(&a, "playback", json!({"op": "set", "decode": "full"}));
        assert!(!a.engine.cache.settings().decode.contains_key(&a.project().uuid));
        let t = call(&a, "tasks", json!({"op": "list"}));
        assert!(t["tasks"].is_array());
        assert!(a.call(&Ctx::none(), "tasks", json!({"op": "cancel", "id": "task:99999"})).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
