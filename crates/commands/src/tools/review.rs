//! Comments on a timeline: notes with drawings and answers, to and from files, as markers, and the review page.
use super::*;
use pn_engine::export::ExportSettings;
use pn_interchange::review::{self, Movie, Page, Version};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "review", title: "Comments and review", zh: "批注与评审", core: false, ro: false, destr: true, idem: false, ops: &["add", "reply", "resolve", "set", "remove", "list", "export", "import", "to_markers", "from_markers", "publish", "collect"],
            desc: "Comments on moments of a timeline. op=add(at, text, author?, dur?, shapes?: [{kind: stroke|line|arrow|rectangle|ellipse, points: [[x, y], ...] 0..1 of the picture, color, width}]) ; reply(id, text, author?) ; resolve(id, on=true) ; set(id, text?, at?, dur?, shapes?) ; remove(id) ; list(status?: open|resolved, author?, text?) ; export(path .json) and import(path): comments that are there are brought up to date, answers added, nothing is taken away ; to_markers(ids?), from_markers(color?) ; publish(path .html, movie?: files that are rendered already, newest first; embed=true; password?: only who knows it sees what is in the page) one page that works offline, shows the cut, takes comments with drawings and gives them back as a file; nothing is uploaded; without movie the timeline is rendered small first (height=720) ; collect(path, password?) takes the file from a page, or the page itself, back. Times in frames of the timeline.",
            schema: || obj(json!({"id": st("Comment id."), "ids": strs("Comment ids."), "at": time_s(), "dur": dur_s("Length."), "text": st("Text."), "author": st("Who."), "shapes": objs("Drawings."), "on": boolean("Resolved or open again."), "status": en(&["open", "resolved"], "Which."), "path": st("File."), "movie": strs("Rendered movies, newest first."), "embed": boolean("Movies inside the page (default true), else beside it."), "height": int("Height of the movie that is rendered (default 720)."), "title": st("Title of the page."), "about": st("Line below it."), "language": en(&["zh", "en"], "Language of the page."), "password": st("Of the page; kept nowhere."), "color": st("Marker colour."), "overwrite": boolean("Replace an existing file."), "timeline": tl_s()})), run }.into(),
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
            let pick: Vec<Comment> = s.comments.iter().filter(|c| ids.is_empty() || ids.contains(&c.uid)).cloned().collect();
            ensure!(!pick.is_empty(), "no comments");
            let (n, info) = app.mutate(a, "Comments to markers", |p| {
                let mut new = vec![];
                for c in &pick {
                    let mut note = c.text.clone();
                    for r in &c.replies {
                        note += &format!("\n{}: {}", r.author, r.text);
                    }
                    let name = c.author.clone();
                    // what is there already is not made twice
                    if p.seq(s.id).is_some_and(|q| q.markers.iter().any(|m| m.t == c.t && m.note == note && m.name == name)) {
                        continue;
                    }
                    new.push(Marker { id: p.new_id(), t: c.t, dur: c.dur, name, note, color: if c.resolved { LabelColor::Green } else { LabelColor::Orange }, ..Default::default() });
                }
                let n = new.len();
                let q = p.seq_mut(s.id)?;
                q.markers.extend(new);
                q.markers.sort_by_key(|m| m.t);
                Ok(n)
            })?;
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
        _ => publish(app, c, a, &s)?,
    }
    .into())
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
