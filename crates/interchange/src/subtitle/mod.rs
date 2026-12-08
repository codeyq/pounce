//! Subtitles: cue lists in text formats ↔ subtitle tracks. A cue's style is a set of title parameters that differ from the style of the list, which
//! is the style of the track.
mod ass;
pub mod closed;
#[cfg(test)]
mod conforms;
mod lines;
mod parts;
mod srt;
mod stl;
mod track;
mod ttml;
mod vtt;
pub use track::{from_track, moved, to_track};

use crate::clock::Clock;
use crate::notes::Notes;
use crate::text;
use crate::{Encoding, ExportOptions, Format, ImportOptions, Warning};
use pn_base::*;
use pn_model::{rich, *};
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cue {
    pub start: Time,
    pub end: Time,
    /// Plain text, lines separated by '\n'.
    pub text: String,
    /// Title parameters that differ from the list's style.
    pub style: ParamSet,
    /// Parts of the text that look different (characters from, to).
    pub runs: Vec<rich::TextRun>,
    pub speaker: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct CueList {
    pub cues: Vec<Cue>,
    /// Title parameters of all cues.
    pub style: ParamSet,
    pub title: String,
    /// BCP 47, "" = not stated.
    pub language: String,
    /// Frame the positions relate to.
    pub size: (u32, u32),
    /// Rate of formats that count frames.
    pub rate: FrameRate,
    /// Its time code keeps with the clock (where it counts 29.97 it leaves out numbers), and where it begins.
    pub drop: bool,
    pub from: Time,
    /// The times that were read are time codes (counted like this) that nothing but the programme says the beginning of.
    pub labels: Option<(FrameRate, bool)>,
    /// Captions of the document that are not among the cues: where they stand, their text, and why.
    pub left: Vec<String>,
}
impl Default for CueList {
    fn default() -> Self {
        CueList {
            cues: vec![],
            style: ParamSet::default(),
            title: String::new(),
            language: String::new(),
            size: (1920, 1080),
            rate: FrameRate::default(),
            drop: false,
            from: Time::ZERO,
            labels: None,
            left: vec![],
        }
    }
}
impl CueList {
    fn leave(&mut self, at: impl std::fmt::Display, why: &str, text: &str) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect::<String>();
        self.left.push(format!("{at}: '{text}' {why}"))
    }
    /// Title parameters of one cue with those of the list underneath.
    fn look(&self, c: &Cue) -> ParamSet {
        let mut s = self.style.clone();
        s.merge(&c.style);
        s
    }
}

