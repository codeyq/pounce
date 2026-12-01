//! Hand-built ISO-BMFF structures: edit lists, open GOP, sample entries, sample size and group boxes, damage.
mod common;
#[path = "common/bmff.rs"]
mod bmff;
use bmff::*;
use pn_base::*;
use pn_demux::*;

fn write(name: &str, b: &[u8]) -> std::path::PathBuf {
    let d = common::dir().join("structure");
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(name);
    std::fs::write(&p, b).unwrap();
    p
}
fn open_bytes(name: &str, b: &[u8]) -> Container { open(&write(name, b)).unwrap() }
fn prores(n: u32) -> T { video(visual(b"apch", 1920, 1080, &[]), 24, 1, n, 64, 1920, 1080) }
fn movie(t: &[T]) -> Vec<u8> { file(b"qt  ", &[], &moov(24, 100, t, &[]), &[]) }
fn v(c: &Container) -> (&Track, FrameIndex) { let t = c.nth(Kind::Video, 0).unwrap(); (t, frame_index(t)) }
/// Presented samples as (sample number in the file, pts in 1/24 s).
fn shown(t: &Track, ix: &FrameIndex) -> Vec<(u64, i64)> { ix.frames.iter().map(|f| ((t.samples[f.0 as usize].offset - 64) / 100, f.1.to_scale(24))).collect() }

