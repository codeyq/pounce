//! Twins (`pn_model::twin`,  with the builds that were published (`POUNCE_REL041`, `POUNCE_REL050`): whatever they do to the versions of a
//! grade and to the strokes of a mask, here the HDR light of each version and the pressure of each stroke is as 0.5.0 left it, and where 0.4.1, which knows
//! neither, changed the lists, as it was.
mod cutting;
mod photos;
mod releases;
use pn_base::Id;
use releases::{release, run};
use serde_json::{Value, json};
use std::path::Path;

/// The name and the light of the grade in use (first) and of every version.
type Lights = Vec<(String, Option<f32>)>;
fn lights(p: &pn_model::Project, clip: Id) -> Lights {
    let c = p.sequences.values().find_map(|s| s.clip(clip)).unwrap();
    c.grade.iter().chain(&c.versions).map(|g| (g.name.clone(), g.pipeline.hdr)).collect()
}
/// The same as a film says it: what the version that wrote it showed, if it knows the light.
fn said(film: &Path, clip: Id) -> Lights {
    fn find(v: &Value, id: Id) -> Option<&Value> {
        match v {
            Value::Object(o) if o.get("id").and_then(Value::as_u64) == Some(id) && o.contains_key("grade") => Some(v),
            Value::Object(o) => o.values().find_map(|x| find(x, id)),
            Value::Array(l) => l.iter().find_map(|x| find(x, id)),
            _ => None,
        }
    }
    let v: Value = serde_json::from_slice(&std::fs::read(film).unwrap()).unwrap();
    let k = find(&v, clip).unwrap();
    let hdr = |g: &Value| (g["name"].as_str().unwrap_or("").to_string(), g["hdr"].as_f64().or(g["pipeline"]["hdr"].as_f64()).map(|x| x as f32));
    k.get("grade").into_iter().chain(k["versions"].as_array().into_iter().flatten()).map(hdr).collect()
}
struct Desk {
    d: photos::Desk,
    clip: String,
    id: Id,
    album: String,
    film: std::path::PathBuf,
}
/// A photo with the versions 1 (light at 150 %), B (none), C (50 %) and D (150 %), which is in use, saved.
fn desk(name: &str) -> Desk {
    let d = photos::desk(name);
    let clip = d.album(&[photos::USUAL])[0].clone();
    let id = pn_commands::id_of(&json!(clip)).unwrap();
    let album = format!("timeline:{}", d.f.app.project().sequences.values().find(|s| s.clip(id).is_some()).unwrap().id);
    let hdr = |v: Value| d.f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"hdr": v}}));
    hdr(json!(150));
    for (n, v) in [("B", json!(null)), ("C", json!(50)), ("D", json!(150))] {
        d.f.call("grade_version", json!({"op": "add", "clip": clip, "name": n, "timeline": album}));
        hdr(v);
    }
    let film = d.dir.join("film.pounce");
    d.f.call("project", json!({"op": "save_as", "path": film}));
    let l = lights(&d.f.app.project(), id);
    assert!(l.len() == 5 && l.iter().any(|x| x.1.is_none()) && l.iter().filter(|x| x.1 == Some(1.5)).count() > 1, "{l:?}");
    d.f.call("project", json!({"op": "close"}));
    Desk { d, clip, id, album, film }
}
/// So many films, each a copy of the first (with what is noted beside it), and what is done to each by the release build: one after the other, in one process.
fn walked(k: &Desk, rel: &str, home: &str, walks: &[Vec<(&str, Value)>]) -> Vec<std::path::PathBuf> {
    let films: Vec<_> = (0..walks.len()).map(|i| k.d.dir.join(format!("{home}-{i}.pounce"))).collect();
    let mut calls = vec![];
    let mut saves = vec![];
    for (f, w) in films.iter().zip(walks) {
        std::fs::copy(&k.film, f).unwrap();
        calls.push(("project", json!({"op": "open", "path": f})));
        calls.extend(w.iter().cloned());
        saves.push(calls.len());
        calls.push(("project", json!({"op": "save"})));
    }
    let a = run(rel, &k.d.dir.join(home), &calls);
    assert!(a.len() == calls.len() && saves.iter().all(|s| a[*s]["saved"].is_string()), "{home}: {} answers to {} calls: {:?}", a.len(), calls.len(), a.iter().filter(|x| x.get("error").is_some()).take(4).collect::<Vec<_>>());
    films
}
struct Dice(u64);
impl Dice {
    fn of(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}
/// What 0.5.0 does to versions and lights, by chance: as it left them, they are here.
#[test]
fn lights_are_as_the_release_050_left_them() {
    let Some(rel) = release("POUNCE_REL050") else { return };
    let k = desk("twins-050");
    let of = |op: &str, more: Value| {
        let mut a = json!({"op": op, "clip": k.clip, "timeline": k.album});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ("grade_version", a)
    };
    let walks: Vec<Vec<(&str, Value)>> = (0..60u64)
        .map(|seed| {
            let (mut d, mut n) = (Dice(seed * 7919 + 3), 4usize);
            (0..1 + d.of(5))
                .map(|step| match d.of(7) {
                    0 | 1 => {
                        let hdr = [json!(null), json!(150), json!(50), json!(0), json!(80)][d.of(5)].clone();
                        ("photo", json!({"op": "edit", "ids": [k.clip], "values": {"hdr": hdr}}))
                    }
                    2 | 3 => of("select", json!({"index": d.of(n)})),
                    4 if n > 1 => {
                        n -= 1;
                        of("remove", json!({"index": d.of(n + 1)}))
                    }
                    5 => of("rename", json!({"index": d.of(n), "name": format!("R{step}")})),
                    6 if d.of(2) == 0 => {
                        n += 1;
                        of("add", json!({"name": format!("N{step}")}))
                    }
                    _ => of("move", json!({"index": d.of(n), "to": d.of(n)})),
                })
                .collect()
        })
        .collect();
    let films = walked(&k, &rel, "home050", &walks);
    let (mut bad, mut without, mut moved) = (vec![], vec![], 0);
    for (f, w) in films.iter().zip(&walks) {
        let want = said(f, k.id);
        moved += (want != said(&k.film, k.id)) as usize;
        let got = lights(&pn_model::serialize::load_project(f).unwrap(), k.id);
        if got != want {
            bad.push(format!("{w:?}: 0.5.0 left {want:?}, here it is {got:?}"))
        }
        // (the same bytes without what is noted beside them: as they come out of a zip or from a service)
        let plain = f.with_extension("plain.pounce");
        std::fs::write(&plain, std::fs::read(f).unwrap()).unwrap();
        let got = lights(&pn_model::serialize::load_project(&plain).unwrap(), k.id);
        if got != want {
            without.push(format!("{w:?}: 0.5.0 left {want:?}, without its note it is {got:?}"))
        }
    }
    println!("{} films, {moved} of them changed; without the note {} are otherwise", films.len(), without.len());
    without.iter().for_each(|w| println!("{w}"));
    assert!(moved > 30, "{moved}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // (what 0.5.0 leaves exactly as 0.4.x would cannot be told from that: few)
    assert!(without.len() * 20 <= films.len(), "{} of {} films without their note:\n{}", without.len(), films.len(), without.join("\n"));
}
/// What 0.4.1 does to versions, whose lights it does not know: each version that was there has its own.
#[test]
fn versions_keep_their_light_whatever_the_release_041_does_to_their_list() {
    let Some(rel) = release("POUNCE_REL041") else { return };
    let k = desk("twins-041");
    let of = |op: &str, more: Value| {
        let mut a = json!({"op": op, "clip": k.clip, "timeline": k.album});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ("grade_version", a)
    };
    let mut walks: Vec<Vec<(&str, Value)>> = (0..40u64)
        .map(|seed| {
            let (mut d, mut n) = (Dice(seed * 104729 + 5), 4usize);
            (0..1 + d.of(4))
                .map(|_| match d.of(3) {
                    0 => of("select", json!({"index": d.of(n)})),
                    1 if n > 1 => {
                        n -= 1;
                        of("remove", json!({"index": d.of(n + 1)}))
                    }
                    _ => of("move", json!({"index": d.of(n), "to": d.of(n)})),
                })
                .collect()
        })
        .collect();
    walks.push(vec![of("rename", json!({"index": 0, "name": "First"}))]);
    walks.push(vec![of("rename", json!({"index": 3, "name": "Last"}))]);
    let films = walked(&k, &rel, "home041", &walks);
    let own = |n: &str| match n {
        "1" | "D" | "First" | "Last" => Some(1.5),
        "C" => Some(0.5),
        _ => None,
    };
    let (mut bad, mut moved) = (vec![], 0);
    for (f, w) in films.iter().zip(&walks) {
        let got = lights(&pn_model::serialize::load_project(f).unwrap(), k.id);
        moved += (got.iter().map(|x| &x.0).ne(said(&k.film, k.id).iter().map(|x| &x.0))) as usize;
        // (the place of the version that is in use is as it was when it was chosen: it is written anew when another one is)
        let used = got[0].0.clone();
        if got.iter().enumerate().any(|(i, x)| (i == 0 || x.0 != used) && x.1 != own(&x.0)) {
            bad.push(format!("{w:?}: {got:?}"))
        }
    }
    assert!(moved > 20, "{moved}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// 0.5.0 clears the strokes of a mask that are all pressed the same, and paints others that are pressed so too: they keep their pressure.
#[test]
fn strokes_that_the_release_050_painted_keep_their_pressure() {
    let Some(rel) = release("POUNCE_REL050") else { return };
    let d = photos::desk("twins-strokes");
    let clip = d.album(&[photos::USUAL])[0].clone();
    let paint = |more: Value, y: f64| {
        let mut a = json!({"op": "mask", "ids": [clip], "part": "brush", "points": [[0.2, y], [0.4, y]], "pressure": [0.3, 0.3]});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ("photo", a)
    };
    let (t, a) = paint(json!({"values": {"exposure": 1}}), 0.2);
    let m = d.f.call(t, a);
    let node = m.to_string().split('"').find(|s| s.starts_with("node:")).unwrap_or_else(|| panic!("a mask: {m}")).to_string();
    for y in [0.3, 0.4] {
        let (t, a) = paint(json!({"mask": node}), y);
        d.f.call(t, a);
    }
    let strokes = |p: &pn_model::Project| -> Vec<(f32, Vec<f32>)> {
        let clips = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips);
        clips.flat_map(|c| &c.grade).flat_map(|g| &g.nodes).flat_map(|n| &n.windows).flat_map(|w| &w.paint).map(|s| (s.points[0][1], s.press.clone())).collect()
    };
    let window = d.f.app.project().sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).flat_map(|c| &c.grade).flat_map(|g| &g.nodes).flat_map(|n| &n.windows).find(|w| !w.paint.is_empty()).map(|w| w.id).expect("a window with strokes");
    assert_eq!(strokes(&d.f.app.project()).len(), 3);
    let film = d.dir.join("film.pounce");
    d.f.call("project", json!({"op": "save_as", "path": film}));
    d.f.call("project", json!({"op": "close"}));
    let album = format!("timeline:{}", pn_model::serialize::load_project(&film).unwrap().sequences.values().find(|s| s.album).unwrap().id);
    let mut calls = vec![("project", json!({"op": "open", "path": film})), ("mask", json!({"op": "paint_clear", "target": format!("window:{window}"), "at": 0, "timeline": album}))];
    calls.extend([0.5, 0.6, 0.7].map(|y| paint(json!({"mask": node}), y)));
    calls.push(("project", json!({"op": "save"})));
    let a = run(&rel, &d.dir.join("home050"), &calls);
    releases::all_well("0.5.0", &a, calls.len());
    let now = strokes(&pn_model::serialize::load_project(&film).unwrap());
    assert_eq!(now, [0.5f32, 0.6, 0.7].map(|y| (y, vec![0.3f32, 0.3])), "{a:?}");
}
/// 0.7.0 does not know the flow of a stroke: it clears those of one picture, paints another one and turns the photo, and each stroke has its own here.
#[test]
fn strokes_keep_their_flow_whatever_the_release_070_does_to_them() {
    let Some(rel) = release("POUNCE_REL070") else { return };
    let d = photos::desk("twins-flow");
    let clip = d.album(&[photos::USUAL])[0].clone();
    let m = d.f.call("photo", json!({"op": "mask", "ids": [clip], "part": "brush", "points": [[0.2, 0.1], [0.4, 0.1]], "flow": 0.3, "values": {"exposure": 1}}));
    let node = m["mask"].as_str().unwrap_or_else(|| panic!("a mask: {m}")).to_string();
    for (y, flow) in [(0.2, 0.6), (0.3, 0.9), (0.4, 1.0), (0.5, 0.45)] {
        d.f.call("photo", json!({"op": "mask", "ids": [clip], "mask": node, "part": "brush", "points": [[0.2, y], [0.4, y]], "flow": flow}));
    }
    fn windows(p: &mut pn_model::Project) -> Vec<&mut pn_model::Window> {
        let clips = p.sequences.values_mut().flat_map(|s| std::sync::Arc::make_mut(s).video.iter_mut()).flat_map(|t| std::sync::Arc::make_mut(t).clips.iter_mut());
        clips.filter_map(|c| std::sync::Arc::make_mut(c).grade.as_mut()).flat_map(|g| std::sync::Arc::make_mut(g).nodes.iter_mut()).flat_map(|n| n.windows.iter_mut()).filter(|w| !w.paint.is_empty()).collect()
    }
    // (some are of another picture, as in a film: those stay when the ones of this one are cleared)
    let window = d.f.app.engine.doc.edit("frames", "", |p| {
        let mut w = windows(p);
        for i in [1, 3, 4] {
            std::sync::Arc::make_mut(&mut w[0].paint[i]).frame = 7
        }
        Ok(w[0].id)
    }).unwrap();
    let film = d.dir.join("film.pounce");
    d.f.call("project", json!({"op": "save_as", "path": film}));
    d.f.call("project", json!({"op": "close"}));
    let album = format!("timeline:{}", pn_model::serialize::load_project(&film).unwrap().sequences.values().find(|s| s.album).unwrap().id);
    let paint = ("photo", json!({"op": "mask", "ids": [clip], "mask": node, "part": "brush", "points": [[0.2, 0.8], [0.4, 0.8], [0.5, 0.8]]}));
    let clear = ("mask", json!({"op": "paint_clear", "target": format!("window:{window}"), "at": 0, "timeline": album}));
    let turn = ("photo", json!({"op": "edit", "ids": [clip], "values": {"turn": 90}}));
    for (n, (what, want)) in [
        (vec![paint.clone()], vec![0.3f32, 0.6, 0.9, 1.0, 0.45, 1.0]),
        (vec![clear.clone()], vec![0.6, 1.0, 0.45]),
        (vec![clear.clone(), paint.clone()], vec![0.6, 1.0, 0.45, 1.0]),
        (vec![turn.clone()], vec![0.3, 0.6, 0.9, 1.0, 0.45]),
    ].into_iter().enumerate() {
        let f = d.dir.join(format!("film{n}.pounce"));
        // (with what is noted beside it)
        assert!(std::process::Command::new("/bin/cp").arg("-p").arg(&film).arg(&f).status().unwrap().success());
        let mut calls = vec![("project", json!({"op": "open", "path": f}))];
        calls.extend(what.clone());
        calls.push(("project", json!({"op": "save"})));
        let a = run(&rel, &d.dir.join("home070"), &calls);
        releases::all_well("0.7.0", &a, calls.len());
        let mut p = pn_model::serialize::load_project(&f).unwrap();
        let now: Vec<f32> = windows(&mut p)[0].paint.iter().map(|s| s.flow).collect();
        assert_eq!(now, want, "{what:?}");
        // and saved here, they are the same again
        let g = d.dir.join(format!("again{n}.pounce"));
        pn_model::serialize::save_project(&p, &g).unwrap();
        let now: Vec<f32> = windows(&mut pn_model::serialize::load_project(&g).unwrap())[0].paint.iter().map(|s| s.flow).collect();
        assert_eq!(now, want, "saved again: {what:?}");
    }
}
