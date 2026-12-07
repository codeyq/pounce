//! The formats, their names and how to recognise them.
use crate::text;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Otio,
    Otioz,
    Otiod,
    Edl,
    MarkerEdl,
    Xmeml,
    Fcpxml,
    Aaf,
    Srt,
    Vtt,
    Ass,
    Ttml,
    Itt,
    Sbv,
    Lrc,
    Stl,
    Text,
    MarkerCsv,
    ClipCsv,
    ShotCsv,
    Ale,
    Imsc,
    #[serde(rename = "ebutt")]
    EbuTt,
    #[serde(rename = "ebuttd")]
    EbuTtD,
    Scc,
    Jianying,
}
/// What a document is about.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Timeline,
    Subtitles,
    Markers,
    Media,
}
pub struct FormatInfo {
    pub format: Format,
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    /// Extensions, the first is written.
    pub exts: &'static [&'static str],
    pub class: Class,
    pub import: bool,
    pub export: bool,
}
const fn info(
    format: Format,
    id: &'static str,
    en: &'static str,
    zh: &'static str,
    exts: &'static [&'static str],
    class: Class,
    import: bool,
    export: bool,
) -> FormatInfo {
    FormatInfo { format, id, en, zh, exts, class, import, export }
}
use Class::*;
pub const FORMATS: [FormatInfo; 26] = [
    info(Format::Otio, "otio", "OpenTimelineIO", "OpenTimelineIO", &["otio"], Timeline, true, true),
    info(Format::Otioz, "otioz", "OpenTimelineIO bundle (zip)", "OpenTimelineIO 打包文件", &["otioz"], Timeline, true, true),
    info(Format::Otiod, "otiod", "OpenTimelineIO bundle (folder)", "OpenTimelineIO 文件夹", &["otiod"], Timeline, true, true),
    info(Format::Edl, "edl", "CMX 3600 EDL", "CMX 3600 EDL", &["edl"], Timeline, true, true),
    info(Format::MarkerEdl, "marker_edl", "Marker EDL", "标记 EDL", &["edl"], Markers, true, true),
    info(Format::Xmeml, "xmeml", "Final Cut Pro 7 XML", "Final Cut Pro 7 XML", &["xml"], Timeline, true, true),
    info(Format::Fcpxml, "fcpxml", "FCPXML", "FCPXML", &["fcpxml", "fcpxmld"], Timeline, true, true),
    info(Format::Aaf, "aaf", "Advanced Authoring Format", "AAF", &["aaf"], Timeline, true, true),
    info(Format::Srt, "srt", "SubRip", "SubRip 字幕", &["srt"], Subtitles, true, true),
    info(Format::Vtt, "vtt", "WebVTT", "WebVTT 字幕", &["vtt", "webvtt"], Subtitles, true, true),
    info(Format::Ass, "ass", "Advanced SubStation Alpha", "ASS 字幕", &["ass", "ssa"], Subtitles, true, true),
    info(Format::Ttml, "ttml", "TTML", "TTML 字幕", &["ttml", "dfxp"], Subtitles, true, true),
    info(Format::Itt, "itt", "iTunes Timed Text", "iTT 字幕", &["itt"], Subtitles, true, true),
    info(Format::Imsc, "imsc", "IMSC 1.1", "IMSC 1.1 字幕", &["ttml", "imsc"], Subtitles, true, true),
    info(Format::EbuTt, "ebutt", "EBU-TT", "EBU-TT 字幕", &["xml", "ebutt"], Subtitles, true, true),
    info(Format::EbuTtD, "ebuttd", "EBU-TT-D", "EBU-TT-D 字幕", &["xml", "ebuttd"], Subtitles, true, true),
    info(Format::Scc, "scc", "Scenarist closed captions", "SCC 隐藏字幕", &["scc"], Subtitles, true, true),
    info(Format::Sbv, "sbv", "SubViewer (YouTube)", "SBV 字幕", &["sbv"], Subtitles, true, true),
    info(Format::Lrc, "lrc", "LRC lyrics", "LRC 歌词", &["lrc"], Subtitles, true, true),
    info(Format::Stl, "stl", "EBU STL", "EBU STL 字幕", &["stl"], Subtitles, true, true),
    info(Format::Text, "text", "Plain text", "纯文本", &["txt"], Subtitles, false, true),
    info(Format::MarkerCsv, "marker_csv", "Marker list", "标记列表", &["csv", "tsv"], Markers, true, true),
    info(Format::ClipCsv, "clip_csv", "Clip list", "片段列表", &["csv", "tsv"], Timeline, true, true),
    info(Format::ShotCsv, "shot_csv", "Shot list", "镜头列表", &["csv", "tsv"], Timeline, false, true),
    info(Format::Ale, "ale", "Avid Log Exchange", "ALE 场记", &["ale"], Media, true, true),
    info(Format::Jianying, "jianying", "JianYing or CapCut draft", "剪映草稿", &["json"], Timeline, true, false),
];
impl Format {
    pub fn info(self) -> &'static FormatInfo {
        FORMATS.iter().find(|f| f.format == self).unwrap_or(&FORMATS[0])
    }
    pub fn id(self) -> &'static str {
        self.info().id
    }
    pub fn ext(self) -> &'static str {
        self.info().exts[0]
    }
    /// `kind` is a format id, a file extension, or "" to go by the bytes alone.
    pub fn detect(kind: &str, bytes: &[u8]) -> Option<Format> {
        let kind = kind.trim().trim_start_matches('.').to_ascii_lowercase();
        let by_ext = || FORMATS.iter().find(|f| f.import && f.exts.contains(&kind.as_str())).map(|f| f.format);
        let sniffed = sniff(bytes);
        match kind.as_str() {
            // extensions shared by several formats are decided by the content
            "edl" => Some(sniffed.filter(|f| *f == Format::MarkerEdl).unwrap_or(Format::Edl)),
            "csv" | "tsv" => Some(sniffed.filter(|f| matches!(f, Format::ClipCsv | Format::MarkerCsv)).unwrap_or(Format::MarkerCsv)),
            "xml" | "" | "txt" | "json" => sniffed,
            id => FORMATS.iter().find(|f| f.id == id).map(|f| f.format).or_else(by_ext).or(sniffed),
        }
    }
}
fn sniff(bytes: &[u8]) -> Option<Format> {
    if bytes.starts_with(b"PK\x03\x04") {
        return Some(Format::Otioz);
    }
    if crate::aaf::is(bytes) {
        return Some(Format::Aaf);
    }
    if bytes.get(3..6) == Some(b"STL") && bytes.len() >= 1024 {
        return Some(Format::Stl);
    }
    // whole lines only, so that a cut multi-byte character does not spoil the guess
    let end = if bytes.len() > 1 << 16 { bytes[..1 << 16].iter().rposition(|b| *b == b'\n').unwrap_or(1 << 16) & !1 } else { bytes.len() };
    // a document on one line is cut inside of it, and back to where a character ends
    let text = (0..=4.min(end)).find_map(|k| text::decode(&bytes[..end - k], None).ok())?.text;
    let head = text.trim_start();
    if head.starts_with('{') || head.starts_with('[') {
        let draft = || crate::jianying::looks(head).then_some(Format::Jianying);
        return head.contains("OTIO_SCHEMA").then_some(Format::Otio).or_else(draft);
    }
    if head.starts_with('<') {
        let root = head.split('<').find(|s| s.starts_with(|c: char| c.is_alphabetic()))?;
        let name: String = root.chars().take_while(|c| c.is_alphanumeric() || *c == ':').collect();
        return match name.rsplit(':').next()? {
            "xmeml" => Some(Format::Xmeml),
            "fcpxml" => Some(Format::Fcpxml),
            "tt" => Some(Format::Ttml),
            _ => None,
        };
    }
    if head.starts_with("Scenarist_SCC") {
        return Some(Format::Scc);
    }
    if head.starts_with("WEBVTT") {
        return Some(Format::Vtt);
    }
    if head.starts_with("[Script Info]") || head.contains("\n[V4") {
        return Some(Format::Ass);
    }
    if head.starts_with("Heading") && head.contains("\nColumn") {
        return Some(Format::Ale);
    }
    let lines = text::lines(head);
    if lines.iter().any(|l| l.contains("|C:") && l.contains("|M:")) {
        return Some(Format::MarkerEdl);
    }
    if lines.first().is_some_and(|l| l.starts_with("TITLE:")) || lines.iter().any(|l| l.starts_with("FCM:")) {
        return Some(Format::Edl);
    }
    if lines.iter().any(|l| l.contains("-->")) {
        return Some(Format::Srt);
    }
    let first = lines.first().map(|l| l.to_lowercase()).unwrap_or_default();
    if first.contains([',', '\t', ';']) {
        let clip_list = ["source in", "src in"].iter().any(|h| first.contains(h));
        return Some(if clip_list { Format::ClipCsv } else { Format::MarkerCsv });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_is_complete() {
        for (i, f) in FORMATS.iter().enumerate() {
            assert_eq!(f.format.id(), f.id);
            assert_eq!(serde_json::to_value(f.format).unwrap(), f.id);
            assert!(FORMATS[..i].iter().all(|g| g.id != f.id && g.format != f.format));
            assert_eq!(Format::detect(f.id, b""), Some(f.format));
        }
    }
    #[test]
    fn recognises() {
        for (kind, bytes, want) in [
            ("xml", &b"<?xml version='1.0'?><!DOCTYPE xmeml><xmeml version='5'/>"[..], Some(Format::Xmeml)),
            ("xml", b"<fcpxml version='1.10'/>", Some(Format::Fcpxml)),
            ("", b"<tt:tt xmlns:tt='x'/>", Some(Format::Ttml)),
            ("", b"{\"OTIO_SCHEMA\": \"Timeline.1\"}", Some(Format::Otio)),
            (".EDL", b"TITLE: x\n\n001  A V C", Some(Format::Edl)),
            ("edl", b"TITLE: x\n |C:ResolveColorBlue |M:a |D:1", Some(Format::MarkerEdl)),
            ("csv", b"#,Name,Source In,Source Out\n", Some(Format::ClipCsv)),
            ("csv", b"Name,In,Out\n", Some(Format::MarkerCsv)),
            ("txt", b"1\n00:00:00,000 --> 00:00:01,000\nx", Some(Format::Srt)),
            ("fcpxmld", b"", Some(Format::Fcpxml)),
            ("json", b"{\"canvas_config\":{\"width\":1920}}", Some(Format::Jianying)),
            ("json", b"{\"OTIO_SCHEMA\":\"Timeline.1\",\"tracks\":0,\"materials\":0}", Some(Format::Otio)),
            ("json", b"{\"v\":\"5.5\",\"layers\":[]}", None),
            ("", b"\x00\x01\x02", None),
            ("docx", b"hello", None),
        ] {
            assert_eq!(Format::detect(kind, bytes), want, "{kind} {:?}", String::from_utf8_lossy(bytes));
        }
    }
}
