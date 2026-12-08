//! Titles that are filled from tables and from what is known of the picture under them (title-data): `title op=from_csv | from_clips | data | data_update |
//! data_release`. What a title was filled with stays with it (`Clip::data`), so that it can be filled again.
use super::*;
use pn_engine::variables::{Scope, expand};
use pn_model::data_of::DataOf;
use pn_model::edit as ed;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) const OPS: [&str; 5] = ["from_csv", "from_clips", "data", "data_update", "data_release"];
/// Encodings of tables: what is found, and those that can be said.
pub(super) const ENCODINGS: &[&str] = &["auto", "utf8", "utf16le", "utf16be", "gb18030", "big5", "shift_jis", "euc_jp", "euc_kr", "windows1252"];
/// Endings of tables.
const TABLES: [&str; 5] = ["csv", "tsv", "tab", "txt", "text"];
const MAX_ROWS: usize = 2000;
const MAX_BYTES: u64 = 16 << 20;
/// Of a mapping: what is no parameter of the title.
const PLACE: [&str; 3] = ["at", "dur", "name"];

pub(super) struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// How its text was read, where neither the file nor anybody says it.
    guess: Option<pn_interchange::ReadAs>,
}
/// The encoding that somebody says a table is in; "" = it is found.
fn stated(a: &Args) -> Result<Option<String>> {
    let Some(e) = a.str("encoding") else { return Ok(None) };
    if e == "auto" {
        return Ok(Some(String::new()));
    }
    ensure!(ENCODINGS.contains(&e), "unknown encoding '{e}'; one of {}", ENCODINGS.join(", "));
    Ok(Some(e.into()))
}
impl Table {
    /// `encoding`: "" = it is found.
    pub(super) fn read(path: &Path, encoding: &str) -> Result<Table> {
        let bytes = pn_base::bounded::read(path, MAX_BYTES).with_context(|| format!("cannot read {}", path.display()))?;
        let stated = if encoding.is_empty() { None } else { Some(super::interchange::encoding(encoding)?) };
        let mut all = pn_interchange::cells_as(&bytes, stated)?.into_iter();
        let mut columns: Vec<String> = all.next().context("the table is empty")?.iter().map(|c| c.trim().trim_start_matches('\u{feff}').to_string()).collect();
        while columns.last().is_some_and(String::is_empty) {
            columns.pop();
        }
        ensure!(!columns.is_empty(), "the first line of {} names no columns", path.display());
        for (i, c) in columns.iter().enumerate() {
            ensure!(c.is_empty() || !columns[..i].iter().any(|o| same(o, c)), "two columns of {} are called '{c}'", path.display())
        }
        let rows: Vec<Vec<String>> = all.filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
        let guess = pn_interchange::read_as(&bytes, stated).ok().filter(|r| r.guessed());
        Ok(Table { columns, rows, guess })
    }
    /// How it was read, where that is a guess, and what it can be besides (`encoding`).
    fn say(&self, o: &mut Value) {
        if let Some(g) = &self.guess {
            o["encoding"] = json!(g.said());
            o["encodings"] = json!(g.others.iter().map(|e| super::interchange::encoding_id(*e)).collect::<Vec<_>>())
        }
    }
    fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| !c.is_empty() && same(c, name))
    }
    fn cell(&self, row: usize, col: usize) -> &str {
        self.rows.get(row).and_then(|r| r.get(col)).map_or("", |c| c.trim())
    }
    /// The row that a title was filled from.
    fn find(&self, d: &DataOf) -> Result<usize> {
        if d.key.is_empty() {
            let n: usize = d.row.parse().ok().filter(|n| *n >= 1).context("its row is not known")?;
            ensure!(n <= self.rows.len(), "the table has {} rows, not {n}", self.rows.len());
            return Ok(n - 1);
        }
        let c = self.column(&d.key).with_context(|| format!("the table has no column '{}' any more", d.key))?;
        let mut hits = (0..self.rows.len()).filter(|r| self.cell(*r, c) == d.row);
        let r = hits.next().with_context(|| format!("no row has '{}' in the column '{}' any more", d.row, d.key))?;
        ensure!(hits.next().is_none(), "several rows have '{}' in the column '{}'", d.row, d.key);
        Ok(r)
    }
}
fn same(a: &str, b: &str) -> bool {
    // (however somebody spells colour)
    let word = |t: &str| t.trim().to_lowercase().replace("colour", "color");
    word(a) == word(b)
}
/// Columns stand for words of their own while a text is filled.
fn own_word(i: usize) -> String {
    format!("column_{i}_of_the_table")
}
/// A text with the cells of a row in the place of its words; other words are those of everywhere.
fn filled(text: &str, t: Option<(&Table, usize)>, s: &Scope) -> Result<String> {
    let Some((t, row)) = t else { return expand(text, s) };
    let mut p = s.project.map(Project::clone).unwrap_or_default();
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") {
            out.push_str("{{");
            rest = &tail[2..];
            continue;
        }
        let Some(end) = tail.find('}') else {
            out.push_str(tail);
            rest = "";
            break;
        };
        let body = &tail[1..end];
        let (head, more) = body.split_once('|').map_or((body, None), |(h, m)| (h, Some(m)));
        match t.column(head) {
            Some(c) => {
                p.vars.insert(own_word(c), t.cell(row, c).to_string());
                out.push_str(&match more {
                    Some(m) => format!("{{{}|{m}}}", own_word(c)),
                    None => format!("{{{}}}", own_word(c)),
                })
            }
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    let s = Scope { project: Some(&p), ..*s };
    expand(&out, &s).map_err(|e| {
        let e = format!("{e:#}");
        // (the words there are, are the columns first)
        if e.contains("there is no word") { anyhow!("{}; columns: {}", e.split(". Words").next().unwrap_or(&e).replace("_of_the_table", ""), t.columns.join(", ")) } else { anyhow!("{e}") }
    })
}
/// What a mapping says of a field: a column by its name, or a text with words.
fn template(v: &Value, t: Option<&Table>, k: &str) -> Result<String> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        v => bail!("mapping: {k} is a column or a text, not {v}"),
    };
    Ok(match t.and_then(|t| t.column(&s)) {
        Some(i) => format!("{{{}}}", t.map_or("", |t| &t.columns[i])),
        None => s,
    })
}
/// Fields in the order that they are set in: the words first.
fn mapping(a: &Args, t: Option<&Table>) -> Result<BTreeMap<String, String>> {
    let m = a.get("mapping").and_then(Value::as_object).context("mapping: {\"text\": \"Name\", ...}: parameter -> column, or a text with words in braces")?;
    ensure!(!m.is_empty(), "mapping is empty");
    m.iter().map(|(k, v)| Ok((k.clone(), template(v, t, k)?))).collect()
}
/// A parameter by its id or by its name, in either language.
fn param(p: &Project, c: &Clip, k: &str) -> Result<&'static pn_model::params::ParamDef> {
    let s = pn_model::links::own_schema(p, c).with_context(|| format!("clip:{} has no fields", c.id))?;
    s.def(k)
        .or_else(|| s.defs.iter().find(|d| same(d.en, k) || same(d.zh, k)))
        .with_context(|| format!("'{k}' is no field of {}; it has {}", if c.name.is_empty() { format!("clip:{}", c.id) } else { c.name.clone() }, s.defs.iter().take(60).map(|d| d.id).collect::<Vec<_>>().join(", ")))
}
/// One field of a title or a graphic.
fn put(p: &Project, seq: &Sequence, c: &mut Clip, k: &str, text: &str) -> Result<()> {
    let d = param(p, c, k)?;
    if c.kind == ClipKind::Title && d.id == "text" {
        super::titles::set_text(c, text);
        return Ok(());
    }
    let s = pn_model::links::own_schema(p, c).context("fields")?;
    if text.is_empty() {
        // (an empty cell says nothing: the value of the preset stays)
        if d.ty == pn_model::ParamType::Str {
            c.gen_params.set_text(d.id, "")
        }
        return Ok(());
    }
    let v = match d.ty {
        pn_model::ParamType::Str => json!(text),
        _ => text.parse::<f64>().map_or_else(|_| if text.starts_with('[') { serde_json::from_str(text).unwrap_or(json!(text)) } else { json!(text) }, |x| json!(x)),
    };
    value::set(&mut c.gen_params, s, d.id, &v, None, Some(seq)).map_err(|e| anyhow!("{k}: {e:#}"))
}
/// The footage a title speaks about, and the words of that: the shot that it was made over, for as long as it lies over it; else the uppermost that is seen under it.
fn under<'a>(p: &'a Project, q: &'a Sequence, c: &Clip, d: &DataOf) -> (Option<&'a Clip>, Option<&'a MediaItem>) {
    let its = q.clip(d.over).map(|x| &**x).filter(|x| x.kind == ClipKind::Media && x.start < c.end() && c.start < x.end());
    let solo = q.video.iter().any(|t| t.solo);
    let below = q.video.iter().position(|t| t.clips.iter().any(|x| x.id == c.id)).unwrap_or(q.video.len());
    let footage = |t: &'a TrackRef| t.at(c.start).map(|x| &**x.1).filter(|x| x.kind == ClipKind::Media && x.enabled && !t.muted && (!solo || t.solo));
    let u = its.or_else(|| q.video[..below].iter().rev().chain(q.video[below..].iter().rev()).find_map(footage));
    (u, u.and_then(|u| p.media.get(&u.media)).map(|m| &**m))
}
/// Which of how many a title is: as it was made; of one that does not know it (an older version made it) among those of its timeline that are filled alike.
fn number(seq: &Sequence, c: &Clip, d: &DataOf) -> (i64, i64) {
    if d.index > 0 {
        return (d.index as i64, d.count as i64);
    }
    let alike = |x: &Clip| x.data.as_ref().is_some_and(|o| (&o.path, &o.key, &o.fields) == (&d.path, &d.key, &d.fields));
    let mut v: Vec<(Time, Id)> = seq.video.iter().flat_map(|t| &t.clips).filter(|x| alike(x)).map(|x| (x.start, x.id)).collect();
    v.sort();
    (v.iter().position(|x| x.1 == c.id).map_or(1, |i| i as i64 + 1), v.len() as i64)
}
fn now() -> u64 {
    crate::versions::unix_now()
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "from_csv" => from_csv(app, c, a),
        "from_clips" => from_clips(app, c, a),
        "data" => told(app, a),
        "data_update" => update(app, a),
        _ => release(app, a),
    }
}
/// One title is made, as `title op=add` and `op=template_apply` make it.
fn one(app: &App, c: &Ctx, a: &Args, seq: Id, at: Value, dur: Option<Value>, track: Option<&str>, text: Option<&String>) -> Result<Id> {
    let mut args = json!({"at": at, "timeline": format!("timeline:{seq}")});
    if let Some(d) = dur {
        args["dur"] = d
    }
    if let Some(t) = track {
        args["track"] = json!(t)
    }
    if let Some(v) = a.get("values") {
        args["values"] = v.clone()
    }
    let o = match a.str("template") {
        Some(t) => {
            args["op"] = json!("template_apply");
            args["name"] = json!(t);
            app.call(c, "title", args)?
        }
        None => {
            args["op"] = json!("add");
            args["text"] = json!(text.filter(|t| !t.trim().is_empty()).map_or(" ", |t| t));
            args["preset"] = json!(a.str("preset").unwrap_or("basic"));
            app.call(c, "title", args)?
        }
    };
    o.json["clip"].as_str().and_then(id_of_text).context("no title was placed")
}
/// A title that is to be made: what it is called in a message, from where to where it lies.
struct Place {
    of: String,
    from: Time,
    to: Time,
}
/// From where to where a title lies that is put there for so long (as `one` puts it: on whole frames).
fn span(p: &Project, seq: &Sequence, at: Time, dur: Time) -> Result<(Time, Time)> {
    let mut p = Project::clone(p);
    let s = ed::SourceSpec { kind: ClipKind::Title, generator: "basic".into(), src_in: Some(Time::ZERO), src_out: Some(dur), ..Default::default() };
    let r = ed::place(&mut p, seq.id, &s, ed::PlaceMode::PlaceOnTop, at, None, None, None)?;
    Ok((r.start, r.end))
}
/// How long one is that says nothing of it.
fn usual(a: &Args) -> Result<Time> {
    match a.str("template") {
        Some(t) => super::title_templates::usual(&Args::new(json!({"name": t}))?),
        None => Ok(Time::SECOND * 5),
    }
}
/// A track that is named has room for all of them, or nothing is made: none takes the place of another one, or of what lies there.
fn room(seq: &Sequence, track: Option<Id>, places: &[Place]) -> Result<()> {
    let Some((i, t)) = track.and_then(|id| seq.video.iter().enumerate().find(|t| t.1.id == id)) else { return Ok(()) };
    let mut no = vec![];
    for (k, x) in places.iter().enumerate() {
        let over = |from: Time, to: Time| from < x.to && to > x.from;
        let who = t.clips.iter().find(|c| over(c.start, c.end())).map(|c| format!("clip:{} '{}'", c.id, c.name)).or_else(|| places[..k].iter().find(|y| over(y.from, y.to)).map(|y| y.of.clone()));
        if let Some(w) = who {
            no.push(format!("{} ({} to {}, where {w} is)", x.of, tc(seq, x.from), tc(seq, x.to)))
        }
    }
    let some = no.iter().take(20).cloned().collect::<Vec<_>>().join(", ");
    ensure!(no.is_empty(), "track V{} has no room for {} of {} titles: {some}{}. Nothing was made; without track each goes to one that has room", i + 1, no.len(), places.len(), if no.len() > 20 { ", …" } else { "" });
    Ok(())
}
/// Everything that was made is there, as long as it was made.
fn all_there(app: &App, seq: Id, made: &[(Id, Time, Time)]) -> Result<()> {
    let p = app.project();
    let q = p.seq(seq).context("timeline")?;
    for (id, from, to) in made {
        ensure!(q.clip(*id).is_some_and(|c| (c.start, c.end()) == (*from, *to)), "clip:{id} was taken the place of by another title");
    }
    Ok(())
}
fn id_of_text(s: &str) -> Option<Id> {
    s.strip_prefix("clip:")?.parse().ok()
}
fn from_csv(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let path = abs_path(a.need("path")?);
    let encoding = stated(a)?.unwrap_or_default();
    let t = Table::read(&path, &encoding)?;
    let map = mapping(a, Some(&t))?;
    let fields: BTreeMap<String, String> = map.iter().filter(|x| !PLACE.contains(&x.0.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    ensure!(!fields.is_empty(), "mapping names no field of a title: text, size, color, ...");
    let key = match a.str("key") {
        Some(k) => Some(t.column(k).with_context(|| format!("there is no column '{k}'; there are {}", t.columns.join(", ")))?),
        None => None,
    };
    let wanted: Vec<usize> = match a.get("rows") {
        None => (0..t.rows.len()).collect(),
        Some(Value::Array(l)) => l
            .iter()
            .map(|v| v.as_u64().filter(|n| *n >= 1 && *n as usize <= t.rows.len()).map(|n| n as usize - 1).with_context(|| format!("rows: 1 to {}, not {v}", t.rows.len())))
            .collect::<Result<_>>()?,
        Some(v) => bail!("rows: a list of numbers from 1, not {v}"),
    };
    ensure!(!wanted.is_empty(), "the table has no rows");
    ensure!(wanted.len() <= MAX_ROWS, "{} rows are more than {MAX_ROWS}", wanted.len());
    let gap = a.dur("gap", seq.rate)?.unwrap_or(Time::ZERO);
    let dur = a.dur("dur", seq.rate)?;
    let start = a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq));
    let p = app.project();
    let scope = |i: usize, n: usize| Scope { project: Some(&p), timeline: Some(&seq), index: i as i64 + 1, count: n as i64, now: now(), ..Default::default() };
    // what can be wrong with a row is found before anything is made
    let mut rows = vec![];
    let mut empty = vec![];
    for (i, r) in wanted.iter().enumerate() {
        let s = scope(i, wanted.len());
        let f: BTreeMap<&str, String> = map.iter().map(|(k, x)| Ok((k.as_str(), filled(x, Some((&t, *r)), &s).map_err(|e| anyhow!("{k}, row {}: {e:#}", r + 1))?))).collect::<Result<_>>()?;
        if f.iter().all(|x| PLACE.contains(x.0) || x.1.trim().is_empty()) {
            empty.push(r + 1);
            continue;
        }
        if let Some(k) = key {
            ensure!(!t.cell(*r, k).is_empty(), "row {} has nothing in the column '{}'", r + 1, t.columns[k]);
            ensure!(!rows.iter().any(|x: &(usize, BTreeMap<&str, String>, usize)| t.cell(x.0, k) == t.cell(*r, k)), "several rows have '{}' in the column '{}': a key is of one row", t.cell(*r, k), t.columns[k])
        }
        rows.push((*r, f, i))
    }
    ensure!(!rows.is_empty(), "every row is empty in the columns that are mapped");
    let name = path.to_string_lossy().into_owned();
    let named = a.track("track", &seq)?;
    let usual = usual(a)?;
    let has = |f: &BTreeMap<&str, String>, k: &str| f.get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    // where each of them lies
    let (mut places, mut how, mut at) = (vec![], vec![], start);
    for (r, f, _) in &rows {
        let when = has(f, "at").map_or_else(|| json!(at.secs()), |v| json!(v));
        let long = has(f, "dur").map(|v| v.parse::<f64>().map_or_else(|_| json!(v), |x| json!(x))).or(dur.map(|d| json!(d.secs())));
        let lies = || -> Result<(Time, Time)> {
            let mut x = json!({"at": when});
            if let Some(d) = &long {
                x["dur"] = d.clone()
            }
            let x = Args::new(x)?;
            span(&p, &seq, x.time("at", app, &seq)?.unwrap_or(at), x.dur("dur", seq.rate)?.unwrap_or(usual))
        };
        let (from, to) = lies().map_err(|e| anyhow!("row {}: {e:#}", r + 1))?;
        places.push(Place { of: format!("row {}", r + 1), from, to });
        how.push(long);
        at = to + gap
    }
    room(&seq, named, &places)?;
    let (made, info) = app.batch(a, "Titles from table", || {
        let (mut made, mut lie) = (vec![], vec![]);
        // (without a name: the track of the one before, while there is room on it)
        let mut lane: Option<Id> = None;
        for (n, (r, f, i)) in rows.iter().enumerate() {
            super::produce::cancel(c)?;
            (c.progress)(n as f64 / rows.len() as f64, "titles");
            let (when, long) = (json!(places[n].from.secs()), how[n].clone());
            let track = match (named, lane) {
                (Some(t), _) => Some(format!("track:{t}")),
                (None, Some(t)) => {
                    let q = app.project().seq(seq.id).cloned().context("timeline")?;
                    let free = |x: &TrackRef| x.clips.iter().all(|c| c.end() <= places[n].from || c.start >= places[n].to);
                    q.video.iter().any(|x| x.id == t && !x.locked && free(x)).then(|| format!("track:{t}"))
                }
                _ => None,
            };
            let id = one(app, c, a, seq.id, when, long, track.as_deref(), f.get("text")).map_err(|e| anyhow!("row {}: {e:#}", r + 1))?;
            let d = DataOf { path: name.clone(), key: key.map_or(String::new(), |k| t.columns[k].clone()), row: key.map_or_else(|| (r + 1).to_string(), |k| t.cell(*r, k).to_string()), encoding: encoding.clone(), index: *i as u32 + 1, count: wanted.len() as u32, over: 0, fields: fields.clone() };
            let clip_name = has(f, "name");
            let quiet = Args::new(json!({"op": "from_csv"}))?;
            let (end, _) = app.mutate(&quiet, "Titles from table", |p| {
                let before = p.clone();
                let q = before.seq(seq.id).context("timeline")?;
                let c = p.clip_mut(seq.id, id)?;
                for k in fields.keys() {
                    put(&before, q, c, k, &f[k.as_str()]).map_err(|e| anyhow!("row {}: {e:#}", r + 1))?
                }
                if let Some(n) = &clip_name {
                    c.name = n.chars().take(200).collect()
                }
                c.data = Some(Arc::new(d));
                Ok(c.end())
            })?;
            let q = app.project().seq(seq.id).cloned().context("timeline")?;
            if !map.contains_key("at") {
                lane = q.video.iter().find(|t| t.clips.iter().any(|c| c.id == id)).map(|t| t.id)
            }
            ensure!(end == places[n].to, "row {}: it lies elsewhere than it should", r + 1);
            lie.push((id, places[n].from, end));
            made.push(json!({"clip": cid(id), "row": r + 1}))
        }
        all_there(app, seq.id, &lie)?;
        Ok(made)
    })?;
    let mut o = with(info, json!({"clips": made, "count": made.len(), "columns": t.columns}));
    if !empty.is_empty() {
        o["empty_rows"] = json!(empty)
    }
    t.say(&mut o);
    chosen(app, &path);
    Ok(o.into())
}
/// Somebody has named this table for this film.
fn chosen(app: &App, path: &Path) {
    if !DRY.get() && !App::on_a_draft() {
        pn_engine::carry::here::chosen(&app.project(), path)
    }
}
/// Tables that titles of a timeline (these, or all) are filled from, and that neither lie with the film nor were chosen on this Mac: the person is asked before they are read.
pub fn strange(p: &Project, seq: &Sequence, clips: Option<&[Id]>) -> Vec<String> {
    let of = |c: &&ClipRef| clips.is_none_or(|v| v.contains(&c.id));
    let mut v: Vec<String> = seq.video.iter().flat_map(|t| &t.clips).filter(of).filter_map(|c| c.data.as_ref()).map(|d| d.path.clone()).filter(|f| Path::new(f).is_absolute() && TABLES.contains(&file_ext(f).as_str()) && !pn_engine::carry::here::is_its_own(p, Path::new(f))).collect();
    v.sort();
    v.dedup();
    v
}
/// A title over each of these clips, filled with what is known of it.
fn from_clips(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let map = mapping(a, None)?;
    for k in ["at", "dur"] {
        ensure!(!map.contains_key(k), "mapping: {k} is of tables; these titles lie over their clips")
    }
    let ids = a.need_clips("clips", app, &seq)?;
    let mut list: Vec<ClipRef> = seq.video.iter().flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id) && c.kind == ClipKind::Media).cloned().collect();
    list.sort_by_key(|c| (c.start, c.id));
    ensure!(!list.is_empty(), "none of these clips is footage");
    ensure!(list.len() <= MAX_ROWS, "{} clips are more than {MAX_ROWS}", list.len());
    let p = app.project();
    let dur = a.dur("dur", seq.rate)?;
    let fields: BTreeMap<String, String> = map.iter().filter(|x| !PLACE.contains(&x.0.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    ensure!(!fields.is_empty(), "mapping names no field of a title: text, size, color, ...");
    let mut rows = vec![];
    for (i, k) in list.iter().enumerate() {
        let m = p.media.get(&k.media).map(|m| &**m);
        let s = Scope { project: Some(&p), timeline: Some(&seq), clip: Some(k), media: m, index: i as i64 + 1, count: list.len() as i64, now: now() };
        let f: BTreeMap<&str, String> = map.iter().map(|(x, t)| Ok((x.as_str(), expand(t, &s).map_err(|e| anyhow!("{x}, clip:{}: {e:#}", k.id))?))).collect::<Result<_>>()?;
        rows.push((k, f))
    }
    let named = a.track("track", &seq)?;
    let mut places = vec![];
    for (k, _) in &rows {
        let (from, to) = span(&p, &seq, k.start, dur.map_or(k.dur, |d| d.min(k.dur)))?;
        places.push(Place { of: format!("the one over clip:{}", k.id), from, to })
    }
    room(&seq, named, &places)?;
    let (made, info) = app.batch(a, "Titles from clips", || {
        let (mut made, mut lie) = (vec![], vec![]);
        for (n, (k, f)) in rows.iter().enumerate() {
            super::produce::cancel(c)?;
            (c.progress)(n as f64 / rows.len() as f64, "titles");
            let long = dur.map_or(k.dur, |d| d.min(k.dur));
            let id = one(app, c, a, seq.id, json!(k.start.secs()), Some(json!(long.secs())), a.str("track"), f.get("text")).map_err(|e| anyhow!("clip:{}: {e:#}", k.id))?;
            let quiet = Args::new(json!({"op": "from_clips"}))?;
            app.mutate(&quiet, "Titles from clips", |p| {
                let before = p.clone();
                let q = before.seq(seq.id).context("timeline")?;
                let c = p.clip_mut(seq.id, id)?;
                for x in fields.keys() {
                    put(&before, q, c, x, &f[x.as_str()])?
                }
                if let Some(x) = f.get("name") {
                    c.name = x.chars().take(200).collect()
                }
                c.data = Some(Arc::new(DataOf { index: n as u32 + 1, count: rows.len() as u32, over: k.id, fields: fields.clone(), ..Default::default() }));
                Ok(())
            })?;
            lie.push((id, places[n].from, places[n].to));
            made.push(json!({"clip": cid(id), "over": cid(k.id)}))
        }
        all_there(app, seq.id, &lie)?;
        Ok(made)
    })?;
    Ok(with(info, json!({"clips": made, "count": made.len()})).into())
}
/// Titles that are filled from somewhere: those that are named, else all of the timeline.
fn of(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<ClipRef>> {
    let named = a.get("clips").is_some();
    let ids = if named { a.need_clips("clips", app, seq)? } else { vec![] };
    let v: Vec<ClipRef> = seq.video.iter().flat_map(|t| &t.clips).filter(|c| c.data.is_some() && (!named || ids.contains(&c.id))).cloned().collect();
    ensure!(!named || !v.is_empty(), "none of these titles is filled from a table or from clips");
    Ok(v)
}
fn told(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    // (a table by itself: what it has)
    if let Some(p) = a.str("path") {
        let t = Table::read(&abs_path(p), &stated(a)?.unwrap_or_default())?;
        let first: Vec<&Vec<String>> = t.rows.iter().take(3).collect();
        let mut o = json!({"columns": t.columns, "rows": t.rows.len(), "first": first});
        t.say(&mut o);
        return Ok(o.into());
    }
    let v: Vec<Value> = of(app, a, &seq)?
        .iter()
        .filter_map(|c| {
            let d = c.data.as_ref()?;
            let mut o = json!({"clip": cid(c.id), "fields": d.fields});
            if d.path.is_empty() {
                o["from"] = json!("clips");
                if let Some(x) = under(&app.project(), &seq, c, d).0 {
                    o["over"] = json!(cid(x.id))
                }
            } else {
                (o["from"], o["row"]) = (json!(d.path), json!(d.row));
                if !d.key.is_empty() {
                    o["key"] = json!(d.key)
                }
                if !d.encoding.is_empty() {
                    o["encoding"] = json!(d.encoding)
                }
            }
            Some(o)
        })
        .collect();
    Ok(json!({"titles": v}).into())
}
fn update(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let list = of(app, a, &seq)?;
    ensure!(!list.is_empty(), "no title of this timeline is filled from a table or from clips");
    let given = a.str("path").map(abs_path);
    let said = stated(a)?;
    let mut tables: BTreeMap<(String, String), Result<Table, String>> = BTreeMap::new();
    let (mut new, mut missing, mut same) = (vec![], vec![], 0);
    for c in &list {
        let Some(d) = c.data.clone() else { continue };
        let (index, count) = number(&seq, c, &d);
        // (of a table as it was made: what lies under it is no matter of its)
        let (k, m) = if d.path.is_empty() { under(&p, &seq, c, &d) } else { (None, None) };
        let s = Scope { project: Some(&p), timeline: Some(&seq), clip: d.path.is_empty().then(|| k.unwrap_or(c)), media: m, index, count, now: now() };
        let path = if d.path.is_empty() { String::new() } else { given.as_ref().map_or(d.path.clone(), |g| g.to_string_lossy().into_owned()) };
        let encoding = if d.path.is_empty() { String::new() } else { said.clone().unwrap_or_else(|| d.encoding.clone()) };
        let one = || -> Result<Clip> {
            let t = if path.is_empty() {
                None
            } else {
                // (a project that came from another Mac)
                ensure!(Path::new(&path).is_absolute(), "where {path} lies is not known: say path");
                // (whoever wrote the film: what it calls a table is one by its name, else the words of any file would come into it)
                ensure!(a.get("path").is_some() || TABLES.contains(&file_ext(&path).as_str()), "{path} is no table by its name ({}): say path", TABLES.join(", "));
                // (and one that the film alone names holds words of this Mac that nobody has chosen for it)
                ensure!(a.get("path").is_some() || pn_engine::carry::here::is_its_own(&p, Path::new(&path)), "{path} does not lie with the film, and nobody has chosen it on this Mac: its words would come into the film. Say path, if it is meant");
                let t = tables.entry((path.clone(), encoding.clone())).or_insert_with(|| Table::read(Path::new(&path), &encoding).map_err(|e| format!("{e:#}")));
                let t = t.as_ref().map_err(|e| anyhow!("{e}"))?;
                Some((t, t.find(&d)?))
            };
            let mut n = Clip::clone(c);
            let name = n.name.clone();
            let before = c.gen_params.text("text").lines().next().unwrap_or("").chars().take(40).collect::<String>();
            for (f, x) in &d.fields {
                put(&p, &seq, &mut n, f, &filled(x, t, &s)?)?
            }
            // a name of one's own stays
            if name != before {
                n.name = name
            }
            n.data = Some(Arc::new(DataOf { path: path.clone(), encoding: encoding.clone(), ..DataOf::clone(&d) }));
            Ok(n)
        };
        match { one }() {
            Ok(n) if n == **c => same += 1,
            Ok(n) => new.push(n),
            Err(e) => missing.push(json!({"clip": cid(c.id), "why": format!("{e:#}")})),
        }
    }
    if let Some(g) = given.as_ref().filter(|_| !new.is_empty() || same > 0) {
        chosen(app, g)
    }
    let o = json!({"updated": new.iter().map(|c| cid(c.id)).collect::<Vec<_>>(), "same": same, "left": missing});
    if new.is_empty() {
        if same == 0 && let Some(m) = missing.first() {
            bail!("{}: {}", m["clip"].as_str().unwrap_or(""), m["why"].as_str().unwrap_or(""))
        }
        return Ok(o.into());
    }
    let ((), info) = app.mutate(a, "Update titles", |p| {
        for n in &new {
            *p.clip_mut(seq.id, n.id)? = n.clone()
        }
        Ok(())
    })?;
    Ok(with(info, o).into())
}
fn release(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let list = of(app, a, &seq)?;
    ensure!(!list.is_empty(), "no title of this timeline is filled from a table or from clips");
    let ((), info) = app.mutate(a, "Release titles", |p| {
        for c in &list {
            p.clip_mut(seq.id, c.id)?.data = None
        }
        Ok(())
    })?;
    Ok(with(info, json!({"clips": list.iter().map(|c| cid(c.id)).collect::<Vec<_>>()})).into())
}
