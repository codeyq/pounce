//! Media of a document: in the project, on disk, or offline.
mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use std::path::{Path, PathBuf};

const R: FrameRate = FrameRate::new(25, 1);
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("pounce-match-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir.canonicalize().unwrap())
    }
    fn file(&self, name: &str) -> String {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, name).unwrap();
        p.to_string_lossy().into_owned()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0))
    }
}
fn info(frames: i64, tc: Option<i64>, reel: &str) -> MediaInfo {
    let v = VideoStream { rate: R, frames, width: 1920, height: 1080, duration: R.from_frame(frames), ..Default::default() };
    MediaInfo {
        duration: R.from_frame(frames),
        video: vec![v],
        start_tc: tc,
        tc_rate: tc.map(|_| R),
        reel: reel.into(),
        ..Default::default()
    }
}
fn add(p: &mut Project, path: &str, i: MediaInfo) -> Id {
    p.add_media(MediaItem { name: file_name(path).into(), path: path.into(), info: i, offline: true, ..Default::default() })
}
/// An xmeml document with one clip of 50 frames from frame 100 of a file of 1000 frames.
fn xmeml(url: &str, tc: &str) -> String {
    let rate = "<rate><timebase>25</timebase><ntsc>FALSE</ntsc></rate>";
    let tc = if tc.is_empty() {
        String::new()
    } else {
        format!("<timecode>{rate}<string>{tc}</string><displayformat>NDF</displayformat></timecode>")
    };
    format!(
        "<xmeml version='5'><sequence><name>s</name>{rate}<media><video><format><samplecharacteristics><width>1920</width><height>1080</height></samplecharacteristics></format><track><clipitem><name>a</name>{rate}<start>0</start><end>50</end><in>100</in><out>150</out><file id='f'><name>{}</name><pathurl>{url}</pathurl>{rate}<duration>1000</duration>{tc}<media><video/></media></file></clipitem></track></video></media></sequence></xmeml>",
        file_name(url)
    )
}
fn run(p: &mut Project, doc: &str, o: &ImportOptions) -> (ImportReport, Id, i64) {
    let r = import(p, doc.as_bytes(), "", o).unwrap_or_else(|e| panic!("{e:#}"));
    check(p);
    let c = p.seq(r.sequences[0]).unwrap().video[0].clips[0].clone();
    (r, c.media, R.to_frame_round(c.src_in))
}
fn has(r: &ImportReport, what: &str) -> bool {
    r.warnings.iter().any(|w| w.what.contains(what))
}
#[test]
fn in_the_project() {
    let o = ImportOptions::default();
    let mut p = Project { default_rate: R, ..Default::default() };
    let here = add(&mut p, "/v/day 1/a.mov", info(1000, None, ""));
    let twin = add(&mut p, "/v/day 2/a.mov", info(1000, None, ""));
    // by path, percent-encoded
    assert_eq!(run(&mut p.clone(), &xmeml("file://localhost/v/day%202/a.mov", ""), &o).1, twin);
    // elsewhere: both fit, the first is taken and said
    let (r, id, _) = run(&mut p.clone(), &xmeml("file:///old/a.mov", ""), &o);
    assert!(id == here && has(&r, "match equally") && r.media_created.is_empty());
    // the length decides
    p.media_mut(here).unwrap().info = info(60, None, "");
    let (r, id, _) = run(&mut p.clone(), &xmeml("file:///old/a.mov", ""), &o);
    assert!(id == twin && !has(&r, "match equally"));
    // no length fits: offline, with what the document says
    p.media_mut(twin).unwrap().info = info(90, None, "");
    let mut q = p.clone();
    let (r, id, src) = run(&mut q, &xmeml("file:///old/a.mov", "01:00:00:00"), &o);
    let m = q.media_item(id).unwrap();
    assert_eq!((r.media_created.as_slice(), r.unresolved[0].media, m.path.as_str(), src), (&[id][..], id, "/old/a.mov", 100));
    assert_eq!((m.offline, m.info.duration, m.info.start_tc, m.info.video[0].width), (true, R.from_frame(1000), Some(90_000), 0));
    // the same name without an extension, in another case
    let mut q = Project { default_rate: R, ..Default::default() };
    let id = add(&mut q, "/v/A.MXF", info(1000, None, ""));
    assert_eq!(run(&mut q, &xmeml("file:///old/a", ""), &o).1, id);
}
#[test]
fn another_cut_of_the_same_original() {
    // the project's file starts 40 frames later than the one of the document
    let mut p = Project { default_rate: R, ..Default::default() };
    let id = add(&mut p, "/trimmed/a.mov", info(960, Some(90_040), ""));
    let (_, m, src) = run(&mut p, &xmeml("file:///full/a.mov", "01:00:00:00"), &ImportOptions::default());
    assert_eq!((m, src), (id, 60));
    // found by its path it is the same file, whatever the timecodes say
    let mut p = Project { default_rate: R, ..Default::default() };
    let id = add(&mut p, "/full/a.mov", info(960, Some(90_040), ""));
    let (_, m, src) = run(&mut p, &xmeml("file:///full/a.mov", "01:00:00:00"), &ImportOptions::default());
    assert_eq!((m, src), (id, 100));
}
#[test]
fn reels() {
    let edl = |reel: &str, tc: &str| {
        format!("TITLE: t\nFCM: NON-DROP FRAME\n001  {reel} V C {tc}:00:00:00 {tc}:00:02:00 01:00:00:00 01:00:02:00\n")
    };
    let mut p = Project { default_rate: R, ..Default::default() };
    let one = add(&mut p, "/v/A001C001_240101_R1AB.mov", info(2500, Some(90_000 - 250), "A001C001_240101_R1AB"));
    let two = add(&mut p, "/v/A001C002_240101_R1AB.mov", info(2500, Some(900_000 - 25), "A001C002_240101_R1AB"));
    let o = ImportOptions::default();
    // the name is cut to eight characters; the timecode must lie inside
    assert_eq!(run(&mut p.clone(), &edl("A001C001", "01"), &o).1, one);
    let (_, id, src) = run(&mut p.clone(), &edl("A001C002", "10"), &o);
    assert_eq!((id, src), (two, 25));
    let mut q = p.clone();
    let (r, _, _) = run(&mut q, &edl("A001C002", "11"), &o);
    assert_eq!((r.unresolved.len(), r.unresolved[0].name.as_str()), (1, "A001C002"));
}
#[test]
fn on_disk() {
    let dir = Folder::new("disk");
    let (a, b) = (dir.file("one/reel 1/a.mov"), dir.file("two/reel 2/a.mov"));
    dir.file(".hidden/a.mov");
    let mut p = Project { default_rate: R, ..Default::default() };
    // where the document says
    let url = format!("file://{}", b.replace(' ', "%20"));
    let (r, id, _) = run(&mut p.clone(), &xmeml(&url, ""), &ImportOptions::default());
    assert!(r.unresolved.is_empty() && r.media_created == [id] && has(&r, "not probed"));
    // below a search folder: the path that agrees furthest from its end
    let roots = || ImportOptions { search_roots: vec![dir.0.clone()], ..Default::default() };
    let mut q = p.clone();
    let (r, id, _) = run(&mut q, &xmeml("file:///Volumes/Old/reel%202/a.mov", ""), &roots());
    assert!(q.media_item(id).unwrap().path == b && !has(&r, "match equally"));
    let mut q = p.clone();
    let (r, id, _) = run(&mut q, &xmeml("file:///Volumes/Old/a.mov", ""), &roots());
    assert!(q.media_item(id).unwrap().path == a && has(&r, "several files match equally"));
    // what the caller reads from the files decides
    let probe = |f: &Path| if f.to_string_lossy().contains("reel 2") { Ok(info(1000, Some(5), "R2")) } else { Ok(info(10, None, "")) };
    let mut q = p.clone();
    let (r, id, _) = run(&mut q, &xmeml("file:///Volumes/Old/a.mov", ""), &ImportOptions { probe: Some(&probe), ..roots() });
    assert!(q.media_item(id).unwrap().path == b && q.media_item(id).unwrap().info == info(1000, Some(5), "R2") && r.unresolved.is_empty());
    // a file that cannot be read keeps what the document says
    let broken = |_: &Path| -> Result<MediaInfo> { bail!("damaged") };
    let mut q = p.clone();
    let (r, id, _) = run(&mut q, &xmeml(&url, ""), &ImportOptions { probe: Some(&broken), ..Default::default() });
    assert!(has(&r, "could not be probed") && q.media_item(id).unwrap().info.duration == R.from_frame(1000));
    // the item already there under another spelling
    let link = dir.0.join("link.mov");
    std::os::unix::fs::symlink(&a, &link).unwrap();
    let id = add(&mut p, &link.to_string_lossy(), info(1000, None, ""));
    assert_eq!(run(&mut p.clone(), &xmeml(&format!("file://{}", a.replace(' ', "%20")), ""), &ImportOptions::default()).1, id);
    // relative to the document
    let mut q = p.clone();
    let o = ImportOptions { base_dir: Some(dir.0.join("one")), ..Default::default() };
    let (_, id, _) = run(&mut q, &xmeml("reel%201/a.mov", ""), &o);
    assert!(std::fs::canonicalize(&q.media_item(id).unwrap().path).unwrap() == Path::new(&a));
    let r = run(
        &mut p.clone(),
        &xmeml("file:///x/none.mov", ""),
        &ImportOptions { search_roots: vec![dir.0.join("missing")], ..Default::default() },
    )
    .0;
    assert!(has(&r, "cannot be read") && r.unresolved.len() == 1);
}
#[test]
fn large_documents() {
    // thousands of sources in a project of thousands of media: every one finds its own
    let mut p = Project { default_rate: R, ..Default::default() };
    let n = 4000;
    let ids: Vec<Id> = (0..n).map(|i| add(&mut p, &format!("/v/clip {i:04}.mov"), info(1000, None, ""))).collect();
    let text: String = (0..n).map(|i| format!("{i},clip {i:04}.mov,V1,00:00:00:00,00:00:01:00\n")).collect();
    let r = import(&mut p, format!("#,Name,Track,Source In,Source Out\n{text}").as_bytes(), "csv", &ImportOptions::default()).unwrap();
    check(&p);
    let got: Vec<Id> = p.seq(r.sequences[0]).unwrap().video[0].clips.iter().map(|c| c.media).collect();
    assert_eq!(got, ids);
}

