//! out-dcp through the command: `render op=add` with `settings.package=dcp` writes a D-Cinema Package (a folder `.dcp`) of the timeline:
//! pictures of X'Y'Z' in JPEG 2000 of the cinema profile, 5.1 sound, subtitles with their font, reels of the minutes asked; Pounce's own check
//! and libdcp's verifier (DCP-o-matic's, run as a program from target/scratch/dcp/dl, skipped and said where it is not there) pass it.
//! Nothing reaches the hardware encoder: JPEG 2000 is coded on the processor.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn wav(p: &Path, secs: usize) -> PathBuf {
    let pcm: Vec<u8> = (0..48000 * secs)
        .flat_map(|i| {
            let x: i16 = if i % 48000 < 48 { 20000 } else { 0 };
            [x, -x]
        })
        .flat_map(i16::to_le_bytes)
        .collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + pcm.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(48000u32.to_le_bytes());
    b.extend((48000u32 * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend((pcm.len() as u32).to_le_bytes());
    b.extend(pcm);
    std::fs::write(p, &b).unwrap();
    p.into()
}
/// Sound of `channels`: channel c has a tone that says which one it is, (c + 1) × 1000 steps of 16 bits high, all the time.
fn steps(p: &Path, secs: usize, channels: u16) -> PathBuf {
    let pcm: Vec<u8> = (0..48000 * secs).flat_map(|i| (0..channels as i16).map(move |c| (c + 1) * 1000 * if i % 48 < 24 { 1 } else { -1 })).flat_map(i16::to_le_bytes).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((60 + pcm.len() as u32).to_le_bytes());
    // (more than two channels: WAVE_FORMAT_EXTENSIBLE with the mask of their loudspeakers)
    b.extend(b"WAVEfmt \x28\0\0\0\xfe\xff");
    b.extend(channels.to_le_bytes());
    b.extend(48000u32.to_le_bytes());
    b.extend((48000u32 * 2 * channels as u32).to_le_bytes());
    b.extend((2 * channels).to_le_bytes());
    b.extend(b"\x10\0\x16\0\x10\0");
    b.extend(if channels == 8 { 0x63fu32 } else { 0x3f }.to_le_bytes());
    b.extend(b"\x01\0\0\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71data");
    b.extend((pcm.len() as u32).to_le_bytes());
    b.extend(pcm);
    std::fs::write(p, &b).unwrap();
    p.into()
}
/// Samples of a track of sound, channel by channel.
fn samples(p: &Path) -> Vec<Vec<i32>> {
    let c = pn_demux::open(p).unwrap();
    let t = c.nth(pn_demux::Kind::Audio, 0).unwrap();
    let n = t.audio.as_ref().unwrap().channels as usize;
    let mut v = vec![vec![]; n];
    for x in t.samples.iter() {
        for f in c.read_sample(t, x).unwrap().chunks_exact(3 * n) {
            for (k, s) in f.chunks_exact(3).enumerate() {
                v[k].push(i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8);
            }
        }
    }
    v
}
/// A timeline of 24 frames a second: a ramp of three seconds, a click every second, two subtitles.
fn kit(name: &str, rate: &str) -> Kit {
    let k = empty(name);
    let click = wav(&k.dir.join("click.wav"), 3);
    k.ok("project", json!({"op": "new", "name": "P", "rate": rate, "size": [1920, 1080]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": rate, "size": [1920, 1080], "audio_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": 3}, "mode": "append"}));
    let m = k.ok("media_import", json!({"paths": [click]}));
    let id = m["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"media": id}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    k.ok("subtitle", json!({"op": "add", "text": "A first subtitle", "at": 0.5, "dur": 1}));
    k.ok("subtitle", json!({"op": "add", "text": "And a second\nof two lines", "at": 1.75, "dur": 1}));
    k
}
/// Pictures that are drawn for files are counted for the whole process: whoever counts them renders while no other test does.
static DRAWING: std::sync::RwLock<()> = std::sync::RwLock::new(());
fn render(k: &Kit, path: &Path, settings: Value) -> Value {
    let _g = DRAWING.read().unwrap_or_else(|e| e.into_inner());
    render_alone(k, path, settings)
}
fn render_alone(k: &Kit, path: &Path, settings: Value) -> Value {
    let j = k.ok("render", json!({"op": "add", "path": path, "settings": settings}));
    let mut r = Value::Null;
    for _ in 0..80 {
        r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 15}));
        if ["done", "failed", "cancelled"].iter().any(|s| r["state"] == *s) {
            break;
        }
    }
    r
}
const FONT: &str = "/System/Library/Fonts/Supplemental/STIXTwoText.ttf";
fn verifier() -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/scratch/dcp/dl/verifier/DCP-o-matic 2 Verifier.app/Contents/MacOS/dcpomatic2_verify_cli");
    p.exists().then_some(p)
}

/// The timeline as a SMPTE DCP of 2K flat, with its sound in L and R of 5.1 and its subtitles: the folder holds
/// what its documents say, the pictures are X'Y'Z' (the colour space "dcdm"), the sound clicks where the seconds begin, libdcp's verifier
/// finds no error.
#[test]
fn a_timeline_becomes_a_dcp() {
    let k = kit("b_dcp_smpte", "24");
    let path = k.dir.join("Pounce_TST.dcp");
    let font = Path::new(FONT).is_file();
    let mut settings = json!({"package": "dcp", "dcp_format": "2k_flat", "content_kind": "test", "rate": "24", "audio": "pcm24", "sample_rate": 48000, "reel_minutes": 0});
    if font {
        settings["embed_subtitles"] = json!(true);
        settings["subtitle_font"] = json!(FONT);
    }
    let r = render(&k, &path, settings);
    assert_eq!(r["state"], "done", "{r}");
    assert!(path.is_dir(), "a folder");
    let found = pn_dcp::check::package(&path, false);
    assert!(found.is_empty(), "{found:#?}");
    let reels = pn_dcp::dcp::read(&path).unwrap();
    assert_eq!(reels.iter().map(|r| r.duration).sum::<i64>(), 72);
    let names: Vec<String> = std::fs::read_dir(&path).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let pictures = names.iter().find(|n| n.starts_with("j2c_")).unwrap();
    // X'Y'Z' of 12 bits in an RGBA descriptor (D8h, D9h, DAh) of the 2K profile, every frame a codestream of Rsiz 3
    let c = pn_demux::open(&path.join(pictures)).unwrap();
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
    assert_eq!((t.codec.as_str(), t.samples.len()), ("jpeg2000", 72));
    let cs = c.read_sample(t, &t.samples[40]).unwrap();
    let info = pn_j2k::info(&cs).unwrap();
    assert!(info.profile().contains("Cinema 2K"), "{}", info.profile());
    let b = std::fs::read(path.join(pictures)).unwrap();
    assert!(b.windows(6).any(|w| w == [0xd8, 12, 0xd9, 12, 0xda, 12]), "the layout of X'Y'Z'");
    // the sound: 6 channels of 48 kHz; L clicks at every second, R the other way, the rest silent
    let s = names.iter().find(|n| n.starts_with("pcm_")).unwrap();
    let c = pn_demux::open(&path.join(s)).unwrap();
    let t = c.nth(pn_demux::Kind::Audio, 0).unwrap();
    let au = t.audio.as_ref().unwrap();
    assert_eq!((au.channels, au.sample_rate), (6, 48000.0));
    let mut pcm = vec![];
    for x in t.samples.iter() {
        pcm.extend(c.read_sample(t, x).unwrap());
    }
    let at =
        |i: usize, ch: usize| i32::from_le_bytes([0, pcm[(i * 6 + ch) * 3], pcm[(i * 6 + ch) * 3 + 1], pcm[(i * 6 + ch) * 3 + 2]]) >> 8;
    for second in 0..3 {
        let i = second * 48000 + 10;
        assert!(at(i, 0) > 100_000 && at(i, 1) < -100_000, "second {second}: {} {}", at(i, 0), at(i, 1));
        assert!((2..6).all(|ch| at(i, ch) == 0), "second {second}: C, LFE, Ls, Rs silent");
        assert!(at(i + 24000, 0).abs() < 1000, "between the clicks");
    }
    if font {
        assert!(names.iter().any(|n| n.starts_with("sub_")), "subtitles: {names:?}");
    }
    match verifier() {
        None => eprintln!("SKIPPED: libdcp's verifier is not set up (target/scratch/dcp/dl)"),
        Some(v) => {
            let out = std::process::Command::new(v).arg("-q").arg(&path).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
            assert!(!text.lines().any(|l| l.contains("Error:") || l.contains("Bv2.1 error")), "libdcp's verifier:\n{text}");
        }
    }
}

/// Reels of the minutes asked for; Interop; what cannot be is said with words before anything is rendered.
#[test]
fn reels_interop_and_refusals() {
    let k = kit("b_dcp_more", "24");
    let path = k.dir.join("Interop.dcp");
    // (a reel of a tenth of a minute is not a choice: reels of 0 to 60 whole minutes; one reel here)
    let r = render(
        &k,
        &path,
        json!({"package": "dcp", "dcp_standard": "interop", "dcp_format": "2k_scope", "rate": "24", "audio": "pcm24", "sample_rate": 48000}),
    );
    assert_eq!(r["state"], "done", "{r}");
    assert!(path.join("ASSETMAP").is_file() && path.join("VOLINDEX").is_file(), "the names of Interop");
    assert!(pn_dcp::check::package(&path, false).is_empty());
    let no = |settings: Value, words: &str| {
        let e = k.no("render", json!({"op": "add", "path": k.dir.join("refused.dcp"), "settings": settings}));
        assert!(e.to_string().contains(words), "{words}: {e}");
    };
    no(json!({"package": "dcp", "rate": "23.976", "sample_rate": 48000}), "60 frames a second, not 23.976");
    no(json!({"package": "dcp", "rate": "24", "sample_rate": 44100}), "48 kHz");
    no(json!({"package": "dcp", "dcp_format": "4k_full", "rate": "48", "sample_rate": 48000}), "4K plays 24, 25 or 30");
    no(json!({"package": "dcp", "rate": "24", "sample_rate": 48000, "embed_subtitles": true, "subtitle_font": k.dir.join("none.ttf")}), "no subtitle font at");
    no(json!({"package": "dcp", "rate": "24", "sample_rate": 48000, "base_package": k.dir.join("nothing")}), "the package to supplement");
}

/// The colours of the pictures are those of DCDM X'Y'Z' (ST 428-1) as the renderer makes them: a frame of the DCP, decoded, against a still of
/// the same timeline in the colour space "dcdm" (TIFF of 16 bits), within 3 codes of 12 bits on a solid colour and on bars.
#[test]
fn the_colours_are_those_of_dcdm() {
    let k = empty("b_dcp_colours");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "24", "size": [1920, 1080]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "24", "size": [1920, 1080]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "12f", "params": {"color": [0.1, 0.25, 0.35, 1.0]}}, "mode": "append"}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "12f"}, "mode": "append"}));
    let dcp = k.dir.join("Colours.dcp");
    let r = render(&k, &dcp, json!({"package": "dcp", "dcp_format": "2k_full", "rate": "24", "audio": "none", "sample_rate": 48000}));
    assert_eq!(r["state"], "done", "{r}");
    let names: Vec<String> = std::fs::read_dir(&dcp).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let c = pn_demux::open(&dcp.join(names.iter().find(|n| n.starts_with("j2c_")).unwrap())).unwrap();
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
    for (frame, at, to) in [(4usize, "4f", "5f"), (18, "18f", "19f")] {
        let tif = k.dir.join(format!("still-{frame}.tif"));
        let o = k.ok("render", json!({"op": "add", "path": tif, "from": at, "to": to, "settings": {"kind": "still", "image_format": "tiff16", "color_space": "dcdm", "width": 2048, "height": 1080}}));
        let mut s = Value::Null;
        for _ in 0..40 {
            s = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 15}));
            if ["done", "failed", "cancelled"].iter().any(|x| s["state"] == *x) {
                break;
            }
        }
        assert_eq!(s["state"], "done", "{s}");
        let still = pn_media::load_image(&tif).unwrap();
        let img = pn_j2k::decode(&c.read_sample(t, &t.samples[frame]).unwrap(), &pn_j2k::Options::default()).unwrap();
        assert_eq!((img.width, img.height, img.components.len(), img.components[0].bits), (2048, 1080, 3, 12));
        let mut far = 0;
        for y in [100usize, 540, 900] {
            for x in (64..2048 - 64).step_by(97) {
                for ch in 0..3 {
                    let want = (still.px[y * still.w as usize + x][ch] * 4095.0).round() as i32;
                    let got = img.components[ch].data[y * 2048 + x];
                    far = far.max((got - want).abs());
                }
            }
        }
        eprintln!("frame {frame}: at most {far} codes of 12 bits from the still");
        assert!(far <= 3, "frame {frame}: {far} codes of 12 bits from the still of DCDM");
    }
}

