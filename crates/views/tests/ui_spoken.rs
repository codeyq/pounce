//! What somebody who listens is told (ui-accessibility; 8.5): the elements that the shell hands to the system, on every page and in both languages. (The system's
//! own side, `shell/ax.rs`, needs a window.)
mod reach;
use pn_ui::core::WindowId;
use pn_ui::core::speak::{self, Element, Kind, Value};
use pn_ui::prelude::*;
use pn_views::{Obj, PAGES, Page};
use reach::Rig;
use std::collections::{BTreeMap, BTreeSet};

fn told(r: &Rig) -> Vec<Element> {
    speak::elements(r.h.tree(), WindowId::MAIN)
}
fn above<'a>(v: &'a [Element], e: &'a Element) -> Vec<&'a Element> {
    let mut out = vec![];
    let mut at = e.parent;
    while let Some(p) = at {
        out.push(&v[p]);
        assert!(out.len() < 64, "{} lies in itself", e.path);
        at = v[p].parent;
    }
    out
}
fn subjects(r: &Rig) -> Vec<(&'static str, Option<Obj>)> {
    let q = r.sh.s.seq().unwrap();
    vec![("nothing", None), ("a clip", Some(Obj::Clip(r.clip(0)))), ("a title", q.video.last().unwrap().clips.first().map(|c| Obj::Clip(c.id))), ("a sound track", Some(Obj::Track(q.audio[0].id))), ("the application", Some(Obj::App))]
}
/// Every control has a kind that is known, a name, and what can be done with it; what is on or off says so; a slider says its value and is stepped; objects say
/// whether they are chosen; everything lies in its panel, or in one of the two bars.
#[test]
fn every_control_is_told_as_what_it_is() {
    let mut bad = BTreeSet::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(lang);
        for page in PAGES {
            r.page(page);
            for (what, o) in subjects(&r) {
                r.none();
                if let Some(o) = o {
                    r.sh.s.click(o, None);
                    r.settle();
                }
                let v = told(&r);
                // nothing that acts is left out
                let there: BTreeSet<&str> = v.iter().map(|e| e.path.as_str()).collect();
                use Role::*;
                for n in r.h.tree().nodes.iter().filter(|n| n.visible.w > 0.0 && n.visible.h > 0.0) {
                    let acts = matches!(n.role, Button | Toggle | Checkbox | Radio | Switch | Slider | Knob | Fader | Field | TextArea | Number | Timecode | Dropdown | MenuItem | Tab | Row | TreeItem | GridItem | Splitter | Color | Wheel | Link | Key | Node | Header | Ruler);
                    if acts && !there.contains(n.path.as_str()) {
                        bad.insert(format!("{} {:?} is not told ({what})", n.path, n.role));
                    }
                }
                for e in &v {
                    *kinds.entry(format!("{:?}", e.kind)).or_default() += 1;
                    let holds = matches!(e.kind, Kind::Group | Kind::List | Kind::Dialog | Kind::Menu | Kind::Area);
                    if e.name.is_empty() && e.kind != Kind::Field && !(holds && e.kind == Kind::Group) && e.kind != Kind::Text && e.kind != Kind::Image {
                        bad.insert(format!("{} {:?} has no name ({what})", e.path, e.kind));
                    }
                    let way = above(&v, e);
                    let top = way.last().map_or(e, |x| x);
                    // (edges and rulers stand between the panels)
                    let placed = top.kind == Kind::Group && !top.name.is_empty() || matches!(top.kind, Kind::Dialog | Kind::Menu | Kind::List);
                    if !placed && !matches!(e.kind, Kind::Splitter | Kind::Text | Kind::Image | Kind::Ruler) {
                        bad.insert(format!("{} {:?} lies in no panel: in {:?} ({what})", e.path, e.kind, top.path));
                    }
                    match e.kind {
                        Kind::Check | Kind::Radio | Kind::Tab if !matches!(e.value, Value::State(_)) => drop(bad.insert(format!("{} does not say whether it is on", e.path))),
                        Kind::Slider if !matches!(&e.value, Value::Text(t) if !t.is_empty()) => drop(bad.insert(format!("{} says no value", e.path))),
                        Kind::Slider | Kind::Splitter if e.enabled && !e.acts.step => drop(bad.insert(format!("{} cannot be stepped", e.path))),
                        Kind::Row | Kind::Item | Kind::Handle if e.selected.is_none() => drop(bad.insert(format!("{} does not say whether it is chosen", e.path))),
                        Kind::Button | Kind::PopUp | Kind::Link if e.enabled && !e.acts.press => drop(bad.insert(format!("{} cannot be pressed", e.path))),
                        _ => {}
                    }
                    if !e.enabled && e.help.is_empty() && !matches!(e.kind, Kind::Row | Kind::Item | Kind::Text | Kind::Group | Kind::Image) {
                        bad.insert(format!("{} {:?} cannot be used and does not say why ({what})", e.path, e.kind));
                    }
                }
            }
        }
    }
    for k in ["Group", "List", "Button", "Check", "Radio", "Tab", "Slider", "Field", "PopUp", "Row", "Item", "Handle", "Splitter", "Ruler", "Area", "Link"] {
        assert!(kinds.contains_key(k), "{k}: {kinds:?}");
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.into_iter().take(80).collect::<Vec<_>>().join("\n"));
}
/// A clip says its track, where it begins and ends, and its states, in the language of the interface.
#[test]
fn values_are_in_the_language() {
    let mut said: Vec<BTreeMap<String, Value>> = vec![];
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(lang);
        let c = r.clip(0);
        r.call("edit", serde_json::json!({"op": "disable", "clips": [format!("clip:{c}")]}));
        let mut all = BTreeMap::new();
        for page in PAGES {
            r.page(page);
            for (_, o) in subjects(&r) {
                r.none();
                if let Some(o) = o {
                    r.sh.s.click(o, None);
                    r.settle();
                }
                all.extend(told(&r).into_iter().map(|e| (e.path, e.value)));
            }
        }
        r.page(Page::Edit);
        r.none();
        let v = told(&r);
        let e = v.iter().find(|e| e.path == format!("edit/timeline/tracks/clip.{c}")).unwrap();
        let want = if lang == Lang::En { "V1 00:00:00:00 – 00:00:02:00, disabled" } else { "V1 00:00:00:00 – 00:00:02:00, 已停用" };
        assert!(matches!(&e.value, Value::Text(t) if t == want), "{:?}", e.value);
        // it lies in the list of the timeline, in its panel
        let way: Vec<&str> = above(&v, e).iter().map(|x| x.path.as_str()).collect();
        assert_eq!(way.first(), Some(&"edit/timeline/list"), "{way:?}");
        said.push(all);
    }
    // a program's word is in both languages: what is the same and is a word of English is a name that somebody gave, a unit or a format
    let word = |x: &str| x.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase()));
    let text = |v: &Value| if let Value::Text(t) = v { t.clone() } else { String::new() };
    let bad: Vec<String> = said[0].iter().filter_map(|(p, v)| (text(v) == text(said[1].get(p)?) && word(&text(v)) && !p.contains("locations/") && !p.contains("/files/")).then(|| format!("{p}: {}", text(v)))).collect();
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}
/// What an assistive technology does is what a hand or a key does: a step of a slider is `[` or `]` on it, whatever else is chosen; a message is told when it comes.
#[test]
fn it_acts_like_keys() {
    let mut r = Rig::new(Lang::En);
    // (nobody has asked for full keyboard access)
    r.h.ui.opts.full_keyboard = Some(false);
    r.page(Page::Audio);
    r.none();
    let v = told(&r);
    let fader = v.iter().find(|e| e.kind == Kind::Slider && e.path.contains("/mixer/") && e.enabled).unwrap().clone();
    let value = |r: &Rig| told(r).into_iter().find(|e| e.path == fader.path).unwrap().value;
    let was = value(&r);
    r.h.ui.step_value(fader.id, true);
    r.settle();
    let up = value(&r);
    assert_ne!(up, was);
    r.h.ui.step_value(fader.id, false);
    r.settle();
    assert_eq!(value(&r), was);
    // an edge too
    let edge = told(&r).into_iter().find(|e| e.kind == Kind::Splitter && e.path.contains("audio.rows")).unwrap();
    r.h.ui.step_value(edge.id, true);
    r.settle();
    assert_ne!(told(&r).into_iter().find(|e| e.path == edge.path).unwrap().rect, edge.rect);
    // a message
    r.none();
    let old = speak::messages(r.h.tree());
    let Rig { sh, h, .. } = &mut r;
    let mut first = true;
    h.step(0.02, &mut |ui: &mut Ui| {
        if std::mem::take(&mut first) {
            sh.s.toast(ui, Toast::new(ToastKind::Info, "The film was saved"));
        }
        sh.ui(ui)
    });
    r.settle();
    assert_eq!(speak::announced(&old, r.h.tree()), ["The film was saved"]);
    let now = speak::messages(r.h.tree());
    assert!(speak::announced(&now, r.h.tree()).is_empty(), "once");
}
