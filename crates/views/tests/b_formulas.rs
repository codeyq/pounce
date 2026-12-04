//! Expressions, modifiers, titles from tables, animations and fonts by hand (key-expressions, key-modifiers, title-data, title-lottie, title-font-tools). Every one the
//! command that an agent calls.
use looked::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::core::{Node, Role};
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
fn call(t: &T, tool: &str, a: Value) -> Value {
    t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn steps(t: &T) -> usize {
    t.sh.s.app.engine.doc.position().0
}
fn last(t: &T) -> String {
    pn_views::history::step_name(t.sh.s.app.engine.doc.history().last().unwrap())
}
fn cmd(t: &mut T, id: &str) {
    t.hl.ui.run(id);
    t.frames(6);
}
#[track_caller]
fn seen(t: &T, end: &str) -> Node {
    t.hl.tree().nodes.iter().find(|n| n.path.ends_with(end)).cloned().unwrap_or_else(|| panic!("no {end}\n{}", t.hl.dump()))
}
fn there(t: &T, end: &str) -> bool {
    t.hl.tree().nodes.iter().any(|n| n.path.ends_with(end))
}
/// Text in the place of what stands in a field, committed.
fn write(t: &mut T, end: &str, text: &str) {
    let n = seen(t, end);
    t.reveal(&n.path);
    t.go(&format!("click {}", n.path));
    t.go("key cmd+a");
    t.go(&format!("type {text}"));
    t.frames(2);
    // (in a text of several lines Return is a new line)
    t.go("key cmd+enter");
    t.frames(8);
}
fn press(t: &mut T, end: &str) {
    let n = seen(t, end);
    t.reveal(&n.path);
    t.go(&format!("click {}", n.path));
    t.frames(6);
}
/// A click on the name of a parameter.
fn name(t: &mut T, addr: &str) {
    let path = row(t, addr);
    t.reveal(&path);
    let r = seen(t, &path).rect;
    let (x, y) = (r.x + 40.0, r.y + 12.0);
    t.go(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    t.frames(4);
}
fn row(t: &T, addr: &str) -> String {
    t.hl.tree().nodes.iter().find(|n| n.reset && n.role == Role::Group && n.addr == addr).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no row of {addr}\n{}", t.hl.dump()))
}
fn link(t: &T, id: Id, param: &str) -> Option<String> {
    p(t).active().unwrap().clip(id).unwrap().video.link(param).map(|e| e.text.to_string())
}

/// A formula is asked for at the parameter, typed, seen with its value and in the keyframe editor; one that fails says why at its field, keeps what was typed and
/// leaves what stood there; taken away. Both languages.
#[test]
fn a_formula_by_hand() {
    for lang in [Lang::En, Lang::Zh] {
        let mut t = T::with(1700.0, |_, _| {});
        set_thread_lang(Some(lang));
        let id = clips(&t)[0].id;
        let f = format!("formulas/clip:{id}.opacity");
        t.select(Obj::Clip(id));
        assert!(!there(&t, "formulas/open"), "no section without a formula");
        name(&mut t, &format!("clip:{id}.opacity"));
        cmd(&mut t, "param.expression");
        t.frames(8);
        assert!(there(&t, &format!("{f}/text")), "{}", t.hl.dump());
        let before = p(&t);
        write(&mut t, &format!("{f}/text"), "50 + 10 * time");
        assert_eq!(link(&t, id, "opacity").as_deref(), Some("50 + 10 * time"), "{}", t.hl.dump());
        assert!(last(&t).contains(if lang == Lang::Zh { "表达式" } else { "Expression" }), "{}", last(&t));
        // what it makes now, and as the playhead goes
        assert!(seen(&t, &format!("{f}/now")).label.starts_with("70"), "{}", seen(&t, &format!("{f}/now")).label);
        t.sh.s.place_playhead(Time::SECOND * 3, false);
        t.frames(6);
        assert!(seen(&t, &format!("{f}/now")).label.starts_with("80"));
        // a formula that fails: why, at the field; the value before it stays
        let good = p(&t);
        write(&mut t, &format!("{f}/text"), "50 + wobble(3)");
        assert!(*p(&t) == *good, "nothing changed");
        let field = seen(&t, &format!("{f}/text"));
        assert!(field.value.contains("wobble"), "what was typed is there: {}", field.value);
        let why: String = t.hl.tree().nodes.iter().filter(|n| n.path.ends_with("refused") || n.path.contains(&f)).map(|n| format!("{} ", n.label)).collect();
        assert!(why.contains(if lang == Lang::Zh { "没有函数" } else { "no function" }), "{why}");
        t.go("key escape");
        t.frames(6);
        // it breaks later, when what it follows goes: said at the parameter and in the section
        call(&t, "keyframe", json!({"op": "expression", "target": format!("clip:{id}"), "param": "opacity", "expr": format!("@clip:{}.opacity / 2", clips(&t)[1].id)}));
        t.frames(6);
        assert!(seen(&t, &format!("{f}/now")).label.starts_with("50"));
        call(&t, "edit", json!({"op": "delete", "clips": [format!("clip:{}", clips(&t)[1].id)]}));
        t.frames(8);
        assert!(seen(&t, &format!("{f}/why")).label.contains(if lang == Lang::Zh { "链接无效" } else { "does not work" }), "{}", t.hl.dump());
        call(&t, "history", json!({"op": "undo", "count": 2}));
        t.frames(8);
        press(&mut t, &format!("{f}/remove"));
        assert_eq!(link(&t, id, "opacity"), None);
        let _ = before;
    }
}
/// "=..." typed into the number of a parameter is a formula; one that fails comes back into it, with why, and what stood there stays.
#[test]
fn a_formula_is_typed_into_a_number() {
    let mut t = T::with(1700.0, |_, _| {});
    let id = clips(&t)[0].id;
    t.select(Obj::Clip(id));
    name(&mut t, &format!("clip:{id}.opacity"));
    let type_in = |t: &mut T, text: &str| {
        t.go("key enter");
        t.frames(2);
        t.go("key cmd+a");
        t.go(&format!("type {text}"));
        t.go("key enter");
        t.frames(8);
    };
    type_in(&mut t, "=100 - 20 * time");
    assert_eq!(link(&t, id, "opacity").as_deref(), Some("100 - 20 * time"), "{}", t.hl.dump());
    name(&mut t, &format!("clip:{id}.rotation"));
    let before = p(&t);
    type_in(&mut t, "=sin(tme)");
    assert!(*p(&t) == *before);
    assert!(t.hl.ui.edited_text().is_some_and(|x| x.contains("sin(tme)")), "{:?}", t.hl.ui.edited_text());
    let why = t.hl.tree().nodes.iter().find(|n| n.path == "refused").map(|n| n.label.clone()).unwrap_or_else(|| panic!("{}", t.hl.dump()));
    assert!(why.contains("no name tme"), "{why}");
    t.go("key escape");
    t.frames(4);
    assert!(*p(&t) == *before && link(&t, id, "rotation").is_none());
}
/// The glyph of a parameter is dragged onto another one, which it follows from then on (pick whip); the other way round it would be a circle: refused, with its names.
#[test]
fn a_link_is_dragged() {
    let mut t = T::with(1700.0, |_, _| {});
    let id = clips(&t)[0].id;
    t.select(Obj::Clip(id));
    t.frames(4);
    let (a, b) = (row(&t, &format!("clip:{id}.opacity")), row(&t, &format!("clip:{id}.rotation")));
    let drag = |t: &mut T, from: &str, to: &str| {
        t.reveal(from);
        t.go(&format!("hover {from}"));
        t.frames(2);
        t.go(&format!("dragto {from}/link -> {to}"));
        t.frames(8);
    };
    let n = steps(&t);
    drag(&mut t, &a, &b);
    assert_eq!((link(&t, id, "opacity"), steps(&t)), (Some(format!("@clip:{id}.rotation")), n + 1), "{}", t.hl.dump());
    let before = p(&t);
    drag(&mut t, &b, &a);
    assert!(*p(&t) == *before, "a circle is not made");
    let said = t.hl.dump();
    assert!(said.contains("Links go in a circle") && said.contains("rotation"), "{said}");
}
/// Modifiers: what is lit in their list is seen and nothing is done; chosen it stays, with its numbers as rows; changed and taken away, one step each.
#[test]
fn modifiers_by_hand() {
    let mut t = T::with(1700.0, |_, _| {});
    t.sh.s.prefs.reduce_motion = reduced();
    let id = clips(&t)[0].id;
    call(&t, "keyframe", json!({"op": "expression", "target": format!("clip:{id}"), "param": "position", "expr": "value + vec(0, 0)"}));
    t.select(Obj::Clip(id));
    let f = format!("formulas/clip:{id}.position");
    let bare = t.picture();
    let n = steps(&t);
    press(&mut t, &format!("{f}/add"));
    t.over("Shake");
    t.frames(3);
    t.pass(0.3);
    t.frames(6);
    let lit = t.picture();
    assert!(points(&bare, &lit, 8) > 1000, "seen while it is lit: {}", points(&bare, &lit, 8));
    assert_eq!((steps(&t), link(&t, id, "position").as_deref()), (n, Some("value + vec(0, 0)")), "and not done yet");
    let row = t.rows().into_iter().find(|n| n.label == "Shake").unwrap();
    t.go(&format!("click {}", row.path));
    t.frames(8);
    assert_eq!((steps(&t), link(&t, id, "position").as_deref()), (n + 1, Some("value + vec(0, 0) | shake()")));
    assert!(last(&t).contains("Add modifier") && last(&t).contains("Shake"), "{}", last(&t));
    // its amount, typed
    let head = seen(&t, &format!("{f}/mod.0/head"));
    assert_eq!(head.label, "Shake");
    call(&t, "keyframe", json!({"op": "modifier", "target": format!("clip:{id}"), "param": "position", "index": 0, "params": {"amount": "@clip:2.opacity"}}));
    t.frames(6);
    press(&mut t, &format!("{f}/mod.0/drop"));
    assert_eq!(link(&t, id, "position").as_deref(), Some("value + vec(0, 0)"));
}
/// The line of a formula is in the keyframe editor: it has a lane of its own, with what it makes, not its own value.
#[test]
fn the_keyframe_editor_draws_what_is_made() {
    let mut t = T::with(1700.0, |_, _| {});
    let id = clips(&t)[0].id;
    call(&t, "keyframe", json!({"op": "expression", "target": format!("clip:{id}"), "param": "rotation", "expr": "time * 30"}));
    t.select(Obj::Clip(id));
    cmd(&mut t, "panel.keyframes");
    t.frames(8);
    let lane = t.hl.tree().nodes.iter().find(|n| n.path.contains("keys/") && n.path.contains(&format!("clip:{id}.rotation"))).cloned();
    assert!(lane.is_some(), "{}", t.hl.dump());
    // its line goes as the formula goes: up, down, and as it lies in no keyframe
    let open = t.hl.tree().nodes.iter().find(|n| n.path.ends_with(&format!("graph.clip:{id}.rotation"))).map(|n| n.path.clone()).unwrap();
    t.go(&format!("click {open}"));
    t.frames(6);
    let drawn = |t: &mut T, e: &str| {
        call(t, "keyframe", json!({"op": "expression", "target": format!("clip:{id}"), "param": "rotation", "expr": e}));
        t.frames(8);
        let (r, (w, _)) = (t.hl.tree().find("keys/rows").unwrap().rect, t.hl.pixel_size());
        let px = t.hl.pixels().unwrap();
        // the lane beside the names
        let (x0, x1, y0, y1) = (r.x as usize + 140, (r.x + r.w) as usize - 4, r.y as usize + 24, r.y as usize + 130);
        (y0..y1).flat_map(|y| px[(y * w as usize + x0) * 4..(y * w as usize + x1) * 4].to_vec()).collect::<Vec<u8>>()
    };
    let far = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 24)).count();
    let (up, down, again) = (drawn(&mut t, "time * 30"), drawn(&mut t, "120 - time * 30"), drawn(&mut t, "time * 30"));
    assert!(far(&up, &down) > 150 && far(&up, &again) == 0, "{} {}", far(&up, &down), far(&up, &again));
    let v = pn_views::params::made(&t.sh.s, &Obj::Clip(id), pn_views::params::Table::Main, "rotation", &[Time::ZERO, Time::SECOND, Time::SECOND * 3]).unwrap();
    assert_eq!(v.iter().map(|v| v[0]).collect::<Vec<_>>(), [0.0, 30.0, 90.0]);
    assert!(pn_views::params::made(&t.sh.s, &Obj::Clip(id), pn_views::params::Table::Main, "opacity", &[Time::ZERO]).is_none());
}

