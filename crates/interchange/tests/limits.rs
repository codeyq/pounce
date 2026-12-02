//! A document may say what no project can hold: it comes in by the rules of opening, and what was put right is said (I-5).
use pn_base::*;
use pn_interchange::{ExportOptions, Format, ImportOptions, Outcome, export, import};
use pn_model::serialize::{project_bytes, project_from_str};
use pn_model::*;

fn back(p: &Project) {
    let text = project_bytes(p, None).unwrap();
    let q = project_from_str(&text, None).unwrap();
    assert_eq!((q.foreign.repairs().to_vec(), project_bytes(&q, None).unwrap() == text), (vec![], true));
}
#[test]
fn what_no_project_can_hold_is_put_right_and_said() {
    let long = "x".repeat(9000);
    let edl = |title: &str, name: &str| format!("TITLE: {title}\nFCM: NON-DROP FRAME\n\n001  AX       V     C        00:00:00:00 00:00:02:00 01:00:00:00 01:00:02:00\n* FROM CLIP NAME: {name}\n");
    for (title, name, said) in [("a", "b", false), (&long, "b", true), ("a", &long, true)] {
        let mut p = Project::default();
        let o = ImportOptions { rate: Some(FrameRate::new(25, 1)), ..Default::default() };
        let r = import(&mut p, edl(title, name).as_bytes(), "edl", &o).unwrap();
        let repaired: Vec<_> = r.warnings.iter().filter(|w| w.outcome == Outcome::Repaired && w.first.contains("9000 bytes, 4096 are left")).collect();
        assert_eq!(!repaired.is_empty(), said, "{:?}", r.warnings);
        assert_eq!(r.sequences.len(), 1);
        back(&p);
        // and the edit that brings it in is accepted
        let d = Document::new(Project::default());
        d.edit("Import", "", |x| { *x = p.clone(); Ok(()) }).unwrap();
    }
}
/// A multicam clip that plays another track than the first one of its angle, or all of them: what cannot be written is said, and no number of a track is
/// made of it.
#[test]
fn recorded_tracks_of_multicam_clips() {
    for stream in [0, 1, ALL_STREAMS] {
        let rate = FrameRate::new(25, 1);
        let mut p = Project { default_rate: rate, ..Default::default() };
        let dur = Time::from_secs(4.0);
        let one = AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() };
        let m = p.add_media(MediaItem { name: "a.mov".into(), path: "/x/a.mov".into(), info: MediaInfo { duration: dur, audio: vec![one.clone(), one], ..Default::default() }, ..Default::default() });
        let place = |id, kind| Clip { id, kind, dur, name: "cam".into(), ..Default::default() };
        let track = |id, c: Clip| std::sync::Arc::new(Track { id, kind: TrackKind::Audio, clips: vec![std::sync::Arc::new(c)], ..Default::default() });
        let inner = p.add_sequence(Sequence { name: "mc".into(), rate, multicam: true, audio: vec![track(500, Clip { media: m, ..place(501, ClipKind::Media) })], ..Default::default() });
        let s = p.add_sequence(Sequence { name: "s".into(), rate, audio: vec![track(600, Clip { sequence: inner, stream, ..place(601, ClipKind::Multicam) })], ..Default::default() });
        p.next_id = 1000;
        for f in [Format::Fcpxml, Format::Xmeml, Format::Otio, Format::ClipCsv] {
            let (files, w) = export(&p, s, f, &ExportOptions::default()).unwrap();
            let said = w.iter().any(|w| w.what.contains("recorded tracks of multicam clips"));
            assert_eq!(said, stream != 0 && f != Format::ClipCsv, "{f:?}, {stream}: {w:?}");
            let text = String::from_utf8_lossy(&files[0].1).to_string();
            // (an OTIO file keeps our own clip beside its fields)
            assert!(f == Format::Otio || !text.contains("429496729"), "{f:?}: {text}");
            if f == Format::Xmeml {
                let index: Vec<&str> = text.split("<trackindex>").skip(1).filter_map(|x| x.split('<').next()).collect();
                assert!(index.iter().all(|i| ["1", "2"].contains(i)), "{stream}: {index:?}");
            }
        }
    }
}