/// Every Sony card begins with C0001.MP4 (B-33): what `doc` uses is written in each format and read into a project that has `there`.
/// Returns which of them the clip uses (None: an offline item of its own) and what was said.
fn card(f: Format, doc: &(&str, MediaInfo), there: &[(&str, MediaInfo)]) -> (Option<usize>, i64, ImportReport) {
    let mut a = Project { default_rate: R, ..Default::default() };
    let m = add(&mut a, doc.0, doc.1.clone());
    let s = pn_model::edit::new_sequence(&mut a, "S", R, 1920, 1080, 1, 0).unwrap();
    let c = Clip { id: a.new_id(), name: "shot".into(), media: m, dur: R.from_frame(100), src_in: R.from_frame(125), ..Default::default() };
    let t = a.seq(s).unwrap().video[0].id;
    a.track_mut(s, t).unwrap().clips.push(std::sync::Arc::new(c));
    let (files, _) = export(&a, s, f, &ExportOptions::default()).unwrap();
    let mut b = Project { default_rate: R, ..Default::default() };
    let ids: Vec<Id> = there.iter().map(|(p, i)| add(&mut b, p, i.clone())).collect();
    let r = import(&mut b, &files[0].1, f.id(), &ImportOptions::default()).unwrap();
    check(&b);
    let c = &b.seq(r.sequences[0]).unwrap().video[0].clips[0];
    (ids.iter().position(|i| *i == c.media), R.to_frame_round(c.src_in), r)
}
const H: i64 = 25 * 3600;
fn sized(i: MediaInfo, w: u32, h: u32) -> MediaInfo {
    let mut i = i;
    (i.video[0].width, i.video[0].height) = (w, h);
    i
}
#[test]
fn the_name_is_not_the_recording() {
    let (a, b) = ("/Volumes/CARD A/C0001.MP4", "/Volumes/CARD B/C0001.MP4");
    let doc = (b, sized(info(1500, Some(14 * H), ""), 3840, 2160));
    for f in [Format::Otio, Format::Fcpxml, Format::Xmeml, Format::Edl] {
        // the other card: timecode, length and size contradict
        let (hit, _, r) = card(f, &doc, &[(a, info(7500, Some(9 * H), ""))]);
        assert_eq!((hit, r.unresolved.len()), (None, 1), "{f:?} {:?}", r.warnings);
        assert!(f == Format::Edl || has(&r, "another recording"), "{f:?} {:?}", r.warnings);
        // the timecode alone contradicts, whatever else agrees
        let (hit, _, r) = card(f, &doc, &[(a, sized(info(1500, Some(9 * H), ""), 3840, 2160))]);
        assert_eq!((hit, r.unresolved.len()), (None, 1), "{f:?} {:?}", r.warnings);
        // the right one of several, wherever it stands in the list
        let right = || ("/Volumes/BACKUP/C0001.MP4", sized(info(1500, Some(14 * H), ""), 3840, 2160));
        let wrong = || (a, sized(info(1500, Some(9 * H), ""), 3840, 2160));
        for (list, at) in [(vec![wrong(), right()], 1), (vec![right(), wrong()], 0)] {
            let (hit, at_frame, r) = card(f, &doc, &list);
            assert_eq!((hit, at_frame, r.unresolved.len()), (Some(at), 125, 0), "{f:?} {:?}", r.warnings);
            assert!(!has(&r, "by its name alone") && !has(&r, "match equally"), "{f:?} {:?}", r.warnings);
        }
        // a proxy: another size, the same clock
        assert_eq!(card(f, &doc, &[(a, info(1500, Some(14 * H), ""))]).0, Some(0), "{f:?}");
        // a piece of the original that starts 3 s in holds the range at another place
        let (hit, at_frame, r) = card(f, &doc, &[(a, sized(info(200, Some(14 * H + 75), ""), 3840, 2160))]);
        assert_eq!((hit, at_frame), (Some(0), 50), "{f:?} {:?}", r.warnings);
    }
}
#[test]
fn without_a_timecode() {
    let (a, b) = ("/Volumes/CARD A/C0001.MP4", "/Volumes/CARD B/C0001.MP4");
    for f in [Format::Otio, Format::Fcpxml, Format::Xmeml] {
        let doc = (b, sized(info(1500, None, ""), 3840, 2160));
        let hit = |there: MediaInfo| card(f, &doc, &[(a, there)]);
        // another length
        for other in [info(7500, None, ""), sized(info(7500, None, ""), 3840, 2160)] {
            let (m, _, r) = hit(other);
            assert_eq!((m, r.unresolved.len()), (None, 1), "{f:?} {:?}", r.warnings);
        }
        // half a second, as between a container and its picture: used, and said
        let (m, _, r) = hit(sized(info(1512, None, ""), 3840, 2160));
        assert!(m == Some(0) && has(&r, "by its name alone"), "{f:?} {m:?} {:?}", r.warnings);
        // the same length is more than a name; 00:00:00:00 is no timecode
        for tc in [None, Some(0)] {
            let (m, _, r) = hit(info(1500, tc, ""));
            assert!(m == Some(0) && !has(&r, "by its name alone"), "{f:?} {tc:?} {m:?} {:?}", r.warnings);
        }
        // a document with a timecode and a file that lost it
        let (m, _, r) = card(f, &(b, info(1500, Some(14 * H), "")), &[(a, info(1500, None, ""))]);
        assert_eq!((m, r.unresolved.len()), (Some(0), 0), "{f:?} {:?}", r.warnings);
    }
}
