//! Titles and graphics by hand: shapes, callouts and the magnifier in the library (title-shapes, title-callouts), templates and their versions (title-templates), the
//! watermark (title-watermark), what is attached to the picture (title-track), a picture at the caret (title-rich-text). Every one the command that an agent calls.
use looked::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::graphics::{GRAPHICS, MAGNIFIER};
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Role, Ui};
use pn_views::Obj;
use serde_json::{Value, json};
use std::sync::Arc;

mod looked;

fn p(t: &T) -> ProjectRef {
    t.sh.s.app.engine.doc.snapshot()
}
fn clips(t: &T) -> Vec<ClipRef> {
    p(t).active().unwrap().video.iter().flat_map(|k| k.clips.clone()).collect()
}
fn last(t: &T) -> String {
    pn_views::history::step_name(t.sh.s.app.engine.doc.history().last().unwrap())
}
fn call(t: &T, tool: &str, a: Value) -> Value {
    t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn cmd(t: &mut T, id: &str) {
    t.hl.ui.run(id);
    t.frames(6);
}
fn why(t: &T, id: &str) -> String {
    t.hl.ui.cmds.reason(id).unwrap_or_default().to_string()
}
fn select(t: &mut T, v: &[Obj]) {
    t.sh.s.sel.clear();
    v.iter().for_each(|o| t.sh.s.sel.add(o.clone()));
    t.sh.s.hold();
    t.frames(4);
}
fn open(t: &mut T, key: &str) {
    let T { sh, hl, .. } = t;
    let mut once = true;
    hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
        if std::mem::take(&mut once) {
            pn_views::browser::apply::open(&mut sh.s, ui, &Obj::Preset(key.into()));
        }
        sh.ui(ui);
    });
    t.frames(6);
}
/// A key in a path of the tree.
fn path(key: &str) -> String {
    key.replace('/', "\u{2215}")
}
/// The viewer's picture when it is there in full (what moves is drawn smaller first).
fn whole(t: &mut T) -> Vec<u8> {
    for _ in 0..40 {
        t.frames(6);
        let x = t.picture();
        if x.len() > 2_000_000 {
            return x;
        }
    }
    panic!("it stays small")
}
fn undo(t: &mut T) {
    assert!(t.sh.s.app.engine.doc.undo());
    t.frames(4);
}
fn said(t: &T) -> String {
    t.hl.ui.said().map(|s| s.0.to_string()).unwrap_or_default()
}

// ------------------------------------------------------------------ shapes and callouts
/// All of them are rows of the library with a picture, in both languages; opened they are clips (the magnifier an effect) in one step with their name; found in
/// the palette.
#[test]
fn shapes_and_callouts_are_in_the_library() {
    for lang in [Lang::En, Lang::Zh] {
        let mut t = T::with(2000.0, |_, _| {});
        set_thread_lang(Some(lang));
        for g in GRAPHICS.iter() {
            let (tab, kind) = if g.id == MAGNIFIER { ("effects", "fx") } else { ("generators", "generator") };
            let name = if lang == Lang::Zh { g.zh } else { g.en };
            t.find(tab, name.split(' ').next().unwrap());
            let key = format!("{kind}:{}", g.id);
            let row = t.hl.tree().find(&format!("{}/row", path(&key))).unwrap_or_else(|| panic!("no {key}\n{}", t.hl.dump())).clone();
            assert_eq!(row.label, name, "{key}");
            let steps = t.sh.s.app.engine.doc.position().0;
            let before = p(&t);
            if g.id == MAGNIFIER {
                let c = clips(&t)[0].id;
                select(&mut t, &[Obj::Clip(c)]);
            }
            open(&mut t, &key);
            assert_eq!(t.sh.s.app.engine.doc.position().0, steps + 1, "{key}: one step");
            assert!(last(&t).contains(name), "{key}: {}", last(&t));
            if g.id == MAGNIFIER {
                let c = clips(&t)[0].clone();
                assert!(c.fx.len() == 1 && c.fx[0].kind == "comp" && p(&t).comp(c.fx[0].comp).is_some());
                // its settings stand in the Inspector, under its name
                t.select(Obj::Clip(c.id));
                let shown: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("inspector/body")).map(|n| n.label.clone()).collect();
                let word = |en: &'static str, zh: &'static str| if lang == Lang::Zh { zh } else { en };
                for w in [word("Magnifier", "放大镜"), word("Looks at", "放大位置"), word("Enlargement", "放大倍数"), word("Stays for", "停留时长（秒）")] {
                    assert!(shown.iter().any(|l| l.contains(w)), "no {w}: {shown:?}");
                }
            } else {
                let made = clips(&t).into_iter().find(|c| c.kind == ClipKind::Comp).unwrap();
                assert!(made.name == name && made.start == Time::SECOND * 2 && t.sh.s.sel.iter().any(|o| *o == Obj::Clip(made.id)), "{key}: {} {:?}", made.name, made.start);
                // what can be set is called in the language that is spoken
                let sc = links::own_schema(&p(&t), &made).unwrap();
                assert!(sc.defs.iter().all(|d| d.zh.chars().any(|c| c as u32 > 0x2e80) && d.en.is_ascii()), "{key}");
            }
            undo(&mut t);
            assert!(*p(&t) == *before, "{key}: taken back");
        }
        // without a clip under it a magnifier says why
        t.sh.s.sel.clear();
        t.sh.s.place_playhead(Time::SECOND * 20, false);
        t.frames(4);
        let why = pn_views::browser::apply::command(&t.sh.s, &Obj::Preset(format!("fx:{MAGNIFIER}").into()), &[]).unwrap_err();
        assert!(why.contains(if lang == Lang::Zh { "片段" } else { "clip" }), "{why}");
        let steps = t.sh.s.app.engine.doc.position().0;
        open(&mut t, &format!("fx:{MAGNIFIER}"));
        assert_eq!(t.sh.s.app.engine.doc.position().0, steps);
    }
    set_thread_lang(None);
}
/// What is lit is seen in the viewer before it is chosen (G-81): a shape at once, a callout moving, a magnifier on the picture; the project stays what it is.
#[test]
fn what_is_lit_is_seen() {
    let mut t = T::new();
    t.sh.s.prefs.reduce_motion = reduced();
    t.away();
    t.frames(4);
    let bare = t.picture();
    let before = p(&t);
    for (tab, name, key) in [("generators", "Star", "generator:shape/star"), ("generators", "Highlight box", "generator:callout.box"), ("effects", "Magnifier", "fx:callout.magnifier")] {
        if tab == "effects" {
            let c = clips(&t)[0].id;
            select(&mut t, &[Obj::Clip(c)]);
        }
        t.find(tab, name.split(' ').next().unwrap());
        t.hover(&path(key));
        t.frames(3);
        assert!(t.sh.s.preview.is_some(), "{key}");
        // (a callout is drawn on in half a second)
        for _ in 0..40 {
            t.pass(1.0 / 30.0);
        }
        let x = t.picture();
        assert!(points(&bare, &x, 8) > 300, "{key}: {} points are seen", points(&bare, &x, 8));
        assert!(*p(&t) == *before, "{key}: nothing is done yet");
        t.away();
        t.frames(6);
        t.sh.s.sel.clear();
        t.frames(4);
        let off = points(&bare, &t.picture(), 8);
        assert!(off < 20, "{key}: {off} points stay");
    }
}

