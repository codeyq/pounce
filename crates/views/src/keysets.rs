//! Sets of keys after those that people bring from other editors (ui-keymap-editor). A set says the keys of some commands; every other command keeps its
//! own, but for a key that one of the set has: one key is one command (G-14).
use crate::keyboard::key_text;
use crate::registry;
use pn_ui::i18n::Entry;
use pn_ui::prelude::Shortcut;
use std::collections::BTreeMap;

/// Command id, its keys. Keys that stand for a tool of those editors have no command here and are left out.
pub type Set = &'static [(&'static str, &'static str)];
/// Of the settings: (id, English, 中文); the first is how Pounce comes, the last one what the person made of it.
pub const CHOICES: &[Entry] = &[
    ("pounce", "Pounce", "Pounce"),
    ("premiere", "Like Premiere Pro", "Premiere Pro 风格"),
    ("finalcut", "Like Final Cut Pro", "Final Cut Pro 风格"),
    ("resolve", "Like DaVinci Resolve", "DaVinci Resolve 风格"),
    ("own", "One's own", "自定义"),
];
const OWN: usize = CHOICES.len() - 1;
const PREMIERE: Set = &[
    ("cut.split", "cmd+k"),
    ("cut.splitAll", "shift+cmd+k"),
    ("app.palette", "cmd+p"),
    ("range.remove", ";"),
    ("range.removeClose", "'"),
    ("transition.add", "cmd+d"),
    // (⌥⌘D, which macOS keeps for Show or hide the Dock, never comes to the window: Duplicate has no key of this set)
    ("clip.link", "cmd+l"),
    ("play.loop", "ctrl+cmd+l"),
    ("toggle.snap", "s"),
    ("object.enable", "shift+cmd+e"),
    ("frame.save", "shift+e"),
    ("view.zoomIn", "="),
    ("view.zoomOut", "minus"),
    ("view.fit", "\\"),
    ("place.replace", "f11"),
    ("track.forward", "a"),
    ("track.backward", "shift+a"),
    ("clip.freeze", "shift+k"),
    ("selection.nearestClip", "d"),
    ("go.reveal", "shift+r"),
    ("marker.next", "shift+m"),
    ("marker.prev", "shift+cmd+m"),
];
const FINALCUT: Set = &[
    ("cut.split", "cmd+b"),
    ("cut.splitAll", "shift+cmd+b"),
    ("place.insert", "w"),
    ("place.append", "e"),
    ("place.onTop", "q"),
    ("place.overwrite", "d"),
    ("place.replace", "shift+r"),
    ("trim.head", "alt+["),
    ("trim.tail", "alt+]"),
    ("trim.extend", "shift+x"),
    ("toggle.skim", "s"),
    ("object.solo", "alt+s"),
    ("object.enable", "v"),
    ("object.remove", "shift+backspace"),
    ("object.removeClose", "backspace"),
    ("object.pasteOnto", "shift+cmd+v"),
    ("object.pasteInsert", "alt+cmd+v"),
    ("clip.compound", "alt+g"),
    ("clip.decompose", "shift+cmd+g"),
    ("view.fit", "shift+z"),
    ("play.inOut", "/"),
    ("play.around", "shift+/"),
    ("marker.next", "ctrl+'"),
    ("marker.prev", "ctrl+;"),
    ("selection.nearestClip", "c"),
    ("range.pick", "r"),
];
const RESOLVE: Set = &[
    ("cut.split", "cmd+b, cmd+\\"),
    ("cut.join", "alt+\\"),
    ("place.insert", "f9"),
    ("place.overwrite", "f10"),
    ("place.replace", "f11"),
    ("place.onTop", "f12"),
    ("place.fit", "shift+f11"),
    ("place.append", "shift+f12"),
    ("trim.head", "shift+["),
    ("trim.tail", "shift+]"),
    ("object.nudgeBack", ","),
    ("object.nudgeForward", "."),
    ("object.nudgeBackStepped", "shift+,"),
    ("object.nudgeForwardStepped", "shift+."),
    ("toggle.linked", "shift+cmd+l"),
    ("clip.speed", "r"),
    ("clip.freeze", "shift+r"),
    ("play.inOut", "alt+/"),
    ("marker.next", "shift+down"),
    ("marker.prev", "shift+up"),
    ("selection.nearestEdit", "v"),
    ("selection.nearestClip", "shift+v"),
    ("view.fit", "shift+z"),
    ("viewer.bypass", "shift+d"),
    ("node.add", "alt+s"),
    ("version.new", "cmd+y"),
    ("still.grab", "alt+cmd+g"),
    ("grade.fromPrev", "shift+="),
    ("grade.fromPrev2", "shift+minus"),
    ("page.media", "shift+2"),
    ("page.cut", "shift+3"),
    ("page.edit", "shift+4"),
    ("page.compose", "shift+5"),
    ("page.color", "shift+6"),
    ("page.audio", "shift+7"),
    ("page.deliver", "shift+8"),
];
const SETS: [Set; OWN] = [&[], PREMIERE, FINALCUT, RESOLVE];

