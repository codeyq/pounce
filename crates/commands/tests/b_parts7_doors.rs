//! b-parts7: projects of other programs that are folders (xchg-proprietary), sound in DTS in every container that has it (fmt-dts).
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::Path;

fn film(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36]}));
    k
}
/// A tenth of a second of silence.
fn wav(f: &Path) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let data = vec![0u8; 9600];
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    b.extend(48000u32.to_le_bytes());
    b.extend(96000u32.to_le_bytes());
    b.extend(b"\x02\0\x10\0data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    std::fs::write(f, b).unwrap()
}
fn came(o: &Value) -> Vec<String> {
    o["imported"].as_array().into_iter().flatten().map(|m| m["name"].as_str().unwrap_or("").to_string()).collect()
}

// ---- projects of other programs that are folders
/// Every ending of a project that is a folder: refused with what to export there, whatever the way in; nothing of its insides comes.
#[test]
fn every_project_that_is_a_folder_is_answered() {
    let k = film("bp7-folders");
    let lone = k.dir.join("voice.wav");
    wav(&lone);
    for e in pn_engine::natives::FOLDERS {
        let program = pn_engine::natives::native(Path::new(&format!("x.{e}"))).unwrap().program;
        for name in [format!("Trip {e}.{e}"), format!("CAPITALS {e}.{}", e.to_uppercase())] {
            let d = k.dir.join(&name);
            wav(&d.join("2026-01-01/Original Media/a.wav"));
            wav(&d.join("2026-01-01/Render Files/High Quality Media/render 1.wav"));
            let want = format!("{name} is a project that only {program} reads: export ");
            let slash = format!("{}/", d.display());
            for a in [json!({"paths": [d]}), json!({"paths": [slash]}), json!({"paths": [d], "dry_run": true}), json!({"paths": [d], "bins": false}), json!({"watch": d})] {
                let x = k.no("media_import", a.clone());
                assert!(x.contains(&want), "{a}: {x}");
                assert_eq!(pn_commands::errors::told("media_import", &x)["code"], "unsupported", "{a}: {x}");
            }
            assert!(k.p().media.is_empty(), "{name}: {:?}", k.p().media.values().map(|m| &m.name).collect::<Vec<_>>());
            // beside others: those come, and it is said
            let o = k.ok("media_import", json!({"paths": [d, lone]}));
            assert_eq!(came(&o), ["voice.wav"], "{o}");
            assert!(o["failed"].as_array().is_some_and(|f| f.len() == 1 && f[0]["error"].as_str().unwrap().contains(&want)), "{o}");
            k.ok("history", json!({"op": "undo"}));
            // inside of a folder that was brought: left out, and it is said
            let shoot = k.dir.join(format!("Shoot {name} folder"));
            wav(&shoot.join("b.wav"));
            wav(&shoot.join(&name).join("a.wav"));
            let o = k.ok("media_import", json!({"paths": [shoot]}));
            assert_eq!(came(&o), ["b.wav"], "{o}");
            assert!(o["notes"].to_string().contains(&want) && !o["notes"].to_string().contains("named itself is read"), "{o}");
            k.ok("history", json!({"op": "undo"}));
            std::fs::remove_file(shoot.join("b.wav")).unwrap();
            let x = k.no("media_import", json!({"paths": [shoot]}));
            assert!(x.contains(&want), "{x}");
            // what a person names inside of it is a folder as any other
            let o = k.ok("media_import", json!({"paths": [d.join("2026-01-01/Original Media")]}));
            assert_eq!(came(&o), ["a.wav"], "{o}");
            k.ok("history", json!({"op": "undo"}));
        }
    }
    // a folder that only ends like a project that is a file is a folder
    for e in ["fcp", "veg", "prproj", "vf"] {
        let d = k.dir.join(format!("Roll.{e}"));
        wav(&d.join("c.wav"));
        let o = k.ok("media_import", json!({"paths": [d]}));
        assert_eq!(came(&o), ["c.wav"], "{e}: {o}");
        k.ok("history", json!({"op": "undo"}));
    }
}
/// The timeline that was exported there is linked to the library that was brought before.
#[test]
fn a_timeline_of_a_library_comes_back() {
    let k = film("bp7-back");
    let d = k.dir.join("Trip.fcpbundle");
    wav(&d.join("a.wav"));
    k.no("media_import", json!({"paths": [d]}));
    let f = k.dir.join("export.fcpxml");
    std::fs::write(&f, "<fcpxml version='1.10'><resources><format id='r1' frameDuration='1/25s' width='64' height='36'/></resources><library><event><project name='X'><sequence format='r1' duration='1s'><spine><gap offset='0s' duration='1s'/></spine></sequence></project></event></library></fcpxml>").unwrap();
    let o = k.ok("interchange", json!({"op": "import", "path": f}));
    assert_eq!(o["linked"], json!({"project": "Trip.fcpbundle", "program": "Final Cut Pro", "file": "export.fcpxml"}), "{o}");
}

