//! TTML and what is made of it: iTunes Timed Text, DFXP, IMSC 1.1 (text), EBU-TT and EBU-TT-D. Styles, regions, spans, all time expressions.
use super::parts::{Look, Rich, hex_color, parse_color, pieces, report_runs};
use super::{BOLD, Cue, CueList, clock, report_speakers, report_style, report_weights, set, set_f, value};
use crate::exact::{bounded, from_units};
use crate::notes::Notes;
use crate::xml::{self, Element, Node, parse_f64};
use pn_base::*;
use pn_model::ParamSet;
use std::cell::Cell;
use std::collections::HashMap;

const CARRIED: [&str; 11] = ["font", "size", "weight", "italic", "color", "position", "align", "valign", "direction", "box", "box_color"];
/// The size that captions have: 100 % (one cell) where the picture has this many rows of cells.
const SIZE: f32 = 46.0;
const ROWS: f32 = 24.0;
/// Moments at which parts of a caption come and go that are looked at.
const MOST_PARTS: usize = 200;

// ---- reading
struct Timing {
    rate: FrameRate,
    /// Ticks a second.
    ticks: (i64, i64),
    drop: bool,
    /// Clock times with frames are timecode.
    smpte: bool,
    /// A time in frames was read.
    counted: Cell<bool>,
}
impl Timing {
    fn of(root: &Element, fallback: FrameRate) -> Timing {
        // (a whole number by the standard; "29.97" is found too)
        let frames = root.get("frameRate").and_then(FrameRate::parse).filter(|r| crate::build::sane_rate(*r));
        let mult = root.get("frameRateMultiplier").and_then(|m| {
            let mut w = m.split([' ', ':']).filter_map(|x| x.parse::<i32>().ok());
            Some((w.next().filter(|n| *n > 0)?, w.next().filter(|d| *d > 0)?))
        });
        let (n, d) = mult.unwrap_or((1, 1));
        let rate = frames.and_then(|f| Some(FrameRate::new(f.num.checked_mul(n)?, f.den.checked_mul(d)?))).filter(|r| crate::build::sane_rate(*r));
        let g = |r: FrameRate| crate::exact::gcd(r.num as u64, r.den as u64) as i32;
        // (999 1000 is how iTunes Timed Text writes 1000 1001: both are the rate of NTSC, which alone drops frames)
        let ntsc = |r: FrameRate| FrameRate::from_f64(r.fps()).filter(|s| s.is_ntsc());
        let rate = rate.map_or(fallback, |r| ntsc(r).unwrap_or(FrameRate::new(r.num / g(r), r.den / g(r))));
        // (TTML 1, 6.2.12: a tick is a part of a frame where a frame rate is said and no tick rate, else a second)
        let parts = root.get("subFrameRate").and_then(|t| t.parse::<i64>().ok()).filter(|t| (1..=1000).contains(t)).unwrap_or(1);
        let ticks = root.get("tickRate").and_then(|t| t.parse::<i64>().ok()).filter(|t| (1..=1_000_000_000).contains(t)).map(|t| (t, 1));
        let ticks = ticks.unwrap_or(if frames.is_some() { (rate.num as i64 * parts, rate.den as i64) } else { (1, 1) });
        Timing {
            rate,
            ticks,
            drop: root.get("dropMode").is_some_and(|d| d.starts_with("drop")),
            smpte: root.get("timeBase") == Some("smpte"),
            counted: Cell::new(false),
        }
    }
    /// "00:00:01.5", "00:00:01:12", "1.5s", "250ms", "36f", "1000t", "2m", "1h".
    fn parse(&self, s: &str) -> Option<Time> {
        let s = s.trim();
        if s.contains(':') {
            let parts: Vec<&str> = s.split([':', ';']).collect();
            if parts.len() == 4 {
                self.counted.set(true);
                let frame: f64 = parse_f64(parts[3])?;
                let secs = super::parse_clock(&parts[..3].join(":"))?;
                if self.smpte {
                    // timecode counts frames of the nominal rate
                    let n = crate::clock::parse_label(
                        self.rate,
                        &format!("{}:{}", parts[..3].join(":"), frame as i64),
                        self.drop || s.contains(';'),
                    )?;
                    return crate::exact::frame_time(self.rate, n);
                }
                return bounded(secs.0 as i128 + from_units(frame, self.rate.num as i64, self.rate.den as i64)?.0 as i128);
            }
            return super::parse_clock(s);
        }
        let unit = s.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        let v = parse_f64(&s[..s.len() - unit.len()])?;
        match unit {
            "h" => from_units(v * 3600.0, 1, 1),
            "m" => from_units(v * 60.0, 1, 1),
            "s" => from_units(v, 1, 1),
            "ms" => from_units(v, 1000, 1),
            "f" => {
                self.counted.set(true);
                from_units(v, self.rate.num as i64, self.rate.den as i64)
            }
            "t" => from_units(v, self.ticks.0, self.ticks.1),
            _ => None,
        }
    }
}
type Attrs = HashMap<String, String>;
/// Styling attributes, with those of referenced styles underneath.
struct Sheet {
    styles: HashMap<String, Attrs>,
    regions: HashMap<String, Attrs>,
    /// What holds where nothing else is said (TTML 2, 8.1.1: `initial`).
    initial: Attrs,
    /// When regions are there, as they say it (TTML 1, 9.3.2: begin, dur and end of a region).
    times: HashMap<String, [Option<String>; 3]>,
}
const STYLING: [&str; 17] = [
    "writingMode",
    "display",
    "visibility",
    "position",
    "ruby",
    "color",
    "backgroundColor",
    "fontStyle",
    "fontWeight",
    "fontSize",
    "fontFamily",
    "textAlign",
    "displayAlign",
    "origin",
    "extent",
    "textDecoration",
    "textOutline",
];
impl Sheet {
    fn of(root: &Element) -> Sheet {
        let mut s = Sheet { styles: HashMap::new(), regions: HashMap::new(), initial: Attrs::new(), times: HashMap::new() };
        let head =
            |name: &str| root.child("head").and_then(|h| h.child(name)).map(|l| l.elements().collect::<Vec<_>>()).unwrap_or_default();
        for e in head("styling").into_iter().filter(|e| e.name == "initial") {
            s.initial.extend(s.attrs(e))
        }
        // later styles may build on earlier ones
        for e in head("styling").into_iter().filter(|e| e.name == "style") {
            let a = s.attrs(e);
            if let Some(id) = e.get("id") {
                s.styles.insert(id.into(), a);
            }
        }
        for e in head("layout").into_iter().filter(|e| e.name == "region") {
            let mut a = s.attrs(e);
            for inner in e.all("style") {
                a.extend(s.attrs(inner));
            }
            if let Some(id) = e.get("id") {
                s.regions.insert(id.into(), a);
                s.times.insert(id.into(), ["begin", "end", "dur"].map(|k| e.get(k).map(str::to_string)));
            }
        }
        s
    }
    fn attrs(&self, e: &Element) -> Attrs {
        let mut out = Attrs::new();
        for id in e.get("style").into_iter().flat_map(str::split_whitespace) {
            out.extend(self.styles.get(id).cloned().unwrap_or_default());
        }
        out.extend(e.attrs.iter().filter(|a| STYLING.contains(&a.0.as_str())).cloned());
        out
    }
}
/// What is inside has its own; a size in percent is of the one around it.
fn inside(mut around: Attrs, own: Attrs) -> Attrs {
    let percent = |a: &Attrs| a.get("fontSize").and_then(|s| s.trim().strip_suffix('%')?.trim().parse::<f32>().ok());
    let both = percent(&around).zip(percent(&own));
    around.extend(own);
    if let Some((a, b)) = both {
        around.insert("fontSize".into(), format!("{}%", a * b / 100.0));
    }
    around
}
/// What lengths of the document are measured in: pixels, cells.
struct Measure {
    px: [f32; 2],
    cells: [f32; 2],
}
impl Measure {
    /// `itt`: iTunes has no sizes; 100 % is what captions have.
    fn of(root: &Element, sheet: &Sheet, itt: bool) -> Measure {
        let two = |k: &str, unit: &str| {
            let v: Vec<f32> = root.get(k)?.split_whitespace().filter_map(|x| x.strip_suffix(unit)?.parse().ok()).filter(|v| (1.0..1e5).contains(v)).collect();
            <[f32; 2]>::try_from(v).ok()
        };
        // (files of Pounce before 0.5 do not say their cells)
        let ours = sheet.styles.contains_key("normal") && sheet.regions.get("bottom").and_then(|r| r.get("origin")).is_some_and(|o| o == "0% 85%");
        // TTML 1, 6.2.1: 32 by 15 where nothing is said
        let usual = if itt || ours { [40.0, ROWS] } else { [32.0, 15.0] };
        Measure { px: two("extent", "px").unwrap_or([1920.0, 1080.0]), cells: two("cellResolution", "").unwrap_or(usual) }
    }
    /// A letter of 100 %, at 1080 lines.
    fn cell(&self) -> f32 {
        SIZE * ROWS / self.cells[1]
    }
    /// A length of which 1 is the whole picture.
    fn part(&self, v: &str, axis: usize) -> Option<f32> {
        let unit = v.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'));
        let n = v[..v.len() - unit.len()].parse::<f32>().ok().filter(|n| n.is_finite())?;
        Some(match unit {
            "%" | "rw" | "rh" => n / 100.0,
            "c" => n / self.cells[axis],
            "px" => n / self.px[axis],
            _ => return None,
        })
    }
}
/// What is said of the programme anywhere in the head of an EBU document.
fn deep<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    e.elements().find_map(|c| if c.name == name { Some(c) } else { deep(c, name) })
}
pub(super) fn read(bytes: &[u8], rate: Option<FrameRate>, list: &mut CueList, notes: &mut Notes) -> Result<()> {
    read_as(bytes, false, rate, list, notes)
}
/// `itt`: it is an iTunes Timed Text.
pub(super) fn read_as(bytes: &[u8], itt: bool, rate: Option<FrameRate>, list: &mut CueList, notes: &mut Notes) -> Result<()> {
    let root = xml::parse(bytes)?;
    ensure!(root.name == "tt", "the root element is <{}>, not <tt>", root.name);
    let timing = Timing::of(&root, rate.unwrap_or(FrameRate::new(30, 1)));
    let stated = root.get("frameRate").is_some() || rate.is_some();
    list.rate = timing.rate;
    list.language = root.get("lang").unwrap_or("").into();
    list.title = root.path(&["head", "metadata"]).and_then(|m| m.value("title")).unwrap_or("").into();
    let sheet = Sheet::of(&root);
    let Some(body) = root.child("body") else { return Ok(()) };
    // time codes of a tape count from where its programme begins (EBU Tech 3350), as those of an STL do
    let begins = root.child("head").and_then(|h| deep(h, "documentStartOfProgramme")).filter(|_| timing.smpte).and_then(|s| timing.parse(s.text()));
    list.drop = timing.drop && crate::clock::can_drop(timing.rate);
    list.labels = (timing.smpte && begins.is_none()).then_some((timing.rate, list.drop));
    let measure = Measure::of(&root, &sheet, itt);
    let mut r = Reader { timing, sheet, list, notes, measure };
    let mut attrs = r.sheet.initial.clone();
    attrs.extend(r.sheet.attrs(body));
    // (white space: what is said around something holds in it, XML 1.0, 2.10)
    let around = Within { attrs: &attrs, region: body.get("region"), keep: keeps(body, keeps(&root, false)) };
    r.block(body, Time::ZERO, None, around);
    if r.timing.counted.get() && !stated {
        r.notes.assumed("times in frames without a frame rate: 30 per second, as TTML says", "");
    }
    if let Some(b) = begins.filter(|b| list.cues.iter().any(|c| c.start >= *b)) {
        list.cues.iter_mut().for_each(|c| (c.start, c.end) = (c.start - b, c.end - b));
    }
    Ok(())
}
struct Reader<'a> {
    timing: Timing,
    sheet: Sheet,
    list: &'a mut CueList,
    notes: &'a mut Notes,
    measure: Measure,
}
/// What is in a caption has times of its own: those of what is around it, and the moment that is looked at.
#[derive(Copy, Clone)]
struct Around {
    start: Time,
    end: Option<Time>,
    now: Option<Time>,
}
/// What holds in something for what is around it: its look, its region, whether white space is kept.
#[derive(Copy, Clone)]
struct Within<'a> {
    attrs: &'a Attrs,
    region: Option<&'a str>,
    keep: bool,
}
/// White space is kept in it as it is (xml:space).
fn keeps(e: &Element, around: bool) -> bool {
    e.get("space").map_or(around, |s| s == "preserve")
}
/// Its parts come one after the other.
fn in_a_row(e: &Element) -> bool {
    e.get("timeContainer") == Some("seq")
}
impl Reader<'_> {
    /// From when to when something is there. None: its times are not times.
    fn when(&self, e: &Element, start: Time, end: Option<Time>) -> Option<(Time, Option<Time>)> {
        let time = |k: &str| e.get(k).map_or(Some(None), |t| self.timing.parse(t).map(Some));
        let a = start + time("begin")?.unwrap_or_default();
        Some((a, [time("end")?.map(|t| start + t), time("dur")?.map(|d| a + d), end].into_iter().flatten().min()))
    }
    /// `body`, `div` and `p`; times count from the parent's start, or from the end of what is before it where they come one after the other. It ends at the answer.
    fn block(&mut self, e: &Element, start: Time, end: Option<Time>, Within { attrs, region, keep }: Within) -> Time {
        let Some((a, b)) = self.when(e, start, end) else {
            self.notes.dropped("captions with times that are not times", e.get("begin").unwrap_or(""));
            return start;
        };
        if e.name != "p" {
            let (mut from, mut last) = (a, a);
            // (pictures instead of words: SMPTE ST 2052-1 and the image profile of IMSC)
            if e.name == "div" && (e.get("backgroundImage").is_some() || e.child("image").is_some()) {
                self.notes.dropped("captions that are pictures", &a.clock())
            }
            for c in e.elements().filter(|c| ["div", "p"].contains(&c.name.as_str())) {
                let inner = inside(attrs.clone(), self.sheet.attrs(c));
                let over = self.block(c, from, b, Within { attrs: &inner, region: c.get("region").or(region), keep: keeps(c, keep) });
                last = last.max(over);
                if in_a_row(e) {
                    from = over
                }
            }
            return b.unwrap_or(last);
        }
        let at = a.clock();
        let mut placed = self.sheet.initial.clone();
        placed.extend(region.and_then(|r| self.sheet.regions.get(r)).cloned().unwrap_or_default());
        let mut own = attrs.clone();
        // (what is only an initial value does not go before what the region says)
        own.retain(|k, v| self.sheet.initial.get(k) != Some(v) || !placed.contains_key(k));
        let all = inside(placed.clone(), own);
        if all.get("display").is_some_and(|d| d == "none") || all.get("visibility").is_some_and(|d| d == "hidden") || placed.get("display").is_some_and(|d| d == "none") {
            self.notes.dropped("captions that are not shown", &at);
            return b.unwrap_or(a);
        }
        self.known(&all, &at);
        // a region is there from when to when it says: what is in it is seen then
        let mine = region.and_then(|r| self.sheet.times.get(r)).cloned().unwrap_or_default().map(|t| t.and_then(|t| self.timing.parse(&t)));
        let (opens, shuts) = (mine[0].unwrap_or_default(), [mine[1], mine[2].map(|d| mine[0].unwrap_or_default() + d)].into_iter().flatten().min());
        let mut moments = vec![];
        let last = self.moments(e, Around { start: a, end: b, now: None }, &mut moments);
        let Some(end) = b.or(Some(last)).filter(|b| *b > a) else {
            self.notes.dropped("captions without an end", &at);
            return a;
        };
        let (full, seen) = ((a, end), (a.max(opens), shuts.map_or(end, |s| s.min(end))));
        if seen.0 >= seen.1 {
            self.notes.dropped("captions whose region is not there", &at);
            return end;
        }
        moments.retain(|t| *t > seen.0 && *t < seen.1);
        moments.extend([seen.0, seen.1]);
        moments.sort();
        moments.dedup();
        if moments.len() > MOST_PARTS {
            self.notes.dropped("times inside a caption", &at);
            moments = vec![seen.0, seen.1];
        }
        debug_assert!(full.0 <= seen.0 && seen.1 <= full.1);
        let first = self.list.cues.len();
        let parts = moments.len() > 2 || last > a;
        for w in moments.windows(2) {
            let mut c = Cue { start: w[0], end: w[1], ..Default::default() };
            let mut rich = Rich::default();
            let own = look(&all, &Look::default(), &self.measure);
            self.inline(e, &own, keep, Around { start: a, end: b, now: Some(w[0]).filter(|_| parts) }, &mut rich);
            rich.finish(&mut c);
            if c.text.trim().is_empty() {
                continue;
            }
            self.place(&all, &placed, &mut c.style, &at);
            match self.list.cues[first..].last_mut() {
                // (nothing of it changed)
                Some(l) if l.end == c.start && (&l.text, &l.style, &l.runs) == (&c.text, &c.style, &c.runs) => l.end = c.end,
                _ => self.list.cues.push(c),
            }
        }
        end
    }
    /// When parts of a caption come and go; the last of it.
    fn moments(&self, e: &Element, around: Around, out: &mut Vec<Time>) -> Time {
        let (mut from, mut last) = (around.start, around.start);
        for c in e.elements().filter(|c| c.name == "span") {
            let Some((a, b)) = self.when(c, from, around.end) else { continue };
            let timed = ["begin", "end", "dur"].iter().any(|k| c.get(k).is_some());
            if timed {
                out.extend([Some(a), b].into_iter().flatten());
            }
            let inner = self.moments(c, Around { start: a, end: b, now: None }, out);
            let over = b.filter(|_| timed).unwrap_or(inner);
            last = last.max(over);
            if in_a_row(e) {
                from = over
            }
        }
        last
    }
    fn inline(&mut self, e: &Element, own: &Look, preserve: bool, around: Around, rich: &mut Rich) {
        let mut from = around.start;
        for n in &e.nodes {
            match n {
                Node::Text(t) if preserve => rich.push(t, own),
                Node::Text(t) => {
                    // white space collapses, also across elements
                    let words = t.split_whitespace().collect::<Vec<_>>().join(" ");
                    let open = rich.text.is_empty() || rich.text.ends_with([' ', '\n']);
                    // (a space between two parts)
                    if words.is_empty() && !t.is_empty() && !open && own.ruby.is_empty() {
                        rich.push(" ", own);
                    }
                    let (lead, trail) = (
                        t.starts_with(char::is_whitespace) && !open && !words.is_empty(),
                        t.ends_with(char::is_whitespace) && !words.is_empty(),
                    );
                    rich.push(&format!("{}{words}{}", if lead { " " } else { "" }, if trail { " " } else { "" }), own);
                }
                Node::Element(c) => match c.name.as_str() {
                    "set" | "animate" => self.notes.dropped("animation of captions", &around.start.clock()),
                    "br" => {
                        while rich.text.ends_with(' ') && !preserve {
                            rich.text.pop();
                        }
                        rich.push("\n", own);
                    }
                    "span" => {
                        let Some((begins, ends)) = self.when(c, from, around.end) else { continue };
                        if in_a_row(e) {
                            from = ends.unwrap_or(begins)
                        }
                        if around.now.is_some_and(|t| t < begins || ends.is_some_and(|e| t >= e)) {
                            continue;
                        }
                        let around = Around { start: begins, end: ends, ..around };
                        let a = self.sheet.attrs(c);
                        self.known(&a, &around.start.clock());
                        let mut l = look(&a, own, &self.measure);
                        match a.get("ruby").map(String::as_str) {
                            // the reading of what stands beside it, in the same container
                            Some("text" | "textContainer" | "delimiter") => continue,
                            Some("container") => l.ruby = self.reading(c),
                            _ => {}
                        }
                        self.inline(c, &l, keeps(c, preserve), around, rich);
                    }
                    _ => {}
                },
            }
        }
    }
    /// Colours that nothing is made of are said.
    fn known(&mut self, a: &Attrs, at: &str) {
        for c in ["color", "backgroundColor"].iter().filter_map(|k| a.get(*k)).filter(|c| parse_color(c).is_none()) {
            self.notes.dropped(&format!("the colour '{}'", crate::notes::clip(c, 24)), at)
        }
    }
    /// The reading inside of a container of ruby.
    fn reading(&self, e: &Element) -> String {
        let one = |c: &Element| match self.sheet.attrs(c).get("ruby").map(String::as_str) {
            Some("text") => c.deep_text(),
            Some("textContainer") => self.reading(c),
            _ => String::new(),
        };
        e.elements().map(one).collect::<String>().trim().into()
    }
    fn place(&mut self, a: &Attrs, region: &Attrs, s: &mut ParamSet, at: &str) {
        let pair = |k: &str| {
            let (x, y) = region.get(k)?.trim().split_once(char::is_whitespace)?;
            Some((self.measure.part(x, 0)?, self.measure.part(y.trim(), 1)?))
        };
        if region.contains_key("origin") && pair("origin").is_none() {
            self.notes.dropped("regions not measured in percent, cells or pixels", at);
        }
        // (TTML 2, 10.2.33: a position says where in what is left around the region it lies)
        let by_position = || {
            let size = pair("extent").unwrap_or((1.0, 1.0));
            let (x, y) = position(region.get("position")?, &self.measure)?;
            let of = |p: Lies, w: f32| match p {
                Lies::Share(s) => s * (1.0 - w),
                Lies::From(d) => d,
                Lies::Before(d) => 1.0 - w - d,
            };
            Some((of(x, size.0), of(y, size.1)))
        };
        let place = pair("origin").or_else(by_position);
        if place.is_none() && region.contains_key("position") {
            self.notes.dropped("positions of regions that are none", at);
        }
        let mode = region.get("writingMode").map_or("lrtb", |m| m);
        let (upright, back) = (matches!(mode, "tbrl" | "tblr" | "tb"), matches!(mode, "rltb" | "rl"));
        // (TTML 1, 8.2.22: where nothing is said, a line begins at the start of its region; without one it lies where captions are)
        let along = match a.get("textAlign").map(String::as_str).or(Some("start").filter(|_| place.is_some() || upright)) {
            Some("left") => Some(0.0),
            Some("start") => Some(if back { 2.0 } else { 0.0 }),
            Some("right") => Some(2.0),
            Some("end") => Some(if back { 0.0 } else { 2.0 }),
            _ => None,
        };
        let (x, y) = place.unwrap_or_default();
        let (w, h) = pair("extent").unwrap_or((1.0 - x, 1.0 - y));
        // lines from top to bottom: along them is down, and the first of them stands at the right, or at the left
        if upright {
            let along = along.unwrap_or(1.0);
            let across = match (region.get("displayAlign").map_or("before", |d| d), mode) {
                ("center", _) => 1.0,
                ("after", "tblr") | ("before", "tbrl" | "tb") => 2.0,
                _ => 0.0,
            };
            if mode == "tblr" {
                self.notes.approximated("upright lines from left to right: they stand from right to left", at)
            }
            set_f(s, "direction", 1.0);
            set_f(s, "valign", along);
            set_f(s, "align", across);
            return set(s, "position", [x + w * across / 2.0, y + h * along / 2.0, 0.0, 0.0]);
        }
        if let Some(v) = along {
            set_f(s, "align", v)
        }
        if place.is_none() {
            return;
        }
        let (valign, py) = match region.get("displayAlign").map_or("before", |d| d) {
            "after" => (2.0, y + h),
            "center" => (1.0, y + h / 2.0),
            _ => (0.0, y),
        };
        let px = match value(s, "align")[0] as u8 {
            0 => x,
            2 => x + w,
            _ => x + w / 2.0,
        };
        // the whole width at the bottom is where captions are anyway
        if valign == 2.0 && py > 0.9 && (px - 0.5).abs() < 1e-3 {
            return;
        }
        set_f(s, "valign", valign);
        set(s, "position", [px, py, 0.0, 0.0]);
    }
}
/// Where a region lies: a share of the room that it leaves, so far from the edge at the left or the top, or from the other one.
#[derive(Copy, Clone)]
enum Lies {
    Share(f32),
    From(f32),
    Before(f32),
}
/// A position (TTML 2): one or two of left, center, right, top, bottom and lengths, or edges with how far it is from them: "center top 10%", "right 5% bottom 10%".
fn position(v: &str, m: &Measure) -> Option<(Lies, Lies)> {
    let w: Vec<&str> = v.split_whitespace().collect();
    let one = |s: &str, axis: usize| match s {
        "left" | "top" => Some(Lies::Share(0.0)),
        "center" => Some(Lies::Share(0.5)),
        "right" | "bottom" => Some(Lies::Share(1.0)),
        s if s.ends_with('%') => m.part(s, axis).map(Lies::Share),
        s => m.part(s, axis).map(Lies::From),
    };
    let across = |s: &str| !matches!(s, "top" | "bottom");
    match w[..] {
        [x] if across(x) => Some((one(x, 0)?, Lies::Share(0.5))),
        [y] => Some((Lies::Share(0.5), one(y, 1)?)),
        // (words may stand the other way round)
        [y, x] if !across(y) || matches!(x, "left" | "right") => Some((one(x, 0)?, one(y, 1)?)),
        [x, y] => Some((one(x, 0)?, one(y, 1)?)),
        [_, _, _] | [_, _, _, _] => edges(&w, m),
        _ => None,
    }
}
/// A position of three or four parts: two edges, or an edge and "center", in either order; at least one of them with how far it is from it.
fn edges(w: &[&str], m: &Measure) -> Option<(Lies, Lies)> {
    let (mut at, mut centers) = ([None; 2], 0);
    let mut rest = w.iter().copied().peekable();
    while let Some(word) = rest.next() {
        let (axis, far) = match word {
            "center" => {
                centers += 1;
                continue;
            }
            "left" => (0, false),
            "right" => (0, true),
            "top" => (1, false),
            "bottom" => (1, true),
            _ => return None,
        };
        let lies = match rest.next_if(|n| !matches!(*n, "left" | "right" | "top" | "bottom" | "center")) {
            None => Lies::Share(if far { 1.0 } else { 0.0 }),
            // (a share is of the room that the region leaves, from that edge)
            Some(d) => match (m.part(d, axis)?, d.ends_with('%')) {
                (v, true) => Lies::Share(if far { 1.0 - v } else { v }),
                (v, false) if far => Lies::Before(v),
                (v, false) => Lies::From(v),
            },
        };
        if at[axis].replace(lies).is_some() {
            return None;
        }
    }
    let middle = |v: Option<Lies>| v.unwrap_or(Lies::Share(0.5));
    (centers == at.iter().filter(|a| a.is_none()).count()).then(|| (middle(at[0]), middle(at[1])))
}
fn look(a: &Attrs, under: &Look, m: &Measure) -> Look {
    let get = |k: &str| a.get(k).map(String::as_str);
    let mut l = under.clone();
    if let Some(c) = get("backgroundColor").and_then(parse_color) {
        l.back = Some(c).filter(|c| c[3] > 0.0);
    }
    // (the second of two values is the height of the letters)
    if let Some(v) = get("fontSize").and_then(|s| s.split_whitespace().last()) {
        let unit = v.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
        let n = v[..v.len() - unit.len()].parse::<f32>().ok().filter(|n| n.is_finite() && *n > 0.0);
        let now = under.size.unwrap_or(m.cell());
        let size = n.and_then(|n| match unit {
            "%" => Some(now * n / 100.0),
            "em" => Some(now * n),
            "c" => Some(m.cell() * n),
            "px" => Some(n * 1080.0 / m.px[1]),
            "rh" => Some(n * 10.8),
            _ => None,
        });
        l.size = size.map(|s| s.clamp(4.0, 1000.0)).or(l.size);
    }
    if let Some(v) = get("fontStyle") {
        l.italic = v == "italic" || v == "oblique";
    }
    if let Some(v) = get("fontWeight") {
        l.bold = v == "bold";
    }
    if let Some(v) = get("textDecoration") {
        l.underline = v.contains("underline") && !v.contains("noUnderline");
        l.strike = v.contains("lineThrough") && !v.contains("noLineThrough");
    }
    if let Some(c) = get("color").and_then(parse_color) {
        // white is what captions are without a color
        l.color = (c != [1.0; 4]).then_some(c);
    }
    if let Some(f) = get("fontFamily").and_then(|f| f.split(',').next()).map(|f| f.trim().trim_matches(['"', '\'']).to_string()) {
        let generic = [
            "default",
            "sansSerif",
            "serif",
            "monospace",
            "monospaceSansSerif",
            "proportionalSansSerif",
            "proportionalSerif",
            "monospaceSerif",
            "sans-serif",
        ];
        l.font = Some(f).filter(|f| !generic.contains(&f.as_str()));
    }
    l
}

