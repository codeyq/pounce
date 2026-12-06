//! The file around the model: where the chunks go, which sizes are mended, and that the sound stays as it is.
mod common;
use common::*;
use pn_adm::{Scene, Speaker, file::*};
use std::os::unix::fs::FileExt;

/// Every chunk of a file, by walking over it as any reader does.
fn chunks(b: &[u8]) -> Vec<(String, usize, usize)> {
    let (mut o, mut at) = (vec![], 12);
    while at < b.len() {
        let n = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        o.push((String::from_utf8_lossy(&b[at..at + 4]).into_owned(), at + 8, n));
        at += 8 + n + n % 2;
    }
    assert_eq!(at, b.len(), "the last chunk ends with the file");
    o
}
fn names(b: &[u8]) -> Vec<String> {
    chunks(b).into_iter().map(|c| c.0).collect()
}
fn sound(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 + i / 251) as u8).collect()
}
fn small(frames: u64, channels: usize) -> Scene {
    Scene {
        name: "S".into(),
        rate: RATE,
        frames,
        items: vec![bed("Bed", frames, (0..channels).collect(), Speaker::layout("0+2+0").unwrap())],
        ..Default::default()
    }
}
/// The sizes of `ds64`: of the whole, of the sound.
fn large(b: &[u8]) -> (u64, u64) {
    assert_eq!((&b[..8], &b[12..20]), (&b"BW64\xff\xff\xff\xff"[..], &b"ds64\x1c\0\0\0"[..]));
    (u64::from_le_bytes(b[20..28].try_into().unwrap()), u64::from_le_bytes(b[28..36].try_into().unwrap()))
}