// ---- sound in DTS
/// Whatever the container: the movie comes in, its sound is named as DTS with what to bring instead, and nothing else is heard in its place.
#[test]
fn sound_in_dts_is_said_whatever_it_lies_in() {
    let k = film("bp7-dts");
    let pictures = ["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2"];
    let sound = ["-f", "lavfi", "-i", "sine=440:d=2:r=48000"];
    let six = ["-ac", "6", "-strict", "-2", "-c:a", "dca"];
    let h264 = ["-c:v", "libx264", "-preset", "ultrafast"];
    let mpeg2 = ["-c:v", "mpeg2video"];
    let all: [(&str, Vec<&str>); 7] = [
        ("bp7_dts.ts", [&pictures[..], &sound, &h264, &six].concat()),
        ("bp7_dts_disc.m2ts", [&pictures[..], &sound, &h264, &six, &["-mpegts_m2ts_mode", "1"]].concat()),
        // (a programme of several: the sound of it that is heard, and the one that is not)
        ("bp7_dts_two.ts", [&pictures[..], &sound, &["-map", "0:v", "-map", "1:a", "-map", "1:a"], &h264, &["-c:a:0", "mp2", "-ac", "2", "-strict", "-2", "-c:a:1", "dca"]].concat()),
        ("bp7_dts.avi", [&pictures[..], &sound, &h264, &six].concat()),
        ("bp7_dts.mov", [&pictures[..], &sound, &h264, &six].concat()),
        ("bp7_dts.mpg", [&pictures[..], &sound, &mpeg2, &six, &["-f", "vob"]].concat()),
        ("bp7_dts.mkv", [&pictures[..], &sound, &h264, &six].concat()),
    ];
    for (name, args) in all {
        let Some(f) = fixture(name, &args) else { return };
        let o = k.ok("media_import", json!({"paths": [f]}));
        assert!(o["no_sound_decoder"][0]["why"].as_str().is_some_and(|w| w.contains("sound in DTS, for which there is no decoder: make WAV or FLAC of it")), "{name}: {o}");
        let g = k.ok("media_get", json!({"ids": [o["imported"][0]["id"]], "fields": ["streams"]}));
        let streams: Vec<bool> = g["items"][0]["streams"]["audio"].as_array().unwrap().iter().map(|x| x["codec"] == "dts").collect();
        assert_eq!(streams, if name.contains("two") { vec![false, true] } else { vec![true] }, "{name}: {g}");
        for (i, d) in streams.iter().enumerate() {
            let r = pn_media::open_audio(&f, i as _, 48000);
            assert_eq!(r.is_err(), *d, "{name}, stream {i}: {:?}", r.err().map(|e| format!("{e:#}")));
        }
    }
}
/// What a broadcast calls it does not matter: the number of the stream's kind is made another one in the table of the programme, and it is known all the same. What is no DTS is
/// not taken for it.
#[test]
fn dts_of_a_broadcast_is_known_by_what_it_is() {
    let Some(f) = fixture("bp7_dts.ts", &["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2", "-f", "lavfi", "-i", "sine=440:d=2:r=48000", "-c:v", "libx264", "-preset", "ultrafast", "-ac", "6", "-strict", "-2", "-c:a", "dca"]) else { return };
    let Some(g) = fixture("bp7_no_dts.ts", &["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2", "-f", "lavfi", "-i", "sine=440:d=2:r=48000", "-c:v", "libx264", "-preset", "ultrafast", "-ac", "2", "-c:a", "mp2"]) else { return };
    let k = film("bp7-dts-ts");
    // the kinds of streams in the tables: what stands before the number of the stream's packets
    let with = |b: &[u8], from: u8, to: u8| {
        let mut b = b.to_vec();
        let mut n = 0;
        for at in (0..b.len() / 188).map(|i| i * 188) {
            let p = &mut b[at..at + 188];
            // a table of a programme: the first payload of a packet that begins one, kind 2
            let start = if p[3] & 0x20 != 0 { 5 + p[4] as usize } else { 4 };
            if p[1] & 0x40 == 0 || start + 12 > 188 || p[start..start + 2] != [0, 2] {
                continue;
            }
            for i in start + 13..180 {
                if p[i] == from && p[i + 1] & 0xe0 == 0xe0 && p[i + 3] & 0xf0 == 0xf0 {
                    p[i] = to;
                    n += 1
                }
            }
        }
        assert!(n > 0, "no table has {from:#x}");
        b
    };
    let dts = std::fs::read(&f).unwrap();
    for kind in [0x06u8, 0x82, 0x85, 0x86, 0x88, 0x8a, 0xa2] {
        let file = k.dir.join(format!("kind{kind}.ts"));
        std::fs::write(&file, with(&dts, 0x82, kind)).unwrap();
        let o = k.ok("media_import", json!({"paths": [file]}));
        assert!(o["no_sound_decoder"].to_string().contains("sound in DTS"), "{kind:#x}: {o}");
    }
    let other = std::fs::read(&g).unwrap();
    for kind in [0x06u8, 0x82, 0x86, 0x8a] {
        let file = k.dir.join(format!("other{kind}.ts"));
        std::fs::write(&file, with(&other, 0x03, kind)).unwrap();
        let o = k.ok("media_import", json!({"paths": [file]}));
        assert!(o["no_sound_decoder"].is_null(), "{kind:#x}: {o}");
    }
}
/// Sound alone: a WAV whose sound is DTS says what it is, and is not played as noise.
#[test]
fn a_wav_of_dts_is_no_noise() {
    let k = film("bp7-dts-wav");
    let Some(f) = fixture("bp7_dts.wav", &["-f", "lavfi", "-i", "sine=440:d=2:r=48000", "-ac", "2", "-strict", "-2", "-c:a", "dca"]) else { return };
    let said = |p: &Path| match k.run("media_import", json!({"paths": [p]})) {
        Ok(o) => o.to_string(),
        Err(e) => format!("{e:#}"),
    };
    let t = said(&f);
    assert!(t.contains("sound in DTS"), "{t}");
    // called PCM, as players want it that hand it on as it is: frames at the pace of stereo of 16 bits, in either order of bytes
    let b = std::fs::read(&f).unwrap();
    let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    let begins = [0x7f, 0xfe, 0x80, 0x01];
    let mut frames: Vec<Vec<u8>> = vec![];
    let mut i = at;
    while let Some(n) = b[i + 4..].windows(4).position(|w| w == begins).map(|n| n + 4) {
        let mut x = b[i..i + n].to_vec();
        assert!(x.len() <= 2048, "{}", x.len());
        x.resize(2048, 0);
        frames.push(x);
        i += n
    }
    assert!(frames.len() > 20 && frames.iter().all(|f| f[..4] == begins), "{}", frames.len());
    let pcm = |name: &str, d: &[u8]| {
        let mut w = b"RIFF".to_vec();
        w.extend((36 + d.len() as u32).to_le_bytes());
        w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        w.extend(48000u32.to_le_bytes());
        w.extend(192_000u32.to_le_bytes());
        w.extend(b"\x04\0\x10\0data");
        w.extend((d.len() as u32).to_le_bytes());
        w.extend(d);
        let p = k.dir.join(name);
        std::fs::write(&p, w).unwrap();
        p
    };
    let big = frames.concat();
    let little: Vec<u8> = big.chunks(2).flat_map(|x| [x[1], x[0]]).collect();
    // fourteen bits of every word, the sign before them
    let bits: Vec<bool> = big.iter().flat_map(|x| (0..8).rev().map(move |i| x >> i & 1 == 1)).collect();
    let fourteen: Vec<u8> = bits.chunks(2048 * 8).flat_map(|f| {
        let mut w: Vec<u8> = f[..1884 * 8].chunks(14).flat_map(|c| {
            let v = c.iter().enumerate().fold(0u16, |v, (i, x)| v | (*x as u16) << (13 - i));
            (if v & 0x2000 != 0 { v | 0xc000 } else { v }).to_le_bytes()
        }).collect();
        w.resize(w.len().div_ceil(2048) * 2048, 0);
        w
    }).collect();
    for (name, d) in [("big.wav", &big), ("little.wav", &little), ("fourteen.wav", &fourteen)] {
        let p = pcm(name, d);
        let t = said(&p);
        assert!(t.contains("sound in DTS"), "{name}: {t}");
        assert!(pn_media::open_audio(&p, 0, 48000).is_err(), "{name}");
    }
    // what is sound is sound, however loud: noise of all codes, and the two words once
    let mut x = 1u32;
    let mut noise: Vec<u8> = (0..400_000).map(|_| { x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (x >> 24) as u8 }).collect();
    noise[4000..4004].copy_from_slice(&[0xfe, 0x7f, 0x01, 0x80]);
    noise[6048..6052].copy_from_slice(&[0xfe, 0x7f, 0x01, 0x80]);
    let p = pcm("noise.wav", &noise);
    let t = said(&p);
    assert!(!t.contains("DTS") && pn_media::open_audio(&p, 0, 48000).is_ok(), "{t}");
}
