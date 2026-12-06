//! Sentences of the core that were open: snapshots (core-snapshots) and very large projects (core-scale, what can be said without a quiet machine).
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn text(p: &Project) -> String {
    let mut q = p.clone();
    q.snapshots.clear();
    // (numbers of what is made go on from where they were, so that none is given twice)
    (q.ui, q.path, q.uuid, q.name, q.next_id) = (Value::Null, String::new(), String::new(), String::new(), 0);
    q.origins = Default::default();
    pn_model::serialize::project_bytes(&q, None).unwrap()
}
/// (timelines, clips in each, media)
fn large(timelines: usize, clips: usize, media: usize) -> Project {
    let mut p = Project { name: "Large".into(), ..Default::default() };
    let r = FrameRate::new(25, 1);
    let mut ids = vec![];
    for i in 0..media {
        let info = MediaInfo {
            container: "mov".into(),
            duration: Time::SECOND * 60,
            fingerprint: i as u64 + 1,
            video: vec![VideoStream { width: 3840, height: 2160, rate: r, frames: 1500, ..Default::default() }],
            audio: vec![AudioStream { channels: 2, sample_rate: 48_000, duration: Time::SECOND * 60, ..Default::default() }],
            meta: [("camera.model".to_string(), "ILCE-7RM5".to_string()), ("lens".to_string(), "FE 24-70mm F2.8 GM II".to_string()), ("iso".to_string(), "800".to_string())].into(),
            color_space: "slog3-sgamut3cine".into(),
            ..Default::default()
        };
        ids.push(p.add_media(MediaItem { name: format!("C{i:04}.MP4"), path: format!("/no/such/disk/CARD{}/C{i:04}.MP4", i / 100), info, offline: true, ..Default::default() }));
    }
    for t in 0..timelines {
        let mut s = Sequence { name: format!("Reel {t}"), rate: r, width: 1920, height: 1080, ..Default::default() };
        let links: Vec<Id> = (0..clips / 2).map(|_| p.new_id()).collect();
        for (k, kind) in [TrackKind::Video, TrackKind::Audio].into_iter().enumerate() {
            let list = (0..clips / 2)
                .map(|i| {
                    Arc::new(Clip { id: p.new_id(), media: ids[(t * 37 + i) % ids.len()], name: format!("C{i:04}"), start: r.from_frame(50 * i as i64), dur: r.from_frame(50), src_in: r.from_frame((i % 30) as i64 * 10), link: links[i], ..Default::default() })
                })
                .collect();
            let track = Track { id: p.new_id(), kind, clips: list, ..Default::default() };
            if k == 0 { s.video.push(Arc::new(track)) } else { s.audio.push(Arc::new(track)) }
        }
        p.add_sequence(s);
    }
    p
}
/// Every snapshot can be branched from, and the branch is that state, whatever was done since; a snapshot costs what changed since the one before, not what
/// the project is: as much in a large project as in a small one.
#[test]
fn branches_are_their_state_and_snapshots_cost_what_changed() {
    let k = empty("b-core4-snap");
    let size = |k: &Kit| pn_model::serialize::project_bytes(&k.p(), None).unwrap().len() as i64;
    let mut costs = vec![];
    for (name, clips) in [("small", 100), ("large", 4000)] {
        k.app.engine.doc.reset(large(1, clips, 20));
        k.ok("snapshot", json!({"op": "add", "name": "0"}));
        let mut states = vec![text(&k.p())];
        for n in 1..=6 {
            let before = size(&k);
            k.ok("marker", json!({"op": "add", "at": format!("{}f", n * 10), "name": format!("mark {n}")}));
            let c = k.p().active().unwrap().video[0].clips[n * 3].id;
            k.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": 10 * n}}));
            k.ok("snapshot", json!({"op": "add", "name": n.to_string()}));
            costs.push((name, size(&k) - before));
            states.push(text(&k.p()));
        }
        k.ok("edit", json!({"op": "delete", "clips": ["track:V1 and from:100f"]}));
        for (n, want) in states.iter().enumerate() {
            let f = k.dir.join(format!("{name}-{n}.pounce"));
            k.ok("snapshot", json!({"op": "branch", "id": n.to_string(), "path": f}));
            let q = serialize::load_project(&f).unwrap();
            assert!(text(&q) == *want, "{name}: the branch of {n}");
            assert_ne!(q.uuid, k.p().uuid);
            // (by the person: an agent that restores is noted with what that changes of the film, as what an AI did)
            k.run_as(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "snapshot", json!({"op": "restore", "id": n.to_string()})).unwrap();
            assert!(text(&k.p()) == *want, "{name}: restored {n}");
        }
    }
    let most = |n: &str| costs.iter().filter(|c| c.0 == n).map(|c| c.1).max().unwrap();
    assert!(most("large") < 4000 && most("large") - most("small") < 500, "{costs:?}");
}
/// 10,000 clips in 100 timelines and 5,000 media: an edit makes anew the timeline that it changes and shares all the others with every state before it, so
/// that neither its time nor its history grows with the project; of that timeline it shares the tracks and clips that it does not touch. Other timelines are
/// neither read nor checked anew for it.
#[test]
fn an_edit_of_a_large_project_touches_what_it_changes() {
    let k = empty("b-core4-scale");
    k.app.engine.doc.reset(large(100, 100, 5_000));
    let sizes = |p: &Project| (p.sequences.len(), p.sequences.values().map(|s| s.tracks().map(|t| t.clips.len()).sum::<usize>()).sum::<usize>(), p.media.len());
    assert_eq!(sizes(&k.p()), (100, 10_000, 5_000));
    let was = k.p();
    let s = was.active_sequence;
    let c = was.seq(s).unwrap().video[0].clips[20].id;
    k.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": 40}}));
    let now = k.p();
    let others = now.sequences.iter().filter(|(i, q)| **i != s && Arc::ptr_eq(q, &was.sequences[i])).count();
    let media = now.media.iter().filter(|(i, m)| Arc::ptr_eq(m, &was.media[i])).count();
    assert_eq!((others, media), (99, 5_000));
    let (a, b) = (was.seq(s).unwrap(), now.seq(s).unwrap());
    assert!(Arc::ptr_eq(&a.audio[0], &b.audio[0]));
    let same = a.video[0].clips.iter().zip(&b.video[0].clips).filter(|(x, y)| Arc::ptr_eq(x, y)).count();
    assert_eq!(same, 49, "one clip of 50 was changed");
    // and after two hundred edits the history holds two hundred small differences: less than a tenth of the project each
    let whole = serialize::project_bytes(&now, None).unwrap().len() as u64;
    let mut grown = vec![];
    for round in 0..4 {
        let before = sys::resident_memory();
        for n in 0..100 {
            k.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": (n + round) % 100}}));
        }
        grown.push(sys::resident_memory().saturating_sub(before) >> 10)
    }
    println!("{grown:?} KB for a hundred edits each, of a project of {} KB", whole >> 10);
    // (the first of them finds room for what every edit needs for a moment)
    assert!(grown[2] + grown[3] < 200 * 400, "{grown:?} KB");
    k.ok("history", json!({"op": "undo", "count": 300}));
    assert_eq!(sizes(&k.p()), (100, 10_000, 5_000));
}
/// Saved, opened and opened again: the same project; what it takes in memory is a small number of times its file. Another timeline is shown without the
/// project being read again.
#[test]
fn a_large_project_is_opened_and_fits() {
    let k = empty("b-core4-open");
    k.app.engine.doc.reset(large(100, 100, 5_000));
    let f = k.dir.join("large.pounce");
    k.ok("project", json!({"op": "save_as", "path": f}));
    let was = text(&k.p());
    let bytes = std::fs::metadata(&f).unwrap().len();
    k.ok("project", json!({"op": "new", "name": "x", "discard": true}));
    let before = sys::resident_memory();
    let t = std::time::Instant::now();
    k.ok("project", json!({"op": "open", "path": f}));
    let took = t.elapsed();
    let grown = sys::resident_memory().saturating_sub(before);
    assert!(text(&k.p()) == was);
    println!("{} MB, opened in {:.2} s (unoptimised), {} MB more in memory", bytes >> 20, took.as_secs_f64(), grown >> 20);
    assert!(grown < 400 << 20, "{} MB", grown >> 20);
    let rev = k.app.engine.doc.revision();
    let p = k.p();
    for id in p.sequences.keys().copied().take(10) {
        k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{id}")}));
        let q = k.p();
        assert!(Arc::ptr_eq(&q.sequences[&id], &p.sequences[&id]), "shown as it was opened");
    }
    assert!(k.app.engine.doc.revision() > rev);
}
/// An archive of proxies alone (core-archive): restored on a Mac where nothing of the originals is, the timeline shows frame for frame what the proxies showed
/// before, and not the originals, which are offline and said to be.
#[test]
fn an_archive_of_proxies_shows_what_they_showed() {
    let Some(k) = film("b-core4-proxies") else { return };
    let ids: Vec<Id> = k.p().media.keys().copied().collect();
    // proxies that hold the same frames, in other colours: what is seen says which of them it is
    let hue = |n: &str, f: std::path::PathBuf| fixture(n, &["-i", f.to_str().unwrap(), "-vf", "hue=h=90:s=0.5", "-an", "-c:v", "prores_ks", "-profile:v", "0"]).unwrap();
    let of = [hue("a-hue.mov", movie().unwrap()), hue("b-hue.mov", movie2().unwrap())];
    let proxies: Vec<std::path::PathBuf> = ids.iter().enumerate().map(|(i, id)| {
        let first = k.p().media[id].info.video[0].frames == 250;
        let to = k.dir.join(format!("proxy{i}.mov"));
        std::fs::copy(&of[!first as usize], &to).unwrap();
        to
    }).collect();
    k.app.engine.doc.edit("proxies", "", |p| { for (i, id) in ids.iter().enumerate() { p.media_mut(*id)?.proxy_path = proxies[i].to_string_lossy().into_owned(); } Ok(()) }).unwrap();
    k.ok("project", json!({"op": "save"}));
    let shown = |k: &Kit, proxy: bool| -> Vec<Vec<u32>> {
        let p = k.p();
        let s = p.active().unwrap().clone();
        [0, 7, 31, 55].into_iter().map(|f| pn_gpu::autorelease(|| {
            let o = pn_render::RenderOpts { proxy, ..pn_render::RenderOpts::new(s.width, s.height) };
            k.app.engine.render_frame(&s, s.rate.from_frame(f), &o).unwrap().px.iter().flatten().map(|x| x.to_bits()).collect()
        })).collect()
    };
    let (by_proxy, by_original) = (shown(&k, true), shown(&k, false));
    assert!(by_proxy != by_original, "the proxies are another film");
    let d = k.dir.join("archive");
    let w = k.ok("project_package", json!({"op": "archive", "path": d, "media": "proxies"}));
    assert!(w["left_out"].as_array().unwrap().len() >= 2, "{w}");
    for x in ["src", "proxy0.mov", "proxy1.mov"] {
        std::fs::rename(k.dir.join(x), k.dir.join(format!("{x} away"))).unwrap();
    }
    let e = empty("b-core4-proxies-there");
    e.ok("project_package", json!({"op": "restore", "path": d, "to": e.dir.join("Film")}));
    assert!(e.p().media.values().all(|m| m.offline));
    let after = shown(&e, true);
    for (f, (a, b)) in after.iter().zip(&by_proxy).enumerate() {
        assert!(a == b, "picture {f} is another one than the proxy showed");
    }
    // the originals are away, and are not shown where they are asked for
    assert!(shown(&e, false) != by_original && shown(&e, false) != by_proxy);
}
