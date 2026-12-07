//! xchg-jianying: drafts of JianYing and CapCut in plain JSON. The drafts here were written for these tests after what the fields are called and hold; there is
//! none of the program itself.
mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const WIDE: &str = include_str!("jianying/wide.json");
const TALL: &str = include_str!("jianying/tall.json");

fn project() -> Project {
    Project { default_rate: FrameRate::new(25, 1), default_w: 1920, default_h: 1080, ..Default::default() }
}
fn read_in(text: &str, o: &ImportOptions) -> (Project, ImportReport) {
    let mut p = project();
    let r = import(&mut p, text.as_bytes(), "jianying", o).unwrap();
    check(&p);
    (p, r)
}
fn read(text: &str) -> (Project, ImportReport) {
    read_in(text, &ImportOptions::default())
}
fn main_of<'p>(p: &'p Project, r: &ImportReport) -> &'p Sequence {
    assert_eq!(r.sequences.len(), 1);
    p.seq(r.sequences[0]).unwrap()
}
fn s(x: f64) -> Time {
    Time::from_secs(x)
}
/// (start, end, source in, speed) in seconds.
fn place(c: &Clip) -> (f64, f64, f64, f64) {
    let r = |x: f64| (x * 1000.0).round() / 1000.0;
    (r(c.start.secs()), r(c.end().secs()), r(c.src_in.secs()), r(c.speed))
}
fn v(c: &Clip, id: &str) -> [f32; 4] {
    c.video.value(schemas::clip_video(), id, c.key_origin)
}
fn t(c: &Clip, id: &str) -> [f32; 4] {
    c.gen_params.value(schemas::title(), id, Time::ZERO)
}
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.02
}
fn said(r: &ImportReport, part: &str) -> bool {
    r.warnings.iter().any(|w| w.to_string().contains(part))
}

