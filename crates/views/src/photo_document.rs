//! Photos for documents (`photo op=document`): what they become is seen before they are saved.
use crate::photo_out::{choice, line, meant, preview};
use crate::session::Session;
use pn_base::Id as Num;
use pn_commands::tools::photo_document::{self as made, KINDS};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("document.kind", "Size", "尺寸"),
    ("document.one", "One inch, 25 × 35 mm", "一寸 25 × 35 mm"),
    ("document.two", "Two inches, 35 × 49 mm", "二寸 35 × 49 mm"),
    ("document.passport", "Passport of China, 33 × 48 mm", "中国护照 33 × 48 mm"),
    ("document.visa", "Visa, 35 × 45 mm", "签证 35 × 45 mm"),
    ("document.us", "Visa of the USA, 51 × 51 mm", "美国签证 51 × 51 mm"),
    ("document.licence", "Driving licence of China, 22 × 32 mm", "驾驶证 22 × 32 mm"),
    ("document.avatar", "Avatar, square", "头像（方形）"),
    ("document.white", "White", "白色"),
    ("document.blue", "Blue", "蓝色"),
    ("document.red", "Red", "红色"),
    ("document.sheet", "Sheet to print, 6 × 4 inches", "六寸排版，便于冲印"),
    ("document.save", "Save…", "存储…"),
    ("document.none", "Choose a photo of somebody first", "请先选择人像照片"),
    ("document.face", "No face is seen in this photo", "这张照片里没有看到人脸"),
    ("document.short", "More of the shoulders has to be seen", "照片里肩膀露得太少"),
];
const NAMES: [&str; 7] = ["document.one", "document.two", "document.passport", "document.visa", "document.us", "document.licence", "document.avatar"];
const GROUNDS: [(&str, &str); 3] = [("white", "document.white"), ("blue", "document.blue"), ("red", "document.red")];
const KEPT: &str = "photo.document";

#[derive(Clone, Debug, PartialEq)]
struct Settings {
    kind: usize,
    ground: usize,
    sheet: bool,
}
impl Settings {
    fn of(v: &Value) -> Settings {
        let at = |k: &str, all: usize| v[k].as_u64().map_or(0, |n| n as usize).min(all - 1);
        Settings { kind: at("kind", KINDS.len()), ground: at("ground", GROUNDS.len()), sheet: v["sheet"] == true }
    }
    fn kept(&self) -> String {
        json!({"kind": self.kind, "ground": self.ground, "sheet": self.sheet}).to_string()
    }
}
#[derive(Default)]
struct State {
    /// Asked for by its command.
    open: bool,
    set: Option<Settings>,
    into: Option<(Ticket<Vec<PathBuf>>, Vec<String>)>,
}
fn id() -> Id {
    Id::new(KEPT)
}
/// `photo.document`.
pub fn ask(ui: &mut Ui) {
    ui.state::<State>(id()).open = true;
    ui.relayout()
}
/// Beside the button of the exports. `at`: what the settings stand at.
pub fn ui(ui: &mut Ui, s: &mut Session, album: Num, owner: Id, at: Rect) {
    let mut st = std::mem::take(ui.state::<State>(id()));
    let pop = id().child("pop");
    if std::mem::take(&mut st.open) {
        if st.set.is_none() {
            st.set = Some(Settings::of(&ui.persist.get(KEPT).and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()))
        }
        ui.open_popup(pop, owner)
    }
    if let (true, Some(mut x)) = (ui.popup_open(pop), st.set.take()) {
        let before = x.clone();
        ui.popup(pop, &PopupOpts::new(at, 320.0).side(Side::Above).align(1.0).pad(12.0), |ui| body(ui, s, album, &mut x, &mut st));
        if x != before {
            ui.persist.set(KEPT, &x.kept());
            ui.relayout()
        }
        st.set = Some(x)
    }
    // where they go was said
    if let Some((t, ids)) = st.into.take() {
        match t.poll() {
            Some(v) => if let (Some(to), Some(x)) = (v.first().cloned(), &st.set) {
                let a = json!({"op": "document", "ids": ids, "folder": to, "document": KINDS[x.kind].id, "background": GROUNDS[x.ground].0, "sheet": x.sheet});
                let name = ui.cmds.label(KEPT).trim_end_matches('…').to_string();
                crate::photo_collage::in_background(ui, s, &name, a, to)
            },
            None => {
                st.into = Some((t, ids));
                ui.repaint_after(0.1)
            }
        }
    }
    *ui.state::<State>(id()) = st
}
fn body(ui: &mut Ui, s: &mut Session, album: Num, x: &mut Settings, st: &mut State) {
    let [chosen, _] = meant(ui, s, album);
    let all: Vec<(&str, &str)> = KINDS.iter().zip(NAMES).map(|(k, n)| (k.id, tr(n).text)).collect();
    if let Some(v) = choice(ui, "kind", "document.kind", &all, KINDS[x.kind].id) {
        x.kind = KINDS.iter().position(|k| k.id == v).unwrap_or(0)
    }
    let r = line(ui, tr("collage.back").text);
    let items: Vec<Choice> = GROUNDS.iter().map(|g| Choice::new(g.0, tr(g.1).text)).collect();
    Segmented::new(crate::desk::cap("collage.back"), &items).at(r).show(ui, &mut x.ground);
    // (an avatar is not printed)
    if KINDS[x.kind].id != "avatar" {
        let r = ui.alloc_fill(26.0);
        Checkbox::new(crate::desk::cap("document.sheet")).at(r).show(ui, &mut x.sheet);
    }
    ui.space(6.0);
    let r = ui.alloc_fill((ui.screen().h - 420.0).clamp(140.0, 260.0));
    let photo = chosen.first().and_then(|p| p.strip_prefix("clip:")?.parse::<Num>().ok());
    let why = match photo {
        None => Some(tr("document.none").text),
        Some(clip) => {
            let (kind, ground) = (KINDS[x.kind].id, GROUNDS[x.ground].0);
            let (app, here) = (s.app.clone(), s.app.here());
            let why = preview(ui, id().child("seen"), r, format!("{clip} {kind} {ground} {}", s.f.rev), move || app.for_project(&here, || made::seen(&app, clip, kind, ground)));
            why.map(|w| tr(if w.contains("shoulders") { "document.short" } else { "document.face" }).text)
        }
    };
    if let Some(t) = why {
        ui.draw.text_in(r.inset(12.0), t, T11, ui.theme.text_3, Align::Center);
    }
    ui.space(8.0);
    let r = ui.alloc_fill(28.0);
    if Button::new(Caption::keyed("save", tr("document.save").text)).primary().unavailable(why).at(r).show(ui).clicked {
        let mut o = OpenPanel::folder().title(ui.cmds.label(KEPT).trim_end_matches('…'));
        o.prompt = tr("nine.choose").text.into();
        st.into = Some((ui.plat.open_panel(o), chosen));
        ui.close_popups();
        ui.repaint_after(0.1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_kept_comes_back() {
        let x = Settings { kind: 3, ground: 1, sheet: true };
        assert_eq!(Settings::of(&serde_json::from_str(&x.kept()).unwrap()), x);
        assert_eq!(Settings::of(&json!({"kind": 99, "ground": 99})), Settings { kind: 6, ground: 2, sheet: false });
        // the words are those of the commands
        for (k, n) in KINDS.iter().zip(NAMES) {
            let e = STRINGS.iter().find(|s| s.0 == n).unwrap();
            assert_eq!((e.1, e.2), (k.en, k.zh));
        }
    }
}
