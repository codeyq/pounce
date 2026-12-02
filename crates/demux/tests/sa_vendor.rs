//! What cameras tell (media-camera-metadata) and what the tracks of an iPhone are there for (fmt-iphone), of files that are built by hand from what their
//! makers and the standards have published.
mod common;
#[path = "common/bmff.rs"]
mod bmff;
use bmff::*;
use pn_base::*;
use pn_model::MediaInfo;

fn probe(name: &str, bytes: &[u8], sidecars: &[(&str, &str)]) -> MediaInfo {
    let d = common::dir().join("sa_vendor").join(name.replace('.', "_"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(name);
    std::fs::write(&p, bytes).unwrap();
    for (n, s) in sidecars {
        std::fs::write(d.join(n), s).unwrap();
    }
    pn_demux::probe(&p).unwrap()
}
fn m<'a>(i: &'a MediaInfo, k: &str) -> &'a str {
    i.meta.get(k).map(String::as_str).unwrap_or("")
}
const HLG: Vui = Some((false, 9, 18, 9));
fn picture(v: Vui, ext: &[&[u8]]) -> T {
    video(hevc_entry(10, 1, 3840, 2160, v, ext), 30000, 1001, 30, 64, 3840, 2160)
}
fn movie(tracks: &[T], extra: &[&[u8]], data: &[u8]) -> Vec<u8> {
    file(b"qt  ", data, &moov(30000, 30030, tracks, extra), &[])
}
fn klv(k: &[u8; 4], ty: u8, sz: u8, v: &[u8]) -> Vec<u8> {
    let mut o = cat(&[k, &[ty, sz], &u16s(&[(v.len() / sz as usize) as u16]), v]);
    while !o.len().is_multiple_of(4) {
        o.push(0);
    }
    o
}
fn nest(k: &[u8; 4], parts: &[Vec<u8>]) -> Vec<u8> {
    let v = parts.concat();
    cat(&[k, &[0, 1], &u16s(&[v.len() as u16]), &v])
}
// ------------------------------------------------------------------ cameras
#[test]
fn apple_iso() {
    let keys = qt_keys(&[("com.apple.quicktime.make", "Apple"), ("com.apple.quicktime.model", "iPhone 17 Pro"), ("com.apple.quicktime.camera.iso", "250"), ("com.apple.quicktime.camera.focal_length.35mm_equivalent", "24")]);
    let i = probe("IMG_2001.MOV", &movie(&[picture(HLG, &[])], &[&keys], &[]), &[]);
    assert_eq!((m(&i, "camera.model"), m(&i, "iso"), m(&i, "focal_length")), ("iPhone 17 Pro", "250", "24 mm"));
}
/// Apple (and whoever else writes the keys of SMPTE RDD 18): shutter, white balance, sensitivity, stop, of the movie, of the track of the pictures, of a
/// track of timed metadata, in every form that AVMetadataFormat.h names. The entry of the timed track is, byte for byte, what AVAssetWriter of macOS 27
/// wrote.
#[test]
fn what_apple_says_of_the_exposure() {
    let apple = [("com.apple.quicktime.make", "Apple"), ("com.apple.quicktime.model", "iPhone 17 Pro")];
    let of = |name: &str, kv: &[(&str, &str)]| probe(name, &movie(&[picture(HLG, &[])], &[&qt_keys(&[&apple[..], kv].concat())], &[]), &[]);
    let told = |i: &MediaInfo| ["iso", "shutter", "shutter_angle", "white_balance", "aperture"].map(|k| m(i, k).to_string());
    const R: &str = "org.smpte.rdd18.camera.";
    let k = |n: &str| format!("{R}{n}");
    // of the movie
    let i = of("IMG_7101.MOV", &[(&k("isosensitivity"), "800"), (&k("shutterspeed_angle"), "10800"), (&k("shutterspeed_time"), "0.0208333"), (&k("whitebalance"), "5500K")]);
    assert_eq!(told(&i), ["800", "1/48", "180", "5500K", ""]);
    // in the other forms
    for (key, value, at, want) in [
        ("shutterspeed_angle", "21600", 2, "360"),
        ("shutterspeed_angle", "360.00deg", 2, "360"),
        ("shutterspeed_angle", "172.80deg", 2, "172.8"),
        // 5.4 degrees: 1/2000 s at 30 frames a second
        ("shutterspeed_angle", "324", 2, "5.4"),
        ("shutterspeed_time", "0.02", 1, "1/50"),
        ("shutterspeed_time", "1/120", 1, "1/120"),
        ("shutterspeed_time", "0.5 s", 1, "0.5 s"),
        ("whitebalance", "5500", 3, "5500K"),
        ("whitebalance", "3200K", 3, "3200K"),
        // nonsense is nothing
        ("shutterspeed_angle", "0", 2, ""),
        ("shutterspeed_angle", "999999", 2, ""),
        ("shutterspeed_angle", "wide", 2, ""),
        ("shutterspeed_time", "0", 1, ""),
        ("shutterspeed_time", "1/0", 1, ""),
        ("whitebalance", "auto", 3, ""),
        ("whitebalance", "3", 3, ""),
        ("isosensitivity", "-100", 0, ""),
    ] {
        let i = of("IMG_7102.MOV", &[(&k(key), value)]);
        assert_eq!(told(&i)[at], want, "{key} = {value}");
    }
    // of the track of the pictures
    let lens = qt_keys(&[("com.apple.quicktime.camera.lens_model", "iPhone 17 Pro back camera 6.765mm f/1.78"), ("com.apple.quicktime.camera.lens_irisfnumber", "F1.78"), ("com.apple.quicktime.camera.focal_length.35mm_equivalent", "24.00mm")]);
    let i = probe("IMG_7103.MOV", &movie(&[T { extra: lens, ..picture(HLG, &[]) }], &[&qt_keys(&apple)], &[]), &[]);
    assert_eq!((m(&i, "lens"), m(&i, "aperture"), m(&i, "focal_length")), ("iPhone 17 Pro back camera 6.765mm f/1.78", "f/1.78", "24 mm"));
    // of a track of timed metadata: the first sample
    let key = |id: u32, name: &str, kind: u32| bx(&id.to_be_bytes(), &[&bx(b"keyd", &[b"mdta", name.as_bytes()]), &bx(b"dtyp", &[&u32s(&[0, kind])])]);
    let value = |id: u32, v: &[u8]| bx(&id.to_be_bytes(), &[v]);
    let timed = |name: &str, keys: &[Vec<u8>], sample: &[u8]| {
        let t = T { entry: plain_entry(b"mebx", &bx(b"keys", &[&keys.concat()])), ..meta_track(2, b"mebx", sample.len() as u32, 64) };
        probe(name, &movie(&[picture(HLG, &[]), t], &[&qt_keys(&apple)], sample), &[])
    };
    let four = [key(3, &k("shutterspeed_angle"), 1), key(1, &k("isosensitivity"), 1), key(4, &k("shutterspeed_time"), 1), key(2, &k("whitebalance"), 1)];
    let sample = [value(1, b"800"), value(2, b"5500K"), value(3, b"10800"), value(4, b"0.0208333")].concat();
    let i = timed("IMG_7104.MOV", &four, &sample);
    assert_eq!(told(&i), ["800", "1/48", "180", "5500K", ""]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model")), ("Apple", "iPhone 17 Pro"));
    // numbers of other kinds; a key without a value; a value without a key; what is none of the camera's
    let keys = [key(1, &k("isosensitivity"), 77), key(2, &k("whitebalance"), 1), key(5, "com.apple.quicktime.camera.lens_irisfnumber", 23), key(6, "com.apple.quicktime.detected-face", 1)];
    let sample = [value(1, &640u32.to_be_bytes()), value(5, &2.8f32.to_be_bytes()), value(6, b"somebody"), value(9, b"7")].concat();
    let i = timed("IMG_7105.MOV", &keys, &sample);
    assert_eq!(told(&i), ["640", "", "", "", "f/2.8"]);
    assert!(!i.meta.values().any(|v| v.contains("somebody")));
    // the movie says it before its track does
    let t = T { entry: plain_entry(b"mebx", &bx(b"keys", &[&four.concat()])), ..meta_track(2, b"mebx", 16, 64) };
    let i = probe("IMG_7106.MOV", &movie(&[picture(HLG, &[]), t], &[&qt_keys(&[(&k("isosensitivity"), "200")])], &value(1, b"800\0\0\0\0\0")), &[]);
    assert_eq!(m(&i, "iso"), "200");
    // damage: cut at every byte, and sizes that lie, in the keys and in the sample
    let whole = four.concat();
    let sample = [value(1, b"800"), value(2, b"5500K")].concat();
    for n in 0..whole.len() {
        timed("IMG_7107.MOV", &[whole[..n].to_vec()], &sample);
    }
    for (i, v) in (0..whole.len()).flat_map(|i| [0u8, 1, 0xff].map(|v| (i, v))) {
        let mut d = whole.clone();
        d[i] = v;
        timed("IMG_7107.MOV", &[d], &sample);
    }
    for (i, v) in (0..sample.len()).flat_map(|i| [0u8, 1, 0xff].map(|v| (i, v))) {
        let mut d = sample.clone();
        d[i] = v;
        timed("IMG_7108.MOV", &four, &d);
        timed("IMG_7108.MOV", &four, &sample[..i]);
    }
}
/// The general boxes of places (QuickTime's, 3GPP's) in files of makers that use them.
#[test]
fn places_of_canon_and_panasonic() {
    let manu = |make: &str, model: &str| cat(&[&fbx(b"manu", 0, 0, &[&[0x55, 0xc4], make.as_bytes(), &[0]]), &fbx(b"modl", 0, 0, &[&[0x55, 0xc4], model.as_bytes(), &[0]])]);
    let text = "+35.6586+139.7454+010.000/";
    let xyz = bx(b"\xa9xyz", &[&u16s(&[text.len() as u16, 0x15c7]), text.as_bytes()]);
    let f = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
    // language, name, role, longitude, latitude, height
    let loci = fbx(b"loci", 0, 0, &[&[0x55, 0xc4], b"here\0", &[0], &f(-0.125), &f(51.5), &f(11.0), b"earth\0", b"\0"]);
    for (make, model) in [("Canon", "Canon EOS R5 Mark II"), ("Panasonic", "DC-S5M2")] {
        let id = manu(make, model);
        let i = probe(&format!("{make}_xyz.MP4"), &movie(&[picture(None, &[])], &[&bx(b"udta", &[&id, &xyz])], &[]), &[]);
        assert_eq!((m(&i, "camera.make"), m(&i, "gps")), (make, text), "{make}");
        let i = probe(&format!("{make}_loci.MP4"), &movie(&[picture(None, &[])], &[&bx(b"udta", &[&id, &loci])], &[]), &[]);
        assert_eq!((m(&i, "camera.make"), m(&i, "gps")), (make, "+51.50000-0.12500/"), "{make}");
    }
}
/// DJI: the lens is built in: its length and its stop, of the captions and of the data track that has them.
#[test]
fn the_lens_of_dji() {
    let srt = "1\n00:00:00,000 --> 00:00:00,016\n<font size=\"28\">FrameCnt: 1, DiffTime: 16ms\n2026-07-08 09:10:11.253\n[iso: 160] [shutter: 1/1000.0] [fnum: 170] [color_md: dlog_m] [focal_len: 24.00] [rel_alt: 59.764 abs_alt: 92.670] </font>\n\n";
    let too = ilst_text(&[(b"\xa9too", "DJI Mini4 Pro")]);
    let i = probe("DJI_2001_D.MP4", &movie(&[picture(Some((false, 1, 1, 1)), &[])], &[&bx(b"udta", &[&too])], &[]), &[("DJI_2001_D.SRT", srt)]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "lens")), ("DJI", "Mini4 Pro", "24 mm f/1.7"));
    let dj = cat(&[
        &pmsg(1, &[&pmsg(1, &[&pmsg(1, &[b"dvtm_wm261.proto"]), &pmsg(10, &[b"DJI Mavic 3 Cine"])])]),
        &pmsg(3, &[&pmsg(2, &[&pmsg(9, &[&pf32(1, 100.)]), &pmsg(11, &[&pmsg(1, &[&pvar(28), &pvar(10)])]), &pmsg(37, &[&pf32(1, 24.)])])]),
    ]);
    let i = probe("DJI_2002_D.MP4", &movie(&[picture(Some((false, 1, 1, 1)), &[]), meta_track(2, b"djmd", dj.len() as u32, 64)], &[], &dj), &[]);
    assert_eq!((m(&i, "camera.model"), m(&i, "iso"), m(&i, "lens")), ("Mavic 3 Cine", "100", "24 mm f/2.8"));
    // nothing says it, or only how fast it is: there is none
    let dj = cat(&[
        &pmsg(1, &[&pmsg(1, &[&pmsg(1, &[b"dvtm_Mini4_Pro.proto"]), &pmsg(10, &[b"DJI Mini4 Pro"])])]),
        &pmsg(3, &[&pmsg(2, &[&pmsg(11, &[&pmsg(1, &[&pvar(17), &pvar(10)])])])]),
    ]);
    let i = probe("DJI_2004_D.MP4", &movie(&[picture(Some((false, 1, 1, 1)), &[]), meta_track(2, b"djmd", dj.len() as u32, 64)], &[], &dj), &[]);
    assert_eq!((m(&i, "aperture"), m(&i, "lens")), ("f/1.7", ""));
    let i = probe("DJI_2003_D.MP4", &movie(&[picture(Some((false, 1, 1, 1)), &[])], &[&bx(b"udta", &[&too])], &[]), &[]);
    assert_eq!((m(&i, "camera.make"), m(&i, "lens")), ("DJI", ""));
}
/// Fujifilm: the white balance of the maker note, by name and in kelvin.
#[test]
fn the_white_balance_of_fujifilm() {
    let le = |v: u32| v.to_le_bytes();
    let ent = |tag: u16, ty: u16, n: u32, v: u32| cat(&[&tag.to_le_bytes(), &ty.to_le_bytes(), &le(n), &le(v)]);
    let fuji = |wb: u32, kelvin: u32| {
        let note = cat(&[b"FUJIFILM", &le(12), &2u16.to_le_bytes(), &ent(0x1002, 3, 1, wb), &ent(0x1005, 3, 1, kelvin), &le(0)]);
        // IFD0 at 8 (2 entries), EXIF at 38 (1), the model at 56, the note at 64
        let ifd0 = cat(&[&2u16.to_le_bytes(), &ent(0x110, 2, 6, 56), &ent(0x8769, 4, 1, 38), &le(0)]);
        let exif = cat(&[&1u16.to_le_bytes(), &ent(0x927c, 7, note.len() as u32, 64), &le(0)]);
        let t = cat(&[b"II*\0", &le(8), &ifd0, &exif, b"X-H2S\0", &[0, 0], &note]);
        bx(b"udta", &[&bx(b"MVTG", &[&[0; 16], &t])])
    };
    for (wb, kelvin, want) in [(0x100, 0, "Daylight"), (0, 5200, "Auto"), (0x400, 0, "Incandescent"), (0xff0, 4300, "4300K"), (0x301, 5000, "Day White Fluorescent"), (0xf01, 0, "Custom"), (0x777, 0, "")] {
        let i = probe("DSCF2001.MOV", &movie(&[picture(None, &[])], &[&fuji(wb, kelvin)], &[]), &[]);
        assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "white_balance")), ("FUJIFILM", "X-H2S", want), "{wb:#x}");
    }
}
/// GoPro: ISO, shutter and place of the samples of its data track, the lens of its settings, the date of the movie.
#[test]
fn the_data_track_of_gopro() {
    let i32s_be = |v: &[i32]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
    let stream = |parts: &[Vec<u8>]| nest(b"STRM", parts);
    let iso = stream(&[klv(b"STNM", b'c', 1, b"Sensor ISO"), klv(b"ISOE", b'S', 2, &u16s(&[412, 400, 399]))]);
    let shut = stream(&[klv(b"SIUN", b'c', 1, b"s"), klv(b"SHUT", b'f', 4, &[1f32 / 240., 1. / 250.].iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>())]);
    let scale = klv(b"SCAL", b'l', 4, &i32s_be(&[10_000_000, 10_000_000, 1000, 1000, 100]));
    let gps5 = |lock: u32| stream(&[klv(b"GPSF", b'L', 4, &lock.to_be_bytes()), klv(b"GPSU", b'U', 16, b"260704010203.000"), scale.clone(), klv(b"GPS5", b'l', 20, &i32s_be(&[451_234_567, -1_226_543_210, 25_400, 0, 0, 451_234_600, -1_226_543_300, 25_400, 0, 0]))]);
    let gps9 = |lock: u16| {
        let v = cat(&[&i32s_be(&[-338_688_000, 1_512_093_000, 5_000, 0, 0, 9680, 36_000_000]), &u16s(&[150, lock])]);
        stream(&[klv(b"TYPE", b'c', 1, b"lllllllSS"), klv(b"SCAL", b'l', 4, &i32s_be(&[10_000_000, 10_000_000, 1000, 1000, 100, 1, 1000, 100, 1])), klv(b"GPS9", b'?', 32, &v)])
    };
    let made = |name: &str, streams: &[Vec<u8>], settings: &[Vec<u8>]| {
        let data = nest(b"DEVC", &[&[klv(b"DVNM", b'c', 1, b"HERO12 Black")], streams].concat());
        let set = nest(b"DEVC", &[&[klv(b"MINF", b'c', 1, b"HERO12 Black")], settings].concat());
        probe(name, &movie(&[picture(Some((false, 1, 1, 1)), &[]), meta_track(2, b"gpmd", data.len() as u32, 64)], &[&bx(b"udta", &[&bx(b"GPMF", &[&set])])], &data), &[])
    };
    let i = made("GX012001.MP4", &[iso.clone(), shut.clone(), gps5(3)], &[klv(b"VFOV", b'c', 1, b"L")]);
    assert_eq!((m(&i, "camera.make"), m(&i, "camera.model"), m(&i, "iso"), m(&i, "shutter")), ("GoPro", "HERO12 Black", "412", "1/240"));
    assert_eq!((m(&i, "gps"), m(&i, "lens")), ("+45.123457-122.654321+25.4/", "Linear"));
    // (seconds since 1904 of the movie box)
    assert_eq!(m(&i, "date"), "2024-05-31T11:33:20Z");
    // without satellites there is no place
    let i = made("GX012002.MP4", &[iso, gps5(0)], &[]);
    assert_eq!((m(&i, "iso"), m(&i, "gps"), m(&i, "lens"), m(&i, "shutter")), ("412", "", "", ""));
    let i = made("GX012003.MP4", &[gps9(3)], &[klv(b"VFOV", b'c', 1, b"W")]);
    assert_eq!((m(&i, "gps"), m(&i, "lens")), ("-33.868800+151.209300+5.0/", "Wide"));
    assert_eq!(m(&made("GX012004.MP4", &[gps9(0)], &[]), "gps"), "");
    // a shutter in microseconds
    let i = made("GX012005.MP4", &[stream(&[klv(b"SCAL", b'l', 4, &i32s_be(&[1_000_000])), klv(b"SHUT", b'L', 4, &2000u32.to_be_bytes())])], &[]);
    assert_eq!(m(&i, "shutter"), "1/500");
}
// ------------------------------------------------------------------ iPhone
/// Apple HEVC stereo video: the eyes that are in it.
fn vexu(eyes: u8) -> Vec<u8> {
    bx(b"vexu", &[&bx(b"eyes", &[&fbx(b"stri", 0, 0, &[&[eyes]]), &fbx(b"hero", 0, 0, &[&[1]])])])
}
fn dvvc(profile: u8, compatible: u8) -> Vec<u8> {
    bx(b"dvvC", &[&[1, 0, profile << 1, 6 << 3 | 0b101, compatible << 4], &[0; 19]])
}
/// HEVC HLG with Dolby Vision 8.4: what it says of itself, and no other role than that of a picture.
#[test]
fn hlg_with_dolby_vision() {
    let keys = qt_keys(&[("com.apple.quicktime.make", "Apple"), ("com.apple.quicktime.model", "iPhone 16 Pro")]);
    let v = picture(HLG, &[&colr_nclx(9, 18, 9, false), &dvvc(8, 4)]);
    let i = probe("IMG_3001.MOV", &movie(&[v], &[&keys], &[]), &[]);
    assert_eq!((i.color_space.as_str(), m(&i, "video.dolby_vision"), i.video[0].codec.as_str(), i.video[0].bit_depth), ("hlg", "8.4", "hevc", 10), "{}", i.color_reason);
    assert_eq!((i.video[0].tags.primaries, i.video[0].tags.transfer, i.video[0].tags.matrix), (9, 18, 9));
    assert!(i.color_confidence > 0.89 && !i.video[0].spatial && i.tracks.is_empty(), "{:?}", i.tracks);
    // another profile is another one, none is none
    assert_eq!(m(&probe("IMG_3002.MOV", &movie(&[picture(HLG, &[&dvvc(5, 0)])], &[], &[]), &[]), "video.dolby_vision"), "5.0");
    assert_eq!(m(&probe("IMG_3003.MOV", &movie(&[picture(HLG, &[])], &[], &[]), &[]), "video.dolby_vision"), "");
}
/// Spatial video, the depth and the metadata of a Cinematic take, ambisonic sound beside stereo: each track says what it is there for.
#[test]
fn what_the_tracks_are_there_for() {
    let sound_track = |id: u32, entry: Vec<u8>| T { id, handler: *b"soun", ts: 48000, dur: 48000, entry, stts: vec![(48000, 1)], uniform: 4, count: 48000, stsc: vec![[1, 48000, 1]], chunks: vec![64], ..Default::default() };
    let stereo = sound_track(2, sound(b"sowt", 2, 16, 48000, &[]));
    // ACN, SN3D, four channels
    let ambisonic = |tag: u32, n: u16| sound_track(3, sound(b"sowt", n, 16, 48000, &[&fbx(b"chan", 0, 0, &[&u32s(&[tag << 16 | n as u32, 0, 0])])]));
    let aux = |id: u32, fourcc: &[u8; 4]| {
        let cfg = hvcc(&hevc_sps(8, 1, 320, 180, None), 8, 1);
        T { id, handler: *b"auxv", w: 320, h: 180, ..video(visual(fourcc, 320, 180, &[&cfg]), 30000, 1001, 30, 64, 320, 180) }
    };
    let aux = |id: u32, f: &[u8; 4]| T { id, ..aux(id, f) };
    let timed = |id: u32, key: &str| {
        let k = bx(&[0, 0, 0, 1], &[&bx(b"keyd", &[b"mdta", key.as_bytes()]), &bx(b"dtyp", &u32s(&[0, 0]).chunks(8).collect::<Vec<_>>())]);
        T { entry: plain_entry(b"mebx", &bx(b"keys", &[&k])), ..meta_track(id, b"mebx", 16, 64) }
    };
    let roles = |i: &MediaInfo| i.tracks.iter().map(|t| format!("{} {} {}", t.track, t.role, t.codec)).collect::<Vec<_>>();
    // spatial video
    for (eyes, spatial) in [(0b11, true), (0b1011, true), (0b01, false), (0b10, false)] {
        let i = probe("IMG_3101.MOV", &movie(&[picture(HLG, &[&vexu(eyes)]), stereo.clone()], &[], &[]), &[]);
        assert_eq!((i.video[0].spatial, i.tracks.first().map_or("", |t| t.role.as_str())), (spatial, if spatial { "spatial picture" } else { "" }), "{eyes:#b}");
    }
    // a Cinematic take: the picture, its sound, disparity, what was focused on
    let i = probe("IMG_3102.MOV", &movie(&[picture(HLG, &[]), stereo.clone(), aux(4, b"dish"), timed(5, "com.apple.quicktime.cinematic-video"), timed(6, "com.apple.quicktime.video-orientation")], &[], &[]), &[]);
    assert_eq!(roles(&i), ["1 picture hevc", "2 sound pcm", "4 disparity hevc", "5 cinematic metadata mebx", "6 metadata mebx"]);
    assert_eq!((i.video.len(), i.audio.len()), (1, 1), "what is edited is the picture");
    let i = probe("IMG_3103.MOV", &movie(&[picture(HLG, &[]), aux(4, b"deph")], &[], &[]), &[]);
    assert_eq!(roles(&i)[1], "4 depth hevc");
    let i = probe("IMG_3104.MOV", &movie(&[picture(HLG, &[]), aux(4, b"hvc1")], &[], &[]), &[]);
    assert_eq!((roles(&i)[1].as_str(), i.video.len()), ("4 auxiliary picture hevc", 1));
    // ambisonic sound
    for (tag, n, layout) in [(190, 4, "ambisonic 1"), (190, 9, "ambisonic 2"), (190, 16, "ambisonic 3"), (191, 4, "ambisonic 1 n3d"), (107, 4, "ambisonic 1 b-format")] {
        let i = probe("IMG_3105.MOV", &movie(&[picture(HLG, &[]), stereo.clone(), ambisonic(tag, n)], &[], &[]), &[]);
        assert_eq!((i.audio[0].layout.as_str(), i.audio[1].layout.as_str()), ("stereo", layout));
        assert_eq!(roles(&i), ["1 picture hevc", "2 sound pcm", "3 ambisonic sound pcm"]);
        assert_eq!(i.heard(), [0], "heard by itself is the stereo one");
    }
    let sa3d = bx(b"SA3D", &[&[0, 0], &u32s(&[1]), &[0, 0], &u32s(&[4, 0, 1, 2, 3])]);
    let i = probe("IMG_3106.MOV", &movie(&[picture(HLG, &[]), sound_track(2, sound(b"sowt", 4, 16, 48000, &[&sa3d]))], &[], &[]), &[]);
    assert_eq!((i.audio[0].layout.as_str(), i.heard()), ("ambisonic 1", vec![0]), "alone it is heard");
    // four channels that are none
    let i = probe("IMG_3107.MOV", &movie(&[picture(HLG, &[]), ambisonic(108, 4)], &[], &[]), &[]);
    assert!(i.audio[0].layout == "quad" && i.tracks.is_empty(), "{:?}", i.tracks);
    // and a plain movie has nothing to say
    let i = probe("IMG_3108.MOV", &movie(&[picture(HLG, &[]), stereo], &[], &[]), &[]);
    assert!(i.tracks.is_empty() && !serde_json::to_string(&i).unwrap().contains("\"tracks\""));
}
