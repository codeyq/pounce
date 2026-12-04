//! What a system of particles that takes too long says (a program of its own: the bound is one of the process).
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::*;
use pn_render::comp::particles::{bound_to, forget};
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

#[test]
fn what_stands_still_is_told() {
    let (w, h) = (160usize, 90usize);
    let (p, s) = Setup::space(w as u32, h as u32, "rec709").build();
    let (mut p, sid) = (Project::clone(&p), s.id);
    let clip = s.video[0].clips[0].id;
    let (_, comp) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let node = |p: &mut Project, kind: &str, v: Value| {
        let mut params = ParamSet::default();
        for (id, x) in v.as_object().unwrap() {
            params.set_json(comp_kinds::kind(kind).unwrap().schema, id, x, None).unwrap()
        }
        add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
    };
    let e = node(&mut p, "particle.emitter", json!({"rate": 400, "life": 100, "size": 4}));
    let f = node(&mut p, "particle.flock", json!({}));
    let r = node(&mut p, "particle.render", json!({}));
    for (from, to) in [(e, f), (f, r)] {
        let i = p.comp(comp).unwrap().find(to).unwrap().info().unwrap().port_named("particles").unwrap();
        connect_comp_nodes(&mut p, comp, from, to, i).unwrap()
    }
    connect_comp_nodes(&mut p, comp, r, 0, 0).unwrap();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let (p, s) = (Arc::new(p.clone()), p.seq(sid).unwrap().clone());
    let picture: FrameRef = frame_rgba(&Pic::from_fn(w, h, |_, _, _, _| [0.0, 0.0, 0.0, 1.0]));
    let at = |t: f64| {
        let f = picture.clone();
        let plan = Plan::build(&p, &s, s.rate.snap_down(Time::from_secs(t)), &RenderOpts { transparent: true, ..opts(s.width, s.height) });
        let (pic, i) = render_info(&plan, &move |_: &Need| Some(f.clone()));
        (pic, i.warnings)
    };
    let stands = |w: &[String]| w.iter().find(|w| w.contains("no farther than")).cloned();
    // its own bound is far away
    assert_eq!(stands(&at(3.0).1), None);
    forget();
    bound_to(Some(3_000_000));
    let (first, said) = at(3.0);
    let said = stands(&said).expect("it says so");
    let till: f64 = said.split("no farther than ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(till > 0.2 && till < 2.9, "{said}");
    // from the second on that it says nothing moves, before it all does
    let later = at(2.5);
    assert_eq!((stands(&later.1), &later.0.px), (Some(said.clone()), &first.px));
    let before = at(till - 0.2);
    assert_eq!(stands(&before.1), None);
    assert!(before.0.px != first.px);
    // asked for anew, in another order
    forget();
    let again = at(2.5);
    assert_eq!((stands(&again.1), &again.0.px), (Some(said), &first.px));
    bound_to(None);
    forget();
    assert_eq!(stands(&at(3.0).1), None);
}
