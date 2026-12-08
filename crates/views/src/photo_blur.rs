//! Lens blur of a photo or of its set: how much, what is sharp, and the form of the aperture. How near things are is found in each photo when it is looked at.
use crate::desk::pick::Aim;
use crate::photo_desk::{all, alone, choice, has, number, set, try_out};
use crate::session::Session;
use pn_commands::tools::photo_blur::{BLADES, Blur, of};
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("photo.lens_blur", "Lens blur", "镜头虚化"),
    ("photo.lens_blur_focus", "Focus", "焦点"),
    ("photo.lens_blur_subject", "Subject", "主体"),
    ("photo.lens_blur_place", "In the photo", "照片中的位置"),
    ("photo.lens_blur_press", "Press what is to be sharp · Esc ends", "点按要清晰的地方 · Esc 结束"),
    ("photo.lens_blur_blades", "Aperture", "光圈形状"),
    ("photo.lens_blur_round", "Round", "圆形"),
    ("photo.lens_blur_n", "{n} blades", "{n} 片"),
    ("photo.lens_blur_finds", "Finding what is near and far", "正在查找远近"),
];
fn now(s: &Session, c: &pn_model::Clip) -> Blur {
    match set(s, c).and_then(|g| s.f.p.groups.iter().find(|x| x.id == g)) {
        Some(g) => of(&g.fx),
        None => of(&c.fx),
    }
}
/// There is some.
pub fn changed(s: &Session, c: &pn_model::Clip) -> bool {
    now(s, c).amount > 0.0
}
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip) {
    let b = now(s, c);
    let a = alone(s);
    number(ui, s, c, &ParamDesc::float("lens_blur", tr("photo.lens_blur").text).range(0.0, 100.0).decimals(0), has(s, c, |x| now(s, x).amount), a, "");
    if b.amount <= 0.0 {
        s.pick.no(Aim::Focus);
        return;
    }
    find(ui, s, c);
    let name = tr("photo.lens_blur_focus").text;
    let items = [Choice::new("auto", tr("photo.lens_blur_subject").text), Choice::new("place", tr("photo.lens_blur_place").text)];
    let mixed = |of: &dyn Fn(&Blur) -> i32| all(s, c).iter().any(|x| of(&now(s, x)) != of(&b));
    let (places, forms) = (mixed(&|b| b.at.is_some() as i32), mixed(&|b| b.blades));
    match choice(ui, "lens_blur_focus", name, &items, b.at.is_some() as usize, places) {
        Some((0, phase)) => try_out(ui, s, c, name, items[0].text, phase, Some(json!({"lens_blur_focus": "auto"}))),
        // (where it is says a press on the photo)
        Some((_, phase)) => {
            if phase.finishes() && phase != EditPhase::Cancel {
                s.pick.aim = Some(Aim::Focus)
            }
            try_out(ui, s, c, name, items[1].text, phase, None)
        }
        None => (),
    }
    if let Some(p) = s.pick.take(&[Aim::Focus]) && let (Some(q), Some(m)) = (s.seq().cloned(), s.f.p.media.get(&c.media).cloned()) {
        let [x, y, w, h] = pn_commands::tools::photo_part(&q, c, &m);
        let at = [(p.at.x - x) / w, (p.at.y - y) / h].map(|v| (v.clamp(0.0, 1.0) * 1e4).round() / 1e4);
        crate::photo_desk::act(ui, s, c, json!({"lens_blur_focus": at}), name)
    }
    let names: Vec<String> = BLADES.iter().map(|n| if *n == 0 { tr("photo.lens_blur_round").text.into() } else { trf("photo.lens_blur_n", &[("n", &n.to_string())]) }).collect();
    let keys = BLADES.map(|n| n.to_string());
    let items: Vec<Choice> = keys.iter().zip(&names).map(|(k, n)| Choice::new(k, n)).collect();
    let name = tr("photo.lens_blur_blades").text;
    if let Some((i, phase)) = choice(ui, "lens_blur_blades", name, &items, BLADES.iter().position(|n| *n == b.blades).unwrap_or(0), forms) {
        let i = i.min(BLADES.len() - 1);
        try_out(ui, s, c, name, items[i].text, phase, Some(json!({"lens_blur_blades": BLADES[i]})))
    }
}
/// What is near and far in the photo that is looked at, where nobody found it yet.
fn find(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip) {
    let Some(m) = s.f.p.media.get(&c.media).cloned() else { return };
    let id = Id::new("photo.blur.found");
    // (asked once for each photo and what it goes by: what cannot be found is not looked for again and again)
    let by = now(s, c).at.is_some();
    let key = (m.id, m.pictured(), by);
    if ui.state::<Vec<(pn_base::Id, u64, bool)>>(id).contains(&key) {
        return;
    }
    let missing = pn_render::mattes::wanted(&s.f.p, c).iter().any(|o| !pn_render::mattes::place(o, &m, c.stream).is_file());
    ui.state::<Vec<(pn_base::Id, u64, bool)>>(id).push(key);
    if missing {
        let a = json!({"op": "make", "clip": format!("clip:{}", c.id)});
        crate::verbs::grade::background(s, ui, tr("photo.lens_blur_finds").text, "matte", "mask", a, |_| None)
    }
}
