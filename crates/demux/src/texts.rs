//! Words inside movies: chapters (Matroska editions, QuickTime chapter tracks, Nero's list), subtitle streams of text (SubRip, ASS, WebVTT, timed
//! text) and captions of ancillary data (CEA-608, CEA-708), on the media clock.
use crate::*;

/// Streams of text hold less than this in all.
const MOST_TEXT: usize = 64 << 20;
const MOST_CUES: usize = 200_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub at: Time,
    pub end: Time,
    pub text: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct TextStream {
    pub language: String,
    /// "srt", "ass", "webvtt", "timed text", or what it is called when it holds pictures.
    pub codec: String,
    /// Its text can be had (subtitles of pictures cannot).
    pub readable: bool,
    /// Samples of the stream.
    pub count: usize,
    track: usize,
}
/// Kind of a text stream by its codec.
fn codec(t: &Track) -> Option<(&'static str, bool)> {
    let c = t.codec.to_ascii_uppercase();
    Some(match c.as_str() {
        "S_TEXT/UTF8" | "S_TEXT/ASCII" => ("srt", true),
        "S_TEXT/ASS" | "S_TEXT/SSA" | "S_ASS" | "S_SSA" => ("ass", true),
        "S_TEXT/WEBVTT" | "D_WEBVTT/SUBTITLES" | "D_WEBVTT/CAPTIONS" => ("webvtt", true),
        "S_HDMV/PGS" => ("pgs", false),
        "S_VOBSUB" => ("vobsub", false),
        "S_DVBSUB" => ("dvbsub", false),
        _ if &t.fourcc == b"wvtt" => ("webvtt", true),
        _ if matches!(&t.fourcc, b"tx3g" | b"text") && t.atom("chap").is_none() => ("timed text", true),
        _ => return None,
    })
}
/// The subtitle streams of a container.
pub fn streams(c: &Container) -> Vec<TextStream> {
    let one = |(i, t): (usize, &Track)| {
        let (codec, readable) = codec(t).filter(|_| t.kind == Kind::Other)?;
        Some(TextStream { language: t.language.clone(), codec: codec.into(), readable, count: t.samples.len(), track: i })
    };
    let mut v: Vec<TextStream> = c.tracks.iter().enumerate().filter_map(one).collect();
    for (i, t) in c.tracks.iter().enumerate().filter(|(_, t)| t.codec == "anc" && !t.samples.is_empty()) {
        v.extend(captions::kinds(c, t).into_iter().map(|k| TextStream { language: String::new(), codec: k.into(), readable: true, count: t.samples.len(), track: i }));
    }
    v
}
/// The text of a stream.
pub fn cues(c: &Container, s: &TextStream) -> Result<Vec<Cue>> {
    let t = c.tracks.get(s.track).context("no such stream")?;
    ensure!(s.readable, "these subtitles are pictures ({}); there is no text to read", s.codec);
    if t.codec == "anc" {
        return Ok(captions::cues(c, t, s.codec == "cea-708"));
    }
    ensure!(t.samples.len() <= MOST_CUES, "{} subtitles are too many", t.samples.len());
    ensure!(t.atom("content_encoding").is_none(), "these subtitles are compressed in the file and cannot be read");
    let sc = index::Scale::new(t.timescale);
    let (mut out, mut total): (Vec<Cue>, usize) = (vec![], 0);
    for (i, x) in t.samples.iter().enumerate() {
        total += x.size as usize;
        ensure!(total <= MOST_TEXT, "the subtitles are too long");
        let d = c.reader.read_some(x.offset, x.size as usize);
        ensure!(d.len() == x.size as usize, "the file ends before its subtitles do");
        let text = match s.codec.as_str() {
            "srt" => plain(&String::from_utf8_lossy(&d)),
            "ass" => ass(&String::from_utf8_lossy(&d)),
            "webvtt" if &t.fourcc == b"wvtt" => boxed(&d),
            "webvtt" => plain(&String::from_utf8_lossy(&d)),
            _ => timed(&d),
        };
        let at = t.start + sc.time(x.pts);
        let mut end = at + sc.time(x.dur as i64);
        // without a duration: until the next one
        if x.dur == 0 {
            end = t.samples.get(i + 1).map_or(at + Time::SECOND * 3, |n| (t.start + sc.time(n.pts)).min(at + Time::SECOND * 10));
        }
        if !text.trim().is_empty() && end > at {
            out.push(Cue { at, end, text: text.trim().into() });
        }
    }
    out.sort_by_key(|q| q.at);
    Ok(out)
}
/// WebVTT in MP4: boxes of cues (`vttc`), each with its text (`payl`); a time without any is an empty box (`vtte`).
fn boxed(d: &[u8]) -> String {
    fn each<'a>(d: &'a [u8], f: &mut dyn FnMut(&[u8], &'a [u8])) {
        let mut at = 0;
        while let Some(head) = d.get(at..at + 8) {
            let n = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
            let Some(body) = d.get(at + 8..at.saturating_add(n)) else { return };
            f(&head[4..8], body);
            at += n
        }
    }
    let mut out: Vec<String> = vec![];
    each(d, &mut |t, cue| {
        if t == b"vttc" {
            each(cue, &mut |t, b| {
                if t == b"payl" {
                    out.push(plain(&String::from_utf8_lossy(b)))
                }
            })
        }
    });
    out.join("\n")
}
/// QuickTime and 3GPP text: a length and as many bytes, UTF-8 or marked UTF-16.
fn timed(d: &[u8]) -> String {
    let n = bytes::be16(d, 0) as usize;
    let Some(b) = d.get(2..2 + n) else { return String::new() };
    match b {
        [0xfe, 0xff, r @ ..] => bytes::utf16be(r),
        [0xff, 0xfe, r @ ..] => bytes::utf16le(r),
        _ => bytes::text(b),
    }
}
/// Without the tags of HTML (<i>, <font ...>, <c.yellow>); "a < b" stays.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let name = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
        match rest.find('>').filter(|j| name && !rest[..*j].contains('\n')) {
            Some(j) => rest = &rest[j + 1..],
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&amp;", "&").replace("\r\n", "\n")
}
/// The text of an event: what stands behind eight commas, without override blocks.
fn ass(s: &str) -> String {
    let text = s.splitn(9, ',').nth(8).unwrap_or("");
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = match rest[i..].find('}') {
            Some(j) => &rest[i + j + 1..],
            None => "",
        };
    }
    out.push_str(rest);
    out.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ")
}
/// Chapters: where they begin, and their titles.
pub fn chapters(c: &Container) -> Vec<(Time, String)> {
    let mut v: Vec<(Time, String)> = vec![];
    if let Some(t) = c.tracks.iter().find(|t| t.atom("chap").is_some() && matches!(&t.fourcc, b"text" | b"tx3g")) {
        let sc = index::Scale::new(t.timescale);
        for x in t.samples.iter().take(10_000) {
            if x.size <= 1 << 16 {
                v.push((t.start + sc.time(x.pts), timed(&c.reader.read_some(x.offset, x.size as usize))));
            }
        }
        // what fills the beginning has no title
        v.retain(|x| !x.1.is_empty());
    }
    if v.is_empty() {
        for (_, b) in c.blobs.iter().filter(|b| b.0 == "mkv.chapters") {
            matroska(b, 0, &mut v);
        }
    }
    if v.is_empty() {
        if let Some((_, b)) = c.blobs.iter().find(|b| b.0 == "chpl") {
            nero(b, &mut v);
        }
    }
    v.sort_by_key(|x| x.0);
    v
}
fn nero(b: &[u8], out: &mut Vec<(Time, String)>) {
    let mut k = bytes::Cur::new(b);
    // version 1 has four more bytes
    if k.u32() >> 24 == 1 {
        k.skip(4);
    }
    for _ in 0..k.u8() {
        let at = k.u64();
        let n = k.u8() as usize;
        let t = bytes::text(k.take(n));
        if !k.ok {
            return;
        }
        out.push((Time::from_scale(at.min(1 << 50) as i64, 10_000_000), t));
    }
}
fn matroska(b: &[u8], depth: u32, out: &mut Vec<(Time, String)>) {
    if depth > 4 || out.len() > 10_000 {
        return;
    }
    for (id, d) in matroska::kids(b).take(10_000) {
        match id {
            // editions and chapters, which may hold chapters
            0x45b9 => matroska(d, depth + 1, out),
            0xb6 => {
                let mut at = None;
                let mut title = String::new();
                let mut hidden = false;
                for (id, x) in matroska::kids(d).take(256) {
                    match id {
                        0x91 => at = Some(matroska::number(x)),
                        0x98 => hidden = matroska::number(x) == 1,
                        0x80 if title.is_empty() => title = matroska::kids(x).find(|k| k.0 == 0x85).map(|k| bytes::text(&k.1[..k.1.len().min(4096)])).unwrap_or_default(),
                        _ => {}
                    }
                }
                if let Some(at) = at.filter(|_| !hidden) {
                    out.push((Time::from_scale(at.min(1 << 60) as i64, 1_000_000_000), title));
                }
                matroska(d, depth + 1, out);
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn markup() {
        assert_eq!(plain("<i>Hello</i> <font color=\"#fff\">w</font>orld &amp; a < b"), "Hello world & a < b");
        assert_eq!(plain("a <b"), "a <b");
        assert_eq!(ass("12,0,Default,,0,0,0,,{\\an8\\b1}Top{\\b0} line\\Nsecond, third"), "Top line\nsecond, third");
        assert_eq!(ass("short"), "");
        assert_eq!(timed(&[0, 2, b'h', b'i', 0, 0]), "hi");
        assert_eq!(timed(&[0, 4, 0xfe, 0xff, 0x51, 0xb0]), "冰");
        assert_eq!((timed(&[]), timed(&[0, 9, 1])), (String::new(), String::new()));
    }
    #[test]
    fn cues_in_boxes() {
        let b = |t: &[u8; 4], x: &[u8]| [&(x.len() as u32 + 8).to_be_bytes()[..], t, x].concat();
        let cue = |s: &str| b(b"vttc", &[b(b"iden", b"7"), b(b"sttg", b"line:80%"), b(b"payl", s.as_bytes())].concat());
        assert_eq!(boxed(&cue("a &lt; <i>b</i> &amp; c")), "a < b & c");
        assert_eq!(boxed(&[cue("one"), cue("two\nthree")].concat()), "one\ntwo\nthree");
        assert_eq!(boxed(&b(b"vtte", &[])), "");
        // notes between cues are none
        assert_eq!(boxed(&[b(b"vtta", b"NOTE x"), cue("y")].concat()), "y");
        // what lies in another box is none
        assert_eq!(boxed(&b(b"free", &b(b"payl", b"no"))), "");
        // boxes that lie about their size
        let whole = cue("hello");
        for n in 0..whole.len() {
            let _ = boxed(&whole[..n]);
        }
        for size in [0u32, 1, 7, 9, 1 << 31, u32::MAX] {
            let mut w = whole.clone();
            w[..4].copy_from_slice(&size.to_be_bytes());
            assert_eq!(boxed(&w), "", "{size}");
        }
    }
    #[test]
    fn hostile_lists() {
        let mut v = vec![];
        for n in 0..64 {
            nero(&vec![0xff; n], &mut v);
            matroska(&vec![0xb6; n], 0, &mut v);
            matroska(&vec![0x45, 0xb9, 0x80 + (n as u8 & 63), 0xb6, 0x84, 0x91, 0x82, 1], 0, &mut v);
        }
    }
}
