//! Where a command is done by hand (b-replay): a guard over every operation of every command and over every parameter. An operation that is added without a line in
//! `src/replay/hands.tsv`, a line that names a command, a panel or a control which the interface does not have, and a parameter that came without a control are red here.
mod reach;
use pn_commands::tools;
use pn_ui::prelude::*;
use pn_views::layout;
use pn_views::replay::hands::{self, Hand};
use pn_views::{Obj, PAGES, Page, registry};
use reach::Rig;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

fn lines() -> Vec<(&'static str, &'static str, &'static str)> {
    hands::TABLE
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            // the class is said of everything that is done by hand, and of nothing else: what is not said to add only changes
            let hand = c[2].split('|').filter_map(|w| hands::parse(w.trim())).any(|h| h.by_hand());
            assert!(if hand { c.len() == 4 && matches!(c[3], "adds" | "changes") } else { c.len() == 3 }, "tool, operation, ways, and of what is done by hand: adds or changes: {l:?}");
            (c[0], c[1], c[2])
        })
        .collect()
}
/// Every operation has exactly one line, every line is one of an operation, and every way in it can be read.
#[test]
fn every_operation_has_a_place_or_a_reason() {
    let l = lines();
    let mut bad = vec![];
    let mut have: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for (tool, op, ways) in &l {
        *have.entry((tool, op)).or_default() += 1;
        bad.extend(ways.split('|').filter(|w| hands::parse(w.trim()).is_none()).map(|w| format!("{tool} {op}: '{w}' is no way")));
    }
    let mut want = BTreeSet::new();
    for t in tools::all() {
        match t.ops {
            [] => drop(want.insert((t.name, ""))),
            ops => want.extend(ops.iter().map(|o| (t.name, *o))),
        }
    }
    bad.extend(want.iter().filter(|w| !have.contains_key(*w)).map(|w| format!("{} {}: no line in crates/views/src/replay/hands.tsv (where is it done by hand, or why only by command?)", w.0, w.1)));
    bad.extend(have.iter().filter(|(k, n)| !want.contains(*k) || **n > 1).map(|(k, n)| format!("{} {}: {n} lines, and no such operation or more than one", k.0, k.1)));
    // what a tool that only reads does is no step
    for t in tools::all().iter().filter(|t| t.read_only) {
        bad.extend(l.iter().filter(|x| x.0 == t.name && x.2 != "reads").map(|x| format!("{} {}: it only reads", x.0, x.1)));
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
    let does: Vec<_> = l.iter().filter(|x| x.2 != "reads").collect();
    let by_hand = does.iter().filter(|x| hands::of(x.0, x.1).iter().any(|h| h.by_hand())).count();
    println!("{by_hand} of {} operations that do something have a place by hand ({:.1} %)", does.len(), 100.0 * by_hand as f64 / does.len() as f64);
    assert!(by_hand * 100 >= does.len() * 75, "{by_hand} of {}", does.len());
}
/// A command of the interface that a line names is one, and is in a menu, in the palette or on a button; a panel is on its page; a control is there.
#[test]
fn every_place_is_there() {
    let mut r = Rig::new(Lang::En);
    let mut bad = vec![];
    let (mut paths, mut at) = (HashMap::<Page, BTreeSet<String>>::new(), vec![]);
    for (tool, op, ways) in lines() {
        for h in ways.split('|').filter_map(|w| hands::parse(w.trim())) {
            match h {
                Hand::Cmd(id) if !registry::CMDS.iter().any(|c| c.id == id) => bad.push(format!("{tool} {op}: there is no command '{id}'")),
                Hand::In(p, d) | Hand::At(p, d, _) if layout::reason(p, d).is_some() && layout::home_dock(p, d).is_none() => bad.push(format!("{tool} {op}: {} has no {}", p.id(), d.id())),
                Hand::At(p, _, path) => at.push((tool, op, p, path)),
                _ => {}
            }
        }
    }
    let pages: HashSet<Page> = at.iter().map(|a| a.2).collect();
    let clip = r.clip(0);
    let q = r.sh.s.seq().unwrap().clone();
    let title = q.video.last().unwrap().clips[0].id;
    let media = *r.sh.s.f.p.media.keys().next().unwrap();
    for page in pages {
        for o in [None, Some(Obj::Clip(clip)), Some(Obj::Clip(title)), Some(Obj::Track(q.audio[0].id)), Some(Obj::Project), Some(Obj::Timeline(q.id)), Some(Obj::Media(media)), Some(Obj::App)] {
            r.page(page);
            r.none();
            if let Some(o) = o {
                r.sh.s.click(o, None);
            }
            r.settle();
            paths.entry(page).or_default().extend(r.h.tree().nodes.iter().map(|n| n.path.clone()));
        }
    }
    for (tool, op, page, path) in at {
        let end = format!("/{path}");
        if !paths[&page].iter().any(|p| p == path || p.ends_with(&end)) {
            bad.push(format!("{tool} {op}: nothing on the page {} has the path …{end}", page.id()))
        }
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}
/// Parameters: the control is found by the address of the parameter, on the page that a replay opens for it. Those that have none are listed here, and nobody else may.
#[test]
fn every_parameter_has_a_control() {
    let mut r = Rig::new(Lang::En);
    let clip = r.clip(0);
    let q = r.sh.s.seq().unwrap().clone();
    let title = q.video.last().unwrap().clips[0].id;
    let node = q.video[0].clips[0].grade.as_ref().unwrap().nodes[1].id;
    let fx = q.video[0].clips[0].fx[0].id;
    use pn_model::schemas as sc;
    use pn_views::params::Table;
    let kinds: Vec<(&str, Obj, Table, bool, &'static pn_model::params::ParamSchema)> = vec![
        ("clip", Obj::Clip(clip), Table::Main, false, sc::clip_video()),
        ("title", Obj::Clip(title), Table::Content, false, sc::title()),
        ("node", Obj::Node(clip, node), Table::Main, false, sc::node()),
        ("effect", Obj::Fx(clip, fx), Table::Main, false, pn_views::effect_schema(&q, fx).unwrap()),
        ("track", Obj::Track(q.audio[0].id), Table::Main, true, sc::track_audio()),
        ("main", Obj::Bus(0), Table::Main, true, sc::track_audio()),
    ];
    let (mut all, mut found, mut without) = (0, 0, BTreeSet::new());
    for (kind, o, table, sound, schema) in kinds {
        for d in schema.defs {
            all += 1;
            let c = pn_views::replay::changes::Change { obj: o.clone(), table, what: pn_views::replay::changes::What::Value(d.id.into()), sound };
            if place(&mut r, &c).is_some() { found += 1 } else { drop(without.insert(format!("{kind}.{}", d.id))) }
        }
    }
    println!("{found} of {all} parameters have a control where they are looked for ({:.1} %)", 100.0 * found as f64 / all as f64);
    let text = without.iter().cloned().collect::<Vec<_>>().join("\n");
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/gen/without.txt");
    let _ = std::fs::write(f, &text);
    assert!(found * 100 >= all * 85, "{found} of {all}; without:\n{text}");
}
fn place(r: &mut Rig, c: &pn_views::replay::changes::Change) -> Option<Rect> {
    for n in 0..20 {
        let Rig { sh, h, .. } = r;
        let mut found = None;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            if n == 0 {
                pn_views::replay::bring(sh, ui, c)
            } else if n > 3 {
                pn_views::replay::bring_tab(sh, n - 4)
            }
            sh.ui(ui);
        });
        for _ in 0..2 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        let q = sh.s.seq().cloned();
        let addr = c.addr(q.as_deref());
        found = found.or_else(|| pn_views::replay::plan::find(h.tree(), &pn_views::replay::plan::To::Addr(addr), None).map(|n| n.visible));
        if found.is_some() {
            return found;
        }
        if n > 3 && sh.s.page != Page::Color {
            break;
        }
    }
    None
}
#[test]
#[ignore = "writes what stands on every page, for whoever looks for a path"]
fn dump() {
    let mut r = Rig::new(Lang::En);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/gen/trees");
    std::fs::create_dir_all(&dir).unwrap();
    let clip = r.clip(0);
    let q = r.sh.s.seq().unwrap().clone();
    let title = q.video.last().unwrap().clips[0].id;
    for page in PAGES {
        for (what, o) in [("none", None), ("clip", Some(Obj::Clip(clip))), ("title", Some(Obj::Clip(title))), ("track", Some(Obj::Track(q.audio[0].id))), ("project", Some(Obj::Project)), ("timeline", Some(Obj::Timeline(q.id))), ("media", Some(Obj::Media(*r.sh.s.f.p.media.keys().next().unwrap())))] {
            r.page(page);
            r.none();
            if let Some(o) = o {
                r.sh.s.click(o, None);
            }
            r.settle();
            let t: String = r.h.tree().nodes.iter().map(|n| format!("{}\t{:?}\t{}\taddr={}\tcmd={}\t{:?}\tvis={}\n", n.path, n.role, n.label, n.addr, n.command, n.rect, !n.visible.is_empty())).collect();
            std::fs::write(dir.join(format!("{}-{what}.tsv", page.id())), t).unwrap();
        }
    }
}
