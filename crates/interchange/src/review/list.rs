//! Comments as hosted review services let people download them: a list in comma or tab separated text, one comment in a row (collab-review-services). No service is
//! named here, and none is asked: columns are known by what they are called, whichever service wrote them.
use super::{FORMAT, Note, Sheet, Timeline, VERSION, timeline_of};
use pn_base::*;
use pn_model::*;

/// What columns are called, without case, spaces and marks.
const TIME: &[&str] = &["timecode", "timecodein", "tcin", "tc", "timein", "starttimecode", "starttime", "start", "in", "time", "timestamp", "videotime", "position", "时间码", "时间点", "时间", "入点"];
const END: &[&str] = &["timecodeout", "tcout", "timeout", "endtimecode", "endtime", "end", "out", "出点"];
const FRAME: &[&str] = &["frame", "framenumber", "startframe", "帧", "帧号"];
const TEXT: &[&str] = &["comment", "comments", "commenttext", "text", "note", "notes", "message", "body", "feedback", "批注", "评论", "评论内容", "内容", "意见", "备注"];
const AUTHOR: &[&str] = &["commenter", "author", "name", "user", "username", "createdby", "owner", "by", "reviewer", "作者", "评论人", "评论者", "用户", "审片人"];
const DONE: &[&str] = &["completed", "complete", "resolved", "done", "status", "state", "已完成", "已解决", "完成", "状态"];
const ID: &[&str] = &["id", "commentid", "uuid"];
const PARENT: &[&str] = &["replyto", "parent", "parentid", "inreplyto", "回复"];

