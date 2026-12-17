//! Track headers (6.4): the track as an object, its states, its height.
use super::geom::{Geom, Lane, letter};
use super::prelude::*;
use super::tracks::{Pictures, TrackViews, Wave};
use serde_json::json;

#[derive(Default)]
pub struct Heads {
    /// Track whose lower edge is dragged: heights before the drag of everything that changes.
    resize: Option<(Id, Vec<(Id, f32, Option<f32>)>, f32)>,
    /// Order drag: track, index before, pointer travel.
    order: Option<(Id, TrackKind, usize, bool)>,
    pub rename: Option<(Id, String)>,
    /// Streams of the source that will land on tracks.
    streams: HashMap<Id, (u32, String)>,
}
/// What the headers ask of the panel.
pub enum Ask {
    Menu(Id),
    Display(Id, Rect),
}
fn addr(g: &Lane) -> String {
    format!("track:{}", g.label())
}
/// Which streams of the source land where, as `place` does it: where somebody said where tracks of a source land, there; else the picture on the
/// first open target track, the sound on it and the next ones. The number of the track of the source, and its words.
fn patch(s: &Session, seq: &Sequence) -> HashMap<Id, (u32, String)> {
    let mut out = HashMap::new();
    let Some(m) = s.source_item() else { return out };
    let heard = m.info.heard();
    let n = heard.len();
    let words = |k: usize| {
        let ch = m.info.audio[heard[k] as usize].channels;
        if n == 1 && ch > 1 { format!("A1–{ch}") } else { format!("A{}", k + 1) }
    };
    let patched = |l: &[TrackRef]| l.iter().any(|t| t.source != 0);
    if m.info.has_video() {
        let to = if patched(&seq.video) { seq.video.iter().find(|t| t.source == 1) } else { seq.video.iter().find(|t| t.target && !t.locked) };
        if let Some(t) = to {
            out.insert(t.id, (1, "V".into()));
        }
    }
    if patched(&seq.audio) {
        for t in seq.audio.iter().filter(|t| t.source != 0 && t.source as usize <= n) {
            out.insert(t.id, (t.source, words(t.source as usize - 1)));
        }
    } else if let Some(i) = seq.audio.iter().position(|t| t.target && !t.locked).filter(|_| n > 0) {
        for (k, t) in seq.audio[i..].iter().filter(|t| !t.locked).take(n).enumerate() {
            out.insert(t.id, (k as u32 + 1, words(k)));
        }
    }
    out
}
/// A track becomes the destination of a track of the source (0: of none). The others keep theirs: what landed by itself so far is said from now on.
pub fn destine(ui: &mut Ui, s: &mut Session, track: Id, source: u32) {
    let Some(q) = s.seq().cloned() else { return };
    let Some(kind) = q.track(track).map(|t| t.kind) else { return };
    let list = q.list(kind);
    let name = |n: u32| if n == 0 { "none".into() } else { format!("{}{n}", letter(kind)) };
    let label = |id: Id| format!("track:{}", q.track_label(id));
    let mut ops = vec![];
    // where tracks of the source land now: as it was said, or by themselves
    let now: Vec<(Id, u32)> = if list.iter().any(|t| t.source != 0) {
        list.iter().filter(|t| t.source != 0).map(|t| (t.id, t.source)).collect()
    } else {
        let lands = patch(s, &q);
        list.iter().filter_map(|t| lands.get(&t.id).map(|x| (t.id, x.0))).collect()
    };
    let had = now.iter().find(|x| x.0 == track).map(|x| x.1);
    for (id, n) in &now {
        // the track that had it gets what this one had; the others keep theirs
        let n = if *id == track { continue } else if *n == source { had.unwrap_or(0) } else { *n };
        ops.push(json!({"tool": "track", "args": {"op": "target", "track": label(*id), "source": name(n)}}));
    }
    ops.push(json!({"tool": "track", "args": {"op": "target", "track": label(track), "source": name(source)}}));
    s.run(ui, "batch", json!({"ops": ops, "label": format!("{} · {}", tr("tl.destination"), q.track_label(track))}));
}
struct Btn<'a> {
    key: &'a str,
    icon: &'a str,
    letter: &'a str,
    name: Tr,
    /// Fill and glyph.
    fill: Option<Color>,
    ink: Color,
    slash: bool,
}
fn button(ui: &mut Ui, r: Rect, b: Btn, on: bool, reason: Option<&str>) -> Response {
    let t = ui.theme;
    let id = ui.make_id(b.key);
    // drawn 18, pressed 22 (2.18); neighbours stand at that pitch
    let hit = rect(r.x - 2.0, r.cy() - 11.0, 22.0, 22.0);
    let mut o = ui.interact(hit, id, Sense::PART);
    if reason.is_some() {
        o.unavailable = true;
    }
    if let Some(f) = b.fill {
        ui.draw.rrect(r, R3, f);
    } else if o.hovered && reason.is_none() {
        ui.draw.rrect(r, R3, t.bg_hover);
    }
    let ink = if reason.is_some() {
        t.text_4
    } else if o.hovered {
        t.promote(b.ink)
    } else {
        b.ink
    };
    if b.letter.is_empty() {
        ui.draw.icon(r, b.icon, 14.0, ink);
    } else {
        ui.draw.text_in(r, b.letter, T11.weight(600), ink, Align::Center);
    }
    if b.slash {
        let h = ui.draw.hair();
        ui.draw.line_butt(vec2(r.x + 3.0, r.b() - 3.0), vec2(r.r() - 3.0, r.y + 3.0), h, ink);
    }
    ui.tooltip(&o, b.name.text, None, reason);
    if o.hovered {
        ui.set_hint(reason.unwrap_or(b.name.text));
    }
    ui.node(id, b.key, r, Role::Toggle, b.name.text, |n| {
        n.flag(Flags::CHECKED, on).flag(Flags::UNAVAILABLE, reason.is_some());
        n.icon_only = true;
        n.hit(hit);
    });
    if reason.is_some() {
        o.clicked = false;
    }
    o
}
/// Names that only say the place ("V2"): they follow the place instead.
pub fn automatic_name(n: &str) -> bool {
    n.is_empty() || matches!(n.as_bytes()[0], b'V' | b'A' | b'S') && n.len() > 1 && n[1..].bytes().all(|b| b.is_ascii_digit())
}
impl Heads {
    /// All visible headers of both parts.
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, tv: &mut TrackViews) -> Vec<Ask> {
        let mut asks = vec![];
        let t = ui.theme;
        let Some(seq) = s.seq().cloned() else { return asks };
        self.streams = patch(s, &seq);
        crate::audio::frame(s, ui);
        ui.draw.rect(g.video_head, t.bg_void);
        ui.draw.rect(g.audio_head, t.bg_void);
        for part in [g.video_head, g.audio_head] {
            ui.draw.push_clip(part);
            for l in &g.lanes {
                if (l.kind == TrackKind::Audio) == (part == g.audio_head) && l.head.b() > part.y && l.head.y < part.b() {
                    if ui.recording() {
                        // (what lies in it is told as of this track: `core::speak`)
                        let own = if automatic_name(&l.track.name) { String::new() } else { format!(" {}", l.track.name) };
                        ui.node(pn_ui::prelude::Id::NONE, l.label(), l.head, Role::Group, &format!("{}{own}", l.label()), |_| {});
                    }
                    ui.push_scope(l.label());
                    let gid = ui.id_of("buttons");
                    ui.focus_group(gid, |ui| self.one(ui, s, g, l, tv, &mut asks));
                    ui.pop_scope();
                }
            }
            ui.draw.pop_clip();
        }
        let hair = ui.draw.hair();
        ui.draw.rect(rect(g.video_head.r() - hair, g.video_head.y, hair, g.audio_head.b() - g.video_head.y), t.bg_app);
        asks
    }
    fn set(&self, ui: &mut Ui, s: &mut Session, l: &Lane, key: &str, v: bool, name: Tr) {
        // every selected track when this one is among them
        let mut ids = s.ids(Kind::Track);
        if !ids.contains(&l.id) {
            ids = vec![l.id];
        }
        let seq = s.seq().cloned();
        let label = |id: Id| seq.as_ref().and_then(|q| track_label(q, id)).unwrap_or_default();
        let ops: Vec<serde_json::Value> = ids.iter().map(|i| json!({"tool": "track", "args": {"op": "set", "track": format!("track:{}", label(*i)), "values": {key: v}}})).collect();
        let what = if ids.len() > 1 { trf("tl.n_tracks", &[("n", &ids.len().to_string())]) } else { l.label() };
        s.run(ui, "batch", json!({"ops": ops, "label": format!("{} · {what}", name.text)}));
    }
    /// The button of the lock: it opens what is shut, also what keeps its clips where they are.
    fn lock(&self, ui: &mut Ui, s: &mut Session, l: &Lane) {
        let tk = &l.track;
        match s.seq().filter(|q| !tk.locked && q.holds(tk)).cloned() {
            None => self.set(ui, s, l, "locked", !tk.locked, tr(if tk.locked { "tl.unlock" } else { "tl.lock" })),
            Some(_) if tk.position_lock => self.set(ui, s, l, "position_lock", false, tr("tl.open_places")),
            Some(q) => drop(s.run(ui, "param_set", json!({"target": format!("timeline:{}", q.id), "values": {"position_lock": false}, "label": tr("tl.open_all").text}))),
        }
    }
    fn one(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, l: &Lane, tv: &mut TrackViews, asks: &mut Vec<Ask>) {
        let t = ui.theme;
        let r = l.head;
        let tk = l.track.clone();
        let o = Obj::Track(l.id);
        let selected = s.sel.contains(&o);
        ui.draw.rect(r, if selected { t.bg_sel } else { t.bg_panel });
        ui.draw.rect(rect(r.x, r.b(), r.w, super::geom::GAP), t.bg_app);
        if let Some(c) = super::clip::label(tk.label) {
            ui.draw.rect(rect(r.x, r.y, 3.0, r.h), c.chip(t));
        }
        let pro = |c: Color| if selected { t.promote(c) } else { c };
        // the header is the track object
        let id = ui.make_id("header");
        let resp = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
        let pressed = ui.key_stop(pn_ui::prelude::Id::new("track.headers"), r, id);
        if selected && s.sel.lead.as_ref() == Some(&o) {
            ui.subject_at(r);
        }
        // an automatic name is the id, which stands beside it already
        let own = if automatic_name(&tk.name) { String::new() } else { tk.name.clone() };
        let name = if own.is_empty() { l.label() } else { own.clone() };
        // what is written there: a layer says so, a track in a folder which one; a layer that the listener hears stands out
        let (shown, heard) = match s.seq() {
            Some(q) if tk.feed.layer_of != 0 => {
                let on = s.app.engine.sound.opened().is_some_and(|p| p.auditions().contains(&(tk.feed.layer_of, tk.id)));
                (format!("↳{} {own}", q.track_label(tk.feed.layer_of)), on)
            }
            Some(q) if tk.folder != 0 => (q.folder(tk.folder).map_or(own.clone(), |f| if own.is_empty() { format!("{} ›", f.name) } else { format!("{} › {own}", f.name) }), false),
            // the first video track of a gapless timeline is its primary storyline, and says so
            Some(q) if super::storyline::is(q, tk.id) => (if own.is_empty() { tr("tl.storyline").text.to_string() } else { format!("{} · {own}", tr("tl.storyline").text) }, false),
            _ => (own.clone(), false),
        };
        let name_ink = if heard { ui.theme.accent } else { pro(ui.theme.text_2) };
        ui.node(id, "header", r, Role::Row, &name, |n| {
            n.flag(Flags::SELECTED, selected).flag(Flags::OFF, tk.muted).value(l.label());
            n.addr = addr(l);
            // away from the buttons (in a single row they stand before the name)
            if r.h >= 44.0 && r.w > 100.0 {
                n.visible = rect(r.x + 66.0, r.y + 4.0, r.w - 82.0, 18.0).intersect(&n.visible);
            } else if r.w > 130.0 {
                n.visible = rect(r.x + 104.0, r.y + 2.0, r.w - 116.0, r.h - 7.0).intersect(&n.visible);
            }
        });
        if resp.clicked || pressed || resp.right_clicked && !selected {
            let mode = if resp.right_clicked { grammar::SelMode::Replace } else { grammar::select_mode(ui.input.mods) };
            if mode == grammar::SelMode::Replace {
                s.click(o.clone(), None);
            } else {
                let order: Vec<Id> = s.seq().map(|q| q.video.iter().rev().chain(&q.audio).map(|t| t.id).collect()).unwrap_or_default();
                let at = |x: &Obj| order.iter().position(|i| *x == Obj::Track(*i)).unwrap_or(0);
                s.sel.click(o.clone(), mode, &|a, b| order[at(a).min(at(b))..=at(a).max(at(b))].iter().map(|i| Obj::Track(*i)).collect());
                s.hold();
            }
            s.sub.clear();
        }
        if resp.double_clicked {
            let on = !l.display.lanes;
            tv.set_display(ui, &tk, |d| d.lanes = on);
        }
        if resp.right_clicked {
            asks.push(Ask::Menu(l.id));
        }
        if resp.hovered {
            ui.set_hint(tr("tl.hint_track").text);
        }
        self.reorder(ui, s, g, l, &resp);
        // buttons
        let two = r.h >= 44.0;
        let y1 = if two { r.y + 4.0 } else { r.y + ((r.h - 18.0) * 0.5).round() };
        let tb = rect(r.x + 6.0, y1, 28.0, 18.0);
        let to = {
            let id = ui.make_id("target");
            let o = ui.interact(tb, id, Sense::PART);
            ui.draw.rrect(tb, R3, if tk.target { t.bg_on } else if o.hovered { t.bg_hover } else { t.bg_raised });
            // accent only where the source would land now
            let lands = tk.target && self.streams.contains_key(&l.id);
            let ink = match (lands, tk.target) {
                (true, _) => if o.hovered { t.accent_hi } else { t.accent },
                (_, true) => t.text_1,
                _ => pro(t.text_3),
            };
            ui.draw.text_in(tb, &l.label(), T11.weight(600), ink, Align::Center);
            let nm = tr("tl.target");
            ui.tooltip(&o, nm.text, None, None);
            ui.node(id, "target", tb, Role::Toggle, nm.text, |n| {
                n.flag(Flags::CHECKED, tk.target);
                n.min_hit = 18.0;
            });
            o
        };
        if to.clicked {
            self.set(ui, s, l, "target", !tk.target, tr("tl.target"));
        }
        let video = l.kind != TrackKind::Audio;
        // (what keeps its clips where they are stands in the same place: one press opens it)
        let shut = tk.locked || s.seq().is_some_and(|q| q.holds(&tk));
        let (icon, says) = match (tk.locked, shut) {
            (true, _) => ("lock", "tl.unlock"),
            (_, true) => ("pin", if tk.position_lock { "tl.open_places" } else { "tl.open_all" }),
            _ => ("unlock", "tl.lock"),
        };
        let lock = Btn { key: "lock", icon, letter: "", name: tr(says), fill: shut.then_some(t.bg_on), ink: if shut { t.accent } else { pro(t.text_4) }, slash: false };
        let sync = Btn { key: "sync", icon: "sync", letter: "", name: tr("tl.sync"), fill: None, ink: if tk.sync_lock { pro(t.text_2) } else { pro(t.text_4) }, slash: !tk.sync_lock };
        let eye = if video {
            Btn { key: "enabled", icon: if tk.muted { "eye_off" } else { "eye" }, letter: "", name: tr(if tk.muted { "tl.show_track" } else { "tl.hide_track" }), fill: tk.muted.then_some(t.bg_on), ink: if tk.muted { t.warn } else { pro(t.text_2) }, slash: false }
        } else {
            Btn { key: "enabled", icon: "", letter: "M", name: tr(if tk.muted { "tl.unmute" } else { "tl.mute" }), fill: tk.muted.then_some(t.bg_on), ink: if tk.muted { t.warn } else { pro(t.text_3) }, slash: false }
        };
        let solo = Btn { key: "solo", icon: "", letter: "S", name: tr("tl.solo"), fill: tk.solo.then_some(t.bg_on), ink: if tk.solo { t.accent } else { pro(t.text_3) }, slash: false };
        let armed = crate::audio::voice::armed(s, l.id);
        let recording = armed && crate::audio::voice::busy(s);
        let arm = Btn { key: "arm", icon: "arm", letter: "", name: tr("tl.arm"), fill: recording.then_some(t.err_wash), ink: if armed { t.err } else { pro(t.text_3) }, slash: false };
        if two {
            if let Some((n, st)) = self.streams.get(&l.id).cloned() {
                let sw = (ui.draw.text.width(&st, N10) + 4.0).ceil().clamp(26.0, 29.0);
                let sr = rect(r.x + 36.0, y1, sw, 18.0);
                let sid = ui.make_id("stream");
                let so = ui.interact(sr, sid, Sense::PART | Sense::DRAG);
                let h = ui.draw.hair();
                ui.draw.stroke(sr, R3, h, t.line_strong);
                let (tw, base) = (ui.draw.text.width(&st, N10), ui.draw.baseline(sr.cy(), N10));
                ui.draw.text(sr.cx() - tw * 0.5, base, &st, N10, t.text_2);
                ui.tooltip(&so, tr("tl.stream").text, None, None);
                ui.node(sid, "stream", sr, Role::Badge, &st, |n| n.min_hit = 18.0);
                if so.dragging {
                    ui.cursor(Cursor::Grabbing);
                    if let Some(to) = g.lanes.iter().find(|x| x.kind == l.kind && x.head.contains(ui.input.mouse)) {
                        let w = to.head;
                        ui.overlay(|ui| ui.draw.stroke(w, 0.0, 1.0, t.accent));
                        ui.drag_plate(&format!("{st} → {}", to.label()), to.track.locked);
                    }
                }
                if so.drag_ended {
                    if let Some(to) = g.lanes.iter().find(|x| x.kind == l.kind && x.head.contains(ui.input.mouse)).cloned() {
                        if to.id != l.id && !to.track.locked {
                            destine(ui, s, to.id, n);
                        }
                    }
                }
            }
            self.name(ui, s, l, rect(r.x + 66.0, y1, (r.w - 66.0 - if tv.keyed.contains(&l.id) { 36.0 } else { 14.0 }).max(0.0), 18.0), &shown, name_ink);
            let y2 = r.y + 26.0;
            let at = |x: f32| rect(r.x + x, y2, 18.0, 18.0);
            if button(ui, at(6.0), lock, shut, None).clicked {
                self.lock(ui, s, l);
            }
            if button(ui, at(28.0), sync, tk.sync_lock, None).clicked {
                self.set(ui, s, l, "sync_lock", !tk.sync_lock, tr("tl.sync"));
            }
            if button(ui, at(50.0), eye, tk.muted, None).clicked {
                self.set(ui, s, l, "muted", !tk.muted, tr(if video { if tk.muted { "tl.show_track" } else { "tl.hide_track" } } else if tk.muted { "tl.unmute" } else { "tl.mute" }));
            }
            if button(ui, at(72.0), solo, tk.solo, None).clicked {
                self.set(ui, s, l, "solo", !tk.solo, tr("tl.solo"));
            }
            if !video && button(ui, at(94.0), arm, armed, None).clicked {
                crate::audio::voice::arm(s, ui, l.id);
            }
            // where there is room; it is in the track's menu too
            let x = if video { 94.0 } else { 116.0 };
            if r.w >= x + 54.0 {
                let auto = Btn { key: "auto_select", icon: "select_all", letter: "", name: tr("tl.auto_select"), fill: None, ink: if tk.auto_select { pro(t.text_2) } else { pro(t.text_4) }, slash: !tk.auto_select };
                if button(ui, at(x), auto, tk.auto_select, None).clicked {
                    self.set(ui, s, l, "auto_select", !tk.auto_select, tr("tl.auto_select"));
                }
            }
            if r.w >= 130.0 && l.kind != TrackKind::Subtitle {
                let d = rect(r.r() - 24.0 - 8.0, y2, 18.0, 18.0);
                let b = Btn { key: "display", icon: if video { "filmstrip" } else { "waveform" }, letter: "", name: tr("tl.display"), fill: None, ink: pro(t.text_3), slash: if video { l.display.pictures == Pictures::Off } else { l.display.wave == Wave::Off } };
                let o = button(ui, d, b, false, None);
                if o.clicked {
                    asks.push(Ask::Display(l.id, d));
                }
            }
        } else {
            // a single row: what does not fit is a dot at the right edge
            let mut x = r.x + 38.0;
            let end = r.r() - 12.0;
            let mut rest: Vec<Color> = vec![];
            let h = 18.0f32.min(r.h - 4.0);
            let y = r.y + ((r.h - h) * 0.5).round();
            for (i, b) in [lock, eye, solo].into_iter().enumerate() {
                let on = [shut, tk.muted, tk.solo][i];
                if x + 18.0 > end {
                    if on {
                        rest.push(if i == 1 { t.warn } else { t.accent });
                    }
                    continue;
                }
                if button(ui, rect(x, y, 18.0, h), b, on, None).clicked {
                    let (key, nm) = [("", tr("tl.lock")), ("muted", tr(if video { "tl.hide_track" } else { "tl.mute" })), ("solo", tr("tl.solo"))][i];
                    if i == 0 { self.lock(ui, s, l) } else { self.set(ui, s, l, key, !on, nm) }
                }
                x += 22.0;
            }
            if x + 24.0 < end {
                self.name(ui, s, l, rect(x + 4.0, y, end - x - 4.0, h), &shown, name_ink);
            }
            if armed {
                rest.push(t.err);
            }
            for (i, c) in rest.into_iter().enumerate() {
                ui.draw.circle(vec2(r.r() - 8.0 - i as f32 * 6.0, r.cy()), 2.0, c);
            }
        }
        // meter
        if !video {
            let levels = s.audio.levels(l.id).map(|l| l.levels()).unwrap_or_default();
            for (c, b) in levels.iter().enumerate() {
                let mr = rect(r.r() - 7.0 + c as f32 * 3.0, r.y + 2.0, 2.0, r.h - 4.0);
                small_meter(ui, mr, b);
            }
        }
        self.resize(ui, s, g, l, tv);
    }
    fn name(&mut self, ui: &mut Ui, s: &mut Session, l: &Lane, r: Rect, name: &str, ink: Color) {
        if r.w < 12.0 {
            return;
        }
        if let Some((id, text)) = &mut self.rename {
            if *id == l.id {
                let fid = ui.id_of("rename");
                let mut tx = std::mem::take(text);
                let o = TextField::new(Caption::keyed("rename", "")).at(r).key("rename").held().show(ui, &mut tx);
                if !ui.has_focus(fid) && !o.ended && !o.cancelled && ui.state::<bool>(fid.child("opened")) == &false {
                    *ui.state::<bool>(fid.child("opened")) = true;
                    ui.set_focus(fid, false);
                }
                *text = tx;
                if o.cancelled || o.ended {
                    let (id, text) = self.rename.take().unwrap_or_default();
                    let args = json!({"op": "set", "track": addr(l), "values": {"name": &text}, "label": format!("{} · {}", tr("tl.rename"), l.label())});
                    let own = s.seq().and_then(|q| q.track(id)).map_or(String::new(), |t| t.name.clone());
                    let kept = !o.cancelled && crate::said::needs_name(s, ui, &text, &own);
                    if !o.cancelled && !kept && text != own && s.run(ui, "track", args).is_none() {
                        // refused: the field has the text again and says why
                        self.rename = Some((id, text));
                        return;
                    }
                    ui.remove_state::<bool>(fid.child("opened"));
                }
                return;
            }
        }
        ui.draw.text_elided(r, name, T11, ink, Align::Left, Elide::End);
    }
    fn reorder(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, l: &Lane, o: &Response) {
        if o.drag_started && o.button == MouseButton::Left {
            self.order = Some((l.id, l.kind, l.index, false));
        }
        let Some((id, kind, index, began)) = self.order.filter(|x| x.0 == l.id) else { return };
        ui.cursor(Cursor::Grabbing);
        let y = ui.input.mouse.y;
        let n = s.seq().map_or(0, |q| q.list(kind).len());
        let over = g.lanes.iter().find(|x| x.kind == kind && y >= x.head.y && y < x.head.b()).map(|x| x.index);
        let to = over.unwrap_or(index).min(n.saturating_sub(1));
        let to = if grammar::stepped(ui.input.mods) { if to * 2 >= n { n.saturating_sub(1) } else { 0 } } else { to };
        let copy = grammar::makes_copy(ui.input.mods);
        let label = format!("{} · {}", tr(if copy { "tl.copy" } else { "tl.move" }), l.label());
        let args = if copy { json!({"op": "duplicate", "track": format!("track:{id}")}) } else { json!({"op": "move", "track": format!("track:{id}"), "index": to}) };
        let cancel = ui.input.take(Mods::NONE, Key::Escape);
        if cancel || !o.held {
            let phase = if cancel { EditPhase::Cancel } else { EditPhase::End };
            if began {
                if let Err(e) = s.drag(phase, &label, "track", args) {
                    ui.drag_plate(&e, true);
                }
            }
            if cancel {
                ui.release();
            }
            self.order = None;
            return;
        }
        if began || to != index || copy {
            let r = s.drag(if began { EditPhase::Change } else { EditPhase::Begin }, &label, "track", args);
            self.order = Some((id, kind, index, true));
            let text = format!("{}{} → {}{}", if copy { "+ " } else { "" }, format_args!("{}{}", letter(kind), index + 1), letter(kind), to + 1);
            match r {
                Ok(()) => ui.drag_plate(&text, false),
                Err(e) => ui.drag_plate(&e, true),
            }
        }
    }
    fn resize(&mut self, ui: &mut Ui, s: &Session, g: &Geom, l: &Lane, tv: &mut TrackViews) {
        let t = ui.theme;
        let r = rect(l.head.x, l.head.b() - 3.0, l.head.w, 5.0);
        let id = ui.make_id("height");
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeV);
        ui.node(id, "height", r, Role::Splitter, tr("tl.height").text, |n| {
            n.value(format!("{:.0}", l.head.h));
            n.min_hit = 5.0;
        });
        if o.hovered || o.held {
            let h = ui.draw.hair();
            ui.draw.rect(rect(r.x, l.head.b() - h, r.w, h), if o.held { t.accent } else { t.line_strong });
        }
        let pulled = ui.edge(id, r);
        if pulled != 0.0 || o.double_clicked {
            let sel = s.ids(Kind::Track);
            let ids = if sel.contains(&l.id) { sel } else { vec![l.id] };
            for t in s.seq().into_iter().flat_map(|q| ids.iter().filter_map(|i| q.track(*i))) {
                if o.double_clicked { tv.own_height(ui, t) } else { tv.set_height(ui, t, tv.height(t) + pulled) }
            }
            return;
        }
        if o.drag_started {
            let sel = s.ids(Kind::Track);
            let ids = if sel.contains(&l.id) { sel } else { vec![l.id] };
            let Some(q) = s.seq() else { return };
            let before = ids.iter().filter_map(|i| q.track(*i)).map(|t| (t.id, tv.height(t), tv.own_height_of(t))).collect();
            self.resize = Some((l.id, before, 0.0));
        }
        let Some((rid, before, total)) = &mut self.resize else { return };
        if *rid != l.id {
            return;
        }
        if ui.input.take(Mods::NONE, Key::Escape) {
            let before = std::mem::take(before);
            self.resize = None;
            ui.release();
            // (one that was as high as it comes is so again)
            for (id, _, h) in before {
                if let Some(t) = s.seq().and_then(|q| q.track(id)) {
                    match h {
                        Some(h) => tv.set_height(ui, t, h),
                        None => tv.own_height(ui, t),
                    }
                }
            }
            return;
        }
        if !o.held && !o.dragging {
            self.resize = None;
            return;
        }
        *total += if o.dragging { o.delta.y * if grammar::careful(ui.input.mods) { grammar::FINE } else { 1.0 } } else { 0.0 };
        let d = *total;
        let list = before.clone();
        for (id, h, _) in &list {
            if let Some(t) = s.seq().and_then(|q| q.track(*id)) {
                let want = h + d;
                let want = if grammar::stepped(ui.input.mods) { TrackViews::nearest(want) } else { want };
                tv.set_height(ui, t, want);
            }
        }
        if let Some((_, h, _)) = list.iter().find(|x| x.0 == l.id) {
            let h = s.seq().and_then(|q| q.track(l.id)).map_or(*h, |t| tv.height(t));
            ui.drag_plate(&format!("{h:.0} pt"), false);
        }
        let _ = g;
    }
}
/// Two-point bar without scale.
pub fn small_meter(ui: &mut Ui, r: Rect, l: &Level) {
    let t = ui.theme;
    ui.draw.rect(r, t.bg_scope);
    let pos = |db: f32| r.b() - pn_ui::core::value::meter_pos(db) * r.h;
    let zones = [(-100.0, -18.0, t.meter_lo, t.meter_lo_dim), (-18.0, -6.0, t.meter_mid, t.meter_mid_dim), (-6.0, -1.0, t.meter_hi, t.meter_hi_dim), (-1.0, 6.0, t.meter_clip, t.meter_clip_dim)];
    for (level, full) in [(l.peak, false), (l.rms.min(l.peak), true)] {
        for (lo, hi, c, d) in zones {
            if level > lo {
                let (a, b) = (pos(level.min(hi)), pos(lo));
                if b > a {
                    ui.draw.rect(rect(r.x, a, r.w, b - a), if full { c } else { d });
                }
            }
        }
    }
    if l.hold > -70.0 {
        ui.draw.rect(rect(r.x, ui.draw.snap(pos(l.hold)), r.w, 1.0), t.meter_hold);
    }
}
