//! Photos that move, as phones make them: a JPEG and a QuickTime movie that name each other (Apple's names for it are public; how they are written was found out with files of one's own).

/// The key of `WriterSettings::metadata` that says which picture of a movie its photo is: the moment in seconds, as text. It becomes a track with one sample; what is said of the whole
/// movie has nothing of it.
pub const STILL: &str = "com.apple.quicktime.still-image-time";
/// The key that a photo and its movie have in common.
pub const PAIR: &str = "com.apple.quicktime.content.identifier";

/// A JPEG that says which movie it belongs to: in a maker's note of its Exif, as phones write it.
pub fn with_pair(jpeg: &[u8], pair: &str) -> Vec<u8> {
    let text: Vec<u8> = pair.bytes().chain([0]).collect();
    // (places in the note are counted from its beginning: fourteen bytes of a head, one entry, what it says)
    let mut note = b"Apple iOS\0\0\x01MM".to_vec();
    note.extend(1u16.to_be_bytes());
    note.extend([0x00, 0x11, 0x00, 0x02]);
    note.extend((text.len() as u32).to_be_bytes());
    note.extend(32u32.to_be_bytes());
    note.extend(0u32.to_be_bytes());
    note.extend(&text);
    let entry = |tag: u16, kind: u16, count: u32, value: u32| [&1u16.to_be_bytes()[..], &tag.to_be_bytes(), &kind.to_be_bytes(), &count.to_be_bytes(), &value.to_be_bytes(), &0u32.to_be_bytes()].concat();
    // the head of a TIFF, a directory that names another one, which has the note
    let mut tiff = b"MM\0*\0\0\0\x08".to_vec();
    tiff.extend(entry(0x8769, 4, 1, 8 + 18));
    tiff.extend(entry(0x927c, 7, note.len() as u32, 8 + 36));
    tiff.extend(note);
    let mut out = jpeg[..2].to_vec();
    // (what stands first in a JFIF file stays there)
    let mut at = 2;
    if jpeg.len() > 6 && jpeg[2..4] == [0xff, 0xe0] {
        at += 2 + u16::from_be_bytes([jpeg[4], jpeg[5]]) as usize;
        out.extend(&jpeg[2..at])
    }
    out.extend([0xff, 0xe1]);
    out.extend(((tiff.len() + 8) as u16).to_be_bytes());
    out.extend(b"Exif\0\0");
    out.extend(tiff);
    out.extend(&jpeg[at..]);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_photo_names_its_movie() {
        let i = crate::Image { w: 16, h: 16, px: vec![[0.5, 0.4, 0.3, 1.0]; 256], color_space: "srgb".into() };
        let plain = crate::encode_image(&i, crate::ImageFormat::Jpeg, 0.9).unwrap();
        let b = with_pair(&plain, "2E04FF65-7958-283F-CAA9-037075C5FB35");
        let at = b.windows(6).position(|w| w == b"Exif\0\0").unwrap();
        let len = u16::from_be_bytes([b[at - 2], b[at - 1]]) as usize;
        // the note begins where the second directory says, and is as long
        let tiff = &b[at + 6..at - 2 + len];
        let u = |i: usize| u32::from_be_bytes(tiff[i..i + 4].try_into().unwrap()) as usize;
        let (second, count, note) = (u(18), u(26 + 6), u(26 + 10));
        assert_eq!((second, note, note + count), (26, 44, tiff.len()));
        assert!(tiff[note..].starts_with(b"Apple iOS\0"));
        assert!(tiff.ends_with(b"2E04FF65-7958-283F-CAA9-037075C5FB35\0"));
        // it is the same picture
        let d = std::env::temp_dir().join(format!("pn-moving-photo-{}.jpg", std::process::id()));
        std::fs::write(&d, &b).unwrap();
        let j = crate::load_image(&d).unwrap();
        std::fs::remove_file(&d).unwrap();
        assert_eq!((j.w, j.h), (16, 16));
    }
}
