//! ASC CDL: math and .cdl/.cc/.ccc exchange.
use pn_base::*;
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Cdl {
    pub slope: [f64; 3],
    pub offset: [f64; 3],
    pub power: [f64; 3],
    pub sat: f64,
}
impl Default for Cdl {
    fn default() -> Self {
        Cdl { slope: [1.; 3], offset: [0.; 3], power: [1.; 3], sat: 1. }
    }
}
impl Cdl {
    pub fn apply(&self, v: [f64; 3]) -> [f64; 3] {
        let o: [f64; 3] = std::array::from_fn(|i| {
            let x = v[i] * self.slope[i] + self.offset[i];
            if x > 0.0 { x.powf(self.power[i]) } else { x }
        });
        let l = 0.2126 * o[0] + 0.7152 * o[1] + 0.0722 * o[2];
        o.map(|x| l + self.sat * (x - l))
    }
    pub fn to_cc(&self, id: &str) -> String {
        let j = |v: &[f64; 3]| format!("{} {} {}", number(v[0]), number(v[1]), number(v[2]));
        format!(
            "<ColorCorrection id=\"{}\">\n  <SOPNode>\n    <Slope>{}</Slope>\n    <Offset>{}</Offset>\n    <Power>{}</Power>\n  </SOPNode>\n  <SatNode>\n    <Saturation>{}</Saturation>\n  </SatNode>\n</ColorCorrection>\n",
            id.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;"),
            j(&self.slope),
            j(&self.offset),
            j(&self.power),
            number(self.sat)
        )
    }
}
/// Six decimals, or seven where a number has them: what is read again is the same to a ten-millionth, and the noise of 32 bits is not written.
fn number(v: f64) -> String {
    let text = format!("{v:.7}");
    let keep = text.find('.').map_or(text.len(), |p| p + 7);
    let (head, more) = text.split_at(keep);
    format!("{head}{}", more.trim_end_matches('0'))
}
pub fn write_ccc(list: &[(String, Cdl)]) -> String {
    let body: String = list.iter().map(|(i, c)| c.to_cc(i)).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ColorCorrectionCollection xmlns=\"urn:ASC:CDL:v1.01\">\n{body}</ColorCorrectionCollection>\n"
    )
}
pub fn write_cdl(list: &[(String, Cdl)]) -> String {
    let body: String = list.iter().map(|(i, c)| format!("<ColorDecision>\n{}</ColorDecision>\n", c.to_cc(i))).collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ColorDecisionList xmlns=\"urn:ASC:CDL:v1.01\">\n{body}</ColorDecisionList>\n")
}
/// Reads every ColorCorrection in .cc/.ccc/.cdl text. What is there and is no correction is refused, with its line.
pub fn parse(text: &str) -> Result<Vec<(String, Cdl)>> {
    let line = |at: usize| text[..at].matches('\n').count() + 1;
    // the content of an element that begins behind `from`, and where
    let tag = |from: usize, to: usize, t: &str| -> Option<(usize, &str)> {
        let part = &text[from..to];
        let a = part.match_indices(&format!("<{t}")).map(|x| x.0).find(|a| part[a + t.len() + 1..].starts_with([' ', '>', '\n', '\r', '\t', '/']))?;
        let b = part[a..].find('>')? + a + 1;
        let e = part[b..].find(&format!("</{t}>")).map_or(part.len(), |e| e + b);
        Some((from + a, part[b..e].trim()))
    };
    let mut out = vec![];
    let starts = text.match_indices("<ColorCorrection").map(|x| x.0).filter(|a| text[a + 16..].starts_with([' ', '>', '\n', '\r', '\t']));
    for a in starts {
        let end = text[a..].find("</ColorCorrection>").map_or(text.len(), |e| a + e);
        let head = text[a..end].split('>').next().unwrap_or("");
        let id = head
            .find("id=")
            .and_then(|i| {
                let v = &head[i + 3..];
                let quote = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
                v[1..].split(quote).next().map(String::from)
            })
            .unwrap_or_default();
        let id = id.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
        let (mut c, name) = (Cdl::default(), if id.is_empty() { String::new() } else { format!(" of '{id}'") });
        let three = |t: &str, least: Option<f64>, above: bool| -> Result<Option<[f64; 3]>> {
            let Some((at, s)) = tag(a, end, t) else { return Ok(None) };
            let v: Vec<f64> = s.split_whitespace().map(|x| x.parse::<f64>().ok().filter(|x| x.is_finite())).collect::<Option<_>>().unwrap_or_default();
            let v: [f64; 3] = v.try_into().ok().with_context(|| format!("line {}: {t}{name} is '{s}', it has to be three numbers", line(at)))?;
            if let Some(l) = least {
                ensure!(v.iter().all(|x| if above { *x > l } else { *x >= l }), "line {}: {t}{name} is '{s}', it has to be {} {l}", line(at), if above { "above" } else { "at least" });
            }
            Ok(Some(v))
        };
        if let Some(v) = three("Slope", Some(0.0), false)? {
            c.slope = v
        }
        if let Some(v) = three("Offset", None, false)? {
            c.offset = v
        }
        if let Some(v) = three("Power", Some(0.0), true)? {
            c.power = v
        }
        if let Some((at, s)) = tag(a, end, "Saturation") {
            c.sat = s.parse::<f64>().ok().filter(|x| x.is_finite() && *x >= 0.0).with_context(|| format!("line {}: Saturation{name} is '{s}', it has to be a number of at least 0", line(at)))?
        }
        out.push((id, c));
    }
    ensure!(!out.is_empty(), "no ColorCorrection found");
    Ok(out)
}
/// Names that no two corrections share: the second of a name has a number behind it. Those that got one.
pub fn unique(list: &mut [(String, Cdl)]) -> Vec<(String, String)> {
    let mut seen: std::collections::HashSet<String> = Default::default();
    let all: std::collections::HashSet<String> = list.iter().map(|x| x.0.clone()).collect();
    let mut out = vec![];
    for (name, _) in list {
        if seen.insert(name.clone()) {
            continue;
        }
        let new = (2..).map(|n| format!("{name} {n}")).find(|n| !all.contains(n) && !seen.contains(n)).unwrap_or_default();
        out.push((name.clone(), new.clone()));
        seen.insert(new.clone());
        *name = new
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let c = Cdl { slope: [1.1, 0.9, 1.0], offset: [0.01, -0.02, 0.0], power: [1.2, 1.0, 0.8], sat: 0.9 };
        for t in [write_ccc(&[("a".into(), c)]), write_cdl(&[("a".into(), c)]), c.to_cc("a")] {
            let p = parse(&t).unwrap();
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].0, "a");
            assert!((p[0].1.slope[0] - 1.1).abs() < 1e-9 && (p[0].1.sat - 0.9).abs() < 1e-9)
        }
        assert_eq!(Cdl::default().apply([0.2, 0.5, 0.9]), [0.2, 0.5, 0.9]);
    }
    #[test]
    fn numbers_are_numbers() {
        let file = |slope: &str, power: &str, sat: &str| format!("<ColorCorrectionCollection>\n<ColorCorrection id=\"x\">\n<SOPNode>\n<Slope>{slope}</Slope>\n<Offset>0 0 0</Offset>\n<Power>{power}</Power>\n</SOPNode>\n<SatNode><Saturation>{sat}</Saturation></SatNode>\n</ColorCorrection>\n</ColorCorrectionCollection>\n");
        assert_eq!(parse(&file("1 1 2", "1 1 1", "0")).unwrap()[0].1.slope, [1.0, 1.0, 2.0]);
        for (f, at, what) in [
            (file("a b c", "1 1 1", "1"), 4, "Slope of 'x' is 'a b c'"),
            (file("1 1", "1 1 1", "1"), 4, "three numbers"),
            (file("1 1 1 1", "1 1 1", "1"), 4, "three numbers"),
            (file("1,0 1,0 1,0", "1 1 1", "1"), 4, "three numbers"),
            (file("", "1 1 1", "1"), 4, "three numbers"),
            (file("1 NaN 1", "1 1 1", "1"), 4, "three numbers"),
            (file("1 -0.5 1", "1 1 1", "1"), 4, "at least 0"),
            (file("1 1 1", "1 0 1", "1"), 6, "above 0"),
            (file("1 1 1", "inf 1 1", "1"), 6, "three numbers"),
            (file("1 1 1", "1 1 1", "much"), 8, "Saturation of 'x' is 'much'"),
            (file("1 1 1", "1 1 1", "-1"), 8, "at least 0"),
        ] {
            let e = parse(&f).unwrap_err().to_string();
            assert!(e.contains(&format!("line {at}:")) && e.contains(what), "{what}: {e}");
        }
        // what is not there is neutral, and an element may begin on a line of its own
        assert_eq!(parse("<ColorCorrection\n id='y'><SatNode><Saturation>0.5</Saturation></SatNode></ColorCorrection>").unwrap(), [("y".to_string(), Cdl { sat: 0.5, ..Default::default() })]);
        assert!(parse("<ColorCorrectionCollection></ColorCorrectionCollection>").is_err());
    }
    #[test]
    fn names_are_what_they_are() {
        for name in ["a & b", "<x>", "say \"it\"", "&amp;", "o'clock", "Ü 1.mov"] {
            assert_eq!(parse(&write_ccc(&[(name.to_string(), Cdl::default())])).unwrap()[0].0, name);
        }
    }
    #[test]
    fn names_are_unique() {
        let mut l: Vec<(String, Cdl)> = ["a", "b", "a", "a 2", "a", "b"].iter().map(|n| (n.to_string(), Cdl::default())).collect();
        let told = unique(&mut l);
        assert_eq!(l.iter().map(|x| &*x.0).collect::<Vec<_>>(), ["a", "b", "a 3", "a 2", "a 4", "b 2"]);
        assert_eq!(told.len(), 3);
    }
}
