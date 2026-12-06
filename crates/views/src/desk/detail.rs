//! Detail and Key (C-31a): sharpness, noise reduction; what the node's key does, with a picture of it.
use super::show;
use crate::objects::Obj;
use crate::params::Params;
use crate::session::Session;
use pn_engine::thumbs::Prio;
use pn_gpu::Tex;
use pn_ui::prelude::*;

const DETAIL: [&str; 12] = ["blur", "blur_rgb", "sharpen", "sharpen_radius", "sharpen_coring", "sharpen_rgb", "mist", "mist_rgb", "texture", "clarity", "dehaze", "grain"];
const NR: [&str; 12] = ["nr_luma", "nr_chroma", "nr_radius", "nr_mode", "nr_blend", "nr_frames", "nr_t_luma", "nr_t_chroma", "nr_motion", "nr_range", "nr_ml", "nr_net"];
const KEY: [&str; 14] = ["key_gain", "key_offset", "key_blur", "key_invert", "key_combine", "mix", "alpha_out", "node_space", "channel_1", "channel_2", "channel_3", "matte", "matte_channel", "matte_offset"];

const SLICES: [&str; 7] = ["red", "skin", "yellow", "green", "cyan", "blue", "magenta"];

/// Seven vectors of hue, each with its four numbers (density, saturation, hue, centre) and how far it reaches.
pub fn slice(ui: &mut Ui, p: &mut Params, area: Rect) {
    ScrollArea::vertical("rows").show(ui, area.inset2(0.0, 4.0), |ui| {
        ui.gap(0.0);
        for s in SLICES {
            for id in [format!("slice_{s}"), format!("slice_{s}_soft")] {
                // four numbers are two lines
                super::show_acts(ui, p, &id, None, |ui, d, v| ui.param_row(d, v));
            }
        }
    });
}
fn title(ui: &mut Ui, text: &str) {
    let r = ui.alloc_fill(20.0);
    let c = ui.theme.text_3;
    ui.draw.text_in(r.inset2(dim::PAD, 0.0), text, T11.weight(600), c, Align::Left);
}
pub fn detail(ui: &mut Ui, p: &mut Params, area: Rect) {
    let mut r = area.inset2(0.0, 4.0);
    let column = |ui: &mut Ui, p: &mut Params, key: &str, r: Rect, list: &[(&str, &[&str])]| {
        ScrollArea::vertical(key).show(ui, r, |ui| {
            ui.gap(0.0);
            for (name, ids) in list {
                title(ui, name);
                for id in ids.iter() {
                    let line = ui.alloc_fill(dim::ROW);
                    show(ui, p, line, id, ParamLook::Row, None);
                }
            }
        });
    };
    let (a, b) = (tr("desk.sharpness").text, tr("desk.noise").text);
    if area.w >= 560.0 {
        let left = r.cut_l((r.w * 0.5).floor());
        column(ui, p, "left", left, &[(a, &DETAIL)]);
        column(ui, p, "right", r, &[(b, &NR)]);
    } else {
        column(ui, p, "all", r, &[(a, &DETAIL), (b, &NR)]);
    }
}
#[derive(Default)]
pub struct KeyView {
    last: Option<(u64, Tex)>,
}
pub fn key(ui: &mut Ui, s: &Session, d: &mut KeyView, p: &mut Params, nodes: &[Obj], area: Rect) {
    let th = ui.theme;
    let mut r = area.inset2(0.0, 4.0);
    let side = r.w >= 420.0;
    let pic = if side {
        let c = r.cut_r(116.0);
        rect(c.x + 10.0, c.y + 4.0, 96.0, 54.0)
    } else {
        let c = r.cut_b(62.0);
        rect(c.x + dim::PAD, c.y + 4.0, 96.0, 54.0)
    };
    ScrollArea::vertical("rows").show(ui, r, |ui| {
        ui.gap(0.0);
        for id in KEY {
            let line = ui.alloc_fill(dim::ROW);
            show(ui, p, line, id, ParamLook::Row, None);
        }
    });
    // the key as a picture
    let Some(Obj::Node(owner, node)) = nodes.first().cloned() else { return };
    let tex = s.node(owner, node).filter(|n| !n.windows.is_empty() || n.key_in != 0 || pn_model::mattes::matte(n).is_some() || n.params.find("qual_on").is_some()).and_then(|_| {
        let t = crate::stamp::time(ui, s, owner);
        let stamp = crate::stamp::node(s, owner, node, t, true);
        if let Some((at, t)) = &d.last {
            if *at == stamp {
                return Some(t.clone());
            }
        }
        let (proj, seq) = (s.f.p.clone(), s.seq()?.clone());
        let made = s.app.engine.thumbs.draft(stamp, 108, Prio::Pointer, move || {
            let q = super::source::part(&proj, &seq, owner, t, node, false, |g| super::source::graph_key(g, node)).ok_or_else(|| pn_base::anyhow!("no picture"))?;
            Ok((q.project, q.seq, q.t, q.only))
        });
        if let Some(x) = &made {
            d.last = Some((stamp, x.clone()));
        }
        made.or_else(|| d.last.as_ref().map(|l| l.1.clone()))
    });
    let pic = ui.draw.snap_rect(pic);
    ui.draw.rect(pic, th.bg_black);
    match tex {
        Some(x) => ui.draw.image(super::fit_picture(pic, &x), &x, &ImageOpts { opaque: true, grey: true, ..Default::default() }),
        None => {
            ui.draw.text_in(pic, tr("desk.no_key").text, T10, th.text_3, Align::Center);
        }
    };
    ui.draw.stroke(pic, 0.0, ui.draw.hair(), th.line_firm);
}
