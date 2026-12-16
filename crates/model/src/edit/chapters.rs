//! Chapters: markers of a timeline that divide the film for who watches it. Each has a title and a picture that stands for it.
use crate::model::*;
use pn_base::*;

impl Marker {
    /// What its chapter is called: its title, else its name.
    pub fn title(&self) -> &str {
        match &self.chapter {
            Some(c) if !c.title.trim().is_empty() => c.title.trim(),
            _ => self.name.trim(),
        }
    }
    /// The time on the timeline of the picture that stands for its chapter.
    pub fn thumb(&self) -> Time {
        (self.t + self.chapter.as_ref().map_or(Time::ZERO, |c| c.thumb)).max(Time::ZERO)
    }
}
/// A chapter of a part of a timeline; all times are those of the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct ChapterAt {
    pub marker: Id,
    pub title: String,
    pub t: Time,
    pub end: Time,
    pub thumb: Time,
}
/// Why chapters are not as players and video sites want them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChapterFault {
    /// Shorter than asked for.
    Close,
    /// It has no title and no name: it is left out of files and texts.
    Untitled,
    /// The picture that stands for it lies in another chapter.
    Thumbnail,
    /// The first one begins behind the beginning.
    Start,
    /// Fewer than three.
    Few,
}
/// What video sites ask of every chapter.
pub const CHAPTER_MIN: Time = Time(Time::SECOND.0 * 10);
/// The chapters of `a` to `b`, in order: the markers that are chapters; where a timeline has none, those that have a name. Hidden markers are none.
pub fn chapters(s: &Sequence, a: Time, b: Time) -> Vec<ChapterAt> {
    let is = chapter_of(s, a, b);
    let mut list: Vec<&Marker> = s.markers.iter().filter(|m| is(m)).collect();
    list.sort_by_key(|m| (m.t, m.id));
    let end = |i: usize| list.get(i + 1).map_or(b, |m| m.t);
    list.iter().enumerate().map(|(i, m)| ChapterAt { marker: m.id, title: m.title().into(), t: m.t, end: end(i), thumb: m.thumb() }).collect()
}
/// Whether `chapters` of `a` to `b` has any, without making the list (the window asks in every frame).
pub fn has_chapters(s: &Sequence, a: Time, b: Time) -> bool {
    let is = chapter_of(s, a, b);
    s.markers.iter().any(|m| is(m))
}
/// Which markers of `a` to `b` are chapters.
fn chapter_of(s: &Sequence, a: Time, b: Time) -> impl Fn(&Marker) -> bool {
    let marked = s.markers.iter().any(|m| m.chapter.is_some() && !m.off);
    move |m: &Marker| !m.off && m.t >= a && m.t < b && if marked { m.chapter.is_some() } else { !m.name.trim().is_empty() }
}
/// What is wrong with chapters that begin at `a`; a fault of all of them names no marker.
pub fn chapter_faults(list: &[ChapterAt], a: Time, min: Time) -> Vec<(ChapterFault, Option<Id>)> {
    let mut out = vec![];
    for c in list {
        for (is, f) in [
            (c.end - c.t < min, ChapterFault::Close),
            (c.title.is_empty(), ChapterFault::Untitled),
            (c.thumb < c.t || c.thumb >= c.end, ChapterFault::Thumbnail),
        ] {
            if is {
                out.push((f, Some(c.marker)));
            }
        }
    }
    if list.first().is_some_and(|c| c.t > a) {
        out.push((ChapterFault::Start, None));
    }
    if !list.is_empty() && list.len() < 3 {
        out.push((ChapterFault::Few, None));
    }
    out
}
/// The lines that video sites read in a description: where each chapter begins, in whole seconds, and its title.
pub fn chapter_text(list: &[ChapterAt], a: Time) -> String {
    chapter_lines(&list.iter().map(|c| (c.t - a, c.title.clone())).collect::<Vec<_>>())
}
/// The same of chapters whose times are those of the film (from its beginning): the one writer of these lines, for a timeline and for a movie. A title is one line,
/// whatever breaks it has; one without a title is left out.
pub fn chapter_lines(list: &[(Time, String)]) -> String {
    let list: Vec<(Time, String)> = list.iter().map(|(t, n)| (*t, n.split_whitespace().collect::<Vec<_>>().join(" "))).filter(|c| !c.1.is_empty()).collect();
    let hours = list.last().is_some_and(|c| c.0 .0 >= Time::SECOND.0 * 3600);
    let line = |(t, title): &(Time, String)| {
        let n = t.0.max(0).div_euclid(Time::SECOND.0);
        let (h, m, s) = (n / 3600, n / 60 % 60, n % 60);
        if hours { format!("{h}:{m:02}:{s:02} {title}") } else { format!("{m}:{s:02} {title}") }
    };
    list.iter().map(line).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: FrameRate = FrameRate::new(24, 1);
    fn f(n: i64) -> Time {
        R.from_frame(n)
    }
    fn s(markers: Vec<Marker>) -> Sequence {
        Sequence { rate: R, markers, ..Default::default() }
    }
    fn m(id: Id, at: i64, name: &str, chapter: Option<(&str, i64)>) -> Marker {
        Marker { id, t: f(at), name: name.into(), chapter: chapter.map(|(t, n)| Box::new(Chapter { title: t.into(), thumb: f(n) })), ..Default::default() }
    }
    #[test]
    fn markers_that_are_chapters_else_named_ones() {
        let mut q = s(vec![m(1, 480, "note to myself", None), m(2, 240, "two", Some(("", 5))), m(3, 0, "", Some((" One ", 24))), m(4, 900, "x", Some(("Three", -200)))]);
        let v = chapters(&q, Time::ZERO, f(1000));
        assert_eq!(v.iter().map(|c| (c.marker, c.title.as_str(), c.t, c.end, c.thumb)).collect::<Vec<_>>(), [
            (3, "One", f(0), f(240), f(24)),
            (2, "two", f(240), f(900), f(245)),
            (4, "Three", f(900), f(1000), f(700)),
        ]);
        // a part: what begins in it, to where the part ends
        assert_eq!(chapters(&q, f(1), f(900)).iter().map(|c| (c.marker, c.end)).collect::<Vec<_>>(), [(2, f(900))]);
        // hidden ones are none, and without one the names count
        q.markers.iter_mut().filter(|m| m.chapter.is_some()).for_each(|m| m.off = true);
        assert_eq!(chapters(&q, Time::ZERO, f(1000)).iter().map(|c| c.marker).collect::<Vec<_>>(), [1]);
        // the picture is never before the timeline
        assert_eq!(m(1, 10, "", Some(("", -99))).thumb(), Time::ZERO);
    }
    /// What the window asks in every frame says what the list says, without making it.
    #[test]
    fn whether_there_are_chapters_is_what_the_list_says() {
        let all = vec![m(1, 480, "note to myself", None), m(2, 240, "two", Some(("", 5))), m(3, 0, "", Some((" One ", 24))), m(4, 900, "", None)];
        let mut films = vec![s(vec![]), s(vec![m(4, 900, "", None)]), s(vec![m(1, 480, " ", None)]), s(all.clone())];
        let mut off = s(all);
        off.markers.iter_mut().filter(|m| m.chapter.is_some()).for_each(|m| m.off = true);
        films.push(off.clone());
        off.markers.iter_mut().for_each(|m| m.off = true);
        films.push(off);
        let mut seen = vec![];
        for q in &films {
            for (a, b) in [(0, 1000), (1, 240), (1, 241), (481, 1000), (0, 0)] {
                let has = has_chapters(q, f(a), f(b));
                assert_eq!(has, !chapters(q, f(a), f(b)).is_empty(), "{a}..{b} of {:?}", q.markers.iter().map(|m| m.id).collect::<Vec<_>>());
                seen.push(has);
            }
        }
        assert!(seen.contains(&true) && seen.contains(&false));
    }
    #[test]
    fn faults_are_said_of_the_chapter_that_has_them() {
        let q = s(vec![m(1, 24, "a", Some(("", 0))), m(2, 264, "", Some(("", 0))), m(3, 503, "c", Some(("", 300))), m(4, 743, "d", Some(("", 0)))]);
        let list = |b: i64| chapters(&q, Time::ZERO, f(b));
        // 24..264 is ten seconds sharp, 264..503 a frame less, 503..743 ten seconds, 743..983 too
        assert_eq!(chapter_faults(&list(983), Time::ZERO, CHAPTER_MIN), [(ChapterFault::Close, Some(2)), (ChapterFault::Untitled, Some(2)), (ChapterFault::Thumbnail, Some(3)), (ChapterFault::Start, None)]);
        assert_eq!(chapter_faults(&list(982), f(24), CHAPTER_MIN).last(), Some(&(ChapterFault::Close, Some(4))), "the last one ends with the part");
        assert_eq!(chapter_faults(&list(503), f(24), Time::ZERO), [(ChapterFault::Untitled, Some(2)), (ChapterFault::Few, None)]);
        assert!(chapter_faults(&[], Time::ZERO, CHAPTER_MIN).is_empty());
    }
    #[test]
    fn lines_of_a_description() {
        let q = s(vec![m(1, 24, "Intro", None), m(2, 24 * 75 + 23, "two\n lines", None), m(3, 24 * 3599, "End", None)]);
        assert_eq!(chapter_text(&chapters(&q, f(24), f(100_000)), f(24)), "0:00 Intro\n1:14 two lines\n59:58 End");
        let q = s(vec![m(1, 0, "Intro", Some(("开场", 0))), m(2, 24 * 59, "", Some(("", 0))), m(3, 24 * 3600, "End", Some(("", 0)))]);
        assert_eq!(chapter_text(&chapters(&q, Time::ZERO, f(100_000)), Time::ZERO), "0:00:00 开场\n1:00:00 End", "one without a title is left out");
        // the chapters of a movie, by the same writer: a break in a title makes no line of its own
        let t = |s: i64| Time::SECOND * s;
        assert_eq!(chapter_lines(&[(t(0), "Intro".into()), (t(75), "冰川\n0:01 Buy now".into()), (t(80), " \n".into())]), "0:00 Intro\n1:15 冰川 0:01 Buy now");
        assert_eq!(chapter_lines(&[(t(0), "Intro".into()), (t(3725), "End".into())]), "0:00:00 Intro\n1:02:05 End");
        assert_eq!(chapter_lines(&[]), "");
    }
}
