//! Comments outside of a project: a file that carries them between projects, and a page that shows the cut, takes comments and gives them back.
//! The page is one file, works without a network and sends nothing anywhere.
mod list;
mod page;
mod seal;
pub use page::{Movie, Page, Version, page};

use pn_base::*;
use pn_model::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const FORMAT: &str = "pounce-comments";
const VERSION: u32 = 1;
/// More is not a conversation but an accident.
const MAX: usize = 20_000;
const MAX_TEXT: usize = 20_000;

/// Comments as a file carries them: times are frames of the timeline, so that they survive every program in between.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub format: String,
    pub version: u32,
    pub timeline: Timeline,
    pub comments: Vec<Note>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timeline {
    pub name: String,
    /// "30000/1001"
    pub rate: [i32; 2],
    /// Frame of the timecode that the first frame has.
    pub start: i64,
    pub drop: bool,
    pub frames: i64,
    pub size: [u32; 2],
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub id: String,
    pub frame: i64,
    #[serde(skip_serializing_if = "zero")]
    pub frames: i64,
    /// For people who read the file; frames count.
    pub timecode: String,
    pub author: String,
    /// Seconds since 1970.
    pub at: u64,
    pub text: String,
    pub resolved: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub resolved_by: String,
    pub shapes: Vec<Drawing>,
    pub replies: Vec<Reply>,
}
fn zero(x: &i64) -> bool {
    *x == 0
}
pub fn timeline_of(s: &Sequence) -> Timeline {
    Timeline { name: s.name.clone(), rate: [s.rate.num, s.rate.den], start: s.rate.to_frame_round(s.start_tc), drop: s.drop_frame, frames: s.frame_count(), size: [s.width, s.height] }
}
pub fn sheet(s: &Sequence) -> Sheet {
    let t = timeline_of(s);
    let mut comments: Vec<Note> = s
        .comments
        .iter()
        .map(|c| {
            let f = s.rate.to_frame(c.t);
            Note {
                id: c.uid.clone(),
                frame: f,
                frames: s.rate.to_frame_round(c.dur),
                timecode: s.rate.timecode(f + t.start, t.drop),
                author: c.author.clone(),
                at: c.at,
                text: c.text.clone(),
                resolved: c.resolved,
                resolved_by: c.resolved_by.clone(),
                shapes: c.shapes.clone(),
                replies: c.replies.clone(),
            }
        })
        .collect();
    comments.sort_by(|a, b| (a.frame, a.at, &a.id).cmp(&(b.frame, b.at, &b.id)));
    Sheet { format: FORMAT.into(), version: VERSION, timeline: t, comments }
}
pub fn write(s: &Sequence) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(&sheet(s))?)
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Merged {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub unchanged: usize,
    /// What could not be taken as it was.
    pub notes: Vec<String>,
}
/// Reads a file of comments (or a page that holds them) and puts them onto a timeline: comments that are there are brought up to date, answers
/// are added, nothing is taken away. Comments of another frame rate keep their moment.
pub fn read(bytes: &[u8], s: &mut Sequence) -> Result<Merged> {
    read_with(bytes, s, "")
}
/// The same from a page with a password.
pub fn read_with(bytes: &[u8], s: &mut Sequence, password: &str) -> Result<Merged> {
    let sheet = if list::is_list(bytes) { list::sheet(bytes, s)? } else { parse(bytes, password)? };
    let mut out = Merged::default();
    let from = FrameRate::new(sheet.timeline.rate[0], sheet.timeline.rate[1].max(1));
    let same = from == s.rate || sheet.timeline.rate == [0, 0];
    if !same {
        out.notes.push(format!("the comments were made at {from} frames per second, the timeline has {}: they keep their moment", s.rate));
    }
    if !sheet.timeline.name.is_empty() && sheet.timeline.name != s.name {
        out.notes.push(format!("the comments are on '{}', they were put onto '{}'", sheet.timeline.name, s.name));
    }
    let last = (s.duration() - s.rate.frame_dur()).max(Time::ZERO);
    let time = |f: i64| if same { s.rate.from_frame(f) } else { s.rate.snap(from.from_frame(f)) };
    let mut list = std::mem::take(&mut s.comments);
    for (i, n) in sheet.comments.into_iter().enumerate() {
        let who = || format!("comment {} '{}'", i + 1, n.text.chars().take(30).collect::<String>());
        let mut t = time(n.frame.clamp(0, i64::MAX / 1_000_000_000));
        if t > last {
            out.notes.push(format!("{} stood behind the end: it stands on the last frame", who()));
            t = last;
        }
        let shapes: Vec<Drawing> = n.shapes.iter().filter(|x| x.problem().is_none()).cloned().collect();
        if shapes.len() < n.shapes.len() {
            out.notes.push(format!("{}: {} drawings could not be read", who(), n.shapes.len() - shapes.len()));
        }
        let cut = |x: &str| x.chars().take(MAX_TEXT).collect::<String>();
        let replies: Vec<Reply> = n.replies.iter().filter(|r| !r.uid.is_empty()).map(|r| Reply { text: cut(&r.text), author: cut(&r.author), ..r.clone() }).collect();
        match list.iter_mut().find(|c| !n.id.is_empty() && c.uid == n.id) {
            Some(c) => {
                let before = c.clone();
                for r in replies {
                    match c.replies.iter_mut().find(|x| x.uid == r.uid) {
                        Some(x) => x.text = r.text,
                        None => c.replies.push(r),
                    }
                }
                c.text = cut(&n.text);
                if !shapes.is_empty() {
                    c.shapes = shapes;
                }
                (c.resolved, c.resolved_by) = (n.resolved, cut(&n.resolved_by));
                if *c == before { out.unchanged += 1 } else { out.changed.push(c.uid.clone()) }
            }
            None => {
                let uid = if n.id.is_empty() { new_uuid()[..12].to_string() } else { cut(&n.id).chars().take(64).collect() };
                out.added.push(uid.clone());
                list.push(Comment { uid, t, dur: time(n.frames.clamp(0, 1_000_000)), author: cut(&n.author), at: n.at, text: cut(&n.text), resolved: n.resolved, resolved_by: cut(&n.resolved_by), shapes, replies });
            }
        }
    }
    list.sort_by(|a, b| (a.t, a.at, &a.uid).cmp(&(b.t, b.at, &b.uid)));
    s.comments = list;
    Ok(out)
}
/// The comments in a file: JSON, or the data inside a review page.
fn parse(bytes: &[u8], password: &str) -> Result<Sheet> {
    let text = std::str::from_utf8(bytes).ok().context("the file is not text")?;
    let body = match text.find(page::DATA_START) {
        Some(i) => {
            let rest = &text[i + page::DATA_START.len()..];
            let end = rest.find("</script>").context("the page is incomplete")?;
            let mut v: Value = serde_json::from_str(&rest[..end]).context("the page is damaged")?;
            if let Some(x) = v.get("sealed") {
                ensure!(!password.is_empty(), "the page has a password: give it (password), or take the file that the page wrote (Save comments)");
                let x: seal::Sealed = serde_json::from_value(x.clone()).context("the page is damaged")?;
                v = serde_json::from_str(&seal::open(&x, password)?).context("the page is damaged")?;
            }
            v["comments"].clone()
        }
        None => serde_json::from_str(text).context("these are no comments")?,
    };
    let s: Sheet = serde_json::from_value(body).context("these are no comments that can be read")?;
    ensure!(s.format == FORMAT, "these are no comments of a review");
    ensure!(s.version <= VERSION, "the comments were written by a newer Pounce");
    ensure!(s.comments.len() <= MAX, "there are {} comments; up to {MAX} are read", s.comments.len());
    ensure!(s.timeline.rate == [0, 0] || s.timeline.rate[0] > 0 && s.timeline.rate[1] > 0, "the frame rate of the comments cannot be read");
    Ok(s)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn seq() -> Sequence {
        let r = FrameRate::new(30000, 1001);
        let c = std::sync::Arc::new(Clip { id: 5, dur: r.from_frame(300), ..Default::default() });
        Sequence {
            name: "Cut".into(),
            rate: r,
            drop_frame: true,
            start_tc: r.from_frame(107_892),
            video: vec![std::sync::Arc::new(Track { id: 4, clips: vec![c], ..Default::default() })],
            comments: vec![
                Comment { uid: "a".into(), t: r.from_frame(10), author: "Li".into(), at: 100, text: "darker, \"please\"\n</script>".into(), shapes: vec![Drawing { kind: DrawingKind::Rectangle, points: vec![[0.1, 0.2], [0.5, 0.6]], ..Default::default() }], replies: vec![Reply { uid: "r".into(), author: "Me".into(), at: 101, text: "done".into() }], ..Default::default() },
                Comment { uid: "b".into(), t: r.from_frame(200), dur: r.from_frame(5), text: "片段".into(), resolved: true, resolved_by: "Me".into(), ..Default::default() },
            ],
            ..Default::default()
        }
    }
    #[test]
    fn round_trip() {
        let s = seq();
        let b = write(&s).unwrap();
        let mut t = Sequence { comments: vec![], ..s.clone() };
        let m = read(&b, &mut t).unwrap();
        assert_eq!((m.added.len(), m.notes.len()), (2, 0));
        assert_eq!(t.comments, s.comments);
        assert!(String::from_utf8(b.clone()).unwrap().contains("01:00:00;10"));
        // once more changes nothing
        let m = read(&b, &mut t).unwrap();
        assert_eq!((m.unchanged, m.added.len(), m.changed.len()), (2, 0, 0));
        assert_eq!(t.comments, s.comments);
    }
    #[test]
    fn answers_and_states_come_back() {
        let s = seq();
        let mut x = sheet(&s);
        x.comments[0].resolved = true;
        x.comments[0].replies.push(Reply { uid: "r2".into(), text: "seen".into(), ..Default::default() });
        x.comments.push(Note { frame: 9999, text: "late".into(), ..Default::default() });
        x.comments.push(Note { id: "c".into(), frame: 3, text: "bad drawing".into(), shapes: vec![Drawing::default()], ..Default::default() });
        // what is gone in the file stays here
        x.comments.remove(1);
        let mut t = s.clone();
        let m = read(&serde_json::to_vec(&x).unwrap(), &mut t).unwrap();
        assert_eq!((m.changed.as_slice(), m.added.len(), m.notes.len()), (&["a".to_string()][..], 2, 2), "{m:?}");
        assert_eq!(t.comments.len(), 4);
        let a = t.comments.iter().find(|c| c.uid == "a").unwrap();
        assert!(a.resolved && a.replies.len() == 2);
        assert_eq!(t.comments.last().unwrap().t, t.rate.from_frame(299));
    }
    #[test]
    fn other_rates_and_damage() {
        let s = seq();
        let b = write(&s).unwrap();
        let r = FrameRate::new(25, 1);
        let mut t = Sequence { rate: r, comments: vec![], drop_frame: false, start_tc: Time::ZERO, name: "x".into(), ..s.clone() };
        let m = read(&b, &mut t).unwrap();
        assert_eq!(m.notes.len(), 2);
        assert!((t.comments[1].t.secs() - s.comments[1].t.secs()).abs() < 0.02);
        for bad in ["", "{}", "[]", "{\"format\":\"pounce-comments\",\"version\":9}", "{\"format\":\"pounce-comments\",\"timeline\":{\"rate\":[-1,0]}}"] {
            assert!(read(bad.as_bytes(), &mut t).is_err(), "{bad}");
        }
        assert!(read(&[0xFF, 0xFE], &mut t).is_err());
        let mut x = 3u64;
        for _ in 0..500 {
            let mut d = b.clone();
            for _ in 0..4 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let i = x as usize % d.len();
                d[i] = (x >> 32) as u8;
            }
            let _ = read(&d, &mut s.clone());
        }
    }
}