/// Looked at for a while it comes as it does on the clip: from its beginning, wherever in the clip the playhead is (with the picture of the playhead under it).
#[test]
fn a_magnifier_that_is_looked_at_comes() {
    let mut t = T::new();
    t.away();
    let c = clips(&t)[0].clone();
    select(&mut t, &[Obj::Clip(c.id)]);
    t.find("effects", "Magnifier");
    t.play("fx:callout.magnifier");
    t.frames(6);
    let pb = t.sh.s.app.engine.playback.clone();
    let program = pb.program().expect("it is looked at");
    let q = program.project.seq(program.seq).unwrap().clone();
    let shown = q.clip(c.id).expect("the clip is in it").clone();
    let into = (t.sh.s.f.t - shown.start).secs();
    assert!(shown.fx.iter().any(|f| f.kind == "comp") && (0.0..1.2).contains(&into) && shown.dur == c.dur, "{into} s into it, {:?}", shown.dur);
    t.away();
    t.frames(6);
    assert!(clips(&t)[0].fx.is_empty());
}

// ------------------------------------------------------------------ templates
/// A title and a composition are kept as templates: they stand in the library, are placed from it, get a next version when one that was made of them is kept, are
/// brought to the newest one, go out as files and come in.
#[test]
fn templates_are_kept_placed_and_brought_up_to_date() {
    let mut t = T::new();
    t.sh.s.prefs.reduce_motion = reduced();
    assert!(!why(&t, "template.update").is_empty());
    // a graphic of one's own
    open(&mut t, "generator:shape/star");
    let star = clips(&t).into_iter().find(|c| c.kind == ClipKind::Comp).unwrap();
    call(&t, "edit", json!({"op": "rename", "clips": [format!("clip:{}", star.id)], "name": "Sparkle"}));
    t.frames(4);
    select(&mut t, &[Obj::Clip(star.id)]);
    cmd(&mut t, "template.save");
    assert!(said(&t).contains("Sparkle") && said(&t).contains('1'), "{}", said(&t));
    t.find("titles", "Sparkle");
    t.row("generator:template:Sparkle");
    // placed
    t.sh.s.place_playhead(Time::SECOND * 5, false);
    t.sh.s.sel.clear();
    t.frames(4);
    open(&mut t, "generator:template:Sparkle");
    let made = clips(&t).into_iter().find(|c| c.kind == ClipKind::Comp && c.id != star.id).unwrap();
    let of = |t: &T, c: Id| p(t).comp(p(t).active().unwrap().clip(c).unwrap().comp).unwrap().template.clone();
    assert!(made.start == Time::SECOND * 5 && of(&t, made.id).is_some_and(|x| x.version == 1 && x.name == "Sparkle"), "{made:?}");
    // seen before it is chosen
    t.away();
    t.sh.s.sel.clear();
    t.sh.s.place_playhead(Time::SECOND, false);
    let bare = whole(&mut t);
    t.hover("generator:template:Sparkle");
    let x = whole(&mut t);
    assert!(points(&bare, &x, 8) > 300);
    t.away();
    t.frames(4);
    // changed and kept again it is the next version; the first one still is of the first
    call(&t, "param_set", json!({"target": format!("generator:{}", made.id), "values": {"fill_color": "#00ff00"}}));
    open(&mut t, "generator:template:Sparkle");
    let third = clips(&t).into_iter().find(|c| c.kind == ClipKind::Comp && c.id != star.id && c.id != made.id).unwrap();
    select(&mut t, &[Obj::Clip(made.id)]);
    assert!(why(&t, "template.update").contains("newest"), "{}", why(&t, "template.update"));
    cmd(&mut t, "template.save");
    assert!(said(&t).contains('2'), "{}", said(&t));
    assert_eq!(pn_commands::tools::templates().iter().filter(|x| x.name == "Sparkle").map(|x| x.version).collect::<Vec<_>>(), [2]);
    select(&mut t, &[Obj::Clip(third.id)]);
    assert!(why(&t, "template.update").is_empty(), "{}", why(&t, "template.update"));
    cmd(&mut t, "template.update");
    assert_eq!(of(&t, third.id).map(|x| x.version), Some(2));
    assert!(last(&t).starts_with("Update to newest template"), "{}", last(&t));
    let sc = links::own_schema(&p(&t), p(&t).active().unwrap().clip(third.id).unwrap()).unwrap();
    assert!((sc.def("fill_color").unwrap().def[1] - 1.0).abs() < 0.01 && sc.def("fill_color").unwrap().def[0] < 0.01, "it is green as the version says");
    undo(&mut t);
    assert_eq!(of(&t, third.id).map(|x| x.version), Some(1));
    // a name that is taken is not taken over by something else
    select(&mut t, &[Obj::Clip(star.id)]);
    cmd(&mut t, "template.save");
    assert!(pn_commands::tools::templates().iter().any(|x| x.name == "Sparkle 2" && x.version == 1), "{:?}", pn_commands::tools::templates());
    // a title; sent as a file and taken in
    let title = call(&t, "title", json!({"op": "add", "text": "Hello", "at": "0", "dur": "2", "values": {"size": 200}}));
    let title: Id = title["clip"].as_str().unwrap()[5..].parse().unwrap();
    t.frames(4);
    select(&mut t, &[Obj::Clip(title)]);
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_titles_views");
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::canonicalize(&dir).unwrap().join(format!("out-{}.pouncetemplate", std::process::id()));
    t.hl.platform().save_answers.push_back(Some(file.clone()));
    cmd(&mut t, "template.export");
    t.frames(6);
    assert!(file.is_file(), "{} {:?}", said(&t), t.sh.s.notices);
    let n = pn_commands::tools::templates().len();
    t.hl.platform().open_answers.push_back(vec![file.clone()]);
    cmd(&mut t, "template.import");
    t.frames(6);
    assert_eq!(pn_commands::tools::templates().len(), n + 1, "{}", said(&t));
    let own = pn_commands::tools::templates().iter().find(|x| x.title).unwrap().name.clone();
    t.sh.s.sel.clear();
    t.sh.s.place_playhead(Time::SECOND * 7, false);
    t.frames(4);
    open(&mut t, &format!("generator:template:{own}"));
    let c = clips(&t).into_iter().find(|c| c.kind == ClipKind::Title && c.id != title).unwrap();
    assert!(c.gen_params.text("text") == "Hello" && c.gen_params.float(schemas::title(), "size", Time::ZERO) == 200.0 && c.start == Time::SECOND * 7, "{c:?}");
    // taken in again it says that it is there
    t.hl.platform().open_answers.push_back(vec![file.clone()]);
    cmd(&mut t, "template.import");
    let _ = std::fs::remove_file(&file);
    t.frames(6);
    assert_eq!(pn_commands::tools::templates().len(), n + 1);
    // out of the library and back by the last step
    let there = |n: &str| pn_commands::tools::templates().iter().any(|x| x.name == n);
    let steps = t.sh.s.app.engine.doc.revision();
    t.find("titles", &own);
    let k = format!("generator:template:{own}");
    select(&mut t, &[Obj::Preset(k.as_str().into())]);
    cmd(&mut t, "object.remove");
    assert!(!there(&own) && clips(&t).iter().any(|x| x.id == c.id), "{}", said(&t));
    assert!(t.hl.tree().find(&format!("{k}/row")).is_none(), "its row is gone");
    cmd(&mut t, "edit.undo");
    assert!(there(&own) && t.sh.s.app.engine.doc.revision() == steps, "it is back and nothing else was taken back");
    cmd(&mut t, "edit.redo");
    assert!(!there(&own));
    cmd(&mut t, "edit.undo");
    assert!(there(&own));
    // what is neither says why
    t.sh.s.sel.clear();
    let ground = p(&t).active().unwrap().video[0].clips[0].id;
    select(&mut t, &[Obj::Clip(ground)]);
    assert!(why(&t, "template.save").contains("title") && why(&t, "template.update").contains("not made"), "{} {}", why(&t, "template.save"), why(&t, "template.update"));
}

