//! Movies as cameras make them (fmt-camera-xavc): of every maker a set that is imported, is known by its name, plays picture by picture, has what its
//! camera says and what lies beside it (XML, the small copy). The pictures are of software encoders, the boxes of the maker are put in afterwards; that real
//! files are as their makers publish cannot be shown without them.
mod common;
use common::*;
use pn_testgen::mp4::{Movie, Node};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const FRAMES: usize = 12;
/// The luma of picture `n`, as a code of 10 bits.
fn grey(n: usize) -> u32 {
    120 + 60 * n as u32
}
fn ffmpeg(a: &[&str]) -> bool {
    let o = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(a).output();
    o.is_ok_and(|o| {
        assert!(o.status.success(), "{a:?}: {}", String::from_utf8_lossy(&o.stderr));
        true
    })
}
/// A movie of greys with sound. `codec`: encoder and its settings; `sound`: the codec of the sound. False: there is no ffmpeg here.
fn movie(path: &Path, size: (u32, u32), pix: &str, codec: &[&str], sound: &str) -> bool {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let k = if pix.contains("10") { 1 } else { 4 };
    let v = format!("nullsrc=s={}x{}:r=25:d=0.48,format={pix},geq=lum='(120+60*N)/{k}':cb={2}:cr={2}", size.0, size.1, 512 / k);
    let mut a = vec!["-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", "sine=440:r=48000:d=0.48", "-threads", "4"];
    a.extend(codec);
    a.extend(["-pix_fmt", pix, "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-c:a", sound, "-f", if path.extension().is_some_and(|e| e == "MXF") { "mxf" } else { "mov" }]);
    let to = path.to_string_lossy().into_owned();
    a.push(&to);
    ffmpeg(&a)
}
const LONG: &[&str] = &["-c:v", "libx264", "-preset", "veryfast", "-crf", "4", "-g", "12", "-bf", "2"];
const INTRA: &[&str] = &["-c:v", "libx264", "-preset", "veryfast", "-crf", "4", "-g", "1"];
const MPEG2: &[&str] = &["-c:v", "mpeg2video", "-b:v", "50M", "-g", "12", "-bf", "2"];
const HEVC: &[&str] = &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=error:keyint=12:pools=4", "-crf", "4", "-tag:v", "hvc1"];
const HEVC_INTRA: &[&str] = &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=error:keyint=1:pools=4", "-crf", "4", "-tag:v", "hvc1"];

