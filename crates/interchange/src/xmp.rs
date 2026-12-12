//! Sidecars of photographs: what people say of a picture, beside its file, as other programs read and write it.
//! XMP is ISO 16684-1 (Adobe, XMP Specification Part 1): an RDF/XML packet (7.4). The properties are those of Part 1 clause 8: `dc:title`, `dc:description` and
//! `dc:rights` (language alternatives), `dc:creator` (ordered array), `dc:subject` (unordered array), `xmp:Rating` (-1 rejected, 0 unrated, 1 to 5), `xmp:Label`;
//! and where it was taken, `exif:GPSLatitude` and `exif:GPSLongitude` (XMP Specification Part 2, 1.2.7.4 and 3.2: "DDD,MM.mmk" or "DDD,MM,SSk", k one of NSEW).
use crate::xml::{self, Element};
use pn_base::*;

/// The toolkit that a sidecar names as its writer (`x:xmptk`).
pub const WRITER: &str = "Pounce";
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Xmp {
    /// -1 to 5; None: it says none.
    pub rating: Option<i8>,
    pub label: Option<String>,
    pub keywords: Option<Vec<String>>,
    pub title: Option<String>,
    pub caption: Option<String>,
    pub artist: Option<String>,
    pub copyright: Option<String>,
    /// Latitude and longitude in degrees.
    pub place: Option<[f64; 2]>,
}
/// Every value of a property: an attribute of a description, its text, or the items of its array (of a language alternative the first, which is the default).
fn values(all: &[&Element], name: &str) -> Vec<String> {
    let full = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
    for d in all {
        // (the parser drops prefixes: Rating is also a percentage of another schema, so each is looked at)
        let v: Vec<String> = d.attrs.iter().filter(|a| a.0 == name).filter_map(|a| full(&a.1)).collect();
        if !v.is_empty() {
            return v;
        }
    }
    for e in all.iter().flat_map(|d| d.all(name)) {
        let items: Vec<String> = e.elements().flat_map(|list| list.all("li")).filter_map(|x| full(&x.deep_text())).collect();
        if !items.is_empty() {
            return items;
        }
        if let Some(t) = full(&e.deep_text()) {
            return vec![t];
        }
    }
    vec![]
}
pub fn read(data: &[u8]) -> Result<Xmp> {
    let root = xml::parse_xmp(data, false).context("the sidecar cannot be read")?;
    let rdf = if root.name == "RDF" { Some(&root) } else { root.child("RDF") }.context("this is no XMP: there is no rdf:RDF in it")?;
    let all: Vec<&Element> = rdf.all("Description").collect();
    let one = |k: &str| values(&all, k).into_iter().next();
    let words = values(&all, "subject");
    let has = all.iter().any(|d| d.child("subject").is_some());
    Ok(Xmp {
        rating: values(&all, "Rating").iter().filter_map(|v| v.parse::<f64>().ok()).find(|v| (-1.0..=5.0).contains(v)).map(|v| v.round() as i8),
        label: one("Label"),
        // (an empty list says that there are none)
        keywords: (has || !words.is_empty()).then_some(words),
        title: one("title"),
        caption: one("description"),
        artist: match values(&all, "creator") {
            v if v.is_empty() => None,
            v => Some(v.join(", ")),
        },
        copyright: one("rights"),
        place: one("GPSLatitude").and_then(|a| Some([angle(&a, ['N', 'S'])?, angle(&one("GPSLongitude")?, ['E', 'W'])?])).filter(|p| p[0].abs() <= 90.0 && p[1].abs() <= 180.0),
    })
}
/// "48,51.504N" or "48,51,30.24N": degrees and minutes, of the side that the letter says (the second is below 0).
fn angle(v: &str, sides: [char; 2]) -> Option<f64> {
    let v = v.trim();
    let k = v.chars().last()?.to_ascii_uppercase();
    let sign = if k == sides[0] { 1.0 } else if k == sides[1] { -1.0 } else { return None };
    let n: Vec<f64> = v[..v.len() - 1].split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    let deg = match n[..] {
        [d, m] => d + m / 60.0,
        [d, m, s] => d + m / 60.0 + s / 3600.0,
        _ => return None,
    };
    (deg.is_finite() && deg >= 0.0).then_some(sign * deg)
}
fn written(v: f64, sides: [char; 2]) -> String {
    let a = v.abs();
    format!("{},{:.6}{}", a.trunc(), a.fract() * 60.0, if v < 0.0 { sides[1] } else { sides[0] })
}
pub fn write(x: &Xmp) -> Vec<u8> {
    let alt = |name: &str, v: &Option<String>| v.as_ref().filter(|v| !v.is_empty()).map(|v| Element::new(name).with(Element::new("rdf:Alt").with(Element::leaf("rdf:li", v).attr("xml:lang", "x-default"))));
    let list = |name: &str, kind: &str, v: &[String]| (!v.is_empty()).then(|| Element::new(name).with(Element::new(kind).with_all(v.iter().map(|k| Element::leaf("rdf:li", k)))));
    let label = x.label.as_deref().unwrap_or("");
    let d = Element::new("rdf:Description")
        .attr("rdf:about", "")
        .attr("xmlns:xmp", "http://ns.adobe.com/xap/1.0/")
        .attr("xmlns:dc", "http://purl.org/dc/elements/1.1/")
        .attr_if(x.place.is_some(), "xmlns:exif", "http://ns.adobe.com/exif/1.0/")
        .attr_if(x.rating.is_some(), "xmp:Rating", x.rating.unwrap_or(0))
        .attr_if(x.place.is_some(), "exif:GPSLatitude", x.place.map_or(String::new(), |p| written(p[0], ['N', 'S'])))
        .attr_if(x.place.is_some(), "exif:GPSLongitude", x.place.map_or(String::new(), |p| written(p[1], ['E', 'W'])))
        .attr_if(!label.is_empty(), "xmp:Label", label)
        .with_all([alt("dc:title", &x.title), alt("dc:description", &x.caption), alt("dc:rights", &x.copyright)].into_iter().flatten())
        .with_all(list("dc:creator", "rdf:Seq", x.artist.as_ref().filter(|a| !a.is_empty()).map(std::slice::from_ref).unwrap_or(&[])))
        .with_all(list("dc:subject", "rdf:Bag", x.keywords.as_deref().unwrap_or(&[])));
    let root = Element::new("x:xmpmeta").attr("xmlns:x", "adobe:ns:meta/").attr("x:xmptk", WRITER).with(Element::new("rdf:RDF").attr("xmlns:rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#").with(d));
    xml::write(&root, None).0
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The two ways in which the same is written (7.4 and its shorter form), in a packet and without one.
    #[test]
    fn sidecars_of_others_are_read() {
        let short = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Some other program">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:MicrosoftPhoto="http://ns.microsoft.com/photo/1.0/" MicrosoftPhoto:Rating="75" xmp:Rating="4" xmp:Label="Yellow" xmlns:dc="http://purl.org/dc/elements/1.1/">
   <dc:subject><rdf:Bag><rdf:li>dunes</rdf:li><rdf:li>&#x6C99;&#x4E18;</rdf:li></rdf:Bag></dc:subject>
   <dc:title><rdf:Alt><rdf:li xml:lang="x-default">Morning &amp; wind</rdf:li><rdf:li xml:lang="de">Morgen</rdf:li></rdf:Alt></dc:title>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let x = read(short).unwrap();
        assert_eq!(x, Xmp { rating: Some(4), label: Some("Yellow".into()), keywords: Some(vec!["dunes".into(), "沙丘".into()]), title: Some("Morning & wind".into()), ..Default::default() });
        let long = br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about=""><xmp:Rating xmlns:xmp="http://ns.adobe.com/xap/1.0/">-1</xmp:Rating></rdf:Description>
<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator><rdf:Seq><rdf:li>A</rdf:li><rdf:li>B</rdf:li></rdf:Seq></dc:creator><dc:subject><rdf:Bag/></dc:subject></rdf:Description></rdf:RDF>"#;
        assert_eq!(read(long).unwrap(), Xmp { rating: Some(-1), artist: Some("A, B".into()), keywords: Some(vec![]), ..Default::default() });
        assert!(read(b"<a/>").is_err() && read(b"no xml").is_err());
        // where it was taken, as two ways of writing it say it, and what is no place
        let at = |a: &str, o: &str| read(format!(r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:exif="http://ns.adobe.com/exif/1.0/" exif:GPSLatitude="{a}" exif:GPSLongitude="{o}"/></rdf:RDF>"#).as_bytes()).unwrap().place;
        let p = at("48,51.504N", "2,17,40.2W").unwrap();
        assert!((p[0] - 48.8584).abs() < 1e-9 && (p[1] + 2.294_5).abs() < 1e-9, "{p:?}");
        assert_eq!((at("48,51.5X", "2,17E"), at("98,0N", "2,0E"), at("", "")), (None, None, None));
    }
    #[test]
    fn what_is_written_is_read() {
        let x = Xmp { rating: Some(5), label: Some("teal".into()), keywords: Some(vec!["a < b".into(), "沙丘".into()]), title: Some("T".into()), caption: Some("two\nlines \"quoted\"".into()), artist: Some("N".into()), copyright: Some("© 2026".into()), place: Some([-33.856784, 151.215297]) };
        let y = read(&write(&x)).unwrap();
        assert!(y.place.zip(x.place).is_some_and(|(a, b)| (a[0] - b[0]).abs() < 1e-7 && (a[1] - b[1]).abs() < 1e-7), "{:?}", y.place);
        assert_eq!(Xmp { place: x.place, ..y }, x);
        assert_eq!(read(&write(&Xmp::default())).unwrap(), Xmp::default());
    }
}
