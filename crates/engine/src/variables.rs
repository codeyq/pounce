//! Words that stand for something: "{clip} {scene}-{take|upper} {index:3}". The same in names of clips, media and files, in titles and reports.
//! A word that means nothing is an error that names the words there are; nothing is left standing in braces by accident.
use pn_base::*;
use pn_model::*;

/// What a template is filled for; whatever is not given has no words.
#[derive(Copy, Clone, Default)]
pub struct Scope<'a> {
    pub project: Option<&'a Project>,
    pub timeline: Option<&'a Sequence>,
    pub clip: Option<&'a Clip>,
    pub media: Option<&'a MediaItem>,
    /// Counts from here.
    pub index: i64,
    pub count: i64,
    /// Seconds since 1970, for {date} and {time}.
    pub now: u64,
}
/// Every word, what it needs, and what it says.
pub const WORDS: &[(&str, &str, &str)] = &[
    ("project", "project", "name of the project"),
    ("timeline", "timeline", "name of the timeline"),
    ("rate", "timeline", "frames per second"),
    ("size", "timeline", "3840x2160"),
    ("width", "timeline", "width of the picture"),
    ("height", "timeline", "height of the picture"),
    ("clip", "clip", "name of the clip"),
    ("track", "clip", "V1, A2"),
    ("tc", "clip", "timecode where the clip begins in the timeline"),
    ("tc_out", "clip", "timecode where it ends"),
    ("frame", "clip", "frame where it begins, from 0"),
    ("frames", "clip", "length in frames"),
    ("duration", "clip", "length in seconds"),
    ("src_tc", "clip", "timecode of its first frame in the recording"),
    ("src_tc_out", "clip", "timecode after its last frame in the recording"),
    ("speed", "clip", "speed in percent"),
    ("label", "clip or media", "label colour"),
    ("note", "clip or media", "note"),
    ("media", "media", "name of the media item"),
    ("file", "media", "file name without its extension"),
    ("ext", "media", "extension of the file"),
    ("folder", "media", "folder the file is in"),
    ("bin", "media", "bin the item is in"),
    ("reel", "media", "reel"),
    ("scene", "media", "scene"),
    ("shot", "media", "shot"),
    ("take", "media", "take"),
    ("camera", "media", "camera"),
    ("lens", "media", "lens"),
    ("iso", "media", "ISO"),
    ("space", "media", "colour space"),
    ("shot_date", "media", "day of the recording, 20260903"),
    ("rating", "media", "0 to 5, -1 rejected"),
    ("keywords", "media", "keywords"),
    ("index", "", "1, 2, 3 …; {index:3} = 001"),
    ("count", "", "how many there are"),
    ("date", "", "today, 20261125"),
    ("time", "", "now, 1430"),
];
/// What can be done with a value: {clip|upper}.
pub const MODIFIERS: &[(&str, &str)] = &[("upper", "ABC"), ("lower", "abc"), ("title", "Abc"), ("file", "what a file name may not have becomes _"), ("trim", "without spaces around"), ("or:…", "this when there is nothing")];

