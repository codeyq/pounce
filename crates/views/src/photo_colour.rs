//! The colour of a photo or of its set: a look, white balance, saturation, eight colours by themselves, the colour of shadows, midtones and highlights.
use crate::desk::cap;
use crate::params::Params;
use crate::objects::Obj;
use crate::photo_desk::{Has, alone, choice, choice_beside, has, head, number, row, said, try_out};
use crate::session::Session;
use pn_commands::tools::photo_values as values;
use pn_commands::tools::photo_white::{self as white, Gave, LIGHTS};
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("photo.black_and_white", "Black and white", "黑白"),
    ("photo.profile", "Profile", "配置文件"),
    ("photo.profile.camera", "As in the camera", "相机画面"),
    ("photo.profile.neutral", "Neutral", "中性"),
    ("photo.profile.import", "Import…", "导入…"),
    ("photo.profile_amount", "Profile amount", "配置强度"),
    ("photo.look", "Look", "风格"),
    ("photo.look_amount", "Look amount", "风格强度"),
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
    ("photo.grading_hue", "Hue", "色相"),
    ("photo.grading_saturation", "Saturation", "饱和度"),
    ("photo.grading_luminance", "Luminance", "亮度"),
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
        let part = s.target_node().and_then(|(k, n)| s.node(k, n)).is_some_and(pn_commands::tools::photo_parts::is_mask);
        let raw = s.f.p.media.get(&c.media).filter(|m| m.is_raw_photo() && !part).cloned();
        if !part {
            if let Some(m) = &raw {
                profile(ui, s, c, m)
            }
            look(ui, s, c);
            white(ui, s, c, raw.as_deref(), &p);
        }
        match &raw {
            Some(m) => kelvin(ui, s, c, m),
            None => ["temp", "tint"].iter().for_each(|id| row(ui, &mut p, id)),
        }
        ["color_boost", "saturation"].iter().for_each(|id| row(ui, &mut p, id));
        if !part {
            let grey = has(s, c, |x| crate::photo_desk::now(s, x, "black_and_white"));
            crate::photo_desk::switch(ui, s, c, "photo.black_and_white", "black_and_white", grey, 100.into(), 0.into())
        }
        if head(ui, "photo.mixer") {
            mixer(ui, s, c, &mut p, part, &nodes)
        }
        if crate::photo_desk::head_low(ui, "photo.grading", r.h < 520.0) {
            grading(ui, &mut p);
            balance(ui, s, c, &nodes)
        }
        p.apply(ui, s);
    });
}
/// How the colours of a camera begin: as it showed them, neutral, by the profile of the file or of one that a person has.
fn profile(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, m: &pn_model::MediaItem) {
    use pn_commands::tools::photo_profile::{self as pp, Profile};
    let (now, amount) = pp::now(c);
    let file = |p: &str| pp::name(p).unwrap_or_else(|| p.rsplit('/').next().unwrap_or(p).to_string());
    // those of the file, of the library and the one that it has
    let mut files: Vec<(String, String)> = pp::name(&m.path).map(|n| (m.path.clone(), n)).into_iter().collect();
    let library = s.app.engine.looks.library(&s.f.p).map_or(vec![], |l| l.files.iter().filter(|f| f.path.ends_with(".dcp") && pp::fits(&f.path, m)).map(|f| f.path.to_string()).collect());
    for p in library.into_iter().chain(if let Profile::File(p) = &now { Some(p.clone()) } else { None }) {
        if !files.iter().any(|f| f.0 == p) {
            files.push((p.clone(), file(&p)))
        }
    }
    let mut items = vec![Choice::new("camera", tr("photo.profile.camera").text), Choice::new("neutral", tr("photo.profile.neutral").text)];
    items.extend(files.iter().map(|f| Choice::new(&f.0, &f.1)));
    items.push(Choice::new("import", tr("photo.profile.import").text));
    let at = match &now {
        Profile::Camera => 0,
        Profile::Neutral => 1,
        Profile::File(p) => 2 + files.iter().position(|f| f.0 == *p).unwrap_or(0),
    };
    let name = tr("photo.profile").text;
    let mixed = crate::photo_desk::all(s, c).iter().any(|x| pp::now(x).0 != now);
    if let Some((i, phase)) = choice(ui, "profile", name, &items, at, mixed) {
        let k = items[i].key;
        if k == "import" && phase.finishes() && phase != EditPhase::Cancel {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["dcp"]));
            ui.state::<Asked>(asked()).0 = Some(t)
        }
        // (it is seen as it is while that line is lit)
        try_out(ui, s, c, name, items[i].text, phase, (k != "import").then(|| serde_json::json!({"profile": k})))
    }
    let chosen = ui.state::<Asked>(asked()).0.as_ref().and_then(|t| t.poll());
    if let Some(p) = chosen {
        ui.state::<Asked>(asked()).0 = None;
        if let Some(p) = p.first()
            && let Some(o) = s.run(ui, "lut", serde_json::json!({"op": "import", "paths": [p]}))
        {
            match o.json["imported"][0].as_str() {
                Some(p) => crate::photo_desk::act(ui, s, c, serde_json::json!({"profile": p}), name),
                None => ui.toast(Toast::new(ToastKind::Error, o.json["failed"][0]["error"].as_str().unwrap_or_default())),
            }
        }
    }
    if now != Profile::Neutral {
        let d = ParamDesc::float("profile_amount", tr("photo.profile_amount").text).range(0.0, 200.0).def(100.0).decimals(0).unit("%");
        number(ui, s, c, &d, has(s, c, |x| if pp::now(x).0 == Profile::Neutral { amount } else { pp::now(x).1 } * 100.0), alone(s), "")
    }
}
/// A file that a person chooses.
#[derive(Default)]
struct Asked(Option<Ticket<Vec<std::path::PathBuf>>>);
fn asked() -> Id {
    Id::new("photo.profile.asked")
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
    let has_look = pn_commands::tools::photo_looks::now;
    let mixed = crate::photo_desk::all(s, c).iter().any(|x| has_look(x).0 != now);
    if let Some((i, phase)) = choice(ui, "look", tr("photo.look").text, &items, at, mixed) {
        // (a file that is there already is named by where it lies)
        let k = if items[i].key == "file" { now.as_str() } else { items[i].key };
        try_out(ui, s, c, tr("photo.look").text, items[i].text, phase, Some(serde_json::json!({"look": k})))
    }
    if !now.is_empty() {
        let d = ParamDesc::float("look_amount", tr("photo.look_amount").text).range(0.0, 200.0).def(100.0).decimals(0).unit("%");
        number(ui, s, c, &d, has(s, c, |x| if has_look(x).0.is_empty() { mix } else { has_look(x).1 } * 100.0), alone(s), "")
    }
}
fn white(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, raw: Option<&pn_model::MediaItem>, p: &Params) {
    const NAMES: [&str; 9] = ["photo.white.as_shot", "photo.white.auto", "photo.white.daylight", "photo.white.cloudy", "photo.white.shade", "photo.white.tungsten", "photo.white.fluorescent", "photo.white.flash", "photo.white.own"];
    let own = NAMES.len() - 1;
    let step = s.app.engine.doc.position().0;
    // what Auto gave it, as long as it has it (an undo takes it back, a value that is changed by hand is its own)
    let by_auto = |x: &pn_model::Clip| {
        let Some(gave) = s.app.white_autos.gave(&s.f.p, x.id, step) else { return false };
        let near = |a: f32, b: f32, d: f32| (a - b).abs() < d;
        match (gave, s.f.p.media.get(&x.media).filter(|m| m.is_raw_photo())) {
            (Gave::AsShot, Some(_)) => pn_commands::tools::photo_white::as_shot(&s.f.p, x),
            (Gave::Raw(k, t), Some(m)) => near(m.decode.raw.kelvin as f32, k, 1.0) && near(m.decode.raw.tint as f32 / 10.0, t, 0.11),
            // (the node of the photo that is looked at is the one whose values are here)
            (Gave::Node(t, q), None) => x.id == c.id && near(p.v("temp")[0], t, 0.01) && near(p.v("tint")[0], q, 0.01),
            _ => false,
        }
    };
    let of = |c: &pn_model::Clip| match s.f.p.media.get(&c.media).map_or(0, |m| m.decode.raw.kelvin) {
        _ if by_auto(c) => 1,
        0 => 0,
        // (the photos of a set have one, so that they are alike: nobody chose it)
        _ if pn_commands::tools::photo_white::as_shot(&s.f.p, c) => 0,
        k => LIGHTS.iter().position(|l| l.1 as u16 == k).map_or(own, |i| i + 2),
    };
    let mixed = raw.is_some() && has(s, c, |x| of(x) as f32).mixed();
    let at = match raw {
        Some(_) => of(c),
        None if by_auto(c) => 1,
        None if p.v("temp")[0] == 0.0 && p.v("tint")[0] == 0.0 => 0,
        None => own,
    };
    // a picture that a camera made has no kinds of light; "own" is what is there when it is none of the others
    let shown: Vec<usize> = (0..NAMES.len()).filter(|i| (*i < 2 || raw.is_some() && *i < own) || *i == own && at == own).collect();
    let items: Vec<Choice> = shown.iter().map(|i| Choice::new(&NAMES[*i]["photo.white.".len()..], tr(NAMES[*i]).text)).collect();
    let here = shown.iter().position(|i| *i == at).unwrap_or(0);
    // the eyedropper stands beside it
    let top = ui.avail();
    let chosen = choice_beside(ui, "white_balance", tr("photo.white_balance").text, &items, here, mixed, 22.0);
    let on = s.pick.aim == Some(crate::desk::pick::Aim::Grey);
    IconButton::cmd("pick.grey").small().on(on).at(rect(top.r() - 26.0, top.y + 2.0, 20.0, 20.0)).show(ui);
    // (found again when it is chosen again)
    let Some((i, phase)) = chosen else { return };
    let name = tr("photo.white_balance").text;
    // what is chosen now is what it reads, whatever Auto gave it before
    if phase.finishes() && phase != EditPhase::Cancel {
        crate::photo_desk::all(s, c).iter().for_each(|x| s.app.white_autos.forget(&s.f.p, x.id))
    }
    match items[i].key {
        "auto" if phase.finishes() && phase != EditPhase::Cancel => {
            try_out(ui, s, c, name, items[i].text, EditPhase::Cancel, None);
            let a = serde_json::json!({"op": "edit", "ids": crate::photo_desk::ids(s, c), "alone": alone(s), "values": {"white_balance": "auto"}, "label": crate::photo_desk::step(s, c, alone(s), name)});
            // where nothing in it is surely grey it stays as shot: the command says why, and so does the page; the list reads Auto
            crate::verbs::grade::background_answer(s, ui, name, "eyedropper", "photo", a, |o| {
                o["warnings"].as_array()?.iter().filter_map(|w| w.as_str()).find(|w| w.starts_with("white_balance:")).map(str::to_string)
            })
        }
        // as it is: what is chosen by itself is looked for in the background, when it is chosen
        k => try_out(ui, s, c, name, items[i].text, phase, (!matches!(k, "auto" | "own")).then(|| serde_json::json!({"white_balance": k}))),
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
    let (k, t) = if pn_commands::tools::photo_white::as_shot(&s.f.p, c) && r.kelvin != 0 { (r.kelvin as f32, (r.tint as f32 / 10.0).round()) } else { (k.round(), t.round()) };
    let d = ParamDesc::float("raw_temperature", names[0]).soft(2000.0, 12_000.0).hard(2000.0, 50_000.0).def(k).decimals(0).unit("K");
    let now = |i: usize| {
        // (what a camera developed has none: it says nothing of the others)
        let of = |x: &pn_model::Clip| s.f.p.media.get(&x.media).filter(|m| m.is_raw_photo()).map_or_else(|| white::now(m)[i], |m| white::now(m)[i]);
        has(s, c, |x| of(x).round() as f32)
    };
    let (k_now, t_now) = (now(0), now(1));
    number(ui, s, c, &d, k_now, alone, "");
    let d = ParamDesc::float("raw_tint", names[1]).soft(-50.0, 50.0).hard(-150.0, 150.0).def(t).decimals(0);
    number(ui, s, c, &d, t_now, alone, "")
}
/// The colour of the mixer that is lit.
fn lit_colour(ui: &mut Ui) -> &mut usize {
    ui.state::<usize>(Id::new("photo.mixer.lit"))
}
/// The colour that a value of `photo op=edit` is of ("blue_hue": photo.blue).
pub(crate) fn swatch(k: &str) -> Option<&'static str> {
    values::place(k)?;
    COLOURS.iter().map(|c| c.0).find(|c| c.strip_prefix("photo.") == k.split('_').next())
}
/// That colour is lit from now on.
pub(crate) fn show_colour(ui: &mut Ui, s: &mut Session, name: &str) {
    if let Some(i) = COLOURS.iter().position(|c| c.0 == name) {
        crate::photo_point::put_out(ui, s);
        *lit_colour(ui) = i
    }
}
/// Eight colours, and those that were picked; the lit one has its values below.
fn mixer(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, p: &mut Params, masked: bool, nodes: &[Obj]) {
    ui.space(6.0);
    let mut lit = *lit_colour(ui);
    let mut line = ui.alloc_fill(28.0).inset2(dim::PAD, 0.0);
    let pipette = if masked { None } else { Some(line.cut_r(26.0)) };
    let w = (line.w / COLOURS.len() as f32).floor();
    let own = !masked && crate::photo_point::lit_here(ui, s, c);
    for (i, (name, param, hex)) in COLOURS.iter().enumerate() {
        let b = line.cut_l(w).inset2(2.0, 0.0);
        let o = {
            let id = ui.make_id(*name);
            let o = ui.interact(b, id, Sense::BUTTON);
            let sw = b.top_strip(20.0);
            let t = ui.theme;
            if i == lit && !own {
                ui.draw.rrect(sw.inset(-2.0), 5.0, t.text_1);
                ui.draw.rrect(sw.inset(-1.0), 4.0, t.bg_panel)
            }
            ui.draw.rrect(sw, 3.0, rgb(*hex));
            if p.v(param)[..3] != [0.0; 3] {
                ui.draw.circle(pn_base::vec2(sw.cx(), sw.b() + 4.5), 1.5, t.text_2)
            }
            ui.tooltip(&o, tr(name).text, None, None);
            ui.node(id, *name, b, Role::Button, tr(name).text, |n| {
                n.flag(Flags::SELECTED, i == lit && !own);
            });
            o
        };
        if o.pressed {
            lit = i;
            crate::photo_point::put_out(ui, s)
        }
    }
    *lit_colour(ui) = lit;
    if let Some(r) = pipette
        && crate::photo_point::ui(ui, s, c, rect(r.x + 3.0, r.y, 20.0, 20.0))
    {
        return;
    }
    let (colour, param) = (COLOURS[lit].0.trim_start_matches("photo."), COLOURS[lit].1);
    // (what is denser is darker)
    for (name, place, way) in [("photo.hue", 2, 1.0), ("photo.saturation", 1, 1.0), ("photo.luminance", 0, -1.0)] {
        let has = of_nodes(s, nodes, &format!("{colour}_{}", name.trim_start_matches("photo.")));
        part(ui, p, param, tr(name).text, place, way, &has)
    }
}
/// What the nodes that change have of a value of `photo op=edit`.
fn of_nodes(s: &Session, nodes: &[Obj], k: &str) -> Has {
    Has::of(nodes.iter().map(|o| if let Obj::Node(owner, n) = o { s.node(*owner, *n).and_then(|n| values::now(n, k)) } else { None }.unwrap_or(0.0) as f32))
}
/// What a node does to the eight colours, by the keys of their rows.
pub(crate) fn mixed(n: &pn_model::Node) -> Vec<(String, f32)> {
    let each = |(colour, param, _): &(&str, &str, u32)| [("hue", 2), ("saturation", 1), ("luminance", 0)].map(|(k, place)| (format!("{param}.{place}"), values::now(n, &format!("{}_{k}", colour.trim_start_matches("photo."))).unwrap_or(0.0) as f32));
    COLOURS.iter().flat_map(each).collect()
}
/// One number of a vector of the colour slice.
fn part(ui: &mut Ui, p: &mut Params, param: &str, name: &str, place: usize, way: f32, has: &Has) {
    let Some(i) = p.index(param) else { return };
    let full = p.value(i).v;
    let key = format!("{param}.{place}");
    let addr = format!("{}[{place}]", p.value(i).addr);
    let d = ParamDesc::float(&key, name).range(-100.0, 100.0).def(0.0).decimals(0);
    let r = ui.alloc_fill(dim::ROW);
    let acts = ui.param_at(r, &d, &has.val().addr(&addr), ParamLook::Row);
    crate::photo_desk::of_group(ui, r, name, &key);
    for a in acts {
        let set = |v: f32, by: Option<f32>, phase| {
            let (mut n, mut step) = (full, [0.0; 4]);
            n[place] = 0.0 + v * way;
            step[place] = by.unwrap_or(0.0) * way;
            ParamAct::Set { v: n, comps: 1 << place, delta: by.map(|_| step), phase }
        };
        match a {
            ParamAct::Set { v, delta, phase, .. } => p.act(i, set(v[0], delta.map(|d| d[0]), phase)),
            ParamAct::Exact(v) => p.act(i, set(v as f32, None, EditPhase::Once)),
            ParamAct::Reset => p.act(i, set(0.0, None, EditPhase::Once)),
            _ => (),
        }
    }
}
/// The wheel that is seen.
fn lit_wheel(ui: &mut Ui) -> &mut usize {
    ui.state::<usize>(Id::new("photo.grading.lit"))
}
/// A value of the photo that one of the wheels sets.
pub(crate) fn wheel(k: &str) -> Option<&'static str> {
    WHEELS.iter().map(|w| w.1).find(|w| *w == k)
}
/// It is scrolled to when it is drawn next.
fn sought_wheel(ui: &mut Ui) -> &mut bool {
    ui.state::<bool>(Id::new("photo.grading.sought"))
}
/// That wheel is seen from now on, with the section that it is in and the numbers below it.
pub(crate) fn show_wheel(ui: &mut Ui, id: &str) {
    if let Some(i) = WHEELS.iter().position(|w| w.1 == id) {
        ui.persist.set_bool("section/photo.grading", true);
        *lit_wheel(ui) = i;
        *sought_wheel(ui) = true
    }
}
/// One wheel for shadows, midtones, highlights or everything.
fn grading(ui: &mut Ui, p: &mut Params) {
    ui.space(6.0);
    let mut at = *lit_wheel(ui);
    let items: Vec<Choice> = WHEELS.iter().map(|w| Choice::new(w.1, tr(w.0).text)).collect();
    let r = ui.alloc_fill(dim::CTL_S).inset2(dim::PAD, 0.0);
    Segmented::new(cap("photo.grading"), &items).at(r).show(ui, &mut at);
    *lit_wheel(ui) = at;
    let top = r.y;
    let r = ui.alloc_fill(140.0).inset2(dim::PAD, 4.0);
    if std::mem::take(sought_wheel(ui)) {
        ui.reveal(rect(r.x, top, r.w, r.b() + 3.0 * dim::ROW - top))
    }
    let w = r.w.min(176.0);
    let cell = rect((r.cx() - w * 0.5).round(), r.y, w, r.h);
    crate::desk::show_acts(ui, p, WHEELS[at].1, None, |ui, d, v| {
        let d = ParamDesc { animatable: false, name: tr(WHEELS[at].0).text, ..*d };
        ColorWheel::new(&d, 0.0, RING, 0.00125).alone().show(ui, cell, v)
    });
    tint(ui, p, WHEELS[at].1)
}
/// What the edge of a wheel is in its channels; what 100 of luminance is.
const RING: f32 = 0.25;
const LUMINANCE: f32 = 0.1;
/// What differs of two colours of a wheel, as its numbers have it: the name of each, what it was and what it is.
pub(crate) fn tints(a: [f32; 4], b: [f32; 4]) -> Vec<(String, String, String)> {
    let of = |v: [f32; 4]| { let (hue, len) = hue_of([v[0], v[1], v[2]], RING); (if len < 5e-4 { 0.0 } else { hue }, len * 100.0, v[3] / LUMINANCE * 100.0) };
    let ((ha, sa, la), (hb, sb, lb)) = (of(a), of(b));
    let say = |v: f32| NumFmt { decimals: 0, unit: "", signed: false }.number(v);
    let rows = [("photo.grading_hue", say(ha), say(hb), " °"), ("photo.grading_saturation", say(sa), say(sb), ""), ("photo.grading_luminance", say(la), say(lb), "")];
    rows.into_iter().filter(|x| x.1 != x.2).map(|(n, x, y, unit)| (tr(n).text.to_string(), x, y + unit)).collect()
}
/// The colour of a wheel in numbers: its hue (0 red, 120 green, 240 blue), how far from the middle it is, and how much lighter.
fn tint(ui: &mut Ui, p: &mut Params, param: &str) {
    let Some(i) = p.index(param) else { return };
    let (v, many, addr) = { let x = p.value(i); (x.v, x.mixed, x.addr.to_string()) };
    let rgb = [v[0], v[1], v[2]];
    let (mean, (hue, len)) = (rgb.iter().sum::<f32>() / 3.0, hue_of(rgb, RING));
    // (where there is no colour its hue is the one that was said last)
    let said = ui.state::<(String, f32)>(Id::new("photo.grading.hue"));
    let apart = (hue - said.1 + 180.0).rem_euclid(360.0) - 180.0;
    let hue = if said.0 == addr && apart.abs() * len < 0.2 { said.1 } else if len < 5e-4 { 0.0 } else { hue };
    for (k, name) in [(0, "photo.grading_hue"), (1, "photo.grading_saturation"), (2, "photo.grading_luminance")] {
        let id = name.trim_start_matches("photo.");
        let d = ParamDesc::float(id, tr(name).text).def(0.0).decimals(0);
        let (d, now) = match k {
            0 => (d.range(0.0, 360.0).unit("°"), hue),
            1 => (d.soft(0.0, 100.0).hard(0.0, 400.0), len * 100.0),
            _ => (d.soft(-100.0, 100.0).hard(-2000.0, 2000.0), v[3] / LUMINANCE * 100.0),
        };
        let d = ParamDesc { animatable: false, ..d };
        let has = ParamVal { mixed: many, ..ParamVal::scalar(now) };
        let r = ui.alloc_fill(dim::ROW);
        for a in ui.param_at(r, &d, &has.addr(&format!("{}{id}", crate::photo_desk::ROWS)), ParamLook::Row) {
            let (x, phase) = match a {
                ParamAct::Set { v, phase, .. } => (v[0], phase),
                ParamAct::Exact(x) => (x as f32, EditPhase::Once),
                ParamAct::Reset => (0.0, EditPhase::Once),
                _ => continue,
            };
            let mut n = v;
            match k {
                2 => n[3] = x / 100.0 * LUMINANCE,
                _ => {
                    let (h, l) = if k == 0 { (x, len) } else { (hue, x.max(0.0) / 100.0) };
                    *ui.state::<(String, f32)>(Id::new("photo.grading.hue")) = (addr.clone(), h);
                    n[..3].copy_from_slice(&of_hue(h, l, RING, mean))
                }
            }
            let step = many.then(|| std::array::from_fn(|i| n[i] - v[i]));
            // (a gesture ends and is taken back with what there is)
            let n = if matches!(phase, EditPhase::End) { v } else { n };
            p.act(i, ParamAct::Set { v: n, comps: if k == 2 { 8 } else { 7 }, delta: step, phase })
        }
    }
}
/// Where shadows end and highlights begin, as one number.
fn balance(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, nodes: &[Obj]) {
    const IDS: [&str; 2] = ["log_low_range", "log_high_range"];
    let (has, name) = (of_nodes(s, nodes, "grading_balance"), tr("photo.grading_balance").text);
    let d = ParamDesc { animatable: false, ..ParamDesc::float("grading_balance", name).range(-100.0, 100.0).def(0.0).decimals(0) };
    let r = ui.alloc_fill(dim::ROW);
    let addr = format!("{}grading_balance", crate::photo_desk::ROWS);
    for a in ui.param_at(r, &d, &has.val().addr(&addr), ParamLook::Row) {
        let Some((v, phase)) = said(ui, &addr, a, &has, serde_json::Value::Null, 1.0) else { continue };
        let to: [serde_json::Value; 2] = match v.get("add").and_then(|x| x.as_f64()) {
            Some(x) => std::array::from_fn(|_| serde_json::json!({"add": x as f32 * values::BALANCE_STEP})),
            None => v.as_f64().map_or([serde_json::Value::Null, serde_json::Value::Null], |x| values::zones(x as f32).map(|z| serde_json::json!(z))),
        };
        let t: Vec<String> = nodes.iter().map(|o| s.addr(o)).collect();
        let [a, b] = to;
        if let Err(e) = s.drag(phase, &crate::photo_desk::step(s, c, alone(s), name), "param_set", serde_json::json!({"targets": t, "values": {IDS[0]: a, IDS[1]: b}})) {
            ui.set_hint(&e)
        }
    }
}
