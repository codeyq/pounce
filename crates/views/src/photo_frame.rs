//! How a photo lies in its frame: crop, straightening, perspective; and what its lens did. The first three are of one photo, whoever is lit.
use crate::desk::cap;
use crate::photo_desk::{act, choice, effect, head, head_own, number, try_out};
use crate::session::Session;
use pn_model::schemas::{self, cv};
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("photo.crop", "Crop", "裁切"),
    ("photo.straighten", "Straighten", "拉直"),
    ("photo.original", "Original", "原图"),
    ("photo.perspective", "Perspective", "透视"),
    ("photo.upright", "Upright", "校正"),
    ("photo.upright.auto", "Auto", "自动"),
    ("photo.upright.vertical", "Vertical", "竖直"),
    ("photo.upright.horizontal", "Horizontal", "水平"),
    ("photo.upright.full", "Full", "完整"),
    ("photo.upright.off", "Off", "关"),
    ("photo.vertical", "Vertical", "竖直"),
    ("photo.horizontal", "Horizontal", "水平"),
    ("photo.lens", "Lens", "镜头"),
    ("photo.on", "On", "开"),
    ("photo.off", "Off", "关"),
    ("photo.raw_lens", "Profile", "镜头配置"),
    ("photo.distortion", "Distortion", "畸变"),
    ("photo.purple_fringe", "Purple fringes", "紫边"),
    ("photo.green_fringe", "Green fringes", "绿边"),
    ("photo.aberration_red", "Red, cyan edges", "红青边"),
    ("photo.aberration_blue", "Blue, yellow edges", "蓝黄边"),
];
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, r: Rect) {
    ScrollArea::vertical("photo").gap(0.0).show(ui, r, |ui| {
        let v = |k: usize| c.video.f(schemas::clip_video(), k, c.key_origin);
        // (a photo that is turned keeps its crop inside)
        let own = |ui: &mut Ui, s: &mut Session, k: &str, name: &'static str, most: f32, unit: &str, now: f32, param: &str| {
            let d = ParamDesc::float(k, tr(name).text).range(-most, most).def(0.0).unit(unit).decimals(if most == 100.0 { 0 } else { 1 });
            number(ui, s, c, &d, now, true, &format!("clip:{}.{param}", c.id))
        };
        if head_own(ui, s, "photo.crop", c, &crate::photo_crop::addr(c)) {
            own(ui, s, "straighten", "photo.straighten", 15.0, "°", v(cv::ROTATION), "rotation");
            crop(ui, s, c);
            crate::photo_crop::quarters(ui, s, c)
        }
        if head_own(ui, s, "photo.perspective", c, "") {
            const WAYS: [&str; 5] = ["photo.upright.off", "photo.upright.auto", "photo.upright.vertical", "photo.upright.horizontal", "photo.upright.full"];
            let items: Vec<Choice> = WAYS.iter().map(|w| Choice::new(&w["photo.upright.".len()..], tr(w).text)).collect();
            ui.space(4.0);
            let r = ui.alloc_fill(dim::CTL_S).inset2(dim::PAD, 0.0);
            // a press finds the lines again: what stays is what the two sliders say
            let mut at = if v(cv::PITCH) == 0.0 && v(cv::YAW) == 0.0 { 0 } else { items.len() };
            let was = at;
            Segmented::new(cap("photo.upright"), &items).at(r).show(ui, &mut at);
            if at != was && at < items.len() {
                act(ui, s, c, serde_json::json!({"upright": items[at].key}), tr("photo.upright").text)
            }
            own(ui, s, "vertical", "photo.vertical", 30.0, "°", v(cv::PITCH), "pitch");
            own(ui, s, "horizontal", "photo.horizontal", 30.0, "°", v(cv::YAW), "yaw")
        }
        if head(ui, "photo.lens") {
            if let Some(m) = s.f.p.media.get(&c.media).filter(|m| m.is_raw_photo() && m.info.meta.get("raw.lens").is_none_or(|l| l != "no")).cloned() {
                let items = [Choice::new("on", tr("photo.on").text), Choice::new("off", tr("photo.off").text)];
                let at = (m.decode.raw.lens == Some(false)) as usize;
                if let Some((i, phase)) = choice(ui, "raw_lens", tr("photo.raw_lens").text, &items, at) {
                    try_out(ui, s, c, phase, serde_json::json!({"raw_lens": if i == 0 { "auto" } else { "off" }}), tr("photo.raw_lens").text)
                }
            }
            own(ui, s, "distortion", "photo.distortion", 100.0, "", v(cv::DISTORT) * 100.0, "distort");
            // (what import found in a photo is where they begin)
            let found = pn_engine::photos::likeness(c) && crate::photo_desk::set(s, c).is_none();
            for k in ["aberration_red", "aberration_blue"] {
                let now = crate::photo_desk::now(s, c, k);
                let name = if k == "aberration_red" { "photo.aberration_red" } else { "photo.aberration_blue" };
                let d = ParamDesc::float(k, tr(name).text).range(-100.0, 100.0).def(if found { now } else { 0.0 }).decimals(0);
                number(ui, s, c, &d, now, crate::photo_desk::alone(s), "")
            }
            ["photo.purple_fringe", "photo.green_fringe"].iter().for_each(|k| effect(ui, s, c, k, 0.0))
        }
    });
}
/// Shapes of a crop: the largest of each in the middle of what is there.
fn crop(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip) {
    ui.space(4.0);
    let mut r = ui.alloc_fill(dim::CTL_S).inset2(dim::PAD, 0.0);
    let names = [("original", tr("photo.original").text), ("1:1", "1:1"), ("5:4", "5:4"), ("4:3", "4:3"), ("3:2", "3:2"), ("16:9", "16:9")];
    // (the word is longer than the numbers)
    let first = (ui.draw.text.width(names[0].1, T11.weight(500)).ceil() + 18.0).max(r.w / names.len() as f32).min(r.w * 0.4).floor();
    let w = ((r.w - first) / (names.len() - 1) as f32).floor();
    for (i, (shape, name)) in names.into_iter().enumerate() {
        let b = r.cut_l(if i == 0 { first } else { w }).inset2(1.0, 0.0);
        if Button::new(Caption::keyed(shape, name)).small().at(b).show(ui).clicked {
            let v = if shape == "original" { serde_json::json!({"crop": [0, 0, 1, 1]}) } else { serde_json::json!({"aspect": shape}) };
            act(ui, s, c, v, &format!("{} · {name}", tr("photo.crop").text))
        }
    }
    ui.space(6.0);
}