#[test]
fn tracks_and_cuts() {
    let (p, r) = read(WIDE);
    let q = main_of(&p, &r);
    assert_eq!((q.width, q.height, q.rate), (1920, 1080, FrameRate::new(30, 1)));
    // two of pictures, one of titles; their sound and two of sound; captions
    assert_eq!((q.video.len(), q.audio.len(), q.subs.len()), (3, 4, 1));
    let row: Vec<_> = q.video[0].clips.iter().map(|c| place(c)).collect();
    assert_eq!(row, [(0.0, 5.0, 1.0, 1.0), (5.0, 9.0, 10.0, 2.0), (9.0, 12.0, 0.0, 1.0), (12.0, 15.0, 0.0, 1.0), (15.0, 21.0, 0.0, 1.0)]);
    assert_eq!(q.video[1].name, "画中画");
    let name = |c: &Clip| p.media_item(c.media).map(|m| m.name.clone()).unwrap_or_default();
    assert_eq!(q.video[0].clips[..4].iter().map(|c| name(c)).collect::<Vec<_>>(), ["a.mp4", "b.mp4", "c.mov", "p.jpg"]);
    // the clip that is hidden is disabled, no other
    assert_eq!(q.tracks().flat_map(|t| &t.clips).filter(|c| !c.enabled).map(|c| c.start.secs()).collect::<Vec<_>>(), [8.0, 8.0]);
    // one file is one medium, however often it is used
    assert_eq!(p.media.values().filter(|m| m.name == "a.mp4").count(), 1);
    assert!(p.media.values().find(|m| m.name == "p.jpg").unwrap().info.is_still());
    assert_eq!(q.markers.iter().map(|m| (m.t.secs(), m.name.as_str(), m.color)).collect::<Vec<_>>(), [(3.0, "这里", LabelColor::Orange)]);
    // a draft inside of it is a timeline of its own
    let c = &q.video[0].clips[4];
    assert_eq!(c.kind, ClipKind::Compound);
    let inner = p.seq(c.sequence).unwrap();
    assert_eq!((inner.width, inner.video[0].clips.iter().map(|c| place(c)).collect::<Vec<_>>()), (1280, vec![(0.0, 6.0, 2.0, 1.0)]));
    // what is not taken over is said
    for part in ["stickers", "effect '晴空'", "effect '向下甩出'"] {
        assert!(said(&r, part), "{part}: {:?}", r.warnings);
    }
}
#[test]
fn speeds() {
    let (p, r) = read(WIDE);
    let q = main_of(&p, &r);
    let c = &q.video[1].clips[1];
    // a curve: 12.5 s of the source in 10 s, twice as fast in its first half
    let at = |t: f64| c.source_time(s(8.0 + t)).secs();
    assert!((at(0.0) - 2.0).abs() < 0.01 && (at(9.999) - 14.5).abs() < 0.05, "{} {}", at(0.0), at(9.999));
    let (early, late) = ((at(2.0) - at(1.0)), (at(9.0) - at(8.0)));
    assert!((early / late - 2.5).abs() < 0.05, "{early} {late}");
    // backwards and slow
    let c = &q.video[1].clips[2];
    assert_eq!((place(c), c.reverse), ((18.0, 20.0, 4.0, 0.5), true));
    assert!(c.source_time(s(18.0)) > c.source_time(s(19.9)));
    // what is shown counts, not what is said beside it
    let mut d: Value = serde_json::from_str(WIDE).unwrap();
    d["materials"]["speeds"][1]["speed"] = json!(7.0);
    let (p, r) = read(&d.to_string());
    assert_eq!(place(&main_of(&p, &r).video[0].clips[1]).3, 2.0);
}
#[test]
fn transitions() {
    let (p, r) = read(WIDE);
    let q = main_of(&p, &r);
    let cuts: Vec<_> = q.video[0].clips.iter().map(|c| c.head.as_ref().map(|t| (t.kind.as_str(), (t.dur.secs() * 30.0).round(), t.align))).collect();
    // (half of 15 frames is no frame)
    assert_eq!(cuts[1].map(|x| x.0), Some("cross_dissolve"));
    assert!((15.0..=16.0).contains(&cuts[1].unwrap().1), "{cuts:?}");
    assert_eq!(cuts[2], Some(("dip_to_color", 30.0, 0.5)));
    assert!(cuts[0].is_none() && cuts[3].is_none() && cuts[4].is_none());
    // black, not white
    let tr = q.video[0].clips[2].head.as_ref().unwrap();
    assert_eq!(tr.params.value(schemas::transition("dip_to_color").unwrap(), "color", Time::ZERO)[..3], [0.0; 3]);
    // two that share time meet in its middle; one that is only like ours says so
    let (p, r) = read(TALL);
    let q = main_of(&p, &r);
    assert_eq!(q.video[0].clips.iter().map(|c| place(c)).collect::<Vec<_>>(), [(0.0, 2.8, 0.0, 1.0), (2.8, 6.0, 5.2, 1.0)]);
    assert_eq!(q.video[0].clips[1].head.as_ref().map(|t| t.kind.as_str()), Some("wipe"));
    assert!(said(&r, "the nearest known one is used ('向左擦除'"), "{:?}", r.warnings);
}
#[test]
fn places_sizes_and_keys() {
    let (p, r) = read(WIDE);
    let q = main_of(&p, &r);
    let row = &q.video[0].clips;
    // half of half of the frame to the right, a quarter of half of it down
    assert_eq!((v(&row[1], "position")[..2].to_vec(), v(&row[1], "zoom")[..2].to_vec(), v(&row[1], "rotation")[0]), (vec![480.0, 135.0], vec![1.5, 1.5], 30.0));
    assert_eq!((v(&row[2], "opacity")[0], v(&row[2], "flip_h")[0], v(&row[2], "flip_v")[0]), (50.0, 1.0, 0.0));
    let k = |id: &str, t: f64| row[3].video.value(schemas::clip_video(), id, s(t));
    assert_eq!((k("position", 0.0)[..2].to_vec(), k("position", 3.0)[..2].to_vec()), (vec![-480.0, 0.0], vec![480.0, -540.0]));
    assert!(near(k("zoom", 1.5)[0], 1.5) && near(k("opacity", 0.5)[0], 50.0) && near(k("opacity", 2.0)[0], 100.0));
    // a quarter of a picture fills the frame: twice as large, its middle in the middle
    let c = &q.video[1].clips[0];
    assert_eq!(v(c, "crop"), [0.0, 960.0, 0.0, 540.0]);
    assert_eq!((v(c, "zoom")[..2].to_vec(), v(c, "position")[..2].to_vec()), (vec![2.0, 2.0], vec![960.0, 540.0]));
    let blend = v(c, "blend")[0] as usize;
    assert_eq!(schemas::BLEND_MODES[blend], "screen");
    assert_eq!(c.fade_in, s(0.5));
    // (nothing that nobody has set)
    assert!(row[0].video.is_empty(), "{:?}", row[0].video);
}
#[test]
fn sound() {
    let (p, r) = read(WIDE);
    let q = main_of(&p, &r);
    let vol = |c: &Clip, t: Time| c.audio.value(schemas::clip_audio(), "volume", t)[0];
    // the sound of the pictures, linked to them; what has none has none
    assert_eq!(q.audio[0].clips.iter().map(|c| place(c)).collect::<Vec<_>>(), [(0.0, 5.0, 1.0, 1.0), (5.0, 9.0, 10.0, 2.0), (15.0, 21.0, 0.0, 1.0)]);
    for a in &q.audio[0].clips {
        let v = q.video[0].clips.iter().find(|v| v.start == a.start).unwrap();
        assert!(a.link != 0 && a.link == v.link && (a.media, a.sequence) == (v.media, v.sequence));
    }
    assert!(near(vol(&q.audio[0].clips[1], Time::ZERO), -6.02) && near(vol(&q.audio[0].clips[0], Time::ZERO), 0.0));
    // a track that is silent there is silent here, and its pictures are seen
    assert_eq!(q.audio.iter().map(|t| t.muted).collect::<Vec<_>>(), [false, true, false, true]);
    assert!(q.video.iter().all(|t| !t.muted));
    let m = &q.audio[2].clips[0];
    assert_eq!((place(m), m.fade_in, m.fade_out), ((0.0, 20.0, 5.0, 1.0), s(1.0), s(2.0)));
    assert!(near(vol(m, Time::ZERO), -12.04));
    let k = &q.audio[3].clips[0];
    assert!(near(vol(k, Time::ZERO), 0.0) && near(vol(k, s(1.0)), -6.02) && q.audio[3].name == "旁白");
}
#[test]
fn text() {
    let (p, r) = read(WIDE);
    let q = main_of(&p, &r);
    let row = &q.video[2].clips;
    assert_eq!(row.iter().map(|c| (c.kind, c.start.secs(), c.dur.secs(), c.gen_params.text("text"))).collect::<Vec<_>>(), [(ClipKind::Title, 1.0, 3.0, "片头标题"), (ClipKind::Title, 6.0, 2.0, "红绿")]);
    let c = &row[0];
    assert_eq!((t(c, "color"), t(c, "weight")[0], t(c, "size")[0]), ([1.0, 0.5, 0.0, 1.0], 700.0, 15.0 * 12.0 * 2.0));
    assert!(t(c, "stroke_width")[0] > 0.0 && t(c, "stroke_color") == [0.0, 0.0, 0.0, 1.0]);
    // up by a quarter of the frame, as large as its letters are
    assert_eq!((v(c, "position")[..2].to_vec(), v(c, "zoom")[..2].to_vec()), (vec![0.0, -270.0], vec![1.0, 1.0]));
    let fade = schemas::title().def("anim_in").unwrap().choices.iter().position(|x| *x == "fade").unwrap();
    assert_eq!((t(c, "anim_in")[0] as usize, t(c, "anim_in_dur")[0]), (fade, 0.5));
    // a part that looks otherwise
    let x = &row[1].runs;
    assert_eq!((x.len(), x[0].from, x[0].to, x[0].size, x[0].color), (1, 1, 2, Some(2.0), Some([0.0, 1.0, 0.0, 1.0])));
    // captions are captions: one look for all, and what one has of its own
    let l = &q.subs[0];
    assert_eq!(l.clips.iter().map(|c| (c.start.secs(), c.end().secs(), c.gen_params.text("text"))).collect::<Vec<_>>(), [(0.0, 2.0, "第一句字幕"), (2.0, 4.0, "第二句字幕"), (4.0, 6.0, "第三句，黄色")]);
    let style = |id: &str| l.style.value(schemas::title(), id, Time::ZERO);
    assert_eq!((style("size")[0], style("position")[1], style("color")), (60.0, 0.9, [1.0; 4]));
    assert_eq!(l.clips[1].gen_params.iter().map(|p| p.id.to_string()).collect::<Vec<_>>(), ["text"]);
    assert_eq!((t(&l.clips[2], "color"), t(&l.clips[2], "position")[1]), ([1.0, 1.0, 0.0, 1.0], 0.8));
    // the form before
    let (p, r) = read(TALL);
    let q = main_of(&p, &r);
    let c = &q.video[1].clips[0];
    assert_eq!((q.width, q.height, c.gen_params.text("text"), t(c, "size")[0]), (1080, 1920, "你好，世界", 96.0));
    assert!(near(t(c, "color")[1], 0.8706) && t(c, "color")[2] == 0.0);
}
/// A folder of a draft with files, in a folder of this test.
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Folder {
        let d = std::env::temp_dir().join(format!("pounce-jianying-{}-{name}", std::process::id()));
        std::fs::create_dir_all(d.join("周末/materials")).unwrap();
        std::fs::create_dir_all(d.join("elsewhere")).unwrap();
        Folder(d)
    }
    fn draft(&self) -> PathBuf {
        self.0.join("周末")
    }
    fn put(&self, f: &str, b: &[u8]) -> PathBuf {
        let p = self.0.join(f);
        std::fs::write(&p, b).unwrap();
        p
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn open(path: &Path, search: &[PathBuf], seen: &std::cell::RefCell<Vec<PathBuf>>) -> Result<(Project, ImportReport)> {
    let f = SourceFile::open(path)?;
    let probe = |p: &Path| {
        seen.borrow_mut().push(p.to_path_buf());
        Ok(MediaInfo { duration: Time::from_secs(20.0), video: vec![VideoStream { width: 1920, height: 1080, rate: FrameRate::new(30, 1), frames: 600, ..Default::default() }], ..Default::default() })
    };
    let mut p = project();
    let o = ImportOptions { base_dir: Some(f.base_dir.clone()), search_roots: search.to_vec(), probe: Some(&probe), ..Default::default() };
    let r = import(&mut p, &f.bytes, &f.kind, &o)?;
    Ok((p, r))
}
/// The folder, or the document in it, under either of its names; the timeline is called as the folder is.
#[test]
fn a_folder_is_a_draft() {
    let d = Folder::new("folder");
    for name in ["draft_content.json", "draft_info.json"] {
        let f = d.put(&format!("周末/{name}"), WIDE.as_bytes());
        for path in [d.draft(), f.clone()] {
            assert_eq!(draft_in(&path), Some(f.clone()));
            let (p, r) = open(&path, &[], &Default::default()).unwrap();
            assert_eq!(main_of(&p, &r).name, "周末");
        }
        std::fs::remove_file(f).unwrap();
    }
    assert_eq!(draft_in(&d.draft()), None);
    assert!(SourceFile::open(&d.draft()).is_err());
}
/// What newer versions encrypt is known for what it is, with what to do instead; of two documents the one that can be read is.
#[test]
fn an_encrypted_draft_says_what_to_do() {
    let d = Folder::new("encrypted");
    let f = d.put("周末/draft_content.json", "kJ8f2mV9xQe/0Zr+bW5uYg==".repeat(400).as_bytes());
    for path in [d.draft(), f] {
        let e = format!("{:#}", SourceFile::open(&path).unwrap_err());
        assert!(e.contains("周末 is an encrypted draft") && e.contains("SRT") && e.contains("the movie or its media"), "{e}");
    }
    let mut p = project();
    assert!(format!("{:#}", import(&mut p, b"kJ8f2mV9xQe/0Zr+bW5uYg==", "jianying", &ImportOptions::default()).unwrap_err()).contains("encrypted"));
    d.put("周末/draft_info.json", WIDE.as_bytes());
    assert!(open(&d.draft(), &[], &Default::default()).is_ok());
}
/// Only files of its own folder are opened; of others it is told where they are said to lie, and a folder that somebody names is looked into.
#[test]
fn nothing_outside_of_its_folder_is_followed() {
    let d = Folder::new("outside");
    let out = d.put("elsewhere/c.mov", b"x");
    let mut v: Value = serde_json::from_str(WIDE).unwrap();
    let mut all = v["materials"]["videos"].take();
    all[2]["path"] = json!(out);
    all[4]["path"] = json!("##_draftpath_placeholder_0E685133_##/../elsewhere/c.mov");
    v["materials"]["videos"] = all;
    d.put("周末/draft_content.json", v.to_string().as_bytes());
    let held = d.put("周末/materials/a.mp4", b"x");
    let seen = Default::default();
    let (p, r) = open(&d.draft(), &[], &seen).unwrap();
    assert!(seen.borrow().iter().all(|f| f.starts_with(d.draft())) && seen.borrow().contains(&held), "{seen:?}");
    let m = |p: &Project, n: &str| p.media.values().find(|m| m.name == n).map(|m| (m.path.clone(), m.offline)).unwrap();
    assert_eq!(m(&p, "a.mp4"), (held.to_string_lossy().into_owned(), false));
    // (no path of it stays in the project that something would follow later)
    assert_eq!(m(&p, "c.mov"), (String::new(), true));
    assert_eq!(r.outside, [d.0.join("elsewhere").to_string_lossy().into_owned()]);
    assert!(said(&r, "media outside of the folder of the draft: not looked for"), "{:?}", r.warnings);
    // with a word for it
    let seen = Default::default();
    let (p, r) = open(&d.draft(), &[d.0.join("elsewhere")], &seen).unwrap();
    assert_eq!(m(&p, "c.mov"), (out.to_string_lossy().into_owned(), false));
    assert!(r.outside.is_empty() && !said(&r, "outside"), "{:?}", r.outside);
    // a link that leads out of it is none of its files
    std::os::unix::fs::symlink(&out, d.draft().join("materials/x.mp4")).unwrap();
    v["materials"]["videos"][4]["path"] = json!("materials/x.mp4");
    d.put("周末/draft_content.json", v.to_string().as_bytes());
    let seen = Default::default();
    let (p, _) = open(&d.draft(), &[], &seen).unwrap();
    assert_eq!(m(&p, "x.mp4"), (String::new(), true));
    assert!(seen.borrow().iter().all(|f| !f.ends_with("x.mp4")));
}
/// Every value of a draft in turn missing, or of another kind: it is read all the same.
#[test]
fn it_is_patient() {
    let v: Value = serde_json::from_str(WIDE).unwrap();
    let mut places = vec![];
    fn all(v: &Value, at: &str, out: &mut Vec<String>) {
        let kids: Vec<(String, &Value)> = match v {
            Value::Object(o) => o.iter().map(|(k, x)| (k.replace('~', "~0").replace('/', "~1"), x)).collect(),
            Value::Array(a) => a.iter().enumerate().map(|(i, x)| (i.to_string(), x)).collect(),
            _ => return,
        };
        for (k, x) in kids {
            let p = format!("{at}/{k}");
            out.push(p.clone());
            all(x, &p, out);
        }
    }
    all(&v, "", &mut places);
    assert!(places.len() > 900, "{}", places.len());
    let odd = [Value::Null, json!("x"), json!(-1), json!(1e300), json!([]), json!({"a": [1]}), json!(true)];
    for (i, at) in places.iter().enumerate().filter(|p| !["/tracks", "/materials"].contains(&p.1.as_str())) {
        // (two of them each, all of them over the whole)
        for k in [i, i + 3] {
            let mut d = v.clone();
            *d.pointer_mut(at).unwrap() = odd[k % odd.len()].clone();
            let mut p = project();
            let r = import(&mut p, d.to_string().as_bytes(), "jianying", &ImportOptions::default());
            let r = r.unwrap_or_else(|e| panic!("{at} = {}: {e:#}", odd[k % odd.len()]));
            assert_eq!(r.sequences.len(), 1, "{at}");
            check(&p);
        }
    }
    // a field that nobody knows
    let mut d = v.clone();
    d["tracks"][0]["segments"][0]["something_new"] = json!({"deep": [1, 2, {"er": null}]});
    d["materials"]["new_things"] = json!([{"id": "n", "name": "新功能"}]);
    d["tracks"][0]["segments"][0]["extra_material_refs"] = json!(["n", "no such", 7]);
    d["tracks"].as_array_mut().unwrap().push(json!({"type": "hologram", "segments": [{"material_id": "n", "target_timerange": {"start": 0, "duration": 5}}]}));
    let (p, r) = read(&d.to_string());
    assert_eq!(main_of(&p, &r).video[0].clips.len(), 5);
    assert!(said(&r, "effect '新功能'") && said(&r, "rows of kind 'hologram'"), "{:?}", r.warnings);
}
/// From strangers: too deep, too many, too large, around in a circle; damaged at random. Never a panic, never long, never half a project.
#[test]
fn hostile() {
    let t0 = std::time::Instant::now();
    let deep = format!("{{\"canvas_config\":{}1{},\"tracks\":[],\"materials\":{{}}}}", "[".repeat(100_000), "]".repeat(100_000));
    // a draft in a draft in a draft
    let mut nest = json!({"tracks": [], "materials": {}});
    for _ in 0..30 {
        nest = json!({"tracks": [{"type": "video", "segments": [{"material_id": "d", "target_timerange": {"start": 0, "duration": 1000000}}]}], "materials": {"drafts": [{"id": "d", "draft": nest}]}});
    }
    // each of them twice in the next: two to the power of how deep
    let mut wide = json!({"tracks": [], "materials": {}});
    for _ in 0..8 {
        let seg = |i: u64| json!({"material_id": "d", "target_timerange": {"start": i * 1000000, "duration": 1000000}});
        wide = json!({"tracks": [{"type": "video", "segments": (0..8).map(seg).collect::<Vec<_>>()}], "materials": {"drafts": [{"id": "d", "draft": wide}]}});
    }
    let many = json!({"materials": {"videos": [{"id": "v", "path": "a.mp4"}]}, "tracks": (0..400).map(|_| json!({"type": "video", "segments": (0..100).map(|i| json!({"material_id": "v", "target_timerange": {"start": i % 7, "duration": 3000000}})).collect::<Vec<_>>()})).collect::<Vec<_>>()});
    for (what, doc) in [("deep", deep), ("nest", nest.to_string()), ("wide", wide.to_string()), ("many", many.to_string()), ("cut", WIDE[..WIDE.len() / 2 / 4 * 4].chars().collect()), ("none", "{}".into())] {
        let mut p = project();
        let before = p.clone();
        match import(&mut p, doc.as_bytes(), "jianying", &ImportOptions::default()) {
            Ok(_) => check(&p),
            Err(_) => assert_eq!(p, before, "{what}"),
        }
        assert!(p.sequences.len() <= 300, "{what}: {}", p.sequences.len());
        assert!(t0.elapsed().as_secs() < 60, "{what}: {:?}", t0.elapsed());
    }
    let e = format!("{:#}", import(&mut project(), &[b" {".to_vec(), vec![b' '; 65 << 20]].concat(), "jianying", &ImportOptions::default()).unwrap_err());
    assert!(e.contains("bytes are read"), "{e}");
    let mut ok = 0;
    for seed in seeds(400) {
        let mut rng = Rng(seed ^ 0x6a79);
        let mut d = (if seed % 4 == 0 { TALL } else { WIDE }).as_bytes().to_vec();
        for _ in 0..rng.range(1, 5) {
            let at = rng.below(d.len().max(1));
            match rng.below(5) {
                0 => d[at] = rng.next() as u8,
                1 if rng.chance(20) => d.truncate(at),
                2 => {
                    let part = d[at..(at + 60).min(d.len())].to_vec();
                    let to = rng.below(d.len());
                    d.splice(to..to, part);
                }
                _ => {
                    if let Some(a) = (at..d.len()).find(|i| d[*i].is_ascii_digit()) {
                        let b = (a..d.len()).find(|i| !d[*i].is_ascii_digit()).unwrap_or(d.len());
                        let x = rng.pick(&["-1", "0", "9223372036854775807", "1e308", "-1e308", "0.0000001", "99999999999999999999999", "null", "\"\""]);
                        d.splice(a..b, x.bytes());
                    }
                }
            }
            if d.is_empty() {
                break;
            }
        }
        let mut p = project();
        let before = p.clone();
        match import(&mut p, &d, "jianying", &ImportOptions::default()) {
            Ok(r) => {
                check(&p);
                ok += 1;
                for id in r.sequences {
                    let _ = export(&p, id, Format::Fcpxml, &ExportOptions::default());
                }
            }
            Err(_) => assert_eq!(p, before, "seed {seed}"),
        }
    }
    assert!(ok > 60, "only {ok} of the damaged drafts were read");
}
