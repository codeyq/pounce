//! What the keyboard alone comes to beside the controls of `ui_walk.rs`: the lists, trees and grids of every tab and panel, what stands in them, and what
//! opens over the window (ui-accessibility).
mod reach;
use pn_ui::prelude::*;
use pn_views::{Obj, Page};
use reach::{Rig, stops};
use std::collections::{BTreeMap, BTreeSet};

/// What a person acts on: a control, an object, an edge.
fn acts(n: &Node) -> bool {
    use Role::*;
    matches!(n.role, Button | Toggle | Checkbox | Radio | Switch | Slider | Knob | Fader | Field | TextArea | Number | Timecode | Dropdown | Tab | Color | Wheel | Row | TreeItem | GridItem | Curve | Splitter | Key | Ruler | Header | Link | Node)
        && !n.flags.has(Flags::UNAVAILABLE)
        && n.rect.w > 0.0
        && n.rect.h > 0.0
}
fn seen(n: &Node) -> bool {
    acts(n) && n.visible.w > 0.0 && n.visible.h > 0.0
}
/// What the keyboard does without going there, with the commands that do it.
const BY_COMMAND: [(&str, &[&str]); 4] = [
    // the playhead, and what of the timeline is seen
    ("timeline/ruler", &["step.forward", "step.back", "selection.next", "go.start", "go.end"]),
    ("overview", &["view.fit", "view.zoomIn", "view.zoomOut", "go.start"]),
    ("viewer/scrub", &["step.forward", "step.back", "go.start", "go.end"]),
    // (the rulers of the viewer of a medium and of the trim editor, as that of the viewer)
    ("/scrub", &["step.forward", "step.back"]),
];
/// Is it reached: it is a stop, it stands in a list whose arrows go through it, it is one of several that are chosen with the arrows of what it stands in.
fn reached(way: &BTreeSet<String>, n: &Node) -> bool {
    use Role::*;
    let under = |suffix: &str| way.iter().filter_map(|p| p.strip_suffix(suffix)).any(|x| n.path.starts_with(&format!("{x}/")));
    way.contains(&n.path)
        || matches!(n.role, Row | TreeItem | GridItem | Node | Key) && under("/list")
        || n.role == Curve && way.contains(&format!("{}/list", n.path))
        || n.role == Radio && way.iter().any(|p| n.path.starts_with(&format!("{p}/")))
        || n.role == Ruler && BY_COMMAND.iter().any(|x| n.path.ends_with(x.0))
}
const BROWSER: [&str; 9] = ["pool", "effects", "transitions", "titles", "generators", "looks", "index", "transcript", "sounds"];
/// Every page as it is, every tab of the browser, every panel that opens as a guest: what is shown, and how to show it.
fn places(r: &mut Rig, each: &mut dyn FnMut(&mut Rig, &str)) {
    for (page, album) in stops::stops() {
        r.stop(page, album);
        r.none();
        each(r, stops::name(page, album));
        if page == Page::Edit {
            for t in BROWSER {
                r.h.ui.post(pn_views::browser::ShowTab(t));
                r.settle();
                r.none();
                each(r, &format!("edit, {t}"));
            }
            r.h.ui.post(pn_views::browser::ShowTab("pool"));
        }
        for p in pn_views::layout::COMMANDS {
            if pn_views::layout::reason(page, p).is_some() || pn_views::layout::shown(&r.h.ui, page, p) {
                continue;
            }
            r.h.ui.run(p.command());
            r.none();
            each(r, &format!("{} with {}", stops::name(page, album), p.id()));
            r.h.ui.run(p.command());
            r.settle();
        }
    }
}
/// (ui-accessibility) Whatever is shown that can be acted on is reached by keys: lists and what stands in them, headers of tables, edges, wires, on every page, in
/// every tab of the browser and in every panel. What is not a stop is named, with the commands that do the same.
#[test]
fn everything_shown_is_reached() {
    let mut r = Rig::new(Lang::En);
    let mut bad = BTreeSet::new();
    let (mut n, mut kinds) = (0, BTreeMap::<String, usize>::new());
    places(&mut r, &mut |r, what| {
        let there: Vec<Node> = r.h.tree().nodes.iter().filter(|n| seen(n)).cloned().collect();
        let way = r.walk();
        for x in there {
            n += 1;
            *kinds.entry(format!("{:?}", x.role)).or_default() += 1;
            // (what is in a row that is not chosen: `what_stands_in_a_chosen_row`)
            let of_row = x.path.ends_with("/star") || x.path.ends_with("/colour");
            if !reached(&way, &x) && !of_row {
                bad.insert(format!("{what}: {:?} {}", x.role, x.path));
            }
        }
    });
    assert!(n > 8000 && ["Row", "TreeItem", "GridItem", "Node", "Key", "Header", "Splitter", "Link", "Curve"].iter().all(|k| kinds.contains_key(*k)), "{n} {kinds:?}");
    for c in BY_COMMAND.iter().flat_map(|x| x.1) {
        assert!(r.h.ui.cmds.shortcut(c).is_some(), "{c} has no key");
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.into_iter().take(60).collect::<Vec<_>>().join("\n"));
}
/// (ui-accessibility) … also of everything that can be chosen, with every section of the Inspector open, in view or not.
#[test]
fn every_subject_is_reached() {
    let mut r = Rig::new(Lang::En);
    let mut bad = BTreeSet::new();
    r.page(Page::Edit);
    let q = r.sh.s.seq().unwrap().clone();
    let title = q.video.last().unwrap().clips[0].id;
    for o in [Obj::Clip(r.clip(0)), Obj::Clip(title), Obj::Project, Obj::App, Obj::Timeline(q.id), Obj::Track(q.video[0].id), Obj::Track(q.audio[0].id), Obj::Marker(q.markers[0].id)] {
        r.none();
        r.sh.s.click(o.clone(), None);
        r.settle();
        for _ in 0..3 {
            for k in pn_views::inspector::grid::known(&mut r.h.ui) {
                r.h.ui.persist.set_bool(&format!("section/{k}"), true);
            }
            r.step();
        }
        r.settle();
        let there: Vec<Node> = r.h.tree().nodes.iter().filter(|n| acts(n) && n.path.contains("/inspector/")).cloned().collect();
        let way = r.walk();
        assert!(there.len() > 10, "{o:?} {}", there.len());
        for x in there.into_iter().filter(|x| !x.path.ends_with("/link") && !reached(&way, x)) {
            bad.insert(format!("{o:?}: {:?} {}", x.role, x.path));
        }
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.into_iter().take(60).collect::<Vec<_>>().join("\n"));
}
/// What is not opened here: it asks the system for a file or a window, or computes by itself.
const NOT_OPENED: [&str; 18] = ["media.folder", "media.import", "copy-to", "/choose", "window.second", "audio.analyse", "normalise", "/arm", "place_hint", "scope.window", "export", "load", "job.add", "queue.", "render", "transcribe", "no-favourites/add", "preset"];
/// (ui-accessibility) What opens over the window is gone through like the window: every control of every popover.
#[test]
fn everything_in_popovers_is_reached() {
    let mut r = Rig::new(Lang::En);
    let mut bad = BTreeSet::new();
    let (mut opened, mut n) = (BTreeSet::new(), 0);
    for (page, album) in stops::stops() {
        for clip in [false, true] {
            r.stop(page, album);
            r.none();
            if clip {
                let o = Obj::Clip(r.clip(0));
                r.sh.s.click(o, None);
                r.settle();
            }
            let list: Vec<Node> = r.h.tree().nodes.iter().filter(|n| seen(n) && matches!(n.role, Role::Button | Role::Toggle | Role::Dropdown | Role::Color) && !NOT_OPENED.iter().any(|x| n.path.contains(x))).cloned().collect();
            for x in list {
                if !opened.insert(x.path.clone()) || r.h.tree().find(&x.path).is_none() {
                    continue;
                }
                let before: BTreeSet<String> = r.h.tree().nodes.iter().map(|n| n.path.clone()).collect();
                r.h.ui.set_focus(x.id, true);
                r.step();
                r.run("key space");
                r.settle();
                let menu = r.h.tree().nodes.iter().any(|n| n.role == Role::MenuItem && !before.contains(&n.path));
                if r.h.ui.any_popup() && !menu {
                    // (what the press chose may be new in the Inspector as well: that is behind it)
                    let new: Vec<Node> = r.h.tree().nodes.iter().filter(|n| (!n.path.contains("/inspector/") || n.path.contains("/popup")) && seen(n) && !before.contains(&n.path) && !n.path.starts_with("toast.")).cloned().collect();
                    let way = r.walk();
                    n += new.len();
                    for k in new.iter().filter(|k| !reached(&way, k)) {
                        bad.insert(format!("over {}: {:?} {}", x.path, k.role, k.path));
                    }
                    // Esc closes it
                    r.run("key escape\nkey escape");
                    if r.h.ui.any_popup() {
                        bad.insert(format!("over {}: Escape leaves it open", x.path));
                    }
                }
                r.h.ui.close_popups();
                r.h.ui.set_focus(pn_ui::core::Id::NONE, false);
                if r.sh.s.player().is_playing() {
                    r.sh.s.player().pause();
                }
                r.run("mouse 0 0");
                r.settle();
                if r.sh.s.page != page {
                    r.stop(page, album);
                }
            }
        }
    }
    assert!(n > 150, "{n}");
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.into_iter().take(60).collect::<Vec<_>>().join("\n"));
}
fn lists(r: &Rig) -> Vec<Node> {
    r.h.tree().nodes.iter().filter(|n| n.role == Role::List && n.visible.w > 4.0).cloned().collect()
}
/// What stands in a list and is chosen.
fn chosen(r: &Rig, list: &str) -> Vec<String> {
    let at = format!("{}/", list.strip_suffix("/list").unwrap());
    let items = |n: &&Node| matches!(n.role, Role::Row | Role::TreeItem | Role::GridItem | Role::Node | Role::Key | Role::Group) && n.path.starts_with(&at) && n.flags.has(Flags::SELECTED);
    r.h.tree().nodes.iter().filter(items).map(|n| n.path.clone()).collect()
}
/// (ui-accessibility) The arrows of a list that has the keyboard choose in it, whatever is chosen elsewhere; Tab alone chooses nothing.
#[test]
fn the_arrows_of_a_list_choose_in_it() {
    let mut r = Rig::new(Lang::En);
    let (mut bad, mut names) = (BTreeSet::new(), BTreeSet::new());
    places(&mut r, &mut |r, what| {
        // (on the Photo page the photo in the viewer is always chosen, and no job beside it)
        for l in lists(r).into_iter().filter(|l| !l.path.starts_with("photo/queue/")) {
            for elsewhere in [false, true] {
                r.none();
                r.sh.s.place_playhead(pn_base::Time::ZERO, false);
                if elsewhere {
                    let o = Obj::Clip(r.clip(0));
                    r.sh.s.click(o, None);
                    r.settle();
                }
                let Some(l) = r.h.tree().find(&l.path).filter(|n| n.role == Role::List).cloned() else { continue };
                let clips = |r: &Rig| r.sh.s.sel.to_vec();
                r.settle();
                let before = clips(r);
                r.h.ui.set_focus(l.id, true);
                r.settle();
                if clips(r) != before {
                    bad.insert(format!("{what}: {} chooses by being come to", l.path));
                }
                names.insert(l.path.split('/').rev().nth(1).unwrap_or("").to_string());
                r.run("key down");
                r.settle();
                let one = chosen(r, &l.path);
                // (Files: a folder that has nothing in it; the timeline goes on with the edit after the playhead)
                if one.is_empty() {
                    bad.insert(format!("{what}: {} chooses nothing (a clip chosen before: {elsewhere}) {:?} {:?}", l.path, r.sh.s.sel.to_vec(), r.sh.s.sub.to_vec()));
                }
                r.run("key cmd+down");
                r.settle();
                // (of the timeline it is the last edit, where nothing begins)
                if chosen(r, &l.path).is_empty() && !l.path.ends_with("timeline/list") {
                    bad.insert(format!("{what}: {}: its last is not chosen", l.path));
                }
            }
        }
    });
    assert!(names.len() >= 8, "{names:?}");
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.into_iter().take(60).collect::<Vec<_>>().join("\n"));
}
/// (ui-accessibility) The star of a preset, the colour of a medium: stops in the row that is chosen.
#[test]
fn what_stands_in_a_chosen_row() {
    let mut r = Rig::new(Lang::En);
    r.page(Page::Edit);
    for (tab, end) in [("effects", "/star"), ("titles", "/star"), ("looks", "/star"), ("pool", "/colour")] {
        r.h.ui.post(pn_views::browser::ShowTab(tab));
        r.settle();
        r.none();
        let l = lists(&r).into_iter().find(|n| n.path.starts_with("edit/browser") && (tab != "pool" || n.path.contains("/grid/"))).unwrap_or_else(|| panic!("{tab}"));
        r.h.ui.set_focus(l.id, true);
        r.run("key down");
        r.settle();
        let way = r.walk();
        let here: Vec<&String> = way.iter().filter(|p| p.starts_with("edit/browser") && p.ends_with(end)).collect();
        // of the one that is chosen alone
        assert_eq!(here.len(), 1, "{tab}: {here:?}");
        let at = here[0].clone();
        // (the keyboard has been elsewhere: the row is in view again)
        r.h.ui.set_focus(l.id, true);
        r.run("key cmd+down\nkey cmd+up");
        r.settle();
        let id = r.h.tree().find(&at).unwrap_or_else(|| panic!("{at}:\n{}", r.h.dump().lines().filter(|l| l.contains("/star") || l.contains("selected")).collect::<Vec<_>>().join("\n"))).id;
        r.h.ui.set_focus(id, true);
        r.settle();
        let was = r.h.tree().find(&at).unwrap().flags.has(Flags::CHECKED);
        r.run("key space");
        r.settle();
        match end {
            "/star" => assert_ne!(r.h.tree().find(&at).unwrap().flags.has(Flags::CHECKED), was, "{tab}: {at}"),
            _ => assert!(r.h.ui.any_popup() || r.h.tree().nodes.iter().any(|n| n.role == Role::Menu), "{tab}: {at}"),
        }
        r.h.ui.close_popups();
        r.settle();
    }
}
/// (ui-accessibility) Edges are pulled by `]` and `[`: between panels, between picture and sound, of the headers, under each track, of what the overview shows.
#[test]
fn edges_are_pulled_by_keys() {
    let mut r = Rig::new(Lang::En);
    let (mut bad, mut n) = (vec![], 0);
    for (page, album) in stops::stops() {
        r.stop(page, album);
        r.none();
        let list: Vec<Node> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Splitter && n.visible.w > 0.0 && n.visible.h > 0.0).cloned().collect();
        for e in list {
            let at = |r: &Rig| r.h.tree().find(&e.path).map(|n| (n.rect.x.round(), n.rect.y.round(), n.rect.w.round(), n.rect.h.round())).unwrap_or_default();
            r.h.ui.set_focus(e.id, true);
            r.step();
            let was = at(&r);
            let press = |r: &mut Rig, k: &str| {
                r.run(k);
                r.settle();
                at(r)
            };
            // at one of its ends it goes the other way
            let a = press(&mut r, "key ]");
            let b = press(&mut r, "key [");
            let c = press(&mut r, "key [");
            let d = press(&mut r, "key ]");
            n += 1;
            // (the timeline of the other pages fits its tracks into the room that it has)
            let fitted = e.path.ends_with("/height") && page != Page::Edit;
            if !(a != was && b == was || c != b && d == b) && !fitted {
                bad.push(format!("{}: {was:?} ] {a:?} [ {b:?} [ {c:?} ] {d:?}", e.path));
            }
            r.none();
        }
    }
    assert!(n > 25, "{n}");
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
}
fn menu(r: &Rig) -> Vec<String> {
    r.h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem).map(|n| n.label.clone()).collect()
}
/// (ui-accessibility) `⌃Return` opens the menu that a right press opens: of the control that has the keyboard, else of the subject.
#[test]
fn menus_open_by_key() {
    let mut r = Rig::new(Lang::En);
    r.page(Page::Edit);
    r.none();
    assert_eq!(r.h.ui.cmds.shortcut("menu.subject").map(|k| k.label()).as_deref(), Some("⌃↩"));
    // nothing chosen, nothing has the keyboard: it says so
    r.run("key ctrl+enter");
    r.settle();
    assert!(menu(&r).is_empty() && !r.h.ui.any_popup());
    let c = r.clip(0);
    let cases: Vec<(&str, Box<dyn Fn(&mut Rig)>, String)> = vec![
        ("a clip", Box::new(move |r| r.sh.s.click(Obj::Clip(c), None)), format!("clip.{c}")),
        ("a medium", Box::new(|r| {
            let l = lists(r).into_iter().find(|n| n.path.contains("/grid/")).unwrap();
            r.h.ui.set_focus(l.id, true);
            r.run("key down");
        }), "a.mov".into()),
        ("a track", Box::new(|r| {
            let t = r.sh.s.seq().unwrap().video[0].id;
            r.sh.s.click(Obj::Track(t), None)
        }), "edit/timeline/V1/header".into()),
        ("a control", Box::new(|r| {
            let n = r.h.tree().find("edit/viewer/transport/play.toggle").unwrap().clone();
            r.h.ui.set_focus(n.id, true);
        }), "edit/viewer/transport/play.toggle".into()),
        // (whatever is chosen)
        ("a control, a clip is chosen", Box::new(move |r| {
            r.sh.s.click(Obj::Clip(c), None);
            r.settle();
            let n = r.h.tree().find("edit/viewer/transport/play.toggle").unwrap().clone();
            r.h.ui.set_focus(n.id, true);
        }), "edit/viewer/transport/play.toggle".into()),
        ("a parameter", Box::new(move |r| {
            r.sh.s.click(Obj::Clip(c), None);
            r.settle();
            r.run(&format!("click {}", r.h.tree().nodes.iter().find(|n| n.addr.ends_with(".opacity") && n.role == Role::Group).unwrap().path));
            r.run("key escape");
            r.sh.s.choose(&format!("clip:{c}.opacity"));
        }), "opacity".into()),
    ];
    for (what, go, at) in cases {
        r.none();
        go(&mut r);
        r.settle();
        r.run("key ctrl+enter");
        r.settle();
        let by_key = menu(&r);
        assert!(by_key.len() > 1, "{what}: {by_key:?}");
        // the pointer is where it was, and Esc closes it
        r.run("key escape");
        r.settle();
        assert!(menu(&r).is_empty(), "{what}");
        let n = r.h.tree().nodes.iter().find(|n| n.path == at || n.path.ends_with(&format!("/{at}")) || n.role != Role::Panel && n.addr.ends_with(&at)).unwrap_or_else(|| panic!("{what}: {at}")).path.clone();
        r.none();
        go(&mut r);
        r.settle();
        let c = r.h.tree().find(&n).unwrap().rect.center();
        match what {
            "a track" => r.rpress(c.x, c.y),
            _ => r.run(&format!("rclick {n}")),
        }
        r.settle();
        assert_eq!(menu(&r), by_key, "{what}");
        r.run("key escape");
        r.h.ui.close_popups();
        r.settle();
    }
}
/// (ui-accessibility, G-43, G-46) A parameter follows another one without a pointer: its address is copied, and typed into the one that follows.
#[test]
fn a_parameter_is_linked_by_keys() {
    let mut r = Rig::new(Lang::En);
    r.page(Page::Edit);
    r.none();
    let c = r.clip(0);
    let of = |r: &Rig, what: &str| r.sh.s.seq().unwrap().clip(c).unwrap().video.link(what).map(|e| e.text.to_string());
    r.sh.s.click(Obj::Clip(c), None);
    r.settle();
    r.sh.s.choose(&format!("clip:{c}.opacity"));
    r.settle();
    r.run("key alt+cmd+c");
    let addr = r.h.ui.plat.clipboard_text().unwrap_or_default();
    assert!(addr.ends_with(&format!("clip:{c}.opacity")), "{addr}");
    // the field of the other one: Tab comes to it, what is typed is taken: an equals sign, @, and the address
    let field = |r: &Rig| r.h.tree().nodes.iter().find(|n| matches!(n.role, Role::Number | Role::Field) && n.path.contains("/rotation/") && n.path.contains("/inspector/")).unwrap_or_else(|| panic!("{}", r.h.dump())).clone();
    let f = field(&r);
    r.h.ui.set_focus(f.id, true);
    r.settle();
    r.run("type =@\nkey cmd+v\nkey enter");
    r.settle();
    assert!(of(&r, "rotation").is_some_and(|t| t.contains("opacity")), "{:?}", of(&r, "rotation"));
    assert!(r.sh.s.app.engine.doc.undo());
    r.settle();
    assert_eq!(of(&r, "rotation"), None);
    // what names nothing is refused, and says so
    r.h.ui.set_focus(field(&r).id, true);
    r.settle();
    r.run("type =@clip:99999.opacity\nkey enter");
    r.settle();
    assert_eq!(of(&r, "rotation"), None);
    assert!(r.h.tree().nodes.iter().any(|n| n.path == "refused" && n.label.contains("clip:99999 is not there")), "{}", r.h.dump());
    r.run("key escape");
    r.settle();
    assert_eq!(of(&r, "rotation"), None);
}
/// (ui-accessibility) Nodes are connected without a pointer: a wire is chosen and removed, one end is pressed and then the other.
#[test]
fn nodes_are_connected_by_keys() {
    let mut r = Rig::new(Lang::En);
    r.page(Page::Color);
    r.none();
    let o = Obj::Clip(r.clip(0));
    r.sh.s.click(o, None);
    r.settle();
    let wires = |r: &Rig| {
        let q = r.sh.s.seq().unwrap();
        let c = &q.video[0].clips[0];
        let mut v: Vec<String> = c.grade.as_ref().map(|g| g.nodes.iter().map(|n| format!("{} {:?}", n.id, n.inputs)).chain([format!("output {:?}", g.output)]).collect()).unwrap_or_default();
        v.sort();
        v
    };
    let was = wires(&r);
    let find = |r: &Rig, f: &dyn Fn(&Node) -> bool| r.h.tree().nodes.iter().find(|n| n.path.contains("/nodes/graph/") && f(n)).cloned();
    // (what comes from the source is there by itself: the one into the output)
    let w = find(&r, &|n| n.path.contains("wire.") && n.label.ends_with("Output")).unwrap_or_else(|| panic!("{}", r.h.dump().lines().filter(|l| l.contains("nodes/graph")).collect::<Vec<_>>().join("\n")));
    r.h.ui.set_focus(w.id, true);
    r.settle();
    r.run("key backspace");
    r.settle();
    let less = wires(&r);
    assert_ne!(less, was, "{:?}", r.h.ui.said());
    // (the output reads the source then) from the last node to the output again
    let end = |r: &Rig, path: &str| r.h.tree().nodes.iter().find(|n| n.path == format!("color/nodes/graph/{path}")).cloned().unwrap_or_else(|| panic!("{path}"));
    let (out, inn) = (end(&r, "node.2.out0"), end(&r, "output.in0"));
    r.h.ui.set_focus(out.id, true);
    r.run("key space");
    r.settle();
    assert!(r.h.tree().find(&out.path).unwrap().flags.has(Flags::SELECTED), "it is seen which end was pressed: {:?} {:?}", r.focused().map(|n| n.path), r.h.ui.said());
    assert_eq!(wires(&r), less, "one end is no connection");
    r.h.ui.set_focus(inn.id, true);
    r.run("key enter");
    r.settle();
    assert_eq!(wires(&r), was);
    // a wire that is pressed is taken up: what is pressed next is its other end (here that of the node before)
    let w = find(&r, &|n| n.path.contains("wire.") && n.label.ends_with("Output")).unwrap_or_else(|| panic!("{}", r.h.dump().lines().filter(|l| l.contains("nodes/graph") || l.contains("sel")).collect::<Vec<_>>().join("\n")));
    r.h.ui.set_focus(w.id, true);
    r.run("key space");
    r.settle();
    assert!(r.h.tree().find(&out.path).unwrap().flags.has(Flags::SELECTED));
    // Esc gives it up, and nothing else
    let sel = r.sh.s.sel.to_vec();
    r.run("key escape");
    r.settle();
    assert!(!r.h.tree().find(&out.path).unwrap().flags.has(Flags::SELECTED));
    assert_eq!(r.sh.s.sel.to_vec(), sel);
    // gone elsewhere, nothing is begun
    r.h.ui.set_focus(out.id, true);
    r.run("key space");
    let other = r.h.tree().find("color/viewer/transport/play.toggle").unwrap().id;
    r.h.ui.set_focus(other, true);
    r.settle();
    assert!(!r.h.tree().find(&out.path).unwrap().flags.has(Flags::SELECTED));
    assert_eq!(wires(&r), was);
}
/// (ui-accessibility) Where nothing is open: the start panel is gone through by keys, and a project is opened with one.
#[test]
fn the_start_panel_by_keys() {
    let mut r = Rig::new(Lang::En);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/reach");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.canonicalize().unwrap().join(format!("film-{}.pounce", std::process::id()));
    r.call("project", serde_json::json!({"op": "save", "path": file}));
    r.h.ui.run("project.close");
    for _ in 0..200 {
        r.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if !r.sh.s.open {
            break;
        }
    }
    r.settle();
    assert!(!r.sh.s.open);
    let there: Vec<Node> = r.h.tree().nodes.iter().filter(|n| seen(n)).cloned().collect();
    let way = r.walk();
    let bad: Vec<String> = there.iter().filter(|x| !reached(&way, x)).map(|x| format!("{:?} {}", x.role, x.path)).collect();
    assert!(there.len() > 5 && way.len() > 5 && bad.is_empty(), "{bad:#?}");
    // the project that was open is opened by Return on it, and its menu by a key
    let row = there.iter().find(|n| n.path.contains("recent.") && n.value.contains("film-")).unwrap().clone();
    r.h.ui.set_focus(row.id, true);
    r.run("key ctrl+enter");
    r.settle();
    assert!(menu(&r).len() >= 3, "{:?}", menu(&r));
    r.run("key escape");
    r.h.ui.set_focus(row.id, true);
    r.run("key enter");
    for _ in 0..400 {
        r.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if r.sh.s.open {
            break;
        }
    }
    assert!(r.sh.s.open, "opened by a key");
    let _ = std::fs::remove_file(file);
}
