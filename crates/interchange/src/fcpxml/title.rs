//! Title parameters ↔ text, text styles and the parameters of the basic title; captions.
use super::TITLE_POSITION;
use crate::notes::Notes;
use crate::xml::{Element, Node, parse_bool, parse_f64};
use pn_base::*;
use pn_model::*;
use std::collections::HashMap;

fn color(v: &[f32; 4]) -> String {
    v.iter().map(|x| (*x as f64).to_string()).collect::<Vec<_>>().join(" ")
}
fn parse_color(s: &str) -> Option<[f32; 4]> {
    let v: Vec<f32> = s.split_whitespace().filter_map(parse_f64).map(|x| x.clamp(0.0, 1.0) as f32).collect();
    match v[..] {
        [r, g, b] => Some([r, g, b, 1.0]),
        [r, g, b, a] => Some([r, g, b, a]),
        _ => None,
    }
}
/// Default weight; Final Cut Pro names faces instead of weights.
const BOLD: f32 = 600.0;
const FACES: [(f32, &str); 9] = [
    (100.0, "Thin"),
    (200.0, "UltraLight"),
    (300.0, "Light"),
    (400.0, "Regular"),
    (500.0, "Medium"),
    (600.0, "Semibold"),
    (700.0, "Bold"),
    (800.0, "Heavy"),
    (900.0, "Black"),
];
fn face(weight: f32, italic: bool) -> Option<String> {
    let name = FACES.iter().find(|f| f.0 == weight)?.1;
    Some(match (name, italic) {
        ("Regular", true) => "Italic".into(),
        (n, true) => format!("{n} Italic"),
        (n, false) => n.into(),
    })
}
fn parse_face(s: &str) -> (Option<f32>, bool) {
    let lower = s.to_lowercase();
    let italic = lower.contains("italic") || lower.contains("oblique");
    let base = lower.replace("italic", "").replace("oblique", "");
    let base: String = base.chars().filter(|c| c.is_alphabetic()).collect();
    let weight = match base.as_str() {
        "" => Some(400.0),
        "demibold" => Some(600.0),
        "extralight" => Some(200.0),
        "extrabold" => Some(800.0),
        b => FACES.iter().find(|f| f.1.to_lowercase() == b).map(|f| f.0),
    };
    (weight, italic)
}
const WRITTEN: [&str; 18] = [
    "text",
    "font",
    "size",
    "weight",
    "italic",
    "color",
    "align",
    "position",
    "tracking",
    "line_spacing",
    "stroke_width",
    "stroke_color",
    "shadow",
    "shadow_offset",
    "shadow_blur",
    "shadow_color",
    "uppercase",
    "max_width",
];
/// Children of a `title` element before its adjustments.
pub(super) fn write(c: &Clip, size: (u32, u32), style: &str, at: &str, notes: &mut Notes) -> Vec<Element> {
    let schema = schemas::title();
    let t = c.key_origin;
    let get = |id: &str| c.gen_params.value(schema, id, t);
    let set = |id: &str| !c.gen_params.is_default(id);
    for p in c.gen_params.iter() {
        let animated = p.keys.as_ref().is_some_and(|k| !k.is_empty());
        let lost = !WRITTEN.contains(&&*p.id) || ["uppercase", "max_width"].contains(&&*p.id);
        // backgrounds, accent lines, animation and keyframes are lines of their own in the list of losses
        let said = animated || schema.def(&p.id).is_some_and(|d| ["box", "line", "animation"].contains(&d.group));
        if lost && !said {
            notes.dropped(&format!("title setting '{}'", p.id), at);
        }
    }
    // the position is in pixels of a frame 1080 high, from the center, y up
    let aspect = size.0.max(1) as f64 / size.1.max(1) as f64;
    let pos = get("position");
    let (x, y) = ((pos[0] as f64 - 0.5) * 1080.0 * aspect, (0.5 - pos[1] as f64) * 1080.0);
    let mut out =
        vec![Element::new("param").attr("name", "Position").attr("key", TITLE_POSITION).attr("value", format!("{x} {}", y + 0.0))];
    out.push(Element::new("text").with(Element::new("text-style").attr("ref", style).text_node(c.gen_params.text("text"))));
    let align = ["left", "center", "right"][(get("align")[0] as usize).min(2)];
    let font = c.gen_params.text("font");
    let mut s = Element::new("text-style")
        .attr("font", if font.is_empty() { "Helvetica Neue" } else { font })
        .attr("fontSize", get("size")[0] as f64);
    let (weight, italic) = (get("weight")[0], get("italic")[0] > 0.5);
    match face(weight, italic) {
        Some(f) => s.set("fontFace", f),
        None => {
            notes.approximated("title weights without a name: written as the nearest", at);
            s.set("fontFace", face((weight / 100.0).round().clamp(1.0, 9.0) * 100.0, italic).unwrap_or_default());
        }
    }
    s.set("fontColor", color(&get("color")));
    if weight >= BOLD {
        s.set("bold", 1);
    }
    if italic {
        s.set("italic", 1);
    }
    if get("stroke_width")[0] > 0.0 {
        s.set("strokeColor", color(&get("stroke_color")));
        s.set("strokeWidth", get("stroke_width")[0] as f64);
    }
    if get("shadow")[0] > 0.5 {
        let o = get("shadow_offset");
        // distance and direction, counter-clockwise from the right
        let (dx, dy) = (o[0] as f64, -(o[1] as f64));
        s.set("shadowColor", color(&get("shadow_color")));
        s.set("shadowOffset", format!("{} {}", dx.hypot(dy), dy.atan2(dx).to_degrees().rem_euclid(360.0)));
        s.set("shadowBlurRadius", get("shadow_blur")[0] as f64);
    }
    if set("tracking") {
        s.set("kerning", get("tracking")[0] as f64);
    }
    s.set("alignment", align);
    if set("line_spacing") {
        s.set("lineSpacing", (get("line_spacing")[0] as f64 - 1.15) * get("size")[0] as f64);
    }
    out.push(Element::new("text-style-def").attr("id", style).with(s));
    out
}
/// Text and the style of its first run. Runs with other styles are reported.
struct Styled<'a> {
    text: String,
    style: Vec<&'a Element>,
    mixed: bool,
}
fn styled<'a>(e: &'a Element, defs: &HashMap<&str, &'a Element>) -> Styled<'a> {
    let mut out = Styled { text: String::new(), style: vec![], mixed: false };
    let mut first: Option<Option<&str>> = None;
    for (i, t) in e.all("text").enumerate() {
        if i > 0 {
            out.text.push('\n');
        }
        for n in &t.nodes {
            match n {
                Node::Text(s) if !s.trim().is_empty() => out.text.push_str(s),
                Node::Text(_) => {}
                Node::Element(run) => {
                    let said = run.deep_text();
                    out.text.push_str(&said);
                    if said.trim().is_empty() {
                        continue;
                    }
                    let name = run.get("ref");
                    match first {
                        None => {
                            first = Some(name);
                            out.style.extend(name.and_then(|n| defs.get(n)).copied());
                            out.style.push(run);
                        }
                        Some(f) => out.mixed |= f != name,
                    }
                }
            }
        }
    }
    out
}
/// Definitions inside a title or caption.
fn defs(e: &Element) -> HashMap<&str, &Element> {
    e.all("text-style-def").filter_map(|d| Some((d.get("id")?, d.child("text-style")?))).collect()
}
pub(super) fn read(e: &Element, c: &mut Clip, size: (u32, u32), caption: bool, at: &str, notes: &mut Notes) {
    let defs = defs(e);
    let t = styled(e, &defs);
    if t.mixed {
        notes.approximated("text with several styles: the first one is used for all of it", at);
    }
    let text = t.text.replace("\r\n", "\n").replace(['\r', '\u{2028}'], "\n");
    c.gen_params.set_text("text", text.trim_matches('\n'));
    // attributes of the run override its definition
    let attr = |name: &str| t.style.iter().rev().find_map(|s| s.get(name));
    let number = |name: &str| attr(name).and_then(parse_f64);
    let schema = schemas::title();
    let mut bad = false;
    let mut set = |c: &mut Clip, id: &str, v: [f64; 4]| bad |= c.gen_params.set(schema, id, v.map(|x| x as f32), None).is_err();
    let one = |v: f64| [v, 0.0, 0.0, 0.0];
    let wide = |v: [f32; 4]| v.map(|x| x as f64);
    let (named, slanted) = attr("fontFace").map_or((None, false), parse_face);
    let bold = attr("bold").and_then(parse_bool) == Some(true);
    // captions have one face, which says nothing
    if let Some(w) = named.filter(|w| !caption && (!bold || *w >= BOLD)).or(bold.then_some(BOLD)) {
        set(c, "weight", one(w as f64));
    }
    if slanted || attr("italic").and_then(parse_bool) == Some(true) {
        set(c, "italic", one(1.0));
    }
    if let Some(v) = attr("fontColor").and_then(parse_color).filter(|v| !caption || *v != [1.0; 4]) {
        set(c, "color", wide(v));
    }
    if caption {
        let placement = e.all("text").find_map(|t| t.get("placement"));
        match placement {
            Some("top") => set(c, "position", [0.5, 0.07, 0.0, 0.0]),
            Some(p) if p != "bottom" => notes.dropped(&format!("caption placement '{p}'"), at),
            _ => {}
        }
        return;
    }
    // text set in a template keeps the template's look where nothing is stated
    let font = attr("font").unwrap_or("");
    c.gen_params.set_text("font", if font == "Helvetica Neue" { "" } else { font });
    if let Some(v) = number("fontSize") {
        set(c, "size", one(v));
    }
    let align = match attr("alignment") {
        Some("left") => 0.0,
        Some("right") => 2.0,
        Some("justified") => {
            notes.approximated("justified text: centered", at);
            1.0
        }
        _ => 1.0,
    };
    set(c, "align", one(align));
    if let Some(w) = number("strokeWidth").filter(|w| *w > 0.0) {
        set(c, "stroke_width", one(w));
        if let Some(v) = attr("strokeColor").and_then(parse_color) {
            set(c, "stroke_color", wide(v));
        }
    }
    if let Some(v) = attr("shadowColor").and_then(parse_color) {
        set(c, "shadow", one(1.0));
        set(c, "shadow_color", wide(v));
        let o: Vec<f64> = attr("shadowOffset").map(|s| s.split_whitespace().filter_map(parse_f64).collect()).unwrap_or_default();
        if let [distance, angle] = o[..] {
            let a = angle.to_radians();
            set(c, "shadow_offset", [distance * a.cos(), -distance * a.sin(), 0.0, 0.0]);
        }
        if let Some(v) = number("shadowBlurRadius") {
            set(c, "shadow_blur", one(v));
        }
    }
    if let Some(v) = number("kerning").or(number("tracking")) {
        set(c, "tracking", one(v));
    }
    if let Some(v) = number("lineSpacing") {
        let size = c.gen_params.float(schema, "size", Time::ZERO) as f64;
        set(c, "line_spacing", one(1.15 + v / size.max(1.0)));
    }
    let position = e.all("param").find(|p| p.get("key") == Some(TITLE_POSITION) || p.get("name") == Some("Position"));
    if let Some([x, y]) =
        position.and_then(|p| p.get("value")).map(|v| v.split_whitespace().filter_map(parse_f64).collect::<Vec<_>>()).as_deref()
    {
        let aspect = size.0.max(1) as f64 / size.1.max(1) as f64;
        set(c, "position", [x / (1080.0 * aspect) + 0.5, 0.5 - y / 1080.0, 0.0, 0.0]);
    }
    if bad {
        notes.dropped("title settings that are not numbers", at);
    }
}
/// Children of a `caption` element.
pub(super) fn write_caption(c: &Clip, style: &str) -> Vec<Element> {
    let schema = schemas::title();
    let get = |id: &str| c.gen_params.value(schema, id, c.key_origin);
    let top = !c.gen_params.is_default("position") && get("position")[1] < 0.5;
    let mut s = Element::new("text-style")
        .attr("font", ".AppleSystemUIFont")
        .attr("fontSize", 13)
        .attr("fontFace", "Regular")
        .attr("fontColor", color(&get("color")))
        .attr("backgroundColor", "0 0 0 1");
    if !c.gen_params.is_default("weight") && get("weight")[0] >= BOLD {
        s.set("bold", 1);
    }
    if get("italic")[0] > 0.5 {
        s.set("italic", 1);
    }
    let text = Element::new("text")
        .attr("placement", if top { "top" } else { "bottom" })
        .with(Element::new("text-style").attr("ref", style).text_node(c.gen_params.text("text")));
    vec![text, Element::new("text-style-def").attr("id", style).with(s)]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn faces() {
        for (w, _) in FACES {
            for italic in [false, true] {
                assert_eq!(parse_face(&face(w, italic).unwrap()), (Some(w), italic));
            }
        }
        assert_eq!(
            (parse_face("Bold Oblique"), parse_face("Demi Bold"), parse_face("Condensed")),
            ((Some(700.0), true), (Some(600.0), false), (None, false))
        );
    }
}