// ------------------------------------------------------------------ titles from tables
/// A table that was chosen: its columns, a look that is seen while it is lit, as many titles as rows in one step; filled again, let go, by hand.
#[test]
fn titles_from_a_table_by_hand() {
    let mut t = T::with(1700.0, |_, _| {});
    t.sh.s.prefs.reduce_motion = reduced();
    let dir = support_dir().join("tables");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("people.csv");
    std::fs::write(&f, "Name,Role\nAnn,Director\n李雷,导演\n").unwrap();
    let path = f.to_string_lossy().to_string();
    {
        let T { sh, hl, .. } = &mut t;
        let mut once = true;
        hl.step(1.0 / 60.0, &mut |ui| {
            if std::mem::take(&mut once) {
                pn_views::writing::load(&mut sh.s, ui, &path)
            }
            sh.ui(ui)
        });
    }
    t.frames(8);
    assert!(seen(&t, "popup/columns").label.contains("Name, Role"), "{}", t.hl.dump());
    assert_eq!(seen(&t, "popup/text").value, "{Name}\n{Role}");
    let (n, bare) = (steps(&t), t.picture());
    t.go(&format!("click {}", seen(&t, "popup/look").path));
    t.frames(4);
    let second = t.rows()[1].label.clone();
    t.over(&second);
    t.frames(3);
    t.pass(0.3);
    t.frames(8);
    assert!(points(&bare, &t.picture(), 8) > 500, "seen while it is lit");
    assert_eq!(steps(&t), n);
    let row = t.rows().into_iter().find(|n| n.label == second).unwrap();
    t.go(&format!("click {}", row.path));
    t.frames(4);
    t.go(&format!("click {}", seen(&t, "popup/key").path));
    t.frames(4);
    let row = t.rows().into_iter().find(|n| n.label == "Name").unwrap_or_else(|| panic!("{:?}", t.rows().iter().map(|n| n.label.clone()).collect::<Vec<_>>()));
    t.go(&format!("click {}", row.path));
    t.frames(4);
    t.go(&format!("click {}", seen(&t, "popup/make").path));
    t.frames(8);
    let made: Vec<ClipRef> = clips(&t).into_iter().filter(|c| c.kind == ClipKind::Title).collect();
    assert_eq!((made.len(), steps(&t)), (2, n + 1));
    assert!(made.iter().all(|c| c.data.as_ref().is_some_and(|d| d.key == "Name")), "found again by that column");
    assert_eq!(made.iter().map(|c| c.gen_params.text("text").to_string()).collect::<Vec<_>>(), ["Ann\nDirector", "李雷\n导演"]);
    // where it is from, filled again, let go
    t.select(Obj::Clip(made[1].id));
    assert!(seen(&t, "data/from").label.contains("people.csv"), "{}", t.hl.dump());
    std::fs::write(&f, "Name,Role\n李雷,摄影\nAnn,Director\n").unwrap();
    press(&mut t, "data/update");
    let text = |t: &T| p(t).active().unwrap().clip(made[1].id).unwrap().gen_params.text("text").to_string();
    assert_eq!(text(&t), "李雷\n摄影");
    press(&mut t, "data/release");
    assert!(p(&t).active().unwrap().clip(made[1].id).unwrap().data.is_none());
    t.frames(4);
    assert!(!there(&t, "data/update"));
    // a title over the shot that is chosen
    t.select(Obj::Clip(clips(&t)[0].id));
    let why = t.hl.ui.cmds.reason("title.fromClips").map(str::to_string);
    assert!(why.is_some(), "generators are no footage");
}

