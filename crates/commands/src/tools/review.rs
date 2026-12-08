//! Comments on a timeline: notes with drawings and answers, to and from files, as markers, and the review page.
use super::*;
use pn_engine::export::ExportSettings;
use pn_interchange::review::{self, Movie, Page, Version};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "review", title: "Comments and review", zh: "批注与评审", core: false, ro: false, destr: true, idem: false, ops: &["add", "reply", "resolve", "set", "remove", "list", "export", "import", "to_markers", "from_markers", "publish", "collect", "sync"],
            desc: "Comments on moments of a timeline. op=add(at, text, author?, dur?, shapes?: [{kind: stroke|line|arrow|rectangle|ellipse, points: [[x, y], ...] 0..1 of the picture, color, width}]) ; reply(id, text, author?) ; resolve(id, on=true) ; set(id, text?, at?, dur?, shapes?) ; remove(id) ; list(status?: open|resolved, author?, text?) ; export(path .json) and import(path): comments that are there are brought up to date, answers added, nothing is taken away ; to_markers(ids?), from_markers(color?) ; sync(folder, movie?, markers?) with people who see a folder: the movie goes there as the newest version, comments, answers and what is settled go both ways; sync(service, movie?, markers?, title?, about?) the same with a hosted service: by hand (frameio|dropbox_replay|vimeo): the movie, title, text and cover for its page, which the person opens; what people wrote there comes back with import(path: the list of comments that it lets one download, .csv) ; publish(path .html, movie?: files that are rendered already, newest first; embed=true; password?: only who knows it sees what is in the page) one page that works offline, shows the cut, takes comments with drawings and gives them back as a file; nothing is uploaded; without movie the timeline is rendered small first (height=720) ; collect(path, password?) takes the file from a page, or the page itself, back. Times in frames of the timeline.",
            schema: || obj(json!({"id": st("Comment id."), "ids": strs("Comment ids."), "at": time_s(), "dur": dur_s("Length."), "text": st("Text."), "author": st("Who."), "shapes": objs("Drawings."), "on": boolean("Resolved or open again."), "status": en(&["open", "resolved"], "Which."), "path": st("File."), "movie": strs("Rendered movies, newest first."), "folder": st("sync: a folder that others see."), "service": st("sync: frameio, dropbox_replay, vimeo: its page, by hand."), "markers": boolean("sync: comments become markers as well."), "embed": boolean("Movies inside the page (default true), else beside it."), "height": int("Height of the movie that is rendered (default 720)."), "title": st("Title of the page."), "about": st("Line below it."), "language": en(&["zh", "en"], "Language of the page."), "password": secret("Of the page; kept nowhere."), "color": st("Marker colour."), "overwrite": boolean("Replace an existing file."), "timeline": tl_s()})), run }.into(),
    ]
}
pub(super) fn shapes(a: &Args) -> Result<Option<Vec<Drawing>>> {
    let Some(v) = a.get("shapes") else { return Ok(None) };
    let s: Vec<Drawing> = serde_json::from_value(v.clone()).map_err(|e| anyhow!("shapes cannot be read: {e}; e.g. [{{\"kind\": \"arrow\", \"points\": [[0.1, 0.1], [0.5, 0.5]]}}]"))?;
    if let Some(e) = s.iter().find_map(Drawing::problem) {
        bail!("{e}");
    }
    Ok(Some(s))
}
fn words(s: &str) -> Result<String> {
    let t = s.trim();
    ensure!(t.chars().count() <= 20_000, "the text is too long");
    Ok(t.to_string())
}
fn length(a: &Args, s: &Sequence) -> Result<Option<Time>> {
    let d = a.dur("dur", s.rate)?;
    ensure!(d.is_none_or(|d| d.0 >= 0), "'dur': a comment cannot be shorter than nothing");
    Ok(d)
}
fn uid(a: &Args) -> Result<String> {
    Ok(a.need("id")?.trim_start_matches("comment:").to_string())
}
fn find<'a>(s: &'a mut Sequence, id: &str) -> Result<&'a mut Comment> {
    let all = s.comments.len();
    s.comments.iter_mut().find(|c| c.uid == id).with_context(|| format!("no comment '{id}'; the timeline has {all} (review op=list)"))
}
fn shown(s: &Sequence, c: &Comment) -> Value {
    let f = s.rate.to_frame(c.t);
    let mut o = json!({"id": format!("comment:{}", c.uid), "frame": f, "at": s.rate.timecode(f + s.rate.to_frame_round(s.start_tc), s.drop_frame), "text": c.text, "resolved": c.resolved});
    for (k, v) in [("author", json!(c.author)), ("resolved_by", json!(c.resolved_by)), ("shapes", json!(c.shapes)), ("replies", json!(c.replies)), ("at_unix", json!(c.at)), ("frames", json!(s.rate.to_frame_round(c.dur)))] {
        if v != json!("") && v != json!([]) && v != json!(0) {
            o[k] = v;
        }
    }
    o
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let s = app.seq(a)?;
    let now = crate::versions::unix_now();
    let author = || a.str("author").map(str::to_string).unwrap_or_else(|| if c.actor.starts_with("agent:") { c.actor[6..].to_string() } else { String::new() });
    let edit = |label: &str, f: &mut dyn FnMut(&mut Sequence) -> Result<()>| app.mutate(a, label, |p| f(p.seq_mut(s.id)?)).map(|x| x.1);
    Ok(match a.op() {
        "add" => {
            let t = s.rate.snap_down(a.need_time("at", app, &s)?);
            let last = (s.duration() - s.rate.frame_dur()).max(Time::ZERO);
            ensure!(t.0 >= 0 && t <= last, "{} is not on the timeline '{}' (it ends at {})", tc(&s, t), s.name, tc(&s, s.duration()));
            let sh = shapes(a)?.unwrap_or_default();
            let text = words(a.str("text").unwrap_or(""))?;
            ensure!(!text.is_empty() || !sh.is_empty(), "a comment needs text or a drawing");
            let n = Comment { uid: pn_model::new_uuid()[..12].into(), t, dur: length(a, &s)?.unwrap_or_default(), author: author(), at: now, text, shapes: sh, ..Default::default() };
            let (id, info) = (n.uid.clone(), edit("Comment", &mut |s| {
                s.comments.push(n.clone());
                s.comments.sort_by(|a, b| (a.t, a.at, &a.uid).cmp(&(b.t, b.at, &b.uid)));
                Ok(())
            })?);
            with(info, json!({"id": format!("comment:{id}")}))
        }
        "reply" => {
            let (id, text) = (uid(a)?, words(a.need("text")?)?);
            ensure!(!text.is_empty(), "an answer needs text");
            let r = Reply { uid: pn_model::new_uuid()[..12].into(), author: author(), at: now, text };
            edit("Answer", &mut |s| {
                find(s, &id)?.replies.push(r.clone());
                Ok(())
            })?
        }
        "resolve" => {
            let (id, on, who) = (uid(a)?, a.bool("on").unwrap_or(true), author());
            edit(if on { "Resolve comment" } else { "Open comment again" }, &mut |s| {
                let x = find(s, &id)?;
                (x.resolved, x.resolved_by) = (on, if on { who.clone() } else { String::new() });
                Ok(())
            })?
        }
        "set" => {
            let id = uid(a)?;
            let (text, at, dur, sh) = (a.str("text").map(words).transpose()?, a.time("at", app, &s)?, length(a, &s)?, shapes(a)?);
            if let Some(t) = at {
                ensure!(t.0 >= 0 && t < s.duration(), "{} is not on the timeline '{}' (it ends at {})", tc(&s, t), s.name, tc(&s, s.duration()));
            }
            edit("Change comment", &mut |s| {
                let r = s.rate;
                let x = find(s, &id)?;
                if let Some(t) = &text {
                    x.text = t.clone()
                }
                if let Some(t) = at {
                    x.t = r.snap_down(t)
                }
                if let Some(d) = dur {
                    x.dur = d.max(Time::ZERO)
                }
                if let Some(sh) = &sh {
                    x.shapes = sh.clone()
                }
                ensure!(!x.text.is_empty() || !x.shapes.is_empty(), "a comment needs text or a drawing");
                Ok(())
            })?
        }
        "remove" => {
            let id = uid(a)?;
            edit("Remove comment", &mut |s| {
                find(s, &id)?;
                s.comments.retain(|c| c.uid != id);
                Ok(())
            })?
        }
        "list" => {
            let t = a.str("text").unwrap_or("").to_lowercase();
            let who = a.str("author").unwrap_or("").to_lowercase();
            let v: Vec<Value> = s
                .comments
                .iter()
                .filter(|c| a.str("status").is_none_or(|x| (x == "resolved") == c.resolved))
                .filter(|c| c.author.to_lowercase().contains(&who))
                .filter(|c| t.is_empty() || c.text.to_lowercase().contains(&t) || c.replies.iter().any(|r| r.text.to_lowercase().contains(&t)))
                .map(|c| shown(&s, c))
                .collect();
            json!({"count": v.len(), "open": s.comments.iter().filter(|c| !c.resolved).count(), "comments": v})
        }
        "export" => {
            let path = crate::files::target(a, crate::files::JSON)?;
            crate::files::put(app, a, &path, &review::write(&s)?)?;
            json!({"path": path, "comments": s.comments.len()})
        }
        "import" | "collect" => {
            let path = abs_path(a.need("path")?);
            let b = pn_base::bounded::read(&path, 4 << 30).map_err(|e| anyhow!("{}: {}", path.display(), pn_engine::walk::why(&e)))?;
            let mut m = review::Merged::default();
            let info = edit("Take comments", &mut |s| {
                m = review::read_with(&b, s, a.str("password").unwrap_or("")).with_context(|| format!("cannot read {}", path.display()))?;
                Ok(())
            })?;
            with(info, json!({"added": m.added.iter().map(|i| format!("comment:{i}")).collect::<Vec<_>>(), "changed": m.changed.iter().map(|i| format!("comment:{i}")).collect::<Vec<_>>(), "unchanged": m.unchanged, "notes": m.notes}))
        }
        "to_markers" => {
            let ids: Vec<String> = a.strings("ids").iter().map(|i| i.trim_start_matches("comment:").to_string()).collect();
            if let Some(i) = ids.iter().find(|i| !s.comments.iter().any(|c| c.uid == **i)) {
                bail!("no comment '{i}'; the timeline has {} (review op=list)", s.comments.len())
            }
            let pick: Vec<String> = s.comments.iter().filter(|c| ids.is_empty() || ids.contains(&c.uid)).map(|c| c.uid.clone()).collect();
            ensure!(!pick.is_empty(), "no comments");
            let (n, info) = app.mutate(a, "Comments to markers", |p| to_markers(p, s.id, &pick))?;
            with(info, json!({"markers": n}))
        }
        "from_markers" => {
            let color: Option<LabelColor> = a.str("color").map(|c| serde_json::from_value(json!(c)).ok().with_context(|| format!("'{c}' is no marker colour"))).transpose()?;
            let pick: Vec<Marker> = s.markers.iter().filter(|m| color.is_none_or(|c| m.color == c)).cloned().collect();
            ensure!(!pick.is_empty(), "no markers");
            let who = author();
            edit("Markers to comments", &mut |s| {
                for m in &pick {
                    let text = [m.name.as_str(), m.note.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("\n");
                    let text = if text.is_empty() { "•".to_string() } else { text };
                    if !s.comments.iter().any(|c| c.t == m.t && c.text == text) {
                        s.comments.push(Comment { uid: pn_model::new_uuid()[..12].into(), t: m.t, dur: m.dur, author: who.clone(), at: now, text, ..Default::default() });
                    }
                }
                s.comments.sort_by(|a, b| (a.t, a.at, &a.uid).cmp(&(b.t, b.at, &b.uid)));
                Ok(())
            })?
        }
        "sync" => sync(app, c, a, &s)?,
        _ => publish(app, c, a, &s)?,
    }
    .into())
}
/// Markers of comments: one for each, which follows its words, answers and status (green when it is settled, orange while it is open); one that was made before
/// it was linked is found by its time and words. How many were made.
fn to_markers(p: &mut Project, seq: Id, pick: &[String]) -> Result<usize> {
    let all: Vec<Comment> = p.seq(seq).context("the timeline is gone")?.comments.iter().filter(|c| pick.contains(&c.uid)).cloned().collect();
    let mut new = 0;
    for c in &all {
        let mut note = c.text.clone();
        for r in &c.replies {
            note += &format!("\n{}: {}", r.author, r.text);
        }
        let (name, color) = (c.author.clone(), if c.resolved { LabelColor::Green } else { LabelColor::Orange });
        let id = p.new_id();
        let q = p.seq_mut(seq)?;
        let was = q.markers.iter().position(|m| m.comment == c.uid).or_else(|| q.markers.iter().position(|m| m.comment.is_empty() && m.t == c.t && (m.note == note || m.note == c.text) && m.name == name));
        match was {
            Some(i) => {
                let m = &mut q.markers[i];
                (m.t, m.dur, m.name, m.note, m.color, m.comment) = (c.t, c.dur, name, note, color, c.uid.clone())
            }
            None => {
                q.markers.push(Marker { id, t: c.t, dur: c.dur, name, note, color, comment: c.uid.clone(), ..Default::default() });
                new += 1
            }
        }
        q.markers.sort_by_key(|m| m.t);
    }
    Ok(new)
}
/// What was written there, as it is to be taken over here: of what only this side has changed since both were the same, this side's stays. Where both have changed the words,
/// those of this side stand, and the others come as an answer: nothing is lost. Where nobody knows how they were, what one side has settled is settled.
fn as_meant(base: Option<&[u8]>, mine: &[u8], theirs: &[u8]) -> Result<Vec<u8>> {
    let read = |b: &[u8]| serde_json::from_slice::<Value>(b).map_err(|_| anyhow!("what lies there are no comments of a review"));
    let (base, mine, mut theirs) = (base.map(read).transpose()?, read(mine)?, read(theirs)?);
    fn of<'a>(s: &'a Value, id: &Value) -> Option<&'a Value> {
        s["comments"].as_array()?.iter().find(|c| c["id"] == *id)
    }
    for t in theirs["comments"].as_array_mut().into_iter().flatten() {
        let Some(o) = of(&mine, &t["id"]) else { continue };
        let b = base.as_ref().and_then(|b| of(b, &t["id"]));
        for k in ["resolved", "text", "shapes"] {
            let was = b.map(|b| &b[k]);
            if o[k] == t[k] || was == Some(&o[k]) {
                continue;
            }
            let both = was != Some(&t[k]);
            if k == "text" && both {
                let id = format!("{:012x}", hash64(t[k].to_string().as_bytes(), 3) & 0xffff_ffff_ffff);
                let said = json!({"uid": id, "author": t["author"], "at": t["at"], "text": t[k]});
                match t["replies"].as_array_mut() {
                    Some(r) if r.iter().all(|x| x["uid"] != said["uid"]) => r.push(said),
                    Some(_) => {}
                    None => t["replies"] = json!([said]),
                }
            }
            // (without a common state: settled is settled)
            if k == "resolved" && both && t[k] == true {
                continue;
            }
            // (what is as it usually is is not written)
            for k in [k].into_iter().chain((k == "resolved").then_some("resolved_by")) {
                match (o.get(k), t.as_object_mut()) {
                    (Some(x), Some(m)) => _ = m.insert(k.into(), x.clone()),
                    (None, Some(m)) => _ = m.remove(k),
                    _ => {}
                }
            }
        }
    }
    Ok(serde_json::to_vec_pretty(&theirs)?)
}
/// The newest version goes to where people look at it, comments, answers and what is settled go both ways: a folder that they see, a provider that hands it to a service, or
/// the page of one, by the person's own hand.
fn sync(app: &App, c: &Ctx, a: &Args, s: &SequenceRef) -> Result<Value> {
    use crate::review_service::Folder;
    match (a.str("folder"), a.str("service")) {
        (Some(f), None) => {
            let svc = Folder(abs_path(f));
            let key = svc.0.display().to_string();
            sync_with(app, c, a, s, &svc, &key)
        }
        (None, Some(id)) => match provider(id)? {
            Some(p) => {
                super::generate::by_whom(app, c, "hands a film out")?;
                let key = format!("provider {}", p.manifest.id);
                let about = json!({"timeline": {"name": s.name, "uid": format!("{}-{}", app.project().uuid, s.id), "rate": [s.rate.num, s.rate.den], "frames": s.rate.to_frame_round(s.duration())}, "title": a.str("title").unwrap_or(&s.name), "text": a.str("about").unwrap_or("")});
                sync_with(app, c, a, s, &crate::providers::Program { p, c, about }, &key)
            }
            None => by_page(app, a, s, id),
        },
        (Some(_), Some(_)) => bail!("folder or service, not both"),
        _ => bail!("folder: one that others see; or service: {}", pn_engine::looks::REVIEWS.join(", ")),
    }
}
/// A provider of this Mac that hands films to a service; None: it is the name of a service whose page the person opens.
fn provider(id: &str) -> Result<Option<crate::providers::Provider>> {
    if crate::doors::held(crate::doors::Door::Providers) {
        ensure!(pn_engine::looks::REVIEWS.contains(&id), "service: there is no '{}'; {}, or folder: one that others see. Nothing was done", plain::line(id), pn_engine::looks::REVIEWS.join(", "));
        return Ok(None);
    }
    let there = crate::providers::list()?.iter().any(|k| k.id == id);
    if !there && pn_engine::looks::REVIEWS.contains(&id) {
        return Ok(None);
    }
    crate::providers::for_kind("review", Some(id)).map(Some).map_err(|e| anyhow!("{e:#}. Without a provider: service={} (by its page), or folder", pn_engine::looks::REVIEWS.join(" or ")))
}
fn asked(p: &crate::providers::Provider, a: &Args) -> crate::providers::Asked {
    let m = &p.manifest;
    let movie = a.strings("movie").first().map(|m| abs_path(m));
    let size = movie.as_ref().and_then(|m| std::fs::metadata(m).ok()).map(|m| format!(" ({})", pn_engine::ingest::size(m.len()))).unwrap_or_default();
    // (which of those that have its name; and the words that go along, all of them)
    let movie = movie.map(|m| format!("{}{size}", plain::line(&with_tilde(&m.to_string_lossy())))).unwrap_or_default();
    let words = [a.str("title"), a.str("about")].into_iter().flatten().map(|t| plain::line(t.trim())).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" / ");
    crate::providers::Asked { id: m.id.clone(), name: m.called(), to: plain::name(&m.to, 100), kind: "review".into(), cost: crate::providers::cost_text(&crate::providers::cost(p, "review", 0.0)), movie, words, ..Default::default() }
}
/// What has to be asked before a call of an agent runs (`rights`).
pub(crate) fn asks(a: &Value) -> Option<crate::providers::Asked> {
    let a = Args::new(a.clone()).ok()?;
    // (what it may spend in a day says nothing about a film that leaves this Mac: every time)
    let p = provider(a.str("service")?).ok()??;
    Some(asked(&p, &a))
}
/// Everything that the page of a service asks for. Nothing is sent: the person opens the page and chooses the movie there.
fn by_page(app: &App, a: &Args, s: &SequenceRef, id: &str) -> Result<Value> {
    let movies = a.strings("movie");
    ensure!(movies.len() == 1, "movie: the version that people are to look at, rendered already (render op=add, preset=h264_1080)");
    let h = super::deliver::in_hand(app, a, None, Some(&movies[0]), id, Some(a.str("title").unwrap_or(&s.name)), a.str("about"))?;
    let presets: Vec<&str> = pn_engine::export::PRESETS.iter().filter(|p| p.id.starts_with(h.service.preset)).map(|p| p.id).collect();
    Ok(json!({"service": h.service.name, "movie": h.movie, "title": h.title, "text": h.text, "cover": h.cover, "page": h.service.page.url(), "presets": presets, "sent": false, "open": s.comments.iter().filter(|c| !c.resolved).count(),
        "note": format!("nothing was sent. The person opens the page of {} (Deliver page, the job, Upload), signed in with their own account, and chooses the movie there. What people write there comes back with review(op=import, path=the list of comments that it lets one download)", h.service.name)}))
}
/// The comments of both are one set: what each side wrote is there, once. `key`: what the service is known by.
fn sync_with(app: &App, c: &Ctx, a: &Args, s: &SequenceRef, svc: &dyn crate::review_service::Service, key: &str) -> Result<Value> {
    use crate::review_service::asked;
    let wait = |d: Duration| {
        let t = std::time::Instant::now();
        while t.elapsed() < d && !(c.cancelled)() {
            std::thread::sleep(Duration::from_millis(50))
        }
        !(c.cancelled)()
    };
    let movies = a.strings("movie");
    ensure!(movies.len() < 2, "movie: one version at a time");
    movies.iter().try_for_each(|m| a_movie(&abs_path(m)))?;
    let version = movies.first().map(|m| asked(svc, "put the version there", &wait, &|| svc.put(&abs_path(m)))).transpose()?;
    let there = asked(svc, "take the comments", &wait, &|| svc.take())?;
    // how both were when they were last the same
    let kept = support_dir().join("Reviews").join(format!("{:016x}.json", hash64(format!("{key} {} {}", app.project().uuid, s.id).as_bytes(), 7)));
    let base = pn_base::bounded::read(&kept, 64 << 20).ok();
    let mut m = review::Merged::default();
    let mut info = json!({});
    // (one step of the history: comments that came, and their markers)
    let marked = a.bool("markers") == Some(true);
    let mut markers = 0;
    if there.is_some() || marked && !s.comments.is_empty() {
        info = app.mutate(a, "Sync comments", |p| {
            if let Some(b) = &there {
                let q = p.seq_mut(s.id)?;
                m = review::read(&as_meant(base.as_deref(), &review::write(q)?, b)?, q)?;
            }
            if marked {
                let all: Vec<String> = p.seq(s.id).context("the timeline is gone")?.comments.iter().map(|c| c.uid.clone()).collect();
                markers = to_markers(p, s.id, &all)?
            }
            Ok(())
        })?.1
    }
    let now = app.project().seq(s.id).cloned().context("the timeline is gone")?;
    let mine = review::write(&now)?;
    if there.as_ref() != Some(&mine) && !now.comments.is_empty() {
        asked(svc, "send the comments", &wait, &|| svc.give(&mine))?
    }
    if base.as_ref() != Some(&mine) {
        std::fs::create_dir_all(kept.parent().context("no folder")?)?;
        write_atomic(&kept, &mine)?
    }
    let mut o = with(info, json!({"service": svc.name(), "added": m.added.len(), "changed": m.changed.len(), "comments": now.comments.len(), "open": now.comments.iter().filter(|c| !c.resolved).count()}));
    if let Some(v) = version {
        o["version"] = json!(v)
    }
    if marked && !now.comments.is_empty() {
        o["markers"] = json!(markers)
    }
    Ok(o)
}
/// What goes to others as a version of the film is a movie, by its name; a link, which may lead anywhere (whoever else writes into a shared folder puts one there), by what is in it.
fn a_movie(f: &Path) -> Result<()> {
    let named = pn_engine::import::VIDEO_EXT.contains(&file_ext(&f.to_string_lossy()).as_str());
    let plain = std::fs::symlink_metadata(f).is_ok_and(|m| !m.is_symlink());
    ensure!(named && (plain || pn_engine::carry::looked::at(pn_engine::carry::looked::Is::Movie, f).is_ok()), "{} is no movie: what people are to look at is one. Nothing was sent", f.display());
    Ok(())
}
/// What browsers play.
fn kind_of(p: &Path) -> Result<&'static str> {
    Ok(match file_ext(&p.to_string_lossy()).as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        x => bail!("a browser does not play '.{x}'; use .mp4"),
    })
}
/// The movie that was made for a page: gone when it is inside of it or nothing came of it. That file, whatever is called as it was to be called.
struct Made(Option<PathBuf>);
impl Drop for Made {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            output::unmake(&f);
        }
    }
}
fn publish(app: &App, c: &Ctx, a: &Args, s: &SequenceRef) -> Result<Value> {
    let path = crate::files::target(a, crate::files::HTML)?;
    let mut movies: Vec<PathBuf> = a.strings("movie").iter().map(|m| abs_path(m)).collect();
    for m in &movies {
        ensure!(m.is_file(), "{} is not there", m.display());
        kind_of(m)?;
        a_movie(m)?;
    }
    let dir = path.parent().context("no folder")?.to_path_buf();
    ensure!(dir.is_dir(), "cannot write {}: there is no folder {}; make it first (project_manager op=folder, to = the folder it goes into, name)", path.display(), dir.display());
    let embed = a.bool("embed").unwrap_or(true);
    let password = a.str("password").unwrap_or("");
    ensure!(a.get("password").is_none() || !password.is_empty(), "password: a password has at least one character");
    ensure!(embed || password.is_empty(), "embed: a movie beside the page is seen without its password; leave embed out");
    let mut rendered = Made(None);
    if movies.is_empty() {
        ensure!(s.duration().0 > 0, "the timeline is empty");
        let to = pn_engine::job::free_path(&dir.join(format!("{}.mp4", file_stem(&path.to_string_lossy()))));
        let to = render(app, c, s, &to, a.u32("height").unwrap_or(720))?;
        movies.push(to.clone());
        rendered.0 = Some(to);
    }
    let total: u64 = movies.iter().filter_map(|m| std::fs::metadata(m).ok()).map(|m| m.len()).sum();
    ensure!(!embed || total <= 1 << 30, "the movies have {}; more than 1 GB does not fit into a page: embed=false puts them beside it", pn_engine::ingest::size(total));
    let mut versions = vec![];
    let mut beside = vec![];
    for m in &movies {
        let name = file_stem(&m.to_string_lossy()).to_string();
        let movie = if embed {
            Movie::Inside(kind_of(m)?, pn_base::bounded::read(m, 1 << 30).with_context(|| format!("cannot read {}", m.display()))?)
        } else {
            let file = m.file_name().context("no name")?;
            let there = dir.join(file);
            if there != *m {
                let w = pn_engine::carry::package::Watch { progress: c.progress, cancelled: c.cancelled };
                let x = std::fs::metadata(m)?;
                if !there.exists() {
                    crate::files::allowed(app, &there, false)?;
                    pn_engine::carry::folder::copy_file(m, &there, (x.len(), x.modified()?), true, &mut vec![0; 4 << 20], &w, &mut |_| {})?;
                    beside.push(there.clone());
                }
                ensure!(std::fs::metadata(&there)?.len() == x.len(), "{} is there already and is another file", there.display());
            }
            Movie::Beside(file.to_string_lossy().into_owned())
        };
        versions.push(Version { name, movie });
    }
    let poster = index::picture(app, s, Time::ZERO, 640).ok();
    let r = review::page(s, &Page { title: a.str("title").unwrap_or(&s.name), about: a.str("about").unwrap_or(""), zh: a.str("language") == Some("zh"), versions, poster, password })?;
    crate::files::put(app, a, &path, &r)?;
    if !embed {
        rendered.0 = None
    }
    Ok(json!({"path": path, "bytes": r.len(), "comments": s.comments.len(), "versions": movies.len(), "beside": if embed { vec![] } else { movies.clone() }, "password": !password.is_empty(), "note": "open it in a browser; the comments made there come back with review(op=collect)"}))
}
/// A small movie of the timeline, waited for; the name that it got (what came to its place meanwhile stays).
fn render(app: &App, c: &Ctx, s: &SequenceRef, to: &Path, height: u32) -> Result<PathBuf> {
    let h = height.clamp(180, 2160).min(s.height) & !1;
    let w = (s.width as u64 * h as u64 / s.height.max(1) as u64) as u32 & !1;
    let set = ExportSettings { codec: serde_json::from_value(json!("h264"))?, width: w.max(16), height: h.max(16), audio: pn_media::AudioCodec::Aac, quality: 0.5, ..Default::default() };
    let job = app.engine.exporter.add_snapshot(app.project(), s.clone(), to, set, false)?;
    loop {
        let st = app.engine.exporter.wait(job, Duration::from_millis(250)).context("the render is gone")?;
        (c.progress)(st.progress as f64, "render");
        if !st.live() {
            ensure!(st.state == JobState::Done, "the movie for the page could not be rendered: {}", st.error);
            return Ok(st.path.into());
        }
        if (c.cancelled)() {
            app.engine.exporter.cancel(job);
            // (it may have been ready)
            drop(Made(app.engine.exporter.wait(job, Duration::from_secs(60)).filter(|s| s.state == JobState::Done).map(|s| s.path.into())));
            bail!("cancelled; nothing was written");
        }
    }
}
