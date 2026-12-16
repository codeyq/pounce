//! Sections of the Inspector for strips (fader, inserts, equaliser, dynamics) and for the sound of clips. Draw them in the Inspector's flow:
//! `strip(ui, s, id)` for a track or main (`target_strip`), `loudness` and `repair` for clips with sound.
use super::dynamics::{self, Unit};
use super::*;
use pn_base::Id;
use crate::params::Params;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("sound.measure", "Measure", "测量"),
    ("sound.normalise", "Normalise", "归一化"),
    ("sound.to_lufs", "To {n} LUFS", "到 {n} LUFS"),
    ("sound.to_peak", "Peak to {n} dBFS", "峰值到 {n} dBFS"),
    ("sound.to_tp", "True peak to {n} dBTP", "真峰值到 {n} dBTP"),
    ("sound.together", "Together, keeping their balance", "一起，保持相对音量"),
    ("sound.repair", "Repair", "修复"),
    ("sound.source", "Source", "来源"),
    ("sound.no_source", "None", "无"),
    ("sound.source_gone", "The track is gone", "该轨道已不在"),
    ("sound.numbers", "{i} LUFS  ·  TP {t} dBTP  ·  LRA {r} LU", "{i} LUFS  ·  真峰值 {t} dBTP  ·  响度范围 {r} LU"),
    ("sound.unmeasured", "Not measured", "未测量"),
    ("sound.silent", "Silent", "无声"),
    ("audio.skipped", "Left out:", "已跳过："),
    ("sound.help_pan", "The centre is unity; a side is 3 dB louder at the end", "居中不变，打到一侧时该侧 +3 dB"),
    ("sound.help_pitch", "Pitch is kept up to 16× speed, silent above", "16 倍速以内保持音高，更快时无声"),
    ("sound.help_lim", "Before the fader", "推子之前"),
    ("sound.help_lim_main", "After the fader, the last thing before the output", "推子之后，输出前的最后一级"),
    ("sound.own", "Own sound", "自身"),
    ("sound.key", "Sidechain", "侧链"),
    ("sound.help_key", "Listens to the sound of that track before its fader and its own dynamics, at the same moment", "按该轨道推子与动态处理之前、同一时刻的声音工作"),
    ("sound.help_duck", "Follows the source after its fader, whether or not another track is soloed", "跟随来源推子之后的声音，不受独奏影响"),
];
/// Tools for voices and noise: effects of the engine.
const REPAIR: [&str; 8] = ["noise_reduction", "voice_isolation", "voice_enhance", "de_esser", "de_hum", "de_click", "leveler", "gate"];