fn bare(s: &str) -> String {
    s.trim().trim_start_matches('\u{feff}').chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
fn yes(s: &str) -> bool {
    matches!(bare(s).as_str(), "yes" | "true" | "1" | "x" | "done" | "complete" | "completed" | "resolved" | "approved" | "closed" | "是" | "已完成" | "已解决" | "完成" | "解决") || matches!(s.trim(), "✓" | "✔" | "☑")
}
/// "01:00:12:05", "00:12.5", "1:02", "12.5 s": the frame of the timeline.
fn frame(s: &str, q: &Sequence) -> Option<i64> {
    let s = s.trim();
    // (a range: where it begins)
    let s = s.split_once(" - ").or_else(|| s.split_once(" – ")).map_or(s, |x| x.0).trim();
    let parts: Vec<&str> = s.split(':').collect();
    let start = q.rate.to_frame_round(q.start_tc);
    if parts.len() == 4 || s.contains(';') {
        let f = q.rate.parse_timecode(s)?.0;
        // (of the timeline, or of a movie that begins with nothing)
        return Some(if start > 0 && f >= start { f - start } else { f });
    }
    let number = |x: &str| x.trim().trim_end_matches(['s', 'S']).trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    let mut secs = 0.0;
    for p in &parts {
        secs = secs * 60.0 + number(p)?
    }
    (parts.len() <= 3 && secs < 1e6).then(|| q.rate.to_frame(Time::from_secs(secs + 1e-6)))
}
/// It is a list, and no file of Pounce's.
pub(super) fn is_list(bytes: &[u8]) -> bool {
    let head = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes).trim_ascii_start();
    !head.starts_with(b"{") && !head.starts_with(b"<") && head.len() > 2
}
pub(super) fn sheet(bytes: &[u8], q: &Sequence) -> Result<Sheet> {
    let rows = crate::table::cells(bytes, None)?;
    // (services write a title or the name of the film above the list)
    let find = |r: &[String], names: &[&str]| r.iter().position(|c| names.contains(&bare(c).as_str()));
    let head = rows.iter().take(20).position(|r| find(r, TEXT).is_some() && (find(r, TIME).is_some() || find(r, FRAME).is_some())).context("these are no comments: a list of a review service has a column with the comment and one with its time")?;
    let h = &rows[head];
    let (text, time, end, at, author, done, id, parent) = (find(h, TEXT), find(h, TIME), find(h, END), find(h, FRAME), find(h, AUTHOR), find(h, DONE), find(h, ID), find(h, PARENT));
    let mut out = Sheet { format: FORMAT.into(), version: VERSION, timeline: Timeline { name: String::new(), ..timeline_of(q) }, comments: vec![] };
    for r in &rows[head + 1..] {
        let get = |c: Option<usize>| c.and_then(|c| r.get(c)).map_or("", |x| x.trim());
        let words = get(text);
        if words.is_empty() {
            continue;
        }
        // (an identity of its own, where the list has none: the same row again is the same comment)
        let own = |x: &str| if x.is_empty() { String::new() } else { format!("svc{:016x}", hash64(x.as_bytes(), 11)) };
        let uid = match own(get(id)) {
            x if x.is_empty() => own(&format!("{}\n{}\n{}\n{words}", get(time), get(at), get(author))),
            x => x,
        };
        let up = own(get(parent));
        if !up.is_empty()
            && let Some(n) = out.comments.iter_mut().find(|n| n.id == up)
        {
            n.replies.push(Reply { uid, author: get(author).into(), at: 0, text: words.into() });
            continue;
        }
        let f = frame(get(time), q).or_else(|| get(at).parse::<i64>().ok().filter(|f| *f >= 0)).unwrap_or(0);
        let last = frame(get(end), q).unwrap_or(f);
        out.comments.push(Note { id: uid, frame: f, frames: (last - f).max(0), author: get(author).into(), text: words.into(), resolved: yes(get(done)), ..Default::default() })
    }
    ensure!(out.comments.len() <= super::MAX, "there are {} comments; up to {} are read", out.comments.len(), super::MAX);
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn seq() -> Sequence {
        let r = FrameRate::new(25, 1);
        let c = std::sync::Arc::new(Clip { id: 5, dur: r.from_frame(3000), ..Default::default() });
        Sequence { name: "Cut".into(), rate: r, start_tc: r.from_frame(90_000), video: vec![std::sync::Arc::new(Track { id: 4, clips: vec![c], ..Default::default() })], ..Default::default() }
    }
    #[test]
    fn lists_of_services() {
        let mut s = seq();
        // with a title above, quotes, a range, a time of the timeline, an answer, what is done
        let a = "Film v3\r\n\r\n#,Commenter,Timecode In,Timecode Out,Comment,Completed\r\n1,Li,01:00:02:05,01:00:03:05,\"Darker, \"\"please\"\"\nand slower\",Yes\r\n2,Ann,00:00:04:00,,Cut here,\r\n3,Bo,,,,\r\n";
        let m = super::super::read(a.as_bytes(), &mut s).unwrap();
        assert_eq!((m.added.len(), s.comments.len()), (2, 2));
        let c = &s.comments[0];
        assert_eq!((s.rate.to_frame(c.t), s.rate.to_frame(c.dur), c.author.as_str(), c.text.as_str(), c.resolved), (55, 25, "Li", "Darker, \"please\"\nand slower", true));
        assert_eq!((s.rate.to_frame(s.comments[1].t), s.comments[1].resolved), (100, false), "a movie that begins with nothing");
        // the same list again: nothing twice; what was settled since is
        let b = a.replace("Cut here,", "Cut here,true");
        let m = super::super::read(b.as_bytes(), &mut s).unwrap();
        assert_eq!((m.added.len(), m.changed.len(), s.comments.len(), s.comments[1].resolved), (0, 1, 2, true));
        // tabs, minutes and seconds, numbers of comments and answers to them, in Chinese
        let t = "ID\t时间\t评论人\t内容\t状态\t回复\n7\t0:12\t王\t这里太亮\t未解决\t\n8\t0:12\t李\t同意\t\t7\n9\t1:02.5\t李\t好\t已解决\t\n";
        let mut s = seq();
        super::super::read(t.as_bytes(), &mut s).unwrap();
        assert_eq!(s.comments.iter().map(|c| (s.rate.to_frame(c.t), c.text.as_str(), c.resolved, c.replies.len())).collect::<Vec<_>>(), [(300, "这里太亮", false, 1), (1562, "好", true, 0)]);
        assert_eq!((s.comments[0].replies[0].author.as_str(), s.comments[0].replies[0].text.as_str()), ("李", "同意"));
        // frames; what is none
        let mut s = seq();
        super::super::read(b"Frame;Note\n77;x\n", &mut s).unwrap();
        assert_eq!(s.rate.to_frame(s.comments[0].t), 77);
        for bad in ["a,b\n1,2\n", "hello", "Comment,Author\nx,y\n"] {
            assert!(super::super::read(bad.as_bytes(), &mut seq()).is_err(), "{bad}");
        }
    }
}
