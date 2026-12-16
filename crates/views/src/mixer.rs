//! Mixer panel (C-37): a strip per audio track, the main output pinned at the right. Strips and inserts are objects of the one selection.
use crate::audio::strip::{self, Act, Ctx, MAIN_W, Rows, Width};
use crate::audio::{self, MAIN, strip_id};
use crate::objects::*;
use crate::session::Session;
use pn_base::Id;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{Id as WidgetId, *};
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("mixer.auto", "As they fit", "自动适配"),
    ("mixer.compact", "Narrow strips", "窄条"),
    ("mixer.normal", "Normal strips", "标准条"),
    ("mixer.wide", "Wide strips", "宽条"),
    ("mixer.width", "Strip width", "条宽"),
    ("mixer.empty", "The timeline has no audio tracks", "时间线没有音频轨道"),
    ("mixer.dim", "Dim monitoring by 20 dB", "监听降低 20 dB"),
    ("mixer.rename", "Track name", "轨道名称"),
    ("mixer.unsolo", "Clear all solos", "取消所有独奏"),
    ("mixer.one_main", "There is one main output", "主输出只有一个"),
    ("mixer.clear", "Clear peaks", "清除峰值"),
    ("mixer.lane", "Show volume automation", "显示音量自动化"),
    ("mixer.follow_edits", "Automation follows edits of clips", "自动化随片段编辑移动"),
    ("mixer.pan_to", "Pan follows a tracked window", "声像跟随跟踪窗口"),
    ("mixer.window", "Window", "窗口"),
    ("mixer.no_window", "Track a window of the clip under the playhead first", "先跟踪播放头下片段的窗口"),
];
#[derive(Default)]
pub struct Mixer {
    thumbs: strip::Thumbs,
    /// Strip whose name is being typed.
    rename: Option<(Id, String)>,
    menu_of: Option<Obj>,
}
const GUTTER: f32 = 1.0;

