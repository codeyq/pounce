//! The edit index, markers as a list, finding things in timelines, and lists as files.
use super::*;
use pn_engine::query::{Around, Query};
use pn_engine::carry::needs;
use pn_interchange::report::lists::{self, Event, Options};
use pn_interchange::report::{Kind, Picture, Table};
use std::collections::HashSet;

const REMARKS: &[&str] = &["gap", "through", "offline", "repeated", "flagged", "disabled", "speed", "effects", "transition", "graded", "ungraded", "titles", "marked", "commented"];
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "timeline_index", title: "Edit index and find", zh: "剪辑索引与查找", core: false, ro: true, destr: false, idem: true, ops: &["events", "markers", "find"],
            desc: "The timeline as a list. op=events: every clip (and gap, with gaps=true) with source and record timecode, speed, transition, effects, remarks; only= filters by remark: gap, through (a cut that continues), offline, repeated (shows frames that are shown elsewhere too), flagged, disabled, speed, effects, transition, graded, ungraded, titles, marked, commented; text= searches like the media pool (cam:zf rating:>=3 scene:12, words match names, notes, titles); tracks, label, from, to, sort (record, source, name, duration, media), from row offset, limit ; markers: of the timeline and its clips, filtered by text, color, from, to ; find(text?, what?): clips, gaps, offline clips, flagged ones, repeated frames (these four without words too), markers, comments, captions, nested timelines of every timeline (or timeline=), each with the address and the time to go to.",
            schema: || obj(json!({"timeline": tl_s(), "text": st("Search."), "only": {"type": "array", "items": {"type": "string", "enum": REMARKS}, "description": "All of these."}, "gaps": boolean("Gaps of picture tracks too."), "tracks": strs("V1, A2 ..."), "label": st("Label colour."), "color": st("Marker colour."), "from": time_s(), "to": time_s(), "sort": en(&["record", "source", "name", "duration", "media"], "Order."), "offset": int("First row."), "limit": int("Most rows (default 200)."), "what": {"type": "array", "items": {"type": "string", "enum": ["clips", "gaps", "offline", "flagged", "repeated", "markers", "comments", "captions", "timelines"]}, "description": "find: kinds (default clips, markers, comments, captions, timelines)."}, "columns": strs("events: only these columns.")})), run: index }.into(),
        D { name: "report", title: "Reports", zh: "报表", core: false, ro: false, destr: false, idem: true, ops: &["lists", "write"],
            desc: "Lists as files. op=lists: what there is ; write(list, path): events, shots, markers, comments, media, effects, music (cue sheet), captions, flashes (what qc op=flash finds in the timeline), vfx (the count sheet of its VFX pulls), as .csv .tsv .json .html or .pdf by the extension; events, shots, markers and media as .ale too. stills puts a picture beside every row (events, shots, markers, comments, media; html and pdf; on for shots). The filters of timeline_index apply to events, shots and markers; columns chooses columns; language zh|en|ja|ko|es|fr|de: headings in Chinese of zh, else in English, and on paper Han characters in the forms of that language where the words have no kana or Hangul ; paths=true writes whole paths, otherwise only names of files are written ; music_tracks says which tracks are music (default: tracks named so, and media with the keyword music). Nothing is written over unless overwrite=true.",
            schema: || obj(json!({"list": en(&["events", "shots", "markers", "comments", "media", "effects", "music", "captions", "flashes", "vfx"], "What."), "path": st("File."), "stills": boolean("Pictures."), "columns": strs("Columns, in order."), "language": en(&["zh", "en", "ja", "ko", "es", "fr", "de"], "Headings (Chinese of zh, else English); Han characters on paper."), "paths": boolean("Whole paths."), "encoding": en(&["utf8", "utf8_bom", "utf16le", "gb18030"], "Text encoding of csv and tsv."), "overwrite": boolean("Replace an existing file."), "music_tracks": strs("A3 ..."), "timeline": tl_s(), "text": st("Search."), "only": strs("Remarks, see timeline_index."), "gaps": boolean("Gaps too."), "tracks": strs("V1 ..."), "label": st("Label colour."), "color": st("Marker colour."), "from": time_s(), "to": time_s(), "sort": en(&["record", "source", "name", "duration", "media"], "Order."), "what": en(&["all", "used", "unused"], "media: which.")})), run: report }.into(),
    ]
}
pub(super) fn help_tools() -> Vec<ToolDef> {
    vec![
        D { name: "help", title: "Manual", zh: "手册", core: false, ro: false, destr: false, idem: true, ops: &["topics", "get", "search", "write"],
            desc: "The manual, offline, in Chinese and English: a page for every command, effect, transition and generator, made from what they are. op=topics ; get(id: command:trim, effect:glow, sound:eq, transition:wipe, generator:noise; a name alone is a command) ; search(text) ; write(path .html) the whole manual as one page. language zh (default) | en.",
            schema: || obj(json!({"id": st("Page."), "text": st("Words."), "language": en(&["zh", "en"], "Language."), "path": st("File."), "overwrite": boolean("Replace an existing file.")})), run: |app, _, a| Ok(crate::help::tool(app, a)?.into()) }.into(),
    ]
}
fn tracks(a: &Args, k: &str, s: &Sequence) -> Result<Vec<Id>> {
    a.list(k)
        .iter()
        .map(|v| {
            let n = v.as_str().unwrap_or("");
            s.tracks().find(|t| s.track_label(t.id).eq_ignore_ascii_case(n) || t.name == n || id_of(v) == Some(t.id)).map(|t| t.id).with_context(|| format!("no track {v}; tracks: {}", s.tracks().map(|t| s.track_label(t.id)).collect::<Vec<_>>().join(", ")))
        })
        .collect()
}
fn color_of(s: &str) -> Result<LabelColor> {
    serde_json::from_value(json!(s)).ok().with_context(|| format!("'{s}' is no label colour"))
}
/// Words about a clip that its media do not know.
fn more(p: &Project, c: &Clip) -> String {
    let mut s = format!("{}\n{}\n", c.name, c.note);
    if c.kind == ClipKind::Title {
        s += c.gen_params.text("text");
    }
    if c.is_nested() {
        s += p.seq(c.sequence).map_or("", |q| &q.name);
    }
    for m in &c.markers {
        s += &format!("\n{}\n{}", m.name, m.note);
    }
    s.to_lowercase()
}
/// Does a clip answer a search?
pub fn clip_answers(p: &Project, c: &Clip, q: &Query) -> bool {
    answers(p, c, q)
}
/// Is this true of an event? The words are those of `timeline_index(only=…)`; others are true of none.
pub fn event_is(p: &Project, s: &Sequence, e: &Event, what: &str) -> bool {
    match what {
        "offline" => e.clip.is_some_and(|c| offline(p, c)),
        "flagged" => e.clip.is_some_and(|c| !p.flags_seen(c).is_empty()),
        w => has(e, s, w).unwrap_or(false),
    }
}
/// Its media is missing.
fn offline(p: &Project, c: &Clip) -> bool {
    c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|m| m.offline)
}
pub(crate) fn answers(p: &Project, c: &Clip, q: &Query) -> bool {
    let words = more(p, c);
    match p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media) {
        Some(m) => {
            let bin = p.bins.iter().find(|b| b.id == m.bin).map_or("", |b| &b.name);
            q.matches(m, &Around { used: 1, bin, offline: m.offline, more: &words, flags: Some(&p.flags_seen(c)), ..Default::default() })
        }
        None => q.matches_flagged(&words, "", &c.flags),
    }
}
fn has(e: &Event, s: &Sequence, what: &str) -> Result<bool> {
    let c = e.clip;
    let graded = |c: &Clip| c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| !n.params.is_empty() || !n.lut.is_empty() || n.bends()));
    Ok(match what {
        "gap" => c.is_none(),
        "through" => e.through,
        "repeated" => e.repeated,
        "disabled" => c.is_some_and(|c| !c.enabled) || e.track.muted,
        "speed" => c.is_some_and(|c| c.speed != 1.0 || c.reverse || c.freeze || c.remap.len() > 1),
        "effects" => c.is_some_and(|c| !c.fx.is_empty() || !c.afx.is_empty()),
        "transition" => c.is_some_and(|c| c.head.is_some() || c.tail.is_some()),
        "graded" => c.is_some_and(graded),
        "ungraded" => e.track.kind == TrackKind::Video && c.is_some_and(|c| !graded(c)),
        "titles" => c.is_some_and(|c| c.kind == ClipKind::Title),
        "marked" => c.is_some_and(|c| !c.markers.is_empty()) || s.markers.iter().any(|m| m.t >= e.start && m.t < e.start + e.dur),
        "commented" => s.comments.iter().any(|m| m.t >= e.start && m.t < e.start + e.dur),
        x => bail!("'{x}' is no remark; there is {}", REMARKS.join(", ")),
    })
}
/// Events as asked for: tracks, remarks, words, range, order.
fn events<'a>(app: &App, a: &Args, p: &Project, s: &'a Sequence) -> Result<Vec<Event<'a>>> {
    let only = a.strings("only");
    let o = Options { tracks: tracks(a, "tracks", s)?, gaps: a.bool("gaps").unwrap_or(only.iter().any(|x| x == "gap")), ..Default::default() };
    let mut v = lists::events(s, &o);
    let q = Query::parse(a.str("text").unwrap_or(""));
    let label = a.str("label").map(color_of).transpose()?;
    let (from, to) = crate::there::range(app, a, s)?;
    for x in &only {
        let mut e = None;
        v.retain(|ev| match x.as_str() {
            "offline" | "flagged" => event_is(p, s, ev, x),
            x => has(ev, s, x).unwrap_or_else(|x| {
                e = Some(x);
                true
            }),
        });
        if let Some(e) = e {
            return Err(e);
        }
    }
    v.retain(|e| {
        (q.is_empty() || e.clip.is_some_and(|c| answers(p, c, &q)))
            && label.is_none_or(|l| e.clip.is_some_and(|c| c.label == l))
            && from.is_none_or(|f| e.start + e.dur > f)
            && to.is_none_or(|t| e.start < t)
    });
    let name = |e: &Event| e.clip.map_or(String::new(), |c| c.name.clone());
    match a.str("sort") {
        Some("name") => v.sort_by(|x, y| pn_engine::files::natural_cmp(&name(x), &name(y))),
        Some("duration") => v.sort_by_key(|e| std::cmp::Reverse(e.dur)),
        Some("source") => v.sort_by_key(|e| e.clip.map(|c| (c.media, c.source_range().0))),
        Some("media") => v.sort_by_key(|e| e.clip.and_then(|c| p.media.get(&c.media)).map(|m| m.name.clone())),
        _ => {}
    }
    Ok(v)
}
fn marks<'a>(app: &App, a: &Args, s: &'a Sequence) -> Result<Vec<lists::Mark<'a>>> {
    let mut v = lists::marks(s);
    let t = a.str("text").unwrap_or("").to_lowercase();
    let color = a.str("color").map(color_of).transpose()?;
    let (from, to) = crate::there::range(app, a, s)?;
    v.retain(|m| {
        (t.is_empty() || m.marker.name.to_lowercase().contains(&t) || m.marker.note.to_lowercase().contains(&t) || m.marker.keywords.iter().any(|k| k.to_lowercase().contains(&t)))
            && color.is_none_or(|c| m.marker.color == c)
            && from.is_none_or(|f| m.at >= f)
            && to.is_none_or(|t| m.at < t)
    });
    Ok(v)
}
fn page(a: &Args, t: &Table) -> Value {
    let n = t.rows.len();
    let at = a.i64("offset").unwrap_or(0) as usize;
    let k = a.i64("limit").unwrap_or(200) as usize;
    let row = |r: &Vec<String>| t.columns.iter().zip(r).filter(|(_, x)| !x.is_empty()).map(|(c, x)| (c.id.to_string(), json!(x))).collect::<serde_json::Map<_, _>>();
    let mut o = json!({"count": n, "rows": t.rows.iter().skip(at).take(k).map(row).collect::<Vec<_>>()});
    if at + k < n {
        o["next_offset"] = json!(at + k);
    }
    o
}
fn index(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    Ok(match a.op() {
        "events" => {
            let s = app.seq(a)?;
            let v = events(app, a, &p, &s)?;
            let mut t = lists::events_table(&p, &s, &v, &Options::default());
            t.only(&a.strings("columns"))?;
            page(a, &t)
        }
        "markers" => {
            let s = app.seq(a)?;
            page(a, &lists::markers_table(&p, &s, &marks(app, a, &s)?))
        }
        _ => find_all(app, a, &p)?,
    }
    .into())
}
fn find_all(app: &App, a: &Args, p: &Project) -> Result<Value> {
    let text = a.str("text").unwrap_or("").trim().to_string();
    let what = a.strings("what");
    // (what is asked for by name needs no words, and is left out where everything is looked through)
    const NAMED: [&str; 4] = ["gaps", "offline", "flagged", "repeated"];
    let want = |w: &str| if what.is_empty() { !NAMED.contains(&w) } else { what.iter().any(|x| x == w) };
    ensure!(!text.is_empty() || what.iter().any(|w| NAMED.contains(&w.as_str())), "'text' is required (or what: gaps, offline, flagged, repeated)");
    let q = Query::parse(&text);
    let low = text.to_lowercase();
    let hit = |x: &str| low.is_empty() || x.to_lowercase().contains(&low);
    let all: Vec<SequenceRef> = match a.get("timeline") {
        Some(_) => vec![app.seq(a)?],
        None => p.sequences.values().cloned().collect(),
    };
    let mut out = vec![];
    for s in &all {
        let tl = format!("timeline:{}", s.id);
        let mut add = |kind: &str, id: String, name: &str, t: Time, track: String| {
            let f = s.rate.to_frame_round(t);
            let mut o = json!({"kind": kind, "timeline": tl, "name": name, "at": s.rate.timecode(f + s.rate.to_frame_round(s.start_tc), s.drop_frame), "frame": f});
            for (k, v) in [("id", id), ("track", track)] {
                if !v.is_empty() {
                    o[k] = json!(v)
                }
            }
            out.push((s.id, t, o));
        };
        let twice: HashSet<Id> = if want("repeated") { lists::events(s, &Options::default()).iter().filter(|e| e.repeated).filter_map(|e| Some(e.clip?.id)).collect() } else { HashSet::new() };
        if want("timelines") && !low.is_empty() && hit(&s.name) {
            add("timeline", tl.clone(), &s.name, Time::ZERO, String::new());
        }
        for t in s.tracks() {
            let caption = t.kind == TrackKind::Subtitle;
            for c in &t.clips {
                if caption && want("captions") && hit(c.gen_params.text("text")) {
                    add("caption", cid(c.id), c.gen_params.text("text"), c.start, s.track_label(t.id));
                } else if !caption && want("clips") && !q.is_empty() && answers(p, c, &q) {
                    add("clip", cid(c.id), &c.name, c.start, s.track_label(t.id));
                }
                // (with words both count)
                for (kind, is) in [("offline", offline(p, c)), ("flagged", !p.flags_seen(c).is_empty()), ("repeated", twice.contains(&c.id))] {
                    if is && !caption && want(kind) && (q.is_empty() || answers(p, c, &q)) {
                        add(kind, cid(c.id), &c.name, c.start, s.track_label(t.id));
                    }
                }
            }
            if want("gaps") && t.kind == TrackKind::Video {
                let mut at = Time::ZERO;
                for c in &t.clips {
                    if c.start > at {
                        add("gap", String::new(), &format!("{} frames", s.rate.to_frame_round(c.start - at)), at, s.track_label(t.id));
                    }
                    at = c.end();
                }
            }
        }
        if want("markers") {
            for m in lists::marks(s).iter().filter(|m| hit(&m.marker.name) || hit(&m.marker.note) || m.marker.keywords.iter().any(|k| hit(k))) {
                add("marker", format!("marker:{}", m.marker.id), &m.marker.name, m.at, String::new());
            }
        }
        if want("comments") {
            for m in s.comments.iter().filter(|m| hit(&m.text) || m.replies.iter().any(|r| hit(&r.text))) {
                add("comment", format!("comment:{}", m.uid), &m.text, m.t, String::new());
            }
        }
    }
    out.sort_by_key(|x| (x.0, x.1));
    let n = out.len();
    let at = a.i64("offset").unwrap_or(0) as usize;
    let k = a.i64("limit").unwrap_or(200) as usize;
    Ok(json!({"count": n, "found": out.into_iter().skip(at).take(k).map(|x| x.2).collect::<Vec<_>>()}))
}
// ------------------------------------------------------------------ files
/// A small picture of a timeline.
pub(super) fn picture(app: &App, s: &SequenceRef, t: Time, longest: u32) -> Result<Picture> {
    pn_gpu::autorelease(|| {
        let (w, h) = pn_engine::Engine::fit_size(s, longest, longest);
        let o = pn_render::RenderOpts { quality: pn_render::Quality::Draft, ..pn_render::RenderOpts::new(w, h) };
        let i = app.engine.render_frame(s, t, &o)?;
        Ok(Picture { jpeg: std::sync::Arc::new(pn_media::encode_image(&i, pn_media::ImageFormat::Jpeg, 0.8)?), width: i.w, height: i.h })
    })
}
/// One of a recording, from its middle.
fn picture_of(app: &App, p: &ProjectRef, m: &MediaItem, longest: u32) -> Result<Picture> {
    let v = m.info.video.first().context("it has no picture")?;
    let t = if m.info.is_still() { Time::ZERO } else { v.rate.snap_down(m.info.duration / 2) };
    pn_gpu::autorelease(|| {
        let (w, h) = view::within((longest, longest), v.width as f64 / v.height.max(1) as f64);
        let x = view::media_frame(app, p, m, t, &pn_render::RenderOpts { quality: pn_render::Quality::Draft, ..pn_render::RenderOpts::new(w, h) })?;
        if let Some(f) = x.lacks.iter().find(|f| !f.shown) {
            bail!("{}", f.text)
        }
        Ok(Picture { jpeg: std::sync::Arc::new(pn_media::encode_image(&x.image, pn_media::ImageFormat::Jpeg, 0.8)?), width: x.image.w, height: x.image.h })
    })
}
fn report(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    if a.op() == "lists" {
        return Ok(json!({"lists": lists::LISTS.iter().map(|l| json!({"list": l.0, "about": l.1, "name_zh": l.2})).collect::<Vec<_>>(), "formats": Kind::ALL.iter().map(|k| k.0).collect::<Vec<_>>(), "pictures": ["html", "pdf"]}).into());
    }
    let what = a.need("list")?;
    let path = abs_path(a.need("path")?);
    let ext = file_ext(&path.to_string_lossy());
    let kind = Kind::of(&ext).with_context(|| format!("'{ext}' cannot be written; the extension is one of {}", Kind::ALL.iter().map(|k| k.0).collect::<Vec<_>>().join(", ")))?;
    let paths = a.bool("paths").unwrap_or(false);
    let seq = if what == "media" { app.seq(a).ok() } else { Some(app.seq(a)?) };
    let s = seq.clone();
    let mut o = Options { paths, ..Default::default() };
    let mut times: Vec<Time> = vec![];
    let mut t = match (what, &s) {
        ("media", _) => {
            let used: HashSet<Id> = needs::uses(&p, &[]).into_keys().collect();
            let pick: Option<HashSet<Id>> = match a.str("what") {
                Some("used") => Some(used),
                Some("unused") => Some(p.media.keys().filter(|i| !used.contains(i)).copied().collect()),
                _ => None,
            };
            lists::media_table(&p, pick.as_ref(), &o)
        }
        ("events", Some(s)) => {
            let v = events(app, a, &p, s)?;
            times = v.iter().map(|e| e.start + s.rate.from_frame(s.rate.to_frame(e.dur) / 2)).collect();
            lists::events_table(&p, s, &v, &o)
        }
        ("shots", Some(s)) => {
            let v = lists::shots(events(app, a, &p, s)?);
            times = v.iter().map(|e| e.start + s.rate.from_frame(s.rate.to_frame(e.dur) / 2)).collect();
            lists::shots_table(&p, s, &v, &o)
        }
        ("markers", Some(s)) => {
            let v = marks(app, a, s)?;
            times = v.iter().map(|m| m.at).collect();
            lists::markers_table(&p, s, &v)
        }
        ("comments", Some(s)) => {
            let mut v: Vec<&Comment> = s.comments.iter().collect();
            v.sort_by_key(|c| c.t);
            times = v.iter().map(|c| c.t).collect();
            lists::comments_table(&p, s, &v)
        }
        ("effects", Some(s)) => lists::effects_table(&p, s),
        ("music", Some(s)) => {
            o.music = tracks(a, "music_tracks", s)?;
            lists::music_table(&p, s, &o)
        }
        ("vfx", Some(s)) => {
            let (t, at) = super::vfx::sheet(&p, s);
            times = at;
            t
        }
        ("flashes", Some(_)) => {
            let (t, at) = super::story::qc_flash::table(app, c, a)?;
            times = at;
            t
        }
        (_, Some(s)) => lists::captions_table(&p, s),
        _ => bail!("no timeline"),
    };
    let mut notes = vec![];
    if a.bool("stills").unwrap_or(what == "shots" && kind.pictures()) {
        if !kind.pictures() {
            notes.push(format!("a .{ext} file has no pictures; .html and .pdf have"));
        } else if what == "media" {
            // (sound has none)
            let ids: Vec<Id> = t.rows.iter().filter_map(|r| r[0].strip_prefix("media:")?.parse().ok()).collect();
            for (i, m) in ids.iter().filter_map(|i| p.media.get(i)).enumerate() {
                ensure!(!(c.cancelled)(), "cancelled; nothing was written");
                (c.progress)(i as f64 / ids.len().max(1) as f64, "pictures");
                let has = !m.info.video.is_empty();
                t.pictures.push(has.then(|| picture_of(app, &p, m, 320)).and_then(|x| x.inspect_err(|e| notes.push(format!("no picture of '{}': {e:#}", m.name))).ok()));
            }
        } else if let Some(s) = s.as_ref().filter(|_| !times.is_empty()) {
            let mut made: Vec<(Time, Option<Picture>)> = vec![];
            for (i, x) in times.iter().enumerate() {
                ensure!(!(c.cancelled)(), "cancelled; nothing was written");
                (c.progress)(i as f64 / times.len() as f64, "pictures");
                let have = made.iter().find(|m| m.0 == *x).map(|m| m.1.clone());
                let pic = have.unwrap_or_else(|| {
                    picture(app, s, s.rate.snap_down(*x), 320)
                        .inspect_err(|e| notes.push(format!("no picture at {}: {e:#}", s.rate.timecode(s.rate.to_frame(*x + s.start_tc), s.drop_frame))))
                        .ok()
                });
                made.push((*x, pic.clone()));
                t.pictures.push(pic);
            }
        } else {
            notes.push("this list has no pictures".into());
        }
    }
    t.only(&a.strings("columns"))?;
    let enc = a.str("encoding").map(interchange::encoding).transpose()?.unwrap_or_default();
    // (the language of the people it is for: the forms of Han characters on paper)
    t.language = a.str("language").unwrap_or_default().into();
    let b = t.write(kind, a.str("language") == Some("zh"), enc)?;
    crate::files::put(app, a, &path, &b)?;
    let mut v = json!({"path": path, "rows": t.rows.len(), "bytes": b.len()});
    if paths {
        notes.push("the list has paths of this Mac in it".into());
    }
    if !notes.is_empty() {
        v["notes"] = json!(notes);
    }
    Ok(v.into())
}
