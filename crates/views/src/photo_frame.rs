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
    ("photo.compose", "Compose", "自动构图"),
    ("photo.compose_tip", "Places the crop where it lies best on what is in the photo: no face cut in two, the main one on a line of thirds or in the middle", "按画面内容放置裁切框：不切到人脸，主体放在三分线上或正中"),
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
    ("photo.edge_distortion", "Edge distortion", "边缘畸变"),
    ("photo.purple_fringe", "Purple fringes", "紫边"),
    ("photo.green_fringe", "Green fringes", "绿边"),
    ("photo.aberration_red", "Red, cyan", "红青边"),
    ("photo.aberration_blue", "Blue, yellow", "蓝黄边"),
];
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, r: Rect) {
    ScrollArea::vertical("photo").gap(0.0).show(ui, r, |ui| {
        let v = |k: usize| c.video.f(schemas::clip_video(), k, c.key_origin);
        let of = |s: &Session, k: usize, by: f32| crate::photo_desk::has(s, c, |x| x.video.f(schemas::clip_video(), k, x.key_origin) * by);
        // (a photo that is turned keeps its crop inside)
        let own = |ui: &mut Ui, s: &mut Session, k: &str, name: &'static str, most: f32, unit: &str, (at, by): (usize, f32), param: &str| {
            let d = ParamDesc::float(k, tr(name).text).range(-most, most).def(0.0).unit(unit).decimals(if most == 100.0 { 0 } else { 1 });
            let has = of(s, at, by);
            // (the photos of a set were taken with one lens)
            let alone = !matches!(k, "distortion" | "edge_distortion") || crate::photo_desk::alone(s);
            number(ui, s, c, &d, has, alone, &format!("clip:{}.{param}", c.id))
        };
        if crate::photo_crop::head(ui, s, c) {
            own(ui, s, "straighten", "photo.straighten", 15.0, "°", (cv::ROTATION, 1.0), "rotation");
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
            crate::photo_guides::button(ui, s);
            own(ui, s, "vertical", "photo.vertical", 30.0, "°", (cv::PITCH, 1.0), "pitch");
            own(ui, s, "horizontal", "photo.horizontal", 30.0, "°", (cv::YAW, 1.0), "yaw")
        }
        if head(ui, "photo.lens") {
            if let Some(m) = s.f.p.media.get(&c.media).filter(|m| m.is_raw_photo() && m.info.meta.get("raw.lens").is_none_or(|l| l != "no")).cloned() {
                let items = [Choice::new("on", tr("photo.on").text), Choice::new("off", tr("photo.off").text)];
                let off = crate::photo_desk::has(s, c, |x| s.f.p.media.get(&x.media).is_some_and(|m| m.decode.raw.lens == Some(false)) as u8 as f32);
                if let Some((i, phase)) = choice(ui, "raw_lens", tr("photo.raw_lens").text, &items, off.now as usize, off.mixed()) {
                    try_out(ui, s, c, tr("photo.raw_lens").text, items[i.min(1)].text, phase, Some(serde_json::json!({"raw_lens": if i == 0 { "auto" } else { "off" }})))
                }
            }
            own(ui, s, "distortion", "photo.distortion", 100.0, "", (cv::DISTORT, 100.0), "distort");
            // (the second term: the corners more than the middle; against the first, a wave)
            own(ui, s, "edge_distortion", "photo.edge_distortion", 100.0, "", (cv::DISTORT_EDGE, 100.0), "distort_edge");
            // (what import found in a photo is where they begin)
            let found = pn_engine::photos::likeness(c) && crate::photo_desk::set(s, c).is_none();
            for k in ["aberration_red", "aberration_blue"] {
                let has = crate::photo_desk::has(s, c, |x| crate::photo_desk::now(s, x, k));
                let name = if k == "aberration_red" { "photo.aberration_red" } else { "photo.aberration_blue" };
                let d = ParamDesc::float(k, tr(name).text).range(-100.0, 100.0).def(if found { has.now } else { 0.0 }).decimals(0);
                number(ui, s, c, &d, has, crate::photo_desk::alone(s), "")
            }
            ["photo.purple_fringe", "photo.green_fringe"].iter().for_each(|k| effect(ui, s, c, k))
        }
    });
}
/// Shapes of a crop: the largest of each in the middle of what is there. The one that it has is lit; pressed again it stands upright, and once more it lies.
fn crop(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip) {
    ui.space(4.0);
    let mut r = ui.alloc_fill(dim::CTL_S).inset2(dim::PAD, 0.0);
    let names = [("original", tr("photo.original").text), ("1:1", "1:1"), ("5:4", "5:4"), ("4:3", "4:3"), ("3:2", "3:2"), ("16:9", "16:9")];
    // (the word is longer than the numbers)
    let first = (ui.draw.text.width(names[0].1, T11.weight(500)).ceil() + 18.0).max(r.w / names.len() as f32).min(r.w * 0.4).floor();
    let w = ((r.w - first) / (names.len() - 1) as f32).floor();
    let (now, whole, upright) = shape_of(s, c).unwrap_or_default();
    for (i, (shape, name)) in names.into_iter().enumerate() {
        let b = r.cut_l(if i == 0 { first } else { w }).inset2(1.0, 0.0);
        let Some((x, y)) = shape.split_once(':') else {
            if Button::new(Caption::keyed(shape, name)).small().on(whole).at(b).show(ui).clicked {
                act(ui, s, c, serde_json::json!({"crop": [0, 0, 1, 1]}), &format!("{} · {name}", tr("photo.crop").text))
            }
            continue;
        };
        let k = x.parse().unwrap_or(1.0) / y.parse().unwrap_or(1.0);
        let is = |k: f64| (now / k - 1.0).abs() < 0.004;
        let (lies, stands) = (is(k), is(1.0 / k));
        let turned = format!("{y}:{x}");
        let text = if stands && !lies { &turned } else { shape };
        if Button::new(Caption::keyed(shape, text)).small().on(lies || stands).at(b).show(ui).clicked {
            // (a shape that is asked for by its name stands where the photo does: "5/4" lies all the same)
            let to = match (lies, stands) {
                (true, true) | (false, false) => shape.to_string(),
                (true, _) => turned.clone(),
                _ => format!("{x}/{y}"),
            };
            let says = if lies && !stands || !lies && !stands && upright { &turned } else { shape };
            act(ui, s, c, serde_json::json!({"aspect": to}), &crate::photo_desk::step(s, c, true, &format!("{} {}", tr("photo.crop").text, says.replace('/', ":"))))
        }
    }
    // (the shape that it has, placed where it lies best on what is in the photo)
    ui.space(4.0);
    let b = ui.alloc_fill(dim::CTL_S).inset2(dim::PAD + 1.0, 0.0);
    if Button::new(Caption::keyed("compose", tr("photo.compose").text)).small().tip(tr("photo.compose_tip").text).at(b).show(ui).clicked {
        let to = if whole { "original".to_string() } else { format!("{now:.6}:1") };
        act(ui, s, c, serde_json::json!({"aspect": to, "compose": true}), &crate::photo_desk::step(s, c, true, tr("photo.compose").text))
    }
    ui.space(6.0);
}
/// The shape of what is left of a photo (its width over its height), whether that is all of it, and whether the photo stands upright.
fn shape_of(s: &Session, c: &pn_model::Clip) -> Option<(f64, bool, bool)> {
    let room = pn_commands::tools::photo_room(s.seq()?, c, s.f.p.media.get(&c.media)?);
    let ([_, _, w, h], [pw, ph]) = (room.crop(), room.size());
    Some((w * pw / (h * ph).max(1.0), w > 1.0 - 1e-6 && h > 1.0 - 1e-6, pw < ph))
}
