//! Who is changed on the Photo page (docs/design/photo-page.md, 1 and 4.2): the set or this photo, and which part of it. The parts are nodes; what is chosen here is
//! what every slider of the page changes.
use crate::desk::cap;
use crate::objects::Obj;
use crate::photo_brush::{self, Tool};
use crate::photo_desk::{Has, said};
use crate::session::Session;
use crate::tasks::Task;
use pn_commands::bound::Here;
use parking_lot::Mutex;
use pn_commands::Ctx;
use pn_commands::tools::photo_parts as parts;
use pn_model::{Clip, MaskOp, Node, WindowType};
use pn_ui::i18n::{Entry, tr, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

type Num = pn_base::Id;

pub const STRINGS: &[Entry] = &[
    ("part.set", "Group of {n}", "分组 {n} 张"),
    ("part.photos", "{n} photos", "{n} 张照片"),
    ("part.sets", "Their groups, {n}", "所在分组 {n} 张"),
    ("part.alone", "This photo", "只这张"),
    ("part.these", "These {n}", "只这 {n} 张"),
    ("part.who", "What a change is for", "调整的范围"),
    ("part.whole", "Whole photo", "整张"),
    ("part.new", "Mask", "蒙版"),
    ("part.more", "{n} more masks", "另外 {n} 个蒙版"),
    ("part.found", "Found in the photo", "自动识别"),
    ("part.drawn", "Drawn", "手绘"),
    ("part.by_value", "By value", "按数值"),
    ("part.sky", "Sky", "天空"),
    ("part.subject", "Subject", "主体"),
    ("part.background", "Background", "背景"),
    ("part.people", "People", "人物"),
    ("part.everybody", "Everybody", "所有人"),
    ("part.person", "One person", "一个人"),
    ("part.face_skin", "Facial skin", "面部皮肤"),
    ("part.skin", "All skin", "全部皮肤"),
    ("part.eyes", "Eyes", "眼睛"),
    ("part.brows", "Eyebrows", "眉毛"),
    ("part.lips", "Lips", "嘴唇"),
    ("part.teeth", "Teeth", "牙齿"),
    ("part.hair", "Hair", "头发"),
    ("part.clothes", "Clothes", "衣服"),
    ("part.near", "Near and far", "远近"),
    ("part.brush", "Brush", "画笔"),
    ("part.linear", "Gradient", "线性渐变"),
    ("part.radial", "Ellipse", "圆形"),
    ("part.color", "Colour range", "颜色范围"),
    ("part.light", "Light range", "亮度范围"),
    ("part.shape", "Outline", "轮廓"),
    ("part.add", "Add to the mask", "添加到蒙版"),
    ("part.subtract", "Take out of the mask", "从蒙版减去"),
    ("part.intersect", "Only where both are", "与蒙版相交"),
    ("part.only_narrows", "A range narrows a mask or is taken out of it; a mask of its own adds", "范围只能缩小蒙版或从中减去；需要添加时请新建蒙版"),
    ("part.amount", "Amount", "数量"),
    ("part.edge", "Edge", "边缘"),
    ("part.invert", "Invert", "反选"),
    ("part.paint", "Paint", "涂抹"),
    ("part.to_edges", "Keep to edges", "自动边缘"),
    ("part.not_in", "Not found in", "未识别到的照片"),
    ("part.erase", "Erase", "擦除"),
    ("part.finding", "Finding: {name}", "正在识别：{name}"),
    ("part.nothing_in", "Nothing was found in {n} of the photos", "其中 {n} 张照片里没有找到"),
    ("part.reset", "Reset the mask's settings", "重置蒙版的设置"),
];
const FOUND: [&str; 5] = ["sky", "subject", "background", "people", "near"];
const FACE: [&str; 8] = ["face_skin", "skin", "eyes", "brows", "lips", "teeth", "hair", "clothes"];

/// Name of a kind of part.
pub fn name_of(what: &str) -> &'static str {
    STRINGS.iter().find(|e| e.0.strip_prefix("part.") == Some(what)).map_or("", |e| tr(e.0).text)
}
/// What a mask is called: by a person, else by what it is of.
pub fn name(n: &Node) -> String {
    if !n.label.is_empty() {
        return n.label.clone();
    }
    name_of(n.windows.first().map_or_else(|| parts::range_kind(n), parts::kind)).to_string()
}
/// What a node of a photo, or of a set, is called.
pub fn node_name(n: &Node) -> String {
    if parts::is_mask(n) { name(n) } else if n.label.is_empty() { tr("part.whole").text.to_string() } else { n.label.clone() }
}
/// A set of photos by how many there are.
pub fn set_name(p: &pn_model::Project, group: Num) -> String {
    trf("part.set", &[("n", &of_sets(p, &|c| c.group == group).to_string())])
}
/// Photos that change together: each once, in however many albums it is.
fn of_sets(p: &pn_model::Project, of: &dyn Fn(&Clip) -> bool) -> usize {
    let all = p.sequences.values().filter(|q| q.album).flat_map(|q| &q.video).flat_map(|t| &t.clips);
    all.filter(|c| of(c)).map(|c| c.media).collect::<std::collections::HashSet<Num>>().len()
}
/// The sets of the chosen photos, by how many photos change with them: "Set of 3", of several sets "Their sets, 7".
pub fn sets(s: &Session) -> String {
    let chosen = s.target_clips();
    if let [c] = &chosen[..] {
        return set_name(&s.f.p, c.group);
    }
    let of: std::collections::HashSet<Num> = chosen.iter().flat_map(|x| [x.group, x.id]).filter(|g| *g != 0).collect();
    let media: std::collections::HashSet<Num> = chosen.iter().map(|c| c.media).collect();
    let all = of_sets(&s.f.p, &|x| of.contains(&x.group) || media.contains(&x.media));
    trf("part.sets", &[("n", &all.to_string())])
}
/// The chosen photos, without their sets.
pub fn these(s: &Session) -> String {
    match s.target_clips().len() {
        0 | 1 => tr("part.alone").to_string(),
        n => trf("part.these", &[("n", &n.to_string())]),
    }
}
pub fn photos(n: usize) -> String {
    trf("part.photos", &[("n", &n.to_string())])
}
/// A mask of the photo: of its set, or its own.
struct Chip {
    owner: Num,
    node: Num,
    name: String,
    set: bool,
    on: bool,
}
fn chips_of(s: &Session, c: &Clip) -> Vec<Chip> {
    let group = s.f.p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    let of = |owner: Num, set: bool, g: &pn_model::Grade| g.nodes.iter().filter(|n| parts::is_mask(n)).map(move |n| Chip { owner, node: n.id, name: name(n), set, on: n.enabled }).collect::<Vec<_>>();
    let mut v: Vec<Chip> = group.into_iter().flat_map(|g| g.pre.iter().chain(&g.post).flat_map(move |x| of(g.id, true, x))).collect();
    v.extend(c.grade.iter().flat_map(|g| of(c.id, false, g)));
    // two of a name are told apart by a number
    let names: Vec<String> = v.iter().map(|x| x.name.clone()).collect();
    for i in 0..v.len() {
        if names.iter().filter(|n| **n == names[i]).count() > 1 {
            v[i].name = format!("{} {}", names[i], names[..i].iter().filter(|n| **n == names[i]).count() + 1)
        }
    }
    v
}
/// The node that changes all of a photo, or of its set.
pub(crate) fn whole(s: &Session, c: &Clip, owner: Num) -> Num {
    let first = |g: &pn_model::Grade| g.nodes.iter().find(|n| !parts::is_mask(n) && n.label.is_empty()).or(g.nodes.iter().find(|n| !parts::is_mask(n))).map(|n| n.id);
    match s.f.p.groups.iter().find(|g| g.id == owner) {
        Some(g) => g.post.as_deref().and_then(first).unwrap_or(0),
        None => c.grade.as_deref().and_then(first).unwrap_or(0),
    }
}
/// "This photo" is lit: what is changed is a node of a photo that is in a set.
pub(crate) fn by_itself(s: &Session, owner: Num) -> bool {
    s.clip_ref(owner).is_some_and(|c| s.set_node(c).is_some())
}
/// Every node that the sliders change: each of the chosen photos changes what it belongs to, a set once, and itself where it is in none; with "This photo" lit each
/// changes alone. A mask is changed where there is the same one: the sky, the same person, what was drawn where it is a copy.
pub fn changed(s: &Session, owner: Num, node: Num) -> Vec<Obj> {
    let mut v = vec![Obj::Node(owner, node)];
    let alone = by_itself(s, owner) || crate::photo_desk::alone(s);
    let mask = s.node(owner, node).is_some_and(parts::is_mask);
    // (asked in every frame, and all photos of an album may be chosen)
    let mut has: std::collections::HashSet<Num, crate::session::IdBuild> = [owner].into_iter().collect();
    for c in s.target_clips() {
        let k = s.set_node(&c).filter(|_| !alone).map_or(c.id, |g| g.0);
        if has.contains(&k) || !s.is_video(c.id) {
            continue;
        }
        // (a photo of a set may have the mask by itself)
        let one = if mask { [k, c.id].into_iter().find_map(|k| Some((k, parts::same_in(&s.f.p, owner, node, k)?))) } else { Some((k, whole(s, &c, k))) };
        if let Some((k, n)) = one.filter(|x| has.insert(x.0)) {
            v.push(Obj::Node(k, n))
        }
    }
    v
}
/// A piece of a mask of a photo, and what is the same piece in the other photos that are chosen: their addresses.
pub fn pieces(s: &Session, owner: Num, node: Num, window: Num) -> Vec<String> {
    let mut v = vec![format!("window:{window}")];
    if s.page == crate::session::Page::Photo && s.target_clips().len() > 1 {
        let others = changed(s, owner, node).into_iter().skip(1);
        v.extend(others.filter_map(|o| if let Obj::Node(k, n) = o { parts::same_piece_in(&s.f.p, (owner, node, window), (k, n)) } else { None }).map(|w| format!("window:{w}")))
    }
    v
}
/// ⌫, D and R of a mask mean it in all photos that are chosen. None: it is one thing alone.
pub fn verb(s: &Session, id: &str, list: &[(Num, Num)]) -> Option<(Vec<Obj>, Vec<(&'static str, Value)>)> {
    let [(owner, node)] = list else { return None };
    let on = s.node(*owner, *node).filter(|n| s.page == crate::session::Page::Photo && parts::is_mask(n))?.enabled;
    let all = changed(s, *owner, *node);
    if all.len() < 2 {
        return None;
    }
    let of: Vec<(Num, Num)> = all.iter().filter_map(|o| if let Obj::Node(k, n) = o { Some((*k, *n)) } else { None }).collect();
    let calls = match id {
        "object.remove" | "object.removeClose" => of.iter().map(|(k, n)| ("grade_node", json!({"op": "remove", "clip": crate::desk::target::owner_address(s, *k), "nodes": [n]}))).collect(),
        "object.enable" => vec![("param_set", json!({"targets": all.iter().map(|o| s.addr(o)).collect::<Vec<_>>(), "values": {"enabled": !on}}))],
        "object.reset" => all.iter().map(|o| ("grade", json!({"op": "reset", "node": s.addr(o)}))).collect(),
        _ => return None,
    };
    Some((all, calls))
}
/// Whose the nodes are that the sliders change: sets, and photos that change alone.
pub fn owners(s: &Session) -> Vec<Num> {
    match s.target_node() {
        Some((k, n)) => changed(s, k, n).iter().filter_map(|o| if let Obj::Node(k, _) = o { Some(*k) } else { None }).collect(),
        // (nothing was changed yet)
        None => s.target_clips().iter().map(|c| c.id).collect(),
    }
}
/// What has the handles of a mask that is chosen on the Photo page: its last piece that is drawn.
pub fn handled(s: &Session, owner: Num, node: Num) -> Option<Num> {
    let n = s.node(owner, node).filter(|_| s.page == crate::session::Page::Photo)?;
    n.windows.iter().rev().find(|w| w.kind != WindowType::Matte).map(|w| w.id)
}
/// All of the photo is what is changed, of its set or of it alone: it is no part of a photo that has keys of its own.
pub fn is_whole(s: &Session) -> bool {
    let [Obj::Node(k, n)] = &s.sub.to_vec()[..] else { return false };
    s.page == crate::session::Page::Photo && s.node(*k, *n).is_some_and(|n| !parts::is_mask(n) && !pn_commands::tools::photo_point::is_point(n))
}
/// The photo itself is meant, not the part of it that was changed last. Whether its set changes with it stays.
pub fn up(s: &mut Session) {
    s.sub.clear()
}
/// All of a photo: of its set, or of it alone, as it was lit.
fn all_of(s: &Session, c: &Clip) -> Obj {
    let owner = s.set_node(c).filter(|_| !s.is_apart(c)).map_or(c.id, |n| n.0);
    Obj::Node(owner, whole(s, c, owner))
}
/// What is the same in another photo that is gone to: the value that is in use, of its set or of it alone as it is lit, or the same mask. None: all of it.
pub fn same(s: &Session, o: &Obj, c: &Clip) -> Option<Obj> {
    let (k, n) = s.node_of(o)?;
    let mask = s.node(k, n).is_some_and(parts::is_mask);
    let to = match all_of(s, c) {
        Obj::Node(t, _) if !mask && t == k => (k, n),
        _ if mask && k == c.group => (k, n),
        _ if mask => [c.id, c.group].into_iter().filter(|t| *t != 0).find_map(|t| Some((t, parts::same_in(&s.f.p, k, n, t)?)))?,
        Obj::Node(t, w) => (t, w),
        _ => return None,
    };
    match o {
        _ if to == (k, n) => Some(o.clone()),
        Obj::Param(a) | Obj::Point(a, _) | Obj::Key(a, _) if a.starts_with("node:") => {
            let tail = a.find('.').map(|i| a[i..].split('[').next().unwrap_or(""))?;
            Some(Obj::Param(format!("{}{tail}", s.node_addr(to.0, to.1)).into()))
        }
        _ => mask.then_some(Obj::Node(to.0, to.1)),
    }
}
/// These windows are all that a mask of a photo has.
pub fn is_all(s: &Session, owner: Num, node: Num, windows: &[Num]) -> bool {
    let mask = s.node(owner, node).filter(|n| s.page == crate::session::Page::Photo && parts::is_mask(n) && !parts::ranged(n));
    mask.is_some_and(|n| n.windows.iter().all(|w| windows.contains(&w.id)))
}
/// Of the node that the sliders change a window is drawn or moved in the picture: it has handles there.
pub fn has_handles(s: &Session) -> bool {
    s.target_node().and_then(|(k, n)| s.node(k, n)).is_some_and(|n| n.windows.iter().any(|w| w.kind != WindowType::Matte))
}
// ------------------------------------------------------------------ what is being found
#[derive(Default)]
struct Work {
    said: Arc<Mutex<Vec<(Here, Result<Value, String>)>>>,
    /// What is looked for now.
    task: Option<Task>,
    /// What was found so far: counted anew then.
    done: u64,
}
fn work_id() -> Id {
    Id::new("photo.parts.work")
}
/// Makes a part in the background; it is chosen when it is there.
pub fn start(ui: &mut Ui, s: &mut Session, label: &str, args: Value) {
    let (app, here, waker) = (s.app.clone(), s.app.here(), ui.waker());
    let said = ui.state::<Work>(work_id()).said.clone();
    let mut args = args;
    args["label"] = json!(label);
    let task = s.tasks.spawn(&trf("part.finding", &[("name", label)]), "matte", waker, move |t| {
        let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
        let r = app.for_project(&here, || app.call(&c, "photo", args)).map(|o| o.json).map_err(|e| format!("{e:#}"));
        let failed = r.as_ref().err().cloned();
        said.lock().push((here, r));
        match failed.filter(|_| !t.cancelled()) {
            Some(e) => Err(pn_base::anyhow!("{e}")),
            None => Ok(()),
        }
    });
    ui.state::<Work>(work_id()).task = Some(task);
}
fn take_results(ui: &mut Ui, s: &mut Session) {
    let said = ui.state::<Work>(work_id()).said.clone();
    let done: Vec<_> = std::mem::take(&mut *said.lock());
    ui.state::<Work>(work_id()).done += done.len() as u64;
    for (here, r) in done {
        match r {
            Ok(v) if here.is(&s.app.engine.doc) => {
                // (of several photos: where there was nothing)
                if let Some(n) = v["found_nothing_in"].as_array().map(Vec::len) {
                    ui.toast(Toast::new(ToastKind::Info, trf("part.nothing_in", &[("n", &n.to_string())])))
                }
                crate::photo_repair::made(ui, s, &v);
                chosen(ui, s, &v)
            }
            Ok(_) => {}
            Err(e) => s.toast(ui, Toast::new(ToastKind::Info, crate::said::why(&e))),
        }
    }
}
/// The mask of an answer becomes what is changed.
pub fn chosen(ui: &mut Ui, s: &mut Session, v: &Value) {
    let Some((k, n)) = v["mask"].as_str().and_then(|m| m.strip_prefix("node:")?.split_once('/')).and_then(|(k, n)| Some((k.parse().ok()?, n.parse().ok()?))) else { return };
    let w = v["masks"][0]["window"].as_str().and_then(|w| w.strip_prefix("window:")?.parse().ok());
    s.set_sub(w.map_or(Obj::Node(k, n), |w| Obj::Window(k, n, w)));
    photo_brush::flash(ui);
    ui.relayout();
}
/// Arguments for a part of what is lit: a new mask in every chosen photo, or one more part of `mask` (and of the same one in the others).
fn args(s: &Session, c: &Clip, alone: bool, mask: Option<(String, &str)>, what: &str) -> Value {
    let mut a = json!({"op": "mask", "ids": crate::photo_desk::ids(s, c), "part": what, "alone": alone});
    if let Some((m, join)) = mask {
        let also: Vec<String> = s.target_node().map_or(vec![], |(k, n)| changed(s, k, n)).iter().map(|o| s.addr(o)).filter(|x| *x != m).collect();
        a["mask"] = json!(m);
        a["join"] = json!(join);
        // (a stroke is of the photo that it is painted over)
        if !also.is_empty() && what != "brush" {
            a["also"] = json!(also)
        }
    }
    a
}
/// People of masks of the chosen photos are compared once, in the background: only then is it known which of them change together.
fn meet(ui: &mut Ui, s: &Session, owner: Num, node: Num) {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            BUSY.store(false, std::sync::atomic::Ordering::Relaxed)
        }
    }
    let chosen = s.target_clips();
    if chosen.len() < 2 || BUSY.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let alone = by_itself(s, owner) || crate::photo_desk::alone(s);
    let mut there: Vec<Num> = chosen.iter().flat_map(|c| [s.set_node(c).filter(|_| !alone).map_or(c.id, |g| g.0), c.id]).filter(|k| *k != owner).collect();
    there.dedup();
    let who = parts::strangers(&s.f.p, owner, node, &there);
    if who.is_empty() {
        return;
    }
    BUSY.store(true, std::sync::atomic::Ordering::Relaxed);
    let (p, waker) = (s.f.p.clone(), ui.waker());
    pn_base::sys::spawn("pounce.people", pn_base::sys::Qos::Utility, move || {
        let busy = Done;
        who.into_iter().for_each(|(a, b)| drop(parts::meet_two(&p, a, b)));
        drop(busy);
        waker.wake()
    });
}
/// What was found of a set, by its masks, with what it was counted for.
#[derive(Default)]
struct Counts {
    of: std::collections::HashMap<(Num, Num), (u64, Counted)>,
}
type Found = Option<Vec<(Num, bool)>>;
type Counted = Arc<Mutex<Option<Found>>>;
/// In which photos of its set each mask was found, counted once in the background.
fn counted(ui: &mut Ui, s: &Session, list: &[Chip]) -> Vec<Found> {
    let done = ui.state::<Work>(work_id()).done;
    list.iter()
        .map(|x| {
            let n = s.node(x.owner, x.node).filter(|n| x.set && n.windows.iter().any(|w| w.outline.is_some()))?;
            let photos = s.seq().map_or(0, |q| q.video.iter().flat_map(|t| &t.clips).filter(|c| c.group == x.owner).fold(0, |a: u64, c| a.wrapping_mul(31).wrapping_add(c.id)));
            let key = n.windows.iter().fold(done ^ photos, |k, w| k.wrapping_mul(31).wrapping_add(w.id));
            let counts = ui.state::<Counts>(Id::new("photo.parts.counts"));
            if let Some((_, c)) = counts.of.get(&(x.owner, x.node)).filter(|c| c.0 == key) {
                return c.lock().clone().flatten();
            }
            let c: Counted = Arc::default();
            counts.of.insert((x.owner, x.node), (key, c.clone()));
            let (p, waker, owner, node) = (s.f.p.clone(), ui.waker(), x.owner, x.node);
            pn_base::sys::spawn("pounce.parts", pn_base::sys::Qos::Utility, move || {
                *c.lock() = Some(parts::found_in(&p, owner, node));
                waker.wake()
            });
            None
        })
        .collect()
}
/// The menu of everything that a part can be.
fn menu(join: Option<&str>) -> Menu {
    let one = |m: Menu, k: &&str| m.item(k, name_of(k));
    let faces = FACE.iter().fold(Menu::new().item("people", name_of("everybody")).item("person", name_of("person")).sep(), one);
    let m = Menu::new().section(tr("part.found").text);
    let m = FOUND.iter().fold(m, |m, k| if *k == "people" { m.sub(name_of("people"), faces.clone()) } else { one(m, k) });
    let m = ["brush", "linear", "radial"].iter().fold(m.section(tr("part.drawn").text), one);
    // (a range is the key of the node)
    if join == Some("add") { m } else { ["color", "light"].iter().fold(m.section(tr("part.by_value").text), one) }
}
/// What was chosen of the menu: found at once, or drawn, painted or pressed in the photo.
fn begin(ui: &mut Ui, s: &mut Session, c: &Clip, alone: bool, mask: Option<(String, &'static str)>, what: &str) {
    let tool = match what {
        "brush" => Some(Tool::Paint),
        "linear" => Some(Tool::Linear),
        "radial" => Some(Tool::Radial),
        "color" => Some(Tool::Colour),
        "person" => Some(Tool::Person),
        _ => None,
    };
    let a = args(s, c, alone, mask, what);
    match tool {
        Some(t) => photo_brush::arm(ui, s, t, a),
        None => start(ui, s, name_of(what), a),
    }
}
/// Takes its rows off the top of `r`.
pub fn ui(ui: &mut Ui, s: &mut Session, c: &Clip, whole: &mut Rect) {
    take_results(ui, s);
    let mut r = whole.inset2(dim::PAD, 0.0);
    r.cut_t(4.0);
    let r = &mut r;
    ui.scope("parts", |ui| {
        who(ui, s, c, r.cut_t(dim::CTL));
        r.cut_t(6.0);
        chips(ui, s, c, r.cut_t(dim::CTL_S));
        r.cut_t(6.0);
        let Some((owner, node)) = s.target_node() else { return };
        let Some(n) = s.node(owner, node).filter(|n| parts::is_mask(n)).cloned() else { return };
        meet(ui, s, owner, node);
        let grid = crate::photo_desk::columns(ui);
        ui.rows_in(grid, |ui| rows(ui, s, c, owner, &n, r));
        r.cut_t(4.0);
    });
    whole.cut_t(r.y - whole.y);
}
/// The set, or this photo: the one choice decides for every control below it.
fn who(ui: &mut Ui, s: &mut Session, c: &Clip, r: Rect) {
    // (of several it is what any of them belongs to)
    let chosen = s.target_clips();
    let c = if s.set_node(c).is_some() { c } else { chosen.iter().find(|x| s.set_node(x).is_some()).map_or(c, |x| &**x) };
    let set = s.set_node(c).map(|n| n.0);
    let (all, alone) = (sets(s), these(s));
    let alone = Choice::new("alone", &alone);
    let Some(group) = set else {
        Segmented::new(cap("part.who"), &[alone]).at(r).show(ui, &mut 0);
        return;
    };
    let choices = [Choice::new("set", &all), alone];
    // (a photo that differs from its set says so at the left of "This photo")
    let dot = rect(r.x + r.w * 0.5 + 6.0, r.y, 16.0, r.h);
    let mut at = crate::photo_desk::alone(s) as usize;
    let before = at;
    Segmented::new(cap("part.who"), &choices).at(r).show(ui, &mut at);
    crate::photo_versions::dot(ui, s, c, dot);
    if at == before {
        return;
    }
    let owner = if at == 0 { group } else { c.id };
    // (it stays so until somebody goes to a photo of another group)
    s.apart = if at == 0 { vec![] } else { chosen.iter().map(|c| c.group).filter(|g| *g != 0).collect() };
    // a found part of the set goes on as one of this photo alone
    let lit = s.target_node().and_then(|(k, n)| s.node(k, n)).filter(|n| at == 1 && parts::is_mask(n)).and_then(|n| n.windows.first()).map(parts::kind);
    if let Some(what) = lit.filter(|w| FOUND.contains(w) || FACE.contains(w)) {
        let a = args(s, c, true, None, what);
        return start(ui, s, name_of(what), a);
    }
    s.set_sub(Obj::Node(owner, whole(s, c, owner)));
    ui.relayout();
}
/// What a mask of the photo that is looked at is called where they all stand.
pub(crate) fn chip_name(s: &Session, owner: Num, node: Num) -> Option<String> {
    chips_of(s, &*s.target_clip()?).into_iter().find(|x| (x.owner, x.node) == (owner, node)).map(|x| x.name)
}
fn chips(ui: &mut Ui, s: &mut Session, c: &Clip, mut r: Rect) {
    let Some((owner, at)) = s.target_node() else { return };
    let list = chips_of(s, c);
    let found = counted(ui, s, &list);
    let alone = owner == c.id;
    // always at the end, always seen
    let new = tr("part.new").text;
    let b = r.cut_r(ui.draw.text.width(new, T11.weight(500)).ceil() + 36.0);
    r.cut_r(4.0);
    let o = Button::new(cap("part.new")).icon("plus").small().at(b).show(ui);
    // (the chosen mask without what it changes: R is the crop tool)
    let mask = list.iter().find(|x| (x.owner, x.node) == (owner, at));
    let more = || if mask.is_some() { menu(None).sep().item("reset", tr("part.reset").text).icon("reset") } else { menu(None) };
    match (ui.menu_button(&o, more), mask) {
        (Some(k), Some(x)) if k == "reset" => {
            let ops: Vec<Value> = changed(s, owner, at).iter().map(|o| json!({"tool": "grade", "args": {"op": "reset", "node": s.addr(o)}})).collect();
            s.run(ui, "batch", json!({"ops": ops, "label": format!("{} · {}", tr("part.reset").text, x.name)}));
        }
        (Some(k), _) => begin(ui, s, c, alone, None, &k),
        _ => {}
    }
    let width = |ui: &mut Ui, t: &str| ui.draw.text.width(t, T11).ceil() + 18.0;
    let all = tr("part.whole").text;
    let w = width(ui, all);
    let mut pick = None;
    let lit = !list.iter().any(|x| (x.owner, x.node) == (owner, at));
    if Button::new(cap("part.whole")).small().on(lit).at(r.cut_l(w)).show(ui).clicked {
        pick = if let Obj::Node(k, n) = all_of(s, c) { Some((k, n)) } else { None }
    }
    let mut rest: Vec<&Chip> = vec![];
    // of a set it is said in how many of its photos it was found
    let texts: Vec<String> = list.iter().zip(&found).map(|(x, f)| f.as_ref().map_or(x.name.clone(), |v| format!("{}  {}/{}", x.name, v.iter().filter(|y| y.1).count(), v.len()))).collect();
    let wide: Vec<f32> = texts.iter().map(|t| width(ui, t)).collect();
    // (nothing is put away where there is room for all of them)
    let lines = list.windows(2).filter(|x| x[0].set && !x[1].set).count() as f32 * 7.0;
    let all_fit = wide.iter().map(|w| w + 4.0).sum::<f32>() + lines <= r.w;
    for (i, x) in list.iter().enumerate() {
        // of the set first, then, after a line, those of this photo
        let line = !x.set && i > 0 && list[i - 1].set;
        // (room for what hides the rest, and for the one that is lit, which is always seen)
        let lit = list.iter().position(|x| (x.owner, x.node) == (owner, at));
        let more = if i + 1 < list.len() { 40.0 } else { 0.0 } + lit.filter(|l| *l > i).map_or(0.0, |l| wide[l] + 4.0);
        if !all_fit && ((!rest.is_empty() && lit != Some(i)) || r.w < wide[i] + 4.0 + more + if line { 7.0 } else { 0.0 }) {
            rest.push(x);
            continue;
        }
        r.cut_l(4.0);
        if line {
            let l = r.cut_l(7.0);
            ui.draw.rect(rect(l.x + 2.0, l.y + 4.0, 1.0, l.h - 8.0), ui.theme.line_soft);
        }
        let b = r.cut_l(wide[i]);
        let key = format!("part.{}", x.node);
        let lit = (owner, at) == (x.owner, x.node);
        let o = Button::new(Caption::keyed(&key, &texts[i])).small().on(lit).at(b).show(ui);
        // a press on the lit one names the photos that have none of it
        let without: Vec<Num> = found[i].iter().flatten().filter(|y| !y.1).map(|y| y.0).collect();
        if lit && !without.is_empty() {
            let name = |id: Num| s.clip_ref(id).and_then(|c| s.f.p.media.get(&c.media)).map_or(String::new(), |m| m.name.clone());
            let items = without.iter().fold(Menu::new().section(tr("part.not_in").text), |m, id| m.item(&id.to_string(), name(*id)));
            if let Some(id) = ui.menu_button(&o, move || items).and_then(|k| k.parse().ok()) {
                s.click(Obj::Clip(id), None);
                ui.relayout();
            }
            continue;
        }
        if !x.on {
            ui.draw.line(vec2(b.x + 6.0, b.cy()), vec2(b.r() - 6.0, b.cy()), 1.0, ui.theme.text_3);
        }
        if o.hovered {
            photo_brush::show(ui, x.owner, x.node)
        }
        if o.clicked {
            pick = Some((x.owner, x.node))
        }
    }
    if !rest.is_empty() {
        r.cut_l(4.0);
        let t = format!("⋯ {}", rest.len());
        let in_it = rest.iter().any(|x| (owner, at) == (x.owner, x.node));
        let o = Button::new(Caption::keyed("part.more", &t)).small().on(in_it).at(r.cut_l(36.0)).show(ui);
        let items = rest.iter().fold(Menu::new(), |m, x| m.item(&format!("{}/{}", x.owner, x.node), x.name.clone()));
        if let Some(k) = ui.menu_button(&o, move || items) {
            pick = k.split_once('/').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        }
    }
    if let Some((k, n)) = pick {
        s.set_sub(Obj::Node(k, n));
        ui.relayout();
    }
}
/// The sign of a piece of a mask.
fn sign(op: MaskOp, first: bool) -> &'static str {
    match op {
        MaskOp::Add => if first { "" } else { "+ " },
        MaskOp::Subtract => "− ",
        MaskOp::Intersect => "∩ ",
    }
}
/// What a mask is made of and how much of it there is. Takes its rows off the top of `r`; its sliders stand on the edges of all rows of the column.
fn rows(ui: &mut Ui, s: &mut Session, c: &Clip, owner: Num, n: &Node, r: &mut Rect) {
    let mask = s.addr(&Obj::Node(owner, n.id));
    let alone = owner == c.id;
    let subject = s.window_subjects(owner, n.id);
    let piece = subject.iter().find_map(|o| if let Obj::Window(_, _, w) = o { n.windows.iter().find(|x| x.id == *w) } else { None }).or(n.windows.last());
    // ------------------------------------------------ what is done to it, and more of it
    let mut top = r.cut_t(22.0);
    r.cut_t(2.0);
    let mut joins = top.cut_r(3.0 * 25.0);
    for (join, text, tip) in [("add", "+", "part.add"), ("subtract", "−", "part.subtract"), ("intersect", "∩", "part.intersect")] {
        let o = Button::new(Caption::keyed(join, text)).small().tip(tr(tip).text).at(joins.cut_l(25.0).inset2(1.0, 0.0)).show(ui);
        if o.hovered && join == "add" {
            ui.set_hint(tr("part.only_narrows").text)
        }
        if let Some(k) = ui.menu_button(&o, move || menu(Some(join))) {
            begin(ui, s, c, alone, Some((mask.clone(), join)), &k)
        }
    }
    let mut place = |ui: &mut Ui, key: &'static str| {
        let b = top.cut_l(if key == "part.to_edges" { 24.0 } else { ui.draw.text.width(tr(key).text, T11.weight(500)).ceil() + 16.0 });
        top.cut_l(2.0);
        b
    };
    if let Some(w) = piece {
        if w.kind == WindowType::Matte {
            for (id, key, aim) in [("window.paint", "part.paint", crate::desk::pick::Aim::Paint), ("window.erase", "part.erase", crate::desk::pick::Aim::Erase)] {
                let why = ui.cmds.reason(id).map(str::to_string);
                let b = place(ui, key);
                if Button::new(cap(key)).small().on(s.pick.aim == Some(aim)).unavailable(why.as_deref()).at(b).show(ui).clicked {
                    s.set_sub(Obj::Window(owner, n.id, w.id));
                    s.pick.toggle(aim);
                    photo_brush::soon(s);
                }
            }
            let on = photo_brush::to_edges(ui);
            let b = place(ui, "part.to_edges");
            if Button::new(Caption::keyed("part.to_edges", "")).icon("snap").small().on(on).tip(tr("part.to_edges").text).at(b).show(ui).clicked {
                photo_brush::set_to_edges(ui, !on)
            }
        }
        let b = place(ui, "part.invert");
        if Button::new(cap("part.invert")).small().on(w.invert).at(b).show(ui).clicked {
            let all = pieces(s, owner, n.id, w.id);
            s.run(ui, "param_set", json!({"targets": all, "values": {"invert": !w.invert}, "label": tr("part.invert").text}));
        }
    }
    // ------------------------------------------------ its pieces, where there are several (the chip says the only one)
    if n.windows.len() + parts::ranged(n) as usize > 1 {
        let mut line = r.cut_t(22.0);
        r.cut_t(2.0);
        for (i, w) in n.windows.iter().enumerate() {
            let t = format!("{}{}", sign(w.op, i == 0), name_of(parts::kind(w)));
            let wide = ui.draw.text.width(&t, T11).ceil() + 16.0;
            if line.w < wide {
                break;
            }
            let o = Obj::Window(owner, n.id, w.id);
            let on = piece.is_some_and(|p| p.id == w.id);
            if Button::new(Caption::keyed(&format!("piece.{}", w.id), &t)).small().ghost().on(on).at(line.cut_l(wide)).show(ui).clicked {
                s.set_sub(o);
                ui.relayout();
            }
            line.cut_l(2.0);
        }
        if parts::ranged(n) {
            let out = n.params.b(pn_model::schemas::node(), pn_model::schemas::np::QUAL_INVERT, pn_base::Time::ZERO);
            let t = format!("{}{}", sign(if out { MaskOp::Subtract } else { MaskOp::Intersect }, n.windows.is_empty() && !out), name_of(parts::range_kind(n)));
            ui.draw.text_in(line.inset2(8.0, 0.0), &t, T11, ui.theme.text_2, Align::Left);
        }
    }
    // ------------------------------------------------ how much of it, and its edge
    let row = |ui: &mut Ui, r: &mut Rect, d: &ParamDesc, has: &Has, addr: &str| {
        let b = r.cut_t(dim::ROW).inset2(-dim::PAD, 0.0);
        ui.param_at(b, &ParamDesc { animatable: false, ..*d }, &has.val().addr(addr), ParamLook::Row)
    };
    let key = tr("part.amount").text;
    let nodes = changed(s, owner, n.id);
    let of: Vec<&Node> = nodes.iter().filter_map(|o| if let Obj::Node(k, n) = o { s.node(*k, *n) } else { None }).collect();
    let has = Has::of(of.iter().map(|n| n.params.f(pn_model::schemas::node(), pn_model::schemas::np::MIX, pn_base::Time::ZERO) * 100.0));
    let pieces = piece.map(|w| (pieces(s, owner, n.id, w.id), w));
    // how far its edge goes, and that of the same piece in the others
    let sc = pn_model::schemas::window();
    let matte = piece.is_some_and(|w| w.kind == WindowType::Matte);
    let (id, lo, hi) = if matte { ("matte_grow", -20.0, 20.0) } else { ("softness", 0.0, 100.0) };
    let edge = |w: &pn_model::Window| sc.find(id).map_or(0.0, |i| w.params.get(sc, i, pn_base::Time::ZERO)[0]) * if matte { 1.0 } else { 100.0 };
    let edges = pieces.as_ref().map_or(Has::default(), |(all, w)| {
        let others = of.iter().flat_map(|n| &n.windows).filter(|x| x.id != w.id && all.contains(&format!("window:{}", x.id)));
        Has::of(std::iter::once(*w).chain(others).map(edge))
    });
    let d = ParamDesc::float("amount", key).range(0.0, 200.0).def(100.0).unit("%").decimals(0);
    let all: Vec<String> = nodes.iter().map(|o| s.addr(o)).collect();
    for a in row(ui, r, &d, &has, &format!("{mask}.mix")) {
        let Some((v, phase)) = said(ui, "part.amount", a, &has, json!(100.0), 1.0) else { continue };
        photo_brush::show(ui, owner, n.id);
        put(ui, s, phase, key, &all, json!({"mix": share(&v, 2.0)}));
    }
    let Some((all, w)) = pieces else { return };
    let key = tr("part.edge").text;
    let d = ParamDesc::float("edge", key).range(lo, hi).def(0.0).decimals(0);
    for a in row(ui, r, &d, &edges, &format!("window:{}.{id}", w.id)) {
        let Some((v, phase)) = said(ui, "part.edge", a, &edges, json!(0.0), 1.0) else { continue };
        photo_brush::show(ui, owner, n.id);
        let k = share(&v, 1.0);
        // (both halves of a gradient, the inner sides of an ellipse)
        let sides = |on: [bool; 4]| match k.get("add").and_then(Value::as_f64) {
            Some(x) => json!({"add": on.map(|on| if on { x } else { 0.0 })}),
            None => json!(on.map(|on| if on { k.clone() } else { json!(0) })),
        };
        let gradient = w.kind == WindowType::Gradient;
        put(ui, s, phase, key, &all, if matte { json!({"matte_grow": v}) } else { json!({"softness": sides([true, gradient, true, gradient])}) });
    }
}
/// Hundredths of what a slider says, also where it says how much more.
fn share(v: &Value, most: f64) -> Value {
    match v.get("add").and_then(Value::as_f64) {
        Some(x) => json!({"add": x / 100.0}),
        None => json!((v.as_f64().unwrap_or(0.0) / 100.0).clamp(0.0, most)),
    }
}
/// What a slider says: the value and where its drag is.
pub fn value(a: ParamAct, def: f32) -> Option<(f32, EditPhase)> {
    match a {
        ParamAct::Set { v, phase, .. } => Some((v[0], phase)),
        ParamAct::Exact(x) => Some((x as f32, EditPhase::Once)),
        ParamAct::Reset => Some((def, EditPhase::Once)),
        _ => None,
    }
}
fn put(ui: &mut Ui, s: &mut Session, phase: EditPhase, name: &str, targets: &[String], values: Value) {
    if let Err(e) = s.drag(phase, name, "param_set", json!({"targets": targets, "values": values})) {
        ui.set_hint(&e)
    }
}
