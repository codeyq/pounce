//! Twins: what a file says twice, because versions before this one read it otherwise or not at all. The rule of all of them :
//!
//! * **In memory there is one truth.** A twin is made while a file is written (`file`: a film, its journal, the library, the clipboard of the Mac) and
//!   is gone when it was read. What is joined, undone for one actor, patched or compared as values (`serde_json::to_value`) holds none.
//! * **With a twin goes what the fields that older versions read said then** (its mark). As it is read: fields that still say that are as they were
//!   written, and the twin counts; fields that say something else were changed by an older version, and what it wrote wins for what it changed, while
//!   the rest keeps its twin (`still`, `settle`).
//!
//! The twins of a film (`TWINS` names every key; `tests/twins.rs` walks them):
//! * `hdr` beside the `pipeline` of a grade or a recording, and what stands beside `decode` (`decode::beside`): 0.4.x leaves out an object of which it
//!   knows nothing that is not as by default, and with it what it did not know there.
//! * `hdrs` beside the versions of a grade, `pressed` and `flows` beside the strokes over a matte (below).
//! * `shares` of a clip in place of `shared`, where it has covers of its own behind the version that it shares: versions up to 0.19.0 make the whole grade of a clip that of the version
//!   with the next step, and whoever is covered would be seen. For them it has the same grade as its own; its mark is the hash of that grade without the covers.
//! * `now` beside `link` of an expression (`older_numbers`): 0.4.x drops `now` whenever it saves, so that a `link` without it is what 0.4.x said.
//!
//! # Lists whose elements have no id
//! Versions before 8 (0.4.x) keep a field that they do not know by the nearest thing with an id and the way from there, and name an element of a list
//! by its place (`foreign::element` of 0.4): when they select, move or take away a version, or clear the strokes of a frame, what stood at a place goes
//! to the element that stands there now. So the HDR light of versions and the pressure of strokes are written beside their list as well, at the thing
//! with an id that holds it, in the order of the list, each with what 0.4.x knows the element by: the name of a version, the mark of a stroke. That is the
//! mark of the list too: where each stood, and what it had there. 0.5.0 knows the light and the pressure, moves them with their elements, and keeps what
//! stands beside the list as it found it.
//!
//! `flow` of strokes is of 0.8.0 on. 0.7.0 and those before keep it by the place of its stroke, and no version that knows it leaves `flows` as it found it: where
//! the marks are not those of `flows`, one of them has changed the list.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::sync::Arc;

/// The keys of a file that are twins, or stand where a twin has them: no value in memory has them there.
pub const TWINS: [(&str, &str); 13] = [
    ("clip", "hdrs"),
    ("clip", "shares"),
    ("media", "hdrs"),
    ("media", "hdr"),
    ("media", "right_eye"),
    ("media", "fisheye"),
    ("media", "fisheye_fov"),
    ("media", "curve_out"),
    ("media", "processor"),
    ("grade", "hdr"),
    ("window", "pressed"),
    ("window", "flows"),
    // (no twin: what hands did to places, `went`, is kept otherwise in memory)
    ("timeline", "rel"),
];

// ------------------------------------------------------------------ where they are made, and who wrote what is read
thread_local! {
    static WRITING: Cell<u32> = const { Cell::new(0) };
    static KNOWN: Cell<bool> = const { Cell::new(false) };
}
/// Runs `f`, which writes a file that older versions may read: what it writes has its twins.
pub fn file<T>(f: impl FnOnce() -> T) -> T {
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            WRITING.set(WRITING.get() - 1)
        }
    }
    WRITING.set(WRITING.get() + 1);
    let _done = Done;
    f()
}
/// A file is being written.
pub(crate) fn in_file() -> bool {
    WRITING.get() > 0
}
/// Runs `f`, which reads a film. `known`: a version that knows what the twins say (0.5.0, or this one) wrote it last, as its note says (`older::writer`).
pub(crate) fn read<T>(known: bool, f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            KNOWN.set(self.0)
        }
    }
    let _back = Back(KNOWN.replace(known));
    f()
}