/// A supplemental package through the command: a DCP, then one that names it under base_package: its CPL plays the pictures of the first
/// (by their ids) with sound and subtitles of its own, its reels are those of the first, it holds no pictures, and nothing in either is
/// encrypted (no KeyId, no essence container of encrypted triplets).
#[test]
fn a_supplemental_package_through_the_command() {
    let k = kit("b_dcp_vf", "24");
    let ov = k.dir.join("OV.dcp");
    let r = render(&k, &ov, json!({"package": "dcp", "rate": "24", "audio": "pcm24", "sample_rate": 48000}));
    assert_eq!(r["state"], "done", "{r}");
    let vf = k.dir.join("VF.dcp");
    // (pictures that are drawn for a file: `export.append` counts them)
    let drawn = || pn_base::perf::stat("export.append").snapshot().count;
    assert!(drawn() >= 72, "{}", drawn());
    let alone = DRAWING.write().unwrap_or_else(|e| e.into_inner());
    let before = drawn();
    let mut settings = json!({"package": "dcp", "rate": "24", "audio": "pcm24", "sample_rate": 48000, "base_package": ov});
    if Path::new(FONT).is_file() {
        settings["embed_subtitles"] = json!(true);
        settings["subtitle_font"] = json!(FONT);
    }
    let r = render_alone(&k, &vf, settings);
    assert_eq!(r["state"], "done", "{r}");
    assert_eq!(drawn(), before, "no picture is made: it plays those of its base");
    drop(alone);
    let names: Vec<String> = std::fs::read_dir(&vf).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(!names.iter().any(|n| n.starts_with("j2c_")), "no pictures of its own: {names:?}");
    assert!(names.iter().any(|n| n.starts_with("pcm_")), "sound of its own");
    let (base, own) = (pn_dcp::dcp::read(&ov).unwrap(), pn_dcp::dcp::read(&vf).unwrap());
    assert_eq!(
        base.iter().map(|r| (r.duration, r.picture.0)).collect::<Vec<_>>(),
        own.iter().map(|r| (r.duration, r.picture.0)).collect::<Vec<_>>()
    );
    assert!(pn_dcp::check::package(&vf, true).is_empty(), "{:?}", pn_dcp::check::package(&vf, true));
    // a part of the timeline is not the length of its base: said, nothing is left behind
    let short = k.dir.join("Short.dcp");
    let j = k.ok("render", json!({"op": "add", "path": short, "from": "0f", "to": "10f", "settings": {"package": "dcp", "rate": "24", "audio": "pcm24", "sample_rate": 48000, "base_package": ov}}));
    let mut r = Value::Null;
    for _ in 0..40 {
        r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 15}));
        if ["done", "failed", "cancelled"].iter().any(|s| r["state"] == *s) {
            break;
        }
    }
    assert_eq!(r["state"], "failed", "{r}");
    assert!(r.to_string().contains("as long as its base"), "{r}");
    for d in [&ov, &vf] {
        for n in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            let b = std::fs::read(&n).unwrap();
            assert!(!b.windows(5).any(|w| w == b"KeyId"), "{}: a key", n.display());
            let encrypted = [6u8, 0x0e, 0x2b, 0x34, 4, 1, 1, 7, 0x0d, 1, 3, 1, 2, 0x0b, 1, 0];
            assert!(!b.windows(16).any(|w| w == encrypted), "{}: encrypted essence", n.display());
        }
    }
}

