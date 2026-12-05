//! Repairs in the viewer: places that are stamped away (fx-restore-dust), the four corners of a surface (fx-surface-track).
use crate::desk::pick::Aim;
use crate::objects::*;
use crate::session::Session;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("mend.stamp", "Stamp marks", "点除脏点"),
    ("mend.stamp.hint", "Click a mark in this frame to mend it from the frames beside it; Shift-click takes a stamp away; Esc ends", "在此帧点击脏点，用前后帧修补；按住 Shift 点击去除点修；Esc 结束"),
    ("mend.corners", "Follow a surface", "跟踪表面"),
    ("mend.corners.hint", "Click its four corners in this frame: top left, top right, bottom right, bottom left; Esc gives up", "在此帧依次点击四角：左上、右上、右下、左下；Esc 放弃"),
    ("mend.sky", "Find the sky", "查找天空"),
    ("mend.sky.hint", "Found in every frame by what each place and its surroundings look like: look at it with Show Mask", "逐帧按各处及其周围的样子查找：可用“显示遮罩”检查"),
    ("mend.faces", "Find the faces", "查找人脸"),
    ("mend.faces.hint", "The points of every face, found with the recognition of macOS and steadied", "用 macOS 的识别功能查找每张人脸的特征点并稳定"),
    ("mend.form", "Guess the form", "估算形体"),
    ("mend.form.hint", "How near things are and the outlines of people and things: a guess from the pictures", "估算远近，并查找人和物的轮廓：由画面估算"),
    ("mend.subjects", "Find them", "查找人或物"),
    ("mend.subjects.hint", "Outlines of people or things in every frame, found with the recognition of macOS", "用 macOS 的识别功能逐帧查找人或物的轮廓"),
    ("mend.dead", "Find dead pixels", "查找坏点"),
    ("mend.dead.hint", "Pixels of the recording that stand out in every frame, whatever is seen there", "查找素材中每一帧都突出的像素"),
    ("mend.frame", "Replace this frame", "替换此帧"),
    ("mend.frame.hint", "The frame at the playhead is made from the good ones beside it", "用前后完好的帧制作播放头所在的帧"),
    ("mend.graphic", "Graphic", "图形"),
    ("mend.behind", "Sky picture", "天空画面"),
    ("mend.drop", "Drop a medium here", "把素材拖到这里"),
    ("mend.away", "Take away", "移除"),
    ("mend.stamps", "Stamps: {n}", "点修：{n}"),
    ("mend.pixels", "Dead pixels: {n}", "坏点：{n}"),
    ("mend.followed", "Followed through {n} frames", "已跟踪 {n} 帧"),
    ("mend.not_followed", "Follows nothing yet", "尚未跟踪"),
];
/// Parameters that are numbers for the renderer: nobody types them.
pub fn numbers(kind: &str, id: &str) -> bool {
    matches!((kind, id), ("dust", "stamps") | ("dead_pixels", "map") | ("surface", "track") | ("retouch", "spots"))
}
/// What they say.
pub fn told(e: &pn_model::Effect) -> Option<String> {
    let many = |id: &str| serde_json::from_str::<Vec<Vec<f64>>>(e.params.text(id)).map_or(0, |v| v.len()).to_string();
    Some(match e.kind.as_str() {
        "dust" => trf("mend.stamps", &[("n", &many("stamps"))]),
        "dead_pixels" => trf("mend.pixels", &[("n", &many("map"))]),
        "retouch" => trf("repair.n", &[("n", &serde_json::from_str::<Vec<serde_json::Value>>(e.params.text("spots")).map_or(0, |v| v.len()).to_string())]),
        "surface" => match serde_json::from_str::<pn_model::Outline>(e.params.text("track")) {
            Ok(o) if o.last >= o.first => trf("mend.followed", &[("n", &(o.last - o.first + 1).to_string())]),
            _ => tr("mend.not_followed").text.to_string(),
        },
        _ => return None,
    })
}
/// The clip of an effect, when there is exactly one that is shown.
fn shown(s: &Session, fx: pn_base::Id) -> bool {
    s.seq().is_some_and(|q| q.video.iter().flat_map(|t| &t.clips).any(|c| c.contains(s.f.t) && c.fx.iter().any(|e| e.id == fx)))
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let Some(aim) = s.pick.aim.or(s.pick.place.map(|p| p.aim)) else { return };
    match aim {
        Aim::Stamp(fx) => {
            if !shown(s, fx) {
                s.pick.no(aim);
                return;
            }
            if let Some(p) = s.pick.take(&[aim]) {
                let label = tr("mend.stamp").text;
                s.run(ui, "fx", json!({"op": "stamp", "fx": format!("fx:{fx}"), "points": [[p.at.x, p.at.y]], "erase": p.shift, "label": label}));
            }
        }
        Aim::Corner(fx) => {
            if !shown(s, fx) {
                s.pick.no(aim);
                s.pick.stroke.clear();
                return;
            }
            if let Some(p) = s.pick.take(&[aim]) {
                s.pick.stroke.push(p.at);
                if s.pick.stroke.len() == 4 {
                    let pts: Vec<[f32; 2]> = std::mem::take(&mut s.pick.stroke).iter().map(|p| [p.x, p.y]).collect();
                    s.pick.aim = None;
                    let label = tr("mend.corners").text;
                    let a = json!({"op": "surface", "target": format!("fx:{fx}"), "points": pts, "label": label});
                    super::grade::background(s, ui, label, "matte", "motion_track", a, |_| None)
                }
            }
        }
        _ => {}
    }
}
/// What lies on a surface or stands in the sky: a medium that is dropped here, its composition.
pub fn graphic(ui: &mut Ui, s: &mut Session, e: &pn_model::Effect) {
    let t = ui.theme;
    let r = ui.alloc_fill(30.0).inset2(dim::PAD, 3.0);
    let name = s.f.p.comp(e.comp).map(|g| g.name.clone());
    let words = tr(if e.kind == "sky" { "mend.behind" } else { "mend.graphic" }).text;
    let mut line = r;
    if e.comp != 0 {
        let b = Button::new(tr("mend.away")).small().at(line.cut_r(72.0)).show(ui);
        if b.clicked {
            s.run(ui, "fx", json!({"op": "graphic", "fx": format!("fx:{}", e.id), "source": "none", "label": words}));
        }
    }
    let text = format!("{words}: {}", name.as_deref().unwrap_or(tr("mend.drop").text));
    ui.draw.stroke(line, R2, 1.0, t.text_3);
    ui.draw.text_elided(line.inset2(6.0, 0.0), &text, T11, t.text_2, Align::Left, Elide::End);
    if let Some(x) = ui.drop_target::<ObjDrag>(r, |d| matches!(&d.0[..], [Obj::Media(_)])) {
        if x.over {
            ui.draw.stroke(r.inset(1.0), R2, 1.0, t.accent);
        }
        if x.dropped
            && let Some(Obj::Media(m)) = ui.dragged::<ObjDrag>().and_then(|d| d.0.first().cloned())
        {
            s.run(ui, "fx", json!({"op": "graphic", "fx": format!("fx:{}", e.id), "source": format!("media:{m}"), "label": words}));
        }
    }
}
