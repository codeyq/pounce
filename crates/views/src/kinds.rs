//! Commands of the registry by the kind of object they act on (G-24): every context menu holds exactly these besides the verbs, and the commands
//! that were used last on such an object stand in one submenu of it. What a command acts on is said once, in the column "Acts on" of the
//! specification (7.2).
use crate::browser::catalog::smart;
use crate::objects::{Kind, Obj};
use crate::registry::CMDS;
use crate::session::Session;
use crate::verbs::media;
use pn_model::{ClipKind, TrackKind};
use pn_ui::prelude::*;
use serde_json::{Value, json};

/// What the words of "Acts on" mean, as far as they name a kind that has a menu; the others act on time, on panels, on the window.
const WORDS: &[(&str, &[Kind])] = &[
    ("target", &[Kind::Clip]),
    ("clip", &[Kind::Clip]),
    ("clips", &[Kind::Clip]),
    ("selected photos", &[Kind::Clip]),
    ("clips, edit points", &[Kind::Clip, Kind::Cut]),
    ("clips, media items", &[Kind::Clip, Kind::Media]),
    ("clips on audio tracks", &[Kind::Clip]),
    ("clips; main strip: to the loudness target", &[Kind::Clip, Kind::Bus]),
    ("clips, track; nothing selected: clip under the playhead", &[Kind::Clip]),
    ("compound clip", &[Kind::Clip]),
    ("subtitles", &[Kind::Clip]),
    ("one subtitle", &[Kind::Clip]),
    ("titles", &[Kind::Clip]),
    ("multicam clips", &[Kind::Clip]),
    ("target multicam clip", &[Kind::Clip]),
    ("target clips under the playhead", &[Kind::Clip]),
    ("target clip, by the source", &[Kind::Clip]),
    ("media items", &[Kind::Media]),
    ("media items, jobs", &[Kind::Media, Kind::Job]),
    ("media items, clips", &[Kind::Media, Kind::Clip]),
    ("media item, timeline", &[Kind::Media, Kind::Timeline]),
    ("media items, else the open bin", &[Kind::Media, Kind::Bin]),
    ("pictures and sound files", &[Kind::Media]),
    ("selected media, else all", &[Kind::Media]),
    ("selected media, clip under the playhead", &[Kind::Media]),
    ("bin", &[Kind::Bin]),
    ("bin, location", &[Kind::Bin, Kind::File]),
    ("pool", &[Kind::Bin]),
    ("files", &[Kind::File]),
    ("looks", &[Kind::Lut]),
    ("LUT", &[Kind::Lut]),
    ("stills", &[Kind::Still]),
    ("markers", &[Kind::Marker]),
    ("project", &[Kind::Project]),
    ("timeline", &[Kind::Timeline]),
    ("open timeline", &[Kind::Timeline]),
    ("track", &[Kind::Track]),
    ("plug-in", &[Kind::Fx]),
    ("keyframes", &[Kind::Key]),
    ("keyframes of a position", &[Kind::Key]),
    ("keyframes of a vector", &[Kind::Key]),
    ("chosen gap", &[Kind::Gap]),
    ("chosen gap, else at the playhead", &[Kind::Gap]),
    ("chosen gaps; gap before each selected clip; nothing selected: gap at the playhead on the target tracks", &[Kind::Gap, Kind::Clip]),
    ("selected edit point, else the nearest on the target tracks", &[Kind::Cut, Kind::Clip]),
    ("selected edit points, else the nearest on the target tracks", &[Kind::Cut, Kind::Transition]),
    ("selected edit points", &[Kind::Cut]),
    ("selected transition", &[Kind::Transition]),
    ("selected transitions, else the one on the nearest edit", &[Kind::Transition]),
    ("transitions with missing media", &[Kind::Transition]),
    ("between the selected clips, else of the timeline", &[Kind::Transition]),
    ("subject node", &[Kind::Node]),
    ("after the subject node", &[Kind::Node]),
    ("before the subject node", &[Kind::Node]),
    ("beside the subject node", &[Kind::Node]),
    ("node graph", &[Kind::Node]),
    ("subject window", &[Kind::Window]),
    ("subject effect", &[Kind::Fx]),
    ("subject parameter", &[Kind::Param]),
    ("selected jobs", &[Kind::Job]),
    ("selected job", &[Kind::Job]),
    ("selected jobs, else what is rendered", &[Kind::Job]),
    ("selected jobs, else what is paused", &[Kind::Job]),
    ("mixer", &[Kind::Bus]),
];
/// Commands of what an object stands in or beside, which its menu holds as well.
const BESIDE: &[(Kind, &[&str])] = &[
    (Kind::Clip, &["cut.split", "still.grab", "object.note"]),
    (Kind::Cut, &["trim.head", "trim.tail"]),
    (Kind::Transition, &["transition.replaceAll", "transition.addAll"]),
    (Kind::Gap, &["gap.closeAll", "gap.insert"]),
    (Kind::Marker, &["marker.next", "marker.prev", "object.note"]),
    (Kind::Track, &["track.add"]),
    (Kind::Timeline, &["timeline.new", "mark.in", "mark.out", "mark.extent", "mark.clear", "marker.add", "marker.next", "marker.prev"]),
    (Kind::Node, &["grade.saveLut"]),
    (
        Kind::Media,
        &[
            "place.insert", "place.overwrite", "place.append", "place.onTop", "place.insertPicture", "place.overwritePicture", "place.appendPicture", "place.onTopPicture", "place.insertSound", "place.overwriteSound",
            "place.appendSound", "place.onTopSound",
        ],
    ),
    (Kind::Still, &["grade.match"]),
    (Kind::Lut, &["media.show"]),
    (Kind::File, &["media.import", "media.show"]),
    (Kind::Param, &["keyframe.prev", "keyframe.next", "param.expression"]),
    // the menu of the mark in the top bar
    (Kind::App, &["project.new", "project.open", "project.save", "project.saveCopy", "project.versions", "project.archive", "project.along", "project.close", "app.settings", "app.help", "app.about"]),
];
/// Commands that have a key or a gesture and say nothing as an entry of a menu.
fn keyed(d: &CmdDef) -> bool {
    // families with a number, quasimodes, the way through the parameters, the verbs (they stand on top)
    d.kind == CmdKind::Hold || d.id.ends_with(|c: char| c.is_ascii_digit()) && !["crop.", "audio.field"].iter().any(|f| d.id.starts_with(f)) || d.id.starts_with("param.") || d.id.starts_with("object.")
}
fn acts_on(d: &CmdDef, k: Kind) -> bool {
    WORDS.iter().any(|w| w.0 == d.acts && w.1.contains(&k))
}
/// The registry's commands for a kind, in the order of the registry.
pub fn of(k: Kind) -> Vec<&'static str> {
    let own = CMDS.iter().filter(|d| acts_on(d, k) && !keyed(d)).map(|d| d.id);
    let beside = BESIDE.iter().filter(|b| b.0 == k).flat_map(|b| b.1.iter().copied());
    own.chain(beside).collect()
}
/// The commands for this object: without those that this one of its kind never has.
pub fn offered(s: &Session, o: &Obj) -> Vec<&'static str> {
    let mut v = of(o.kind());
    let p = &s.f.p;
    match o {
        Obj::Clip(i) if s.photo_of(*i).is_some() => return crate::photo_menu::OF.to_vec(),
        Obj::Clip(i) => {
            let c = s.clip_ref(*i);
            let on = s.track_of(*i).map(|t| t.0.kind);
            let sound = on == Some(TrackKind::Audio);
            let multi = c.is_some_and(|c| c.kind == ClipKind::Multicam);
            let group = c.is_some_and(|c| c.kind == ClipKind::Compound);
            let words = on == Some(TrackKind::Subtitle);
            v.retain(|id| match id.split('.').next().unwrap_or("") {
                "subtitle" => words,
                "trim" | "gap" | "flag" | "object" => true,
                _ if words => matches!(*id, "cut.split" | "cut.join" | "clip.swap" | "clip.swapPrevious"),
                "multicam" => multi,
                "pan" | "crop" | "ramp" | "version" | "grade" | "still" | "fx" | "deliverable" if sound => false,
                "sound" | "audio" => sound,
                // (of an album alone)
                "photo" => false,
                "title" => !sound && c.is_some_and(|c| matches!(c.kind, ClipKind::Title | ClipKind::Comp | ClipKind::Generator)),
                "template" => !sound && c.is_some_and(|c| matches!(c.kind, ClipKind::Title | ClipKind::Comp)),
                _ => match *id {
                    "clip.decompose" => group,
                    // (where the timeline has both eyes, as the commands of a multicam clip where it is one)
                    "clip.alignEyes" => !sound && s.seq().is_some_and(|q| q.stereo),
                    "clip.depth" => !sound && c.is_some_and(|c| crate::verbs::story::still(s, c)),
                    "clip.flight" => !sound && c.is_some_and(|c| crate::verbs::story::flew(s, c)),
                    "clip.stabilize" | "clip.stabilizeRecorded" | "clip.stabilizeFilm" | "clip.unstabilize" | "clip.splitLayers" | "clip.flipH" | "clip.flipV" | "clip.privacy" | "clip.cutOut" | "clip.sticker" | "clip.textBehind" | "clip.dolly" | "clip.screen" | "beat.ramp" | "beat.pulse" | "beat.shake" | "clip.introduce" | "clip.reframe" | "clip.closeUp" | "lens.straighten" | "lens.profile" | "lens.save" | "mask.ellipse" | "mask.rectangle" | "mask.pen" | "cut.scenes" | "cut.scenesHeld" | "pipeline.show" => !sound,
                    _ => true,
                },
            });
        }
        Obj::Media(i) => {
            let video = p.media.get(i).is_some_and(|m| m.info.has_video());
            let picture = ["media.scenes", "media.sceneSubclips", "media.sceneTimeline", "media.quality", "media.bestFrames", "media.look", "media.album", "media.transcode", "media.proxies", "media.proxyAttach", "media.proxyRemove"];
            let sound = p.media.get(i).is_some_and(|m| m.info.has_audio());
            v.retain(|id| (video || !picture.contains(id)) && (sound || !matches!(*id, "media.renewSound" | "media.openObjects" | "media.listen" | "media.ltc" | "media.takes")));
            // (picture or sound alone: of what has both)
            v.retain(|id| video && sound || !crate::verbs::cut::PICTURE.contains(id) && !crate::verbs::cut::SOUND.contains(id));
        }
        Obj::Bin(i) => {
            if p.bins.iter().any(|b| b.id == *i && b.trash) {
                v.clear()
            } else if smart::is(*i) {
                v.retain(|id| !matches!(*id, "media.autoBins" | "bin.save"))
            }
        }
        // what is done to the open one cannot be done to another
        Obj::Timeline(i) if media::trashed(p, o) || s.seq().is_none_or(|q| q.id != *i) => v.clear(),
        Obj::Track(i) => {
            let audio = s.seq().and_then(|q| q.track(*i)).is_some_and(|t| t.kind == TrackKind::Audio);
            v.retain(|id| audio || *id != "audio.arm")
        }
        Obj::CompNode(..) => v.clear(),
        Obj::Job(0) => v.retain(|id| *id == "job.check"),
        Obj::Bus(i) if *i != 0 => v.retain(|id| *id != "audio.normalize"),
        Obj::Fx(_, f) => {
            let unit = s.seq().and_then(|q| crate::objects::find_fx(q, *f)).is_some_and(|e| pn_model::plugins::hosted(&e.kind));
            v.retain(|id| unit && *id == "audio.unitWindow")
        }
        Obj::Send(_) | Obj::Group(_) => v.clear(),
        _ => {}
    }
    v
}
// ------------------------------------------------------------------ used last
const MOST: usize = 5;
fn key(k: Kind) -> String {
    format!("menu/recent/{}", k.names().0)
}
/// What was used last on objects like this one, newest first.
pub fn recent(ui: &Ui, s: &Session, o: &Obj) -> Vec<&'static str> {
    let all = offered(s, o);
    ui.persist.get(&key(o.kind())).unwrap_or("").split(',').filter_map(|x| all.iter().copied().find(|id| *id == x)).take(MOST).collect()
}
/// Commands that ran since the last look are remembered for the kinds they acted on.
pub fn frame(s: &Session, ui: &mut Ui) {
    let used = ui.take_used();
    if used.is_empty() {
        return;
    }
    let mut kinds: Vec<Kind> = s.path().iter().map(Obj::kind).collect();
    kinds.extend(s.sel.iter().map(Obj::kind).take(1));
    kinds.dedup();
    for id in used {
        for k in &kinds {
            if of(*k).contains(&id.as_str()) {
                let key = key(*k);
                let old = ui.persist.get(&key).unwrap_or("").to_string();
                let mut v: Vec<&str> = vec![&id];
                v.extend(old.split(',').filter(|x| !x.is_empty() && *x != id));
                // (more than is shown: some are not for every object of the kind)
                v.truncate(4 * MOST);
                let v = v.join(",");
                ui.persist.set(&key, v)
            }
        }
    }
}
/// The submenu of what was used last, at the end of the commands of the kind.
pub fn with_recent(ui: &Ui, s: &Session, o: &Obj, m: Menu) -> Menu {
    let v = recent(ui, s, o);
    if v.is_empty() { m } else { m.sep().sub(format!("{}##recent", tr("menu.recent_commands").text), Menu::new().cmds(&v)) }
}
/// Reasons that say the kind never has a verb: such a verb is left out of its menu (G-24).
const NEVER: [&str; 5] = ["reason.not_for", "reason.files_stay", "reason.own_bin", "reason.delivered", "mixer.one_main"];
pub fn never(why: &str) -> bool {
    NEVER.iter().any(|k| why.starts_with(tr(k).text))
}
/// The menu of an object: title line, the verbs it has, commands, what was used last, why, address, palette.
pub fn menu(ui: &Ui, s: &Session, o: &Obj, name: &str, addr: &str, avail: &dyn Fn(&str) -> Result<(), String>, own: Menu) -> Menu {
    let photo = matches!(o, Obj::Clip(i) if s.photo_of(*i).is_some());
    // (on the Photo page nothing is closed by what goes: photos and looks have no time)
    let of_photos = photo || s.page == crate::session::Page::Photo;
    // (and the keys of a look are those of the photo: it goes and gets a name, and has nothing else of its own)
    let look = of_photos && matches!(o, Obj::Lut(_) | Obj::Still(_));
    let avail = |v: &str| if of_photos && v == "object.removeClose" || look && !matches!(v, "object.remove" | "object.edit") { Err(String::new()) } else { avail(v).map_err(|why| if never(&why) { String::new() } else { why }) };
    // (an address is for agents; what a photo is called is its name, and what several chosen photos are called is how many they are: all of it is for all of them)
    let meant = if photo { crate::photo_grid::meant(s) } else { vec![] };
    let several = meant.len() > 1 && meant.iter().any(|c| *o == Obj::Clip(c.id));
    let (noun, name) = if several { ("", crate::photo_parts::photos(meant.len())) } else { (s.noun(o), name.to_string()) };
    let mut m = Menu::object(noun, &name, if photo || look { "" } else { addr }, &avail, with_recent(ui, s, o, own));
    let at = |m: &Menu, id: &str| m.items.iter().position(|i| photo && i.id == id);
    if let Some(i) = at(&m, "object.pasteOnto") {
        m.items[i].text = tr("shot.paste").text.into()
    }
    // R of a photo is its crop tool; what takes all settings back has a key that nobody presses by mistake (photo.camera, in its commands)
    if let Some(i) = at(&m, "object.reset") {
        m.items[i].text = tr("crop.tool").text.into();
        m.items[i].icon = "crop".into();
    }
    // (why a picture is as it is, and where it stands in the project, is asked of film)
    if photo {
        m.items.retain(|i| !matches!(&*i.id, "object.why" | "object.address"))
    }
    m
}
/// `ui_control op=menu`: what the menu of an object holds, from the registry.
pub fn describe(ui: &Ui, s: &Session, o: &Obj) -> Value {
    // what is available depends on what is selected: a right click selects first
    let here = s.sel.contains(o) || s.sub.contains(o);
    let item = |id: &str| {
        let mut x = json!({"id": id, "name": ui.cmds.get(id).map_or("", |d| d.en), "name_zh": ui.cmds.get(id).map_or("", |d| d.zh)});
        let st = ui.cmds.state(id);
        if let Some(k) = ui.cmds.shortcut(id) {
            x["shortcut"] = k.label_in(Lang::En).into()
        }
        if let Some(on) = st.on.filter(|_| here) {
            x["on"] = on.into()
        }
        if let Some(r) = st.reason.filter(|_| here) {
            x["unavailable"] = r.into()
        }
        x
    };
    json!({
        "object": s.addr(o),
        "kind": if matches!(o, Obj::Clip(i) if s.photo_of(*i).is_some()) { "Photo" } else { o.kind().names().0 },
        "name": s.name(o),
        "selected": here,
        "verbs": grammar::VERBS.iter().filter(|v| !here || !ui.cmds.reason(v).is_some_and(never)).map(|v| item(v)).collect::<Vec<_>>(),
        "commands": offered(s, o).into_iter().map(item).collect::<Vec<_>>(),
        "recent": recent(ui, s, o),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    /// A command that acts on something new says here which menu it belongs to, or that it belongs to none.
    #[test]
    fn every_word_of_the_registry_is_known() {
        // time, the pointer, the window and what has no menu of its own
        let elsewhere: BTreeSet<&str> = [
            "", "time axis", "application", "window", "subject", "viewer", "panel under the pointer", "siblings", "siblings of the subject", "sibling of the subject", "source", "selection", "playhead",
            "playhead history", "history", "scopes", "in to out on the target tracks", "compare", "queue", "gesture, else subject", "container of the subject",
            "source frame, else the target's", "media of the target or source", "target clips under the playhead; nothing selected: the target tracks", "all unlocked tracks", "edges",
            "held clips, else the target tracks", "transitions of the timeline", "chosen words", "source into in to out", "subject that takes a colour", "running track", "armed tracks", "output",
            "page", "file", "location", "volumes that can go",
            // (of the Clip menu of the menu bar alone)
            "target multicam clip or timeline", "timeline, or compound clips", "everything that is soloed", "second window", "value that was refused", "what the last refusal named", "LUT files that are missing", "job settings", "parameter of a composition",
        ]
        .into();
        for d in CMDS {
            let known = WORDS.iter().any(|w| w.0 == d.acts);
            assert!(known != elsewhere.contains(d.acts), "{}: \"{}\" is {}", d.id, d.acts, if known { "said twice" } else { "new: which kind of object has it in its menu?" });
        }
        for w in WORDS {
            assert!(CMDS.iter().any(|d| d.acts == w.0), "no command acts on \"{}\"", w.0);
        }
        for (k, v) in BESIDE {
            for id in *v {
                let d = CMDS.iter().find(|d| d.id == *id).unwrap_or_else(|| panic!("no command {id}"));
                assert!(!acts_on(d, *k) || keyed(d), "{id} is one of {k:?} anyway");
            }
        }
    }
}
