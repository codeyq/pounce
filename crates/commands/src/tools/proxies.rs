//! Proxies and optimised media.
use super::*;
use pn_engine::proxies as px;

pub(super) const OPS: &[&str] = &["generate", "attach", "remove", "status", "relink", "mode", "optimize", "clear", "auto", "watch"];
pub(super) const DESC: &str = "Lighter copies for playback; renders take the originals unless their job says otherwise. op=generate(ids, height=1080, codec=prores422_proxy|hevc10, only_hard, overwrite?) renders proxies that keep the camera's code values, in the background (they wait while somebody plays), and returns jobs; they attach when finished (call status). only_hard: just what this Mac has trouble with (no hardware decoder, 8K, long-GOP 4:2:2 and AV1). Copies that cameras put beside their files (DJI LRF, GoPro LRV, Sony SUB/…S03, Canon _Proxy, a Proxy folder) attach by themselves at import when they hold the same frames ; attach(ids:[one], path) checks that it does ; remove(ids) detaches ; relink(folder, ids?) finds proxies by name again ; status(ids?) attaches what was finished and lists each item: ready, missing, wrong (why), none (and why one would help) ; mode(prefer: proxy|original) switches this session ; optimize(ids) renders full-size ProRes copies into the cache, used by playback only and found again by content ; clear(ids?) removes optimised media ; auto(on) renders and attaches proxies by itself for media that is hard to play ; watch(folder, on=true) renders them of what comes into a folder that is watched (media_import watch).";
pub(super) fn schema() -> Value {
    obj(
        json!({"ids": strs("media ids (default: all video without proxy)"), "height": int("Proxy height."), "codec": en(&["prores422_proxy", "prores422_lt", "hevc10", "h264"], "Codec."), "path": st("Proxy file."), "folder": st("Folder to look in."), "prefer": en(&["proxy", "original"], "What is shown in this session."), "only_hard": boolean("Only media that is hard to play."), "on": boolean("Automatic proxies; watch: of what comes."), "overwrite": boolean("generate: replace files of the proxies' names in the project's folder for them.")}),
    )
}
/// Proxies that are being rendered: what each becomes when it is done. By project: numbers of media mean nothing in another one.
struct Pending {
    /// The application that started it (`App::session`): another application in the process, with a copy of the project perhaps, gives its jobs
    /// the same numbers and has nothing to do with it.
    app: u64,
    project: String,
    job: Id,
    media: Id,
}
static PENDING: std::sync::Mutex<Vec<Pending>> = std::sync::Mutex::new(vec![]);
fn pending() -> std::sync::MutexGuard<'static, Vec<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}
fn hard(app: &App, m: &MediaItem) -> Option<px::Hard> {
    let v = m.info.video.first()?;
    // asking the decoder costs an open file: only where the numbers leave it open
    let known = px::hard(v, None);
    known.or_else(|| px::hard(v, app.engine.frames.source(&m.path, 0).ok().map(|s| s.is_hardware())))
}
fn moving(m: &MediaItem) -> bool {
    m.info.has_video() && !m.info.is_still()
}
pub(super) fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let ids: Vec<Id> = a.ids("ids", "media")?;
    crate::there::media(&p, &ids)?;
    let items = |of: &dyn Fn(&MediaItem) -> bool| -> Result<Vec<Arc<MediaItem>>> {
        match ids.is_empty() {
            true => Ok(p.media.values().filter(|m| of(m)).cloned().collect()),
            false => ids.iter().map(|i| p.media.get(i).cloned().with_context(|| format!("no media:{i}"))).collect(),
        }
    };
    match a.op() {
        "generate" => {
            let only = a.bool("only_hard") == Some(true);
            let mut v = items(&|m| moving(m) && m.proxy().is_empty())?;
            if only {
                v.retain(|m| moving(m) && hard(app, m).is_some())
            }
            ensure!(!v.is_empty(), "{}", if only { "nothing is hard to play on this Mac" } else { "no media without proxies" });
            let codec = serde_json::from_value(json!(a.str("codec").unwrap_or("prores422_proxy")))?;
            let (high, over) = (a.u32("height").unwrap_or(1080), a.bool("overwrite") == Some(true));
            // all of them or none; a folder of the project's holds files of the person too
            for f in v.iter().filter_map(|m| px::target(&p, m, high).ok()).filter(|f| f.parent().is_some_and(|d| pn_model::guard::reserved(d).is_none())) {
                crate::files::allowed(app, &f, over)?
            }
            let mut jobs = vec![];
            for m in v {
                let (job, path) = px::generate(&app.engine.exporter, &p, &m, codec, high, over)?;
                let h = high.min(m.info.video.first().map_or(0, |v| v.height)) & !1;
                if h < high && a.get("height").is_some() {
                    crate::value::warn(format!("{}: the proxy is {h} pixels high, not {high}: it is not made larger than its media", mid(m.id)))
                }
                jobs.push(json!({"media": mid(m.id), "job": format!("job:{job}"), "path": path}));
                pending().push(Pending { app: app.session, project: p.uuid.clone(), job, media: m.id });
            }
            app.engine.background.poke();
            Ok(json!({"jobs": jobs, "note": "call media_proxy(op=status) when done to attach"}).into())
        }
        "optimize" => {
            let v = items(&|m| moving(m) && hard(app, m).is_some() && !m.info.video.iter().any(|v| v.alpha))?;
            px::look(&p);
            ensure!(!v.is_empty(), "nothing is hard to play on this Mac; name media to optimise it all the same");
            let mut jobs = vec![];
            for m in v {
                // one of a file that has changed since is none
                if px::optimised_file(&m).is_file() && pn_render::optimised::of(m.info.fingerprint).is_some() {
                    continue;
                }
                let (job, path) = px::optimise(&app.engine.exporter, &p, &m)?;
                jobs.push(json!({"media": mid(m.id), "job": format!("job:{job}"), "path": path}));
            }
            app.engine.background.poke();
            Ok(json!({"jobs": jobs, "note": "playback uses it as soon as it is done"}).into())
        }
        "clear" => {
            let v = if ids.is_empty() { vec![] } else { items(&|_| true)? };
            let (n, bytes) = px::clear_optimised(&v.iter().map(|m| &**m).collect::<Vec<_>>());
            px::look(&p);
            app.engine.playback.invalidate();
            Ok(json!({"removed": n, "bytes": bytes}).into())
        }
        "attach" => {
            ensure!(ids.len() == 1, "attach needs exactly one media id");
            let path = abs_path(a.need("path")?);
            let m = p.media.get(&ids[0]).with_context(|| format!("no media:{}", ids[0]))?;
            px::check(m, &path)?;
            let (_, o) = app.mutate(a, "Attach proxy", |p| {
                p.media_mut(ids[0])?.proxy_path = path.to_string_lossy().into_owned();
                Ok(())
            })?;
            // (a person sees both)
            Ok(with(o, json!({"compared": "length, rate, shape and sound, as far as both say them; not the pictures: frame_compare looks at those"})).into())
        }
        "relink" => {
            let folder = abs_path(a.need("folder")?);
            ensure!(folder.is_dir(), "{} is not a folder", folder.display());
            let found = px::find(&p, &ids, &folder);
            ensure!(!found.is_empty(), "no proxies of this project's media in {}", folder.display());
            let (_, o) = app.mutate(a, "Attach proxies", |p| {
                for (id, f) in &found {
                    p.media_mut(*id)?.proxy_path = f.to_string_lossy().into_owned()
                }
                Ok(())
            })?;
            Ok(with(o, json!({"attached": found.iter().map(|f| json!({"media": mid(f.0), "path": f.1})).collect::<Vec<_>>()})).into())
        }
        "remove" => {
            ensure!(!ids.is_empty(), "'ids' is required (media:7, ...)");
            let (_, o) = app.mutate(a, "Detach proxy", |p| {
                for i in &ids {
                    p.media_mut(*i)?.proxy_path.clear()
                }
                Ok(())
            })?;
            Ok(o.into())
        }
        "mode" => {
            let on = match a.need("prefer")? {
                "proxy" => true,
                "original" => false,
                o => bail!("prefer is proxy or original, not '{o}'"),
            };
            let ui = app.ui.read().clone();
            match ui {
                // the switch of the interface is the one that counts
                Some(u) => {
                    let now = u.control("state", &json!({}))?["toggles"]["proxy"].as_bool();
                    if now != Some(on) {
                        u.control("command", &json!({"id": "toggle.proxy"}))?;
                    }
                }
                None => {
                    for pb in [&app.engine.playback, &app.engine.source] {
                        pb.set_view(pn_engine::playback::ViewSettings { proxy: on, ..pb.view() })
                    }
                }
            }
            Ok(json!({"prefer": if on { "proxy" } else { "original" }}).into())
        }
        "auto" => {
            let on = a.bool("on").context("auto needs 'on'")?;
            app.engine.cache.set(|s| {
                s.auto_proxies = on;
                Ok(())
            })?;
            Ok(json!({"auto": on}).into())
        }
        "watch" => {
            let path = abs_path(a.need("folder")?);
            let on = a.bool("on").unwrap_or(true);
            ensure!(app.engine.watched.folders().iter().any(|f| f.path == path), "{} is not watched: media_import watch watches it", path.display());
            if a.bool("dry_run") != Some(true) {
                app.engine.watched.proxies(&path, on);
            }
            Ok(json!({"watched": app.engine.watched.folders().iter().map(|f| json!({"path": f.path, "bin": f.bin, "proxy": f.proxy})).collect::<Vec<_>>()}).into())
        }
        _ => status(app, a, &p, &ids),
    }
}
fn status(app: &App, a: &Args, p: &ProjectRef, ids: &[Id]) -> Result<Out> {
    let ex = &app.engine.exporter;
    // rendered since, also in an earlier session
    let mut failed = vec![];
    let mut list = std::mem::take(&mut *pending());
    list.retain(|x| {
        if x.app != app.session || x.project != p.uuid {
            return true;
        }
        match ex.status(x.job) {
            Some(s) if s.live() => return true,
            Some(s) if s.state != JobState::Done => failed.push(json!({"media": mid(x.media), "error": s.error})),
            _ => {}
        }
        false
    });
    pending().extend(list);
    let found = px::made(p, ex);
    if !found.is_empty() {
        app.mutate(a, "Attach proxies", |p| {
            for (id, f) in &found {
                p.media_mut(*id)?.proxy_path = f.clone()
            }
            Ok(())
        })?;
    }
    px::look(p);
    let p = app.project();
    let making = |m: &MediaItem| pending().iter().any(|x| x.app == app.session && x.media == m.id && x.project == p.uuid);
    let items: Vec<Value> = p
        .media
        .values()
        .filter(|m| moving(m) && (ids.is_empty() || ids.contains(&m.id)))
        .map(|m| {
            let mut v = serde_json::to_value(px::state(m)).unwrap_or_default();
            v["media"] = json!(mid(m.id));
            v["name"] = json!(m.name);
            if v["state"] == "none" {
                if making(m) {
                    v["state"] = json!("rendering")
                } else if let Some(h) = m.info.video.first().and_then(|v| px::hard(v, None)) {
                    v["would_help"] = json!(h)
                }
            }
            if pn_render::optimised::of(m.info.fingerprint).is_some() {
                v["optimised"] = json!(true)
            }
            v
        })
        .collect();
    let ready: Vec<Value> =
        p.media.values().filter(|m| !m.proxy_path.is_empty()).map(|m| json!({"media": mid(m.id), "path": m.proxy_path})).collect();
    let mut o = json!({"attached_now": found.iter().map(|f| mid(f.0)).collect::<Vec<_>>(), "proxies": ready, "items": items});
    if !failed.is_empty() {
        o["failed"] = json!(failed)
    }
    Ok(o.into())
}
