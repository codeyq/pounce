//! The alpha of a clip in the inspector (fmt-alpha): there where its pictures have an alpha channel, and what is chosen is the clip's.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::Headless;
use pn_views::{Obj, Page, Shell};
use serde_json::json;

#[test]
fn the_alpha_of_a_clip_is_chosen_in_the_inspector() {
    pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
    let _home = pn_base::Home::new();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/alpha-input");
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { next_id: 1000, ..Default::default() }))));
    sh.s.page = Page::Edit;
    let mut h = Headless::new(1728.0, 1117.0, 2.0);
    let call = |sh: &Shell, tool: &str, v: serde_json::Value| sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json;
    call(&sh, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    let mut ids = vec![];
    for (name, a) in [("glass.png", 0.5), ("wall.png", 1.0)] {
        let f = dir.join(name);
        let px = vec![[0.5, 0.4, 0.3, a]; 64 * 36];
        // (a picture that is opaque everywhere is written without a channel)
        pn_media::save_image(&f, &pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() }, if a < 1.0 { pn_media::ImageFormat::Png16 } else { pn_media::ImageFormat::Jpeg }, 1.0).unwrap();
        let m = call(&sh, "media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        let c = call(&sh, "place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
        ids.push(c[5..].parse::<Id>().unwrap());
    }
    let step = |sh: &mut Shell, h: &mut Headless, n: usize| (0..n).for_each(|_| drop(h.step(1.0 / 60.0, &mut |ui| sh.ui(ui))));
    let run = |sh: &mut Shell, h: &mut Headless, s: &str| {
        if let Err(e) = h.run(s, &mut |ui| sh.ui(ui)) {
            panic!("{s}: {e:#}\n{}", h.dump());
        }
        step(sh, h, 3);
    };
    let row = |h: &Headless, c: Id, id: &str| h.tree().nodes.iter().find(|n| n.addr == format!("clip:{c}.{id}") && n.reset).map(|n| n.path.clone());
    // the section is opened once
    let open = |sh: &mut Shell, h: &mut Headless, c: Id| {
        sh.s.click(Obj::Clip(c), None);
        step(sh, h, 6);
        if row(h, c, "range").is_none() {
            let head = h.tree().nodes.iter().find(|n| n.label == "Input" && n.path.contains("inspector") && n.path.ends_with("/open")).unwrap_or_else(|| panic!("{}", h.dump())).path.clone();
            for _ in 0..30 {
                if !h.tree().find(&head).is_some_and(|n| n.visible.is_empty()) {
                    break;
                }
                run(sh, h, "scroll edit/inspector/body/scroll 0 -120");
            }
            run(sh, h, &format!("click {head}"));
        }
        for _ in 0..30 {
            if row(h, c, "range").is_some_and(|p| h.tree().find(&p).is_some_and(|n| !n.visible.is_empty())) {
                break;
            }
            run(sh, h, "scroll edit/inspector/body/scroll 0 -120");
        }
        assert!(row(h, c, "range").is_some(), "{}", h.dump());
    };
    open(&mut sh, &mut h, ids[1]);
    assert!(row(&h, ids[1], "alpha").is_none(), "its pictures have none");
    // nor has all that is chosen: what is offered is taken by each of them
    sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(ids[0]), Obj::Clip(ids[1])]);
    step(&mut sh, &mut h, 6);
    assert!(h.tree().nodes.iter().all(|n| !n.addr.ends_with(".alpha")), "{}", h.dump());
    open(&mut sh, &mut h, ids[0]);
    let p = row(&h, ids[0], "alpha").unwrap_or_else(|| panic!("{}", h.dump()));
    for _ in 0..30 {
        if h.tree().find(&p).is_some_and(|n| !n.visible.is_empty()) {
            break;
        }
        run(&mut sh, &mut h, "scroll edit/inspector/body/scroll 0 -120");
    }
    let steps = sh.s.app.engine.doc.position().0;
    let d = h.tree().nodes.iter().find(|x| x.path.starts_with(&p) && x.path != p && x.path.ends_with("value")).map(|n| n.path.clone()).unwrap_or(p);
    run(&mut sh, &mut h, &format!("click {d}"));
    let choice = h.tree().nodes.iter().find(|x| x.path.contains("popup") && x.label.eq_ignore_ascii_case("ignore")).unwrap_or_else(|| panic!("{}", h.dump())).path.clone();
    run(&mut sh, &mut h, &format!("click {choice}"));
    let doc = &sh.s.app.engine.doc;
    let of = |i: usize| doc.snapshot().active().unwrap().clip(ids[i]).unwrap().input.alpha;
    assert_eq!((of(0), of(1), doc.position().0), (AlphaMode::Ignore, AlphaMode::Auto, steps + 1));
}
