mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;

fn has(w: &[Warning], what: &str) -> bool {
    w.iter().any(|w| w.what.contains(what))
}
fn timeline(rate: FrameRate, start: i64) -> (Project, Id) {
    let mut p = Project { default_rate: rate, ..Default::default() };
    let id = p.add_sequence(Sequence { rate, start_tc: rate.from_frame(start), ..Default::default() });
    (p, id)
}
fn read(p: &mut Project, bytes: &[u8], kind: &str) -> ImportReport {
    let r = import(p, bytes, kind, &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    check(p);
    r
}
fn marks(s: &Sequence) -> Vec<(i64, i64, &str, &str, LabelColor)> {
    s.markers
        .iter()
        .map(|m| (s.rate.to_frame_round(m.t), s.rate.to_frame_round(m.dur), m.name.as_str(), m.note.as_str(), m.color))
        .collect()
}
#[test]
fn marker_lists_round_trip() {
    for seed in seeds(200) {
        let mut rng = Rng(seed);
        let (p, id) = project(&mut rng, Can { markers: true, labels: true, settings: true, ..Can::default() });
        let s = p.seq(id).unwrap();
        for tabs in [false, true] {
            let (files, w) = export(&p, id, Format::MarkerCsv, &ExportOptions { tabs, ..Default::default() }).unwrap();
            assert!(files[0].0.ends_with(if tabs { ".tsv" } else { ".csv" }) && w.is_empty(), "{w:?}");
            let mut q = Project { default_rate: p.default_rate, ..Default::default() };
            let empty = Sequence { video: vec![], audio: vec![], markers: vec![], ..(**s).clone() };
            q.next_id = p.next_id;
            q.add_sequence(empty);
            if s.markers.is_empty() {
                assert!(import(&mut q, &files[0].1, "csv", &ImportOptions::default()).is_err());
                continue;
            }
            let r = read(&mut q, &files[0].1, "csv");
            assert_eq!((r.markers, marks(q.seq(id).unwrap())), (s.markers.len(), marks(s)), "seed {seed}");
            assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        }
    }
}
#[test]
fn marker_lists_as_found() {
    // Premiere: UTF-16, tabs
    let text = "Marker Name\tDescription\tIn\tOut\tDuration\tMarker Type\r\nIntro\tfirst \"take\"\t00:00:01:00\t00:00:01:00\t00:00:00:00\tComment\r\n\t\t00:00:02:12\t00:00:04:12\t00:00:02:00\tChapter\r\n";
    let bytes: Vec<u8> = [0xFEFFu16].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    let (mut p, id) = timeline(FrameRate::new(25, 1), 0);
    let r = read(&mut p, &bytes, "csv");
    assert_eq!(marks(p.seq(id).unwrap()), [(25, 0, "Intro", "first \"take\"", LabelColor::None), (62, 50, "", "", LabelColor::None)]);
    assert_eq!((r.markers, r.sequences), (2, vec![id]));
    // Resolve's edit index, record timecodes of a timeline that starts at one hour
    let text = "#,Record In,Record Out,Name,Notes,Color,Codec\n1,01:00:10:00,01:00:10:01,Fix,\"sky, blue\",Sky,H.264\n2,00:59:00:00,,early,,,\n3,nonsense,,bad,,,\n4,01:00:12:00,01:00:11:00,backwards,,Ultraviolet,\n";
    let (mut p, id) = timeline(FrameRate::new(24, 1), 86_400);
    let r = read(&mut p, text.as_bytes(), "csv");
    assert_eq!(marks(p.seq(id).unwrap()), [(240, 1, "Fix", "sky, blue", LabelColor::Navy), (288, 0, "backwards", "", LabelColor::None)]);
    for what in ["column 'Codec'", "time that is not one", "end before they start", "unknown colors"] {
        assert!(has(&r.warnings, what), "{what}: {:?}", r.warnings);
    }
    // seconds, clock times, an offset; counted from zero although the timeline starts at one hour
    let (mut p, id) = timeline(FrameRate::new(25, 1), 90_000);
    let o = ImportOptions { offset: Time::SECOND, ..Default::default() };
    import(&mut p, "时间;名称;备注\n1.5;甲;注\n0:02;乙;\n".as_bytes(), "csv", &o).unwrap();
    assert_eq!(marks(p.seq(id).unwrap()), [(63, 0, "甲", "注", LabelColor::None), (75, 0, "乙", "", LabelColor::None)]);
    let r = import(&mut p, b"In,Name\n00:00:05:00,x\n", "csv", &ImportOptions::default()).unwrap();
    assert!(has(&r.warnings, "count from its first frame") && p.seq(id).unwrap().markers[2].t == Time::SECOND * 5);
    let o = ImportOptions { offset: -Time::SECOND * 3, ..Default::default() };
    let r = import(&mut p, b"In,Name\n1,early\n4,late\n", "csv", &o).unwrap();
    assert!(r.markers == 1 && has(&r.warnings, "before the timeline"));
    let before = p.clone();
    for bad in ["Name,Color\nx,red\n", "", "In,Name\n\"unclosed\n", "In\n\n"] {
        assert!(import(&mut p, bad.as_bytes(), "marker_csv", &ImportOptions::default()).is_err(), "{bad}");
    }
    assert_eq!(p, before);
}
/// aud-adr: a list of cues of ADR is a list of markers whose rows say who speaks: number, line, range and character come in, and go out again.
#[test]
fn cue_lists_come_and_go() {
    let text = "Cue,Character,In,Out,Dialogue,Notes\n101,ANNA,01:00:01:00,01:00:03:00,Where were you?,\n102,BEN,01:00:05:00,01:00:06:12,Out.,loud\n";
    let (mut p, id) = timeline(FrameRate::new(25, 1), 90_000);
    let r = read(&mut p, text.as_bytes(), "csv");
    assert_eq!(r.markers, 2);
    let s = p.seq(id).unwrap().clone();
    let cues: Vec<(i64, i64, &str, &str, &str)> = s.markers.iter().map(|m| (s.rate.to_frame_round(m.t), s.rate.to_frame_round(m.dur), m.name.as_str(), m.note.as_str(), m.cue.as_ref().map_or("-", |c| c.character.as_str()))).collect();
    assert_eq!(cues, [(25, 50, "101", "Where were you?", "ANNA"), (125, 37, "102", "Out.", "BEN")]);
    // beside markers that are none; a cue of nobody yet
    let mut q = (*s).clone();
    q.markers.push(Marker { id: 900, t: Time::SECOND * 9, name: "plain".into(), ..Default::default() });
    q.markers.push(Marker { id: 901, t: Time::SECOND * 10, name: "103".into(), note: "Hm.".into(), cue: Some(Box::new(Cue::default())), ..Default::default() });
    let mut p2 = Project { default_rate: q.rate, ..Default::default() };
    let id2 = p2.add_sequence(q.clone());
    let (files, w) = export(&p2, id2, Format::MarkerCsv, &ExportOptions::default()).unwrap();
    assert!(w.is_empty(), "{w:?}");
    let csv = String::from_utf8(files[0].1.clone()).unwrap();
    assert!(csv.lines().next().unwrap().ends_with(",Character"), "{csv}");
    let (mut back, b) = timeline(FrameRate::new(25, 1), 90_000);
    read(&mut back, csv.as_bytes(), "csv");
    let was: Vec<(Time, &str, Option<&Cue>)> = q.markers.iter().map(|m| (m.t, m.name.as_str(), m.cue.as_deref())).collect();
    let bs = back.seq(b).unwrap();
    let is: Vec<(Time, &str, Option<&Cue>)> = bs.markers.iter().map(|m| (m.t, m.name.as_str(), m.cue.as_deref())).collect();
    assert_eq!(is, was);
}
fn rows(p: &Project, s: &Sequence) -> Vec<String> {
    let f = |t: Time| s.rate.to_frame_round(t);
    let mut links = std::collections::BTreeMap::new();
    s.tracks()
        .flat_map(|t| t.clips.iter().map(move |c| (t, c)))
        .map(|(t, c)| {
            let n = links.len();
            let link = if c.link == 0 { None } else { Some(*links.entry(c.link).or_insert(n)) };
            let media = p.media_item(c.media).map_or("", |m| &m.name);
            let name = if c.kind == ClipKind::Title { c.gen_params.text("text") } else { &c.name };
            let src = f(c.src_in);
            format!(
                "{} {:?} {name:?} {:?} {media} {}+{} src {src} ×{} {} {} {} {:?} {link:?}",
                s.track_label(t.id),
                c.kind,
                c.note,
                f(c.start),
                f(c.dur),
                c.speed,
                c.reverse,
                c.freeze,
                c.enabled,
                c.label
            )
        })
        .collect()
}
#[test]
fn clip_lists_round_trip() {
    let can = Can {
        audio: true,
        gaps: true,
        speed: true,
        any_speed: true,
        reverse: true,
        freeze: true,
        disabled: true,
        clip_notes: true,
        labels: true,
        titles: true,
        settings: true,
        subtitles: true,
        unlinked: true,
        ..Can::default()
    };
    for seed in seeds(200) {
        let mut rng = Rng(seed);
        let (p, id) = project(&mut rng, can);
        let s = p.seq(id).unwrap();
        let (files, _) = export(&p, id, Format::ClipCsv, &ExportOptions::default()).unwrap();
        // links of one clip say nothing
        let mut q = Project { sequences: Default::default(), active_sequence: 0, ..p.clone() };
        let r = read(&mut q, &files[0].1, "csv");
        let t = q.seq(r.sequences[0]).unwrap();
        assert_eq!((t.rate, t.start_tc, t.drop_frame), (s.rate, s.start_tc, s.drop_frame), "seed {seed}");
        assert_eq!(rows(&q, t), rows(&p, s), "seed {seed}\n{}", String::from_utf8_lossy(&files[0].1));
        assert!(r.media_created.is_empty() && r.warnings.is_empty(), "{:?}", r.warnings);
        // without the media the sources are offline items
        let mut q = Project { default_rate: p.default_rate, ..Default::default() };
        let r = read(&mut q, &files[0].1, "clip_csv");
        assert_eq!(r.unresolved.len(), r.media_created.len());
    }
}
#[test]
fn clip_lists_as_found() {
    let text = "#,Reel,V,Source In,Source Out,Record In,Record Out,Name,Notes,Color,Speed\n1,A001,V1,10:00:00:00,10:00:02:00,01:00:00:00,01:00:02:00,A001_C002.mov,hello,Orange,\n2,A002,V2,02:00:00:00,02:00:01:00,01:00:01:00,01:00:03:00,A002_C001.mov,,,50\n3,A001,A1,10:00:05:00,10:00:06:00,,,A001_C002.mov,,,\n4,A001,A1,10:00:06:00,10:00:07:00,,,A001_C002.mov,,,\n5,X,V1,bad,,,,x.mov,,,fast\n";
    let mut p = Project { default_rate: FrameRate::new(25, 1), ..Default::default() };
    let r = read(&mut p, text.as_bytes(), "csv");
    let s = p.seq(r.sequences[0]).unwrap();
    let f = |t: Time| s.rate.to_frame_round(t);
    let clips = |t: &Track| t.clips.iter().map(|c| (f(c.start), f(c.dur), f(c.src_in), c.speed, c.name.clone())).collect::<Vec<_>>();
    assert_eq!(f(s.start_tc), 90_000);
    assert_eq!(clips(&s.video[0]), [(0, 50, 0, 1.0, "A001_C002.mov".into())]);
    assert_eq!(clips(&s.video[1]), [(25, 50, 0, 0.5, "A002_C001.mov".into())]);
    assert_eq!(
        clips(&s.audio[0]),
        [(0, 25, 125, 1.0, "A001_C002.mov".into()), (25, 25, 150, 1.0, "A001_C002.mov".into())],
        "rows without a place follow each other"
    );
    let m = p.media_item(s.video[0].clips[0].media).unwrap();
    assert_eq!((m.info.start_tc, m.info.reel.as_str(), m.offline, m.info.has_audio()), (Some(900_000), "A001", true, true));
    for what in ["no frame rate", "without a usable place", "not numbers"] {
        assert!(has(&r.warnings, what), "{what}: {:?}", r.warnings);
    }
    assert!(import(&mut p, b"a,b\n1,2\n", "clip_csv", &ImportOptions::default()).is_err());
}
#[test]
fn shot_lists() {
    let mut rng = Rng(7);
    let (mut p, id) = project(&mut rng, Can { gaps: true, speed: true, settings: true, ..Can::default() });
    let first = *p.media.keys().next().unwrap();
    let m = p.media_mut(first).unwrap();
    m.info.meta.insert("camera.model".into(), "Z f, the \"retro\"".into());
    let (files, _) = export(&p, id, Format::ShotCsv, &ExportOptions { encoding: Encoding::Utf8Bom, ..Default::default() }).unwrap();
    let text = String::from_utf8(files[0].1.clone()).unwrap();
    assert!(text.starts_with("\u{feff}Shot,Name,"));
    let shots: usize = p.seq(id).unwrap().video.iter().map(|t| t.clips.len()).sum();
    assert_eq!(text.lines().count(), shots + 1);
    assert_eq!(
        text.contains("\"Z f, the \"\"retro\"\"\""),
        p.seq(id).unwrap().video.iter().flat_map(|t| &t.clips).any(|c| c.media == first)
    );
    assert!(import(&mut p, text.as_bytes(), "shot_csv", &ImportOptions::default()).is_err());
}
const ALE: &str = "Heading\r\nFIELD_DELIM\tTABS\r\nVIDEO_FORMAT\t1080\r\nAUDIO_FORMAT\t48khz\r\nFPS\t29.97\r\n\r\nColumn\r\nName\tTracks\tStart\tEnd\tDuration\tTape\tSource File\tScene\tCamera Model\tComments\tCircled\r\n\r\nData\r\nA001\tVA1A2\t01:00:00;00\t01:01:00;02\t00:01:00;02\tA001R1\tA001_C001.mov\t12\tZ f\tgood\tYes\r\nB001\tA1\t02:00:00:00\t02:00:10:00\t\t\tB001.wav\t\t\t\t\r\nC001\tV\tbad\t\t\t\t\t\t\t\t\r\n";
#[test]
fn avid_logs() {
    let mut p = Project::default();
    let r = read(&mut p, ALE.as_bytes(), "ale");
    let m: Vec<&MediaItem> = r.media_created.iter().map(|i| &**p.media_item(*i).unwrap()).collect();
    let df = FrameRate::new(30000, 1001);
    assert_eq!((m.len(), r.unresolved.len(), r.sequences.len()), (3, 3, 0));
    assert_eq!(
        (m[0].name.as_str(), m[0].info.start_tc, m[0].info.drop_frame, m[0].info.duration, m[0].info.reel.as_str()),
        ("A001", Some(107_892), true, df.from_frame(1800), "A001R1")
    );
    assert_eq!(
        (m[0].notes.as_str(), m[0].info.camera(), m[0].info.meta["scene"].as_str(), m[0].info.meta["Circled"].as_str()),
        ("good", "Z f", "12", "Yes")
    );
    assert_eq!(
        (m[0].info.has_video(), m[0].info.audio[0].channels, m[1].info.has_video(), m[1].info.audio[0].channels),
        (true, 2, false, 1)
    );
    assert_eq!((m[1].info.start_tc, m[1].info.duration, m[2].info.start_tc), (Some(216_000), df.from_frame(300), None));
    assert!(has(&r.warnings, "do not exist"), "{:?}", r.warnings);
    // what is in the project gets the metadata it lacks and nothing else
    let mut q = Project::default();
    let info = MediaInfo {
        duration: df.from_frame(1800),
        start_tc: Some(107_892),
        tc_rate: Some(df),
        drop_frame: true,
        video: vec![VideoStream { rate: df, ..Default::default() }],
        ..Default::default()
    };
    let id =
        q.add_media(MediaItem { name: "A001_C001.mov".into(), path: "/m/A001_C001.mov".into(), info, offline: true, ..Default::default() });
    q.media_mut(id).unwrap().info.meta.insert("scene".into(), "13".into());
    let r = read(&mut q, ALE.as_bytes(), "ale");
    let m = q.media_item(id).unwrap();
    assert_eq!(
        (r.media_created.len(), r.media_updated, m.info.meta["scene"].as_str(), m.info.camera(), m.notes.as_str(), m.name.as_str()),
        (2, vec![id], "13", "Z f", "good", "A001_C001.mov")
    );
    for bad in ["Heading\nFPS\t25\n", "Column\nName\n\nData\n", "Column\nFoo\n\nData\nx\n"] {
        assert!(import(&mut q, bad.as_bytes(), "ale", &ImportOptions::default()).is_err(), "{bad}");
    }
}
#[test]
fn avid_logs_round_trip() {
    for seed in seeds(60) {
        let mut rng = Rng(seed);
        let (mut p, id) = project(&mut rng, Can { audio: true, mixed_rates: true, ..Can::default() });
        let first = *p.media.keys().next().unwrap();
        let m = p.media_mut(first).unwrap();
        (m.notes, m.info.start_tc, m.info.tc_rate) = ("two\tparts".into(), Some(1000), Some(m.info.video[0].rate));
        m.info.meta.extend([("lens".into(), "50mm".into()), ("MyColumn".into(), "x".into())]);
        let (files, w) = export(&p, id, Format::Ale, &ExportOptions::default()).unwrap();
        let mut q = Project::default();
        let r = read(&mut q, &files[0].1, "ale");
        let used: std::collections::BTreeSet<Id> = p.seq(id).unwrap().tracks().flat_map(|t| &t.clips).map(|c| c.media).collect();
        assert_eq!((r.media_created.len(), has(&w, "tabs and line ends")), (used.len(), used.contains(&first)));
        for (a, b) in used.iter().zip(&r.media_created) {
            let (a, b) = (p.media_item(*a).unwrap(), q.media_item(*b).unwrap());
            assert_eq!(
                (&a.name, &a.path, &a.info.reel, a.info.duration, &a.info.meta, a.notes.replace('\t', " ")),
                (&b.name, &b.path, &b.info.reel, b.info.duration, &b.info.meta, b.notes.clone()),
                "seed {seed}"
            );
            assert_eq!(
                (a.info.start_tc.unwrap_or(0), a.info.drop_frame, a.info.video[0].rate),
                (b.info.start_tc.unwrap(), b.info.drop_frame, b.info.video[0].rate)
            );
        }
    }
}
