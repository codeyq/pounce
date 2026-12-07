//! What a render holds of the pictures that it reads: those that lie ahead of it and a few that it has passed, not as many as the cache for playing has room for (0.5.0:
//! 24 to 35 GB while 4K was exported). Counted in pictures and bytes of the cache of decoded frames, not in what the Mac has free. The movies are written by
//! the processor (DNxHR), so nothing here needs the hardware encoder. One test: what is counted is of the process.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::ExportSettings;
use pn_media::{AudioCodec, VideoCodec, Work, cache};
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const R: FrameRate = FrameRate::new(25, 1);
/// Frames of a clip, and bytes of a picture of them (1920x1080, 8 bits 4:2:0).
const LEN: i64 = 80;
const PICTURE: u64 = 1920 * 1080 * 3 / 2;
/// As many pictures as the cache has room for, and those of them that a render may have passed (a sixteenth).
const ROOM: u64 = 128;
const PASSED: u64 = ROOM / 16;

/// Tracks of clips, each of so many frames: (which of the files, its first frame).
fn film(files: &[PathBuf], len: i64, tracks: &[&[(usize, i64)]]) -> Arc<Engine> {
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let media: Vec<Id> = files
        .iter()
        .map(|f| {
            let mut m = pn_engine::import::item(f).unwrap();
            m.id = p.new_id();
            let id = m.id;
            p.media.insert(id, Arc::new(m));
            id
        })
        .collect();
    let mut video = vec![];
    for t in tracks {
        let mut clips = vec![];
        for (k, (f, from)) in t.iter().enumerate() {
            let mut c = Clip { id: p.new_id(), media: media[*f], start: R.from_frame(k as i64 * len), src_in: R.from_frame(*from), dur: R.from_frame(len), ..Default::default() };
            // (what lies below it is seen)
            c.video.set_json(schemas::clip_video(), "opacity", &50.into(), None).unwrap();
            clips.push(Arc::new(c))
        }
        video.push(Arc::new(Track { id: p.new_id(), clips, ..Default::default() }))
    }
    p.active_sequence = p.add_sequence(Sequence { rate: R, width: 320, height: 180, video, ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    e.background.pretend(Some((0, false, false)));
    e
}
/// The most pictures that were held while a movie of it was made, how many are left, and how many were decoded for it.
fn export(e: &Engine, to: &Path) -> (u64, u64, u64) {
    cache::clear();
    let was = Work::now();
    let s = ExportSettings { codec: VideoCodec::DnxhrLb, width: 320, height: 180, audio: AudioCodec::None, ..Default::default() };
    let id = e.exporter.add(0, to.to_str().unwrap(), s, None).unwrap();
    let st = e.exporter.wait(id, Duration::from_secs(300)).unwrap();
    assert_eq!(st.state, JobState::Done, "{}", st.error);
    let c = cache::stats();
    (c.most.div_ceil(PICTURE), c.frames, (Work::now() - was).shown)
}
#[test]
fn a_render_holds_what_lies_ahead_of_it() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/counter-25.mp4");
    if !from.is_file() {
        eprintln!("no footage: {}", from.display());
        return;
    }
    let d = std::env::temp_dir().join(format!("pn-b-memory-{}", std::process::id()));
    std::fs::create_dir(&d).unwrap();
    let files: Vec<PathBuf> = (0..4).map(|k| d.join(format!("{k}.mp4"))).collect();
    files.iter().for_each(|f| drop(std::fs::copy(&from, f).unwrap()));
    pn_media::pressure::pretend(Some(0));
    cache::set_budget(ROOM * PICTURE);

    // one clip after the other, of files of their own. Of a clip eight frames are read ahead, and what its decoder gives along with them; the next one begins
    // meanwhile with four.
    let (most, left, shown) = export(&film(&files, LEN, &[&[(0, 0), (1, 0), (2, 0), (3, 0)]]), &d.join("one.mxf"));
    println!("one after the other: {most} pictures at the most, {left} left, {shown} decoded");
    assert!(most <= PASSED + 40, "{most} pictures were held");
    assert!(left <= PASSED + 4, "{left} pictures are left");
    // none of them twice, and few that nobody saw
    assert!((4 * LEN as u64..4 * LEN as u64 + 4 * 24).contains(&shown), "{shown} pictures were decoded");

    // four at once
    let (most, left, shown) = export(&film(&files, LEN, &[&[(0, 0)], &[(1, 0)], &[(2, 0)], &[(3, 0)]]), &d.join("four.mxf"));
    println!("four at once: {most} pictures at the most, {left} left, {shown} decoded");
    assert!(most <= PASSED + 4 * 20, "{most} pictures were held");
    assert!(left <= PASSED + 4, "{left} pictures are left");
    assert!((4 * LEN as u64..4 * LEN as u64 + 4 * 24).contains(&shown), "{shown} pictures were decoded");

    // the same file twice, fifty frames apart (more than is read ahead): what the first has passed is kept until the second has had it, which is found out by the first few
    // (both by themselves would be 336)
    let (most, _, shown) = export(&film(&files[..1], 160, &[&[(0, 0)], &[(0, 50)]]), &d.join("twice.mxf"));
    println!("twice: {most} pictures at the most, {shown} decoded");
    assert!(shown <= 300, "{shown} pictures were decoded for {}", 160 + 50);

    // what somebody looks at is kept as before
    cache::clear();
    let src = pn_media::open_video(&files[0], 0, Default::default()).unwrap();
    (0..60).for_each(|i| drop(src.get(i).unwrap()));
    assert!(cache::stats().frames >= 60, "{}", cache::stats().frames);

    cache::set_budget(0);
    pn_media::pressure::pretend(None);
    for f in files.iter().cloned().chain(["one.mxf", "four.mxf", "twice.mxf"].map(|n| d.join(n))) {
        std::fs::remove_file(f).unwrap()
    }
    std::fs::remove_dir(&d).unwrap();
}
