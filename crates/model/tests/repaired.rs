//! Repaired samples know their recording by its number in the project and by what its file holds: the number goes along wherever numbers change, and says nothing
//! in another project.
use pn_base::*;
use pn_model::edit::{self, PasteAttrs};
use pn_model::samples::{Recording, SampleEdit, from_text, recording, to_text};
use pn_model::*;
use std::sync::Arc;

fn media(id: Id, holds: u64) -> MediaItem {
    let a = AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48000, duration: Time::SECOND * 60, ..Default::default() };
    MediaItem { id, name: format!("m{id}"), path: format!("/m{id}-{holds}.wav"), info: MediaInfo { duration: Time::SECOND * 60, fingerprint: holds, audio: vec![a], ..Default::default() }, ..Default::default() }
}
/// A1: clip 30 of medium 7 with repaired samples, clip 31 of medium 8; V1 and A2 with a compound clip (40, 41) of timeline 6, whose sound is repaired too.
fn project() -> Project {
    let mut p = Project { uuid: new_uuid(), next_id: 500, ..Default::default() };
    p.add_media(media(7, 70));
    p.add_media(media(8, 80));
    let fx = |id: Id, of: Recording| {
        let mut e = Effect::new(id, "sample_repair");
        e.params.set_text("edits", &to_text(Some(&of), &[SampleEdit { start: 48_000, channel: 1, values: vec![0.5; 3] }]));
        e
    };
    let c = |id: Id, media: Id, start: i64| Clip { id, media, start: Time::SECOND * start, dur: Time::SECOND * 4, ..Default::default() };
    let t = |id: Id, kind, clips: Vec<Clip>| Arc::new(Track { id, kind, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
    let a = Clip { afx: vec![fx(90, Recording::Media { media: 7, stream: 0, holds: 70 })], ..c(30, 7, 0) };
    let inside = |id: Id| Clip { kind: ClipKind::Compound, sequence: 6, ..c(id, 0, 10) };
    let sound = Clip { afx: vec![fx(91, Recording::Inside { timeline: 6, angle: None })], ..inside(41) };
    let s = Sequence { id: 5, rate: FrameRate::new(25, 1), width: 64, height: 64, video: vec![t(10, TrackKind::Video, vec![inside(40)])], audio: vec![t(20, TrackKind::Audio, vec![a, c(31, 8, 4)]), t(21, TrackKind::Audio, vec![sound])], ..Default::default() };
    let q = Sequence { id: 6, name: "inner".into(), rate: FrameRate::new(25, 1), width: 64, height: 64, audio: vec![t(22, TrackKind::Audio, vec![c(50, 8, 0)])], ..Default::default() };
    p.sequences.insert(5, Arc::new(s));
    p.sequences.insert(6, Arc::new(q));
    p.active_sequence = 5;
    p
}
fn clip(p: &Project, s: Id, id: Id) -> Arc<Clip> {
    p.seq(s).unwrap().clip(id).unwrap().clone()
}
/// The repairs of a clip are of what it plays, and they are there.
#[track_caller]
fn of_it(p: &Project, c: &Clip) -> bool {
    let t = c.afx[0].params.text("edits");
    assert_eq!(from_text(t).len(), 1);
    recording(t).unwrap().is(&Recording::of(p, c).unwrap())
}
#[test]
fn numbers_that_change_are_followed() {
    let mut p = project();
    assert!(of_it(&p, &clip(&p, 5, 30)) && of_it(&p, &clip(&p, 5, 41)));
    merge::shift_ids(&mut p, 1000);
    let (a, b) = (clip(&p, 1005, 1030), clip(&p, 1005, 1041));
    assert!(of_it(&p, &a) && of_it(&p, &b));
    // (by its number, not by its file alone)
    assert!(matches!(recording(a.afx[0].params.text("edits")), Some(Recording::Media { media: 1007, .. })), "{:?}", recording(a.afx[0].params.text("edits")));
    // one item takes the place of another
    merge::redirect_media(&mut p, &[(1007, 1008)].into());
    assert!(matches!(recording(clip(&p, 1005, 1030).afx[0].params.text("edits")), Some(Recording::Media { media: 1008, .. })));
    // a copy of the timeline inside
    let mut p = project();
    edit::duplicate_sequence(&mut p, 5, "other").unwrap();
    let out = edit::split_nested(&mut p, 5, &[40, 41], "").unwrap();
    assert!(!out.clips.is_empty());
    let c = clip(&p, 5, 41);
    assert!(c.sequence != 6 && of_it(&p, &c), "{}", c.sequence);
}
#[test]
fn numbers_of_another_project_say_nothing() {
    let p = project();
    let payload = edit::copy_clips(&p, 5, &[30]).unwrap();
    // there medium 7 is another recording
    let other = |holds: u64| {
        let mut q = project();
        q.media_mut(7).unwrap().info.fingerprint = holds;
        q.clip_mut(5, 30).unwrap().afx.clear();
        q
    };
    let what = PasteAttrs { afx: true, ..Default::default() };
    for chosen in [false, true] {
        let paste = |q: &mut Project| match chosen {
            false => edit::paste_attributes(q, 5, &payload, &[30], &what).unwrap(),
            true => edit::paste_chosen(q, 5, &payload, &[30], &edit::Attributes { attrs: what, ..Default::default() }).unwrap(),
        };
        let mut q = other(99);
        paste(&mut q);
        assert!(!of_it(&q, &clip(&q, 5, 30)), "{chosen}");
        // and where it is the same one it is known by what it holds
        let mut q = other(70);
        paste(&mut q);
        assert!(of_it(&q, &clip(&q, 5, 30)), "{chosen}");
    }
    // at home by its number, also when another file was linked to it
    let mut q = p.clone();
    q.media_mut(7).unwrap().info.fingerprint = 99;
    q.clip_mut(5, 31).unwrap().media = 7;
    edit::paste_attributes(&mut q, 5, &payload, &[31], &what).unwrap();
    assert!(of_it(&q, &clip(&q, 5, 31)));
}
