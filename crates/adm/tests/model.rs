//! The two chunks: what is written is read as the same, what others write is understood, and every byte of `chna` is where ITU-R BS.2088-1 8 has it.
mod common;
use common::*;
use pn_adm::*;

/// Without notes: nothing of it was left out.
fn whole(axml: &str, chna: &[u8], channels: usize, frames: u64) -> Scene {
    let (s, notes) = read(axml, chna, RATE, channels, frames).unwrap();
    assert_eq!(notes, Vec::<String>::new());
    s
}
fn row(track: u16, uid: &str, format: &str, pack: &str) -> Vec<u8> {
    let mut o = track.to_le_bytes().to_vec();
    for (t, n) in [(uid, 12), (format, 14), (pack, 12)] {
        o.extend(t.bytes().chain(std::iter::repeat(0)).take(n));
    }
    o
}
fn list(rows: &[(u16, &str, &str, &str)]) -> Vec<u8> {
    let mut o = [(rows.len() as u16).to_le_bytes(); 2].concat();
    rows.iter().for_each(|r| o.extend(row(r.0, r.1, r.2, r.3)));
    o
}

#[test]
fn what_is_written_is_read_as_the_same() {
    let s = scene();
    let (axml, chna) = write(&s).unwrap();
    assert_eq!(whole(&axml, &chna, 16, s.frames), s);
    // the same input, the same bytes
    assert_eq!(write(&s).unwrap(), (axml, chna));
}
#[test]
fn every_kind_of_content_and_every_layout_comes_back() {
    use Content::*;
    let all = [
        Unsaid,
        NoDialogue,
        Music,
        Effect,
        Speech,
        Dialogue,
        VoiceOver,
        SpokenSubtitle,
        AudioDescription,
        Commentary,
        Emergency,
        Mixture,
        CompleteMain,
        Mixed,
        HearingImpaired,
    ];
    let mut s = Scene { rate: 44100, frames: 44100, ..Default::default() };
    for (n, content) in all.into_iter().enumerate() {
        s.items.push(Item { content, ..bed(&format!("{n}"), 44100, vec![3, 1], Speaker::layout("0+2+0").unwrap()) });
    }
    for l in ["0+1+0", "0+5+0", "0+7+0", "2+5+0", "4+5+0", "4+5+1", "3+7+0", "4+7+0", "4+9+0", "9+10+3"] {
        let mut speakers = Speaker::layout(l).unwrap();
        // (the order is the one of the channels, not that of the table)
        speakers.reverse();
        s.items.push(bed(l, 44100, (0..speakers.len()).collect(), speakers));
    }
    let (axml, chna) = write(&s).unwrap();
    assert_eq!(read(&axml, &chna, 44100, 24, 44100).unwrap(), (s, vec![]));
}
/// ITU-R BS.2088-1 8.1 and the example of 8.3.1.
#[test]
fn the_list_of_channels_is_laid_out_as_recommended() {
    let s = Scene {
        rate: RATE,
        frames: 100,
        items: vec![bed("Stereo", 100, vec![0, 1], Speaker::layout("0+2+0").unwrap())],
        ..Default::default()
    };
    let (_, chna) = write(&s).unwrap();
    assert_eq!(chna.len(), 84);
    assert_eq!(chna[..4], [2, 0, 2, 0]);
    assert_eq!(chna[4..44], *b"\x01\x00ATU_00000001AT_00010001_01AP_00010002\x00");
    assert_eq!(chna[44..], *b"\x02\x00ATU_00000002AT_00010002_01AP_00010002\x00");
    // two objects that share a channel: one track, two UIDs
    let one = |n| object(n, 0, 50, 4, vec![Block { dur: 50, ..Default::default() }]);
    let (_, chna) = write(&Scene { items: vec![one("a"), one("b")], ..s }).unwrap();
    assert_eq!(chna[..6], [1, 0, 2, 0, 5, 0]);
}
/// ITU-R BS.2094-1 3: the common definitions are enough for a bed.
#[test]
fn a_file_without_a_model_has_the_beds_of_its_list() {
    let at = |n, f: &'static str, p: &'static str| (n, "ATU_00000001", f, p);
    let chna = list(&[
        at(1, "AT_00010001_01", "AP_00010003"),
        at(2, "AT_00010002_01", "AP_00010003"),
        at(3, "AT_00010003_01", "AP_00010003"),
        at(4, "AT_00010004_01", "AP_00010003"),
        at(5, "AT_00010005_01", "AP_00010003"),
        at(6, "AC_00010006_00", "AP_00010003"),
        at(7, "AT_00010001_01", "AP_00010002"),
        at(8, "AT_00010002_01", "AP_00010002"),
        at(10, "AT_00010002_01", "AP_00010002"),
        at(9, "AT_00010001_01", "AP_00010002"),
    ]);
    let want = [
        bed("0+5+0", 100, (0..6).collect(), speakers(&["M+030", "M-030", "M+000", "LFE", "M+110", "M-110"])),
        bed("0+2+0", 100, vec![6, 7], speakers(&["M+030", "M-030"])),
        bed("0+2+0", 100, vec![9, 8], speakers(&["M-030", "M+030"])),
    ];
    assert_eq!(whole("", &chna, 10, 100).items, want);
    // other XML in the chunk changes nothing
    assert_eq!(whole("<a><b>x</b></a>\0\0", &chna, 10, 100).items, want);
}
/// A layout that others use: places in a room, gains in dB, packs in packs, streams that name their tracks, elements that are not known here, IDs in both cases.
#[test]
fn the_layout_of_another_maker_is_the_same_scene() {
    let axml = r#"<?xml version="1.0"?><!-- <audioProgramme> -->
    <!DOCTYPE x>
    <e:ebuCoreMain xmlns:e="urn:ebu:metadata-schema:ebuCore_2016" xmlns:dc="http://purl.org/dc/elements/1.1/">
     <dc:title>Not ours &#38; not &#x75;sed</dc:title>
     <e:coreMetadata><e:format><e:audioFormatExtended>
      <e:audioProgramme audioProgrammeID="APR_1002" audioProgrammeName="Second"/>
      <e:audioProgramme audioProgrammeID="APR_1001" audioProgrammeName="First" start="01:00:00.00000">
        <e:audioContentIDRef>ACO_100A</e:audioContentIDRef><e:unknown a='1'><e:deep/></e:unknown>
        <e:loudnessMetadata><e:integratedLoudness>-27.0</e:integratedLoudness></e:loudnessMetadata>
      </e:audioProgramme>
      <e:audioContent audioContentID="ACO_100a" audioContentName="All"><e:audioObjectIDRef> AO_1001 </e:audioObjectIDRef>
        <e:dialogue mixedContentKind="1">2</e:dialogue></e:audioContent>
      <e:audioObject audioObjectID="AO_1001" audioObjectName="Group"><e:gain gainUnit="dB">-20</e:gain>
        <e:audioObjectIDRef>AO_1002</e:audioObjectIDRef><e:audioObjectIDRef>AO_1003</e:audioObjectIDRef><e:audioObjectIDRef>AO_1004</e:audioObjectIDRef></e:audioObject>
      <e:audioObject audioObjectID="AO_1002" audioObjectName="Room">
        <e:audioPackFormatIDRef>AP_00011001</e:audioPackFormatIDRef>
        <e:audioTrackUIDRef>ATU_00000001</e:audioTrackUIDRef><e:audioTrackUIDRef>ATU_00000002</e:audioTrackUIDRef>
        <e:audioTrackUIDRef>ATU_00000003</e:audioTrackUIDRef><e:audioTrackUIDRef>ATU_00000004</e:audioTrackUIDRef></e:audioObject>
      <e:audioObject audioObjectID="AO_1003" audioObjectName="Car" start="00:00:00.50000">
        <e:audioPackFormatIDRef>AP_00031001</e:audioPackFormatIDRef><e:audioTrackUIDRef>ATU_00000005</e:audioTrackUIDRef>
        <e:audioComplementaryObjectIDRef>AO_1004</e:audioComplementaryObjectIDRef></e:audioObject>
      <e:audioObject audioObjectID="AO_1004" audioObjectName="Coach">
        <e:audioPackFormatIDRef>AP_00031001</e:audioPackFormatIDRef><e:audioTrackUIDRef>ATU_00000005</e:audioTrackUIDRef></e:audioObject>
      <e:audioPackFormat audioPackFormatID="AP_00011001" typeDefinition="DirectSpeakers">
        <e:audioPackFormatIDRef>AP_00010002</e:audioPackFormatIDRef><e:audioPackFormatIDRef>AP_00011002</e:audioPackFormatIDRef></e:audioPackFormat>
      <e:audioPackFormat audioPackFormatID="AP_00011002"><e:audioChannelFormatIDRef>AC_00011001</e:audioChannelFormatIDRef>
        <e:audioChannelFormatIDRef>AC_00011002</e:audioChannelFormatIDRef></e:audioPackFormat>
      <e:audioChannelFormat audioChannelFormatID="AC_00011001" audioChannelFormatName="side"><e:audioBlockFormat>
        <e:speakerLabel>RC_Lss</e:speakerLabel><e:position coordinate="X">-1</e:position><e:position coordinate="Y">0</e:position></e:audioBlockFormat></e:audioChannelFormat>
      <e:audioChannelFormat audioChannelFormatID="AC_00011002" audioChannelFormatName="low"><e:frequency typeDefinition="lowPass">120</e:frequency><e:audioBlockFormat>
        <e:speakerLabel>urn:itu:bs:2051:0:speaker:M-90</e:speakerLabel></e:audioBlockFormat></e:audioChannelFormat>
      <e:audioPackFormat audioPackFormatID="AP_00031001"><e:audioChannelFormatIDRef>AC_00031001</e:audioChannelFormatIDRef></e:audioPackFormat>
      <e:audioChannelFormat audioChannelFormatID="AC_00031001" typeLabel="0003">
        <e:audioBlockFormat audioBlockFormatID="AB_00031001_00000001" rtime="00:00:00.00000" duration="00:00:00.01067"><e:cartesian>1</e:cartesian>
          <e:position coordinate="X">-1.0</e:position><e:position coordinate="Y">1.0</e:position><e:position coordinate="Z">1.0</e:position>
          <e:jumpPosition interpolationLength="0.00521">1</e:jumpPosition></e:audioBlockFormat>
        <e:audioBlockFormat audioBlockFormatID="AB_00031001_00000002" rtime="00:00:00.01067"><e:gain gainUnit="dB">-40</e:gain>
          <e:position coordinate="X" bound="max">0.5</e:position><e:position coordinate="X">1.0</e:position><e:position coordinate="Y">-1.0</e:position></e:audioBlockFormat>
      </e:audioChannelFormat>
      <e:audioStreamFormat audioStreamFormatID="AS_00031001"><e:audioChannelFormatIDRef>AC_00031001</e:audioChannelFormatIDRef>
        <e:audioTrackFormatIDRef>AT_00039999_01</e:audioTrackFormatIDRef></e:audioStreamFormat>
     </e:audioFormatExtended></e:format></e:coreMetadata></e:ebuCoreMain>"#;
    let chna = list(&[
        (1, "ATU_00000001", "AT_00010001_01", "AP_00010002"),
        (2, "ATU_00000002", "AT_00010002_01", "AP_00010002"),
        (3, "ATU_00000003", "AC_00011001_00", "AP_00011002"),
        (4, "ATU_00000004", "AC_00011002_00", "AP_00011002"),
        (5, "ATU_00000005", "AT_00039999_01", "AP_00031001"),
    ]);
    let (s, notes) = read(axml, &chna, RATE, 5, 48000).unwrap();
    assert_eq!(
        notes,
        ["the programme \"Second\" is another one and left out", "\"Coach\" is there to be chosen in place of another object and left out"]
    );
    let inside = |i: Item| Item { gain: 0.1, content: Content::CompleteMain, ..i };
    let at = |at, dur, azimuth, elevation| Block { at, dur, azimuth, elevation, ..Default::default() };
    // (corners of the room are the loudspeakers at 30 and 110 degrees)
    let blocks = vec![Block { jump: Some(250), ..at(0, 512, 30.0, 30.0) }, Block { gain: 0.01, ..at(512, 24000 - 512, -110.0, 0.0) }];
    let mut want = Scene {
        name: "First".into(),
        rate: RATE,
        frames: 48000,
        loudness: Some(Loudness { integrated: Some(-27.0), ..Default::default() }),
        items: vec![],
    };
    want.items.push(inside(bed("Room", 48000, vec![0, 1, 2, 3], speakers(&["M+030", "M-030", "M+090", "M-090"]))));
    want.items.push(inside(object("Car", 24000, 48000, 4, blocks)));
    near(&s, &want);
}
/// Equal but for the last bits of angles and gains that were calculated.
fn near(a: &Scene, b: &Scene) {
    let round = |s: &Scene| {
        let mut s = s.clone();
        for i in &mut s.items {
            if let Kind::Object { blocks } = &mut i.kind {
                for b in blocks {
                    for v in [&mut b.azimuth, &mut b.elevation, &mut b.distance, &mut b.gain] {
                        *v = (*v * 1e9).round() / 1e9 + 0.0;
                    }
                }
            }
        }
        s
    };
    assert_eq!(round(a), round(b));
}
/// What the renderer of ITU-R BS.2127 (ear 2.1.0, BSD-3-Clause-Clear) makes of places and sizes in a room.
#[test]
fn places_in_a_room_are_those_of_the_renderer() {
    #[rustfmt::skip]
    let places = [
        ([-1.0, 1.0, 0.0], [30.0, 0.0, 1.0]), ([1.0, 1.0, 0.0], [-30.0, 0.0, 1.0]), ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]), ([-1.0, 0.0, 0.0], [70.0, 0.0, 1.0]),
        ([1.0, -1.0, 1.0], [-110.0, 30.0, 1.0]), ([0.3, -0.4, 0.2], [-118.578011463, 17.710034118, 0.4]),
        ([-0.2, 0.7, 0.9], [9.643636664, 39.500021799, 0.9]), ([0.0, 0.0, -0.5], [0.0, -90.0, 0.5]),
        ([0.9, 0.05, -1.0], [-67.901857, -34.017050006, 1.0]), ([0.0, -1.0, 0.0], [-180.0, 0.0, 1.0]),
    ];
    #[rustfmt::skip]
    let sizes = [
        ([-1.0, 1.0, 0.0], [0.2, 0.1, 0.3], [32.407309125, 50.034766871, 0.085377327]), ([0.3, -0.4, 0.2], [0.5, 0.0, 0.0], [59.608443218, 34.830643808, 0.352138788]),
        ([0.0, 1.0, 0.0], [1.0, 1.0, 1.0], [360.0, 360.0, 0.0]), ([1.0, 0.0, 0.5], [0.1, 0.9, 0.05], [131.672234525, 25.792433043, 0.011640307]),
    ];
    let block = |at: [f64; 3], size: [f64; 3]| {
        let axml = format!(
            "<x><audioObject audioObjectID='AO_1001'><audioTrackUIDRef>ATU_00000001</audioTrackUIDRef></audioObject><audioChannelFormat audioChannelFormatID=\
             'AC_00031001'><audioBlockFormat><position coordinate='X'>{}</position><position coordinate='Y'>{}</position><position coordinate='Z'>{}</position>\
             <width>{}</width><depth>{}</depth><height>{}</height></audioBlockFormat></audioChannelFormat></x>",
            at[0], at[1], at[2], size[0], size[1], size[2]
        );
        let s = whole(&axml, &list(&[(1, "ATU_00000001", "AC_00031001_00", "")]), 1, 100);
        let Kind::Object { blocks } = &s.items[0].kind else { panic!() };
        blocks[0]
    };
    let same = |a: [f64; 3], b: [f64; 3]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-8), "{a:?} {b:?}");
    for (at, want) in places {
        let b = block(at, [0.0; 3]);
        same([b.azimuth, b.elevation, b.distance], want);
        same([b.width, b.height, b.depth], [0.0; 3]);
    }
    for (at, size, want) in sizes {
        let b = block(at, size);
        same([b.width, b.height, b.depth], want);
    }
}
/// ITU-R BS.2076-2 5.4.1 and 5.6.1: a start is 0, a duration lasts up to what comes next.
#[test]
fn times_that_are_left_out_are_filled_in() {
    let blocks = |inner: &str, len: &str| {
        let axml = format!(
            "<x><audioObject audioObjectID='AO_1001' audioObjectName='b' start='00:00:01.00000' {len}><audioTrackUIDRef>ATU_00000001</audioTrackUIDRef>\
             </audioObject><audioChannelFormat audioChannelFormatID='AC_00031001'>{inner}</audioChannelFormat></x>"
        );
        let (s, notes) = read(&axml, &list(&[(1, "ATU_00000001", "AC_00031001_00", "")]), RATE, 1, 96000).unwrap();
        let Kind::Object { blocks } = &s.items[0].kind else { panic!() };
        (s.items[0].start, s.items[0].end, blocks.iter().map(|b| (b.at, b.dur)).collect::<Vec<_>>(), notes)
    };
    let at = |t: &str, dur: &str| format!("<audioBlockFormat rtime='00:00:00.{t}' {dur}/>");
    let none = Vec::<String>::new;
    assert_eq!(blocks("<audioBlockFormat/>", ""), (48000, 96000, vec![(0, 48000)], none()));
    let two = format!("<audioBlockFormat/>{}", at("25", ""));
    assert_eq!(blocks(&two, "duration='00:00:00.50000'"), (48000, 72000, vec![(0, 12000), (12000, 12000)], none()));
    // rounded times that miss each other by a sample do not, and exact ones do
    let near = format!("{}{}", at("00000", "duration='00:00:00.00003'"), at("00005", ""));
    assert_eq!(blocks(&near, "").2, [(0, 2), (2, 47998)]);
    let exact = format!("{}{}", at("00000S48000", "duration='00:00:00.00001S48000'"), at("00002S48000", ""));
    assert_eq!(blocks(&exact, "").2, [(0, 1), (2, 47998)]);
    let over = format!("{}{}", at("0", "duration='00:00:00.75000'"), at("5", "duration='00:00:09.00000'"));
    assert_eq!(blocks(&over, "").2, [(0, 24000), (24000, 24000)]);
    assert_eq!(blocks(&over, "").3, ["places of \"b\" overlap: the later one is used"]);
}
/// Every way to name a loudspeaker, and those that have no name that is known: they are the nearest by their place.
#[test]
fn loudspeakers_are_known_by_their_labels_or_by_their_places() {
    let read_one = |inner: &str| {
        let axml = format!(
            "<x><audioObject audioObjectID='AO_1001' audioObjectName='b'><audioTrackUIDRef>ATU_00000001</audioTrackUIDRef></audioObject>\
             <audioChannelFormat audioChannelFormatID='AC_00011001' audioChannelFormatName='c'>{inner}</audioChannelFormat></x>"
        );
        let (s, notes) = read(&axml, &list(&[(1, "ATU_00000001", "AC_00011001_00", "")]), RATE, 1, 100).unwrap();
        let Kind::Bed { speakers } = &s.items[0].kind else { panic!() };
        (speakers[0].label(), notes)
    };
    let label = |l: &str| read_one(&format!("<audioBlockFormat><speakerLabel>{l}</speakerLabel></audioBlockFormat>"));
    for (l, want) in [
        ("M+030", "M+030"),
        ("urn:itu:bs:2051:0:speaker:U-110", "U-110"),
        ("M-30", "M-030"),
        ("Lrs", "M+135"),
        ("RC_Rts", "U-090"),
        ("LFE1", "LFE"),
        ("LFER", "LFE2"),
    ] {
        assert_eq!(label(l), (want, vec![]), "{l}");
    }
    let place = |p: &[(&str, &str)]| {
        let p: String = p.iter().map(|(c, v)| format!("<position coordinate='{c}'>{v}</position>")).collect();
        read_one(&format!("<audioBlockFormat><speakerLabel>Own</speakerLabel>{p}</audioBlockFormat>"))
    };
    let taken = |s: &'static str| (s, vec![format!("the loudspeaker \"c\" of \"b\" is taken as {s}")]);
    assert_eq!(place(&[("azimuth", "97"), ("elevation", "2")]), taken("M+090"));
    assert_eq!(place(&[("azimuth", "-179"), ("elevation", "0")]), taken("M+180"));
    assert_eq!(place(&[("X", "-1"), ("Y", "0.1"), ("Z", "0")]), taken("M+090"));
    assert_eq!(place(&[("X", "1"), ("Y", "-1"), ("Z", "1")]), taken("U-135"));
    assert_eq!(read_one("<frequency typeDefinition='lowPass'>120</frequency><audioBlockFormat/>"), taken("LFE"));
}
#[test]
fn what_a_mixer_cannot_use_is_left_out_with_a_word() {
    let axml = "<x><audioObject audioObjectID='AO_1001' audioObjectName='Field'><audioTrackUIDRef>ATU_00000001</audioTrackUIDRef></audioObject>\
        <audioObject audioObjectID='AO_1002' audioObjectName='Ears'><audioTrackUIDRef>ATU_00000002</audioTrackUIDRef></audioObject>\
        <audioObject audioObjectID='AO_1003' audioObjectName='Sides'><audioTrackUIDRef>ATU_00000003</audioTrackUIDRef></audioObject>\
        <audioObject audioObjectID='AO_1004' audioObjectName='Off'><mute>1</mute><audioTrackUIDRef>ATU_00000003</audioTrackUIDRef></audioObject>\
        <audioObject audioObjectID='AO_1005' audioObjectName='Gone'><audioTrackUIDRef>ATU_00000009</audioTrackUIDRef></audioObject></x>";
    let chna = list(&[
        (1, "ATU_00000001", "AT_00040001_01", "AP_00040001"),
        (2, "ATU_00000002", "AT_00050001_01", "AP_00050001"),
        (3, "ATU_00000003", "AT_00021001_01", "AP_00021001"),
    ]);
    let (s, notes) = read(axml, &chna, RATE, 3, 100).unwrap();
    assert!(s.items.is_empty());
    assert_eq!(
        notes,
        [
            "\"Field\" is a sound field (ambisonics) and left out",
            "\"Ears\" is sound for headphones (binaural) and left out",
            "\"Sides\" is sound in a matrix and left out",
            "\"Off\" is muted and left out",
            "ATU_00000009 of \"Gone\" is no channel of the file",
        ]
    );
}
#[test]
fn what_cannot_be_written_is_refused_in_words() {
    let s = scene();
    let refused = |change: fn(&mut Scene), words: &str| {
        let mut s = s.clone();
        change(&mut s);
        let e = write(&s).unwrap_err().to_string();
        assert!(e.contains(words), "{e}");
    };
    fn blocks(s: &mut Scene) -> &mut Vec<Block> {
        let Kind::Object { blocks } = &mut s.items[3].kind else { panic!() };
        blocks
    }
    refused(|s| s.rate = 0, "no sample rate");
    refused(|s| s.items[0].end += 1, "\"Surroundings\" is heard from sample 0 to 480008");
    refused(|s| s.items[0].tracks.truncate(5), "5 channels for 12 loudspeakers");
    refused(|s| s.items[2].tracks.push(1), "has 2 channels: it has to be one");
    refused(|s| blocks(s)[1].azimuth = 200.0, "the azimuth of \"Gull\" is 200");
    refused(|s| blocks(s)[1].gain = f64::NAN, "the gain of \"Gull\" is NaN");
    refused(|s| blocks(s)[1].at = 1000, "overlap at sample 1000");
    refused(|s| blocks(s)[2].dur += 1, "lasts longer");
    refused(|s| blocks(s)[1].jump = Some(302), "moves for longer");
    refused(|s| blocks(s).clear(), "no position");
}
