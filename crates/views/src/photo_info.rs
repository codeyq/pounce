//! What is to be known of a photo: what people say of it, and what its camera wrote.
use crate::inspector::grid::named;
use crate::objects::Obj;
use crate::params::Params;
use crate::photo_grid;
use crate::session::Session;
use pn_model::{Clip, MediaItem};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("info.title", "Title", "标题"),
    ("info.artist", "Artist", "作者"),
    ("info.copyright", "Copyright", "版权"),
    ("info.camera", "From the camera", "相机信息"),
    ("info.model", "Camera", "相机"),
    ("info.lens", "Lens", "镜头"),
    ("info.shutter", "Shutter", "快门"),
    ("info.aperture", "Aperture", "光圈"),
    ("info.iso", "ISO", "ISO"),
    ("info.focal", "Focal length", "焦距"),
    ("info.date", "Taken", "拍摄时间"),
    ("info.size", "Size", "尺寸"),
    ("info.file", "File", "文件"),
    ("info.same", "Find the same: {what}", "查找相同：{what}"),
];
const SAID: [&str; 4] = ["rating", "label", "keywords", "note"];
/// Fields that go into the files that are made of a photo.
const FIELDS: [(&str, &str); 3] = [("title", "info.title"), ("artist", "info.artist"), ("copyright", "info.copyright")];
#[derive(Default)]
struct Typed {
    of: Vec<String>,
    text: [String; 3],
}
pub fn ui(ui: &mut Ui, s: &mut Session, c: &Clip, area: Rect) {
    let mut v = photo_grid::meant(s);
    if !v.iter().any(|x| x.id == c.id) {
        v = s.clip_ref(c.id).cloned().into_iter().collect()
    }
    let media: Vec<Arc<MediaItem>> = v.iter().filter_map(|c| s.f.p.media.get(&c.media).cloned()).collect();
    if media.is_empty() {
        return;
    }
    ScrollArea::vertical("info").pad(0.0).gap(0.0).show(ui, area, |ui| {
        crate::photo_desk::own(ui, s, c, dim::PAD);
        let objs: Vec<Obj> = media.iter().map(|m| Obj::Media(m.id)).collect();
        if let Some(mut p) = Params::own(s, &objs, |d| SAID.contains(&d.id)) {
            SAID.iter().for_each(|id| crate::photo_desk::row(ui, &mut p, id));
            p.apply(ui, s)
        }
        fields(ui, s, &v.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>(), &media);
        crate::photo_versions::ui(ui, s, c);
        crate::photo_past::ui(ui, s, c);
        if crate::photo_desk::head(ui, "info.camera") {
            camera(ui, &media)
        }
    });
}
/// Title, artist and copyright; of several photos what they have in common, and what is typed is for all of them.
fn fields(ui: &mut Ui, s: &mut Session, ids: &[String], media: &[Arc<MediaItem>]) {
    let id = ui.make_id("fields");
    let mut t = std::mem::take(ui.state::<Typed>(id));
    let now = |k: &str| {
        let first = media[0].field(k);
        if media.iter().all(|m| m.field(k) == first) { first.to_string() } else { String::new() }
    };
    for (i, (k, name)) in FIELDS.iter().enumerate() {
        let name = tr(name);
        let r = ui.alloc_fill(dim::ROW);
        let r = named(ui, r, name.text);
        let fid = ui.id_of(*k);
        let free = !ui.has_focus(fid);
        if free || t.of != ids {
            t.text[i] = now(k)
        }
        let o = TextField::new(Caption::keyed(k, name.text)).at(r.mid_strip(22.0)).held().show(ui, &mut t.text[i]);
        if o.ended && t.text[i] != now(k) {
            let label = format!("{} · {}", name.text, if media.len() == 1 { media[0].name.clone() } else { trf("grid.photos", &[("n", &media.len().to_string())]) });
            s.run(ui, "photo", json!({"op": "tag", "ids": ids, *k: t.text[i], "label": label}));
        }
    }
    t.of = ids.to_vec();
    *ui.state::<Typed>(id) = t
}
/// What the file says, read only; a press finds the others that say the same. Of several photos what all of them say (G-50).
fn camera(ui: &mut Ui, media: &[Arc<MediaItem>]) {
    let all: Vec<Vec<Said>> = media.iter().map(|m| said(m)).collect();
    for (i, (k, v, q)) in all[0].iter().enumerate() {
        let same = all.iter().all(|a| a[i].1 == *v);
        // (a path is of one file)
        if !same && *k == "info.file" || all.iter().all(|a| a[i].1.is_empty()) {
            continue;
        }
        let (v, q) = if same { (v.as_str(), q.as_str()) } else { ("—", "") };
        line(ui, k, v, q)
    }
}
/// What a row is called, what it says, and the search that finds the same.
type Said = (&'static str, String, String);
fn said(m: &MediaItem) -> Vec<Said> {
    let says = |k: &str| m.info.meta.get(k).cloned().unwrap_or_default();
    let size = m.info.video.first().map_or(String::new(), |v| pn_ui::num!("{} × {} · {:.1} MP", v.width, v.height, v.width as f64 * v.height as f64 / 1e6));
    // (a file may say 6.300000190734863)
    let stop = says("aperture").trim_start_matches("f/").parse::<f64>().map_or(String::new(), |f| format!("f/{}", (f * 10.0).round() / 10.0));
    let (day, time) = says("date").split_once([' ', 'T']).map(|(d, t)| (d.replace(':', "-"), t.to_string())).unwrap_or((says("date").replace(':', "-"), String::new()));
    let find = |field: &str, v: &str| if v.is_empty() { String::new() } else { format!("{field}:{}", pn_engine::query::quoted(v)) };
    vec![
        ("info.model", m.info.camera().to_string(), find("cam", m.info.camera())),
        ("info.lens", says("lens"), find("lens", &says("lens"))),
        ("info.shutter", says("shutter"), String::new()),
        ("info.aperture", stop, String::new()),
        ("info.iso", says("iso"), find("iso", &says("iso"))),
        ("info.focal", says("focal_length"), String::new()),
        ("info.date", format!("{day} {time}").trim().to_string(), find("date", &day)),
        ("info.size", size, String::new()),
        ("info.file", m.path.clone(), String::new()),
    ]
}
fn line(ui: &mut Ui, k: &'static str, v: &str, q: &str) {
    let (r, name) = (ui.alloc_fill(dim::ROW), tr(k).text);
    let mut r = named(ui, r, name);
    if !q.is_empty() {
        let b = r.cut_r(22.0);
        let what = trf("info.same", &[("what", v)]);
        if IconButton::new("search", Caption::keyed(k, &what)).small().at(b).show(ui).clicked {
            photo_grid::view(ui).ask.text = q.to_string();
            ui.relayout()
        }
    }
    ui.draw.text_elided(r, v, T11, ui.theme.text_1, Align::Left, Elide::Middle);
    ui.node(Id::NONE, k, r, Role::Text, name, |n| {
        n.value(v.to_string());
    });
}
