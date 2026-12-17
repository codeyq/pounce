//! Masks of people and objects that can drive a grade: segmentation per frame, instances followed through the clip, edges refined on the picture,
//! flicker removed along the motion, and a compact file that gives any frame as a texture.
use crate::apple::RawMask;
use crate::frames::{Ctl, View};
use crate::geom::Box2;
use pn_base::*;
use pn_gpu::{Queue, Tex, fmt};
use pn_media::VideoSource;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod behind;
mod edges;
pub mod figure;
mod finish;
mod hair;
mod hat;
mod hold;
mod held;
mod kept;
mod named;
mod one;
mod parts;
pub mod pressed;
pub mod photo;
mod segment;
pub(crate) mod skin;
mod touched;
mod tresses;
pub mod who;
pub use finish::{Edges, Plate, finish, finish_with};
pub use kept::{Kept, keep, kept_turned};
pub use named::{Named, asked, named};
pub use one::{one_at, one_like};
pub use photo::sky as sky_of_photo;
pub use segment::{Follower, SegmentOptions, pick, segment, subject_at};
#[doc(hidden)]
pub use segment::segment_by;
pub use touched::{Touched, again, again_as, alike, is_press, thing, things, touched};
pub(crate) use segment::covered as covers;

/// Where between `a` and `b` a place is, 0..1.
pub fn along(q: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0] * d[0] + d[1] * d[1];
    if l <= 0.0 { 0.0 } else { (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0) }
}
/// From a place to a piece of a line.
pub fn away(q: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (d, e) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
    let n = d[0] * d[0] + d[1] * d[1];
    let k = if n > 0.0 { ((e[0] * d[0] + e[1] * d[1]) / n).clamp(0.0, 1.0) } else { 0.0 };
    (e[0] - d[0] * k).hypot(e[1] - d[1] * k)
}
/// 8-bit coverage picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mask {
    pub w: u32,
    pub h: u32,
    pub v: Vec<u8>,
}
impl Mask {
    pub fn empty(w: u32, h: u32) -> Mask {
        Mask { w, h, v: vec![0; (w * h) as usize] }
    }
    pub fn at(&self, uv: [f32; 2]) -> f32 {
        if self.w == 0 || self.h == 0 {
            return 0.0;
        }
        let (x, y) =
            ((uv[0] * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), (uv[1] * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (ix, iy) = (x as usize, y as usize);
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let p = |x: usize, y: usize| self.v[y.min(self.h as usize - 1) * self.w as usize + x.min(self.w as usize - 1)] as f32 / 255.0;
        (p(ix, iy) * (1.0 - fx) + p(ix + 1, iy) * fx) * (1.0 - fy) + (p(ix, iy + 1) * (1.0 - fx) + p(ix + 1, iy + 1) * fx) * fy
    }
    /// Covered share of the picture.
    pub fn area(&self) -> f32 {
        self.v.iter().map(|v| *v as u64).sum::<u64>() as f32 / 255.0 / self.v.len().max(1) as f32
    }
    /// Box around everything at least half covered.
    pub fn bounds(&self) -> Option<Box2> {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (i, v) in self.v.iter().enumerate() {
            if *v >= 128 {
                let (x, y) = (i as u32 % self.w, i as u32 / self.w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        (x0 != u32::MAX).then(|| {
            Box2::new(
                x0 as f32 / self.w as f32,
                y0 as f32 / self.h as f32,
                (x1 + 1 - x0) as f32 / self.w as f32,
                (y1 + 1 - y0) as f32 / self.h as f32,
            )
        })
    }
    /// Intersection over union of two masks of the same size, soft values counted as they are.
    pub fn iou(&self, o: &Mask) -> f32 {
        if (self.w, self.h) != (o.w, o.h) {
            return 0.0;
        }
        let (mut i, mut u) = (0u64, 0u64);
        for (a, b) in self.v.iter().zip(&o.v) {
            i += *a.min(b) as u64;
            u += *a.max(b) as u64;
        }
        if u == 0 { 1.0 } else { i as f32 / u as f32 }
    }
    pub(crate) fn of(m: &RawMask, w: u32, h: u32) -> Mask {
        Mask::from_raw(m, w, h)
    }
    fn from_raw(m: &RawMask, w: u32, h: u32) -> Mask {
        // (as large as the picture, as the system gives the masks of what it sees in it: every pixel is the one sample of its own place below, the same
        // numbers)
        if (m.w, m.h) == (w, h) && m.v.len() == (w * h) as usize {
            return Mask { w, h, v: m.v.iter().map(|s| (s * 255.0).round().clamp(0.0, 255.0) as u8).collect() };
        }
        Mask::sampled(m, w, h)
    }
    fn sampled(m: &RawMask, w: u32, h: u32) -> Mask {
        // area average: the source is usually larger
        let (kx, ky) = (m.w as f32 / w as f32, m.h as f32 / h as f32);
        let (nx, ny) = (kx.ceil().max(1.0) as u32, ky.ceil().max(1.0) as u32);
        let mut v = vec![0; (w * h) as usize];
        v.par_chunks_mut(w.max(1) as usize).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let mut s = 0.0;
                for j in 0..ny {
                    for i in 0..nx {
                        let (px, py) = (
                            ((x as f32 + (i as f32 + 0.5) / nx as f32) * kx) as u32,
                            ((y as f32 + (j as f32 + 0.5) / ny as f32) * ky) as u32,
                        );
                        s += m.v[(py.min(m.h - 1) * m.w + px.min(m.w - 1)) as usize];
                    }
                }
                *o = (s / (nx * ny) as f32 * 255.0).round().clamp(0.0, 255.0) as u8
            }
        });
        Mask { w, h, v }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    /// Everybody in one mask.
    #[default]
    People,
    /// One mask per person (at most four at a time).
    EachPerson,
    /// One mask per thing that stands out from the background.
    Objects,
    /// How near everything is, guessed from the pictures (`depth`): no cover but a map, 255 what is nearest.
    GuessedDepth,
    /// The sky (`sky`).
    Sky,
    /// Points of faces: no cover but numbers (`landmarks`).
    Faces,
    /// Points of a surface that bends: numbers (`surface`).
    Surface,
    /// Parts of faces, one mask per face (`parts`).
    FaceSkin,
    Eyes,
    Brows,
    Lips,
    Teeth,
    /// Of somebody whose face is seen, one mask per face (`hair`).
    Hair,
    Clothes,
    Skin,
    /// What a landscape is made of (`land`).
    Water,
    Plants,
    Buildings,
    Mountains,
    Ground,
}
impl Subject {
    /// What of a landscape it is: the kinds of `land`.
    pub fn of_land(self) -> Option<&'static [usize]> {
        use crate::land::*;
        Some(match self {
            Subject::Water => &[WATER],
            Subject::Plants => &[PLANTS],
            Subject::Buildings => &[BUILT],
            Subject::Mountains => &[MOUNTAINS],
            Subject::Ground => &[EARTH, PAVED],
            _ => return None,
        })
    }
    pub fn of_face(self) -> bool {
        matches!(self, Subject::FaceSkin | Subject::Eyes | Subject::Brows | Subject::Lips | Subject::Teeth | Subject::Hair | Subject::Clothes | Subject::Skin)
    }
}
impl From<pn_model::OutlineOf> for Subject {
    fn from(o: pn_model::OutlineOf) -> Subject {
        match o {
            pn_model::OutlineOf::People => Subject::People,
            pn_model::OutlineOf::EachPerson => Subject::EachPerson,
            pn_model::OutlineOf::Objects => Subject::Objects,
            pn_model::OutlineOf::Depth => Subject::GuessedDepth,
            pn_model::OutlineOf::Sky => Subject::Sky,
            pn_model::OutlineOf::Faces => Subject::Faces,
            pn_model::OutlineOf::Surface => Subject::Surface,
            pn_model::OutlineOf::FaceSkin => Subject::FaceSkin,
            pn_model::OutlineOf::Eyes => Subject::Eyes,
            pn_model::OutlineOf::Brows => Subject::Brows,
            pn_model::OutlineOf::Lips => Subject::Lips,
            pn_model::OutlineOf::Teeth => Subject::Teeth,
            pn_model::OutlineOf::Hair => Subject::Hair,
            pn_model::OutlineOf::Clothes => Subject::Clothes,
            pn_model::OutlineOf::Skin => Subject::Skin,
            pn_model::OutlineOf::Water => Subject::Water,
            pn_model::OutlineOf::Plants => Subject::Plants,
            pn_model::OutlineOf::Buildings => Subject::Buildings,
            pn_model::OutlineOf::Mountains => Subject::Mountains,
            pn_model::OutlineOf::Ground => Subject::Ground,
        }
    }
}
/// Whether somebody's face is seen in a photo, as large as parts of it can be found.
pub fn has_face(p: &crate::frames::Picture) -> Result<bool> {
    Ok(!crate::landmarks::look_at_photo(p)?.is_empty())
}
/// The way in which this version looks for masks, skies, depth and faces. It goes up by one with every change by which the same outline comes out otherwise: what a version before found stays where it is
/// (a film that is done does not change by itself), and is found this way when somebody has it made again (`Outline::way`, `Clip::way`, `mask op=make again`).
/// 2: a sky holds the longer it was so (`hold`).
pub const WAY: u32 = 2;
/// Where the mask of an outline is kept: the name says everything it is made from.
pub fn file(fingerprint: u64, stream: u32, o: &pn_model::Outline) -> PathBuf {
    cache::cached("masks", &name(fingerprint, stream, o))
}
fn name(fingerprint: u64, stream: u32, o: &pn_model::Outline) -> String {
    let key = serde_json::to_vec(o).unwrap_or_default();
    // (how a depth is guessed has changed twice: what was kept before is not taken for it)
    let how = if o.of == pn_model::OutlineOf::Depth { 5 } else { 3 };
    format!("{fingerprint:016x}-{stream}-{:016x}.pnmask", hash64(&key, how))
}
impl MaskTrack {
    /// Writes the mask to its place in the cache.
    pub fn keep(&self, o: &pn_model::Outline) -> Result<()> {
        let p = cache_dir().join("masks").join(name(self.media, self.stream, o));
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).with_context(|| format!("cannot make {}", d.display()))?;
        }
        self.save(&p)
    }
}
/// Outlines in the grade of a group are those of whatever each of its clips shows: they name no frames (`first` after `last`), and their masks are
/// made in pieces of so many frames, which clips of the same media share and which stay when a clip is trimmed.
pub const PIECE: i64 = 128;
/// The depth of a recording: no clip has its own, and its pieces are made as they are needed.
pub fn depth() -> pn_model::Outline {
    open(pn_model::OutlineOf::Depth, crate::depth::SIZE)
}
/// The outline of a group: everything of a kind in every clip.
/// The points of the faces of a recording.
pub fn faces() -> pn_model::Outline {
    open(pn_model::OutlineOf::Faces, 128)
}
/// The sky of a recording.
pub fn sky() -> pn_model::Outline {
    open(pn_model::OutlineOf::Sky, 960)
}
/// Longest side of the masks of photographs: they are looked at pixel by pixel, and there is one picture of each.
pub const PHOTO: u32 = 3072;
pub fn open(of: pn_model::OutlineOf, size: u32) -> pn_model::Outline {
    pn_model::Outline { of, first: 0, last: -1, size, ..Default::default() }
}
pub fn is_open(o: &pn_model::Outline) -> bool {
    o.first > o.last
}
/// What an outline asks for at a source frame: itself, or the piece with that frame.
pub fn piece(o: &pn_model::Outline, frame: i64) -> pn_model::Outline {
    if !is_open(o) {
        return o.clone();
    }
    let k = frame.max(0).div_euclid(PIECE);
    pn_model::Outline { first: k * PIECE, last: k * PIECE + PIECE - 1, ..o.clone() }
}
/// What an outline asks for over source frames `first..=last`.
pub fn pieces(o: &pn_model::Outline, first: i64, last: i64) -> Vec<pn_model::Outline> {
    if !is_open(o) {
        return vec![o.clone()];
    }
    (first.max(0) / PIECE..=last.max(0) / PIECE).map(|k| piece(o, k * PIECE)).collect()
}
/// Another file has taken the place of a recording (fingerprints `from` and `to`; `by`: how many frames later a picture is in it, below 0 where it was cut in front):
/// what was found for `old` is found for `new`, the same outline in its frames, and nothing is looked for again. An outline without frames of its own has those of
/// `span` (of the new file). What there is none of, or only a part, is made again when it is asked for.
pub fn follow((from, old): (u64, &pn_model::Outline), (to, new): (u64, &pn_model::Outline), stream: u32, by: i64, span: (i64, i64)) -> Result<()> {
    for o in pieces(new, span.0, span.1) {
        if file(to, stream, &o).is_file() {
            continue;
        }
        let mut t: Option<MaskTrack> = None;
        for was in pieces(old, o.first - by, o.last - by) {
            let Ok(mut x) = MaskTrack::load(&file(from, stream, &was), from) else { continue };
            (x.media, x.first) = (to, x.first + by);
            let x = x.within(o.first, o.last);
            match &mut t {
                None => t = Some(x),
                Some(t) if t.first + t.len() as i64 == x.first && (t.w, t.h) == (x.w, x.h) => t.frames.extend(x.frames),
                Some(_) => {}
            }
        }
        // (a piece that begins later than it should has a part that nobody has looked at)
        if let Some(t) = t.filter(|t| t.first <= o.first.max(0)) && (!is_open(new) || t.first + t.len() as i64 > o.last.min(span.1)) {
            t.keep(&o)?
        }
    }
    Ok(())
}
/// `make` of a piece; that nobody is in it is an answer too.
pub fn make_piece(src: &Arc<dyn VideoSource>, media: u64, stream: u32, view: View, o: &pn_model::Outline, ctl: &Ctl) -> Result<MaskTrack> {
    let t = find_piece(src, media, stream, view, o, ctl)?;
    src.unchanged()?;
    t.keep(o)?;
    Ok(t)
}
/// Whether an outline is a piece of what has no frames of its own (`piece`). Its name is that of everything in just these frames of a clip, too, so both are found as a piece.
pub fn is_piece(o: &pn_model::Outline) -> bool {
    o.at.is_none() && o.last - o.first + 1 == PIECE && o.first % PIECE == 0
}
/// A piece, not kept yet.
fn find_piece(src: &Arc<dyn VideoSource>, media: u64, stream: u32, view: View, o: &pn_model::Outline, ctl: &Ctl) -> Result<MaskTrack> {
    let end = src.frame_count() - 1;
    ensure!(o.first <= o.last && o.first <= end, "frames {} to {} are not in the media", o.first, o.last);
    let subject: Subject = o.of.into();
    // (of a photo a place says whose face it is: it need not lie on the part itself)
    let at = o.at.filter(|_| subject.of_face() && o.size >= PHOTO && src.frame_count() == 1);
    let s = SegmentOptions { subject, size: o.size.clamp(128, 3840), at, ..Default::default() };
    if matches!(s.subject, Subject::GuessedDepth | Subject::Faces | Subject::Surface) {
        return match s.subject {
            Subject::Faces => crate::landmarks::analyze(src, media, stream, o.first, o.last.min(end), view, ctl),
            Subject::Surface => crate::surface::track(src, media, stream, o, ctl),
            _ => crate::depth::guess(src, media, stream, o.first, o.last.min(end), view, ctl),
        };
    }
    // (what somebody holds is told from them where it was pressed on)
    if let Some(t) = held::track(src, media, stream, view, o, ctl)? {
        return Ok(t);
    }
    // the neighbours steady its ends, so that nothing jumps from one piece to the next (the sky is looked for in every so many frames: the same ones as in a film without
    // pieces, those before this by which it is known what was said so far, and those after it that have a say in the last one of it and the first of the next: `hold`)
    let (before, after) = if s.subject == Subject::Sky { (segment::LEAD, segment::SKY * hold::AFTER as i64 + 1) } else { (segment::REACH, segment::REACH) };
    let (a, b) = ((o.first - before).max(0), (o.last + after).min(end));
    let tracks = segment(src, media, stream, a, b, view, &s, ctl)?;
    let asked = pn_model::Outline { at: o.at.filter(|_| at.is_none()), ..o.clone() };
    let pic = |f: i64| pressed_picture(src, view, &asked, &s, f);
    let spare = beside(&tracks, &asked);
    Ok(match chosen_in(tracks, &asked, Some(&pic)) {
        Some(t) => only_theirs(t, &asked, &pic)?.within(o.first, o.last.min(end)),
        None => match pressed_on(src, media, stream, view, o, ctl)? {
            Some(t) => t,
            None => match spare {
                Some(t) => t.within(o.first, o.last.min(end)),
                None => MaskTrack::new(media, stream, s.subject, 1, o.first, 8, 8),
            },
        },
    })
}
/// Segments what an outline asks for and keeps its mask. `view` must be a display view.
pub fn make(src: &Arc<dyn VideoSource>, media: u64, stream: u32, view: View, o: &pn_model::Outline, ctl: &Ctl) -> Result<MaskTrack> {
    if matches!(o.of, pn_model::OutlineOf::Depth | pn_model::OutlineOf::Faces | pn_model::OutlineOf::Surface) {
        return make_piece(src, media, stream, view, o, ctl);
    }
    let t = find(src, media, stream, view, o, None, ctl)?.context("the subject was not found")?;
    src.unchanged()?;
    t.keep(o)?;
    Ok(t)
}
/// What is looked for in the frames of an outline that is no piece.
pub fn looks_for(o: &pn_model::Outline) -> SegmentOptions {
    SegmentOptions { subject: o.of.into(), size: o.size.clamp(128, 3840), ..Default::default() }
}
/// The mask of an outline of frames, not kept yet. It hangs on the recording and the outline alone, and everybody who wants one comes here (a press, a name, a wipe, `make`; a list of
/// all there is has `segment`'s own tracks, and says so in their outlines: `Outline::listed`): the file that is made again after the cache was emptied is the one that was
/// there. `tracks`: what `segment` found for it already (`looks_for`, in the frames of the outline); else it is looked for here. None: what it asks for is not there.
pub fn find(src: &Arc<dyn VideoSource>, media: u64, stream: u32, view: View, o: &pn_model::Outline, tracks: Option<Vec<MaskTrack>>, ctl: &Ctl) -> Result<Option<MaskTrack>> {
    let last = src.frame_count() - 1;
    ensure!(o.first <= o.last && o.first <= last, "frames {} to {} are not in the media", o.first, o.last);
    if is_piece(o) {
        let t = find_piece(src, media, stream, view, o, ctl)?;
        return Ok((!t.frames.iter().all(Vec::is_empty)).then_some(t));
    }
    // (one of a list is that of the list: to look closer at each of them would take as long as a press for each)
    if !o.listed && let Some(t) = held::track(src, media, stream, view, o, ctl)? {
        return Ok(Some(t));
    }
    let s = looks_for(o);
    let mut tracks = match tracks {
        Some(v) => v,
        None => segment(src, media, stream, o.first.max(0), o.last.min(last), view, &s, ctl)?,
    };
    if let Some(p) = o.at.filter(|_| o.listed) {
        let here: Vec<Mask> = tracks.iter().map(|t| t.get(o.frame).unwrap_or_else(|| Mask::empty(t.w, t.h))).collect();
        return Ok(pick(&here, p).filter(|k| *k < tracks.len()).map(|k| tracks.swap_remove(k)));
    }
    let pic = |f: i64| pressed_picture(src, view, o, &s, f);
    let spare = beside(&tracks, o);
    Ok(match chosen_in(tracks, o, Some(&pic)) {
        Some(t) => Some(only_theirs(t, o, &pic)?),
        None => pressed_on(src, media, stream, view, o, ctl)?.or(spare),
    })
}
/// A frame of what was pressed on, as it was segmented (to look closer at the parts of a thing, or for what is somebody's). None: not a press on things or on
/// somebody, or it cannot be read again (then nothing is looked at closer).
fn pressed_picture(src: &Arc<dyn VideoSource>, view: View, o: &pn_model::Outline, s: &SegmentOptions, frame: i64) -> Option<crate::frames::Picture> {
    if !matches!(s.subject, Subject::Objects | Subject::EachPerson) || o.at.is_none() {
        return None;
    }
    crate::frames::grab(src, frame, &crate::frames::Want::picture(s.size.max(320), view)).ok()?.picture
}
/// A frame of the thing pressed on, read when it is needed.
type Frame<'a> = &'a (dyn Fn(i64) -> Option<crate::frames::Picture> + Sync);
/// Somebody pressed on whom the network of people gives with the thing that they are on (a rider with the horse): where that is so in the frame pressed on,
/// they are in every frame only what is theirs (`segment::theirs`), as a press on the horse there is the horse. Anybody else stays as they are.
fn only_theirs(t: MaskTrack, o: &pn_model::Outline, pic: Frame) -> Result<MaskTrack> {
    if t.subject != Subject::EachPerson || o.at.is_none() {
        return Ok(t);
    }
    let of = |f: i64, before: bool| -> Result<Option<Mask>> {
        let (Some(m), Some(p)) = (t.get(f).filter(|m| m.area() > 0.0), pic(f)) else { return Ok(None) };
        if (m.w, m.h) == (p.w, p.h) { segment::theirs(&p, &m, before) } else { Ok(None) }
    };
    let Some(here) = of(o.frame, false)? else { return Ok(t) };
    let mut out = MaskTrack::new(t.media, t.stream, t.subject, t.instance, t.first, t.w, t.h);
    // (each is held against the frame pressed on alone, not against the one before: some frames at once)
    let frames: Vec<i64> = (t.first..t.first + t.len() as i64).collect();
    let each = |f: i64| if f == o.frame { Ok(Some(here.clone())) } else { of(f, true) };
    for (f, m) in frames.iter().zip(looked(&frames, &each)) {
        out.push(&m?.or_else(|| t.get(*f)).unwrap_or_else(|| Mask::empty(t.w, t.h)))
    }
    Ok(out)
}
/// A thing pressed on that the system does not tell from the background in the whole frame, as on a photo (`pressed`).
pub fn pressed_on(src: &Arc<dyn VideoSource>, media: u64, stream: u32, view: View, o: &pn_model::Outline, ctl: &Ctl) -> Result<Option<MaskTrack>> {
    if o.of != pn_model::OutlineOf::Objects || o.at.is_none() {
        return Ok(None);
    }
    pressed::track(src, media, stream, view, o, ctl)
}
/// Of things pressed beside, where nothing stands out at the place, the one that is near it (`segment::near`: the glass of a windscreen).
fn beside(tracks: &[MaskTrack], o: &pn_model::Outline) -> Option<MaskTrack> {
    let p = o.at.filter(|_| o.of == pn_model::OutlineOf::Objects)?;
    let here: Vec<Mask> = tracks.iter().map(|t| t.get(o.frame).unwrap_or_else(|| Mask::empty(t.w, t.h))).collect();
    // (only where it is on none)
    if pick(&here, p).is_some() {
        return None;
    }
    segment::near(&here, p).map(|k| tracks[k].clone())
}
/// The track of an outline among everything that was found; all of it when the outline names no place.
pub fn chosen(tracks: Vec<MaskTrack>, o: &pn_model::Outline) -> Option<MaskTrack> {
    chosen_in(tracks, o, None)
}
/// `chosen`, with the frame pressed on: of a thing the system took together with what it hangs on, a part that it sees alone when it looks closer is a thing
/// of its own.
fn chosen_in(mut tracks: Vec<MaskTrack>, o: &pn_model::Outline, pic: Option<Frame>) -> Option<MaskTrack> {
    match o.at {
        Some(p) => {
            let here: Vec<Mask> = tracks.iter().map(|t| t.get(o.frame).unwrap_or_else(|| Mask::empty(t.w, t.h))).collect();
            let k = pick(&here, p)?;
            if tracks.get(k)?.subject == Subject::Objects {
                return Some(only_one(&tracks, k, o.frame, p, pic));
            }
            Some(tracks.swap_remove(k))
        }
        None if tracks.len() < 2 => tracks.pop(),
        None => Some(together(&tracks)),
    }
}
/// Of a piece of the picture around a part (so much of its size on every side), the share of what it shows of the part that the system's thing has at least,
/// of the rest at most; and how much of its edge it may be over and be whole there (as `touched` has it).
const AROUND: f32 = 0.25;
const MOST: f32 = 0.8;
const LITTLE: f32 = 0.2;
const WHOLE: f32 = 0.06;
/// So much of the rest, beside the part, a piece shows at least for what the system sees there to say anything.
const BESIDE: f32 = 0.5;
/// Whether the system, looking closer at a part of a thing (a piece of the picture around it), sees there a thing that has most of the part and little of the
/// rest, and that is whole in that piece: a hummingbird on a feeder is, a head is seen with its neck, which goes on out of the piece. A piece that shows
/// little of the rest beside it (a mirror of a scooter) says nothing: in it anything stands out alone.
fn alone(pic: &crate::frames::Picture, part: &Mask, rest: &Mask) -> bool {
    if (part.w, part.h) != (pic.w, pic.h) || (rest.w, rest.h) != (pic.w, pic.h) {
        return false;
    }
    let Some(b) = part.bounds() else { return false };
    let (w, h) = (pic.w as f32, pic.h as f32);
    let s = (b.w * w).max(b.h * h) * AROUND;
    let (x0, y0, x1, y1) = ((b.x - s / w).max(0.0), (b.y - s / h).max(0.0), (b.x + b.w + s / w).min(1.0), (b.y + b.h + s / h).min(1.0));
    let piece = pic.crop(&Box2::new(x0, y0, x1 - x0, y1 - y0));
    if piece.w < 48 || piece.h < 48 {
        return false;
    }
    let Ok(list) = crate::apple::instance_masks(&piece, crate::apple::Instances::Foreground) else { return false };
    let (px, py, pw, ph) = ((x0 * w).floor() as usize, (y0 * h).floor() as usize, piece.w as usize, piece.h as usize);
    let (fw, fh) = (pic.w as usize, pic.h as usize);
    list.iter().map(|m| Mask::of(m, piece.w, piece.h)).any(|m| {
        let (mut own, mut part_n, mut of_part, mut rest_n, mut of_rest, mut edge) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        for y in 0..ph {
            for x in 0..pw {
                let (u, q) = ((px + x).min(fw - 1), (py + y).min(fh - 1));
                let (v, a, r) = (m.v[y * pw + x] > 127, part.v[q * fw + u] > 127, rest.v[q * fw + u] > 127);
                own += v as usize;
                part_n += a as usize;
                of_part += (a && v) as usize;
                rest_n += r as usize;
                of_rest += (r && v) as usize;
                // (what goes on out of the piece, where the picture goes on)
                let cut = (x == 0 && px > 0) || (y == 0 && py > 0) || (x + 1 == pw && px + pw < fw) || (y + 1 == ph && py + ph < fh);
                edge += (cut && v) as usize
            }
        }
        // (it shows enough of the rest beside the part for the system to see them together)
        part_n > 0 && own > 0 && rest_n as f32 >= BESIDE * part_n as f32 && of_part as f32 >= MOST * part_n as f32 && of_rest as f32 <= LITTLE * rest_n as f32 && (edge as f32) <= WHOLE * (pw + ph) as f32
    })
}
/// Frames of a film that are looked at at once, where what is found in one does not depend on the others.
const AT_ONCE: usize = 4;
/// What `f` finds in each of these frames, in their order: some of them are looked at at once.
fn looked<'a, T: Send + 'a>(frames: &'a [i64], f: &'a (impl Fn(i64) -> T + Sync)) -> impl Iterator<Item = T> + 'a {
    let class = pn_base::sys::thread_qos();
    frames.chunks(AT_ONCE).flat_map(move |some| {
        std::thread::scope(|s| {
            let jobs: Vec<_> = some.iter().map(|i| pn_base::sys::spawn_in(s, "pn.vision.look", class, move || f(*i))).collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect::<Vec<_>>()
        })
    })
}
/// Of things that came as one, the one pressed on at `p` of `frame` of track `k`, and in the frames before and after what is most it there: of its track the thing
/// that has most of where it was, and of others what lies mostly where it was (the system took it for another for a while, or for part of another). The other
/// things of each frame stand before it where they cut it (`one_at`); `pic`, each frame, is looked at closer where a part hangs on the rest, in every frame as
/// in the one pressed on: a bird on a feeder that the still of each frame tells apart is apart in a film too (it was the bird and the feeder from the second
/// frame on).
fn only_one(tracks: &[MaskTrack], k: usize, frame: i64, p: [f32; 2], pic: Option<Frame>) -> MaskTrack {
    let t = &tracks[k];
    let Some(m) = t.get(frame) else { return t.clone() };
    let end = t.first + t.len() as i64;
    let mut all: Vec<Option<Mask>> = vec![None; t.len()];
    let at = |f: i64| (f - t.first) as usize;
    let others = |f: i64| -> Vec<Mask> { tracks.iter().enumerate().filter(|x| x.0 != k).filter_map(|x| x.1.get(f)).filter(|m| (m.w, m.h) == (t.w, t.h) && m.area() > 0.0).collect() };
    let read = std::cell::OnceCell::new();
    let look = |a: &Mask, b: &Mask| pic.and_then(|g| read.get_or_init(|| g(frame)).as_ref()).is_some_and(|pic| alone(pic, a, b));
    all[at(frame)] = Some(one_at(&m, p, &others(frame), pic.map(|_| &look as one::Closer)));
    // (what each frame is made of does not depend on the one before: some frames at once. Which of it is the thing does: one after the other)
    let told = |f: i64| {
        let there = others(f);
        let read = std::cell::OnceCell::new();
        let look = |a: &Mask, b: &Mask| pic.and_then(|g| read.get_or_init(|| g(f)).as_ref()).is_some_and(|pic| alone(pic, a, b));
        let m = t.get(f).filter(|m| m.area() > 0.0).map(|m| { let told = one::Told::of(&m, &there, pic.map(|_| &look as one::Closer)); (m, told) });
        (f, there, m)
    };
    for frames in [(frame + 1..end).collect::<Vec<i64>>(), (t.first..frame).rev().collect()] {
        let mut was = all[at(frame)].clone().unwrap_or_else(|| Mask::empty(t.w, t.h));
        for (f, there, m) in looked(&frames, &told) {
            let mut got = m.map(|(m, told)| one::one_of(&m, &was, &told));
            let inside = |x: &Mask| x.v.iter().zip(&was.v).fold((0u64, 0u64), |(a, b), (v, w)| (a + (*v > 127) as u64, b + (*v > 127 && *w > 127) as u64));
            for (j, m) in there.iter().enumerate() {
                let (own, there_) = inside(m);
                if there_ == 0 {
                    continue;
                }
                let x = if there_ * 2 >= own {
                    m.clone()
                } else {
                    let rest: Vec<Mask> = there.iter().enumerate().filter(|x| x.0 != j).map(|x| x.1.clone()).collect();
                    one_like(m, &was, &rest, None)
                };
                let (own, there_) = inside(&x);
                if own > 0 && there_ * 2 >= own {
                    let g = got.get_or_insert_with(|| Mask::empty(t.w, t.h));
                    g.v.iter_mut().zip(&x.v).for_each(|(a, b)| *a = (*a).max(*b))
                }
            }
            if let Some(g) = got.as_ref().filter(|g| g.area() > 0.0) {
                was = g.clone()
            }
            all[at(f)] = got
        }
    }
    let mut out = MaskTrack::new(t.media, t.stream, t.subject, t.instance, t.first, t.w, t.h);
    all.iter().for_each(|m| out.push(m.as_ref().unwrap_or(&Mask::empty(t.w, t.h))));
    out
}
/// What any of the tracks covers.
fn together(tracks: &[MaskTrack]) -> MaskTrack {
    let first = tracks.iter().map(|t| t.first).min().unwrap_or(0);
    let end = tracks.iter().map(|t| t.first + t.len() as i64).max().unwrap_or(0);
    let t = &tracks[0];
    let mut out = MaskTrack::new(t.media, t.stream, t.subject, t.instance, first, t.w, t.h);
    for i in first..end {
        let mut all = Mask::empty(t.w, t.h);
        for m in tracks.iter().filter_map(|t| t.get(i)).filter(|m| (m.w, m.h) == (all.w, all.h)) {
            all.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b))
        }
        out.push(&all)
    }
    out
}
// ------------------------------------------------------------------ mask tracks
/// Masks of one subject through consecutive frames, packed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaskTrack {
    /// `MediaInfo::fingerprint` and stream of the media.
    pub media: u64,
    pub stream: u32,
    pub subject: Subject,
    /// Number of this person or object within the analysis.
    pub instance: u32,
    pub first: i64,
    pub w: u32,
    pub h: u32,
    /// `WAY` of the version that found it; 0: one before that was written.
    pub way: u32,
    /// One packed mask per frame; empty = nothing there.
    frames: Vec<Vec<u8>>,
}
impl MaskTrack {
    pub fn new(media: u64, stream: u32, subject: Subject, instance: u32, first: i64, w: u32, h: u32) -> MaskTrack {
        MaskTrack { media, stream, subject, instance, first, w, h, way: WAY, frames: vec![] }
    }
    /// Masks of another size (a source whose pictures change size) are resampled.
    pub fn push(&mut self, m: &Mask) {
        if (m.w, m.h) == (self.w, self.h) {
            return self.frames.push(pack(&m.v));
        }
        let at = |i: u32| [((i % self.w) as f32 + 0.5) / self.w as f32, ((i / self.w) as f32 + 0.5) / self.h as f32];
        let v: Vec<u8> = (0..self.w * self.h).map(|i| (m.at(at(i)) * 255.0).round() as u8).collect();
        self.frames.push(pack(&v));
    }
    pub fn len(&self) -> usize {
        self.frames.len()
    }
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
    pub fn covers(&self, frame: i64) -> bool {
        frame >= self.first && frame < self.first + self.frames.len() as i64
    }
    /// The same of pictures that were turned by so many quarters clockwise. `media`: what those are known by.
    pub fn turned(&self, media: u64, quarters: u16) -> MaskTrack {
        let (w, h) = if quarters % 2 == 1 { (self.h, self.w) } else { (self.w, self.h) };
        let mut out = MaskTrack { way: self.way, ..MaskTrack::new(media, self.stream, self.subject, self.instance, self.first, w, h) };
        for m in (self.first..).take(self.len()).map_while(|f| self.get(f)) {
            let from = |x: u32, y: u32| match quarters % 4 {
                1 => (y, w - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                3 => (h - 1 - y, x),
                _ => (x, y),
            };
            let v = (0..w * h).map(|i| { let (x, y) = from(i % w, i / w); m.v[(y * m.w + x) as usize] }).collect();
            out.push(&Mask { w, h, v })
        }
        out
    }
    /// The masks of some of the frames.
    pub fn within(&self, first: i64, last: i64) -> MaskTrack {
        let from = (first - self.first).clamp(0, self.frames.len() as i64);
        let to = (last + 1 - self.first).clamp(from, self.frames.len() as i64);
        let frames = self.frames[from as usize..to as usize].to_vec();
        MaskTrack {
            first: self.first + from,
            frames,
            way: self.way,
            ..MaskTrack::new(self.media, self.stream, self.subject, self.instance, 0, self.w, self.h)
        }
    }
    /// None outside the analysed range.
    pub fn get(&self, frame: i64) -> Option<Mask> {
        let d = self.frames.get(usize::try_from(frame - self.first).ok()?)?;
        Some(Mask { w: self.w, h: self.h, v: unpack(d, (self.w * self.h) as usize)? })
    }
    /// R8 texture of a frame's mask for a grade node, from the pool of `q`. None outside the analysed range.
    pub fn texture(&self, frame: i64, q: &Queue) -> Option<Tex> {
        self.get(frame).map(|m| q.texture_from(m.w, m.h, fmt::R8, &m.v))
    }
    pub fn bytes(&self) -> usize {
        self.frames.iter().map(|f| f.len()).sum()
    }
}
/// Runs of empty (0x80..) and full (0xc0..) pixels and literal stretches.
fn pack(v: &[u8]) -> Vec<u8> {
    // (how many places from the first on are `c`: many at once)
    let run_of = |v: &[u8], c: u8| {
        let n = v.as_chunks::<32>().0.iter().take_while(|x| x.iter().fold(0, |a, v| a | (v ^ c)) == 0).count() * 32;
        n + v[n..].iter().take_while(|x| **x == c).count()
    };
    if run_of(v, 0) == v.len() {
        return vec![];
    }
    let mut o = Vec::with_capacity(v.len() / 24);
    let mut i = 0;
    while i < v.len() {
        let c = v[i];
        let run = if c == 0 || c == 255 { run_of(&v[i..v.len().min(i + 16384)], c) } else { 0 };
        if run >= 3 {
            o.push(if c == 0 { 0x80 } else { 0xc0 } | ((run - 1) >> 8) as u8);
            o.push((run - 1) as u8);
            i += run;
            continue;
        }
        let start = i;
        while i < v.len() && i - start < 128 {
            let c = v[i];
            if (c == 0 || c == 255) && v[i..].iter().take(3).take_while(|x| **x == c).count() == 3 {
                break;
            }
            i += 1;
        }
        o.push((i - start - 1) as u8);
        o.extend_from_slice(&v[start..i]);
    }
    o
}
fn unpack(d: &[u8], n: usize) -> Option<Vec<u8>> {
    if d.is_empty() {
        return Some(vec![0; n]);
    }
    let mut o = Vec::with_capacity(n);
    let mut i = 0;
    while i < d.len() {
        let t = d[i];
        if t < 0x80 {
            let k = t as usize + 1;
            o.extend_from_slice(d.get(i + 1..i + 1 + k)?);
            i += 1 + k;
        } else {
            let k = ((t & 0x3f) as usize) << 8 | *d.get(i + 1)? as usize;
            o.resize(o.len() + k + 1, if t & 0x40 != 0 { 255 } else { 0 });
            i += 2;
        }
        if o.len() > n {
            return None;
        }
    }
    (o.len() == n).then_some(o)
}
const MAGIC: &[u8; 8] = b"PNMASK1\n";
#[derive(Serialize, Deserialize)]
struct Header {
    media: String,
    stream: u32,
    subject: Subject,
    instance: u32,
    first: i64,
    w: u32,
    h: u32,
    frames: usize,
    #[serde(default)]
    way: u32,
}
impl MaskTrack {
    /// Magic, JSON header, frame sizes, packed frames, checksum.
    pub fn to_bytes(&self) -> Vec<u8> {
        let h = Header {
            media: format!("{:016x}", self.media),
            stream: self.stream,
            subject: self.subject,
            instance: self.instance,
            first: self.first,
            w: self.w,
            h: self.h,
            frames: self.frames.len(),
            way: self.way,
        };
        let json = serde_json::to_vec(&h).unwrap_or_default();
        let mut o = MAGIC.to_vec();
        o.extend_from_slice(&(json.len() as u32).to_le_bytes());
        o.extend_from_slice(&json);
        for f in &self.frames {
            o.extend_from_slice(&(f.len() as u32).to_le_bytes());
        }
        for f in &self.frames {
            o.extend_from_slice(f);
        }
        o.extend_from_slice(&hash64(&o, 2).to_le_bytes());
        o
    }
    pub fn from_bytes(d: &[u8]) -> Result<MaskTrack> {
        ensure!(d.len() > 20 && d.starts_with(b"PNMASK"), "not a mask file");
        ensure!(d.starts_with(MAGIC), "this mask file was written by a newer version of Pounce");
        let (body, sum) = d.split_at(d.len() - 8);
        ensure!(hash64(body, 2).to_le_bytes() == sum, "the mask file is damaged; analyse the clip again");
        let n = u32::from_le_bytes(body[8..12].try_into()?) as usize;
        let rest = body.get(12 + n..).context("the mask file is damaged; analyse the clip again")?;
        let h: Header = serde_json::from_slice(&body[12..12 + n]).context("mask header")?;
        ensure!(
            (1..=8192).contains(&h.w) && (1..=8192).contains(&h.h) && rest.len() / 4 >= h.frames,
            "the mask file has impossible values"
        );
        let (table, mut data) = rest.split_at(h.frames * 4);
        let mut frames = Vec::with_capacity(h.frames);
        for c in table.as_chunks::<4>().0 {
            let k = u32::from_le_bytes(*c) as usize;
            ensure!(k <= data.len(), "the mask file is damaged; analyse the clip again");
            let (f, r) = data.split_at(k);
            frames.push(f.to_vec());
            data = r;
        }
        ensure!(data.is_empty(), "the mask file is damaged; analyse the clip again");
        Ok(MaskTrack {
            media: u64::from_str_radix(&h.media, 16).context("mask media")?,
            stream: h.stream,
            subject: h.subject,
            instance: h.instance,
            first: h.first,
            w: h.w,
            h: h.h,
            way: h.way,
            frames,
        })
    }
    /// Whether a file is there and this version found what is in it (`WAY`).
    pub fn is_of_today(path: &Path) -> bool {
        let Some(d) = pn_base::bounded::head(path, 4096).ok().filter(|d| d.len() > 12 && d.starts_with(MAGIC)) else { return false };
        let n = u32::from_le_bytes([d[8], d[9], d[10], d[11]]) as usize;
        d.get(12..12 + n.min(4096)).and_then(|json| serde_json::from_slice::<Header>(json).ok()).is_some_and(|h| h.way == WAY)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, &self.to_bytes())
    }
    /// `media`: fingerprint the file must belong to.
    pub fn load(path: &Path, media: u64) -> Result<MaskTrack> {
        let d = pn_base::bounded::read(path, pn_base::bounded::PICTURE).with_context(|| format!("cannot read {}", path.display()))?;
        let t = MaskTrack::from_bytes(&d).with_context(|| path.display().to_string())?;
        ensure!(t.media == media, "{} belongs to other media; analyse the clip again", path.display());
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::Rng;
    pub(super) fn disc(w: u32, h: u32, c: [f32; 2], r: f32, soft: f32) -> Mask {
        let v = (0..w * h)
            .map(|i| {
                let d = ((i % w) as f32 + 0.5 - c[0]).hypot((i / w) as f32 + 0.5 - c[1]);
                (((r - d) / soft + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
            })
            .collect();
        Mask { w, h, v }
    }
    /// A mask of the system as large as the picture is the same bytes as when its places were sampled as those of larger masks are: every value of a
    /// float that comes near a step of 255, those beyond 0 and 1, both zeros and what is no number.
    #[test]
    fn a_mask_as_large_as_the_picture_is_what_sampling_gave() {
        let mut r = Rng::new(7);
        let mut v: Vec<f32> = (0..200_000).map(|_| (r.unit() * 1.4 - 0.2) as f32).collect();
        for k in 0..=255u32 {
            let s = (k as f32 + 0.5) / 255.0;
            v.extend([s, f32::from_bits(s.to_bits() - 1), f32::from_bits(s.to_bits() + 1), k as f32 / 255.0]);
        }
        v.extend([0.0, -0.0, 1.0, -1.0, 2.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MIN_POSITIVE, 1e-30]);
        while v.len() % 512 != 0 {
            v.push(0.5)
        }
        let m = RawMask { w: 512, h: (v.len() / 512) as u32, v };
        assert_eq!(Mask::from_raw(&m, m.w, m.h), Mask::sampled(&m, m.w, m.h));
        // (one that is larger is sampled as before)
        assert_eq!(Mask::from_raw(&m, 256, m.h / 2), Mask::sampled(&m, 256, m.h / 2));
    }
    #[test]
    fn an_outline_without_a_place_is_everything_that_was_found() {
        let one = |id: u32, first: i64, c: [f32; 2]| {
            let mut t = MaskTrack::new(1, 0, Subject::Objects, id, first, 16, 16);
            (0..3).for_each(|_| t.push(&disc(16, 16, c, 2.0, 1.0)));
            t
        };
        let tracks = vec![one(1, 0, [4.0, 4.0]), one(2, 1, [12.0, 12.0])];
        let mut o = pn_model::Outline { of: pn_model::OutlineOf::Objects, at: None, frame: 1, first: 0, last: 3, size: 128, quad: None, ..Default::default() };
        let all = chosen(tracks.clone(), &o).unwrap();
        let there = |i: i64, x: f32, y: f32| all.get(i).unwrap().at([x / 16.0, y / 16.0]) > 0.5;
        assert!(
            (all.first, all.len()) == (0, 4) && there(1, 4.5, 4.5) && there(1, 12.5, 12.5) && there(0, 4.5, 4.5) && !there(0, 12.5, 12.5)
        );
        o.at = Some([12.0 / 16.0; 2]);
        assert_eq!(chosen(tracks, &o).unwrap().instance, 2);
        assert!(chosen(vec![], &o).is_none());
    }
    /// A thing pressed on is followed when the system takes it for another thing for some frames (it gave it another number), and what else stands there
    /// stays out of it.
    #[test]
    fn a_thing_taken_for_another_for_a_while_is_followed() {
        let at = |i: i64| [40.0 + 6.0 * i as f32, 45.0];
        let (mut a, mut b, mut c) = (MaskTrack::new(1, 0, Subject::Objects, 1, 0, 160, 90), MaskTrack::new(1, 0, Subject::Objects, 2, 0, 160, 90), MaskTrack::new(1, 0, Subject::Objects, 3, 0, 160, 90));
        for i in 0..8 {
            let (own, other) = (disc(160, 90, at(i), 15.0, 1.0), Mask::empty(160, 90));
            let (x, y) = if (3..5).contains(&i) { (other, own) } else { (own, other) };
            a.push(&x);
            b.push(&y);
            c.push(&disc(160, 90, [130.0, 20.0 + 4.0 * i as f32], 12.0, 1.0));
        }
        let o = pn_model::Outline { of: pn_model::OutlineOf::Objects, at: Some([40.0 / 160.0, 0.5]), frame: 0, first: 0, last: 7, size: 160, ..Default::default() };
        let t = chosen(vec![a, b, c], &o).unwrap();
        for i in 0..8 {
            let m = t.get(i).unwrap();
            assert!(m.at([at(i)[0] / 160.0, 0.5]) > 0.9 && m.at([130.0 / 160.0, (20.0 + 4.0 * i as f32) / 90.0]) < 0.1, "frame {i}");
        }
    }
    #[test]
    fn an_outline_without_end_comes_in_pieces() {
        let o = open(pn_model::OutlineOf::People, 320);
        assert!(is_open(&o));
        let p = piece(&o, 300);
        assert_eq!((p.first, p.last, p.of, p.size), (256, 383, o.of, 320));
        assert_eq!(pieces(&o, 120, 260).iter().map(|p| (p.first, p.last)).collect::<Vec<_>>(), vec![(0, 127), (128, 255), (256, 383)]);
        // every frame is in the piece it asks for, and a clip asks for the pieces its frames ask for
        let all = pieces(&o, 120, 260);
        assert!((120..=260).all(|f| all.contains(&piece(&o, f)) && (piece(&o, f).first..=piece(&o, f).last).contains(&f)));
        // an outline of one clip is itself
        assert_eq!((piece(&p, 5), pieces(&p, 0, 1000)), (p.clone(), vec![p]));
        // what was read around a piece does not stay in it
        let mut t = MaskTrack::new(1, 0, Subject::People, 1, 126, 8, 8);
        (126..260).for_each(|k| t.push(&disc(8, 8, [k as f32 % 8.0, 4.0], 2.0, 1.0)));
        let w = t.within(128, 255);
        assert_eq!((w.first, w.len()), (128, 128));
        assert_eq!((w.get(128), w.get(255), w.get(127)), (t.get(128), t.get(255), None));
        assert_eq!((t.within(0, 100).len(), t.within(250, 900).len()), (0, 10));
        let empty = MaskTrack::new(1, 0, Subject::People, 1, 128, 8, 8);
        assert!(MaskTrack::from_bytes(&empty.to_bytes()).unwrap().get(130).is_none());
    }
    /// `pack` as it counted one place after the other (until 2026-12-15): the files of masks are the same bytes.
    fn pack_before(v: &[u8]) -> Vec<u8> {
        if v.iter().all(|v| *v == 0) {
            return vec![];
        }
        let mut o = vec![];
        let mut i = 0;
        while i < v.len() {
            let c = v[i];
            let run = if c == 0 || c == 255 { v[i..].iter().take(16384).take_while(|x| **x == c).count() } else { 0 };
            if run >= 3 {
                o.push(if c == 0 { 0x80 } else { 0xc0 } | ((run - 1) >> 8) as u8);
                o.push((run - 1) as u8);
                i += run;
                continue;
            }
            let start = i;
            while i < v.len() && i - start < 128 {
                let c = v[i];
                if (c == 0 || c == 255) && v[i..].iter().take(3).take_while(|x| **x == c).count() == 3 {
                    break;
                }
                i += 1;
            }
            o.push((i - start - 1) as u8);
            o.extend_from_slice(&v[start..i]);
        }
        o
    }
    #[test]
    fn packing_round_trips_and_is_small() {
        let mut r = Rng::new(5);
        for k in 0..60 {
            let n = 1 + r.below(5000);
            let v: Vec<u8> = (0..n)
                .map(|_| match r.below(4 + k % 3) {
                    0 => 0,
                    1 => 255,
                    2 => r.below(256) as u8,
                    _ => {
                        if r.unit() < 0.5 {
                            0
                        } else {
                            255
                        }
                    }
                })
                .collect();
            assert_eq!(unpack(&pack(&v), n).unwrap(), v);
            assert_eq!(pack(&v), pack_before(&v));
        }
        for m in [disc(960, 540, [480.0, 270.0], 150.0, 3.0), disc(700, 300, [0.0, 10.0], 90.0, 1.0), Mask::empty(300, 200), Mask { w: 300, h: 200, v: vec![255; 60_000] }] {
            assert_eq!(pack(&m.v), pack_before(&m.v));
        }
        let m = disc(960, 540, [480.0, 270.0], 150.0, 3.0);
        let d = pack(&m.v);
        assert!(d.len() < 6000, "{}", d.len());
        assert_eq!(unpack(&d, m.v.len()).unwrap(), m.v);
        assert!(pack(&[0; 100]).is_empty());
        // damaged data is refused, never misread
        for k in 0..d.len().min(200) {
            let mut bad = d.clone();
            bad[k] ^= 0x55;
            let _ = unpack(&bad, m.v.len());
        }
        assert!(unpack(&d[..d.len() - 1], m.v.len()).is_none());
    }
    #[test]
    fn files_round_trip_and_damage_is_noticed() {
        let mut t = MaskTrack::new(0xabcd_ef01_2345_6789, 1, Subject::EachPerson, 3, 100, 64, 48);
        for i in 0..5 {
            t.push(&if i == 2 { Mask::empty(64, 48) } else { disc(64, 48, [20.0 + i as f32, 24.0], 10.0, 2.0) });
        }
        let d = t.to_bytes();
        let u = MaskTrack::from_bytes(&d).unwrap();
        assert_eq!(t, u);
        assert_eq!((u.get(100).unwrap(), u.get(102).unwrap().area(), u.get(105)), (disc(64, 48, [20.0, 24.0], 10.0, 2.0), 0.0, None));
        for k in [3, 11, 60, d.len() - 2] {
            let mut bad = d.clone();
            bad[k] ^= 1;
            assert!(MaskTrack::from_bytes(&bad).is_err());
        }
        assert!(MaskTrack::from_bytes(&d[..30]).is_err());
    }
}
