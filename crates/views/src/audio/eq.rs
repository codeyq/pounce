//! Equaliser (C-48): six bands on their response, the spectrum behind. The same editor serves strips and the equaliser effect of clips.
use super::*;
use pn_base::Id;
use crate::params::Params;
use pn_audio::analysis::spectrum::Analyzer;
pub(super) use pn_audio::dsp::eq::{Band, BandKind};
use pn_audio::dsp::eq::response_db;
use pn_audio::{Mixer, RenderOpts};
use pn_ui::core::value::DragSpec;
use pn_ui::prelude::*;
use serde_json::{Map, json};
use std::sync::{Arc, Mutex};

pub const STRINGS: &[Entry] = &[
    ("eq.band", "Band {n}", "频段 {n}"),
    ("eq.type", "Type", "类型"),
    ("eq.freq", "Frequency", "频率"),
    ("eq.gain", "Gain", "增益"),
    ("eq.slope", "Slope", "斜率"),
];
pub(super) const RATE: f64 = 48000.0;
/// dB of the canvas above and below 0.
pub(super) const SPAN: f32 = 18.0;
pub fn x_of(r: Rect, f: f32) -> f32 {
    r.x + r.w * ((f.max(1.0) / 20.0).ln() / 1000f32.ln())
}
pub fn f_of(r: Rect, x: f32) -> f32 {
    20.0 * 1000f32.powf((x - r.x) / r.w)
}
pub fn y_of(r: Rect, db: f32) -> f32 {
    r.cy() - db / SPAN * r.h * 0.5
}
/// Octaves between the −3 dB points.
pub fn octaves(q: f32) -> f32 {
    2.0 * (1.0 / (2.0 * q.max(0.01))).asinh() / std::f32::consts::LN_2
}
pub fn q_of(oct: f32) -> f32 {
    1.0 / (2.0 * (std::f32::consts::LN_2 * 0.5 * oct.max(0.01)).sinh())
}
/// Bands whose gain is a height; the others sit on the 0 dB line.
pub(super) fn has_gain(k: BandKind) -> bool {
    matches!(k, BandKind::LowShelf | BandKind::Bell | BandKind::HighShelf)
}
pub fn is_cut(k: BandKind) -> bool {
    matches!(k, BandKind::LowCut | BandKind::HighCut)
}
/// The gain of a cut band is its slope in dB per octave.
pub fn slope(gain: f32) -> usize {
    pn_audio::dsp::eq::cut_order(gain) * 6
}
pub(super) fn ids(i: usize) -> [String; 4] {
    ["type", "freq", "gain", "q"].map(|x| format!("eq{}_{x}", i + 1))
}
/// Bands as the parameters say.
pub fn bands(p: &Params) -> [Band; 6] {
    std::array::from_fn(|i| {
        let [t, f, g, q] = ids(i);
        Band { kind: BandKind::from_index(p.v(&t)[0].round() as i32), freq: p.v(&f)[0], gain: p.v(&g)[0], q: p.v(&q)[0] }
    })
}
/// Third-octave frequencies, steps of the modifier.
pub(super) fn third(f: f32) -> f32 {
    1000.0 * 2f32.powf(((f / 1000.0).log2() * 3.0).round() / 3.0)
}
/// "Band 3", its name everywhere.
pub fn band_name(i: usize) -> String {
    trf("eq.band", &[("n", &(i + 1).to_string())])
}
/// What a drag moves: the bands at its start, and the free ones that take copies of them (none: there are too few).
#[derive(Clone, Default)]
struct Drag {
    start: Vec<(usize, Band)>,
    free: Option<Vec<usize>>,
    began: bool,
}
/// The canvas. `addr` is the owner's address, `on` false = bypassed.
pub fn canvas(ui: &mut Ui, s: &mut Session, r: Rect, addr: &str, p: &mut Params, on: bool, strip: Option<Id>) {
    // (signals are judged here)
    ui.picture_well(r, |ui| canvas_drawn(ui, s, r, addr, p, on, strip))
}
fn canvas_drawn(ui: &mut Ui, s: &mut Session, r: Rect, addr: &str, p: &mut Params, on: bool, strip: Option<Id>) {
    let t = ui.theme;
    let hair = ui.draw.hair();
    let sec = format!("{addr}.eq");
    let b = bands(p);
    ui.push_scope("eq");
    ui.draw.rect(r, t.bg_well);
    ui.draw.push_clip(r);
    // spectrum, 85 dB high
    if let Some(id) = strip {
        let got = spectrum(ui, s, id);
        let y = |d: f32| r.b() - ((d + 85.0) / 85.0).clamp(0.0, 1.0) * r.h;
        if let Some(g) = got {
            let step = r.w / g.post.len() as f32;
            let top: Vec<(f32, f32)> = g.post.iter().map(|d| (y(*d), r.b())).collect();
            ui.draw.area(r.x + step * 0.5, step, &top, t.spec_fill);
            let line: Vec<Vec2> = g.pre.iter().enumerate().map(|(i, d)| vec2(r.x + step * (i as f32 + 0.5), y(*d))).collect();
            ui.draw.polyline(&line, 1.0, t.grat_1, false);
        }
    }
    for f in [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0f32] {
        let x = ui.draw.snap(x_of(r, f));
        ui.draw.vline(x, r.y, r.h, t.grat_2);
        let n = if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") };
        ui.draw.text_in(rect(x + 2.0, r.b() - 14.0, 30.0, 14.0), &n, N10, t.grat_text, Align::Left);
    }
    for k in 1..6 {
        let d = k as f32 * 6.0 - 18.0;
        ui.draw.hline(r.x, y_of(r, d), r.w, if d == 0.0 { t.grat_1 } else { t.grat_2 });
        if d != 0.0 {
            ui.draw.text_in(rect(r.r() - 26.0, y_of(r, d) - 7.0, 24.0, 14.0), &db_text(d, 0), N10, t.grat_text, Align::Right);
        }
    }
    // response
    let n = (r.w / 2.0).ceil().max(16.0) as usize;
    let fx = |i: usize| f_of(r, r.x + r.w * i as f32 / (n - 1) as f32) as f64;
    let total: Vec<f32> = (0..n).map(|i| response_db(&b, fx(i), RATE) as f32).collect();
    let pts: Vec<Vec2> = total.iter().enumerate().map(|(i, d)| vec2(r.x + r.w * i as f32 / (n - 1) as f32, y_of(r, *d))).collect();
    let mid = y_of(r, 0.0);
    let fill: Vec<(f32, f32)> = pts.iter().map(|p| (p.y.min(mid), p.y.max(mid))).collect();
    ui.draw.area(r.x, r.w / (n - 1) as f32, &fill, t.resp_fill.alpha(0.7));
    for (i, x) in b.iter().enumerate().filter(|x| x.1.kind != BandKind::Off) {
        let one: Vec<Vec2> = (0..n).map(|k| vec2(pts[k].x, y_of(r, x.mag_db(fx(k), RATE) as f32))).collect();
        ui.draw.polyline(&one, hair, t.text_3.alpha(0.45), false);
        let _ = i;
    }
    ui.draw.polyline(&pts, 1.5, if on { t.text_1 } else { t.text_4 }, false);
    ui.draw.pop_clip();
    if !on {
        ui.draw.text_in(rect(r.x + 8.0, r.y + 4.0, r.w - 16.0, 16.0), tr("ui.group_off").text, T10, t.text_4, Align::Left);
    }
    // points
    let owner: Arc<str> = sec.as_str().into();
    let key = |i: usize| Obj::Point(owner.clone(), i as u32);
    let order: Vec<Obj> = (0..6).map(key).collect();
    let mut sub = std::mem::take(&mut s.sub);
    let range = |a: &Obj, z: &Obj| -> Vec<Obj> {
        let f = |o: &Obj| order.iter().position(|x| x == o).unwrap_or(0);
        let (a, z) = (f(a).min(f(z)), f(a).max(f(z)));
        order[a..=z].to_vec()
    };
    let of = s.object_at(addr).map_or(String::new(), |o| s.name(&o));
    let why = p.index(&ids(2)[2]).and_then(|i| p.value(i).reason.map(str::to_string));
    let line = eq_line::Line { id: ui.make_id("line"), r, pts: &pts, b, addr, of: &of, strip, why };
    // (a band is a point: a double-click opens it, its frequency for typing, GT-2)
    let opts = ItemsOpts { marquee: !line.pressed(ui), movable: true, verbs: true, create: true, ..Default::default() };
    let mut it = Items::begin(ui, "points", r, &mut sub, &range, opts);
    let bg = it.bg;
    line.look(ui, &bg, p);
    let center = |x: &Band| vec2(x_of(r, x.freq.clamp(20.0, 20000.0)), y_of(r, if has_gain(x.kind) { x.gain.clamp(-SPAN, SPAN) } else { 0.0 }));
    let lead = it.selection().lead.clone();
    let mut arm: Option<(usize, EditPhase, f32)> = None;
    for (i, x) in b.iter().enumerate() {
        let c = center(x);
        let k = key(i);
        let chosen = it.selection().contains(&k);
        // the arms are the width of the band: drag them apart
        if chosen && x.kind != BandKind::Off && lead.as_ref() == Some(&k) {
            let half = octaves(x.q).clamp(0.05, 8.0) * 0.5;
            for (side, name) in [(-1.0f32, "narrow"), (1.0, "wide")] {
                let ax = x_of(r, x.freq * 2f32.powf(half * side)).clamp(r.x - 4.0, r.r() + 4.0);
                let a = vec2(if (ax - c.x).abs() < 14.0 { c.x + 14.0 * side } else { ax }, c.y);
                ui.draw.line(c, a, 1.0, t.text_3);
                let hit = rect(a.x - 7.0, a.y - 7.0, 14.0, 14.0);
                let aid = ui.make_id(("arm", i as u32 * 2 + (side > 0.0) as u32));
                let o = ui.interact(hit, aid, Sense::CLICK | Sense::DRAG);
                ui.draw.circle_bordered(a, 4.0, if o.held { t.accent } else { t.bg_raised }, 1.0, if o.hovered { t.text_1 } else { t.text_3 });
                let o = o.cursor(ui, Cursor::ResizeH);
                let spec = DragSpec { per_pt: side, vertical: false, lo: -4000.0, hi: 4000.0, capture: false, land: &|v| v, step_speed: 1.0 };
                if let Some((dx, phase)) = ui.unit_drag(&o, 0.0, &spec) {
                    let st = ui.state::<f32>(aid.child("acc"));
                    if phase.starts() {
                        *st = x.q;
                    }
                    let _ = dx;
                    let half = ((ui.input.mouse.x - c.x).abs() / r.w * 1000f32.log2()).max(0.02);
                    arm = Some((i, phase, if phase == EditPhase::Cancel { *ui.state::<f32>(aid.child("acc")) } else { q_of(half * 2.0) }));
                }
                let path = format!("{name}.{}", i + 1);
                ui.node(aid, &path, hit, Role::Custom, "Q", |n| {
                    n.addr = format!("{addr}.{}", ids(i)[3]);
                    n.value(num!("{:.2}", x.q));
                    n.min_hit = 8.0;
                });
            }
        }
        let hit = rect(c.x - 10.0, c.y - 10.0, 20.0, 20.0);
        let o = it.item(ui, i, &k, hit);
        let off = x.kind == BandKind::Off || !on;
        // (a copy that is carried has the colour of it, not the original that stays)
        let carried = o.dragging || o.resp.dragging && o.selected;
        let (fill, ink) = if carried {
            (t.accent, t.text_inv)
        } else if o.selected {
            (t.sel_fill, t.text_inv)
        } else {
            (t.bg_raised, t.text_2)
        };
        if off && !o.selected {
            ui.draw.circle_bordered(c, 7.5, t.bg_well, 1.0, t.text_4);
        } else {
            ui.draw.circle_bordered(c, 7.5, fill, 1.0, if o.resp.hovered { t.text_1 } else { t.line_strong });
        }
        ui.draw.text_in(rect(c.x - 8.0, c.y - 8.0, 16.0, 16.0), &(i + 1).to_string(), N10, if off && !o.selected { t.text_4 } else { ink }, Align::Center);
        let label = band_name(i);
        let a = format!("{sec}[{i}]");
        let val = plate(x);
        ui.node(o.resp.id, format!("band.{}", i + 1), hit, Role::Key, &label, |n| {
            n.value(val);
            n.addr = a;
            n.flag(Flags::SELECTED, o.selected).flag(Flags::OFF, off);
        });
    }
    let drag_id = it.id().child("drag");
    let nav = |l: Option<&Obj>, _: i32, dy: i32| -> Option<Obj> {
        let i = l.and_then(|l| order.iter().position(|x| x == l));
        match (i, dy) {
            (Some(i), 0) => Some(order[i].clone()),
            // the keys of another object are not for the bands
            (None, _) if l.is_some() => None,
            (i, d) => {
                let k = i.map_or(0, |i| (i as i64 + d as i64).clamp(0, 5)) as usize;
                Some(order[k].clone())
            }
        }
    };
    let (events, moved) = it.end(ui, &|| order.clone(), &nav);
    s.sub = sub;
    line.pull(ui, s, &bg, p);
    let picked: Vec<usize> = (0..6).filter(|i| s.sub.contains(&key(*i))).collect();
    // one band by its name, several as the equaliser
    let label = format!("{} · {of}", if let [i] = picked[..] { band_name(i) } else { tr("audio.eq").text.to_string() });
    let choose = |s: &mut Session, v: &[usize]| {
        s.sub.set(v.iter().map(|i| key(*i)).collect::<Vec<_>>());
        s.sub.lead = v.last().map(|i| key(*i));
    };
    let set_many = |s: &mut Session, ui: &mut Ui, phase: EditPhase, v: Vec<(usize, usize, f32)>| {
        let mut m = Map::new();
        for (i, k, x) in v {
            m.insert(ids(i)[k].clone(), json!(x));
        }
        s.set(ui, phase, &label, "param_set", json!({"target": addr, "values": m, "at": "playhead"}));
    };
    if let Some((i, phase, q)) = arm {
        set_many(s, ui, phase, vec![(i, 3, q.clamp(0.1, 20.0))]);
    }
    if let Some(m) = moved {
        if m.phase.starts() {
            *ui.state::<Drag>(drag_id) = Drag { start: picked.iter().map(|i| (*i, b[*i])).collect(), free: eq_line::copies(p, &b, &picked), began: false };
        }
        let mut dr = ui.state::<Drag>(drag_id).clone();
        // ⌥: the originals stay, free bands are carried as copies of them (G-20)
        let own: Vec<usize> = dr.start.iter().map(|x| x.0).collect();
        let to = if m.copy { dr.free.clone() } else { Some(own.clone()) };
        match to.filter(|_| m.phase != EditPhase::Cancel) {
            None => {
                if std::mem::take(&mut dr.began) {
                    set_many(s, ui, EditPhase::Cancel, vec![]);
                }
                choose(s, &own);
                if m.phase != EditPhase::Cancel {
                    ui.drag_plate(tr("eq.full").text, true);
                }
            }
            Some(_) if m.phase == EditPhase::End && !dr.began => {}
            Some(to) => {
                let mut v = vec![];
                for ((i, x), k) in dr.start.iter().zip(&to) {
                    let mut nf = (x.freq * 1000f32.powf(m.total.x / r.w)).clamp(20.0, 20000.0);
                    let mut ng = x.gain - m.total.y / r.h * 2.0 * SPAN;
                    if m.stepped {
                        nf = third(nf);
                        ng = (ng / 3.0).round() * 3.0;
                    }
                    v.push((*k, 1, (nf * 10.0).round() / 10.0));
                    // a band that is off comes back as what it is by default (`audio::switch`)
                    let kind = match x.kind {
                        BandKind::Off => BandKind::from_index(schemas::track_audio().def(&ids(*i)[0]).map_or(0.0, |d| d.def[0]) as i32),
                        k => k,
                    };
                    if has_gain(kind) {
                        v.push((*k, 2, (ng.clamp(-24.0, 24.0) * 100.0).round() / 100.0));
                    } else if k != i {
                        // the slope of a cut
                        v.push((*k, 2, x.gain));
                    }
                    if k != i {
                        v.extend([(*k, 0, kind as u8 as f32), (*k, 3, x.q)]);
                    }
                }
                if let Some(i) = v.first().map(|x| x.0) {
                    ui.drag_plate(&format!("{}  {}", band_name(i), plate(&bands(p)[i])), false);
                    let phase = if dr.began { m.phase } else { EditPhase::Begin };
                    dr.began = true;
                    set_many(s, ui, phase, v);
                    choose(s, &to);
                }
            }
        }
        *ui.state::<Drag>(drag_id) = dr;
    }
    // ⌥-scroll: the item's size is its Q
    if ui.input.mods.alt() && ui.over(r) && !picked.is_empty() {
        let sid = ui.make_id("wheel");
        let o = ui.interact(r, sid, Sense::SCROLL | Sense::THROUGH);
        if o.scroll.y != 0.0 {
            let k = 2f32.powf(o.scroll.y / 120.0);
            let v: Vec<_> = picked.iter().map(|i| (*i, 3, (b[*i].q * k).clamp(0.1, 20.0))).collect();
            if v.iter().any(|x| x.2 != b[x.0].q) {
                ui.moved();
            }
            set_many(s, ui, EditPhase::Once, v);
        }
    }
    let menu = drag_id.child("menu");
    for e in events {
        match e {
            ItemEvent::Selected(_) => {
                if let Some(id) = strip {
                    select_owner(s, id);
                }
            }
            ItemEvent::Verb(v) => verb(s, ui, &v, addr, &label, &picked, &b, strip),
            ItemEvent::Create(at) => line.create(ui, s, p, at),
            ItemEvent::Open(Obj::Point(_, i)) | ItemEvent::Rename(Obj::Point(_, i)) => {
                // typing: the frequency of the band
                let a = format!("{addr}.{}", ids(i as usize)[1]);
                ui.choose_subject(&a);
                ui.run("object.edit");
            }
            ItemEvent::Menu(Some(Obj::Point(..)), _) => ui.open_context_menu(menu),
            _ => {}
        }
    }
    if let Some(i) = picked.first().copied() {
        let name = band_name(i);
        let a = format!("{sec}[{i}]");
        let avail = |v: &str| match v {
            "object.enable" | "object.solo" | "object.reset" | "object.edit" => Ok(()),
            _ => Err(tr("reason.not_for").text.to_string() + " " + Kind::Point.name()),
        };
        let kinds = schemas::track_audio().def("eq1_type").map_or(&[][..], |d| d.choices);
        let extra = || {
            let mut m = Menu::new().section(tr("eq.type").text);
            for (k, c) in kinds.iter().enumerate() {
                m = m.item(&format!("type.{k}"), crate::params::choice_name(c)).checked(b[i].kind as usize == k);
            }
            m
        };
        let m = ui.popup_open(menu).then(|| crate::kinds::menu(ui, s, &Obj::Point(sec.into(), i as u32), &name, &a, &avail, extra()));
        if let Some(x) = m.and_then(|m| ui.context_menu_at(menu, || m)) {
            if let Some(k) = x.strip_prefix("type.").and_then(|k| k.parse::<f32>().ok()) {
                set_many(s, ui, EditPhase::Once, picked.iter().map(|i| (*i, 0, k)).collect());
            } else if x == "object.address" {
                ui.plat.set_clipboard_text(&a);
            } else {
                verb(s, ui, &x, addr, &label, &picked, &b, strip);
            }
        }
    }
    ui.node(pn_ui::prelude::Id::NONE, "response", r, Role::Canvas, tr("audio.eq").text, |_| {});
    ui.pop_scope();
}
pub(super) fn plate(b: &Band) -> String {
    let f = if b.freq >= 1000.0 { num!("{:.2} kHz", b.freq / 1000.0) } else { format!("{:.0} Hz", b.freq) };
    if is_cut(b.kind) {
        return format!("{f}  {} dB/{}", slope(b.gain), pick("oct", "倍频程"));
    }
    if has_gain(b.kind) { num!("{f}  {} dB  Q {:.2}", db_text(b.gain, 1), b.q) } else { num!("{f}  Q {:.2}", b.q) }
}
/// A point of a strip was chosen: the strip is the target.
pub fn select_owner(s: &mut Session, id: Id) {
    let o = if id == 0 { MAIN } else { Obj::Track(id) };
    if !s.sel.contains(&o) {
        let sub = std::mem::take(&mut s.sub);
        s.sel.replace(o);
        s.held = true;
        s.sub = sub;
    }
}
#[allow(clippy::too_many_arguments)]
fn verb(s: &mut Session, ui: &mut Ui, v: &str, addr: &str, name: &str, picked: &[usize], b: &[Band; 6], strip: Option<Id>) {
    let label = format!("{} · {name}", ui.cmds.label(v));
    let mut m = Map::new();
    match v {
        "object.enable" => {
            let on = picked.iter().any(|i| b[*i].kind != BandKind::Off);
            for i in picked {
                let d = schemas::track_audio().def(&ids(*i)[0]).map_or(0.0, |d| d.def[0]);
                m.insert(ids(*i)[0].clone(), json!(if on { 0.0 } else { d }));
            }
        }
        "object.reset" | "object.remove" => {
            for i in picked {
                for k in ids(*i) {
                    m.insert(k, serde_json::Value::Null);
                }
            }
        }
        "object.solo" => {
            if let (Some(i), Some(_)) = (picked.first(), strip) {
                let a = (addr.to_string(), *i);
                s.audio.audition = if s.audio.audition.as_ref() == Some(&a) { None } else { Some(a) };
                audition(s);
            }
            return;
        }
        _ => {
            let hint = format!("{}: {} {}", ui.cmds.label(v), tr("reason.not_for"), Kind::Point.name());
            ui.set_hint(&hint);
            return;
        }
    }
    s.run(ui, "param_set", json!({"target": addr, "values": m, "at": "playhead", "label": label}));
}
/// Playing only what a band works on: the rest of the equaliser is replaced by a low and a high cut around it. Never part of the project.
pub fn audition(s: &mut Session) {
    let Some(pl) = s.app.engine.sound.opened().cloned() else { return };
    let Some(q) = s.seq().cloned() else { return };
    let draft = s.audio.audition.clone().and_then(|(addr, i)| {
        let id = strip_of_addr(s, &addr)?;
        audition_of(&s.f.p, &q, id, i)
    });
    match draft {
        Some((p, q)) => pl.set_project(&p, &q),
        None => pl.set_project(&s.f.p, &q),
    }
}
/// The project in which only the band `i` of a strip is heard.
pub fn audition_of(p: &ProjectRef, q: &SequenceRef, id: Id, i: usize) -> Option<(ProjectRef, SequenceRef)> {
    let sc = schemas::track_audio();
    let mut p = (**p).clone();
    let set = |set: &mut ParamSet| {
        let (f, qq) = (set.float(sc, &ids(i)[1], Time::ZERO), set.float(sc, &ids(i)[3], Time::ZERO));
        let half = (octaves(qq) * 0.5).clamp(0.15, 2.0);
        for k in 0..6 {
            let _ = set.set_f(sc, &ids(k)[0], 0.0);
        }
        for (k, kind, f) in [(0, 1.0, f * 2f32.powf(-half)), (1, 1.0, f * 2f32.powf(-half)), (4, 5.0, f * 2f32.powf(half)), (5, 5.0, f * 2f32.powf(half))] {
            let _ = set.set_f(sc, &ids(k)[0], kind);
            let _ = set.set_f(sc, &ids(k)[1], f.clamp(20.0, 20000.0));
            let _ = set.set_f(sc, &ids(k)[2], 24.0);
            let _ = set.set_f(sc, &ids(k)[3], 0.71);
        }
        let _ = set.set_f(sc, "eq_on", 1.0);
        for x in ["gate_on", "comp_on", "duck_on"] {
            let _ = set.set_f(sc, x, 0.0);
        }
    };
    let s = p.seq_mut(q.id).ok()?;
    if id == 0 {
        set(&mut s.master);
    } else {
        let t = s.track_mut(id)?;
        set(&mut t.audio);
        t.solo = true;
    }
    let p = Arc::new(p);
    let s = p.seq(q.id)?.clone();
    Some((p, s))
}