// ------------------------------------------------------------------ animations
const LOTTIE: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":90,"w":200,"h":200,"assets":[],"fonts":{"list":[{"fName":"F","fFamily":"Helvetica","fStyle":"Bold"}]},"layers":[
{"ty":5,"nm":"Title","ind":1,"ip":0,"op":90,"st":0,"ks":{"p":{"k":[100,40]}},"t":{"d":{"k":[{"t":0,"s":{"s":30,"f":"F","t":"HELLO","j":2,"tr":0,"lh":34,"ls":0,"fc":[1,1,1]}}]},"a":[]},"ef":[{"ty":5}]},
{"ty":4,"nm":"Ball","ind":2,"ip":0,"op":90,"st":0,"ks":{},"shapes":[{"ty":"gr","nm":"G","it":[{"ty":"el","p":{"k":[100,120]},"s":{"k":[60,60]}},{"ty":"fl","nm":"Fill","c":{"k":[1,0,0]},"o":{"k":100}},{"ty":"tr"}]}]}]}"#;
/// The texts and colours of an animation in the Inspector: typed, as in the file again, what is not drawn is said; in both languages.
#[test]
fn an_animation_in_the_inspector() {
    for lang in [Lang::En, Lang::Zh] {
        let mut t = T::with(1700.0, |_, _| {});
        set_thread_lang(Some(lang));
        std::fs::create_dir_all(support_dir()).unwrap();
        let f = support_dir().join("ball.json");
        std::fs::write(&f, LOTTIE).unwrap();
        call(&t, "media_import", json!({"paths": [f]}));
        let m = p(&t).media.values().find(|m| m.name.starts_with("ball")).unwrap().id;
        call(&t, "place", json!({"source": {"media": format!("media:{m}")}, "mode": "overwrite", "at": "0"}));
        t.frames(8);
        let c = clips(&t).into_iter().find(|c| c.media == m).unwrap();
        t.sh.s.place_playhead(Time::SECOND, false);
        t.select(Obj::Clip(c.id));
        let was = t.picture();
        let words: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("slots")).map(|n| n.label.clone()).collect();
        assert!(words.iter().any(|w| w == "Title") && words.iter().any(|w| w.contains("Ball/G/Fill")) && words.iter().any(|w| w.contains(if lang == Lang::Zh { "未绘制：效果" } else { "Not drawn: effects" })), "{words:?}");
        let n = steps(&t);
        write(&mut t, "slots/text:Title/text", "BYE");
        let over = |t: &T| p(t).active().unwrap().clip(c.id).unwrap().input.over.clone();
        assert_eq!((over(&t), steps(&t)), ([("text:Title".to_string(), "BYE".to_string())].into(), n + 1), "{}", t.hl.dump());
        t.frames(10);
        assert!(points(&was, &t.picture(), 8) > 500, "other words are seen");
        press(&mut t, "slots/text:Title/back");
        assert!(over(&t).is_empty(), "{:?}\n{}", over(&t), t.hl.dump());
    }
}