// ------------------------------------------------------------------ what counts
/// One value: whether the field that older versions read still says what was written with the twin, which counts then. (Else one of them changed it.)
pub fn still<T: PartialEq>(written: T, says: T) -> bool {
    written == says
}
/// By what an element of a list is known again.
#[derive(Copy, Clone, PartialEq, Eq)]
enum By {
    /// The name of a version: the grade in use stands before its place among the versions (choosing another one writes it there first), and one without
    /// a name is called "1" once versions are made of it, by every version.
    Name,
    /// The mark of a stroke: several may be the same, each is one of them in turn.
    Mark,
}
/// A list: what every place of it has (its name or mark, and what older versions do not know of it), as it was written and as it is read. What each
/// has; None: what it says itself. `known`: one that knows what it has wrote it last. `same`: what stands at a place and is called otherwise than what stood
/// there, which nothing is called any more, may be the same.
fn settle<V: Clone + PartialEq + Default>(was: &[Option<(String, V)>], now: &[Option<(String, V)>], by: By, known: bool, same: &dyn Fn(usize) -> bool) -> Option<Vec<Option<V>>> {
    fn key<V>(x: &Option<(String, V)>) -> Option<&str> {
        x.as_ref().map(|x| x.0.as_str())
    }
    // as it was written: each is where it was put, also what a version that knows it (0.5.0) changed of it
    if now.len() == was.len() && now.iter().map(key).eq(was.iter().map(key)) {
        return None;
    }
    // one that knows it wrote it last; or it changed it, as what is no longer at its place shows: it moved what each has with it
    let at_its_place = |(i, x): (usize, &Option<(String, V)>)| x.as_ref().is_none_or(|x| x.1 == was.get(i).and_then(|w| w.as_ref()).map(|w| w.1.clone()).unwrap_or_default());
    if known || !now.iter().enumerate().all(at_its_place) {
        return None;
    }
    // one that does not know it changed the list: each has what it had, by its name or mark
    let mut used = vec![false; was.len()];
    let unnamed = now.iter().any(|x| key(x) == Some(""));
    let mut out: Vec<Option<Option<V>>> = vec![];
    for x in now {
        let Some(k) = key(x) else {
            out.push(None);
            continue;
        };
        let find = |k: &str| was.iter().enumerate().position(|(i, w)| key(w) == Some(k) && (by == By::Name || !used[i]));
        let of = find(k).or_else(|| (by == By::Name && k == "1" && !unnamed).then(|| find("")).flatten());
        if let Some(i) = of {
            used[i] = true
        }
        out.push(Some(of.and_then(|i| was[i].as_ref()).map(|w| w.1.clone())));
    }
    // (a version that stands where one stood whose name nothing has any more was renamed there; what else is not known was made there, and has nothing)
    let names = |i: usize| was.get(i).and_then(|w| key(w)).is_some_and(|n| !was.iter().enumerate().any(|(j, w)| key(w) == Some(n) && used[j]));
    let renamed = |i: usize| now.len() == was.len() && names(i) && same(i);
    let mend = |(i, (x, o)): (usize, (&Option<(String, V)>, Option<Option<V>>))| x.as_ref().map(|x| o.flatten().unwrap_or_else(|| if renamed(i) { x.1.clone() } else { V::default() }));
    Some(now.iter().zip(out).enumerate().map(mend).collect())
}

