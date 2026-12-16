//! Photos as a lesson: what `photo op=edit` sets and what `op=mask` draws, each at its control on the Photo page, one after the other, done on the copy with the call that the control makes.
//! What has no control there, and what Pounce finds in the picture, is not in here.
use super::changes::{Change, What};
use super::lesson::{self, Act, Hand, Maker, alike};
use super::plan::To;
use super::ways::does;
use crate::layout::PanelId;
use crate::objects::Obj;
use crate::params::Table;
use crate::session::Page;
use pn_base::Id;
use pn_commands::replay::Step;
use pn_model::schemas::{self, cv};
use pn_model::{Clip, ClipRef, Project};
use serde_json::{Value, json};

/// A value of `photo op=edit` at its control.
#[derive(Clone, Debug, PartialEq)]
pub struct Develop {
    /// Its name in `values`, and what it is set to.
    pub key: String,
    pub value: Value,
    /// Its number before and after; none: it is a button.
    pub runs: Option<(f32, f32)>,
}
/// Photos that are chosen one after the other.
const CLICKS: usize = 8;
/// Values of the photo, by the tab that they are in.
const COLOUR: [&str; 4] = ["temp", "tint", "color_boost", "saturation"];
/// How camera RAW is developed.
const RAW: [&str; 2] = ["raw_temperature", "raw_tint"];
const DETAIL: [&str; 8] = ["sharpening", "sharpening_radius", "sharpening_masking", "texture", "clarity", "dehaze", "vignette", "grain"];
const FRAME: [(&str, usize, f32); 5] = [("straighten", cv::ROTATION, 1.0), ("vertical", cv::PITCH, 1.0), ("horizontal", cv::YAW, 1.0), ("distortion", cv::DISTORT, 100.0), ("edge_distortion", cv::DISTORT_EDGE, 100.0)];
const FRINGE: [&str; 4] = ["purple_fringe", "green_fringe", "aberration_red", "aberration_blue"];
const SHAPES: [&str; 5] = ["1:1", "5:4", "4:3", "3:2", "16:9"];