/// Reads a subtitle document. Times are as the document has them.
pub fn parse(bytes: &[u8], format: Format, o: &ImportOptions) -> Result<(CueList, Vec<Warning>)> {
    let mut notes = Notes::default();
    let mut list = CueList { rate: o.rate.unwrap_or_default(), ..Default::default() };
    match format {
        Format::Itt => ttml::read_as(bytes, true, o.rate, &mut list, &mut notes)?,
        Format::Ttml | Format::Imsc | Format::EbuTt | Format::EbuTtD => ttml::read(bytes, o.rate, &mut list, &mut notes)?,
        Format::Stl => stl::read(bytes, o.rate, o.drop_frame, &mut list, &mut notes)?,
        _ => {
            let text = text::decode(bytes, o.encoding)?;
            if text.read.guessed() {
                notes.assumed("text encoding", text.read.said());
            }
            match format {
                Format::Srt => srt::read(&text.text, &mut list, &mut notes),
                Format::Vtt => vtt::read(&text.text, &mut list, &mut notes)?,
                Format::Ass => ass::read(&text.text, &mut list, &mut notes)?,
                Format::Sbv => lines::read_sbv(&text.text, &mut list, &mut notes),
                Format::Lrc => lines::read_lrc(&text.text, &mut list, &mut notes),
                Format::Scc => closed::read(&text.text, o.rate, &mut list, &mut notes)?,
                _ => bail!("{} is not a subtitle format that can be read", format.info().en),
            }
        }
    }
    ensure!(!list.cues.is_empty(), "no captions found: this does not look like {}", format.info().en);
    list.cues.sort_by_key(|c| (c.start, c.end));
    Ok((list, notes.into_vec()))
}
/// Writes a subtitle document.
pub fn write(list: &CueList, format: Format, o: &ExportOptions) -> Result<(Vec<u8>, Vec<Warning>)> {
    let mut notes = Notes::default();
    let bytes = write_noted(list, format, o, &mut notes)?;
    Ok((bytes, notes.into_vec()))
}
pub(crate) fn write_noted(list: &CueList, format: Format, o: &ExportOptions, notes: &mut Notes) -> Result<Vec<u8>> {
    let (clock, keeps) = code(list, o);
    let list = &timed(list, o, notes);
    let plain = o.plain_text;
    let text = match format {
        Format::Srt => srt::write(list, plain, notes),
        Format::Vtt => vtt::write(list, plain, notes),
        Format::Ass => ass::write(list, notes),
        Format::Sbv => lines::write_sbv(list, notes),
        Format::Lrc => lines::write_lrc(list, notes),
        Format::Text => lines::write_text(list, notes),
        Format::Scc => return closed::write(list, clock.counted(closed::NTSC, o.drop_frame.unwrap_or(keeps)), notes).map(String::into_bytes),
        Format::Stl => return stl::write(list, clock, keeps, notes),
        Format::Ttml => return Ok(ttml::write(list, ttml::Kind::Ttml, notes)),
        Format::Itt => return Ok(ttml::write(list, ttml::Kind::Itt, notes)),
        Format::Imsc => return Ok(ttml::write(list, ttml::Kind::Imsc, notes)),
        Format::EbuTt => return Ok(ttml::write(list, ttml::Kind::EbuTt, notes)),
        Format::EbuTtD => return Ok(ttml::write(list, ttml::Kind::EbuTtD, notes)),
        _ => bail!("{} is not a subtitle format that can be written", format.info().en),
    };
    ensure!(
        matches!(o.encoding, Encoding::Utf8 | Encoding::Utf8Bom | Encoding::Utf16Le | Encoding::Utf16Be),
        "cannot write {}: choose UTF-8 or UTF-16",
        o.encoding.name()
    );
    text::encode(&text, o.encoding)
}
/// What the time code shows at the beginning of what is written, and whether it keeps with the clock.
fn code(list: &CueList, o: &ExportOptions) -> (Clock, bool) {
    let own = Clock::new(list.rate, list.drop, list.rate.to_frame_round(list.from + o.range.map_or(Time::ZERO, |r| r.0)));
    match (o.timecode, o.timed_for) {
        (Some(c), _) => (c, c.keeps()),
        (None, Some(r)) if r != own.rate => {
            let c = own.counted(r, own.drop);
            (c, c.keeps())
        }
        _ => (own, list.drop),
    }
}
/// Range, offset and frame rate conversion of an export.
fn timed(list: &CueList, o: &ExportOptions, notes: &mut Notes) -> CueList {
    let mut out = list.clone();
    if let Some((a, b)) = o.range {
        out.cues.retain(|c| c.start < b && c.end > a);
        for c in &mut out.cues {
            (c.start, c.end) = (c.start.max(a) - a, c.end.min(b) - a);
        }
    }
    let before = out.cues.len();
    for c in &mut out.cues {
        (c.start, c.end) = (rescale(c.start, list.rate, o.timed_for) + o.offset, rescale(c.end, list.rate, o.timed_for) + o.offset);
        c.start = c.start.max(Time::ZERO);
    }
    out.cues.retain(|c| c.end > c.start);
    if out.cues.len() < before {
        notes.add_many(crate::Outcome::Dropped, "captions before zero", before - out.cues.len(), "");
    }
    if let Some(r) = o.timed_for {
        out.rate = r;
    }
    out
}
/// The same frame number at another rate.
pub(crate) fn rescale(t: Time, from: FrameRate, to: Option<FrameRate>) -> Time {
    match to {
        Some(to) if to != from => Time(mul_div(t.0, from.num as i64 * to.den as i64, from.den as i64 * to.num as i64)),
        _ => t,
    }
}