// ------------------------------------------------------------------ fonts and spelling
/// The font browser: every family in its own letters, what is lit is seen on the title and not done, chosen it stays; favourites come first; fonts that may be used.
#[test]
fn the_font_browser() {
    let mut t = T::with(1400.0, |p, q| {
        let c = text(p, "Quick", 0.0, 6.0);
        q.video.push(Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() }));
    });
    let id = clips(&t).into_iter().find(|c| c.kind == ClipKind::Title).unwrap().id;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while pn_views::params::look::families().is_empty() && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(20))
    }
    t.select(Obj::Clip(id));
    cmd(&mut t, "title.fonts");
    t.frames(6);
    t.go(&format!("set {} Menlo", seen(&t, "popup/find").path));
    t.frames(6);
    let row = seen(&t, "list/Menlo/row");
    assert_eq!(row.label, "Menlo");
    let bare = t.picture();
    let n = steps(&t);
    let c = row.visible.center();
    t.hl.mouse_move(c.x - 1.0, c.y);
    t.pass(0.02);
    t.hl.mouse_move(c.x, c.y);
    t.frames(3);
    t.pass(0.3);
    t.frames(8);
    assert!(points(&bare, &t.picture(), 8) > 200, "seen while it is lit");
    assert_eq!(steps(&t), n);
    t.go(&format!("click {}", row.path));
    t.frames(6);
    let font = |t: &T| p(t).active().unwrap().clip(id).unwrap().gen_params.text("font").to_string();
    assert_eq!((font(&t), steps(&t)), ("Menlo".to_string(), n + 1));
    // liked: first of all, for this person
    t.go(&format!("click {}", seen(&t, "list/Menlo/like").path));
    t.frames(4);
    assert!(pn_commands::tools::spelling::favourites().contains(&"Menlo".to_string()) && steps(&t) == n + 1);
    t.go(&format!("click {}", seen(&t, "list/Menlo/allow").path));
    t.frames(4);
    assert_eq!(p(&t).writing.fonts, ["Menlo"]);
    t.go(&format!("set {} Menl", seen(&t, "popup/find").path));
    t.go(&format!("set {} e", seen(&t, "popup/find").path));
    t.frames(6);
    let first = t.hl.tree().nodes.iter().filter(|n| n.path.contains("list/") && n.path.ends_with("/row")).min_by(|a, b| a.rect.y.total_cmp(&b.rect.y)).unwrap().label.clone();
    assert_eq!(first, "Menlo", "favourites first");
}
/// Misspelled words in a list: where they are, mended, or right all the same; each one step.
#[test]
fn spelling_by_hand() {
    for lang in [Lang::En, Lang::Zh] {
        let mut t = T::with(1400.0, |p, q| {
            let c = text(p, "The quick brwon Pouncey", 5.0, 2.0);
            q.video.push(Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() }));
        });
        set_thread_lang(Some(lang));
        let id = clips(&t).into_iter().find(|c| c.kind == ClipKind::Title).unwrap().id;
        cmd(&mut t, "title.spelling");
        t.frames(6);
        let rows: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("popup/") && n.path.ends_with("/row")).map(|n| n.label.clone()).collect();
        assert_eq!(rows, ["brwon", "Pouncey"], "{}", t.hl.dump());
        t.go(&format!("click {}", seen(&t, "issue.0/row").path));
        t.frames(4);
        assert!(t.sh.s.f.t > Time::SECOND * 5, "it goes there");
        let n = steps(&t);
        t.go(&format!("click {}", seen(&t, "issue.1/ignore").path));
        t.frames(6);
        assert!(p(&t).writing.knows("Pouncey") && steps(&t) == n + 1);
        t.go(&format!("click {}", seen(&t, "issue.0/guess").path));
        t.frames(4);
        // (the first of the list says what it is for; the second guess)
        let row = t.rows()[2].clone();
        assert!(t.rows()[1].label == "brown" && row.label != "brown", "{}", row.label);
        t.go(&format!("click {}", row.path));
        t.frames(8);
        assert_eq!(p(&t).active().unwrap().clip(id).unwrap().gen_params.text("text"), format!("The quick {} Pouncey", row.label));
        assert!(seen(&t, "popup/count").label.contains(if lang == Lang::Zh { "所有词都在词典中" } else { "Every word" }));
    }
}