/// The keys that a command comes with.
pub fn delivered(id: &str) -> Vec<String> {
    let d = registry::CMDS.iter().find(|d| d.id == id);
    d.map_or(vec![], |d| d.keys.split(", ").filter(|x| !x.is_empty()).filter_map(Shortcut::parse).map(|s| key_text(&s)).collect())
}
/// What equals the delivered keys is not worth keeping.
pub fn trimmed(mut m: BTreeMap<String, Vec<String>>) -> BTreeMap<String, Vec<String>> {
    m.retain(|id, k| delivered(id) != *k);
    m
}
/// Gives the keys of `m` to its commands: whoever else has one of them loses it. The commands that lost one, and the keys of all.
pub fn settled(m: &BTreeMap<String, Vec<String>>) -> (Vec<&'static str>, BTreeMap<String, Vec<String>>) {
    let taken: Vec<&String> = m.values().flatten().collect();
    let (mut lost, mut all) = (vec![], m.clone());
    for d in registry::CMDS.iter().filter(|d| !m.contains_key(d.id)) {
        let has = delivered(d.id);
        let left: Vec<String> = has.iter().filter(|k| !taken.contains(k)).cloned().collect();
        if left.len() != has.len() {
            lost.push(d.id);
            all.insert(d.id.into(), left);
        }
    }
    (lost, trimmed(all))
}
/// Two commands of `m` with one key.
pub fn twice(m: &BTreeMap<String, Vec<String>>) -> Option<(&String, &String, &String)> {
    let mut by: BTreeMap<&String, &String> = BTreeMap::new();
    m.iter().flat_map(|(id, k)| k.iter().map(move |k| (k, id))).find_map(|(k, id)| match by.insert(k, id) {
        Some(o) if o != id => Some((k, o, id)),
        _ => None,
    })
}
/// The keys of a set, as the settings keep them.
pub fn keys(n: usize) -> BTreeMap<String, Vec<String>> {
    let m = SETS[n.min(OWN - 1)].iter().map(|(id, k)| (id.to_string(), k.split(", ").filter_map(Shortcut::parse).map(|s| key_text(&s)).collect()));
    settled(&m.collect()).1
}
/// Which set these are (an index into `CHOICES`).
pub fn of(m: &BTreeMap<String, Vec<String>>) -> usize {
    if m.is_empty() { 0 } else { (1..OWN).find(|n| keys(*n) == *m).unwrap_or(OWN) }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Every set has the keys that it says, each for one command, and takes none that the system keeps for itself.
    #[test]
    fn a_set_has_no_key_twice() {
        for (n, set) in SETS.iter().enumerate() {
            let m = keys(n);
            assert!(twice(&m).is_none(), "{}: {:?}", CHOICES[n].0, twice(&m));
            let never: Vec<&String> = m.values().flatten().filter(|k| Shortcut::parse(k).is_some_and(|s| crate::keyboard::reserved(&s))).collect();
            assert!(never.is_empty(), "{}: keys that never come to the window: {never:?}", CHOICES[n].0);
            for (id, k) in set.iter() {
                assert!(registry::CMDS.iter().any(|d| d.id == *id), "{id}");
                let want: Vec<String> = k.split(", ").map(|k| key_text(&Shortcut::parse(k).unwrap_or_else(|| panic!("{id}: {k}")))).collect();
                assert_eq!(m.get(*id).cloned().unwrap_or_else(|| delivered(id)), want, "{} {id}", CHOICES[n].0);
            }
            assert_eq!(of(&m), n);
        }
        assert_eq!(of(&BTreeMap::from([("cut.split".to_string(), vec!["f5".to_string()])])), OWN);
    }
}