// ---- writing
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Ttml,
    /// iTunes: two regions, time code.
    Itt,
    /// W3C IMSC 1.1, text profile.
    Imsc,
    /// EBU Tech 3350 (exchange) and Tech 3380 (distribution): looks are styles that are named.
    EbuTt,
    EbuTtD,
}
impl Kind {
    fn named(self) -> bool {
        matches!(self, Kind::EbuTt | Kind::EbuTtD | Kind::Imsc)
    }
    fn ebu(self) -> bool {
        matches!(self, Kind::EbuTt | Kind::EbuTtD)
    }
}
type Own = Vec<(&'static str, String)>;
/// Looks that are named once.
#[derive(Default)]
struct Styles(Vec<(String, Own)>);
impl Styles {
    fn set(&mut self, kind: Kind, e: &mut Element, look: &Own) {
        if look.is_empty() {
            return;
        }
        if !kind.named() {
            return look.iter().for_each(|(k, v)| e.set(k, v));
        }
        let id = self.0.iter().find(|s| s.1 == *look).map(|s| s.0.clone()).unwrap_or_else(|| {
            let id = format!("s{}", self.0.len() + 1);
            self.0.push((id.clone(), look.clone()));
            id
        });
        e.set("style", id);
    }
}
fn colour(c: &[f32; 4]) -> String {
    format!("#{}", hex_color(c))
}
/// "102%", "64.5%"
fn percent(v: f32) -> String {
    format!("{}%", (v as f64 * 100.0).round() / 100.0)
}
/// What a part of a caption has that the rest has not.
fn of_part(r: &pn_model::rich::TextRun, kind: Kind) -> Own {
    let mut v: Own = vec![];
    if let Some(i) = r.italic {
        v.push(("tts:fontStyle", if i { "italic" } else { "normal" }.into()));
    }
    if let Some(w) = r.weight {
        v.push(("tts:fontWeight", if w >= BOLD { "bold" } else { "normal" }.into()));
    }
    if let Some(c) = &r.color {
        v.push(("tts:color", colour(c)));
    }
    if let Some(c) = &r.highlight {
        v.push(("tts:backgroundColor", colour(c)));
    }
    let line: Vec<&str> = [(r.underline == Some(true), "underline"), (r.strike == Some(true) && !kind.ebu(), "lineThrough")].into_iter().filter(|x| x.0).map(|x| x.1).collect();
    if !line.is_empty() {
        v.push(("tts:textDecoration", line.join(" ")));
    }
    if kind != Kind::Itt {
        if !r.font.is_empty() {
            v.push(("tts:fontFamily", r.font.clone()));
        }
        if let Some(k) = r.size {
            v.push(("tts:fontSize", percent(k * 100.0)));
        }
    }
    v
}
pub(super) fn write(list: &CueList, kind: Kind, notes: &mut Notes) -> Vec<u8> {
    let itt = kind == Kind::Itt;
    // (the colour of a box is that of the ground behind the letters, and where there is no box there is none)
    let boxed = value(&list.style, "box")[0] > 0.5 || list.cues.iter().any(|c| value(&list.look(c), "box")[0] > 0.5);
    let carried: Vec<&str> = CARRIED.into_iter().filter(|id| boxed || *id != "box_color").collect();
    report_style(list, if itt { &["weight", "italic", "color", "position", "align", "valign"] } else { &carried }, notes);
    report_weights(list, true, notes);
    let mut parts = vec!["weight", "italic", "color", "underline", "highlight"];
    if !itt {
        parts.extend(["font", "size"]);
    }
    if !kind.ebu() {
        parts.push("strike");
    }
    if kind == Kind::Imsc {
        parts.push("ruby");
    }
    report_runs(list, &parts, notes);
    report_speakers(list, notes);
    let lang = if list.language.is_empty() && !kind.named() { "en" } else { &list.language };
    let mut root = Element::new("tt")
        .attr("xmlns", "http://www.w3.org/ns/ttml")
        .attr("xmlns:ttp", "http://www.w3.org/ns/ttml#parameter")
        .attr("xmlns:tts", "http://www.w3.org/ns/ttml#styling")
        .attr("xmlns:ttm", "http://www.w3.org/ns/ttml#metadata");
    if kind.ebu() {
        root.set("xmlns:ebuttm", "urn:ebu:tt:metadata");
    }
    root.set("xml:lang", lang);
    let rate = list.rate;
    if itt {
        root.set("ttp:timeBase", "smpte");
        root.set("ttp:frameRate", rate.nominal());
        root.set("ttp:frameRateMultiplier", if rate.is_ntsc() { "1000 1001" } else { "1 1" });
        root.set("ttp:dropMode", "nonDrop");
    } else {
        root.set("ttp:timeBase", "media");
    }
    if !itt {
        // (a letter of one cell is as high as captions are)
        root.set("ttp:cellResolution", format!("40 {ROWS}"));
    }
    if kind == Kind::Imsc {
        root.set("ttp:contentProfiles", "http://www.w3.org/ns/ttml/profile/imsc1.1/text");
    }
    let mut regions: Vec<Region> = vec![Region { id: "bottom".into(), x: 0.0, y: 1.0, w: 1.0, valign: 2.0, upright: None }];
    if itt {
        regions.push(Region { id: "top".into(), x: 0.0, y: 0.0, w: 1.0, valign: 0.0, upright: None });
    }
    let mut styles = Styles::default();
    let mut div = Element::new("div");
    for (n, c) in list.cues.iter().enumerate() {
        let s = &c.style;
        let mut p = Element::new("p");
        let time = |t: Time| match kind {
            Kind::Itt => rate.timecode(rate.to_frame_round(t).max(0), false),
            // (a time belongs to the first frame that is not before it: IMSC 1.1 7.6; so it is never rounded up)
            k if k.named() => clock(Time::from_scale(t.to_scale_floor(1000), 1000), '.'),
            _ => clock(t, '.'),
        };
        if kind.ebu() {
            p.set("xml:id", format!("c{}", n + 1));
        }
        p.set("begin", time(c.start));
        p.set("end", time(c.end));
        let look = list.look(c);
        let mut of_line: Own = vec![];
        let placed = ["position", "valign", "align", "direction"].iter().any(|id| !look.is_default(id));
        if placed || kind.ebu() {
            p.set("region", if placed { region(&look, &mut regions, itt, c, notes) } else { "bottom".into() });
        }
        let align = value(&look, "align")[0] as u8;
        if !itt && value(&look, "direction")[0] > 0.5 {
            of_line.push(("tts:textAlign", ["start", "center", "end"][(value(&look, "valign")[0] as usize).min(2)].into()));
        } else if !itt && matches!(align, 0 | 2) {
            of_line.push(("tts:textAlign", if align == 0 { "left" } else { "right" }.into()));
        }
        styles.set(kind, &mut p, &of_line);
        let mut span: Own = vec![];
        if value(s, "italic")[0] > 0.5 {
            span.push(("tts:fontStyle", "italic".to_string()));
        }
        if !s.is_default("weight") && value(s, "weight")[0] >= BOLD {
            span.push(("tts:fontWeight", "bold".into()));
        }
        if !s.is_default("color") {
            span.push(("tts:color", colour(&value(s, "color"))));
        }
        if !itt {
            if !s.text("font").is_empty() {
                span.push(("tts:fontFamily", s.text("font").into()));
            }
            if !s.is_default("size") {
                span.push(("tts:fontSize", percent(value(s, "size")[0] / value(&list.style, "size")[0].max(1.0) * 100.0)));
            }
            if value(&look, "box")[0] > 0.5 && (kind.named() || !s.is_default("box") || !s.is_default("box_color")) {
                span.push(("tts:backgroundColor", colour(&value(&look, "box_color"))));
            }
        }
        // leading and repeated spaces survive only where they are asked for
        let spaces = c.text.contains("  ") || c.text.split('\n').any(|l| l.starts_with(' '));
        if spaces {
            p.set("xml:space", "preserve");
        }
        let mut target = Element::new("span");
        styles.set(kind, &mut target, &span);
        let lines = |mut e: Element, t: &str| {
            for (i, l) in t.split('\n').enumerate() {
                if i > 0 {
                    e.push(Element::new("br"));
                }
                e = e.text_node(l);
            }
            e
        };
        if c.runs.is_empty() {
            target = lines(target, &c.text);
        }
        for (t, r) in if c.runs.is_empty() { vec![] } else { pieces(c) } {
            let own = of_part(&r, kind);
            let reads = kind == Kind::Imsc && !r.ruby.is_empty();
            if own.is_empty() && !reads {
                target = lines(target, &t);
                continue;
            }
            let mut e = Element::new("span");
            styles.set(kind, &mut e, &own);
            if reads {
                e.set("tts:ruby", "container");
                e.push(lines(Element::new("span").attr("tts:ruby", "base"), &t));
                e.push(Element::new("span").attr("tts:ruby", "text").text_node(&r.ruby));
            } else {
                e = lines(e, &t);
            }
            target.push(e);
        }
        if span.is_empty() {
            p.nodes = target.nodes;
        } else {
            p.push(target);
        }
        // mixed content on one line
        if !p.nodes.iter().any(|n| matches!(n, Node::Text(_))) {
            p.nodes.insert(0, Node::Text(String::new()));
        }
        div.push(p);
    }
    let base = &list.style;
    let mut normal = Element::new("style")
        .attr("xml:id", "normal")
        .attr("tts:fontFamily", match base.text("font") {
            "" if kind.named() => "proportionalSansSerif",
            "" => "sansSerif",
            f => f,
        })
        .attr("tts:fontSize", if itt { "100%".into() } else { percent(value(base, "size")[0] / SIZE * 100.0) });
    if kind.named() {
        normal.set("tts:lineHeight", "125%");
        normal.set("tts:textAlign", "center");
    }
    normal.set("tts:fontStyle", if value(base, "italic")[0] > 0.5 { "italic" } else { "normal" });
    normal.set("tts:fontWeight", if !base.is_default("weight") && value(base, "weight")[0] >= BOLD { "bold" } else { "normal" });
    normal.set(
        "tts:color",
        match base.is_default("color") {
            true if kind.named() => "#ffffff".into(),
            true => "white".to_string(),
            false => colour(&value(base, "color")),
        },
    );
    if !itt && !kind.named() && value(base, "box")[0] > 0.5 {
        normal.set("tts:backgroundColor", colour(&value(base, "box_color")));
    }
    if itt && !base.is_default("size") {
        notes.dropped("caption style 'size' of all captions", "");
    }
    let named = styles.0.iter().map(|(id, look)| look.iter().fold(Element::new("style").attr("xml:id", id), |e, (k, v)| e.attr(k, v)));
    let layout = regions.iter().map(|r| {
        let (display, origin, extent) = r.place();
        let e = Element::new("region").attr("xml:id", &r.id).attr("tts:origin", origin).attr("tts:extent", extent).attr("tts:displayAlign", display);
        let e = if r.upright.is_some() { e.attr("tts:writingMode", "tbrl") } else { e };
        if kind.named() { e.attr("tts:overflow", "visible") } else { e.attr("tts:textAlign", "center") }
    });
    let mut metadata = Element::new("metadata");
    if !kind.named() || !list.title.is_empty() {
        metadata.push(Element::leaf("ttm:title", &list.title));
    }
    match kind {
        Kind::EbuTt => metadata.push(Element::leaf("ebuttm:conformsToStandard", "urn:ebu:tt:exchange:2017-05")),
        Kind::EbuTtD => metadata.push(Element::leaf("ebuttm:conformsToStandard", "urn:ebu:tt:distribution:2018-04")),
        _ => {}
    }
    let head = Element::new("head").with(metadata).with(Element::new("styling").with(normal).with_all(named)).with(Element::new("layout").with_all(layout));
    let mut body = Element::new("body").attr("style", "normal");
    if !kind.ebu() {
        body.set("region", "bottom");
    }
    let (bytes, bad) = xml::write(&root.with(head).with(body.with(div)), None);
    if bad > 0 {
        notes.add_many(crate::Outcome::Approximated, "characters that XML cannot hold", bad, "");
    }
    bytes
}
/// Where captions stand: from `x` on, `w` wide; they hang at `y` or stand on it.
#[derive(Clone, PartialEq)]
struct Region {
    id: String,
    x: f32,
    y: f32,
    w: f32,
    valign: f32,
    /// Its lines run from top to bottom: whether the first stands at its left (0), in its middle or at its right.
    upright: Option<u8>,
}
impl Region {
    /// Where its lines are, its origin and its extent.
    fn place(&self) -> (&'static str, String, String) {
        // (a region never reaches over the edge, whatever is rounded)
        let pct = |v: f32| (v as f64 * 1e4).round() / 100.0;
        let pair = |a: f64, b: f64| format!("{a}% {b}%");
        let Region { x, y, w, valign, upright, .. } = self;
        let wide = pct(*w).min(((100.0 - pct(*x)) * 100.0).round() / 100.0);
        let (display, origin, extent) = match (self.id.as_str(), *valign as u8) {
            ("bottom", _) => ("after", "0% 85%".to_string(), "100% 15%".to_string()),
            ("top", _) => ("before", "0% 0%".into(), "100% 15%".into()),
            (_, 0) => ("before", pair(pct(*x), pct(*y)), pair(wide, ((100.0 - pct(*y)) * 100.0).round() / 100.0)),
            (_, 1) => {
                let half = (1.0 - y).min(*y);
                ("center", pair(pct(*x), pct(y - half)), pair(wide, pct(2.0 * half)))
            }
            _ => ("after", pair(pct(*x), 0.0), pair(wide, pct(*y))),
        };
        (upright.map_or(display, |a| ["after", "center", "before"][a.min(2) as usize]), origin, extent)
    }
}
/// The region of a place; iTunes has top and bottom only.
fn region(s: &ParamSet, regions: &mut Vec<Region>, itt: bool, c: &Cue, notes: &mut Notes) -> String {
    let p = value(s, "position").map(|v| v.clamp(0.0, 1.0));
    let valign = value(s, "valign")[0];
    if itt {
        let top = p[1] < 0.5;
        notes.approximated("caption places: written as top or bottom", c.start.clock());
        return if top { "top" } else { "bottom" }.into();
    }
    let (x, w) = match value(s, "align")[0] as u8 {
        0 | 3 => (p[0].min(0.95), 1.0 - p[0].min(0.95)),
        2 => (0.0, p[0].max(0.05)),
        _ => {
            let w = (2.0 * p[0].min(1.0 - p[0])).clamp(0.05, 1.0);
            ((p[0] - w / 2.0).max(0.0), w)
        }
    };
    let upright = (value(s, "direction")[0] > 0.5).then(|| match value(s, "align")[0] as u8 {
        3 => 0,
        a => a,
    });
    let new = Region { id: String::new(), x, y: p[1], w, valign, upright };
    let known = regions[1..].iter().find(|r| Region { id: String::new(), ..(*r).clone() } == new).map(|r| r.id.clone());
    known.unwrap_or_else(|| {
        let id = format!("r{}", regions.len());
        regions.push(Region { id: id.clone(), ..new });
        id
    })
}
