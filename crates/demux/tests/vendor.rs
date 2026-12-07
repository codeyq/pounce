//! Hand-built camera files for vendor boxes ffmpeg cannot write: metadata, timecode and log detection.
mod common;
#[path = "common/bmff.rs"]
mod bmff;
use bmff::*;
use pn_base::*;
use pn_model::MediaInfo;
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let d = common::dir().join("vendor").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Writes the file (and sidecars) into its own directory and probes it.
fn probe(name: &str, bytes: &[u8], sidecars: &[(&str, &str)]) -> MediaInfo {
    let d = dir(&name.replace('.', "_"));
    let p = d.join(name);
    std::fs::write(&p, bytes).unwrap();
    for (n, s) in sidecars {
        std::fs::write(d.join(n), s).unwrap();
    }
    pn_demux::probe(&p).unwrap()
}
fn m<'a>(i: &'a MediaInfo, k: &str) -> &'a str { i.meta.get(k).map(String::as_str).unwrap_or("") }
#[track_caller]
fn is(i: &MediaInfo, id: &str, conf: std::ops::Range<f32>, words: &[&str]) {
    assert_eq!(i.color_space, id, "{} ({})", i.color_reason, i.color_confidence);
    assert!(conf.contains(&i.color_confidence), "{id}: confidence {} not in {conf:?}: {}", i.color_confidence, i.color_reason);
    for w in words {
        assert!(i.color_reason.contains(w), "'{w}' missing in: {}", i.color_reason);
    }
}
// ------------------------------------------------------------------ Sony
fn nrtm(gamma: &str, prim: &str, extra: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<NonRealTimeMeta xmlns=\"urn:schemas-professionalDisc:nonRealTimeMeta:ver.2.20\">\n<Duration value=\"60\"/>\n<LtcChangeTable tcFps=\"30\" halfStep=\"true\">\n<LtcChange frameCount=\"0\" value=\"44030201\" status=\"increment\"/>\n<LtcChange frameCount=\"59\" value=\"73040201\" status=\"end\"/>\n</LtcChangeTable>\n<CreationDate value=\"2026-05-01T10:11:12+02:00\"/>\n<VideoFormat><VideoFrame videoCodec=\"AVC_3840_2160_H422P@L52\" captureFps=\"119.88p\" formatFps=\"59.94p\"/></VideoFormat>\n<Device manufacturer=\"Sony\" modelName=\"ILCE-7RM5\" serialNo=\"01234567\"/>\n<Lens modelName=\"FE 24-70mm F2.8 GM II\"/>\n<AcquisitionRecord><Group name=\"CameraUnitMetadataSet\"><Item name=\"CaptureGammaEquation\" value=\"{gamma}\"/><Item name=\"CaptureColorPrimaries\" value=\"{prim}\"/><Item name=\"CodingEquations\" value=\"rec709\"/></Group>{extra}</AcquisitionRecord>\n</NonRealTimeMeta>\n"
    )
}
fn ul(tail: u64, b7: u8) -> Vec<u8> { cat(&[&[6, 14, 0x2b, 0x34, 4, 1, 1, b7], &tail.to_be_bytes()]) }
fn tag(t: u16, v: &[u8]) -> Vec<u8> { cat(&[&u16s(&[t, v.len() as u16]), v]) }
fn rtmd(gamma: u64, prim: u64, full: bool) -> Vec<u8> {
    let head = cat(&[&u16s(&[0x1c, 0x100]), &[0; 24]]);
    let set = |id: u8, items: &[Vec<u8>]| { let b = items.concat(); cat(&[&[6, 14, 0x2b, 0x34, 2, 0x53, 1, 1, 0x0c, 2, 1, 1, id, 1, 0, 0, 0x83, 0], &u16s(&[b.len() as u16]), &b]) };
    let lens = set(1, &[tag(0x8000, &u16s(&[0xb000])), tag(0x8005, &u16s(&[0xd032])), tag(0x8007, b"FE 35mm F1.4 GM")]);
    let cam = set(2, &[tag(0x8115, &u16s(&[800])), tag(0x8109, &u32s(&[1, 120])), tag(0x810e, &u16s(&[5600])), tag(0x3210, &ul(gamma, 0x0d)), tag(0x3219, &ul(prim, 0x06)), tag(0x8120, &[if full { 2 } else { 1 }])]);
    let user = set(0x7f, &[tag(0xe304, &[0x44, 0x20, 0x26, 0x05, 0x01, 0x10, 0x11, 0x12])]);
    let mut o = cat(&[&head, &lens, &cam, &user]);
    o.resize(1024, 0);
    o
}
fn sony(xml: Option<&str>, rt: Option<Vec<u8>>, v: Vui) -> Vec<u8> {
    let cfg = avcc(&avc_sps(122, 10, 2, 240, 135, v));
    let vt = video(visual(b"avc1", 3840, 2160, &[&cfg]), 60000, 1001, 60, 64, 3840, 2160);
    let mut t = vec![vt];
    let data = rt.unwrap_or_default();
    if !data.is_empty() {
        t.push(meta_track(3, b"rtmd", data.len() as u32, 64));
    }
    let meta = xml.map(|x| fbx(b"meta", 0, 0, &[&hdlr(b"nrtm"), &fbx(b"xml ", 0, 0, &[x.as_bytes()])])).unwrap_or_default();
    file(b"XAVC", &data, &moov(60000, 60060, &t, &[]), &[&meta])
}
#[test]
fn sony_cameras() {
    // S-Log3 / S-Gamut3.Cine, 120 fps slow motion, LTC 01:02:03;04 (half step), lens, GPS
    let gps = "<Group name=\"ExifGPS\"><Item name=\"LatitudeRef\" value=\"N\"/><Item name=\"Latitude\" value=\"35:30:36.000\"/><Item name=\"LongitudeRef\" value=\"W\"/><Item name=\"Longitude\" value=\"139:45:00.000\"/></Group>";
    let i = probe("C0001.MP4", &sony(Some(&nrtm("s-log3-cine", "s-gamut3-cine", gps)), Some(rtmd(0x0e06040101010605, 0x0e06040101030105, true)), Some((true, 1, 1, 1))), &[]);
    is(&i, "slog3-sgamut3cine", 0.97..1.0, &["Sony NRTM CaptureGammaEquation=s-log3-cine", "acquisition metadata"]);
    assert_eq!(i.range_hint, -1, "the stream already says full range");
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "lens"), m(&i, "camera.serial")), ("Sony", "ILCE-7RM5", "FE 24-70mm F2.8 GM II", "01234567"));
    assert_eq!((m(&i, "iso"), m(&i, "shutter"), m(&i, "aperture"), m(&i, "white_balance"), m(&i, "focal_length")), ("800", "1/120", "f/5.7", "5600K", "50 mm"));
    assert_eq!((m(&i, "date"), m(&i, "gps"), m(&i, "capture_fps"), m(&i, "picture_profile")), ("2026-05-01T10:11:12+02:00", "+35.510000-139.750000/", "119.88", "S-Log3 / S-Gamut3.Cine"));
    let r = FrameRate::new(30000, 1001);
    assert_eq!((i.tc_rate, i.drop_frame), (Some(r), true));
    assert_eq!(r.timecode(i.start_tc.unwrap(), true), "01:02:03;04");
    let v = &i.video[0];
    assert_eq!((v.profile.as_str(), v.bit_depth, v.chroma, v.tags.full_range, v.width, v.height, v.rate), ("High 4:2:2", 10, 422, true, 3840, 2160, FrameRate::new(60000, 1001)));
    // the same without full-range flag: the hint says what the code values are
    let i = probe("C0002.MP4", &sony(Some(&nrtm("s-log3", "s-gamut3", "")), None, Some((false, 1, 1, 1))), &[]);
    is(&i, "slog3-sgamut3", 0.95..1.0, &["S-Gamut3".to_lowercase().as_str(), "full range"]);
    assert_eq!(i.range_hint, 1);
    let i = probe("C0003.MP4", &sony(Some(&nrtm("s-log2", "s-gamut", "")), None, Some((true, 1, 1, 1))), &[]);
    is(&i, "slog2-sgamut", 0.94..0.97, &["s-log2"]);
    let i = probe("C0004.MP4", &sony(Some(&nrtm("rec2100-hlg", "rec2020", "")), None, Some((false, 9, 18, 9))), &[]);
    is(&i, "hlg", 0.94..1.0, &["HLG"]);
    assert_eq!(i.range_hint, -1);
    // only real-time metadata: S-Cinetone, HLG, S-Log3
    let i = probe("C0005.MP4", &sony(None, Some(rtmd(0x0e06040101010705, 0x0401010103030000, false)), Some((false, 1, 1, 1))), &[]);
    is(&i, "rec709", 0.9..1.0, &["S-Cinetone"]);
    let i = probe("C0006.MP4", &sony(None, Some(rtmd(0x04010101010b0000, 0x0401010103040000, false)), None), &[]);
    is(&i, "hlg", 0.9..1.0, &["acquisition metadata"]);
    let i = probe("C0007.MP4", &sony(None, Some(rtmd(0x0e06040101010604, 0x0e06040101030104, true)), None), &[]);
    is(&i, "slog3-sgamut3", 0.9..1.0, &["acquisition metadata"]);
    assert_eq!((i.range_hint, m(&i, "date"), m(&i, "lens")), (1, "2026-05-01T10:11:12", "FE 35mm F1.4 GM"));
    // only the sidecar is left (e.g. after a remux)
    let i = probe("C0008.MP4", &sony(None, None, Some((true, 1, 1, 1))), &[("C0008M01.XML", &nrtm("s-log3-cine", "s-gamut3-cine", ""))]);
    is(&i, "slog3-sgamut3cine", 0.95..1.0, &["Sony sidecar XML"]);
    assert_eq!(m(&i, "camera.model"), "ILCE-7RM5");
    // nothing at all: 10-bit BT.709 must not be trusted
    let i = probe("C0009.MP4", &sony(None, None, Some((false, 1, 1, 1))), &[]);
    is(&i, "rec709", 0.0..0.45, &["BT.709"]);
}
// ------------------------------------------------------------------ Nikon
fn nctg(items: &[(u32, u16, Vec<u8>)]) -> Vec<u8> {
    let b: Vec<u8> = items.iter().flat_map(|(t, ty, v)| { let sz = match ty { 3 => 2, 4 => 4, 5 => 8, _ => 1 }; cat(&[&u32s(&[*t]), &u16s(&[*ty, (v.len() / sz) as u16]), v]) }).collect();
    bx(b"NCDT", &[&bx(b"NCHD", &[&[1, 0, 0, 0]]), &bx(b"NCTG", &[&b])])
}
fn nikon(bits: u32, v: Vui, cs: u16, pc: &str) -> Vec<u8> { nikon_fps(bits, v, cs, pc, 60000) }
fn nikon_fps(bits: u32, v: Vui, cs: u16, pc: &str, fps: u32) -> Vec<u8> {
    let mut pcd = b"0402\0\0\0\0".to_vec();
    pcd.extend_from_slice(format!("{pc:\0<20}{pc:\0<20}").as_bytes());
    let n = nctg(&[(1, 2, b"NIKON CORPORATION\0".to_vec()), (2, 2, b"NIKON Z f\0".to_vec()), (3, 2, b"Ver.03.00\0".to_vec()), (0x11, 2, b"2026:03:04 05:06:07\0".to_vec()), (0x16, 5, u32s(&[fps, 1001])), (0x19, 2, b"+09:00\0".to_vec()), (0x110_829a, 5, u32s(&[1, 125])), (0x110_829d, 5, u32s(&[28, 10])), (0x110_8827, 3, u16s(&[800])), (0x200_0084, 5, u32s(&[24, 1, 120, 1, 4, 1, 4, 1])), (0x200_001e, 3, u16s(&[cs])), (0x200_0023, 7, pcd), (0x120_0001, 2, b"S\0".to_vec()), (0x120_0002, 5, u32s(&[33, 1, 30, 1, 0, 1])), (0x120_0003, 2, b"E\0".to_vec()), (0x120_0004, 5, u32s(&[151, 1, 15, 1, 0, 1]))]);
    let t = video(hevc_entry(bits, 1, 3840, 2160, v, &[]), 60000, 1001, 30, 64, 3840, 2160);
    file(b"qt  ", &[], &moov(60000, 30030, &[t], &[&bx(b"udta", &[&n])]), &[])
}
#[test]
fn nikon_zf() {
    let i = probe("DSC_0001.MOV", &nikon(10, Some((false, 9, 2, 9)), 1, "STANDARD"), &[]);
    is(&i, "nlog", 0.55..0.65, &["N-Log", "NIKON Z f", "BT.2020"]);
    assert_eq!(i.range_hint, -1, "the stream flag is honoured until a Z f clip proves otherwise");
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "firmware"), m(&i, "lens")), ("NIKON CORPORATION", "NIKON Z f", "Ver.03.00", "24-120 mm f/4"));
    assert_eq!((m(&i, "iso"), m(&i, "shutter"), m(&i, "aperture"), m(&i, "date"), m(&i, "gps")), ("800", "1/125", "f/2.8", "2026-03-04T05:06:07+09:00", "-33.500000+151.250000/"));
    is(&probe("DSC_0002.MOV", &nikon(10, Some((true, 9, 2, 9)), 1, "N-LOG"), &[]), "nlog", 0.8..0.9, &["Picture Control"]);
    is(&probe("DSC_0003.MOV", &nikon(10, Some((false, 9, 18, 9)), 4, "HLG"), &[]), "hlg", 0.9..1.0, &["HLG"]);
    is(&probe("DSC_0004.MOV", &nikon(10, Some((false, 1, 1, 1)), 1, "VIVID"), &[]), "rec709", 0.3..0.6, &["no plain picture-mode tag", "N-Log"]);
    // conformed slow motion: captured at 119.88, stored at 59.94
    assert_eq!((m(&i, "capture_fps"), m(&probe("DSC_0006.MOV", &nikon_fps(8, None, 1, "STANDARD", 120_000), &[]), "capture_fps")), ("", "119.88"));
    is(&probe("DSC_0005.MOV", &nikon(8, Some((false, 1, 1, 1)), 1, "STANDARD"), &[]), "rec709", 0.85..1.0, &["8-bit"]);
}
// ------------------------------------------------------------------ DJI
fn djmd(proto: &str, name: &str, mode: Option<u64>) -> Vec<u8> {
    let head = pmsg(1, &[&pmsg(1, &[&pmsg(1, &[proto.as_bytes()]), &pmsg(5, &[b"1581F6Z9C23CK0012345"]), &pmsg(6, &[b"01.00.03.00"]), &pmsg(10, &[name.as_bytes()])])]);
    let cam = pmsg(2, &[&mode.map(|v| if v == 0 { pmsg(4, &[]) } else { pmsg(4, &[&pint(1, v)]) }).unwrap_or_default()]);
    let vs = pmsg(3, &[&pint(1, 3840), &pint(2, 2160), &pf32(3, 59.94), &pint(4, 1), &pint(5, 10), &pint(6, 4), &pint(8, 1)]);
    let frame = pmsg(3, &[&pmsg(1, &[&pint(1, 1)]), &pmsg(2, &[&pmsg(7, &[&pf32(1, 200.)]), &pmsg(10, &[&pmsg(1, &[&pvar(1), &pvar(500)])]), &pmsg(11, &[&pmsg(1, &[&pvar(170), &pvar(100)])]), &pmsg(32, &[&pint(1, 5400)])]), &pmsg(3, &[&pmsg(4, &[&pmsg(1, &[&pint(1, 1), &pf64(2, 59.3293), &pf64(3, 18.0686)])])])]);
    cat(&[&head, &pmsg(2, &[&cam, &vs]), &frame])
}
fn dji(bits: u32, v: Vui, dj: &[u8], keys: &[(&str, &str)], udta: &[&[u8]]) -> Vec<u8> {
    let mut t = vec![video(hevc_entry(bits, 1, 3840, 2160, v, &[&colr_nclx(v.map_or(1, |x| x.1 as u16), v.map_or(1, |x| x.2 as u16), v.map_or(1, |x| x.3 as u16), false)]), 60000, 1001, 60, 64, 3840, 2160)];
    if !dj.is_empty() {
        t.push(meta_track(2, b"djmd", dj.len() as u32, 64));
    }
    let k = if keys.is_empty() { vec![] } else { qt_keys(keys) };
    file(b"isom", dj, &moov(30000, 30030, &t, &[&bx(b"udta", udta), &k]), &[])
}
const T709: Vui = Some((false, 1, 1, 1));
#[test]
fn dji_cameras() {
    // Pocket 4: the QuickTime key is authoritative, tags always say BT.709
    let p4 = |g: &str| dji(10, T709, &[], &[("com.dji.camera.ColorGammaSxS", g), ("com.dji.camera.CameraModel", "DJI Osmo Pocket 4"), ("com.dji.camera.ExposureIndexAsa", "400")], &[]);
    let i = probe("DJI_20260901120000_0001_D.MP4", &p4("D-Log"), &[]);
    is(&i, "dlog-dgamut", 0.84..0.9, &["ColorGammaSxS=D-Log"]);
    assert!(!i.color_reason.contains("approximation"), "{}", i.color_reason);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "iso"), i.range_hint), ("DJI", "DJI Osmo Pocket 4", "400", -1));
    is(&probe("DJI_0002_D.MP4", &p4("D-Log2"), &[]), "dlog2", 0.69..0.75, &["D-Log2"]);
    is(&probe("DJI_0003_D.MP4", &p4("Rec.2100 HLG"), &[]), "hlg", 0.9..1.0, &["HLG"]);
    is(&probe("DJI_0004_D.MP4", &p4("Rec.709"), &[]), "rec709", 0.9..1.0, &["Rec.709"]);
    is(&probe("DJI_0005_D.MP4", &p4("D-Log M"), &[]), "dlogm", 0.59..0.65, &["D-Log M", "approximation"]);
    // dbcm only
    let too = ilst_text(&[(b"\xa9too", "DJI OsmoPocket4P")]);
    let i = probe("DJI_0006_D.MP4", &dji(10, T709, &[], &[], &[&too, &bx(b"dbcm", &[&u32s(&[2])])]), &[]);
    is(&i, "dlog2", 0.69..0.75, &["dbcm=2"]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model")), ("DJI", "OsmoPocket4P"));
    // the same number on a Pocket 4, which has no D-Log2: D-Log, unsure, and it says what else it may be. The name of the curve, where there is one, is believed
    let body = |product: &str, mode: u64| cat(&[&pmsg(1, &[&pmsg(1, &[&pmsg(1, &[b"dvtm_osmo_pocket_4.proto"]), &pmsg(10, &[product.as_bytes()])])]), &pmsg(2, &[&pmsg(2, &[&pmsg(3, &[&pint(1, mode)])])])]);
    let numbers = |tool: &str, product: &str, keys: &[(&str, &str)]| probe("DJI_0022_D.MP4", &dji(10, T709, &body(product, 2), keys, &[&ilst_text(&[(b"\xa9too", tool)]), &bx(b"dbcm", &[&u32s(&[2])])]), &[]);
    let i = numbers("DJI OsmoPocket4", "Osmo Pocket 4", &[]);
    is(&i, "dlog-dgamut", 0.5..0.6, &["dbcm=2 (D-Log)", "colour mode 2 (D-Log)", "a Pocket 4 has no D-Log2", "set the input to D-Log2"]);
    let i = numbers("DJI OsmoPocket4P", "Osmo Pocket 4P", &[]);
    is(&i, "dlog2", 0.69..0.75, &["dbcm=2 (D-Log2)"]);
    assert!(!i.color_reason.contains("has no D-Log2"), "{}", i.color_reason);
    // (one name of the 4P is enough)
    is(&numbers("DJI OsmoPocket4P", "Osmo Pocket 4", &[]), "dlog2", 0.69..0.75, &["dbcm=2 (D-Log2)"]);
    is(&numbers("DJI OsmoPocket4", "Osmo Pocket 4", &[("com.dji.camera.CameraModel", "PP-041")]), "dlog2", 0.69..0.75, &["dbcm=2 (D-Log2)"]);
    let i = numbers("DJI OsmoPocket4", "Osmo Pocket 4", &[("com.dji.camera.ColorGammaSxS", "D-Log2")]);
    is(&i, "dlog2", 0.69..0.75, &["ColorGammaSxS=D-Log2", "dbcm=2 (D-Log2)"]);
    assert!(!i.color_reason.contains("has no D-Log2"), "{}", i.color_reason);
    // Pocket 4 without any profile evidence: say so
    let i = probe("DJI_0007_D.MP4", &dji(10, T709, &[], &[], &[&ilst_text(&[(b"\xa9too", "DJI OsmoPocket4")])]), &[]);
    is(&i, "rec709", 0.2..0.4, &["does not say which colour mode", "(Normal or D-Log)"]);
    let i = probe("DJI_0018_D.MP4", &dji(10, T709, &[], &[], &[&ilst_text(&[(b"\xa9too", "DJI OsmoPocket4P")])]), &[]);
    is(&i, "rec709", 0.2..0.4, &["(Normal or D-Log or D-Log2)"]);
    let i = probe("DJI_0019_D.MP4", &dji(10, T709, &[], &[], &[&ilst_text(&[(b"\xa9too", "DJI OsmoPocket3")])]), &[]);
    is(&i, "rec709", 0.2..0.4, &["(Normal or D-Log M)"]);
    // Air 3 records 10-bit only in HLG and D-Log M, Air 3S also in Normal
    is(&probe("DJI_0020_D.MP4", &dji(10, T709, &[], &[], &[&ilst_text(&[(b"\xa9too", "DJI Air3")])]), &[]), "dlogm", 0.59..0.65, &["Air3"]);
    is(&probe("DJI_0021_D.MP4", &dji(10, T709, &[], &[], &[&ilst_text(&[(b"\xa9too", "DJI Air3S")])]), &[]), "rec709", 0.2..0.4, &["(Normal or D-Log M)"]);
    // Mini 4 Pro
    let mini = |bits, v, mode: Option<u64>| dji(bits, v, &djmd("dvtm_Mini4_Pro.proto", "DJI Mini4 Pro", mode), &[], &[&ilst_text(&[(b"\xa9too", "DJI Mini4 Pro")])]);
    let i = probe("DJI_0010_D.MP4", &mini(10, T709, Some(19)), &[]);
    is(&i, "dlogm", 0.6..0.65, &["D-Log M", "dvtm_Mini4_Pro.proto", "approximation"]);
    assert_eq!((m(&i, "camera.model"), m(&i, "camera.serial"), m(&i, "firmware")), ("Mini4 Pro", "1581F6Z9C23CK0012345", "01.00.03.00"));
    assert_eq!((m(&i, "iso"), m(&i, "shutter"), m(&i, "aperture"), m(&i, "white_balance"), m(&i, "gps")), ("200", "1/500", "f/1.7", "5400K", "+59.329300+018.068600/"));
    is(&probe("DJI_0011_D.MP4", &mini(10, T709, Some(0)), &[]), "dlogm", 0.59..0.65, &["10-bit only in D-Log M or HLG", "approximation"]);
    is(&probe("DJI_0012_D.MP4", &mini(10, Some((false, 9, 18, 9)), None), &[]), "hlg", 0.9..1.0, &["HLG"]);
    is(&probe("DJI_0013_D.MP4", &mini(8, T709, None), &[]), "rec709", 0.85..1.0, &["8-bit", "normal colour"]);
    // captions win over tags, and agree with the model rule
    let srt = "1\n00:00:00,000 --> 00:00:00,016\n<font size=\"28\">FrameCnt: 1, DiffTime: 16ms\n2026-07-08 09:10:11.253\n[iso: 160] [shutter: 1/1000.0] [fnum: 170] [ev: -0.3] [color_md: dlog_m] [focal_len: 24.00] [latitude: 59.329400] [longitude: 18.068600] [rel_alt: 59.764 abs_alt: 92.670] [ct: 5574, tint: 8] </font>\n\n2\n00:00:00,016 --> 00:00:00,032\n";
    let i = probe("DJI_0014_D.MP4", &dji(10, T709, &[], &[], &[&ilst_text(&[(b"\xa9too", "DJI Mini4 Pro")])]), &[("DJI_0014_D.SRT", srt)]);
    is(&i, "dlogm", 0.6..0.65, &["color_md=dlog_m", "10-bit only", "approximation"]);
    assert_eq!((m(&i, "iso"), m(&i, "shutter"), m(&i, "aperture"), m(&i, "white_balance"), m(&i, "gps"), m(&i, "focal_length")), ("160", "1/1000", "f/1.7", "5574K", "+59.329400+018.068600+92.7/", "24 mm"));
    assert_eq!(m(&i, "date"), "2026-07-08T09:10:11");
    is(&probe("DJI_0015_D.MP4", &dji(10, T709, &[], &[], &[&ilst_text(&[(b"\xa9too", "DJI Air3S")])]), &[("DJI_0015_D.SRT", &srt.replace("dlog_m", "hlg"))]), "hlg", 0.9..1.0, &["color_md=hlg"]);
    // Action 5 Pro reads a different field; Avata reads 2-2-4-1
    let act = pmsg(1, &[&pmsg(1, &[&pmsg(1, &[b"dvtm_ac204.proto"]), &pmsg(10, &[b"Osmo Action 5 Pro"])])]);
    let act = cat(&[&act, &pmsg(2, &[&pmsg(4, &[&pint(1, 19)]), &pmsg(5, &[&pint(1, 1)])])]);
    is(&probe("DJI_0016_D.MP4", &dji(10, T709, &act, &[], &[]), &[]), "dlogm", 0.59..0.65, &["dvtm_ac204.proto"]);
    // the Windows Xtra box names the model
    let s: Vec<u8> = "pb_file:dvtm_Mini4_Pro.proto;model_name:FC8482;pb_version:02;".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let xtra = bx(b"Xtra", &[&u32s(&[s.len() as u32 + 37, 11]), b"WM/Category", &u32s(&[1, s.len() as u32 + 6]), &u16s(&[8]), &s]);
    let i = probe("DJI_0017_D.MP4", &dji(10, T709, &[], &[], &[&xtra]), &[]);
    is(&i, "dlogm", 0.59..0.65, &["FC8482"]);
}
// ------------------------------------------------------------------ Apple, Canon, Panasonic, Fujifilm, GoPro, ARRI
fn prores(ext: &[&[u8]], extra: &[&[u8]]) -> Vec<u8> {
    let t = video(visual(b"apch", 3840, 2160, ext), 600, 10, 12, 64, 3840, 2160);
    file(b"qt  ", &[], &moov(600, 120, &[t], extra), &[])
}
#[test]
fn apple_log() {
    let keys = qt_keys(&[("com.apple.quicktime.make", "Apple"), ("com.apple.quicktime.model", "iPhone 17 Pro"), ("com.apple.quicktime.software", "19.1"), ("com.apple.quicktime.creationdate", "2026-02-03T04:05:06-0800"), ("com.apple.quicktime.location.ISO6709", "+37.3349-122.0090+010.000/"), ("com.apple.quicktime.camera.lens_model", "iPhone 17 Pro back triple camera 6.765mm f/1.78")]);
    let i = probe("IMG_0001.MOV", &prores(&[&colr_nclc(9, 2, 9), &bx(b"logs", &[b"com.apple.rec2020.apple-log"])], &[&keys]), &[]);
    is(&i, "applelog", 0.97..1.0, &["com.apple.rec2020.apple-log"]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "gps"), m(&i, "date")), ("Apple", "iPhone 17 Pro", "+37.3349-122.0090+010.000/", "2026-02-03T04:05:06-0800"));
    assert!(m(&i, "lens").contains("back triple camera"));
    assert_eq!(i.video[0].tags.log_transfer, "com.apple.rec2020.apple-log");
    is(&probe("IMG_0002.MOV", &prores(&[&bx(b"logs", &[b"com.apple.apple-wide-gamut.apple-log"]), &[0; 4]], &[&keys]), &[]), "applelog2", 0.94..0.97, &["apple-wide-gamut"]);
    is(&probe("IMG_0003.MOV", &prores(&[&colr_nclc(9, 2, 9)], &[&keys]), &[]), "applelog", 0.5..0.7, &["log extension is missing"]);
    is(&probe("IMG_0004.MOV", &prores(&[&colr_nclc(9, 18, 9)], &[&keys]), &[]), "hlg", 0.89..1.0, &["HLG"]);
    is(&probe("IMG_0005.MOV", &prores(&[&colr_nclc(1, 1, 1)], &[]), &[]), "rec709", 0.2..0.45, &["BT.709"]);
    is(&probe("take_1_Dlog.mov", &prores(&[&colr_nclc(1, 1, 1)], &[]), &[]), "dlog-dgamut", 0.3..0.4, &["file name"]);
    is(&probe("cam_PQ.mov", &prores(&[&colr_nclc(12, 16, 1)], &[]), &[]), "p3d65-pq", 0.89..1.0, &["PQ"]);
    is(&probe("gfx.mov", &prores(&[&colr_nclc(12, 13, 6)], &[]), &[]), "display-p3", 0.6..0.8, &["P3"]);
}
#[test]
fn other_vendors() {
    let hevc = |v: Vui, extra: &[&[u8]]| file(b"mp42", &[], &moov(24000, 24024, &[video(hevc_entry(10, 2, 3840, 2160, v, &[]), 24000, 1001, 24, 64, 3840, 2160)], extra), &[]);
    // Canon
    let cnop = |log: [u32; 2], gamut: [u32; 2]| bx(b"uuid", &[&[0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48], &bx(b"CNCV", &[b"CanonHEVC0001"]), &bx(b"CNOP", &[&bx(b"CNLG", &[&u32s(&log)]), &bx(b"CNLC", &[&u32s(&gamut)])])]);
    let udta = bx(b"udta", &[&fbx(b"manu", 0, 0, &[&[0x55, 0xc4], b"Canon\0"]), &fbx(b"modl", 0, 0, &[&[0x55, 0xc4], b"Canon EOS R5 Mark II\0"])]);
    let i = probe("A001C001.MP4", &hevc(None, &[&cnop([1, 2], [1, 1]), &udta]), &[]);
    is(&i, "clog2-cgamut", 0.95..1.0, &["Canon Log 2"]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model")), ("Canon", "Canon EOS R5 Mark II"));
    is(&probe("A001C002.MP4", &hevc(None, &[&cnop([1, 3], [1, 1]), &udta]), &[]), "clog3-cgamut", 0.95..1.0, &["Canon Log 3"]);
    is(&probe("A001C003.MP4", &hevc(None, &[&cnop([1, 3], [1, 0]), &udta]), &[]), "clog3-cgamut", 0.5..0.8, &["gamut"]);
    is(&probe("A001C005.MP4", &hevc(Some((false, 9, 2, 9)), &[&cnop([1, 3], [1, 0]), &udta]), &[]), "clog3-rec2020", 0.85..1.0, &["BT.2020"]);
    is(&probe("A001C004.MP4", &hevc(T709, &[&cnop([0, 0], [0, 0]), &udta]), &[]), "rec709", 0.2..0.5, &["log gamma off"]);
    // Panasonic
    let xml = |g: &str, p: &str| format!("<?xml version=\"1.0\"?><ClipMain xmlns=\"urn:x\"><ClipContent><EssenceList/></ClipContent><UserArea><AcquisitionMetadata><CameraUnitMetadata><ISOSensitivity>640</ISOSensitivity><Gamma><CaptureGamma>{g}</CaptureGamma></Gamma><Gamut><CaptureGamut>{p}</CaptureGamut></Gamut></CameraUnitMetadata></AcquisitionMetadata></UserArea><Device><Manufacturer>Panasonic</Manufacturer><ModelName>DC-S5M2</ModelName></Device></ClipMain>");
    let i = probe("P1000001.MOV", &hevc(Some((true, 1, 1, 1)), &[&qt_keys(&[("com.panasonic.Semi-Pro.metadata.xml", &xml("V-Log", "V-Gamut"))])]), &[]);
    is(&i, "vlog-vgamut", 0.95..1.0, &["CaptureGamma=V-Log", "V-Gamut"]);
    assert_eq!((m(&i, "camera.model"), m(&i, "iso"), i.range_hint), ("DC-S5M2", "640", -1));
    is(&probe("P1000002.MOV", &hevc(T709, &[&qt_keys(&[("com.panasonic.Semi-Pro.metadata.xml", &xml("HLG", "BT.2020"))])]), &[]), "hlg", 0.9..1.0, &["HLG"]);
    // Fujifilm: TIFF in MVTG with a maker note
    let fuji = |mode: u32| {
        let le = |v: u32| v.to_le_bytes();
        let ent = |tag: u16, ty: u16, n: u32, v: u32| cat(&[&tag.to_le_bytes(), &ty.to_le_bytes(), &le(n), &le(v)]);
        let note = cat(&[b"FUJIFILM", &le(12), &1u16.to_le_bytes(), &ent(0x3803, 4, 1, mode), &le(0)]);
        // IFD0 at 8 (2 entries), EXIF IFD at 38 (2 entries), then data at 68
        let model = b"X-H2S\0";
        let ifd0 = cat(&[&2u16.to_le_bytes(), &ent(0x110, 2, 6, 68), &ent(0x8769, 4, 1, 38), &le(0)]);
        let exif = cat(&[&2u16.to_le_bytes(), &ent(0x8827, 3, 1, 1250), &ent(0x927c, 7, note.len() as u32, 76), &le(0)]);
        let t = cat(&[b"II*\0", &le(8), &ifd0, &exif, model, &[0, 0], &note]);
        bx(b"udta", &[&bx(b"MVTG", &[&[0; 16], &t])])
    };
    let i = probe("DSCF0001.MOV", &hevc(None, &[&fuji(0x30)]), &[]);
    is(&i, "flog2", 0.75..0.85, &["F-Log2"]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "iso")), ("FUJIFILM", "X-H2S", "1250"));
    is(&probe("DSCF0002.MOV", &hevc(None, &[&fuji(0x10)]), &[]), "flog", 0.75..0.85, &["F-Log"]);
    is(&probe("DSCF0003.MOV", &hevc(None, &[&fuji(0x20)]), &[]), "hlg", 0.9..1.0, &["HLG"]);
    // GoPro
    let klv = |k: &[u8; 4], ty: u8, sz: u8, n: u16, v: &[u8]| { let mut o = cat(&[k, &[ty, sz], &u16s(&[n]), v]); while !o.len().is_multiple_of(4) { o.push(0); } o };
    let gp = |c: &str| { let inner = cat(&[&klv(b"DVNM", b'c', 1, 7, b"Camera\0"), &klv(b"MINF", b'c', 1, 12, b"HERO13 Black"), &klv(b"PTCL", b'c', 1, c.len() as u16, c.as_bytes())]); bx(b"udta", &[&bx(b"GPMF", &[&klv(b"DEVC", 0, 1, inner.len() as u16, &inner)])]) };
    is(&probe("GX010001.MP4", &hevc(T709, &[&gp("FLAT")]), &[]), "protune", 0.85..1.0, &["FLAT"]);
    let i = probe("GX010002.MP4", &hevc(T709, &[&gp("GPLOG")]), &[]);
    is(&i, "gplog", 0.35..0.45, &["GPLOG", "firmware"]);
    assert_eq!(m(&i, "camera.make"), "GoPro");
    is(&probe("GX010004.MP4", &hevc(T709, &[&gp("GPLOG2")]), &[]), "gplog2", 0.35..0.45, &["GP-Log2"]);
    is(&probe("clip_samsung_log.MP4", &hevc(T709, &[]), &[]), "samsunglog", 0.3..0.4, &["file name"]);
    is(&probe("GX010003.MP4", &hevc(T709, &[&gp("NATURAL")]), &[]), "rec709", 0.8..1.0, &["NATURAL"]);
    // ARRI, Blackmagic, RED style keys
    is(&probe("A001.mov", &prores(&[&colr_nclc(1, 1, 1)], &[&qt_keys(&[("com.arri.camera.ColorGammaSxS", "LOG-C"), ("com.arri.camera.CameraModel", "ALEXA Mini")])]), &[]), "logc3-awg3", 0.89..0.95, &["LOG-C"]);
    is(&probe("A002.mov", &prores(&[&colr_nclc(1, 1, 1)], &[&qt_keys(&[("com.arri.camera.ColorGammaSxS", "LOG-C"), ("com.arri.camera.CameraModel", "ALEXA 35")])]), &[]), "logc4-awg4", 0.8..0.9, &["LOG-C"]);
    let i = probe("B001.mov", &prores(&[&colr_nclc(1, 1, 1)], &[&qt_keys(&[("com.blackmagic-design.camera.gamma", "Blackmagic Design Film Gen 5"), ("com.blackmagic-design.camera.iso", "800"), ("com.blackmagic-design.camera.shutterAngle", "180")])]), &[]);
    is(&i, "bmdfilm5", 0.55..0.65, &["Film"]);
    // curves without a published formula, where the file says that it was recorded so
    let says = |n: &str, k: &str, v: &str| probe(n, &prores(&[&colr_nclc(1, 1, 1)], &[&qt_keys(&[(k, v)])]), &[]);
    for (k, v, id) in [
        ("com.blackmagic-design.camera.gamma", "Blackmagic Design Pocket 4K Film Gen 4", "bmdfilm4"),
        ("com.blackmagic-design.camera.gamma", "Blackmagic Design Film Gen 4", "bmdfilm4"),
        ("com.blackmagic-design.camera.gamma", "Blackmagic Design 4.6K Film Gen 3", "bmdfilm3"),
        ("com.blackmagic-design.camera.gamma", "Blackmagic Design Film Gen 6", "bmdfilm6"),
        ("com.blackmagic-design.camera.colorspace", "Blackmagic Gen 6", "bmdfilm6"),
        ("com.zcam.gamma", "Z-Log2", "zlog2"),
        ("com.zcam.picture_profile", "ZLOG2", "zlog2"),
        ("com.vivo.logprofile", "vivo Log", "vivolog"),
        ("com.omsystem.picturemode", "OM-Log400", "omlog400"),
    ] {
        is(&says("B002.mov", k, v), id, 0.85..0.95, &[v, "publishes no formula", "LUT"]);
    }
    // a file name is hardly believed, and nothing else is taken for one of them
    is(&says("A001_ZLog2_0001.mov", "com.x.title", "x"), "zlog2", 0.3..0.4, &["file name"]);
    is(&says("Blog2.mov", "com.x.gamma", "Rec.709"), "rec709", 0.1..0.6, &[]);
    assert_eq!((m(&i, "iso"), m(&i, "shutter_angle")), ("800", "180"));
}
/// tmcd: drop frame, 60p counted in 30s, offset by an edit list, reel name.
#[test]
fn timecode_tracks() {
    let tm = |ts: u32, fd: u32, n: u8, flags: u32, elst: &[(u32, i32)]| T { id: 2, handler: *b"tmcd", ts, dur: 6006, entry: plain_entry(b"tmcd", &cat(&[&[0; 4], &u32s(&[flags, ts, fd]), &[n, 0], &bx(b"name", &[&u16s(&[4, 0]), b"R007"])])), stts: vec![(1, 6006)], uniform: 4, count: 1, stsc: vec![[1, 1, 1]], chunks: vec![64], elst: elst.to_vec(), ..Default::default() };
    let f = |t: T, first: u32| file(b"qt  ", &first.to_be_bytes(), &moov(30000, 6006, &[video(visual(b"apch", 1920, 1080, &[]), 30000, 1001, 6, 2000, 1920, 1080), t], &[]), &[]);
    let i = probe("tc1.mov", &f(tm(30000, 1001, 30, 1, &[]), 107_892), &[]);
    assert_eq!((i.start_tc, i.drop_frame, i.tc_rate, i.reel.as_str()), (Some(107_892), true, Some(FrameRate::new(30000, 1001)), "R007"));
    assert_eq!(i.tc_rate.unwrap().timecode(i.start_tc.unwrap(), true), "01:00:00;00");
    // 2997/100 and a wrong drop flag at 24 fps
    let i = probe("tc2.mov", &f(tm(2997, 100, 30, 1, &[]), 1800), &[]);
    assert_eq!((i.tc_rate, i.drop_frame), (Some(FrameRate::new(30000, 1001)), true));
    let i = probe("tc3.mov", &f(tm(24, 1, 24, 1, &[]), 86400), &[]);
    assert_eq!((i.tc_rate, i.drop_frame, i.start_tc), (Some(FrameRate::new(24, 1)), false, Some(86400)));
    // trimmed by 3 frames
    let i = probe("tc4.mov", &f(tm(30000, 1001, 30, 0, &[(3003, 3003)]), 100), &[]);
    assert_eq!(i.start_tc, Some(103));
    // 60p material with a 30-frame time code
    let i = probe("tc5.mov", &f(tm(60, 2, 30, 0, &[]), 2_337_281), &[]);
    assert_eq!((i.tc_rate, i.start_tc), (Some(FrameRate::new(30, 1)), Some(2_337_281)));
}
/// Ad-hoc: raw DJI blobs collected by the research agent ($POUNCE_RESEARCH), wrapped into a file.
#[test]
#[ignore]
fn research_blobs() {
    let root = PathBuf::from(std::env::var("POUNCE_RESEARCH").unwrap());
    let find = |name: &str| -> Option<PathBuf> {
        let mut todo = vec![root.clone()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).ok()?.flatten() {
                if e.path().is_dir() {
                    todo.push(e.path());
                } else if e.file_name().to_string_lossy() == name {
                    return Some(e.path());
                }
            }
        }
        None
    };
    for (n, skip) in [("djmd_stream.bin", 0usize), ("dji_mimo_20260227_104918_0_1772267363340_video_djmd.bin", 0)] {
        let b = std::fs::read(find(n).unwrap()).unwrap();
        let b = &b[skip..(skip + 6000).min(b.len())];
        let i = probe(&format!("DJI_{n}.MP4"), &dji(10, T709, b, &[], &[]), &[]);
        println!("{n}: {:#?}\n{} {} {}", i.meta, i.color_space, i.color_confidence, i.color_reason);
    }
    if let Some(p) = find("portrait_0153.hevc") {
        let b = std::fs::read(p).unwrap();
        println!("hevc {:02x?}", &b[..64.min(b.len())]);
        let t = T { sizes: vec![b.len().min(6000) as u32], ..video(visual(b"hev1", 1728, 3072, &[]), 60000, 1001, 1, 64, 1728, 3072) };
        let i = probe("p4.mp4", &file(b"isom", &b[..b.len().min(6000)], &moov(30000, 1001, &[t], &[]), &[]), &[]);
        println!("{:#?}", i.video);
    }
}
/// `media-camera-metadata`: what the product reads of lens, ISO, shutter, white balance, GPS and date of the cameras that had none of it checked.
/// (What is in the data track of GoPro and in the maker note of Fujifilm: `sa_vendor.rs`.)
#[test]
fn what_other_cameras_tell() {
    let hevc = |tracks: Vec<T>, extra: &[&[u8]], data: &[u8]| {
        let mut t = vec![video(hevc_entry(10, 2, 3840, 2160, None, &[]), 24000, 1001, 24, 64, 3840, 2160)];
        t.extend(tracks);
        file(b"mp42", data, &moov(24000, 24024, &t, extra), &[])
    };
    // Nikon: the white balance beside the rest
    let n = nctg(&[(1, 2, b"NIKON CORPORATION\0".to_vec()), (2, 2, b"NIKON Z f\0".to_vec()), (0x200_0005, 2, b"SUNNY   \0".to_vec())]);
    let i = probe("DSC_1001.MOV", &file(b"qt  ", &[], &moov(24000, 24024, &[video(hevc_entry(10, 1, 3840, 2160, None, &[]), 24000, 1001, 24, 64, 3840, 2160)], &[&bx(b"udta", &[&n])]), &[]), &[]);
    assert_eq!((m(&i, "camera.model"), m(&i, "white_balance")), ("NIKON Z f", "SUNNY"));
    // Canon: the acquisition metadata of its timed track
    let set = |id: u8, items: &[Vec<u8>]| { let b = items.concat(); cat(&[&[6, 14, 0x2b, 0x34, 2, 0x53, 1, 1, 0x0c, 2, 1, 1, id, 1, 0, 0, 0x83, 0], &u16s(&[b.len() as u16]), &b]) };
    let acq = cat(&[
        &set(1, &[tag(0x8005, &u16s(&[0xd032])), tag(0x8007, b"RF35mm F1.8 MACRO IS STM")]),
        &set(2, &[tag(0x8115, &u16s(&[640])), tag(0x8109, &u32s(&[1, 50])), tag(0x810e, &u16s(&[4300]))]),
        &set(0x7f, &[tag(0xe304, &[0x44, 0x20, 0x26, 0x07, 0x02, 0x08, 0x09, 0x10])]),
    ]);
    let ctmd = cat(&[&2u32.to_le_bytes(), &(acq.len() as u32).to_le_bytes(), &acq]);
    let mk = bx(b"udta", &[&fbx(b"manu", 0, 0, &[&[0x55, 0xc4], b"Canon\0"]), &fbx(b"modl", 0, 0, &[&[0x55, 0xc4], b"Canon EOS R5 C\0"])]);
    let i = probe("A003C001.MP4", &hevc(vec![meta_track(3, b"CTMD", ctmd.len() as u32, 64)], &[&mk], &ctmd), &[]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "lens"), m(&i, "iso")), ("Canon", "Canon EOS R5 C", "RF35mm F1.8 MACRO IS STM", "640"));
    assert_eq!((m(&i, "shutter"), m(&i, "white_balance"), m(&i, "date"), m(&i, "focal_length")), ("1/50", "4300K", "2026-07-02T08:09:10", "50 mm"));
    // Panasonic: its XML
    let xml = "<?xml version=\"1.0\"?><ClipMain xmlns=\"urn:x\"><ClipContent><CreationDate>2026-07-03T11:12:13+09:00</CreationDate></ClipContent><UserArea><AcquisitionMetadata><CameraUnitMetadata><ISOSensitivity>1600</ISOSensitivity><ShutterSpeed>1/50sec</ShutterSpeed><WhiteBalanceColorTemperature>5600K</WhiteBalanceColorTemperature><Gamma><CaptureGamma>V-Log</CaptureGamma></Gamma></CameraUnitMetadata><LensUnitMetadata><LensName>LUMIX S 24-105/F4</LensName></LensUnitMetadata></AcquisitionMetadata></UserArea><Device><Manufacturer>Panasonic</Manufacturer><ModelName>DC-S1H</ModelName><SerialNo>WJ123</SerialNo></Device></ClipMain>";
    let i = probe("P1000009.MOV", &hevc(vec![], &[&qt_keys(&[("com.panasonic.Semi-Pro.metadata.xml", xml)])], &[]), &[]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "camera.serial"), m(&i, "lens"), m(&i, "iso")), ("Panasonic", "DC-S1H", "WJ123", "LUMIX S 24-105/F4", "1600"));
    assert_eq!((m(&i, "shutter"), m(&i, "white_balance"), m(&i, "date")), ("1/50", "5600K", "2026-07-03T11:12:13+09:00"));
    // Fujifilm: EXIF in MVTG
    let le = |v: u32| v.to_le_bytes();
    let ent = |tag: u16, ty: u16, n: u32, v: u32| cat(&[&tag.to_le_bytes(), &ty.to_le_bytes(), &le(n), &le(v)]);
    // IFD0 at 8 (3 entries), EXIF at 50 (6), GPS at 128 (4), data at 182
    let data = cat(&[b"X-T5\0\0", &le(1), &le(48), &le(20), &le(10), b"2026:07:04 01:02:03\0", b"XF33mmF1.4 R LM WR\0\0", &le(35), &le(1), &le(30), &le(1), &le(0), &le(1), &le(139), &le(1), &le(45), &le(1), &le(0), &le(1)]);
    let at = |o: u32| 182 + o;
    let t = cat(&[
        b"II*\0",
        &le(8),
        &cat(&[&3u16.to_le_bytes(), &ent(0x110, 2, 5, at(0)), &ent(0x8769, 4, 1, 50), &ent(0x8825, 4, 1, 128), &le(0)]),
        &cat(&[&6u16.to_le_bytes(), &ent(0x829a, 5, 1, at(6)), &ent(0x829d, 5, 1, at(14)), &ent(0x8827, 3, 1, 800), &ent(0x9003, 2, 20, at(22)), &ent(0xa434, 2, 19, at(42)), &ent(0xa431, 2, 3, u32::from_le_bytes(*b"S7\0\0")), &le(0)]),
        &cat(&[&4u16.to_le_bytes(), &ent(1, 2, 2, u32::from_le_bytes(*b"S\0\0\0")), &ent(2, 5, 3, at(62)), &ent(3, 2, 2, u32::from_le_bytes(*b"E\0\0\0")), &ent(4, 5, 3, at(86)), &le(0)]),
        &data,
    ]);
    let i = probe("DSCF1001.MOV", &hevc(vec![], &[&bx(b"udta", &[&bx(b"MVTG", &[&[0; 16], &t])])], &[]), &[]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "camera.serial"), m(&i, "lens"), m(&i, "iso")), ("FUJIFILM", "X-T5", "S7", "XF33mmF1.4 R LM WR", "800"));
    assert_eq!((m(&i, "shutter"), m(&i, "aperture"), m(&i, "date"), m(&i, "gps")), ("1/48", "f/2", "2026-07-04T01:02:03", "-35.500000+139.750000/"));
    assert_eq!(m(&i, "white_balance"), "", "nothing says it");
    // GoPro
    let klv = |k: &[u8; 4], ty: u8, sz: u8, n: u16, v: &[u8]| { let mut o = cat(&[k, &[ty, sz], &u16s(&[n]), v]); while !o.len().is_multiple_of(4) { o.push(0); } o };
    let inner = cat(&[&klv(b"MINF", b'c', 1, 12, b"HERO13 Black"), &klv(b"FMWR", b'c', 1, 8, b"H24.01.1"), &klv(b"CASN", b'c', 1, 6, b"C35199"), &klv(b"PTWB", b'c', 1, 5, b"5500K"), &klv(b"PTCL", b'c', 1, 4, b"FLAT")]);
    let i = probe("GX011001.MP4", &hevc(vec![], &[&bx(b"udta", &[&bx(b"GPMF", &[&klv(b"DEVC", 0, 1, inner.len() as u16, &inner)])])], &[]), &[]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "camera.serial"), m(&i, "firmware"), m(&i, "white_balance")), ("GoPro", "HERO13 Black", "C35199", "H24.01.1", "5500K"));
    assert_eq!((m(&i, "iso"), m(&i, "shutter"), m(&i, "gps"), m(&i, "lens")), ("", "", "", ""), "nothing says it");
}