// ------------------------------------------------------------------ the HDR light of versions
/// The HDR light of a version of a grade, by its name. (One that has none leaves it out: a null in a list is a number that was lost, `foreign::scrub`.)
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Light {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdr: Option<f32>,
}
/// Of every version, in their order.
pub type Lights = Vec<Light>;
/// Of a clip: the grade in use and the versions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipLights {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grade: Option<Light>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub versions: Lights,
}
fn light(g: &Grade) -> Light {
    Light { name: g.name.clone(), hdr: g.pipeline.hdr }
}
fn was(l: &Light) -> Option<(String, Option<f32>)> {
    Some((l.name.clone(), l.hdr))
}
fn lit<'a>(grades: impl IntoIterator<Item = Option<&'a mut Arc<Grade>>>, lights: Option<Vec<Option<Option<f32>>>>) {
    for (g, to) in grades.into_iter().zip(lights.into_iter().flatten()) {
        if let (Some(g), Some(to)) = (g, to)
            && g.pipeline.hdr != to
        {
            Arc::make_mut(g).pipeline.hdr = to
        }
    }
}
/// As a clip is written: None where none of its grades has a light, and where no file is written.
pub(crate) fn clip_out(c: &Clip) -> Option<ClipLights> {
    let any = in_file() && c.grade.iter().chain(&c.versions).any(|g| g.pipeline.hdr.is_some());
    any.then(|| ClipLights { grade: c.grade.as_deref().map(light), versions: c.versions.iter().map(|g| light(g)).collect() })
}
/// As a clip is read.
pub(crate) fn clip_back(c: &mut Clip, w: ClipLights) {
    let now = |g: &Arc<Grade>| Some((g.name.clone(), g.pipeline.hdr));
    let then_: Vec<_> = std::iter::once(w.grade.as_ref().and_then(was)).chain(w.versions.iter().map(was)).collect();
    let here: Vec<_> = std::iter::once(c.grade.as_ref().and_then(now)).chain(c.versions.iter().map(now)).collect();
    lit(std::iter::once(c.grade.as_mut()).chain(c.versions.iter_mut().map(Some)), settle(&then_, &here, By::Name, KNOWN.get(), &|_| true))
}
/// As the shared versions of a recording are written.
pub(crate) fn grades_out(grades: &[Arc<Grade>]) -> Option<Lights> {
    grades.iter().any(|g| g.pipeline.hdr.is_some()).then(|| grades.iter().map(|g| light(g)).collect())
}
pub(crate) fn grades_back(grades: &mut [Arc<Grade>], w: Lights) {
    let then_: Vec<_> = w.iter().map(was).collect();
    let here: Vec<_> = grades.iter().map(|g| Some((g.name.clone(), g.pipeline.hdr))).collect();
    lit(grades.iter_mut().map(Some), settle(&then_, &here, By::Name, KNOWN.get(), &|_| true))
}

// ------------------------------------------------------------------ covers behind a shared version
/// The version of its source that a clip shares, and what its grade was without the covers of the clip when that was written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shares {
    pub version: String,
    pub of: String,
}
/// What a clip is graded with besides its covers, whatever its nodes are numbered.
fn look_of(c: &Clip) -> String {
    // (the same when it is written and when it was read)
    let was = WRITING.replace(0);
    let text = c.grade.as_ref().map(|g| serde_json::to_string(&*crate::edit::of_source(c, g, "")).unwrap_or_default()).unwrap_or_default();
    WRITING.set(was);
    format!("{:016x}", pn_base::hash64(text.as_bytes(), 0))
}
/// As a clip is written.
pub(crate) fn shares_out(c: &Clip) -> Option<Shares> {
    let covered = in_file() && !c.shared.is_empty() && c.grade.iter().flat_map(|g| &g.nodes).any(crate::edit::is_cover);
    covered.then(|| Shares { version: c.shared.clone(), of: look_of(c) })
}
/// As it is read: a version before has given it another grade, or another version, or nothing has changed.
pub(crate) fn shares_back(c: &mut Clip, x: Shares) {
    if c.shared.is_empty() && look_of(c) == x.of {
        c.shared = x.version
    }
}

