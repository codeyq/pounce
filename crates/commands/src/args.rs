//! Argument parsing shared by every tool: ids, times, selectors.
use crate::App;
use pn_base::*;
use pn_model::*;
use serde_json::{Map, Value, json};

/// "clip:12", "c12", "12", "timeline:3", "V2" (track labels are resolved separately).
pub fn parse_id(s: &str) -> Option<Id> {
    // "12" or "kind:12". A name such as "C0011" is not an id: it would silently mean another object.
    let s = s.trim();
    let d = match s.split_once(':') {
        Some((kind, d)) if !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') => d,
        Some(_) => return None,
        None => s,
    };
    d.bytes().all(|b| b.is_ascii_digit()).then(|| d.parse().ok()).flatten().filter(|i| *i > 0)
}
pub fn id_of(v: &Value) -> Option<Id> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => parse_id(s),
        _ => None,
    }
}

#[cfg(test)]
thread_local! {
    /// Arguments that this thread's command has looked at (`uses::tests`).
    pub(crate) static READ: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
}
pub struct Args {
    pub(crate) v: Value,
    /// It was called inside of a rehearsal that began outside of it (a batch, a recipe, `command_run`): what it does to the project goes on the draft that
    /// is thrown away, what it does besides it leaves out.
    pub(crate) within_rehearsal: bool,
}
impl Args {
    pub fn new(v: Value) -> Result<Args> {
        ensure!(v.is_object(), "arguments must be a JSON object");
        Ok(Args { v, within_rehearsal: false })
    }
    /// The call that this one runs in is a rehearsal, whatever its own arguments say.
    pub(crate) fn rehearse(&mut self) {
        if self.bool("dry_run") != Some(true) {
            self.v["dry_run"] = json!(true);
            self.within_rehearsal = true;
        }
    }
    pub fn map(&self) -> &Map<String, Value> {
        self.v.as_object().unwrap()
    }
    pub fn raw(&self) -> &Value {
        &self.v
    }
    pub fn get(&self, k: &str) -> Option<&Value> {
        #[cfg(test)]
        READ.with_borrow_mut(|r| r.insert(k.to_string()));
        self.v.get(k).filter(|v| !v.is_null())
    }
    pub fn str(&self, k: &str) -> Option<&str> {
        self.get(k).and_then(Value::as_str)
    }
    pub fn need(&self, k: &str) -> Result<&str> {
        self.str(k).with_context(|| format!("missing string argument '{k}'"))
    }
    pub fn op(&self) -> &str {
        self.str("op").unwrap_or("")
    }
    pub fn f64(&self, k: &str) -> Option<f64> {
        match self.get(k)? {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn i64(&self, k: &str) -> Option<i64> {
        match self.get(k)? {
            Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn u32(&self, k: &str) -> Option<u32> {
        self.i64(k).and_then(|v| u32::try_from(v).ok())
    }
    pub fn bool(&self, k: &str) -> Option<bool> {
        match self.get(k)? {
            Value::Bool(b) => Some(*b),
            Value::String(s) => match s.as_str() {
                "true" | "yes" | "on" | "1" => Some(true),
                "false" | "no" | "off" | "0" => Some(false),
                _ => None,
            },
            Value::Number(n) => n.as_f64().map(|f| f != 0.0),
            _ => None,
        }
    }
    pub fn list(&self, k: &str) -> Vec<Value> {
        match self.get(k) {
            None => vec![],
            Some(Value::Array(a)) => a.clone(),
            Some(v) => vec![v.clone()],
        }
    }
    /// Name of the undo step: what the caller gave, if it says something.
    pub fn label<'a>(&'a self, own: &'a str) -> &'a str {
        self.str("label").filter(|l| !blank(l)).unwrap_or(own)
    }
    pub fn strings(&self, k: &str) -> Vec<String> {
        self.list(k).iter().filter_map(|v| v.as_str().map(str::to_string)).collect()
    }
    /// Ids of one kind ("media:7" or 7); the address of something else is a mistake, not a number.
    pub fn ids(&self, k: &str, kind: &str) -> Result<Vec<Id>> {
        let one = |v: &Value| {
            let other = v.as_str().and_then(|s| s.split_once(':')).is_some_and(|(p, _)| p.trim() != kind);
            id_of(v).filter(|_| !other).with_context(|| format!("'{k}': {v} is not a {kind}; use e.g. \"{kind}:7\""))
        };
        self.list(k).iter().map(one).collect()
    }
    pub fn id(&self, k: &str) -> Result<Id> {
        let v = self.get(k).with_context(|| format!("missing '{k}' (an id such as clip:12)"))?;
        id_of(v).with_context(|| format!("'{k}': cannot read {v} as an id; use e.g. \"clip:12\" or 12"))
    }
    pub fn opt_id(&self, k: &str) -> Result<Option<Id>> {
        match self.get(k) {
            None => Ok(None),
            Some(_) => self.id(k).map(Some),
        }
    }
    /// Duration argument (no base): seconds, "12f", "1.5s", "00:00:01:12".
    pub fn dur(&self, k: &str, r: FrameRate) -> Result<Option<Time>> {
        self.get(k)
            .map(|v| {
                parse_dur(v, r).with_context(|| format!("{}; use seconds (1.5), frames (\"36f\") or timecode", crate::reasons::time(k, v, r, "a duration")))
            })
            .transpose()
    }
    pub fn time(&self, k: &str, app: &App, seq: &Sequence) -> Result<Option<Time>> {
        self.get(k).map(|v| parse_time(v, app, seq).with_context(|| crate::reasons::time(k, v, seq.rate, "a time"))).transpose()
    }
    pub fn need_time(&self, k: &str, app: &App, seq: &Sequence) -> Result<Time> {
        self.time(k, app, seq)?
            .with_context(|| format!("missing time argument '{k}' (seconds, \"120f\", timecode, \"playhead\", \"marker:name\", \"+12f\")"))
    }
    /// One or many clips: ids, or a selector string. What names no clip is refused, also beside others that do.
    pub fn clips(&self, k: &str, app: &App, seq: &Sequence) -> Result<Vec<Id>> {
        let (out, none) = self.gather(k, app, seq, &mut |s| select(app, seq, s))?;
        none.first().map_or(Ok(out), |x| Err(crate::there::no_match(k, Some(x), seq)))
    }
    /// The clips that selectors and phrases name, the ones that fit nothing, and how each came to that.
    pub fn clips_told(&self, k: &str, app: &App, seq: &Sequence) -> Result<(Vec<Id>, Vec<String>, Vec<Value>)> {
        let mut why = vec![];
        let (out, none) = self.gather(k, app, seq, &mut |s| {
            let mut told = vec![];
            let v = select_told(app, seq, s, &mut told)?;
            why.push(json!({"selector": s, "terms": told}));
            Ok(v)
        })?;
        Ok((out, none, why))
    }
    fn gather(&self, k: &str, app: &App, seq: &Sequence, pick: &mut dyn FnMut(&str) -> Result<Vec<Id>>) -> Result<(Vec<Id>, Vec<String>)> {
        let (mut out, mut none) = (vec![], vec![]);
        for v in self.list(k) {
            match clip_id(&v) {
                Some(i) => {
                    if seq.clip(i).is_none() {
                        return Err(no_clip(&app.project(), seq, i));
                    }
                    out.push(i)
                }
                _ => {
                    let s = v.as_str().with_context(|| format!("'{k}': {v} is not a clip id or selector"))?;
                    let hit = pick(s)?;
                    if hit.is_empty() {
                        none.push(s.to_string())
                    }
                    out.extend(hit)
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|i| seen.insert(*i));
        Ok((out, none))
    }
    pub fn need_clips(&self, k: &str, app: &App, seq: &Sequence) -> Result<Vec<Id>> {
        let v = self.clips(k, app, seq)?;
        if v.is_empty() {
            return Err(crate::there::no_match(k, None, seq));
        }
        Ok(v)
    }
    pub fn clip(&self, k: &str, app: &App, seq: &Sequence) -> Result<Id> {
        let v = self.need_clips(k, app, seq)?;
        ensure!(v.len() == 1, "'{k}' must name exactly one clip, it matched {}", v.len());
        Ok(v[0])
    }
    /// Track by id ("track:5") or label ("V2", "A1", "S1").
    pub fn track(&self, k: &str, seq: &Sequence) -> Result<Option<Id>> {
        self.get(k).map(|v| track_of(v, seq)).transpose()
    }
    pub fn tracks(&self, k: &str, seq: &Sequence) -> Result<Vec<Id>> {
        self.list(k).iter().map(|v| track_of(v, seq)).collect()
    }
}
/// (another name, what it is called here). Read when the tool has the second and not the first.
pub const OTHER_NAMES: &[(&str, &str)] = &[
    ("duration", "dur"), ("length", "dur"), ("time", "at"), ("start", "from"), ("begin", "from"), ("end", "to"), ("offset", "dt"), ("offset", "delta"), ("delta", "dt"), ("dt", "delta"), ("clip", "clips"),
    ("clips", "clip"), ("id", "ids"), ("media", "ids"), ("ids", "media"), ("media_ids", "ids"), ("sequence", "timeline"), ("seq", "timeline"), ("file", "path"), ("filename", "path"), ("output", "path"),
    ("job_id", "job"), ("replace", "overwrite"), ("param", "params"), ("effect", "type"), ("color", "value"), ("rate", "speed"),
    ("path", "lut"), ("in", "lut_input"), ("out", "lut_output"),
];
/// The same for operations whose tool has an argument of the other name for other operations (tool, operations, another name, what it is called here).
pub const OTHER_NAMES_OF: &[(&str, &[&str], &str, &str)] =
    &[("color_manage", &["input", "input_lut", "rule_set"], "path", "lut"), ("color_manage", &["input", "input_lut"], "media", "ids"),
        ("variant", &["create"], "aspect", "shape"), ("variant", &["create"], "ratio", "shape"), ("subtitle", &["add_many"], "lines", "items"), ("subtitle", &["add_many"], "subtitles", "items"), ("subtitle", &["add_many"], "captions", "items"),
        ("audio_process", &["normalize"], "lufs", "level"), ("audio_process", &["normalize"], "loudness", "level"),
        ("assemble", &["montage", "rough_cut", "highlights"], "dur", "secs"), ("assemble", &["montage", "rough_cut", "highlights"], "duration", "secs"), ("assemble", &["montage", "rough_cut", "highlights"], "length", "secs")];
/// What an operation calls an argument that its tool has for others.
pub fn other_name_of(tool: &str, op: &str, k: &str) -> Option<&'static str> {
    OTHER_NAMES_OF.iter().find(|x| x.0 == tool && x.2 == k && x.1.contains(&op)).map(|x| x.3)
}
/// Words of the selector language, the one list for texts, errors and app_info.
pub const SELECTORS: &[&str] = &[
    "all", "video", "audio", "selected", "under_playhead", "current", "track:V1", "name:<text>", "media:<id>", "group:<id>", "camera:<text>",
    "space:<id>", "drone", "codec:<text>", "kind:title", "label:blue", "graded", "ungraded", "stabilised", "tracked", "linked", "enabled", "disabled",
    "from:<time>", "to:<time>", "dur><time>", "dur<<time>", "flag:pink|any", "first", "last", "joined with ' and ', ' or '; 'not ' in front of a word",
];
/// A clip that is not in this timeline: where it is.
pub fn no_clip(p: &Project, seq: &Sequence, id: Id) -> AnyError {
    match p.sequences.having_id(id).find(|s| s.id != seq.id && s.clip(id).is_some()) {
        Some(s) => anyhow!("clip:{id} is in timeline:{} '{}', not in '{}': pass timeline=\"timeline:{}\", or activate it with timeline(op=activate)", s.id, s.name, seq.name, s.id),
        None => anyhow!("no clip:{id} in timeline '{}'. Use timeline_get to list clips.", seq.name),
    }
}
fn no_ink(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}')
}
/// Nothing that can be seen: no text, blanks, and the signs that have no width.
pub fn blank(s: &str) -> bool {
    s.chars().all(no_ink)
}
fn bare(s: &str) -> &str {
    s.trim_matches(no_ink)
}
/// One selector of a text, and whether `not` stands before it.
#[derive(Copy, Clone)]
struct Item<'a> {
    not: bool,
    term: &'a str,
    /// Where it begins in the text, and whether its value stands in quotes.
    at: usize,
    quoted: bool,
}
/// What names something by words that a person chose: a name may have those of the selector in it.
const NAMED: &[&str] = &["name", "group", "track", "camera"];
/// Where the value of such a term begins, when it has one.
fn value_at(term: &str) -> Option<(&str, usize)> {
    let i = term.find(':')?;
    let k = bare(&term[..i]);
    (NAMED.contains(&k) && !blank(&term[i + 1..])).then_some((k, i + 1))
}
/// A name as it is written in quotes: in those that it does not have, else with its own doubled.
fn in_quotes(t: &str) -> String {
    if t.contains('"') && !t.contains('\'') { format!("'{t}'") } else { format!("\"{}\"", t.replace('"', "\"\"")) }
}
/// How a name is written that a selector breaks into its words: the last term before `to` that has one without quotes.
fn as_a_name(sel: &str, before: &[Item], now: Option<(usize, usize)>, to: usize) -> Option<String> {
    let of = |at: usize, term: &str| value_at(term).map(|(k, v)| format!("{k}:{}", in_quotes(bare(&sel[at + v..to]))));
    now.and_then(|(a, b)| of(a, &sel[a..b])).or_else(|| before.iter().rev().filter(|i| !i.quoted).find_map(|i| of(i.at, i.term)))
}
/// The words of a selector, read once and whole: alternatives of terms that are joined. Every operator has both of its halves, `not` the one behind it,
/// a quote is closed and nothing stands behind it; whatever is none of this is refused with its place. (Jamo fillers and the like are no ink only
/// between words: inside of a name they are part of it.)
fn read<'a>(sel: &'a str) -> Result<Vec<Vec<Item<'a>>>> {
    let place = |i: usize| format!("at character {} of '{sel}'", sel[..i].chars().count() + 1);
    // (a name with such words stands in quotes)
    let help = |out: &[Vec<Item<'a>>], now: Option<(usize, usize)>, quoted: bool| {
        let all: Vec<Item> = out.iter().flatten().map(|i| Item { ..*i }).collect();
        as_a_name(sel, &all, now.filter(|_| !quoted), sel.len()).map_or(String::new(), |w| format!("; the name of something with such words stands in quotes: {w}"))
    };
    let mut out: Vec<Vec<Item>> = vec![vec![]];
    // the operator that waits for its half, with where it stands
    let mut open: Option<(&str, usize)> = None;
    let mut not: Option<(&str, usize)> = None;
    // the term that is being read: where it begins and ends, whether its value was quoted, and whether a value is about to begin
    let mut term: Option<(usize, usize)> = None;
    let (mut quoted, mut value) = (false, false);
    let close = |out: &mut Vec<Vec<Item<'a>>>, term: &mut Option<(usize, usize)>, not: &mut Option<(&str, usize)>, quoted: bool| {
        if let (Some((a, b)), Some(l)) = (term.take(), out.last_mut()) {
            l.push(Item { not: not.take().is_some(), term: &sel[a..b], at: a, quoted })
        }
    };
    let mut i = 0;
    while i < sel.len() {
        let c = sel[i..].chars().next().unwrap_or(' ');
        if no_ink(c) {
            i += c.len_utf8();
            continue;
        }
        let from = i;
        // a word, up to a blank; a quote opens where a term or its value begins
        let mut first = term.is_none();
        let mut quoted_here = false;
        while i < sel.len() {
            let c = sel[i..].chars().next().unwrap_or(' ');
            if no_ink(c) {
                break;
            }
            if matches!(c, '"' | '\'') && (first || value) {
                // a quote that is doubled is one of the name
                let mut end = i + c.len_utf8();
                loop {
                    let Some(n) = sel[end..].find(c) else {
                        bail!("a quote is not closed: {c} {}", place(i))
                    };
                    end += n + c.len_utf8();
                    if !sel[end..].starts_with(c) {
                        break;
                    }
                    end += c.len_utf8();
                }
                i = end;
                (quoted_here, value, first) = (true, false, false);
                let behind = sel[i..].chars().next();
                ensure!(behind.is_none_or(no_ink), "text stands right behind a closed quote ({c}) {}: a quoted value is the whole of it", place(i));
                break;
            }
            (first, value) = (false, false);
            i += c.len_utf8();
            // the value begins behind the first colon of a term
            if c == ':' && !sel[term.map_or(from, |t| t.0)..i - 1].contains(':') {
                value = true
            }
        }
        let word = &sel[from..i];
        let op = if quoted_here { None } else { ["and", "or", "not"].into_iter().find(|o| word.eq_ignore_ascii_case(o)) };
        match op {
            Some("not") => {
                ensure!(term.is_none(), "'{word}' stands behind '{}' {}: 'and not' joins them{}", term.map_or("", |t| &sel[t.0..t.1]), place(from), help(&out, term, quoted));
                if let Some((n, _)) = not {
                    bail!("nothing stands behind '{n}': '{word}' {}", place(from))
                }
                not = Some((word, from));
                value = false;
            }
            Some(o) => {
                if let Some((n, _)) = not.filter(|_| term.is_none()) {
                    bail!("nothing stands behind '{n}': '{word}' {}", place(from))
                }
                if term.is_none() {
                    match open {
                        Some((n, _)) => bail!("nothing stands behind '{n}': '{word}' {}; leave the operator out, or say what is meant", place(from)),
                        None => bail!("nothing stands before '{word}' {}; leave the operator out, or say what is meant", place(from)),
                    }
                }
                close(&mut out, &mut term, &mut not, quoted);
                open = Some((word, from));
                (quoted, value) = (false, false);
                if o == "or" {
                    out.push(vec![])
                }
            }
            None => {
                ensure!(!quoted, "'{word}' stands behind a closed quote {}: 'and' or 'or' joins two selectors", place(from));
                ensure!(!(term.is_none() && word.starts_with('(')) && word != ")", "brackets are no part of selectors: '{word}' {} (alternatives are joined with 'or', which binds less than 'and'){}", place(from), help(&out, term, quoted));
                term = Some((term.map_or(from, |t| t.0), i));
                quoted |= quoted_here;
            }
        }
    }
    if term.is_none() {
        if let Some((n, at)) = not.or(open) {
            bail!("nothing stands behind '{n}' {}; leave the operator out, or say what is meant{}", place(at), help(&out, None, false))
        }
        bail!("an empty selector names nothing; use \"all\" for every clip")
    }
    close(&mut out, &mut term, &mut not, quoted);
    Ok(out)
}
/// Selectors that stand alone, and those that need what they are compared with.
const FLAGS: &[&str] = &["all", "*", "video", "audio", "selected", "under_playhead", "playhead", "current", "drone", "graded", "ungraded", "disabled", "enabled", "stabilised", "stabilized", "tracked", "linked", "first", "last"];
const KEYED: &[&str] = &["track", "name", "media", "camera", "space", "codec", "kind", "label", "role", "group", "from", "to"];
/// A clip named by number, "12" or "clip:12"; anything else ("track:V1", "name:B002") is a selector.
fn clip_id(v: &Value) -> Option<Id> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().strip_prefix("clip:").unwrap_or(s.trim()).parse().ok().filter(|i| *i > 0),
        _ => None,
    }
}
pub fn is_track_label(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && matches!(b[0], b'V' | b'A' | b'S' | b'v' | b'a' | b's') && b[1..].iter().all(u8::is_ascii_digit)
}
pub fn track_of(v: &Value, seq: &Sequence) -> Result<Id> {
    let names = || seq.tracks().map(|t| seq.track_label(t.id)).collect::<Vec<_>>().join(", ");
    if let Some(s) = v.as_str() {
        let s = s.strip_prefix("track:").unwrap_or(s);
        if is_track_label(s) {
            let n: usize = s[1..].parse().unwrap_or(0);
            let l = match s.as_bytes()[0].to_ascii_uppercase() {
                b'V' => &seq.video,
                b'A' => &seq.audio,
                _ => &seq.subs,
            };
            let t = l.get(n.wrapping_sub(1)).with_context(|| format!("no track {s}. Tracks: {}", names()))?;
            renumbered(seq, s, t);
            return Ok(t.id);
        }
        if let Some(id) = crate::reasons::called("track", s, seq.tracks().map(|t| (t.id, t.name.clone(), seq.track_label(t.id))))? {
            return Ok(id);
        }
    }
    let id = id_of(v).with_context(|| format!("{v} is not a track; use a label like V1/A2 or an id"))?;
    ensure!(seq.track(id).is_some(), "no track {v}. Tracks: {}", names());
    Ok(id)
}
/// Inside of a call of several operations: a label means the track that has it now; who had it when the call began is said.
fn renumbered(seq: &Sequence, label: &str, t: &Track) {
    if pn_model::actor() == "person" || crate::BATCH.with(|b| b.borrow().is_none()) {
        return;
    }
    let Some(then) = crate::bound::begun().and_then(|p| p.seq(seq.id).cloned()) else { return };
    let label = label.to_ascii_uppercase();
    let Some(old) = then.tracks().find(|x| then.track_label(x.id) == label).filter(|x| x.id != t.id) else { return };
    let named = |t: &Track| if t.name.is_empty() { String::new() } else { format!(" '{}'", t.name) };
    let was = then.track_label(t.id);
    let what = if was.is_empty() { "made by this call".into() } else { format!("{was} when this call began") };
    let now = match seq.track_label(old.id) {
        l if l.is_empty() => "is gone".to_string(),
        l => format!("is {l} now"),
    };
    crate::value::warn(format!("{label} is track:{}{}, which was {what} ({} clips); what was {label}{} {now}. track:<id> names a track whatever it is called", t.id, named(t), t.clips.len(), named(old)))
}
/// 115 days: beyond any timeline, far inside what a time can hold.
const MAX_SECS: f64 = 1e7;
fn secs(s: f64) -> Option<Time> {
    (s.is_finite() && s.abs() < MAX_SECS).then(|| Time::from_secs(s))
}
fn frames(f: i64, r: FrameRate) -> Option<Time> {
    ((f as f64).abs() < MAX_SECS * r.fps()).then(|| r.from_frame(f))
}
/// Frame of a timecode whose fields are all there and within their limits, and whose label exists (drop frame leaves some out).
pub(crate) fn label(s: &str, r: FrameRate) -> Option<i64> {
    let (f, drop) = r.parse_timecode(s)?;
    let n: Vec<i64> = s.trim_start_matches(['+', '-']).split([':', ';', '.', ',']).map(|x| x.parse().unwrap_or(0)).collect();
    let k = n.len();
    let inside = k < 2 || n[k - 1] < r.nominal() && (k < 3 || n[k - 2] < 60) && (k < 4 || n[k - 3] < 60);
    let exists = !drop || { let t = r.timecode(f.abs(), true); t.ends_with(&format!("{:02}", n[k - 1])) };
    (inside && exists).then_some(f)
}
/// A timecode has four numbers; with two or three it could be meant as a clock too. People type it into a field as editors do (from the right, frames
/// last); who writes a call is told both that it can be. None: it is no such thing.
pub(crate) fn short(s: &str, r: FrameRate) -> Option<String> {
    let body = s.trim().trim_start_matches(['+', '-']);
    let n: Vec<i64> = body.split([':', ';']).map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    if pn_model::actor() == "person" || !matches!(n.len(), 2 | 3) {
        return None;
    }
    let clock = n.iter().try_fold(0i64, |s, x| s.checked_mul(60)?.checked_add(*x))?;
    let tc = label(body, r).map_or_else(String::new, |f| format!("as a timecode (hh:mm:ss:ff) it is {}, ", r.timecode(f, body.contains(';'))));
    Some(format!("'{s}' can be read in two ways: {tc}as a clock {clock} s. Write hh:mm:ss:ff or seconds ({clock})"))
}
pub fn parse_dur(v: &Value, r: FrameRate) -> Option<Time> {
    match v {
        Value::Number(n) => n.as_f64().and_then(secs),
        Value::String(s) => {
            let s = s.trim();
            let (neg, body) = match s.strip_prefix('-') {
                Some(b) => (true, b),
                None => (false, s.strip_prefix('+').unwrap_or(s)),
            };
            let t = if let Some(f) = body.strip_suffix('f') {
                frames(f.trim().parse().ok()?, r)?
            } else if let Some(m) = body.strip_suffix("ms") {
                secs(m.trim().parse::<f64>().ok()? / 1000.0)?
            } else if let Some(x) = body.strip_suffix('s') {
                secs(x.trim().parse().ok()?)?
            } else if body.contains([':', ';']) {
                if short(body, r).is_some() {
                    return None;
                }
                r.from_frame(label(body, r)?)
            } else {
                secs(body.parse().ok()?)?
            };
            Some(if neg { -t } else { t })
        }
        _ => None,
    }
}
/// Sequence time: seconds, "120f", timecode (incl. the timeline start timecode), "playhead", "start", "end", "in", "out", "marker:name", relative "+12f"/"-1s" (to the playhead).
pub fn parse_time(v: &Value, app: &App, seq: &Sequence) -> Result<Time> {
    if let Value::String(s) = v {
        let s = s.trim();
        match s.to_ascii_lowercase().as_str() {
            "playhead" | "now" => return Ok(app.playhead(seq)),
            "start" => return Ok(Time::ZERO),
            "end" => return Ok(seq.duration()),
            "in" => return seq.mark_in.context("the timeline has no in point"),
            "out" => return seq.mark_out.context("the timeline has no out point"),
            _ => {}
        }
        if let Some(m) = s.strip_prefix("marker:") {
            let all = pn_model::edit::markers(seq);
            let by_id = parse_id(m).filter(|i| all.iter().any(|k| k.marker.id == *i));
            let id = match by_id {
                Some(i) => Some(i),
                None => crate::reasons::called("marker", m, all.iter().map(|k| (k.marker.id, k.marker.name.clone(), format!("at {:.3} s", k.t.secs()))))?,
            };
            return all.iter().find(|k| Some(k.marker.id) == id).map(|k| k.t).with_context(|| {
                format!("no marker '{m}'. Markers: {}", all.iter().map(|m| m.marker.name.clone()).collect::<Vec<_>>().join(", "))
            });
        }
        if let Some(c) = s.strip_prefix("clip:") {
            if let Some((id, edge)) = c.split_once('.') {
                let id = parse_id(id).with_context(|| format!("no clip:{id}"))?;
                let c = seq.clip(id).ok_or_else(|| no_clip(&app.project(), seq, id))?;
                return Ok(match edge {
                    "end" | "out" | "tail" => c.end(),
                    "mid" | "middle" => c.start + c.dur / 2,
                    "start" | "in" | "head" => c.start,
                    _ => bail!("clip:{} has start, mid and end, not '{edge}'", c.id),
                });
            }
        }
        // a bare negative number is a mistake, not a wish to go back from the playhead
        ensure!(!s.strip_prefix('-').is_some_and(|x| x.parse::<f64>().is_ok()), "time must not be negative; a relative time has a unit: \"{s}s\" or \"{s}f\"");
        if s.starts_with(['+', '-']) {
            let d = parse_dur(v, seq.rate).context("bad relative time")?;
            let (now, t) = (app.playhead(seq), app.playhead(seq) + d);
            // a person who goes back too far arrives at the beginning
            ensure!(t.0 >= 0 || matches!(pn_model::actor().as_str(), "person" | ""), "{s} from the playhead ({}) is before the beginning of '{}'", tc(seq, now), seq.name);
            return Ok(t.max(Time::ZERO));
        }
        if s.contains([':', ';']) {
            if let Some(why) = short(s, seq.rate) {
                bail!("{why}")
            }
            let f = label(s, seq.rate).with_context(|| format!("there is no timecode {s} at {}", seq.rate))?;
            let mut t = seq.rate.from_frame(f);
            // (behind midnight of a timeline that began before it)
            let day = pn_model::edit::day_of_timecode(seq.rate, seq.drop_frame);
            if t < seq.start_tc && t + day <= seq.start_tc + seq.duration() {
                t += day
            }
            let first = || seq.rate.timecode(seq.rate.to_frame_round(seq.start_tc), seq.drop_frame);
            // three numbers are minutes, seconds and frames: where the timecode begins with an hour they read like hours
            ensure!(
                seq.start_tc.0 == 0 || s.split([':', ';']).count() >= 4,
                "{s} can be read in two ways on a timeline that begins at {}: write hh:mm:ss:ff",
                first()
            );
            // (a person who types it means the time from the head)
            ensure!(t >= seq.start_tc || pn_model::actor() == "person", "{s} lies before the timeline, which begins at {}: the time from its head is a number of seconds ({:.3}) or frames", first(), t.secs());
            return Ok(if t >= seq.start_tc { t - seq.start_tc } else { t });
        }
    }
    let t = parse_dur(v, seq.rate).context("use seconds (4.5), frames (\"120f\"), timecode (\"00:00:04:12\"), \"playhead\", \"marker:intro\", \"clip:12.end\" or relative \"+12f\"")?;
    ensure!(t.0 >= 0, "time must not be negative");
    Ok(t)
}
/// "[25..75)" in frames; what lies between two of them says by how many samples: "[25+657smp..75)".
pub(crate) fn span(s: &Sequence, c: &Clip) -> String {
    let mut o = String::new();
    span_into(&mut o, s, c);
    o
}
pub(crate) fn span_into(o: &mut String, s: &Sequence, c: &Clip) {
    use std::fmt::Write;
    let edge = |o: &mut String, t: Time| {
        let off = pn_model::edit::between_frames(s, t);
        let f = s.rate.to_frame_round(t);
        let _ = if off == 0 { write!(o, "{f}") } else { write!(o, "{f}{off:+}smp") };
    };
    o.push('[');
    edge(o, c.start);
    o.push_str("..");
    edge(o, c.end());
    o.push(')')
}
/// {"s": 4.5, "f": 270, "tc": "00:00:04:30"}
pub fn time_json(seq: &Sequence, t: Time) -> Value {
    json!({"s": (t.secs() * 1e6).round() / 1e6, "f": seq.rate.to_frame_round(t), "tc": tc(seq, t)})
}
pub fn tc(seq: &Sequence, t: Time) -> String {
    seq.rate.timecode(seq.rate.to_frame_round(t + seq.start_tc), seq.drop_frame)
}

