//! Subtitle tracks inside movies: what other players read is what was written.
use pn_base::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn at(ms: i64) -> Time {
    Time::from_scale(ms, 1000)
}
fn movie(p: &Path, codec: VideoCodec, subtitles: Vec<TextTrack>) {
    let s = WriterSettings {
        replace: true,
        codec,
        width: 320,
        height: 180,
        rate: FrameRate::new(30000, 1001),
        bitrate: if codec.is_prores() { 0 } else { 1_000_000 },
        audio: AudioCodec::None,
        subtitles,
        start_timecode: Some(0),
        ..Default::default()
    };
    let mut w = create_writer(p, &s).unwrap_or_else(|e| panic!("{e:#}"));
    for n in 0..90 {
        let mut pb = w.pixel_buffer().unwrap();
        for k in 0..pb.planes() {
            pb.map_write(k, |d, _| d.fill(128)).unwrap()
        }
        w.append_video(n, pb.freeze()).unwrap()
    }
    w.finish().unwrap_or_else(|e| panic!("{e:#}"));
}
fn probe(p: &Path, args: &[&str]) -> Option<String> {
    let o = Command::new("ffprobe").args(["-v", "error"]).args(args).arg(p).output().ok()?;
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}
#[test]
fn subtitles_are_tracks_of_the_movie() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/text");
    std::fs::create_dir_all(&dir).unwrap();
    let zh = TextTrack {
        language: "zh-Hans".into(),
        cues: vec![
            (at(1000), at(1800), "日出之前\n山谷里一片寂静".into()),
            (at(2000), at(9000), "第二行".into()),
            (at(200), at(700), "最先".into()),
        ],
    };
    let en = TextTrack { language: "en".into(), cues: vec![(at(0), at(1500), "From the start".into())] };
    let none = TextTrack { language: "fr".into(), cues: vec![(at(60_000), at(61_000), "behind the end".into())] };
    for (name, codec) in [("a.mov", VideoCodec::Prores422Proxy), ("a.mp4", VideoCodec::H264)] {
        let p = dir.join(name);
        movie(&p, codec, vec![zh.clone(), en.clone(), none.clone()]);
        // our own reader is not confused by them
        let m = pn_media::probe(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((m.video.len(), m.video[0].frames), (1, 90), "{name}");
        let Some(streams) = probe(&p, &["-show_entries", "stream=codec_name,codec_type:stream_tags=language", "-of", "csv=p=0"]) else {
            println!("no ffprobe here");
            return;
        };
        let subs: Vec<&str> = streams.lines().filter(|l| l.contains("subtitle")).collect();
        assert_eq!(subs.len(), 2, "{name}: {streams}");
        assert!(subs[0].contains("mov_text") && subs[0].contains("zho") && subs[1].contains("eng"), "{name}: {streams}");
        // and what they say, when
        let srt = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-i"]).arg(&p).args(["-map", "0:s:0", "-f", "srt", "-"]).output().unwrap();
        let text = String::from_utf8_lossy(&srt.stdout).replace("\r\n", "\n");
        // ffmpeg writes the font of the track into every line
        let text: String =
            text.split('<').enumerate().map(|(i, x)| if i == 0 { x } else { x.split_once('>').map_or("", |y| y.1) }).collect();
        let text = text.replace("\n\n\n", "\n\n");
        let want = [
            "00:00:00,200 --> 00:00:00,700\n最先\n",
            "00:00:01,000 --> 00:00:01,800\n日出之前\n山谷里一片寂静\n",
            "00:00:02,000 --> 00:00:03,003\n第二行\n",
        ];
        for w in want {
            assert!(text.contains(w), "{name}: {w}\nin\n{text}");
        }
        let frames =
            probe(&p, &["-count_frames", "-select_streams", "v", "-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"]).unwrap();
        assert_eq!(frames.trim().trim_end_matches(','), "90", "{name}");
    }
    // without any the file is what it was
    let p = dir.join("plain.mov");
    movie(&p, VideoCodec::Prores422Proxy, vec![]);
    if let Some(s) = probe(&p, &["-show_entries", "stream=codec_type", "-of", "csv=p=0"]) {
        assert!(!s.contains("subtitle"), "{s}");
    }
}