// ------------------------------------------------------------------ the pressure of strokes
/// Of a stroke over a matte: its mark (16 hexadecimal digits of what versions before 8 keep of it), how hard each point was pressed, where it stopped.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pressed {
    pub mark: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub press: Vec<f32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kept: String,
}
/// The mark of a stroke: of everything that versions before 8 keep of it.
pub fn mark(s: &MaskStroke) -> String {
    let mut b: Vec<u8> = Vec::with_capacity(48 + s.points.len() * 8);
    b.push(s.erase as u8);
    for x in [s.radius, s.soft] {
        b.extend(x.to_bits().to_le_bytes())
    }
    for x in [s.frame, s.first, s.last] {
        b.extend(x.to_le_bytes())
    }
    b.extend(s.media.to_le_bytes());
    for p in &s.points {
        b.extend(p[0].to_bits().to_le_bytes());
        b.extend(p[1].to_bits().to_le_bytes());
    }
    format!("{:016x}", pn_base::hash64(&b, 0x5e))
}
/// As a window is written: empty where no stroke has a pressure or an end, and where no file is written.
pub(crate) fn paint_out(paint: &[Arc<MaskStroke>]) -> Vec<Pressed> {
    if !in_file() || paint.iter().all(|s| s.press.is_empty() && s.kept.is_empty()) {
        return vec![];
    }
    paint.iter().map(|s| Pressed { mark: mark(s), press: s.press.clone(), kept: s.kept.clone() }).collect()
}
pub(crate) fn paint_back(paint: &mut [Arc<MaskStroke>], w: Vec<Pressed>) {
    if w.is_empty() {
        return;
    }
    let then_: Vec<_> = w.into_iter().map(|x| Some((x.mark, (x.press, x.kept)))).collect();
    let here: Vec<_> = paint.iter().map(|s| Some((mark(s), (s.press.clone(), s.kept.clone())))).collect();
    for (s, to) in paint.iter_mut().zip(settle(&then_, &here, By::Mark, KNOWN.get(), &|_| false).into_iter().flatten()) {
        if let Some((press, kept)) = to.filter(|t| (&t.0, &t.1) != (&s.press, &s.kept)) {
            let s = Arc::make_mut(s);
            (s.press, s.kept) = (press, kept)
        }
    }
}

// ------------------------------------------------------------------ the flow of strokes
/// Of a stroke over a matte: its mark, how many points it has (a photo that an older version turns takes its strokes along: they have other marks then, at
/// their places), how much of it there is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flow {
    pub mark: String,
    pub points: usize,
    #[serde(skip_serializing_if = "is_one")]
    pub flow: f32,
}
impl Default for Flow {
    fn default() -> Self {
        Flow { mark: String::new(), points: 0, flow: 1.0 }
    }
}
fn is_one(v: &f32) -> bool {
    *v == 1.0
}
/// As a window is written: empty where every stroke is there as a whole, and where no file is written.
pub(crate) fn flows_out(paint: &[Arc<MaskStroke>]) -> Vec<Flow> {
    if !in_file() || paint.iter().all(|s| s.flow == 1.0) {
        return vec![];
    }
    paint.iter().map(|s| Flow { mark: mark(s), points: s.points.len(), flow: s.flow }).collect()
}
pub(crate) fn flows_back(paint: &mut [Arc<MaskStroke>], w: Vec<Flow>) {
    if w.is_empty() {
        return;
    }
    let part = |f: f32| Some(f).filter(|f| *f != 1.0);
    let then_: Vec<_> = w.iter().map(|x| Some((x.mark.clone(), part(x.flow)))).collect();
    let here: Vec<_> = paint.iter().map(|s| Some((mark(s), part(s.flow)))).collect();
    let points: Vec<usize> = paint.iter().map(|s| s.points.len()).collect();
    for (s, to) in paint.iter_mut().zip(settle(&then_, &here, By::Mark, false, &|i| w[i].points == points[i]).into_iter().flatten()) {
        let to = to.flatten().unwrap_or(1.0);
        if s.flow != to {
            Arc::make_mut(s).flow = to
        }
    }
}
/// A window as it is written, with what stands beside it.
#[derive(Serialize)]
pub(crate) struct WithFlows<W: Serialize> {
    #[serde(flatten)]
    pub window: W,
    pub flows: Vec<Flow>,
}