fn group(d: &ParamDef, g: &str) -> bool {
    d.group == g
}
/// A section with its switch; true when its body should be drawn.
fn header(ui: &mut Ui, p: &mut Params, key: &'static str, name: &str, addr: &str, switch: Option<&str>, owned: &dyn Fn(&ParamDef) -> bool) -> (bool, bool) {
    let on = switch.map(|k| p.v(k)[0] > 0.5);
    let sec = format!("{addr}.{key}");
    let ids: Vec<(usize, &'static str)> = schemas::track_audio().defs.iter().filter(|d| owned(d) && Some(d.id) != switch).filter_map(|d| p.index(d.id).map(|i| (i, d.id))).collect();
    let modified = ids.iter().any(|(i, _)| p.desc(*i).is_modified(&p.value(*i)));
    let o = Section::new(Caption::keyed(key, name)).addr(&sec).enable(on).modified(modified).show(ui);
    reveal(ui, &sec, o.resp.rect);
    if let (Some(k), true) = (switch, o.toggled) {
        p.edit(k, [!on.unwrap_or(false) as u32 as f32, 0.0, 0.0, 0.0], EditPhase::Once);
    }
    if o.reset {
        for (_, id) in &ids {
            p.push(id, ParamAct::Reset);
        }
    }
    (o.open, on.unwrap_or(true))
}
/// A section that became the subject elsewhere (the mixer) comes into view.
fn reveal(ui: &mut Ui, addr: &str, r: Rect) {
    let id = pn_ui::prelude::Id::new("audio.section.subject");
    // a press in here moves nothing under the pointer (I-10)
    let here = ui.draw.clip_rect().contains(ui.input.mouse) && (ui.input.any_down() || ui.input.released.is_some());
    if ui.subject() == addr && *ui.state::<String>(id) != addr && !here {
        ui.reveal(rect(r.x, r.y, r.w, r.h + 240.0));
    }
}
fn revealed(ui: &mut Ui) {
    let id = pn_ui::prelude::Id::new("audio.section.subject");
    let a = ui.subject().to_string();
    *ui.state::<String>(id) = a;
}
/// Rows of something that is off are dim and work: an edit switches it on (`awake`).
pub(crate) fn dimmed<R>(ui: &mut Ui, off: bool, f: impl FnOnce(&mut Ui) -> R) -> R {
    ui.draw.push_alpha(if off { 0.6 } else { 1.0 });
    let r = f(ui);
    ui.draw.pop_alpha();
    r
}
fn rows(ui: &mut Ui, p: &mut Params, ids: &[&'static str], off: bool) {
    for id in ids {
        let Some(i) = p.index(id) else { continue };
        let acts = {
            let mut d = p.desc(i);
            if *id == "volume" {
                d.scale = Scale::Fader;
            }
            d.help = help(id, p.address(0).starts_with("master"));
            let v = p.value(i);
            dimmed(ui, off, |ui| ui.param_row(&d, &v))
        };
        for a in acts {
            p.push(id, a);
        }
    }
}
/// Everything about a track's or the main output's sound.
pub fn strip(ui: &mut Ui, s: &mut Session, id: Id) {
    let Some(q) = s.seq().cloned() else { return };
    let o = strip_obj(&q, id);
    let addr = s.addr(&o);
    let Some(mut p) = Params::of(s, std::slice::from_ref(&o), true, |_| true) else { return };
    ui.push_scope("strip");
    ui.gap(0.0);
    let w = ui.avail().w;
    let pad = 10.0;
    let (open, _) = header(ui, &mut p, "fader", tr("audio.fader").text, &addr, None, &|d| group(d, "fader"));
    if open {
        ui.scope("fader", |ui| rows(ui, &mut p, if matches!(o, Obj::Track(_)) { &["volume", "pan", "width", "phase", "delay"] } else { &["volume", "pan", "width", "phase"] }, false));
    }
    if id == 0 {
        super::surround::format_row(ui, s, &q);
    } else if q.placed(id) {
        let f = q.goes_into(id);
        let (open, _) = header(ui, &mut p, "surround", tr("surround.title").text, &addr, None, &|d| group(d, "surround"));
        if open {
            ui.space(6.0);
            let side = (w - 2.0 * pad).min(200.0);
            let r = ui.alloc_fill(side).inset2(pad, 0.0);
            let name = s.name(&o);
            super::surround::pad(ui, s, rect(r.x + ((r.w - side) * 0.5).floor(), r.y, side, side), f, &addr, &name, &p, false);
            ui.space(4.0);
            ui.scope("surround", |ui| rows(ui, &mut p, &["pan_depth", "divergence", "lfe"], false));
            ui.space(6.0);
        }
    }
    super::voice::section(ui, s, id);
    super::foley::section(ui, s, id);
    super::routing::section(ui, s, id);
    // equaliser
    let (open, on) = header(ui, &mut p, "eq", tr("audio.eq").text, &addr, Some("eq_on"), &|d| group(d, "eq"));
    if open {
        ui.space(6.0);
        let h = ((w - 2.0 * pad) * 0.62).clamp(150.0, 260.0).round();
        let r = ui.alloc_fill(h).inset2(pad, 0.0);
        eq::canvas(ui, s, r, &addr, &mut p, on, Some(id));
        ui.space(4.0);
        band_rows(ui, s, &mut p, &addr, !on);
        ui.space(6.0);
    }
    let l = s.audio.levels(id).cloned();
    for (u, key, name, switch, ids) in [
        (Unit::Gate, "gate", "audio.gate", "gate_on", &["gate_threshold", "gate_range", "gate_attack", "gate_hold", "gate_release"][..]),
        (Unit::Compressor, "compressor", "audio.compressor", "comp_on", &["comp_threshold", "comp_ratio", "comp_knee", "comp_attack", "comp_release", "comp_makeup", "comp_mix"][..]),
        (Unit::Limiter, "limiter", "audio.limiter", "lim_on", &["lim_ceiling", "lim_release"][..]),
    ] {
        let (open, on) = header(ui, &mut p, key, tr(name).text, &addr, Some(switch), &|d| group(d, u.group()));
        if !open {
            continue;
        }
        ui.space(6.0);
        // as wide as the section
        let h = ((w - 2.0 * pad - dynamics::METER) / 1.6).clamp(160.0, 240.0).round();
        let r = ui.alloc_fill(h).inset2(pad, 0.0);
        dynamics::graph(ui, r, u, &mut p, on, l.as_ref());
        ui.space(4.0);
        // (the main output listens to itself)
        let listens = match u {
            Unit::Gate => Some("gate_key"),
            Unit::Compressor => Some("comp_key"),
            _ => None,
        };
        if let Some(which) = listens.filter(|_| id != 0) {
            ui.scope(("key", key), |ui| source_row(ui, &mut p, &q, id, !on, which));
        }
        ui.scope(("rows", key), |ui| rows(ui, &mut p, ids, !on));
        ui.space(6.0);
    }
    if id != 0 {
        let (open, on) = header(ui, &mut p, "duck", tr("audio.ducking").text, &addr, Some("duck_on"), &|d| group(d, "duck"));
        if open {
            ui.space(6.0);
            let src = source_row(ui, &mut p, &q, id, !on, "duck_source");
            let r = ui.alloc_fill(72.0).inset2(pad, 4.0);
            dynamics::ducking(ui, r, l.as_ref(), &src, &mut p);
            ui.scope(("rows", "duck"), |ui| rows(ui, &mut p, &["duck_amount", "duck_threshold", "duck_attack", "duck_release"], !on));
            ui.space(6.0);
        }
    }
    inserts(ui, s, &q, id, &addr);
    ui.pop_scope();
    p.apply(ui, s);
    revealed(ui);
}
/// The track that ducking, a gate or a compressor listens to as a list of the other tracks; the last two have their own sound as well. Returns
/// what is shown.
fn source_row(ui: &mut Ui, p: &mut Params, q: &Sequence, id: Id, off: bool, which: &'static str) -> String {
    let ducks = which == "duck_source";
    let names: Vec<(String, String, String)> = q
        .audio
        .iter()
        .enumerate()
        .filter(|(_, t)| t.id != id)
        .map(|(i, t)| (format!("track:{}", t.id), format!("A{}", i + 1), if t.name.is_empty() || t.name == format!("A{}", i + 1) { format!("A{}", i + 1) } else { format!("A{} {}", i + 1, t.name) }))
        .collect();
    let mut names = names;
    let cur = p.text(which).to_string();
    // (its own track is its own sound)
    let cur = if !ducks && cur == format!("track:{id}") { String::new() } else { cur };
    if !ducks {
        names.insert(0, (String::new(), "own".into(), tr("sound.own").text.into()));
    }
    let mut items: Vec<Choice> = names.iter().map(|(_, k, n)| Choice::new(k, n)).collect();
    let at = names.iter().position(|(k, ..)| *k == cur);
    // nothing was chosen, or the track is not there any more: it ducks nothing, and nothing is heard there
    let nothing = tr(if cur.is_empty() { "sound.no_source" } else { "sound.source_gone" });
    if at.is_none() {
        items.push(Choice::new("none", nothing.text));
    }
    let (mut pick, mut reset) = (None, false);
    if let Some(i) = p.index(which) {
        let v = p.value(i);
        let mut d = ParamDesc::choice(which, tr(if ducks { "sound.source" } else { "sound.key" }).text, &items);
        d.help = help(which, false);
        let v = ParamVal { v: [at.unwrap_or(items.len() - 1) as f32, 0.0, 0.0, 0.0], ..v };
        for act in dimmed(ui, off, |ui| ui.param_row(&d, &v)) {
            match act {
                // what the pointer is over is not chosen yet
                ParamAct::Set { v, phase: EditPhase::End | EditPhase::Once, .. } => pick = Some(v[0] as usize),
                ParamAct::Reset => reset = true,
                _ => {}
            }
        }
    }
    if reset {
        p.push(which, ParamAct::Reset);
    } else if let Some((key, ..)) = pick.and_then(|k| names.get(k)) {
        // its place in the list of all tracks
        let of = p.desc_of(which).and_then(|d| d.choices.iter().position(|c| c.key == key));
        if let Some(k) = of {
            p.edit(which, [k as f32, 0.0, 0.0, 0.0], EditPhase::Once);
        }
    }
    at.map_or(nothing.to_string(), |k| names[k].2.clone())
}
/// Type, frequency, gain and Q of the selected band.
pub(crate) fn band_rows(ui: &mut Ui, s: &Session, p: &mut Params, addr: &str, off: bool) {
    let sec = format!("{addr}.eq");
    let i = s.sub.iter().find_map(|o| if let Obj::Point(a, i) = o { (**a == *sec).then_some(*i as usize) } else { None });
    // the choice is remembered while another object is the subject
    let key = ui.id_of("band");
    if let Some(i) = i {
        *ui.state::<usize>(key) = i;
    }
    let i = (*ui.state::<usize>(key)).min(5);
    let t = ui.theme;
    let r = ui.alloc_fill(18.0).inset2(10.0, 0.0);
    ui.draw.text_in(r, &eq::band_name(i), T11.weight(600), t.text_2, Align::Left);
    let ids: [&'static str; 4] = std::array::from_fn(|k| schemas::track_audio().defs.iter().find(|d| d.id == format!("eq{}_{}", i + 1, ["type", "freq", "gain", "q"][k])).map_or("", |d| d.id));
    let kind = pn_audio::dsp::eq::BandKind::from_index(p.v(ids[0])[0].round() as i32);
    ui.scope(("band", i), |ui| {
        for (k, id) in ids.iter().enumerate() {
            let Some(n) = p.index(id) else { continue };
            if k == 2 && eq::is_cut(kind) {
                slope_row(ui, p, n, id, off);
                continue;
            }
            let acts = {
                let mut d = p.desc(n);
                d.name = [tr("eq.type").text, tr("eq.freq").text, tr("eq.gain").text, "Q"][k];
                let v = p.value(n);
                dimmed(ui, off, |ui| ui.param_row(&d, &v))
            };
            for a in acts {
                p.push(id, a);
            }
        }
    });
}
/// The slope of a cut band is kept in its gain.
fn slope_row(ui: &mut Ui, p: &mut Params, n: usize, id: &'static str, off: bool) {
    const SLOPES: [&str; 4] = ["6", "12", "18", "24"];
    let names = SLOPES.map(|s| format!("{s} dB/{}", pick("oct", "倍频程")));
    let items: Vec<Choice> = SLOPES.iter().zip(&names).map(|(k, n)| Choice::new(k, n)).collect();
    let acts = {
        let v = p.value(n);
        let at = eq::slope(v.v[0]) / 6 - 1;
        let d = ParamDesc::choice(id, tr("eq.slope").text, &items).def(1.0);
        let v = ParamVal { v: [at as f32, 0.0, 0.0, 0.0], ..v };
        dimmed(ui, off, |ui| ui.param_row(&d, &v))
    };
    for a in acts {
        let a = match a {
            ParamAct::Set { v, phase, .. } => ParamAct::Set { v: [(v[0] + 1.0) * 6.0, 0.0, 0.0, 0.0], comps: 1, delta: None, phase },
            a => a,
        };
        p.push(id, a);
    }
}
/// What is not visible in a control but matters when it is used.
fn help(id: &str, main: bool) -> &'static str {
    tr(match id {
        "pan" => "sound.help_pan",
        "pitch" => "sound.help_pitch",
        "lim_ceiling" if main => "sound.help_lim_main",
        "lim_ceiling" => "sound.help_lim",
        "duck_threshold" => "sound.help_duck",
        "gate_key" | "comp_key" => "sound.help_key",
        _ => return "",
    })
    .text
}
/// Effects of a strip in order: names, switches, their parameters when open.
fn inserts(ui: &mut Ui, s: &mut Session, q: &SequenceRef, id: Id, addr: &str) {
    let Some(st) = super::strip(q, id) else { return };
    let list: Vec<Effect> = st.fx.to_vec();
    let o = Section::new(Caption::keyed("inserts", tr("audio.inserts").text)).addr(&format!("{addr}.inserts")).show(ui);
    if !o.open {
        return;
    }
    effects(ui, s, &list, 0);
    let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
    let add = Button::new(Caption::keyed("add_effect", tr("audio.add_insert").text)).ghost().icon("plus");
    let w = add.wide(ui).max(120.0).min(r.w);
    let b = add.at(rect(r.x, r.y, w, 22.0)).show(ui);
    if let Some(x) = ui.menu_button(&b, || strip::insert_menu(&[])) {
        if let Some(k) = x.strip_prefix("fx:") {
            strip::add_effect(s, ui, json!({"op": "add", "target": addr, "type": k}));
        } else if x == "vst3:scan" {
            strip::scan(s, ui);
        }
    }
}
/// Audio effects with their parameters; `owner` is the clip, 0 for strips.
pub fn effects(ui: &mut Ui, s: &mut Session, list: &[Effect], owner: Id) {
    for e in list {
        let Some(sc) = schemas::audio_fx(&e.kind) else { continue };
        let a = format!("fx:{}", e.id);
        ui.push_scope(("fx", e.id as usize));
        let o = Obj::Fx(owner, e.id);
        let out = Section::new(Caption::keyed(sc.id, schema_name(sc))).addr(&a).enable(Some(e.enabled)).modified(sc.defs.iter().any(|d| !e.params.is_default(d.id))).object(true).show(ui);
        reveal(ui, &a, out.resp.rect);
        if out.resp.pressed {
            s.set_sub(o.clone());
        }
        if out.opened {
            crate::verbs::object::open_object(s, ui, &o);
        }
        if out.toggled {
            s.run(ui, "fx", json!({"op": if e.enabled { "disable" } else { "enable" }, "fx": a, "label": switch_word(e.enabled, schema_name(sc))}));
        }
        if out.reset {
            s.run(ui, "fx", json!({"op": "reset", "fx": a}));
        }
        if out.open {
            if let Some(mut p) = Params::of(s, std::slice::from_ref(&o), true, |_| true) {
                if sc.id == "eq" {
                    ui.space(6.0);
                    let h = ((ui.avail().w - 20.0) * 0.62).clamp(150.0, 260.0).round();
                    let r = ui.alloc_fill(h).inset2(10.0, 0.0);
                    eq::canvas(ui, s, r, &a, &mut p, e.enabled, None);
                    band_rows(ui, s, &mut p, &a, !e.enabled);
                    rows(ui, &mut p, &["output"], !e.enabled);
                } else {
                    PropertyGrid::new("params").show(ui, &mut Flat(&mut p));
                }
                p.apply(ui, s);
            }
            ui.space(4.0);
        }
        ui.pop_scope();
    }
}
/// Parameters of an effect without sections of their own inside the effect's section.
struct Flat<'a>(&'a mut Params);
impl ParamSource for Flat<'_> {
    fn count(&self) -> usize {
        self.0.count()
    }
    fn desc(&self, i: usize) -> ParamDesc<'_> {
        ParamDesc { group: "", ..self.0.desc(i) }
    }
    fn value(&self, i: usize) -> ParamVal<'_> {
        self.0.value(i)
    }
    fn act(&mut self, i: usize, act: ParamAct) {
        self.0.act(i, act)
    }
}
/// The clip has sound of its own.
pub fn audible(p: &Project, c: &Clip) -> bool {
    match c.kind {
        ClipKind::Media => p.media.get(&c.media).is_some_and(|m| !m.info.audio.is_empty()),
        ClipKind::Compound | ClipKind::Multicam => true,
        _ => false,
    }
}
/// Numbers of the last measurement of these clips and what can be done with them.
#[derive(Clone, Default)]
struct Measured {
    of: Vec<String>,
    text: String,
}
pub(crate) fn loudness(ui: &mut Ui, s: &mut Session, clips: &[ClipRef], addrs: &[String]) {
    let t = ui.theme;
    let r = ui.alloc_fill(28.0);
    let key = ui.id_of("measured");
    let b = r.inset2(10.0, 3.0);
    if Button::new(Caption::keyed("measure", tr("sound.measure").text)).icon("loudness").at(rect(b.x, b.y, 88.0, 22.0)).show(ui).clicked {
        let text = match s.run(ui, "audio_measure", json!({"op": "clips", "clips": addrs})) {
            Some(o) => o.json["clips"]
                .as_array()
                .and_then(|v| v.first())
                .map(|m| {
                    let n = |k: &str| m[k].as_f64().map_or("−∞".to_string(), |x| db_text(x as f32, 1));
                    if m["skipped"].is_string() {
                        m["skipped"].as_str().unwrap_or("").to_string()
                    } else if m["integrated_lufs"].is_null() {
                        tr("sound.silent").to_string()
                    } else {
                        trf("sound.numbers", &[("i", &n("integrated_lufs")), ("t", &n("true_peak_dbtp")), ("r", &n("range_lu"))])
                    }
                })
                .unwrap_or_default(),
            None => String::new(),
        };
        *ui.state::<Measured>(key) = Measured { of: addrs.to_vec(), text };
    }
    let n = Button::new(Caption::keyed("normalise", tr("sound.normalise").text)).icon("normalize").at(rect(b.x + 94.0, b.y, 110.0f32.min(b.w - 94.0), 22.0)).show(ui);
    let many = clips.len() > 1;
    let menu = || {
        let mut m = Menu::new();
        for l in ["-14", "-16", "-23", "-27"] {
            m = m.item(&format!("lufs:{l}"), trf("sound.to_lufs", &[("n", &l.replace('-', "−"))]));
        }
        m = m.sep();
        for l in ["-1", "-3", "-6"] {
            m = m.item(&format!("peak:{l}"), trf("sound.to_peak", &[("n", &l.replace('-', "−"))]));
        }
        m = m.item("true_peak:-1", trf("sound.to_tp", &[("n", "−1")]));
        if many {
            m = m.sep().item("lufs:-23:together", tr("sound.together").text);
        }
        m
    };
    if let Some(x) = ui.menu_button(&n, menu) {
        let mut it = x.split(':');
        let (mode, level) = (it.next().unwrap_or("lufs").to_string(), it.next().and_then(|l| l.parse::<f64>().ok()).unwrap_or(-23.0));
        let args = json!({"op": "normalize", "clips": addrs, "mode": mode, "level": level, "relative": it.next().is_some()});
        normalise(s, ui, args);
    }
    let m = ui.state::<Measured>(key).clone();
    // the line is there before the numbers: they move nothing
    let known = m.of == addrs && !m.text.is_empty();
    let r = ui.alloc_fill(18.0).inset2(10.0, 0.0);
    let (text, ink) = if known { (m.text.as_str(), t.text_2) } else { (tr("sound.unmeasured").text, t.text_3) };
    ui.draw.text_elided(r, text, N10, ink, Align::Left, Elide::End);
}
/// Runs a normalise command and says what was left out (E-3).
pub fn normalise(s: &mut Session, ui: &mut Ui, args: serde_json::Value) {
    if let Some(o) = s.run(ui, "audio_process", args) {
        let skipped = o.json["skipped"].as_array().map_or(0, |v| v.len());
        let warn = o.json["warning"].as_str().map(str::to_string);
        if skipped > 0 {
            let x = &o.json["skipped"][0];
            s.toast(ui, Toast::new(ToastKind::Warn, format!("{} {}: {}", tr("audio.skipped").text, x["name"].as_str().unwrap_or(""), x["reason"].as_str().unwrap_or(""))));
        } else if let Some(w) = warn {
            s.toast(ui, Toast::new(ToastKind::Warn, w));
        }
    }
}
pub(crate) fn repair(ui: &mut Ui, s: &mut Session, clips: &[ClipRef], addrs: &[String]) {
    let r = ui.alloc_fill(28.0);
    let b = r.inset2(10.0, 3.0);
    let o = Button::new(Caption::keyed("repair", tr("sound.repair").text)).icon("denoise").at(rect(b.x, b.y, 88.0, 22.0)).show(ui);
    super::produce::button(ui, s, rect(b.x + 94.0, b.y, 110.0f32.min(b.w - 94.0), 22.0), clips, addrs);
    let menu = || {
        let mut m = Menu::new();
        for k in REPAIR {
            if let Some(sc) = schemas::audio_fx(k) {
                let has = clips.iter().all(|c| c.afx.iter().any(|e| e.kind == k));
                m = m.item(k, schema_name(sc)).icon(strip::fx_icon(k)).checked(has);
            }
        }
        m.sep().item("eq", schemas::audio_fx("eq").map_or("EQ", schema_name)).icon("eq")
    };
    if let Some(k) = ui.menu_button(&o, menu) {
        // a chosen repair that is there already is taken away again
        let with: Vec<String> = clips.iter().flat_map(|c| c.afx.iter().filter(|e| e.kind == k).map(|e| format!("fx:{}", e.id))).collect();
        if with.is_empty() {
            s.run(ui, "fx", json!({"op": "add", "clips": addrs, "type": k, "domain": "audio"}));
        } else {
            s.run(ui, "fx", json!({"op": "remove", "fxs": with}));
        }
    }
}
