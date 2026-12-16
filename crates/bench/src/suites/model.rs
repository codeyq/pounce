//! Project model: parameters, edits, undo, files. 5,000 clips is a long documentary, 50,000 the stress case.
use crate::harness::*;
use crate::result::Kind;
use crate::scene;
use pn_base::*;
use pn_model::schemas::{self, cv};
use pn_model::*;
use std::hint::black_box;
use std::sync::Arc;

pub fn add(s: &mut Suite) {
    params(s);
    files(s);
    edits(s);
}
fn params(s: &mut Suite) {
    s.add(Weight::Cpu, "model.param.static", "read a stored parameter by index", |c| {
        let sc = schemas::clip_video();
        let mut p = ParamSet::default();
        for id in ["zoom", "position", "opacity", "rotation", "crop", "blend"] {
            if let Some(d) = sc.def(id) {
                p.set(sc, id, d.def.map(|x| x + 1.0), None)?;
            }
        }
        c.cpu(|| p.get(sc, black_box(cv::OPACITY), Time::ZERO));
        Ok(())
    });
    for (id, interp) in [("linear", Interp::Linear), ("bezier", Interp::Bezier)] {
        s.add(Weight::Cpu, format!("model.param.{id}"), format!("evaluate a {id} animation of 100 keys"), move |c| {
            let sc = schemas::clip_video();
            let mut p = ParamSet::default();
            for k in 0..100 {
                p.add_key(sc, "opacity", Keyframe::new(Time::SECOND * k, (k % 100) as f32).with(interp))?;
            }
            let mut t = Time::ZERO;
            c.cpu(|| {
                t = Time((t.0 + 98_765_432) % (FLICKS * 99));
                p.f(sc, cv::OPACITY, t)
            });
            Ok(())
        });
    }
    s.add(Weight::Cpu, "model.param.clip_eval", "everything geometry needs from one clip (12 parameters)", |c| {
        let sc = schemas::clip_video();
        let p = ParamSet::default();
        c.cpu(|| {
            [
                cv::FIT,
                cv::POSITION,
                cv::ZOOM,
                cv::ANCHOR,
                cv::ROTATION,
                cv::PITCH,
                cv::YAW,
                cv::FLIP_H,
                cv::FLIP_V,
                cv::CROP,
                cv::OPACITY,
                cv::BLEND,
            ]
            .iter()
            .map(|i| p.get(sc, *i, Time::ZERO)[0])
            .sum::<f32>()
        });
        Ok(())
    });
    s.add(Weight::Cpu, "model.param.set", "set a vector parameter", |c| {
        let sc = schemas::clip_video();
        let mut p = ParamSet::default();
        let mut k = 0f32;
        c.cpu(|| {
            k += 1.0;
            p.set(sc, "position", [k, -k, 0., 0.], None).is_ok()
        });
        Ok(())
    });
}
/// Nothing is given back any more on other threads (what rows before this one held).
pub(crate) fn settled() {
    for _ in 0..200 {
        let b = crate::alloc::live_bytes();
        std::thread::sleep(std::time::Duration::from_millis(20));
        if crate::alloc::live_bytes() == b {
            return;
        }
    }
}
fn files(s: &mut Suite) {
    for (id, n) in [("5k", 5_000usize), ("50k", 50_000)] {
        s.add(Weight::Cpu, format!("model.save.{id}"), format!("project of {n} clips to JSON bytes"), move |c| {
            let p = scene::project(n);
            let bytes = serialize::project_bytes(&p, None)?.len();
            c.param("bytes", bytes);
            c.cpu(|| serialize::project_bytes(&p, None).map(|s| s.len()));
            Ok(())
        });
        if n == 5_000 {
            s.key()
        }
        s.add(Weight::Cpu, format!("model.journal.{id}"), format!("unsaved work of {n} clips as it is kept after an edit"), move |c| {
            let p = scene::project(n);
            let about = serde_json::json!({"session": "bench"});
            c.param("bytes", serialize::journal_bytes(&about, &p)?.len());
            c.cpu(|| serialize::journal_bytes(&about, &p).map(|s| s.len()));
            Ok(())
        });
        s.add(Weight::Cpu, format!("model.load.{id}"), format!("project of {n} clips from JSON bytes (media offline)"), move |c| {
            // a sound file: the scene gives the same node ids to several clips, which opening puts right
            let text = serialize::project_bytes(&scene::project(n), None)?;
            let text = serialize::project_bytes(&serialize::project_from_str(&text, None)?, None)?;
            c.cpu(|| serialize::project_from_str(&text, None).map(|p| p.media.len()));
            Ok(())
        });
        if n == 5_000 {
            s.key()
        }
    }
    s.add(Weight::Cpu, "model.save_file.5k", "Document::save of 5,000 clips to disk, with backups and fsync", |c| {
        let dir = crate::telemetry::workspace_root().join("media/bench/tmp");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("save.pounce");
        let d = Document::new(scene::project(5_000));
        let (seq, clip) = scene::middle(&d.snapshot());
        c.events("", c.scaled(20), |i| {
            d.edit("rename", "", |p| {
                p.clip_mut(seq, clip)?.name = format!("take {i}");
                Ok(())
            })?;
            d.save(Some(&path)).map(|_| ())
        })?;
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    });
}
/// One edit of a project through the undo document, as a command does it.
fn edit_case(s: &mut Suite, id: &str, about: &str, clips: usize, f: impl Fn(&mut Project, Id, Id, usize) -> Result<()> + Copy + 'static) {
    s.add(Weight::Cpu, id, about, move |c| {
        let d = Document::new(scene::project(clips));
        let (seq, clip) = scene::middle(&d.snapshot());
        // the first edit decides whether the operation exists
        d.edit("probe", "", |p| f(p, seq, clip, 0))?;
        let (mut k, mut failed) = (0, None);
        c.cpu(|| {
            k += 1;
            if let Err(e) = d.edit("bench", "", |p| f(p, seq, clip, k)) {
                failed.get_or_insert(e);
            }
        });
        // a refused edit is fast and proves nothing
        failed.map_or(Ok(()), Err)?;
        c.value("history", Kind::Info, d.history().len() as f64);
        Ok(())
    });
}
fn edits(s: &mut Suite) {
    let param = |p: &mut Project, seq: Id, clip: Id, k: usize| {
        let sc = schemas::clip_video();
        p.clip_mut(seq, clip)?.video.set_f(sc, "opacity", 10.0 + (k % 80) as f32)
    };
    edit_case(s, "model.edit.5k.param", "change one parameter of one clip of 5,000 (slider drag step)", 5_000, param);
    s.key();
    edit_case(s, "model.edit.50k.param", "change one parameter of one clip of 50,000", 50_000, param);
    edit_case(s, "model.edit.5k.grade", "change one grade parameter of one clip of 5,000 (wheel drag step)", 5_000, |p, seq, clip, k| {
        edit::mutate_grade(p, seq, clip, |g| {
            let n = g.nodes.first_mut().context("grade without nodes")?;
            n.params.set_f(schemas::node(), "exposure", (k % 100) as f32 * 0.01)
        })
    });
    s.key();
    edit_case(s, "model.edit.5k.noop", "an edit that changes nothing", 5_000, |_, _, _, _| Ok(()));
    let delta = |k: usize| scene::R60.from_frame(if k.is_multiple_of(2) { 1 } else { -1 });
    edit_case(s, "model.edit.5k.trim", "trim a clip edge by one frame, no ripple", 5_000, move |p, seq, clip, k| {
        edit::trim(p, seq, clip, false, delta(k), false, true).map(|_| ())
    });
    edit_case(s, "model.edit.5k.ripple", "ripple trim by one frame in the middle", 5_000, move |p, seq, clip, k| {
        edit::trim(p, seq, clip, false, delta(k), true, true).map(|_| ())
    });
    edit_case(s, "model.edit.5k.slip", "slip a clip by one frame", 5_000, move |p, seq, clip, k| {
        edit::slip(p, seq, clip, delta(k), true).map(|_| ())
    });
    edit_case(s, "model.edit.5k.move", "move a clip up and down a track", 5_000, |p, seq, clip, k| {
        edit::move_clips(p, seq, &[clip], Time::ZERO, if k.is_multiple_of(2) { 1 } else { -1 }, edit::PlaceMode::Overwrite, false, true)
            .map(|_| ())
    });
    edit_case(s, "model.edit.5k.enable", "enable or disable a clip", 5_000, |p, seq, clip, k| {
        edit::set_enabled(p, seq, &[clip], k % 2 == 0)
    });
    s.add(Weight::Cpu, "model.edit.5k.split", "split at the playhead on all tracks of 5,000 clips, then undo", |c| {
        let d = Document::new(scene::project(5_000));
        let (seq, _) = scene::middle(&d.snapshot());
        let t = d.snapshot().seq(seq).context("sequence")?.duration() / 2 + scene::R60.from_frame(7);
        d.edit("probe", "", |p| edit::split(p, seq, t, &[], true).map(|_| ()))?;
        d.undo();
        let mut failed = None;
        c.cpu(|| {
            if let Err(e) = d.edit("split", "", |p| edit::split(p, seq, t, &[], true).map(|_| ())) {
                failed.get_or_insert(e);
            }
            d.undo();
        });
        failed.map_or(Ok(()), Err)
    });
    s.add(Weight::Cpu, "model.undo.5k.away", "undo + redo of a ripple over 5,000 clips, read back from where old states are put", |c| {
        let d = Document::new(scene::project(5_000));
        d.set_undo_limits(UndoLimits { window: 0, packed: 0, ..Default::default() });
        let (seq, clip) = scene::middle(&d.snapshot());
        for k in 0..20 {
            d.edit("ripple", "", |p| edit::trim(p, seq, clip, false, scene::R60.from_frame(if k % 2 == 0 { 1 } else { -1 }), true, true).map(|_| ()))?;
        }
        d.undo();
        c.cpu(|| d.undo() && d.redo());
        Ok(())
    });
    s.add(Weight::Cpu, "model.undo.5k", "undo + redo on 5,000 clips", |c| {
        let d = Document::new(scene::project(5_000));
        let (seq, clip) = scene::middle(&d.snapshot());
        for k in 0..20 {
            d.edit("rename", "", |p| {
                p.clip_mut(seq, clip)?.name = format!("n{k}");
                Ok(())
            })?;
        }
        c.cpu(|| d.undo() && d.redo());
        Ok(())
    });
    s.key();
    s.add(Weight::Cpu, "model.dirty.5k", "is the project modified? (asked by the window every frame)", |c| {
        let d = Document::new(scene::project(5_000));
        let (seq, clip) = scene::middle(&d.snapshot());
        // the costly case: edited, then back to an equal state
        for n in ["x", ""] {
            d.edit("rename", "", |p| {
                p.clip_mut(seq, clip)?.name = format!("A{n}");
                Ok(())
            })?;
        }
        c.cpu(|| d.dirty());
        Ok(())
    });
    s.add(Weight::Cpu, "model.clone.5k", "clone the project root (what every edit starts with)", |c| {
        let p = scene::project(5_000);
        c.cpu(|| p.clone());
        Ok(())
    });
    s.add(Weight::Cpu, "model.eq.5k", "compare two projects that share everything but one clip", |c| {
        let a = Arc::new(scene::project(5_000));
        let mut b = (*a).clone();
        let (seq, clip) = scene::middle(&b);
        b.clip_mut(seq, clip)?.name = "other".into();
        c.cpu(|| *a == b);
        Ok(())
    });
    s.add(Weight::Cpu, "model.find_clip.5k", "find a clip by id", |c| {
        let p = scene::project(5_000);
        let (seq, clip) = scene::middle(&p);
        let q = p.seq(seq).context("sequence")?.clone();
        c.cpu(|| q.clip(black_box(clip)).is_some());
        Ok(())
    });
    s.add(Weight::Cpu, "model.gesture.5k", "one step of a direct-manipulation drag on 5,000 clips", |c| {
        let d = Document::new(scene::project(5_000));
        let (seq, clip) = scene::middle(&d.snapshot());
        d.gesture_begin("Drag");
        let (mut k, mut failed) = (0, None);
        let sc = schemas::clip_video();
        c.cpu(|| {
            k += 1;
            if let Err(e) = d.gesture(|p| p.clip_mut(seq, clip)?.video.set_f(sc, "opacity", 10.0 + (k % 80) as f32)) {
                failed.get_or_insert(e);
            }
        });
        d.gesture_cancel();
        failed.map_or(Ok(()), Err)
    });
    s.add(Weight::Cpu, "model.validate.5k", "check all invariants (after every command)", |c| {
        let p = scene::project(5_000);
        let errors = validate::validate(&p);
        ensure!(errors.is_empty(), "the benchmark project is not valid: {}", errors[0]);
        c.cpu(|| validate::validate(&p).len());
        Ok(())
    });
    for (id, clips) in [("5k", 5_000), ("50k", 50_000)] {
        s.add(Weight::Cpu, format!("model.validate_edit.{id}"), format!("check the edit of one clip of {clips}"), move |c| {
            let p = scene::project(clips);
            let (seq, clip) = scene::middle(&p);
            let mut q = p.clone();
            q.clip_mut(seq, clip)?.name = "x".into();
            ensure!(validate::validate_edit(&p, &q).is_empty(), "the edit is not sound");
            c.cpu(|| validate::validate_edit(&p, &q).len());
            Ok(())
        });
    }
    for (id, clips) in [("2k", 2_000), ("20k", 20_000)] {
        s.add(Weight::Cpu, format!("model.memory.{id}"), format!("what a project of {clips} clips holds in memory once it is open"), move |c| {
            let text = serialize::project_bytes(&scene::project(clips), None)?;
            settled();
            let b0 = crate::alloc::live_bytes();
            let p = serialize::project_from_str(&text, None)?;
            let held = (crate::alloc::live_bytes() - b0) as f64;
            c.value("bytes", Kind::Bytes, held);
            c.value("bytes_per_clip", Kind::Bytes, held / clips as f64);
            c.value("clip", Kind::Info, std::mem::size_of::<Clip>() as f64);
            c.value("file", Kind::Info, text.len() as f64);
            drop(p);
            Ok(())
        });
    }
    s.add(Weight::Cpu, "model.memory.later", "what a film of 10,128 clips in 100 timelines holds once it is open: its other timelines read later, and read whole", |c| {
        let dir = std::env::temp_dir().join(format!("pounce-bench-later-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let f = dir.join("large.pounce");
        Document::new(large_film()).save(Some(&f))?;
        let whole = dir.join("whole.pounce");
        std::fs::write(&whole, std::fs::read(&f)?)?;
        let mut held = |g: &std::path::Path| -> Result<(f64, usize)> {
            settled();
            let b0 = crate::alloc::live_bytes();
            let p = serialize::load_project(g)?;
            let n = p.sequences.glances().count() + use_counts(&p).len();
            let held = (crate::alloc::live_bytes() - b0) as f64;
            let unread = p.sequences.unread();
            drop(black_box((p, n)));
            Ok((held, unread))
        };
        let (later, unread) = held(&f)?;
        let (all, none) = held(&whole)?;
        let _ = std::fs::remove_file(&f);
        let _ = std::fs::remove_file(&whole);
        let _ = std::fs::remove_dir(&dir);
        ensure!(unread == 99 && none == 0, "read later: {unread} unread; read whole: {none}");
        c.value("bytes_read_later", Kind::Bytes, later);
        c.value("bytes_read_whole", Kind::Bytes, all);
        Ok(())
    });
    s.add(Weight::Cpu, "model.history.memory", "memory of 500 undo steps on 5,000 clips", |c| {
        let d = Document::new(scene::project(5_000));
        let (seq, clip) = scene::middle(&d.snapshot());
        settled();
        let b0 = crate::alloc::live_bytes();
        for k in 0..499 {
            d.edit("rename", "", |p| {
                p.clip_mut(seq, clip)?.name = format!("n{k}");
                Ok(())
            })?;
        }
        c.value("bytes_per_step", Kind::Bytes, (crate::alloc::live_bytes() - b0) as f64 / 499.0);
        Ok(())
    });
}
/// A large film: 1,000 shots with their sound and titles in the open timeline, about 24 in each of 99 others, 5,000 media.
pub(crate) fn large_film() -> Project {
    let r = FrameRate::new(25, 1);
    let mut p = Project::default();
    let d = r.from_frame(100_000);
    let m: Vec<Id> = (0..5_000)
        .map(|i| {
            let v = VideoStream { codec: "h264".into(), rate: r, duration: d, width: 3840, height: 2160, frames: 100_000, par: 1.0, ..Default::default() };
            let a = AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() };
            let info = MediaInfo { duration: d, video: vec![v], audio: vec![a], ..Default::default() };
            p.add_media(MediaItem { name: format!("C{i:04}.MP4"), path: format!("/no/such/disk/C{i:04}.MP4"), info, offline: true, ..Default::default() })
        })
        .collect();
    let mut film = 0;
    for t in 0..100usize {
        let n = if t == 0 { 1000i64 } else { 24 };
        let (mut v, mut a, mut o) = (vec![], vec![], vec![]);
        for i in 0..n {
            let link = p.new_id();
            let x = Clip { id: p.new_id(), link, media: m[(t * 37 + i as usize) % m.len()], name: format!("shot {i}"), start: r.from_frame(50 * i), dur: r.from_frame(50), src_in: r.from_frame(1000 + i), ..Default::default() };
            a.push(Arc::new(Clip { id: p.new_id(), ..x.clone() }));
            v.push(Arc::new(x));
            let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("title {i}"), start: r.from_frame(50 * i + 5), dur: r.from_frame(20), ..Default::default() };
            c.gen_params.set_text("text", &format!("title {i}"));
            o.push(Arc::new(c));
        }
        let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
        let (video, audio) = (vec![track(TrackKind::Video, v), track(TrackKind::Video, o)], vec![track(TrackKind::Audio, a)]);
        let s = p.add_sequence(Sequence { name: format!("Reel {t}"), rate: r, width: 1920, height: 1080, video, audio, ..Default::default() });
        if t == 0 {
            film = s
        }
    }
    p.active_sequence = film;
    p
}
