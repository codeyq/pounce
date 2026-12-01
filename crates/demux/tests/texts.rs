//! Subtitles and chapters of Matroska, WebM and MP4, written by ffmpeg.
mod common;
use common::*;
use pn_base::*;
use pn_demux::texts;
use std::path::PathBuf;
use std::process::Command;

const SRT: &str = "1\n00:00:00,500 --> 00:00:01,250\n<i>Hello</i> & welcome\n\n2\n00:00:02,000 --> 00:00:03,000\n冰川\n第二行\n\n3\n00:00:03,500 --> 00:00:03,900\na < b\n\n";
const META: &str = ";FFMETADATA1\ntitle=Iceland\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1500\ntitle=Intro\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=1500\nEND=4000\ntitle=冰川\n";
fn made(name: &str, more: &[&str]) -> Option<PathBuf> {
    let d = dir().join("texts");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("s.srt"), SRT).unwrap();
    std::fs::write(d.join("m.txt"), META).unwrap();
    let out = d.join(name);
    let mut a: Vec<String> = ["-y", "-v", "error", "-nostdin", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=4"].map(String::from).to_vec();
    a.extend(["-i".into(), d.join("s.srt").to_string_lossy().into_owned(), "-i".into(), d.join("m.txt").to_string_lossy().into_owned()]);
    a.extend(["-map", "0:v", "-map", "1:s", "-map_metadata", "2", "-map_chapters", "2", "-metadata:s:s:0", "language=deu", "-threads", "2"].map(String::from));
    a.extend(more.iter().map(|s| s.to_string()));
    match Command::new("ffmpeg").args(&a).arg(&out).output() {
        Ok(o) => {
            assert!(o.status.success(), "{name}: {}", String::from_utf8_lossy(&o.stderr));
            Some(out)
        }
        Err(_) => {
            pn_base::skips::missing("ffmpeg");
            None
        }
    }
}
fn ms(t: Time) -> i64 {
    (t.secs() * 1000.0).round() as i64
}
#[test]
fn subtitles_and_chapters() {
    for (name, codec, args) in [
        ("srt.mkv", "srt", &["-c:v", "libx264", "-preset", "ultrafast", "-c:s", "srt"][..]),
        ("ass.mkv", "ass", &["-c:v", "libx264", "-preset", "ultrafast", "-c:s", "ass"]),
        ("vtt.webm", "webvtt", &["-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-c:s", "webvtt"]),
        ("text.mp4", "timed text", &["-c:v", "libx264", "-preset", "ultrafast", "-c:s", "mov_text"]),
        ("text.mov", "timed text", &["-c:v", "libx264", "-preset", "ultrafast", "-c:s", "mov_text"]),
    ] {
        let Some(f) = made(name, args) else { return };
        let c = pn_demux::open(&f).unwrap();
        let s = texts::streams(&c);
        assert_eq!(s.len(), 1, "{name}: {s:?}");
        // ffmpeg writes no language into QuickTime files
        let spoken = if name == "text.mov" { "und" } else { "deu" };
        assert!(s[0].codec == codec && s[0].readable && (s[0].language == spoken || (spoken == "deu" && s[0].language == "de")), "{name}: {:?}", s[0]);
        let q = texts::cues(&c, &s[0]).unwrap();
        let want = [(500, 1250, "Hello & welcome"), (2000, 3000, "冰川\n第二行"), (3500, 3900, "a < b")];
        let got: Vec<(i64, i64, String)> = q.iter().map(|q| (ms(q.at), ms(q.end), q.text.clone())).collect();
        for (g, w) in got.iter().zip(want) {
            assert!((g.0 - w.0).abs() <= 10 && (g.1 - w.1).abs() <= 10 && g.2 == w.2, "{name}: {g:?} instead of {w:?}");
        }
        assert_eq!(got.len(), 3, "{name}: {got:?}");
        let ch = texts::chapters(&c);
        let got: Vec<(i64, &str)> = ch.iter().map(|c| (ms(c.0), c.1.as_str())).collect();
        assert_eq!(got, [(0, "Intro"), (1500, "冰川")], "{name}");
        // the probe says that they are there, and the streams of picture and sound are what they were
        let m = pn_demux::probe(&f).unwrap();
        assert_eq!((m.meta["chapters"].as_str(), m.video.len(), m.audio.len(), m.video[0].frames), ("2", 1, 0, 100), "{name}");
        assert!(m.meta["subtitles"].contains(codec), "{name}");
        // cut short anywhere: less text, or an error, never a panic
        let d = std::fs::read(&f).unwrap();
        let cut = f.with_extension("cut");
        for n in (0..d.len()).step_by(d.len() / 37 + 1) {
            std::fs::write(&cut, &d[..n]).unwrap();
            if let Ok(c) = pn_demux::open(&cut) {
                texts::chapters(&c);
                texts::streams(&c).iter().for_each(|s| drop(texts::cues(&c, s)));
            }
        }
    }
}
/// Captions in the ancillary data of an MXF file, written by another program: what stands on the screen, and when (CEA-608 in caption distribution packets).
#[test]
fn captions_of_ancillary_data() {
    let d = common::dir().join("texts");
    std::fs::create_dir_all(&d).unwrap();
    let scc = d.join("a.scc");
    // a pair of bytes for every frame, as a recorder has them: each caption is loaded, and shown by the last command at a frame
    let odd = |b: u8| b | if b.count_ones() % 2 == 0 { 0x80 } else { 0 };
    let word = |s: &str| -> Vec<[u8; 2]> {
        let mut b: Vec<u8> = s.bytes().map(odd).collect();
        if b.len() % 2 == 1 {
            b.push(0x80);
        }
        b.as_chunks::<2>().0.to_vec()
    };
    let mut frames = vec![[0x80u8, 0x80]; 150];
    for (at, rows) in [(15usize, &[([0x94, 0x70], "Hello, world.")][..]), (60, &[([0x13, 0x70], "First line"), ([0x94, 0x70], "and the second")])] {
        let mut v = vec![[0x94, 0x20], [0x94, 0x20], [0x94, 0xae], [0x94, 0xae]];
        for (pac, t) in rows {
            v.extend([pac.map(odd); 2]);
            v.extend(word(t));
        }
        v.extend([[0x94, 0x2f]; 2]);
        let first = at + 2 - v.len();
        frames[first..at + 2].copy_from_slice(&v);
    }
    frames[105] = [0x94, 0x2c];
    frames[106] = [0x94, 0x2c];
    let line = |(n, p): (usize, &[u8; 2])| format!("00:00:{:02}:{:02}\t{:02x}{:02x}\n\n", n / 30, n % 30, p[0], p[1]);
    let text = format!("Scenarist_SCC V1.0\n\n{}", frames.iter().enumerate().map(line).collect::<String>());
    std::fs::write(&scc, text).unwrap();
    let f = d.join("captions.mxf");
    let o = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30000/1001:d=5", "-i"]).arg(&scc).args(["-map", "0:v", "-map", "1:s", "-c:v", "mpeg2video", "-b:v", "8M", "-c:s", "copy", "-bsf:s", "eia608_to_smpte436m", "-threads", "4"]).arg(&f).output();
    let Ok(o) = o else { return pn_base::skips::missing("ffmpeg") };
    if !o.status.success() {
        // (ffmpeg before 8 has no such filter)
        return pn_base::skips::missing(&format!("ffmpeg with ancillary data: {}", String::from_utf8_lossy(&o.stderr)));
    }
    let c = pn_demux::open(&f).unwrap();
    let s = texts::streams(&c);
    assert_eq!(s.iter().map(|s| (s.codec.as_str(), s.readable)).collect::<Vec<_>>(), [("cea-608", true)]);
    let q = texts::cues(&c, &s[0]).unwrap();
    let got: Vec<(i64, i64, &str)> = q.iter().map(|q| (ms(q.at), ms(q.end), q.text.as_str())).collect();
    let want = [(500, 2000, "Hello, world."), (2000, 3500, "First line\nand the second")];
    assert_eq!(got.len(), 2, "{got:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g.0 - w.0).abs() <= 120 && (g.1 - w.1).abs() <= 120 && g.2 == w.2, "{g:?} instead of {w:?}");
    }
    // the probe says that they are there; picture and sound are what they were
    let m = pn_demux::probe(&f).unwrap();
    assert!(m.meta["subtitles"].contains("cea-608") && m.video.len() == 1, "{:?}", m.meta);
    // damaged anywhere: less text, never a panic
    let b = std::fs::read(&f).unwrap();
    let anc: Vec<usize> = c.tracks.iter().find(|t| t.codec == "anc").unwrap().samples.iter().map(|s| s.offset as usize).collect();
    let bad = d.join("bad.mxf");
    for k in 0..60usize {
        let mut x = b.clone();
        for (n, at) in anc.iter().enumerate() {
            for j in 0..3 {
                let i = at + (n * 7 + k * 13 + j * 29) % 60;
                if i < x.len() {
                    x[i] = x[i].wrapping_add((k * 37 + n + j) as u8);
                }
            }
        }
        std::fs::write(&bad, &x).unwrap();
        if let Ok(c) = pn_demux::open(&bad) {
            texts::streams(&c).iter().for_each(|s| drop(texts::cues(&c, s)));
        }
    }
}