fn label(l: LabelColor) -> String {
    serde_json::to_value(l).ok().and_then(|v| v.as_str().map(str::to_string)).filter(|s| s != "none").unwrap_or_default()
}
fn compact(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
/// Frame of the recording and its rate, for source timecode.
fn source_tc(m: &MediaItem, t: Time) -> String {
    let r = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).unwrap_or_default();
    r.timecode(m.info.start_tc.unwrap_or(0) + r.to_frame(t), m.info.drop_frame)
}
fn value(word: &str, s: &Scope) -> Option<String> {
    // a clip knows its media
    let media = s.media.or_else(|| s.project?.media.get(&s.clip?.media).map(|m| &**m));
    let q = s.timeline;
    let c = s.clip;
    let tc = |t: Time| q.map(|q| q.rate.timecode(q.rate.to_frame(t + q.start_tc), q.drop_frame));
    let name = |p: &str| file_stem(p).to_string();
    let today = || sys::local_time(s.now as i64);
    Some(match word {
        "project" => s.project?.name.clone(),
        "timeline" => q?.name.clone(),
        "rate" => q?.rate.to_string(),
        "size" => format!("{}x{}", q?.width, q?.height),
        "width" => q?.width.to_string(),
        "height" => q?.height.to_string(),
        "clip" => c?.name.clone(),
        "track" => {
            let id = c?.id;
            q?.find(id).map(|f| q.map_or(String::new(), |q| q.track_label(f.0.id)))?
        }
        "tc" => tc(c?.start)?,
        "tc_out" => tc(c?.end())?,
        "frame" => q?.rate.to_frame(c?.start).to_string(),
        "frames" => (q?.rate.to_frame_round(c?.dur)).to_string(),
        "duration" => compact(c?.dur.secs()),
        "src_tc" => source_tc(media?, c?.source_range().0),
        "src_tc_out" => source_tc(media?, c?.source_range().1),
        "speed" => compact(c?.speed_at(c?.start) * 100.0),
        "label" => c.map(|c| label(c.label)).filter(|l| !l.is_empty()).or_else(|| media.map(|m| label(m.label)))?,
        "note" => c.map(|c| c.note.clone()).filter(|n| !n.is_empty()).or_else(|| media.map(|m| m.notes.clone()))?,
        "media" => media?.name.clone(),
        "file" => name(&media?.path),
        "ext" => file_ext(&media?.path),
        "folder" => std::path::Path::new(&media?.path).parent()?.file_name()?.to_string_lossy().into_owned(),
        "bin" => {
            let b = media?.bin;
            s.project?.bins.iter().find(|x| x.id == b).map(|x| x.name.clone()).unwrap_or_default()
        }
        "lens" => media?.info.meta.get("lens").cloned().unwrap_or_default(),
        "iso" => media?.info.meta.get("iso").cloned().unwrap_or_default(),
        "space" => match (c, s.project) {
            (Some(c), Some(p)) if c.input.is_own() => p.read_by(c)?.color_space().to_string(),
            _ => media?.color_space().to_string(),
        },
        "shot_date" => {
            let m = &media?.info.meta;
            let d = m.get("date").or_else(|| m.get("creation_time")).cloned().unwrap_or_default();
            d.chars().take(10).filter(char::is_ascii_digit).collect()
        }
        "rating" => media?.rating.to_string(),
        "keywords" => media?.keywords.join(" "),
        "reel" | "scene" | "shot" | "take" | "camera" => media?.field(word).to_string(),
        "index" => s.index.to_string(),
        "count" => s.count.to_string(),
        "date" => today().split(' ').next().unwrap_or("").replace('-', ""),
        "time" => today().split_once(' ').map_or(String::new(), |t| t.1.replace(':', "").chars().take(4).collect()),
        w => {
            if let Some(v) = s.project.and_then(|p| p.vars.get(w)) {
                return Some(v.clone());
            }
            return media.and_then(|m| m.fields.get(w)).cloned().or_else(|| {
                // a field that other media of the project have is empty here
                let known = s.project.is_some_and(|p| p.media.values().any(|m| m.fields.contains_key(w)));
                (known && media.is_some()).then(String::new)
            });
        }
    })
}
fn modify(v: String, m: &str) -> Result<String> {
    Ok(match m.split_once(':') {
        Some(("or", x)) => {
            if v.trim().is_empty() { x.to_string() } else { v }
        }
        _ => match m {
            "upper" => v.to_uppercase(),
            "lower" => v.to_lowercase(),
            "title" => {
                let mut up = true;
                v.chars()
                    .flat_map(|c| {
                        let o: Vec<char> = if up { c.to_uppercase().collect() } else { c.to_lowercase().collect() };
                        up = !c.is_alphanumeric();
                        o
                    })
                    .collect()
            }
            "file" => crate::carry::clean(&v),
            "trim" => v.trim().to_string(),
            _ => bail!("'{m}' is nothing that can be done with a value; there is {}", MODIFIERS.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")),
        },
    })
}
/// Fills a template. "{{" and "}}" are braces.
pub fn expand(template: &str, s: &Scope) -> Result<String> {
    let mut out = String::new();
    let mut it = template.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        match c {
            '{' if it.peek().is_some_and(|x| x.1 == '{') => {
                it.next();
                out.push('{');
            }
            '}' if it.peek().is_some_and(|x| x.1 == '}') => {
                it.next();
                out.push('}');
            }
            '{' => {
                let rest = &template[i + 1..];
                let end = rest.find('}').with_context(|| format!("'{{' at {} is never closed", i + 1))?;
                let body = &rest[..end];
                let mut parts = body.split('|');
                let head = parts.next().unwrap_or("").trim();
                let (word, width) = match head.split_once(':') {
                    Some((w, n)) => (w, n.parse::<usize>().ok().filter(|n| (1..=12).contains(n)).with_context(|| format!("'{{{head}}}': the number of digits is 1 to 12"))?),
                    None => (head, 0),
                };
                let known = || WORDS.iter().any(|w| w.0 == word);
                let mut v = match value(word, s) {
                    Some(v) => v,
                    None if known() => bail!("'{{{word}}}' has no meaning here: it needs a {}", WORDS.iter().find(|w| w.0 == word).map_or("", |w| w.1)),
                    None => bail!("there is no word '{{{word}}}'. Words: {}", words(s).join(", ")),
                };
                if width > 0 {
                    let (sign, digits) = v.strip_prefix('-').map_or(("", v.as_str()), |d| ("-", d));
                    ensure!(!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) || word == "index", "'{{{head}}}': '{v}' is not a number");
                    v = format!("{sign}{}{digits}", "0".repeat(width.saturating_sub(digits.len())));
                }
                for m in parts {
                    v = modify(v, m.trim_start())?;
                }
                out.push_str(&v);
                while it.peek().is_some_and(|x| x.0 <= i + 1 + end) {
                    it.next();
                }
            }
            '}' => bail!("'}}' at {} closes nothing; a brace is written as '}}}}'", i + 1),
            c => out.push(c),
        }
    }
    Ok(out)
}
/// Every word that means something here, those of one's own last.
pub fn words(s: &Scope) -> Vec<String> {
    let mut v: Vec<String> = WORDS.iter().map(|w| w.0.to_string()).collect();
    if let Some(p) = s.project {
        let mut own: Vec<String> = p.vars.keys().cloned().chain(p.media.values().flat_map(|m| m.fields.keys().cloned())).collect();
        own.sort();
        own.dedup();
        own.retain(|o| !v.contains(o));
        v.extend(own);
    }
    v
}
/// A name that a word can have.
pub fn is_word(w: &str) -> bool {
    !w.is_empty() && w.len() <= 40 && w.chars().next().is_some_and(|c| c.is_alphabetic()) && w.chars().all(|c| c.is_alphanumeric() || c == '_')
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn a_table_of_templates() {
        let r = FrameRate::new(25, 1);
        let mut p = Project { name: "Film".into(), ..Default::default() };
        p.vars.insert("client".into(), "ACME".into());
        let mut m = MediaItem { name: "A001".into(), path: "/cards/A001_C003.mov".into(), rating: 4, keywords: vec!["sea".into(), "dawn".into()], ..Default::default() };
        m.info.start_tc = Some(90_000);
        m.info.tc_rate = Some(r);
        m.info.reel = "A001".into();
        m.info.meta.insert("slate.scene".into(), "12".into());
        m.info.meta.insert("camera.model".into(), "NIKON Z f".into());
        m.info.meta.insert("date".into(), "2026-09-03T06:00:00".into());
        m.fields.insert("take".into(), "3b".into());
        m.fields.insert("mood".into(), "calm".into());
        m.info.video.push(VideoStream { rate: r, ..Default::default() });
        let mid = p.add_media(m);
        p.add_media(MediaItem { path: "/other.mov".into(), fields: [("weather".to_string(), "rain".to_string())].into(), ..Default::default() });
        let c = Clip { id: p.new_id(), media: mid, name: "wide shot".into(), start: r.from_frame(50), dur: r.from_frame(30), src_in: r.from_frame(10), speed: 2.0, ..Default::default() };
        let t = Track { id: p.new_id(), clips: vec![Arc::new(c.clone())], ..Default::default() };
        let sid = p.add_sequence(Sequence { name: "EP01/cut".into(), rate: r, width: 1920, height: 1080, start_tc: Time::SECOND * 3600, video: vec![Arc::new(t)], ..Default::default() });
        let q = p.seq(sid).unwrap().clone();
        let s = Scope { project: Some(&p), timeline: Some(&q), clip: Some(&c), index: 7, count: 12, now: 1_790_000_000, ..Default::default() };
        for (t, want) in [
            ("", ""),
            ("plain 文字", "plain 文字"),
            ("{project} {timeline}", "Film EP01/cut"),
            ("{timeline|file}", "EP01_cut"),
            ("{clip|upper}", "WIDE SHOT"),
            ("{clip|title}", "Wide Shot"),
            ("{scene}-{take}", "12-3b"),
            ("{take|upper}", "3B"),
            ("{reel} {file}.{ext} {folder}", "A001 A001_C003.mov cards"),
            ("{camera}", "NIKON Z f"),
            ("{index:3}/{count}", "007/12"),
            ("{index}", "7"),
            ("{tc} {tc_out}", "01:00:02:00 01:00:03:05"),
            ("{src_tc} {src_tc_out}", "01:00:00:10 01:00:02:20"),
            ("{frame:6} {frames} {duration}", "000050 30 1.2"),
            ("{track} {speed}%", "V1 200%"),
            ("{rate} {size} {width}", "25 1920x1080 1920"),
            ("{rating} {keywords}", "4 sea dawn"),
            ("{shot_date}", "20260903"),
            ("{client}/{mood}", "ACME/calm"),
            ("[{weather}]", "[]"),
            ("{weather|or:dry}", "dry"),
            ("{shot|or:none}", "none"),
            ("{{{index}}}", "{7}"),
            ("{note}{label}", ""),
            ("{space}", "rec709"),
        ] {
            assert_eq!(expand(t, &s).unwrap(), want, "{t}");
        }
        for (t, why) in [
            ("{clp}", "there is no word"),
            ("{clip", "never closed"),
            ("a } b", "closes nothing"),
            ("{index:99}", "1 to 12"),
            ("{clip:3}", "not a number"),
            ("{clip|shout}", "can be done"),
        ] {
            let e = expand(t, &s).unwrap_err().to_string();
            assert!(e.contains(why), "{t}: {e}");
        }
        // without a clip there is no timecode of one
        let e = expand("{tc}", &Scope { project: Some(&p), ..Default::default() }).unwrap_err().to_string();
        assert!(e.contains("needs a clip"), "{e}");
        assert!(words(&s).contains(&"client".to_string()) && words(&s).contains(&"weather".to_string()));
        assert_eq!(expand("{date}", &s).unwrap().len(), 8);
    }
    /// No template makes it panic, and what it gives back is never a half-filled one.
    #[test]
    fn any_text() {
        let mut x = 99u64;
        for _ in 0..20_000 {
            let mut t = String::new();
            for _ in 0..12 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                t.push(['{', '}', '|', ':', 'i', 'n', 'd', 'e', 'x', '3', '长', ' '][(x >> 33) as usize % 12]);
            }
            let _ = expand(&t, &Scope { index: 1, count: 1, ..Default::default() });
        }
    }
}