#[cfg(test)]
mod tests {
    use super::*;
    type L = Vec<Option<(String, f32)>>;
    /// "A1.5 B C.25, -": names with their lights (0: none), a place without anything.
    fn l(s: &str) -> L {
        s.split_whitespace().map(|x| (x != "-").then(|| x.split_once('=').map_or((x.replace('_', ""), 0.0), |(n, v)| (n.replace('_', ""), v.parse().unwrap())))).collect()
    }
    fn got(was: &str, now: &str, known: bool, by: By) -> L {
        let (was, now) = (l(was), l(now));
        let to = settle(&was, &now, by, known, &|_| by == By::Name);
        now.iter().enumerate().map(|(i, x)| x.as_ref().map(|x| (x.0.clone(), to.as_ref().map_or(x.1, |t| t[i].unwrap_or(-1.0))))).collect()
    }
    /// A list of versions (the first place is the grade in use) that an older version wrote: what each has then.
    #[test]
    fn what_an_older_version_changed_wins_and_the_rest_keeps_its_twin() {
        let bad: Vec<String> = [
            // nobody changed it; one that knows the light (0.5.0) changed it, where every version stands where it stood
            ("A=1.5 A=1.5 B", "A=1.5 A=1.5 B", "A=1.5 A=1.5 B"),
            ("A=1.5 A=1.5 B", "A=.8 A=1.5 B=.2", "A=.8 A=1.5 B=.2"),
            // one that does not know it (0.4.x) chose B, turned them round, took one away: the light stayed at its place
            ("A=1.5 A=1.5 B", "B=1.5 A=1.5 B", "B A=1.5 B"),
            ("A=1.5 A=1.5 B C=.25", "A=1.5 C=1.5 B A=.25", "A=1.5 C=.25 B A=1.5"),
            ("B B A=1.5", "A A", "A=1.5 A=1.5"),
            // the same by one that knows it: each took its light along, and what it changed of one is so
            ("A=1.5 A=1.5 B", "B A=1.5 B", "B A=1.5 B"),
            ("A=1.5 A=1.5 B", "B A B", "B A B"),
            ("B B A=1.5", "A=.8 B A=.8", "A=.8 B A=.8"),
            ("B A=1.5 B=.5 C", "B=.5 B=.5 C=.5", "B=.5 B=.5 C=.5"),
            // renamed, by either
            ("A=1.5 A=1.5 B", "N=1.5 N=1.5 B", "N=1.5 N=1.5 B"),
            // 0.4.x made a version: of a grade without a name ("_"), and of one with a name. The new one has none of another's
            ("_=1.5", "Look=1.5 1 Look", "Look 1=1.5 Look"),
            ("A=1.5 A=1.5", "N=1.5 A=1.5 N", "N A=1.5 N"),
            // the grade went, and another came
            ("A=1.5 A=1.5 B", "- A=1.5 B", "- A=1.5 B"),
        ]
        .into_iter()
        .filter(|(was, now, want)| got(was, now, false, By::Name) != l(want))
        .map(|(was, now, want)| format!("{was} → {now}: {:?}, not {want}", got(was, now, false, By::Name)))
        .collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        // what cannot be told from the list is told by the note of who wrote the film last: 0.5.0 took the light of A away, and B out of the list
        assert_eq!(got("A=1.5 B A=1.5", "A=1.5 A", false, By::Name), l("A=1.5 A=1.5"), "without a note: as 0.4.x leaves it when it takes B away");
        assert_eq!(got("A=1.5 B A=1.5", "A=1.5 A", true, By::Name), l("A=1.5 A"));
    }
    /// Strokes of 0.8.0 that a version which does not know their flow changed: by their marks, and at their places where a photo was turned.
    #[test]
    fn strokes_keep_their_flow() {
        let stroke = |x: f32, n: usize, flow: f32| Arc::new(MaskStroke { points: vec![[x, 0.5]; n], flow, ..Default::default() });
        // (what stands at a place keeps the flow that stood there, as older versions leave it)
        let older = |was: &[(f32, usize, f32)], now: &[(f32, usize)]| -> Vec<f32> {
            let was: Vec<_> = was.iter().map(|s| stroke(s.0, s.1, s.2)).collect();
            let mut now: Vec<_> = now.iter().enumerate().map(|(i, s)| stroke(s.0, s.1, was.get(i).map_or(1.0, |w| w.flow))).collect();
            for known in [false, true] {
                read(known, || flows_back(&mut now, file(|| flows_out(&was))))
            }
            now.iter().map(|s| s.flow).collect()
        };
        let was = [(0.1, 2, 0.3), (0.2, 3, 0.6), (0.3, 2, 1.0), (0.4, 4, 0.45)];
        assert_eq!(older(&was, &[(0.1, 2), (0.2, 3), (0.3, 2), (0.4, 4)]), [0.3, 0.6, 1.0, 0.45], "nothing was changed");
        assert_eq!(older(&was, &[(0.1, 2), (0.2, 3), (0.3, 2), (0.4, 4), (0.9, 2)]), [0.3, 0.6, 1.0, 0.45, 1.0], "one was added");
        assert_eq!(older(&was, &[(0.2, 3), (0.4, 4)]), [0.6, 0.45], "some were taken away");
        assert_eq!(older(&was, &[(0.2, 3), (0.3, 2), (0.4, 4), (0.9, 2)]), [0.6, 1.0, 0.45, 1.0], "one was taken away, and one added");
        assert_eq!(older(&was, &[(0.5, 2), (0.6, 3), (0.7, 2), (0.8, 4)]), [0.3, 0.6, 1.0, 0.45], "the photo was turned");
        assert_eq!(older(&was, &[(0.5, 2), (0.2, 3), (0.7, 2), (0.4, 4)]), [0.3, 0.6, 1.0, 0.45], "one photo of a group was turned");
        assert_eq!(older(&was, &[(0.1, 2), (0.2, 3), (0.3, 2), (0.9, 7)]), [0.3, 0.6, 1.0, 1.0], "the last one is another");
        // whole strokes say nothing, and nothing is said but in a file
        let one = [stroke(0.1, 1, 1.0)];
        assert!(file(|| flows_out(&one)).is_empty() && flows_out(&[stroke(0.1, 1, 0.5)]).is_empty());
    }
    /// Strokes by their marks: the same mark several times is each of them in turn; one that 0.5.0 added keeps its pressure, also one that another has.
    #[test]
    fn strokes_keep_their_pressure() {
        let bad: Vec<String> = [
            ("a=.2 b=.6 c=1", "b=.2 c=.6", "b=.6 c=1"),
            ("a=.2 b=.6", "a=.2 b=.6 n", "a=.2 b=.6 n"),
            ("a=.2 a=.6 b", "a=.2 b=.6 a", "a=.2 b a=.6"),
            ("a=.2 b=.6", "b=.2 n=.6", "b=.6 n"),
            // 0.5.0
            ("a=.3", "a=.3 n=.3", "a=.3 n=.3"),
            ("a=.3 b=.5", "b=.5 n=.3", "b=.5 n=.3"),
        ]
        .into_iter()
        .filter(|(was, now, want)| got(was, now, false, By::Mark) != l(want))
        .map(|(was, now, want)| format!("{was} → {now}: {:?}, not {want}", got(was, now, false, By::Mark)))
        .collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        // all of them pressed the same: 0.5.0 took the first one away and added one, or 0.4.x did
        assert_eq!(got("a=.3 b=.3", "b=.3 n=.3", true, By::Mark), l("b=.3 n=.3"));
        assert_eq!(got("a=.3 b=.3", "b=.3 n=.3", false, By::Mark), l("b=.3 n"));
    }
}
