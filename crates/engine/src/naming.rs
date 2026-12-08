//! Names of rendered files: words in braces, folders inside the place of a job, and what is done about a name that is taken.
use crate::export::{ExportSettings, Kind, Mode, PRESETS};
use pn_base::*;
use pn_model::*;

/// Words that a file name may contain in braces.
pub const TOKENS: &[&str] = &[
    "timeline", "project", "preset", "size", "rate", "codec", "date", "time", "width", "height", "aspect", "kind", "space", "year", "month", "day", "hour", "minute",
    "second", "in", "out", "frames", "duration", "camera", "reel", "scene", "shot", "take", "counter", "job", "bits", "channels", "clip", "source", "n",
];
/// Words that people wrote about takes, as far as they are no others.
pub fn fields(p: &Project) -> std::collections::BTreeSet<&str> {
    p.media.values().flat_map(|m| m.fields.keys()).map(String::as_str).filter(|k| !TOKENS.contains(k) && !p.vars.contains_key(*k)).collect()
}
/// What is said about a take: what people wrote, or the file.
pub fn said<'a>(m: &'a MediaItem, word: &str) -> &'a str {
    match m.field(word) {
        "" if word == "camera" => m.info.camera(),
        x => x,
    }
}
/// Words of a take: in an individual render each file has those of its own clip.
pub const OF_A_TAKE: [&str; 5] = ["camera", "reel", "scene", "shot", "take"];
/// Words of a pattern that stand for nothing.
pub fn unknown(pattern: &str, p: &Project) -> Vec<String> {
    let mut out = vec![];
    let mut rest = pattern;
    while let Some(i) = rest.find('{') {
        let Some(j) = rest[i..].find('}') else { break };
        let w = &rest[i + 1..i + j];
        if !TOKENS.contains(&w) && !p.vars.contains_key(w) && !fields(p).contains(w) && !w.contains('{') {
            out.push(w.to_string());
        }
        rest = &rest[i + j + 1..];
    }
    out
}
fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}
/// What a word stands for; None: it is left for the clips of an individual render.
fn word(w: &str, j: &RenderJob, p: &Project, s: &Sequence, set: &ExportSettings, now: &str) -> Option<String> {
    let (fw, fh) = set.frame_size(s);
    let (date, time) = now.split_once(' ').unwrap_or((now, ""));
    let part = |text: &str, sep: char, i: usize| text.split(sep).nth(i).unwrap_or("").to_string();
    let range = crate::job::range(j, s).unwrap_or((0, s.frame_count()));
    let tc = |f: i64| s.rate.timecode(f + s.rate.to_frame(s.start_tc), s.drop_frame).replace([':', ';'], "-");
    // the first file that is used, for what a camera says
    let first = || s.video.iter().flat_map(|t| t.clips.iter()).filter(|c| c.media != 0).min_by_key(|c| c.start).and_then(|c| p.media.get(&c.media));
    Some(match w {
        "timeline" => s.name.clone(),
        "project" => p.name.clone(),
        "preset" => match crate::render_presets::get(&j.preset) {
            Some(x) => x.name,
            None => PRESETS.iter().find(|x| x.id == j.preset).map_or("", |x| x.id).into(),
        },
        "size" => format!("{fw}x{fh}"),
        "width" => fw.to_string(),
        "height" => fh.to_string(),
        "aspect" => {
            let g = gcd(fw, fh);
            format!("{}x{}", fw / g, fh / g)
        }
        "rate" => set.rate.unwrap_or(s.rate).to_string(),
        "codec" => {
            let id = |v: serde_json::Result<serde_json::Value>| v.ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
            match set.kind {
                Kind::Movie => id(serde_json::to_value(set.codec)),
                Kind::AudioOnly => match set.audio_file {
                    pn_media::SoundFormat::Flac | pn_media::SoundFormat::Mp3 => id(serde_json::to_value(set.audio_file)),
                    _ => id(serde_json::to_value(set.audio)),
                },
                Kind::Animation => id(serde_json::to_value(set.animation)),
                _ => id(serde_json::to_value(set.image_format)),
            }
        }
        "kind" => serde_json::to_value(set.kind).ok()?.as_str()?.into(),
        "space" => set.space(p, s),
        "bits" => bits(set).to_string(),
        "channels" => set.heard(s).audio_channels.to_string(),
        "date" => date.replace('-', ""),
        "time" => time.replace(':', "").chars().take(4).collect(),
        "year" => part(date, '-', 0),
        "month" => part(date, '-', 1),
        "day" => part(date, '-', 2),
        "hour" => part(time, ':', 0),
        "minute" => part(time, ':', 1),
        "second" => part(time, ':', 2).chars().take(2).collect(),
        "in" => tc(range.0),
        "out" => tc(range.1),
        "frames" => (range.1 - range.0).to_string(),
        "duration" => format!("{}s", (s.rate.from_frame(range.1) - s.rate.from_frame(range.0)).secs().round()),
        w if OF_A_TAKE.contains(&w) || fields(p).contains(w) => return (set.mode != Mode::Individual).then(|| first().map_or(String::new(), |m| said(m, w).to_string())),
        // the place among the jobs of the queue with this pattern
        "counter" => {
            let same = |o: &&RenderJob| o.params.text("file_name") == j.params.text("file_name") && (o.sequence == j.sequence || j.sequence == 0);
            let before = p.queue.iter().filter(same).take_while(|o| o.id != j.id).count();
            format!("{:03}", before + 1)
        }
        "job" => j.id.to_string(),
        "clip" | "source" | "n" => return (set.mode != Mode::Individual).then(String::new),
        _ => return None,
    })
}
fn bits(set: &ExportSettings) -> u32 {
    use pn_media::{AudioCodec::*, ImageFormat, VideoCodec};
    match set.kind {
        Kind::Movie => match set.codec {
            VideoCodec::H264 | VideoCodec::Hevc | VideoCodec::Av1 | VideoCodec::Vp9 => 8,
            VideoCodec::Prores4444 | VideoCodec::Prores4444Xq => 12,
            _ => 10,
        },
        Kind::AudioOnly => match set.audio {
            Pcm16 => 16,
            Pcm32f => 32,
            _ => 24,
        },
        Kind::Animation => 8,
        _ => match set.image_format {
            ImageFormat::Png8 | ImageFormat::Jpeg | ImageFormat::Tiff8 => 8,
            ImageFormat::Heic | ImageFormat::Dpx10 | ImageFormat::Cineon => 10,
            ImageFormat::Dpx12 | ImageFormat::J2c | ImageFormat::Htj2k => 12,
            _ => 16,
        },
    }
}
/// What cannot be in a file name becomes "_".
fn clean(s: &str, slash: bool) -> String {
    s.chars().map(|c| if matches!(c, ':' | '\\' | '\0') || (c == '/' && !slash) || c.is_control() { '_' } else { c }).collect()
}
/// The date and the time of now, as `stem_at` takes it.
pub fn now() -> String {
    sys::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64))
}
/// At no time: the name of a job as it is, whatever the clock says.
pub const NO_TIME: &str = "0000-00-00 00:00:00";
/// File name of a job without its extension, its words replaced. "/" in the pattern makes folders below the place of the job.
pub fn stem(j: &RenderJob, p: &Project, s: &Sequence) -> String {
    stem_at(j, p, s, &now())
}
/// The same with the date and the time of `now`.
pub fn stem_at(j: &RenderJob, p: &Project, s: &Sequence, now: &str) -> String {
    // (the folder of a film package is called like its film's number: "Package Format" of its specification)
    if crate::job::extension(&j.params) == "itmsp" && !j.params.text("store_title").trim().is_empty() {
        return clean(j.params.text("store_title").trim(), false);
    }
    let pattern = j.params.text("file_name");
    let pattern = if pattern.is_empty() { "{timeline}" } else { pattern };
    let mut name = clean(pattern, true);
    if name.contains('{') {
        let set = ExportSettings::from_params(&j.params).unwrap_or_default();
        for t in TOKENS {
            let at = format!("{{{t}}}");
            if name.contains(&at) {
                if let Some(v) = word(t, j, p, s, &set, now) {
                    // names of projects and timelines are no folders
                    name = name.replace(&at, &clean(&v, false));
                }
            }
        }
        // words of the project
        for (k, v) in p.vars.iter().filter(|x| !TOKENS.contains(&x.0.as_str())) {
            name = name.replace(&format!("{{{k}}}"), &clean(v, false));
        }
        // and of its takes
        for k in fields(p) {
            let at = format!("{{{k}}}");
            if name.contains(&at)
                && let Some(v) = word(k, j, p, s, &set, now)
            {
                name = name.replace(&at, &clean(&v, false));
            }
        }
    }
    let parts: Vec<String> = name
        .split('/')
        // (dots and spaces by turns: several words of a pattern may be dots alone)
        .map(|x| x.trim_start_matches(|c: char| c == '.' || c.is_whitespace()).trim_end().to_string())
        .filter(|x| !x.is_empty())
        .collect();
    if parts.is_empty() { "render".into() } else { parts.join("/") }
}
/// What is done when the name of a job is taken.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Collision {
    /// It is an error until somebody says what is to be done.
    #[default]
    Ask,
    Number,
    Replace,
    Skip,
}
impl Collision {
    pub fn of(j: &RenderJob) -> Collision {
        match schemas::job().def("collision").map(|d| d.choices.get(j.params.float(schemas::job(), "collision", Time::ZERO).round().max(0.0) as usize).copied()) {
            Some(Some("number")) => Collision::Number,
            Some(Some("replace")) => Collision::Replace,
            Some(Some("skip")) => Collision::Skip,
            _ => Collision::Ask,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    /// The table of words: pattern, name.
    #[test]
    fn words() {
        let mut p = Project { name: "Iceland".into(), ..Default::default() };
        let mut m = MediaItem { name: "C0001.MP4".into(), ..Default::default() };
        m.info.meta.insert("camera.model".into(), "ILCE-7RM5".into());
        m.info.reel = "A001".into();
        let mid = p.add_media(m);
        let c = Clip { id: 900, media: mid, dur: Time::SECOND * 8, ..Default::default() };
        let id = p.add_sequence(Sequence {
            name: "EP01/rough".into(),
            width: 3840,
            height: 2160,
            rate: FrameRate::new(25, 1),
            start_tc: Time::SECOND * 3600,
            video: vec![Arc::new(Track { id: 901, clips: vec![Arc::new(c)], ..Default::default() })],
            ..Default::default()
        });
        let s = p.seq(id).unwrap().clone();
        let mut j = crate::job::draft(&p);
        (j.id, j.mark_in, j.mark_out) = (77, Some(Time::SECOND), Some(Time::SECOND * 3));
        let name = |j: &RenderJob, pattern: &str| {
            let mut j = j.clone();
            j.params.set_text("file_name", pattern);
            stem(&j, &p, &s)
        };
        for (pattern, want) in [
            ("", "EP01_rough"),
            ("{timeline}", "EP01_rough"),
            ("{project}", "Iceland"),
            ("{preset}", "youtube_4k"),
            ("{size}", "3840x2160"),
            ("{width}", "3840"),
            ("{height}", "2160"),
            ("{aspect}", "16x9"),
            ("{rate}", "25"),
            ("{codec}", "hevc10"),
            ("{kind}", "movie"),
            ("{space}", "rec709-g24"),
            ("{bits}", "10"),
            ("{channels}", "2"),
            ("{in}", "01-00-01-00"),
            ("{out}", "01-00-03-00"),
            ("{frames}", "50"),
            ("{duration}", "2s"),
            ("{camera}", "ILCE-7RM5"),
            ("{reel}", "A001"),
            ("{counter}", "001"),
            ("{job}", "77"),
            ("{clip}", "render"),
            ("a{n}b", "ab"),
            ("x{source}", "x"),
            ("{nope}", "{nope}"),
            ("{project} {size} {codec}", "Iceland 3840x2160 hevc10"),
            ("{project}/{timeline}", "Iceland/EP01_rough"),
            ("{project}/v1/{timeline}_{width}", "Iceland/v1/EP01_rough_3840"),
            ("../../etc/x", "etc/x"),
            ("/abs/x", "abs/x"),
            ("a//b", "a/b"),
            ("a/./b", "a/b"),
            (".hidden", "hidden"),
            ("a:b\\c", "a_b_c"),
            ("  spaced  ", "spaced"),
            ("片段 {project}", "片段 Iceland"),
            ("///", "render"),
            ("tab\there", "tab_here"),
            ("{timeline} 2", "EP01_rough 2"),
            ("{timeline}{timeline}", "EP01_roughEP01_rough"),
        ] {
            assert_eq!(name(&j, pattern), want, "{pattern}");
        }
        // dates: whatever today is
        assert_eq!(name(&j, "{date}").len(), 8);
        assert_eq!(name(&j, "{year}-{month}-{day}").replace('-', ""), name(&j, "{date}"));
        assert_eq!(name(&j, "{hour}{minute}").len(), 4);
        let mut own = Project::default();
        own.vars.insert("client".into(), "ACME".into());
        assert_eq!(unknown("{project} {nope} {client} {x", &own), ["nope"]);
        // a second job of the same pattern counts on
        let mut a = j.clone();
        a.params.set_text("file_name", "{counter}");
        let mut b = a.clone();
        b.id = 78;
        let mut q = p.clone();
        q.queue = vec![a.clone(), b.clone()];
        assert_eq!((stem(&a, &q, &s), stem(&b, &q, &s)), ("001".into(), "002".into()));
    }
}
