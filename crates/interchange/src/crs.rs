//! How a photo was developed in Adobe's programs: the properties of the namespace `crs` (http://ns.adobe.com/camera-raw-settings/1.0/), which stand in sidecars, in DNG and
//! JPEG files and in presets, and the same names as a table of Lua, as a catalogue of Lightroom holds them.
//!
//! What is read here is only what is written: names and values, as JSON. Names, types and ranges: Adobe, XMP Specification Part 2, "Camera Raw namespace"
//! (developer.adobe.com/xmp/docs/xmp-namespaces/crs); newer names: the page "XMP Tags" of the documentation of ExifTool (exiftool.org/TagNames/XMP.html).
use crate::xml::{self, Element};
use pn_base::*;
use serde_json::{Map, Value};

const CRS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";
const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";
/// Names and values. A value is a text (of XMP), a number or a truth (of Lua), a list, or settings of its own.
pub type Settings = Map<String, Value>;

/// What a packet says of how its photo was developed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub settings: Settings,
    /// How the stored pixels lie (EXIF, 1 to 8), where it says so: places of the settings are places of the stored picture.
    pub orientation: Option<u8>,
}
/// Prefixes of a namespace, wherever the packet declares them.
fn prefixes(e: &Element, uri: &str, out: &mut Vec<String>) {
    out.extend(e.attrs.iter().filter(|a| a.1 == uri).filter_map(|a| a.0.strip_prefix("xmlns:")).map(|p| format!("{p}:")));
    e.elements().for_each(|c| prefixes(c, uri, out))
}
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}
/// No property: what RDF and XML say about one.
fn about(name: &str) -> bool {
    ["rdf:", "xml:", "xmlns"].iter().any(|p| name.starts_with(p))
}
/// The value of a property (7.4 to 7.9 of Part 1): an array, a structure in one of its three forms, or text.
fn value(e: &Element) -> Value {
    if let Some(list) = e.elements().find(|c| matches!(local(&c.name), "Seq" | "Bag" | "Alt")) {
        let all = list.elements().filter(|x| local(&x.name) == "li");
        // (of texts in several languages the first is the default)
        return if local(&list.name) == "Alt" { all.map(value).next().unwrap_or_default() } else { Value::Array(all.map(value).collect()) };
    }
    let mut v = Map::new();
    let of = e.elements().find(|c| local(&c.name) == "Description").unwrap_or(e);
    v.extend(of.attrs.iter().filter(|a| !about(&a.0)).map(|a| (local(&a.0).to_string(), Value::String(a.1.clone()))));
    v.extend(of.elements().filter(|c| !about(&c.name)).map(|c| (local(&c.name).to_string(), value(c))));
    if v.is_empty() { Value::String(e.deep_text().trim().to_string()) } else { Value::Object(v) }
}
/// None: the packet says nothing of it.
pub fn read(packet: &[u8]) -> Result<Option<Found>> {
    let root = xml::parse_xmp(packet, true).context("the sidecar cannot be read")?;
    let rdf = if local(&root.name) == "RDF" { Some(&root) } else { root.elements().find(|e| local(&e.name) == "RDF") }.context("this is no XMP: there is no rdf:RDF in it")?;
    let of = |uri: &str| {
        let mut v = vec![];
        prefixes(&root, uri, &mut v);
        v
    };
    let (crs, tiff) = (of(CRS), of(TIFF));
    let (mut out, mut lies) = (Found::default(), None);
    let is = |p: &[String], n: &str| p.iter().any(|p| n.starts_with(p.as_str()));
    for d in rdf.elements().filter(|e| local(&e.name) == "Description") {
        for (n, v) in d.attrs.iter().map(|a| (&a.0, Value::String(a.1.clone()))).chain(d.elements().map(|e| (&e.name, value(e)))) {
            if is(&crs, n) {
                out.settings.insert(local(n).to_string(), v);
            } else if is(&tiff, n) && local(n) == "Orientation" {
                lies = number(&v)
            }
        }
    }
    out.orientation = lies.filter(|o| (1.0..=8.0).contains(o)).map(|o| o as u8);
    Ok((!out.settings.is_empty()).then_some(out))
}
/// A number, however it is written: "+0.50", 0.5.
pub fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|v| v.is_finite())
}
pub fn truth(v: &Value) -> Option<bool> {
    v.as_bool().or_else(|| match v.as_str()?.trim().to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    })
}
/// Numbers of a list of numbers, or of texts that have several ("64, 56").
pub fn numbers(v: &Value) -> Vec<f64> {
    match v {
        Value::Array(a) => a.iter().flat_map(numbers).collect(),
        Value::String(s) => s.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|t| t.parse::<f64>().ok()).filter(|v| v.is_finite()).collect(),
        v => number(v).into_iter().collect(),
    }
}