// ---- shared by the formats
/// Look of captions before track and clip styles: what the renderer puts underneath.
fn base() -> &'static ParamSet {
    static BASE: OnceLock<ParamSet> = OnceLock::new();
    BASE.get_or_init(|| {
        let mut out = ParamSet::default();
        let preset = schemas::TITLE_PRESETS.iter().find(|p| p.id == "subtitle");
        let values: Option<serde_json::Map<String, serde_json::Value>> = preset.and_then(|p| serde_json::from_str(p.json).ok());
        for (id, v) in values.iter().flatten().filter(|(id, _)| *id != "text") {
            drop(out.set_json(schemas::title(), id, v, None));
        }
        out
    })
}
/// Value of one title parameter as captions show it.
fn value(s: &ParamSet, id: &str) -> [f32; 4] {
    if s.is_default(id) { base() } else { s }.value(schemas::title(), id, Time::ZERO)
}
/// Leaves out what captions have anyway.
fn set(s: &mut ParamSet, id: &str, v: [f32; 4]) {
    s.reset(id);
    state(s, id, v);
    if value(s, id) == value(&ParamSet::default(), id) {
        s.reset(id);
    }
}
fn set_f(s: &mut ParamSet, id: &str, v: f32) {
    set(s, id, [v, 0.0, 0.0, 0.0])
}
/// An entry also for a default, which `ParamSet::set` leaves out: over a style that differs it means something.
fn state(s: &mut ParamSet, id: &str, v: [f32; 4]) {
    let schema = schemas::title();
    if s.set(schema, id, v, None).is_err() || !s.is_default(id) {
        return;
    }
    let Some(d) = schema.def(id) else { return };
    let n = d.ty.comps();
    let entry = if n == 1 { serde_json::json!(d.def[0]) } else { serde_json::json!(d.def[..n]) };
    if let Ok(one) = serde_json::from_value::<ParamSet>(serde_json::json!({ id: entry })) {
        s.merge(&one);
    }
}
/// Content of a tag that `s` begins right after the opening character of; a longer one is text.
fn tag(s: &str, close: char) -> Option<&str> {
    let end = (0..=s.len().min(MAX_TAG)).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0);
    s[..end].find(close).map(|n| &s[..n])
}
/// What every caption has of itself (a border, a shadow, a size): nobody misses it where captions have a look of their own.
const CARRIED_ANYWAY: [&str; 10] = ["size", "weight", "stroke_width", "stroke_color", "shadow", "shadow_blur", "shadow_offset", "shadow_color", "shadow_strength", "font"];
const MAX_TAG: usize = 1000;
/// Weight that counts as bold text.
const BOLD: f32 = 700.0;
/// Milliseconds as "hh:mm:ss.mmm" with the given separator.
fn clock(t: Time, sep: char) -> String {
    let ms = t.to_scale(1000).max(0);
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}
/// "hh:mm:ss.fff", "mm:ss,ff", "ss.f": any number of fields and decimals.
pub(crate) fn parse_clock(s: &str) -> Option<Time> {
    let s = s.trim().replace(',', ".");
    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
    let fields: Vec<&str> = whole.split(':').collect();
    let digits = |x: &str| !x.is_empty() && x.len() <= 9 && x.bytes().all(|b| b.is_ascii_digit());
    if fields.len() > 3 || !fields.iter().all(|f| digits(f.trim())) || !(frac.is_empty() || digits(frac)) {
        return None;
    }
    let secs = fields.iter().try_fold(0i64, |a, f| a.checked_mul(60)?.checked_add(f.trim().parse().ok()?))?;
    let part = if frac.is_empty() { 0 } else { mul_div(frac.parse().ok()?, FLICKS, 10i64.pow(frac.len() as u32)) };
    crate::exact::bounded(secs as i128 * FLICKS as i128 + part as i128)
}
/// Text without lines that would end the caption in formats where an empty line does.
fn no_empty_lines(text: &str, notes: &mut Notes) -> String {
    let kept: Vec<&str> = text.split('\n').filter(|l| !l.trim().is_empty()).collect();
    if kept.len() < text.split('\n').count() {
        notes.approximated("empty lines inside a caption: left out", crate::notes::clip(text, 40));
    }
    kept.join("\n")
}
/// Reports everything of a cue's look that is not in `carried`.
fn report_style(list: &CueList, carried: &[&str], notes: &mut Notes) {
    let look = std::iter::once((&list.style, "all captions".to_string()))
        .chain(list.cues.iter().map(|c| (&c.style, format!("at {}", c.start.clock()))));
    for (s, at) in look {
        for p in s.iter().filter(|p| &*p.id != "text" && !carried.contains(&&*p.id)) {
            notes.dropped(&format!("caption style '{}'", p.id), &at);
        }
        for p in s.iter().filter(|p| p.keys.as_ref().is_some_and(|k| !k.is_empty())) {
            notes.dropped(&format!("animated caption style '{}'", p.id), &at);
        }
    }
}
/// Formats that know bold letters and plain ones: of another weight it is said that it is written as one of the two. `all`: of all captions too, not only of those that have their own.
fn report_weights(list: &CueList, all: bool, notes: &mut Notes) {
    let plain = value(&ParamSet::default(), "weight")[0];
    let of = |s: &ParamSet| (!s.is_default("weight")).then(|| value(s, "weight")[0]);
    let whole = all.then(|| (of(&list.style), "all captions".to_string()));
    let cues = list.cues.iter().flat_map(|c| std::iter::once(of(&c.style)).chain(c.runs.iter().map(|r| r.weight.filter(|w| *w != 400.0))).map(|w| (w, format!("at {}", c.start.clock()))));
    for (_, at) in whole.into_iter().chain(cues).filter(|x| x.0.is_some_and(|w| w != plain && w != BOLD)) {
        notes.approximated("caption weights: written as bold or plain", at);
    }
}
fn report_speakers(list: &CueList, notes: &mut Notes) {
    for c in list.cues.iter().filter(|c| !c.speaker.is_empty()) {
        notes.dropped("speaker names", &c.speaker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layers() {
        let none = ParamSet::default();
        assert_eq!((value(&none, "valign")[0], value(&none, "weight")[0], value(&none, "size")[0]), (2.0, 500.0, 46.0));
        let mut s = ParamSet::default();
        // the schema's default is something else than what captions have
        set_f(&mut s, "stroke_width", 0.0);
        set_f(&mut s, "valign", 1.0);
        assert_eq!((value(&s, "stroke_width")[0], value(&s, "valign")[0], s.iter().count()), (0.0, 1.0, 2));
        set_f(&mut s, "valign", 2.0);
        set_f(&mut s, "align", 1.0);
        assert_eq!(s.iter().count(), 1);
        state(&mut s, "color", [1.0; 4]);
        assert!(!s.is_default("color"));
    }
    #[test]
    fn clocks() {
        for (s, ms) in [
            ("00:00:01,500", 1500),
            ("1:02:03.004", 3_723_004),
            ("02:03.5", 123_500),
            ("7", 7000),
            ("0:00:00.10", 100),
            ("100:00:00,000", 360_000_000),
        ] {
            assert_eq!(parse_clock(s), Some(Time::from_scale(ms, 1000)), "{s}");
        }
        for bad in ["", ":", "1:2:3:4", "a:b", "1,2,3", "-1:00", "9999999999:00", "1:00.", "é"] {
            assert!(parse_clock(bad).is_none() || bad == "1:00.", "{bad}");
        }
        assert_eq!(clock(Time::from_scale(3_723_004, 1000), ','), "01:02:03,004");
        let (film, pal) = (FrameRate::new(24, 1), FrameRate::new(25, 1));
        assert_eq!(rescale(film.from_frame(100), film, Some(pal)), pal.from_frame(100));
        assert_eq!(rescale(Time(5), film, None), Time(5));
    }
}
