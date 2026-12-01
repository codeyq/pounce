mod common;
use common::*;
use pn_interchange::*;
use pn_model::*;
use std::path::PathBuf;

/// A folder of this test run, removed when done.
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("pounce-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir.canonicalize().unwrap())
    }
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, bytes).unwrap();
        p
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0))
    }
}
#[test]
fn timelines_in_bundles() {
    let mut rng = Rng(3);
    let (p, id) = project(&mut rng, Can { audio: true, gaps: true, dissolves: true, markers: true, ..Can::default() });
    let (files, w) = export(&p, id, Format::Otioz, &ExportOptions::default()).unwrap();
    assert!(files.len() == 1 && files[0].0.ends_with(".otioz") && w.iter().any(|w| w.what.contains("does not contain them")));
    let (q, qid, _, _) = round_trip(&p, id, Format::Otioz);
    assert_same(&canonical(&q, qid), &canonical(&p, id), "otioz");
    let dir = Folder::new("otiod");
    let (files, _) = export(&p, id, Format::Otiod, &ExportOptions { name: "b".into(), ..Default::default() }).unwrap();
    assert_eq!(files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["b.otiod/version.txt", "b.otiod/content.otio"]);
    files.iter().for_each(|f| drop(dir.write(&f.0, &f.1)));
    let d = SourceFile::open(&dir.0.join("b.otiod")).unwrap();
    assert_eq!((d.kind.as_str(), d.base_dir), ("otio", dir.0.join("b.otiod")));
    let mut q = Project { default_rate: p.default_rate, ..Default::default() };
    let r = import(&mut q, &d.bytes, &d.kind, &ImportOptions::default()).unwrap();
    assert_same(&canonical(&q, r.sequences[0]), &canonical(&p, id), "otiod");
    assert!(import(&mut q, b"PK\x03\x04 nothing", "otioz", &ImportOptions::default()).is_err());
}
#[test]
fn media_inside_a_bundle() {
    let otio = r#"{"OTIO_SCHEMA":"Timeline.1","name":"t","tracks":{"OTIO_SCHEMA":"Stack.1","children":[{"OTIO_SCHEMA":"Track.1","kind":"Video","children":[{"OTIO_SCHEMA":"Clip.1","name":"a","source_range":{"OTIO_SCHEMA":"TimeRange.1","start_time":{"OTIO_SCHEMA":"RationalTime.1","rate":25.0,"value":0.0},"duration":{"OTIO_SCHEMA":"RationalTime.1","rate":25.0,"value":50.0}},"media_reference":{"OTIO_SCHEMA":"ExternalReference.1","target_url":"media/a%20b.mov"}}]}]}}"#;
    let dir = Folder::new("media");
    dir.write("x.otiod/content.otio", otio.as_bytes());
    let file = dir.write("x.otiod/media/a b.mov", b"not really");
    let d = SourceFile::open(&dir.0.join("x.otiod")).unwrap();
    let mut p = Project::default();
    let o = ImportOptions { base_dir: Some(d.base_dir.clone()), ..Default::default() };
    let r = import(&mut p, &d.bytes, &d.kind, &o).unwrap();
    check(&p);
    assert_eq!((p.media_item(r.media_created[0]).unwrap().path.as_str(), r.unresolved.len()), (file.to_str().unwrap(), 0));
}
#[test]
fn folders_of_final_cut() {
    let mut rng = Rng(5);
    let (p, id) = project(&mut rng, Can { audio: true, gaps: true, ..Can::default() });
    let (files, _) = export(&p, id, Format::Fcpxml, &ExportOptions::default()).unwrap();
    let dir = Folder::new("fcpxmld");
    dir.write("show.fcpxmld/Info.fcpxml", &files[0].1);
    let d = SourceFile::open(&dir.0.join("show.fcpxmld")).unwrap();
    assert_eq!((d.kind.as_str(), &d.bytes), ("fcpxml", &files[0].1));
    let mut q = Project::default();
    assert_eq!(import(&mut q, &d.bytes, &d.kind, &ImportOptions::default()).unwrap().sequences.len(), 1);
    let plain = dir.write("show.srt", b"1\n00:00:01,000 --> 00:00:02,000\nx\n");
    let d = SourceFile::open(&plain).unwrap();
    assert_eq!((d.kind.as_str(), d.base_dir.as_path()), ("srt", dir.0.as_path()));
    assert!(SourceFile::open(&dir.0).unwrap_err().to_string().contains("Info.fcpxml"));
    assert!(SourceFile::open(&dir.0.join("missing.otio")).unwrap_err().to_string().contains("cannot read"));
}