// ------------------------------------------------------------------ catalogues
/// More than a catalogue has of one photo.
const MOST: usize = 64 << 20;
/// A text of a catalogue: as it is, or packed, as longer ones are: four bytes (its length) and a zlib stream (RFC 1950). (Described by users of catalogues: the README of
/// lrcat2xmp, and community.adobe.com, "Lightroom SQLite database binary XMP format".)
pub fn unpacked(b: &[u8]) -> Result<Vec<u8>> {
    // deflate with a window of at most 32 KB, and a head that 31 divides
    let packed = |h: &[u8]| h.len() > 6 && h[4] & 15 == 8 && h[4] >> 4 <= 7 && u16::from_be_bytes([h[4], h[5]]).is_multiple_of(31) && h[5] & 32 == 0;
    if packed(b) && !b.starts_with(b"s = ") && !b.starts_with(b"<") { pn_base::zip::unpacked(&b[6..], MOST) } else { Ok(b.to_vec()) }
}
const NO_SETTINGS: &str = "the edits of this photo cannot be read";
/// A table as Lua writes it, `s = { Exposure2012 = 0.5, … }` (Lua 5.1 Reference Manual, 2.1 and 2.5.7; values and tables, nothing that runs).
pub fn table(text: &str) -> Result<Settings> {
    let t = text.trim_start();
    let t = t.split_once('{').filter(|x| x.0.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '=' || c.is_whitespace())).map(|x| &t[x.0.len()..]);
    let mut l = Lua { s: t.context(NO_SETTINGS)?, deep: 0 };
    match l.value()? {
        Value::Object(m) => Ok(m),
        Value::Array(a) if a.is_empty() => Ok(Map::new()),
        _ => bail!("{NO_SETTINGS}"),
    }
}
struct Lua<'a> {
    s: &'a str,
    deep: u32,
}
impl<'a> Lua<'a> {
    fn space(&mut self) {
        loop {
            self.s = self.s.trim_start();
            match self.s.strip_prefix("--") {
                Some(r) => self.s = r.split_once('\n').map_or("", |x| x.1),
                None => return,
            }
        }
    }
    fn eat(&mut self, c: char) -> bool {
        self.space();
        self.s.strip_prefix(c).map(|r| self.s = r).is_some()
    }
    fn word(&mut self) -> &'a str {
        let n = self.s.find(|c: char| !(c.is_alphanumeric() || "_.+-".contains(c))).unwrap_or(self.s.len());
        let (w, r) = self.s.split_at(n);
        self.s = r;
        w
    }
    fn text(&mut self, end: char) -> Result<String> {
        let mut out: Vec<u8> = vec![];
        let mut all = self.s.char_indices();
        while let Some((i, c)) = all.next() {
            let mut put = |c: char| out.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
            match c {
                c if c == end => {
                    self.s = &self.s[i + 1..];
                    return Ok(String::from_utf8_lossy(&out).into_owned());
                }
                '\\' => match all.next() {
                    Some((_, 'n')) => put('\n'),
                    Some((_, 't')) => put('\t'),
                    Some((_, 'r')) => put('\r'),
                    // a byte by its number, up to three digits
                    Some((_, d @ '0'..='9')) => {
                        let mut n = d as u32 - 48;
                        for _ in 0..2 {
                            let mut next = all.clone();
                            let Some((_, d @ '0'..='9')) = next.next() else { break };
                            n = n * 10 + d as u32 - 48;
                            all = next
                        }
                        out.push(n.min(255) as u8)
                    }
                    Some((_, c)) => put(c),
                    None => break,
                },
                c => put(c),
            }
        }
        bail!("{NO_SETTINGS}")
    }
    fn value(&mut self) -> Result<Value> {
        if self.eat('"') {
            return self.text('"').map(Value::String);
        }
        if self.eat('\'') {
            return self.text('\'').map(Value::String);
        }
        if self.eat('{') {
            return self.inside();
        }
        match self.word() {
            "true" => Ok(true.into()),
            "false" => Ok(false.into()),
            "nil" => Ok(Value::Null),
            w => {
                let v: f64 = w.parse().ok().context(NO_SETTINGS)?;
                Ok(serde_json::json!(v))
            }
        }
    }
    fn inside(&mut self) -> Result<Value> {
        self.deep += 1;
        ensure!(self.deep < 64, "{NO_SETTINGS}");
        let (mut named, mut list) = (Map::new(), vec![]);
        while !self.eat('}') {
            ensure!(!self.s.is_empty(), "{NO_SETTINGS}");
            let was = self.s;
            let key = match self.eat('[') {
                true => {
                    let k = self.value()?;
                    ensure!(self.eat(']'), "{NO_SETTINGS}");
                    Some(k.as_str().map_or_else(|| k.to_string(), str::to_string))
                }
                false => Some(self.word().to_string()).filter(|w| !w.is_empty()),
            };
            match key.filter(|_| self.eat('=')) {
                Some(k) => {
                    let v = self.value()?;
                    named.insert(k, v);
                }
                None => {
                    self.s = was;
                    let v = self.value()?;
                    list.push(v)
                }
            }
            let _ = self.eat(',') || self.eat(';');
        }
        self.deep -= 1;
        Ok(if named.is_empty() { Value::Array(list) } else { Value::Object(named) })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const SIDECAR: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
 <rdf:Description rdf:about="" xmlns:tiff="http://ns.adobe.com/tiff/1.0/" xmlns:exif="http://ns.adobe.com/exif/1.0/" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
   tiff:Orientation="6" exif:Saturation="2" crs:Saturation="+12" crs:Exposure2012="-0.55" crs:HasCrop="True">
  <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>64, 56</rdf:li><rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012>
  <crs:Name><rdf:Alt><rdf:li xml:lang="x-default">Dunes</rdf:li></rdf:Alt></crs:Name>
  <crs:Look><rdf:Description crs:Name="Adobe Color" crs:Amount="1.000000"><crs:Parameters><rdf:Description crs:Version="15.0"/></crs:Parameters></rdf:Description></crs:Look>
  <crs:MaskGroupBasedCorrections><rdf:Seq><rdf:li><rdf:Description crs:What="Correction" crs:LocalExposure2012="0.25"><crs:CorrectionMasks><rdf:Seq><rdf:li crs:What="Mask/Gradient" crs:ZeroX="0.5"/></rdf:Seq></crs:CorrectionMasks></rdf:Description></rdf:li></rdf:Seq></crs:MaskGroupBasedCorrections>
 </rdf:Description></rdf:RDF></x:xmpmeta>"#;
    #[test]
    fn what_a_sidecar_says() {
        let f = read(SIDECAR.as_bytes()).unwrap().unwrap();
        assert_eq!(f.orientation, Some(6));
        let s = &f.settings;
        // (the saturation that a camera was set to is another one)
        assert_eq!((number(&s["Saturation"]), number(&s["Exposure2012"]), truth(&s["HasCrop"])), (Some(12.0), Some(-0.55), Some(true)));
        assert_eq!(numbers(&s["ToneCurvePV2012"]), [0.0, 0.0, 64.0, 56.0, 255.0, 255.0]);
        assert_eq!((&s["Name"], &s["Look"]["Name"], &s["Look"]["Parameters"]["Version"]), (&json!("Dunes"), &json!("Adobe Color"), &json!("15.0")));
        assert_eq!(s["MaskGroupBasedCorrections"][0]["CorrectionMasks"][0], json!({"What": "Mask/Gradient", "ZeroX": "0.5"}));
        assert_eq!(read(br#"<rdf:RDF xmlns:rdf="r"><rdf:Description xmlns:exif="http://ns.adobe.com/exif/1.0/" exif:Contrast="1"/></rdf:RDF>"#).unwrap(), None);
        assert!(read(b"<a/>").is_err());
        // another prefix for the same
        assert!(read(SIDECAR.replace("crs:", "c:").replace("xmlns:crs", "xmlns:c").as_bytes()).unwrap().unwrap() == f);
    }
    /// A sidecar has more settings than a document of other kinds has attributes.
    #[test]
    fn many_settings() {
        let many: String = (0..700).map(|i| format!(" crs:S{i}=\"{i}\"")).collect();
        let t = format!(r#"<rdf:RDF xmlns:rdf="r"><rdf:Description xmlns:crs="{CRS}" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="3"{many}/></rdf:RDF>"#);
        assert_eq!(read(t.as_bytes()).unwrap().unwrap().settings.len(), 700);
        assert_eq!(crate::xmp::read(t.as_bytes()).unwrap().rating, Some(3));
    }
    #[test]
    fn what_a_catalogue_holds() {
        let t = "s = { AutoGrayscaleMix = true,\nExposure2012 = -0.55,\nProcessVersion = \"11.0\",\nToneCurvePV2012 = { 0,\n0,\n64,\n56 },\nGradientBasedCorrections = { { What = \"Correction\", LocalExposure2012 = 0.25, CorrectionMasks = { { What = \"Mask/Gradient\", [\"ZeroX\"] = 5e-1 } } } }, Note = 'a \\'b\\' \\230\\178\\153', Off = nil, }";
        let s = table(t).unwrap();
        assert_eq!((number(&s["Exposure2012"]), truth(&s["AutoGrayscaleMix"]), numbers(&s["ToneCurvePV2012"])), (Some(-0.55), Some(true), vec![0.0, 0.0, 64.0, 56.0]));
        assert_eq!(s["GradientBasedCorrections"][0]["CorrectionMasks"][0], json!({"What": "Mask/Gradient", "ZeroX": 0.5}));
        assert_eq!(s["Note"], "a 'b' 沙");
        assert!(table("s = {}").unwrap().is_empty());
        for bad in ["", "x", "s = {", "s = { a = ", "s = { a = \"b }", "s = { a = os.exit() }", "os.exit({a=1})", &format!("s = {}", "{".repeat(90_000))] {
            assert!(table(bad).is_err(), "{}", &bad[..bad.len().min(20)])
        }
    }
    #[test]
    fn packed_and_not() {
        // "hello hello hello hello" by zlib (Python's zlib.compress), behind its length
        let z = [0, 0, 0, 23, 0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0x01, 0x68, 0x03, 0x08, 0xb1];
        assert_eq!(unpacked(&z).unwrap(), b"hello hello hello hello");
        assert_eq!(unpacked(b"<x:xmpmeta/>").unwrap(), b"<x:xmpmeta/>");
        assert_eq!(unpacked(b"s = { a = 1 }").unwrap(), b"s = { a = 1 }");
    }
}