/// A parameter of a node is published by hand, and taken back by the same command: what is published stands in the Inspector of a clip of the composition, also of its
/// template.
#[test]
fn parameters_are_published_by_hand() {
    let mut t = T::with(1700.0, |_, _| {});
    let c = call(&t, "comp", json!({"op": "create", "name": "Card"}))["comp"].as_str().unwrap().to_string();
    let n = call(&t, "comp", json!({"op": "add", "comp": c, "kind": "shape", "label": "Dot", "to": 0, "values": {"type": "ellipse"}}))["node"].as_str().unwrap().to_string();
    let o = call(&t, "place", json!({"source": {"kind": "comp", "comp": c, "duration": "8"}, "mode": "on_top", "at": "0"}));
    let clip: Id = o["video"][0].as_str().unwrap()[5..].parse().unwrap();
    t.frames(4);
    t.select(Obj::Clip(clip));
    assert!(why(&t, "template.publish").contains("node of a composition"), "{}", why(&t, "template.publish"));
    t.sh.s.choose(&format!("{n}.rotation"));
    t.frames(6);
    assert!(why(&t, "template.publish").is_empty(), "{} {}", why(&t, "template.publish"), t.hl.ui.subject());
    let offered = |t: &T| p(t).comp(c[5..].parse().unwrap()).unwrap().published.iter().map(|x| (x.name.clone(), x.param.clone())).collect::<Vec<_>>();
    let before = p(&t);
    cmd(&mut t, "template.publish");
    assert_eq!(offered(&t), [("Dot Rotation".to_string(), "rotation".to_string())], "{}", said(&t));
    assert!(last(&t).starts_with("Publish parameter"), "{}", last(&t));
    undo(&mut t);
    assert!(*p(&t) == *before);
    t.sh.s.choose(&format!("{n}.rotation"));
    t.frames(4);
    cmd(&mut t, "template.publish");
    // of a clip of it, and of its template
    call(&t, "title", json!({"op": "template_save", "clip": format!("clip:{clip}"), "name": "Dotted"}));
    t.sh.s.place_playhead(Time::SECOND * 5, false);
    t.frames(4);
    open(&mut t, "generator:template:Dotted");
    let made = clips(&t).into_iter().find(|c| c.kind == ClipKind::Comp && c.id != clip).unwrap();
    for i in [clip, made.id] {
        t.select(Obj::Clip(i));
        let shown: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("inspector/body")).map(|n| n.label.clone()).collect();
        assert!(shown.iter().any(|l| l.eq_ignore_ascii_case("Dot Rotation")), "{shown:?}");
    }
    // again: taken back
    t.select(Obj::Clip(clip));
    t.sh.s.choose(&format!("{n}.rotation"));
    t.frames(6);
    cmd(&mut t, "template.publish");
    assert!(offered(&t).is_empty(), "{:?} {}", offered(&t), said(&t));
}
/// A place for media of a template is filled in the Inspector: what is lit in its list is seen, what is chosen stays, in one step; emptied the same way; media that is
/// dropped on its row does the same.
#[test]
fn media_zones_are_filled_in_the_inspector() {
    let mut t = T::with(1700.0, |_, _| {});
    t.sh.s.prefs.reduce_motion = reduced();
    let mut still = |name: &str, c: [f32; 4]| -> Id {
        let file = support_dir().join(name);
        std::fs::create_dir_all(support_dir()).unwrap();
        pn_media::save_image(&file, &pn_media::Image { w: 64, h: 36, px: vec![c; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        let m = call(&t, "media_import", json!({"paths": [file]}))["imported"][0]["id"].as_str().unwrap().to_string();
        m.trim_start_matches("media:").parse().unwrap()
    };
    let (red, blue) = (still("a red.png", [0.8, 0.1, 0.1, 1.0]), still("b blue.png", [0.1, 0.2, 0.8, 1.0]));
    call(&t, "edit", json!({"op": "delete", "clips": ["track:V1"]}));
    let c = call(&t, "comp", json!({"op": "create", "name": "Card"}))["comp"].as_str().unwrap().to_string();
    let n = call(&t, "comp", json!({"op": "add", "comp": c, "kind": "media", "media": format!("media:{red}"), "label": "Portrait", "to": 0}))["node"].as_str().unwrap().to_string();
    call(&t, "comp", json!({"op": "set", "comp": c, "node": n, "values": {"drop_zone": true}}));
    call(&t, "place", json!({"source": {"kind": "comp", "comp": c, "duration": "8"}, "mode": "overwrite", "at": "0"}));
    let clip = clips(&t)[0].id;
    call(&t, "title", json!({"op": "template_save", "clip": format!("clip:{clip}"), "name": "Zoned"}));
    call(&t, "edit", json!({"op": "delete", "clips": [format!("clip:{clip}")]}));
    t.frames(4);
    t.sh.s.place_playhead(Time::SECOND, false);
    t.frames(4);
    open(&mut t, "generator:template:Zoned");
    let clip = clips(&t)[0].clone();
    let filled = |t: &T| p(t).comp(p(t).active().unwrap().clip(clip.id).unwrap().comp).unwrap().nodes.iter().find(|n| n.drop_zone).unwrap().media;
    assert_eq!(filled(&t), 0, "it waits for its media");
    t.sh.s.place_playhead(clip.start + Time::SECOND, false);
    t.frames(4);
    t.select(Obj::Clip(clip.id));
    let row = t.hl.tree().nodes.iter().find(|n| n.path.contains("zones/zone") && n.role == Role::Dropdown).cloned().unwrap_or_else(|| panic!("no zone\n{}", t.hl.dump()));
    assert_eq!(row.label, "Portrait");
    t.reveal(&row.path);
    let bare = t.picture();
    t.go(&format!("click {}", row.path));
    t.over("b blue.png");
    t.frames(3);
    t.pass(0.3);
    t.frames(3);
    assert!(points(&bare, &t.picture(), 8) > 10_000 && filled(&t) == 0, "seen, and not done yet");
    let steps = t.sh.s.app.engine.doc.position().0;
    let choice = t.rows().into_iter().find(|n| n.label == "b blue.png").unwrap();
    t.go(&format!("click {}", choice.path));
    t.frames(6);
    assert!(filled(&t) == blue && t.sh.s.app.engine.doc.position().0 == steps + 1, "{}", filled(&t));
    assert!(last(&t).contains("Portrait"), "{}", last(&t));
    // emptied
    t.go(&format!("click {}", row.path));
    let choice = t.rows().into_iter().find(|n| n.label == "Empty").unwrap();
    t.go(&format!("click {}", choice.path));
    t.frames(6);
    assert_eq!(filled(&t), 0);
    let _ = red;
}

// ------------------------------------------------------------------ the watermark
/// A text over all of the timeline, typed right away; a picture that is chosen in the pool over the marks; one at a time; taken away; each one step, and why not.
#[test]
fn a_watermark_by_hand() {
    let mut t = T::new();
    let gen_ = || pn_engine::burnin::WATERMARK;
    assert!(why(&t, "title.removeWatermark").contains("no watermark") && why(&t, "title.watermark").is_empty());
    let before = p(&t);
    cmd(&mut t, "title.watermark");
    let m = clips(&t).into_iter().find(|c| c.generator == gen_()).unwrap();
    assert_eq!((m.kind, m.start, m.end()), (ClipKind::Title, Time::ZERO, Time::SECOND * 8));
    assert!(t.sh.s.sel.iter().any(|o| *o == Obj::Clip(m.id)) && t.hl.ui.editing_text(), "its words can be typed");
    t.go("type MINE");
    t.frames(4);
    t.go("key escape");
    t.frames(4);
    assert!(clips(&t).iter().any(|c| c.generator == gen_() && c.gen_params.text("text").contains("MINE")));
    while t.sh.s.app.engine.doc.position().0 > 0 {
        undo(&mut t);
    }
    assert!(*p(&t) == *before);
    // a picture, between the marks
    let file = support_dir().join("logo.png");
    std::fs::create_dir_all(support_dir()).unwrap();
    pn_media::save_image(&file, &pn_media::Image { w: 40, h: 20, px: vec![[0.8, 0.2, 0.1, 1.0]; 800], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = call(&t, "media_import", json!({"paths": [file]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let m: Id = m.trim_start_matches("media:").parse().unwrap();
    call(&t, "timeline", json!({"op": "set_range", "in": "1", "out": "3"}));
    t.frames(4);
    select(&mut t, &[Obj::Media(m)]);
    cmd(&mut t, "title.watermark");
    let c: Vec<ClipRef> = clips(&t).into_iter().filter(|c| c.generator == gen_()).collect();
    assert!(c.len() == 1 && c[0].media == m && c[0].start == Time::SECOND && c[0].dur == Time::SECOND * 2, "{c:?}");
    cmd(&mut t, "title.watermark");
    assert_eq!(clips(&t).iter().filter(|c| c.generator == gen_()).count(), 1);
    cmd(&mut t, "title.removeWatermark");
    assert!(clips(&t).iter().all(|c| c.generator != gen_()) && last(&t).starts_with("Remove watermark"), "{}", last(&t));
    undo(&mut t);
    assert_eq!(clips(&t).iter().filter(|c| c.generator == gen_()).count(), 1);
}

/// What cannot come along into a template stands in front of a person, in both languages.
#[test]
fn what_a_template_leaves_behind_is_said() {
    for (lang, want) in [(Lang::En, ["without", "expression of Opacity"]), (Lang::Zh, ["其中没有", "不透明度 的表达式"])] {
        let mut t = T::new();
        set_thread_lang(Some(lang));
        t.frames(2);
        let place = |t: &T, at: &str| -> Id { call(t, "place", json!({"source": {"kind": "title", "text": "Name", "duration": "2"}, "mode": "on_top", "at": at}))["video"][0].as_str().unwrap()[5..].parse().unwrap() };
        let (a, b) = (place(&t, "0"), place(&t, "3"));
        call(&t, "link", json!({"op": "set", "target": format!("clip:{b}.opacity"), "expression": format!("@clip:{a}.opacity")}));
        t.frames(4);
        select(&mut t, &[Obj::Clip(b)]);
        cmd(&mut t, "template.save");
        let seen: Vec<String> = t.hl.tree().nodes.iter().map(|n| n.label.clone()).collect();
        assert!(seen.iter().any(|s| want.iter().all(|w| s.contains(w))), "{lang:?}: {}", said(&t));
        // one that leaves nothing behind says nothing of it
        select(&mut t, &[Obj::Clip(a)]);
        cmd(&mut t, "template.save");
        assert!(!said(&t).contains(want[0]), "{}", said(&t));
    }
    set_thread_lang(None);
}
/// title-callouts, "counter values exact", by hand: a number of which 24 bits hold too little is typed, stands there as it was typed, and is what the counter counts to.
#[test]
fn a_number_is_typed_exactly() {
    let mut t = T::with(1700.0, |_, _| {});
    let o = call(&t, "generator", json!({"op": "add", "type": "callout.counter", "at": "0", "dur": "5", "values": {"anim": "none", "decimals": 2}}));
    let clip: Id = o["clip"].as_str().unwrap()[5..].parse().unwrap();
    let addr = format!("generator:{clip}.to");
    t.frames(4);
    t.select(Obj::Clip(clip));
    let stands = |t: &T| t.hl.tree().nodes.iter().find(|n| n.addr == addr && n.role == Role::Number).map(|n| n.value.clone());
    let is = |t: &T| {
        let p = p(t);
        let c = p.active().unwrap().clip(clip).unwrap().clone();
        let d = links::own_schema(&p, &c).unwrap().def("to").unwrap();
        exact::number(&c.gen_params, d).unwrap_or(c.gen_params.value(links::own_schema(&p, &c).unwrap(), "to", Time::ZERO)[0] as f64)
    };
    let type_in = |t: &mut T, x: &str| {
        t.sh.s.choose(&addr);
        t.frames(6);
        cmd(t, "object.edit");
        t.go(&format!("type {x}"));
        t.frames(2);
        t.go("key enter");
        t.frames(6);
    };
    let steps = t.sh.s.app.engine.doc.position().0;
    for (n, (x, shown)) in [("987654.32", "987654.32"), ("16777217", "16777217"), ("-123456789.25", "\u{2212}123456789.25")].into_iter().enumerate() {
        type_in(&mut t, x);
        assert_eq!((is(&t), stands(&t).as_deref()), (x.parse().unwrap(), Some(shown)), "{x}");
        assert_eq!(t.sh.s.app.engine.doc.position().0, steps + n + 1, "one step");
    }
    undo(&mut t);
    assert_eq!(is(&t), 16_777_217.0);
    // the same again is nothing, a plain number has no digits
    let steps = t.sh.s.app.engine.doc.position().0;
    type_in(&mut t, "16777217");
    assert_eq!(t.sh.s.app.engine.doc.position().0, steps);
    type_in(&mut t, "50");
    assert_eq!(is(&t), 50.0);
    assert!(p(&t).active().unwrap().clip(clip).unwrap().gen_params.find("to#").is_none());
}
/// title-generators, extracted palette: the colours of the picture at the playhead over it, as a generator whose colours can be changed; one step.
#[test]
fn the_palette_of_the_picture_by_hand() {
    let mut t = T::new();
    assert!(why(&t, "title.palette").is_empty());
    let before = p(&t);
    cmd(&mut t, "title.palette");
    let begun = std::time::Instant::now();
    let made = |t: &T| clips(t).into_iter().find(|c| c.generator == "palette");
    while made(&t).is_none() {
        assert!(begun.elapsed() < std::time::Duration::from_secs(60), "{}", said(&t));
        t.frames(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let c = made(&t).unwrap();
    let sc = schemas::generator("palette").unwrap();
    let colour = c.gen_params.value(sc, "color1", Time::ZERO);
    assert!(c.start == Time::SECOND * 2 && last(&t).starts_with("Palette of the picture"), "{:?} {}", c.start, last(&t));
    // of one colour alone: that one (a swatch of [0.10, 0.12, 0.2])
    assert!([0.10, 0.12, 0.2].iter().enumerate().all(|(k, w)| (colour[k] - w).abs() < 0.03), "{colour:?}");
    undo(&mut t);
    assert!(*p(&t) == *before);
    t.sh.s.place_playhead(Time::SECOND * 20, false);
    t.frames(4);
    assert!(why(&t, "title.palette").contains("no picture"), "{}", why(&t, "title.palette"));
}

// ------------------------------------------------------------------ a picture at the caret
/// The picture stands where the caret is in the title, while it is typed and after it; in the place of what is selected; the next one behind it; behind the last
/// letter when the caret was never there or the text is another one since.
#[test]
fn a_picture_stands_at_the_caret() {
    let mut t = T::new();
    let file = support_dir().join("logo.png");
    std::fs::create_dir_all(support_dir()).unwrap();
    pn_media::save_image(&file, &pn_media::Image { w: 40, h: 20, px: vec![[0.8, 0.2, 0.1, 1.0]; 800], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = call(&t, "media_import", json!({"paths": [file]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let m: Id = m.trim_start_matches("media:").parse().unwrap();
    let add = |t: &mut T, text: &str| -> Id {
        let o = call(t, "title", json!({"op": "add", "text": text, "at": "0", "dur": "4"}));
        t.frames(4);
        o["clip"].as_str().unwrap()[5..].parse().unwrap()
    };
    let text = |t: &T, c: Id| p(t).active().unwrap().clip(c).unwrap().gen_params.text("text").to_string();
    let pictures = |t: &T, c: Id| p(t).active().unwrap().clip(c).unwrap().runs.iter().filter(|r| r.image.ends_with("logo.png")).map(|r| (r.from, r.to)).collect::<Vec<_>>();
    let edit = |t: &mut T, c: Id| {
        let T { sh, hl, .. } = t;
        let mut once = true;
        hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            if std::mem::take(&mut once) {
                pn_views::viewer::text::edit(ui, &mut sh.s, c, None);
            }
            sh.ui(ui);
        });
        t.frames(6);
        assert!(t.hl.ui.editing_text());
    };
    let choose = |t: &mut T| {
        t.sh.s.sel.clear();
        t.sh.s.sel.add(Obj::Media(m));
        t.frames(4);
    };
    // three letters back from the end
    let c = add(&mut t, "Made by Pounce");
    edit(&mut t, c);
    t.go("key end\nkey left\nkey left\nkey left\nkey escape");
    t.frames(4);
    choose(&mut t);
    let steps = t.sh.s.app.engine.doc.position().0;
    cmd(&mut t, "title.picture");
    assert_eq!((text(&t, c).as_str(), pictures(&t, c)), ("Made by Pou\u{25a0}nce", vec![(11, 12)]), "{}", said(&t));
    assert_eq!(t.sh.s.app.engine.doc.position().0, steps + 1, "one step");
    // the next one behind it
    choose(&mut t);
    cmd(&mut t, "title.picture");
    assert_eq!((text(&t, c).as_str(), pictures(&t, c)), ("Made by Pou\u{25a0}\u{25a0}nce", vec![(11, 13)]));
    undo(&mut t);
    undo(&mut t);
    assert_eq!((text(&t, c).as_str(), pictures(&t, c)), ("Made by Pounce", vec![]));
    // in the place of two that are selected
    edit(&mut t, c);
    t.go("key end\nkey shift+left\nkey shift+left\nkey escape");
    t.frames(4);
    choose(&mut t);
    cmd(&mut t, "title.picture");
    assert_eq!((text(&t, c).as_str(), pictures(&t, c)), ("Made by Poun\u{25a0}", vec![(12, 13)]));
    undo(&mut t);
    // another text since: behind the last letter
    call(&t, "title", json!({"op": "set", "clips": [format!("clip:{c}")], "text": "Other"}));
    t.frames(4);
    choose(&mut t);
    cmd(&mut t, "title.picture");
    assert_eq!((text(&t, c).as_str(), pictures(&t, c)), ("Other\u{25a0}", vec![(5, 6)]));
    // of two titles the one that was typed into
    let top = add(&mut t, "Above");
    choose(&mut t);
    cmd(&mut t, "title.picture");
    assert!(text(&t, c) == "Other\u{25a0}\u{25a0}" && text(&t, top) == "Above", "{} {}", text(&t, c), text(&t, top));
}

// ------------------------------------------------------------------ attached to the picture
/// A title goes with what lies under it: by its command, with or without turning and growing, hidden when that is covered; let go it stays where it is at the
/// playhead. What cannot be attached says why.
#[test]
fn a_title_is_attached_and_let_go() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_titles_views");
    std::fs::create_dir_all(&dir).unwrap();
    let film = dir.join(format!("{}.mp4", std::process::id()));
    const W: usize = 480;
    const H: usize = 270;
    // a texture that goes 3 px to the right and 1 down in every frame
    let Ok(mut child) = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-preset", "fast", "-crf", "8", "-pix_fmt", "yuv420p"])
        .arg(&film)
        .stdin(std::process::Stdio::piped())
        .spawn()
    else {
        pn_base::skips::missing("ffmpeg");
        return;
    };
    {
        use std::io::Write;
        let h = |x: i64, y: i64| hash64(&[x.to_le_bytes(), y.to_le_bytes()].concat(), 7) as u8 as f64;
        let n = |x: f64, y: f64| {
            let (i, j, u, v) = (x.floor() as i64, y.floor() as i64, x - x.floor(), y - y.floor());
            let a = h(i, j) + (h(i + 1, j) - h(i, j)) * u;
            let b = h(i, j + 1) + (h(i + 1, j + 1) - h(i, j + 1)) * u;
            a + (b - a) * v
        };
        let mut pipe = child.stdin.take().unwrap();
        for k in 0..25 {
            let px: Vec<u8> = (0..W * H).map(|i| ((i % W) as f64 - 3.0 * k as f64, (i / W) as f64 - k as f64)).map(|(x, y)| (0.6 * n(x / 14.0, y / 14.0) + 0.4 * n(x / 5.0 + 50.0, y / 5.0)).clamp(0.0, 255.0) as u8).collect();
            pipe.write_all(&px).unwrap();
        }
    }
    assert!(child.wait().unwrap().success());
    let mut t = T::new();
    let m = call(&t, "media_import", json!({"paths": [film]}))["imported"][0]["id"].as_str().unwrap().to_string();
    call(&t, "timeline", json!({"op": "from_media", "name": "Film", "media": [m]}));
    let title = call(&t, "title", json!({"op": "add", "text": "Here", "at": "0", "dur": "1", "values": {"size": 120}}));
    let title: Id = title["clip"].as_str().unwrap()[5..].parse().unwrap();
    t.frames(6);
    t.sh.s.place_playhead(Time::ZERO, false);
    t.sh.s.sel.clear();
    t.frames(4);
    select(&mut t, &[Obj::Clip(title)]);
    assert!(why(&t, "title.attach").is_empty() && why(&t, "title.detach").contains("follows nothing"), "{} {}", why(&t, "title.attach"), why(&t, "title.detach"));
    let of = |t: &T| p(t).active().unwrap().clip(title).unwrap().clone();
    let until = |t: &mut T, what: &str, f: &dyn Fn(&T) -> bool| {
        let begun = std::time::Instant::now();
        while !f(t) {
            assert!(begun.elapsed() < std::time::Duration::from_secs(120), "{what}: {}", said(t));
            t.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        t.frames(4);
    };
    cmd(&mut t, "title.attach");
    until(&mut t, "attached", &|t| of(t).video.animated("position"));
    assert!(last(&t).starts_with("Attach to picture"), "{}", last(&t));
    let c = of(&t);
    let sc = schemas::clip_video();
    for k in [0i64, 8, 16, 24] {
        let v = c.video.value(sc, "position", c.local_time(FrameRate::new(25, 1).from_frame(k)));
        assert!((v[0] - 3.0 * k as f32).abs() < 1.5 && (v[1] - k as f32).abs() < 1.5, "frame {k}: {v:?}");
    }
    assert!(why(&t, "title.detach").is_empty());
    // let go: it stays where it is, one step
    t.sh.s.place_playhead(FrameRate::new(25, 1).from_frame(16), false);
    t.frames(4);
    select(&mut t, &[Obj::Clip(title)]);
    cmd(&mut t, "title.detach");
    let c = of(&t);
    let v = c.video.value(sc, "position", Time::ZERO);
    assert!(["position", "zoom", "rotation"].iter().all(|k| !c.video.animated(k)) && (v[0] - 48.0).abs() < 1.5 && (v[1] - 16.0).abs() < 1.5, "{v:?}");
    undo(&mut t);
    assert!(of(&t).video.animated("position"));
    undo(&mut t);
    // without turning and growing: the place alone
    t.sh.s.place_playhead(Time::ZERO, false);
    t.frames(4);
    select(&mut t, &[Obj::Clip(title)]);
    cmd(&mut t, "title.attachUpright");
    until(&mut t, "attached upright", &|t| of(t).video.animated("position"));
    let c = of(&t);
    assert!(!c.video.animated("zoom") && !c.video.animated("rotation") && last(&t).starts_with("Attach without turning"), "{}", last(&t));
    // why not
    let below = p(&t).active().unwrap().video[0].clips[0].id;
    select(&mut t, &[Obj::Clip(below)]);
    assert!(why(&t, "title.attach").contains("title or a graphic"), "{}", why(&t, "title.attach"));
    let other = call(&t, "title", json!({"op": "add", "text": "Two", "at": "0", "dur": "1"}));
    let other: Id = other["clip"].as_str().unwrap()[5..].parse().unwrap();
    t.frames(4);
    select(&mut t, &[Obj::Clip(title), Obj::Clip(other)]);
    assert!(why(&t, "title.attach").contains("One title"), "{}", why(&t, "title.attach"));
    call(&t, "edit", json!({"op": "delete", "clips": [format!("clip:{below}")]}));
    t.frames(4);
    select(&mut t, &[Obj::Clip(title)]);
    assert!(why(&t, "title.attach").contains("No footage"), "{}", why(&t, "title.attach"));
    let _ = (std::fs::remove_file(&film), Arc::new(()));
}
