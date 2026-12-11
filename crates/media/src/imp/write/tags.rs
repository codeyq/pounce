//! What a movie says about itself: metadata, cover picture and chapters.
use super::mux::{Brand, Out, bx, full};
use pn_base::*;

fn quicktime_key(k: &str) -> String {
    if k.contains('.') {
        return k.into();
    }
    format!("com.apple.quicktime.{k}")
}
/// Type code of picture data.
fn picture(d: &[u8]) -> Option<u32> {
    match d {
        [0xff, 0xd8, ..] => Some(13),
        [0x89, b'P', b'N', b'G', ..] => Some(14),
        _ => None,
    }
}
/// QuickTime metadata: keys + ilst under a `mdta` handler.
fn mdta(items: &[(String, String)], cover: &[u8]) -> Vec<u8> {
    let hdlr = full(b"hdlr", 0, 0, Out::default().u32(0).raw(b"mdta").zeros(12).u8(0).0);
    let art = picture(cover);
    let mut keys = Out::default().u32((items.len() + art.is_some() as usize) as u32);
    let mut list = vec![];
    for (i, (k, v)) in items.iter().enumerate() {
        let k = quicktime_key(k);
        keys = keys.raw(bx(b"mdta", k.as_bytes()));
        let data = bx(b"data", Out::default().u32(1).u32(0).raw(v.as_bytes()).0);
        list.extend(bx(&(i as u32 + 1).to_be_bytes(), data));
    }
    if let Some(kind) = art {
        keys = keys.raw(bx(b"mdta", b"com.apple.quicktime.artwork"));
        list.extend(bx(&(items.len() as u32 + 1).to_be_bytes(), bx(b"data", Out::default().u32(kind).u32(0).raw(cover).0)));
    }
    [hdlr, full(b"keys", 0, 0, keys.0), bx(b"ilst", list)].concat()
}
/// iTunes-style item for the keys MP4 players understand.
fn itunes(k: &str) -> Option<[u8; 4]> {
    let k = k.strip_prefix("com.apple.quicktime.").unwrap_or(k);
    Some(match k {
        "title" => [0xa9, b'n', b'a', b'm'],
        "artist" | "author" => [0xa9, b'A', b'R', b'T'],
        "album" => [0xa9, b'a', b'l', b'b'],
        "comment" => [0xa9, b'c', b'm', b't'],
        "software" | "encoder" => [0xa9, b't', b'o', b'o'],
        "creationdate" | "date" => [0xa9, b'd', b'a', b'y'],
        "genre" => [0xa9, b'g', b'e', b'n'],
        "copyright" => *b"cprt",
        "description" => *b"desc",
        _ => return None,
    })
}
/// Nero's chapter list, for the players of MP4 that read no chapter tracks.
fn chpl(chapters: &[(Time, String)]) -> Vec<u8> {
    let n = chapters.len().min(255);
    let mut o = Out::default().u32(0).u8(n as u8);
    for (t, title) in &chapters[..n] {
        let mut k = title.len().min(255);
        while !title.is_char_boundary(k) {
            k -= 1
        }
        o = o.u64(t.max(&Time::ZERO).to_scale(10_000_000) as u64).u8(k as u8).raw(&title.as_bytes()[..k]);
    }
    full(b"chpl", 1, 0, o.0)
}
pub fn metadata(brand: Brand, items: &[(String, String)], cover: &[u8], chapters: &[(Time, String)]) -> Vec<u8> {
    let art = picture(cover);
    // (said of a moment, in a track of its own)
    let items: Vec<(String, String)> = items.iter().filter(|i| i.0 != crate::moving_photo::STILL).cloned().collect();
    let items = &items[..];
    if brand == Brand::Mov {
        return if items.is_empty() && art.is_none() { vec![] } else { bx(b"meta", mdta(items, cover)) };
    }
    let (known, other): (Vec<_>, Vec<_>) = items.iter().cloned().partition(|i| itunes(&i.0).is_some());
    let (mut out, mut user) = (vec![], vec![]);
    if !known.is_empty() || art.is_some() {
        let hdlr = full(b"hdlr", 0, 0, Out::default().u32(0).raw(b"mdirappl").zeros(8).u8(0).0);
        let mut list: Vec<u8> = known
            .iter()
            .filter_map(|(k, v)| Some(bx(&itunes(k)?, bx(b"data", Out::default().u32(1).u32(0).raw(v.as_bytes()).0))))
            .flatten()
            .collect();
        if let Some(kind) = art {
            list.extend(bx(b"covr", bx(b"data", Out::default().u32(kind).u32(0).raw(cover).0)))
        }
        user.extend(full(b"meta", 0, 0, [hdlr, bx(b"ilst", list)].concat()));
    }
    if !chapters.is_empty() {
        user.extend(chpl(chapters))
    }
    if !user.is_empty() {
        out.extend(bx(b"udta", user));
    }
    if !other.is_empty() {
        out.extend(full(b"meta", 0, 0, mdta(&other, &[])))
    }
    out
}
/// Sample entry of chapter titles (QuickTime text).
pub fn text_entry() -> Vec<u8> {
    // display flags, justification, background, default box, style, font name
    bx(b"text", Out::default().zeros(6).u16(1).u32(0).u32(1).zeros(6).zeros(8).zeros(8).u16(0).u16(0).u8(0).u16(0).zeros(6).u8(0).0)
}
/// A title as a sample, said to be UTF-8.
pub fn text_sample(title: &str) -> Vec<u8> {
    let mut n = title.len().min(u16::MAX as usize);
    while !title.is_char_boundary(n) {
        n -= 1
    }
    Out::default().u16(n as u16).raw(&title.as_bytes()[..n]).raw(bx(b"encd", 0x100u32.to_be_bytes())).0
}