/// A render that is cancelled leaves nothing: the folder of the package goes with what was in it.
#[test]
fn a_cancelled_dcp_leaves_nothing() {
    let k = kit("b_dcp_cancel", "24");
    let path = k.dir.join("Cancelled.dcp");
    let _g = DRAWING.read().unwrap_or_else(|e| e.into_inner());
    let j = k.ok("render", json!({"op": "add", "path": path, "settings": {"package": "dcp", "dcp_format": "4k_full", "rate": "24", "audio": "pcm24", "sample_rate": 48000}}));
    // (until there are files in it: at most a minute)
    let begun = std::time::Instant::now();
    while !std::fs::read_dir(&path).is_ok_and(|mut d| d.next().is_some()) {
        assert!(begun.elapsed().as_secs() < 60, "the render began");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    k.ok("render", json!({"op": "cancel", "job": j["job"]}));
    let mut r = Value::Null;
    for _ in 0..8 {
        r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 15}));
        if ["done", "failed", "cancelled"].iter().any(|s| r["state"] == *s) {
            break;
        }
    }
    assert_eq!(r["state"], "cancelled", "{r}");
    assert!(!path.exists(), "nothing is left");
}

fn named(dir: &Path, begins: &str) -> PathBuf {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    v.retain(|p| p.file_name().unwrap().to_string_lossy().starts_with(begins));
    assert_eq!(v.len(), 1, "{begins}");
    v.remove(0)
}
fn whole(dir: &Path, others: &[PathBuf]) {
    assert_eq!(pn_dcp::check::package(dir, !others.is_empty()), Vec::<String>::new());
    assert_eq!(pn_dcp::imf_check::compositions(dir, others), Vec::<String>::new());
}
/// out-imf through the command: `settings.package=imf` with the codec JPEG 2000 writes a master of Application #2E (a folder `.imf`): R'G'B' of
/// 12 bits without loss, whose codes are those of a still of the same output within one of 12 bits; the sound clicks where the seconds begin;
/// the subtitles are there; a supplemental package in another language plays the pictures of the first.
#[test]
fn a_timeline_becomes_an_imf_master() {
    let k = kit("b_imf", "23.976");
    let path = k.dir.join("Master.imf");
    let set = json!({"package": "imf", "codec": "jpeg2000", "bitrate_mbps": 0, "content_kind": "trailer", "audio": "pcm24", "sample_rate": 48000, "embed_subtitles": true});
    let r = render(&k, &path, set.clone());
    assert_eq!(r["state"], "done", "{r}");
    whole(&path, &[]);
    let cpl = std::fs::read_to_string(named(&path, "CPL_")).unwrap();
    for want in
        ["<ContentTitle>Master</ContentTitle>", "<ContentKind>trailer</ContentKind>", "<EditRate>24000 1001</EditRate>", "ns/2067-21/5ED"]
    {
        assert!(cpl.contains(want), "{want}");
    }
    let d = pn_dcp::regxml::Descriptor::of(&named(&path, "video_")).unwrap();
    assert_eq!((d.kind(), d.number("StoredWidth"), d.number("ComponentMaxRef"), d.length), ("RGBADescriptor", Some(1920), Some(4095), 72));
    // (2K, reversible, main level 4: 1920 × 1080 × 3 × 23.976 samples, 157 million with five percent more: level 3)
    assert_eq!(d.text("PictureCompression").as_deref(), Some("urn:smpte:ul:060e2b34.0401010d.04010202.03010506"));
    let c = pn_demux::open(&named(&path, "video_")).unwrap();
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
    let img = pn_j2k::decode(&c.read_sample(t, &t.samples[40]).unwrap(), &pn_j2k::Options::default()).unwrap();
    let tif = k.dir.join("still.tif");
    let s = render_part(&k, &tif, "40f", "41f", json!({"kind": "still", "image_format": "tiff16"}));
    assert_eq!(s["state"], "done", "{s}");
    let still = pn_media::load_image(&tif).unwrap();
    let mut far = 0;
    for y in [100usize, 540, 900] {
        for x in (0..1920).step_by(31) {
            for ch in 0..3 {
                let want = (still.px[y * still.w as usize + x][ch] * 4095.0).round() as i32;
                far = far.max((img.components[ch].data[y * 1920 + x] - want).abs());
            }
        }
    }
    eprintln!("at most {far} codes of 12 bits from the still");
    assert!(far <= 1, "{far} codes of 12 bits from the still");
    let wav = std::fs::read(named(&path, "audio_")).unwrap();
    assert!(wav.len() > 3 * 48000 * 6, "the sound is there");
    named(&path, "text_");
    let french = k.dir.join("French.imf");
    let mut more = set;
    more["base_package"] = json!(path);
    more["audio_languages"] = json!("fr");
    let r = render(&k, &french, more);
    assert_eq!(r["state"], "done", "{r}");
    whole(&french, &[path.clone()]);
    assert!(
        !std::fs::read_dir(&french).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("video_")),
        "no pictures of its own"
    );
    assert!(std::fs::read_to_string(named(&french, "CPL_")).unwrap().contains("<Language>fr</Language>"));
}
fn render_part(k: &Kit, path: &Path, from: &str, to: &str, settings: Value) -> Value {
    let _g = DRAWING.read().unwrap_or_else(|e| e.into_inner());
    let j = k.ok("render", json!({"op": "add", "path": path, "from": from, "to": to, "settings": settings}));
    let mut r = Value::Null;
    for _ in 0..40 {
        r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 15}));
        if ["done", "failed", "cancelled"].iter().any(|s| r["state"] == *s) {
            break;
        }
    }
    r
}
/// What a master cannot be is said before anything is rendered.
#[test]
fn an_imf_master_says_what_it_cannot_be() {
    let k = kit("b_imf_no", "24");
    let no = |settings: Value, words: &str| {
        let e = k.no("render", json!({"op": "add", "path": k.dir.join("refused.imf"), "settings": settings}));
        assert!(e.to_string().contains(words), "{words}: {e}");
    };
    no(json!({"package": "imf", "codec": "hevc"}), "JPEG 2000 or ProRes");
    no(json!({"package": "imf", "codec": "prores422_proxy", "sample_rate": 48000}), "JPEG 2000 or ProRes");
    no(json!({"package": "imf", "codec": "jpeg2000", "rate": "48", "sample_rate": 48000}), "not 48.000");
    no(json!({"package": "imf", "codec": "jpeg2000", "sample_rate": 44100}), "not 44100 Hz");
    no(json!({"package": "imf", "codec": "prores422_hq", "full_range": true, "sample_rate": 48000}), "video range");
    no(json!({"package": "imf", "codec": "jpeg2000", "sample_rate": 48000, "passthrough": true}), "Copy what is untouched");
    no(
        json!({"package": "imf", "codec": "jpeg2000", "sample_rate": 48000, "base_package": k.dir.join("nothing")}),
        "the package to supplement",
    );
}
/// A master of ProRes: the frames are coded by the encoder of this Mac (VideoToolbox), so this runs through `tools/qa/encoder.py`.
#[test]
#[ignore = "encodes; tools/qa/encoder.py runs it"]
fn a_timeline_becomes_an_imf_master_of_prores() {
    let k = kit("b_imf_prores", "24");
    let path = k.dir.join("ProRes.imf");
    let r = render(&k, &path, json!({"package": "imf", "codec": "prores422_hq", "audio": "pcm24", "sample_rate": 48000}));
    assert_eq!(r["state"], "done", "{r}");
    whole(&path, &[]);
    let d = pn_dcp::regxml::Descriptor::of(&named(&path, "video_")).unwrap();
    assert_eq!((d.kind(), d.number("ComponentDepth"), d.length), ("CDCIDescriptor", Some(10), 72));
    assert_eq!(d.text("PictureCompression").as_deref(), Some("urn:smpte:ul:060e2b34.0401010d.04010202.03060400"));
    assert!(
        !std::fs::read_dir(&path).unwrap().flatten().any(|e| e.path().extension().is_some_and(|x| x == "mov")),
        "the movie on the way is gone"
    );
}
/// A master of PQ: the labels of BT.2100 (COLOR.7), the codes of a still of the same output within one of 12 bits (by the matrix of BT.2020);
/// `render op=validate` looks at the folder, and finds what was changed.
#[test]
fn an_imf_master_of_pq_is_validated() {
    let k = empty("b_imf_pq");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "24", "size": [640, 360]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "24", "size": [640, 360]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "12f"}, "mode": "append"}));
    let path = k.dir.join("Pq.imf");
    let set = json!({"package": "imf", "codec": "jpeg2000", "color_space": "pq", "audio": "none", "sample_rate": 48000});
    let r = render(&k, &path, set.clone());
    assert_eq!(r["state"], "done", "{r}");
    let video = named(&path, "video_");
    let d = pn_dcp::regxml::Descriptor::of(&video).unwrap();
    for (e, l) in [("TransferCharacteristic", "0401010d.04010101.010a0000"), ("ColorPrimaries", "0401010d.04010101.03040000")] {
        assert_eq!(d.text(e), Some(format!("urn:smpte:ul:060e2b34.{l}")), "{e}");
    }
    let c = pn_demux::open(&video).unwrap();
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
    let img = pn_j2k::decode(&c.read_sample(t, &t.samples[5]).unwrap(), &pn_j2k::Options::default()).unwrap();
    let tif = k.dir.join("still.tif");
    let s = render_part(&k, &tif, "5f", "6f", json!({"kind": "still", "image_format": "tiff16", "color_space": "pq"}));
    assert_eq!(s["state"], "done", "{s}");
    let still = pn_media::load_image(&tif).unwrap();
    let mut far = 0;
    for y in [50usize, 200, 340] {
        for x in (16..640 - 16).step_by(23) {
            for ch in 0..3 {
                let want = (still.px[y * still.w as usize + x][ch] * 4095.0).round() as i32;
                far = far.max((img.components[ch].data[y * 640 + x] - want).abs());
            }
        }
    }
    assert!(far <= 1, "{far} codes of 12 bits from the still");
    let v = k.ok("render", json!({"op": "validate", "path": path}));
    assert_eq!((&v["ok"], &v["package"], v["findings"].as_array().map(Vec::len)), (&json!(true), &json!("imf"), Some(0)), "{v}");
    let mut b = std::fs::read(&video).unwrap();
    let n = b.len() / 2;
    b[n] ^= 1;
    std::fs::write(&video, b).unwrap();
    let v = k.ok("render", json!({"op": "validate", "path": path}));
    assert_eq!(v["ok"], false, "{v}");
    assert!(v["findings"].to_string().contains("SHA-1"), "{v}");
}

