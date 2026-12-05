//! Files that are written are read back by Pounce's reader (`pn_demux`), and their bytes against the clauses: partitions, primer, index, random
//! index pack, AS-11.
use super::*;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/mxf-tests/{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}
/// A VC-3 frame of 256 x 144 (8192 bytes), whose picture is a level that says its number.
fn frame(e: &pn_vc3::Encoder, n: u64) -> Vec<u8> {
    let (w, h) = (256usize, 144usize);
    let y = vec![(32 + n % 200) as u8; w * h];
    let c = vec![128u8; w * h];
    e.encode(&pn_vc3::Picture { luma: &y, luma_stride: w, chroma: &c, chroma_stride: w, words: false }, 1).unwrap()
}
fn vc3() -> pn_vc3::Encoder {
    pn_vc3::Encoder::new(pn_vc3::Class::Hq, 256, 144, pn_vc3::Volume::Bt709).unwrap()
}
fn picture(e: &pn_vc3::Encoder) -> Picture {
    Picture {
        coding: labels::vc3_coding(e.cid()).unwrap(),
        container: (labels::VC3_CONTAINER_FRAME, labels::VC3_CONTAINER_CLIP),
        element: (labels::VC3_FRAME, labels::VC3_CLIP),
        width: 256,
        height: 144,
        stored: (256, 144),
        aspect: (16, 9),
        line_map: (0, 0),
        depth: 8,
        subsampling: (2, 1),
        levels: (16, 235, 225),
        transfer: Some(labels::TRANSFER_709),
        primaries: Some(labels::PRIMARIES_709),
        equations: Some(labels::EQUATIONS_709),
        signal_standard: 0,
        constant: Some(e.frame_bytes() as u32),
        rgba: None,
    }
}
fn description(pattern: Pattern, rate: Rate, tracks: Vec<Track>, as11: Option<As11>) -> Description {
    Description {
        pattern,
        rate,
        tracks,
        timecode: Some(Timecode { start: 10 * 3600 * 30, base: 30, drop: true }),
        name: "A title".into(),
        company: "Pounce".into(),
        product: "Pounce".into(),
        version: "0.2.0".into(),
        product_uid: [7; 16],
        when: (2026, 12, 3, 10, 0, 0),
        seed: [3; 16],
        as11,
        wrapping: if pattern == Pattern::Atom { Wrapping::Clip } else { Wrapping::Frame },
        package_id: None,
        header_only: false,
        extra: vec![],
        subs: vec![],
        interop: false,
        layout: Layout::Plain,
    }
}
/// The sound of frame n: 24 bits, every sample says its place.
fn sound(rate: Rate, n: u64, channels: u32, from: &mut u64) -> Vec<u8> {
    let k = samples(rate, 48000, n);
    let mut o = vec![];
    for i in 0..k {
        for c in 0..channels {
            let v = ((*from + i) as u32 * 8 + c) & 0xff_ffff;
            o.extend(&v.to_le_bytes()[..3]);
        }
    }
    *from += k;
    o
}
/// (key, start of the value, length) of every KLV of the file.
fn klvs(b: &[u8]) -> Vec<(Ul, usize, usize)> {
    let mut o = vec![];
    let mut at = 0;
    while at + 17 <= b.len() {
        let key: Ul = b[at..at + 16].try_into().unwrap();
        let l = b[at + 16];
        let (len, n) = if l < 0x80 {
            (l as usize, 1)
        } else {
            let k = (l & 0x7f) as usize;
            (b[at + 17..at + 17 + k].iter().fold(0usize, |a, x| a << 8 | *x as usize), 1 + k)
        };
        o.push((key, at + 16 + n, len));
        at += 16 + n + len;
    }
    assert_eq!(at, b.len(), "the file is a sequence of KLVs");
    o
}
fn be64(b: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(b[at..at + 8].try_into().unwrap())
}