// ------------------------------------------------------------------ spectrum
/// Spectra of a strip around the playhead, dBFS per 1/6 octave.
pub struct Bands {
    pub pre: Vec<f32>,
    pub post: Vec<f32>,
}
#[derive(Clone, PartialEq)]
struct Key {
    rev: u64,
    strip: Id,
    t: i64,
}
#[derive(Default)]
struct Cell {
    have: Option<(Key, Arc<Bands>)>,
    busy: bool,
}
#[derive(Default)]
pub struct Spectrum {
    cell: Arc<Mutex<Cell>>,
}
const N: usize = 8192;
/// Six bands per octave from 20 Hz to 20 kHz.
const BANDS: usize = 60;
/// The latest spectra; a new one is computed on a worker when the playhead or the project moved.
fn spectrum(ui: &mut Ui, s: &mut Session, id: Id) -> Option<Arc<Bands>> {
    let q = s.seq()?.clone();
    let key = Key { rev: s.f.rev, strip: id, t: (s.f.t.secs() * 12.0) as i64 };
    let cell = s.audio.spectrum.cell.clone();
    let mut g = cell.lock().unwrap_or_else(|e| e.into_inner());
    let have = g.have.as_ref().filter(|h| h.0.strip == id).map(|h| h.1.clone());
    if !g.busy && g.have.as_ref().is_none_or(|h| h.0 != key) {
        g.busy = true;
        let (p, assets, t, w, cell) = (s.f.p.clone(), s.app.engine.sound.assets.clone(), s.f.t, ui.waker(), cell.clone());
        sys::spawn("pounce.spectrum", sys::Qos::UserInitiated, move || {
            let b = around(&p, &q, id, t, &*assets);
            let mut g = cell.lock().unwrap_or_else(|e| e.into_inner());
            g.busy = false;
            g.have = Some((key, Arc::new(b)));
            w.wake();
        });
    }
    have
}
/// Spectra of a strip at `t` before and after its equaliser.
pub fn around(p: &ProjectRef, q: &SequenceRef, id: Id, t: Time, assets: &dyn pn_audio::Assets) -> Bands {
    let rate = 48000u32;
    let n0 = t.to_scale(rate as i64) - N as i64;
    let mut an = Analyzer::new(N, rate);
    let mut one = |eq: bool| -> Vec<f32> {
        let Some((p, q)) = alone(p, q, id, eq) else { return vec![-120.0; BANDS] };
        let mut buf = vec![0f32; N * 2];
        let o = RenderOpts { meters: false, parallel: false, ..RenderOpts::offline() };
        Mixer::new(rate).render(&p, &q, n0, &mut buf, assets, &o);
        let mono: Vec<f32> = buf.as_chunks::<2>().0.iter().map(|f| (f[0] + f[1]) * 0.5).collect();
        an.log_bands(&mono, BANDS, 20.0, 20000.0)
    };
    Bands { pre: one(false), post: one(true) }
}
/// A strip by itself at unity.
fn alone(p: &ProjectRef, q: &SequenceRef, id: Id, eq: bool) -> Option<(ProjectRef, SequenceRef)> {
    let sc = schemas::track_audio();
    let mut p = (**p).clone();
    let s = p.seq_mut(q.id).ok()?;
    let strip = |set: &mut ParamSet| {
        for x in ["gate_on", "comp_on", "lim_on", "duck_on"] {
            let _ = set.set_f(sc, x, 0.0);
        }
        if !eq {
            let _ = set.set_f(sc, "eq_on", 0.0);
        }
        set.reset("volume");
        set.reset("pan");
    };
    if id == 0 {
        strip(&mut s.master);
    } else {
        s.audio.retain(|t| t.id == id);
        s.master = ParamSet::default();
        s.master_fx.clear();
        let t = s.track_mut(id)?;
        t.muted = false;
        strip(&mut t.audio);
    }
    let p = Arc::new(p);
    let s = p.seq(q.id)?.clone();
    Some((p, s))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn axes_and_widths() {
        let r = rect(10.0, 0.0, 300.0, 150.0);
        for f in [20.0, 63.0, 1000.0, 20000.0] {
            assert!((f_of(r, x_of(r, f)) / f - 1.0).abs() < 1e-3);
        }
        assert!((x_of(r, 20000.0) - 310.0).abs() < 0.01);
        assert_eq!(y_of(r, 0.0), 75.0);
        for q in [0.3, 0.71, 2.0, 9.0] {
            assert!((q_of(octaves(q)) / q - 1.0).abs() < 1e-3);
        }
        assert!((octaves(std::f32::consts::SQRT_2) - 1.0).abs() < 0.01, "Q 1.41 is one octave");
        assert!((third(1030.0) - 1000.0).abs() < 0.5 && (third(1200.0) - 1259.9).abs() < 1.0);
    }
    #[test]
    fn a_slope_is_said_in_the_language() {
        let b = Band { kind: BandKind::LowCut, freq: 1250.0, gain: 12.0, q: 0.71 };
        for (l, want) in [(Lang::En, "1.25 kHz  12 dB/oct"), (Lang::Zh, "1.25 kHz  12 dB/倍频程"), (Lang::De, "1,25 kHz  12 dB/Okt.")] {
            pn_ui::i18n::set_thread_lang(Some(l));
            assert_eq!(plate(&b), want);
        }
        pn_ui::i18n::set_thread_lang(None);
    }
    #[test]
    fn audition_leaves_one_band() {
        let mut p = Project { next_id: 100, ..Default::default() };
        let t = pn_model::Track { id: 7, kind: TrackKind::Audio, ..Default::default() };
        let id = p.add_sequence(Sequence { audio: vec![Arc::new(t)], ..Default::default() });
        let p = Arc::new(p);
        let q = p.seq(id).unwrap().clone();
        let (_, s) = audition_of(&p, &q, 7, 2).unwrap();
        let (b, on) = pn_audio::strip::eq_bands_at(&s.audio[0].audio, Time::ZERO);
        assert!(on && s.audio[0].solo);
        // 400 Hz, Q 1: the band itself passes, far away is cut
        let at = |f: f64| response_db(&b, f, RATE);
        assert!(at(400.0) > -6.0 && at(60.0) < -24.0 && at(4000.0) < -24.0, "{} {} {}", at(400.0), at(60.0), at(4000.0));
        assert!(!q.audio[0].solo, "the project is not touched");
    }
}
