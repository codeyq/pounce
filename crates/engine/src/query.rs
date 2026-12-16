//! The search language of the pool: words match anything that is known about a media item, `field:value` one thing
//! (`cam:zf fps:60 rating:>=3 -used:0 "day 2"`). What stands side by side all counts; `|` or OR between two is either of them, and parentheses hold
//! together what belongs together: `(cam:zf | cam:a7rv) -(rating:<2 used:0)`. The same for people, smart bins and agents.
use pn_base::sys;
use pn_model::*;

/// Fields with what they compare, for completion.
pub const FIELDS: &[(&str, &str)] = &[
    ("name", "name; =name is exactly that"),
    ("cam", "camera"),
    ("space", "input colour space"),
    ("codec", "codec"),
    ("fps", "frame rate"),
    ("res", "resolution"),
    ("iso", "ISO"),
    ("lens", "lens"),
    ("label", "label colour"),
    ("flag", "flag colour, yes, no"),
    ("rating", "rating"),
    ("used", "usage count"),
    ("kind", "video, audio, still"),
    ("dur", "seconds"),
    ("date", "recording date: 2026, 2026-09, 2026-09-03, with >, >=, <, <="),
    ("reel", "reel"),
    ("note", "note"),
    ("key", "keyword"),
    ("bin", "bin, or one that it lies in"),
    ("offline", "yes, no"),
    ("proxy", "yes, no"),
    ("log", "yes, no"),
    ("sure", "confidence of the colour space"),
    ("good", "yes, no"),
    ("sub", "subclip: yes, no"),
    ("scene", "scene"),
    ("shot", "shot"),
    ("take", "take"),
    ("field", "name=value of a field of one's own"),
    ("meta", "name=value of what the file says: meta:iso=800, meta:lens=sigma"),
    ("person", "who speaks, by the names of its transcripts, or is seen and was named; yes, no: anybody who is named"),
    ("seen", "text in its pictures, or a thing in them; yes, no: looked at"),
    ("sound", "what is heard: speech, music, crowd, effects, silence (a quarter of it or most); yes, no: listened to"),
    ("edited", "photo that was developed: yes, no"),
    ("group", "photos that are developed with it: yes, no, a number"),
    ("album", "album that it is in; yes, no"),
    ("place", "where it was taken: yes, no, or near a place: 48.85,2.35 (within 10 km), 48.85,2.35,50 (km)"),
];
/// Fields that albums answer (`Around::edited`, `set` as `group:`, `albums`).
const ALBUMS: [&str; 3] = ["edited", "group", "album"];
/// Kinds of sound that a search asks for.
const SOUNDS: [&str; 7] = ["speech", "music", "crowd", "effects", "silence", "yes", "no"];
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Op {
    Is,
    /// `=`: words have to be all of it.
    Same,
    Less,
    LessEq,
    More,
    MoreEq,
}
#[derive(Clone, Debug, PartialEq)]
struct Term {
    not: bool,
    /// Index into FIELDS; None = any text.
    field: Option<usize>,
    op: Op,
    value: String,
}
/// A question as it is written, for who shows and changes its parts.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub not: bool,
    /// A field of `FIELDS`; "" = any text.
    pub field: &'static str,
    /// "", "=", "<", "<=", ">", ">=".
    pub op: &'static str,
    pub value: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Rule(Rule),
    Group(Group),
}
/// Rules of which all count, or any of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub not: bool,
    pub any: bool,
    pub of: Vec<Part>,
}
#[derive(Clone, Debug, PartialEq)]
enum Node {
    Term(Term),
    Group { not: bool, any: bool, of: Vec<Node> },
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// All of them.
    root: Vec<Node>,
    /// Fields that stand there without what they are compared with: they do not filter (yet).
    bare: Vec<&'static str>,
}
const OPS: [(&str, Op); 5] = [(">=", Op::MoreEq), ("<=", Op::LessEq), (">", Op::More), ("<", Op::Less), ("=", Op::Same)];
impl Rule {
    fn of(tok: &str) -> Option<Rule> {
        let (not, tok) = match tok.strip_prefix('-') {
            Some(t) if !t.is_empty() => (true, t),
            _ => (false, tok),
        };
        // (key: and keyword:, cam: and camera:)
        // (set: is what group: was called before)
        let named = |k: &str| FIELDS.iter().find(|f| f.0 == if k == "set" { "group" } else { k }).or_else(|| FIELDS.iter().find(|f| f.1 == k));
        let hit = tok.split_once(':').and_then(|(k, v)| Some((named(&k.to_lowercase())?.0, v)));
        Some(match hit {
            Some((field, v)) => {
                let (op, v) = OPS.iter().find_map(|(p, _)| v.strip_prefix(p).map(|v| (*p, v))).unwrap_or(("", v));
                Rule { not, field, op, value: v.into() }
            }
            None => Rule { not, field: "", op: "", value: tok.into() },
        })
    }
    fn written(&self) -> String {
        let mut t = String::new();
        if self.not {
            t.push('-')
        }
        if !self.field.is_empty() {
            t += self.field;
            t.push(':');
            t += self.op
        }
        t + &quoted(&self.value)
    }
}
/// A value as it is written in a question.
pub fn quoted(v: &str) -> String {
    let plain = !v.chars().any(|c| c.is_whitespace() || matches!(c, '(' | ')' | '|' | '"')) && v != "OR" && !v.is_empty();
    if plain { v.to_string() } else { format!("\"{}\"", v.replace(['"', '“', '”'], "")) }
}
impl Group {
    /// What a text asks, in its parts.
    pub fn parse(s: &str) -> Group {
        // names are the same however their accents are written
        let mut t = tokens(&sys::nfc(s)).into_iter().peekable();
        let mut g = group(&mut t);
        // (what closes nothing is nothing)
        while t.next().is_some() {
            let more = group(&mut t);
            g = Group { not: false, any: false, of: vec![Part::Group(g), Part::Group(more)] };
        }
        g.plain()
    }
    /// Groups that hold nothing, or one part, are that.
    fn plain(mut self) -> Group {
        let mut of = vec![];
        for p in self.of {
            match p {
                Part::Group(g) => {
                    let mut g = g.plain();
                    match g.of.len() {
                        0 => {}
                        1 if !g.not || matches!(g.of[0], Part::Rule(_)) => {
                            let mut one = g.of.remove(0);
                            if g.not {
                                match &mut one {
                                    Part::Rule(r) => r.not = !r.not,
                                    Part::Group(x) => x.not = !x.not,
                                }
                            }
                            of.push(one)
                        }
                        _ if !g.not && g.any == self.any => of.append(&mut g.of),
                        _ => of.push(Part::Group(g)),
                    }
                }
                r => of.push(r),
            }
        }
        self.of = of;
        match self.of.len() {
            1 => match self.of.remove(0) {
                Part::Group(g) if !self.not => g,
                p => Group { not: self.not, any: false, of: vec![p] },
            },
            _ => self,
        }
    }
    /// The text that asks the same.
    pub fn written(&self) -> String {
        let of: Vec<String> = self.of.iter().map(|p| match p {
            Part::Rule(r) => r.written(),
            Part::Group(g) => format!("{}({})", if g.not { "-" } else { "" }, Group { not: false, ..g.clone() }.written()),
        }).collect();
        let t = of.join(if self.any { " | " } else { " " });
        if self.not { format!("-({t})") } else { t }
    }
}
fn group(t: &mut std::iter::Peekable<std::vec::IntoIter<Tok>>) -> Group {
    let mut any: Vec<Vec<Part>> = vec![vec![]];
    while let Some(x) = t.peek() {
        match x {
            Tok::Close => break,
            Tok::Or => {
                t.next();
                any.push(vec![]);
            }
            Tok::Open(not) => {
                let not = *not;
                t.next();
                let mut g = group(t);
                t.next();
                g.not = not;
                any.last_mut().unwrap().push(Part::Group(g));
            }
            Tok::Word(w) => {
                if let Some(r) = Rule::of(w) {
                    any.last_mut().unwrap().push(Part::Rule(r))
                }
                t.next();
            }
        }
    }
    any.retain(|v| !v.is_empty());
    let all = |of| Group { not: false, any: false, of };
    match any.len() {
        0 => Group::default(),
        1 => all(any.remove(0)),
        _ => Group { not: false, any: true, of: any.into_iter().map(|mut v| if v.len() == 1 { v.remove(0) } else { Part::Group(all(v)) }).collect() },
    }
}
/// What the item itself does not know.
#[derive(Copy, Clone, Debug, Default)]
pub struct Around<'a> {
    pub used: usize,
    pub bin: &'a str,
    pub offline: bool,
    /// `text_of` the item if it is at hand.
    pub text: Option<&'a str>,
    /// More words to look in.
    pub more: &'a str,
    /// The flags that are seen, where others count besides those of the item (a clip of it).
    pub flags: Option<&'a [LabelColor]>,
    /// A photo that was developed, how many are developed together with it (with itself), and the names of the albums that it is in, one a line.
    pub edited: bool,
    /// Switched off in its album: rejected there.
    pub off: bool,
    pub set: usize,
    pub albums: &'a str,
}
/// A place and how far from it, of `place:48.85,2.35,20`: in km, 10 when it is not said.
fn near(v: &str) -> Option<([f64; 2], f64)> {
    let n: Vec<f64> = v.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    let at = place_of(&format!("{}, {}", n.first()?, n.get(1)?))?;
    let km = n.get(2).copied().unwrap_or(10.0);
    (n.len() <= 3 && km > 0.0 && km.is_finite()).then_some((at, km))
}
/// Kilometres between two places on the earth (as a sphere of the same volume: a few in a thousand off).
pub fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    let r = |d: f64| d.to_radians();
    let (p, q) = (r(a[0]), r(b[0]));
    let h = ((q - p) / 2.0).sin().powi(2) + p.cos() * q.cos() * ((r(b[1]) - r(a[1])) / 2.0).sin().powi(2);
    2.0 * 6371.0 * h.sqrt().min(1.0).asin()
}
/// Something that can be seen.
fn visible(c: char) -> bool {
    !(c.is_whitespace() || c.is_control() || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{feff}'))
}
#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Word(String),
    /// "(", and "-(".
    Open(bool),
    Close,
    Or,
}
/// Groups in groups, at most: what opens more is read as a word.
const DEEP: usize = 32;
fn tokens(s: &str) -> Vec<Tok> {
    let (mut v, mut cur, mut quoted, mut was) = (vec![], String::new(), false, false);
    // parentheses that are open, and those inside of a word ("clip(2)")
    let (mut depth, mut inside) = (0, 0);
    fn flush(v: &mut Vec<Tok>, cur: &mut String, was: &mut bool) {
        if !cur.is_empty() {
            let w = std::mem::take(cur);
            v.push(if w == "OR" && !*was { Tok::Or } else { Tok::Word(w) })
        }
        *was = false
    }
    for c in s.chars() {
        match c {
            '"' | '“' | '”' => (quoted, was) = (!quoted, true),
            c if quoted => cur.push(c),
            c if c.is_whitespace() => {
                inside = 0;
                flush(&mut v, &mut cur, &mut was)
            }
            '(' | '（' if !was && depth < DEEP && (cur.is_empty() || cur == "-") => {
                v.push(Tok::Open(cur == "-"));
                cur.clear();
                depth += 1
            }
            '(' | '（' => {
                inside += 1;
                cur.push(c)
            }
            ')' | '）' if inside > 0 => {
                inside -= 1;
                cur.push(c)
            }
            ')' | '）' if depth > 0 => {
                flush(&mut v, &mut cur, &mut was);
                v.push(Tok::Close);
                depth -= 1
            }
            '|' => {
                flush(&mut v, &mut cur, &mut was);
                v.push(Tok::Or)
            }
            // full-width colon of Chinese input
            '：' => cur.push(':'),
            c => cur.push(c),
        }
    }
    flush(&mut v, &mut cur, &mut was);
    v
}
/// Codecs of media, as they are written.
pub const CODECS: &[&str] = &[
    "aac", "ac3", "ac4", "aes3_d10", "aic", "alac", "alaw", "amr", "apac", "apv", "arriraw", "av1", "braw", "canon_raw", "cineform", "cinemadng", "dnxhd", "dts", "dv", "eac3", "ffv1", "flac", "h264", "hap", "hevc", "iamf", "ima4", "image", "jpeg2000",
    "legacy_video", "mjpeg", "mp2", "mp3", "mpeg1", "mpeg2", "mpeg4", "mpegh", "mulaw", "opus", "pcm", "phantom_cine", "png", "prores_422", "prores_422_hq", "prores_422_lt", "prores_422_proxy", "prores_4444", "prores_4444_xq", "prores_raw", "prores_raw_hq",
    "qtrle", "raw_video", "truehd", "unknown", "usac", "uyvy", "v210", "varicam_raw", "vorbis", "vp8", "vp9", "vvc", "xocn", "yuyv",
];
/// Some codec can be meant by this.
pub fn codec_known(v: &str) -> bool {
    // a profile is found by its words too: "422 HQ", "Main 10"
    let p = ["Apple ProRes 422 HQ LT Proxy 4444 XQ RAW", "Main 10 4:2:2 Rext High Baseline Extended Simple Advanced LC"];
    CODECS.iter().any(|c| has(c, v)) || v.split_whitespace().all(|w| p.iter().any(|p| has(p, w)))
}
/// Some colour space can be meant by this.
pub fn space_known(v: &str) -> bool {
    v == "unknown" || pn_color::spaces().iter().any(|s| has(s.id, v) || has(s.name, v)) || pn_color::input_space(v).is_some() || pn_color::UNPUBLISHED.iter().any(|u| has(u.name, v))
}
impl Query {
    /// What can match nothing, whatever there is: a colour space that does not exist, a number that is none. One sentence each.
    pub fn unknown(&self) -> Vec<String> {
        let say = |t: &Term| {
            let v = t.value.as_str();
            let f = FIELDS[t.field?].0;
            let number = || v.trim_end_matches(['k', 's']).parse::<f64>().is_ok();
            let word = |l: &[&str]| l.contains(&v);
            let good = match f {
                "space" => space_known(v),
                "codec" => codec_known(v),
                "fps" | "iso" | "dur" | "sure" => number(),
                "res" => number() || word(&["8k", "6k", "5k", "4k", "uhd", "hd", "fhd", "vertical", "竖"]) || v.split_once(['x', '×']).is_some_and(|(w, h)| w.parse::<u32>().is_ok() && h.parse::<u32>().is_ok()),
                "rating" => number() || word(&["reject", "rejected", "x"]),
                "used" => number() || word(&["yes", "true", "no", "false"]),
                "kind" => word(&["video", "audio", "sound", "still", "image"]),
                "offline" | "proxy" | "log" | "edited" | "good" | "sub" => yes(v).is_some(),
                "group" => number() || word(&["yes", "no"]),
                "sound" => SOUNDS.iter().any(|s| *s == v),
                "date" => date_like(v),
                "meta" => v.contains('='),
                "label" => v == "any" || serde_json::from_value::<LabelColor>(serde_json::json!(v)).is_ok(),
                "place" => yes(v).is_some() || near(v).is_some(),
                _ => true,
            };
            (!good).then(|| format!("{f}:{v} can match nothing: {f} is {}", FIELDS[t.field.unwrap_or(0)].1))
        };
        let mut out: Vec<String> = self.terms().into_iter().filter_map(say).collect();
        // a word with a colon that looks like a field and is none
        let field = |t: &Term| t.value.split_once(':').filter(|x| t.field.is_none() && x.0.len() > 1 && x.0.bytes().all(|b| b.is_ascii_alphabetic()) && !x.1.is_empty()).map(|x| x.0.to_string());
        out.extend(self.terms().into_iter().filter_map(field).map(|f| format!("{f}: is no field, so these words are looked for as text; fields are {}", FIELDS.iter().map(|x| x.0).collect::<Vec<_>>().join(", "))));
        out
    }
    pub fn parse(s: &str) -> Query {
        fn node(p: &Part, bare: &mut Vec<&'static str>) -> Option<Node> {
            match p {
                Part::Rule(r) => {
                    let field = FIELDS.iter().position(|f| f.0 == r.field);
                    let op = OPS.iter().find(|o| o.0 == r.op).map_or(Op::Is, |o| o.1);
                    let value = sys::folded(&r.value);
                    // a field without a value yet does not filter
                    if !value.chars().any(visible) {
                        bare.extend(field.map(|i| FIELDS[i].0));
                        return None;
                    }
                    Some(Node::Term(Term { not: r.not, field, op, value }))
                }
                Part::Group(g) => {
                    let of: Vec<Node> = g.of.iter().filter_map(|p| node(p, bare)).collect();
                    (!of.is_empty()).then_some(Node::Group { not: g.not, any: g.any, of })
                }
            }
        }
        let mut bare = vec![];
        let root = node(&Part::Group(Group::parse(s)), &mut bare);
        Query { root: root.into_iter().collect(), bare }
    }
    fn terms(&self) -> Vec<&Term> {
        fn walk<'a>(n: &'a Node, out: &mut Vec<&'a Term>) {
            match n {
                Node::Term(t) => out.push(t),
                Node::Group { of, .. } => of.iter().for_each(|x| walk(x, out)),
            }
        }
        let mut out = vec![];
        self.root.iter().for_each(|n| walk(n, &mut out));
        out
    }
    /// Fields without what they are compared with: for who does not type it just now this is a mistake, they would match everything.
    pub fn unfinished(&self) -> &[&'static str] {
        &self.bare
    }
    pub fn is_empty(&self) -> bool {
        self.root.is_empty()
    }
    /// The words that a picture may show: plain ones, and those of `seen:`.
    pub fn sought(&self) -> Vec<&str> {
        let seen = |t: &&&Term| !t.not && t.field.is_none_or(|f| FIELDS[f].0 == "seen" && !matches!(t.value.as_str(), "yes" | "no"));
        self.terms().iter().filter(seen).map(|t| t.value.as_str()).collect()
    }
    /// It asks what only albums know: whoever answers finds that out first.
    pub fn asks_albums(&self) -> bool {
        self.terms().iter().any(|t| t.field.is_some_and(|f| ALBUMS.contains(&FIELDS[f].0)))
    }
    pub fn matches(&self, m: &MediaItem, a: &Around) -> bool {
        self.root.iter().all(|n| n.holds(&|t| t.hit(m, a)))
    }
    /// Plain words of the query, for things that have nothing but a name.
    pub fn matches_name(&self, name: &str, more: &str) -> bool {
        self.matches_flagged(name, more, &[])
    }
    /// Words and flags, for things that have a name and flags.
    pub fn matches_flagged(&self, name: &str, more: &str, flags: &[LabelColor]) -> bool {
        let n = sys::folded(name);
        let more = &*sys::folded(more);
        let field = |t: &Term, i: usize| FIELDS[i].0 == "flag" && flagged(&t.value, flags);
        self.root.iter().all(|x| x.holds(&|t| t.field.map_or_else(|| n.contains(&t.value) || more.contains(&t.value), |i| field(t, i))))
    }
}
fn flagged(v: &str, flags: &[LabelColor]) -> bool {
    match v {
        "any" | "yes" | "true" => !flags.is_empty(),
        "no" | "false" | "none" | "否" => flags.is_empty(),
        v => flags.iter().any(|f| serde_json::to_value(f).ok().is_some_and(|x| x.as_str() == Some(v))),
    }
}
impl Node {
    fn holds(&self, hit: &dyn Fn(&Term) -> bool) -> bool {
        match self {
            Node::Term(t) => hit(t) != t.not,
            Node::Group { not, any: true, of } => of.iter().any(|n| n.holds(hit)) != *not,
            Node::Group { not, of, .. } => of.iter().all(|n| n.holds(hit)) != *not,
        }
    }
}
/// A year, a month, a day, a time of it.
fn date_like(v: &str) -> bool {
    !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || "-/.:t ".contains(c))
}
/// As files write dates ("2026:09:03 06:00:00", "2026/9/3" by hand), so that they can be compared as texts.
fn date_text(v: &str) -> String {
    let (day, time) = v.split_once(['T', 't', ' ']).map_or((v, None), |x| (x.0, Some(x.1)));
    let day: Vec<String> = day.split(['-', '/', '.', ':']).map(|n| if n.len() == 1 { format!("0{n}") } else { n.to_string() }).collect();
    day.join("-") + &time.map_or(String::new(), |t| format!("t{t}"))
}
/// Of two dates as far as the second one says: a year compares years.
fn when(op: Op, x: &str, v: &str) -> bool {
    let (x, v) = (date_text(x), date_text(v));
    let Some(x) = x.get(..v.len()) else { return false };
    match op {
        Op::Is | Op::Same => x == v,
        Op::Less => *x < *v,
        Op::LessEq => *x <= *v,
        Op::More => *x > *v,
        Op::MoreEq => *x >= *v,
    }
}
fn num(op: Op, x: f64, v: &str) -> bool {
    let Ok(y) = v.trim_end_matches(['k', 's']).parse::<f64>() else { return false };
    match op {
        Op::Is | Op::Same => (x - y).abs() < 0.011,
        Op::Less => x < y,
        Op::LessEq => x <= y + 1e-6,
        Op::More => x > y,
        Op::MoreEq => x >= y - 1e-6,
    }
}
fn has(s: &str, v: &str) -> bool {
    let s = sys::folded(s);
    // "zf" finds "NIKON Z f"
    s.contains(v) || (v.len() > 1 && s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().contains(&v.chars().filter(|c| c.is_alphanumeric()).collect::<String>()))
}
/// Names of bins with those they lie in: "Day 1/Camera A".
pub fn bin_paths(p: &Project) -> std::collections::HashMap<pn_base::Id, String> {
    let by_id: std::collections::HashMap<pn_base::Id, &Bin> = p.bins.iter().rev().map(|b| (b.id, b)).collect();
    p.bins
        .iter()
        .map(|b| {
            let (mut names, mut up) = (vec![b.name.as_str()], b.parent);
            while let Some(x) = by_id.get(&up).filter(|_| up != 0 && names.len() < 64) {
                names.push(&x.name);
                up = x.parent;
            }
            names.reverse();
            (b.id, names.join("/"))
        })
        .collect()
}
/// Per cent of a kind in "speech 82 %, music 12 %".
fn share_of(heard: &str, kind: &str) -> Option<f64> {
    heard.split(", ").find_map(|p| p.strip_prefix(kind)?.trim().strip_suffix('%')?.trim().parse().ok())
}
/// Yes or no, as a search says it; None: neither, and such a term matches nothing (`Query::unknown` says so).
fn yes(v: &str) -> Option<bool> {
    match v {
        "yes" | "1" | "true" | "是" => Some(true),
        "no" | "0" | "false" | "否" => Some(false),
        _ => None,
    }
}
/// It is so, as asked: `place:yes` of what has a place.
fn so(it: bool, v: &str) -> bool {
    yes(v) == Some(it)
}
fn label(m: &MediaItem) -> String {
    serde_json::to_value(m.label).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}
