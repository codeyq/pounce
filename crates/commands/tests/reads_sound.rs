//! The tools of sound, read one by one: automation, buses, recording, plug-ins, the sound library, production.
mod reads;
use reads::*;

#[test]
fn automation() {
    let f = film("automation");
    let (app, mut bad) = (&f.app, Wrong::default());
    let pts = json!([[0.5, -6], [1, -3]]);
    for (a, w) in [
        (json!({"op": "write", "target": "track:A1", "param": "nothing", "points": pts}), "nothing"),
        (json!({"op": "clear", "target": "track:A1", "param": "nothing"}), "nothing"),
        (json!({"op": "clear", "target": "track:A1", "param": "volume"}), "volume"),
        (json!({"op": "write", "target": "track:A1", "param": "volume", "points": pts, "mode": "read"}), "read"),
        (json!({"op": "write", "target": "track:A1", "param": "volume", "points": [[-1, 0], [1, 0]]}), "-"),
        (json!({"op": "write", "target": "track:A1", "param": "volume", "points": [["soon", 0], [1, 0]]}), "soon"),
        (json!({"op": "write", "target": "track:A1", "param": "volume", "points": [[0, "loud"]]}), "number"),
        (json!({"op": "write", "target": "track:A1", "param": "volume", "points": pts, "from": 1}), "from"),
        (json!({"op": "draw", "target": "track:A1", "param": "volume", "from": 0, "to": 2, "v0": -6, "v1": 0, "period": 0.5}), "period"),
        (json!({"op": "draw", "target": "track:A1", "param": "volume", "from": 0, "to": 2, "v0": -6, "v1": 0, "shape": "exp", "period": 0.5}), "period"),
        (json!({"op": "draw", "target": "track:A1", "param": "volume", "from": 0, "to": 2, "v0": -6, "v1": 0, "held": true}), "held"),
        (json!({"op": "draw", "target": "track:A1", "param": "volume", "from": 2, "to": 1, "v0": -6, "v1": 0}), "from"),
        (json!({"op": "draw", "target": "track:A1", "param": "volume", "from": 0, "to": 2, "v0": -6, "v1": 0, "mode": "trim"}), "mode"),
        (json!({"op": "mode", "target": "track:A1", "targets": ["track:A2"], "mode": "touch"}), "target"),
        (json!({"op": "mode", "targets": ["master"], "mode": "touch"}), "master"),
        (json!({"op": "mode", "targets": ["track:A1"], "mode": "touch", "param": "volume"}), "param"),
        (json!({"op": "list", "target": "track:A9"}), "A9"),
        (json!({"op": "list", "target": f.v}), "keyframe"),
        (json!({"op": "write", "target": "track:V1", "param": "opacity", "points": pts}), "V1"),
    ] {
        bad.no(app, "audio_automation", a, &[w]);
    }
    // outside of what the parameter has: said
    bad.says(app, "audio_automation", json!({"op": "write", "target": "track:A1", "param": "volume", "points": [[0.5, 99], [1, 0]]}), &["clamped"]);
    bad.says(app, "audio_automation", json!({"op": "draw", "target": "track:A1", "param": "volume", "from": 2, "to": 3, "v0": -500, "v1": 0}), &["clamped"]);
    bad.rehearsed(app, "audio_automation", json!({"op": "draw", "target": "track:A1", "param": "pan", "from": 0, "to": 2, "v0": -60, "v1": 60, "shape": "sine", "period": 0.5}));
    bad.rehearsed(app, "audio_automation", json!({"op": "clear", "target": "track:A1", "param": "pan"}));
    bad.end()
}
#[test]
fn buses() {
    let f = film("buses");
    let (app, mut bad) = (&f.app, Wrong::default());
    ok(app, "audio_bus", json!({"op": "add", "name": "Music", "sources": ["A2"]}));
    ok(app, "audio_bus", json!({"op": "group", "name": "Voices", "sources": ["A1"]}));
    for (a, w) in [
        (json!({"op": "add", "sources": ["A1"], "level": -6}), "level"),
        (json!({"op": "add", "how": "send"}), "sources"),
        (json!({"op": "add", "sources": []}), "sources"),
        (json!({"op": "add", "sources": ["V1"]}), "V1"),
        (json!({"op": "add", "sources": ["A9"]}), "A9"),
        (json!({"op": "add", "name": "B2"}), "B2"),
        (json!({"op": "add", "name": "main"}), "main"),
        (json!({"op": "add", "name": "none"}), "none"),
        (json!({"op": "add", "name": "x", "to": "main"}), "to"),
        (json!({"op": "remove", "bus": "B9"}), "B9"),
        (json!({"op": "remove", "bus": "bus:99999"}), "99999"),
        (json!({"op": "remove", "bus": "nix"}), "nix"),
        (json!({"op": "move", "bus": "B1", "index": 9}), "9"),
        (json!({"op": "move", "bus": "B1", "index": -1}), "-1"),
        (json!({"op": "set", "bus": "B1", "values": {}}), "values"),
        (json!({"op": "set", "bus": "B1", "group": "Voices", "values": {"name": "x"}}), "bus"),
        (json!({"op": "set", "bus": "B1", "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "route", "sources": ["A1"], "to": "B9"}), "B9"),
        (json!({"op": "route", "to": "B1"}), "sources"),
        (json!({"op": "route", "sources": ["B1"], "to": "B1"}), "circle"),
        (json!({"op": "route", "sources": ["A1"], "to": "none"}), "sends"),
        (json!({"op": "send", "source": "A1", "to": "main"}), "bus"),
        (json!({"op": "send", "source": "A1", "to": "B1", "name": "x"}), "name"),
        (json!({"op": "send_remove", "source": "A1", "to": "B1"}), "send"),
        (json!({"op": "send_remove", "to": "B1"}), "source"),
        (json!({"op": "group", "group": "Voices"}), "sources"),
        (json!({"op": "group", "group": "none"}), "sources"),
        (json!({"op": "group", "group": "Voices", "name": "x", "sources": ["A2"]}), "name"),
        (json!({"op": "group", "group": "nix", "sources": ["A2"]}), "nix"),
        (json!({"op": "group_remove", "group": "nix"}), "nix"),
        (json!({"op": "group_remove", "group": "Voices", "bus": "B1"}), "bus"),
    ] {
        bad.no(app, "audio_bus", a, &[w]);
    }
    for a in [
        json!({"op": "add", "name": "Two", "sources": ["A1"], "how": "send", "level": -6}),
        json!({"op": "move", "bus": "Two", "index": 0}),
        json!({"op": "send", "source": "A1", "to": "Music", "level": -3, "pre": true}),
        json!({"op": "send_remove", "source": "A1", "to": "Music"}),
        json!({"op": "set", "bus": "Music", "values": {"muted": true}}),
        json!({"op": "group", "group": "none", "sources": ["A1"]}),
        json!({"op": "group_remove", "group": "Voices"}),
        json!({"op": "remove", "bus": "Two"}),
    ] {
        bad.rehearsed(app, "audio_bus", a);
    }
    bad.says(app, "audio_bus", json!({"op": "send", "source": "A1", "to": "Music", "level": 900}), &["clamped"]);
    // two of one name: which is meant is asked
    ok(app, "audio_bus", json!({"op": "add", "name": "Music"}));
    bad.no(app, "audio_bus", json!({"op": "remove", "bus": "Music"}), &["2", "Music"]);
    ok(app, "audio_bus", json!({"op": "group", "name": "G", "sources": ["A1"]}));
    ok(app, "audio_bus", json!({"op": "group", "name": "G", "sources": ["A2"]}));
    bad.no(app, "audio_bus", json!({"op": "group_remove", "group": "G"}), &["2", "G"]);
    bad.end()
}
/// aud-busses: no circle can be made, by whatever way: of six buses every connection that two hundred calls by chance ask for (outputs and sends, from tracks
/// and buses, to tracks' own buses and to others) is taken when it closes none and refused with its reason when it does, and then nothing is changed.
#[test]
fn circles_are_refused_however_they_are_made() {
    let f = film("circles");
    let app = &f.app;
    let n = 6usize;
    for k in 0..n {
        ok(app, "audio_bus", json!({"op": "add", "name": format!("c{k}")}));
    }
    let id = |k: usize| app.project().active().unwrap().buses[k].id;
    // what goes where, by another way of counting: (from, to) by output or send
    let mut outs: Vec<Option<usize>> = vec![None; n];
    let mut sends: Vec<(usize, usize)> = vec![];
    let reach = |outs: &[Option<usize>], sends: &[(usize, usize)], a: usize, b: usize| {
        let (mut todo, mut seen) = (vec![a], vec![false; n]);
        while let Some(x) = todo.pop() {
            if x == b {
                return true;
            }
            if !std::mem::replace(&mut seen[x], true) {
                todo.extend(outs[x]);
                todo.extend(sends.iter().filter(|s| s.0 == x).map(|s| s.1));
            }
        }
        false
    };
    let mut seed = 3u64;
    let mut dice = move |k: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % k
    };
    let (mut taken, mut refused) = (0, 0);
    for _ in 0..200 {
        let (a, b) = (dice(n), dice(n));
        let kind = dice(5);
        let before = serde_json::to_string(&*app.project()).unwrap();
        let (call, circle) = match kind {
            0 | 1 => {
                // (the output it has now is replaced)
                let mut o = outs.clone();
                o[a] = None;
                (json!({"op": "route", "sources": [format!("bus:{}", id(a))], "to": format!("bus:{}", id(b))}), reach(&o, &sends, b, a))
            }
            2 | 3 => (json!({"op": "send", "source": format!("bus:{}", id(a)), "to": format!("bus:{}", id(b)), "level": -6}), reach(&outs, &sends, b, a)),
            _ => (json!({"op": "route", "sources": [format!("bus:{}", id(a))], "to": "main"}), false),
        };
        match (pn_gpu::autorelease(|| app.call(&Ctx::none(), "audio_bus", call.clone())), circle) {
            (Ok(_), false) => {
                taken += 1;
                match kind {
                    0 | 1 => outs[a] = Some(b),
                    2 | 3 => if !sends.contains(&(a, b)) { sends.push((a, b)) },
                    _ => outs[a] = None,
                }
            }
            (Err(e), true) => {
                refused += 1;
                let e = format!("{e:#}");
                assert!(e.contains("circle"), "{call}: {e}");
                assert_eq!(serde_json::to_string(&*app.project()).unwrap(), before, "{call}: refused, and changed");
            }
            (r, _) => panic!("{call}: {:?}, {} a circle: {outs:?} {sends:?}", r.map(|o| o.json), if circle { "it closes" } else { "it does not close" }),
        }
        let q = app.project().active().unwrap().clone();
        assert!(pn_model::mixing::bus_order(&q.buses).is_some());
        // it is as it was said
        for k in 0..n {
            assert_eq!(q.buses[k].feed.out, outs[k].map_or(0, |b| q.buses[b].id), "bus {k}");
        }
    }
    assert!(taken > 40 && refused > 40, "{taken} {refused}");
    // a whole project with a circle in it cannot be made by a file either: it is opened without
    assert_eq!(pn_model::validate::validate(&app.project()), Vec::<String>::new());
}
#[test]
fn recording_and_plug_ins() {
    let f = film("recording");
    let (app, mut bad) = (&f.app, Wrong::default());
    let pic = app.project().media.values().find(|m| m.info.has_video()).unwrap().id;
    for (a, w) in [
        (json!({"op": "start", "track": "V1"}), "audio track"),
        (json!({"op": "start", "track": "A9"}), "A9"),
        (json!({"op": "start", "track": "A1", "at": "marker:nix"}), "nix"),
        (json!({"op": "start", "track": "A1", "at": 2, "until": 1}), "punch out"),
        (json!({"op": "start", "track": "A1", "preroll": 99}), "preroll"),
        (json!({"op": "start", "track": "A1", "count": -1}), "count"),
        (json!({"op": "start", "track": "A1", "count": 99}), "count"),
        (json!({"op": "start", "track": "A1", "beat": 0}), "beat"),
        (json!({"op": "start", "track": "A1", "text": "x"}), "text"),
        (json!({"op": "takes", "track": "A1", "clip": f.s}), "not both"),
        (json!({"op": "takes"}), "track or clip"),
        (json!({"op": "use", "clip": f.s, "media": format!("media:{pic}")}), "not a take"),
        (json!({"op": "use", "clip": f.s, "media": "media:99999"}), "99999"),
        (json!({"op": "prompt", "at": "soon"}), "soon"),
        (json!({"op": "state", "at": 1}), "at"),
    ] {
        bad.no(app, "audio_record", a, &[w]);
    }
    bad.rehearsed(app, "audio_record", json!({"op": "script", "text": "one\n[00:00:02:00] two"}));
    bad.check(app.project().active().unwrap().script.contains("two"), "the script".into());
    // as it is described: "" clears it
    bad.rehearsed(app, "audio_record", json!({"op": "script", "text": ""}));
    bad.check(app.project().active().unwrap().script.is_empty(), "the script is there still".into());
    // a take is of sound: it goes under no picture
    let sound = app.project().media.values().find(|m| !m.info.has_video()).unwrap().id;
    app.engine.doc.edit("take", "", |p| { std::sync::Arc::make_mut(p.media.get_mut(&sound).unwrap()).info.meta.insert(pn_engine::takes::T0.into(), "0".into()); Ok(()) }).unwrap();
    bad.no(app, "audio_record", json!({"op": "use", "clip": f.v, "media": format!("media:{sound}")}), &["V1"]);
    for (a, w) in [
        (json!({"op": "preset", "fx": "fx:99999", "number": 0}), "99999"),
        (json!({"op": "state", "fx": "fx:99999"}), "99999"),
        (json!({"op": "look", "id": "aufx:nix1:none"}), "nix1"),
        (json!({"op": "presets", "id": "aufx:nix1:none"}), "nix1"),
        (json!({"op": "presets", "id": "aufx:nix1:none", "number": 1}), "number"),
        (json!({"op": "list", "fx": "fx:1"}), "fx"),
    ] {
        bad.no(app, "audio_units", a, &[w]);
    }
    bad.no(app, "audio_monitor", json!({"op": "state", "mode": "mono"}), &["mode"]);
    bad.end()
}
#[test]
fn sound_library() {
    let f = film("library");
    let (app, mut bad) = (&f.app, Wrong::default());
    let door = wav(&f.dir, "sfx/door.wav", 1);
    let sfx = f.dir.join("sfx");
    ok(app, "sound_library", json!({"op": "index", "paths": [sfx]}));
    for (a, w) in [
        (json!({"op": "index", "paths": []}), "paths"),
        (json!({"op": "index", "paths": [f.dir.join("nix")]}), "nix"),
        (json!({"op": "index", "path": sfx}), "path"),
        (json!({"op": "tag", "paths": [door]}), "add"),
        (json!({"op": "tag", "paths": [f.dir.join("nix.wav")], "add": ["x"]}), "nix.wav"),
        (json!({"op": "tag", "paths": [], "add": ["x"]}), "paths"),
        (json!({"op": "tag", "path": door, "add": ["x"], "remove": ["x"]}), "x"),
        (json!({"op": "forget", "path": f.dir.join("nix")}), "nix"),
        (json!({"op": "search", "text": "door", "limit": 0}), "limit"),
        (json!({"op": "search", "text": "door", "limit": -4}), "limit"),
        (json!({"op": "search", "text": "door", "channels": -1}), "channels"),
        (json!({"op": "search", "text": "door", "longer": 5, "shorter": 1}), "longer"),
        (json!({"op": "search", "text": "door", "tags": ["x"]}), "tags"),
        (json!({"op": "audition", "path": f.dir.join("nix.wav")}), "nix.wav"),
        (json!({"op": "audition", "path": door, "from": 99}), "99"),
        (json!({"op": "audition", "path": door, "from": -1}), "-1"),
        (json!({"op": "audition", "path": f.dir.join("in/still.png")}), "no sound"),
        (json!({"op": "add", "path": f.dir.join("nix.wav")}), "nix.wav"),
        (json!({"op": "add", "path": door, "track": "V1"}), "V1"),
        (json!({"op": "add", "path": door, "track": "A9"}), "A9"),
        (json!({"op": "add", "path": door, "track": "A1", "mode": "top"}), "track"),
        (json!({"op": "add", "path": door, "at": "marker:nix"}), "nix"),
        (json!({"op": "add", "path": door, "at": -1}), "-"),
        (json!({"op": "add", "path": f.dir.join("in/still.png")}), "no sound"),
        (json!({"op": "add", "path": door, "favourite": true}), "favourite"),
    ] {
        bad.no(app, "sound_library", a, &[w]);
    }
    bad.says(app, "sound_library", json!({"op": "add", "path": door, "at": 20, "track": "A2", "volume": 900}), &["clamped"]);
    bad.rehearsed(app, "sound_library", json!({"op": "add", "path": door, "at": 10, "track": "A2", "volume": -6}));
    bad.rehearsed(app, "sound_library", json!({"op": "add", "path": door, "at": 12, "track": "A2", "mode": "insert", "sync": "peak"}));
    bad.end()
}
#[test]
fn production() {
    let f = film("production");
    let (app, mut bad) = (&f.app, Wrong::default());
    let fx = ok(app, "fx", json!({"op": "add", "target": f.s, "type": "reverb"}))["fx"][0].as_str().unwrap().to_string();
    let dir = pn_base::support_dir().join("Sound");
    let files = || -> usize { walk(&dir) };
    let before = files();
    for (a, w) in [
        (json!({"op": "bounce", "clips": [f.s], "target": "track:A1"}), "not both"),
        (json!({"op": "bounce", "clips": [f.s], "from": 1, "to": 2}), "from"),
        (json!({"op": "bounce", "clips": [f.v]}), "not sound"),
        (json!({"op": "bounce", "target": "track:V1"}), "V1"),
        (json!({"op": "bounce", "target": "track:A9"}), "A9"),
        (json!({"op": "bounce", "target": "bus:B4"}), "B4"),
        (json!({"op": "bounce", "target": f.s}), "bounce"),
        (json!({"op": "bounce", "clips": [f.s], "level": -3}), "level"),
        (json!({"op": "type_preset", "clips": [f.s]}), "type"),
        (json!({"op": "type_preset", "clips": [f.v], "type": "music"}), "not sound"),
        (json!({"op": "type_preset", "clips": [f.s], "type": "music", "clean": 50}), "clean"),
        (json!({"op": "type_preset", "clips": [f.s], "type": "dialogue", "clean": 500}), "clean"),
        (json!({"op": "type_preset", "clips": [f.s], "type": "dialogue", "clean": -5}), "clean"),
        (json!({"op": "type_preset", "clips": [f.s], "type": "dialogue", "level": -90}), "level"),
        (json!({"op": "auto_mix", "music": 900}), "music"),
        (json!({"op": "auto_mix", "level": 3}), "level"),
        (json!({"op": "auto_mix", "clips": [f.s]}), "clips"),
        (json!({"op": "fit_music", "clips": [f.s]}), "dur"),
        (json!({"op": "fit_music", "clips": [f.s], "dur": "-3"}), "-3"),
        (json!({"op": "fit_music", "clips": [f.s], "dur": "3", "way": -1}), "way"),
        (json!({"op": "fit_music", "clips": [f.v], "dur": "3"}), "not sound"),
        (json!({"op": "beats", "clips": [f.s], "mark": false, "every": "bar"}), "every"),
        (json!({"op": "beats", "clips": [f.s], "dur": "1"}), "dur"),
        (json!({"op": "learn_noise", "fx": "fx:99999", "from": 0, "to": 1}), "99999"),
        (json!({"op": "learn_noise", "fx": fx, "from": 0, "to": 1}), "noise_reduction"),
        (json!({"op": "learn_noise", "fx": fx, "from": 1, "to": 1}), "range is empty"),
        (json!({"op": "remove_silence", "clips": [f.s], "min_silence": 0}), "min_silence"),
        (json!({"op": "remove_silence", "clips": [f.s], "level": -6}), "level"),
        (json!({"op": "remove_silence", "clips": [f.s], "ripple_tracks": ["A1"]}), "ripple_tracks"),
    ] {
        bad.no(app, "audio_process", a, &[w]);
    }
    bad.check(files() == before, format!("refused, and {} files more", files() - before));
    // what writes files is not done in a rehearsal, it is told
    for a in [json!({"op": "bounce", "clips": [f.s], "dry_run": true}), json!({"op": "bounce", "target": "master", "dry_run": true})] {
        let o = ok(app, "audio_process", a);
        bad.check(o["done"] == false && o["would"].is_string(), format!("{o}"));
    }
    bad.check(files() == before, format!("rehearsed, and {} files more", files() - before));
    // on a locked track nothing is made either
    ok(app, "track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
    bad.no(app, "audio_process", json!({"op": "bounce", "clips": [f.s]}), &["locked"]);
    bad.check(files() == before, format!("locked, and {} files more", files() - before));
    ok(app, "track", json!({"op": "set", "track": "A1", "values": {"locked": false}}));
    // the effects that were there are named when they go
    bad.says(app, "audio_process", json!({"op": "type_preset", "clips": [f.s], "type": "music"}), &["reverb"]);
    bad.end()
}
fn walk(d: &std::path::Path) -> usize {
    std::fs::read_dir(d).map(|l| l.flatten().map(|e| if e.path().is_dir() { walk(&e.path()) } else { 1 }).sum()).unwrap_or(0)
}
