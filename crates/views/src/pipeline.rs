//! Colour pipeline popover (C-55): how the camera values of the target become the picture, where each step is decided, and the place to change
//! it. It is its own Why (G-48, G-60, G-89).
use crate::bars::{note, short_space, title};
use crate::objects::Obj;
use crate::session::Session;
use pn_base::{Rect, rect, vec2};
use pn_color::Category;
use pn_model::{ClipRef, ColorPipeline, MediaItem, PipelineMode, Project};
use pn_ui::i18n::{Entry, pick, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("pipe.title", "Pipeline", "管线"),
    ("pipe.mode", "Mode", "方式"),
    ("pipe.inherit", "Inherit", "继承"),
    ("pipe.managed", "Managed", "托管"),
    ("pipe.lut", "LUT", "LUT"),
    ("pipe.bypass", "Bypass", "旁路"),
    ("pipe.input", "Input", "输入"),
    ("pipe.exposure", "Exposure", "曝光"),
    ("pipe.working", "Working space", "工作空间"),
    ("pipe.nodes", "Nodes", "节点"),
    ("pipe.drt", "Display transform", "显示变换"),
    ("pipe.look", "Look", "风格"),
    ("pipe.output", "Output", "输出"),
    ("pipe.peak", "Peak", "峰值"),
    ("pipe.camera_lut", "Camera LUT", "摄影机 LUT"),
    ("pipe.auto", "Auto", "自动"),
    ("pipe.unsure", "Input colour space uncertain", "输入色彩空间不确定"),
    ("pipe.evidence", "{why} · {n} sure", "{why} · 把握 {n}"),
    ("pipe.set_by_hand", "Chosen by hand", "手动选择"),
    ("pipe.unknown", "Nothing in the file says what it is", "文件中没有色彩信息"),
    ("pipe.no_clip", "No clip under the playhead", "播放头下没有片段"),
    ("pipe.level", "Where it is set", "设定位置"),
    ("pipe.default", "Default", "默认"),
    ("pipe.project", "Project", "项目"),
    ("pipe.rule", "Camera rule", "摄影机规则"),
    ("pipe.media", "Media", "媒体"),
    ("pipe.clip", "Clip", "片段"),
    ("pipe.n_clips", "{n} clips", "{n} 个片段"),
    ("pipe.drt_pounce2", "Pounce 2", "Pounce 2"),
    ("pipe.drt_pounce", "Pounce", "Pounce"),
    ("pipe.drt_filmic", "Filmic", "胶片"),
    ("pipe.drt_aces", "ACES tone", "ACES 影调"),
    ("pipe.drt_aces2", "ACES 2.0", "ACES 2.0"),
    ("pipe.aces_output", "ACES output", "ACES 输出"),
    ("pipe.aces_other", "Another output", "其他输出"),
    ("pipe.drt_hue", "True hue", "保色相"),
    ("pipe.drt_none", "None", "无"),
    ("pipe.drt_ocio", "OpenColorIO", "OpenColorIO 配置"),
    ("pipe.ocio_view", "OpenColorIO view", "OpenColorIO 视图"),
    ("pipe.ocio_gone", "The configuration is not there", "配置文件不在"),
    ("pipe.no_formula", "no published formula", "无公开公式"),
];

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Level {
    Default,
    Project,
    Rule,
    Media,
    Clip,
}
impl Level {
    fn name(self) -> &'static str {
        [tr("pipe.default"), tr("pipe.project"), tr("pipe.rule"), tr("pipe.media"), tr("pipe.clip")][self as usize].text
    }
}
/// Where the mode (and the camera LUT) of a clip comes from.
fn mode_level(p: &Project, c: &ClipRef, m: Option<&MediaItem>) -> Level {
    let set = |x: &ColorPipeline| x.mode != PipelineMode::Inherit;
    if c.grade.as_ref().is_some_and(|g| set(&g.pipeline)) {
        Level::Clip
    } else if m.is_some_and(|m| set(&m.pipeline)) {
        Level::Media
    } else if m.is_some_and(|m| rule_of(p, m).is_some_and(set)) {
        Level::Rule
    } else if p.color.defaults.mode != PipelineMode::Managed {
        Level::Project
    } else {
        Level::Default
    }
}
fn look_level(p: &Project, c: &ClipRef, m: Option<&MediaItem>) -> Level {
    let set = |x: &ColorPipeline| !x.look.is_empty();
    if c.grade.as_ref().is_some_and(|g| set(&g.pipeline)) {
        Level::Clip
    } else if m.is_some_and(|m| set(&m.pipeline)) {
        Level::Media
    } else if m.is_some_and(|m| rule_of(p, m).is_some_and(set)) {
        Level::Rule
    } else if set(&p.color.defaults) {
        Level::Project
    } else {
        Level::Default
    }
}
fn rule_of<'a>(p: &'a Project, m: &MediaItem) -> Option<&'a ColorPipeline> {
    p.rule_of(m).map(|r| &r.pipeline)
}
/// Clips that a choice at a level would reach.
fn reach(p: &Project, l: Level, c: &ClipRef, m: Option<&MediaItem>) -> usize {
    // (the clips of timelines that are not read, at a glance: none is read for it)
    let mut n = 0;
    match l {
        Level::Clip => n = 1,
        Level::Media => p.sequences.pictures(&mut |x, _| n += (x == c.media) as usize),
        Level::Rule => {
            let sp = m.map(|m| m.color_space().to_string()).unwrap_or_default();
            // (a clip that reads its medium as the medium says: the same for every clip of it)
            let mut plain: std::collections::HashMap<pn_base::Id, bool> = Default::default();
            let mut of = |x: pn_base::Id| *plain.entry(x).or_insert_with(|| p.media.get(&x).is_some_and(|m| m.color_space() == sp));
            p.sequences.pictures(&mut |x, clip| match clip {
                Some(k) if k.input.is_own() => n += p.read_by(k).is_some_and(|m| m.color_space() == sp) as usize,
                _ => n += of(x) as usize,
            })
        }
        _ => p.sequences.pictures(&mut |_, _| n += 1),
    }
    n
}
/// Looks and LUT files offered in the popover, read when it opens.
#[derive(Default)]
struct Luts {
    list: Vec<(String, String)>,
    open: bool,
}
const ROW: f32 = 28.0;