/// Everything that is written about an item, lower case.
/// Other ways to write a camera: "NIKON Z f" → "nikonzf", "ILCE-7RM5" → "a7r5", "a7rv".
fn camera_names(model: &str) -> Vec<String> {
    let mut v = vec![];
    if model.contains([' ', '-']) {
        v.push(model.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect())
    }
    if let Some((base, gen_)) = model.strip_prefix("ILCE-").and_then(|r| r.rsplit_once('M')) {
        if let Some(r) = gen_.parse::<usize>().ok().and_then(|n| ["", "i", "ii", "iii", "iv", "v", "vi", "vii"].get(n)) {
            v.push(format!("a{}{gen_}", base.to_lowercase()));
            v.push(format!("a{}{r}", base.to_lowercase()));
        }
    }
    v
}
pub fn text_of(m: &MediaItem) -> String {
    text_with(m, "")
}
/// Stands between what is written about an item and what is seen in its pictures.
const SEEN: char = '\u{1}';
/// With more words that it is found by.
pub fn text_with(m: &MediaItem, more: &str) -> String {
    let mut s = String::with_capacity(256);
    let mut add = |x: &str| {
        if !x.is_empty() {
            s.push_str(&sys::folded(x));
            s.push('\n');
        }
    };
    for x in [m.name.as_str(), &m.notes, &m.info.reel, &m.info.container, m.color_space(), &m.path] {
        add(x)
    }
    if let Some(d) = pn_color::input_space(m.color_space()) {
        add(d.name)
    }
    for k in &m.keywords {
        add(k)
    }
    for v in m.fields.values() {
        add(v)
    }
    for v in &m.info.video {
        add(&v.codec);
        add(&v.profile);
        add(&format!("{}x{} {}", v.width, v.height, v.rate));
    }
    for a in &m.info.audio {
        add(&a.codec)
    }
    for (k, v) in &m.info.meta {
        if !k.starts_with("ftyp") {
            add(v)
        }
    }
    for n in camera_names(m.info.camera()) {
        add(&n)
    }
    s.push_str(more);
    s.push_str(&seen_in(m));
    match sys::nfc(&s) {
        std::borrow::Cow::Borrowed(_) => s,
        std::borrow::Cow::Owned(t) => t,
    }
}
/// What a sight is found by, as `sys::folded` writes it. (Labels are English: a dog is found by 狗 too.)
pub fn sight_text(kind: seen::What, x: &seen::Sight) -> String {
    // (hundreds of thousands of them are looked through: letters without accents are folded at once)
    let mut s = if x.text.is_ascii() { x.text.to_ascii_lowercase() } else { sys::folded(&x.text) };
    if kind == seen::What::Things {
        for w in x.text.split(", ").flat_map(pn_vision::words::said) {
            s.push(' ');
            s.push_str(w)
        }
    }
    s
}
/// What is seen in its pictures, each text once; nothing where nobody looked.
fn seen_in(m: &MediaItem) -> String {
    let mut s = String::new();
    let mut once = std::collections::HashSet::new();
    for (kind, x) in m.sights() {
        if !once.insert((kind, x.text.as_str())) {
            continue;
        }
        if s.is_empty() {
            s.push(SEEN)
        }
        s.push_str(&sight_text(kind, x));
        s.push('\n');
    }
    s
}
impl Term {
    fn hit(&self, m: &MediaItem, a: &Around) -> bool {
        let v = self.value.as_str();
        let Some(f) = self.field else {
            return sys::folded(a.more).contains(v)
                || match a.text {
                    Some(t) => t.contains(v),
                    None => text_of(m).contains(v),
                };
        };
        let meta = |k: &str| m.info.meta.get(k).map(String::as_str).unwrap_or("");
        let first = m.info.video.first();
        let has = |s: &str, v: &str| if self.op == Op::Same { s.to_lowercase() == v } else { has(s, v) };
        match FIELDS[f].0 {
            "name" => has(&m.name, v) || self.op == Op::Same && pn_base::file_stem(&m.name).to_lowercase() == v,
            "cam" => has(m.info.camera(), v) || has(meta("camera.make"), v) || has(&format!("{} {}", meta("camera.make"), m.info.camera()), v),
            "space" => has(m.color_space(), v) || pn_color::input_space(m.color_space()).is_some_and(|d| has(d.name, v)),
            "codec" => m.info.video.iter().any(|s| has(&s.codec, v) || has(&s.profile, v)) || m.info.audio.iter().any(|s| has(&s.codec, v)),
            "fps" => first.is_some_and(|s| {
                let whole = v.parse::<i64>().is_ok();
                num(self.op, if whole && self.op == Op::Is { s.rate.nominal() as f64 } else { s.rate.fps() }, v)
            }),
            "res" => first.is_some_and(|s| {
                let long = s.width.max(s.height);
                match v {
                    "8k" => long >= 7600,
                    "6k" => (5600..7600).contains(&long),
                    "5k" => (4600..5600).contains(&long),
                    "4k" | "uhd" => (3800..4600).contains(&long),
                    "hd" | "fhd" => long == 1920,
                    "vertical" | "竖" => s.height > s.width,
                    v => match v.split_once(['x', '×']) {
                        Some((w, h)) => w.parse() == Ok(s.width) && h.parse() == Ok(s.height),
                        None => num(self.op, s.height as f64, v),
                    },
                }
            }),
            "iso" => meta("iso").parse::<f64>().is_ok_and(|x| num(self.op, x, v)),
            "lens" => has(meta("lens"), v),
            "flag" => flagged(v, a.flags.unwrap_or(&m.flags)),
            "label" => label(m) == v || (v == "any" && m.label != LabelColor::None),
            "rating" => {
                if matches!(v, "reject" | "rejected" | "x") { m.rating < 0 || a.off } else { num(self.op, m.rating as f64, v) }
            }
            "used" => {
                if matches!(v, "yes" | "true") { a.used > 0 } else if matches!(v, "no" | "false") { a.used == 0 } else { num(self.op, a.used as f64, v) }
            }
            "kind" => match v {
                "audio" | "sound" => !m.info.has_video(),
                "still" | "image" => m.info.is_still(),
                "video" => m.info.has_video() && !m.info.is_still(),
                _ => false,
            },
            "dur" => num(self.op, m.info.duration.secs(), v),
            "date" => {
                let d = ["date", "creation_time"].iter().map(|k| meta(k)).find(|d| !d.is_empty()).unwrap_or("");
                !d.is_empty() && when(self.op, d, v)
            }
            "reel" => has(&m.info.reel, v),
            "note" => has(&m.notes, v),
            "key" => m.keywords.iter().any(|k| has(k, v)),
            "bin" => has(a.bin, v) || self.op == Op::Same && a.bin.rsplit('/').next().is_some_and(|b| b.to_lowercase() == v),
            "offline" => so(a.offline, v),
            "place" => match near(v) {
                Some((at, km)) => m.located().is_some_and(|p| apart(p, at) <= km),
                None => so(m.located().is_some(), v),
            },
            "proxy" => so(!m.proxy().is_empty(), v),
            "log" => so(m.info.has_video() && pn_color::space(m.color_space()).scene_referred(), v),
            "seen" => match v {
                "yes" | "no" => so(m.seen.iter().any(|s| s.is_of(m)), v),
                v => match a.text {
                    Some(t) => t.split_once(SEEN).is_some_and(|t| t.1.contains(v)),
                    None => seen_in(m).contains(v),
                },
            },
            // kept by `media_analyze op=sound`: "speech 82 %, music 12 %"
            "sound" => match v {
                "yes" | "no" => so(!meta("sound.kind").is_empty(), v),
                v => meta("sound.kind") == v || share_of(meta("sound.heard"), v).is_some_and(|s| s >= 25.0),
            },
            "good" => so(m.good, v),
            "edited" => so(a.edited, v),
            "group" => match v {
                "yes" | "no" => so(a.set > 1, v),
                v => num(self.op, a.set as f64, v),
            },
            "album" => match v {
                "yes" | "no" => so(!a.albums.is_empty(), v),
                v => a.albums.lines().any(|n| has(n, v)),
            },
            "sub" => so(m.limit.is_some(), v),
            // a scene is the whole word: "1" is not "12"
            k @ ("scene" | "shot" | "take") => match (self.op, m.field(k)) {
                (Op::Is | Op::Same, x) => x.to_lowercase() == v,
                (op, x) => x.parse::<f64>().is_ok_and(|x| num(op, x, v)),
            },
            "field" => match v.split_once('=') {
                Some((k, x)) => m.fields.iter().any(|(n, y)| n.to_lowercase() == k && has(y, x)),
                None => m.fields.keys().any(|n| n.to_lowercase() == v),
            },
            "meta" => match v.split_once('=') {
                Some((k, x)) => m.info.meta.iter().any(|(n, y)| (n.eq_ignore_ascii_case(k) || n.rsplit('.').next().is_some_and(|l| l.eq_ignore_ascii_case(k))) && has(y, x)),
                None => false,
            },
            "person" => {
                let heard = m.transcripts.iter().flat_map(|t| &t.speakers).map(|s| s.name.as_str());
                let seen = m.info.meta.get("faces.people").into_iter().flat_map(|s| s.split(", "));
                let mut named = heard.chain(seen).filter(|s| !s.trim().is_empty());
                match v {
                    "yes" | "no" => so(named.next().is_some(), v),
                    v => named.any(|s| has(s, v)),
                }
            }
            "sure" => {
                let c = if m.color_space_override.is_empty() { m.info.color_confidence as f64 } else { 1.0 };
                num(self.op, c, v)
            }
            _ => false,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_base::FrameRate;
    fn zf() -> MediaItem {
        let mut m = MediaItem { name: "DSC_2101.MOV".into(), notes: "golden hour".into(), rating: 4, keywords: vec!["沙丘".into()], ..Default::default() };
        m.info.video.push(VideoStream { codec: "hevc".into(), width: 3840, height: 2160, rate: FrameRate::new(60000, 1001), ..Default::default() });
        m.info.color_space = "nlog".into();
        m.info.color_confidence = 0.6;
        m.flags = vec![LabelColor::Green, LabelColor::Pink];
        m.good = true;
        m.info.meta.insert("slate.scene".into(), "12".into());
        m.fields.insert("take".into(), "3b".into());
        m.fields.insert("mood".into(), "calm".into());
        for (k, v) in [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f"), ("iso", "800"), ("lens", "NIKKOR Z 24-70mm f/2.8 S"), ("date", "2026-09-03T06:00:00")] {
            m.info.meta.insert(k.into(), v.into());
        }
        m
    }
    #[test]
    fn fields_words_and_not() {
        let m = zf();
        let a = Around { used: 2, bin: "Day 01", ..Default::default() };
        for (q, want) in [
            ("", true),
            ("dsc_21", true),
            ("golden", true),
            ("沙丘", true),
            ("cam:zf", true),
            ("cam：\"Z f\"", true),
            ("cam:sony", false),
            ("-cam:sony", true),
            ("fps:60", true),
            ("fps:59.94", true),
            ("fps:>50", true),
            ("fps:24", false),
            ("iso:800", true),
            ("iso:<400", false),
            ("res:4k res:2160 res:3840x2160", true),
            ("codec:hevc space:n-log", true),
            ("rating:>=3 used:2", true),
            ("used:0", false),
            ("rating:reject", false),
            ("date:2026-09", true),
            ("bin:day", true),
            ("sure:<0.7", true),
            ("offline:yes", false),
            ("lens:24-70", true),
            ("label:", true),
            ("good:yes", true),
            ("sub:yes", false),
            ("scene:12 take:3b", true),
            ("scene:1", false),
            ("scene:>=10", true),
            ("field:mood=calm", true),
            ("field:mood=wild", false),
            ("field:weather", false),
            ("calm", true),
            ("nikkor golden", true),
            ("nikkor nothing", false),
            // exactly
            ("name:dsc", true),
            ("name:=dsc", false),
            ("name:=dsc_2101.mov", true),
            ("name:=DSC_2101", true),
            ("cam:=\"nikon z f\"", true),
            ("cam:=nikon", false),
            ("note:=golden", false),
            ("key:=沙丘", true),
            ("keyword:沙丘", true),
            ("keyword:snow", false),
            ("camera:zf", true),
            ("bin:=\"day 01\"", true),
            ("flag:pink", true),
            ("flag:green flag:pink", true),
            ("flag:blue", false),
            ("-flag:blue flag:any", true),
            ("flag:no", false),
        ] {
            assert_eq!(Query::parse(q).matches(&m, &a), want, "{q}");
        }
    }
    /// Where it was taken: as the file says it, or as it was told, and near a place by kilometres; what cannot be a place is said.
    #[test]
    fn places() {
        let (mut m, a) = (zf(), Around::default());
        let is = |m: &MediaItem, q: &str| Query::parse(q).matches(m, &a);
        assert!(is(&m, "place:no") && !is(&m, "place:yes") && !is(&m, "place:48.85,2.35"));
        m.info.meta.insert("gps".into(), "+48.8584+2.2945/".into());
        // (the Louvre is 3.2 km from the Eiffel tower)
        for (q, want) in [("place:yes", true), ("place:48.8606,2.3376", true), ("place:48.8606,2.3376,3", false), ("place:48.8606,2.3376,3.5", true), ("place:-33.86,151.21,1000", false), ("-place:no", true)] {
            assert_eq!(is(&m, q), want, "{q}")
        }
        m.fields.insert("gps".into(), "-33.856784+151.215297/".into());
        assert!(is(&m, "place:-33.86,151.21") && !is(&m, "place:48.8606,2.3376"));
        assert!((apart([48.8584, 2.2945], [48.8606, 2.3376]) - 3.16).abs() < 0.05, "{}", apart([48.8584, 2.2945], [48.8606, 2.3376]));
        assert!(Query::parse("place:paris place:91,0 place:yes place:1,2,0").unknown().len() == 3, "{:?}", Query::parse("place:paris place:91,0").unknown());
        // and what is said to match nothing matches nothing, of a photo with a place and of one without
        let bare = zf();
        for q in ["place:paris", "place:91,0", "place:48.85,2.35,0", "place:48.85,2.35,-5", "place:0,0", "good:maybe", "offline:paris", "sub:x"] {
            assert!(!Query::parse(q).unknown().is_empty() && !is(&m, q) && !is(&bare, q), "{q}")
        }
    }
    /// A question that nobody means is read all the same, and ends.
    #[test]
    fn a_question_has_an_end() {
        let deep = "(".repeat(200_000) + "cam:zf" + &")".repeat(200_000);
        for q in [deep.clone(), "-(".repeat(200_000), "( ".repeat(200_000) + "cam:zf", "(cam:zf | ".repeat(200_000), ")".repeat(200_000) + "cam:zf", "cam:zf | ".repeat(20_000), "x (y | (".repeat(50_000)] {
            let g = Group::parse(&q);
            fn depth(g: &Group) -> usize {
                1 + g.of.iter().map(|p| if let Part::Group(x) = p { depth(x) } else { 0 }).max().unwrap_or(0)
            }
            assert!(depth(&g) <= DEEP + 1, "{}", depth(&g));
            assert_eq!(Group::parse(&g.written()).written(), g.written());
            Query::parse(&q).matches(&zf(), &Default::default());
        }
        // as deep as groups go they are groups
        let n = DEEP;
        assert!(Query::parse(&("-(".repeat(n) + "cam:zf" + &")".repeat(n))).matches(&zf(), &Default::default()));
        assert!(!Query::parse(&("-(".repeat(n - 1) + "cam:zf" + &")".repeat(n - 1))).matches(&zf(), &Default::default()));
    }
    /// The truth table: every way to put four rules together, over items of which each holds for another set of them.
    #[test]
    fn groups_are_what_they_say() {
        let item = |k: u32| {
            let mut m = MediaItem { name: format!("i{k}.mov"), rating: if k & 2 > 0 { 4 } else { 0 }, good: k & 4 > 0, ..Default::default() };
            m.info.meta.insert("camera.model".into(), if k & 1 > 0 { "NIKON Z f" } else { "ILCE-7RM5" }.into());
            if k & 8 > 0 {
                m.keywords.push("night sky".into())
            }
            m
        };
        let atom = |i: usize, not: bool| {
            let (field, op, value) = [("cam", "", "z f"), ("rating", ">=", "3"), ("good", "", "yes"), ("key", "=", "night sky")][i];
            Part::Rule(Rule { not, field, op, value: value.into() })
        };
        struct Rng(u64);
        impl Rng {
            fn n(&mut self, n: u64) -> u64 {
                self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (self.0 >> 33) % n
            }
        }
        fn made(r: &mut Rng, depth: u32, atom: &dyn Fn(usize, bool) -> Part) -> Part {
            if depth == 0 || r.n(3) == 0 {
                return atom(r.n(4) as usize, r.n(3) == 0);
            }
            let of = (0..1 + r.n(3)).map(|_| made(r, depth - 1, atom)).collect();
            Part::Group(Group { not: r.n(4) == 0, any: r.n(2) == 0, of })
        }
        fn holds(p: &Part, k: u32) -> bool {
            match p {
                Part::Rule(r) => (k >> ["cam", "rating", "good", "key"].iter().position(|f| *f == r.field).unwrap() & 1 == 1) != r.not,
                Part::Group(g) => (if g.any { g.of.iter().any(|p| holds(p, k)) } else { g.of.iter().all(|p| holds(p, k)) }) != g.not,
            }
        }
        let items: Vec<MediaItem> = (0..16).map(item).collect();
        let mut r = Rng(7);
        let mut kinds = std::collections::HashSet::new();
        for _ in 0..4000 {
            let g = Group { not: r.n(4) == 0, any: r.n(2) == 0, of: (0..1 + r.n(3)).map(|_| made(&mut r, 3, &atom)).collect() };
            let text = g.written();
            let q = Query::parse(&text);
            let want: Vec<bool> = (0..16).map(|k| holds(&Part::Group(g.clone()), k)).collect();
            let got: Vec<bool> = items.iter().map(|m| q.matches(m, &Default::default())).collect();
            assert_eq!(got, want, "{text}");
            // read and written again it asks the same, and stays as it is written
            let again = Group::parse(&text).written();
            assert_eq!(Query::parse(&again), q, "{text} / {again}");
            assert_eq!(Group::parse(&again).written(), again, "{text}");
            kinds.insert(want);
        }
        assert!(kinds.len() > 400, "{}", kinds.len());
    }
    #[test]
    fn either_of_two() {
        let m = zf();
        let a = Around { used: 2, bin: "Day 01", ..Default::default() };
        for (q, want) in [
            ("cam:sony | cam:zf", true),
            ("cam:sony OR cam:zf", true),
            ("cam:sony|cam:canon", false),
            // what stands side by side binds more than either
            ("cam:zf rating:5 | iso:800", true),
            ("cam:zf (rating:5 | iso:800)", true),
            ("cam:sony (rating:4 | iso:800)", false),
            ("cam:sony rating:4 | iso:400", false),
            ("-(cam:zf rating:4)", false),
            ("-(cam:zf rating:5)", true),
            ("-(cam:sony | rating:4)", false),
            ("(cam:sony | (cam:zf -used:0)) golden", true),
            // the words themselves
            ("cam:sony \"OR\" cam:zf", false),
            ("cam:sony or cam:zf", false),
            ("golden \"OR\" hour", true),
            // not closed, nothing in it, nothing beside it
            ("(cam:sony | cam:zf", true),
            ("cam:zf |", true),
            ("| cam:sony", false),
            ("() cam:zf", true),
            ("()", true),
            ("dsc_2101)", false),
            ("cam:zf (rating:", true),
            // dates are compared as far as they are given
            ("date:>=2026-09-03", true),
            ("date:>2026-09-03", false),
            ("date:>2026-09-02", true),
            ("date:<2026-10", true),
            ("date:<=2026", true),
            ("date:<2026", false),
            ("date:2026/9/3", true),
            ("date:>2026-08 date:<2026-10", true),
            // what the file says
            ("meta:iso=800", true),
            ("meta:lens=nikkor", true),
            ("meta:camera.make=nikon", true),
            ("meta:iso=400", false),
            ("person:yes", false),
            ("person:no", true),
        ] {
            assert_eq!(Query::parse(q).matches(&m, &a), want, "{q}");
        }
        assert_eq!(Query::parse("(rating: | cam:)").unfinished(), ["rating", "cam"]);
        assert!(Query::parse("(cam:zf | date:soon)").unknown()[0].starts_with("date:soon can match nothing"));
        let clip = MediaItem { name: "clip(2).mov".into(), ..Default::default() };
        assert!(Query::parse("clip(2)").matches(&clip, &Default::default()));
        // who speaks
        let mut m = zf();
        let speakers = [(1, "Li Wei"), (2, "")].map(|(id, n)| pn_model::transcript::Speaker { id, name: n.into(), ..Default::default() }).to_vec();
        m.transcripts.push(std::sync::Arc::new(pn_model::transcript::Transcript { speakers, ..Default::default() }));
        for (q, want) in [("person:\"li wei\"", true), ("person:yes", true), ("person:no", false), ("person:wang", false), ("-person:wang person:=\"li wei\"", true)] {
            assert_eq!(Query::parse(q).matches(&m, &a), want, "{q}");
        }
        // voices without a name are nobody's
        let mut m = zf();
        m.transcripts.push(std::sync::Arc::new(pn_model::transcript::Transcript { speakers: vec![pn_model::transcript::Speaker { id: 1, ..Default::default() }], ..Default::default() }));
        assert!(Query::parse("person:no -person:yes").matches(&m, &a));
    }
    /// What the parts of a question are, and that they are written as they were.
    #[test]
    fn parts_of_a_question() {
        for (q, want) in [
            ("cam:zf   rating:>=3", "cam:zf rating:>=3"),
            ("cam:\"z f\" | cam:zf", "cam:\"z f\" | cam:zf"),
            ("(cam:a | cam:b) -(used:0 rating:<2)", "(cam:a | cam:b) -(used:0 rating:<2)"),
            ("((a))", "a"),
            ("(a b) c", "a b c"),
            ("(a | b) | c", "a | b | c"),
            ("a b | c", "(a b) | c"),
            ("-(a)", "-a"),
            ("-(-a)", "a"),
            ("\"a | b\"", "\"a | b\""),
        ] {
            assert_eq!(Group::parse(q).written(), want, "{q}");
        }
        // values that hold what groups are written with
        for v in ["a)", "(old)", "a|b", "OR", "take(2)", "a) | (b", "two words"] {
            for field in ["key", ""] {
                let r = |value: &str| Part::Rule(Rule { not: false, field, op: if field.is_empty() { "" } else { "=" }, value: value.into() });
                let g = Group { not: false, any: false, of: vec![r("x"), Part::Group(Group { not: true, any: true, of: vec![r(v), r("y")] })] };
                assert_eq!(Group::parse(&g.written()), g, "{field}:{v}");
            }
        }
        let g = Group::parse("-cam:>=x golden");
        assert_eq!(g.of, [Part::Rule(Rule { not: true, field: "cam", op: ">=", value: "x".into() }), Part::Rule(Rule { not: false, field: "", op: "", value: "golden".into() })]);
    }
    #[test]
    fn names_only() {
        assert!(Query::parse("粗剪").matches_name("EP01 粗剪", ""));
        assert!(Query::parse("cujian").matches_name("EP01 粗剪", "cujian cj"));
        assert!(!Query::parse("cam:zf").matches_name("EP01", ""));
    }
}
