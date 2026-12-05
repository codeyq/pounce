//! The same frame is the same picture, the first time too: what a process draws before it has compiled anything is, byte for byte, what it draws later and
//! what it delivers.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::*;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What a process of its own is to draw.
const DRAWS: &str = "POUNCE_B_SOLID";
/// A process that draws ends by itself after so long.
const LIMIT: Duration = Duration::from_secs(180);

/// Nothing of the composition nodes' own disk cache, and an end whatever happens.
fn alone() {
    std::thread::spawn(|| {
        std::thread::sleep(LIMIT);
        eprintln!("it takes longer than {LIMIT:?}");
        std::process::exit(3)
    });
}
/// Draws in a new process what `test` draws when it is told so, and gives the lines that begin with `=`.
fn elsewhere(test: &str, what: &str) -> Vec<String> {
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", test, "--nocapture", "--test-threads=1"]).env(DRAWS, what).output().unwrap();
    assert!(o.status.success(), "{what}: {}\n{}", o.status, String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.split_once('=').map(|x| x.1.to_string())).collect()
}
fn bytes(plan: &Plan, f: &dyn Frames) -> (Vec<u8>, RenderInfo) {
    let q = &gpu().main;
    let t = q.texture(plan.opts.w, plan.opts.h, fmt::RGBA16F);
    let b = q.buffer(plan.opts.w as usize * plan.opts.h as usize * 8);
    let mut cmd = q.cmd("b_solid");
    let info = Renderer::global().render(&mut cmd, plan, f, &t, q).unwrap();
    cmd.copy_to_buffer(&t, &b);
    cmd.commit().wait().unwrap();
    (b.read::<u8>(0, b.len()), info)
}
/// Pictures of one moment, as they come in a process: the first ones, until nothing is compiled any more; what is delivered then, with what is kept of them;
/// and `later` others of which nothing was kept, the delivered one last. Says what the last one is, and which of the others are not the same to the byte.
fn first_and_later(plan: &dyn Fn(bool) -> Plan, f: &dyn Frames, later: usize) -> (u64, Vec<String>) {
    let begun = Instant::now();
    let (seen, delivered) = (plan(false), plan(true));
    let mut all = vec![];
    loop {
        let (b, i) = bytes(&seen, f);
        all.push((format!("picture {}", all.len()), b));
        // (code that never comes: what is drawn is compared all the same)
        if i.interpreted == 0 || begun.elapsed() > Duration::from_secs(30) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2))
    }
    all.push(("the delivered one".into(), bytes(&delivered, f).0));
    for i in 0..later {
        pn_render::comp::purge();
        titles::purge();
        all.push((format!("made again {i}"), bytes(&seen, f).0))
    }
    pn_render::comp::purge();
    let want = bytes(&delivered, f).0;
    let other = |b: &[u8]| b.iter().zip(&want).filter(|(a, b)| a != b).count();
    (hash64(&want, 0), all.iter().map(|(n, b)| (n, other(b))).filter(|x| x.1 > 0).map(|(n, k)| format!("{n}: {k} of {} bytes", want.len())).collect())
}
/// Titles of letters that are bodies.
fn solids() -> Vec<&'static str> {
    let s = schemas::title();
    schemas::TITLE_PRESETS.iter().map(|p| p.id).filter(|id| titles::preset(id).unwrap().float(s, "d3", Time::ZERO) > 0.5).collect()
}
fn title(id: &str, at: f64, o: &RenderOpts) -> Plan {
    let mut s = Setup::new(1920, 1080);
    s.clip = Clip { kind: ClipKind::Title, media: 0, gen_params: titles::preset(id).unwrap(), dur: Time::SECOND * 4, ..s.clip };
    let (p, q) = s.build();
    Plan::build(&p, &q, q.rate.snap_down(Time::from_secs(at)), o)
}
/// Every preset of a 3D title, in many new processes: as a small draft and as the viewer has it, at whichever moment it is drawn first.
#[test]
fn a_3d_title_is_the_same_from_its_first_picture_on() {
    let none = |_: &Need| None;
    if let Ok(w) = std::env::var(DRAWS) {
        alone();
        let [id, at, h] = w.split(' ').collect::<Vec<_>>().try_into().unwrap();
        let h: u32 = h.parse().unwrap();
        let quality = if h < 200 { Quality::Draft } else { Quality::Normal };
        let of = |exact| title(id, at.parse().unwrap(), &RenderOpts { quality, exact, ..RenderOpts::new(h * 16 / 9, h) });
        let (hash, wrong) = first_and_later(&of, &none, 6);
        println!("\n={hash:016x}");
        wrong.iter().for_each(|x| println!("={x}"));
        return;
    }
    let ids = solids();
    assert!(ids.len() >= 2 && ids.contains(&"solid"), "{ids:?}");
    let mut wrong = vec![];
    for id in ids {
        for h in [90, 360] {
            let mut seen = BTreeMap::new();
            for at in [1.28, 0.04, 2.0, 3.8] {
                let of = elsewhere("a_3d_title_is_the_same_from_its_first_picture_on", &format!("{id} {at} {h}"));
                let (hash, w) = of.split_first().expect("it draws");
                *seen.entry(hash.clone()).or_insert(0) += 1;
                wrong.extend(w.iter().map(|x| format!("{id} {h} at {at}: {x}")))
            }
            // (they stand still)
            if seen.len() != 1 {
                wrong.push(format!("{id} {h}: other pictures in other processes: {seen:?}"))
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap_or_else(|| panic!("{kind}"));
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap_or_else(|e| panic!("{kind}.{id}: {e}"))
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
/// A composition in which a node does something: over the clip, in a row of others that are pixel operations, so that they become one kernel.
fn graph(p: &mut Project, g: Id, l: Id, kind: &str) {
    use comp_kinds::PortType as T;
    let k = comp_kinds::kind(kind).unwrap();
    let v = match kind {
        "shape" => json!({"stroke": true, "dash": 30, "repeat": 2, "fill_type": "linear"}),
        "key.screen" | "plate" => json!({"screen": "#3a5a78"}),
        "text" => json!({"text": "Ab", "size": 400}),
        "3d.text" => json!({"text": "Ab", "size": 400, "d3": true}),
        _ => json!({}),
    };
    let id = add(p, g, kind, v);
    if k.id == "media" {
        let m = p.comp(g).unwrap().find(l).unwrap().media;
        mutate_comp(p, g, |_, c| {
            c.find_mut(id).unwrap().media = m;
            Ok(())
        })
        .unwrap()
    }
    let shape = add(p, g, "shape", json!({"type": "ellipse", "size": [900, 700], "softness": 60, "fill_color": "#c08040"}));
    let mask = add(p, g, "mask.ellipse", json!({"softness": 80}));
    for (i, d) in k.ports.iter().enumerate().filter(|x| x.1.id != "mask" || k.ports.len() == 1) {
        let from = match d.ty {
            T::Mask => mask,
            T::Shape => add(p, g, "shape.star", json!({"rotation": 10})),
            T::Particles => add(p, g, "particle.emitter", json!({"rate": 200})),
            T::Scene => add(p, g, "3d.shape", json!({})),
            T::Material => add(p, g, "mat.pbr", json!({})),
            T::Deep => add(p, g, "deep.read", json!({})),
            _ if i == 0 => l,
            _ => shape,
        };
        connect_comp_nodes(p, g, from, id, i).unwrap()
    }
    let mut last = id;
    let next = |p: &mut Project, kind: &str, v: Value, from: &[(Id, usize)]| {
        let n = add(p, g, kind, v);
        from.iter().for_each(|(f, i)| connect_comp_nodes(p, g, *f, n, *i).unwrap());
        n
    };
    match k.out {
        T::Mask => last = next(p, "alpha.set", json!({}), &[(l, 0), (id, 1)]),
        T::Shape => last = next(p, "shape.render", json!({}), &[(id, 0)]),
        T::Deep => last = next(p, "deep.to_image", json!({}), &[(id, 0)]),
        T::Particles => last = next(p, "particle.render", json!({}), &[(id, 0)]),
        T::Material => last = next(p, "3d.shape", json!({"shape": "sphere", "size": [700, 700, 700]}), &[(id, 0)]),
        _ => {}
    }
    if matches!(k.out, T::Material | T::Scene) {
        let o = add(p, g, "3d.shape", json!({"shape": "sphere", "position": [300, 100, 200]}));
        let sun = add(p, g, "3d.light", json!({"position": [300, -700, -600]}));
        let m = next(p, "3d.merge", json!({}), &[(last, 0), (o, 1), (sun, 2)]);
        last = next(p, "3d.render", json!({"samples": 16}), &[(m, 0)])
    }
    // what stands before and after it
    let under = next(p, "gain", json!({"gain": [0.83, 0.91, 1.07, 1.0], "gamma": [1.1, 0.9, 1.05, 1.0]}), &[(l, 0)]);
    let over = next(p, "merge", json!({"opacity": 83}), &[(under, 0), (last, 1)]);
    let over = next(p, "merge", json!({"opacity": 71}), &[(over, 0), (shape, 1)]);
    let end = next(p, "gain", json!({"gain": [1.03, 0.97, 1.01, 1.0], "saturation": 1.2}), &[(over, 0)]);
    connect_comp_nodes(p, g, end, 0, 0).unwrap()
}
/// Every kind of node of a composition, in a process that has drawn nothing: space and particles among them. In a second one other moments were seen before:
/// the pictures are the same.
#[test]
fn a_composition_is_the_same_from_its_first_picture_on() {
    const W: u32 = 160;
    const H: u32 = 90;
    let Ok(how) = std::env::var(DRAWS) else {
        let [a, b] = ["at once", "after others"].map(|how| elsewhere("a_composition_is_the_same_from_its_first_picture_on", how));
        assert!(a.len() > 200, "{} kinds", a.len());
        // (a line has the kind, what its picture is, and what is wrong)
        let mut wrong: Vec<&String> = a.iter().chain(&b).filter(|l| l.contains(':')).collect();
        let is = |l: &String| l.split(':').next().unwrap().to_string();
        wrong.extend(a.iter().zip(&b).filter(|(a, b)| is(a) != is(b)).map(|x| x.1));
        assert!(wrong.is_empty() && a.len() == b.len(), "{} of {}: {wrong:#?}", wrong.len(), a.len());
        return;
    };
    alone();
    let f = frame(&Pic::from_fn(W as usize, H as usize, |x, y, i, j| {
        let c = vista(x, y, 1.0 / H as f32);
        let g = gauss(i, j, 3) * 0.01;
        [c[0] + g, c[1] + g, c[2] + g, 1.0]
    }));
    let frames = move |_: &Need| Some(f.clone());
    for kind in comp_kinds::all() {
        if matches!(comp_kinds::kind(&kind).unwrap().id, "group" | "input" | "timeline") {
            continue;
        }
        let (p, s) = Setup::space(W, H, "slog3-sgamut3cine").build();
        let mut p = Project::clone(&p);
        let (_, comp) = comp_of_clips(&mut p, s.id, &[s.video[0].clips[0].id], "").unwrap();
        let l = p.comp(comp).unwrap().nodes[0].id;
        graph(&mut p, comp, l, &kind);
        let p = Arc::new(p);
        let q = p.seq(s.id).unwrap().clone();
        let at = |t, exact| Plan::build(&p, &q, t, &RenderOpts { exact, transparent: true, ..RenderOpts::new(W, H) });
        if how == "after others" {
            [1.5, 0.25, 0.75].iter().for_each(|t| drop(bytes(&at(q.rate.snap_down(Time::from_secs(*t)), false), &frames)))
        }
        let (hash, w) = first_and_later(&|exact| at(Time::SECOND, exact), &frames, 3);
        println!("\n={kind} {hash:016x}{}{}", if w.is_empty() { "" } else { ": " }, w.join(", "))
    }
}
/// What was seen of a composition before it is delivered is not in what is delivered: drawn by the interpreter of grades while their code was made, at
/// another quality, in other colours of the output, and kept on disk or not.
#[test]
fn what_is_delivered_does_not_hang_on_what_was_seen() {
    const W: u32 = 320;
    const H: u32 = 180;
    if std::env::var_os(DRAWS).is_none() {
        let wrong = elsewhere("what_is_delivered_does_not_hang_on_what_was_seen", "all");
        let (n, wrong) = wrong.split_first().expect("it draws");
        assert_eq!(n, "6");
        assert!(wrong.is_empty(), "{wrong:#?}");
        return;
    }
    alone();
    let f = frame(&Pic::from_fn(W as usize, H as usize, |x, y, _, _| {
        let c = vista(x, y, 1.0 / H as f32);
        [c[0], c[1], c[2], 1.0]
    }));
    let frames = move |_: &Need| Some(f.clone());
    let (mut n, mut wrong) = (0, vec![]);
    let white = json!({"type": "ellipse", "size": [900, 700], "fill_color": "#ffffff"});
    let mut case = |name: &str, kind: &str, v: Value, keep: bool, seen: &dyn Fn(RenderOpts) -> RenderOpts| {
        let (p, s) = Setup::space(W, H, "rec709").build();
        let mut p = Project::clone(&p);
        let (_, g) = comp_of_clips(&mut p, s.id, &[s.video[0].clips[0].id], "").unwrap();
        let l = p.comp(g).unwrap().nodes[0].id;
        let from = if kind.starts_with("fx.") { add(&mut p, g, "shape", white.clone()) } else { l };
        let x = add(&mut p, g, kind, v);
        connect_comp_nodes(&mut p, g, from, x, 0).unwrap();
        connect_comp_nodes(&mut p, g, x, 0, 0).unwrap();
        mutate_comp(&mut p, g, |_, c| {
            c.find_mut(x).unwrap().keep = keep;
            Ok(())
        })
        .unwrap();
        let p = Arc::new(p);
        let q = p.seq(s.id).unwrap().clone();
        let of = |o: RenderOpts| Plan::build(&p, &q, Time::SECOND, &o);
        let o = || RenderOpts { exact: true, quality: Quality::High, ..RenderOpts::new(W, H) };
        // twice, one right after the other, before any code is made of it: what is asked for again is kept
        let (q2, plan) = (&gpu().main, of(seen(o())));
        let t = q2.texture(W, H, fmt::RGBA16F);
        let sent: Vec<_> = (0..2)
            .map(|_| {
                let mut cmd = q2.cmd("b_solid");
                Renderer::global().render(&mut cmd, &plan, &frames, &t, q2).unwrap();
                cmd.commit()
            })
            .collect();
        sent.into_iter().for_each(|f| drop(f.wait().unwrap()));
        pn_render::comp::finish_disk();
        if keep {
            // (another session)
            pn_render::comp::purge()
        }
        let got = bytes(&of(o()), &frames).0;
        pn_render::comp::purge();
        pn_render::comp::finish_disk();
        pn_render::comp::clear_disk();
        let want = bytes(&of(o()), &frames).0;
        pn_render::comp::finish_disk();
        pn_render::comp::clear_disk();
        let k = got.iter().zip(&want).filter(|(a, b)| a != b).count();
        n += 1;
        if k > 0 {
            wrong.push(format!("{name}: {k} of {} bytes", want.len()))
        }
    };
    let grade = json!({"exposure": 0.3, "contrast": 1.2, "hue": 9, "lum_mix": 40, "gamma": [0.1, 0.0, 0.05, 0.0], "saturation": 1.1});
    let blur = json!({"length": 60, "angle": 20});
    case("a grade, interpreted", "grade", grade, false, &|o| RenderOpts { exact: false, ..o });
    case("a grade, interpreted and kept on disk", "grade", json!({"exposure": 0.3, "contrast": 1.2, "hue": 9, "lum_mix": 40, "gamma": [0.1, 0.0, 0.05, 0.0]}), true, &|o| RenderOpts { exact: false, ..o });
    case("a blur, at another quality", "fx.directional_blur", blur.clone(), false, &|o| RenderOpts { quality: Quality::Draft, ..o });
    case("a blur, at another quality and kept on disk", "fx.directional_blur", blur, true, &|o| RenderOpts { quality: Quality::Draft, ..o });
    let cast = json!({"color": "#d02010", "distance": 40, "blur": 10});
    case("a shadow, for another output", "fx.drop_shadow", cast.clone(), false, &|o| RenderOpts { output: Some("display-p3".into()), ..o });
    case("a shadow, for another output and kept on disk", "fx.drop_shadow", cast, true, &|o| RenderOpts { output: Some("display-p3".into()), ..o });
    println!("\n={n}");
    wrong.iter().for_each(|x| println!("={x}"));
}