/// Sound of packages has the channels of the timeline's main output: 5.1 and 7.1 as they are mixed, each channel in its place (the rear surrounds of a
/// cinema's 7.1 are channels 11 and 12 of its file), stereo in L and R of a cinema's 5.1 and as Standard Stereo in a master. A job that asks for
/// stereo gets the stereo that is made of it.
#[test]
fn the_sound_is_that_of_the_main_output() {
    for (format, channels, cinema, master) in
        [("5.1", 6u16, vec![0usize, 1, 2, 3, 4, 5], "sg51"), ("7.1", 8, vec![0, 1, 2, 3, 4, 5, 10, 11], "sg71"), ("stereo", 2, vec![0, 1], "sgST")]
    {
        let k = empty(&format!("b_dcp_bed_{channels}"));
        k.ok("project", json!({"op": "new", "name": "P", "rate": "24", "size": [1920, 1080]}));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "24", "size": [1920, 1080], "audio_tracks": 1}));
        k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "24f"}, "mode": "append"}));
        let wav = if channels > 2 { steps(&k.dir.join("s.wav"), 1, channels) } else { wav(&k.dir.join("s.wav"), 1) };
        let m = k.ok("media_import", json!({"paths": [wav]}));
        let id = m["imported"][0]["id"].as_str().unwrap().to_string();
        k.ok("track", json!({"op": "set", "track": "master", "values": {"format": format}}));
        if channels > 2 {
            k.ok("track", json!({"op": "set", "track": "A1", "values": {"format": format}}));
        }
        k.ok("place", json!({"source": {"media": id, "in": 0, "out": 1}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
        // (the presets say the same: `audio_channels` timeline)
        let set = json!({"package": "dcp", "dcp_format": "2k_flat", "content_kind": "test", "rate": "24", "audio": "pcm24", "audio_channels": "timeline", "sample_rate": 48000});
        let dcp = k.dir.join("Bed.dcp");
        let r = render(&k, &dcp, set.clone());
        assert_eq!(r["state"], "done", "{format}: {r}");
        let s = samples(&named(&dcp, "pcm_"));
        assert_eq!(s.len(), if channels == 8 { 12 } else { 6 }, "{format}: channels of the file");
        let high = |c: &[i32]| c[4800..40000].iter().map(|x| x.abs()).max().unwrap();
        if channels > 2 {
            for (c, at) in cinema.iter().enumerate() {
                let want = (c as i32 + 1) * 1000 * 256;
                assert!((high(&s[*at]) - want).abs() < want / 50, "{format}: channel {} of the file: {} for {want}", at + 1, high(&s[*at]));
            }
        }
        for c in (0..s.len()).filter(|c| !cinema.contains(c)) {
            assert_eq!(high(&s[c]), 0, "{format}: channel {} is silent", c + 1);
        }
        assert!(pn_dcp::check::package(&dcp, false).is_empty());
        let imf = k.dir.join("Bed.imf");
        let mut more = json!({"package": "imf", "codec": "jpeg2000", "bitrate_mbps": 20, "audio": "pcm24", "audio_channels": "timeline", "sample_rate": 48000});
        let r = render(&k, &imf, more.clone());
        assert_eq!(r["state"], "done", "{format}: {r}");
        whole(&imf, &[]);
        let cpl = std::fs::read_to_string(named(&imf, "CPL_")).unwrap();
        assert!(cpl.contains(&format!(">{master}<")), "{format}: the soundfield");
        let d = pn_dcp::regxml::Descriptor::of(&named(&imf, "audio_")).unwrap();
        assert_eq!(d.number("ChannelCount"), Some(channels as u64), "{format}");
        if channels == 6 {
            // what is asked for is made: the stereo of 5.1
            more["audio_channels"] = json!(2);
            let imf = k.dir.join("Stereo.imf");
            let r = render(&k, &imf, more);
            assert_eq!(r["state"], "done", "{r}");
            assert!(std::fs::read_to_string(named(&imf, "CPL_")).unwrap().contains(">sgST<"));
            // a movie has no place for it, and the words say what has
            let e = k.no("render", json!({"op": "add", "path": k.dir.join("m.mov"), "settings": {"codec": "prores422", "audio": "pcm24", "audio_channels": "timeline"}}));
            assert!(e.contains("a DCP or an IMF master"), "{e}");
        }
        if let (Some(v), true) = (verifier(), channels > 2) {
            let out = std::process::Command::new(v).arg("-q").arg(&dcp).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
            assert!(!text.lines().any(|l| l.contains("Error:") || l.contains("Bv2.1 error")), "libdcp's verifier:\n{text}");
        }
    }
}
/// A timeline of 23.976 delivered at 24, every frame once: the DCP has the frames of the timeline, the sound is 1001/1000 faster (a click of second n is
/// n / 1.001 seconds from the beginning), the subtitles stay on their frames; the job says it. Without the choice the check offers it, and what a DCP says
/// of 23.976 names it.
#[test]
fn a_timeline_of_23_976_plays_at_24() {
    let k = kit("b_dcp_pace", "23.976");
    let set = |change: &str| json!({"package": "dcp", "rate": "24", "rate_change": change, "audio": "pcm24", "sample_rate": 48000, "embed_subtitles": true, "dcp_format": "2k_full"});
    k.ok("marker", json!({"op": "add", "at": 1.5, "name": "FFEC"}));
    let path = k.dir.join("Pace.dcp");
    let r = render(&k, &path, set("frames"));
    assert_eq!(r["state"], "done", "{r}");
    assert!(r.to_string().contains("every frame once, the sound resampled by 1001/1000"), "the job says it: {r}");
    let frames = pn_base::FrameRate::new(24000, 1001).to_frame(pn_base::Time::from_secs(3.0) - pn_base::Time(1)) + 1;
    assert_eq!(pn_dcp::dcp::read(&path).unwrap().iter().map(|r| r.duration).sum::<i64>(), frames, "the frames of the timeline");
    let cpl = std::fs::read_to_string(named(&path, "cpl_")).unwrap().replace([' ', '\n'], "");
    assert!(cpl.contains("<Label>FFEC</Label><Offset>36</Offset>"), "a marker on its frame: {cpl}");
    let s = samples(&named(&path, "pcm_"));
    assert_eq!(s[0].len() as i64, frames * 2000);
    // a click is a millisecond: where each begins
    for second in 1..3usize {
        let at = (second as f64 * 48000.0 / 1.001).round() as usize;
        let first = (at - 60..at + 60).find(|i| s[0][*i] > 2_000_000).unwrap();
        assert!(first.abs_diff(at) <= 1, "the click of second {second}: sample {first}, not {at}");
    }
    let xml = pn_dcp::track::text_of(&named(&path, "sub_")).unwrap();
    let on = |t: f64| pn_base::FrameRate::new(24000, 1001).to_frame_round(pn_base::Time::from_secs(t));
    let tc = |f: i64| format!("00:00:{:02}:{:02}", f / 24, f % 24);
    let p = k.p();
    let (a, b) = (p.active().unwrap().subs[0].clips[1].start.secs(), p.active().unwrap().subs[0].clips[1].end().secs());
    assert!(xml.contains(&format!("TimeIn=\"{}\" TimeOut=\"{}\"", tc(on(a)), tc(on(b)))), "{xml}");
    // as long as the timeline (and one of a thousand frames twice): the check says so, and offers the other
    let check = |change: &str| {
        let j = k.ok("render", json!({"op": "add", "start": false, "path": k.dir.join(format!("{change}.dcp")), "settings": set(change)}));
        assert_eq!((&j["delivery"]["package"], &j["delivery"]["codec"], &j["delivery"]["audio"]), (&json!("dcp"), &json!("jpeg2000"), &json!("pcm24")), "{j}");
        k.ok("render", json!({"op": "check", "job": j["job"]})).to_string()
    };
    let o = check("time");
    assert!(o.contains("rate_change: frames"), "{o}");
    let o = check("frames");
    assert!(o.contains("1001/1000"), "{o}");
    let no = |settings: Value, words: &str| {
        let e = k.no("render", json!({"op": "add", "path": k.dir.join("refused.dcp"), "settings": settings}));
        assert!(e.contains(words), "{words}: {e}");
    };
    no(json!({"package": "dcp", "sample_rate": 48000}), "at 24 rate_change=frames shows every frame once");
    no(json!({"package": "dcp", "rate": "25", "rate_change": "frames", "sample_rate": 48000}), "0.1 % apart");
}
/// Subtitles keep the look that they have on the timeline: their size in the picture, colour, slant, place and border, and their font, which goes into a
/// cinema's package; what such a package cannot say is told.
#[test]
fn subtitles_keep_their_look() {
    let k = kit("b_dcp_look", "24");
    k.ok("subtitle", json!({"op": "style", "values": {"font": "STIX Two Text", "size": 54, "color": [1.0, 0.8, 0.0, 1.0], "italic": true, "stroke_width": 0, "shadow": true, "shadow_offset": [0, 5.4], "shadow_color": [0, 0, 0, 1], "glow": true}}));
    let p = k.p();
    let second = p.active().unwrap().subs[0].clips[1].id;
    k.ok("subtitle", json!({"op": "clip_style", "clips": [format!("clip:{second}")], "values": {"valign": "top", "position": [0.1, 0.1], "align": "left", "italic": false}}));
    let path = k.dir.join("Look.dcp");
    let r = render(&k, &path, json!({"package": "dcp", "dcp_format": "2k_flat", "content_kind": "test", "rate": "24", "audio": "pcm24", "sample_rate": 48000, "embed_subtitles": true}));
    assert_eq!(r["state"], "done", "{r}");
    assert!(r.to_string().contains("left out: the glow"), "what is not said is told: {r}");
    let file = named(&path, "sub_");
    let xml = pn_dcp::track::text_of(&file).unwrap();
    // 54 of 1080 lines are 39.6 points of a picture of 792
    for want in ["Size=\"40\"", "Color=\"FFFFCC00\"", "Italic=\"yes\"", "Effect=\"shadow\" EffectColor=\"FF000000\" EffectSize=\"0.100\"", "Halign=\"center\" Hposition=\"0\""] {
        assert!(xml.contains(want), "{want}: {xml}");
    }
    let texts: Vec<&str> = xml.lines().filter(|l| l.contains("<Text")).collect();
    assert!(texts[0].contains("Valign=\"bottom\"") && texts[0].contains(">A first subtitle<"), "{xml}");
    // (a timeline of 1920 in a picture of 1998: 39 columns at each side)
    let at = |t: &str, a: &str| t.split(&format!("{a}=\"")).nth(1).unwrap().split('"').next().unwrap().parse::<f64>().unwrap();
    assert!(texts[1].contains("Valign=\"top\"") && texts[1].contains("Halign=\"left\""), "{xml}");
    assert!((at(texts[1], "Hposition") - 100.0 * (0.1 * 1920.0 + 39.0) / 1998.0).abs() < 0.3, "{xml}");
    let (a, b) = (at(texts[1], "Vposition"), at(texts[2], "Vposition"));
    assert!((12.0..16.0).contains(&a) && (5.0..7.0).contains(&(b - a)), "the baselines of two lines under each other: {a} {b}");
    // and are not in the pictures too: a frame under the first subtitle is that of a moment without one (the ramp stands still)
    let c = pn_demux::open(&named(&path, "j2c_")).unwrap();
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
    let luma = |n: usize| pn_j2k::decode(&c.read_sample(t, &t.samples[n]).unwrap(), &pn_j2k::Options::default()).unwrap().components[1].data.clone();
    let (under, without) = (luma(20), luma(4));
    let far = under.iter().zip(&without).map(|(a, b)| (a - b).abs()).max().unwrap();
    assert!(far < 60, "burnt in as well: {far} codes of 12 bits");
    // its font is in the file: that of the timeline
    let b = std::fs::read(&file).unwrap();
    let name: Vec<u8> = "STIX Two Text".encode_utf16().flat_map(u16::to_be_bytes).collect();
    assert!(b.windows(name.len()).any(|w| w == name), "the font");
    match verifier() {
        None => eprintln!("SKIPPED: libdcp's verifier is not set up"),
        Some(v) => {
            let out = std::process::Command::new(v).arg("-q").arg(&path).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
            assert!(!text.lines().any(|l| l.contains("Error:") || l.contains("Bv2.1 error")), "libdcp's verifier:\n{text}");
        }
    }
    // a master says it in IMSC 1.1
    let imf = k.dir.join("Look.imf");
    let r = render(&k, &imf, json!({"package": "imf", "codec": "jpeg2000", "bitrate_mbps": 20, "audio": "none", "sample_rate": 48000, "embed_subtitles": true}));
    assert_eq!(r["state"], "done", "{r}");
    let xml = pn_dcp::track::text_of(&named(&imf, "text_")).unwrap();
    for want in ["&apos;STIX Two Text&apos;, proportionalSansSerif", "tts:fontSize=\"120%\"", "tts:color=\"#ffcc00ff\"", "tts:fontStyle=\"italic\"", "tts:textShadow=\"0% 10%", "tts:displayAlign=\"before\" tts:textAlign=\"left\""] {
        assert!(xml.contains(want), "{want}: {xml}");
    }
    // letters that the font has not, and a font that may not be embedded: another one, and it is said
    k.ok("subtitle", json!({"op": "add", "text": "字幕", "at": 2.8, "dur": 0.2}));
    let path = k.dir.join("Han.dcp");
    let r = render(&k, &path, json!({"package": "dcp", "dcp_format": "2k_full", "rate": "24", "audio": "none", "sample_rate": 48000, "embed_subtitles": true}));
    assert_eq!(r["state"], "done", "{r}");
    assert!(r.to_string().contains("STIX Two Text has no"), "{r}");
    let r = render(&k, &k.dir.join("No.dcp"), json!({"package": "dcp", "rate": "24", "audio": "none", "sample_rate": 48000, "embed_subtitles": true, "subtitle_font": FONT}));
    assert!(r["state"] == "failed" && r.to_string().contains("choose one that has every letter"), "{r}");
}
/// An interoperable master of ProRes: 48 frames of 1920 × 1080 that ffmpeg's own coder made (on the processor), the first and the last one black, sound of
/// 5.1 (`steps`), French subtitles. The frames as they are coded.
fn prores_master(dir: &Path, range: std::ops::Range<usize>) -> Option<Vec<Vec<u8>>> {
    use pn_dcp::imf::{Coding, Colour, Package, Settings};
    let mov = fixture(
        "master_prores_hq.mov",
        &["-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=24:d=2,drawbox=c=black:t=fill:enable='lt(n,1)+gte(n,47)',setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709", "-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"],
    )?;
    let c = pn_demux::open(&mov).unwrap();
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
    let frames: Vec<Vec<u8>> = t.samples.iter().map(|s| c.read_sample(t, s).unwrap()).collect();
    assert_eq!(frames.len(), 48);
    let frames = frames[range].to_vec();
    let mut p = Package::create(
        dir,
        Settings {
            coding: Coding::ProRes(*b"apch"),
            colour: Colour::Bt709,
            title: "The film".into(),
            kind: "feature".into(),
            rate: (24, 1),
            size: (1920, 1080),
            frames: frames.len() as i64,
            sample_rate: 48000,
            channels: 6,
            language: "fr-FR".into(),
            subtitles: vec![pn_dcp::subtitle::Cue::plain(12, 36, "Bonjour\nà tous")],
            base: None,
            timecode: 24 * 3600,
            seed: [7; 16],
            issued: (2026, 12, 3, 10, 0, 0),
        },
    )
    .unwrap();
    for f in &frames {
        p.picture(f).unwrap();
    }
    // channel c: (c + 1) × 100 000 steps of 24 bits, a square wave
    let pcm: Vec<u8> = (0..frames.len() * 2000).flat_map(|i| (0..6i32).map(move |c| (c + 1) * 100_000 * if i % 48 < 24 { 1 } else { -1 })).flat_map(|v| v.to_le_bytes()[..3].to_vec()).collect();
    p.sound(&pcm).unwrap();
    p.finish().unwrap();
    Some(frames)
}
/// Packages for stores are made of a master: the film has its frames as they are coded, its sound sample by sample (stereo of it beside), its subtitles as
/// iTunes Timed Text; the film package's metadata.xml and the manifest of MMC name every file with its size and MD5, and the ids that the person has from the
/// store. What is not there, or what a store does not take, is said.
#[test]
fn packages_for_stores_are_made_of_the_master() {
    let k = kit("b_store", "24");
    let master = k.dir.join("Master.imf");
    let Some(frames) = prores_master(&master, 0..48) else { return eprintln!("SKIPPED: no ffmpeg") };
    whole(&master, &[]);
    let set = |package: &str| json!({"package": package, "master_package": master, "store_provider": "Example", "store_title": "09736156444"});
    let film5 = k.dir.join("09736156444.itmsp");
    let j = k.ok("render", json!({"op": "add", "start": false, "path": film5, "settings": set("film5")}));
    assert!(j["delivery"]["why"].as_str().unwrap().contains("nothing is rendered"), "{j}");
    k.ok("render", json!({"op": "remove", "job": j["job"]}));
    let r = render(&k, &film5, set("film5"));
    assert_eq!(r["state"], "done", "{r}");
    assert!(!r.to_string().contains("black frame"), "it begins and ends with one: {r}");
    let mut names: Vec<String> = std::fs::read_dir(&film5).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["09736156444-fr-FR.itt", "09736156444-source.mov", "metadata.xml"]);
    let mov = film5.join("09736156444-source.mov");
    let c = pn_demux::open(&mov).unwrap();
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
    let own: Vec<Vec<u8>> = t.samples.iter().map(|s| c.read_sample(t, s).unwrap()).collect();
    assert_eq!(own, frames, "the frames of the master, as they are coded");
    let v = t.video.as_ref().unwrap();
    assert_eq!((&t.fourcc, v.tags.primaries, v.tags.transfer, v.tags.matrix), (b"apch", 1, 1, 1));
    // stereo first (BS.775), then the 5.1 of the master: every sample of it
    let sound = |n: u32| -> Vec<i32> {
        let t = c.nth(pn_demux::Kind::Audio, n).unwrap();
        let b: Vec<u8> = t.samples.iter().flat_map(|s| c.read_sample(t, s).unwrap()).collect();
        b.chunks_exact(3).map(|s| i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8).collect()
    };
    let (two, six) = (sound(0), sound(1));
    assert_eq!((two.len(), six.len()), (96000 * 2, 96000 * 6));
    assert!((0..6 * 96000).all(|i| six[i] == (i as i32 % 6 + 1) * 100_000 * if i / 6 % 48 < 24 { 1 } else { -1 }), "the sound of the master");
    let h = std::f64::consts::FRAC_1_SQRT_2;
    for (s, want) in [(0, 100_000.0 + h * 800_000.0), (1, 200_000.0 + h * 900_000.0)] {
        assert!((two[2 * 480 + s] as f64 - want).abs() < 4.0, "side {s}: {} for {want}", two[2 * 480 + s]);
    }
    let out = std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "a", "-show_entries", "stream=channel_layout", "-of", "csv=p=0"]).arg(&mov).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).split_whitespace().collect::<Vec<_>>(), ["stereo", "5.1(side)"], "what the channels are is in the file");
    let itt = std::fs::read_to_string(film5.join("09736156444-fr-FR.itt")).unwrap();
    for want in ["ttp:timeBase=\"smpte\"", "ttp:frameRate=\"24\"", "begin=\"00:00:00:12\"", "end=\"00:00:01:12\"", "Bonjour", "à tous", "sansSerif"] {
        assert!(itt.contains(want), "{want}: {itt}");
    }
    // the documents say what is there
    let md5 = |p: &Path| String::from_utf8_lossy(&std::process::Command::new("/sbin/md5").arg("-q").arg(p).output().unwrap().stdout).trim().to_string();
    let says = |doc: &str, dir: &Path, files: &[&str]| {
        for f in files {
            let p = dir.join(f);
            for want in [f.to_string(), format!(">{}<", std::fs::metadata(&p).unwrap().len()), md5(&p)] {
                assert!(doc.contains(&want), "{f}: {want}: {doc}");
            }
        }
    };
    let doc = std::fs::read_to_string(film5.join("metadata.xml")).unwrap();
    says(&doc, &film5, &["09736156444-source.mov", "09736156444-fr-FR.itt"]);
    assert!(doc.contains("<provider>Example</provider>") && doc.contains("vendor_id=\"09736156444\"") && doc.contains("<locale name=\"fr-FR\"/>"), "{doc}");
    let mmc = k.dir.join("Film.mmc");
    let r = render(&k, &mmc, set("mmc"));
    assert_eq!(r["state"], "done", "{r}");
    let path = named(&mmc, "09736156444-MMC");
    says(&std::fs::read_to_string(&path).unwrap(), &mmc, &["09736156444-source.mov", "09736156444-fr-FR.itt"]);
    let xsd = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/store/mmc/manifest-v1.5.xsd");
    if xsd.is_file() {
        let out = std::process::Command::new("xmllint").args(["--noout", "--nonet", "--schema"]).arg(&xsd).arg(&path).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    } else {
        eprintln!("SKIPPED: the schema of MovieLabs is not set up (target/scratch/store/mmc)");
    }
    // a master that does not begin and end with a black frame, which the store asks for
    let bright = k.dir.join("Bright.imf");
    prores_master(&bright, 10..20).unwrap();
    let mut s = set("film5");
    (s["master_package"], s["store_title"]) = (json!(bright), json!("2"));
    let r = render(&k, &k.dir.join("2.itmsp"), s);
    assert!(r["state"] == "done" && r.to_string().contains("begins and ends with a black frame, and this master does not"), "{r}");
    let no = |path: &str, change: &[(&str, Value)], words: &str| {
        let mut s = set("film5");
        for (k, v) in change {
            s[k] = v.clone();
        }
        let e = k.no("render", json!({"op": "add", "path": k.dir.join(path), "settings": s}));
        assert!(e.contains(words), "{words}: {e}");
    };
    no("09736156444.itmsp", &[("master_package", json!(""))], "made of an IMF master of ProRes");
    no("09736156444.itmsp", &[("master_package", json!(k.dir.join("nothing")))], "the master:");
    no("09736156444.itmsp", &[("store_provider", json!(""))], "store_provider");
    no("x.itmsp", &[("store_title", json!(""))], "store_title");
    no("Other.itmsp", &[], "called like its film's number");
}
