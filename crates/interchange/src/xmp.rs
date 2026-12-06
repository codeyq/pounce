//! Sidecars of photographs: what people say of a picture, beside its file, as other programs read and write it.
//! XMP is ISO 16684-1 (Adobe, XMP Specification Part 1): an RDF/XML packet (7.4). The properties are those of Part 1 clause 8: `dc:title`, `dc:description` and
//! `dc:rights` (language alternatives), `dc:creator` (ordered array), `dc:subject` (unordered array), `xmp:Rating` (-1 rejected, 0 unrated, 1 to 5), `xmp:Label`.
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
    })
}
pub fn write(x: &Xmp) -> Vec<u8> {
    let alt = |name: &str, v: &Option<String>| v.as_ref().filter(|v| !v.is_empty()).map(|v| Element::new(name).with(Element::new("rdf:Alt").with(Element::leaf("rdf:li", v).attr("xml:lang", "x-default"))));
    let list = |name: &str, kind: &str, v: &[String]| (!v.is_empty()).then(|| Element::new(name).with(Element::new(kind).with_all(v.iter().map(|k| Element::leaf("rdf:li", k)))));
    let label = x.label.as_deref().unwrap_or("");
    let d = Element::new("rdf:Description")
        .attr("rdf:about", "")
        .attr("xmlns:xmp", "http://ns.adobe.com/xap/1.0/")
        .attr("xmlns:dc", "http://purl.org/dc/elements/1.1/")
        .attr_if(x.rating.is_some(), "xmp:Rating", x.rating.unwrap_or(0))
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
    }
    #[test]
    fn what_is_written_is_read() {
        let x = Xmp { rating: Some(5), label: Some("teal".into()), keywords: Some(vec!["a < b".into(), "沙丘".into()]), title: Some("T".into()), caption: Some("two\nlines \"quoted\"".into()), artist: Some("N".into()), copyright: Some("© 2026".into()) };
        assert_eq!(read(&write(&x)).unwrap(), x);
        assert_eq!(read(&write(&Xmp::default())).unwrap(), Xmp::default());
    }
}