#[test]
fn a_riff_file_with_room_becomes_a_bw64_file() {
    let s = scene();
    let data = sound(s.frames as usize * 16 * 3);
    let t = Temp::new("room", &riff(&[chunk("JUNK", &[0; 28]), fmt(16, 24), chunk("data", &data), chunk("LIST", b"INFOx")]));
    let before = std::fs::read(&t.0).unwrap();
    assert_eq!(attach(&t.0, &s).unwrap(), Vec::<String>::new());
    let b = std::fs::read(&t.0).unwrap();
    assert_eq!(names(&b), ["ds64", "fmt ", "data", "LIST", "chna", "axml"]);
    assert_eq!(large(&b), (b.len() as u64 - 8, data.len() as u64));
    // all behind the sizes, up to what stood at the end, is as it was
    assert!(b[48..before.len()] == before[48..]);
    let f = read_file(&t.0).unwrap();
    assert_eq!((f.scene, f.notes), (Some(s.clone()), vec![]));
    assert_eq!(f.format, Format { rate: RATE, channels: 16, bits: 24, float: false, offset: 80, len: data.len() as u64 });
    assert_eq!(f.format.frames(), s.frames);
}
#[test]
fn other_filling_before_the_sound_is_room_as_well() {
    // (the filling stands behind the format, and has some bytes too many)
    let data = sound(400);
    let t = Temp::new("filling", &riff(&[fmt(2, 16), chunk("bext", &[7; 603]), chunk("FLLR", &[0; 51]), chunk("data", &data)]));
    let at = std::fs::read(&t.0).unwrap().len() - data.len();
    assert_eq!(attach(&t.0, &small(100, 2)).unwrap(), Vec::<String>::new());
    let b = std::fs::read(&t.0).unwrap();
    assert_eq!(names(&b), ["ds64", "fmt ", "bext", "JUNK", "data", "chna", "axml"]);
    assert_eq!(large(&b), (b.len() as u64 - 8, 400));
    assert!(b[at..at + 400] == data);
    let bext = &chunks(&b)[2];
    assert!(b[bext.1..bext.1 + bext.2] == [7; 603]);
    assert_eq!(read_file(&t.0).unwrap().scene, Some(small(100, 2)));
}
#[test]
fn without_room_it_stays_a_riff_file_and_says_so() {
    let t = Temp::new("tight", &riff(&[fmt(2, 16), chunk("data", &sound(400))]));
    let notes = attach(&t.0, &small(100, 2)).unwrap();
    assert!(notes.len() == 1 && notes[0].contains("stays a RIFF file"), "{notes:?}");
    let b = std::fs::read(&t.0).unwrap();
    assert_eq!(names(&b), ["fmt ", "data", "chna", "axml"]);
    assert_eq!(&b[..4], b"RIFF");
    assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize, b.len() - 8);
    assert!(b[44..444] == sound(400));
    assert_eq!(read_file(&t.0).unwrap().scene, Some(small(100, 2)));
}
#[test]
fn a_file_that_gets_a_model_twice_has_one() {
    // an odd number of bytes of sound, with and without the byte that makes it even
    for (name, pad) in [("odd", true), ("odder", false)] {
        let mut file = riff(&[chunk("JUNK", &[0; 60]), fmt(1, 8), chunk("data", &sound(101))]);
        if !pad {
            file.pop();
        }
        let t = Temp::new(name, &file);
        let one = |n: &str| Scene {
            items: vec![bed(n, 101, vec![0], speakers(&["M+000"]))],
            name: n.into(),
            rate: RATE,
            frames: 101,
            loudness: None,
        };
        assert_eq!(attach(&t.0, &one("the first one, with a long name that leaves bytes behind")).unwrap(), Vec::<String>::new());
        assert_eq!(attach(&t.0, &one("2")).unwrap(), ["the model that the file had is replaced"]);
        let b = std::fs::read(&t.0).unwrap();
        assert_eq!(names(&b), ["ds64", "fmt ", "JUNK", "data", "chna", "axml"]);
        assert_eq!(read_file(&t.0).unwrap().scene, Some(one("2")));
    }
}
#[test]
fn an_old_model_before_the_sound_or_between_other_chunks_goes() {
    let old = |n: &str| chunk(n, b"<old/>");
    let t = Temp::new(
        "between",
        &riff(&[fmt(2, 16), old("chna"), chunk("data", &sound(400)), old("axml"), chunk("iXML", b"<keep/>"), old("bxml")]),
    );
    attach(&t.0, &small(100, 2)).unwrap();
    let b = std::fs::read(&t.0).unwrap();
    assert_eq!(names(&b), ["fmt ", "JUNK", "data", "JUNK", "iXML", "chna", "axml"]);
    assert_eq!(read_file(&t.0).unwrap().scene, Some(small(100, 2)));
}
/// EBU Tech 3306 and ITU-R BS.2088-1 2.4: more than 4 GB of sound (of holes: the disk has none of it).
#[test]
fn a_file_of_more_than_4_gb_gets_its_model() {
    let frames = 1u64 << 31;
    let data = frames * 4;
    let mut head = b"RF64\xff\xff\xff\xffWAVE".to_vec();
    let ds64 = [(data + 72).to_le_bytes(), data.to_le_bytes(), frames.to_le_bytes()].concat();
    head.extend(chunk("ds64", &[ds64, vec![0; 4]].concat()));
    head.extend(fmt(2, 16));
    head.extend(b"data\xff\xff\xff\xff");
    assert_eq!(head.len(), 80);
    let t = Temp::new("large", &head);
    let f = std::fs::OpenOptions::new().write(true).open(&t.0).unwrap();
    f.set_len(80 + data).unwrap();
    f.write_all_at(b"last", 76 + data).unwrap();
    let s = small(frames, 2);
    assert_eq!(attach(&t.0, &s).unwrap(), Vec::<String>::new());
    let found = read_file(&t.0).unwrap();
    assert_eq!((found.scene, found.notes, found.format.len), (Some(s), vec![], data));
    let f = std::fs::File::open(&t.0).unwrap();
    let mut b = [0; 48];
    f.read_exact_at(&mut b, 0).unwrap();
    assert_eq!(large(&b), (f.metadata().unwrap().len() - 8, data));
    let mut last = [0; 8];
    f.read_exact_at(&mut last, 76 + data).unwrap();
    assert_eq!(&last, b"lastchna");
}
#[test]
fn what_does_not_fit_is_refused_and_the_file_stays() {
    let refused = |file: Vec<u8>, s: &Scene, words: &str| {
        let t = Temp::new("refused", &file);
        let e = attach(&t.0, s).unwrap_err().to_string();
        assert!(e.contains(words), "{e}");
        assert!(std::fs::read(&t.0).unwrap() == file);
    };
    let good = || riff(&[fmt(2, 16), chunk("data", &sound(400))]);
    refused(good(), &small(99, 2), "the model has 99 samples, the file 100");
    refused(good(), &Scene { rate: 44100, ..small(100, 2) }, "44100");
    refused(riff(&[fmt(1, 32), chunk("data", &sound(400))]), &small(100, 2), "uses channel 2, the file has 1");
    refused([good(), b"TAG of somebody".to_vec()].concat(), &small(100, 2), "would be lost");
    refused(good()[..300].to_vec(), &small(100, 2), "the file ends before that");
    refused(b"not a wave file".to_vec(), &small(100, 2), "no WAV file");
    refused(riff(&[chunk("data", &sound(400))]), &small(100, 2), "no format");
    refused(riff(&[fmt(2, 16)]), &small(100, 2), "no sound");
    // a small file whose size says 4 GB
    let mut huge = good();
    huge[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    refused(huge, &small(100, 2), "says that it has 4294967295 bytes");
}
#[test]
fn a_file_without_a_model_has_none() {
    let t = Temp::new("plain", &riff(&[fmt(2, 16), chunk("data", &sound(400)), chunk("axml", b"<other/>")]));
    let f = read_file(&t.0).unwrap();
    assert_eq!((f.scene, f.notes, f.format.frames()), (None, vec![], 100));
}
