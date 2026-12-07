//! b-mend33: recordings that are cut to what is used, or coded anew, take everything along that is tied to their frames and their streams (`media-manage`); and the files
//! that a project names beside its media are packed and found (`core-media-location`).
mod common;
use common::*;
use pn_base::*;
use pn_engine::carry::{needs, tied, transcode};
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FILM: &str = "testsrc2=size=320x180:rate=25,trim=end_frame=120";
fn shot(name: &str, src: &str) -> Option<PathBuf> {
    fixture(name, &["-f", "lavfi", "-i", src, "-c:v", "prores_ks", "-profile:v", "2"])
}
/// A timeline of 25 pictures a second and a recording.
fn film(name: &str, f: &Path) -> (Kit, String) {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "discard": true}));
    let m = import(&k, f, "A.mov");
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    (k, m)
}
fn import(k: &Kit, f: &Path, name: &str) -> String {
    let to = k.dir.join(name);
    std::fs::copy(f, &to).unwrap();
    k.ok("media_import", json!({"paths": [to]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
fn num(s: &str) -> Id {
    s.rsplit(':').next().unwrap().parse().unwrap()
}
fn place(k: &Kit, m: &str, from: i64, n: i64) -> String {
    k.ok("place", json!({"source": {"media": m, "in": format!("{from}f"), "duration": format!("{n}f")}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()
}
fn far(a: &[Vec<u8>], b: &[Vec<u8>]) -> f64 {
    let f = |b: &[u8]| b.chunks(4).map(|c| f32::from_ne_bytes(c.try_into().unwrap()) as f64).collect::<Vec<_>>();
    let one = |a: &[u8], b: &[u8]| { let (a, b) = (f(a), f(b)); a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum::<f64>() / a.len().max(1) as f64 };
    a.iter().zip(b).map(|(a, b)| one(a, b)).fold(0.0, f64::max)
}
fn cut(k: &Kit, m: &str, more: Value) -> Value {
    let mut a = json!({"op": "copy", "to": k.dir.join("C"), "handles": "2f"});
    match m {
        "" => {}
        m => a["ids"] = json!([m]),
    }
    more.as_object().unwrap().iter().for_each(|(x, v)| a[x] = v.clone());
    let r = k.ok("media_manage", a);
    assert!(r["failed"] == json!([]) && !r["linked"][0]["part_s"].is_null(), "it was cut: {r}");
    r
}
fn edit(k: &Kit, f: impl FnOnce(&mut Project) -> Result<()>) {
    k.app.engine.doc.edit("x", "", f).unwrap();
}
/// A node of the grade that colours what its key lets through.
fn coloured(k: &Kit, c: &str) -> Id {
    let n = k.ok("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}))["node"].as_i64().unwrap() as Id;
    k.ok("param_set", json!({"target": format!("node:{}/{n}", num(c)), "values": {"gain": [2.0, 0.2, 0.2, 1.0]}}));
    n
}
const BARS: &str = "nullsrc=s=320x180:r=RATE,format=yuv422p10le,geq=lum='if(lt(mod(X+N*6\\,80)\\,40)\\,900\\,80)':cb=512:cr=512,trim=end_frame=240";
/// A matte that a node takes without being attached to the recording, one of twice as many pictures a second, and one of fewer: the film is the same one after the cut.
/// Where no cut of it is (24 beside 25), the part is larger.
#[test]
fn mattes_of_nodes_stay_at_their_frames() {
    let Some(f) = shot("m33-film.mov", FILM) else { return };
    for (what, rate, attached, offset) in [("of a node alone", "25", false, None), ("of 50 a second", "50", true, None), ("of 12.5 a second", "25/2", true, Some(1)), ("of 24 a second", "24", true, None)] {
        let Some(b) = shot(&format!("m33-bars-{}.mov", rate.replace('/', "-")), &BARS.replace("RATE", rate)) else { return };
        let (k, m) = film(&format!("m33-matte-{}", what.len()), &f);
        let key = import(&k, &b, "K.mov");
        if attached {
            let mut t = json!({"media": key});
            offset.iter().for_each(|o| t["offset"] = json!(o));
            k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"mattes": [t]}}));
        }
        let c = place(&k, &m, 57, 20);
        let n = coloured(&k, &c);
        let id = num(&c);
        edit(&k, |p| {
            let s = p.active_sequence;
            let g = Arc::make_mut(p.clip_mut(s, id)?.grade.as_mut().unwrap());
            pn_model::mattes::set_matte(g.nodes.iter_mut().find(|x| x.id == n).unwrap(), Some(num(&key)));
            Ok(())
        });
        let at = [0, 3, 8, 11, 19];
        let was = k.pictures(&at);
        assert!(far(&was[1..2], &was[2..3]) > 0.005, "{what}: the matte is seen");
        let r = k.ok("media_manage", json!({"op": "copy", "to": k.dir.join("C"), "ids": [m], "handles": "2f"}));
        let d = far(&was, &k.pictures(&at));
        println!("{what}: cut to {}, {d:.5} off; {:?}", r["linked"][0]["part_s"], k.p().media[&num(&m)].mattes);
        assert!(r["failed"] == json!([]) && d < 1e-3, "{what}: {d} off, {r}");
        assert!(what.contains("24") || !r["linked"][0]["part_s"].is_null(), "{what}: it was cut: {r}");
        // taken back, the matte is as it was
        k.ok("history", json!({"op": "undo"}));
        assert!(far(&was, &k.pictures(&at)) < 1e-6);
    }
}
/// Markers of a clip, its other takes, what is said in the recording, marks that were mended by hand, strokes over a mask, a surface that an effect follows, the mask of a
/// thing and the stabilisation that were found: all of it is at its place in the copy, and nothing has to be found again.
#[test]
fn everything_tied_to_frames_goes_with_a_cut() {
    let Some(f) = fixture("m33-film-sound.mov", &["-f", "lavfi", "-i", FILM, "-f", "lavfi", "-i", "sine=440:d=4.8:r=48000", "-c:v", "prores_ks", "-profile:v", "2", "-c:a", "pcm_s16le"]) else { return };
    let (k, m) = film("m33-tied", &f);
    let c = place(&k, &m, 60, 20);
    k.ok("marker", json!({"op": "add", "clip": c, "at": "5f", "name": "here"}));
    k.ok("take", json!({"op": "add", "clip": c, "media": [m], "in": "70f", "out": "90f"}));
    k.ok("transcript", json!({"op": "import", "id": m, "language": "en", "items": [{"text": "one", "start": 2.5, "end": 2.6}, {"text": "two", "start": 3.0, "end": 3.2}]}));
    let n = coloured(&k, &c);
    let id = num(&c);
    let (of, frame) = (k.p().media[&num(&m)].pictured(), |i: i64| ((i * 9) % 200) as u32 + 40);
    // the mask of a thing that moves, as if it had been found, in a window of the keying node
    let o = Outline { of: OutlineOf::Objects, at: None, frame: 64, first: 58, last: 84, size: 640, quad: None, who: vec![] };
    let mut t = pn_vision::mask::MaskTrack::new(of, 0, pn_vision::mask::Subject::Objects, 1, o.first, 320, 180);
    (o.first..=o.last).for_each(|i| t.push(&pn_vision::mask::Mask { w: 320, h: 180, v: (0..320 * 180u32).map(|q| if (q % 320).abs_diff(frame(i)) < 30 { 255 } else { 0 }).collect() }));
    t.keep(&o).unwrap();
    let stroke = MaskStroke { radius: 0.1, soft: 0.2, frame: 66, first: 66, last: 70, points: vec![[0.5, 0.5]], ..Default::default() };
    edit(&k, |p| {
        let s = p.active_sequence;
        let w = p.new_id();
        let fx = p.new_id();
        let c = p.clip_mut(s, id)?;
        let g = Arc::make_mut(c.grade.as_mut().unwrap());
        g.nodes.iter_mut().find(|x| x.id == n).unwrap().windows.push(Window { id: w, kind: WindowType::Matte, outline: Some(o.clone()), paint: vec![Arc::new(stroke.clone())], ..Default::default() });
        let mut dust = Effect::new(fx, "dust");
        dust.params.set_text("stamps", "[[66,0.5,0.5,0.1]]");
        let mut surface = Effect::new(fx + 1, "surface");
        surface.params.set_text("track", &serde_json::to_string(&Outline { of: OutlineOf::Surface, quad: Some([[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]]), ..o.clone() }).unwrap());
        c.fx.extend([dust, surface]);
        p.new_id();
        Ok(())
    });
    k.ok("stabilize", json!({"op": "analyze", "clips": [c], "handles": 0}));
    let at = [0, 4, 7, 12, 19];
    let was = k.pictures(&at);
    let clip = |k: &Kit| k.p().active().unwrap().clip(id).unwrap().clone();
    let c0 = clip(&k);
    // (the copy is the same file in every run: what one before has written down for it goes first)
    let written = |k: &Kit| {
        let (p, c) = (k.p(), clip(k));
        let of = p.media[&num(&m)].pictured();
        let o = c.grade.as_ref().unwrap().nodes.iter().flat_map(|n| &n.windows).find_map(|w| w.outline.clone()).unwrap();
        [pn_vision::mask::file(of, 0, &o), pn_vision::stabilize::file(of, 0, c.stabilization.as_ref().unwrap())]
    };
    cut(&k, &m, json!({"to": k.dir.join("First")}));
    written(&k).iter().for_each(|f| std::fs::remove_file(f).unwrap());
    k.ok("history", json!({"op": "undo"}));
    assert!(written(&k).iter().all(|f| f.is_file()), "those of the recording stay");
    let r = cut(&k, &m, json!({}));
    let (p, c1) = (k.p(), clip(&k));
    let x = p.media[&num(&m)].clone();
    let d = (c0.src_in - c1.src_in, 25.0 * (c0.src_in - c1.src_in).secs());
    let by = d.1.round() as i64;
    assert!(by > 20, "{r}");
    let now = k.pictures(&at);
    assert!(far(&was, &now) < 1e-3, "{} off after a cut to {}", far(&was, &now), r["linked"][0]["part_s"]);
    let w = |c: &Clip| c.grade.as_ref().unwrap().nodes.iter().flat_map(|n| &n.windows).next().unwrap().clone();
    let o1 = w(&c1).outline.unwrap();
    assert_eq!((o1.frame, o1.first, o1.last), (o.frame - by, o.first - by, o.last - by));
    assert_eq!((w(&c1).paint[0].frame, w(&c1).paint[0].first, w(&c1).paint[0].last), (66 - by, 66 - by, 70 - by));
    assert_eq!(c1.fx.iter().find(|f| f.kind == "dust").unwrap().params.text("stamps"), format!("[[{}.0,0.5,0.5,0.1]]", 66 - by));
    let s: Outline = serde_json::from_str(c1.fx.iter().find(|f| f.kind == "surface").unwrap().params.text("track")).unwrap();
    assert_eq!((s.frame, s.first, s.last), (o1.frame, o1.first, o1.last));
    // found once
    assert!(written(&k).iter().all(|f| f.is_file()) && x.pictured() != of);
    assert_eq!((c1.markers[0].t, c1.takes.iter().map(|t| t.src_in).collect::<Vec<_>>()), (c0.markers[0].t, c0.takes.iter().map(|t| t.src_in - d.0).collect::<Vec<_>>()));
    let words = |m: &MediaItem| m.transcripts[0].words.iter().map(|w| (w.text.clone(), w.start)).collect::<Vec<_>>();
    assert_eq!(words(&x), [("one".to_string(), Time::from_secs(2.5) - d.0), ("two".into(), Time::from_secs(3.0) - d.0)]);
}
/// Media are chosen by one timeline, and linked for all of them: what another one shows is not cut away.
#[test]
fn what_another_timeline_shows_is_not_cut_away() {
    let Some(f) = shot("m33-film.mov", FILM) else { return };
    let (k, m) = film("m33-other", &f);
    place(&k, &m, 60, 10);
    k.ok("timeline", json!({"op": "create", "name": "Other", "rate": "25", "size": [320, 180]}));
    place(&k, &m, 20, 10);
    let was = k.pictures(&[0, 5]);
    let r = cut(&k, "", json!({"timelines": ["Cut"]}));
    let d = far(&was, &k.pictures(&[0, 5]));
    assert!(d < 1e-3, "the other timeline is {d} off: {r}");
}
/// A recording coded anew has every stream of its sound as a stream, with its channels, its layout and its language, sample by sample what it was; a part begins at its place.
/// (Through an encoder of the processor, which MP4 takes; on the hardware encoder: `judge29_manage` `a_transcode_keeps_every_sound`.)
#[test]
fn a_copy_in_another_codec_has_every_stream_of_sound() {
    let tone = |hz: u32| format!("sine={hz}:d=2:r=48000");
    let (a, b, c) = (tone(440), tone(1000), "aevalsrc=0.1*sin(600*t)|0.2*sin(700*t)|0.3*sin(800*t)|0.05*sin(900*t)|0.15*sin(1000*t)|0.25*sin(1100*t):d=2:s=48000:c=5.1".to_string());
    let Some(f) = fixture("m33-streams.mov", &["-f", "lavfi", "-i", "testsrc2=size=64x64:rate=25,trim=end_frame=50", "-f", "lavfi", "-i", &a, "-f", "lavfi", "-i", &b, "-f", "lavfi", "-i", &c, "-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:a", "-c:v", "prores_ks", "-profile:v", "0", "-c:a", "pcm_s24le", "-ac:a:1", "2", "-metadata:s:a:0", "language=eng", "-metadata:s:a:1", "language=deu"]) else { return };
    let (k, m) = film("m33-sound", &f);
    let p = k.p();
    let m = p.media[&num(&m)].clone();
    let of = |i: &MediaInfo| i.audio.iter().map(|a| (a.channels, a.sample_rate, a.language.clone())).collect::<Vec<_>>();
    assert_eq!(m.info.audio.len(), 3);
    let (proj, seq) = pn_engine::analysis::source_timeline(&p, &m);
    // from frame 10 on, as a part of it is
    let from = seq.rate.from_frame(10);
    let mut s = Sequence::clone(&seq);
    for c in s.tracks_mut().flat_map(|t| &mut Arc::make_mut(t).clips) {
        let c = Arc::make_mut(c);
        (c.src_in, c.dur) = (from, seq.duration() - from)
    }
    let s = Arc::new(s);
    let mut proj = Project::clone(&proj);
    proj.sequences.insert(s.id, s.clone());
    let (set, left) = transcode::settings(&m, pn_media::VideoCodec::Av1);
    assert!(left.is_empty() && set.recorded == [0, 1, 2], "{left:?}");
    let to = k.dir.join("T.mp4");
    let job = k.app.engine.exporter.add_snapshot(Arc::new(proj), s, &to, set, false).unwrap();
    let t = std::time::Instant::now();
    while k.app.engine.exporter.status(job).is_some_and(|s| s.live()) {
        assert!(t.elapsed().as_secs() < 240, "it does not end");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let st = k.app.engine.exporter.status(job).unwrap();
    assert_eq!(st.state, JobState::Done, "{}", st.error);
    let new = pn_media::probe(Path::new(&st.path)).unwrap();
    assert_eq!(of(&new), of(&m.info));
    transcode::fits(&m.info, &new).unwrap();
    for i in 0..3u32 {
        let (a, b) = (pn_media::open_audio(Path::new(&m.path), i, 48000).unwrap(), pn_media::open_audio(Path::new(&st.path), i, 48000).unwrap());
        let (ch, n, at) = (a.channels() as usize, 48_000, from.to_scale(48_000));
        a.wait_ready(at + n).unwrap();
        b.wait_ready(n).unwrap();
        let (mut x, mut y) = (vec![0f32; n as usize * ch], vec![0f32; n as usize * ch]);
        a.read(at, &mut x);
        b.read(0, &mut y);
        let d = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(d < 1e-6 && x.iter().any(|v| v.abs() > 0.04), "stream {i}: {d} off");
    }
    // one that cannot be read is named and left out, and whoever asked is told
    let mut more = MediaItem::clone(&m);
    more.info.audio.push(AudioStream { codec: "strange".into(), channels: 2, sample_rate: 48000, ..Default::default() });
    let _ = output::not_kept();
    let (set, left) = transcode::settings(&more, pn_media::VideoCodec::Prores422);
    assert!(set.recorded == [0, 1, 2] && left.len() == 1 && left[0].contains("the sound stream 4 (strange, 2 channels)"), "{left:?}");
    assert!(output::not_kept().iter().any(|s| s.contains("does not take the place of the recording")));
    // one that has fewer streams takes nobody's place
    let one = MediaInfo { audio: new.audio[..1].to_vec(), ..new.clone() };
    assert!(format!("{:#}", transcode::fits(&m.info, &one).unwrap_err()).contains("not linked"));
}
/// A cut that would lie between two pictures of a matte begins earlier, and what is found is needed where it is.
#[test]
fn a_cut_begins_where_everything_beside_it_has_a_frame() {
    let (r, mut p) = (|n: i32, d: i32| FrameRate::new(n, d), Project::default());
    let media = |rate: FrameRate, mattes: Vec<Id>| {
        let v = VideoStream { codec: "prores_422".into(), width: 64, height: 64, rate, frames: 1000, duration: rate.from_frame(1000), ..Default::default() };
        MediaItem { name: "m".into(), path: "/m.mov".into(), info: MediaInfo { video: vec![v], duration: rate.from_frame(1000), ..Default::default() }, mattes: mattes.into_iter().map(|media| pn_model::mattes::Attached { media, ..Default::default() }).collect(), ..Default::default() }
    };
    let (a, b) = (p.add_media(media(r(25, 1), vec![])), p.add_media(media(r(24, 1), vec![])));
    let m = p.add_media(media(r(50, 1), vec![a]));
    let n = p.add_media(media(r(25, 1), vec![b]));
    assert_eq!(tied::from(&p, m, r(50, 1).from_frame(7)), r(50, 1).from_frame(6));
    assert_eq!(tied::from(&p, n, r(25, 1).from_frame(60)), Time::SECOND * 2);
    assert_eq!(tied::from(&p, a, r(25, 1).from_frame(7)), r(25, 1).from_frame(7));
    // numbered pictures and their numbered matte lie beside each other by their numbers; a movie that is made of them has none, and lies there still
    let run = |first: i64| {
        let mut m = media(r(25, 1), vec![]);
        m.info.container = "image_sequence".into();
        m.info.meta = [("sequence.first", first), ("sequence.last", first + 99)].map(|(k, v)| (k.to_string(), v.to_string())).into();
        m
    };
    let key = p.add_media(run(1001));
    let shot = p.add_media(MediaItem { mattes: vec![pn_model::mattes::Attached { media: key, ..Default::default() }], ..run(1012) });
    let was = p.clone();
    assert_eq!(tied::from(&p, shot, r(25, 1).from_frame(7)), r(25, 1).from_frame(7));
    Arc::make_mut(p.media.get_mut(&shot).unwrap()).info = media(r(25, 1), vec![]).info;
    tied::keep(&was, &mut p, shot, r(25, 1).from_frame(4));
    assert_eq!(p.media[&shot].mattes[0].offset, Some(11 + 4));
    assert!(needs::length(&p.media[&a]) > Time::ZERO);
}
/// The same on the hardware encoder, as a person does it: what is said of the streams (how many channels, which they are, their language) is said of those of the copy; what
/// was found in the recording need not be found again.
#[test]
#[ignore = "the encoder"]
fn a_transcode_says_the_same_of_its_sound() {
    let six = "aevalsrc=0.1*sin(600*t)|0.2*sin(700*t)|0.3*sin(800*t)|0.05*sin(900*t)|0.15*sin(1000*t)|0.25*sin(1100*t):d=2:s=48000:c=5.1";
    let Some(f) = fixture("m33-labels.mov", &["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=50", "-f", "lavfi", "-i", "sine=440:d=2:r=48000", "-f", "lavfi", "-i", six, "-f", "lavfi", "-i", "sine=660:d=2:r=48000", "-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:a", "-c:v", "prores_ks", "-profile:v", "0", "-c:a", "pcm_s24le", "-ac:a:2", "2", "-metadata:s:a:0", "language=eng", "-metadata:s:a:2", "language=deu"]) else { return };
    let (k, m) = film("m33-labels", &f);
    let c = place(&k, &m, 5, 30);
    k.ok("stabilize", json!({"op": "analyze", "clips": [c], "handles": 0}));
    let of = |k: &Kit| k.p().media[&num(&m)].info.audio.iter().map(|a| (a.channels, a.layout.clone(), a.language.clone())).collect::<Vec<_>>();
    let (was, pictures) = (of(&k), k.pictures(&[3, 20]));
    let r = k.ok("media_manage", json!({"op": "transcode", "to": k.dir.join("T"), "codec": "prores422"}));
    assert!(r["failed"] == json!([]) && r["jobs"][0]["left_out"].is_null(), "{r}");
    for _ in 0..60 {
        let s = k.ok("job", json!({"op": "wait", "job": r["jobs"][0]["job"], "timeout": 5}))["state"].clone();
        if !["running", "queued", "rendering"].contains(&s.as_str().unwrap_or("")) {
            break;
        }
    }
    let s = k.ok("media_manage", json!({"op": "status"}));
    if s.to_string().contains("POUNCE_ENCODER_LOCK") || s.to_string().contains("the lid is closed") {
        return pn_base::skips::missing("a turn on the encoder");
    }
    assert_eq!(s["linked"].as_array().unwrap().len(), 1, "{s}");
    println!("{was:?}");
    assert_eq!(of(&k), was);
    let d = far(&pictures, &k.pictures(&[3, 20]));
    assert!(d < 0.02, "stabilised, it is {d} off");
    let p = k.p();
    let c = p.active().unwrap().clip(num(&c)).unwrap();
    assert!(pn_vision::stabilize::file(p.media[&num(&m)].pictured(), 0, c.stabilization.as_ref().unwrap()).is_file());
}
/// What a project names beside its media goes into a package and is found there: the configuration of OpenColorIO with the tables that it reads, the file of a transform,
/// watermarks, deep pictures by their pattern. The table of a title does not come along; its name does.
#[test]
fn a_package_has_every_file_that_the_project_names() {
    let k = empty("m33-package");
    let from = k.dir.join("From");
    std::fs::create_dir_all(from.join("luts")).unwrap();
    let cube = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    for n in ["luts/show.cube", "grade.cube"] {
        std::fs::write(from.join(n), cube).unwrap();
    }
    std::fs::write(from.join("config.ocio"), "ocio_profile_version: 2\nsearch_path: luts\nroles:\n  default: raw\n  scene_linear: raw\ndisplays:\n  sRGB:\n    - !<View> {name: Raw, colorspace: raw}\nactive_displays: []\nactive_views: []\ncolorspaces:\n  - !<ColorSpace>\n    name: raw\n    isdata: true\n  - !<ColorSpace>\n    name: show\n    to_scene_reference: !<FileTransform> {src: show.cube, interpolation: linear}\n").unwrap();
    let px = pn_media::Image { w: 64, h: 36, px: vec![[0.5, 0.5, 0.5, 1.0]; 64 * 36], color_space: "srgb".into() };
    for n in ["shot.png", "mark.png"] {
        pn_media::save_image(&from.join(n), &px, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    for i in 1001..1004 {
        std::fs::write(from.join(format!("deep.{i}.exr")), [&[0x76, 0x2f, 0x31, 1][..], &[i as u8; 64]].concat()).unwrap();
    }
    let f = k.dir.join("film.pounce");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": f}));
    let m = k.ok("media_import", json!({"paths": [from.join("shot.png")]}))["imported"][0]["id"].clone();
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36]}));
    let c = k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}))["video"][0].clone();
    k.ok("color_manage", json!({"op": "ocio", "config": from.join("config.ocio")}));
    k.ok("title", json!({"op": "burnin", "values": {"watermark": from.join("mark.png"), "top_left": "words"}}));
    k.ok("fx", json!({"op": "add", "target": c, "type": "ocio", "values": {"mode": "file", "file": from.join("grade.cube")}}));
    k.ok("fx", json!({"op": "add", "target": c, "type": "ocio", "values": {"mode": "file", "file": "show.cube"}}));
    k.ok("comp", json!({"op": "create", "name": "Deep"}));
    let comp = k.p().comps.keys().copied().max().unwrap();
    k.ok("comp", json!({"op": "add", "comp": format!("comp:{comp}"), "kind": "deep.read", "values": {"path": from.join("deep.####.exr")}}));
    let id = num(c.as_str().unwrap());
    edit(&k, |p| {
        let s = p.active_sequence;
        p.clip_mut(s, id)?.data = Some(Arc::new(pn_model::data_of::DataOf { path: from.join("names.csv").to_string_lossy().into_owned(), ..Default::default() }));
        Ok(())
    });
    k.ok("project", json!({"op": "save"}));
    let pack = k.dir.join("Pack");
    let w = k.ok("project_package", json!({"op": "archive", "path": pack, "keep_private": false}));
    k.ok("project", json!({"op": "close"}));
    let moved = k.dir.join("Elsewhere");
    std::fs::rename(&pack, &moved).unwrap();
    std::fs::rename(&from, k.dir.join("Gone")).unwrap();
    let film = std::fs::read_dir(&moved).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "pounce")).unwrap();
    let text = std::fs::read_to_string(&film).unwrap();
    let says: Vec<&str> = text.lines().filter(|l| l.contains(&*from.to_string_lossy())).collect();
    assert!(says.is_empty(), "a folder of this Mac is in it: {says:#?}");
    k.ok("project", json!({"op": "open", "path": film}));
    let p = k.p();
    let clip = p.active().unwrap().clip(id).unwrap().clone();
    let files: Vec<String> = clip.fx.iter().map(|f| f.params.text("file").to_string()).collect();
    let deep = p.comps[&comp].nodes.iter().find(|n| n.kind == "deep.read").unwrap().params.text("path").to_string();
    println!("{} {files:?} {deep} {:?} {:?}\n{w}", p.color.ocio, p.burn, clip.data);
    for f in [&p.color.ocio, &p.burn["watermark"], &files[0]] {
        assert!(Path::new(f).starts_with(&moved) && Path::new(f).is_file(), "{f}");
    }
    assert_eq!((files[1].as_str(), p.burn["burn_top_left"].as_str()), ("show.cube", "words"), "what is no path is a name");
    assert_eq!(pn_color::ocio::Config::open(&p.color.ocio).unwrap().files().len(), 1, "with the tables that it reads");
    assert_eq!(pn_model::places::frames(&deep).len(), 3, "{deep}");
    assert!(clip.data.as_ref().unwrap().path.ends_with("names.csv"));
    let v = k.ok("project", json!({"op": "validate"}));
    assert!(!v.to_string().contains("is not there"), "{v}");
}
/// Where pictures are kept follows the project at once, also while others ask for it (it was told of the place of before while somebody else looked).
#[test]
fn the_place_of_kept_pictures_is_that_of_the_project() {
    let k = empty("m33-kept");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 36], "path": k.dir.join("film.pounce")}));
    let c = k.app.engine.cache.clone();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let others: Vec<_> = (0..4)
        .map(|_| {
            let (c, stop) = (c.clone(), stop.clone());
            std::thread::spawn(move || while !stop.load(std::sync::atomic::Ordering::Relaxed) { drop(c.store()) })
        })
        .collect();
    let mut late = vec![];
    for i in 0..200 {
        edit(&k, |p| { p.folders.cache = format!("K{}", i % 2); Ok(()) });
        let want = k.dir.join(format!("K{}/Pounce Pictures", i % 2));
        if c.store().dir() != want {
            late.push(i)
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    others.into_iter().for_each(|t| t.join().unwrap());
    assert!(late.is_empty(), "the place of before, {} times of 200", late.len());
}
