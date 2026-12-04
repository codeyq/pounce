//! out-smart-copy: no picture is copied that something of the timeline, or of the movie, changes; and what is copied is what the timeline shows, whatever the
//! recording hides, delays or repeats. Nothing here uses an encoder: a movie of which everything is taken over needs none, and one of which something would have
//! to be made ends with that.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

const TAGS: &[&str] = &["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"];
const PR: &[&str] = &["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"];
const AVC: &[&str] = &["-c:v", "libx264", "-g", "10", "-keyint_min", "10", "-sc_threshold", "0", "-bf", "2", "-qp", "14", "-pix_fmt", "yuv420p"];
const HEVC: &[&str] = &["-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-pix_fmt", "yuv420p10le"];
fn ffmpeg(args: &[&str], out: &Path) -> bool {
    Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).args(["-threads", "4"]).arg(out).status().is_ok_and(|s| s.success())
}
/// 100 pictures, each another one. (What the options of a stream say of its colours the pictures have to say, too, or it is not written.)
fn make(out: &Path, rate: &str, coding: &[&str], tags: &[&str]) -> bool {
    let of = |k: &str| tags.iter().position(|t| *t == k).map_or("unknown", |i| tags[i + 1]);
    let src = format!("testsrc2=size=320x180:rate={rate},trim=end_frame=100,format=yuv422p10le,setparams=color_primaries={}:color_trc={}:colorspace={}", of("-color_primaries"), of("-color_trc"), of("-colorspace"));
    ffmpeg(&[&["-f", "lavfi", "-i", src.as_str()], coding, tags].concat(), out)
}
/// What another program sees: a hash of every picture.
fn seen(f: &Path) -> Vec<String> {
    let o = Command::new("ffmpeg").args(["-v", "error", "-threads", "1", "-i"]).arg(f).args(["-map", "0:v:0", "-f", "framemd5", "-"]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect()
}
fn import(k: &Kit, f: &Path) -> String {
    if let Some(m) = k.p().media.values().find(|m| Path::new(&m.path) == f) {
        return format!("media:{}", m.id);
    }
    let o = k.ok("media_import", json!({"paths": [f]}));
    o["imported"][0]["id"].as_str().unwrap_or_else(|| panic!("{o}")).to_string()
}
fn timeline(k: &Kit) {
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
}
/// Frames [a, b) of a recording of 25 frames a second, at the end.
fn place(k: &Kit, m: &str, a: usize, b: usize) -> String {
    k.ok("place", json!({"source": {"media": m, "in": a as f64 / 25.0, "out": b as f64 / 25.0}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()
}
#[derive(Debug, PartialEq)]
enum Taken {
    All(u64),
    /// Some of it; the rest would be encoded.
    Part,
    Nothing(String),
}
fn taken(k: &Kit, out: &str, set: Value) -> Taken {
    let f = k.dir.join(out);
    let mut s = json!({"codec": "prores422_hq", "passthrough": true, "audio": "none"});
    set.as_object().unwrap().iter().for_each(|(a, b)| s[a] = b.clone());
    let o = k.ok("render", json!({"op": "add", "path": f, "settings": s}));
    let r = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
    let e = r["error"].as_str().unwrap_or("").to_string();
    match r["state"].as_str() {
        Some("done") => Taken::All(r["copied_frames"].as_u64().unwrap_or(0)),
        _ => {
            assert!(r["state"] == "failed" && !f.exists() && e.contains("POUNCE_ENCODER_LOCK"), "{r}");
            if e.contains(".parts-") {
                println!("in part: {}", r["warnings"]);
                Taken::Part
            } else {
                Taken::Nothing(r["warnings"].to_string())
            }
        }
    }
}
fn nothing(t: Taken, says: &str, what: &str) {
    match t {
        Taken::Nothing(w) => assert!(w.contains(says), "{what}: {w}"),
        x => panic!("{what}: {x:?}"),
    }
}
const PART: &str = "in part";
/// Every way in which a timeline changes a picture of a recording: none of them is copied over.
#[test]
fn nothing_that_is_changed_is_taken_over() {
    let k = empty("b-place-changed");
    let f = k.dir.join("pr.mov");
    if !make(&f, "25", PR, TAGS) {
        return pn_base::skips::missing("ffmpeg");
    }
    let m = import(&k, &f);
    type Case = fn(&Kit, &str, &str);
    // (the timeline, the clip, the recording); what is said of it
    let cases: [(&str, Case, &str); 25] = [
        ("opacity", |k, c, _| drop(k.ok("param_set", json!({"target": c, "values": {"opacity": 99}}))), ""),
        ("blend", |k, c, _| drop(k.ok("param_set", json!({"target": c, "values": {"blend": "multiply"}}))), ""),
        ("zoom", |k, c, _| drop(k.ok("param_set", json!({"target": c, "values": {"zoom": [1.01, 1.01]}}))), ""),
        ("crop", |k, c, _| drop(k.ok("param_set", json!({"target": c, "values": {"crop": [4, 0, 0, 0]}}))), ""),
        ("flip", |k, c, _| drop(k.ok("param_set", json!({"target": c, "values": {"flip_h": true}}))), ""),
        ("a key far behind", |k, c, _| [(0.0, 1.0), (0.9, 1.0), (1.0, 1.3)].iter().for_each(|(t, z)| drop(k.ok("keyframe", json!({"op": "add", "target": c, "param": "zoom", "at": t, "value": [z, z]})))), ""),
        ("a link", |k, c, _| drop(k.ok("param_set", json!({"target": c, "values": {"rotation": {"link": "10 * time"}}}))), ""),
        ("a fade in", |k, c, _| drop(k.ok("fade", json!({"op": "set", "clips": [c], "in": 0.2}))), PART),
        ("a fade out", |k, c, _| drop(k.ok("fade", json!({"op": "set", "clips": [c], "out": 0.2}))), PART),
        ("an effect", |k, c, _| drop(k.ok("fx", json!({"op": "add", "target": c, "type": "vignette"}))), ""),
        ("double speed", |k, c, _| drop(k.ok("speed", json!({"op": "set", "clips": [c], "percent": 200}))), ""),
        ("half speed", |k, c, _| drop(k.ok("speed", json!({"op": "set", "clips": [c], "percent": 50}))), ""),
        ("backwards", |k, c, _| drop(k.ok("speed", json!({"op": "set", "clips": [c], "reverse": true}))), ""),
        ("a freeze", |k, c, _| drop(k.ok("speed", json!({"op": "freeze", "clips": [c], "at": 0.2}))), ""),
        ("a ramp", |k, c, _| drop(k.ok("speed", json!({"op": "ramp", "clip": c, "segments": [{"part": 0.5, "percent": 50}, {"part": 0.5, "percent": 150}]}))), ""),
        ("exposure of the recording", |k, _, m| drop(k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"exposure": 0.2}}))), ""),
        ("range of the recording", |k, _, m| drop(k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"range": "full"}}))), ""),
        ("space of the recording", |k, _, m| drop(k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "slog3-sgamut3cine"}}))), ""),
        ("a look of the recording", |k, c, _| drop(k.ok("grade", json!({"op": "look", "clips": [c], "lut": "builtin:teal_orange"}))), ""),
        ("the white of the output", |k, _, _| drop(k.ok("color_manage", json!({"op": "set", "values": {"white": "d60"}}))), ""),
        ("effects of the timeline", |k, _, _| {
            edit(k, |p, q| {
                let id = p.new_id();
                p.seq_mut(q).unwrap().fx.push(pn_model::Effect::new(id, "vignette"))
            })
        }, "effects or a sizing"),
        ("sizing of the timeline", |k, _, _| edit(k, |p, q| p.seq_mut(q).unwrap().sizing.set_f(pn_model::schemas::output_sizing(), "zoom", 1.1).unwrap()), "effects or a sizing"),
        ("effects of the track", |k, _, _| {
            edit(k, |p, q| {
                let id = p.new_id();
                std::sync::Arc::make_mut(&mut p.seq_mut(q).unwrap().video[0]).fx.push(pn_model::Effect::new(id, "vignette"))
            })
        }, ""),
        ("a grade of the timeline", |k, _, _| {
            edit(k, |p, q| {
                let mut g = pn_model::edit::default_grade(p);
                g.nodes[0].params.set_f(pn_model::schemas::node(), "exposure", 0.3).unwrap();
                p.seq_mut(q).unwrap().grade = Some(std::sync::Arc::new(g))
            })
        }, "the timeline has a grade"),
        ("a grade of its group", |k, c, _| {
            k.ok("grade_group", json!({"op": "add", "name": "G", "clips": [c]}));
            edit(k, |p, _| {
                let mut g = pn_model::edit::default_grade(p);
                g.nodes[0].params.set_f(pn_model::schemas::node(), "exposure", 0.3).unwrap();
                p.groups[0].pre = Some(std::sync::Arc::new(g))
            })
        }, ""),
    ];
    for (what, case, says) in cases {
        timeline(&k);
        let c = place(&k, &m, 10, 40);
        assert_eq!(taken(&k, "all.mov", json!({})), Taken::All(30), "before: {what}");
        std::fs::remove_file(k.dir.join("all.mov")).unwrap();
        let steps = k.app.engine.doc.position().0;
        case(&k, &c, &m);
        match says {
            // (what it does not touch is taken)
            PART => assert_eq!(taken(&k, "no.mov", json!({})), Taken::Part, "{what}"),
            _ => nothing(taken(&k, "no.mov", json!({})), says, what),
        }
        while k.app.engine.doc.position().0 > steps {
            k.app.engine.doc.undo();
        }
        assert_eq!(taken(&k, "again.mov", json!({})), Taken::All(30), "after: {what}");
        std::fs::remove_file(k.dir.join("again.mov")).unwrap();
    }
    // what lies above it, where it does
    timeline(&k);
    let c = place(&k, &m, 10, 40);
    for above in [
        json!({"kind": "adjustment", "duration": "0.4"}),
        json!({"kind": "generator", "generator": "solid", "duration": "0.4"}),
    ] {
        k.ok("track", json!({"op": "add", "kind": "video", "name": "over"}));
        k.ok("place", json!({"source": above, "at": "0.4", "mode": "overwrite", "track": "V2"}));
        assert_eq!(taken(&k, "over.mov", json!({})), Taken::Part, "{above}");
        k.ok("track", json!({"op": "set", "track": "V2", "values": {"muted": true}}));
        assert_eq!(taken(&k, "hidden.mov", json!({})), Taken::All(30), "{above}");
        std::fs::remove_file(k.dir.join("hidden.mov")).unwrap();
        k.ok("track", json!({"op": "remove", "track": "V2"}));
    }
    // a transition into it
    let d = place(&k, &m, 60, 90);
    k.ok("transition", json!({"op": "set", "clips": [d], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
    assert_eq!(taken(&k, "mixed.mov", json!({})), Taken::Part);
    let _ = c;
    // and what the movie is to be
    timeline(&k);
    place(&k, &m, 10, 40);
    for (set, says) in [
        (json!({"width": 640, "height": 360}), "size"),
        (json!({"rate": "50"}), "frame rate"),
        (json!({"codec": "prores422"}), "codec"),
        (json!({"full_range": true}), "range"),
        (json!({"color_space": "display-p3"}), "nothing done to it"),
        (json!({"burn_timecode": true}), "written over"),
        (json!({"watermark": "draft"}), "written over"),
        (json!({"pixel_aspect": 1.5}), "size"),
    ] {
        nothing(taken(&k, "no.mov", set.clone()), says, &set.to_string());
    }
}
fn edit(k: &Kit, f: impl FnOnce(&mut pn_model::Project, u64)) {
    let run = |p: &mut pn_model::Project| {
        let q = p.active_sequence;
        f(p, q);
        Ok(())
    };
    k.app.engine.doc.edit("test", "", run).unwrap();
}
/// Recordings that are not what they seem: at another rate, at no even rate, turned, of other tags, of groups that need one another, of pictures that stand
/// alone and are nothing without the first one, and such that hide, delay or repeat what they hold. What is taken over of them is what is seen of them.
#[test]
fn recordings_that_are_not_what_they_seem() {
    let k = empty("b-place-odd");
    let at = |n: &str| k.dir.join(n);
    if !make(&at("pr.mov"), "25", PR, TAGS) {
        return pn_base::skips::missing("ffmpeg");
    }
    assert!(make(&at("fast.mov"), "50", PR, TAGS));
    assert!(make(&at("601.mov"), "25", PR, &["-color_primaries", "smpte170m", "-color_trc", "smpte170m", "-colorspace", "smpte170m"]));
    let says = |f: &str, codec: &str| -> Taken {
        timeline(&k);
        let m = import(&k, &at(f));
        k.ok("place", json!({"source": {"media": m, "in": 0.4, "out": 1.6}, "mode": "append"}));
        taken(&k, &format!("out-{f}"), json!({"codec": codec}))
    };
    assert_eq!(says("pr.mov", "prores422_hq"), Taken::All(30));
    nothing(says("fast.mov", "prores422_hq"), "frame rate", "50 in 25");
    nothing(says("601.mov", "prores422_hq"), "colours are tagged", "other tags");
    // turned over by what the file says: its pictures lie upside down in it
    assert!(ffmpeg(&["-display_rotation", "180", "-i", at("pr.mov").to_str().unwrap(), "-c", "copy"], &at("over.mov")));
    nothing(says("over.mov", "prores422_hq"), "turned", "turned");
    // now and then a picture twice as long
    let vfr = ["-vf", "select='not(eq(mod(n\\,7)\\,3))'", "-fps_mode", "vfr", "-video_track_timescale", "25000"];
    assert!(ffmpeg(&[&["-i", at("pr.mov").to_str().unwrap()], &vfr[..], PR, TAGS].concat(), &at("vfr.mov")));
    nothing(says("vfr.mov", "prores422_hq"), "irregular", "variable rate");
    // H.264 and H.265: closed groups are taken; open ones of H.264 are not, those of H.265 from a CRA on (e5035be53: what is seen before it is left out)
    let closed = [AVC, &["-x264-params", "open-gop=0"]].concat();
    let open = [AVC, &["-x264-params", "open-gop=1"]].concat();
    assert!(make(&at("closed.mp4"), "25", &closed, TAGS) && make(&at("open.mp4"), "25", &open, TAGS));
    assert_eq!(says("closed.mp4", "h264"), Taken::All(30));
    nothing(says("open.mp4", "h264"), "no group", "open groups of H.264");
    let x265 = |o: u32| format!("keyint=10:min-keyint=10:scenecut=0:open-gop={o}:bframes=2:log-level=error");
    let (c5, o5) = (x265(0), x265(1));
    assert!(make(&at("closed5.mov"), "25", &[HEVC, &["-x265-params", &c5]].concat(), TAGS) && make(&at("open5.mov"), "25", &[HEVC, &["-x265-params", &o5]].concat(), TAGS));
    assert_eq!(says("closed5.mov", "hevc10"), Taken::All(30));
    assert_eq!(says("open5.mov", "hevc10"), Taken::All(30), "open groups of H.265, from their CRA on");
    // pictures of their own, but only the first one begins anew (the file says of none that it cannot be begun with)
    let list = at("types.txt");
    std::fs::write(&list, (0..100).map(|i| format!("{i} {}\n", if i == 0 { "I" } else { "i" })).collect::<String>()).unwrap();
    let q = format!("qpfile={}:bframes=0:keyint=200:min-keyint=200", list.display());
    assert!(make(&at("intra.mp4"), "25", &["-c:v", "libx264", "-qp", "14", "-pix_fmt", "yuv420p", "-bf", "0", "-x264-params", &q], TAGS));
    let mut b = std::fs::read(at("intra.mp4")).unwrap();
    let i = b.windows(4).position(|w| w == b"stss").expect("a list of pictures that can be begun with");
    b[i..i + 4].copy_from_slice(b"free");
    std::fs::write(at("intra.mp4"), &b).unwrap();
    nothing(says("intra.mp4", "h264"), "no group", "intra pictures that are counted on");
    // and such that all begin anew are taken from any of them
    assert!(make(&at("idr.mp4"), "25", &["-c:v", "libx264", "-qp", "14", "-pix_fmt", "yuv420p", "-g", "1", "-bf", "0"], TAGS));
    assert_eq!(says("idr.mp4", "h264"), Taken::All(30));
    // edit lists: what is hidden, what comes late, and the usual one of B-frames. What is taken over is what is seen of it
    let copied = |args: &[&str], from: &str, to: &str| assert!(ffmpeg(&[args, &["-i", at(from).to_str().unwrap(), "-c", "copy"]].concat(), &at(to)), "{to}");
    copied(&["-ss", "0.5"], "closed.mp4", "hidden.mp4");
    copied(&["-ss", "0.5"], "closed5.mov", "hidden5.mov");
    copied(&["-itsoffset", "0.4"], "closed.mp4", "late.mp4");
    for (f, codec) in [("closed.mp4", "h264"), ("closed5.mov", "hevc10"), ("open5.mov", "hevc10"), ("hidden.mp4", "h264"), ("hidden5.mov", "hevc10"), ("late.mp4", "h264")] {
        let m = import(&k, &at(f));
        let all = seen(&at(f));
        let mut some = 0;
        for a in [0usize, 7, 8, 10, 18, 20] {
            for n in [10usize, 20, 33] {
                timeline(&k);
                place(&k, &m, a, a + n);
                let out = k.dir.join("x.mov");
                let o = taken(&k, "x.mov", json!({"codec": codec}));
                let Taken::All(_) = o else { continue };
                some += 1;
                // the pictures that the timeline shows, each at its place: those that another program sees of the recording there
                let q = k.p().active().unwrap().clone();
                let there = seen(&out);
                assert_eq!(there.len(), n, "{f} {a} {n}");
                let src = pn_media::open_video(&at(f), 0, Default::default()).unwrap();
                let new = pn_media::open_video(&out, 0, Default::default()).unwrap();
                for i in 0..n {
                    let t = k.p().shown(&q.video[0].clips[0], pn_model::TrackKind::Video, q.rate.from_frame(i as i64)).t;
                    let luma = |f: pn_media::FrameRef| f.pb.map_read(0, |b, row| (0..180usize).flat_map(|y| b[y * row..y * row + 320].to_vec()).collect::<Vec<u8>>()).unwrap();
                    let want = src.frame_at(t + pn_base::Time(1));
                    let (x, y) = (luma(src.get(want).unwrap()), luma(new.get(i as i64).unwrap()));
                    assert!(x == y, "{f}: {a}+{n}, picture {i} is not that of the recording at {t:?}");
                    assert!(all.contains(&there[i]), "{f}: {a}+{n}, picture {i}");
                }
                std::fs::remove_file(&out).unwrap();
            }
        }
        assert!(some > 0, "{f}: nothing of it is ever taken");
    }
}
/// Pictures that are put into a movie have the colours of those beside them. Tags that say nothing of some of it decide nothing: then it is what the timeline is
/// delivered in, where that agrees, or it is refused; no space is guessed that happens to have the same tags.
#[test]
fn patched_pictures_have_the_colours_of_those_beside_them() {
    let k = empty("b-place-patch");
    let at = |n: &str| k.dir.join("masters").join(n);
    std::fs::create_dir(k.dir.join("masters")).unwrap();
    let of = |p: &'static str, t: &'static str, m: &'static str| vec!["-color_primaries", p, "-color_trc", t, "-colorspace", m];
    if !make(&at("whole.mov"), "25", PR, &of("bt709", "bt709", "bt709")) {
        return pn_base::skips::missing("ffmpeg");
    }
    assert!(make(&at("matrix.mov"), "25", PR, &of("unknown", "unknown", "bt709")) && make(&at("pq.mov"), "25", PR, &of("bt2020", "smpte2084", "bt2020nc")));
    let tags = |n: &str| {
        let t = pn_media::probe(&at(n)).unwrap().video[0].tags.clone();
        (t.primaries, t.transfer, t.matrix)
    };
    assert_eq!((tags("whole.mov"), tags("matrix.mov"), tags("pq.mov")), ((1, 1, 1), (2, 2, 1), (9, 16, 9)));
    let m = import(&k, &{
        assert!(make(&k.dir.join("pr.mov"), "25", PR, TAGS));
        k.dir.join("pr.mov")
    });
    timeline(&k);
    place(&k, &m, 0, 40);
    let person = pn_commands::Ctx { actor: "cli", ..pn_commands::Ctx::none() };
    // (colour space and tags of the job)
    let patch = |f: &str, set: Value| -> Result<(String, Vec<f64>), String> {
        let o = k.run_as(&person, "render", json!({"op": "patch", "path": at(f), "from": "5f", "to": "10f", "picture": 20, "overwrite": true, "start": false, "settings": set})).map_err(|e| format!("{e:#}"))?;
        let id: u64 = o["job"].as_str().unwrap()[4..].parse().unwrap();
        let j = k.p().queue.iter().find(|j| j.id == id).unwrap().clone();
        let t = ["tag_primaries", "tag_transfer", "tag_matrix"].map(|x| j.params.float(pn_model::schemas::job(), x, pn_base::Time::ZERO) as f64).to_vec();
        k.ok("render", json!({"op": "remove", "job": o["job"]}));
        Ok((j.params.text("color_space").to_string(), t))
    };
    let mine = |r: &Result<(String, Vec<f64>), String>| r.as_ref().is_ok_and(|x| x.0.is_empty() || x.0 == "rec709");
    let none = json!({});
    assert!(mine(&patch("whole.mov", none.clone())), "{:?}", patch("whole.mov", none.clone()));
    let r = patch("matrix.mov", none.clone());
    assert!(mine(&r) && r.as_ref().unwrap().1 == [2.0, 2.0, 1.0], "{r:?}");
    assert_eq!(patch("pq.mov", none.clone()).map(|x| x.0), Ok("pq".into()));
    // delivered in something else: what the tags say counts, and where they do not say it nothing is done
    k.ok("color_manage", json!({"op": "set", "values": {"output": "pq"}}));
    assert_eq!(patch("pq.mov", none.clone()).map(|x| x.0.replace("pq", "")), Ok(String::new()));
    let e = patch("matrix.mov", none.clone()).unwrap_err();
    assert!(e.contains("does not say what they are") && e.contains("color_space"), "{e}");
    match patch("whole.mov", none) {
        Ok(x) => assert_eq!(x.0, "rec709"),
        Err(e) => assert!(e.contains("rec709") && e.contains("color_space"), "{e}"),
    }
    // who knows it says it; what the movie says otherwise is refused
    assert_eq!(patch("matrix.mov", json!({"color_space": "rec709"})).map(|x| x.0), Ok("rec709".into()));
    let e = patch("pq.mov", json!({"color_space": "rec709"})).unwrap_err();
    assert!(e.contains("other colours"), "{e}");
}
/// A render replaces a file of a person only when somebody was asked, however the call says it: by overwrite, by a job that replaces by itself, by a name that
/// becomes that of the file, or by pictures that go into it.
#[test]
fn nothing_of_a_person_is_replaced_by_the_way() {
    use pn_commands::rights;
    let k = empty("b-place-rights");
    let dir = k.dir.join("masters");
    std::fs::create_dir(&dir).unwrap();
    let f = dir.join("master.mov");
    if !make(&f, "25", PR, TAGS) {
        return pn_base::skips::missing("ffmpeg");
    }
    let was = std::fs::read(&f).unwrap();
    timeline(&k);
    k.ok("place", json!({"source": {"kind": "generator", "generator": "grid", "duration": "2"}, "mode": "append"}));
    let set = json!({"kind": "movie", "codec": "prores422_hq", "audio": "none"});
    let job = k.ok("render", json!({"op": "add", "path": dir.join("free.mov"), "start": false, "settings": set}))["job"].clone();
    k.ok("param_set", json!({"target": job, "values": {"file_name": "master", "collision": "replace"}}));
    let patch = json!({"op": "patch", "path": f, "from": "5f", "to": "10f", "picture": 20, "overwrite": true});
    for (what, named, a) in [
        ("overwrite", true, json!({"op": "add", "path": f, "overwrite": true, "settings": set})),
        ("a job that replaces", true, json!({"op": "start", "job": job})),
        ("every job", true, json!({"op": "start"})),
        ("values", true, json!({"op": "add", "path": f, "settings": set, "values": {"collision": "replace"}})),
        ("another way to it", true, json!({"op": "add", "path": dir.join("../masters/master.mov"), "overwrite": true, "settings": set})),
        ("a patch", true, patch.clone()),
    ] {
        let needed = rights::needed(&k.app, "render", &a);
        assert_eq!(!needed.is_empty(), named, "{what}: {needed:?}");
        let e = k.no("render", a.clone());
        assert!(e.contains("a person decides") || e.contains("nobody was asked"), "{what}: {e}");
        assert!(std::fs::read(&f).unwrap() == was, "{what}");
    }
    // a program that may edit and not render puts no pictures into a file either; what is in a batch can be taken back, and this cannot
    let scopes = pn_commands::scopes::needed(&k.app, "render", &patch);
    assert!(scopes.keys().any(|s| *s == pn_commands::scopes::Scope::Render), "{scopes:?}");
    let e = k.no("batch", json!({"ops": [{"tool": "render", "args": patch}]}));
    assert!(std::fs::read(&f).unwrap() == was, "{e}");
    // a rehearsal needs no leave and does nothing
    let mut a = patch;
    a["dry_run"] = json!(true);
    k.ok("render", a);
    // and where nothing lies, or nothing is replaced, nobody is asked
    assert!(rights::needed(&k.app, "render", &json!({"op": "start", "job": job, "keep_both": true})).is_empty());
    assert!(rights::needed(&k.app, "render", &json!({"op": "add", "path": dir.join("other.mov"), "overwrite": true, "settings": set})).is_empty());
    assert!(std::fs::read(&f).unwrap() == was);
}
/// A recording that is brighter than white: a movie of the video range cuts that off, so its pictures are no copies; one that keeps it (excursions) takes them.
#[test]
fn light_that_the_movie_cuts_off() {
    let k = empty("b-place-bright");
    let f = k.dir.join("bright.mov");
    // a patch of 109 % in the last ten pictures alone
    let src = "color=c=gray:size=320x180:rate=25,trim=end_frame=100,format=yuv422p10le,geq=lum='if(gte(N,90)*lt(X,24)*lt(Y,24),1000,300+X)':cb=512:cr=512,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709";
    if !ffmpeg(&[&["-f", "lavfi", "-i", src], PR, TAGS].concat(), &f) {
        return pn_base::skips::missing("ffmpeg");
    }
    let m = import(&k, &f);
    timeline(&k);
    place(&k, &m, 20, 100);
    assert_eq!(taken(&k, "cut.mov", json!({})), Taken::Part, "the seventy before them are taken");
    assert_eq!(taken(&k, "kept.mov", json!({"excursions": true})), Taken::All(80));
    timeline(&k);
    place(&k, &m, 92, 100);
    nothing(taken(&k, "none.mov", json!({})), "beyond the video range", "bright");
    timeline(&k);
    place(&k, &m, 20, 90);
    assert_eq!(taken(&k, "dark.mov", json!({})), Taken::All(70));
}
/// One picture that cannot be decoded, anywhere: it is not handed on, and what lies around it is.
#[test]
fn a_damaged_picture_alone_is_not_taken() {
    let k = empty("b-place-damaged");
    let (f, bad) = (k.dir.join("idr.mp4"), k.dir.join("bad.mp4"));
    if !make(&f, "25", &["-c:v", "libx264", "-qp", "14", "-pix_fmt", "yuv420p", "-g", "1", "-bf", "0"], TAGS) {
        return pn_base::skips::missing("ffmpeg");
    }
    let c = pn_demux::open(&f).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    let mut d = std::fs::read(&f).unwrap();
    for n in [23usize, 70] {
        let s = &t.samples[n];
        let (a, z) = (s.offset as usize + 6, s.offset as usize + s.size as usize);
        d[a..z].iter_mut().enumerate().for_each(|(i, b)| *b = (i * 37 % 251) as u8 ^ 0x5a);
    }
    std::fs::write(&bad, d).unwrap();
    let m = import(&k, &bad);
    timeline(&k);
    place(&k, &m, 0, 60);
    let o = k.ok("render", json!({"op": "add", "path": k.dir.join("x.mov"), "settings": {"codec": "h264", "passthrough": true, "audio": "none"}}));
    let r = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
    assert!(r["state"] == "failed" && r["error"].as_str().unwrap().contains(".parts-") && r["warnings"].to_string().contains("damaged (frame 23)"), "{r}");
    // (the stretch between the two of them)
    timeline(&k);
    place(&k, &m, 24, 70);
    assert_eq!(taken(&k, "between.mov", json!({"codec": "h264"})), Taken::All(46));
}
