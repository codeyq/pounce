//! ACES Metadata Files: which transforms of ACES a recording is seen through: an input, looks (the gamut compression, corrections as CDL, files), an output. Written in
//! version 2.0, read in 1.0 and 2.0. Source: the schema and the examples of github.com/aces-aswf/aces-amf (Apache License 2.0; tests/amf) and its specification
//! (docs.acescentral.com/amf/specification). What the names of transforms are here: `pn_color::aces_ids`.
use crate::cdl::Cdl;
use crate::xml::{self, Element};
use pn_base::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Amf {
    pub description: String,
    /// "2026-12-01T08:00:00Z"
    pub created: String,
    /// "urn:uuid:…"; made of what is in the file where there is none.
    pub uuid: String,
    /// Version of ACES: 2.0.0.
    pub version: [u32; 3],
    pub clip: Option<Clip>,
    pub input: Option<Transform>,
    pub looks: Vec<Look>,
    /// Where work goes on (`workingLocation`): that many looks are before it.
    pub work: Option<usize>,
    pub output: Option<Transform>,
    /// Pipelines of before that the file keeps.
    pub archived: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    pub is: Recording,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Recording {
    File(String),
    /// Pictures by number: the name with a run of `#` where the number is, the first and the last one.
    Pictures(String, u64, u64),
    Uuid(String),
}
/// What a transform is: the name that the ACES project gives it, or a file beside this one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transform {
    pub description: String,
    /// Transform id; "" = it has none. Of a rendering and a display by themselves (ACES 1) that of the display.
    pub id: String,
    pub file: String,
    /// SHA-256 of the file, in hexadecimal digits; "" = it is not said.
    pub sha256: String,
    /// The picture has it already.
    pub applied: bool,
}
impl Transform {
    /// As a person is told of it.
    pub fn said(&self) -> &str {
        [&self.id, &self.file, &self.description].into_iter().find(|s| !s.is_empty()).map_or("without a name", |s| s)
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub is: Transform,
    pub cdl: Option<Cdl>,
    /// Transform ids of the way into the space that the correction works in, and back ("": it is there already).
    pub into: String,
    pub back: String,
    /// The correction is the one of this name in `is.file`.
    pub correction: String,
}
const NS: &str = "urn:ampas:aces:amf:v2.0";
const SHA256: &str = "http://www.w3.org/2001/04/xmlenc#sha256";

fn leaf(name: &str, text: &str) -> Element {
    Element::leaf(&format!("aces:{name}"), text)
}
fn node(name: &str) -> Element {
    Element::new(&format!("aces:{name}"))
}
fn three(v: [f64; 3]) -> String {
    // (as many digits as bring the same number back)
    v.map(|x| x.to_string()).join(" ")
}
/// A name that is always the same for the same content.
fn name_of(a: &Amf, what: &str) -> String {
    let text = format!("{what}{a:?}");
    let (h, l) = (hash64(text.as_bytes(), 0x616d66), hash64(text.as_bytes(), 0x66616d));
    format!("urn:uuid:{:08x}-{:04x}-8{:03x}-{:04x}-{:012x}", h >> 32, h >> 16 & 0xffff, h & 0xfff, l >> 48 & 0x3fff | 0x8000, l & 0xffff_ffff_ffff)
}
/// A name of a file as a part of a URI, and back.
fn uri(name: &str) -> String {
    name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn unuri(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}
const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// Bytes as hexadecimal digits <-> as base 64, which hashes are in.
fn base64(hex: &str) -> String {
    let b: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()).collect();
    let group = |c: &[u8]| {
        let v = c.iter().enumerate().fold(0u32, |v, (i, x)| v | (*x as u32) << (16 - 8 * i));
        (0..4).map(move |i| if i <= c.len() { DIGITS[(v >> (18 - 6 * i) & 63) as usize] as char } else { '=' }).collect::<String>()
    };
    b.chunks(3).map(group).collect()
}
fn hex(text: &str) -> String {
    let (mut v, mut n, mut out) = (0u32, 0, String::new());
    for d in text.bytes().filter_map(|c| DIGITS.iter().position(|x| *x == c)) {
        (v, n) = (v << 6 | d as u32, n + 6);
        if n >= 8 {
            n -= 8;
            out += &format!("{:02x}", v >> n & 255)
        }
    }
    out
}
fn info(a: &Amf, head: &str, uuid: &str) -> Element {
    let when = node("dateTime").with(leaf("creationDateTime", &a.created)).with(leaf("modificationDateTime", &a.created));
    let mut e = node(head);
    if !a.description.is_empty() {
        e.push(leaf("description", &a.description));
    }
    e.with(when).with(leaf("uuid", uuid))
}
/// The order of the schema: what it is called, the hash, then what it is.
fn transform(name: &str, t: &Transform) -> Element {
    let mut e = node(name).attr("applied", t.applied);
    if !t.description.is_empty() {
        e.push(leaf("description", &t.description));
    }
    if !t.sha256.is_empty() {
        e.push(leaf("hash", &base64(&t.sha256)).attr("algorithm", SHA256));
    }
    match (&t.id, &t.file) {
        (i, f) if i.is_empty() && !f.is_empty() => e.push(leaf("file", &uri(f))),
        // (pictures of a display are taken back by its output transform)
        (i, _) if i.contains(":InvOutput.") => e.push(node("inverseOutputTransform").with(leaf("transformId", i))),
        (i, _) if !i.is_empty() => e.push(leaf("transformId", i)),
        _ => {}
    }
    e
}
pub fn write(a: &Amf) -> Vec<u8> {
    let uuid = if a.uuid.is_empty() { name_of(a, "") } else { a.uuid.clone() };
    let [major, minor, patch] = a.version;
    let version = node("systemVersion").with(leaf("majorVersion", &major.to_string())).with(leaf("minorVersion", &minor.to_string())).with(leaf("patchVersion", &patch.to_string()));
    let mut line = node("pipeline").with(info(a, "pipelineInfo", &name_of(a, "pipeline")).with(version));
    if let Some(t) = &a.input {
        line.push(transform("inputTransform", t));
    }
    for (k, l) in a.looks.iter().enumerate() {
        if a.work == Some(k) {
            line.push(node("workingLocation"))
        }
        let Some(c) = &l.cdl else {
            line.push(transform("lookTransform", &l.is));
            continue;
        };
        let mut e = transform("lookTransform", &Transform { id: String::new(), file: String::new(), ..l.is.clone() });
        let way = |name: &str, id: &str| node(name).with(leaf("transformId", id));
        let mut work = node("cdlWorkingSpace");
        if !l.into.is_empty() {
            work.push(way("toCdlWorkingSpace", &l.into))
        }
        let sop = Element::new("cdl:SOPNode").with(Element::leaf("cdl:Slope", three(c.slope))).with(Element::leaf("cdl:Offset", three(c.offset))).with(Element::leaf("cdl:Power", three(c.power)));
        e.extend([work.with(way("fromCdlWorkingSpace", &l.back)), sop, Element::new("cdl:SatNode").with(Element::leaf("cdl:Saturation", c.sat))]);
        line.push(e);
    }
    if a.work == Some(a.looks.len()) {
        line.push(node("workingLocation"))
    }
    if let Some(t) = &a.output {
        line.push(transform("outputTransform", t));
    }
    let mut root = node("acesMetadataFile").attr("xmlns:aces", NS).attr("xmlns:cdl", "urn:ASC:CDL:v1.01").attr("version", "2.0").with(info(a, "amfInfo", &uuid));
    if let Some(c) = &a.clip {
        let is = match &c.is {
            Recording::File(f) => leaf("file", &uri(f)),
            Recording::Pictures(name, first, last) => leaf("sequence", name).attr("idx", "#").attr("min", first).attr("max", last),
            Recording::Uuid(u) => leaf("uuid", u),
        };
        root.push(node("clipId").with(leaf("clipName", &c.name)).with(is));
    }
    xml::write(&root.with(line), None).0
}
fn of(e: Option<&Element>, name: &str) -> String {
    e.and_then(|e| e.value(name)).unwrap_or("").trim().to_string()
}
/// The transform of an element. `pair`: the parts that it may be made of instead (a rendering and a display), the one that says what it is first.
fn read_transform(e: &Element, pair: &[&str]) -> Transform {
    let inner = pair.iter().find_map(|p| e.child(p));
    let sha = e.child("hash").filter(|h| h.get("algorithm").is_none_or(|a| a == SHA256)).map_or(String::new(), |h| hex(h.text()));
    Transform {
        description: of(Some(e), "description"),
        id: of(Some(e), "transformId").if_empty(|| of(inner, "transformId")),
        file: unuri(&of(Some(e), "file").if_empty(|| of(inner, "file"))),
        sha256: sha,
        applied: e.get("applied").is_some_and(|v| v == "true" || v == "1"),
    }
}
trait IfEmpty {
    fn if_empty(self, f: impl FnOnce() -> String) -> String;
}
impl IfEmpty for String {
    fn if_empty(self, f: impl FnOnce() -> String) -> String {
        if self.is_empty() { f() } else { self }
    }
}
fn numbers(e: &Element, name: &str, least: f64, above: bool) -> Result<[f64; 3]> {
    let text = e.value(name).with_context(|| format!("in the AMF a correction has no {name}"))?;
    let v: Vec<f64> = text.split_whitespace().filter_map(xml::parse_f64).collect();
    let v: [f64; 3] = v.try_into().ok().with_context(|| format!("in the AMF {name} has to be three numbers, not '{text}'"))?;
    ensure!(v.iter().all(|x| if above { *x > least } else { *x >= least }), "in the AMF {name} has to be {} {least}, not '{text}'", if above { "above" } else { "at least" });
    Ok(v)
}
fn look(e: &Element) -> Result<Look> {
    // (both names that the schema of the CDL has for them)
    let part = |names: [&str; 2]| names.into_iter().find_map(|n| e.child(n));
    let (sop, sat) = (part(["SOPNode", "ASC_SOP"]), part(["SatNode", "ASC_SAT"]));
    let mut cdl = (sop.is_some() || sat.is_some()).then(Cdl::default);
    if let (Some(c), Some(s)) = (&mut cdl, sop) {
        (c.slope, c.offset, c.power) = (numbers(s, "Slope", 0.0, false)?, numbers(s, "Offset", f64::MIN, false)?, numbers(s, "Power", 0.0, true)?)
    }
    if let (Some(c), Some(s)) = (&mut cdl, sat) {
        c.sat = s.number("Saturation").filter(|v| *v >= 0.0).context("in the AMF Saturation has to be a number of at least 0")?
    }
    let way = |name: &str| of(e.path(&["cdlWorkingSpace", name]), "transformId");
    let correction = e.child("ColorCorrectionRef").and_then(|c| c.get("ref")).unwrap_or("").to_string();
    Ok(Look { is: read_transform(e, &[]), cdl, into: way("toCdlWorkingSpace"), back: way("fromCdlWorkingSpace"), correction })
}
pub fn read(bytes: &[u8]) -> Result<Amf> {
    let root = xml::parse(bytes)?;
    ensure!(root.name == "acesMetadataFile", "this is no ACES metadata file: it begins with {}", root.name);
    let line = root.child("pipeline").context("the file has no pipeline")?;
    let about = root.child("amfInfo");
    let version = line.path(&["pipelineInfo", "systemVersion"]);
    let number = |name: &str| version.and_then(|v| v.integer(name)).unwrap_or(0).clamp(0, 99) as u32;
    let clip = root.child("clipId").map(|c| {
        let is = match c.child("sequence") {
            Some(s) => {
                let n = |k: &str| s.get(k).and_then(|v| v.parse().ok()).unwrap_or(0);
                // (the place of the number is marked by any sign)
                let mark = s.get("idx").unwrap_or("#");
                Recording::Pictures(if mark.is_empty() { s.text().trim().into() } else { s.text().trim().replace(mark, "#") }, n("min"), n("max"))
            }
            None => match c.value("uuid") {
                Some(u) => Recording::Uuid(u.trim().into()),
                None => Recording::File(unuri(c.value("file").unwrap_or("").trim())),
            },
        };
        Clip { name: of(Some(c), "clipName"), is }
    });
    let (mut looks, mut work) = (vec![], None);
    for e in line.elements() {
        match e.name.as_str() {
            "lookTransform" => looks.push(look(e)?),
            "workingLocation" => work = Some(looks.len()),
            _ => {}
        }
    }
    Ok(Amf {
        description: of(about, "description"),
        created: of(about.and_then(|e| e.child("dateTime")), "creationDateTime"),
        uuid: of(about, "uuid"),
        version: ["majorVersion", "minorVersion", "patchVersion"].map(number),
        clip,
        input: line.child("inputTransform").map(|e| read_transform(e, &["inverseOutputTransform", "inverseOutputDeviceTransform"])),
        looks,
        work,
        output: line.child("outputTransform").map(|e| read_transform(e, &["outputDeviceTransform"])),
        archived: root.all("archivedPipeline").count(),
    })
}