impl Develop {
    /// The end of the path of what is pressed or dragged.
    pub fn at(&self) -> String {
        match self.key.as_str() {
            "aspect" => format!("photo/{}", self.value.as_str().unwrap_or("")),
            "crop" => "photo/original".into(),
            "flip_h" => "photo/crop.mirror".into(),
            "flip_v" => "photo/crop.flip".into(),
            "turn" => format!("photo/crop.turn_{}", if self.value["add"] == -90 { "left" } else { "right" }),
            "black_and_white" | "hdr" => format!("photo/{}/value", self.key),
            k => match pn_commands::tools::photo_values::place(k) {
                Some((param, n)) => format!("photo/{param}.{n}/slider"),
                None => format!("photo/{k}/slider"),
            },
        }
    }
    /// From where to where its slider goes.
    pub fn reach(&self) -> Option<(f32, f32)> {
        Some(match self.key.as_str() {
            _ if self.runs.is_none() || self.switch().is_some() => return None,
            "raw_temperature" => (2000.0, 12_000.0),
            "raw_tint" => (-50.0, 50.0),
            k if crate::photo_colour::swatch(k).is_some() => (-100.0, 100.0),
            k if DETAIL.contains(&k) || FRINGE.contains(&k) => pn_commands::tools::photo_effects::range(k),
            _ => return None,
        })
    }
    /// It is on or off.
    pub fn switch(&self) -> Option<bool> {
        self.runs.filter(|_| matches!(self.key.as_str(), "black_and_white" | "hdr")).map(|r| r.1 > 0.0)
    }
    pub fn unit(&self) -> &'static str {
        match self.key.as_str() {
            "straighten" | "vertical" | "horizontal" => " °",
            "raw_temperature" => " K",
            _ => "",
        }
    }
}
/// A parameter of the node of the photo. (Of a mask there are more: clarity, texture and others, which a photo has as effects.)
fn of_node(k: &str) -> bool {
    crate::photo_light::LIGHT.contains(&k) || COLOUR.contains(&k) || crate::photo_detail::NOISE.contains(&k)
}
fn tab(k: &str) -> Option<&'static str> {
    Some(match k {
        k if crate::photo_light::LIGHT.contains(&k) => "photo.light",
        k if COLOUR.contains(&k) || RAW.contains(&k) || crate::photo_colour::wheel(k).is_some() || k == "black_and_white" || crate::photo_colour::swatch(k).is_some() => "photo.colour",
        k if DETAIL.contains(&k) || crate::photo_detail::NOISE.contains(&k) => "photo.detail",
        k if FRAME.iter().any(|f| f.0 == k) || FRINGE.contains(&k) || matches!(k, "aspect" | "crop" | "flip_h" | "flip_v" | "turn") => "photo.frame",
        _ => return None,
    })
}
/// A value as its control sets it. None: no control does.
fn control(k: &str, v: &Value, (p, a): (&Project, &Clip), (q, b): (&Project, &Clip)) -> Option<Develop> {
    use pn_commands::tools::photo_effects::value;
    let of = |c: &Clip, k: usize| c.video.f(schemas::clip_video(), k, c.key_origin);
    let made = |value: Value, runs: Option<(f32, f32)>| Some(Develop { key: k.into(), value, runs });
    if let Some((_, n, by)) = FRAME.iter().find(|f| f.0 == k) {
        let (x, y) = (of(a, *n) * by, of(b, *n) * by);
        return made(json!(y), Some((x, y)));
    }
    // (its control has whole numbers)
    if let Some(n) = RAW.iter().position(|x| *x == k) {
        let of = |p: &Project| p.media.get(&a.media).filter(|m| m.is_raw_photo()).map(|m| pn_commands::tools::photo_white::now(m)[n] as f32);
        let (x, y) = (of(p)?.round(), of(q)?);
        return (y == y.round()).then(|| made(json!(y), Some((x, y)))).flatten();
    }
    if crate::photo_colour::swatch(k).is_some() {
        let whole = |p: &Project| lesson::grade_of(p, a.id).and_then(|g| g.nodes.iter().find(|n| !pn_commands::tools::photo_parts::is_mask(n)).and_then(|n| pn_commands::tools::photo_values::now(n, k))).unwrap_or(0.0) as f32;
        let (x, y) = (whole(p), whole(q));
        return made(json!(y), Some((x, y)));
    }
    match k {
        "aspect" => v.as_str().filter(|s| SHAPES.contains(s)).and_then(|_| made(v.clone(), None)),
        "crop" => (*v == json!([0, 0, 1, 1]) || *v == json!([0.0, 0.0, 1.0, 1.0])).then(|| made(json!([0, 0, 1, 1]), None)).flatten(),
        "flip_h" | "flip_v" => {
            let n = schemas::clip_video().find(k)?;
            ((of(a, n) > 0.5) != (of(b, n) > 0.5)).then(|| made(json!(of(b, n) > 0.5), None)).flatten()
        }
        "turn" => (v["add"] == 90 || v["add"] == -90).then(|| made(v.clone(), None)).flatten(),
        "black_and_white" => {
            let (x, y) = (value(&a.fx, k), value(&b.fx, k));
            (y == 0.0 || y == 100.0).then(|| made(json!(y), Some((x, y)))).flatten()
        }
        k if DETAIL.contains(&k) || FRINGE.contains(&k) => {
            let (x, y) = (value(&a.fx, k), value(&b.fx, k));
            made(json!(y), Some((x, y)))
        }
        _ => None,
    }
}
/// The photos that were changed. None: more than somebody clicks, or sets that are developed together.
fn changed(m: &Maker) -> Option<Vec<ClipRef>> {
    let (p, q) = (m.before.active()?, m.after.active()?);
    let v: Vec<ClipRef> = p.video.iter().flat_map(|t| &t.clips).filter(|c| q.clip(c.id).is_some_and(|x| x != *c) || m.before.media.get(&c.media) != m.after.media.get(&c.media)).cloned().collect();
    (!v.is_empty() && v.len() <= CLICKS && v.iter().all(|c| c.group == 0) && m.before.groups == m.after.groups).then_some(v)
}
pub(super) fn find(m: &mut Maker, step: &Step, hand: Hand) -> Option<()> {
    if step.tool != "photo" || step.pressed || !m.before.active()?.album || m.before.active_sequence != m.after.active_sequence {
        return None;
    }
    match step.op.as_str() {
        "edit" => edit(m, step, hand)?,
        "mask" => mask(m, step, hand)?,
        "tag" => stars(m, step, hand)?,
        "reset" => reset(m, hand)?,
        _ => return None,
    }
    alike(&m.stands(), m.after).then_some(())
}
fn choose(m: &mut Maker, v: &[ClipRef]) {
    let all: Vec<Obj> = v.iter().map(|c| Obj::Clip(c.id)).collect();
    m.page(Page::Photo);
    match &all[..] {
        [one] => m.choose(std::slice::from_ref(one)),
        l => m.choose_all(l),
    }
}
fn edit(m: &mut Maker, step: &Step, hand: Hand) -> Option<()> {
    let photos = changed(m)?;
    let q = m.after.active()?.clone();
    let mut keys: Vec<(&String, &Value)> = step.args["values"].as_object()?.iter().collect();
    choose(m, &photos);
    let lead = photos[0].clone();
    let b = q.clip(lead.id)?.clone();
    // (tab by tab, in the order in which they stand there; effects in the order in which they came)
    let effect = |k: &str| pn_commands::tools::photo_effects::ALL.iter().find(|e| e.0 == k).and_then(|e| b.fx.iter().position(|x| x.kind == e.1));
    let order = |k: &str| (effect(k), tab(k).and_then(|t| lesson::PHOTO_TABS.iter().position(|x| *x == t)), crate::photo_light::LIGHT.iter().position(|x| *x == k), DETAIL.iter().position(|x| *x == k), crate::photo_colour::swatch(k), matches!(k, "crop" | "aspect"));
    keys.sort_by_key(|x| order(x.0));
    for (k, v) in keys {
        m.photo_tab(Some(tab(k)?));
        m.now.panel = Some(PanelId::Inspector);
        // (camera RAW has another temperature than a node)
        let raw = photos.iter().any(|c| m.before.media.get(&c.media).is_some_and(|x| x.is_raw_photo()));
        if raw && matches!(k.as_str(), "temp" | "tint") {
            return None;
        }
        // (which of the wheels: the first is there)
        if let Some(w) = crate::photo_colour::wheel(k) {
            if m.now.wheel.is_empty() {
                m.now.wheel = "log_shadow"
            }
            if m.now.wheel != w {
                let path = crate::params::look::intern(&format!("photo.grading/{w}"));
                m.lead(Act::At(path), vec![To::Path(path.into())]);
                m.now.wheel = w
            }
        }
        if of_node(k) || crate::photo_colour::wheel(k).is_some() {
            set(m, hand, &photos, lead.id, k)?;
            continue;
        }
        let (before, after) = (m.before.clone(), m.after.clone());
        if k == "crop" && photos.len() == 1 && control(k, v, (&before, &lead), (&after, &b)).is_none() {
            crop(m, hand, lead.id)?;
            continue;
        }
        let d = control(k, v, (&before, &lead), (&after, &b))?;
        // (the colour whose values are there)
        if let Some(c) = crate::photo_colour::swatch(k).filter(|c| m.now.colour != *c) {
            let path = crate::params::look::intern(&format!("photo/{c}"));
            m.lead(Act::At(path), vec![To::Path(path.into())]);
            m.now.colour = c
        }
        // (of several photos it is the same in all of them)
        if photos.iter().any(|c| q.clip(c.id).and_then(|y| control(k, v, (&before, c), (&after, y))).is_none_or(|x| x.value != d.value)) {
            return None;
        }
        let to = vec![To::Path(d.at())];
        does(m, hand, Act::Develop(d), to).then_some(())?
    }
    Some(())
}
/// Its crop: the tool, and then each side that lies elsewhere.
fn crop(m: &mut Maker, hand: Hand, id: Id) -> Option<()> {
    use super::Side;
    let of = |p: &pn_model::Project| {
        let q = p.active()?;
        let c = q.clip(id)?;
        Some(pn_commands::tools::photo_room(q, c, p.media.get(&c.media)?).crop())
    };
    let (a, b) = (of(&m.stands())?, of(m.after)?);
    let ends = |r: [f64; 4]| [r[0], r[1], r[0] + r[2], r[1] + r[3]];
    let (mut now, to) = (ends(a), ends(b));
    m.lead(Act::At("photo.crop/crop.tool"), vec![To::Path("photo.crop/crop.tool".into())]);
    m.now.crop = true;
    m.now.panel = Some(PanelId::Viewer);
    // (those that make it larger first: no side passes another)
    let mut sides = vec![(Side::Left, 0), (Side::Top, 1), (Side::Right, 2), (Side::Low, 3)];
    sides.sort_by_key(|(s, k)| if matches!(s, Side::Left | Side::Top) { to[*k] > now[*k] } else { to[*k] < now[*k] });
    sides.retain(|x| (to[x.1] - now[x.1]).abs() > 1e-4);
    for (side, k) in sides {
        now[k] = to[k];
        let last = now == to;
        let r = if last { b } else { [now[0], now[1], now[2] - now[0], now[3] - now[1]] };
        does(m, hand, Act::Crop(side, r), vec![To::Path(format!("crop/{}", side.key()))]).then_some(())?
    }
    m.now.crop = false;
    Some(())
}
/// A value of the light or the colour, of the photo or of the mask that is chosen.
fn set(m: &mut Maker, hand: Hand, photos: &[ClipRef], lead: Id, k: &str) -> Option<()> {
    let after = m.after.clone();
    let q = after.active()?;
    let stands = m.stands();
    // the node of the photo that has it then
    let node = match m.now.select.iter().find_map(|o| if let Obj::Node(c, n) = o { (*c == lead).then_some(*n) } else { None }).filter(|n| lesson::grade_of(&stands, lead).is_some_and(|g| g.node(*n).is_some())) {
        Some(n) => n,
        None => lesson::grade_of(&after, lead)?.nodes.iter().find(|n| !pn_commands::tools::photo_parts::is_mask(n)).map(|n| n.id)?,
    };
    let c = Change { obj: Obj::Node(lead, node), table: Table::Main, what: What::Value(k.into()), sound: false };
    let had = m.now.select.clone();
    m.leads_to(&c);
    if photos.len() > 1 {
        m.now.select = had
    }
    let to = vec![To::Addr(c.addr(Some(q))), To::Path(format!("photo/{k}/slider"))];
    does(m, hand, Act::Set(c), to).then_some(())
}
/// Stars: at the tab Info.
fn stars(m: &mut Maker, step: &Step, hand: Hand) -> Option<()> {
    let a = step.args.as_object()?;
    let n = a.get("rating")?.as_u64().filter(|n| (1..=5).contains(n))?;
    if a.keys().any(|k| !["op", "ids", "rating", "label"].contains(&k.as_str())) {
        return None;
    }
    let q = m.before.active()?.clone();
    let ids: Vec<Id> = a["ids"].as_array()?.iter().map(|x| x.as_str()?.strip_prefix("clip:")?.parse().ok()).collect::<Option<_>>()?;
    let photos: Vec<ClipRef> = ids.iter().map(|i| q.clip(*i).cloned()).collect::<Option<_>>()?;
    if photos.is_empty() || photos.len() > CLICKS {
        return None;
    }
    choose(m, &photos);
    m.photo_tab(Some("photo.info"));
    m.now.panel = Some(PanelId::Inspector);
    let path = crate::params::look::intern(&format!("info/rating/{n}"));
    let call = Act::Call("photo", json!({"op": "tag", "ids": a["ids"], "rating": n}));
    let super::lesson::Tried::Came(then) = hand(&m.trial(call, m.stands())) else { return None };
    m.comes_to(Act::At(path), vec![To::Path(path.into())], then);
    Some(())
}
/// Back to what the camera made of it.
fn reset(m: &mut Maker, hand: Hand) -> Option<()> {
    let photos = changed(m)?;
    choose(m, &photos);
    m.now.panel = None;
    does(m, hand, Act::Press(Some("photo.camera")), vec![To::Command("photo.camera"), To::Addr(format!("clip:{}", photos[0].id))]).then_some(())
}
/// A mask that is drawn, or another piece of one: its kind in the menu, drawn in the photo, turned round, and then what it changes.
fn mask(m: &mut Maker, step: &Step, hand: Hand) -> Option<()> {
    let a = &step.args;
    let part = ["radial", "linear"].into_iter().find(|p| a["part"] == *p)?;
    let known = ["op", "ids", "part", "points", "values", "name", "label", "alone", "invert", "mask", "join"];
    if a.as_object()?.keys().any(|k| !known.contains(&k.as_str())) {
        return None;
    }
    let photos = changed(m)?;
    let [photo] = &photos[..] else { return None };
    let v = lesson::points(&a["points"]);
    let ([_, _], first) = (<[_; 2]>::try_from(v.clone()).ok()?, *v.first()?);
    // (to the mask that it is a piece of)
    let of = match (a["mask"].as_str(), a["join"].as_str()) {
        (None, None) => None,
        (Some(x), j) => match crate::objects::owner_of(x)? {
            Obj::Node(c, n) if c == photo.id => Some((n, ["add", "subtract", "intersect"].into_iter().find(|x| j.unwrap_or("add") == *x)?)),
            _ => return None,
        },
        _ => return None,
    };
    match of {
        // (one that was made a moment ago is lit)
        Some((n, _)) if m.now.page == Page::Photo && m.now.select == [Obj::Clip(photo.id), Obj::Node(photo.id, n)] => {}
        Some((n, _)) => {
            choose(m, &photos);
            m.choose(&[Obj::Clip(photo.id), Obj::Node(photo.id, n)])
        }
        None => choose(m, &photos),
    }
    let button = of.map_or("parts/part.new", |o| match o.1 {
        "add" => "parts/add",
        "subtract" => "parts/subtract",
        _ => "parts/intersect",
    });
    m.now.panel = None;
    m.lead(Act::Open(button), vec![To::Path(button.into())]);
    m.now.menu = Some(button);
    m.lead(Act::Item(part), vec![To::Item(part), To::Path(button.into())]);
    m.now.menu = None;
    m.now.panel = Some(PanelId::Viewer);
    let had: Vec<Id> = lesson::grade_of(&m.stands(), photo.id).map(|g| g.nodes.iter().map(|n| n.id).collect()).unwrap_or_default();
    // (what the tool calls when it is let go)
    let mut call = json!({"op": "mask", "part": part, "ids": [format!("clip:{}", photo.id)], "points": a["points"]});
    if let Some((_, join)) = of {
        (call["mask"], call["join"]) = (a["mask"].clone(), json!(join))
    }
    let super::lesson::Tried::Came(then) = hand(&m.trial(Act::Call("photo", call), m.stands())) else { return None };
    m.comes_to(Act::Draw(v), vec![To::Spot(first)], then.clone());
    let g = lesson::grade_of(&then, photo.id)?;
    let node = match of {
        Some((n, _)) => n,
        None => g.nodes.iter().find(|n| !had.contains(&n.id) && pn_commands::tools::photo_parts::is_mask(n))?.id,
    };
    m.now.select = vec![Obj::Clip(photo.id), Obj::Node(photo.id, node)];
    if a["invert"] == true {
        // (the button is for the piece that was made last)
        let w = g.nodes.iter().find(|x| x.id == node)?.windows.last()?.id;
        let c = Change { obj: Obj::Window(photo.id, node, w), table: Table::Own, what: What::Value(super::changes::INVERT.into()), sound: false };
        m.now.panel = Some(PanelId::Inspector);
        let to = m.inverter(&c.obj);
        does(m, hand, Act::Invert(c), to).then_some(())?
    }
    let mut keys: Vec<&String> = a["values"].as_object().map(|o| o.keys().collect()).unwrap_or_default();
    keys.sort_by_key(|k| tab(k).and_then(|t| lesson::PHOTO_TABS.iter().position(|x| *x == t)));
    for k in keys {
        let of_mask = of_node(k) || crate::photo_detail::PART.contains(&k.as_str()) || crate::photo_detail::PART_FX.contains(&k.as_str());
        m.photo_tab(Some(tab(k).or(of_mask.then_some("photo.detail")).filter(|_| of_mask)?));
        m.now.panel = Some(PanelId::Inspector);
        set(m, hand, &photos, photo.id, k)?
    }
    Some(())
}
