//! One strip of the mixer (C-37): a track or the main output.
use super::*;
use pn_base::Id;
use pn_model::{BusRef, Heard, LabelColor, Track};
use crate::params::Params;
use pn_audio::dsp::eq::response_db;
use pn_audio::strip::eq_bands_at;
use pn_ui::prelude::*;
use serde_json::json;

/// What the pass over the strips collects; applied when the collections are done.
pub enum Act {
    Run(&'static str, serde_json::Value),
    /// Mute of a strip, and the command that presses its button: while it plays in a writing mode the automation is pressed instead.
    Mute(Id, String, &'static str, serde_json::Value),
    /// Make a part the subject.
    Sub(Obj),
    /// A control of the strip was pressed: the strip is selected unless it is already.
    Touch(Obj),
    /// The strip's clips get a channel mode.
    Channels(Id, u8),
    Mode(Id, Mode),
    /// Ready to record, or not any more.
    Arm(Id),
    Clear,
}
#[derive(Copy, Clone, PartialEq)]
pub enum Width {
    Compact,
    Normal,
    Wide,
}
impl Width {
    pub fn pt(self) -> f32 {
        [57.0, 84.0, 113.0][self as usize]
    }
}
pub const MAIN_W: f32 = 124.0;
/// Heights of the rows for a panel body of this height.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Rows {
    pub inserts: f32,
    pub fader: f32,
}
impl Rows {
    pub const FIXED: f32 = 20.0 + 18.0 + 30.0 + 34.0 + 22.0 + 20.0;
    pub fn of(body: f32) -> Rows {
        // a low mixer has one insert slot; what is left above the longest fader becomes slots
        let inserts = if body + 28.0 < 320.0 { 20.0 } else { 52.0 };
        let left = body - Self::FIXED - inserts;
        let extra = ((left - 240.0) / 18.0).floor().max(0.0) * 18.0;
        Rows { inserts: inserts + extra, fader: (left - extra).clamp(96.0, 257.0).min(left.max(40.0)) }
    }
    pub fn slots(&self) -> usize {
        (((self.inserts + 2.0) / 18.0) as usize).max(1)
    }
}
/// Vertical positions of the rows of a strip.
pub struct Cells {
    pub name: Rect,
    pub input: Rect,
    pub inserts: Rect,
    pub curve: Rect,
    pub pan: Rect,
    pub msr: Rect,
    pub fader: Rect,
    pub value: Rect,
}
impl Cells {
    pub fn of(r: Rect, rows: &Rows) -> Cells {
        let mut b = r;
        Cells {
            name: b.cut_t(20.0),
            input: b.cut_t(18.0),
            inserts: b.cut_t(rows.inserts),
            curve: b.cut_t(30.0),
            pan: b.cut_t(34.0),
            msr: b.cut_t(22.0),
            fader: b.cut_t(rows.fader),
            value: b.cut_t(20.0),
        }
    }
}
/// Equaliser thumbnails, kept until the bands change.
#[derive(Default)]
pub struct Thumbs(std::collections::HashMap<Id, (Vec<f32>, Vec<f32>)>);
impl Thumbs {
    /// Response in dB at `n` places from 20 Hz to 20 kHz.
    fn curve(&mut self, id: Id, set: &ParamSet, t: Time, n: usize) -> (&[f32], bool) {
        let (bands, on) = eq_bands_at(set, t);
        // switched off it does nothing: a flat line
        let bands = if on { bands } else { Default::default() };
        let key: Vec<f32> = bands.iter().flat_map(|b| [b.kind as u8 as f32, b.freq, b.gain, b.q]).chain([n as f32]).collect();
        let e = self.0.entry(id).or_default();
        if e.0 != key {
            e.1 = (0..n).map(|i| response_db(&bands, 20.0 * 1000f64.powf(i as f64 / (n - 1).max(1) as f64), 48000.0) as f32).collect();
            e.0 = key;
        }
        (&e.1, on)
    }
}
/// Everything strips need besides the session.
pub struct Ctx<'a> {
    pub st: &'a mut State,
    pub thumbs: &'a mut Thumbs,
    pub sub: &'a Selection<Obj>,
    pub acts: Vec<Act>,
    pub width: Width,
    pub rows: Rows,
    /// Scale numbers beside the fader: on the first strip and the main one only.
    pub numbers: bool,
    pub seq: SequenceRef,
    /// What is heard of it (mute and solo of tracks, buses and groups).
    pub heard: Heard,
    /// Selected strips (faders of a selection move together).
    pub chosen: Vec<Obj>,
    /// The playhead: what is automated is shown as it is there.
    pub at: Time,
}
/// The strip as a group with its name: what lies in it is told as of this track or bus (`core::speak`).
fn holds(ui: &mut Ui, label: &str, r: Rect, name: &str) {
    if ui.recording() {
        let said = if name.is_empty() || name == label { label.to_string() } else { format!("{label} {name}") };
        ui.node(pn_ui::prelude::Id::NONE, ("strip", label), r, Role::Group, &said, |_| {});
    }
}
/// A press anywhere on a strip, or by key on a control in it, is for its track.
fn touch(ui: &Ui, r: Rect, o: &Obj, keys: bool, cx: &mut Ctx) {
    if keys || ui.input.pressed.is_some() && ui.over(r) {
        cx.acts.push(Act::Touch(o.clone()));
    }
}
/// A track strip without its background (the item); `lit` = the track is selected.
pub fn track(ui: &mut Ui, s: &mut Session, cx: &mut Ctx, r: Rect, t: &TrackRef, index: usize, lit: bool) {
    let th = ui.theme;
    let o = Obj::Track(t.id);
    let label = format!("A{}", index + 1);
    let addr = format!("track:{label}");
    let cells = Cells::of(r, &cx.rows);
    holds(ui, &label, r, if crate::timeline::automatic_name(&t.name) { "" } else { &t.name });
    ui.push_scope(("strip", label.as_str()));
    let gid = ui.id_of("group");
    ui.group_begin(gid);
    name(ui, cells.name, &t.name, &label, t.label, lit, linked(&cx.seq, t.id));
    let heard = silenced_in(&cx.heard, t);
    let alpha = match heard {
        Some(true) => 0.5,
        Some(false) => 0.72,
        None => 1.0,
    };
    ui.draw.push_alpha(alpha);
    input(ui, cx, cells.input, t);
    inserts(ui, cx, cells.inserts, &o, &addr, &t.afx);
    curve(ui, s, cx, cells.curve, t.id, &addr, &t.audio);
    let mut p = Params::of(s, std::slice::from_ref(&o), true, |d| matches!(d.id, "volume" | "pan" | "pan_depth"));
    if let Some(p) = &mut p {
        panner(ui, s, cx, cells.pan, t.id, &addr, p);
    }
    ui.draw.pop_alpha();
    msr(ui, cx, cells.msr, t, &addr);
    ui.draw.push_alpha(alpha);
    if let Some(mut p) = p {
        fader(ui, s, cx, cells.fader, cells.value, &o, &mut p);
        // (the state of the mixer is out while it is drawn: what is written goes into it)
        std::mem::swap(&mut s.audio, cx.st);
        p.apply(ui, s);
        std::mem::swap(&mut s.audio, cx.st);
    }
    ui.draw.pop_alpha();
    let keys = ui.group_end();
    ui.pop_scope();
    touch(ui, r, &o, keys, cx);
    let _ = th;
}
/// Are its controls linked with those of others: None no, else whether they follow now.
fn linked(q: &Sequence, id: Id) -> Option<bool> {
    let mut l = q.linked.iter().filter(|l| l.members.len() > 1 && l.members.contains(&id)).peekable();
    l.peek()?;
    Some(l.any(|l| !l.off))
}
fn name(ui: &mut Ui, mut r: Rect, text: &str, label: &str, color: LabelColor, lit: bool, linked: Option<bool>) {
    let t = ui.theme;
    ui.draw.rect(r, if lit { t.sel_fill } else { t.bg_header });
    if let Some(on) = linked {
        let b = r.cut_r(14.0);
        ui.draw.icon(b, if on { "link" } else { "unlink" }, 10.0, if lit { t.text_inv } else if on { t.accent } else { t.text_3 });
        let id = ui.make_id("linked");
        ui.node(id, "linked", b, Role::Text, tr("audio.linked").text, |n| {
            n.value(if on { "on" } else { "off" });
        });
    }
    if color != LabelColor::None {
        let c = LABELS[(color as usize - 1) % LABELS.len()].chip(ui.theme);
        ui.draw.rect(rect(r.x, r.y, r.w, 3.0), c);
    }
    let (ink, dim) = if lit { (t.text_inv, t.text_inv) } else { (t.text_1, t.text_3) };
    let mut b = r.inset2(4.0, 0.0);
    b.y += 1.0;
    if text.is_empty() || text == label {
        ui.draw.text_in(b, label, T11.weight(600), ink, Align::Center);
        return;
    }
    let w = ui.draw.text.width(label, N10) + 3.0;
    let n = b.cut_l(w);
    ui.draw.text_in(n, label, N10, dim, Align::Left);
    let tw = ui.draw.text.width(text, T11.weight(600));
    // centred in the strip where it fits, else after the number
    let free = rect(r.x + 4.0, b.y, r.w - 8.0, b.h);
    let c = if tw <= free.w - 2.0 * w { free } else { b };
    ui.draw.text_elided(c, text, T11.weight(600), ink, if tw <= free.w - 2.0 * w { Align::Center } else { Align::Left }, Elide::End);
}
/// Channel mode of the track's clips.
fn input(ui: &mut Ui, cx: &mut Ctx, r: Rect, t: &Track) {
    let modes: Vec<u8> = t.clips.iter().map(|c| c.channel_mode).collect();
    let mut items: Vec<Choice> = channel_choices().to_vec();
    if r.w < 100.0 {
        items.iter_mut().for_each(|c| c.icon = "");
    }
    if r.w < 70.0 {
        // letters that fit, with the words in the menu
        for (c, short) in items.iter_mut().zip(["L R", "L", "R", "M"]) {
            c.sub = c.text;
            c.text = short;
        }
    }
    let mixed = modes.iter().any(|m| *m != modes[0]);
    let cur = modes.first().copied().unwrap_or(0) as usize;
    let other = trf("audio.channel", &[("n", &(cur.saturating_sub(3)).to_string())]);
    if cur > 3 {
        items.push(Choice::new("other", &other));
    }
    let mut i = cur.min(items.len() - 1);
    let b = r.inset2(3.0, 0.0);
    let why = modes.is_empty().then(|| tr("audio.no_clips").text);
    let c = Caption::keyed("channels", tr("audio.channels").text);
    let o = Dropdown::new(c, &items).bare().mixed(mixed).unavailable(why).at(rect(b.x, b.y - 1.0, b.w, 20.0)).show(ui, &mut i);
    if o.changed && i < 4 {
        cx.acts.push(Act::Channels(t.id, i as u8));
    }
}
pub fn fx_name(e: &Effect) -> &'static str {
    if e.kind.starts_with(pn_model::plugins::VST3) && pn_audio::vst3::is_blocked(&e.kind) {
        return tr("audio.blocked_unit").text;
    }
    schemas::audio_fx(&e.kind).map_or_else(|| if pn_model::plugins::hosted(&e.kind) { tr("audio.missing_unit").text } else { "" }, schema_name)
}
pub fn fx_icon(kind: &str) -> &'static str {
    match kind {
        "eq" => "eq",
        "compressor" | "leveler" | "multiband" => "compressor",
        "limiter" => "limiter",
        "gate" | "expander" => "gate",
        "de_esser" => "deesser",
        "reverb" | "delay" => "reverb",
        _ => "plugin",
    }
}
/// Insert slots: effects are objects (GT-1); the item behaviour is the mixer's.
pub fn inserts(ui: &mut Ui, cx: &mut Ctx, r: Rect, o: &Obj, addr: &str, fx: &[Effect]) {
    let t = ui.theme;
    let slots = cx.rows.slots();
    let shown = if fx.len() > slots { slots - 1 } else { fx.len() };
    let slot = |i: usize| rect(r.x + 4.0, r.y + 1.0 + i as f32 * 18.0, r.w - 8.0, 16.0);
    for (i, e) in fx.iter().take(shown).enumerate() {
        let b = slot(i);
        let key = Obj::Fx(0, e.id);
        let lit = cx.sub.contains(&key);
        ui.draw.rrect(b, R2, if lit { t.sel_fill } else { t.bg_raised });
        if !lit {
            ui.rest_outline(b, R2);
        }
        let ink = match (lit, e.enabled) {
            (true, _) => t.text_inv,
            (_, true) => t.text_1,
            _ => t.text_4,
        };
        let mut c = b.inset2(4.0, 0.0);
        let p = c.cut_r(12.0);
        let name = fx_name(e);
        if c.w > 70.0 {
            let ic = c.cut_l(13.0);
            ui.draw.icon(ic, fx_icon(&e.kind), 10.0, if lit { t.text_inv } else { t.text_3 });
        }
        let used = ui.draw.text_elided(c, name, T10, ink, Align::Left, Elide::End);
        if !e.enabled {
            let y = ui.draw.snap(c.cy());
            ui.draw.hline(used.x, y, used.w, ink);
        }
        ui.draw.icon(p, "power", 10.0, if lit { t.text_inv } else if e.enabled { t.text_3 } else { t.text_4 });
        if !e.enabled && lit {
            ui.card_outline(b, R2, true, false);
        }
    }
    for i in shown..slots {
        let b = slot(i);
        let more = i == slots - 1 && fx.len() > slots;
        let id = ui.make_id(("slot", i));
        let resp = ui.interact(b, id, Sense::PART);
        ui.draw.rrect(b, R2, t.bg_well);
        ui.rest_outline(b, R2);
        let text = format!("+{}", fx.len() - shown);
        if more {
            ui.draw.text_in(b, &text, N10, t.text_2, Align::Center);
        } else if resp.hovered {
            ui.draw.icon(b, "plus", 10.0, t.text_2);
        }
        let key = format!("insert.{}", i + 1);
        ui.node(id, &key, b, Role::Button, if more { &text } else { tr("audio.add_insert").text }, |n| {
            // (which of the places)
            n.value((i + 1).to_string()).min_hit = 16.0
        });
        ui.tooltip(&resp, tr("audio.add_insert").text, None, None);
        let list = if more { fx[shown..].to_vec() } else { vec![] };
        if let Some(x) = ui.menu_button(&resp, || insert_menu(&list)) {
            if let Some(f) = x.strip_prefix("open:").and_then(|f| f.parse().ok()) {
                cx.acts.push(Act::Sub(Obj::Fx(0, f)));
            } else if let Some(k) = x.strip_prefix("fx:") {
                cx.acts.push(Act::Run("fx", json!({"op": "add", "target": addr, "type": k, "label": format!("{} · {}", tr("audio.add_insert"), addr.trim_start_matches("track:"))})));
            } else if x == "vst3:scan" {
                cx.acts.push(Act::Run("audio_units", json!({"op": "scan"})));
            }
        }
    }
    if let Some(d) = ui.drop_target::<ObjDrag>(r, |d| matches!(d.0.first(), Some(Obj::Preset(p)) if p.strip_prefix("fx:").is_some_and(|k| schemas::audio_fx(k).is_some()))) {
        if d.over {
            ui.drop_mark(r);
        }
        if d.dropped {
            for x in &d.payload.0 {
                if let Obj::Preset(p) = x {
                    cx.acts.push(Act::Run("fx", json!({"op": "add", "target": addr, "type": p.trim_start_matches("fx:")})));
                }
            }
        }
    }
    let _ = o;
}
/// Every audio effect, by category.
pub fn insert_menu(more: &[Effect]) -> Menu {
    let mut m = Menu::new();
    for e in more {
        m = m.item(&format!("open:{}", e.id), fx_name(e)).icon(fx_icon(&e.kind));
    }
    if !more.is_empty() {
        m = m.sep();
    }
    let mut cats: Vec<&str> = vec![];
    for f in schemas::AUDIO_FX {
        if !cats.contains(&f.category) {
            cats.push(f.category);
        }
    }
    for c in cats {
        m = m.section(crate::params::group_name(c));
        for f in schemas::AUDIO_FX.iter().filter(|f| f.category == c) {
            m = m.item(&format!("fx:{}", f.id), schema_name(f)).icon(fx_icon(f.id));
        }
    }
    if pn_audio::au::available() {
        m = m.sub(tr("audio.units").text, units_menu());
    }
    if pn_audio::vst3::available() {
        m = m.sub(tr("audio.vst3").text, vst3_menu());
    }
    m
}
/// VST3 plug-ins that the scans found, effects by maker, then instruments; and the scan itself.
fn vst3_menu() -> Menu {
    let all = pn_audio::vst3::installed();
    let mut m = Menu::new().section(tr("audio.units_say").text);
    if all.is_empty() {
        m = m.item("vst3:none", tr("audio.vst3_empty").text).unavailable(Some(tr("audio.vst3_none").text));
    }
    for instruments in [false, true] {
        let mut maker = String::new();
        if instruments && all.iter().any(|c| c.instrument()) {
            m = m.sep().section(tr("audio.vst3_instruments").text);
        }
        for c in all.iter().filter(|c| c.instrument() == instruments) {
            if !instruments && c.vendor != maker {
                maker = c.vendor.clone();
                m = m.section(&maker);
            }
            m = m.item(&format!("fx:{}", c.effect()), &c.name).icon("plugin");
        }
    }
    m.sep().item("vst3:scan", tr("audio.vst3_scan").text).icon("refresh")
}
/// Installed Audio Units by maker.
fn units_menu() -> Menu {
    static L: std::sync::OnceLock<Vec<pn_audio::au::Component>> = std::sync::OnceLock::new();
    // said where one is chosen
    let mut m = Menu::new().section(tr("audio.units_say").text);
    let mut maker = "";
    for c in L.get_or_init(pn_audio::au::installed) {
        if c.maker != maker {
            maker = &c.maker;
            m = m.section(maker);
        }
        m = m.item(&format!("fx:{}{}", pn_model::plugins::AU, c.id), &c.name).icon("plugin");
    }
    m
}
/// Looks at the VST3 folders again, in the background (each new bundle opens in a helper of its own).
pub fn scan(s: &mut Session, ui: &mut Ui) {
    let label = tr("audio.vst3_scan").text.to_string();
    crate::verbs::media::background(s, ui, &label, "plugin", "audio_units", serde_json::json!({"op": "scan"}));
}
/// Adds an effect; a plug-in that nobody has looked at is opened in its helper first, in the background.
pub fn add_effect(s: &mut Session, ui: &mut Ui, args: serde_json::Value) {
    let new = args["type"].as_str().is_some_and(|k| pn_model::plugins::hosted(k) && pn_model::plugins::find(k).is_none());
    if new {
        let label = tr("audio.add_insert").text.to_string();
        crate::verbs::media::background(s, ui, &label, "plugin", "fx", args);
    } else {
        s.run(ui, "fx", args);
    }
}
/// Places of the visible insert slots of a strip, for the collection of effects.
pub fn slot_rects(r: Rect, rows: &Rows, n: usize) -> Vec<Rect> {
    let slots = rows.slots();
    let shown = if n > slots { slots - 1 } else { n };
    let c = Cells::of(r, rows).inserts;
    (0..shown).map(|i| rect(c.x + 4.0, c.y + 1.0 + i as f32 * 18.0, c.w - 8.0, 16.0)).collect()
}
/// Mini equaliser curve and gain-reduction bar.
pub fn curve(ui: &mut Ui, s: &Session, cx: &mut Ctx, r: Rect, id: Id, addr: &str, set: &ParamSet) {
    let t = ui.theme;
    let c = rect(r.x + 4.0, r.y + 3.0, r.w - 8.0, 16.0);
    let g = rect(r.x + 4.0, r.y + 22.0, r.w - 8.0, 4.0);
    let eq = format!("{addr}.eq");
    let cid = ui.make_id("eq");
    let o = ui.interact(rect(c.x, c.y - 2.0, c.w, 20.0), cid, Sense::PART);
    let n = (c.w as usize / 2).max(8);
    let (y, on) = cx.thumbs.curve(id, set, s.f.t, n);
    let pts: Vec<Vec2> = y.iter().enumerate().map(|(i, d)| vec2(c.x + c.w * i as f32 / (n - 1) as f32, (c.cy() - d / 18.0 * c.h * 0.5).clamp(c.y + 0.5, c.b() - 0.5))).collect();
    let subject = ui.subject() == eq;
    ui.draw.rrect(c, R2, t.bg_well);
    let hair = ui.draw.hair();
    ui.draw.hline(c.x, c.cy(), c.w, t.grat_2);
    ui.draw.push_clip(c);
    ui.draw.polyline(&pts, if on { 1.0 } else { hair }, if on { t.text_1 } else { t.text_4 }, false);
    ui.draw.pop_clip();
    if subject || o.hovered {
        ui.draw.stroke(c, R2, 1.0, if subject { t.sel_edge } else { t.line_strong });
    } else {
        ui.rest_outline(c, R2);
    }
    ui.node(cid, "eq", rect(c.x, c.y - 2.0, c.w, 20.0), Role::Button, tr("audio.eq").text, |x| {
        x.value(if on { "on" } else { "off" });
        x.addr = eq.clone();
        x.flag(Flags::SELECTED, subject);
    });
    ui.tooltip(&o, tr("audio.eq").text, None, None);
    if o.pressed || o.clicked {
        cx.acts.push(Act::Sub(Obj::Param(eq.as_str().into())));
    }
    let l = cx.st.levels(id).map_or((0.0, 0.0), |l| (l.reduction(), l.held));
    let cad = format!("{addr}.compressor");
    let gid = ui.make_id("gr");
    let o = ui.interact(rect(g.x, g.y - 2.0, g.w, g.h + 4.0), gid, Sense::PART);
    let subject = ui.subject() == cad;
    ui.draw.rect(g, t.bg_well);
    let w = |d: f32| (d / 24.0).clamp(0.0, 1.0) * g.w;
    if l.0 > 0.05 {
        ui.draw.rect(rect(g.r() - w(l.0), g.y, w(l.0), g.h), t.meter_hi);
    }
    if l.1 > 0.05 {
        ui.draw.rect(rect(g.r() - w(l.1), g.y, 1.0, g.h), t.meter_hold);
    }
    if subject || o.hovered {
        ui.draw.stroke(g, 0.0, hair, if subject { t.sel_edge } else { t.line_strong });
    }
    ui.node(gid, "reduction", g, Role::Meter, tr("audio.gr").text, |x| {
        x.value(num!("{:.1} dB", l.0));
        x.addr = cad.clone();
        x.min_hit = 4.0;
    });
    ui.tooltip(&o, tr("audio.gr").text, None, Some(&format!("{} dB", db_text(-l.0, 1))));
    if o.pressed || o.clicked {
        cx.acts.push(Act::Sub(Obj::Param(cad.as_str().into())));
    }
}
pub fn pan_text(v: f32) -> String {
    let n = v.abs().round();
    if n == 0.0 { "C".into() } else { format!("{} {n}", if v < 0.0 { "L" } else { "R" }) }
}
/// The knob, or (in an output of more than two channels) the room.
fn panner(ui: &mut Ui, s: &mut Session, cx: &mut Ctx, r: Rect, id: Id, addr: &str, p: &mut Params) {
    let Some(q) = s.seq().filter(|q| q.placed(id)).cloned() else { return pan(ui, r, p) };
    let name = s.name(&strip_obj(&q, id));
    let side = 30.0f32.min(r.h - 4.0);
    let b = rect(r.cx() - (side * 0.5).floor(), r.cy() - (side * 0.5).floor(), side, side);
    // (the state of the mixer is out while it is drawn: what is written goes into it)
    std::mem::swap(&mut s.audio, cx.st);
    super::surround::pad(ui, s, b, q.goes_into(id), addr, &name, p, true);
    std::mem::swap(&mut s.audio, cx.st);
}
fn pan(ui: &mut Ui, r: Rect, p: &mut Params) {
    let Some(i) = p.index("pan") else { return };
    let acts = {
        let d = p.desc(i);
        let v = p.value(i);
        let b = r.inset2(4.0, 2.0);
        ui.param_frame(b, &d, &v, |ui, c| {
            let t = ui.theme;
            let wide = b.w >= 70.0;
            let k = if wide { rect(b.x + 4.0, b.y + 2.0, 26.0, 26.0) } else { rect(b.x, b.y + 2.0, 26.0, 26.0) };
            ui.param_knob(k, &d, &v, c);
            let mut n = rect(k.r() + 3.0, b.cy() - 8.0, b.r() - k.r() - 3.0, 16.0);
            if v.key != KeyState::None && wide {
                let m = n.cut_r(12.0);
                ui.param_key(m, &v, c);
            }
            if c.subject {
                ui.draw.rrect(n, R2, t.bg_sel);
            }
            let mut text = pan_text(v.v[0]);
            if !wide {
                text.retain(|c| c != ' ');
                n = rect(n.x - 3.0, n.y, n.w + 7.0, n.h);
            }
            // the number field answers to typing; the words say what it means
            ui.draw.text_in(n, &text, N10, if v.v[0] == 0.0 { t.text_3 } else { t.text_1 }, if wide { Align::Left } else { Align::Center });
        })
    };
    for a in acts {
        p.push("pan", a);
    }
}
fn msr(ui: &mut Ui, cx: &mut Ctx, r: Rect, t: &Track, addr: &str) {
    let th = ui.theme;
    let w = ((r.w - 8.0 - 4.0) / 3.0).min(22.0).floor();
    let x0 = r.cx() - (w * 3.0 + 4.0) * 0.5;
    let b = |i: f32| rect((x0 + i * (w + 2.0)).round(), r.y + 2.0, w, 18.0);
    let set = |k: &str, on: bool, label: &str| Act::Run("track", json!({"op": "set", "track": addr, "values": {k: on}, "label": format!("{label} · {}", addr.trim_start_matches("track:"))}));
    let m = IconButton::letter("M", Caption::keyed("mute", tr("audio.mute").text)).on(t.muted || t.audio.float(schemas::track_audio(), "mute", cx.at) > 0.5).tint(th.warn).at(b(0.0)).show(ui);
    if m.clicked {
        if let Act::Run(tool, v) = set("muted", !t.muted, tr(if t.muted { "tl.unmute" } else { "tl.mute" }).text) {
            cx.acts.push(Act::Mute(t.id, addr.to_string(), tool, v));
        }
    }
    let o = IconButton::letter("S", Caption::keyed("solo", tr("audio.solo").text)).on(t.solo).tint(th.accent).at(b(1.0)).show(ui);
    if o.clicked {
        cx.acts.push(set("solo", !t.solo, tr("audio.solo").text));
    }
    let why = t.locked.then(|| tr("tl.locked").text);
    let armed = cx.st.voice.armed.iter().any(|x| x.track == t.id);
    if IconButton::letter("R", Caption::keyed("arm", tr("audio.arm").text)).on(armed).tint(th.err).unavailable(why).at(b(2.0)).show(ui).clicked {
        cx.acts.push(Act::Arm(t.id));
    }
}
/// Scale numbers beside a fader.
const MARKS: [f32; 9] = [12.0, 6.0, 0.0, -5.0, -10.0, -20.0, -30.0, -40.0, -60.0];
/// Fader, meter, number, automation badge and peak.
pub fn fader(ui: &mut Ui, s: &mut Session, cx: &mut Ctx, r: Rect, row: Rect, o: &Obj, p: &mut Params) {
    let t = ui.theme;
    let id = strip_id(o).unwrap_or(0);
    let Some(i) = p.index("volume") else { return };
    let mut b = r.inset2(4.0, 1.0);
    let main = id == 0;
    let labels = cx.width != Width::Compact || main;
    let numbers = labels && cx.numbers;
    let scale_w = if numbers { 18.0 } else if cx.width == Width::Wide { 10.0 } else { 0.0 };
    let lab = b.cut_l(scale_w);
    let f = b.cut_l(if labels { 31.0 } else { 28.0 });
    b.cut_l(2.0);
    let mode = cx.st.mode(id);
    let writing = cx.st.writer.writing(id);
    let mut acts = {
        let mut d = p.desc(i);
        d.scale = Scale::Fader;
        // the whole law: the bottom of the travel is silence
        d.smin = pn_ui::core::value::FADER_MIN;
        d.decimals = Some(1);
        let v = p.value(i);
        let frame = rect(f.x, f.y, f.w, row.b() - f.y);
        ui.param_frame(frame, &d, &v, |ui, c| {
            let cap = 34f32.min(f.h * 0.4);
            let (top, h) = (f.y + cap * 0.5, (f.h - cap).max(1.0));
            if numbers {
                let mut last = f32::MIN;
                for m in MARKS {
                    let y = top + (1.0 - Scale::Fader.to_unit(m, d.smin, d.smax)) * h;
                    if y - last < 11.0 {
                        continue;
                    }
                    last = y;
                    let n = if m > 0.0 { format!("+{m:.0}") } else { db_text(m, 0) };
                    ui.draw.text_in(rect(lab.x - 6.0, y - 7.0, lab.w + 6.0, 14.0), &n, N10, if m == 0.0 { t.text_2 } else { t.text_3 }, Align::Right);
                }
            }
            ui.param_fader(f, &d, &v, c);
            let cell = rect(r.x + 4.0, row.y + 1.0, if r.w > 70.0 { 42.0 } else { 34.0 }, 18.0);
            if c.subject {
                ui.draw.rrect(cell, R2, t.bg_sel);
            }
            ui.param_number(cell, &d, &v, c, N11, Align::Left);
        })
    };
    // strips of a selection move together, by the same number of dB
    let many: Vec<String> = if cx.chosen.len() > 1 && cx.chosen.contains(o) { cx.chosen.iter().map(|o| s.addr(o)).collect() } else { vec![] };
    let key = ui.id_of("volume.start");
    let v0 = p.v("volume")[0];
    acts.retain(|a| match a {
        ParamAct::Set { v, phase, .. } => {
            if phase.starts() && *phase != EditPhase::Once {
                *ui.state::<f32>(key) = v0;
            }
            let start = *ui.state::<f32>(key);
            let name = tr("audio.fader").text;
            if s.toggles.automation && s.f.playing && mode == Mode::Trim && *phase != EditPhase::Once {
                cx.st.writer.trim_to(s, ui, id, "volume", v[0] - start, *phase);
                return false;
            }
            if s.toggles.automation && s.f.playing && mode != Mode::Read && *phase != EditPhase::Once {
                let latch = matches!(mode, Mode::Latch | Mode::Write);
                cx.st.writer.move_to(s, ui, id, "volume", v[0], *phase, latch);
                return false;
            }
            if many.is_empty() {
                return true;
            }
            let val = if *phase == EditPhase::Once { json!(v[0]) } else { json!({"add": v[0] - start}) };
            s.set(ui, *phase, name, "param_set", json!({"targets": many, "values": {"volume": val}, "at": "playhead"}));
            false
        }
        _ => true,
    });
    for a in acts {
        p.push("volume", a);
    }
    // meter
    let lv = if main { cx.st.bars() } else { cx.st.levels_mut(id).levels().to_vec() };
    let m = if main {
        let (n, gap) = (lv.len() as f32, if lv.len() > 2 { 1.0 } else { 2.0 });
        let room = (b.w - 18.0 - 14.0 - 2.0) / n;
        let wide = if n > 2.0 { (room - gap).clamp(3.0, 14.0) } else { room.clamp(6.0, 14.0) };
        let lufs = cx.st.loudness;
        let target = Some(super::loud::target(s).0);
        let m = Meter::new(Caption::keyed("meter", tr("panel.meters").text), &lv).bar(wide.floor(), gap).scale();
        m.lufs(pn_ui::prelude::Loudness { momentary: lufs.momentary, short: lufs.short_term, target }).show(ui, rect(b.x, b.y, b.w, b.h))
    } else if cx.width == Width::Wide && numbers {
        Meter::new(Caption::keyed("meter", tr("panel.meters").text), &lv).bar(8.0, 1.0).scale().show(ui, rect(b.r() - 36.0, b.y, 36.0, b.h))
    } else {
        let w = 17.0f32.min(b.w);
        Meter::new(Caption::keyed("meter", tr("panel.meters").text), &lv).bar(((w - 1.0) / 2.0).floor(), 1.0).show(ui, rect(b.r() - w, b.y, w, b.h))
    };
    if m.clicked {
        cx.acts.push(Act::Clear);
    }
    // value row: number (in the frame above), badge, peak
    let peak = lv.iter().map(|l| l.hold).fold(-120.0f32, f32::max);
    let over = lv.iter().any(|l| l.over);
    let x = rect(row.r() - 30.0, row.y, 27.0, row.h);
    if r.w > 70.0 {
        let txt = if peak <= -10.0 { db_text(peak, 0) } else { db_text(peak, 1) };
        ui.draw.text_in(x, &txt, N10, if over || peak >= 0.0 { t.err } else { t.text_3 }, Align::Right);
    }
    let animated = p.value(i).key != KeyState::None;
    if s.toggles.automation || mode != Mode::Read || animated {
        let bx = if r.w > 70.0 { rect(r.x + 46.0, row.cy() - 7.0, 12.0, 14.0) } else { rect(row.r() - 15.0, row.cy() - 7.0, 12.0, 14.0) };
        badge(ui, cx, bx, id, mode, writing);
    }
}
/// Automation mode: a click opens the four modes.
fn badge(ui: &mut Ui, cx: &mut Ctx, r: Rect, id: Id, mode: Mode, writing: bool) {
    let t = ui.theme;
    let bid = ui.make_id("automation");
    let o = ui.interact(r, bid, Sense::PART);
    if o.hovered {
        ui.draw.rrect(r, R2, t.bg_hover);
    }
    ui.draw.icon(r, "automation", 10.0, if writing { t.err } else if mode == Mode::Read { t.text_3 } else { t.text_1 });
    ui.node(bid, "automation", r, Role::Button, tr("audio.mode").text, |n| {
        n.value(mode.name());
        n.min_hit = 12.0;
    });
    ui.tooltip(&o, tr("audio.mode").text, None, Some(mode.name()));
    let items = Mode::ALL.map(|m| Choice::new(m.id(), m.name()));
    if let Some(x) = ui.menu_button(&o, || Menu::choices(&items, Some(mode as usize))) {
        if let Some(m) = Mode::ALL.into_iter().find(|m| m.id() == x) {
            cx.acts.push(Act::Mode(id, m));
        }
    }
}
/// A bus: like a track, its output where a track has its channels.
pub fn bus(ui: &mut Ui, s: &mut Session, cx: &mut Ctx, r: Rect, b: &BusRef, index: usize, lit: bool) {
    let o = Obj::Bus(b.id);
    let label = format!("B{}", index + 1);
    let addr = format!("bus:{}", b.id);
    let cells = Cells::of(r, &cx.rows);
    holds(ui, &label, r, &b.name);
    ui.push_scope(("strip", label.as_str()));
    let gid = ui.id_of("group");
    ui.group_begin(gid);
    name(ui, cells.name, &b.name, &label, b.label, lit, linked(&cx.seq, b.id));
    let heard = cx.heard.sounds(b.id);
    let alpha = if b.muted { 0.5 } else if heard { 1.0 } else { 0.72 };
    ui.draw.push_alpha(alpha);
    let i = cells.input.inset2(3.0, 0.0);
    if let Some(v) = super::routing::output(ui, &cx.seq.clone(), b.id, rect(i.x, i.y - 1.0, i.w, 20.0), true) {
        cx.acts.push(Act::Run("param_set", json!({"target": addr, "values": {"output": v}})));
    }
    inserts(ui, cx, cells.inserts, &o, &addr, &b.afx);
    curve(ui, s, cx, cells.curve, b.id, &addr, &b.audio);
    let mut p = Params::of(s, std::slice::from_ref(&o), true, |d| matches!(d.id, "volume" | "pan" | "pan_depth"));
    if let Some(p) = &mut p {
        panner(ui, s, cx, cells.pan, b.id, &addr, p);
    }
    ui.draw.pop_alpha();
    let th = ui.theme;
    let w = ((cells.msr.w - 8.0 - 2.0) / 2.0).min(22.0).floor();
    let x0 = cells.msr.cx() - w - 1.0;
    let at = |i: f32| rect((x0 + i * (w + 2.0)).round(), cells.msr.y + 2.0, w, 18.0);
    let set = |k: &str, on: bool, label: &str| Act::Run("audio_bus", json!({"op": "set", "bus": addr, "values": {k: on}, "label": format!("{label} · {}", b.name)}));
    if IconButton::letter("M", Caption::keyed("mute", tr("audio.mute").text)).on(b.muted || b.audio.float(schemas::track_audio(), "mute", cx.at) > 0.5).tint(th.warn).at(at(0.0)).show(ui).clicked {
        if let Act::Run(tool, v) = set("muted", !b.muted, tr(if b.muted { "tl.unmute" } else { "tl.mute" }).text) {
            cx.acts.push(Act::Mute(b.id, addr.to_string(), tool, v));
        }
    }
    if IconButton::letter("S", Caption::keyed("solo", tr("audio.solo").text)).on(b.solo).tint(th.accent).at(at(1.0)).show(ui).clicked {
        cx.acts.push(set("solo", !b.solo, tr("audio.solo").text));
    }
    ui.draw.push_alpha(alpha);
    if let Some(mut p) = p {
        fader(ui, s, cx, cells.fader, cells.value, &o, &mut p);
        // (the state of the mixer is out while it is drawn: what is written goes into it)
        std::mem::swap(&mut s.audio, cx.st);
        p.apply(ui, s);
        std::mem::swap(&mut s.audio, cx.st);
    }
    ui.draw.pop_alpha();
    let keys = ui.group_end();
    ui.pop_scope();
    touch(ui, r, &o, keys, cx);
}
/// The main output (pinned at the right).
pub fn main(ui: &mut Ui, s: &mut Session, cx: &mut Ctx, r: Rect, lit: bool) {
    let t = ui.theme;
    let q = cx.seq.clone();
    let o = MAIN;
    let c = Cells::of(r, &cx.rows);
    if ui.recording() {
        ui.node(pn_ui::prelude::Id::NONE, ("strip", "main"), r, Role::Group, tr("audio.main").text, |_| {});
    }
    ui.push_scope(("strip", "main"));
    let gid = ui.id_of("group");
    ui.group_begin(gid);
    ui.draw.rect(c.name, if lit { t.sel_fill } else { t.bg_header });
    let drawn = ui.draw.text_in(c.name, tr("audio.main").text, T11.weight(600), if lit { t.text_inv } else if q.master_muted { t.text_4 } else { t.text_1 }, Align::Center);
    if q.master_muted {
        let y = ui.draw.snap(drawn.cy());
        ui.draw.hline(drawn.x, y, drawn.w, if lit { t.text_inv } else { t.text_4 });
    }
    // a way of listening that is not the usual one is never forgotten
    if let Some(words) = super::listening_words(s) {
        let b = rect(c.name.x + 4.0, c.name.y, 60.0, c.name.h);
        ui.draw.text_elided(b, &words, T10.weight(600), t.warn, Align::Left, Elide::End);
    }
    ui.draw.push_alpha(if q.master_muted { 0.5 } else { 1.0 });
    // I, S and TP are always in view
    let (target, limit) = super::loud::target(s);
    let l = cx.st.loudness;
    let tp = cx.st.main.ch.iter().filter_map(|c| c.level.true_peak).fold(-120.0f32, f32::max);
    let line = |ui: &mut Ui, r: Rect, k: &str, v: f32, unit: &str, c: Color| {
        let b = r.inset2(6.0, 0.0);
        ui.draw.text_in(b, k, T10, t.text_3, Align::Left);
        let u = ui.draw.text.width(unit, T10);
        ui.draw.text_in(b, unit, T10, t.text_3, Align::Right);
        // not measured: as in the Loudness panel (C-38)
        let (txt, c) = if v <= -70.0 { ("—".to_string(), t.text_3) } else { (db_text(v, 1), c) };
        ui.draw.text_in(rect(b.x, b.y, b.w - u - 4.0, b.h), &txt, N11, c, Align::Right);
    };
    let integrated = cx.st.loud.integrated(&cx.st.loudness);
    line(ui, c.input, "I", integrated, "LUFS", super::loud::color(t, integrated, target));
    inserts(ui, cx, c.inserts, &o, "master", &q.master_fx);
    curve(ui, s, cx, c.curve, 0, "master", &q.master);
    let mut pn = c.pan;
    let top = pn.cut_t(17.0);
    line(ui, top, "S", l.short_term, "LUFS", t.text_1);
    line(ui, pn, "TP", tp, "dBTP", if tp > limit { t.err } else { t.text_1 });
    let mut p = Params::of(s, std::slice::from_ref(&o), true, |d| matches!(d.id, "volume" | "lim_on" | "lim_ceiling"));
    if let Some(p) = &mut p {
        limiter(ui, cx, c.msr, p);
    }
    if let Some(mut p) = p {
        fader(ui, s, cx, c.fader, rect(c.value.x, c.value.y, 80.0, c.value.h), &o, &mut p);
        // (the state of the mixer is out while it is drawn: what is written goes into it)
        std::mem::swap(&mut s.audio, cx.st);
        p.apply(ui, s);
        std::mem::swap(&mut s.audio, cx.st);
    }
    let m = cx.st.monitor;
    let v = rect(c.value.r() - 46.0, c.value.y + 1.0, 46.0, 18.0);
    if IconButton::new("volume_low", Caption::keyed("dim", tr("mixer.dim").text)).small().on(m.dim).at(rect(v.x + 2.0, v.y, 20.0, 18.0)).show(ui).clicked {
        cx.acts.push(Act::Run("audio_monitor", json!({"op": "set", "dim": if m.dim { 0.0 } else { super::Monitor::DIM }})));
    }
    IconButton::cmd("audio.monitorMute").small().on(m.mute).at(rect(v.x + 24.0, v.y, 20.0, 18.0)).show(ui);
    ui.draw.pop_alpha();
    let keys = ui.group_end();
    ui.pop_scope();
    touch(ui, r, &o, keys, cx);
}
/// "−1.0 dBTP" and the limiter's gain reduction.
fn limiter(ui: &mut Ui, cx: &mut Ctx, r: Rect, p: &mut Params) {
    let t = ui.theme;
    let mut b = r.inset2(4.0, 2.0);
    let on = p.v("lim_on")[0] > 0.5;
    let x = b.cut_l(20.0);
    if IconButton::new("limiter", Caption::keyed("limiter", tr("audio.limiter").text)).small().on(on).at(rect(x.x, x.y, 20.0, 18.0)).show(ui).clicked {
        p.edit("lim_on", [!on as u32 as f32, 0.0, 0.0, 0.0], EditPhase::Once);
    }
    let Some(i) = p.index("lim_ceiling") else { return };
    let n = b.cut_l(66.0);
    let acts = {
        let mut d = p.desc(i);
        d.decimals = Some(1);
        let v = p.value(i);
        let acts = ui.param_frame(n, &d, &v, |ui, c| {
            let mut m = n;
            let u = m.cut_r(31.0);
            if c.subject {
                ui.draw.rrect(n, R2, t.bg_sel);
            }
            // (off: dimmer, and read all the same)
            ui.draw.push_alpha(if on { 1.0 } else { 0.75 });
            ui.param_number(m, &d, &v, c, N10, Align::Right);
            ui.draw.pop_alpha();
            ui.draw.text_in(u, " dBTP", T10, t.text_3, Align::Left);
        });
        acts
    };
    for a in acts {
        p.push("lim_ceiling", a);
    }
    let g = rect(b.x + 2.0, b.cy() - 2.0, b.w - 2.0, 4.0);
    ui.draw.rect(g, t.bg_well);
    let l = cx.st.main.limit;
    let w = (l / 12.0).clamp(0.0, 1.0) * g.w;
    if w > 0.2 {
        ui.draw.rect(rect(g.r() - w, g.y, w, g.h), t.meter_hi);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_fill_the_panel() {
        // AU4 at the three sizes of the specification, header 28 taken off
        for (au4, fader, slots) in [(288.0, 96.0, 1), (398.0, 174.0, 3)] {
            let r = Rows::of(au4 - 28.0);
            assert_eq!((r.fader, r.slots()), (fader, slots), "{au4}");
            assert!(Rows::FIXED + r.inserts + r.fader <= au4 - 28.0);
        }
        let r = Rows::of(480.0 - 28.0);
        assert!(r.fader >= 240.0 && Rows::FIXED + r.inserts + r.fader <= 452.0);
        // a taller mixer gets more slots, not longer faders
        assert!(Rows::of(600.0 - 28.0).slots() > 3);
        assert!(Rows::of(120.0).fader > 0.0);
    }
    #[test]
    fn words_for_pan_and_level() {
        assert_eq!((pan_text(0.0).as_str(), pan_text(-35.0).as_str(), pan_text(100.0).as_str()), ("C", "L 35", "R 100"));
        assert_eq!((db_text(-120.0, 1).as_str(), db_text(-3.04, 1).as_str(), db_text(4.0, 1).as_str()), ("−∞", "−3.0", "4.0"));
    }
}
