//! TTML and iTunes Timed Text: styles, regions, spans, all time expressions.
use super::rich::{Look, Rich, hex_color, parse_color};
use super::{BOLD, Cue, CueList, clock, report_speakers, report_style, set, set_f, value};
use crate::exact::{bounded, from_units};
use crate::notes::Notes;
use crate::xml::{self, Element, Node, parse_f64};
use pn_base::*;
use pn_model::ParamSet;
use std::cell::Cell;
use std::collections::HashMap;

const CARRIED: [&str; 8] = ["font", "size", "weight", "italic", "color", "position", "align", "valign"];

// ---- reading
struct Timing {
    rate: FrameRate,
    ticks: i64,
    drop: bool,
    /// Clock times with frames are timecode.
    smpte: bool,
    /// A time in frames was read.
    counted: Cell<bool>,
}
impl Timing {
    fn of(root: &Element, fallback: FrameRate) -> Timing {
        let frames = root.get("frameRate").and_then(|f| f.parse::<i32>().ok()).filter(|f| (1..=1000).contains(f));
        let mult = root.get("frameRateMultiplier").and_then(|m| {
            let mut w = m.split([' ', ':']).filter_map(|x| x.parse::<i32>().ok());
            Some((w.next().filter(|n| *n > 0)?, w.next().filter(|d| *d > 0)?))
        });
        let (n, d) = mult.unwrap_or((1, 1));
        let rate = frames.and_then(|f| Some(FrameRate::new(f.checked_mul(n)?, d))).filter(|r| crate::build::sane_rate(*r));
        let g = |r: FrameRate| crate::exact::gcd(r.num as u64, r.den as u64) as i32;
        let rate = rate.map_or(fallback, |r| FrameRate::new(r.num / g(r), r.den / g(r)));
        let ticks = root.get("tickRate").and_then(|t| t.parse::<i64>().ok()).filter(|t| (1..=1_000_000_000).contains(t)).unwrap_or(1);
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
            "t" => from_units(v, self.ticks, 1),
            _ => None,
        }
    }
}
type Attrs = HashMap<String, String>;
/// Styling attributes, with those of referenced styles underneath.
struct Sheet {
    styles: HashMap<String, Attrs>,
    regions: HashMap<String, Attrs>,
}
const STYLING: [&str; 12] = [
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
        let mut s = Sheet { styles: HashMap::new(), regions: HashMap::new() };
        let head =
            |name: &str| root.child("head").and_then(|h| h.child(name)).map(|l| l.elements().collect::<Vec<_>>()).unwrap_or_default();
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
pub(super) fn read(bytes: &[u8], rate: Option<FrameRate>, list: &mut CueList, notes: &mut Notes) -> Result<()> {
    let root = xml::parse(bytes)?;
    ensure!(root.name == "tt", "the root element is <{}>, not <tt>", root.name);
    let timing = Timing::of(&root, rate.unwrap_or(FrameRate::new(30, 1)));
    let stated = root.get("frameRate").is_some() || rate.is_some();
    list.rate = timing.rate;
    list.language = root.get("lang").unwrap_or("").into();
    list.title = root.path(&["head", "metadata"]).and_then(|m| m.value("title")).unwrap_or("").into();
    let sheet = Sheet::of(&root);
    let Some(body) = root.child("body") else { return Ok(()) };
    let mut r = Reader { timing, sheet, list, notes };
    let attrs = r.sheet.attrs(body);
    r.block(body, Time::ZERO, None, &attrs, body.get("region"));
    if r.timing.counted.get() && !stated {
        r.notes.assumed("times in frames without a frame rate: 30 per second, as TTML says", "");
    }
    Ok(())
}
struct Reader<'a> {
    timing: Timing,
    sheet: Sheet,
    list: &'a mut CueList,
    notes: &'a mut Notes,
}
impl Reader<'_> {
    /// `body`, `div` and `p`; times count from the parent's start.
    fn block(&mut self, e: &Element, start: Time, end: Option<Time>, attrs: &Attrs, region: Option<&str>) {
        let time = |k: &str| e.get(k).and_then(|t| self.timing.parse(t));
        if ["begin", "end", "dur"].iter().any(|k| e.get(k).is_some() && time(k).is_none()) {
            self.notes.dropped("captions with times that are not times", e.get("begin").unwrap_or(""));
            return;
        }
        let a = start + time("begin").unwrap_or_default();
        let b = [time("end").map(|t| start + t), time("dur").map(|d| a + d), end].into_iter().flatten().min();
        if e.name != "p" {
            for c in e.elements().filter(|c| ["div", "p"].contains(&c.name.as_str())) {
                let mut inner = attrs.clone();
                inner.extend(self.sheet.attrs(c));
                self.block(c, a, b, &inner, c.get("region").or(region));
            }
            return;
        }
        let at = a.clock();
        let mut c = Cue { start: a, ..Default::default() };
        let mut rich = Rich::default();
        let preserve = e.get("space") == Some("preserve");
        let placed = region.and_then(|r| self.sheet.regions.get(r)).cloned().unwrap_or_default();
        let mut all = placed.clone();
        all.extend(attrs.clone());
        self.inline(e, &look(&all, &Look::default()), preserve, &mut rich);
        c.text = rich.finish(&mut c.style, &at, self.notes);
        self.place(&all, &placed, &mut c.style, &at);
        let Some(end) = b.filter(|b| *b > a) else {
            self.notes.dropped("captions without an end", &at);
            return;
        };
        if c.text.trim().is_empty() {
            return;
        }
        c.end = end;
        self.list.cues.push(c);
    }
    fn inline(&mut self, e: &Element, own: &Look, preserve: bool, rich: &mut Rich) {
        for n in &e.nodes {
            match n {
                Node::Text(t) if preserve => rich.push(t, own),
                Node::Text(t) => {
                    // white space collapses, also across elements
                    let words = t.split_whitespace().collect::<Vec<_>>().join(" ");
                    let open = rich.text.is_empty() || rich.text.ends_with([' ', '\n']);
                    let (lead, trail) = (
                        t.starts_with(char::is_whitespace) && !open && !words.is_empty(),
                        t.ends_with(char::is_whitespace) && !words.is_empty(),
                    );
                    rich.push(&format!("{}{words}{}", if lead { " " } else { "" }, if trail { " " } else { "" }), own);
                }
                Node::Element(c) => match c.name.as_str() {
                    "br" => {
                        while rich.text.ends_with(' ') && !preserve {
                            rich.text.pop();
                        }
                        rich.push("\n", own);
                    }
                    "span" => {
                        if c.get("begin").is_some() {
                            self.notes.dropped("times inside a caption", "");
                        }
                        let a = self.sheet.attrs(c);
                        self.inline(c, &look(&a, own), c.get("space").map_or(preserve, |s| s == "preserve"), rich);
                    }
                    _ => {}
                },
            }
        }
    }
    fn place(&mut self, a: &Attrs, region: &Attrs, s: &mut ParamSet, at: &str) {
        let get = |k: &str| a.get(k).map(String::as_str);
        match get("textAlign") {
            Some("left" | "start") => set_f(s, "align", 0.0),
            Some("right" | "end") => set_f(s, "align", 2.0),
            _ => {}
        }
        if let Some(c) = get("backgroundColor").and_then(parse_color).filter(|c| c[3] > 0.0) {
            set_f(s, "box", 1.0);
            set(s, "box_color", c);
        }
        let pair = |k: &str| {
            let v: Vec<f32> = region.get(k)?.split_whitespace().filter_map(|x| x.strip_suffix('%')?.parse().ok()).collect();
            if let [x, y] = v[..] { Some((x / 100.0, y / 100.0)) } else { None }
        };
        if region.contains_key("origin") && pair("origin").is_none() {
            self.notes.dropped("regions not measured in percent", at);
        }
        let Some((x, y)) = pair("origin") else { return };
        let (w, h) = pair("extent").unwrap_or((1.0 - x, 1.0 - y));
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
fn look(a: &Attrs, under: &Look) -> Look {
    let get = |k: &str| a.get(k).map(String::as_str);
    let mut l = under.clone();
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
pub(super) fn write(list: &CueList, itt: bool, notes: &mut Notes) -> Vec<u8> {
    let carried: &[&str] = if itt { &["weight", "italic", "color", "position", "align", "valign"] } else { &CARRIED };
    report_style(list, carried, notes);
    report_speakers(list, notes);
    let lang = if list.language.is_empty() { "en" } else { &list.language };
    let mut root = Element::new("tt")
        .attr("xmlns", "http://www.w3.org/ns/ttml")
        .attr("xmlns:ttp", "http://www.w3.org/ns/ttml#parameter")
        .attr("xmlns:tts", "http://www.w3.org/ns/ttml#styling")
        .attr("xmlns:ttm", "http://www.w3.org/ns/ttml#metadata")
        .attr("xml:lang", lang);
    let rate = list.rate;
    if itt {
        root.set("ttp:timeBase", "smpte");
        root.set("ttp:frameRate", rate.nominal());
        root.set("ttp:frameRateMultiplier", if rate.is_ntsc() { "1000 1001" } else { "1 1" });
        root.set("ttp:dropMode", "nonDrop");
    } else {
        root.set("ttp:timeBase", "media");
    }
    let mut regions: Vec<(String, f32, f32, f32, f32)> = vec![("bottom".into(), 0.5, 1.0, 1.0, 2.0)];
    if itt {
        regions.push(("top".into(), 0.5, 0.0, 1.0, 0.0));
    }
    let mut div = Element::new("div");
    for c in &list.cues {
        let s = &c.style;
        let mut p = Element::new("p");
        let time = |t: Time| if itt { rate.timecode(rate.to_frame_round(t).max(0), false) } else { clock(t, '.') };
        p.set("begin", time(c.start));
        p.set("end", time(c.end));
        let look = list.look(c);
        if ["position", "valign", "align"].iter().any(|id| !look.is_default(id)) {
            p.set("region", region(&look, &mut regions, itt, c, notes));
        }
        let mut span = vec![];
        if value(s, "italic")[0] > 0.5 {
            span.push(("tts:fontStyle", "italic".to_string()));
        }
        if !s.is_default("weight") && value(s, "weight")[0] >= BOLD {
            span.push(("tts:fontWeight", "bold".into()));
        }
        if !s.is_default("color") {
            span.push(("tts:color", format!("#{}", hex_color(&value(s, "color")))));
        }
        if !itt && !s.text("font").is_empty() {
            span.push(("tts:fontFamily", s.text("font").into()));
        }
        // leading and repeated spaces survive only where they are asked for
        let spaces = c.text.contains("  ") || c.text.split('\n').any(|l| l.starts_with(' '));
        if spaces {
            p.set("xml:space", "preserve");
        }
        let mut target = Element::new("span");
        for (k, v) in &span {
            target.set(k, v);
        }
        for (i, l) in c.text.split('\n').enumerate() {
            if i > 0 {
                target.push(Element::new("br"));
            }
            target = target.text_node(l);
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
    let pct = |v: f32| format!("{}%", (v as f64 * 1e4).round() / 100.0);
    let mut base = Element::new("style")
        .attr("xml:id", "normal")
        .attr("tts:fontFamily", if list.style.text("font").is_empty() { "sansSerif" } else { list.style.text("font") })
        .attr("tts:fontSize", "100%");
    base.set("tts:fontStyle", if value(&list.style, "italic")[0] > 0.5 { "italic" } else { "normal" });
    base.set("tts:fontWeight", if !list.style.is_default("weight") && value(&list.style, "weight")[0] >= BOLD { "bold" } else { "normal" });
    base.set(
        "tts:color",
        if list.style.is_default("color") { "white".into() } else { format!("#{}", hex_color(&value(&list.style, "color"))) },
    );
    if !list.style.is_default("size") {
        notes.dropped("caption style 'size' of all captions", "");
    }
    let layout = regions.iter().map(|(id, x, y, w, valign)| {
        let (display, origin, extent) = match (id.as_str(), *valign as u8) {
            ("bottom", _) => ("after", "0% 85%".to_string(), "100% 15%".to_string()),
            ("top", _) => ("before", "0% 0%".into(), "100% 15%".into()),
            (_, 0) => ("before", format!("{} {}", pct(x - w / 2.0), pct(*y)), format!("{} {}", pct(*w), pct(1.0 - y))),
            (_, 1) => (
                "center",
                format!("{} {}", pct(x - w / 2.0), pct((2.0 * y - 1.0).max(0.0))),
                format!("{} {}", pct(*w), pct(2.0 * (1.0 - y).min(*y))),
            ),
            _ => ("after", format!("{} 0%", pct(x - w / 2.0)), format!("{} {}", pct(*w), pct(*y))),
        };
        Element::new("region")
            .attr("xml:id", id)
            .attr("tts:origin", origin)
            .attr("tts:extent", extent)
            .attr("tts:displayAlign", display)
            .attr("tts:textAlign", "center")
    });
    let head = Element::new("head")
        .with(Element::new("metadata").with(Element::leaf("ttm:title", &list.title)))
        .with(Element::new("styling").with(base))
        .with(Element::new("layout").with_all(layout));
    let body = Element::new("body").attr("style", "normal").attr("region", "bottom").with(div);
    let (bytes, bad) = xml::write(&root.with(head).with(body), None);
    if bad > 0 {
        notes.add_many(crate::Outcome::Approximated, "characters that XML cannot hold", bad, "");
    }
    bytes
}
/// The region of a place; iTunes has top and bottom only.
fn region(s: &ParamSet, regions: &mut Vec<(String, f32, f32, f32, f32)>, itt: bool, c: &Cue, notes: &mut Notes) -> String {
    let p = value(s, "position");
    let valign = value(s, "valign")[0];
    if itt {
        let top = p[1] < 0.5;
        notes.approximated("caption places: written as top or bottom", c.start.clock());
        return if top { "top" } else { "bottom" }.into();
    }
    if value(s, "align")[0] != 1.0 {
        notes.approximated("caption alignment: written by place only", c.start.clock());
    }
    let w = (2.0 * p[0].min(1.0 - p[0])).clamp(0.05, 1.0);
    let known = regions.iter().find(|r| (r.1, r.2, r.3, r.4) == (p[0], p[1], w, valign)).map(|r| r.0.clone());
    known.unwrap_or_else(|| {
        let id = format!("r{}", regions.len());
        regions.push((id.clone(), p[0], p[1], w, valign));
        id
    })
}
