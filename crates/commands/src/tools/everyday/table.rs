//! The media pool as a table: columns of one's choice, sorted by several of them, cells that can be written.
use super::*;
use pn_model::drawn::{FieldDef, FieldKind};
use pn_engine::query::{Around, Query};

pub(super) fn tool() -> D {
    D { name: "media_table", title: "Media as a table", zh: "素材表格", core: false, ro: false, destr: false, idem: true, ops: &["columns", "rows", "set", "export", "import", "fields", "define", "undefine"],
        desc: "The media pool as a table. op=columns every column with what it shows and whether it can be written, and the fields of one's own there are ; rows(columns?, text?, bin?, ids?, sort?, limit?, offset?) sort: columns, the first one counts most, \"-rating\" = the largest first; names sort as people do (2 before 10); cells without a value come last ; set(cells:[{id, column, value}]) writes cells, all or nothing and one undo step: name, label, flags, rating, good, keywords, notes, reel, scene, shot, take, camera, space, and field:<name> (your own). text is the search of the pool; name:=x is an exact name, bin:x finds what lies in bins inside x too. ; export(path .csv, columns?, text?, bin?, ids?) the same rows as a list for another program ; import(path, match?: file, name, timecode, reel, one or several; default: the first of these that the list has) writes cells of the list that are other than those here, into the items that its rows name; dry_run=true is the preview: changes (which cell, from, to), unmatched and ambiguous rows ; fields of one's own with a kind: fields lists them, define(name, kind: text|number|date|choice|checkbox, choices?) makes or changes one, undefine(name) (what is written in it stays, as text). They are written by media_set values.custom or cells field:<name>, and are found (field:<name>=...), burned in and stand in names ({name}) as the others.",
        schema: || obj(json!({"columns": strs("Columns to show (default name, kind, duration, fps, resolution, camera, rating, used)."), "text": st("Search."), "bin": st("Bin id or name (a smart bin: what it shows)."), "ids": strs("media ids"), "sort": strs("Columns, \"-\" in front turns round."), "cells": objs("[{id, column, value}]"), "limit": int("Most rows (default 200)."), "offset": int("Skip rows."), "path": st("export, import: the list (.csv)."), "overwrite": boolean("Replace an existing file."), "match": strs("import: by what rows are found."), "name": st("define: of the field, as it stands in names."), "kind": en(&pn_model::drawn::FieldKind::IDS, "define."), "choices": strs("define: of a choice.")})), run }
}
/// (column, English, 中文, can be written).
pub const COLUMNS: &[(&str, &str, &str, bool)] = &[
    ("name", "Name", "名称", true),
    ("kind", "Kind", "类型", false),
    ("duration", "Duration", "时长", false),
    ("fps", "Frame rate", "帧率", false),
    ("resolution", "Resolution", "分辨率", false),
    ("codec", "Codec", "编码", false),
    ("sound", "Sound", "声音", false),
    ("camera", "Camera", "摄影机", true),
    ("lens", "Lens", "镜头", false),
    ("iso", "ISO", "ISO", false),
    ("space", "Colour space", "色彩空间", true),
    ("date", "Recorded", "拍摄时间", false),
    ("timecode", "Timecode", "时间码", false),
    ("reel", "Reel", "卷号", true),
    ("scene", "Scene", "场", true),
    ("shot", "Shot", "镜", true),
    ("take", "Take", "条", true),
    ("rating", "Rating", "评分", true),
    ("good", "Good take", "好条", true),
    ("label", "Label", "标签", true),
    ("flags", "Flags", "旗标", true),
    ("keywords", "Keywords", "关键词", true),
    ("notes", "Notes", "备注", true),
    ("used", "Used", "使用次数", false),
    ("bin", "Bin", "素材箱", false),
    ("file", "File", "文件", false),
    ("size", "File size", "文件大小", false),
    ("offline", "Offline", "离线", false),
];
const DEFAULT: &[&str] = &["name", "kind", "duration", "fps", "resolution", "camera", "rating", "used"];
fn known(c: &str) -> Result<()> {
    ensure!(
        COLUMNS.iter().any(|k| k.0 == c) || c.strip_prefix("field:").is_some_and(|f| !f.trim().is_empty()),
        "unknown column '{c}'. Columns: {}, field:<name>",
        COLUMNS.iter().map(|k| k.0).collect::<Vec<_>>().join(", ")
    );
    Ok(())
}
struct Env {
    used: std::collections::HashMap<Id, usize>,
    bins: std::collections::HashMap<Id, String>,
}
impl Env {
    fn of(p: &Project) -> Env {
        let mut used: std::collections::HashMap<Id, usize> = Default::default();
        p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).for_each(|c| *used.entry(c.media).or_default() += 1);
        Env { used, bins: pn_engine::query::bin_paths(p) }
    }
    fn around<'a>(&'a self, m: &MediaItem) -> Around<'a> {
        Around { used: self.used.get(&m.id).copied().unwrap_or(0), bin: self.bins.get(&m.bin).map_or("", String::as_str), offline: m.offline, ..Default::default() }
    }
    fn cell(&self, m: &MediaItem, col: &str) -> Value {
        let v = m.info.video.first();
        let text = |s: &str| if s.is_empty() { Value::Null } else { json!(s) };
        match col {
            "name" => json!(m.name),
            "kind" => json!(if m.info.is_still() { "still" } else if m.info.has_video() { "video" } else { "audio" }),
            "duration" => json!((m.info.duration.secs() * 1e3).round() / 1e3),
            "fps" => v.filter(|_| !m.info.is_still()).map_or(Value::Null, |v| json!((v.rate.fps() * 1e3).round() / 1e3)),
            "resolution" => v.map_or(Value::Null, |v| json!(format!("{}x{}", v.width, v.height))),
            "codec" => v.map(|v| &v.codec).or(m.info.audio.first().map(|a| &a.codec)).map_or(Value::Null, |c| json!(c)),
            "sound" => m.info.audio.first().map_or(Value::Null, |a| json!(format!("{} ch {} Hz", m.info.audio.iter().map(|a| a.channels).sum::<u32>(), a.sample_rate))),
            "camera" => text(m.field("camera")),
            "lens" | "iso" => m.info.meta.get(col).map_or(Value::Null, |x| if col == "iso" { x.parse::<f64>().map_or(json!(x), |n| json!(n)) } else { json!(x) }),
            "space" => json!(m.color_space()),
            "date" => m.info.meta.get("date").map_or(Value::Null, |d| json!(d)),
            "timecode" => match (m.info.start_tc, m.info.tc_rate) {
                (Some(f), Some(r)) => json!(r.timecode(f, m.info.drop_frame)),
                _ => Value::Null,
            },
            "reel" | "scene" | "shot" | "take" => text(m.field(col)),
            "rating" => json!(m.rating),
            "good" => json!(m.good),
            "label" => json!(m.label),
            "flags" => json!(m.flags),
            "keywords" => json!(m.keywords),
            "notes" => text(&m.notes),
            "used" => json!(self.used.get(&m.id).copied().unwrap_or(0)),
            "bin" => text(self.bins.get(&m.bin).map_or("", String::as_str)),
            "file" => json!(m.path),
            "size" => json!(m.info.file_size),
            "offline" => json!(m.offline),
            _ => text(m.field(col.strip_prefix("field:").unwrap_or(col))),
        }
    }
}
/// Order of two cells; nothing comes last whichever way round.
fn compare(a: &Value, b: &Value, turned: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let empty = |v: &Value| v.is_null() || v.as_str() == Some("none") || v.as_array().is_some_and(|l| l.is_empty());
    match (empty(a), empty(b)) {
        (true, true) => return Equal,
        (true, _) => return Greater,
        (_, true) => return Less,
        _ => {}
    }
    let o = match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64().unwrap_or(0.0).total_cmp(&y.as_f64().unwrap_or(0.0)),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Array(x), Value::Array(y)) => x.iter().map(|v| v.to_string()).collect::<Vec<_>>().cmp(&y.iter().map(|v| v.to_string()).collect::<Vec<_>>()),
        (x, y) => {
            let s = |v: &Value| super::build::natural(&v.as_str().map_or_else(|| v.to_string(), str::to_string));
            s(x).cmp(&s(y))
        }
    };
    if turned { o.reverse() } else { o }
}
/// The columns that are asked for.
fn columns(a: &Args) -> Result<Vec<String>> {
    let mut cols = a.strings("columns");
    if cols.is_empty() {
        cols = DEFAULT.iter().map(|c| c.to_string()).collect()
    }
    cols.iter().try_for_each(|c| known(c))?;
    Ok(cols)
}
/// The items that are asked for, in order.
fn chosen<'p>(p: &'p Project, a: &Args, env: &Env) -> Result<Vec<&'p Arc<MediaItem>>> {
    let sort: Vec<(String, bool)> = a.strings("sort").iter().map(|s| s.strip_prefix('-').map_or_else(|| (s.clone(), false), |x| (x.to_string(), true))).collect();
    sort.iter().try_for_each(|c| known(&c.0))?;
    let ids: Vec<Id> = a.ids("ids", "media")?;
    for i in &ids {
        ensure!(p.media.contains_key(i), "no media:{i}");
    }
    let bin = a.get("bin").map(|v| super::super::media::bin_of(p, v)).transpose()?;
    let smart = bin.and_then(|b| p.bins.iter().find(|x| x.id == b)).filter(|b| !b.query.is_empty()).map(|b| Query::parse(&b.query));
    let text = Query::parse(a.str("text").unwrap_or(""));
    // a search leaves out what is disabled; a bin that is named, and the whole pool, have what they have
    let trash = if text.is_empty() && smart.is_none() { p.trashed_bins() } else { p.quiet_bins() };
    let mut rows: Vec<&Arc<MediaItem>> = p
        .media
        .values()
        .filter(|m| {
            let x = env.around(m);
            // every condition counts; what is named is shown, wherever it is
            let named = !ids.is_empty();
            (!named || ids.contains(&m.id)) && text.matches(m, &x)
                && match &smart {
                    Some(q) => q.matches(m, &x) && !trash.contains(&m.bin),
                    None => bin.map_or(named || !trash.contains(&m.bin), |b| m.bin == b),
                }
        })
        .collect();
    let keys: std::collections::HashMap<Id, Vec<Value>> = rows.iter().map(|m| (m.id, sort.iter().map(|c| env.cell(m, &c.0)).collect())).collect();
    rows.sort_by(|x, y| {
        let o = sort.iter().enumerate().map(|(i, c)| compare(&keys[&x.id][i], &keys[&y.id][i], c.1)).find(|o| o.is_ne());
        o.unwrap_or(std::cmp::Ordering::Equal).then_with(|| super::build::natural(&x.name).cmp(&super::build::natural(&y.name))).then(x.id.cmp(&y.id))
    });
    Ok(rows)
}
/// What rows of a list are found again by.
const MATCH: [&str; 4] = ["file", "name", "timecode", "reel"];
fn own_fields(p: &Project) -> std::collections::BTreeSet<String> {
    let used = p.media.values().flat_map(|m| m.fields.keys()).filter(|k| !COLUMNS.iter().any(|c| c.0 == *k)).cloned();
    used.chain(p.media_fields.iter().map(|f| f.name.clone())).collect()
}
fn quoted(x: &str) -> String {
    if x.contains([',', '"', '\n', '\r', ';', '\t']) || x.starts_with(' ') || x.ends_with(' ') { format!("\"{}\"", x.replace('"', "\"\"")) } else { x.into() }
}
/// A cell as a list has it.
fn plain(env: &Env, m: &MediaItem, col: &str) -> String {
    if col == "file" {
        return file_name(&m.path).into();
    }
    match env.cell(m, col) {
        Value::Null => String::new(),
        Value::String(s) if col == "label" && s == "none" => String::new(),
        Value::String(s) => s,
        Value::Bool(b) => if b { "yes".into() } else { String::new() },
        Value::Array(l) => l.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect::<Vec<_>>().join(", "),
        v => v.to_string(),
    }
}
/// Writes the cells of a list that are other than those here into the items that its rows name.
fn import(app: &App, a: &Args, p: &Project) -> Result<Out> {
    let path = abs_path(a.need("path")?);
    let bytes = pn_base::bounded::read(&path, pn_base::bounded::DOCUMENT).with_context(|| format!("cannot read {}", path.display()))?;
    let mut all = pn_interchange::cells(&bytes)?.into_iter();
    let head: Vec<String> = all.next().context("the list is empty")?.iter().map(|h| h.trim().to_string()).collect();
    // columns by their ids or their names in either language
    let of = |h: &str| -> Option<String> {
        let l = h.trim_start_matches('\u{feff}').to_lowercase();
        let alias = match l.as_str() { "file name" | "filename" | "文件名" => "file", "clip name" | "片段名" => "name", "start tc" | "start timecode" | "start" => "timecode", x => x }.to_string();
        COLUMNS.iter().find(|c| c.0 == alias || c.1.to_lowercase() == l || c.2 == h).map(|c| c.0.to_string()).or_else(|| {
            let k = h.strip_prefix("field:").unwrap_or(h).trim();
            own_fields(p).into_iter().find(|f| sys::same_name(f, k)).map(|f| format!("field:{f}")).or_else(|| h.strip_prefix("field:").map(|f| format!("field:{}", f.trim())))
        })
    };
    let cols: Vec<Option<String>> = head.iter().map(|h| of(h)).collect();
    let at = |c: &str| cols.iter().position(|x| x.as_deref() == Some(c));
    let mut by: Vec<String> = a.strings("match").iter().map(|m| m.trim().to_lowercase()).collect();
    if let Some(m) = by.iter().find(|m| !MATCH.contains(&m.as_str())) {
        bail!("match: rows are found by {}, not by '{m}'", MATCH.join(", "))
    }
    if by.is_empty() {
        by = MATCH.iter().find(|m| at(m).is_some()).map(|m| vec![m.to_string()]).unwrap_or_default()
    }
    ensure!(!by.is_empty(), "the list has no column by which its rows are found: {}; it has {}", MATCH.join(", "), head.join(", "));
    if let Some(m) = by.iter().find(|m| at(m).is_none()) {
        bail!("match: the list has no column '{m}'; it has {}", head.join(", "))
    }
    let only = a.strings("columns");
    only.iter().try_for_each(|c| known(c))?;
    let env = Env::of(p);
    let trash = p.trashed_bins();
    let items: Vec<&Arc<MediaItem>> = p.media.values().filter(|m| !trash.contains(&m.bin)).collect();
    let (mut changes, mut unmatched, mut ambiguous, mut refused, mut found) = (vec![], vec![], vec![], vec![], 0usize);
    let mut draft: std::collections::BTreeMap<Id, MediaItem> = Default::default();
    let mut todo: Vec<(Id, String, String)> = vec![];
    let mut said: std::collections::HashMap<(Id, String), (usize, String)> = Default::default();
    for (n, row) in all.enumerate() {
        let cell = |i: usize| row.get(i).map_or("", |c| c.trim());
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let keys: Vec<(&str, &str)> = by.iter().map(|m| (m.as_str(), at(m).map_or("", &cell))).collect();
        let hit: Vec<&&Arc<MediaItem>> = if keys.iter().all(|k| k.1.is_empty()) { vec![] } else {
            items.iter().filter(|m| keys.iter().all(|(c, want)| {
                let have = plain(&env, m, c);
                let want = if *c == "file" { file_name(want) } else { want };
                have.to_lowercase() == want.to_lowercase()
            })).collect()
        };
        let named = || json!({"line": n + 2, "by": keys.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>()});
        let m = match hit[..] {
            [m] => m,
            [] => {
                unmatched.push(named());
                continue;
            }
            _ => {
                let mut o = named();
                o["items"] = json!(hit.iter().map(|m| mid(m.id)).collect::<Vec<_>>());
                ambiguous.push(o);
                continue;
            }
        };
        found += 1;
        for (i, c) in cols.iter().enumerate() {
            let Some(c) = c.as_ref().filter(|c| !by.contains(c) && (only.is_empty() || only.contains(c))) else { continue };
            let writable = c.starts_with("field:") || COLUMNS.iter().any(|k| k.0 == c && k.3);
            // (a row that ends before this column says nothing of it)
            if !writable || row.get(i).is_none() {
                continue;
            }
            let (now, new) = (plain(&env, m, c), cell(i).to_string());
            // (two rows of one recording: they say the same of it, or neither is written)
            match said.get(&(m.id, c.clone())) {
                Some((_, v)) if *v == new => continue,
                Some((line, v)) => {
                    refused.push(json!({"line": n + 2, "column": c, "value": new, "why": format!("line {line} says '{v}' of the same recording ({})", mid(m.id))}));
                    continue;
                }
                None => drop(said.insert((m.id, c.clone()), (n + 2, new.clone()))),
            }
            if now.trim() == new {
                continue;
            }
            let d = draft.entry(m.id).or_insert_with(|| (***m).clone());
            match write(p, d, c, &json!(new)) {
                Ok(()) => {
                    let then = plain(&env, d, c);
                    if then != now {
                        changes.push(json!({"id": mid(m.id), "name": m.name, "column": c, "from": now, "to": then, "line": n + 2}));
                        todo.push((m.id, c.clone(), new))
                    }
                }
                Err(e) => refused.push(json!({"line": n + 2, "column": c, "value": new, "why": format!("{e:#}")})),
            }
        }
    }
    let mut report = json!({"rows_found": found, "matched_by": by, "changes": changes, "unmatched": unmatched, "ambiguous": ambiguous, "refused": refused, "not_columns": head.iter().zip(&cols).filter(|x| x.1.is_none()).map(|x| x.0).collect::<Vec<_>>()});
    // (how the letters of a file were read that does not say it)
    if let Some(r) = pn_interchange::read_as(&bytes, None).ok().filter(|r| r.guessed()) {
        report["encoding"] = json!(r.said())
    }
    if a.bool("dry_run") == Some(true) {
        return Ok(report.into());
    }
    if let Some(r) = report["refused"].as_array().and_then(|l| l.first()) {
        bail!("{} of line {}: {}; nothing was written (dry_run=true shows all)", r["column"].as_str().unwrap_or(""), r["line"], r["why"].as_str().unwrap_or(""))
    }
    let (_, info) = app.mutate(a, "Import metadata", |p| {
        let q = p.clone();
        for (id, c, v) in &todo {
            write(&q, p.media_mut(*id)?, c, &json!(v))?
        }
        Ok(())
    })?;
    Ok(with(info, report).into())
}
fn write(p: &Project, m: &mut MediaItem, col: &str, v: &Value) -> Result<()> {
    let text = || -> Result<String> {
        Ok(match v {
            Value::Null => String::new(),
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => bail!("{col} must be a text, not {v}"),
        })
    };
    let list = || -> Result<Vec<String>> {
        Ok(match v {
            Value::Null => vec![],
            Value::String(s) => s.split([',', '，', '、']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
            Value::Array(l) => l.iter().map(|x| x.as_str().map(str::to_string).with_context(|| format!("{col}: {x} is not a text"))).collect::<Result<_>>()?,
            _ => bail!("{col} must be a list, or words with commas"),
        })
    };
    match col {
        "name" | "label" => super::super::media::set_one(m, col, v)?,
        "rating" => super::super::media::set_one(m, col, &v.as_str().and_then(|s| s.trim().parse::<i64>().ok()).map_or_else(|| v.clone(), |n| json!(n)))?,
        "notes" => m.notes = text()?,
        "space" => super::super::media::set_one(m, "color_space", &json!(text()?))?,
        "keywords" => {
            let mut seen = std::collections::HashSet::new();
            m.keywords = list()?.into_iter().filter(|k| seen.insert(k.to_lowercase())).collect()
        }
        "flags" => {
            let c = list()?.iter().map(|s| serde_json::from_value::<LabelColor>(json!(s.to_lowercase())).map_err(|e| anyhow!("unknown colour '{s}': {e}"))).collect::<Result<Vec<_>>>()?;
            m.flags = pn_model::flags_of(c)
        }
        "good" => {
            m.good = match v {
                Value::Bool(b) => *b,
                Value::String(s) if matches!(s.as_str(), "true" | "yes") => true,
                Value::String(s) if matches!(s.as_str(), "false" | "no" | "") => false,
                Value::Null => false,
                _ => bail!("good must be true or false, not {v}"),
            }
        }
        c if c.starts_with("field:") || ["reel", "scene", "shot", "take", "camera"].contains(&c) => {
            let k = c.strip_prefix("field:").unwrap_or(c).trim().to_string();
            // (a check mark may come as one)
            let x = if let Value::Bool(b) = v { if *b { "yes".into() } else { String::new() } } else { text()? };
            let x = match pn_model::drawn::field(p, &k) {
                Some(f) => f.read(&x)?,
                None => x,
            };
            if x.is_empty() { m.fields.remove(&k) } else { m.fields.insert(k, x) };
        }
        c => bail!("the column '{c}' is read from the file: it cannot be written"),
    }
    Ok(())
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    match a.op() {
        "columns" => {
            let own: std::collections::BTreeSet<&str> = p.media.values().flat_map(|m| m.fields.keys()).map(String::as_str).filter(|k| !COLUMNS.iter().any(|c| c.0 == *k)).collect();
            Ok(json!({"columns": COLUMNS.iter().map(|c| json!({"column": c.0, "name": c.1, "name_zh": c.2, "writable": c.3})).collect::<Vec<_>>(), "own": own.iter().map(|k| format!("field:{k}")).collect::<Vec<_>>()}).into())
        }
        "rows" => {
            let cols = columns(a)?;
            let env = Env::of(&p);
            let rows = chosen(&p, a, &env)?;
            let (skip, limit) = (a.i64("offset").unwrap_or(0) as usize, a.i64("limit").unwrap_or(200) as usize);
            let out: Vec<Value> = rows.iter().skip(skip).take(limit).map(|m| json!([json!(mid(m.id))].into_iter().chain(cols.iter().map(|c| env.cell(m, c))).collect::<Vec<_>>())).collect();
            let mut head = vec!["id".to_string()];
            head.extend(cols);
            Ok(json!({"total": rows.len(), "columns": head, "rows": out}).into())
        }
        "export" => {
            let path = abs_path(a.need("path")?);
            ensure!(file_ext(&path.to_string_lossy()) == "csv", "the list is written as .csv, not {}", file_name(&path.to_string_lossy()));
            // what a row is found again by stands first
            let mut cols: Vec<String> = MATCH.iter().map(|c| c.to_string()).collect();
            let mut more = a.strings("columns");
            more.iter().try_for_each(|c| known(c))?;
            if more.is_empty() {
                more = COLUMNS.iter().filter(|c| c.3).map(|c| c.0.to_string()).chain(own_fields(&p).into_iter().map(|k| format!("field:{k}"))).collect()
            }
            more.into_iter().for_each(|c| if !cols.contains(&c) { cols.push(c) });
            let env = Env::of(&p);
            let rows = chosen(&p, a, &env)?;
            let line = |v: Vec<String>| v.iter().map(|x| quoted(x)).collect::<Vec<_>>().join(",") + "\r\n";
            let mut text = String::from("\u{feff}") + &line(cols.clone());
            rows.iter().for_each(|m| text += &line(cols.iter().map(|c| plain(&env, m, c)).collect()));
            crate::files::put(app, a, &path, text.as_bytes())?;
            Ok(json!({"path": path, "rows": rows.len(), "columns": cols}).into())
        }
        "import" => import(app, a, &p),
        "fields" => {
            let used = own_fields(&p);
            let list: Vec<Value> = p.media_fields.iter().map(|f| json!({"name": f.name, "kind": f.kind.id(), "choices": f.choices, "filled": p.media.values().filter(|m| m.fields.contains_key(&f.name)).count()})).collect();
            let loose: Vec<&String> = used.iter().filter(|k| pn_model::drawn::field(&p, k).is_none()).collect();
            Ok(json!({"fields": list, "without_kind": loose}).into())
        }
        "define" => {
            let name = a.need("name")?.trim().to_string();
            ensure!(pn_engine::variables::is_word(&name), "'{name}' cannot be the name of a field: letters, digits and _ only, a letter first");
            ensure!(!COLUMNS.iter().any(|c| c.0 == name) && !pn_engine::variables::WORDS.iter().any(|w| w.0 == name), "'{name}' is a word of Pounce");
            let kind = a.str("kind").map_or(Some(0), |k| FieldKind::IDS.iter().position(|x| *x == k)).map(|i| FieldKind::ALL[i]).context("kind is text, number, date, choice or checkbox")?;
            let mut choices: Vec<String> = vec![];
            for c in a.strings("choices").iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
                if !choices.iter().any(|x| x.to_lowercase() == c.to_lowercase()) {
                    choices.push(c.to_string())
                }
            }
            ensure!((kind == FieldKind::Choice) == !choices.is_empty(), "{}", if kind == FieldKind::Choice { "a choice needs choices" } else { "choices are of kind choice" });
            let def = FieldDef { name: name.clone(), kind, choices };
            // what stands there already has to fit
            let bad: Vec<String> = p.media.values().filter_map(|m| m.fields.get(&name).filter(|v| def.read(v).is_err()).map(|v| format!("media:{} '{v}'", m.id))).take(5).collect();
            ensure!(bad.is_empty(), "'{name}' cannot be a {}: {} say otherwise; mend those first", kind.id(), bad.join(", "));
            let (_, info) = app.mutate(a, &format!("Field {name}"), |p| {
                match p.media_fields.iter_mut().find(|f| sys::same_name(&f.name, &name)) {
                    Some(f) => *f = def.clone(),
                    None => {
                        ensure!(p.media_fields.len() < 100, "a project has at most 100 fields of its own");
                        p.media_fields.push(def.clone())
                    }
                }
                let ids: Vec<Id> = p.media.values().filter(|m| m.fields.contains_key(&name)).map(|m| m.id).collect();
                for i in ids {
                    let m = p.media_mut(i)?;
                    let v = def.read(&m.fields[&name])?;
                    if v.is_empty() { m.fields.remove(&name) } else { m.fields.insert(name.clone(), v) };
                }
                Ok(())
            })?;
            Ok(with(info, json!({"field": {"name": def.name, "kind": def.kind.id(), "choices": def.choices}})).into())
        }
        "undefine" => {
            let name = a.need("name")?.trim().to_string();
            ensure!(pn_model::drawn::field(&p, &name).is_some(), "there is no field '{name}' of one's own. Fields: {}", p.media_fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", "));
            let (_, info) = app.mutate(a, &format!("Remove field {name}"), |p| {
                p.media_fields.retain(|f| !sys::same_name(&f.name, &name));
                Ok(())
            })?;
            Ok(info.into())
        }
        _ => {
            let cells = a.list("cells");
            ensure!(!cells.is_empty(), "'cells' is required: [{{\"id\": \"media:7\", \"column\": \"scene\", \"value\": \"12\"}}]");
            let todo = cells
                .iter()
                .map(|c| {
                    let id = id_of(&c["id"]).filter(|i| p.media.contains_key(i)).with_context(|| format!("no media {}", c["id"]))?;
                    let col = c["column"].as_str().context("a cell needs column")?;
                    known(col)?;
                    let v = c.get("value").with_context(|| format!("the cell of {} in '{col}' needs value (\"\" empties it)", mid(id)))?;
                    Ok((id, col.to_string(), v.clone()))
                })
                .collect::<Result<Vec<_>>>()?;
            let (_, info) = app.mutate(a, "Edit media table", |p| {
                let q = p.clone();
                for (id, col, v) in &todo {
                    write(&q, p.media_mut(*id)?, col, v).with_context(|| format!("media:{id}"))?
                }
                Ok(())
            })?;
            Ok(with(info, json!({"cells": todo.len()})).into())
        }
    }
}
