//! Context menus of everything on the timeline, made from the registry (G-24).
use super::Timeline;
use super::prelude::*;
use super::tracks::{Pictures, Wave};
use serde_json::json;

#[derive(Clone)]
pub struct Gap {
    pub track: Id,
    pub from: Time,
    pub to: Option<Time>,
}
/// What the open menu belongs to.
#[derive(Clone)]
pub struct For {
    pub obj: Option<Obj>,
    pub gap: Option<Gap>,
}
fn labels() -> Menu {
    Menu::new().labels()
}
impl Timeline {
    pub(super) fn display_menu(&mut self, ui: &mut Ui, track: Id, _at: Rect) {
        self.menu = Some(For { obj: Some(Obj::Track(track)), gap: None });
        ui.open_context_menu(Timeline::menu_id(ui).child("display"));
    }
    fn track_menu(&self, ui: &Ui, s: &Session, k: &Track, gap: Option<&Gap>) -> Menu {
        let mut m = Menu::new();
        if let Some(g) = gap {
            let name = match g.to {
                Some(to) => format!("{}  {}", ui.cmds.label("gap.close"), s.seq().map(|q| super::drag::dur_text(q, to - g.from)).unwrap_or_default()),
                None => ui.cmds.label("gap.close"),
            };
            let why = if g.to.is_none() { Some(tr("tl.no_gap").text) } else if k.locked { Some(tr("tl.locked").text) } else { None };
            m = m.item("tl.close_gap", name).icon("gap").unavailable(why);
        }
        m = m.cmd("gap.closeAll").sep();
        // an empty place
        if gap.is_some() && k.kind != TrackKind::Audio {
            m = m.cmds(&["title.add", "subtitle.add"]);
        }
        m = m.cmds(&["track.add"]).sep();
        m = m.cmds(&["track.lock", "track.positionLock", "track.sync", "track.autoSelect"]);
        if k.kind != TrackKind::Subtitle {
            m = m.sub(tr("tl.destination").text, self.destination_items(s, k));
        }
        if k.kind == TrackKind::Audio {
            m = m.cmd("audio.arm").sub(format!("{}##track.layers", tr("tl.layers").text), self.layer_items(s, k));
        }
        m = m.sub(format!("{}##track.folder", tr("tl.folder").text), folder_items(s, k));
        m = m.sub(format!("{}##track.display", ui.cmds.label("track.display")), self.display_items(&s.prefs, k)).cmd("track.lanes").sep();
        m = m.item("tl.reset_height", tr("tl.reset_height").text);
        m.sub(ui.cmds.label("object.label"), labels())
    }
    /// What can be done with the layers of a track of sound, or with it as one of them.
    fn layer_items(&self, s: &Session, k: &Track) -> Menu {
        let Some(q) = s.seq() else { return Menu::new() };
        if k.feed.layer_of != 0 {
            let on = auditions(s).contains(&(k.feed.layer_of, k.id));
            let why = (q.mark_in.is_none() || q.mark_out.is_none()).then(|| tr("tl.layer_mark").text);
            return Menu::new().item("tl.layer.hear", tr("tl.layer_hear").text).checked(on).item("tl.layer.promote", tr("tl.layer_promote").text).unavailable(why).sep().item("tl.layer.free", tr("tl.layer_free").text);
        }
        let mut m = Menu::new().item("tl.layer.new", tr("tl.layer_new").text);
        if q.layers(k.id).next().is_some() {
            return m.item("tl.layer.show", tr("tl.layers_show").text).checked(self.views.display(k).layers);
        }
        let mut to = Menu::new();
        for t in q.audio.iter().filter(|t| t.id != k.id && t.feed.layer_of == 0) {
            to = to.item(&format!("tl.layer.of.{}", t.id), format!("{}  {}", q.track_label(t.id), t.name));
        }
        if q.audio.iter().any(|t| t.id != k.id && t.feed.layer_of == 0) {
            m = m.sub(format!("{}##track.layer_of", tr("tl.layer_of").text), to);
        }
        m
    }
    /// Which track of a source lands on this one.
    fn destination_items(&self, s: &Session, k: &Track) -> Menu {
        let letter = if k.kind == TrackKind::Audio { "A" } else { "V" };
        let sounds = s.source_item().map_or(2, |m| m.info.audio.len()).clamp(2, 8) as u32;
        let n = if k.kind == TrackKind::Audio { sounds.max(k.source) } else { 1 };
        let mut m = Menu::new().item("tl.dest.0", tr("tl.dest_none").text).checked(k.source == 0);
        for i in 1..=n {
            m = m.item(&format!("tl.dest.{i}"), format!("{letter}{i}")).checked(k.source == i);
        }
        m
    }
    fn display_items(&self, prefs: &crate::prefs::Prefs, k: &Track) -> Menu {
        let d = self.views.display(k);
        if k.kind == TrackKind::Audio {
            let mut m = Menu::new();
            for (id, key, v) in [("tl.wave.full", "tl.wave_full", Wave::Full), ("tl.wave.small", "tl.wave_small", Wave::Small), ("tl.wave.spectrum", "tl.wave_spectrum", Wave::Spectrum), ("tl.wave.off", "tl.wave_off", Wave::Off)] {
                m = m.item(id, tr(key).text).checked(d.wave == v);
            }
            on_clips(m.sep().item("tl.wave.mirrored", tr("tl.wave_mirrored").text).checked(d.mirrored), prefs)
        } else {
            let mut m = Menu::new();
            for (id, key, v) in
                [("tl.pic.strip", "tl.pic_strip", Pictures::Strip), ("tl.pic.ends", "tl.pic_ends", Pictures::HeadTail), ("tl.pic.head", "tl.pic_head", Pictures::Head), ("tl.pic.off", "tl.pic_off", Pictures::Off)]
            {
                m = m.item(id, tr(key).text).checked(d.pictures == v);
            }
            on_clips(m, prefs)
        }
    }
    /// Draws the open menu and does what was chosen.
    pub(super) fn menus(&mut self, ui: &mut Ui, s: &mut Session) {
        let id = Timeline::menu_id(ui);
        let display = id.child("display");
        if !ui.popup_open(id) && !ui.popup_open(display) {
            self.menu = None;
            return;
        }
        let Some(f) = self.menu.clone() else { return };
        let Some(q) = s.seq().cloned() else { return };
        if ui.popup_open(display) {
            let Some(k) = f.obj.as_ref().and_then(|o| if let Obj::Track(i) = o { q.track(*i).cloned() } else { None }) else { return };
            let m = self.display_items(&s.prefs, &k);
            if let Some(c) = ui.context_menu_at(display, || m) {
                self.chosen(ui, s, &f, &c);
            }
            return;
        }
        let avail = crate::menus::verb_reasons(ui);
        let m = match &f.obj {
            Some(o) => {
                let extra = match o {
                    Obj::Clip(i) => crate::menus::clip_items(ui, s, *i),
                    Obj::Cut(..) => Menu::new().cmds(&["transition.add", "transition.toggle", "trim.extend", "trim.extendRipple", "trim.extendOpen", "trim.backFive", "trim.forwardFive", "play.loopEdit", "clip.byNumber", "cut.join", "selection.side", "selection.av"]).sep().cmds(&["trim.head", "trim.tail"]),
                    Obj::Transition(..) => Menu::new()
                        .cmds(&["transition.toggle", "transition.alignStart", "transition.alignCenter", "transition.alignEnd"])
                        .sep()
                        .cmds(&["transition.fit", "transition.trim", "transition.short"])
                        .sep()
                        .cmds(&["transition.wipe", "transition.replaceAll", "transition.makeDefault", "transition.addAll"]),
                    Obj::Track(i) => match q.track(*i) {
                        Some(k) => self.track_menu(ui, s, k, f.gap.as_ref()),
                        None => Menu::new(),
                    },
                    Obj::Gap(..) => Menu::new().cmds(&["gap.close", "gap.fill", "gap.fillSpeed", "gap.mark"]).sep().cmds(&["gap.closeAll", "gap.insert"]),
                    Obj::Marker(_) => crate::menus::marker_items(ui),
                    Obj::Key(..) => crate::keyframes::key_items(),
                    Obj::Timeline(i) => {
                        // how it follows is this panel's
                        crate::menus::timeline_items(s, *i).sub(format!("{}##follow", ui.cmds.label("play.follow")), self.follow_items(s))
                    }
                    _ => Menu::new(),
                };
                crate::kinds::menu(ui, s, o, &s.name(o), &s.addr(o), &avail, extra)
            }
            None => Menu::new().cmds(&["object.paste", "object.pasteInsert", "selection.all"]).sep().cmds(&["title.add", "subtitle.add", "marker.add", "track.add", "gap.insert"]).sep().cmds(&["timeline.settings", "subtitle.import"]).sep().cmd("app.palette"),
        };
        if let Some(c) = ui.context_menu_at(id, || m) {
            self.chosen(ui, s, &f, &c);
        }
    }
    fn follow_items(&self, s: &Session) -> Menu {
        let mut m = Menu::new();
        for (id, key, v) in [("tl.follow.page", "tl.follow_page", Follow::Page), ("tl.follow.continuous", "tl.follow_continuous", Follow::Continuous), ("tl.follow.off", "tl.follow_off", Follow::Off)] {
            m = m.item(id, tr(key).text).checked(s.tl.follow == v);
        }
        m
    }
    fn chosen(&mut self, ui: &mut Ui, s: &mut Session, f: &For, id: &str) {
        ui.relayout();
        let Some(q) = s.seq().cloned() else { return };
        if let Some(Obj::Clip(c)) = &f.obj {
            if crate::menus::clip_choice(s, ui, *c, id) {
                return;
            }
        }
        if let Some(l) = id.strip_prefix("label.") {
            crate::verbs::object::label(s, ui, f.obj.as_ref(), l);
            return;
        }
        let track = match &f.obj {
            Some(Obj::Track(i)) => q.track(*i).cloned(),
            _ => None,
        };
        if let (Some(n), Some(k)) = (id.strip_prefix("tl.dest.").and_then(|n| n.parse::<u32>().ok()), &track) {
            super::head::destine(ui, s, k.id, n);
            return;
        }
        if let (Some(v), Some(k)) = (id.strip_prefix("tl.layer."), &track) {
            let (name, of) = (q.track_label(k.id), q.track_label(k.feed.layer_of));
            let label = format!("{} · {name}", tr("tl.layers").text);
            let args = match v {
                "new" => json!({"op": "layer", "of": name, "label": label}),
                "free" => json!({"op": "layer", "track": name, "of": "none", "label": label}),
                "promote" => json!({"op": "promote", "layer": name, "label": label}),
                "hear" => json!({"op": "audition", "track": of, "layer": if auditions(s).contains(&(k.feed.layer_of, k.id)) { "none".to_string() } else { name }}),
                "show" => {
                    let on = !self.views.display(k).layers;
                    self.views.set_display(ui, k, |d| d.layers = on);
                    return;
                }
                _ => {
                    let Some(to) = v.strip_prefix("of.").and_then(|i| i.parse::<Id>().ok()) else { return };
                    json!({"op": "layer", "track": name, "of": q.track_label(to), "label": label})
                }
            };
            s.run(ui, "audio_record", args);
            return;
        }
        // the display of every selected track of the kind changes with it
        let tracks: Vec<TrackRef> = match &track {
            Some(k) => {
                let sel = s.ids(Kind::Track);
                if sel.contains(&k.id) { sel.into_iter().filter_map(|i| q.track(i).cloned()).filter(|x| x.kind == k.kind).collect() } else { vec![k.clone()] }
            }
            None => vec![],
        };
        if let (Some(v), Some(k)) = (id.strip_prefix("tl.folder."), &track) {
            let names: Vec<String> = tracks.iter().map(|t| q.track_label(t.id)).collect();
            let label = format!("{} · {}", tr("tl.folder").text, names.join(", "));
            let args = match v {
                "new" => json!({"op": "folder", "tracks": names, "label": label}),
                "none" => json!({"op": "folder", "tracks": names, "folder": "none", "label": label}),
                "closed" => json!({"op": "folder", "folder": format!("folder:{}", k.folder), "closed": q.folder(k.folder).is_none_or(|f| !f.closed), "label": label}),
                n => json!({"op": "folder", "tracks": names, "folder": format!("folder:{n}"), "label": label}),
            };
            s.run(ui, "track", args);
            return;
        }
        let wave = |v: &str| match v {
            "full" => Wave::Full,
            "small" => Wave::Small,
            "spectrum" => Wave::Spectrum,
            _ => Wave::Off,
        };
        let pic = |v: &str| match v {
            "strip" => Pictures::Strip,
            "ends" => Pictures::HeadTail,
            "head" => Pictures::Head,
            _ => Pictures::Off,
        };
        match id {
            "tl.close_gap" => {
                if let (Some(g), Some(k)) = (&f.gap, &track) {
                    let at = q.rate.to_frame_round(g.from.max(Time::ZERO));
                    let label = format!("{} · {}", ui.cmds.label("gap.close"), q.track_label(k.id));
                    s.run(ui, "edit", json!({"op": "close_gap", "track": format!("track:{}", q.track_label(k.id)), "at": format!("{at}f"), "label": label}));
                }
            }
            "tl.reset_height" => {
                for k in &tracks {
                    self.views.reset(ui, k);
                }
            }
            "tl.wave.mirrored" => {
                let on = !track.as_ref().is_some_and(|k| self.views.display(k).mirrored);
                for k in &tracks {
                    self.views.set_display(ui, k, |d| d.mirrored = on);
                }
            }
            "tl.written.durations" | "tl.written.labels" | "tl.written.roles" => {
                let mut p = s.prefs.clone();
                let on = match id { "tl.written.labels" => &mut p.clip_labels, "tl.written.roles" => &mut p.clip_roles, _ => &mut p.clip_durations };
                *on = !*on;
                s.set_prefs(p);
            }
            "tl.follow.page" => s.tl.follow = Follow::Page,
            "tl.follow.continuous" => s.tl.follow = Follow::Continuous,
            "tl.follow.off" => s.tl.follow = Follow::Off,
            _ => {
                if let Some(v) = id.strip_prefix("tl.wave.") {
                    for k in &tracks {
                        self.views.set_display(ui, k, |d| d.wave = wave(v));
                    }
                } else if let Some(i) = id.strip_prefix("tl.written.").and_then(|v| crate::prefs::CLIP_NAMES.iter().position(|n| n.0 == v)) {
                    let mut p = s.prefs.clone();
                    p.clip_names = i as u8;
                    s.set_prefs(p);
                } else if let Some(v) = id.strip_prefix("tl.pic.") {
                    for k in &tracks {
                        self.views.set_display(ui, k, |d| d.pictures = pic(v));
                    }
                } else {
                    // a verb of the object: it is what the menu was opened for
                    ui.run(id);
                }
            }
        }
    }
}
/// Which layers the listener hears instead of their tracks.
fn auditions(s: &Session) -> Vec<(Id, Id)> {
    s.app.engine.sound.opened().map(|p| p.auditions()).unwrap_or_default()
}
fn folder_items(s: &Session, k: &Track) -> Menu {
    let Some(q) = s.seq() else { return Menu::new() };
    let mut m = Menu::new().item("tl.folder.new", tr("tl.folder_new").text).item("tl.folder.none", tr("tl.folder_none").text).checked(k.folder == 0);
    for f in &q.folders {
        m = m.item(&format!("tl.folder.{}", f.id), f.name.clone()).checked(f.id == k.folder);
    }
    if let Some(f) = q.folder(k.folder) {
        m = m.sep().item("tl.folder.closed", tr("tl.folder_closed").text).checked(f.closed);
    }
    m
}
/// What stands on the clips of every track: the settings (7.9), where they are seen.
fn on_clips(m: Menu, p: &crate::prefs::Prefs) -> Menu {
    let mut m = m.sep().section(tr("tl.written").text);
    for (i, n) in crate::prefs::CLIP_NAMES.iter().enumerate() {
        m = m.item(&format!("tl.written.{}", n.0), pick(n.1, n.2)).checked(p.clip_names as usize == i);
    }
    m.sep().item("tl.written.durations", tr("tl.written_durations").text).checked(p.clip_durations).item("tl.written.labels", tr("tl.written_labels").text).checked(p.clip_labels).item("tl.written.roles", tr("tl.written_roles").text).checked(p.clip_roles)
}
