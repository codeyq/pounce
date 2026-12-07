//! b-mend63, `xchg-edl` ("comments"): what stands behind a `*` and is no word of a list is somebody's: the note of its clip, or of the timeline before the first event.
use pn_base::*;
use pn_interchange::*;
use pn_model::*;

const R: FrameRate = FrameRate::new(25, 1);
fn read(text: &str) -> (Project, Id, Vec<String>) {
    let mut p = Project { default_rate: R, default_chosen: true, ..Default::default() };
    let r = import(&mut p, text.as_bytes(), "edl", &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    (p, r.sequences[0], r.warnings.iter().map(|w| format!("{}: {}", w.what, w.first)).collect())
}
fn notes(p: &Project, s: Id) -> Vec<String> {
    p.seq(s).unwrap().video[0].clips.iter().map(|c| c.note.clone()).collect()
}
#[test]
fn words_of_people_are_kept() {
    let (p, s, said) = read(
        "TITLE: X\n* LOCKED CUT OF 12 MAY\n* COMMENT: reel one\n*\nFCM: NON-DROP FRAME\n\n\
         001  REELA    V     C        01:00:10:00 01:00:12:00 01:00:00:00 01:00:02:00\n* FROM CLIP NAME: A\n*   ask Ann: \"the sky\"  \n*\n* COMMENT: hello\n\n\
         002  REELA    V     C        01:00:12:00 01:00:12:00 01:00:02:00 01:00:02:00\n* goes\n002  REELB    V     D    010 02:00:00:00 02:00:02:00 01:00:02:00 01:00:04:00\n* TO CLIP NAME: B\n* 天空要换\n",
    );
    assert_eq!(p.seq(s).unwrap().notes, "LOCKED CUT OF 12 MAY\nreel one");
    assert_eq!(notes(&p, s), ["ask Ann: \"the sky\"\nhello", "goes\n天空要换"], "{said:?}");
    assert!(!said.iter().any(|w| w.contains("comment")), "nothing of it is left out: {said:?}");
    // and they come back from a list that Pounce writes
    let text = String::from_utf8(export(&p, s, Format::Edl, &ExportOptions::default()).unwrap().0.remove(0).1).unwrap();
    let (q, t, _) = read(&text);
    assert_eq!(notes(&q, t), notes(&p, s), "{text}");
    // a word of a list that is of no event says nothing, and that is said
    let (_, _, said) = read("TITLE: X\n* FROM CLIP NAME: A\n001  REELA    V     C        01:00:10:00 01:00:12:00 01:00:00:00 01:00:02:00\n");
    assert!(said.iter().any(|w| w.contains("comments before the first event")), "{said:?}")
}
