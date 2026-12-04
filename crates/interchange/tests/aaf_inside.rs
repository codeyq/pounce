//! Sound that an AAF holds itself (xchg-aaf): written into it and taken out of it again, byte for byte.
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use std::collections::HashMap;
use std::sync::Arc;

/// A WAVE file of 16 bits.
fn wave(samples: &[i16], channels: u16, rate: u32) -> Vec<u8> {
    let n = samples.len() as u32 * 2;
    let mut b: Vec<u8> = b"RIFF".to_vec();
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(channels.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * channels as u32 * 2).to_le_bytes());
    b.extend((channels * 2).to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(n.to_le_bytes());
    samples.iter().for_each(|s| b.extend(s.to_le_bytes()));
    b
}
#[test]
fn what_is_put_in_comes_out() {
    let dir = std::env::temp_dir().join(format!("pounce-aaf-inside-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let samples: Vec<i16> = (0..48_000 * 2).map(|i| ((i * 7919) % 65_536) as u16 as i16).collect();
    let file = wave(&samples, 2, 48_000);
    let path = dir.join("take one.wav");
    std::fs::write(&path, &file).unwrap();
    let mut p = Project::default();
    let rate = FrameRate::new(25, 1);
    let f = |n| rate.from_frame(n);
    let info = MediaInfo { audio: vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48_000, duration: f(250), ..Default::default() }], duration: f(250), ..Default::default() };
    let m = p.add_media(MediaItem { name: "long.wav".into(), path: "/nowhere/long.wav".into(), info, ..Default::default() });
    let c = Clip { id: p.new_id(), media: m, name: "long".into(), start: f(5), dur: f(20), src_in: f(102), ..Default::default() };
    let id = c.id;
    let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() });
    let s = p.add_sequence(Sequence { name: "S".into(), rate, width: 1920, height: 1080, audio: vec![t], ..Default::default() });
    // two frames of handles before the clip
    let piece = Piece { path: path.clone(), data: (44, samples.len() as u64 * 2), channels: 2, rate: 48_000, bits: 16, from: f(100) };
    let o = AafOptions { pieces: HashMap::from([(id, piece)]), embed: true, comments: vec![("Session".into(), "é 声音".into())], ..Default::default() };
    let aaf = dir.join("s.aaf");
    let mut w = std::fs::File::create(&aaf).unwrap();
    let notes = export_aaf(&mut w, &p, s, &o).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    drop(w);
    let b = std::fs::read(&aaf).unwrap();
    let to = dir.join("Media");
    let held = pn_interchange::inside(&b, &to).unwrap();
    assert_eq!((held.len(), held[0].bytes, held[0].whole()), (1, samples.len() as u64 * 2, file.len() as u64));
    let mut out = vec![];
    take_out(&b, &held[0], &mut |x| {
        out.extend_from_slice(x);
        Ok(())
    })
    .unwrap();
    assert!(out == file, "{} {}", out.len(), file.len());
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(&held[0].path, &out).unwrap();
    // and the timeline names what was taken out, with the handle before it
    let mut q = Project::default();
    let r = import(&mut q, &b, "aaf", &ImportOptions { taken_out: Some(to), ..Default::default() }).unwrap();
    let u = q.seq(r.sequences[0]).unwrap();
    let x = &u.audio[0].clips[0];
    assert_eq!((x.start, x.dur, x.src_in, x.channel_mode), (f(5), f(20), f(2), 0));
    assert_eq!(q.media[&x.media].path, held[0].path.to_string_lossy());
    // linked: where the file lies
    let mut w = std::fs::File::create(dir.join("linked.aaf")).unwrap();
    export_aaf(&mut w, &p, s, &AafOptions { embed: false, ..o }).unwrap();
    let mut q = Project::default();
    let r = import(&mut q, &std::fs::read(dir.join("linked.aaf")).unwrap(), "aaf", &ImportOptions::default()).unwrap();
    let x = q.seq(r.sequences[0]).unwrap().audio[0].clips[0].clone();
    assert_eq!((q.media[&x.media].path.as_str(), x.src_in), (path.to_string_lossy().as_ref(), f(2)));
    std::fs::remove_dir_all(&dir).unwrap();
}
