//! Subtitles of a timeline as a package for cinemas or a master has them (`pn_media::captions`): where they stand, how large they are, their colours, what is
//! slanted, bold or underlined, their border or shadow, how they come and go, and their font. What of their look such a package cannot say is told.
use crate::export::{ExportSettings, Fit};
use pn_base::*;
use pn_media::captions::{Align, Cue, Line, Shadow, Span};
use pn_model::*;
use pn_render::text_ffi::Face;
use pn_render::titles;
use std::collections::BTreeSet;
use std::sync::Arc;

/// What a job gets of them.
#[derive(Default)]
pub struct Captions {
    /// In frames of the composition.
    pub cues: Vec<Cue>,
    /// A cinema's font.
    pub font: Option<Arc<Vec<u8>>>,
    pub notes: Vec<String>,
}
/// The frame that is written, and the timeline's picture in it: pixels of it a pixel of the timeline, and where that begins.
struct Place {
    w: f64,
    h: f64,
    k: [f64; 2],
    at: [f64; 2],
}
impl Place {
    fn new(s: &ExportSettings, seq: &Sequence) -> Place {
        let (w, h) = s.frame_size(seq);
        let (w, h, sw, sh) = (w as f64, h as f64, seq.width.max(1) as f64, seq.height.max(1) as f64);
        let k = match s.fit {
            Fit::Stretch => [w / sw, h / sh],
            Fit::Fill => [(w / sw).max(h / sh); 2],
            _ => [(w / sw).min(h / sh); 2],
        };
        Place { w, h, k, at: [0.5 * (w - sw * k[0]), 0.5 * (h - sh * k[1])] }
    }
    fn x(&self, x: f32) -> f64 {
        (x as f64 * self.k[0] + self.at[0]) / self.w
    }
    fn y(&self, y: f32) -> f64 {
        (y as f64 * self.k[1] + self.at[1]) / self.h
    }
}
fn byte(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}
/// The first subtitle track that shows something, as `subtitles::tracks` has it. `rate`: that of the composition.
pub fn of(seq: &Sequence, range: (i64, i64), s: &ExportSettings, rate: FrameRate) -> Result<Captions> {
    let (a, b) = (seq.rate.from_frame(range.0), seq.rate.from_frame(range.1));
    let inside = |c: &&ClipRef| c.enabled && c.kind == ClipKind::Title && c.end() > a && c.start < b;
    let Some(t) = seq.subs.iter().find(|t| !t.muted && t.clips.iter().any(|c| inside(&c))) else { return Ok(Captions::default()) };
    let cinema = s.dcp.on();
    let place = Place::new(s, seq);
    let each = rate == seq.rate || s.pace(seq).is_some();
    let frame = |t: Time| if each { seq.rate.to_frame_round(t) - range.0 } else { ((t - a).secs() * rate.fps()).round() as i64 };
    let (mut out, mut lost) = (Captions::default(), BTreeSet::new());
    let mut fonts: Vec<((String, u16), usize)> = vec![];
    for c in t.clips.iter().filter(inside) {
        let p = titles::params(seq, c);
        let sc = schemas::title();
        let (f, on, v) = (|id: &str| p.float(sc, id, Time::ZERO), |id: &str| p.float(sc, id, Time::ZERO) > 0.5, |id: &str| p.value(sc, id, Time::ZERO));
        let m = titles::measure(seq, c, c.start, seq.width, seq.height);
        let text = c.gen_params.text("text");
        let weight = f("weight") as u16;
        let font = (p.text("font").to_string(), weight);
        match fonts.iter_mut().find(|x| x.0 == font) {
            Some(x) => x.1 += text.len(),
            None => fonts.push((font.clone(), text.len())),
        }
        // the size of the letters as they are drawn (a frame may have made them smaller): a line is 1.2 of them
        let (runs, read) = looks(c, text);
        let of_line = |l: &titles::LineBounds| if m.vertical { l.rect.w } else { l.rect.h } as f64 / 1.2;
        let most = |l: &titles::LineBounds| runs.iter().filter(|r| r.from < l.end && l.start < r.to).map(|r| r.size).fold(0.0f32, f32::max).max(if runs.iter().any(|r| r.from <= l.start && l.end <= r.to) { 0.0 } else { 1.0 });
        let em = m.lines.first().map_or(0.0, |l| of_line(l) / most(l).max(0.05) as f64);
        let size = em * place.k[1] / place.h;
        let align = match f("align") as u8 {
            0 | 3 => Align::Left,
            2 => Align::Right,
            _ => Align::Center,
        };
        let span = |text: &str, r: Option<&Look>, ruby: &str| Span {
            ruby: ruby.into(),
            spacing: f("tracking") as f64 / 1000.0,
            text: if on("uppercase") { text.to_uppercase() } else { text.to_string() },
            italic: r.and_then(|r| r.italic).unwrap_or(on("italic")),
            // (a cinema's font is of the weight that the subtitles have)
            bold: r.and_then(|r| r.weight).is_some_and(|w| w >= weight + 150) || !cinema && weight >= 700 && r.and_then(|r| r.weight).is_none_or(|w| w >= 600),
            underline: r.is_some_and(|r| r.underline),
            colour: byte(r.and_then(|r| r.colour).unwrap_or(v("color"))),
            size: size * r.map_or(1.0, |r| r.size) as f64,
        };
        let lines = m.lines.iter().filter_map(|l| {
            let (from, to) = (l.start, l.end.min(text.len()));
            let mut spans: Vec<Span> = vec![];
            let mut at = from;
            while at < to {
                let r = runs.iter().find(|r| r.from <= at && at < r.to);
                let said = read.iter().find(|r| r.0 == at);
                // (to where the next one begins that looks different, or is read)
                let next = runs.iter().flat_map(|r| [r.from, r.to]).chain(read.iter().map(|r| r.0)).filter(|x| *x > at).min().unwrap_or(to);
                let end = said.map_or(next, |r| r.1).min(to);
                spans.push(span(text.get(at..end)?.trim_matches(['\n', '\r']), r, said.map_or("", |r| &r.2)));
                at = end;
            }
            // (spaces at the ends of a line have no place)
            if let Some(s) = spans.first_mut() {
                s.text = s.text.trim_start().into();
            }
            if let Some(s) = spans.last_mut() {
                s.text = s.text.trim_end().into();
            }
            spans.retain(|s| !s.text.is_empty());
            let r = &l.rect;
            let x = match align {
                _ if m.vertical => l.baseline,
                Align::Left => r.x,
                Align::Center => r.x + 0.5 * r.w,
                Align::Right => r.x + r.w,
            };
            let y = if m.vertical { r.y } else { l.baseline };
            (!spans.is_empty()).then(|| Line { spans, align, x: place.x(x), y: place.y(y), vertical: m.vertical })
        });
        let lines: Vec<Line> = lines.collect();
        let points = f("size").max(1.0) as f64;
        let border = (f("stroke_width") > 0.0).then(|| (byte(v("stroke_color")), f("stroke_width") as f64 / points));
        let shadow = on("shadow").then(|| {
            let o = v("shadow_offset");
            Shadow { colour: byte(v("shadow_color")), offset: [o[0] as f64 / points, o[1] as f64 / points], blur: f("shadow_blur") as f64 / points }
        });
        let fade = |anim: &str, dur: &str, own: Time| {
            let t = if choice(&p, anim) == "fade" { f(dur) as f64 } else { 0.0 };
            (t.max(own.secs()) * rate.fps()).round() as i64
        };
        let cue = Cue {
            from: frame(c.start.max(a)),
            to: frame(c.end().min(b)),
            border,
            shadow,
            fade: (fade("anim_in", "anim_in_dur", c.fade_in), fade("anim_out", "anim_out_dur", c.fade_out)),
            font: font.0,
            field: on("box").then(|| byte(v("box_color"))),
            lines,
        };
        // ---- what is not said
        let mut gone = |yes: bool, what: &'static str| {
            if yes {
                lost.insert(what);
            }
        };
        gone(cinema && cue.border.is_some() && cue.shadow.is_some(), "the shadow beside a border");
        gone(cinema && cue.field.is_some(), "the background");
        gone(!cinema && cue.fade != (0, 0), "fades");
        gone(cue.lines.len() > 6, "lines from the seventh on");
        for (id, what) in [("glow", "the glow"), ("inner", "the inner shadow"), ("bevel", "the bevel"), ("line", "the accent line"), ("d3", "letters in space")] {
            gone(on(id), what);
        }
        gone(choice(&p, "fill") != "solid", "the gradient");
        gone(f("stroke2_width") > 0.0 || f("stroke3_width") > 0.0, "the second border");
        gone(f("tracking") != 0.0 && !(cinema && s.dcp.dcp_standard == crate::export::DcpStandard::Smpte), "the tracking");
        let moves = |id: &str, still: &[&str]| !still.contains(&choice(&p, id));
        gone(moves("anim_in", &["none", "fade"]) || moves("anim_out", &["none", "fade"]) || moves("anim_hold", &["none"]) || moves("word_anim", &["none"]) || moves("roll", &["none"]), "animations");
        gone(choice(&p, "path") != "none", "the path");
        gone(pn_interchange::subtitle::moved(c) && c.video.iter().any(|v| !c.video.is_off(&v.id)), "the transform of single subtitles");
        gone(c.fx.iter().any(|e| e.enabled), "effects");
        gone(c.runs.iter().any(|r| !r.font.is_empty()), "the fonts of single words");
        gone(c.runs.iter().any(|r| r.highlight.is_some() || r.strike == Some(true) || r.emphasis == Some(true) || r.baseline.is_some() || !r.image.is_empty()), "marks of single words");
        out.cues.push(cue);
    }
    if cinema {
        fonts.sort_by_key(|x| std::cmp::Reverse(x.1));
        if fonts.iter().any(|x| x.0.0 != fonts[0].0.0) {
            lost.insert("the fonts of single subtitles");
        }
        let used: BTreeSet<char> = out.cues.iter().flat_map(|c| &c.lines).flat_map(|l| &l.spans).flat_map(|s| s.text.chars()).collect();
        let (font, note) = font(&s.dcp.subtitle_font, &fonts[0].0, &used, &t.language)?;
        out.font = Some(Arc::new(font));
        out.notes.extend(note);
    }
    if !lost.is_empty() {
        let all: Vec<&str> = lost.into_iter().collect();
        out.notes.push(format!("subtitles: {} cannot say it, left out: {}", if cinema { "a DCP (ST 428-7)" } else { "an IMF master (IMSC 1.1)" }, all.join(", ")));
    }
    Ok(out)
}
fn choice(p: &ParamSet, id: &str) -> &'static str {
    let Some(d) = schemas::title().def(id) else { return "" };
    d.choices.get(p.float(schemas::title(), id, Time::ZERO).round().max(0.0) as usize).copied().unwrap_or("")
}
/// Bytes of a text that look different.
struct Look {
    from: usize,
    to: usize,
    italic: Option<bool>,
    weight: Option<u16>,
    underline: bool,
    colour: Option<[f32; 4]>,
    size: f32,
}
/// And those that are read: from, to, how.
type Read = Vec<(usize, usize, String)>;
fn looks(c: &Clip, text: &str) -> (Vec<Look>, Read) {
    let at: Vec<usize> = text.char_indices().map(|x| x.0).chain([text.len()]).collect();
    let byte = |c: u32| at[(c as usize).min(at.len() - 1)];
    let own: Vec<rich::TextRun> = c.runs.iter().filter(|r| r.from < r.to && r.ruby.is_empty()).cloned().collect();
    let all = rich::normal(&own, at.len() as u32 - 1);
    let read = c.runs.iter().filter(|r| r.from < r.to && !r.ruby.is_empty()).map(|r| (byte(r.from), byte(r.to), r.ruby.clone())).collect();
    let looks = all
        .into_iter()
        .map(|r| Look {
            from: byte(r.from),
            to: byte(r.to),
            italic: r.italic,
            weight: r.weight.map(|w| w as u16),
            underline: r.underline == Some(true),
            colour: r.color,
            size: r.size.filter(|s| s.is_finite()).map_or(1.0, |s| s.clamp(0.05, 20.0)),
        })
        .collect();
    (looks, read)
}
/// Fonts of macOS that stand for one that cannot be embedded, or has not all letters.
const OTHERS: [&str; 4] = ["Heiti SC", "Heiti TC", "Helvetica Neue", "Arial Unicode MS"];
/// The font file of a cinema's subtitles: the one that the job names, else the timeline's own; where that may not be embedded or lacks letters, one that
/// may and has them, and what is said of it.
fn font(file: &str, own: &(String, u16), used: &BTreeSet<char>, language: &str) -> Result<(Vec<u8>, Option<String>)> {
    use pn_media::font as f;
    let some = |m: &[char]| m.iter().take(8).collect::<String>();
    if !file.is_empty() {
        let path = abs_path(file);
        let d = pn_base::bounded::read(&path, pn_base::bounded::DOCUMENT).with_context(|| format!("no subtitle font at {file}"))?;
        let gone = f::read(&d).map(|t| f::missing(&t, used)).with_context(|| format!("{file} is no font"))?;
        ensure!(gone.is_empty(), "the subtitle font {file} has no {}: choose one that has every letter", some(&gone));
        return Ok((d, None));
    }
    let (face, _) = Face::resolve(&own.0, own.1, false, 1000.0);
    let mut why = String::new();
    let all: String = used.iter().collect();
    let others = OTHERS.iter().map(|n| Face::resolve(n, own.1, false, 1000.0)).filter(|x| x.1).map(|x| x.0);
    for (k, x) in [face.clone(), face.fallback(&all, language)].into_iter().chain(others).enumerate() {
        let t = x.tables(&f::TABLES);
        let gone = f::missing(&t, used);
        let said = match f::refused(&t) {
            Some(w) => w.to_string(),
            None if !gone.is_empty() => format!("has no {}", some(&gone)),
            None => match f::file(&t, used) {
                Ok(d) => {
                    let note = (k > 0 && x.name() != face.name()).then(|| format!("subtitles: their font {} {why}, {} takes its place; subtitle_font names another", face.family_name(), x.family_name()));
                    return Ok((d, note));
                }
                Err(e) => e,
            },
        };
        if k == 0 {
            why = said;
        }
    }
    bail!("the font of the subtitles, {}, {why}, and no other one of this Mac will do: choose a font file (subtitle_font)", face.family_name())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Words that look different, and those with a reading, are pieces of their own: in order, nothing lost and nothing twice.
    #[test]
    fn words_keep_their_own_look() {
        let r = FrameRate::new(25, 1);
        let mut c = Clip { id: 2, kind: ClipKind::Title, start: r.from_frame(0), dur: r.from_frame(48), ..Default::default() };
        c.gen_params.set_text("text", "富士山 is red");
        c.runs = vec![
            rich::TextRun { from: 0, to: 2, ruby: "ふじ".into(), ..Default::default() },
            rich::TextRun { from: 7, to: 10, color: Some([1.0, 0.0, 0.0, 1.0]), italic: Some(true), ..Default::default() },
        ];
        let t = Track { id: 1, kind: TrackKind::Subtitle, clips: vec![Arc::new(c)], ..Default::default() };
        let seq = Sequence { rate: r, width: 1920, height: 1080, subs: vec![Arc::new(t)], ..Default::default() };
        let mut s = ExportSettings { embed_subtitles: true, ..Default::default() };
        s.dcp.package = crate::export::PackageKind::Imf;
        let x = of(&seq, (0, 48), &s, r).unwrap();
        let got: Vec<_> = x.cues[0].lines[0].spans.iter().map(|s| (s.text.as_str(), s.ruby.as_str(), s.italic, s.colour)).collect();
        assert_eq!(got, [("富士", "ふじ", false, [255; 4]), ("山 is ", "", false, [255; 4]), ("red", "", true, [255, 0, 0, 255])]);
    }
    /// Subtitles stay on their frames where every frame is shown once at another rate; where the time stays, they are where it is. (An hour and a half in,
    /// 0.1 % is 130 frames.)
    #[test]
    fn subtitles_stay_on_their_frames() {
        let r = FrameRate::new(24000, 1001);
        let mut c = Clip { id: 2, kind: ClipKind::Title, start: r.from_frame(130_000), dur: r.from_frame(48), ..Default::default() };
        c.gen_params.set_text("text", "Late");
        let t = Track { id: 1, kind: TrackKind::Subtitle, clips: vec![Arc::new(c)], ..Default::default() };
        let seq = Sequence { rate: r, width: 1920, height: 1080, subs: vec![Arc::new(t)], ..Default::default() };
        let film = FrameRate::new(24, 1);
        let mut s = ExportSettings { rate: Some(film), rate_change: crate::export::RateChange::Frames, embed_subtitles: true, ..Default::default() };
        s.dcp.package = crate::export::PackageKind::Imf;
        let at = |s: &ExportSettings| of(&seq, (100, 131_000), s, film).map(|c| (c.cues[0].from, c.cues[0].to)).unwrap();
        assert_eq!(at(&s), (129_900, 129_948));
        s.rate_change = crate::export::RateChange::Time;
        assert_eq!(at(&s), (130_030, 130_078));
    }
}