/// Widths of the strips that can be chosen; the first one: as they fit.
const WIDTHS: [&str; 4] = ["auto", "compact", "normal", "wide"];
fn chosen_width(ui: &Ui) -> usize {
    WIDTHS.iter().position(|w| ui.persist.get("mixer.width") == Some(w)).unwrap_or(0)
}
/// Width of `n` strips in a place so wide: as they fit they are wide when all of them fit, so that names are whole.
fn width_of(chosen: usize, n: usize, room: f32) -> Width {
    match chosen {
        0 if n as f32 * (Width::Wide.pt() + GUTTER) - GUTTER <= room => Width::Wide,
        1 => Width::Compact,
        3 => Width::Wide,
        _ => Width::Normal,
    }
}
/// What a mixer so wide leaves free beside its strips and the main one; nothing while there is none.
pub fn free(s: &Session, ui: &Ui, w: f32) -> f32 {
    let Some(q) = s.seq() else { return 0.0 };
    let n = q.audio.len() + q.buses.len();
    let room = w - MAIN_W.min(w * 0.5) - GUTTER;
    if n == 0 {
        // (its place says how tracks are made)
        return (room - 240.0).max(0.0);
    }
    (room - (n as f32 * (width_of(chosen_width(ui), n, room).pt() + GUTTER) - GUTTER)).max(0.0)
}
impl Mixer {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        audio::frame(s, ui);
        let mut width = chosen_width(ui);
        let was = width;
        let solo = s.seq().is_some_and(|q| q.audio.iter().any(|t| t.solo) || q.buses.iter().any(|b| b.solo));
        let mut unsolo = false;
        let w = &mut width;
        let u = &mut unsolo;
        let out = Panel::new("mixer", tr("panel.mixer")).tools(move |ui| {
            if solo && IconButton::new("solo", tr("mixer.unsolo")).small().on(true).show(ui).clicked {
                *u = true;
            }
            IconButton::cmd("toggle.automation").small().show(ui);
            let items = [Choice::new("auto", tr("mixer.auto").text), Choice::new("compact", tr("mixer.compact").text), Choice::new("normal", tr("mixer.normal").text), Choice::new("wide", tr("mixer.wide").text)];
            Dropdown::new(Caption::keyed("width", tr("mixer.width").text), &items).bare().show(ui, w);
        });
        out.show(ui, area, |ui| self.body(ui, s, was));
        if width != was {
            ui.persist.set("mixer.width", WIDTHS[width.min(3)]);
            ui.relayout();
        }
        if unsolo {
            self.unsolo(s, ui);
        }
    }
    fn unsolo(&mut self, s: &mut Session, ui: &mut Ui) {
        let Some(q) = s.seq().cloned() else { return };
        let mut ops: Vec<_> = q.audio.iter().filter(|t| t.solo).map(|t| json!({"tool": "track", "args": {"op": "set", "track": s.addr(&Obj::Track(t.id)), "values": {"solo": false}}})).collect();
        ops.extend(q.buses.iter().filter(|b| b.solo).map(|b| json!({"tool": "audio_bus", "args": {"op": "set", "bus": format!("bus:{}", b.id), "values": {"solo": false}}})));
        if !ops.is_empty() {
            s.run(ui, "batch", json!({"ops": ops, "label": tr("mixer.unsolo").text}));
        }
    }
    fn body(&mut self, ui: &mut Ui, s: &mut Session, width: usize) {
        let mut r = ui.avail();
        let Some(q) = s.seq().cloned() else {
            EmptyState { icon: "mixer", text: tr("audio.no_timeline").text, hint: "", cmds: &[] }.show(ui, r);
            return;
        };
        let rows = Rows::of(r.h);
        let main = r.cut_r(MAIN_W.min(r.w * 0.5));
        r.cut_r(GUTTER);
        let width = width_of(width, q.audio.len() + q.buses.len(), r.w);
        let t = ui.theme;
        ui.draw.rect(r, t.bg_void);
        let order = audio::strips(s);
        let chosen: Vec<Obj> = s.sel.iter().filter(|o| strip_id(o).is_some()).cloned().collect();
        let mut st = std::mem::take(&mut s.audio);
        let mut sel = std::mem::take(&mut s.sel);
        let mut sub = std::mem::take(&mut s.sub);
        let sub_seen = sub.clone();
        let range = |a: &Obj, b: &Obj| -> Vec<Obj> {
            let f = |o: &Obj| order.iter().position(|x| x == o).unwrap_or(0);
            let (x, y) = (f(a).min(f(b)), f(a).max(f(b)));
            order[x..=y].to_vec()
        };
        let whole = ui.avail();
        let mut it = Items::begin(ui, "strips", whole, &mut sel, &range, ItemsOpts { marquee: false, movable: true, verbs: true, ..Default::default() });
        let mut cx = Ctx { st: &mut st, thumbs: &mut self.thumbs, sub: &sub_seen, acts: vec![], width, rows, numbers: true, heard: Heard::of(&q), seq: q.clone(), chosen, at: s.f.t };
        // the main strip first: it is pinned and never scrolls
        let o = it.item(ui, "main", &MAIN, main);
        let mut header = o.resp.clicked;
        ui.draw.rect(main, t.bg_panel);
        strip::main(ui, s, &mut cx, main, o.selected);
        node(ui, &o.resp, &MAIN, tr("audio.main").text, "master", o.selected, q.master_muted);
        let step = width.pt() + GUTTER;
        let mut places: Vec<(Id, Rect)> = vec![(0, main)];
        if q.audio.is_empty() && q.buses.is_empty() {
            EmptyState { icon: "mixer", text: tr("mixer.empty").text, hint: "", cmds: &["track.addAudio"] }.show(ui, r);
        } else {
            let n = q.audio.len() + q.buses.len();
            let names = &mut self.rename;
            ScrollArea::horizontal("scroll").show(ui, r, |ui| {
                let all = ui.alloc(step * n as f32 - GUTTER, r.h);
                let view = ui.draw.clip_rect();
                for (i, tr_) in q.audio.iter().enumerate() {
                    let b = rect(all.x + step * i as f32, r.y, width.pt(), r.h);
                    if b.r() < view.x || b.x > view.r() {
                        continue;
                    }
                    places.push((tr_.id, b));
                    let key = Obj::Track(tr_.id);
                    let o = it.item(ui, tr_.id, &key, b);
                    header |= o.resp.clicked;
                    ui.draw.rect(b, t.bg_panel);
                    cx.numbers = i == 0;
                    strip::track(ui, s, &mut cx, b, tr_, i, o.selected);
                    let label = format!("A{}", i + 1);
                    node(ui, &o.resp, &key, if tr_.name.is_empty() { &label } else { &tr_.name }, &format!("track:{label}"), o.selected, tr_.muted);
                    if let Some((id, text)) = names.as_mut().filter(|x| x.0 == tr_.id) {
                        let f = rect(b.x + 1.0, b.y, b.w - 2.0, 20.0);
                        let e = TextField::new(Caption::keyed("name", tr("mixer.rename").text)).at(f).show(ui, text);
                        if e.focus_lost || e.ended || e.cancelled {
                            let (id, text) = (*id, text.clone());
                            if !e.cancelled && !crate::said::needs_name(s, ui, &text, &tr_.name) && !text.trim().is_empty() {
                                cx.acts.push(Act::Run("track", json!({"op": "set", "track": format!("track:{}", track_label(&q, id).unwrap_or_default()), "values": {"name": text.trim()}})));
                            }
                            *names = None;
                        } else if !e.focused {
                            ui.set_focus(e.id, true);
                        }
                    }
                }
                for (i, bus) in q.buses.iter().enumerate() {
                    let b = rect(all.x + step * (q.audio.len() + i) as f32, r.y, width.pt(), r.h);
                    if b.r() < view.x || b.x > view.r() {
                        continue;
                    }
                    places.push((bus.id, b));
                    let key = Obj::Bus(bus.id);
                    let o = it.item(ui, bus.id, &key, b);
                    header |= o.resp.clicked;
                    ui.draw.rect(b, t.bg_panel);
                    cx.numbers = i == 0 && q.audio.is_empty();
                    strip::bus(ui, s, &mut cx, b, bus, i, o.selected);
                    let label = format!("B{}", i + 1);
                    node(ui, &o.resp, &key, if bus.name.is_empty() { &label } else { &bus.name }, &format!("bus:{}", bus.id), o.selected, bus.muted);
                    if let Some((id, text)) = names.as_mut().filter(|x| x.0 == bus.id) {
                        let f = rect(b.x + 1.0, b.y, b.w - 2.0, 20.0);
                        let e = TextField::new(Caption::keyed("name", tr("mixer.rename").text)).at(f).show(ui, text);
                        if e.focus_lost || e.ended || e.cancelled {
                            let (id, text) = (*id, text.clone());
                            if !e.cancelled && !text.trim().is_empty() {
                                cx.acts.push(Act::Run("audio_bus", json!({"op": "set", "bus": format!("bus:{id}"), "values": {"name": text.trim()}})));
                            }
                            *names = None;
                        } else if !e.focused {
                            ui.set_focus(e.id, true);
                        }
                    }
                }
            });
        }
        // inserts of all visible strips are one collection of effects; they lie over the strips
        let mut fx_order: Vec<Obj> = vec![];
        let mut spots: Vec<(Id, Vec<Id>, Rect, Vec<Rect>)> = vec![];
        for (id, r) in &places {
            let Some(x) = audio::strip(&q, *id) else { continue };
            let list: Vec<Id> = x.fx.iter().map(|e| e.id).collect();
            fx_order.extend(list.iter().map(|f| Obj::Fx(0, *f)));
            let cells = strip::Cells::of(*r, &rows).inserts;
            spots.push((*id, list, cells, strip::slot_rects(*r, &rows, x.fx.len())));
        }
        let fx_range = |a: &Obj, b: &Obj| -> Vec<Obj> {
            let f = |o: &Obj| fx_order.iter().position(|x| x == o).unwrap_or(0);
            let (x, y) = (f(a).min(f(b)), f(a).max(f(b)));
            fx_order.get(x..=y).map(|v| v.to_vec()).unwrap_or_default()
        };
        let mut fi = Items::begin(ui, "inserts", rect(0.0, 0.0, 0.0, 0.0), &mut sub, &fx_range, ItemsOpts { marquee: false, movable: true, verbs: true, ..Default::default() });
        let mut power: Option<Id> = None;
        for (id, list, _, slots) in &spots {
            let clip = if *id == 0 { main } else { r };
            for (f, b) in list.iter().zip(slots) {
                let b2 = Rect::from_points(vec2(b.x.max(clip.x), b.y), vec2(b.r().min(clip.r()), b.b()));
                if b2.w < 8.0 {
                    continue;
                }
                let key = Obj::Fx(0, *f);
                let o = fi.item(ui, *f, &key, b2);
                if o.resp.clicked && ui.input.mouse.x > b.r() - 16.0 {
                    power = Some(*f);
                }
                let e = find_fx(&q, *f);
                let name = e.map_or("", strip::fx_name);
                // its end is the switch
                match e.filter(|_| ui.input.mouse.x > b.r() - 16.0) {
                    Some(e) => ui.tooltip(&o.resp, &switch_word(e.enabled, name), None, None),
                    None => ui.tooltip(&o.resp, name, None, None),
                }
                ui.node(o.resp.id, format!("fx.{f}"), b2, Role::Row, name, |n| {
                    n.addr = format!("fx:{f}");
                    n.min_hit = 16.0;
                    n.flag(Flags::SELECTED, o.selected).flag(Flags::OFF, e.is_some_and(|e| !e.enabled));
                });
            }
        }
        // a drag shows where the effects would land
        let mut land: Option<(Id, usize, bool)> = None;
        if let Some(m) = fi.moved() {
            let p = ui.input.mouse;
            for (id, list, cell, slots) in &spots {
                if p.x >= cell.x && p.x < cell.r() && p.y > cell.y - 12.0 && p.y < cell.b() + 12.0 {
                    let k = slots.iter().filter(|b| p.y > b.cy()).count().min(list.len());
                    let y = slots.get(k).map_or_else(|| slots.last().map_or(cell.y, |b| b.b() + 1.0), |b| b.y - 1.0);
                    ui.overlay(|ui| ui.drop_line(cell.x + 4.0, y, cell.w - 8.0));
                    land = Some((*id, k, m.copy));
                }
            }
        }
        let fmenu = fi.id().child("menu");
        let fx_nav = |l: Option<&Obj>, _: i32, dy: i32| sibling(&fx_order, l, dy);
        let (fev, fmv) = fi.end(ui, &|| fx_order.clone(), &fx_nav);
        // strips
        let grab = it.moved().map(|m| m.grabbed.clone());
        let menu = it.id().child("menu");
        if let Some(Obj::Track(_)) = &grab {
            let k = places_index(&q, r, step, ui.input.mouse.x, &places);
            let x = places.iter().find(|(id, _)| q.audio.get(k).is_some_and(|t| t.id == *id)).map_or_else(|| places.iter().map(|p| p.1).filter(|b| b.x < main.x).map(|b| b.r()).fold(r.x, f32::max), |p| p.1.x);
            ui.overlay(|ui| ui.draw.vline(x - 1.0, r.y, r.h, t.accent));
        }
        let nav = |l: Option<&Obj>, dx: i32, dy: i32| sibling(&order, l, if dx != 0 { dx } else { dy });
        let (ev, mv) = it.end(ui, &|| order.clone(), &nav);
        let acts = std::mem::take(&mut cx.acts);
        drop(cx);
        s.sel = sel;
        s.sub = sub;
        // a click on a strip that is selected already: it is meant, not the fader that was moved last
        if header {
            s.sub.clear();
        }
        s.audio = st;
        // ------------------------------------------------ what happened
        if let Some(f) = power {
            let (on, name) = find_fx(&q, f).map_or((false, ""), |e| (e.enabled, strip::fx_name(e)));
            s.run(ui, "fx", json!({"op": if on { "disable" } else { "enable" }, "fx": format!("fx:{f}"), "label": switch_word(on, name)}));
        }
        if let (Some(m), Some((id, k, copy))) = (&fmv, land) {
            if m.phase == EditPhase::End {
                let fxs: Vec<String> = s.sub.iter().filter_map(|o| if let Obj::Fx(_, f) = o { Some(format!("fx:{f}")) } else { None }).collect();
                let target = audio::strip_addr(s, id);
                // where the line is: the place among those that stay
                let gone = |f: &Id| !copy && fxs.contains(&format!("fx:{f}"));
                let k = k - spots.iter().find(|s| s.0 == id).map_or(0, |s| s.1.iter().take(k).filter(|f| gone(f)).count());
                s.run(ui, "fx", json!({"op": if copy { "copy" } else { "move" }, "fxs": fxs, "target": target, "index": k}));
            }
        }
        for e in fev {
            match e {
                ItemEvent::Verb(v) => crate::verbs::answered(s, ui, &v, |s, ui| self.fx_verb(s, ui, &v)),
                // its first parameter, as in the graph and the Inspector (GT-1); Return does the same: an effect has no name to type
                ItemEvent::Open(o) | ItemEvent::Rename(o) => crate::verbs::object::open_object(s, ui, &o),
                ItemEvent::Menu(Some(o), _) => {
                    self.menu_of = Some(o);
                    ui.open_context_menu(fmenu);
                }
                _ => {}
            }
        }
        if let Some(m) = mv.filter(|m| m.phase == EditPhase::End) {
            if let Obj::Track(id) = m.grabbed {
                let from = q.audio.iter().position(|t| t.id == id).unwrap_or(0);
                let mut k = places_index(&q, r, step, ui.input.mouse.x, &places);
                if k > from {
                    k -= 1;
                }
                if k != from {
                    let a = s.addr(&Obj::Track(id));
                    s.run(ui, "track", json!({"op": "move", "track": a, "index": k}));
                }
            }
        }
        for e in ev {
            match e {
                ItemEvent::Selected(plain) => {
                    s.held = true;
                    if plain {
                        s.sub.clear();
                    }
                }
                // Enter names it (G-27); a double-click opens it and never renames (G-18): a track its lanes, as in the timeline, a bus its strip
                // in the Inspector with its volume chosen (GT-1)
                ItemEvent::Rename(Obj::Track(id)) => self.begin_rename(s, id),
                ItemEvent::Open(o @ Obj::Track(_)) => crate::verbs::object::open_object(s, ui, &o),
                ItemEvent::Rename(Obj::Bus(id)) if id != 0 => self.begin_rename(s, id),
                ItemEvent::Open(Obj::Bus(id)) => ui.choose_subject(&format!("{}.volume", audio::strip_addr(s, id))),
                // the main output has no name to type: its volume
                ItemEvent::Rename(Obj::Bus(0)) => self.strip_verb(s, ui, "object.edit"),
                ItemEvent::Verb(v) => crate::verbs::answered(s, ui, &v, |s, ui| self.strip_verb(s, ui, &v)),
                ItemEvent::Menu(Some(o), _) => {
                    self.menu_of = Some(o);
                    ui.open_context_menu(menu);
                }
                _ => {}
            }
        }
        let mut touched = false;
        for a in acts {
            match a {
                Act::Run("fx", v) if v["op"] == "add" => strip::add_effect(s, ui, v),
                Act::Run("audio_units", v) if v["op"] == "scan" => strip::scan(s, ui),
                Act::Run(tool, v) => {
                    s.run(ui, tool, v);
                }
                Act::Mute(id, target, tool, v) => {
                    let mode = s.audio.mode(id);
                    if s.toggles.automation && s.f.playing && mode != audio::Mode::Read {
                        let on = audio::strip(&s.seq().cloned().unwrap_or_default(), id).is_some_and(|x| x.set.float(schemas::track_audio(), "mute", s.f.t) > 0.5);
                        let label = format!("{} · {}", tr("audio.write").text, tr("audio.mute").text);
                        let mut w = std::mem::take(&mut s.audio.writer);
                        w.tap(s, ui, &target, "mute", if on { 0.0 } else { 1.0 }, mode, &label);
                        s.audio.writer = w;
                    } else {
                        s.run(ui, tool, v);
                    }
                }
                Act::Sub(o) => {
                    s.set_sub(o.clone());
                    ui.set_subject(&s.addr(&o));
                }
                Act::Touch(o) => {
                    if !touched && !s.sel.contains(&o) {
                        s.sel.replace(o);
                        s.held = true;
                        touched = true;
                    }
                }
                Act::Channels(id, m) => {
                    let label = track_label(&q, id).unwrap_or_default();
                    let clips: Vec<String> = q.track(id).map(|t| t.clips.iter().map(|c| format!("clip:{}", c.id)).collect()).unwrap_or_default();
                    s.run(ui, "param_set", json!({"targets": clips, "values": {"channel_mode": m}, "label": format!("{} · {label}", tr("audio.channels"))}));
                }
                Act::Mode(id, m) => set_mode(s, ui, id, m),
                Act::Arm(id) => audio::voice::arm(s, ui, id),
                Act::Clear => {
                    s.audio.clear_main();
                    s.audio.tracks.values_mut().for_each(|l| l.clear());
                }
            }
        }
        self.menus(ui, s, menu, fmenu);
    }
    fn begin_rename(&mut self, s: &Session, id: Id) {
        let Some(q) = s.seq() else { return };
        if let Some(n) = q.track(id).map(|t| t.name.clone()).or_else(|| q.bus(id).map(|b| b.name.clone())) {
            self.rename = Some((id, n));
        }
    }
    /// Verbs of selected strips that the general handler does not know.
    fn strip_verb(&mut self, s: &mut Session, ui: &mut Ui, v: &str) {
        let Some(q) = s.seq().cloned() else { return };
        let tracks: Vec<&TrackRef> = s.ids(Kind::Track).iter().filter_map(|i| q.audio.iter().find(|t| t.id == *i)).collect();
        let buses: Vec<Id> = s.ids(Kind::Bus).into_iter().filter(|i| q.bus(*i).is_some()).collect();
        if !buses.is_empty() && tracks.is_empty() {
            if v == "object.edit" {
                self.begin_rename(s, buses[0]);
                return;
            }
            if crate::verbs::bus::run(s, ui, v, &buses) {
                return;
            }
        }
        let main = tracks.is_empty() && s.sel.contains(&MAIN);
        let label = format!("{} · {}", ui.cmds.label(v), tr("audio.main"));
        let key = match v {
            // the main output (GT-3 Bus)
            "object.enable" if main => {
                s.run(ui, "track", json!({"op": "set", "track": "master", "values": {"muted": !q.master_muted}, "label": label}));
                return;
            }
            "object.edit" if main => {
                ui.choose_subject("master.volume");
                ui.run("object.edit");
                return;
            }
            "object.copy" | "object.cut" if main => {
                let payload = json!({"pounce": "strip", "of": "master", "values": q.master.to_view(schemas::track_audio(), None)});
                ui.plat.set_clipboard_text(&payload.to_string());
                s.app.set_clipboard(payload);
                return;
            }
            // there is one main output: a strip on the clipboard goes onto it
            "object.paste" | "object.pasteInsert" | "object.pasteOnto" if main => {
                paste_strip(s, ui, &["master".to_string()], &label);
                return;
            }
            "object.duplicate" | "object.remove" | "object.removeClose" if main => {
                let hint = format!("{}: {}", ui.cmds.label(v), tr("mixer.one_main"));
                ui.set_hint(&hint);
                return;
            }
            "object.pasteOnto" if matches!(s.app.clipboard_kind().as_deref(), Some("strip")) => {
                let a: Vec<String> = tracks.iter().map(|t| s.addr(&Obj::Track(t.id))).collect();
                let label = format!("{} · {}", ui.cmds.label(v), s.name(&Obj::Track(tracks.first().map_or(0, |t| t.id))));
                paste_strip(s, ui, &a, &label);
                return;
            }
            "object.solo" => "solo",
            "object.enable" if !tracks.is_empty() => "muted",
            "object.edit" => {
                if let Some(t) = tracks.first() {
                    self.rename = Some((t.id, t.name.clone()));
                }
                return;
            }
            "object.reset" => {
                let a: Vec<String> = s.sel.iter().filter(|o| strip_id(o).is_some()).map(|o| s.addr(o)).collect();
                s.run(ui, "param_set", json!({"targets": a, "values": {"volume": null, "pan": null}, "label": format!("{} · {}", ui.cmds.label(v), tr("audio.fader"))}));
                return;
            }
            _ => {
                if !crate::verbs::object::run(s, ui, v, CmdPhase::Press) {
                    let hint = format!("{}: {} {}", ui.cmds.label(v), tr("reason.not_for"), Kind::Bus.name());
                    ui.set_hint(&hint);
                }
                return;
            }
        };
        if tracks.is_empty() {
            let hint = format!("{}: {} {}", ui.cmds.label(v), tr("reason.not_for"), Kind::Bus.name());
            ui.set_hint(&hint);
            return;
        }
        let on = tracks.iter().any(|t| if key == "solo" { t.solo } else { t.muted });
        let ops: Vec<_> = tracks.iter().map(|t| json!({"tool": "track", "args": {"op": "set", "track": s.addr(&Obj::Track(t.id)), "values": {key: !on}}})).collect();
        s.run(ui, "batch", json!({"ops": ops, "label": format!("{} · {}", ui.cmds.label(v), s.name(&Obj::Track(tracks[0].id)))}));
    }
    fn fx_verb(&mut self, s: &mut Session, ui: &mut Ui, v: &str) {
        let Some(q) = s.seq().cloned() else { return };
        let list: Vec<Id> = s.sub.iter().filter_map(|o| if let Obj::Fx(_, f) = o { Some(*f) } else { None }).collect();
        let Some(first) = list.first() else { return };
        let fxs: Vec<String> = list.iter().map(|f| format!("fx:{f}")).collect();
        let owner = q.audio.iter().find(|t| t.afx.iter().any(|e| e.id == *first)).map(|t| t.id).or_else(|| q.buses.iter().find(|b| b.afx.iter().any(|e| e.id == *first)).map(|b| b.id)).unwrap_or(0);
        match v {
            "object.remove" | "object.removeClose" => {
                s.run(ui, "fx", json!({"op": "remove", "fxs": fxs}));
            }
            "object.enable" => {
                let on = list.iter().any(|f| find_fx(&q, *f).is_some_and(|e| e.enabled));
                s.run(ui, "fx", json!({"op": if on { "disable" } else { "enable" }, "fxs": fxs}));
            }
            "object.reset" => {
                s.run(ui, "fx", json!({"op": "reset", "fxs": fxs}));
            }
            "object.duplicate" => {
                let target = audio::strip_addr(s, owner);
                s.run(ui, "fx", json!({"op": "copy", "fxs": fxs, "target": target}));
            }
            "object.open" | "object.edit" => {
                crate::verbs::object::open_object(s, ui, &Obj::Fx(0, *first));
            }
            "object.address" => ui.plat.set_clipboard_text(&fxs.join(" ")),
            _ => {
                crate::verbs::object::run(s, ui, v, CmdPhase::Press);
            }
        }
    }
    fn menus(&mut self, ui: &mut Ui, s: &mut Session, menu: WidgetId, fmenu: WidgetId) {
        let Some(o) = self.menu_of.clone() else { return };
        let (name, addr) = (s.name(&o), s.addr(&o));
        let fx = ui.popup_open(fmenu).then(|| {
            let avail = |v: &str| match v {
                "object.remove" | "object.enable" | "object.reset" | "object.duplicate" | "object.edit" => Ok(()),
                _ => Err(format!("{} {}", tr("reason.not_for"), Kind::Fx.name())),
            };
            crate::kinds::menu(ui, s, &o, &name, &addr, &avail, Menu::new())
        });
        if let Some(x) = fx.and_then(|m| ui.context_menu_at(fmenu, || m)) {
            self.fx_verb(s, ui, &x);
        }
        let track = matches!(o, Obj::Track(_));
        let bus = matches!(o, Obj::Bus(i) if i != 0);
        let id = strip_id(&o).unwrap_or(0);
        let mode = s.audio.mode(id);
        let strip = ui.popup_open(menu).then(|| {
            let cb = s.app.clipboard_kind();
            let avail = |v: &str| match v {
                "object.reset" | "object.enable" | "object.edit" | "object.copy" => Ok(()),
                "object.remove" | "object.duplicate" | "object.cut" if track => Ok(()),
                "object.remove" | "object.duplicate" if bus => Ok(()),
                "object.remove" | "object.duplicate" => Err(tr("mixer.one_main").to_string()),
                "object.paste" | "object.pasteOnto" if !track && matches!(cb.as_deref(), Some("strip" | "tracks")) => Ok(()),
                "object.pasteOnto" if track && cb.as_deref() == Some("strip") => Ok(()),
                "object.paste" if track && cb.as_deref() == Some("tracks") => Ok(()),
                "object.paste" | "object.pasteOnto" => Err(tr(if cb.is_none() { "obj.empty_clipboard" } else { "obj.other_clipboard" }).to_string()),
                _ => Err(format!("{} {}", tr("reason.not_for"), if track { Kind::Track.name() } else { Kind::Bus.name() })),
            };
            let mut extra = Menu::new();
            if !track && !bus {
                let modes = pn_audio::listen::LISTEN_MODES.map(|m| Choice::new(m.id(), audio::listen_name(m)));
                extra = extra.sub(tr("audio.listen").text, Menu::choices(&modes, Some(audio::listening(s) as usize)));
                extra = audio::room_menu(s, extra);
            }
            if track || bus {
                let on = s.seq().is_some_and(|q| q.track(id).map_or_else(|| q.bus(id).is_some_and(|b| b.solo), |t| t.solo));
                extra = extra.local("object.solo").checked(on);
            }
            let modes = audio::Mode::ALL.map(|m| Choice::new(m.id(), m.name()));
            extra = extra.sub(tr("audio.mode").text, Menu::choices(&modes, Some(mode as usize)));
            extra = extra.item("lane", tr("mixer.lane").text).checked(s.audio.shown.get(&id).is_some_and(|v| v.contains(&"volume")));
            extra = extra.item("follow_edits", tr("mixer.follow_edits").text).checked(s.seq().is_some_and(|q| q.automation_follows));
            let windows = tracked(s);
            extra = if windows.is_empty() {
                extra.item("pan_to", tr("mixer.pan_to").text).unavailable(Some(tr("mixer.no_window").text))
            } else {
                let choices: Vec<Choice> = windows.iter().map(|w| Choice::new(&w.0, &w.1)).collect();
                extra.sub(tr("mixer.pan_to").text, Menu::choices(&choices, None))
            };
            extra = extra.sub(tr("audio.add_insert").text, strip::insert_menu(&[]));
            extra = audio::produce::strip_items(extra.sep());
            extra = extra.sep().item("clear", tr("mixer.clear").text);
            extra = if track {
                // the same commands as on the timeline
                extra.cmds(&["gap.closeAll", "track.add", "track.lock", "track.positionLock", "track.sync", "track.autoSelect", "audio.arm", "track.display", "track.lanes"])
            } else {
                let has = crate::kinds::offered(s, &o);
                ["audio.normalize", "bus.add"].iter().filter(|x| has.contains(x)).fold(extra, |m, x| m.cmd(x))
            };
            crate::kinds::menu(ui, s, &o, &name, &addr, &avail, extra)
        });
        if let Some(x) = strip.and_then(|m| ui.context_menu_at(menu, || m)) {
            if let Some(m) = audio::Mode::ALL.into_iter().find(|m| m.id() == x) {
                set_mode(s, ui, id, m);
            } else if !track && !bus && pn_audio::listen::ListenMode::parse(&x).is_some() {
                s.run(ui, "audio_monitor", json!({"op": "set", "mode": x}));
            } else if !track && !bus && audio::room_run(s, ui, &x) {
            } else if let Some(k) = x.strip_prefix("fx:") {
                strip::add_effect(s, ui, json!({"op": "add", "target": addr, "type": k}));
            } else if x == "vst3:scan" {
                strip::scan(s, ui);
            } else if x == "lane" {
                let on = !s.audio.shown.get(&id).is_some_and(|v| v.contains(&"volume"));
                audio::lanes::show(s, id, "volume", on);
            } else if x == "follow_edits" {
                let on = s.seq().is_some_and(|q| q.automation_follows);
                s.run(ui, "audio_automation", json!({"op": "mode", "follow_edits": !on, "label": tr("mixer.follow_edits").text}));
            } else if x.starts_with("window:") {
                s.run(ui, "audio_automation", json!({"op": "follow", "target": addr, "object": x, "label": tr("mixer.pan_to").text}));
            } else if x == "clear" {
                s.audio.levels_mut(id).clear();
            } else if audio::produce::strip_run(s, ui, &x, &addr) {
            } else if x == "object.address" {
                ui.plat.set_clipboard_text(&addr);
            } else {
                self.strip_verb(s, ui, &x);
            }
        }
    }
}
/// Windows that were tracked, of the clips under the playhead: address and name.
fn tracked(s: &Session) -> Vec<(String, String)> {
    let Some(q) = s.seq() else { return vec![] };
    let mut v = vec![];
    for c in q.video.iter().filter_map(|t| t.at(s.f.t)).map(|x| x.1) {
        for w in c.grade.iter().flat_map(|g| &g.nodes).flat_map(|n| &n.windows).filter(|w| w.params.animated("track_pos")) {
            let name = if w.name.is_empty() { format!("{} {}", tr("mixer.window").text, w.id) } else { w.name.clone() };
            v.push((format!("window:{}", w.id), format!("{} · {name}", c.name)))
        }
    }
    v
}
/// The automation mode of a strip is a part of the project; the main output has one for this session only.
fn set_mode(s: &mut Session, ui: &mut Ui, id: Id, m: audio::Mode) {
    if id == 0 {
        s.audio.set_main_mode(m);
        return;
    }
    let a = audio::strip_addr(s, id);
    s.run(ui, "audio_automation", json!({"op": "mode", "targets": [a], "mode": m.id()}));
}
/// Settings of a copied strip (a main output or a track) onto strips.
pub(crate) fn paste_strip(s: &mut Session, ui: &mut Ui, to: &[String], label: &str) {
    let c = s.app.clipboard();
    let values = match c["pounce"].as_str() {
        Some("strip") => Some(c["values"].clone()),
        Some("tracks") => s.seq().and_then(|q| q.track(c["tracks"][0].as_u64()?).map(|t| t.audio.to_view(schemas::track_audio(), None))),
        _ => None,
    };
    let Some(v) = values.filter(|v| v.is_object()) else {
        ui.set_hint(tr(if c.is_null() { "obj.empty_clipboard" } else { "obj.other_clipboard" }).text);
        return;
    };
    // what the copied strip leaves at its default is at its default here too
    let mut all: serde_json::Map<String, serde_json::Value> = schemas::track_audio().defs.iter().map(|d| (d.id.to_string(), serde_json::Value::Null)).collect();
    all.extend(v.as_object().cloned().unwrap_or_default());
    // the main output ducks under nothing
    if to.iter().any(|t| t == "master") {
        all.iter_mut().filter(|x| x.0.starts_with("duck_")).for_each(|x| *x.1 = serde_json::Value::Null);
    }
    // (they are also of whoever made them where they were copied)
    let of = c["of"].as_str().map(str::to_string).or_else(|| c["tracks"][0].as_u64().map(|t| format!("track:{t}"))).unwrap_or_default();
    let by = pn_commands::makers::who_made(&s.app, &of);
    pn_model::by_ai::behind(&by, || s.run(ui, "param_set", json!({"targets": to, "values": all, "label": label})));
}
fn node(ui: &mut Ui, o: &Response, _: &Obj, name: &str, addr: &str, selected: bool, off: bool) {
    let key = addr.rsplit(':').next().unwrap_or(addr).to_string();
    // the name row is what a strip is taken by
    let r = rect(o.rect.x, o.rect.y, o.rect.w, 20.0);
    ui.node(o.id, &key, r, Role::Group, name, |n| {
        n.addr = addr.into();
        n.flag(Flags::SELECTED, selected).flag(Flags::OFF, off);
    });
}
fn sibling(order: &[Obj], l: Option<&Obj>, d: i32) -> Option<Obj> {
    let i = l.and_then(|l| order.iter().position(|x| x == l));
    match (i, d) {
        (Some(i), 0) => Some(order[i].clone()),
        (None, 0) => None,
        (i, d) => {
            let n = order.len() as i64;
            order.get(i.map_or(0, |i| (i as i64 + d as i64).clamp(0, n - 1)) as usize).cloned()
        }
    }
}
/// Place between strips under a pointer position.
fn places_index(q: &Sequence, r: Rect, step: f32, x: f32, places: &[(Id, Rect)]) -> usize {
    let first = places.iter().find_map(|(id, b)| q.audio.iter().position(|t| t.id == *id).map(|i| b.x - step * i as f32)).unwrap_or(r.x);
    (((x - first) / step).round().max(0.0) as usize).min(q.audio.len())
}