/// What a recording is called is what it says of itself and what it is made of: the same maker has other kinds of files, which have no such name.
#[test]
fn other_kinds_of_a_maker_are_not_called_after_it() {
    let text = |t: &[u8; 4], v: &str| fbx(t, 0, 0, &[&[0x55, 0xc4], v.as_bytes(), &[0]]);
    let udta = |make: &str, model: &str| bx(b"udta", &[&text(b"manu", make), &text(b"modl", model)]);
    let movie = |brand: &[u8; 4], make: &str, deep: bool, plain: bool| {
        let cfg = avcc(&if deep { avc_sps(122, 10, 2, 120, 68, None) } else { avc_sps(100, 8, 1, 120, 68, None) });
        let mut t = vec![video(visual(b"avc1", 1920, 1080, &[&cfg]), 25, 1, 4, 64, 1920, 1080)];
        if plain {
            t.push(T { id: 2, handler: *b"soun", ts: 48000, dur: 7680, entry: sound(b"sowt", 2, 16, 48000, &[]), stts: vec![(7680, 1)], uniform: 4, sizes: vec![0; 0], stsc: vec![[1, 7680, 1]], chunks: vec![64], ..Default::default() });
        }
        file(brand, &[0; 4096], &moov(25, 4, &t, &[&udta(make, "X")]), &[])
    };
    for (name, brand, make, deep, plain, want) in [
        // a movie of a telephone, and the camera's own kind
        ("a.mp4", b"mp42", "Sony", false, false, ""),
        ("b.mp4", b"XAVC", "Sony", false, false, "XAVC S-I"),
        ("c.mov", b"qt  ", "Sony", true, true, ""),
        // photographic cameras of a decade wrote MOV with plain sound
        ("d.mov", b"qt  ", "Canon", false, true, ""),
        ("e.mp4", b"mp42", "Canon", false, true, "XF-AVC S Intra"),
        ("f.mp4", b"mp42", "Canon", true, false, "XF-AVC S Intra"),
        ("g.mov", b"qt  ", "Panasonic", true, true, "All-Intra"),
        ("h.mov", b"qt  ", "Panasonic", false, true, ""),
    ] {
        let i = probe(name, &movie(brand, make, deep, plain), &[]);
        assert_eq!((m(&i, "camera.make"), m(&i, "recording")), (make, want), "{name}: {:?}", i.meta);
    }
}
