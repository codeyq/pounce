//! The sampler of foley in the window (aud-adr): a section of the strip of an armed track, or of the track that the sampler lays on. Which key plays which
//! sound of the pool, the MIDI device whose keys play, and switching it on. Every field is `audio_record`.
use super::routing::row;
use super::*;
use pn_base::Id;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("foley.title", "Sampler", "采样器"),
    ("foley.on", "Keys play", "按键演奏"),
    ("foley.device", "MIDI device", "MIDI 设备"),
    ("foley.any", "Any", "任意"),
    ("foley.key", "Key", "按键"),
    ("foley.group", "Choke group", "互斥组"),
    ("foley.no_group", "None", "无"),
    ("foley.sound", "Sound", "声音"),
    ("foley.give", "Give the sound this key", "将此按键分配给该声音"),
    ("foley.choose", "The media pool has no sound", "媒体池中没有声音"),
    ("foley.bad_key", "A key is 0 to 127", "按键为 0 到 127"),
    ("foley.none", "No sound has a key yet", "尚无声音分配按键"),
    ("foley.remove", "Take the key from {name}", "移除 {name} 的按键"),
    ("foley.pad_group", "{key} · {name} · group {group}", "{key} · {name} · 第 {group} 组"),
    ("foley.played", "{n} played · {m} laid", "已演奏 {n} · 已放置 {m}"),
];
/// The key and group that the next sound gets.
#[derive(Clone, Debug, Default)]
pub struct Foley {
    sound: Id,
    /// None: none yet.
    key: Option<u8>,
    group: usize,
    device: String,
}
/// Section of the strip of a track.
pub fn section(ui: &mut Ui, s: &mut Session, id: Id) {
    // (an atomic is looked at in every strip; the rest only where the sampler is)
    let armed = super::voice::armed(s, id);
    if !armed && !s.app.engine.foley.is_on() {
        return;
    }
    let st = s.app.engine.foley.status();
    let mine = st.on && st.track == id;
    // keys do not wake the window: what was played is looked at ten times a second while the sampler is on and shown
    if mine {
        ui.repaint_after(0.1)
    }
    if !mine && !armed {
        return;
    }
    let addr = strip_addr(s, id);
    if !Section::new(Caption::keyed("sampler", tr("foley.title").text)).addr(&format!("{addr}.sampler")).show(ui).open {
        return;
    }
    ui.push_scope("sampler");
    let t = ui.theme;
    let mut v = s.audio.foley.clone();
    // the keys
    let pads = pn_engine::foley::pads(&s.f.p);
    if pads.is_empty() {
        let r = ui.alloc_fill(22.0).inset2(10.0, 0.0);
        ui.draw.text_elided(r, tr("foley.none").text, T11, t.text_3, Align::Left, Elide::End);
    }
    let mut gone = None;
    for p in &pads {
        let r = ui.alloc_fill(24.0);
        let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        let words = if p.group > 0 {
            trf("foley.pad_group", &[("key", &p.note.to_string()), ("name", &p.name), ("group", &p.group.to_string())])
        } else {
            format!("{} · {}", p.note, p.name)
        };
        let x = b.cut_r(22.0);
        let cap = trf("foley.remove", &[("name", &p.name)]);
        if IconButton::new("trash", Caption::keyed(&format!("remove.{}", p.note), &cap)).at(x).show(ui).clicked {
            gone = Some(p.media);
        }
        ui.draw.text_elided(b, &words, T11, t.text_1, Align::Left, Elide::Middle);
        ui.node(pn_ui::prelude::Id::NONE, ("pad", &*p.note.to_string()), r, Role::Row, &words, |_| {});
    }
    // a key for a sound of the pool
    let mut sounds: Vec<(Id, String)> = s.f.p.media.values().filter(|m| !m.info.audio.is_empty()).map(|m| (m.id, m.name.clone())).collect();
    sounds.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    let keys: Vec<String> = sounds.iter().map(|x| format!("media:{}", x.0)).collect();
    let items: Vec<Choice> = sounds.iter().zip(&keys).map(|(x, k)| Choice::new(k, &x.1)).collect();
    let mut i = sounds.iter().position(|x| x.0 == v.sound).unwrap_or(0);
    if !items.is_empty() {
        let r = row(ui, tr("foley.sound").text);
        Dropdown::new(Caption::keyed("sound", tr("foley.sound").text), &items).at(r).show(ui, &mut i);
    }
    v.sound = sounds.get(i).map_or(0, |x| x.0);
    let r = row(ui, tr("foley.key").text);
    let note = crate::number_field::Number::new("key", tr("foley.key").text, (0.0, 127.0)).soft(24.0, 96.0);
    if let Some(x) = note.show(ui, r, v.key.map(f64::from)) {
        v.key = x.v.map(|x| x as u8)
    }
    let words: Vec<String> = std::iter::once(tr("foley.no_group").text.to_string()).chain((1..=16).map(|n| n.to_string())).collect();
    let items: Vec<Choice> = words.iter().map(|w| Choice::new(w, w)).collect();
    let r = row(ui, tr("foley.group").text);
    Dropdown::new(Caption::keyed("group", tr("foley.group").text), &items).at(r).show(ui, &mut v.group);
    let media = (v.sound != 0).then_some(v.sound);
    let key = v.key;
    let why = if media.is_none() { Some(tr("foley.choose").text) } else if key.is_none() { Some(tr("foley.bad_key").text) } else { None };
    let r = ui.alloc_fill(30.0).inset2(10.0, 3.0);
    let give = Button::new(tr("foley.give").text).unavailable(why).at(r).show(ui).clicked;
    // the device and the switch
    let names: Vec<String> = s.app.control.midi_port().and_then(|w| w.upgrade()).map(|m| m.devices().into_iter().filter(|d| d.sends).map(|d| d.name).collect()).unwrap_or_default();
    let all: Vec<(String, String)> = std::iter::once((String::new(), tr("foley.any").text.to_string())).chain(names.into_iter().map(|n| (n.clone(), n))).collect();
    let items: Vec<Choice> = all.iter().map(|(k, n)| Choice::new(k, n)).collect();
    let mut i = all.iter().position(|x| x.0 == if st.on { st.device.clone() } else { v.device.clone() }).unwrap_or(0);
    let r = row(ui, tr("foley.device").text);
    let moved = Dropdown::new(Caption::keyed("device", tr("foley.device").text), &items).at(r).show(ui, &mut i).changed;
    v.device = all[i].0.clone();
    let r = row(ui, tr("foley.on").text);
    let mut on = mine;
    let flipped = Toggle::new(Caption::keyed("on", tr("foley.on").text)).bare().at(rect(r.x, r.y, 40.0, r.h)).show(ui, &mut on).changed;
    if mine || st.played > 0 {
        let r = ui.alloc_fill(20.0).inset2(10.0, 0.0);
        let text = if st.error.is_empty() { trf("foley.played", &[("n", &st.played.to_string()), ("m", &st.laid.len().to_string())]) } else { crate::said::told(&st.error) };
        ui.draw.text_elided(r, &text, T11, if st.error.is_empty() { t.text_3 } else { t.err }, Align::Left, Elide::End);
        ui.node(pn_ui::prelude::Id::NONE, "played", r, Role::Text, &text, |_| {});
    }
    ui.space(4.0);
    ui.pop_scope();
    s.audio.foley = v.clone();
    let track = strip_addr(s, id).trim_start_matches("track:").to_string();
    if let Some(m) = gone {
        s.run(ui, "audio_record", json!({"op": "pad", "media": format!("media:{m}"), "remove": true}));
    }
    if give && let (Some(m), Some(k)) = (media, key) {
        s.run(ui, "audio_record", json!({"op": "pad", "media": format!("media:{m}"), "note": k, "group": v.group}));
    }
    if flipped || moved && mine {
        let mut a = json!({"op": "foley", "on": on || moved, "track": track});
        if !v.device.is_empty() && (on || moved) {
            a["device"] = json!(v.device)
        }
        if !(on || moved) {
            a = json!({"op": "foley", "on": false});
        }
        s.run(ui, "audio_record", a);
    }
}
