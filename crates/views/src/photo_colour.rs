//! The colour of a photo or of its set: a look, white balance, saturation, eight colours by themselves, the colour of shadows, midtones and highlights.
use crate::desk::cap;
use crate::params::Params;
use crate::photo_desk::{alone, choice, head, number, row, try_out};
use crate::session::Session;
use pn_commands::tools::photo_white::LIGHTS;
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("photo.black_and_white", "Black and white", "黑白"),
    ("photo.look", "Look", "风格"),
    ("photo.look_amount", "Amount of the look", "风格强度"),
    ("photo.no_look", "None", "无"),
    ("photo.white_balance", "White balance", "白平衡"),
    ("photo.white.as_shot", "Camera", "相机"),
    ("photo.white.auto", "Auto", "自动"),
    ("photo.white.daylight", "Daylight", "日光"),
    ("photo.white.cloudy", "Cloudy", "阴天"),
    ("photo.white.shade", "Shade", "阴影"),
    ("photo.white.tungsten", "Tungsten", "钨丝灯"),
    ("photo.white.fluorescent", "Fluorescent", "荧光灯"),
    ("photo.white.flash", "Flash", "闪光灯"),
    ("photo.white.own", "Custom", "自定"),
    ("photo.mixer", "Mixer", "混色"),
    ("photo.hue", "Hue", "色相"),
    ("photo.saturation", "Saturation", "饱和度"),
    ("photo.luminance", "Luminance", "亮度"),
    ("photo.red", "Red", "红"),
    ("photo.orange", "Orange", "橙"),
    ("photo.yellow", "Yellow", "黄"),
    ("photo.green", "Green", "绿"),
    ("photo.aqua", "Aqua", "青"),
    ("photo.blue", "Blue", "蓝"),
    ("photo.purple", "Purple", "紫"),
    ("photo.magenta", "Magenta", "品红"),
    ("photo.grading", "Grading", "分级"),
    ("photo.shadows", "Shadows", "阴影"),
    ("photo.midtones", "Midtones", "中间调"),
    ("photo.highlights", "Highlights", "高光"),
    ("photo.global", "Global", "整体"),
    ("photo.grading_balance", "Balance", "平衡"),
    ("photo.vibrance", "Vibrance", "自然饱和度"),
    ("photo.temperature", "Temperature", "色温"),
    ("photo.tint", "Tint", "色调"),
];
/// Colours of the mixer: name, the vector of the node, and its swatch.
const COLOURS: [(&str, &str, u32); 8] = [
    ("photo.red", "slice_red", 0xB8_5A_55),
    ("photo.orange", "slice_skin", 0xC0_84_52),
    ("photo.yellow", "slice_yellow", 0xB7_A6_4C),
    ("photo.green", "slice_green", 0x63_96_5A),
    ("photo.aqua", "slice_cyan", 0x55_99_9E),
    ("photo.blue", "slice_blue", 0x5A_7C_B4),
    ("photo.purple", "slice_purple", 0x83_6B_B4),
    ("photo.magenta", "slice_magenta", 0xB0_62_9A),
];
/// Wheels of the grading: the parameter of the node.
const WHEELS: [(&str, &str); 4] = [("photo.shadows", "log_shadow"), ("photo.midtones", "log_mid"), ("photo.highlights", "log_high"), ("photo.global", "offset")];
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, r: Rect) {
    ScrollArea::vertical("photo").gap(0.0).show(ui, r, |ui| {
        let nodes = s.target_nodes();
        let Some(mut p) = Params::of(s, &nodes, false, |d| matches!(d.id, "temp" | "tint" | "saturation" | "color_boost" | "offset") || matches!(d.group, "slice" | "log")) else { return };
        // a part of the photo has no development and no look of its own
        let part = s.target_node().and_then(|(k, n)| s.node(k, n)).is_some_and(|n| !n.windows.is_empty());
        let raw = s.f.p.media.get(&c.media).filter(|m| m.is_raw_photo() && !part).cloned();
        if !part {
            look(ui, s, c);
            white(ui, s, c, raw.as_deref(), &p);
        }
        match &raw {
            Some(m) => kelvin(ui, s, c, m),
            None => ["temp", "tint"].iter().for_each(|id| row(ui, &mut p, id)),
        }
        ["color_boost", "saturation"].iter().for_each(|id| row(ui, &mut p, id));
        let grey = crate::photo_desk::now(s, c, "black_and_white") > 0.0;
        crate::photo_desk::switch(ui, s, c, "photo.black_and_white", "black_and_white", grey, 100.into(), 0.into());
        if head(ui, "photo.mixer") {
            mixer(ui, &mut p)
        }
        if head(ui, "photo.grading") {
            grading(ui, &mut p);
            balance(ui, s, c, &p)
        }
        p.apply(ui, s);
    });
}
fn look(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip) {
    let (now, mix) = pn_commands::tools::photo_looks::now(c);
    let zh = pn_ui::i18n::lang() == pn_ui::prelude::Lang::Zh;
    let all = pn_color::looks::LOOKS;
    let mut items = vec![Choice::new("", tr("photo.no_look").text)];
    items.extend(all.iter().map(|l| Choice::new(l.id, if zh { l.zh } else { l.en })));
    let file = now.rsplit('/').next().unwrap_or("").to_string();
    let at = match now.strip_prefix("builtin:") {
        Some(id) => all.iter().position(|l| l.id == id).map_or(0, |i| i + 1),
        None if now.is_empty() => 0,
        None => {
            items.push(Choice::new("file", &file));
            items.len() - 1
        }
    };
    if let Some((i, phase)) = choice(ui, "look", tr("photo.look").text, &items, at) {
        // (a file that is there already is named by where it lies)
        let k = if items[i].key == "file" { now.as_str() } else { items[i].key };
        try_out(ui, s, c, phase, serde_json::json!({"look": k}), tr("photo.look").text)
    }
    if !now.is_empty() {
        let d = ParamDesc::float("look_amount", tr("photo.look_amount").text).range(0.0, 100.0).def(100.0).decimals(0).unit("%");
        number(ui, s, c, &d, mix * 100.0, alone(s), "")
    }
}
fn white(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, raw: Option<&pn_model::MediaItem>, p: &Params) {
    const NAMES: [&str; 9] = ["photo.white.as_shot", "photo.white.auto", "photo.white.daylight", "photo.white.cloudy", "photo.white.shade", "photo.white.tungsten", "photo.white.fluorescent", "photo.white.flash", "photo.white.own"];
    let own = NAMES.len() - 1;
    let at = match raw.map(|m| m.decode.raw.kelvin) {
        Some(0) => 0,
        // (the photos of a set have one, so that they are alike: nobody chose it)
        Some(_) if pn_commands::tools::photo_white::as_shot(&s.f.p, c) => 0,
        Some(k) => LIGHTS.iter().position(|l| l.1 as u16 == k).map_or(own, |i| i + 2),
        None if p.v("temp")[0] == 0.0 && p.v("tint")[0] == 0.0 => 0,
        None => own,
    };
    // a picture that a camera made has no kinds of light; "own" is what is there when it is none of the others
    let shown: Vec<usize> = (0..NAMES.len()).filter(|i| (*i < 2 || raw.is_some() && *i < own) || *i == own && at == own).collect();
    let items: Vec<Choice> = shown.iter().map(|i| Choice::new(&NAMES[*i]["photo.white.".len()..], tr(NAMES[*i]).text)).collect();
    let here = shown.iter().position(|i| *i == at).unwrap_or(0);
    // the eyedropper stands where other rows have their keyframes
    let top = ui.avail();
    let chosen = choice(ui, "white_balance", tr("photo.white_balance").text, &items, here);
    let on = s.pick.aim == Some(crate::desk::pick::Aim::Grey);
    IconButton::cmd("pick.grey").small().on(on).at(rect(top.r() - 26.0, top.y + 2.0, 20.0, 20.0)).show(ui);
    // (found again when it is chosen again)
    let Some((i, phase)) = chosen else { return };
    let name = tr("photo.white_balance").text;
    // as it is: what is chosen by itself is looked for in the background, when it is chosen
    let still = match raw {
        Some(m) if m.decode.raw.kelvin > 0 => serde_json::json!({"raw_temperature": m.decode.raw.kelvin, "raw_tint": m.decode.raw.tint as f32 / 10.0}),
        Some(_) => serde_json::json!({"white_balance": "as_shot"}),
        None => serde_json::json!({"temp": p.v("temp")[0], "tint": p.v("tint")[0]}),
    };
    match items[i].key {
        "auto" if phase.finishes() && phase != EditPhase::Cancel => {
            if phase == EditPhase::End {
                try_out(ui, s, c, EditPhase::Cancel, still, name)
            }
            let a = serde_json::json!({"op": "edit", "ids": [format!("clip:{}", c.id)], "alone": alone(s), "values": {"white_balance": "auto"}, "label": format!("{name} · {}", c.name)});
            crate::verbs::grade::background(s, ui, name, "eyedropper", "photo", a, |_| None)
        }
        "auto" | "own" => try_out(ui, s, c, phase, still, name),
        k => try_out(ui, s, c, phase, serde_json::json!({"white_balance": k}), name),
    }
}
/// Light for which camera RAW is developed.
fn kelvin(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, m: &pn_model::MediaItem) {
    let says = |k: &str| m.info.meta.get(k).and_then(|t| t.parse::<f32>().ok());
    let r = &m.decode.raw;
    let (k, t) = (says("raw.kelvin").unwrap_or(5500.0), says("raw.tint").unwrap_or(0.0));
    let names = pn_commands::tools::RAW_WHITE.map(crate::params::param_name);
    let alone = crate::photo_desk::alone(s);
    // what import evened in a set is where it begins
    let (k, t) = if pn_commands::tools::photo_white::as_shot(&s.f.p, c) && r.kelvin != 0 { (r.kelvin as f32, r.tint as f32 / 10.0) } else { (k.round(), t.round()) };
    let d = ParamDesc::float("raw_temperature", names[0]).soft(2000.0, 12_000.0).hard(2000.0, 50_000.0).def(k).decimals(0).unit("K");
    number(ui, s, c, &d, if r.kelvin == 0 { k } else { r.kelvin as f32 }, alone, "");
    let d = ParamDesc::float("raw_tint", names[1]).soft(-50.0, 50.0).hard(-150.0, 150.0).def(t).decimals(0);
    number(ui, s, c, &d, if r.kelvin == 0 { t } else { r.tint as f32 / 10.0 }, alone, "")
}
/// Eight colours; the lit one has its three values below.
fn mixer(ui: &mut Ui, p: &mut Params) {
    ui.space(6.0);
    let id = ui.make_id("lit");
    let mut lit = *ui.state::<usize>(id);
    let mut line = ui.alloc_fill(28.0).inset2(dim::PAD, 0.0);
    let w = (line.w / COLOURS.len() as f32).floor();
    for (i, (name, param, hex)) in COLOURS.iter().enumerate() {
        let b = line.cut_l(w).inset2(2.0, 0.0);
        let o = {
            let id = ui.make_id(*name);
            let o = ui.interact(b, id, Sense::BUTTON);
            let sw = b.top_strip(20.0);
            let t = ui.theme;
            if i == lit {
                ui.draw.rrect(sw.inset(-2.0), 5.0, t.text_1);
                ui.draw.rrect(sw.inset(-1.0), 4.0, t.bg_panel)
            }
            ui.draw.rrect(sw, 3.0, rgb(*hex));
            if p.v(param)[..3] != [0.0; 3] {
                ui.draw.circle(pn_base::vec2(sw.cx(), sw.b() + 4.5), 1.5, t.text_2)
            }
            ui.tooltip(&o, tr(name).text, None, None);
            ui.node(id, *name, b, Role::Button, tr(name).text, |n| {
                n.flag(Flags::SELECTED, i == lit);
            });
            o
        };
        if o.pressed {
            lit = i
        }
    }
    *ui.state::<usize>(id) = lit;
    let param = COLOURS[lit].1;
    // (what is denser is darker)
    for (name, place, way) in [("photo.hue", 2, 1.0), ("photo.saturation", 1, 1.0), ("photo.luminance", 0, -1.0)] {
        part(ui, p, param, tr(name).text, place, way)
    }
}
/// One number of a vector of the colour slice.
fn part(ui: &mut Ui, p: &mut Params, param: &str, name: &str, place: usize, way: f32) {
    let Some(i) = p.index(param) else { return };
    let full = p.value(i).v;
    let key = format!("{param}.{place}");
    let addr = format!("{}[{place}]", p.value(i).addr);
    let d = ParamDesc::float(&key, name).range(-100.0, 100.0).def(0.0).decimals(0);
    let r = ui.alloc_fill(dim::ROW);
    for a in ui.param_at(r, &d, &ParamVal::scalar(0.0 + full[place] * way).addr(&addr), ParamLook::Row) {
        let set = |v: f32, phase| {
            let mut n = full;
            n[place] = 0.0 + v * way;
            ParamAct::Set { v: n, comps: 1 << place, delta: None, phase }
        };
        match a {
            ParamAct::Set { v, phase, .. } => p.act(i, set(v[0], phase)),
            ParamAct::Exact(v) => p.act(i, set(v as f32, EditPhase::Once)),
            ParamAct::Reset => p.act(i, set(0.0, EditPhase::Once)),
            _ => (),
        }
    }
}
/// One wheel for shadows, midtones, highlights or everything.
fn grading(ui: &mut Ui, p: &mut Params) {
    ui.space(6.0);
    let id = ui.make_id("wheel");
    let mut at = *ui.state::<usize>(id);
    let items: Vec<Choice> = WHEELS.iter().map(|w| Choice::new(w.1, tr(w.0).text)).collect();
    let r = ui.alloc_fill(dim::CTL_S).inset2(dim::PAD, 0.0);
    Segmented::new(cap("photo.grading"), &items).at(r).show(ui, &mut at);
    *ui.state::<usize>(id) = at;
    let r = ui.alloc_fill(172.0).inset2(dim::PAD, 4.0);
    let w = r.w.min(176.0);
    let cell = rect((r.cx() - w * 0.5).round(), r.y, w, r.h);
    crate::desk::show_acts(ui, p, WHEELS[at].1, None, |ui, d, v| {
        let d = ParamDesc { animatable: false, name: tr(WHEELS[at].0).text, ..*d };
        ColorWheel::new(&d, 0.0, 0.25, 0.00125).show(ui, cell, v)
    });
}
/// Where shadows end and highlights begin, as one number.
fn balance(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, p: &Params) {
    let now = pn_commands::tools::photo_values::balance(p.v("log_low_range")[0], p.v("log_high_range")[0]);
    let d = ParamDesc::float("grading_balance", tr("photo.grading_balance").text).range(-100.0, 100.0).def(0.0).decimals(0);
    number(ui, s, c, &d, now, alone(s), "")
}
