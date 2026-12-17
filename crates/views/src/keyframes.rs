//! The keyframe editor (C-35, G-12): lanes and graphs of the target's animated parameters on its time. Keyframes are objects of the one
//! selection; every change is `keyframe op=edit`, the command agents use.
use crate::inspector::What;
use crate::objects::{Kind, Obj, effect_name, fx_schema, schema_name};
use crate::params::{Params, Table, group_name};
use crate::session::Session;
use crate::verbs::keyframe as verbs;
use pn_base::{Id as ObjId, Time, perf};
use pn_model::{Around, Interp, Keyframe, RemapPoint, TrackKind};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::rc::Rc;

pub const STRINGS: &[Entry] = &[
    ("keys.empty", "No keyframes · press A to set one", "没有关键帧 · 按 A 设定"),
    ("keys.no_target", "No clip under the playhead", "播放头下没有片段"),
    ("keys.all", "All", "全部"),
    ("keys.group", "Parameters", "参数"),
    ("keys.interp", "Interpolation", "插值"),
    ("keys.fit", "Fit", "适合"),
    ("keys.ramp", "Speed ramp", "变速曲线"),
    ("keys.speed", "Speed", "速度"),
    ("keys.pace", "Percent", "百分比"),
    ("keys.sound", "Sound", "声音"),
    ("keys.title", "Title", "标题"),
    ("keys.move", "Move keyframes", "移动关键帧"),
    ("keys.scale", "Scale keyframes", "缩放关键帧"),
    ("keys.parameter", "Parameter", "参数"),
    ("keys.copy", "Copy keyframes", "复制关键帧"),
    ("keys.add", "Set keyframe", "设定关键帧"),
    ("keys.pull", "Pull out a keyframe", "拉出关键帧"),
    ("keys.ease", "Ease", "缓动"),
    ("keys.add_point", "Add speed point", "添加变速点"),
];

/// Eases of the presets, as handles of the segment after a key.
pub const EASE_IN: [f32; 4] = [0.42, 0.0, 1.0, 1.0];
pub const EASE_OUT: [f32; 4] = [0.0, 0.0, 0.58, 1.0];
pub const EASE_BOTH: [f32; 4] = [0.42, 0.0, 0.58, 1.0];