/// The label colours there are, for errors.
fn labels() -> String {
    serde_json::from_value::<LabelColor>(json!("?")).err().map(|e| e.to_string()).unwrap_or_default()
}
type Set<'a> = Vec<(Id, &'a ClipRef)>;
/// Which one of the rest: these come last, whatever the order of the words.
fn one_of_rest(word: &str) -> bool {
    matches!(word, "first" | "last" | "current")
}
/// Selector language: terms joined by "and", alternatives by "or", "not" in front of a term.
pub fn select(app: &App, seq: &Sequence, sel: &str) -> Result<Vec<Id>> {
    selected(app, seq, sel, false, &mut vec![])
}
/// The same for who only asks: phrases are read too (what changes something takes words that mean one thing), and it is told how it came to that: every
/// term in the order in which it counted, with how many clips it left of how many, and for a phrase what it was read as.
pub fn select_told(app: &App, seq: &Sequence, sel: &str, told: &mut Vec<Value>) -> Result<Vec<Id>> {
    selected(app, seq, sel, true, told)
}
fn selected(app: &App, seq: &Sequence, sel: &str, phrases: bool, told: &mut Vec<Value>) -> Result<Vec<Id>> {
    let mut all: Set = Vec::with_capacity(seq.tracks().map(|t| t.clips.len()).sum());
    seq.tracks().for_each(|t| all.extend(t.clips.iter().map(|c| (t.id, c))));
    let mut v: Vec<(Time, Id)> = vec![];
    let alternatives = read(sel)?;
    let order: Vec<Item> = alternatives.iter().flatten().copied().collect();
    one_way(app, seq, sel, &order)?;
    let many = alternatives.len() > 1;
    let last = alternatives.len().saturating_sub(1);
    for (n, terms) in alternatives.into_iter().enumerate() {
        let mut set = if n == last { std::mem::take(&mut all) } else { all.clone() };
        // a phrase is the words that it stands for
        let mut steps: Vec<(Item, Vec<String>, bool)> = vec![];
        for i in terms {
            match if phrases { phrase(i.term) } else { None } {
                None => steps.push((i, vec![i.term.to_string()], false)),
                Some(w) if i.not => steps.push((i, w, true)),
                Some(w) => steps.extend(w.into_iter().map(|w| (i, vec![w], true))),
            }
        }
        steps.sort_by_key(|s| matches!(&s.1[..], [w] if one_of_rest(w)));
        for (Item { not, term, at, .. }, words, read_from) in steps {
            // what is no selector may be a word of the name before it
            let k = order.iter().position(|i| i.at == at).unwrap_or(0);
            let named = |e: AnyError| {
                let w = match format!("{e:#}").starts_with("unknown selector") {
                    true => as_a_name(sel, &order[..k], None, at + term.len()),
                    // or the words behind it are of its own name
                    false if k + 1 < order.len() => as_a_name(sel, &order[k..=k], None, sel.len()).filter(|_| !order[k].quoted && value_at(term).is_some()),
                    false => None,
                };
                match w {
                    Some(w) => anyhow!("{e:#}. A name with such words stands in quotes: {w}"),
                    None => e,
                }
            };
            let of = set.len();
            if not {
                let mut hit = set.clone();
                for w in &words {
                    select_term(app, seq, &mut hit, w).map_err(&named)?
                }
                let hit: std::collections::HashSet<Id> = hit.iter().map(|h| h.1.id).collect();
                set.retain(|c| !hit.contains(&c.1.id))
            } else {
                for w in &words {
                    select_term(app, seq, &mut set, w).map_err(&named)?
                }
            }
            let mut o = json!({"term": format!("{}{}", if not { "not " } else { "" }, words.join(" and ")), "left": set.len(), "of": of});
            if read_from {
                o["read_from"] = json!(term)
            }
            if many {
                o["alternative"] = json!(n + 1)
            }
            told.push(o)
        }
        v.extend(set.into_iter().map(|x| (x.1.start, x.1.id)))
    }
    v.sort();
    v.dedup();
    Ok(v.into_iter().map(|x| x.1).collect())
}
/// A name without quotes and the words behind it, which together are the name of something: what is meant is asked, not guessed.
fn one_way(app: &App, seq: &Sequence, sel: &str, items: &[Item]) -> Result<()> {
    if pn_model::actor() == "person" {
        return Ok(());
    }
    let p = app.project();
    for (n, i) in items.iter().enumerate().filter(|(_, i)| !i.quoted) {
        let Some((k, v)) = value_at(i.term) else { continue };
        for j in items[n + 1..].iter().rev() {
            let text = bare(&sel[i.at + v..j.at + j.term.len()]);
            let want = sys::folded(text);
            let who = match k {
                "name" => seq.tracks().flat_map(|t| &t.clips).find(|c| sys::folded(&c.name).contains(&*want)).map(|c| format!("clip:{} is called '{}'", c.id, c.name)),
                "group" => p.groups.iter().find(|g| sys::folded(&g.name) == want).map(|g| format!("group:{} is called '{}'", g.id, g.name)),
                "track" => seq.tracks().find(|t| sys::folded(&t.name) == want).map(|t| format!("track:{} is called '{}'", seq.track_label(t.id), t.name)),
                _ => None,
            };
            if let Some(who) = who {
                let (a, b) = (i.at + v, i.at + i.term.len());
                let parts = format!("{}{}{}", &sel[..a], in_quotes(bare(&sel[a..b])), &sel[b..]);
                bail!("'{sel}' can be read in two ways, and {who}: {k}:{} is that name, {parts} is what is joined. Nothing was done", in_quotes(text))
            }
        }
    }
    Ok(())
}
/// A word that the language has as it stands.
fn known(term: &str) -> bool {
    let k = term.split_once(':').map_or(term, |x| x.0);
    term.contains(':') || FLAGS.contains(&bare(k)) || is_track_label(term) || ["dur>", "dur<", "duration>", "duration<"].iter().any(|d| term.starts_with(d))
}
/// What people say instead: "V2 last clip", "all drone shots", "clips > 5 s", "under the playhead", as words of the language. None: it is one of these
/// already, or no such phrase.
fn phrase(term: &str) -> Option<Vec<String>> {
    if known(term) {
        return None;
    }
    let spaced = term.to_lowercase().replace('>', " > ").replace('<', " < ");
    let mut w: std::collections::VecDeque<&str> = spaced.split(no_ink).filter(|w| !w.is_empty()).collect();
    // something is missing behind these
    if w.back().is_some_and(|x| matches!(*x, "of" | "on" | "in" | "at" | "from")) {
        return None;
    }
    let mut out: Vec<String> = vec![];
    let mut filler = false;
    // a number with its unit, beside each other or apart
    let length = |w: &mut std::collections::VecDeque<&str>| -> Option<String> {
        let first = w.pop_front()?;
        let cut = first.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(first.len());
        let (n, unit) = first.split_at(cut);
        let n: f64 = n.parse().ok().filter(|n: &f64| n.is_finite() && *n >= 0.0)?;
        let unit = if unit.is_empty() && w.front().is_some_and(|u| u.starts_with(|c: char| c.is_ascii_alphabetic())) { w.pop_front()? } else { unit };
        Some(match unit {
            "" | "s" | "sec" | "secs" | "second" | "seconds" => format!("{n}s"),
            "f" | "frame" | "frames" => format!("{n}f"),
            "min" | "mins" | "minute" | "minutes" => format!("{}s", n * 60.0),
            _ => return None,
        })
    };
    while let Some(x) = w.pop_front() {
        match x {
            "the" | "all" | "every" | "clip" | "clips" | "shot" | "shots" | "of" | "on" | "in" | "at" | "from" => filler = true,
            "under" if w.iter().find(|x| !matches!(**x, "the")).is_some_and(|x| *x == "playhead") => {
                while w.pop_front().is_some_and(|x| x != "playhead") {}
                out.push("under_playhead".into())
            }
            ">" | "over" | "longer" => {
                if w.front() == Some(&"than") {
                    w.pop_front();
                }
                out.push(format!("dur>{}", length(&mut w)?))
            }
            "<" | "under" | "shorter" => {
                if w.front() == Some(&"than") {
                    w.pop_front();
                }
                out.push(format!("dur<{}", length(&mut w)?))
            }
            "drones" | "aerial" | "aerials" => out.push("drone".into()),
            x if x != "*" && FLAGS.contains(&x) => out.push(x.into()),
            x if is_track_label(x) => out.push(format!("track:{}", x.to_uppercase())),
            _ => return None,
        }
    }
    if out.is_empty() && filler {
        out.push("all".into());
    }
    (!out.is_empty()).then_some(out)
}
/// A camera that flies, by its maker and its model.
fn drone(m: &MediaItem) -> bool {
    let (make, model) = (m.info.meta.get("camera.make").map_or(String::new(), |s| s.to_lowercase()), m.info.camera().to_lowercase());
    let model = model.strip_prefix("dji ").unwrap_or(&model);
    let dji = make.is_empty() || make.contains("dji") || make.contains("hasselblad");
    let code = model.strip_prefix("fc").is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
    ["parrot", "autel", "skydio"].iter().any(|k| make.contains(k))
        || ["mavic", "phantom", "inspire", "matrice", "avata", "anafi"].iter().any(|k| model.starts_with(k))
        || dji && (code || ["mini ", "mini2", "mini3", "mini4", "mini5", "air ", "air2", "air3", "flip", "neo", "spark", "fpv"].iter().any(|k| model.starts_with(k)))
}
fn select_term<'a>(app: &App, seq: &'a Sequence, set: &mut Set<'a>, term: &str) -> Result<()> {
    let p = app.project();
    {
        // the value without its quotes
        let value = |b: &str| -> String {
            let b = bare(b);
            let q = b.chars().next().filter(|c| matches!(c, '"' | '\'')).filter(|c| b.len() > 1 && b.ends_with(*c));
            let inner = bare(q.map_or(b, |_| &b[1..b.len() - 1]));
            q.map_or(inner.to_string(), |q| inner.replace(&format!("{q}{q}"), &q.to_string()))
        };
        let (k, text) = term.split_once(':').map_or((term, None), |(a, b)| (bare(a), Some(value(b))));
        let text = text.as_deref();
        let v = text.unwrap_or("");
        // a name that is empty names nothing, never everything
        if let Some(k) = KEYED.iter().find(|x| **x == k) {
            ensure!(text.is_some_and(|v| !blank(v)), "'{term}' names nothing: {k}: needs its text ({k}:<...>); \"all\" is every clip");
        }
        if let (Some(k), Some(v)) = (FLAGS.iter().find(|x| **x == k), text) {
            bail!("'{k}' stands alone, it takes no text ('{v}' in '{term}')")
        }
        let lv = v.to_ascii_lowercase();
        let media = |c: &Clip| p.media.get(&c.media).cloned();
        match k {
            "all" | "*" => {}
            "video" => {
                let ids: Vec<Id> = seq.video.iter().map(|t| t.id).collect();
                set.retain(|x| ids.contains(&x.0))
            }
            "audio" => {
                let ids: Vec<Id> = seq.audio.iter().map(|t| t.id).collect();
                set.retain(|x| ids.contains(&x.0))
            }
            "selected" => {
                let s = app.selection();
                set.retain(|x| s.contains(&x.1.id))
            }
            "under_playhead" | "playhead" | "current" => {
                let t = app.playhead(seq);
                set.retain(|x| x.1.contains(t));
                if k == "current" {
                    if let Some(top) = set.iter().rev().find(|x| seq.video.iter().any(|t| t.id == x.0)).copied() {
                        *set = vec![top]
                    }
                }
            }
            "track" => {
                let t = track_of(&json!(v), seq)?;
                set.retain(|x| x.0 == t)
            }
            _ if is_track_label(term) => {
                let t = track_of(&json!(term), seq)?;
                set.retain(|x| x.0 == t)
            }
            "name" => {
                let n = sys::folded(v);
                set.retain(|x| sys::folded(&x.1.name).contains(&*n))
            }
            "media" => {
                // an address everywhere: a number is the item, never part of a name
                let id = parse_id(v).with_context(|| format!("media:{v} is not an item of the media pool; use media:<id>, or name:{v} for clips with that in their name"))?;
                ensure!(p.media.contains_key(&id), "no media:{id}");
                set.retain(|x| x.1.media == id)
            }
            "camera" => set.retain(|x| {
                media(&x.1).is_some_and(|m| {
                    m.info.camera().to_ascii_lowercase().contains(&lv)
                        || m.info.meta.get("camera.make").is_some_and(|k| k.to_ascii_lowercase().contains(&lv))
                })
            }),
            "space" => {
                ensure!(pn_color::input_space(&lv).is_some() || lv == "unknown", "unknown color space '{v}' in '{term}'. Similar: {}", crate::nearest(&lv, pn_color::SPACES.iter().map(|s| s.id)).join(", "));
                let id = pn_color::input_space(&lv).map_or(lv.as_str(), |s| s.id);
                set.retain(|x| p.read_by(&x.1).is_some_and(|m| m.color_space() == id))
            }
            "codec" if !pn_engine::query::codec_known(&lv) => bail!("unknown codec '{v}' in '{term}'. Similar: {}", crate::nearest(&lv, pn_engine::query::CODECS.iter().copied()).join(", ")),
            "codec" => set.retain(|x| media(&x.1).is_some_and(|m| m.info.video.first().is_some_and(|s| s.codec.contains(&lv)))),
            "kind" if !["media", "title", "generator", "adjustment", "compound", "multicam"].contains(&lv.as_str()) => {
                bail!("unknown kind '{v}' in '{term}'. Use media, title, generator, adjustment, compound, multicam")
            }
            "label" if serde_json::from_value::<LabelColor>(json!(lv)).is_err() => bail!("unknown label color '{v}' in '{term}'. {}", labels()),
            "kind" => set.retain(|x| serde_json::to_value(x.1.kind).ok().and_then(|k| k.as_str().map(|s| s == lv)).unwrap_or(false)),
            "flag" => {
                let p = app.project();
                let hit: Vec<bool> = set.iter().map(|x| crate::tools::everyday::flagged(&p, &x.1, &lv)).collect::<Result<_>>()?;
                let mut hit = hit.into_iter();
                set.retain(|_| hit.next() == Some(true))
            }
            "role" => {
                let want = pn_model::roles::parse(v)?;
                let of: std::collections::HashMap<Id, bool> = seq.tracks().flat_map(|t| t.clips.iter().map(|c| (c.id, pn_model::roles::same(pn_model::roles::of(t, c), &want)))).collect();
                set.retain(|x| of.get(&x.1.id) == Some(&true))
            }
            "label" => set.retain(|x| serde_json::to_value(x.1.label).ok().and_then(|k| k.as_str().map(|s| s == lv)).unwrap_or(false)),
            "drone" => set.retain(|x| media(&x.1).is_some_and(|m| drone(&m))),
            "graded" => set.retain(|x| crate::strip::graded(&x.1)),
            "ungraded" => set.retain(|x| !crate::strip::graded(&x.1)),
            "disabled" => set.retain(|x| !x.1.enabled),
            "enabled" => set.retain(|x| x.1.enabled),
            "stabilised" | "stabilized" => set.retain(|x| x.1.stabilization.is_some()),
            // windows that follow something
            "tracked" => set.retain(|x| {
                x.1.grade.iter().flat_map(|g| &g.nodes).flat_map(|n| &n.windows).any(|w| w.outline.is_some() || w.params.any_animated())
            }),
            "linked" => set.retain(|x| x.1.link != 0),
            "group" => {
                let id = match parse_id(v).filter(|i| p.groups.iter().any(|g| g.id == *i)) {
                    Some(i) => Some(i),
                    // capitals do not count in selectors
                    None => crate::reasons::called("group", &sys::folded(v), p.groups.iter().map(|g| (g.id, sys::folded(&g.name), String::new())))?,
                };
                let names = || p.groups.iter().map(|g| format!("group:{} {}", g.id, g.name)).collect::<Vec<_>>().join(", ");
                let id = id.filter(|i| p.groups.iter().any(|g| g.id == *i)).with_context(|| format!("no group '{v}'. Groups: {}", names()))?;
                set.retain(|x| x.1.group == id)
            }
            "from" => {
                let t = parse_time(&json!(v), app, seq)?;
                set.retain(|x| x.1.end() > t)
            }
            "to" => {
                let t = parse_time(&json!(v), app, seq)?;
                set.retain(|x| x.1.start < t)
            }
            "first" => {
                set.sort_by_key(|x| x.1.start);
                set.truncate(1)
            }
            "last" => {
                set.sort_by_key(|x| x.1.start);
                if let Some(l) = set.pop() {
                    *set = vec![l]
                }
            }
            _ if k.starts_with("dur>") || k.starts_with("dur<") || k.starts_with("duration>") || k.starts_with("duration<") => {
                let (op, num) = k.split_at(k.find(['>', '<']).unwrap());
                let _ = op;
                let gt = num.starts_with('>');
                let d = parse_dur(&json!(num[1..].trim()), seq.rate).with_context(|| format!("'{term}': dur> and dur< need a duration"))?;
                set.retain(|x| if gt { x.1.dur > d } else { x.1.dur < d })
            }
            _ => {
                let meant = phrase(term).map_or(String::new(), |w| format!(" It could mean \"{}\" (select says which clips these are).", w.join(" and ")));
                bail!("unknown selector '{term}'.{meant} Use: {}", SELECTORS.join(", "))
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Selected kit: one timeline with three clips of two items, the sound of the second linked.
    fn kit() -> (std::sync::Arc<App>, SequenceRef) {
        use std::sync::Arc;
        let mut p = Project::default();
        let m: Vec<Id> = ["DSC_2104", "C4"].iter().map(|n| p.add_media(MediaItem { name: n.to_string(), path: format!("/{n}"), ..Default::default() })).collect();
        let r = FrameRate::new(25, 1);
        let clip = |p: &mut Project, media, a, b| Arc::new(Clip { id: p.new_id(), media, name: "x".into(), start: r.from_frame(a), dur: r.from_frame(b - a), ..Default::default() });
        let v = vec![clip(&mut p, m[0], 0, 10), clip(&mut p, m[1], 10, 20)];
        let s = vec![clip(&mut p, m[1], 10, 30)];
        let (tv, ta) = (p.new_id(), p.new_id());
        let id = p.add_sequence(Sequence {
            rate: r,
            width: 64,
            height: 64,
            video: vec![Arc::new(Track { id: tv, clips: v, ..Default::default() })],
            audio: vec![Arc::new(Track { id: ta, kind: TrackKind::Audio, clips: s, ..Default::default() })],
            ..Default::default()
        });
        p.active_sequence = id;
        let app = App::new(pn_engine::Engine::new());
        app.engine.doc.reset(p);
        let s = app.project().active().cloned().unwrap();
        (app, s)
    }
    #[test]
    fn media_is_an_address_and_last_comes_last() {
        let (app, s) = kit();
        let ids: Vec<Id> = app.project().media.keys().copied().collect();
        let n = |sel: &str| select(&app, &s, sel).map(|v| v.len());
        assert_eq!(n(&format!("media:{}", ids[0])).unwrap(), 1, "the 4 in DSC_2104 is not the item 4");
        assert_eq!(n(&format!("media:{}", ids[1])).unwrap(), 2);
        assert!(n("media:99").is_err() && n("media:DSC").unwrap_err().to_string().contains("name:DSC"));
        for (a, b) in [("last and video", "video and last"), ("first and audio", "audio and first")] {
            assert_eq!((select(&app, &s, a).unwrap(), n(a).unwrap()), (select(&app, &s, b).unwrap(), 1), "{a}");
        }
        assert_eq!(n("name:\"x\" and video").unwrap(), 2);
        // alternatives and negation; a word inside of a name is not a word of the language
        assert_eq!((n("video or audio").unwrap(), n("not audio").unwrap(), n("video and not first").unwrap()), (3, 2, 1));
        assert_eq!(n(&format!("media:{} and video or audio", ids[0])).unwrap(), 2);
        assert_eq!((n("name:\"this or that\"").unwrap(), n("name:'x and y' or first").unwrap()), (0, 1));
        assert_eq!((n("linked").unwrap(), n("not linked").unwrap(), n("stabilised").unwrap(), n("enabled").unwrap()), (0, 3, 0, 3));
        assert!(n("group:7").unwrap_err().to_string().contains("no group"));
        assert!(n("video or ").is_err() && n("not nothing").is_err());
    }
    #[test]
    fn names_are_not_ids() {
        assert_eq!(parse_id("12"), Some(12));
        assert_eq!(parse_id("media:7"), Some(7));
        assert_eq!(parse_id(" clip:3 "), Some(3));
        for s in ["C0011", "DSC_2101", "DJI_20260903064512_0001_D", "V1", "track:V1", "A001_C003", "name:C0011", "media:", "0", "-3", "a:b:1"] {
            assert_eq!(parse_id(s), None, "{s}");
        }
    }
}
