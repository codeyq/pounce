//! Polyphonic WAV of field recorders: channels with names, 32-bit float above full scale, the time of day it starts at.
use std::path::Path;

#[test]
fn eight_channels_of_float_with_names() {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/poly");
    std::fs::create_dir_all(&d).unwrap();
    let (ch, n, rate) = (8usize, 48_000usize, 48_000u32);
    // +18 dBFS in the loudest channel; every sample is different
    let value = |i: usize, c: usize| ((i * (c + 1)) % 4099) as f32 / 4099.0 * [8.0, 4.0, 2.0, 1.0, 0.5, 0.01, 1e-6, -8.0][c];
    let chunk = |id: &[u8; 4], b: &[u8]| {
        let mut v = [&id[..], &(b.len() as u32).to_le_bytes(), b].concat();
        v.resize(v.len().next_multiple_of(2), 0);
        v
    };
    let fmt = [&3u16.to_le_bytes()[..], &(ch as u16).to_le_bytes(), &rate.to_le_bytes(), &(rate * ch as u32 * 4).to_le_bytes(), &(ch as u16 * 4).to_le_bytes(), &32u16.to_le_bytes()].concat();
    // 06:45:12 in samples since midnight
    let since = (6 * 3600 + 45 * 60 + 12) as u64 * rate as u64;
    let mut bext = vec![0u8; 602];
    bext[338..346].copy_from_slice(&since.to_le_bytes());
    let tracks: String = (1..=8).map(|k| format!("<TRACK><CHANNEL_INDEX>{k}</CHANNEL_INDEX><INTERLEAVE_INDEX>{k}</INTERLEAVE_INDEX><NAME>{}</NAME></TRACK>", if k == 2 { "领夹".to_string() } else { format!("Mic {k}") })).collect();
    let ixml = format!("<?xml version=\"1.0\"?><BWFXML><TRACK_LIST><TRACK_COUNT>8</TRACK_COUNT>{tracks}</TRACK_LIST></BWFXML>");
    let data: Vec<u8> = (0..n).flat_map(|i| (0..ch).flat_map(move |c| value(i, c).to_le_bytes())).collect();
    let body = [chunk(b"bext", &bext), chunk(b"iXML", ixml.as_bytes()), chunk(b"fmt ", &fmt), chunk(b"data", &data)].concat();
    let f = d.join("poly.wav");
    let wav = [&b"RIFF"[..], &(body.len() as u32 + 4).to_le_bytes(), b"WAVE", &body].concat();
    std::fs::write(&f, &wav).unwrap();
    let i = pn_media::probe(&f).unwrap();
    assert_eq!((i.audio.len(), i.audio[0].channels, i.audio[0].sample_rate, i.audio[0].bit_depth), (1, 8, rate, 32));
    let name = |k: usize| i.meta.get(&format!("channel.{k}")).map(String::as_str);
    assert_eq!((name(1), name(2), name(8)), (Some("Mic 1"), Some("领夹"), Some("Mic 8")), "{:?}", i.meta);
    let (tc, r) = (i.start_tc.unwrap(), i.tc_rate.unwrap());
    assert_eq!(r.from_frame(tc).secs(), 24312.0);
    let a = pn_media::open_audio(&f, 0, rate).unwrap();
    assert_eq!((a.channels(), a.frames()), (8, n as i64));
    a.wait_ready(a.frames()).unwrap();
    let mut got = vec![0f32; n * ch];
    a.read(0, &mut got);
    for (k, v) in got.iter().enumerate() {
        assert_eq!(v.to_bits(), value(k / ch, k % ch).to_bits(), "sample {} channel {}", k / ch, k % ch);
    }
    // cut short: what is there is read, and it is said how much
    let cut = d.join("cut.wav");
    std::fs::write(&cut, &wav[..wav.len() - data.len() / 2]).unwrap();
    let i = pn_media::probe(&cut).unwrap();
    assert!((i.audio[0].duration.secs() - 0.5).abs() < 1e-3, "{:?}", i.audio[0]);
}
/// Scene, take and reel as the recorder wrote them, from iXML and from the description of the broadcast chunk; names of channels from either.
#[test]
fn scene_take_and_names() {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/poly");
    std::fs::create_dir_all(&d).unwrap();
    let chunk = |id: &[u8; 4], b: &[u8]| {
        let mut v = [&id[..], &(b.len() as u32).to_le_bytes(), b].concat();
        v.resize(v.len().next_multiple_of(2), 0);
        v
    };
    let wav = |name: &str, description: &str, ixml: &str| {
        let fmt = [&3u16.to_le_bytes()[..], &4u16.to_le_bytes(), &48_000u32.to_le_bytes(), &768_000u32.to_le_bytes(), &16u16.to_le_bytes(), &32u16.to_le_bytes()].concat();
        let mut bext = vec![0u8; 602];
        bext[..description.len()].copy_from_slice(description.as_bytes());
        // 10:00:00 and 1000 samples, half a frame of 24
        bext[338..346].copy_from_slice(&(36_000u64 * 48_000 + 1000).to_le_bytes());
        let mut body = vec![chunk(b"bext", &bext), chunk(b"fmt ", &fmt), chunk(b"data", &vec![0; 16 * 4800])];
        if !ixml.is_empty() {
            body.push(chunk(b"iXML", ixml.as_bytes()));
        }
        let body = body.concat();
        let f = d.join(name);
        std::fs::write(&f, [&b"RIFF"[..], &(body.len() as u32 + 4).to_le_bytes(), b"WAVE", &body].concat()).unwrap();
        pn_media::probe(&f).unwrap()
    };
    let said = |i: &pn_model::MediaInfo, k: &str| i.meta.get(k).cloned().unwrap_or_default();
    let all = |i: &pn_model::MediaInfo| ["scene", "take", "reel", "comment", "channel.1", "channel.4"].map(|k| said(i, k));
    let x = "<BWFXML><PROJECT>Ice &amp; Fire</PROJECT><SCENE>12A &lt;pickup&gt;</SCENE><TAKE>4</TAKE><TAPE>24Y11M29</TAPE><NOTE>风声</NOTE><SPEED><TIMECODE_RATE>24/1</TIMECODE_RATE><TIMECODE_FLAG>NDF</TIMECODE_FLAG></SPEED>\
        <TRACK_LIST><TRACK><INTERLEAVE_INDEX>1</INTERLEAVE_INDEX><NAME>Boom</NAME></TRACK><TRACK><INTERLEAVE_INDEX>4</INTERLEAVE_INDEX><NAME>Lav 3</NAME></TRACK></TRACK_LIST></BWFXML>";
    let i = wav("ixml.wav", "", x);
    assert_eq!(all(&i), ["12A <pickup>", "4", "24Y11M29", "风声", "Boom", "Lav 3"]);
    assert_eq!((said(&i, "project").as_str(), i.start_tc, i.tc_rate), ("Ice & Fire", Some(36_000 * 24 + 1), Some(pn_base::FrameRate::new(24, 1))));
    let i = wav("bext.wav", "sSPEED=024.000-ND\r\nsTAKE=07\r\nsUBITS=00000000\r\nsSCENE=9\r\nsTAPE=A003\r\nsTRK1=MixL\r\nsTRK4=Plant\r\nsNOTE=wind", "");
    assert_eq!(all(&i), ["9", "07", "A003", "wind", "MixL", "Plant"]);
    // both: iXML goes first, what it leaves out is in the other
    let i = wav("both.wav", "zSCENE=other\r\nzTAKE=8\r\nzTRK1=other", "<BWFXML><SCENE>1</SCENE><TRACK_LIST><TRACK><INTERLEAVE_INDEX>4</INTERLEAVE_INDEX><NAME>Four</NAME></TRACK></TRACK_LIST></BWFXML>");
    assert_eq!(all(&i), ["1", "8", "", "", "", "Four"]);
    // a description that a person wrote is no list
    let i = wav("words.wav", "The scene = outside, take = your time", "");
    assert_eq!((said(&i, "scene"), said(&i, "take")), (String::new(), String::new()));
}