/// One animated parameter, or one component of it.
#[derive(Clone)]
struct Lane {
    /// "clip:12.opacity", "clip:12.position[0]"
    addr: String,
    target: String,
    param: String,
    comp: Option<usize>,
    comps: usize,
    name: String,
    /// Key and title of the group it is listed under.
    group: (String, String),
    /// Local time + off = timeline time.
    off: Time,
    keys: Vec<Keyframe>,
    around: Around,
    marks: Vec<KeyMark>,
    /// (index of its `Params`, row)
    at: Option<(usize, usize)>,
    /// Speed ramp of this clip.
    ramp: Option<ObjId>,
    /// Of a ramp: its speed over time in percent, not the frames it shows.
    pace: bool,
    /// Shown value of a kept one (G-52a).
    k: crate::params::Factor,
    limits: (f32, f32),
    /// What it goes back to, shown (G-31); None: it has nothing to go back to (a speed ramp).
    def: Option<[f32; 4]>,
    /// Its unit, which may be typed with a number.
    unit: String,
    /// What its expression makes, over time (shown values).
    made: Option<Rc<Made>>,
}
/// What an expression makes of a parameter: values of every axis at even steps of frames.
struct Made {
    from: f64,
    step: f64,
    v: Vec<[f32; 4]>,
}
impl Made {
    fn at(&self, f: f64, c: usize) -> f32 {
        let x = ((f - self.from) / self.step).clamp(0.0, (self.v.len().max(1) - 1) as f64);
        let i = x.floor() as usize;
        let of = |i: usize| self.v.get(i).map_or(0.0, |v| v[c]);
        let (a, b) = (of(i), of((i + 1).min(self.v.len().max(1) - 1)));
        a + (b - a) * (x - i as f64) as f32
    }
}
/// As many values as a line is drawn of.
const MADE: usize = 512;
/// What a drag began with.
struct Held {
    lanes: Vec<Lane>,
    /// Where the keys are now: (row, index) → (frame, value).
    now: HashMap<(usize, usize), (f64, f32)>,
    phase_began: bool,
}
#[derive(Default)]
pub struct Keyframes {
    view: View,
    /// What the view was fitted to.
    fitted: String,
    /// Group shown; "" = all.
    group: String,
    /// Heights of open graphs by address.
    graphs: HashMap<String, f32>,
    held: Option<Held>,
    /// Width of the time that was shown last, and where a fit has put it: who has not moved it has it fitted to another width.
    size: f32,
    fit: (f64, f64),
    /// Lines of expressions, as long as nothing changes.
    made: std::cell::RefCell<HashMap<String, (u64, Option<Rc<Made>>)>>,
    /// The table instead of the lanes.
    table: crate::keyframes_sheet::Sheet,
}
/// Every list of parameters that belongs to what the Inspector shows: (object, table, group title or "" = by schema group).
pub(crate) fn sources(s: &Session) -> Vec<(Obj, Table, String)> {
    let What::Objects(kind, objs) = What::shown(s) else { return vec![] };
    let Some(q) = s.seq() else { return vec![] };
    let mut v: Vec<(Obj, Table, String)> = vec![];
    match (kind, &objs[0]) {
        (Kind::Clip | Kind::Transition | Kind::Cut, Obj::Clip(i) | Obj::Transition(i, _) | Obj::Cut(i, _)) => {
            let Some((tr, _, c)) = q.find(*i) else { return vec![] };
            if tr.kind != TrackKind::Audio {
                v.push((Obj::Clip(*i), Table::Content, tr_("keys.title")));
                v.push((Obj::Clip(*i), Table::Main, String::new()));
                for e in &c.fx {
                    v.push((Obj::Fx(*i, e.id), Table::Main, effect_name(&s.f.p, e)));
                }
                for n in c.grade.iter().flat_map(|g| g.nodes.iter()) {
                    let o = Obj::Node(*i, n.id);
                    let name = format!("{} {}", Kind::Node.name(), s.name(&o));
                    v.push((o, Table::Main, name));
                    for w in &n.windows {
                        let o = Obj::Window(*i, n.id, w.id);
                        let name = s.name(&o);
                        v.push((o, Table::Main, name));
                    }
                }
            }
            if let Some(x) = s.target_comp().filter(|x| x.clip.id == *i) {
                for n in x.comp.all_nodes() {
                    v.push((Obj::CompNode(x.comp.id, n.id), Table::Main, crate::comp::node_name(n)));
                }
            }
            for a in crate::inspector::clip::audio_clips(s, &[Obj::Clip(*i)]) {
                let Obj::Clip(ai) = a else { continue };
                v.push((Obj::Clip(ai), Table::Audio, tr_("keys.sound")));
                if let Some(ac) = q.clip(ai) {
                    for e in &ac.afx {
                        v.push((Obj::Fx(ai, e.id), Table::Main, fx_schema(&e.kind).map(schema_name).unwrap_or("").into()));
                    }
                }
            }
        }
        (Kind::Track, o) => {
            // (the style of subtitles has no keyframes)
            if !matches!(o, Obj::Track(i) if q.track(*i).is_some_and(|t| t.kind == TrackKind::Subtitle)) {
                v.push((o.clone(), Table::Main, String::new()));
            }
            if let Obj::Track(i) = o {
                for e in q.track(*i).iter().flat_map(|t| t.afx.iter()) {
                    v.push((Obj::Fx(0, e.id), Table::Main, fx_schema(&e.kind).map(schema_name).unwrap_or("").into()));
                }
                for x in q.feed(*i).iter().flat_map(|f| f.sends.iter()) {
                    v.push((Obj::Send(x.id), Table::Main, crate::audio::routing::bus_name(q, x.bus)));
                }
            }
        }
        (Kind::Bus, o) => {
            v.push((o.clone(), Table::Main, String::new()));
            for e in crate::audio::strip_id(o).and_then(|i| crate::audio::strip(q, i)).iter().flat_map(|x| x.fx.iter()) {
                v.push((Obj::Fx(0, e.id), Table::Main, fx_schema(&e.kind).map(schema_name).unwrap_or("").into()));
            }
            for x in crate::audio::strip_id(o).and_then(|i| q.feed(i)).iter().flat_map(|f| f.sends.iter()) {
                v.push((Obj::Send(x.id), Table::Main, crate::audio::routing::bus_name(q, x.bus)));
            }
        }
        (Kind::Timeline, o) => {
            if *o == Obj::Timeline(q.id) {
                v.push((o.clone(), Table::Sizing, String::new()));
            }
            v.push((Obj::Bus(0), Table::Main, String::new()))
        }
        _ => {}
    }
    v
}
fn tr_(k: &'static str) -> String {
    tr(k).text.into()
}
/// The address of the parameter that is worked on: the subject, or the parameter of a selected keyframe.
fn subject_param(s: &Session) -> Option<String> {
    let o = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned())?;
    match o {
        Obj::Param(a) | Obj::Key(a, _) => Some(a.split(['[', '@']).next().unwrap_or(&a).to_string()),
        _ => None,
    }
}
/// Frames of a time, not rounded.
fn frame_of(s: &Session, t: Time) -> f64 {
    t.0 as f64 / s.rate().frame_dur().0 as f64
}
fn time_of(s: &Session, f: f64) -> Time {
    Time((f * s.rate().frame_dur().0 as f64).round() as i64)
}
/// A lane as a column of the table.
fn column(l: &Lane) -> crate::keyframes_sheet::Column {
    crate::keyframes_sheet::Column { addr: l.addr.clone(), target: l.target.clone(), param: l.param.clone(), comp: l.comp, comps: l.comps, name: l.name.clone(), off: l.off, keys: l.keys.clone(), around: l.around, k: l.k, limits: l.limits, def: l.def, unit: l.unit.clone() }
}
type Cell = std::cell::RefCell<HashMap<String, (u64, Option<Rc<Made>>)>>;
/// The line of an expression over the clip; made anew when anything is another.
fn line_of(s: &Session, o: &Obj, table: Table, addr: &str, id: &str, k: crate::params::Factor, cache: &Cell) -> Option<Rc<Made>> {
    if let Some(x) = cache.borrow().get(addr).filter(|x| x.0 == s.f.rev) {
        return x.1.clone();
    }
    let (from, to) = match s.clip_of(o) {
        Some(c) => (c.start, c.end()),
        None => (Time::ZERO, s.seq()?.duration()),
    };
    let (a, b) = (frame_of(s, from), frame_of(s, to).max(frame_of(s, from) + 1.0));
    let n = ((b - a).ceil() as usize + 1).clamp(2, MADE);
    let step = (b - a) / (n - 1) as f64;
    let times: Vec<Time> = (0..n).map(|i| time_of(s, a + step * i as f64).min(to - Time(1)).max(from)).collect();
    let v = crate::params::made(s, o, table, id, &times)?;
    let m = Some(Rc::new(Made { from: a, step, v: v.into_iter().map(|v| v.map(|x| k.show(x))).collect() }));
    let mut c = cache.borrow_mut();
    if c.len() > 64 {
        c.clear()
    }
    c.insert(addr.to_string(), (s.f.rev, m.clone()));
    m
}
/// Everything animated in the target, in the order of the Inspector. `graphs` decides which vectors show their components.
fn collect(s: &Session, graphs: &HashMap<String, f32>, made: &Cell) -> (Vec<Params>, Vec<Lane>) {
    let subject = subject_param(s);
    let (mut sets, mut lanes) = (vec![], vec![]);
    for (o, table, title) in sources(s) {
        let head = s.table_addr(&o, table);
        // axes that have keyframes of their own, by the parameter
        let mut own: HashMap<String, Vec<(&'static pn_model::ParamDef, Vec<Keyframe>)>> = HashMap::new();
        let (ids, keys): (Vec<String>, HashMap<String, (Vec<Keyframe>, Around)>) = {
            let Some(r) = s.table_ref(&o, table) else { continue };
            let sub = subject.as_ref().and_then(|a| a.strip_prefix(head.as_str())?.strip_prefix('.')).map(str::to_string);
            for (i, d) in r.schema.defs.iter().enumerate() {
                let Some(a) = r.set.axes(d.id) else { continue };
                let axis = |(c, l): (usize, &Vec<Keyframe>)| (!l.is_empty()).then(|| (&pn_model::params::axis_schema(r.schema, i, c).defs[0], l.clone()));
                own.insert(d.id.to_string(), a.iter().enumerate().filter_map(axis).collect());
            }
            let of = |d: &pn_model::ParamDef| r.set.keys(d.id).filter(|k| !k.is_empty()).map(|k| (k.to_vec(), r.set.around(d.id)));
            let list: Vec<_> = r.schema.defs.iter().filter(|d| d.ty.comps() > 0).filter_map(|d| match of(d) {
                Some(k) => Some((d.id.to_string(), k)),
                None => (sub.as_deref() == Some(d.id) || r.set.link(d.id).is_some()).then(|| (d.id.to_string(), Default::default())),
            }).collect();
            (list.iter().map(|x| x.0.clone()).collect(), list.into_iter().collect())
        };
        if ids.is_empty() {
            continue;
        }
        let off = match &o {
            // nodes of a composition in its own time
            Obj::CompNode(c, _) => s.f.t - s.comp_time(*c),
            _ => s.clip_of(&o).map_or(Time::ZERO, |c| c.start - c.key_origin),
        };
        let Some(p) = Params::table(s, std::slice::from_ref(&o), table, |d| ids.iter().any(|i| i == d.id)) else { continue };
        for i in 0..p.count() {
            let d = p.desc(i);
            if !d.animatable {
                continue;
            }
            let def = p.def(i);
            let k = p.factor(i);
            let (ks, around) = keys.get(def.id).cloned().unwrap_or_default();
            let group = if title.is_empty() { (format!("{head}.{}", def.group), group_name(def.group).to_string()) } else { (head.clone(), title.clone()) };
            let n = def.ty.comps();
            let mark = |c: usize| ks.iter().map(|x| mark_of(s, x, off, c, k)).collect::<Vec<_>>();
            let addr = p.addr(i).to_string();
            let base = Lane {
                addr: addr.clone(),
                target: head.clone(),
                param: def.id.into(),
                comp: (n == 1).then_some(0),
                comps: n,
                name: d.name.into(),
                group,
                off,
                marks: mark(0),
                keys: ks.clone(),
                around,
                at: Some((sets.len(), i)),
                ramp: None,
                pace: false,
                k,
                limits: (d.min, d.max),
                def: Some(def.def.map(|x| k.show(x))),
                unit: d.unit.to_string(),
                made: None,
            };
            let linked = s.table_ref(&o, table).is_some_and(|r| r.set.link(def.id).is_some() && !r.set.is_off(def.id));
            let base = if linked { Lane { made: line_of(s, &o, table, &addr, def.id, k, made), ..base } } else { base };
            let open = graphs.contains_key(&addr);
            lanes.push(base.clone());
            if let Some(axes) = own.remove(def.id) {
                // each by its name, as a parameter of its own
                for (a, l) in axes {
                    let marks = l.iter().map(|x| mark_of(s, x, off, 0, k)).collect::<Vec<_>>();
                    lanes.push(Lane { addr: format!("{head}.{}", a.id), param: a.id.into(), comp: Some(0), comps: 1, name: crate::params::param_name(a).into(), marks, keys: l, def: Some(a.def.map(|x| k.show(x))), ..base.clone() });
                }
            } else if n > 1 && open {
                for c in 0..n {
                    let name = d.comp_names.get(c).copied().unwrap_or("").to_string();
                    lanes.push(Lane { addr: format!("{addr}[{c}]"), comp: Some(c), name, marks: mark(c), ..base.clone() });
                }
            }
        }
        sets.push(p);
    }
    // the speed of the clip as a lane of its own
    if let Some(c) = ramp_clip(s).filter(|c| c.remap.len() > 1) {
        let off = c.start - c.key_origin;
        let keys: Vec<Keyframe> = c.remap.iter().map(|p| Keyframe { interp: p.interp, ease: p.ease, ..Keyframe::new(p.t, p.src.secs() as f32) }).collect();
        let marks = keys.iter().map(|k| mark_of(s, k, off, 0, crate::params::Factor::ONE)).collect();
        let g = ("ramp".to_string(), tr_("keys.speed"));
        let lane = |of: &str, name: &'static str, keys, marks, limits, pace| Lane { addr: format!("clip:{}.{of}", c.id), target: format!("clip:{}", c.id), param: of.into(), comp: Some(0), comps: 1, name: tr_(name), group: g.clone(), off, keys, around: Around::STAY, marks, at: None, ramp: Some(c.id), pace, k: crate::params::Factor::ONE, limits, def: None, unit: String::new(), made: None };
        lanes.push(lane("remap", "keys.ramp", keys, marks, (0.0, f32::MAX), false));
        // a ramp whose speed goes evenly from point to point is a curve of speeds too
        if let Some(v) = pn_model::edit::ramps::speeds(&c.remap) {
            let keys: Vec<Keyframe> = v.iter().enumerate().map(|(i, p)| Keyframe { interp: if v.get(i + 1).is_some_and(|n| n.before == p.behind) { Interp::Hold } else { Interp::Linear }, ..Keyframe::new(p.t, (if i + 1 < v.len() { p.behind } else { p.before } * 100.0) as f32) }).collect();
            let marks = keys.iter().map(|k| mark_of(s, k, off, 0, crate::params::Factor::ONE)).collect();
            lanes.push(lane("pace", "keys.pace", keys, marks, (-10_000.0, 10_000.0), true));
        }
    }
    (sets, lanes)
}
fn ramp_clip(s: &Session) -> Option<pn_model::ClipRef> {
    match What::shown(s) {
        What::Objects(Kind::Clip, v) => match v.first() {
            Some(Obj::Clip(i)) => s.seq()?.clip(*i).cloned(),
            _ => None,
        },
        _ => None,
    }
}
fn mark_of(s: &Session, k: &Keyframe, off: Time, c: usize, f: crate::params::Factor) -> KeyMark {
    let interp = match k.interp {
        Interp::Linear => KeyInterp::Linear,
        Interp::Hold => KeyInterp::Hold,
        Interp::Bezier => KeyInterp::Bezier,
        Interp::Spline => KeyInterp::Free,
        Interp::Path | Interp::Bounce | Interp::Elastic | Interp::Spring => KeyInterp::Path,
    };
    KeyMark { t: frame_of(s, k.t + off), v: f.show(k.v[c]), interp, ease: k.ease, h: [f.step(k.h[0][c]), f.step(k.h[1][c])], off: k.off }
}
/// Is there anything to show?
pub fn any(s: &Session) -> bool {
    !collect(s, &HashMap::new(), &Cell::default()).1.is_empty()
}

impl Keyframes {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let _p = perf::scope("ui.keyframes");
        for m in ui.drain::<OpenGraph>() {
            self.graphs.entry(m.0).or_insert(96.0);
        }
        let (mut sets, all) = collect(s, &self.graphs, &self.made);
        let mut groups: Vec<(String, String)> = vec![];
        for l in &all {
            if !groups.contains(&l.group) {
                groups.push(l.group.clone());
            }
        }
        if !groups.iter().any(|g| g.0 == self.group) {
            self.group.clear();
        }
        let mut items = vec![Choice::new("", tr("keys.all").text)];
        items.extend(groups.iter().map(|g| Choice::new(&g.0, &g.1)));
        // one parameter, whichever objects have it: where there is more than one to choose from
        let mut params: Vec<(String, String)> = vec![];
        for l in &all {
            if !params.iter().any(|p| p.0 == only_key(&l.param)) {
                // (without the component of a lane)
                let name = l.at.and_then(|(p, r)| sets.get(p)?.def_of(r)).map_or(l.name.clone(), |d| crate::params::param_name(d).to_string());
                params.push((only_key(&l.param), name));
            }
        }
        if params.len() > 1 {
            items.extend(params.iter().map(|p| Choice::new(&p.0, &p.1).sub(tr("keys.parameter").text)));
        }
        let only = s.keys_only.as_ref().map(|p| only_key(p)).filter(|k| params.iter().any(|p| p.0 == *k));
        let mut gi = items.iter().position(|c| only.as_ref().map_or(c.key == self.group, |k| c.key == k)).unwrap_or(0);
        let was = gi;
        let fit = std::cell::Cell::new(false);
        // the list of groups yields before the title does
        let title = ui.draw.text.width(tr("panel.keyframes").text, T11.weight(600)).ceil();
        let room = ui.dock_room().unwrap_or(area.w - title - 24.0) - 10.0;
        // … and becomes a button where even the list has no place; then the steps go, which every row has
        let list = room - 5.0 * 22.0;
        let steps = list >= 56.0 || items.len() <= 2 || room >= 6.0 * 22.0;
        let out = Panel::new("keyframes", tr("panel.keyframes"))
            .tools(|ui| {
                let o = IconButton::new("interp_bezier", tr("keys.interp")).small().menu().show(ui);
                ui.menu_button(&o, || Menu::new().cmds(&verbs::INTERP));
                if steps {
                    IconButton::cmd("keyframe.next").small().show(ui);
                    IconButton::cmd("keyframe.prev").small().show(ui);
                }
                IconButton::cmd("keyframe.set").small().show(ui);
                IconButton::cmd("keyframe.sheet").small().show(ui);
                fit.set(IconButton::new("zoom_fit", tr("keys.fit")).small().show(ui).clicked);
                if items.len() > 2 && list < 56.0 {
                    let b = IconButton::new("filter", tr("keys.group")).small().on(gi > 0).menu().show(ui);
                    let m = || items.iter().enumerate().fold(Menu::new(), |m, (i, c)| m.item(c.key, c.text).checked(i == gi));
                    if let Some(k) = ui.menu_button(&b, m) {
                        gi = items.iter().position(|c| c.key == k).unwrap_or(gi);
                    }
                } else if items.len() > 2 {
                    Dropdown::new(Caption::keyed("group", tr("keys.group").text), &items).searchable().bare().w(list.min(92.0)).show(ui, &mut gi);
                }
            })
            .show(ui, area, |ui| {
                ui.push_scope_id(Id::new("keyframes.body"), "body");
                let r = ui.avail();
                if all.is_empty() {
                    let text = if matches!(What::shown(s), What::None) { tr("keys.no_target") } else { tr("keys.empty") };
                    EmptyState { icon: "keyframe", text: text.text, hint: "", cmds: &[] }.show(ui, r);
                } else {
                    let table = s.keys_sheet;
                    let lanes: Vec<Lane> = all.into_iter().filter(|l| only.as_ref().map_or(self.group.is_empty() || l.group.0 == self.group, |k| only_key(&l.param) == *k)).collect();
                    if table {
                        let cols = lanes.iter().filter(|l| l.ramp.is_none()).map(column).collect();
                        self.table.show(ui, s, r, cols)
                    } else {
                        self.lanes(ui, s, r, &mut sets, lanes, fit.get());
                    }
                }
                ui.pop_scope();
            });
        for p in sets {
            p.apply(ui, s);
        }
        if gi != was {
            let k = items[gi].key;
            match k.strip_prefix(ONLY) {
                Some(p) => s.keys_only = Some(p.into()),
                None => (self.group, s.keys_only) = (k.to_string(), None),
            }
            ui.relayout();
        }
        if out.header_resp.right_clicked {
            ui.open_context_menu(out.header_resp.id.child("ctx"));
        }
        ui.context_menu_at(out.header_resp.id.child("ctx"), || key_items().sep().cmd("keyframe.set").cmd("keyframe.prev").cmd("keyframe.next").sep().cmd("panel.keyframes"));
    }
    fn lanes(&mut self, ui: &mut Ui, s: &mut Session, r: Rect, sets: &mut [Params], now: Vec<Lane>, fit: bool) {
        let Some(q) = s.seq().cloned() else { return };
        // while keys are dragged they keep their order, so that what is under the pointer stays the same key
        let lanes = match &self.held {
            Some(h) if h.lanes.len() == now.len() => {
                let mut v = h.lanes.clone();
                for (row, l) in v.iter_mut().enumerate() {
                    for (i, m) in l.marks.iter_mut().enumerate() {
                        if let Some((t, x)) = h.now.get(&(row, i)) {
                            (m.t, m.v) = (*t, *x);
                        }
                    }
                }
                v
            }
            _ => now,
        };
        // keys that are gone are not selected any more
        if self.held.is_none() && s.sub.iter().any(|o| o.kind() == Kind::Key) {
            let there = |o: &Obj| match o {
                Obj::Key(a, t) => lanes.iter().filter(|l| *l.addr == **a).any(|l| l.keys.iter().any(|k| k.t == *t)),
                _ => true,
            };
            let mine = |o: &Obj| matches!(o, Obj::Key(a, _) if lanes.iter().any(|l| *l.addr == **a));
            s.sub.retain(|o| !mine(o) || there(o));
        }
        // rows: a heading for every group, then its lanes
        let mut rows: Vec<KeyRow> = vec![];
        let mut at: Vec<Option<usize>> = vec![];
        let t = ui.theme;
        let mut descs: Vec<Option<(ParamDesc, ParamVal)>> = vec![];
        let addrs: Vec<String> = lanes.iter().map(|l| l.addr.clone()).collect();
        for (l, a) in lanes.iter().zip(&addrs) {
            descs.push(l.at.map(|(n, i)| {
                let (d, v) = (sets[n].desc(i), sets[n].value(i));
                match l.comp {
                    Some(c) if l.comps > 1 => {
                        let name = d.comp_names.get(c).copied().unwrap_or("");
                        let x = ParamDesc { name, def: [d.def[c], 0.0, 0.0, 0.0], comp_names: &["X", "Y", "Z", "W"], ratio: false, kind: ParamKind::Float, ..d };
                        (x, ParamVal { v: [v.v[c], 0.0, 0.0, 0.0], lo: v.v[c], hi: v.v[c], addr: a, ..v })
                    }
                    _ => (d, v),
                }
            }));
        }
        let curves: Vec<Box<dyn Fn(f64) -> f32>> = lanes
            .iter()
            .map(|l| {
                // while keys are dragged, what is drawn is what they make where they are
                let (mut keys, c, k, off, frame) = (l.keys.clone(), l.comp.unwrap_or(0), l.k, l.off, s.rate().frame_dur().0 as f64);
                for (key, m) in keys.iter_mut().zip(&l.marks) {
                    if self.held.is_some() {
                        key.t = Time((m.t * frame).round() as i64) - off;
                        key.v[c] = k.kept(m.v);
                    }
                }
                let discrete = l.at.is_some_and(|(n, i)| sets[n].def(i).ty.discrete());
                let around = l.around;
                if let (true, Some(v)) = (l.pace && self.held.is_none(), l.ramp.and_then(|i| s.seq()?.clip(i).and_then(|c| pn_model::edit::ramps::speeds(&c.remap)))) {
                    let f = move |f: f64| (pn_model::edit::ramps::pace(&v, Time((f * frame).round() as i64) - off) * 100.0) as f32;
                    return Box::new(f) as Box<dyn Fn(f64) -> f32>;
                }
                // what is drawn is what is made; the keyframes are what it begins with
                if let Some(m) = l.made.clone() {
                    return Box::new(move |f: f64| m.at(f, c)) as Box<dyn Fn(f64) -> f32>;
                }
                // (of the whole of separate axes there is no one line)
                if keys.iter().any(|k| k.gathered) {
                    return Box::new(|_| 0.0f32) as Box<dyn Fn(f64) -> f32>;
                }
                let f = move |f: f64| k.show(pn_model::eval_around(&keys, around, Time((f * frame).round() as i64) - off, discrete)[c]);
                Box::new(f) as Box<dyn Fn(f64) -> f32>
            })
            .collect();
        // time: the clip's own, at the position it has on the timeline
        let span = match What::shown(s) {
            What::Objects(_, v) => v.first().and_then(|o| s.clip_of(o)).map_or((Time::ZERO, q.duration()), |c| (c.start, c.end())),
            What::None => (Time::ZERO, q.duration()),
        };
        let range = (frame_of(s, span.0), frame_of(s, span.1).max(frame_of(s, span.0) + 1.0));
        let mut last = "";
        for (n, l) in lanes.iter().enumerate() {
            if l.group.0 != last {
                last = &l.group.0;
                rows.push(KeyRow::group(&l.group.0, &l.group.1, 0));
                at.push(None);
            }
            let sub = l.comp.is_some() && l.comps > 1;
            let seg = l.addr.as_str();
            let mut row = KeyRow::lane(seg, &l.name, if sub { 2 } else { 1 }, &l.marks);
            if l.pace {
                row.value = Some(&*curves[n]);
            }
            if l.ramp.is_none() && !l.keys.is_empty() && (!l.around.stays() || l.keys.iter().any(|k| k.interp.is_free() || k.interp.is_course())) {
                row.value = Some(&*curves[n]);
                // a free curve may leave the span of its keys, and so may what goes on outside of them
                let (a, b) = (l.marks[0].t, l.marks[l.marks.len() - 1].t);
                let (a, b) = if l.around.stays() { (a, b) } else { (a.min(range.0), b.max(range.1)) };
                let (lo, hi) = (0..=64).map(|i| curves[n](a + (b - a) * i as f64 / 64.0)).fold(row.range, |r, v| (r.0.min(v), r.1.max(v)));
                row.range = (lo, hi);
            }
            if let Some(m) = l.made.as_ref().filter(|_| l.comp.is_some()) {
                let c = l.comp.unwrap_or(0);
                row.value = Some(&*curves[n]);
                let (lo, hi) = m.v.iter().map(|v| v[c]).chain(l.marks.iter().map(|k| k.v)).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)));
                let pad = ((hi - lo) * 0.15).max(0.01);
                row.range = (lo - pad, hi + pad);
            }
            if let Some((d, v)) = &descs[n] {
                if l.comp.is_some() {
                    row = row.param(d, *v);
                }
            }
            // a vector opens into its components
            let open = self.graphs.get(&l.addr).copied();
            row.graph = match (l.comp, sub) {
                (Some(_), true) => Some(open.unwrap_or(96.0)),
                (Some(_), false) => open,
                (None, _) => None,
            };
            if sub {
                row.color = [t.ch_r, t.ch_g, t.ch_b, t.ch_y][l.comp.unwrap_or(0).min(3)];
            }
            row = row.locked(locked(s, l).then_some(tr("tl.locked").text));
            rows.push(row);
            at.push(Some(n));
        }
        let key = format!("{range:?} {:?}", lanes.first().map(|l| &l.target));
        let time_w = (r.w - 136.0).max(1.0);
        let resized = (self.size - time_w).abs() > 0.5 && self.fit == (self.view.zx, self.view.x);
        if fit || self.held.is_none() && (self.fitted != key || resized) {
            let w = (range.1 - range.0).max(1.0);
            self.view.zx = ((time_w as f64 - 24.0).max(24.0)) / w;
            self.view.x = range.0 - 12.0 / self.view.zx;
            self.fit = (self.view.zx, self.view.x);
            self.fitted = key;
        }
        self.size = time_w;
        let base = TimeBase { rate: q.rate, drop: q.drop_frame, start: q.rate.to_frame(q.start_tc) };
        let targets = self.targets(s, &lanes, range);
        let keys_of: Vec<Vec<Obj>> = lanes
            .iter()
            .map(|l| {
                let a: std::sync::Arc<str> = l.addr.as_str().into();
                l.keys.iter().map(|k| Obj::Key(a.clone(), k.t)).collect()
            })
            .collect();
        let key_of = |row: usize, i: usize| at[row].and_then(|n| keys_of[n].get(i).cloned()).unwrap_or(Obj::App);
        let snap = s.toggles.snap;
        let head = frame_of(s, s.f.t);
        let mut view = self.view;
        let out = KeyLanes::new("keys", base, &rows, range).head(head).targets(&targets).snap(snap).show(ui, r, &mut view, &mut s.sub, &key_of);
        self.view = view;
        let heights: Vec<Option<f32>> = rows.iter().map(|r| r.graph).collect();
        let ranges = out.ranges.clone();
        drop(rows);
        drop(descs);
        if let Some(k) = out.seek {
            let t = time_of(s, k.frame.round()).clamp(Time::ZERO, q.duration().max(span.1));
            s.scrub(t, if k.phase == EditPhase::End { EditPhase::Change } else { k.phase });
            if k.phase == EditPhase::End {
                s.place_playhead(t, false)
            }
        }
        for e in out.events {
            match e {
                ItemEvent::Selected(plain) => {
                    s.remember_path();
                    if let (true, Some(Obj::Key(a, t)), false) = (plain, s.sub.lead.clone(), s.f.playing) {
                        if let Some(l) = lanes.iter().find(|l| *l.addr == *a) {
                            let to = t + l.off;
                            if (to - s.f.t).abs() > Time(q.rate.frame_dur().0 / 2) {
                                s.push_back();
                                s.place_playhead(to, false);
                            }
                        }
                    }
                }
                ItemEvent::Open(k) | ItemEvent::Rename(k) => {
                    // its value for typing: the parameter at the playhead (GT-2)
                    if let Obj::Key(a, t) = k {
                        if let Some(l) = lanes.iter().find(|l| *l.addr == *a) {
                            let to = t + l.off;
                            s.place_playhead(to, false);
                            let mut param = a.to_string();
                            if l.comps > 1 && l.comp.is_none() {
                                // a vector opens into its components: the first number is typed into, Tab goes to the next
                                self.graphs.entry(l.addr.clone()).or_insert(96.0);
                                param = format!("{}[0]", l.addr);
                                ui.relayout();
                            }
                            s.choose(&param);
                            ui.open_param(&param);
                        }
                    }
                }
                ItemEvent::Menu(Some(_), _) => ui.open_context_menu(Id::new("keyframes.menu")),
                ItemEvent::Verb(v) => {
                    verbs::run(s, ui, &v, CmdPhase::Press);
                }
                _ => {}
            }
        }
        if let Some(v) = {
            let n = s.sub.len();
            let name = match s.sub.lead.clone() {
                Some(Obj::Key(a, _)) => crate::params::title_of(&a, s.seq().map(|q| &**q)),
                _ => String::new(),
            };
            let name = if n > 1 { format!("{name} + {}", n - 1) } else { name };
            let addr = s.sub.lead.as_ref().map(|o| s.addr(o)).unwrap_or_default();
            let m = ui.popup_open(Id::new("keyframes.menu")).then(|| keys_menu(ui, s, &name, &addr)).flatten();
            m.and_then(|m| ui.context_menu_at(Id::new("keyframes.menu"), || m))
        } {
            ui.run(&v);
        }
        for a in out.acts {
            self.act(ui, s, sets, &lanes, &at, &heights, &ranges, a);
        }
    }
    /// Frames that drags land on: the playhead, the ends of the clip, keys of other lanes, markers, whole seconds are left to the ruler.
    fn targets(&self, s: &Session, lanes: &[Lane], range: (f64, f64)) -> Vec<i64> {
        let Some(q) = s.seq() else { return vec![] };
        let mut v = vec![range.0.round() as i64, range.1.round() as i64, frame_of(s, s.f.t).round() as i64];
        v.extend(q.markers.iter().filter(|m| !m.off).map(|m| frame_of(s, m.t).round() as i64).filter(|f| *f as f64 >= range.0 && *f as f64 <= range.1));
        let dragged = |row: usize, i: usize| self.held.as_ref().is_some_and(|h| h.now.contains_key(&(row, i)));
        for (row, l) in lanes.iter().enumerate() {
            let src = self.held.as_ref().and_then(|h| h.lanes.get(row)).unwrap_or(l);
            v.extend(src.marks.iter().enumerate().filter(|(i, _)| !dragged(row, *i)).map(|(_, m)| m.t.round() as i64));
        }
        v.sort_unstable();
        v.dedup();
        v
    }
    #[allow(clippy::too_many_arguments)]
    fn act(&mut self, ui: &mut Ui, s: &mut Session, sets: &mut [Params], lanes: &[Lane], at: &[Option<usize>], heights: &[Option<f32>], ranges: &[(f32, f32)], a: KeyAct) {
        match a {
            KeyAct::Graph(row, h) => {
                let Some(l) = at[row].map(|n| &lanes[n]) else { return };
                match h {
                    Some(_) if l.comp.is_none() && self.graphs.contains_key(&l.addr) => self.graphs.remove(&l.addr),
                    Some(h) => self.graphs.insert(l.addr.clone(), h),
                    None if l.comps > 1 && l.comp.is_some() => {
                        let a = l.addr.split('[').next().unwrap_or("").to_string();
                        self.graphs.remove(&a)
                    }
                    None => self.graphs.remove(&l.addr),
                };
                ui.relayout();
            }
            KeyAct::Param(row, act) => {
                let Some(l) = at[row].map(|n| &lanes[n]) else { return };
                let Some((n, i)) = l.at else { return };
                let p = &mut sets[n];
                match (act, l.comp) {
                    (ParamAct::Set { v, delta, phase, .. }, Some(c)) if l.comps > 1 => {
                        let mut full = p.value(i).v;
                        full[c] = v[0];
                        let delta = delta.map(|d| std::array::from_fn(|k| if k == c { d[0] } else { 0.0 }));
                        p.act(i, ParamAct::Set { v: full, comps: 1 << c, delta, phase });
                    }
                    (act, _) => p.act(i, act),
                }
            }
            KeyAct::Ease { row, index, ease, phase } => {
                let Some(l) = at[row].map(|n| &lanes[n]) else { return };
                if let Some(id) = l.ramp {
                    // inside of a stretch the source goes one way
                    let Some(c) = s.seq().and_then(|q| q.clip(id)).filter(|_| !l.pace) else { return };
                    let pts: Vec<Value> = c.remap.iter().enumerate().map(|(i, p)| point(&if i == index { RemapPoint { interp: Interp::Bezier, ease: ease.map(|x| x.clamp(0.0, 1.0)), ..*p } } else { *p })).collect();
                    let label = format!("{} · {}", tr("keys.ease"), l.name);
                    s.set(ui, phase, &label, "speed", json!({"op": "points", "clip": l.target, "points": pts, "ripple": false, "dur": format!("{}f", s.rate().to_frame_round(c.dur))}));
                    return;
                }
                let Some(k) = l.keys.get(index) else { return };
                let edit = json!({"target": l.target, "param": l.param, "at": secs(k.t + l.off), "ease": ease.map(pn_model::params::num)});
                let label = format!("{} · {}", tr("keys.ease"), l.name);
                s.set(ui, phase, &label, "keyframe", json!({"op": "edit", "edits": [edit]}));
            }
            KeyAct::Handles { row, index, x, h, phase } => {
                let Some(l) = at[row].map(|n| &lanes[n]) else { return };
                let (Some(k), Some(c), None) = (l.keys.get(index), l.comp, l.ramp) else { return };
                let mut arm = k.h;
                (arm[0][c], arm[1][c]) = (l.k.spoken(h[0]), l.k.spoken(h[1]));
                let side = |v: [f32; 4]| if l.comps == 1 { pn_model::params::num(v[0]) } else { json!(v[..l.comps].iter().map(|x| pn_model::params::num(*x)).collect::<Vec<_>>()) };
                let edit = json!({"target": l.target, "param": l.param, "at": secs(k.t + l.off), "ease": [pn_model::params::num(x[0]), 0.0, pn_model::params::num(x[1]), 1.0], "handles": {"out": side(arm[0]), "in": side(arm[1])}});
                let label = format!("{} · {}", tr("keys.ease"), l.name);
                s.set(ui, phase, &label, "keyframe", json!({"op": "edit", "edits": [edit]}));
            }
            KeyAct::Move { keys, phase, copy } => self.moved(ui, s, lanes, at, heights, ranges, keys, phase, copy),
            KeyAct::Choose(row) => {
                if let Some(l) = at[row].map(|n| &lanes[n]) {
                    s.choose(l.addr.as_str());
                    ui.choose_subject(&l.addr);
                    ui.relayout();
                }
            }
            KeyAct::Add { row, frame, value } => {
                let Some(l) = at[row].map(|n| lanes[n].clone()) else { return };
                let Some((tool, args)) = new_key(s, &l, frame, value, snap_value(ui, &l, usize::MAX, value, value, None, (0.0, 1.0))) else { return };
                let label = format!("{} · {}", tr("keys.add"), l.name);
                let addr = l.addr.clone();
                if s.run(ui, tool, with_label(args, &label)).is_some() {
                    let t = time_of(s, frame) - l.off;
                    s.sub.set(vec![Obj::Key(addr.as_str().into(), t)]);
                    s.sub.lead = Some(Obj::Key(addr.as_str().into(), t));
                    s.remember_path();
                }
            }
            KeyAct::Pull { row, frame, value, phase } => {
                let Some(l) = at[row].map(|n| lanes[n].clone()) else { return };
                self.pulled(ui, s, &l, frame, value, phase)
            }
        }
    }
    /// A keyframe that is pulled out of the line: the same command as for a placed one, run again from the state before at every change.
    fn pulled(&mut self, ui: &mut Ui, s: &mut Session, l: &Lane, frame: f64, value: f32, phase: EditPhase) {
        if phase == EditPhase::Cancel {
            if s.dragging() {
                let _ = s.drag(EditPhase::Cancel, "", "keyframe", json!({}));
            }
            return;
        }
        let v = snap_value(ui, l, usize::MAX, value, value, Some(96.0), (0.0, 1.0));
        let Some((tool, args)) = new_key(s, l, frame, v, v) else { return };
        let label = format!("{} · {}", tr("keys.pull"), l.name);
        s.set(ui, phase, &label, tool, args);
        if phase.finishes() {
            let t = time_of(s, frame) - l.off;
            let key = Obj::Key(l.addr.as_str().into(), t);
            s.sub.set(vec![key.clone()]);
            s.sub.lead = Some(key);
            s.remember_path();
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn moved(&mut self, ui: &mut Ui, s: &mut Session, lanes: &[Lane], at: &[Option<usize>], heights: &[Option<f32>], ranges: &[(f32, f32)], keys: Vec<(usize, usize, f64, f32)>, phase: EditPhase, copy: bool) {
        if phase == EditPhase::Cancel || keys.is_empty() {
            if s.dragging() {
                if let Err(e) = s.drag(EditPhase::Cancel, "", "keyframe", json!({})) {
                    ui.drag_plate(&e, true);
                }
            }
            self.held = None;
            return;
        }
        if self.held.is_none() {
            self.held = Some(Held { lanes: lanes.to_vec(), now: HashMap::new(), phase_began: false });
        }
        let mut list: Vec<(usize, usize, f64, f32)> = vec![];
        {
            let Some(h) = &mut self.held else { return };
            h.now.clear();
            for (row, i, f, v) in keys {
                let Some(n) = at.get(row).copied().flatten() else { continue };
                let Some(m) = h.lanes[n].marks.get(i).copied() else { continue };
                let v = snap_value(ui, &h.lanes[n], i, m.v, v, heights[row], ranges[row]);
                h.now.insert((n, i), (f, v));
                list.push((n, i, f, v));
            }
        }
        let Some(h) = &self.held else { return };
        let (tool, args, name) = change(s, &h.lanes, &list, copy);
        let what = if copy { tr("keys.copy") } else { tr("keys.move") };
        let label = format!("{what} · {name}");
        // the first step of a drag opens the gesture
        let p = if !h.phase_began && phase == EditPhase::Change { EditPhase::Begin } else { phase };
        s.set(ui, p, &label, tool, args);
        if phase.finishes() {
            // the same keys, where they are now, stay selected
            let mut to: Vec<Obj> = vec![];
            for (n, i, f, _) in &list {
                let l = &h.lanes[*n];
                if l.keys.get(*i).is_some() {
                    let t = (time_of(s, *f) - l.off).max(Time(i64::MIN / 4));
                    to.push(Obj::Key(l.addr.as_str().into(), t));
                }
            }
            let lead = to.last().cloned();
            s.sub.set(to);
            s.sub.lead = lead;
            s.remember_path();
            self.held = None;
        } else if let Some(h) = &mut self.held {
            h.phase_began = true;
        }
    }
}
/// Key of a choice that is one parameter.
const ONLY: &str = "param:";
fn only_key(param: &str) -> String {
    format!("{ONLY}{param}")
}
fn secs(t: Time) -> Value {
    json!(t.secs())
}
/// The command that puts keys where they were dragged.
fn change(s: &Session, lanes: &[Lane], list: &[(usize, usize, f64, f32)], copy: bool) -> (&'static str, Value, String) {
    // one entry per keyframe of the model: components of a vector share theirs
    let mut edits: Vec<(String, String, Time, Value)> = vec![];
    let mut ramps: Vec<(ObjId, Vec<RemapPoint>)> = vec![];
    let mut paces: Vec<(ObjId, Vec<pn_model::edit::ramps::Pace>, Vec<Keyframe>)> = vec![];
    let mut name = String::new();
    for (n, i, f, v) in list {
        let (l, Some(k)) = (&lanes[*n], lanes[*n].keys.get(*i)) else { continue };
        name = l.name.clone();
        let to = time_of(s, *f);
        if let (Some(id), true) = (l.ramp, l.pace) {
            if !paces.iter().any(|r| r.0 == id) {
                let v = s.seq().and_then(|q| q.clip(id)).and_then(|c| pn_model::edit::ramps::speeds(&c.remap)).unwrap_or_default();
                // from where the drag began
                let same = v.len() == l.keys.len();
                paces.push((id, if same { v } else { vec![] }, l.keys.clone()));
            }
            if let Some((_, p, was)) = paces.iter_mut().find(|r| r.0 == id) {
                if *i >= p.len() {
                    continue;
                }
                p[*i].t = to - l.off;
                let (v, n) = (*v as f64 / 100.0, p.len());
                if (v * 100.0 - was[*i].v[0] as f64).abs() > 1e-4 {
                    if *i + 1 == n {
                        // the end of the last stretch; one of a single speed as a whole
                        if was[*i - 1].interp == Interp::Hold {
                            p[*i - 1].behind = v;
                        }
                        p[*i].before = v;
                    } else {
                        if was[*i].interp == Interp::Hold {
                            p[*i + 1].before = v;
                        } else if *i > 0 && p[*i].before == p[*i].behind && was[*i - 1].interp != Interp::Hold {
                            p[*i].before = v;
                        }
                        p[*i].behind = v;
                    }
                }
            }
            continue;
        }
        if let Some(id) = l.ramp {
            if !ramps.iter().any(|r| r.0 == id) {
                let pts = s.seq().and_then(|q| q.clip(id)).map(|c| c.remap.clone()).unwrap_or_default();
                // from where the drag began
                let pts = if pts.len() == l.keys.len() { pts.iter().zip(&l.keys).map(|(p, k)| RemapPoint { t: k.t, src: if (Time::from_secs(k.v[0] as f64) - p.src).abs().secs() < 1e-4 { p.src } else { Time::from_secs(k.v[0] as f64) }, ..*p }).collect() } else { pts };
                ramps.push((id, pts));
            }
            if let Some(p) = ramps.iter_mut().find(|r| r.0 == id).and_then(|r| r.1.get_mut(*i)) {
                p.t = to - l.off;
                p.src = Time::from_secs(*v as f64);
            }
            continue;
        }
        let e = match edits.iter_mut().position(|e| e.0 == l.target && e.1 == l.param && e.2 == k.t) {
            Some(p) => &mut edits[p].3,
            None => {
                let mut e = json!({"target": l.target, "param": l.param, "at": secs(k.t + l.off)});
                if copy {
                    e["copy"] = json!(true);
                }
                edits.push((l.target.clone(), l.param.clone(), k.t, e));
                &mut edits.last_mut().expect("just pushed").3
            }
        };
        let m = &l.marks[*i];
        // keys of one vector go together in time, whichever component was dragged
        if (f - m.t).abs() > 1e-6 || e.get("to").is_none() {
            e["to"] = secs(to.max(Time::ZERO));
        }
        if let (Some(c), true) = (l.comp, (v - m.v).abs() > 1e-6) {
            let x = l.k.spoken(v.clamp(l.limits.0, l.limits.1));
            if l.comps == 1 {
                e["v"] = pn_model::params::num(x);
            } else {
                if !e["v"].is_array() {
                    e["v"] = Value::Array(vec![Value::Null; l.comps]);
                }
                e["v"][c] = pn_model::params::num(x);
            }
        }
    }
    let keys = json!({"op": "edit", "edits": edits.into_iter().map(|e| e.3).collect::<Vec<_>>()});
    let ramp = |(id, p): (ObjId, Vec<RemapPoint>)| {
        let pts: Vec<Value> = p.iter().map(point).collect();
        json!({"op": "points", "clip": format!("clip:{id}"), "points": pts, "ripple": false})
    };
    let mut ramps: Vec<Value> = ramps.into_iter().map(ramp).chain(paces.into_iter().filter(|p| !p.1.is_empty()).map(|p| pace(p.0, &p.1))).collect();
    match (keys["edits"].as_array().is_some_and(|e| !e.is_empty()), ramps.len()) {
        (true, 0) => ("keyframe", keys, name),
        (false, 1) => ("speed", ramps.remove(0), name),
        (has, _) => {
            let mut ops = vec![];
            if has {
                ops.push(json!({"tool": "keyframe", "args": keys}));
            }
            ops.extend(ramps.into_iter().map(|r| json!({"tool": "speed", "args": r})));
            ("batch", json!({"ops": ops}), name)
        }
    }
}
/// A point of a ramp as the command has it.
pub(crate) fn point(p: &RemapPoint) -> Value {
    let mut v = json!({"t": p.t.secs(), "src": p.src.secs(), "interp": p.interp});
    if p.interp == Interp::Bezier {
        v["ease"] = json!(p.ease.map(pn_model::params::num));
    }
    v
}
/// The speed of a clip over time; what follows stays.
fn pace(clip: ObjId, v: &[pn_model::edit::ramps::Pace]) -> Value {
    let keys: Vec<Value> = pn_model::edit::ramps::keys(v).into_iter().map(|(t, x)| json!({"t": t.secs(), "percent": x * 100.0})).collect();
    json!({"op": "curve", "clip": format!("clip:{clip}"), "keys": keys, "ripple": false})
}
fn with_label(mut args: Value, label: &str) -> Value {
    args["label"] = json!(label);
    args
}
/// The track of the lane's clip is locked.
fn locked(s: &Session, l: &Lane) -> bool {
    let Some((o, ..)) = s.param_at(l.addr.split('[').next().unwrap_or("")) else { return false };
    s.clip_of(&o).and_then(|c| s.seq()?.find(c.id).map(|f| f.0.locked)).unwrap_or(false)
}
/// The command that sets a keyframe with this value at a frame: on its lane, or a point of the ramp. The other components of a vector keep the value
/// that they have there.
fn new_key(s: &Session, l: &Lane, frame: f64, value: f32, _shown: f32) -> Option<(&'static str, Value)> {
    let t = time_of(s, frame);
    if let Some(id) = l.ramp {
        let c = s.seq()?.clip(id)?.clone();
        let at = t - l.off;
        if l.pace {
            let mut v = pn_model::edit::ramps::speeds(&c.remap)?;
            v.retain(|p| p.t != at);
            let x = value as f64 / 100.0;
            v.insert(v.partition_point(|p| p.t < at), pn_model::edit::ramps::Pace { t: at, before: x, behind: x });
            return Some(("speed", pace(id, &v)));
        }
        let mut pts = c.remap.clone();
        pts.retain(|p| p.t != at);
        pts.push(RemapPoint { t: at, src: Time::from_secs(value as f64), interp: pn_model::Interp::Linear, ..Default::default() });
        pts.sort_by_key(|p| p.t);
        let v: Vec<Value> = pts.iter().map(point).collect();
        return Some(("speed", json!({"op": "points", "clip": format!("clip:{id}"), "points": v, "ripple": false})));
    }
    let x = l.k.spoken(value.clamp(l.limits.0, l.limits.1));
    if l.keys.iter().any(|k| k.gathered) {
        // every axis has its own line: of the whole it is a keyframe where all of them are
        return Some(("keyframe", json!({"op": "add", "target": l.target, "param": l.param, "at": secs(t)})));
    }
    let v = if l.comps <= 1 {
        pn_model::params::num(x)
    } else {
        let here = pn_model::params::eval_around(&l.keys, l.around, t - l.off, false);
        let comp = l.comp.unwrap_or(0);
        Value::Array((0..l.comps).map(|c| if c == comp { pn_model::params::num(x) } else { pn_model::params::num(here[c]) }).collect())
    };
    Some(("keyframe", json!({"op": "add", "target": l.target, "param": l.param, "at": secs(t), "value": v})))
}
/// Values land on the default, on other keys of the lane and, stepped, on round steps (GT-7).
fn snap_value(ui: &Ui, l: &Lane, i: usize, from: f32, v: f32, graph: Option<f32>, range: (f32, f32)) -> f32 {
    let v = v.clamp(l.limits.0, l.limits.1);
    let m = ui.mods();
    let Some(h) = graph.filter(|_| (v - from).abs() > 1e-6) else { return v };
    if pn_ui::core::grammar::stepped(m) {
        return l.steps().land(v).clamp(l.limits.0, l.limits.1);
    }
    if pn_ui::core::grammar::careful(m) {
        return v;
    }
    let per_pt = (range.1 - range.0) / (h.clamp(64.0, 320.0) - 16.0).max(1.0);
    let near = l.marks.iter().enumerate().filter(|(n, _)| *n != i).map(|(_, m)| m.v).chain([from]).min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()));
    near.filter(|n| (n - v).abs() <= per_pt * 4.0).unwrap_or(v)
}
impl Lane {
    fn steps(&self) -> pn_ui::core::grammar::Steps {
        let d = (self.limits.1 - self.limits.0).min(1e4);
        pn_ui::core::grammar::Steps::Round(if d.is_finite() && d > 0.0 { d } else { 100.0 })
    }
}
/// The panel shows the curve of this parameter; posted by the rows of the timeline (6.14).
pub struct OpenGraph(pub String);
pub fn open_graph(ui: &mut Ui, s: &Session, addr: &str) {
    use crate::layout::{self, PanelId};
    if !layout::shown(ui, s.page, PanelId::Keyframes) {
        layout::show(ui, s.page, PanelId::Keyframes);
    }
    ui.post(OpenGraph(addr.to_string()));
    ui.relayout();
}
/// Show the speed of a clip as a lane; a clip without a ramp gets points that change nothing yet.
pub fn open_ramp(ui: &mut Ui, s: &mut Session, clip: ObjId) {
    let Some(c) = s.seq().and_then(|q| q.clip(clip)).cloned() else { return };
    if c.remap.len() < 2 && !c.freeze {
        let (a, b) = c.source_range();
        let (first, last) = if c.reverse { (b, a) } else { (a, b) };
        let (t0, t1) = (c.key_origin, c.key_origin + c.dur);
        let mut pts = vec![(t0, first)];
        let here = s.f.t - c.start + c.key_origin;
        let frame = s.rate().frame_dur();
        if here > t0 + frame && here < t1 - frame {
            let u = (here - t0).secs() / (t1 - t0).secs().max(1e-9);
            pts.push((here, first + (last - first).mul_f64(u)));
        }
        pts.push((t1, last));
        let pts: Vec<Value> = pts.iter().map(|(t, x)| json!({"t": t.secs(), "src": x.secs(), "interp": "linear"})).collect();
        let label = format!("{} · {}", tr("keys.ramp"), crate::objects::clip_name(&c));
        s.run(ui, "speed", json!({"op": "points", "clip": format!("clip:{clip}"), "points": pts, "ripple": false, "label": label}));
    }
    use crate::layout::{self, PanelId};
    if !layout::shown(ui, s.page, PanelId::Keyframes) {
        layout::show(ui, s.page, PanelId::Keyframes);
    }
    ui.relayout();
}
/// Menu of the keyframes that are chosen, in the editor and in the rows of the timeline.
pub fn keys_menu(ui: &Ui, s: &Session, name: &str, addr: &str) -> Option<Menu> {
    let o = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned())?;
    Some(crate::kinds::menu(ui, s, &o, name, addr, &crate::menus::verb_reasons(ui), key_items()))
}
/// The commands of a keyframe.
pub fn key_items() -> Menu {
    Menu::new().cmds(&verbs::INTERP).sep().cmds(&verbs::AGAIN.map(|a| a.0)).sep().cmds(&["keyframe.reverse", "keyframe.separate", "keyframe.only", "keyframe.sheet"])
}
