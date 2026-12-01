//! What an iPhone records, as far as software can make it: HEVC HLG with the box of Dolby Vision 8.4 plays, and ambisonic sound of Apple's codec is read
//! as the scene that it is (fmt-iphone).
mod common;
use common::*;
use pn_media::*;

/// A box put behind those of the first entry of this kind, and the lengths of everything around it.
fn with_box(b: &[u8], entry: &[u8; 4], new: &[u8]) -> Vec<u8> {
    let mut o = vec![];
    let mut at = 0;
    while at + 8 <= b.len() {
        let n = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let n = if n < 8 { b.len() - at } else { n.min(b.len() - at) };
        let (t, body) = (&b[at + 4..at + 8], &b[at + 8..at + n]);
        let body = match t {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => with_box(body, entry, new),
            b"stsd" => [&body[..8], &with_box(&body[8..], entry, new)].concat(),
            t if t == entry => [body, new].concat(),
            _ => body.to_vec(),
        };
        if t == b"mdat" {
            o.extend(&b[at..at + n]);
        } else {
            o.extend((body.len() as u32 + 8).to_be_bytes());
            o.extend(t);
            o.extend(body);
        }
        at += n;
    }
    o
}
#[test]
fn hevc_hlg_plays() {
    let Some(p) = make("sa_hlg2.mov", |o| {
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &format!("{},format=yuv420p10le,setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc", source(640, 360, "30000/1001", 60)), "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=none:keyint=30", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1", "-color_primaries", "bt2020", "-color_trc", "arib-std-b67", "-colorspace", "bt2020nc", "-movflags", "use_metadata_tags", "-metadata", "com.apple.quicktime.make=Apple", "-metadata", "com.apple.quicktime.model=iPhone 16 Pro", o]);
    }) else {
        return;
    };
    // profile 8, compatible with HLG (4)
    let dvvc = [&32u32.to_be_bytes()[..], b"dvvC", &[1, 0, 8 << 1, 6 << 3 | 0b101, 4 << 4], &[0; 19]].concat();
    let f = dir().join("out").join(format!("{}-sa-hlg.mov", std::process::id()));
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, with_box(&std::fs::read(&p).unwrap(), b"hvc1", &dvvc)).unwrap();
    for (f, vision) in [(&p, ""), (&f, "8.4")] {
        let i = probe(f).unwrap();
        assert_eq!((i.color_space.as_str(), i.meta.get("video.dolby_vision").map_or("", |v| v)), ("hlg", vision), "{}", i.color_reason);
        assert_eq!((i.meta["camera.make"].as_str(), i.video[0].bit_depth, i.video[0].tags.transfer), ("Apple", 10, 18));
        let s = open_video(f, 0, OpenOptions::default()).unwrap();
        for n in [0i64, 1, 29, 30, 59] {
            let v = s.get(n).unwrap();
            assert_eq!((number(&v), v.color.matrix, v.color.full_range), (Some(n), 9, false), "Dolby Vision {vision}, picture {n}");
        }
    }
    std::fs::remove_file(&f).unwrap();
}
/// Apple Positional Audio, made by macOS in software: four channels of a scene, read as what they are, in their order.
#[test]
fn ambisonic_sound_of_apple() {
    home();
    let d = dir().join("out").join(format!("{}-sa-apac", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    // a tone that comes from the left: W and Y alike; a deeper one from the front: W and X
    let tone = |i: usize, hz: f32| 0.25 * (i as f32 * hz * std::f32::consts::TAU / 48000.0).sin();
    let px: Vec<u8> = (0..96_000).flat_map(|i| { let (l, f) = (tone(i, 600.0), tone(i, 150.0)); [l + f, l, 0.0, f] }).flat_map(|v| ((v * 32767.0).round() as i16).to_le_bytes()).collect();
    let (wav, m) = (d.join("foa.wav"), d.join("foa.mp4"));
    // (plain, without the words for loudspeakers that a writer of ours puts into it)
    let head = [b"RIFF".as_slice(), &(36 + px.len() as u32).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &4u16.to_le_bytes(), &48000u32.to_le_bytes(), &384_000u32.to_le_bytes(), &8u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &(px.len() as u32).to_le_bytes()].concat();
    std::fs::write(&wav, [head, px].concat()).unwrap();
    run("afconvert", &["-f", "mp4f", "-d", "apac", "-b", "512000", "-l", "HOA_ACN_SN3D", wav.to_str().unwrap(), m.to_str().unwrap()]);
    let i = probe(&m).unwrap();
    assert_eq!((i.audio[0].codec.as_str(), i.audio[0].channels, i.audio[0].layout.as_str(), i.tracks[0].role.as_str()), ("apac", 4, "ambisonic 1", "ambisonic sound"));
    // the same codec for four loudspeakers is no scene
    let quad = d.join("quad.mp4");
    run("afconvert", &["-f", "mp4f", "-d", "apac", "-b", "512000", wav.to_str().unwrap(), quad.to_str().unwrap()]);
    let q = probe(&quad).unwrap();
    assert!(q.audio[0].channels == 4 && !q.audio[0].layout.starts_with("ambisonic") && q.tracks.is_empty(), "{:?} {:?}", q.audio, q.tracks);
    let a = open_audio(&m, 0, 48000).unwrap();
    a.wait_ready(a.frames()).unwrap();
    assert!(a.damage().is_empty(), "{:?}", a.damage());
    assert_eq!((a.channels(), a.frames()), (4, 96_000));
    let mut v = vec![0.0; 96_000 * 4];
    a.read(0, &mut v);
    // what is left of each of the two tones in each channel, in the middle of it
    let level = |c: usize, hz: f32| {
        let part = 24_000..72_000;
        let (s, k) = part.clone().fold((0.0f64, 0.0f64), |(s, k), i| {
            let (x, p) = (v[i * 4 + c] as f64, i as f64 * hz as f64 * std::f64::consts::TAU / 48000.0);
            (s + x * p.sin(), k + x * p.cos())
        });
        (s * s + k * k).sqrt() * 2.0 / part.len() as f64
    };
    for (c, name, left, front) in [(0, "W", 0.25, 0.25), (1, "Y", 0.25, 0.0), (2, "Z", 0.0, 0.0), (3, "X", 0.0, 0.25)] {
        assert!((level(c, 600.0) - left).abs() < 0.02 && (level(c, 150.0) - front).abs() < 0.02, "{name}: {} and {}", level(c, 600.0), level(c, 150.0));
    }
    std::fs::remove_dir_all(&d).unwrap();
}