fn text(t: &[u8; 4], s: &str) -> Node {
    Node::full(t, 0, 0, &[&[0x55, 0xc4], s.as_bytes(), &[0]].concat())
}
fn boxes(path: &Path, f: impl FnOnce(&mut Movie)) {
    let mut m = Movie::open(path).unwrap();
    f(&mut m);
    m.save().unwrap();
}
fn nrtm(model: &str, codec: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><NonRealTimeMeta xmlns="urn:schemas-professionalDisc:nonRealTimeMeta:ver.2.20"><Duration value="12"/><CreationDate value="2026-04-24T22:23:16+02:00"/><VideoFormat><VideoFrame videoCodec="{codec}" captureFps="25p" formatFps="25p"/></VideoFormat><Device manufacturer="Sony" modelName="{model}" serialNo="01234567"/><Lens modelName="FE 35mm F1.4 GM"/><AcquisitionRecord><Group name="CameraUnitMetadataSet"><Item name="CaptureGammaEquation" value="s-log3-cine"/><Item name="CaptureColorPrimaries" value="s-gamut3-cine"/></Group></AcquisitionRecord></NonRealTimeMeta>"#
    )
}
/// The box that Canon's cameras describe themselves with.
fn canon(m: &mut Movie, model: &str, coder: &str) {
    let mut d = vec![0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48];
    d.extend(Node::leaf(b"CNCV", coder.as_bytes().to_vec()).bytes());
    let be = |v: [u32; 2]| v.map(u32::to_be_bytes).concat();
    d.extend(Node::group(b"CNOP", vec![Node::leaf(b"CNLG", be([1, 3])), Node::leaf(b"CNLC", be([1, 1]))]).bytes());
    m.moov.push(Node::leaf(b"uuid", d));
    m.set_brand(b"mp42", 1, &[b"mp42", b"isom", b"CAEP"]).unwrap();
    let u = m.moov.ensure(b"udta");
    u.kids = Some(vec![text(b"manu", "Canon"), text(b"modl", model)]);
}
fn panasonic(m: &mut Movie) {
    let xml = "<?xml version=\"1.0\"?><ClipMain xmlns=\"urn:x\"><ClipContent><CreationDate>2026-07-03T11:12:13+09:00</CreationDate></ClipContent><UserArea><AcquisitionMetadata><CameraUnitMetadata><ISOSensitivity>640</ISOSensitivity><ShutterSpeed>1/50sec</ShutterSpeed><WhiteBalanceColorTemperature>5600K</WhiteBalanceColorTemperature><Gamma><CaptureGamma>V-Log</CaptureGamma></Gamma><Gamut><CaptureGamut>V-Gamut</CaptureGamut></Gamut></CameraUnitMetadata><LensUnitMetadata><LensName>LUMIX S 24-105/F4</LensName></LensUnitMetadata></AcquisitionMetadata></UserArea><Device><Manufacturer>Panasonic</Manufacturer><ModelName>DC-S5M2</ModelName></Device></ClipMain>";
    m.moov.remove(b"udta");
    m.set_mdta(&[("com.panasonic.Semi-Pro.metadata.xml".into(), xml.into())]);
}
fn fujifilm(m: &mut Movie) {
    let le = |v: u32| v.to_le_bytes();
    let ent = |tag: u16, ty: u16, n: u32, v: u32| [&tag.to_le_bytes()[..], &ty.to_le_bytes(), &le(n), &le(v)].concat();
    let note = [&b"FUJIFILM"[..], &le(12), &1u16.to_le_bytes(), &ent(0x3803, 4, 1, 0x30), &le(0)].concat();
    let ifd0 = [&2u16.to_le_bytes()[..], &ent(0x110, 2, 6, 68), &ent(0x8769, 4, 1, 38), &le(0)].concat();
    let exif = [&2u16.to_le_bytes()[..], &ent(0x8827, 3, 1, 1250), &ent(0x927c, 7, note.len() as u32, 76), &le(0)].concat();
    let t = [&b"II*\0"[..], &le(8), &ifd0, &exif, b"X-H2S\0", &[0, 0], &note].concat();
    m.moov.ensure(b"udta").kids = Some(vec![Node::leaf(b"MVTG", [&[0u8; 16][..], &t].concat())]);
}
fn gopro(m: &mut Movie) {
    let klv = |k: &[u8; 4], ty: u8, v: &[u8]| {
        let mut o = [&k[..], &[ty, 1], &(v.len() as u16).to_be_bytes(), v].concat();
        o.resize(o.len().next_multiple_of(4), 0);
        o
    };
    let inner = [klv(b"MINF", b'c', b"HERO13 Black"), klv(b"PTWB", b'c', b"5500K"), klv(b"PTCL", b'c', b"FLAT")].concat();
    m.moov.ensure(b"udta").kids = Some(vec![Node::leaf(b"GPMF", klv(b"DEVC", 0, &inner))]);
}
struct Case {
    file: &'static str,
    pix: &'static str,
    codec: &'static [&'static str],
    sound: &'static str,
    make: fn(&mut Movie),
    /// Codec, what it is called.
    is: (&'static str, &'static str),
    meta: &'static [(&'static str, &'static str)],
    /// The small copy that lies beside it.
    copy: &'static str,
}
fn sony(m: &mut Movie) {
    m.moov.remove(b"udta");
    m.set_brand(b"XAVC", 0x0100_1fff, &[b"XAVC", b"mp42", b"iso2"]).unwrap();
}
const SONY: &[(&str, &str)] = &[("camera.make", "Sony"), ("camera.model", "ILCE-7RM5"), ("lens", "FE 35mm F1.4 GM"), ("date", "2026-04-24T22:23:16+02:00")];
const CANON: &[(&str, &str)] = &[("camera.make", "Canon"), ("camera.model", "Canon EOS C80")];
const LUMIX: &[(&str, &str)] = &[("camera.make", "Panasonic"), ("camera.model", "DC-S5M2"), ("iso", "640"), ("shutter", "1/50"), ("white_balance", "5600K"), ("lens", "LUMIX S 24-105/F4")];
fn cases() -> Vec<Case> {
    let c = |file, pix, codec, sound, make, is, meta, copy| Case { file, pix, codec, sound, make, is, meta, copy };
    vec![
        c("SONY/M4ROOT/CLIP/C0001.MP4", "yuv420p", LONG, "pcm_s16be", sony, ("h264", "XAVC S"), SONY, "SONY/M4ROOT/SUB/C0001S03.MP4"),
        c("SONY/M4ROOT/CLIP/C0002.MP4", "yuv422p10le", LONG, "pcm_s16be", sony, ("h264", "XAVC S"), SONY, "SONY/M4ROOT/SUB/C0002S03.MP4"),
        c("SONY/M4ROOT/CLIP/C0003.MP4", "yuv422p10le", INTRA, "pcm_s16be", sony, ("h264", "XAVC S-I"), SONY, ""),
        c("SONY/M4ROOT/CLIP/C0004.MP4", "yuv422p10le", HEVC, "pcm_s16be", sony, ("hevc", "XAVC HS"), SONY, ""),
        c("SONY/M4ROOT/CLIP/C0005.MP4", "yuv420p10le", HEVC, "aac", sony, ("hevc", "XAVC HS"), SONY, "SONY/M4ROOT/SUB/C0005S03.MP4"),
        c("CANON/A001C001_260101AB_CANON.MP4", "yuv422p10le", LONG, "pcm_s24be", |m| canon(m, "Canon EOS C80", "CanonAVC0002"), ("h264", "XF-AVC S"), CANON, "CANON/A001C001_260101AB_CANON_Proxy.MP4"),
        c("CANON/A001C002_260101AB_CANON.MP4", "yuv422p10le", INTRA, "pcm_s24be", |m| canon(m, "Canon EOS C80", "CanonAVC0002"), ("h264", "XF-AVC S Intra"), CANON, ""),
        c("CANON/A001C003_260101AB_CANON.MP4", "yuv422p10le", HEVC, "pcm_s24be", |m| canon(m, "Canon EOS C80", "CanonHEVC0001"), ("hevc", "XF-HEVC S"), CANON, ""),
        c("CANON/A001C004_260101AB_CANON.MP4", "yuv420p10le", HEVC_INTRA, "pcm_s24be", |m| canon(m, "Canon EOS C80", "CanonHEVC0001"), ("hevc", "XF-HEVC S Intra"), CANON, ""),
        // (photographic cameras wrote QuickTime with plain sound)
        c("CANON/MVI_0004.MOV", "yuv420p", LONG, "pcm_s16le", |m| { canon(m, "Canon EOS 5D Mark II", "CanonAVC0001"); m.set_brand(b"qt  ", 0x2007_0900, &[b"qt  ", b"qt  ", b"CAEP"]).unwrap() }, ("h264", ""), &[("camera.model", "Canon EOS 5D Mark II")], ""),
        // what its cameras call MP4 and nothing else
        c("CANON/MVI_0005.MP4", "yuv420p", LONG, "aac", |m| canon(m, "Canon EOS R6", "CanonAVC0002"), ("h264", ""), &[("camera.model", "Canon EOS R6")], ""),
        c("PANA/P1000001.MOV", "yuv422p10le", LONG, "pcm_s16be", panasonic, ("h264", "LongGOP"), LUMIX, "PANA/PROXY/P1000001.MP4"),
        c("PANA/P1000002.MOV", "yuv422p10le", INTRA, "pcm_s16be", panasonic, ("h264", "All-Intra"), LUMIX, ""),
        c("PANA/P1000003.MOV", "yuv422p10le", HEVC, "pcm_s16be", panasonic, ("hevc", "LongGOP"), LUMIX, ""),
        c("PANA/P1000004.MOV", "yuv420p10le", HEVC, "pcm_s16be", panasonic, ("hevc", ""), LUMIX, ""),
        // recorders of discs and P2 cards: the names that MXF has
        c("XD/XDROOT/Clip/C0001.MXF", "yuv422p10le", INTRA, "pcm_s24le", |_| (), ("h264", "XAVC Intra"), SONY, ""),
        c("XD/XDROOT/Clip/C0002.MXF", "yuv422p10le", LONG, "pcm_s24le", |_| (), ("h264", "XAVC Long"), SONY, "XD/XDROOT/Sub/C0002S03.MP4"),
        c("XD/XDROOT/Clip/C0003.MXF", "yuv422p", MPEG2, "pcm_s24le", |_| (), ("mpeg2", "XDCAM HD422"), SONY, "XD/XDROOT/Sub/C0003S01.MXF"),
        c("P2/CONTENTS/VIDEO/0001AB.MXF", "yuv422p10le", INTRA, "pcm_s24le", |_| (), ("h264", "AVC-Intra"), &[("camera.make", "Panasonic"), ("camera.model", "AG-HPX610")], "P2/CONTENTS/PROXY/0001AB.MP4"),
        c("FUJI/DSCF0001.MOV", "yuv422p10le", HEVC, "pcm_s24be", fujifilm, ("hevc", ""), &[("camera.make", "FUJIFILM"), ("camera.model", "X-H2S"), ("iso", "1250")], "FUJI/PROXY/DSCF0001.MOV"),
        c("GOPRO/GX010034.MP4", "yuv420p10le", HEVC, "aac", gopro, ("hevc", ""), &[("camera.make", "GoPro"), ("camera.model", "HERO13 Black"), ("white_balance", "5500K")], "GOPRO/GL010034.LRV"),
        c("GOPRO/GH010035.MP4", "yuv420p", LONG, "aac", gopro, ("h264", ""), &[("camera.make", "GoPro")], "GOPRO/GH010035.LRV"),
    ]
}
/// Every picture is there, in its order, forwards and hopping.
fn plays(p: &Path) {
    let s = pn_media::open_video(p, 0, Default::default()).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    assert_eq!(s.frame_count(), FRAMES as i64, "{}", p.display());
    for n in (0..FRAMES).chain([11, 2, 7]) {
        let f = s.get(n as i64).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
        let eight = matches!(&f.pb.format().to_be_bytes(), b"420v" | b"420f" | b"422v" | b"422f");
        let got = f.pb.map_read(0, |d, row| if eight { d[20 * row + 20] as u32 * 4 } else { (u16::from_le_bytes([d[20 * row + 40], d[20 * row + 41]]) >> 6) as u32 }).unwrap();
        assert!(got.abs_diff(grey(n)) <= 8, "{}: picture {n} has {got} instead of {}", p.display(), grey(n));
    }
}
#[test]
fn of_every_maker_a_set_that_plays() {
    let k = empty("b-cameras");
    let at = |f: &str| -> PathBuf { k.dir.join(f) };
    for c in cases() {
        if !movie(&at(c.file), (1920, 1080), c.pix, c.codec, c.sound) {
            return pn_base::skips::missing("ffmpeg");
        }
        if !c.file.ends_with("MXF") {
            boxes(&at(c.file), c.make);
        }
        if c.file.contains("VIDEO/") {
            // P2 keeps what it says of a clip in a folder beside
            let x = at(&c.file.replace("VIDEO/", "CLIP/").replace("MXF", "XML"));
            std::fs::create_dir_all(x.parent().unwrap()).unwrap();
            std::fs::write(x, "<?xml version=\"1.0\"?><P2Main xmlns=\"urn:schemas-Professional-Plug-in:P2:ClipMetadata:v3.1\"><ClipContent><ClipMetadata><Device><Manufacturer>Panasonic</Manufacturer><SerialNo.>K1</SerialNo.><ModelName>AG-HPX610</ModelName></Device></ClipMetadata></ClipContent></P2Main>").unwrap();
        }
        if c.file.starts_with("SONY") || c.file.starts_with("XD") {
            let stem = at(c.file).with_extension("").to_string_lossy().into_owned();
            std::fs::write(format!("{stem}M01.XML"), nrtm("ILCE-7RM5", "AVC_1920_1080_HP@L41")).unwrap();
        }
        if !c.copy.is_empty() {
            assert!(movie(&at(c.copy), (640, 360), "yuv420p", LONG, if c.copy.ends_with("MXF") { "pcm_s16le" } else { "aac" }));
        }
    }
    // a copy that holds other frames is not one
    assert!(ffmpeg(&["-i", &at("PANA/P1000001.MOV").to_string_lossy(), "-frames:v", "5", "-c:v", "libx264", "-s", "640x360", "-pix_fmt", "yuv420p", "-threads", "4", "-f", "mov", &at("PANA/PROXY/P1000003.MP4").to_string_lossy()]));
    let o = k.ok("media_import", json!({"paths": [k.dir]}));
    let item = |file: &str| -> Value {
        let id = o["imported"].as_array().unwrap().iter().find(|m| file.ends_with(m["name"].as_str().unwrap_or("?"))).unwrap_or_else(|| panic!("{file}: {o}"))["id"].clone();
        k.ok("media_get", json!({"ids": [id], "fields": ["streams", "meta"]}))["items"][0].clone()
    };
    let mut bad = vec![];
    for c in cases() {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let i = item(c.file);
            let v = &i["streams"]["video"][0];
            let (bits, chroma) = (if c.pix.contains("10") { 10 } else { 8 }, if c.pix.contains("422") { 422 } else { 420 });
            assert_eq!((v["codec"].as_str(), v["bit_depth"].as_u64(), v["chroma"].as_u64()), (Some(c.is.0), Some(bits), Some(chroma)), "{i}");
            assert_eq!(v["intra_only"].as_bool(), Some(c.codec == INTRA || c.codec == HEVC_INTRA), "{i}");
            assert_eq!(i["meta"]["recording"].as_str().unwrap_or(""), c.is.1, "{i}");
            for (key, want) in c.meta {
                assert_eq!(i["meta"][key].as_str(), Some(*want), "{key}: {i}");
            }
            let m = k.app.project().media.values().find(|m| m.path.ends_with(c.file)).unwrap().clone();
            let copy = if c.copy.is_empty() { String::new() } else { at(c.copy).to_string_lossy().into_owned() };
            let same = |a: &str, b: &str| a == b || (!a.is_empty() && !b.is_empty() && std::fs::canonicalize(a).unwrap() == std::fs::canonicalize(b).unwrap());
            assert!(same(&m.proxy_path, &copy), "{:?} instead of {copy:?}", m.proxy_path);
            plays(&at(c.file));
        }));
        if r.is_err() {
            bad.push(c.file);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