#[cfg(test)]
mod chapter_tests {
    use super::super::mux::{Brand, Media, Muxer, Track, bx};
    use pn_base::*;
    /// edit-chapters: a movie lists the titles and times that it was given, for whoever reads it. (The picture track stands for the frames of an encoder.)
    #[test]
    fn a_movie_lists_its_chapters() {
        let dir = std::env::temp_dir().join(format!("pn-chapters-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let t = |ms: i64| Time::from_scale(ms, 1000);
        let long = "冰川".repeat(60);
        let all = [
            vec![(t(0), "Intro".to_string()), (t(1000), "冰川 & <b>".into()), (t(2040), long.clone()), (t(7960), "End".into())],
            // what begins later leaves the beginning without one
            vec![(t(1520), "Late".to_string()), (t(4000), "x".into())],
            (0..300).map(|i| (t(i * 40), format!("chapter {i}"))).collect(),
        ];
        for (k, list) in all.iter().enumerate() {
            for (name, brand, fast) in [("a.mp4", Brand::Mp4, true), ("b.mov", Brand::Mov, false)] {
                let p = dir.join(format!("{k}{name}"));
                let mut m = Muxer::create(&p, brand, fast, 0, pn_base::output::Taken::Replace).unwrap();
                let mut v = Track::new(Media::Video { w: 16, h: 16 }, 600, 24);
                v.entry = bx(b"jpeg", [0; 78]);
                m.tracks.push(v);
                for i in 0..400 {
                    m.sample(0, &[1, 2, 3, 4], i * 24, true).unwrap()
                }
                m.chapters = list.clone();
                m.write_chapters(400 * 24).unwrap();
                m.finish().unwrap();
                assert_eq!(crate::words(&p).unwrap().chapters, *list, "{k} {name}");
                // somebody else reads them too
                let Ok(o) = std::process::Command::new("ffprobe").args(["-v", "error", "-show_chapters", "-of", "json"]).arg(&p).output() else { continue };
                let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
                let mut read: Vec<(f64, String)> = v["chapters"].as_array().unwrap().iter().map(|c| (c["start_time"].as_str().unwrap().parse().unwrap(), c["tags"]["title"].as_str().unwrap_or("").to_string())).collect();
                // chapters fill the movie: what comes before the first one has no title
                assert_eq!((read[0].0, read[0].1.is_empty()), (0.0, list[0].0.0 > 0), "{k} {name}: {read:?}");
                read.retain(|c| !c.1.is_empty());
                let want: Vec<(f64, String)> = list.iter().map(|c| (c.0.secs(), c.1.clone())).collect();
                assert_eq!(read.len(), want.len(), "{k} {name}: {read:?}");
                for (a, b) in read.iter().zip(&want) {
                    assert!((a.0 - b.0).abs() < 0.001 && a.1 == b.1, "{k} {name}: {a:?} {b:?}");
                }
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
