//! While one photographs: what the program of a camera writes into a folder comes into an album as it is taken. Who looks at the newest photo sees the next one as soon as it is
//! there; who looks at another one stays with it. Who is in the middle of something with a photo (a title, a menu, a slider, the crop, several that are chosen) finishes it, and then sees the
//! newest one.
use crate::photo_grid;
use crate::session::{Page, Session};
use pn_base::Id as Num;
use pn_commands::tools::photo_follow as follow;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("follow.on", "Photos written into {name} come into the album as they are taken", "写入 {name} 的照片会在拍摄时进入相册"),
    ("follow.off", "No more photos come from {name}", "已停止接收 {name} 的照片"),
    ("follow.gone", "{name} is not there: its photos come again when it is back", "{name} 不在了：它回来后照片会继续进来"),
];
pub const ID: &str = "photo.follow";
/// Of every folder the newest photo of its album that was gone to, or that was not gone to because another one was looked at.
#[derive(Default)]
struct Newest(HashMap<PathBuf, Option<Num>>, std::collections::HashSet<PathBuf>);

/// The album takes in what is photographed now.
pub fn comes(s: &Session, album: Num) -> bool {
    follow::now(&s.app).iter().any(|f| f.1 == album)
}
/// Once per frame.
pub fn enable(s: &mut Session, ui: &mut Ui) {
    let on = follow::now(&s.app);
    ui.cmds.enable(ID, Ok(()));
    ui.cmds.set_on(ID, !on.is_empty());
    let id = Id::new(ID);
    let mut st = std::mem::take(ui.state::<Newest>(id));
    st.0.retain(|f, _| on.iter().any(|o| o.0 == *f));
    // (a card that is pulled out, a folder that is renamed: said once, while it is away)
    for (folder, _) in &on {
        if folder.is_dir() {
            st.1.remove(folder);
        } else if st.1.insert(folder.clone()) {
            ui.set_hint(&trf("follow.gone", &[("name", &pn_base::file_name(&folder.to_string_lossy()))]))
        }
    }
    for (folder, album) in on {
        let newest = s.f.p.seq(album).and_then(|q| q.video.iter().flat_map(|t| &t.clips).max_by_key(|c| c.start)).map(|c| c.id);
        let here = s.page == Page::Photo && st.0.get(&folder).is_some_and(|w| *w != newest);
        if here && (!s.hands_free() || s.sel.len() > 1) {
            ui.repaint_after(MOMENT as f32);
            continue;
        }
        let Some(was) = st.0.insert(folder, newest) else { continue };
        let Some(new) = newest.filter(|n| was != Some(*n) && here) else { continue };
        let seen = s.clip_under_playhead().map(|c| c.id);
        // (the one that was looked at may have gone: its camera RAW took its place)
        let gone = seen.is_none_or(|c| s.seq().is_none_or(|q| q.clip(c).is_none()));
        if was.is_none() || seen == was || gone {
            photo_grid::come_to(s, new);
            ui.relayout()
        }
    }
    *ui.state::<Newest>(id) = st
}
pub fn run(s: &mut Session, ui: &mut Ui) {
    let on = follow::now(&s.app);
    if on.is_empty() {
        return crate::verbs::media::ask_follow(s, ui)
    }
    for (f, _) in on {
        if s.run(ui, "photo", json!({"op": "follow", "folder": f, "stop": true})).is_some() {
            ui.set_hint(&trf("follow.off", &[("name", &pn_base::file_name(&f.to_string_lossy()))]))
        }
    }
}
/// The folder that was chosen: what comes goes into the album that is open.
pub fn chosen(s: &mut Session, ui: &mut Ui, folder: &str) {
    let mut a = json!({"op": "follow", "folder": folder});
    if let Some(q) = s.seq().filter(|q| q.album) {
        a["album"] = json!(format!("timeline:{}", q.id))
    }
    if s.run(ui, "photo", a).is_some() {
        ui.set_hint(&trf("follow.on", &[("name", &pn_base::file_name(folder))]))
    }
}
