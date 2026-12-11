//! What a render writes over its pictures: texts with the timecode, names and camera data of the frame, and a watermark. They are ordinary titles
//! and pictures on tracks above the timeline (`framing`).
use crate::export::ExportSettings;
use pn_base::*;
use pn_model::*;
use std::path::Path;
use std::sync::Arc;

/// Words in braces, with what they stand for.
pub const TOKENS: &[&str] = &[
    "timecode", "frame", "timeline", "project", "clip", "file", "source_timecode", "scene", "shot", "take", "reel", "camera", "lens", "iso", "shutter", "aperture", "shot_date",
    "note", "date", "time",
];
/// `Clip::generator` of a watermark that lies on a timeline (`title op=watermark`); a render can leave those out.
pub const WATERMARK: &str = pn_render::WATERMARK;
pub const PLACES: &[&str] = &["top_left", "top", "top_right", "left", "center", "right", "bottom_left", "bottom", "bottom_right"];

/// Words of a text that stand for nothing.
pub fn unknown_tokens(text: &str) -> Vec<String> {
    let known = |t: &str| TOKENS.contains(&t);
    words(text).into_iter().filter(|w| !known(w)).map(str::to_string).collect()
}
/// The settings with the words of the project filled in, for asking what is wrong with them.
pub fn own_words(s: &ExportSettings, p: &Project) -> ExportSettings {
    let mut s = s.clone();
    // (what people wrote about a take is another one for every clip)
    let takes = crate::naming::fields(p).into_iter().map(|k| (k.to_string(), String::new()));
    for (k, v) in p.vars.clone().into_iter().chain(takes).filter(|x| !TOKENS.contains(&x.0.as_str())) {
        let at = format!("{{{k}}}");
        for t in [&mut s.burn_top_left, &mut s.burn_top, &mut s.burn_top_right, &mut s.burn_bottom_left, &mut s.burn_bottom, &mut s.burn_bottom_right, &mut s.watermark] {
            *t = t.replace(&at, &v);
        }
    }
    s
}
/// What is in braces.
pub fn words(text: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        rest = &rest[i + 1..];
        let Some(j) = rest.find(['}', '{']) else { break };
        if rest.as_bytes()[j] == b'}' {
            out.push(&rest[..j]);
        }
        rest = &rest[j..];
    }
    out
}
/// What one of a job, a project or a clip says; None = nothing, "" = that nothing is there.
#[derive(Default)]
struct Layer {
    /// (by place in `PLACES`).
    texts: [Option<String>; 9],
    size: Option<f32>,
    mark: Option<Option<Mark>>,
}
impl Layer {
    fn of_job(s: &ExportSettings) -> Layer {
        let mut l = Layer { size: Some(s.burn_size), ..Default::default() };
        texts(s).into_iter().for_each(|(k, t)| l.texts[k] = Some(t));
        l.mark = (!s.watermark.trim().is_empty()).then(|| Some(Mark::new(&s.watermark, &s.watermark_position, s.watermark_size, s.watermark_opacity)));
        l
    }
    fn of(b: &pn_model::burns::Burn) -> Layer {
        let d = ExportSettings::default();
        let num = |k: &str, d: f32| b.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let mut l = Layer { size: b.get("burn_size").and_then(|v| v.parse().ok()), ..Default::default() };
        for (k, n) in [0usize, 1, 2, 6, 7, 8].into_iter().zip(pn_model::burns::TEXTS) {
            l.texts[k] = b.get(n).cloned();
        }
        l.mark = b.get("watermark").map(|w| {
            let place = b.get("watermark_position").map_or(d.watermark_position.as_str(), String::as_str);
            (!w.trim().is_empty()).then(|| Mark::new(w, place, num("watermark_size", d.watermark_size), num("watermark_opacity", d.watermark_opacity)))
        });
        l
    }
}
pub struct Marks {
    /// The job's own, the project's, those of clips: the first that says something counts.
    job: Layer,
    project: Layer,
    clips: std::collections::HashMap<Id, Layer>,
    /// Places where any of them has a text.
    places: Vec<usize>,
    marked: bool,
    /// Pictures of watermarks, each once.
    pictures: Vec<Arc<MediaItem>>,
    /// What is drawn on markers, every list once, and how pictures of another shape than the frame lie in it. Their pictures are behind those of the watermarks.
    drawn: Vec<(Vec<Drawing>, Option<Arc<MediaItem>>)>,
    fill: bool,
    /// Files of watermarks that cannot be read, and why.
    unread: std::collections::BTreeMap<String, String>,
    /// When the render began, local time.
    now: String,
}
struct Mark {
    place: usize,
    /// Share of the frame's width, and how opaque.
    size: f32,
    opacity: f32,
    what: What,
}
enum What {
    Text(String),
    /// In `Marks::pictures`, when it can be read (`problems` has said what is wrong with it).
    Picture(String),
}
impl Mark {
    fn new(text: &str, place: &str, size: f32, opacity: f32) -> Mark {
        Mark { place: PLACES.iter().position(|p| *p == place).unwrap_or(8), size, opacity, what: if is_file(text) { What::Picture(text.into()) } else { What::Text(text.into()) } }
    }
}
fn is_file(text: &str) -> bool {
    text.starts_with(['/', '~']) && !text.contains('\n')
}
/// What is wrong with the texts and the watermark of a job, in words.
pub fn problems(s: &ExportSettings) -> Vec<String> {
    let mut out = vec![];
    for (_, t) in texts(s) {
        out.extend(nothing(&t));
    }
    out.extend(no_picture(&s.watermark));
    out
}
fn nothing(t: &str) -> Vec<String> {
    let all = || TOKENS.iter().map(|t| format!("{{{t}}}")).collect::<Vec<_>>().join(" ");
    unknown_tokens(t).into_iter().map(|w| format!("'{{{w}}}' stands for nothing in a burned-in text; use {}", all())).collect()
}
fn no_picture(mark: &str) -> Option<String> {
    if !is_file(mark) {
        return None;
    }
    let p = abs_path(mark);
    let e = file_ext(&p.to_string_lossy());
    if !p.is_file() {
        Some(format!("the watermark {} is not there", p.display()))
    } else if !crate::import::IMAGE_EXT.contains(&e.as_str()) && !crate::import::PAGE_EXT.contains(&e.as_str()) {
        Some(format!("the watermark {} is no picture", p.display()))
    } else {
        None
    }
}
/// What is wrong with burn-ins of a project or a clip.
pub fn problems_of(b: &pn_model::burns::Burn, p: &Project) -> Vec<String> {
    let known = |w: &str| p.vars.contains_key(w) || crate::naming::fields(p).contains(w);
    let mut out: Vec<String> = pn_model::burns::TEXTS.iter().filter_map(|k| b.get(*k)).flat_map(|t| unknown_tokens(t)).filter(|w| !known(w)).flat_map(|w| nothing(&format!("{{{w}}}"))).collect();
    out.extend(no_mark_of(b));
    out
}
/// The same of the watermark alone: nothing can be rendered without it.
pub fn no_mark_of(b: &pn_model::burns::Burn) -> Option<String> {
    b.get("watermark").and_then(|w| no_picture(w))
}
fn texts(s: &ExportSettings) -> Vec<(usize, String)> {
    let mut v = vec![
        (0, s.burn_top_left.clone()),
        (1, s.burn_top.clone()),
        (2, s.burn_top_right.clone()),
        (6, s.burn_bottom_left.clone()),
        (7, s.burn_bottom.clone()),
        (8, s.burn_bottom_right.clone()),
    ];
    // the timecode alone, as it always was
    if s.burn_timecode && v[4].1.is_empty() {
        v[4].1 = "{timecode}".into();
    }
    v.retain(|x| !x.1.trim().is_empty());
    v
}
impl Marks {
    /// With what the project and the clips of a timeline say when the settings ask for it.
    pub fn of(s: &ExportSettings, p: &Project, seq: &Sequence) -> Option<Marks> {
        let mut m = Marks { job: Layer::of_job(s), project: Layer::default(), clips: Default::default(), places: vec![], marked: false, pictures: vec![], drawn: vec![], fill: false, unread: Default::default(), now: String::new() };
        if s.burn_project {
            m.project = Layer::of(&p.burn);
            m.clips = seq.video.iter().flat_map(|t| &t.clips).filter(|c| !c.burn.is_empty()).map(|c| (c.id, Layer::of(&c.burn))).collect();
            // without a size of its own a text of theirs has that of the job
        }
        let all: Vec<&Layer> = [&m.job, &m.project].into_iter().chain(m.clips.values()).collect();
        m.places = (0..9).filter(|k| all.iter().any(|l| l.texts[*k].as_ref().is_some_and(|t| !t.trim().is_empty()))).collect();
        let marks: Vec<&Mark> = all.iter().filter_map(|l| l.mark.as_ref()?.as_ref()).collect();
        m.marked = !marks.is_empty();
        let mut files: Vec<&String> = marks.iter().filter_map(|x| if let What::Picture(f) = &x.what { Some(f) } else { None }).collect();
        files.sort();
        files.dedup();
        for f in files {
            match crate::import::item(&abs_path(f)) {
                Ok(x) => m.pictures.push(Arc::new(x)),
                Err(e) => {
                    m.unread.insert(f.clone(), format!("the watermark {} cannot be read: {e:#}", abs_path(f).display()));
                }
            }
        }
        if s.burn_annotations {
            m.fill = s.fit == crate::export::Fit::Fill;
            // From where anything begins or ends to the next such time the same is seen: a marker, and a clip with one, which is gone with its clip. (What ends
            // within a frame is asked there and on the frames beside it: files have other rates.)
            let fd = seq.rate.frame_dur();
            let of = |t: Time, x: &Marker| [t, t + x.dur];
            let mut at: Vec<Time> = seq.markers.iter().filter(|x| !x.shapes.is_empty()).flat_map(|x| of(x.t, x)).collect();
            for c in seq.tracks().flat_map(|k| &k.clips).filter(|c| c.markers.iter().any(|x| !x.shapes.is_empty())) {
                at.extend([c.start, c.end()]);
                at.extend(c.markers.iter().filter(|x| !x.shapes.is_empty()).flat_map(|x| of(edit::at(c, x), x)));
            }
            at = at.into_iter().flat_map(|t| [t, seq.rate.snap_down(t), seq.rate.snap_down(t) + fd]).collect();
            at.sort_unstable();
            at.dedup();
            for t in at {
                let list: Vec<Drawing> = drawn::at(seq, t).into_iter().cloned().collect();
                if !list.is_empty() && !m.drawn.iter().any(|d| d.0 == list) {
                    m.drawn.push((list, None))
                }
            }
        }
        if m.places.is_empty() && !m.marked && m.drawn.is_empty() {
            return None;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        m.now = sys::local_time(now);
        Some(m)
    }
    /// Why watermarks of a range cannot be read: nothing is written without them.
    pub fn unread(&self, s: &Sequence, range: (Time, Time)) -> Vec<String> {
        if self.unread.is_empty() {
            return vec![];
        }
        let mut layers = vec![&self.job];
        if self.job.mark.is_none() {
            layers.push(&self.project);
            layers.extend(s.video.iter().flat_map(|t| &t.clips).filter(|c| c.enabled && c.start < range.1 && range.0 < c.end()).filter_map(|c| self.clips.get(&c.id)));
        }
        let files: std::collections::BTreeSet<&String> = layers.into_iter().filter_map(|l| l.mark.as_ref()?.as_ref()).filter_map(|m| if let What::Picture(f) = &m.what { Some(f) } else { None }).collect();
        files.into_iter().filter_map(|f| self.unread.get(f).cloned()).collect()
    }
    /// Tracks that `clips` needs.
    pub fn tracks(&self) -> usize {
        self.places.len() + self.marked as usize + !self.drawn.is_empty() as usize
    }
    /// Draws what is drawn, as finely as the file is written.
    pub fn draw(&mut self, w: u32, h: u32) -> Result<()> {
        for d in &mut self.drawn {
            d.1 = Some(Arc::new(crate::import::item(&crate::drawn::file(&d.0, w, h)?)?));
        }
        Ok(())
    }
    /// The pictures of the watermarks, as media of the project that is rendered: ids from `id` on.
    pub fn media(&self, id: Id) -> Vec<MediaItem> {
        self.pictures.iter().chain(self.drawn.iter().filter_map(|d| d.1.as_ref())).enumerate().map(|(k, m)| MediaItem { id: id + k as u64, ..(**m).clone() }).collect()
    }
    /// At most one clip a track for frame time `t` of timeline `s`; `frame`: the size of the picture they lie on. Their ids follow `id`.
    pub fn clips(&self, p: &Project, s: &Sequence, t: Time, frame: (u32, u32), id: Id, media: Id) -> Vec<Clip> {
        let base = |k: usize| Clip { id: id + k as u64, start: s.rate.snap_down(t), dur: s.rate.frame_dur() * 2, name: "Burn-in".into(), ..Default::default() };
        let mut out: Vec<Clip> = vec![];
        // what is drawn lies on the picture, under every text
        if !self.drawn.is_empty() {
            let list: Vec<&Drawing> = drawn::at(s, t);
            let known: Vec<&(Vec<Drawing>, Option<Arc<MediaItem>>)> = self.drawn.iter().filter(|d| d.1.is_some()).collect();
            if let Some(k) = known.iter().position(|d| d.0.iter().eq(list.iter().copied())).filter(|_| !list.is_empty()) {
                let mut c = base(0);
                (c.kind, c.media, c.name) = (ClipKind::Media, media + (self.pictures.len() + k) as u64, "Annotations".into());
                c.video.set_f(schemas::clip_video(), "fit", if self.fill { 1.0 } else { 0.0 }).expect("clips have 'fit'");
                out.push(c);
            }
        }
        let says = Words::new(p, s, t, &self.now);
        let mine = match says.top {
            Some(x) => self.clips.get(&x.0.id),
            // over a generator alone
            None => s.video.iter().rev().flat_map(|k| &k.clips).filter(|c| c.enabled && c.contains(t)).find_map(|c| self.clips.get(&c.id)),
        };
        let layers = || [Some(&self.job), mine, Some(&self.project)].into_iter().flatten();
        for place in &self.places {
            let Some((l, text)) = layers().find_map(|l| Some((l, l.texts[*place].as_ref()?))) else { continue };
            if text.trim().is_empty() {
                continue;
            }
            let size = l.size.or_else(|| layers().find_map(|l| l.size)).unwrap_or(34.0);
            let mut c = base(out.len());
            c.kind = ClipKind::Title;
            c.gen_params.set_text("text", &says.fill(text));
            c.gen_params.set_text("font", "Menlo");
            title(&mut c, "size", [size, 0.0, 0.0, 0.0]);
            lay(&mut c, *place);
            // above the title-safe edge, readable on any picture
            title(&mut c, "box", [1.0, 0.0, 0.0, 0.0]);
            title(&mut c, "box_color", [0.0, 0.0, 0.0, 0.6]);
            title(&mut c, "box_pad", [14.0, 6.0, 0.0, 0.0]);
            out.push(c);
        }
        if let Some(Some(m)) = layers().find_map(|l| l.mark.as_ref()) {
            let mut c = base(out.len());
            let at = Stamp { place: m.place, size: m.size, opacity: m.opacity, margin: 4.0 };
            let found = |f: &str| { let f = abs_path(f); self.pictures.iter().position(|x| Path::new(&x.path) == f) };
            match &m.what {
                What::Picture(f) => {
                    // one that cannot be read is an error of an export (`unread`); where it is only looked at, its name stands for it
                    if let Some(n) = found(f) {
                        c.kind = ClipKind::Media;
                        c.media = media + n as u64;
                        stamp(&mut c, Some(&self.pictures[n]), None, &at, frame);
                    } else {
                        c.kind = ClipKind::Title;
                        stamp(&mut c, None, Some(f), &at, frame);
                    }
                }
                What::Text(text) => {
                    c.kind = ClipKind::Title;
                    stamp(&mut c, None, Some(&says.fill(text)), &at, frame);
                }
            }
            out.push(c);
        }
        out
    }
}
/// Where and how a watermark lies.
pub struct Stamp {
    /// In `PLACES`.
    pub place: usize,
    /// % of the frame's width, % of opacity, distance from the edges in % of the shorter side.
    pub size: f32,
    pub opacity: f32,
    pub margin: f32,
}
/// Makes a clip a watermark: a text, or the picture of a media item, in one of the nine places of a frame.
pub fn stamp(c: &mut Clip, item: Option<&MediaItem>, text: Option<&str>, m: &Stamp, frame: (u32, u32)) {
    if let Some(text) = text {
        c.gen_params.set_text("text", text);
        title(c, "size", [(m.size * 5.0).clamp(8.0, 400.0), 0.0, 0.0, 0.0]);
        title(c, "shadow", [1.0, 0.0, 0.0, 0.0]);
        lay(c, m.place);
        if m.margin != 4.0 {
            let (w, h) = (frame.0.max(1) as f32, frame.1.max(1) as f32);
            let (x, y) = (m.margin / 100.0 * w.min(h) / w, m.margin / 100.0 * w.min(h) / h);
            title(c, "position", [[x, 0.5, 1.0 - x][m.place % 3], [y, 0.5, 1.0 - y][m.place / 3], 0.0, 0.0]);
        }
    } else {
        let v = item.and_then(|i| i.info.video.first());
        let (sw, sh) = v.map_or((1.0, 1.0), |v| (v.width.max(1) as f64, v.height.max(1) as f64));
        let (w, h) = (frame.0.max(1) as f64, frame.1.max(1) as f64);
        let k = (w / sw).min(h / sh);
        let zoom = w * m.size as f64 / 100.0 / (sw * k);
        let (lw, lh) = (sw * k * zoom, sh * k * zoom);
        let edge = w.min(h) * m.margin as f64 / 100.0;
        let at = |i: usize, size: f64, mine: f64| (i as f64 - 1.0) * (size / 2.0 - edge - mine / 2.0).max(0.0);
        let vs = schemas::clip_video();
        for (n, x) in [("zoom", [zoom, zoom]), ("position", [at(m.place % 3, w, lw), at(m.place / 3, h, lh)])] {
            c.video.set(vs, n, [x[0] as f32, x[1] as f32, 0.0, 0.0], None).expect("clips have these parameters");
        }
    }
    c.video.set_f(schemas::clip_video(), "opacity", m.opacity).expect("clips have 'opacity'");
}
fn title(c: &mut Clip, id: &str, v: [f32; 4]) {
    c.gen_params.set(schemas::title(), id, v, None).expect("titles have these parameters");
}
/// A title in one of the nine places.
fn lay(c: &mut Clip, place: usize) {
    let (x, y) = (place % 3, place / 3);
    title(c, "position", [[0.035, 0.5, 0.965][x], [0.05, 0.5, 0.95][y], 0.0, 0.0]);
    title(c, "align", [x as f32, 0.0, 0.0, 0.0]);
    title(c, "valign", [y as f32, 0.0, 0.0, 0.0]);
}
/// What the words stand for on one frame.
struct Words<'a> {
    p: &'a Project,
    s: &'a Sequence,
    t: Time,
    now: &'a str,
    /// The uppermost clip of a file at this time.
    top: Option<(&'a Clip, Option<&'a MediaItem>, TrackKind)>,
}
impl<'a> Words<'a> {
    fn new(p: &'a Project, s: &'a Sequence, t: Time, now: &'a str) -> Words<'a> {
        let solo = s.video.iter().any(|t| t.solo);
        let tracks = s.video.iter().rev().filter(|k| !k.muted && (!solo || k.solo));
        let top = tracks.flat_map(|k| k.clips.iter().map(move |c| (k, c))).find(|(_, c)| c.enabled && c.contains(t) && matches!(c.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam));
        Words { p, s, t, now, top: top.map(|(k, c)| (&**c, p.media.get(&c.media).map(|m| &**m), k.kind)) }
    }
    fn fill(&self, text: &str) -> String {
        let mut out = text.to_string();
        for w in words(text) {
            if TOKENS.contains(&w) {
                out = out.replace(&format!("{{{w}}}"), &self.word(w));
            } else if let Some(v) = self.p.vars.get(w) {
                out = out.replace(&format!("{{{w}}}"), v);
            } else if crate::naming::fields(self.p).contains(w) {
                out = out.replace(&format!("{{{w}}}"), self.top.and_then(|t| t.1).map_or("", |m| m.field(w)));
            }
        }
        out
    }
    fn word(&self, w: &str) -> String {
        let (s, m) = (self.s, self.top.and_then(|t| t.1));
        let meta = |k: &str| m.and_then(|m| m.info.meta.get(k)).cloned().unwrap_or_default();
        match w {
            "timecode" => s.rate.timecode(s.rate.to_frame(self.t + s.start_tc), s.drop_frame),
            "frame" => s.rate.to_frame(self.t).to_string(),
            "timeline" => s.name.clone(),
            "project" => self.p.name.clone(),
            "clip" => self.top.map_or(String::new(), |(c, m, _)| if c.name.is_empty() { m.map_or(String::new(), |m| m.name.clone()) } else { c.name.clone() }),
            "file" => m.map_or(String::new(), |m| file_name(&m.path).to_string()),
            "source_timecode" => self.source_timecode().unwrap_or_default(),
            // what people wrote about the take wins over what the file says
            "scene" | "shot" | "take" | "reel" | "camera" => m.map_or(String::new(), |m| m.field(w).to_string()),
            "shot_date" => meta("date"),
            "note" => m.map_or(String::new(), |m| m.notes.clone()),
            "date" => self.now.split(' ').next().unwrap_or("").into(),
            "time" => self.now.split(' ').nth(1).unwrap_or("").into(),
            k => meta(k),
        }
    }
    fn source_timecode(&self) -> Option<String> {
        let (c, m, kind) = self.top?;
        let m = m?;
        let rate = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate))?;
        let n = m.info.start_tc.unwrap_or(0) + rate.to_frame(self.p.shown(c, kind, self.t).t);
        Some(rate.timecode(n, m.info.drop_frame))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_in_braces() {
        assert_eq!(words("{timecode} {a{b} x {frame}"), ["timecode", "b", "frame"]);
        assert_eq!(unknown_tokens("{timecode} {nope}"), ["nope"]);
        assert!(words("{").is_empty() && words("}{").is_empty() && words("").is_empty());
    }
    #[test]
    fn a_frame_says_where_it_is_from() {
        let mut p = Project { name: "Iceland".into(), ..Default::default() };
        let mut m = MediaItem { name: "C0001.MP4".into(), path: "/card/C0001.MP4".into(), ..Default::default() };
        let rate = FrameRate::new(25, 1);
        m.info.video.push(VideoStream { rate, frames: 250, duration: rate.from_frame(250), width: 1920, height: 1080, ..Default::default() });
        (m.info.duration, m.info.start_tc, m.info.tc_rate) = (rate.from_frame(250), Some(90_000), Some(rate));
        m.info.meta.insert("camera.model".into(), "ILCE-7RM5".into());
        m.info.meta.insert("iso".into(), "800".into());
        let mid = p.add_media(m);
        let c = Clip { id: 900, kind: ClipKind::Media, media: mid, start: rate.from_frame(10), src_in: rate.from_frame(50), dur: rate.from_frame(100), ..Default::default() };
        let s = Sequence { name: "EP01".into(), rate, start_tc: rate.from_frame(25 * 3600), video: vec![Arc::new(Track { id: 901, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() };
        let at = |f: i64, text: &str| Words::new(&p, &s, rate.from_frame(f), "2026-11-25 10:00:00").fill(text);
        assert_eq!(at(20, "{timecode} {frame} {clip} {source_timecode}"), "01:00:00:20 20 C0001.MP4 01:00:02:10");
        assert_eq!(at(20, "{project}/{timeline} {file} {camera} ISO {iso} {date}"), "Iceland/EP01 C0001.MP4 ILCE-7RM5 ISO 800 2026-11-25");
        // where no clip is
        assert_eq!(at(0, "[{clip}{source_timecode}{camera}] {frame} {nope}"), "[] 0 {nope}");
    }
    #[test]
    fn every_mark_has_a_track_and_a_place() {
        let set = ExportSettings { burn_timecode: true, burn_top_left: "{clip}".into(), watermark: "© Pounce".into(), ..Default::default() };
        let (p, s) = (Project::default(), Sequence { rate: FrameRate::new(25, 1), ..Default::default() });
        let m = Marks::of(&set, &p, &s).unwrap();
        let c = m.clips(&p, &s, Time::SECOND, (1920, 1080), 50, 0);
        assert_eq!((m.tracks(), c.len()), (3, 3));
        assert_eq!(c.iter().map(|c| c.id).collect::<Vec<_>>(), [50, 51, 52]);
        assert_eq!(c[1].gen_params.text("text"), "00:00:01:00");
        assert_eq!(c[2].video.float(schemas::clip_video(), "opacity", Time::ZERO), 60.0);
        assert!(Marks::of(&ExportSettings::default(), &p, &s).is_none());
        assert!(problems(&ExportSettings { burn_top: "{nope}".into(), watermark: "/not/there.png".into(), ..Default::default() }).len() == 2);
    }
}
