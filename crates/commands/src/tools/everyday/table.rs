//! The media pool as a table: columns of one's choice, sorted by several of them, cells that can be written.
use super::*;
use pn_engine::query::{Around, Query};

pub(super) fn tool() -> D {
    D { name: "media_table", title: "Media as a table", zh: "素材表格", core: false, ro: false, destr: false, idem: true, ops: &["columns", "rows", "set"],
        desc: "The media pool as a table. op=columns every column with what it shows and whether it can be written, and the fields of one's own there are ; rows(columns?, text?, bin?, ids?, sort?, limit?, offset?) sort: columns, the first one counts most, \"-rating\" = the largest first; names sort as people do (2 before 10); cells without a value come last ; set(cells:[{id, column, value}]) writes cells, all or nothing and one undo step: name, label, flags, rating, good, keywords, notes, reel, scene, shot, take, camera, space, and field:<name> (your own). text is the search of the pool; name:=x is an exact name, bin:x finds what lies in bins inside x too.",
        schema: || obj(json!({"columns": strs("Columns to show (default name, kind, duration, fps, resolution, camera, rating, used)."), "text": st("Search."), "bin": st("Bin id or name (a smart bin: what it shows)."), "ids": strs("media ids"), "sort": strs("Columns, \"-\" in front turns round."), "cells": objs("[{id, column, value}]"), "limit": int("Most rows (default 200)."), "offset": int("Skip rows.")})), run }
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
fn write(m: &mut MediaItem, col: &str, v: &Value) -> Result<()> {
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
            let x = text()?;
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
            let mut cols = a.strings("columns");
            if cols.is_empty() {
                cols = DEFAULT.iter().map(|c| c.to_string()).collect()
            }
            cols.iter().try_for_each(|c| known(c))?;
            let sort: Vec<(String, bool)> = a.strings("sort").iter().map(|s| s.strip_prefix('-').map_or_else(|| (s.clone(), false), |x| (x.to_string(), true))).collect();
            sort.iter().try_for_each(|c| known(&c.0))?;
            let env = Env::of(&p);
            let ids: Vec<Id> = a.ids("ids", "media")?;
            for i in &ids {
                ensure!(p.media.contains_key(i), "no media:{i}");
            }
            let bin = a.get("bin").map(|v| super::super::media::bin_of(&p, v)).transpose()?;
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
            let (skip, limit) = (a.i64("offset").unwrap_or(0) as usize, a.i64("limit").unwrap_or(200) as usize);
            let out: Vec<Value> = rows.iter().skip(skip).take(limit).map(|m| json!([json!(mid(m.id))].into_iter().chain(cols.iter().map(|c| env.cell(m, c))).collect::<Vec<_>>())).collect();
            let mut head = vec!["id".to_string()];
            head.extend(cols);
            Ok(json!({"total": rows.len(), "columns": head, "rows": out}).into())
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
                for (id, col, v) in &todo {
                    write(p.media_mut(*id)?, col, v).with_context(|| format!("media:{id}"))?
                }
                Ok(())
            })?;
            Ok(with(info, json!({"cells": todo.len()})).into())
        }
    }
}
