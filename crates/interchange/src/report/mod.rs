//! Lists for people: events, shots, markers, comments, media, effects, music, as text, HTML, PDF or ALE. One table, several ways to write it; what is in a
//! list is decided once (`lists`). Names of files, not their folders, unless paths are asked for.
mod ale;
mod bidi;
pub mod calibration;
mod fonts;
mod html;
pub mod lists;
mod nfc;
pub mod pdf;
pub mod sheet;

pub use fonts::{Han, unprintable};
use crate::Encoding;
use pn_base::*;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Table {
    pub title: String,
    /// Lines below the title.
    pub about: Vec<String>,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
    /// One per row, or none at all.
    #[serde(skip)]
    pub pictures: Vec<Option<Picture>>,
    /// What an ALE of this list says. None: this list is none of recordings or places in them.
    #[serde(skip)]
    pub ale: Option<Ale>,
    /// The language of the people it is for ("ja", "ko", "zh-CN" ...): on paper, the forms of Han characters in words that do not say their
    /// language by kana or Hangul (none: Chinese ones).
    #[serde(skip)]
    pub language: String,
}
/// What every row of an ALE has, whatever its other columns are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ale {
    /// Lines of the heading: word and value.
    pub head: Vec<(&'static str, String)>,
    /// Name, tracks, start and end of every row.
    pub rows: Vec<[String; 4]>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Column {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    /// Numbers and timecodes stand at the right.
    pub right: bool,
    /// Its share of the width, in letters.
    pub width: u32,
}
pub const fn col(id: &'static str, en: &'static str, zh: &'static str, width: u32) -> Column {
    Column { id, en, zh, right: false, width }
}
pub const fn num(id: &'static str, en: &'static str, zh: &'static str, width: u32) -> Column {
    Column { id, en, zh, right: true, width }
}
/// A JPEG.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub jpeg: std::sync::Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Csv,
    Tsv,
    Json,
    Html,
    Pdf,
    Ale,
}
impl Kind {
    pub const ALL: [(&'static str, Kind); 6] = [("csv", Kind::Csv), ("tsv", Kind::Tsv), ("json", Kind::Json), ("html", Kind::Html), ("pdf", Kind::Pdf), ("ale", Kind::Ale)];
    pub fn of(ext: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.0 == ext).map(|k| k.1)
    }
    pub fn pictures(self) -> bool {
        matches!(self, Kind::Html | Kind::Pdf)
    }
}
impl Table {
    /// Only these columns, in this order.
    pub fn only(&mut self, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let at: Vec<usize> = ids
            .iter()
            .map(|i| self.columns.iter().position(|c| c.id == *i).with_context(|| format!("there is no column '{i}'. Columns: {}", self.columns.iter().map(|c| c.id).collect::<Vec<_>>().join(", "))))
            .collect::<Result<_>>()?;
        self.columns = at.iter().map(|i| self.columns[*i].clone()).collect();
        for r in &mut self.rows {
            *r = at.iter().map(|i| r[*i].clone()).collect();
        }
        Ok(())
    }
    pub fn cell(&self, row: usize, id: &str) -> &str {
        self.columns.iter().position(|c| c.id == id).and_then(|i| self.rows.get(row)?.get(i)).map_or("", String::as_str)
    }
    /// `zh`: Chinese headings.
    pub fn write(&self, k: Kind, zh: bool, e: Encoding) -> Result<Vec<u8>> {
        let head = |c: &Column| if zh { c.zh } else { c.en };
        Ok(match k {
            Kind::Csv | Kind::Tsv => {
                let mut l = crate::table::Lines::new(k == Kind::Tsv);
                l.row(self.columns.iter().map(head));
                for r in &self.rows {
                    l.row(r.iter().map(|c| safe(c)));
                }
                crate::text::encode(&l.text(), e)?
            }
            Kind::Json => {
                let rows: Vec<serde_json::Value> = self.rows.iter().map(|r| self.columns.iter().zip(r).map(|(c, x)| (c.id.to_string(), serde_json::Value::from(x.as_str()))).collect::<serde_json::Map<_, _>>().into()).collect();
                serde_json::to_vec_pretty(&serde_json::json!({"title": self.title, "about": self.about, "columns": self.columns.iter().map(|c| c.id).collect::<Vec<_>>(), "rows": rows}))?
            }
            Kind::Html => html::write(self, zh).into_bytes(),
            Kind::Pdf => pdf::write(self, zh)?,
            Kind::Ale => crate::text::encode(&ale::write(self)?, e)?,
        })
    }
}
/// What a spreadsheet would take for a formula becomes text.
fn safe(s: &str) -> std::borrow::Cow<'_, str> {
    let formula = s.starts_with(['=', '@']) || s.starts_with(['+', '-']) && s[1..].parse::<f64>().is_err() && !s[1..].starts_with(|c: char| c.is_ascii_digit());
    if formula { format!("'{s}").into() } else { s.into() }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn table() -> Table {
        Table {
            title: "Cut \"1\" <a>".into(),
            about: vec!["25 fps".into()],
            columns: vec![num("n", "#", "编号", 4), col("name", "Name", "名称", 20), num("tc", "In", "入点", 11)],
            rows: (1..=3).map(|i| vec![i.to_string(), ["plain", "a, \"b\"\nc", "=SUM(A1) 长"][i - 1].into(), format!("01:00:0{i}:00")]).collect(),
            pictures: vec![],
            ale: None,
            language: String::new(),
        }
    }
    #[test]
    fn text() {
        let t = table();
        let s = String::from_utf8(t.write(Kind::Csv, false, Encoding::Utf8).unwrap()).unwrap();
        assert_eq!(s, "#,Name,In\r\n1,plain,01:00:01:00\r\n2,\"a, \"\"b\"\"\nc\",01:00:02:00\r\n3,'=SUM(A1) 长,01:00:03:00\r\n");
        assert!(String::from_utf8(t.write(Kind::Tsv, true, Encoding::Utf8).unwrap()).unwrap().starts_with("编号\t名称\t入点"));
        let v: serde_json::Value = serde_json::from_slice(&t.write(Kind::Json, false, Encoding::Utf8).unwrap()).unwrap();
        assert_eq!((v["rows"][1]["name"].as_str(), v["rows"].as_array().unwrap().len()), (Some("a, \"b\"\nc"), 3));
        let h = String::from_utf8(t.write(Kind::Html, true, Encoding::Utf8).unwrap()).unwrap();
        assert!(h.contains("Cut &quot;1&quot; &lt;a&gt;") && !h.contains("<a>") && h.contains("编号"), "{h}");
        assert!(!h.contains("http"), "nothing is loaded from elsewhere");
        for (x, y) in [("-3 dB", "-3 dB"), ("-x", "'-x"), ("+1", "+1"), ("@a", "'@a"), ("a=b", "a=b")] {
            assert_eq!(safe(x), y);
        }
    }
    #[test]
    fn columns_are_chosen() {
        let mut t = table();
        t.only(&["tc".into(), "name".into()]).unwrap();
        assert_eq!((t.columns.len(), t.rows[0].clone()), (2, vec!["01:00:01:00".to_string(), "plain".into()]));
        assert!(t.only(&["nope".into()]).unwrap_err().to_string().contains("tc, name"));
    }
}