/// OP1a at 29.97 with two sound tracks of changing size: every frame and every sample comes back where it was, in sync, with its time code;
/// the clauses of the partitions, the index and the random index pack hold.
#[test]
fn op1a_comes_back_frame_by_frame() {
    let e = vc3();
    let rate = Rate { num: 30000, den: 1001 };
    let tracks = vec![
        Track::Picture(picture(&e)),
        Track::Sound(Sound { channels: 2, bits: 24, rate: 48000 }),
        Track::Sound(Sound { channels: 1, bits: 24, rate: 48000 }),
    ];
    let path = scratch("op1a.mxf");
    let mut w = Writer::create(&path, description(Pattern::Op1a, rate, tracks, None)).unwrap();
    let n = 12u64;
    let (mut a, mut b) = (0u64, 0u64);
    let mut frames = vec![];
    for k in 0..n {
        let f = frame(&e, k);
        let (s1, s2) = (sound(rate, k, 2, &mut a), sound(rate, k, 1, &mut b));
        w.frame(&[&f, &s1, &s2]).unwrap();
        frames.push(f);
    }
    let size = w.finish().unwrap().0;
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(size, bytes.len() as u64);
    // Pounce's reader
    let c = pn_demux::open(&path).unwrap();
    let v = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    assert_eq!(v.codec, "dnxhd");
    assert_eq!(v.samples.len() as u64, n);
    for (k, s) in v.samples.iter().enumerate() {
        assert_eq!(&bytes[s.offset as usize..][..s.size as usize], &frames[k][..], "frame {k}");
        assert_eq!(s.pts, k as i64 * 1001);
    }
    let vd = v.video.as_ref().unwrap();
    assert_eq!((vd.coded_w, vd.coded_h, vd.bit_depth, vd.chroma), (256, 144, 8, 422));
    let sounds: Vec<_> = c.tracks.iter().filter(|t| t.kind == pn_demux::Kind::Audio).collect();
    assert_eq!(sounds.len(), 2);
    for (t, (channels, total)) in sounds.iter().zip([(2u32, a), (1, b)]) {
        let ad = t.audio.as_ref().unwrap();
        assert_eq!((ad.channels, ad.bits, ad.sample_rate as u32), (channels, 24, 48000));
        let got: u64 = t.samples.iter().map(|s| s.dur as u64).sum();
        assert_eq!(got, total);
        // the samples are in their places: the first of every package says where it is
        for s in t.samples.iter() {
            let first = u32::from_le_bytes([bytes[s.offset as usize], bytes[s.offset as usize + 1], bytes[s.offset as usize + 2], 0]);
            assert_eq!(first, (s.pts as u32 * 8) & 0xff_ffff);
        }
        // in sync: as long as the pictures, within a sample (12 frames of 29.97 are 19219.2 samples)
        assert!((t.duration.secs() - v.duration.secs()).abs() < 1.0 / 48000.0, "{:?} {:?}", t.duration, v.duration);
    }
    let tc = c.tracks.iter().find(|t| t.timecode.is_some()).and_then(|t| t.timecode.as_ref()).unwrap();
    assert_eq!((tc.0, tc.2), (10 * 3600 * 30, true));
    // the clauses: header closed and complete (ST 377-1 Table 6), footer, random index pack (Table 29, 30), index (Table 26 to 28)
    let all = klvs(&bytes);
    let packs: Vec<_> = all.iter().filter(|k| k.0[..13] == labels::partition(0, 0)[..13] && matches!(k.0[13], 2..=4 | 0x11)).collect();
    assert_eq!(packs.iter().map(|k| (k.0[13], k.0[14])).collect::<Vec<_>>(), vec![(2, 4), (3, 4), (4, 4), (0x11, 1)]);
    let (head, foot) = (packs[0], packs[2]);
    assert_eq!(be64(&bytes, head.1 + 24), (foot.1 - 20) as u64, "the header says where the footer is");
    assert_eq!(&bytes[head.1 + 64..head.1 + 80], &labels::OP1A);
    let rip = packs[3];
    assert_eq!(u32::from_be_bytes(bytes[bytes.len() - 4..].try_into().unwrap()) as usize, bytes.len() - (rip.1 - 20));
    let at: Vec<u64> = (0..3).map(|k| be64(&bytes, rip.1 + 12 * k + 4)).collect();
    assert_eq!(at, vec![0, (packs[1].1 - 20) as u64, (foot.1 - 20) as u64]);
    // HeaderByteCount: from the primer to the end of the last set
    let header_bytes = be64(&bytes, head.1 + 32) as usize;
    assert_eq!(head.1 + head.2 + header_bytes, packs[1].1 - 20);
    // index: one entry a frame, at the content package; the second sound track begins a slice
    let essence = packs[1].1 + packs[1].2;
    let index = all.iter().find(|k| k.0 == labels::INDEX_SEGMENT).unwrap();
    let tags = local(&bytes[index.1..index.1 + index.2]);
    let entries = &tags[&0x3f0a];
    let (count, len) = (u32::from_be_bytes(entries[..4].try_into().unwrap()), u32::from_be_bytes(entries[4..8].try_into().unwrap()));
    assert_eq!((count, len, tags[&0x3f08][0]), (n as u32, 15, 1));
    let cps: Vec<usize> = all
        .iter()
        .filter(|k| k.0[..12] == labels::element(0, 0, 0, 0)[..12] && k.0[12] == labels::PICTURE_ITEM)
        .map(|k| k.1 - 20 - essence)
        .collect();
    for (i, e) in entries[8..].chunks_exact(15).enumerate() {
        assert_eq!(be64(e, 3) as usize, cps[i]);
        assert_eq!(e[2], 0x80);
        let slice = u32::from_be_bytes(e[11..15].try_into().unwrap()) as usize;
        let second = all
            .iter()
            .filter(|k| k.0[..12] == labels::element(0, 0, 0, 0)[..12] && k.0[12] == labels::SOUND_ITEM && k.0[15] == 2)
            .nth(i)
            .unwrap();
        assert_eq!(cps[i] + slice, second.1 - 20 - essence, "the slice of unit {i} begins with the second sound");
    }
    std::fs::remove_file(&path).unwrap();
}
/// The properties of a local set (2-byte tags and lengths).
fn local(v: &[u8]) -> std::collections::HashMap<u16, Vec<u8>> {
    let mut o = std::collections::HashMap::new();
    let mut at = 0;
    while at + 4 <= v.len() {
        let (t, n) = (u16::from_be_bytes([v[at], v[at + 1]]), u16::from_be_bytes([v[at + 2], v[at + 3]]) as usize);
        o.insert(t, v[at + 4..at + 4 + n].to_vec());
        at += 4 + n;
    }
    o
}
/// OP-Atom: one file of pictures and one of sound, clip wrapped, each with its index in the footer (ST 390 8.2.4) and the file package as
/// the primary one; both last as long, and every frame comes back.
#[test]
fn op_atom_comes_back() {
    let e = vc3();
    let rate = Rate { num: 25, den: 1 };
    let (pv, ps) = (scratch("atom_v.mxf"), scratch("atom_a.mxf"));
    let mut v = Writer::create(&pv, description(Pattern::Atom, rate, vec![Track::Picture(picture(&e))], None)).unwrap();
    let mut s =
        Writer::create(&ps, description(Pattern::Atom, rate, vec![Track::Sound(Sound { channels: 2, bits: 24, rate: 48000 })], None))
            .unwrap();
    let mut frames = vec![];
    let mut from = 0;
    for k in 0..10 {
        let f = frame(&e, k);
        v.append(&f, 1).unwrap();
        frames.push(f);
        let a = sound(rate, k, 2, &mut from);
        s.append(&a, a.len() as u64 / 6).unwrap();
    }
    v.finish().unwrap();
    s.finish().unwrap();
    let bytes = std::fs::read(&pv).unwrap();
    let c = pn_demux::open(&pv).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    assert_eq!(t.samples.len(), 10);
    for (k, x) in t.samples.iter().enumerate() {
        assert_eq!(&bytes[x.offset as usize..][..x.size as usize], &frames[k][..]);
    }
    let all = klvs(&bytes);
    let head = &all[0];
    assert_eq!(&bytes[head.1 + 64..head.1 + 80], &labels::OP_ATOM);
    let index = all.iter().find(|k| k.0 == labels::INDEX_SEGMENT).unwrap();
    let tags = local(&bytes[index.1..index.1 + index.2]);
    assert_eq!(u32::from_be_bytes(tags[&0x3f05][..].try_into().unwrap()), e.frame_bytes() as u32);
    assert_eq!(be64(&tags[&0x3f0d], 0), 10);
    let a = pn_demux::open(&ps).unwrap();
    let at = a.tracks.iter().find(|t| t.kind == pn_demux::Kind::Audio).unwrap();
    assert_eq!(at.samples.iter().map(|s| s.dur as u64).sum::<u64>(), 19200);
    assert_eq!(at.duration, t.duration);
    std::fs::remove_file(&pv).unwrap();
    std::fs::remove_file(&ps).unwrap();
}
/// AS-11 core metadata: a static track of the material package, a segment, the framework with its properties under dynamic tags that the
/// primer announces (register: DM_AS_11_Core_Framework), and the scheme in the preface.
#[test]
fn as11_core_is_written() {
    let e = vc3();
    let a = As11 {
        series_title: "Series".into(),
        programme_title: "Programme".into(),
        episode_title_number: "Episode 3".into(),
        shim_name: "Shim".into(),
        shim_version: (1, 2),
        audio_track_layout: 3,
        primary_audio_language: "eng".into(),
        closed_captions_present: false,
    };
    let path = scratch("as11.mxf");
    let mut w =
        Writer::create(&path, description(Pattern::Op1a, Rate { num: 25, den: 1 }, vec![Track::Picture(picture(&e))], Some(a))).unwrap();
    w.frame(&[&frame(&e, 0)]).unwrap();
    w.finish().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let all = klvs(&bytes);
    let primer = all.iter().find(|k| k.0 == labels::PRIMER).unwrap();
    let p = &bytes[primer.1 + 8..primer.1 + primer.2];
    let map: std::collections::HashMap<u16, Ul> =
        p.chunks_exact(18).map(|e| (u16::from_be_bytes([e[0], e[1]]), e[2..].try_into().unwrap())).collect();
    let fw = all.iter().find(|k| k.0 == labels::AS11_CORE).unwrap();
    let tags = local(&bytes[fw.1..fw.1 + fw.2]);
    let by = |ul: Ul| tags.iter().find(|(t, _)| map.get(t) == Some(&ul)).map(|x| x.1.clone()).unwrap();
    let text = |v: Vec<u8>| String::from_utf16(&v.chunks_exact(2).map(|x| u16::from_be_bytes([x[0], x[1]])).collect::<Vec<_>>()).unwrap();
    assert_eq!(text(by(labels::AS11_SERIES_TITLE)), "Series");
    assert_eq!(text(by(labels::AS11_PROGRAMME_TITLE)), "Programme");
    assert_eq!(text(by(labels::AS11_EPISODE_TITLE_NUMBER)), "Episode 3");
    assert_eq!(text(by(labels::AS11_PRIMARY_AUDIO_LANGUAGE)), "eng");
    assert_eq!(by(labels::AS11_SHIM_VERSION), vec![1, 2]);
    assert_eq!(by(labels::AS11_AUDIO_TRACK_LAYOUT), vec![3]);
    assert!(tags.keys().filter(|t| **t != 0x3c0a).all(|t| *t >= 0x8000), "dynamic tags");
    // a segment refers to the framework, a static track holds it, the preface names the scheme
    let seg = all.iter().find(|k| k.0 == labels::set(labels::kind::DM_SEGMENT)).unwrap();
    assert_eq!(local(&bytes[seg.1..seg.1 + seg.2])[&0x6101], tags[&0x3c0a]);
    assert!(all.iter().any(|k| k.0 == labels::set(labels::kind::STATIC_TRACK)));
    let pre = all.iter().find(|k| k.0 == labels::set(labels::kind::PREFACE)).unwrap();
    assert_eq!(&local(&bytes[pre.1..pre.1 + pre.2])[&0x3b0b][8..], &labels::AS11_SCHEME);
    // and the file is still read as before
    assert_eq!(pn_demux::open(&path).unwrap().tracks.iter().filter(|t| t.kind == pn_demux::Kind::Video).count(), 1);
    std::fs::remove_file(&path).unwrap();
}
/// While it is written, a file has an open header, and what is in it can be read: as many frames as have been flushed.
#[test]
fn a_file_that_grows_is_read_as_far_as_it_goes() {
    let e = vc3();
    let path = scratch("growing.mxf");
    let mut w = Writer::create(
        &path,
        description(
            Pattern::Op1a,
            Rate { num: 25, den: 1 },
            vec![Track::Picture(picture(&e)), Track::Sound(Sound { channels: 2, bits: 24, rate: 48000 })],
            None,
        ),
    )
    .unwrap();
    let mut from = 0;
    for k in 0..5 {
        let s = sound(Rate { num: 25, den: 1 }, k, 2, &mut from);
        w.frame(&[&frame(&e, k), &s]).unwrap();
    }
    w.flush().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!((bytes[13], bytes[14]), (2, 1), "open and incomplete");
    let c = pn_demux::open(&path).unwrap();
    let v = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    assert_eq!(v.samples.len(), 5);
    w.finish().unwrap();
    std::fs::remove_file(&path).unwrap();
}
/// A picture of 16 MB and more (4K without loss) has a length of four bytes: the frame after it is found.
#[test]
fn pictures_of_many_bytes_have_their_length() {
    let path = scratch("large.mxf");
    let head = [0xffu8, 0x4f, 0xff, 0x51, 0, 41, 0, 0, 0, 0, 0, 64, 0, 0, 0, 64];
    let frames: Vec<Vec<u8>> = [17 << 20, 1000]
        .iter()
        .map(|n| {
            let mut v = head.to_vec();
            v.resize(*n, 7);
            v
        })
        .collect();
    let p = j2k::Pictures { width: 64, height: 64, rate: (24, 1), rgb: true, chroma: 444, bits: 12, xyz: false, timecode: None };
    j2k::write(std::fs::File::create(&path).unwrap(), &frames, &p, None).unwrap();
    let c = pn_demux::open(&path).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    let got: Vec<usize> = t.samples.iter().map(|s| c.read_sample(t, s).unwrap().len()).collect();
    assert_eq!(got, [17 << 20, 1000]);
    std::fs::remove_file(&path).unwrap();
}