#[test]
fn edit_lists() {
    // trim: 3 frames starting at 4
    let c = open_bytes("trim.mov", &movie(&[T { elst: vec![(3, 4)], ..prores(12) }]));
    let (t, ix) = v(&c);
    assert_eq!(shown(t, &ix), [(4, 0), (5, 1), (6, 2)]);
    assert_eq!((t.duration, ix.duration, t.start), (Time::from_scale(3, 24), Time::from_scale(3, 24), Time::ZERO));
    // two segments, the second one earlier in the media, with a gap of 5 in between
    let c = open_bytes("segments.mov", &movie(&[T { elst: vec![(3, 6), (5, -1), (2, 1)], ..prores(12) }]));
    let (t, ix) = v(&c);
    assert_eq!(shown(t, &ix), [(6, 0), (7, 1), (8, 2), (1, 8), (2, 9)]);
    assert_eq!(ix.duration, Time::from_scale(10, 24));
    // the same media twice
    let c = open_bytes("repeat.mov", &movie(&[T { elst: vec![(2, 0), (2, 0)], ..prores(4) }]));
    let (t, ix) = v(&c);
    assert_eq!(shown(t, &ix), [(0, 0), (1, 1), (0, 2), (1, 3)]);
    // an edit beyond the media is ignored
    let c = open_bytes("bogus.mov", &movie(&[T { elst: vec![(5, 1000)], ..prores(4) }]));
    assert_eq!(v(&c).1.frames.len(), 4);
    // contiguous segments are one
    let c = open_bytes("contiguous.mov", &movie(&[T { elst: vec![(2, 1), (3, 3)], ..prores(12) }]));
    let (t, ix) = v(&c);
    assert_eq!(shown(t, &ix), [(1, 0), (2, 1), (3, 2), (4, 3), (5, 4)]);
    assert_eq!(t.samples.len(), 12);
    // long GOP: the second segment starts mid-GOP, pre-roll samples are decoded but not shown
    let g = T { stss: Some(vec![1, 5, 9]), elst: vec![(2, 0), (2, 6)], ..video(visual(b"avc1", 640, 360, &[&avcc(&avc_sps(100, 8, 1, 40, 23, None))]), 24, 1, 12, 64, 640, 360) };
    let c = open_bytes("gop.mov", &movie(&[g]));
    let (t, ix) = v(&c);
    assert_eq!(shown(t, &ix), [(0, 0), (1, 1), (6, 2), (7, 3)]);
    assert!(t.samples.iter().filter(|s| s.pts < 0).count() == 2 && t.samples.windows(2).all(|w| w[0].dts <= w[1].dts));
    assert_eq!(ix.sync_before(ix.frames[2].0), 2);
    // audio late by 2 s, video late by 1 s: the clock starts with the picture
    let a = T { id: 2, handler: *b"soun", ts: 48000, dur: 48000, entry: sound(b"sowt", 2, 16, 48000, &[]), stts: vec![(1000, 1)], uniform: 4, count: 1000, stsc: vec![[1, 1000, 1]], chunks: vec![64], elst: vec![(48, -1), (24, 100)], ..Default::default() };
    let c = open_bytes("late.mov", &movie(&[T { elst: vec![(24, -1), (12, 0)], ..prores(12) }, a.clone()]));
    let t = c.nth(Kind::Audio, 0).unwrap();
    assert_eq!((c.nth(Kind::Video, 0).unwrap().start, t.start), (Time::ZERO, Time::SECOND));
    assert_eq!((t.samples[0].pts, t.samples[0].dur, t.samples[0].offset, t.duration), (0, 900, 464, Time::from_scale(900, 48000)));
    // audio that starts before the picture has a negative start
    let c = open_bytes("early.mov", &movie(&[T { elst: vec![(24, -1), (12, 0)], ..prores(12) }, T { elst: vec![], ..a.clone() }]));
    assert_eq!(c.nth(Kind::Audio, 0).unwrap().start, -Time::SECOND);
    // PCM edits are cut to the sample
    let c = open_bytes("pcm.mov", &movie(&[T { elst: vec![(0, -1), (1, 100), (1, 500)], ..a }]));
    let t = c.nth(Kind::Audio, 0).unwrap();
    assert_eq!(t.samples.iter().map(|s| (s.offset - 64, s.size, s.pts)).collect::<Vec<_>>(), [(400, 3600, 0), (2000, 2000, 2000)]);
    // ten frames of 29.97 in a millisecond movie clock: rounding does not cost sound
    let a = T { id: 1, handler: *b"soun", ts: 48000, dur: 16016, entry: sound(b"sowt", 2, 16, 48000, &[]), stts: vec![(16016, 1)], uniform: 4, count: 16016, stsc: vec![[1, 16016, 1]], chunks: vec![64], ..Default::default() };
    for (dur, frames) in [(333, 16016), (334, 16016), (330, 15840)] {
        let c = open_bytes("rounded.mov", &file(b"qt  ", &[], &moov(1000, 334, &[T { elst: vec![(dur, 0)], ..a.clone() }], &[]), &[&[0; 70_000]]));
        let t = c.nth(Kind::Audio, 0).unwrap();
        assert_eq!((t.samples.iter().map(|s| s.dur).sum::<u32>(), t.duration), (frames, Time::from_scale(frames as i64, 48000)), "{dur} ms");
    }
}
/// Access units: 4-byte length + NAL header.
fn au(hevc: bool, ty: u8) -> Vec<u8> {
    let mut o = if hevc { cat(&[&u32s(&[96]), &[ty << 1, 1]]) } else { cat(&[&u32s(&[96]), &[ty | 0x60, 0x88]]) };
    o.resize(100, 0x55);
    o
}
#[test]
fn gop_structure() {
    // decode order I P B B with the first picture shown third (Sony XAVC): IDR, leading pictures decodable
    let cfg = avcc(&avc_sps(122, 10, 2, 240, 135, None));
    let sony = |ty: u8| {
        let t = T { ctts: (0..4).flat_map(|_| [(1, 3000), (2, 0)]).collect(), stss: Some(vec![1, 7]), elst: vec![(12, 1000)], stts: vec![(12, 1000)], ts: 24000, ..video(visual(b"avc1", 3840, 2160, &[&cfg]), 24000, 1000, 12, 64, 3840, 2160) };
        let data: Vec<u8> = (0..12).flat_map(|i| au(false, if i == 0 { 5 } else if i == 6 { ty } else { 1 })).collect();
        file(b"XAVC", &data, &moov(24, 12, &[t], &[]), &[])
    };
    let c = open_bytes("sony.mp4", &sony(5));
    let (t, ix) = v(&c);
    assert_eq!((t.open_gop, ix.leading.len(), ix.frames.len(), ix.vfr), (None, 0, 12, false));
    assert_eq!(ix.frames.iter().map(|f| f.0).take(6).collect::<Vec<_>>(), [1, 2, 0, 4, 5, 3]);
    assert_eq!((ix.frames[0].1, t.samples[0].pts, ix.sync_before(7)), (Time::ZERO, 2000, 6));
    assert!(t.samples.iter().all(|s| s.dts <= s.pts));
    // same with a recovery point I picture as second sync sample: its leading pictures need the first GOP
    let c = open_bytes("open.mp4", &sony(1));
    let (t, ix) = v(&c);
    assert_eq!(t.open_gop, Some(6));
    assert_eq!((ix.leading.as_slice(), ix.frames.len()), (&[7, 8][..], 12));
    assert_eq!((ix.sync_before(6), ix.sync_before(7), ix.sync_before(8), ix.sync_before(9)), (6, 0, 0, 6));
    // HEVC starting at a CRA: its leading pictures can never be decoded and are not presented
    let t = T { ctts: (0..4).flat_map(|_| [(1, 3000), (2, 0)]).collect(), stss: Some(vec![1, 7]), stts: vec![(12, 1000)], ..video(hevc_entry(10, 1, 640, 360, None, &[]), 24000, 1000, 12, 64, 640, 360) };
    let data: Vec<u8> = (0..12).flat_map(|i| au(true, if i == 0 || i == 6 { 21 } else if i % 6 < 3 { 8 } else { 1 })).collect();
    let c = open_bytes("cra.mp4", &file(b"isom", &data, &moov(24, 12, &[t], &[]), &[]));
    let (t, ix) = v(&c);
    assert_eq!((t.open_gop, ix.leading.as_slice()), (Some(0), &[7, 8][..]));
    assert_eq!((ix.frames.len(), ix.frames[0].0, ix.frames[0].1), (10, 0, Time::ZERO));
    assert_eq!((t.samples[1].pts, t.samples[2].pts), (-2000, -1000));
}
#[test]
fn sample_tables() {
    // stz2 with 4, 8 and 16 bit fields
    let base = prores(6);
    let stsz = fbx(b"stsz", 0, 0, &[&u32s(&[0, 6]), &u32s(&base.sizes)]);
    for (bits, sizes, raw) in [(4u8, [1u32, 2, 3, 4, 5, 6], vec![0x12, 0x34, 0x56]), (8, [10, 20, 30, 40, 50, 60], vec![10, 20, 30, 40, 50, 60]), (16, [100, 200, 300, 400, 500, 600], u16s(&[100, 200, 300, 400, 500, 600]))] {
        let mut m = movie(std::slice::from_ref(&base));
        let z = fbx(b"stz2", 0, 0, &[&[0, 0, 0, bits], &u32s(&[6]), &raw]);
        let i = m.windows(stsz.len()).position(|w| w == stsz).unwrap();
        // same total size: pad with a free box
        let pad = bx(b"free", &[&vec![0; stsz.len() - z.len() - 8]]);
        m.splice(i..i + stsz.len(), cat(&[&z, &pad]));
        let c = open_bytes("stz2.mov", &m);
        assert_eq!(v(&c).0.samples.iter().map(|s| s.size).collect::<Vec<_>>(), sizes, "{bits} bit");
    }
    // several sample entries: samples 0-3 use entry 1, 4-5 entry 2
    let (a, b) = (visual(b"avc1", 640, 360, &[&avcc(&avc_sps(100, 8, 1, 40, 23, None))]), visual(b"avc1", 640, 360, &[&avcc(&avc_sps(77, 8, 1, 40, 23, None))]));
    for (elst, runs) in [(vec![], [(0, 100), (4, 77)]), (vec![(2, 4), (1, 0)], [(0, 77), (2, 100)])] {
        let t = T { stsc: vec![[1, 4, 1], [2, 2, 2]], chunks: vec![64, 464], elst, ..video(a.clone(), 24, 1, 6, 64, 640, 360) };
        let mut m = movie(std::slice::from_ref(&t));
        let (one, two) = (fbx(b"stsd", 0, 0, &[&u32s(&[1]), &a]), fbx(b"stsd", 0, 0, &[&u32s(&[2]), &a, &b]));
        let i = m.windows(one.len()).position(|w| w == one).unwrap();
        m.splice(i..i + one.len(), two.iter().copied());
        // fix the sizes of the enclosing boxes
        for k in [b"moov", b"trak", b"mdia", b"minf", b"stbl"] {
            let j = m.windows(4).position(|w| w == k).unwrap() - 4;
            let n = u32::from_be_bytes(m[j..j + 4].try_into().unwrap()) + b.len() as u32;
            m[j..j + 4].copy_from_slice(&n.to_be_bytes());
        }
        let c = open_bytes("two_entries.mov", &m);
        let t = v(&c).0;
        assert_eq!(t.desc_runs.iter().map(|d| (d.first, d.atoms[0].1[1])).collect::<Vec<_>>(), runs);
        assert_eq!((t.video.as_ref().unwrap().profile.as_str(), t.desc_runs[0].codec.as_str()), ("High", "h264"));
    }
    // Annex-B samples in a file without avcC
    let sps = avc_sps(122, 10, 2, 120, 68, Some((false, 1, 1, 1)));
    let mut data = cat(&[&[0, 0, 0, 1], &[9, 0xf0], &[0, 0, 0, 1], &sps, &[0, 0, 0, 1], &[0x68, 0xee, 0x3c, 0x80], &[0, 0, 1, 0x65, 0x88]]);
    data.resize(100, 0x11);
    let c = open_bytes("annexb.mov", &file(b"qt  ", &data, &moov(24, 1, &[video(visual(b"ai13", 1920, 1088, &[]), 24, 1, 1, 64, 1920, 1088)], &[]), &[]));
    let t = v(&c).0;
    assert_eq!((t.codec.as_str(), t.framing, t.video.as_ref().unwrap().bit_depth, t.video.as_ref().unwrap().chroma), ("h264", Framing::AnnexB, 10, 422));
    assert!(t.atom("avcC").is_some_and(|a| a[1] == 122 && a.windows(4).any(|w| w == [0x68, 0xee, 0x3c, 0x80])));
}
#[test]
fn picture_geometry() {
    let probe = |name: &str, b: &[u8]| pn_demux::probe(&write(name, b)).unwrap().video[0].clone();
    let m = |a: i32, b: i32, c: i32, d: i32| Some([a * 65536, b * 65536, 0, c * 65536, d * 65536, 0, 0, 0, 0x4000_0000]);
    for (n, mat, rot, mir, w, h) in [("0", m(1, 0, 0, 1), 0, false, 1920, 1080), ("90", m(0, 1, -1, 0), 90, false, 1080, 1920), ("180", m(-1, 0, 0, -1), 180, false, 1920, 1080), ("270", m(0, -1, 1, 0), 270, false, 1080, 1920), ("h", m(-1, 0, 0, 1), 0, true, 1920, 1080), ("v", m(1, 0, 0, -1), 180, true, 1920, 1080)] {
        let i = probe(&format!("rot{n}.mov"), &movie(&[T { matrix: mat, ..prores(2) }]));
        assert_eq!((i.rotation, i.mirrored, i.width, i.height), (rot, mir, w, h), "{n}");
    }
    // clean aperture, pixel aspect, rotation together: 1440x1088 coded, 1440x1080 shown, 4:3 pixels, rotated
    let e = visual(b"apch", 1440, 1088, &[&bx(b"clap", &[&u32s(&[1440, 1, 1080, 1, 0, 1]), &i32s(&[-4, 1])]), &bx(b"pasp", &[&u32s(&[4, 3])])]);
    let i = probe("clap.mov", &movie(&[T { entry: e, matrix: m(0, 1, -1, 0), ..prores(2) }]));
    assert_eq!((i.width, i.height, i.coded_w, i.coded_h, i.rotation), (1080, 1920, 1440, 1088, 90));
    assert!((i.par - 4. / 3.).abs() < 1e-9);
    // a track as large as the raster does not squeeze the pixels of its clean aperture (QuickTime shows 600x320)
    let e = || visual(b"apch", 640, 360, &[&bx(b"clap", &[&u32s(&[600, 1, 320, 1, 0, 1]), &i32s(&[0, 1])])]);
    for (w, h) in [(640, 360), (600, 320)] {
        let i = probe("clap_whole.mov", &movie(&[T { w, h, entry: e(), ..prores(2) }]));
        assert_eq!((i.width, i.height, i.par), (600, 320, 1.0), "{w}x{h}");
    }
    // presentation size without pasp
    let i = probe("tkhd.mov", &movie(&[T { w: 2048, h: 858, entry: visual(b"apch", 1920, 1080, &[]), ..prores(2) }]));
    assert!((i.par - 2048. / 858. / (1920. / 1080.)).abs() < 1e-3);
    // colour boxes
    let e = hevc_entry(10, 1, 640, 360, Some((false, 1, 1, 1)), &[&colr_nclx(9, 16, 9, false), &bx(b"mdcv", &[&u16s(&[13250, 34500, 7500, 3000, 34000, 16000, 15635, 16450]), &u32s(&[10_000_000, 50])]), &bx(b"clli", &[&u16s(&[1000, 400])]), &bx(b"fiel", &[&[2, 6]])]);
    let i = probe("hdr.mp4", &file(b"mp42", &[], &moov(24, 2, &[video(e, 24, 1, 2, 64, 640, 360)], &[]), &[]));
    assert_eq!((i.tags.primaries, i.tags.transfer, i.tags.matrix, i.tags.master_max, i.tags.master_min, i.tags.max_cll, i.tags.max_fall), (9, 16, 9, 1000., 0.005, 1000., 400.));
    assert_eq!((i.interlaced, i.top_field_first, i.bit_depth), (true, false, 10));
    // the container contradicts the stream: reported, and the full-range hint follows the only statement there is
    let p = pn_demux::probe(&write("hdr.mp4", &file(b"mp42", &[], &moov(24, 2, &[video(hevc_entry(10, 1, 640, 360, Some((false, 1, 1, 1)), &[&colr_nclx(9, 16, 9, true)]), 24, 1, 2, 64, 640, 360)], &[]), &[]))).unwrap();
    assert!(p.color_space == "pq" && p.color_reason.contains("stream says BT.709") && p.color_reason.contains("container says full range"), "{}", p.color_reason);
    assert!(!p.video[0].tags.full_range);
    let p = pn_demux::probe(&write("full.mp4", &file(b"mp42", &[], &moov(24, 2, &[video(hevc_entry(10, 1, 640, 360, None, &[&colr_nclx(1, 1, 1, true)]), 24, 1, 2, 64, 640, 360)], &[]), &[]))).unwrap();
    assert_eq!((p.range_hint, p.video[0].tags.full_range), (1, false));
}
#[test]
fn sound_descriptions() {
    let au = |e: Vec<u8>, uniform: u32| {
        let t = T { id: 1, handler: *b"soun", ts: 48000, dur: 400, entry: e, stts: vec![(400, 1)], uniform, count: 400, stsc: vec![[1, 400, 1]], chunks: vec![64], ..Default::default() };
        let c = open_bytes("sound.mov", &file(b"qt  ", &[], &moov(48000, 400, &[t], &[]), &[]));
        let t = c.nth(Kind::Audio, 0).unwrap();
        (t.codec.clone(), t.audio.clone().unwrap(), t.samples.iter().map(|s| (s.size, s.dur)).collect::<Vec<_>>())
    };
    // version 2 lpcm: 24-bit little-endian integer in 24 bits, 4 channels
    let v2 = |flags: u32, bits: u32, bpf: u32| bx(b"lpcm", &[&[0, 0, 0, 0, 0, 0, 0, 1], &u16s(&[2, 0]), &[0; 4], &u16s(&[3, 16, 0xfffe, 0]), &u32s(&[0x10000, 72]), &48000f64.to_be_bytes(), &u32s(&[4, 0x7f00_0000, bits, flags, bpf, 1])]);
    let (c, a, s) = au(v2(4 | 8, 24, 12), 12);
    assert_eq!((c.as_str(), a.channels, a.bits, a.big_endian, a.float, a.signed, a.bytes_per_frame, s.as_slice()), ("pcm", 4, 24, false, false, true, 12, &[(4800, 400)][..]));
    let (_, a, _) = au(v2(1 | 2 | 8, 32, 16), 16);
    assert_eq!((a.float, a.big_endian, a.bits), (true, true, 32));
    // version 1 in24 with a little-endian wave atom
    let wave = bx(b"wave", &[&bx(b"frma", &[b"in24"]), &bx(b"enda", &[&u16s(&[1])]), &[0, 0, 0, 8, 0, 0, 0, 0]]);
    let v1 = bx(b"in24", &[&[0, 0, 0, 0, 0, 0, 0, 1], &u16s(&[1, 0]), &[0; 4], &u16s(&[2, 16, 0xffff, 0]), &u32s(&[48000 << 16, 1, 3, 6, 3]), &wave]);
    let (_, a, s) = au(v1, 6);
    assert_eq!((a.bits, a.big_endian, a.bytes_per_frame, s.as_slice()), (24, false, 6, &[(2400, 400)][..]));
    // ISO 23003-5
    let (_, a, _) = au(sound(b"ipcm", 2, 16, 48000, &[&fbx(b"pcmC", 0, 0, &[&[1, 24]])]), 6);
    assert_eq!((a.bits, a.big_endian, a.bytes_per_frame), (24, false, 6));
    // old files: stsz says 1 byte per frame
    let (_, a, s) = au(sound(b"twos", 2, 16, 48000, &[]), 1);
    assert_eq!((a.bytes_per_frame, s.as_slice()), (4, &[(1600, 400)][..]));
    // IMA 4:1, QuickTime style: stsz counts frames, packets hold 64
    let ima = bx(b"ima4", &[&[0, 0, 0, 0, 0, 0, 0, 1], &u16s(&[1, 0]), &[0; 4], &u16s(&[1, 16, 0xfffe, 0]), &u32s(&[48000 << 16, 64, 34, 34, 2])]);
    let (c, _, s) = au(ima, 1);
    assert_eq!((c.as_str(), s.as_slice()), ("ima4", &[(238, 400)][..]));
    // fragments with one entry per PCM frame become runs, one second each
    let none = T { id: 1, handler: *b"soun", ts: 48000, entry: sound(b"sowt", 2, 16, 48000, &[]), ..Default::default() };
    let mut f = cat(&[&ftyp(b"isom"), &moov(48000, 0, &[none], &[&bx(b"mvex", &[&fbx(b"trex", 0, 0, &[&u32s(&[1, 1, 1, 4, 0])])])])]);
    for i in 0..3u32 {
        f.extend_from_slice(&bx(b"moof", &[&bx(b"traf", &[&fbx(b"tfhd", 0, 0x2_0000, &[&u32s(&[1])]), &fbx(b"tfdt", 0, 0, &[&u32s(&[i * 48000])]), &fbx(b"trun", 0, 1, &[&u32s(&[48000, 76])])])]));
        f.extend_from_slice(&bx(b"mdat", &[&vec![i as u8; 192_000]]));
    }
    let c = open_bytes("pcm_frag.mp4", &f);
    let t = c.nth(Kind::Audio, 0).unwrap();
    assert_eq!((t.samples.iter().map(|s| (s.pts, s.dur, s.size)).collect::<Vec<_>>(), t.duration), ((0..3).map(|i| (i * 48000, 48000, 192_000)).collect(), Time::from_scale(3, 1)));
    assert_eq!(c.read_sample(t, &t.samples[2]).unwrap()[..], vec![2u8; 192_000][..]);
}
#[test]
fn damaged_files() {
    // payload cut off: complete samples survive
    let whole = cat(&[&ftyp(b"isom"), &moov(24, 100, &[T { chunks: vec![5000], ..prores(12) }], &[]), &bx(b"free", &[&vec![0; 4000]])]);
    let mut b = whole.clone();
    b.resize(5000, 0);
    b.extend_from_slice(&[7; 550]);
    let c = open_bytes("cut.mov", &b);
    assert_eq!((v(&c).1.frames.len(), c.meta.get("truncated").map(String::as_str)), (5, Some("1")));
    // mdat size too large: the movie header behind it is still found
    let mut m = movie(&[prores(6)]);
    let i = m.windows(4).position(|w| w == b"mdat").unwrap();
    m[i - 4..i].copy_from_slice(&0x7fff_ffffu32.to_be_bytes());
    assert_eq!(v(&open_bytes("bad_mdat.mov", &m)).1.frames.len(), 6);
    // no movie header, empty, tiny and foreign files fail cleanly
    for (n, b) in [("no_moov.mov", bx(b"mdat", &[&[0; 100]])), ("empty.mov", vec![]), ("tiny.mov", vec![0, 0]), ("text.mov", b"hello world, this is not a movie at all".to_vec()), ("zero.mov", vec![0; 10000]), ("ff.mov", vec![0xff; 10000])] {
        let p = write(n, &b);
        assert!(open(&p).is_err() && probe(&p).is_err(), "{n}");
    }
    assert!(open(std::path::Path::new("/nonexistent/x.mov")).is_err());
    // boxes nested in themselves, zero sizes, huge counts
    let mut m = movie(&[prores(6)]);
    for t in [b"stsz", b"stco", b"stsc", b"stts"] {
        let i = m.windows(4).position(|w| w == t).unwrap();
        m[i + 8..i + 12].copy_from_slice(&u32::MAX.to_be_bytes());
    }
    let _ = open(&write("counts.mov", &m));
}
#[test]
fn hdr_sei() {
    if !common::have_ffmpeg() {
        return;
    }
    let p = common::make("hevc_hdr10.mp4", "-f lavfi -i testsrc2=s=320x180:r=24:d=2 -c:v libx265 -preset ultrafast -x265-params log-level=error:pools=1:frame-threads=1:keyint=12:repeat-headers=1:hdr10=1:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,50):max-cll=1000,400 -pix_fmt yuv420p10le -tag:v hvc1 -color_primaries bt2020 -color_trc smpte2084 -colorspace bt2020nc -color_range tv").unwrap();
    let i = probe(&p).unwrap();
    let t = &i.video[0].tags;
    assert_eq!((t.master_max, t.master_min, t.max_cll, t.max_fall, i.color_space.as_str()), (1000., 0.005, 1000., 400., "pq"));
}
