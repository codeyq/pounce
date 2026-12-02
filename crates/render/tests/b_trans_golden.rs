//! Stylised transitions (trans-stylized) at a quarter, half and three quarters of their course: stored pictures, the same in another run, each of its own.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

const W: u32 = 320;
const H: u32 = 180;
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");

fn at(kind: &str, v: &Value, progress: f32) -> Pic {
    let (p, s) = Setup::new(W, H).build();
    let schema = schemas::transition(kind).unwrap_or_else(|| panic!("no transition '{kind}'"));
    let mut tr = Transition { kind: kind.into(), dur: Time::SECOND, ..Default::default() };
    for (k, x) in v.as_object().unwrap() {
        tr.params.set_json(schema, k, x, None).unwrap()
    }
    let t = s.rate.snap_down(Time::from_secs(1.5 + progress as f64));
    let mut plan = Plan::build(&p, &s, t, &opts(W, H));
    let Some(Item::Layer(a)) = plan.items.pop() else { panic!("one layer expected") };
    let mut b = a.clone();
    let need = Need { media: 4242, ..plan.needs[0].clone() };
    plan.needs.push(need);
    b.content = Content::Frame { need: 1, blend: None };
    plan.items.push(Item::Transition { tr, progress, a: Some(a), b: Some(b), matte: None, seed: 7 });
    let (a, b) = (scene_frame(Scene::Portrait, W as usize, H as usize), scene_frame(Scene::Vista, W as usize, H as usize));
    let p = render_plan(&plan, &move |n: &Need| Some(if n.media == 4242 { b.clone() } else { a.clone() }));
    Pic { px: p.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..p }
}
/// Flash, light leak, glitch, burn, shake, film strip, page, cube and flip, and a second way of those that have one.
fn styles() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("flash", "flash", json!({})),
        ("leak", "light_leak", json!({"amount": 90})),
        ("glitch", "glitch", json!({"amount": 70})),
        ("burn", "film_burn", json!({"amount": 80})),
        ("shake", "shake", json!({"amount": 80})),
        ("strip", "film_strip", json!({})),
        ("strip-up", "film_strip", json!({"direction": "up", "motion_blur": 0})),
        ("page", "page_turn", json!({})),
        ("page-back", "page_turn", json!({"angle": 160, "radius": 60})),
        ("cube", "cube", json!({})),
        ("cube-up", "cube", json!({"direction": "up"})),
        ("flip", "flip", json!({})),
        ("flip-down", "flip", json!({"direction": "down"})),
    ]
}
#[test]
fn stylised_transitions_are_the_stored_pictures() {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let mut sheet = Sheet::new(6, 160, 90);
    let mut seen: Vec<(String, Pic)> = vec![];
    for (name, kind, v) in styles() {
        for (k, progress) in [(25, 0.25f32), (50, 0.5), (75, 0.75)] {
            let pic = at(kind, &v, progress);
            assert!(pic.finite() && pic.px == at(kind, &v, progress).px, "{name} at {k}");
            let small = pic.box_down(2);
            let file = std::path::Path::new(DIR).join(format!("style-{name}-{k}.png"));
            if bless {
                std::fs::write(&file, png(small.w, small.h, &small.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
            }
            let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
            assert_eq!((want.w, want.h), (small.w, small.h), "{name} at {k}");
            let d = max_diff(&small, &want);
            assert!(d <= 1.0 / 255.0, "{name} at {k}: {:.2} codes off", d * 255.0);
            // each picture is one of its own: the half of a course is not its quarter, an axis is not the other one
            for (other, o) in &seen {
                // (a sheet that is turned half way is seen from its edge, whichever way it turns)
                let edge = kind == "flip" && k == 50 && other.starts_with("flip");
                assert!(edge || psnr(&small, o) < 42.0, "{name} at {k} looks like {other}");
            }
            sheet.add(format!("{name} {k}"), &small);
            seen.push((format!("{name} at {k}"), small));
        }
    }
    let stored = std::fs::read_dir(DIR).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.starts_with("style-")).count();
    assert_eq!(stored, seen.len());
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save("style_golden").display());
    }
}
