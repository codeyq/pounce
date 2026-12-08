//! How a person does by hand what a command does: one line for every operation of every command (`hands.tsv`), and what the interface itself knows of it at this moment: the menu
//! and the key of a command of the interface, the place of a control in the tree, the panel it is in. `tests/b_replay_places.rs` fails for an operation that has no line, and for a
//! line that says something which the interface does not have.
use crate::layout::PanelId;
use crate::menus;
use crate::session::Page;
use pn_ui::prelude::{Menu, Ui};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hand {
    /// A parameter: its control is where the address of what changed is.
    Value,
    /// A command of the interface.
    Cmd(&'static str),
    /// A control of a panel: the end of its path.
    At(Page, PanelId, &'static str),
    /// By hand in that panel: a drag, a menu of something there.
    In(Page, PanelId),
    /// It only looks.
    Reads,
    /// Only by command.
    Only(Why),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It is there for programs.
    Program,
    /// It works on files, services, devices or this Mac.
    Outside,
    /// The interface has no control of it.
    None,
}
impl Why {
    pub fn words(self) -> &'static str {
        ["replay.only_program", "replay.only_outside", "replay.only_none"][self as usize]
    }
}
impl Hand {
    /// A person does it by hand.
    pub fn by_hand(self) -> bool {
        !matches!(self, Hand::Reads | Hand::Only(_))
    }
}
/// The lines, as they stand.
pub const TABLE: &str = include_str!("hands.tsv");
/// One way of a line.
pub fn parse(s: &'static str) -> Option<Hand> {
    let mut w = s.split_whitespace();
    Some(match (w.next()?, w.next(), w.next(), w.next()) {
        ("value", None, ..) => Hand::Value,
        ("reads", None, ..) => Hand::Reads,
        ("cmd", Some(id), None, _) => Hand::Cmd(id),
        ("at", Some(p), Some(d), Some(path)) => Hand::At(Page::parse(p)?, PanelId::parse(d)?, path),
        ("in", Some(p), Some(d), None) => Hand::In(Page::parse(p)?, PanelId::parse(d)?),
        ("only", Some("program"), ..) => Hand::Only(Why::Program),
        ("only", Some("outside"), ..) => Hand::Only(Why::Outside),
        ("only", Some("none"), ..) => Hand::Only(Why::None),
        _ => return None,
    })
}
type Table = HashMap<(&'static str, &'static str), (Vec<Hand>, Option<&'static str>)>;
fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let line = |l: &'static str| {
            let mut c = l.split('\t');
            let (tool, op, ways) = (c.next()?, c.next()?, c.next()?);
            Some(((tool, op), (ways.split('|').filter_map(|w| parse(w.trim())).collect(), c.next())))
        };
        TABLE.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(line).collect()
    })
}
/// It only adds or sets something of one thing, and one undo takes it away. Whatever is not said to do so removes, moves or replaces.
pub fn adds(tool: &str, op: &str) -> bool {
    line(tool, op).is_some_and(|l| l.1 == Some("adds"))
}
fn line(tool: &str, op: &str) -> Option<&'static (Vec<Hand>, Option<&'static str>)> {
    // (a key of the table lives as long as the program; what is asked for need not)
    let t = table();
    t.iter().find(|(k, _)| k.0 == tool && k.1 == op).or_else(|| t.iter().find(|(k, _)| k.0 == tool && k.1.is_empty())).map(|(_, v)| v)
}
/// The ways of an operation, the best first. Empty: it has no line.
pub fn of(tool: &str, op: &str) -> &'static [Hand] {
    line(tool, op).map_or(&[], |l| l.0.as_slice())
}
/// What programs do it with that a command of the interface does: "tool op", the likeliest first.
pub fn tools_of(command: &str) -> Vec<String> {
    if command.is_empty() {
        return vec![];
    }
    let way = |h: &Hand| matches!(h, Hand::Cmd(id) if *id == command);
    let mut v: Vec<(usize, String)> = table().iter().filter_map(|((tool, op), l)| Some((l.0.iter().position(way)?, format!("{tool} {op}").trim_end().to_string()))).collect();
    v.sort();
    v.into_iter().map(|x| x.1).take(4).collect()
}
/// Where a command stands in the menu bar: the titles on the way to it.
pub fn menu_of(id: &str) -> Vec<String> {
    fn walk(m: &Menu, id: &str, way: &mut Vec<String>) -> bool {
        for i in &m.items {
            if i.cmd && i.id == id {
                return true;
            }
            if let Some(s) = &i.sub {
                way.push(i.text.clone());
                if walk(s, id, way) {
                    return true;
                }
                way.pop();
            }
        }
        false
    }
    for m in menus::bar(&[]) {
        let mut way = vec![m.title.clone()];
        if walk(&m, id, &mut way) {
            return way;
        }
    }
    vec![]
}
/// The key of a command, as it is set on this Mac.
pub fn key_of(ui: &Ui, id: &str) -> Option<pn_ui::prelude::Shortcut> {
    ui.cmds.shortcut(id)
}