pub fn popover(s: &mut Session, ui: &mut Ui) {
    let t = ui.theme;
    let p = s.f.p.clone();
    let clip = s.target_clip().filter(|c| c.media != 0);
    let media: Option<Arc<MediaItem>> = clip.as_ref().and_then(|c| p.media.get(&c.media).cloned());
    let head = clip.as_ref().map_or(tr("pipe.title").text.to_string(), |c| crate::objects::clip_name(c).to_string());
    title(ui, &head);
    let (Some(c), Some(m)) = (clip, media) else {
        note(ui, tr("pipe.no_clip").text);
        let mut ys = vec![];
        for part in [Part::Working, Part::Drt, Part::Output] {
            project_steps(s, ui, &mut ys, &p, part);
        }
        chain(ui, &ys);
        return;
    };
    let n = s.target_clips().len().max(1);
    let targets = json!(if s.target_clips().is_empty() {
        vec![format!("clip:{}", c.id)]
    } else {
        s.target_clips().iter().map(|c| format!("clip:{}", c.id)).collect()
    });
    let pl = p.resolve_pipeline(c.grade.as_deref(), p.read_by(&c).as_deref());
    let own = c.grade.as_ref().map(|g| g.pipeline.clone()).unwrap_or_default();
    // ---------------------------------------------------------------- mode
    let names = [tr("pipe.inherit").text, tr("pipe.managed").text, tr("pipe.lut").text, tr("pipe.bypass").text];
    let keys = ["inherit", "managed", "lut", "bypass"];
    let no_lut = (pl.lut.is_empty() && own.lut.is_empty()).then(|| tr("pipe.camera_lut").text);
    let items: Vec<Choice> =
        keys.iter().zip(names).map(|(k, n)| Choice::new(k, n).reason(if *k == "lut" { no_lut } else { None })).collect();
    let modes = [PipelineMode::Inherit, PipelineMode::Managed, PipelineMode::Lut, PipelineMode::Bypass];
    let mut i = modes.iter().position(|x| *x == own.mode).unwrap_or(0);
    ui.row(22.0, |ui| {
        if Segmented::new(tr("pipe.mode"), &items).fill().show(ui, &mut i).changed {
            let mut a = json!({"op": "pipeline", "clips": targets, "mode": keys[i], "label": label(s, "pipe.mode", &c)});
            if keys[i] == "lut" {
                a["lut"] = json!(if own.lut.is_empty() { &pl.lut } else { &own.lut });
            }
            s.run(ui, "grade", a);
        }
    });
    ui.space(6.0);
    let mut ys: Vec<f32> = vec![];
    // ---------------------------------------------------------------- input
    let spaces: Vec<(&str, &str)> = pn_color::spaces().into_iter().filter(|d| d.cat != Category::Working).map(|d| (d.id, crate::said::space(d))).collect();
    let auto_name =
        format!("{} · {}", tr("pipe.auto").text, short_space(if m.info.color_space.is_empty() { "rec709" } else { &m.info.color_space }));
    let mut items = vec![Choice::new("auto", &auto_name)];
    items.extend(spaces.iter().map(|d| Choice::new(d.0, d.1)));
    items.extend(closed_choices());
    let cur =
        if m.color_space_override.is_empty() { "auto" } else { pn_color::input_space(&m.color_space_override).map_or("auto", |d| d.id) };
    let mut i = items.iter().position(|c| c.key == cur).unwrap_or(0);
    let (r, _) = row(ui, &mut ys, tr("pipe.input"), Level::Media.name(), None);
    if Dropdown::new(tr("pipe.input"), &items).searchable().at(r).show(ui, &mut i).changed {
        let a = json!({"op": "input", "ids": [format!("media:{}", m.id)], "space": items[i].key, "label": label(s, "pipe.input", &c)});
        s.run(ui, "color_manage", a);
    }
    let sure = m.info.color_confidence;
    let auto = m.color_space_override.is_empty();
    let unsure = auto && sure < 0.6;
    let why = if !auto {
        tr("pipe.set_by_hand").text.to_string()
    } else if m.info.color_reason.is_empty() {
        tr("pipe.unknown").text.to_string()
    } else {
        trf("pipe.evidence", &[("why", &crate::said::evidence(&m.info.color_reason)), ("n", &crate::status::percent(sure))])
    };
    let er = ui.alloc_fill(16.0);
    let mut e = rect(er.x + 24.0, er.y, er.w - 24.0, er.h);
    if unsure {
        let ic = e.cut_l(16.0);
        ui.draw.icon(rect(ic.x, ic.y + 2.0, 12.0, 12.0), "warning", 12.0, t.warn);
    }
    let d = ui.draw.text_elided(e, &why, T10, if unsure { t.warn } else { t.text_3 }, Align::Left, Elide::End);
    let id = ui.make_id("evidence");
    let o = ui.interact(e, id, Sense::HOVER);
    if d.w >= e.w - 1.0 {
        ui.tooltip(&o, &why, None, None);
    }
    ui.node(id, "evidence", e, Role::Text, &why, |_| {});
    // what else it may be (a clip that is read in a way of its own is in no doubt)
    let w = ui.avail().w - 24.0;
    let h = if c.input.space.is_empty() { crate::doubt::height(ui, s, &m, w) } else { 0.0 };
    if h > 0.0 {
        let mut r = ui.alloc_fill(h);
        r.cut_l(24.0);
        crate::doubt::show(ui, s, r, &m);
    }
    // ---------------------------------------------------------------- exposure
    // the parameter of the item, with its range and its unit
    let [lo, hi] = pn_model::limits::EXPOSURE;
    let d = ParamDesc::float("exposure", tr("pipe.exposure").text).soft(-4.0, 4.0).hard(lo, hi).def(0.0).unit(crate::params::look::unit("stops"));
    let (r, _) = row(ui, &mut ys, tr("pipe.exposure"), Level::Media.name(), None);
    let addr = format!("media:{}.exposure", m.id);
    let v = ParamVal { v: [m.exposure, 0.0, 0.0, 0.0], addr: &addr, ..Default::default() };
    for act in ui.param_at(r, &d, &v, ParamLook::Inline) {
        let (x, phase) = match act {
            ParamAct::Set { v, phase, .. } => (v[0], phase),
            ParamAct::Reset => (0.0, EditPhase::Once),
            _ => continue,
        };
        let l = label(s, "pipe.exposure", &c);
        s.set(ui, phase, &l, "color_manage", json!({"op": "input", "ids": [format!("media:{}", m.id)], "exposure": x}));
    }
    // ---------------------------------------------------------------- camera LUT
    let lid = ui.id_of("luts");
    let mut luts = ui.remove_state::<Luts>(lid).unwrap_or_default();
    if !luts.open {
        luts.open = true;
        luts.list = read_luts(s);
    }
    let cl = look_level(&p, &c, Some(&m));
    let ml = mode_level(&p, &c, Some(&m));
    if pl.mode == PipelineMode::Lut || !own.lut.is_empty() {
        let (r, to) = row(ui, &mut ys, tr("pipe.camera_lut"), ml.name(), Some((&p, &c, &m)));
        if let Some(l) = to {
            move_mode(s, ui, &p, &c, &m, l);
        }
        if let Some(x) = lut_drop(ui, "camera_lut", r, &luts.list, &pl.lut, false) {
            let a = json!({"op": "pipeline", "clips": targets, "mode": "lut", "lut": x, "label": label(s, "pipe.camera_lut", &c)});
            s.run(ui, "grade", a);
        }
    }
    // ---------------------------------------------------------------- project steps, nodes, look
    project_steps(s, ui, &mut ys, &p, Part::Working);
    let nodes = c.grade.as_ref().map_or(0, |g| g.nodes.len());
    let (r, _) = row(ui, &mut ys, tr("pipe.nodes"), Level::Clip.name(), None);
    let text = nodes.to_string();
    let id = ui.make_id("nodes");
    let o = ui.interact(r, id, Sense::PART);
    ui.draw.text_in(r.inset2(8.0, 0.0), &text, N11, if o.hovered { t.text_1 } else { t.text_2 }, Align::Left);
    ui.node(id, "nodes", r, Role::Link, tr("pipe.nodes").text, |x| {
        x.value(text.clone());
    });
    if o.clicked {
        ui.close_popups();
        crate::layout::show(ui, s.page, crate::layout::PanelId::Nodes);
        if let Some((k, n)) = s.target_node().filter(|x| x.1 != 0) {
            s.set_sub(Obj::Node(k, n));
        }
    }
    project_steps(s, ui, &mut ys, &p, Part::Drt);
    let (r, _) = row(ui, &mut ys, tr("pipe.look"), cl.name(), None);
    if let Some(x) = lut_drop(ui, "look", r, &luts.list, &pl.look, true) {
        let a = json!({"op": "look", "clips": targets, "lut": x, "label": label(s, "pipe.look", &c)});
        s.run(ui, "lut", a);
    }
    project_steps(s, ui, &mut ys, &p, Part::Output);
    *ui.state::<Luts>(lid) = luts;
    chain(ui, &ys);
    if n > 1 {
        note(ui, &trf("pipe.n_clips", &[("n", &n.to_string())]));
    }
}
/// Curves without a published formula, as what a picture was recorded in.
pub fn closed_choices() -> Vec<Choice<'static>> {
    pn_color::UNPUBLISHED.iter().map(|u| Choice::new(u.id, u.name).sub(tr("pipe.no_formula").text)).collect()
}
fn label(s: &Session, key: &'static str, c: &ClipRef) -> String {
    format!("{} · {}", tr(key).text, s.name(&Obj::Clip(c.id)))
}
/// Steps that belong to the project.
#[derive(Copy, Clone, PartialEq)]
enum Part {
    Working,
    Drt,
    Output,
}
/// The line that joins the steps.
fn chain(ui: &mut Ui, ys: &[f32]) {
    let (x, c) = (ui.area().x + 7.0, ui.theme.line_strong);
    for w in ys.windows(2) {
        ui.draw.rect(rect(x, w[0] + 5.0, 1.0, (w[1] - w[0] - 10.0).max(0.0)), c);
    }
}
fn project_steps(s: &mut Session, ui: &mut Ui, ys: &mut Vec<f32>, p: &Project, part: Part) {
    let d = pn_model::ColorSettings::for_new();
    let same = |a: &str, b: &str| pn_color::find_space(a).map(|x| x.id) == pn_color::find_space(b).map(|x| x.id);
    let level = |is: bool| if is { Level::Default.name() } else { Level::Project.name() };
    let (key, name, cur, at) = match part {
        Part::Working => ("working", tr("pipe.working"), p.color.working.clone(), level(same(&p.color.working, &d.working))),
        Part::Drt => ("drt", tr("pipe.drt"), p.color.drt.clone(), level(p.color.drt == d.drt)),
        Part::Output => ("output", tr("pipe.output"), p.color.output.clone(), level(same(&p.color.output, &d.output))),
    };
    let items: Vec<Choice> = match part {
        Part::Drt => [("pounce2", "pipe.drt_pounce2"), ("pounce", "pipe.drt_pounce"), ("filmic", "pipe.drt_filmic"), ("aces", "pipe.drt_aces"), ("aces2", "pipe.drt_aces2"), ("hue", "pipe.drt_hue"), ("none", "pipe.drt_none"), ("ocio", "pipe.drt_ocio")]
            .iter()
            // (a view of a configuration, where there is one)
            .filter(|x| x.0 != "ocio" || !p.color.ocio_view.is_empty())
            .map(|x| Choice::new(x.0, tr(x.1).text))
            .collect(),
        Part::Working => pn_color::spaces().into_iter().filter(|x| x.cat == Category::Working).map(|x| Choice::new(x.id, x.name)).collect(),
        Part::Output => pn_color::spaces().into_iter().filter(|x| x.cat == Category::Display || x.id == "hlg").map(|x| Choice::new(x.id, x.name)).collect(),
    };
    let id = pn_color::find_space(&cur).map_or(cur.as_str(), |x| x.id);
    let mut i = items.iter().position(|c| c.key == id).unwrap_or(0);
    let (r, _) = row(ui, ys, name, at, None);
    let w = Dropdown::new(name, &items).at(r);
    let w = if items.len() > 12 { w.searchable() } else { w };
    if w.show(ui, &mut i).changed {
        let label = format!("{} · {}", name.text, p.name);
        s.run(ui, "color_manage", json!({"op": "set", "values": {key: items[i].key}, "label": label}));
    }
    if part == Part::Drt && !p.color.ocio.is_empty() {
        ocio_view(s, ui, ys, p);
    }
    if part == Part::Output && p.color.drt == "aces2" {
        aces_output(s, ui, ys, p);
    }
}
/// Views of the displays of the project's OpenColorIO configuration.
fn ocio_view(s: &mut Session, ui: &mut Ui, ys: &mut Vec<f32>, p: &Project) {
    let name = tr("pipe.ocio_view");
    let views: Vec<(String, String, String)> = match pn_render::ocio::config(&p.color.ocio) {
        Ok(c) => c.shown_displays().iter().flat_map(|d| c.shown_views(d).into_iter().map(|v| (d.name.clone(), v.name.clone(), format!("{} · {}", d.name, v.name))).collect::<Vec<_>>()).collect(),
        Err(_) => vec![],
    };
    let (r, _) = row(ui, ys, name, Level::Project.name(), None);
    let now = |v: &(String, String, String)| v.0 == p.color.ocio_display && v.1 == p.color.ocio_view;
    let keys: Vec<String> = (0..views.len()).map(|i| i.to_string()).collect();
    let mut items = vec![Choice::new("", tr("ui.none").text)];
    items.extend(views.iter().zip(&keys).map(|(v, k)| Choice::new(k.as_str(), v.2.as_str())));
    let mut i = views.iter().position(now).map_or(0, |i| i + 1);
    if views.is_empty() {
        items[0] = Choice::new("", tr("pipe.ocio_gone").text);
    }
    let before = i;
    let mut lit = None;
    let o = Dropdown::new(Caption::keyed("ocio_view", name.text), &items).at(r).searchable().show_preview(ui, &mut i, &mut lit);
    // the view that is lit is seen (G-81)
    if let Some(v) = lit.filter(|l| *l != before).and_then(|l| l.checked_sub(1)).and_then(|l| views.get(l)) {
        let key = format!("ocio|{}|{}|{}", s.f.rev, v.0, v.1);
        s.hover_preview(ui, &v.2, &key, "color_manage", json!({"op": "ocio", "display": v.0, "view": v.1}));
    }
    if o.changed && i != before {
        let label = format!("{} · {}", name.text, p.name);
        match i.checked_sub(1).and_then(|i| views.get(i)) {
            Some(v) => s.run(ui, "color_manage", json!({"op": "ocio", "display": v.0, "view": v.1, "label": label})),
            None => s.run(ui, "color_manage", json!({"op": "set", "values": {"drt": pn_model::ColorSettings::for_new().drt}, "label": label})),
        };
    }
}
/// Outputs of ACES 2.0 by name: each is an output, a peak and the gamut that colours stay in.
fn aces_output(s: &mut Session, ui: &mut Ui, ys: &mut Vec<f32>, p: &Project) {
    use pn_color::aces_outputs::{OUTPUTS, output_of};
    let name = tr("pipe.aces_output");
    let space = pn_color::find_space(&p.color.output).map_or(p.color.output.as_str(), |d| d.id);
    let now = output_of(space, p.color.peak_nits, &p.color.gamut_limit).filter(|_| p.color.white.is_empty());
    let names: Vec<String> = OUTPUTS.iter().map(|o| o.name()).collect();
    let mut items: Vec<Choice> = OUTPUTS.iter().zip(&names).map(|(o, n)| Choice::new(o.id, n)).collect();
    let at = now.and_then(|n| OUTPUTS.iter().position(|o| o.id == n.id));
    if at.is_none() {
        items.push(Choice::new("", tr("pipe.aces_other").text));
    }
    let mut i = at.unwrap_or(items.len() - 1);
    let (r, _) = row(ui, ys, name, Level::Project.name(), None);
    if Dropdown::new(Caption::keyed("aces_output", name.text), &items).at(r).searchable().show(ui, &mut i).changed && !items[i].key.is_empty() {
        let label = format!("{} · {}", name.text, p.name);
        s.run(ui, "color_manage", json!({"op": "set", "values": {"aces_output": items[i].key}, "label": label}));
    }
}
/// Built-in looks, camera conversions and files, as (id, name).
fn read_luts(s: &mut Session) -> Vec<(String, String)> {
    let Ok(o) = s.app.call(&pn_commands::Ctx::none(), "lut", json!({"op": "list"})) else { return vec![] };
    let mut v = vec![];
    let get = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
    for x in o.json["looks"].as_array().into_iter().flatten() {
        v.push((get(x, "lut"), pick(&get(x, "name"), &get(x, "name_zh")).to_string()));
    }
    for k in ["camera_to_rec709", "files"] {
        for x in o.json[k].as_array().into_iter().flatten() {
            v.push((get(x, "lut"), get(x, "name")));
        }
    }
    v
}
/// Choice of a LUT; `none` offers to take it away. Returns the id chosen.
fn lut_drop(ui: &mut Ui, key: &str, r: Rect, luts: &[(String, String)], cur: &str, none: bool) -> Option<String> {
    let mut items: Vec<Choice> = vec![];
    if none {
        items.push(Choice::new("", tr("ui.none").text));
    }
    items.extend(luts.iter().map(|l| Choice::new(&l.0, &l.1)));
    let mut i = items.iter().position(|c| c.key == cur).unwrap_or(0);
    let o = Dropdown::new(Caption::keyed(key, tr("pipe.look").text), &items).searchable().at(r).show(ui, &mut i);
    o.changed.then(|| items[i].key.to_string())
}
/// Moves the mode of the clip to another level (G-84: the menu says how many clips that reaches).
fn move_mode(s: &mut Session, ui: &mut Ui, p: &Project, c: &ClipRef, m: &MediaItem, l: Level) {
    let pl = p.resolve_pipeline(c.grade.as_deref(), Some(m));
    let mode = match pl.mode {
        PipelineMode::Lut => "lut",
        PipelineMode::Bypass => "bypass",
        _ => "managed",
    };
    let clip = json!([format!("clip:{}", c.id)]);
    let name = label(s, "pipe.mode", c);
    let mut set = json!({"mode": mode});
    if mode == "lut" {
        set["lut"] = json!(pl.lut);
    }
    let op = match l {
        Level::Clip => {
            let mut a = set;
            a["op"] = json!("pipeline");
            a["clips"] = clip;
            vec![json!({"tool": "grade", "args": a})]
        }
        Level::Rule => {
            let mut a = set;
            a["op"] = json!("rule_set");
            a["match"] = json!(m.color_space());
            vec![
                json!({"tool": "color_manage", "args": a}),
                json!({"tool": "grade", "args": {"op": "pipeline", "clips": clip, "mode": "inherit"}}),
            ]
        }
        _ => vec![
            json!({"tool": "color_manage", "args": {"op": "set", "values": {"default": mode}}}),
            json!({"tool": "grade", "args": {"op": "pipeline", "clips": clip, "mode": "inherit"}}),
        ],
    };
    s.run(ui, "batch", json!({"ops": op, "label": name}));
}
/// One step of the chain: dot, name, room for the editor (returned), level chip with the level the user chose.
fn row(
    ui: &mut Ui,
    ys: &mut Vec<f32>,
    name: pn_ui::i18n::Tr,
    level: &str,
    levels: Option<(&Project, &ClipRef, &MediaItem)>,
) -> (Rect, Option<Level>) {
    let t = ui.theme;
    let r = ui.alloc_fill(ROW);
    ys.push(r.cy());
    ui.draw.circle(vec2(r.x + 7.5, r.cy()), 3.0, t.text_3);
    let mut b = r;
    b.cut_l(24.0);
    let n = b.cut_l(96.0);
    ui.draw.text_elided(n, name.text, T11, t.text_2, Align::Left, Elide::End);
    ui.name_of_list(n, rect(n.r(), r.y, r.r() - n.r(), r.h));
    b.cut_l(4.0);
    let l = b.cut_r(64.0);
    b.cut_r(6.0);
    let lr = rect(l.x, l.cy() - 9.0, l.w, 18.0);
    let id = ui.make_id((name.key, "level"));
    let o = ui.interact(lr, id, if levels.is_some() { Sense::PART } else { Sense::HOVER });
    ui.draw.rrect(lr, R3, if o.hovered && levels.is_some() { t.bg_sel } else { t.bg_sel_dim });
    ui.draw.text_elided(lr.inset2(4.0, 0.0), level, T10, t.promote(t.text_3), Align::Center, Elide::End);
    ui.tooltip(&o, tr("pipe.level").text, None, Some(level));
    ui.node(id, (name.key, "level"), lr, Role::Badge, tr("pipe.level").text, |x| {
        x.value(level);
    });
    let mut to = None;
    if let Some((p, c, m)) = levels {
        let all = [(Level::Clip, "clip"), (Level::Rule, "rule"), (Level::Project, "project")];
        let pick = ui.menu_button(&o, || {
            all.iter().fold(Menu::new(), |menu, (l, key)| {
                let n = trf("pipe.n_clips", &[("n", &reach(p, *l, c, Some(m)).to_string())]);
                menu.item(key, format!("{} · {n}", l.name())).checked(l.name() == level)
            })
        });
        to = pick.and_then(|k| all.iter().find(|x| x.1 == k).map(|x| x.0));
    }
    (b.mid_strip(22.0), to)
}
