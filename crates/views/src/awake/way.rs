//! What stands in the way of an edit that was refused, and the one action of its notice (G-85): what is off is switched on, what is locked is
//! unlocked. The edit itself is not made by it.
use super::Switch;
use crate::objects::Obj;
use crate::session::Session;
use pn_ui::i18n::{Entry, tr, trf};
use pn_ui::prelude::{Toast, ToastKind, Ui};
use pn_ui::widgets::switch_word;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("way.open", "Switch on", "打开"),
    ("way.unlock", "Unlock", "解锁"),
    ("way.unlocked", "Unlock · {n}", "解锁 · {n}"),
    ("way.opened", "Position lock off · {n}", "解除位置锁定 · {n}"),
    ("way.none", "Nothing is in the way", "没有挡住的"),
];
/// The command of the notice.
pub const CLEAR: &str = "way.clear";

/// Why an edit is refused, and what takes that away.
#[derive(Clone, Debug)]
pub struct Way {
    pub why: String,
    pub on: Option<Switch>,
}
impl Session {
    /// An edit of something that is off by what it is in: the reason, with its action.
    pub fn in_way(&mut self, ui: &mut Ui, w: Way) {
        self.say(ui, &w.why);
        let t = Toast::new(ToastKind::Warn, w.why);
        self.way = w.on.map(|mut x| {
            x.args["label"] = json!(switch_word(false, &x.name));
            x
        });
        let t = if self.way.is_some() { t.action(tr("way.open").text, CLEAR) } else { t };
        self.toast(ui, t);
    }
    /// A notice about a locked track gets its action.
    pub(crate) fn unlocks(&mut self, t: Toast, e: &str) -> Toast {
        let Some(x) = locked(self, e) else { return t };
        self.way = Some(x);
        t.action(tr("way.unlock").text, CLEAR)
    }
}
pub fn clear(s: &mut Session, ui: &mut Ui) {
    if let Some(x) = s.way.take() {
        s.run(ui, x.tool, x.args);
    }
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    // what was switched on or unlocked by hand, or is gone, is in nobody's way
    if s.way.as_ref().is_some_and(|x| !stands(s, x)) {
        s.way = None;
    }
    ui.cmds.enable(CLEAR, if s.way.is_some() { Ok(()) } else { Err(tr("way.none").text) });
}
fn stands(s: &Session, x: &Switch) -> bool {
    match x.args["target"].as_str().or(x.args["track"].as_str()).and_then(|a| s.object_at(a)).map(|o| s.settle(o)) {
        Some(Obj::Clip(i)) => s.clip_ref(i).is_some_and(|c| !c.enabled),
        Some(Obj::Node(k, n)) => s.node(k, n).is_some_and(|n| !n.enabled),
        Some(Obj::Track(i)) => s.seq().is_some_and(|q| q.track(i).is_some_and(|t| q.fixed(t))),
        Some(Obj::Timeline(i)) => s.f.p.seq(i).is_some_and(|q| q.position_lock),
        _ => false,
    }
}
/// The track an error calls locked.
fn locked(s: &Session, e: &str) -> Option<Switch> {
    let q = s.seq()?;
    // clips that stay where they are: of the track, or of all of them
    if e.contains("locked in place") {
        let here = |label: &str| [format!("track {label} are locked in place"), format!("on {label}, whose clips are locked in place"), format!("{label} is locked in place")].iter().any(|x| e.contains(x));
        if let Some(t) = q.tracks().find(|t| t.position_lock && here(&q.track_label(t.id))) {
            let name = q.track_label(t.id);
            return Some(Switch { tool: "track", args: json!({"op": "set", "track": format!("track:{name}"), "values": {"position_lock": false}, "label": trf("way.opened", &[("n", &name)])}), name });
        }
        return q.position_lock.then(|| Switch { tool: "param_set", args: json!({"target": format!("timeline:{}", q.id), "values": {"position_lock": false}, "label": trf("way.opened", &[("n", &q.name)])}), name: q.name.clone() });
    }
    let named = |label: &str| {
        let said = [format!("track {label} is locked"), format!("{label}, which is locked"), format!("{label} is locked, and ")];
        said.iter().any(|x| e.contains(x))
    };
    let of_clip = || e.split_once("the track of clip:")?.1.split(' ').next()?.parse().ok().and_then(|c| q.find(c)).map(|f| f.0.id);
    let clip = of_clip();
    let t = q.tracks().filter(|t| t.locked).find(|t| named(&q.track_label(t.id)) || clip == Some(t.id))?;
    let name = q.track_label(t.id);
    let label = trf("way.unlocked", &[("n", &name)]);
    Some(Switch { tool: "track", args: json!({"op": "set", "track": format!("track:{name}"), "values": {"locked": false}, "label": label}), name })
}
