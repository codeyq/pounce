//! The review page. Everything it needs is in it; the movie is inside (or a file beside it), comments are kept by the browser until they are
//! given back as a file.
use super::{Sheet, seal, sheet};
use crate::report::Picture;
use pn_base::*;
use pn_model::Sequence;
use serde_json::json;

pub(super) const DATA_START: &str = "<script type=\"application/json\" id=\"data\">";
const TEMPLATE: &str = include_str!("page.html");
/// The part of the page that has nothing to do with the browser; tested by itself.
const LOGIC: &str = include_str!("page.js");

pub struct Version {
    pub name: String,
    pub movie: Movie,
}
pub enum Movie {
    /// (type, bytes)
    Inside(&'static str, Vec<u8>),
    /// Name of a file beside the page.
    Beside(String),
}
pub struct Page<'a> {
    pub title: &'a str,
    pub about: &'a str,
    pub zh: bool,
    /// Newest first.
    pub versions: Vec<Version>,
    pub poster: Option<Picture>,
    /// Only who knows it sees what is in the page; "" = everybody.
    pub password: &'a str,
}
/// JSON that can stand inside a page: nothing in it ends the script.
fn inside(v: &impl serde::Serialize) -> Result<String> {
    Ok(serde_json::to_string(v)?.replace('<', "\\u003c").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029"))
}
pub fn page(s: &Sequence, p: &Page) -> Result<Vec<u8>> {
    ensure!(!p.versions.is_empty(), "a review page needs a movie");
    let c: Sheet = sheet(s);
    let mut sources = vec![];
    for v in &p.versions {
        let src = match &v.movie {
            Movie::Inside(ty, b) => format!("data:{ty};base64,{}", base64_encode(b)),
            Movie::Beside(f) => url(f),
        };
        sources.push(json!({"name": v.name, "src": src}));
    }
    let poster = p.poster.as_ref().map_or(String::new(), |x| format!("data:image/jpeg;base64,{}", base64_encode(&x.jpeg)));
    let data = json!({"title": p.title, "about": p.about, "zh": p.zh, "poster": poster, "versions": sources, "comments": c});
    // a key of its own for what the browser keeps
    let mut key = format!("{:016x}", hash64(serde_json::to_string(&c)?.as_bytes(), hash64(p.title.as_bytes(), 0)));
    let mut body = inside(&data)?;
    let mut title = p.title;
    if !p.password.is_empty() {
        ensure!(p.versions.iter().all(|v| matches!(v.movie, Movie::Inside(..))), "a movie beside the page is seen without its password: put it inside (embed)");
        let x = seal::seal(&body, p.password)?;
        // nothing outside says what is inside
        key = format!("{:016x}", hash64(x.mark.as_bytes(), 0));
        title = if p.zh { "评审" } else { "Review" };
        body = inside(&json!({"sealed": x, "zh": p.zh}))?;
    }
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut t = TEMPLATE.to_string();
    for (k, v) in [("%LANG%", if p.zh { "zh" } else { "en" }.to_string()), ("%TITLE%", esc(title)), ("%KEY%", key), ("%LOGIC%", LOGIC.to_string())] {
        t = t.replace(k, &v);
    }
    // last: nothing in the data is a placeholder
    let (a, b) = t.split_once("%DATA%").context("the template is damaged")?;
    Ok(format!("{a}{body}{b}").into_bytes())
}
fn url(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    fn seq() -> Sequence {
        let r = FrameRate::new(30000, 1001);
        let c = std::sync::Arc::new(pn_model::Clip { id: 5, dur: r.from_frame(300), ..Default::default() });
        Sequence {
            name: "Cut".into(),
            rate: r,
            drop_frame: true,
            start_tc: r.from_frame(107_892),
            video: vec![std::sync::Arc::new(pn_model::Track { id: 4, clips: vec![c], ..Default::default() })],
            comments: vec![Comment { uid: "a".into(), t: r.from_frame(10), author: "Li".into(), at: 100, text: "</script><b>%DATA% %KEY%".into(), ..Default::default() }],
            ..Default::default()
        }
    }
    fn made() -> String {
        let p = Page { title: "A <cut>", about: "v2", zh: false, versions: vec![Version { name: "v2".into(), movie: Movie::Inside("video/mp4", vec![1, 2, 3]) }, Version { name: "v1".into(), movie: Movie::Beside("old cut 1.mp4".into()) }], poster: None, password: "" };
        String::from_utf8(page(&seq(), &p).unwrap()).unwrap()
    }
    /// What the page says to a reviewer in either language has the words of the glossary: comments are saved into a file, never exported.
    #[test]
    fn the_page_saves_and_never_exports() {
        let said = made();
        let words: Vec<&str> = ["Export", "export", "导出"].into_iter().filter(|w| said.contains(w)).collect();
        assert!(words.is_empty() && said.contains("Save comments") && said.contains("保存批注"), "{words:?}");
    }
    #[test]
    fn it_is_whole_and_asks_nobody() {
        let h = made();
        assert!(!h.contains("http://") && !h.contains("https://") && !h.contains("fetch(") && !h.contains("XMLHttpRequest") && !h.contains("sendBeacon") && !h.contains("WebSocket"));
        assert!(h.contains("Content-Security-Policy"));
        assert_eq!(h.matches("</script>").count(), h.matches("<script").count(), "text of comments ends no script");
        assert!(h.contains("old%20cut%201.mp4") && h.contains("data:video/mp4;base64,AQID") && h.contains("A &lt;cut&gt;"));
        for k in ["%LANG%", "%TITLE%", "%LOGIC%"] {
            assert!(!h.contains(k), "{k}");
        }
        // what stands in it can be read again
        let mut t = Sequence { comments: vec![], ..seq() };
        read(h.as_bytes(), &mut t).unwrap();
        assert_eq!(t.comments, seq().comments);
        assert!(page(&seq(), &Page { title: "", about: "", zh: true, versions: vec![], poster: None, password: "" }).is_err());
    }
    /// With a password nothing can be read that is in the page, and who knows it takes its comments back.
    #[test]
    fn a_password_hides_everything() {
        let movie = |n: &str| Version { name: n.into(), movie: Movie::Inside("video/mp4", b"the bytes of the movie".repeat(3)) };
        let p = Page { title: "Secret cut", about: "for Anna", zh: false, versions: vec![movie("take two"), movie("take one")], poster: None, password: "open" };
        let h = String::from_utf8(page(&seq(), &p).unwrap()).unwrap();
        for hidden in ["Secret", "Anna", "take two", "Li", &base64_encode(&b"the bytes of the movie".repeat(3)), "%DATA%</b>"] {
            assert!(!h.contains(&format!("{hidden}\"")) && !h.contains(&format!(">{hidden}<")), "{hidden}");
        }
        assert!(!h.contains("Secret cut") && !h.contains("for Anna") && !h.contains("bytes of the movie") && h.contains("\"sealed\""));
        let mut t = Sequence { comments: vec![], ..seq() };
        assert!(read(h.as_bytes(), &mut t).unwrap_err().to_string().contains("has a password"));
        assert!(read_with(h.as_bytes(), &mut t, "opem").unwrap_err().to_string().contains("not the password"));
        assert!(t.comments.is_empty());
        read_with(h.as_bytes(), &mut t, "open").unwrap();
        assert_eq!(t.comments, seq().comments);
        // a movie beside the page would be seen by everybody
        let beside = vec![Version { name: "v".into(), movie: Movie::Beside("a.mp4".into()) }];
        assert!(page(&seq(), &Page { versions: beside, ..p }).unwrap_err().to_string().contains("without its password"));
    }
    /// The page's own program, run by the system's JavaScript: timecode of every kind, comments that come back into the project.
    #[test]
    fn its_comments_come_back() {
        let jsc = "/System/Library/Frameworks/JavaScriptCore.framework/Versions/A/Helpers/jsc";
        if !std::path::Path::new(jsc).exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("pn-review-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = serde_json::to_string(&sheet(&seq())).unwrap();
        let run = r##"
            var s = Review.open(JSON.parse(DATA), null, 1700000000);
            print(Review.timecode(0, s.sheet.timeline), Review.timecode(1799, s.sheet.timeline), Review.timecode(17981, s.sheet.timeline));
            print(Review.timecode(107, {rate: [24, 1], start: 0, drop: false}), Review.frameAt(Review.timeOf(123, s.sheet.timeline), s.sheet.timeline));
            var id = s.add(42, "from the page 片段", "Reviewer", [{kind: "arrow", points: [[0.1, 0.1], [0.5, 0.4]], color: "#ff453a", width: 6}]);
            s.reply("a", "I agree", "Reviewer");
            s.resolve("a", true, "Reviewer");
            s.edit(id, "from the page, edited");
            var kept = s.keep();
            // the browser was closed and opened again
            var t = Review.open(JSON.parse(DATA), kept, 1700000100);
            t.remove(t.add(5, "never mind", "Reviewer", []));
            print("JSON" + t.file());
        "##;
        let f = dir.join("t.js");
        std::fs::write(&f, format!("{LOGIC}\nvar DATA = {};\n{run}", serde_json::to_string(&data).unwrap())).unwrap();
        let o = std::process::Command::new(jsc).arg(&f).output().unwrap();
        let out = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.status.success(), "{out}{}", String::from_utf8_lossy(&o.stderr));
        let (head, body) = out.split_once("JSON").unwrap_or_else(|| panic!("{out}"));
        let l: Vec<&str> = head.lines().collect();
        let r = FrameRate::new(30000, 1001);
        let tc = |f: i64| r.timecode(f + 107_892, true);
        assert_eq!(l[0], format!("{} {} {}", tc(0), tc(1799), tc(17981)));
        assert_eq!(l[1], "00:00:04:11 123");
        let mut s = seq();
        let m = read(body.trim().as_bytes(), &mut s).unwrap();
        assert_eq!((m.added.len(), m.changed.len(), m.notes.len()), (1, 1, 0), "{m:?}");
        let n = s.comments.iter().find(|c| c.text.starts_with("from the page")).unwrap();
        assert_eq!((n.t, n.text.as_str(), n.shapes.len(), n.shapes[0].kind), (r.from_frame(42), "from the page, edited", 1, DrawingKind::Arrow));
        let a = s.comments.iter().find(|c| c.uid == "a").unwrap();
        assert!(a.resolved && a.replies.len() == 1 && a.resolved_by == "Reviewer");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
