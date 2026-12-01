//! A row of the list of what is offline (4.5): the name, the file that a search found, what speaks for it, and the button that takes it. Every text
//! has a column or a line of its own; what is shortened is told in full by the tooltip of the row.
use pn_engine::relink::{Candidate, Evidence};
use pn_model::MediaItem;
use pn_ui::prelude::*;

/// Below this width everything stands below each other instead of in two columns.
const NARROW: f32 = 480.0;
const GAP: f32 = 16.0;
pub fn height(w: f32) -> f32 {
    if w < NARROW { 58.0 } else { 44.0 }
}
/// What speaks for a file, in words.
fn why(e: Evidence) -> &'static str {
    tr(match e {
        Evidence::Content => "browser.same_content",
        Evidence::Size => "browser.same_size",
        Evidence::Timecode => "browser.same_timecode",
        Evidence::Name => "browser.same_name",
        Evidence::OtherContent => "browser.other_content",
    })
    .text
}
/// True when the button was pressed.
pub fn row(ui: &mut Ui, r: Rect, m: &MediaItem, found: Option<&Candidate>, it: &ItemOut) -> bool {
    let t = ui.theme;
    let narrow = r.w < NARROW;
    let mut c = r.inset2(10.0, if narrow { 2.0 } else { 4.0 });
    // the icon and the button share the first line of a narrow row, and have all of a wide one
    let mut pressed = false;
    let mut top = if narrow { c.cut_t(22.0) } else { c };
    let ic = top.cut_l(22.0);
    ui.draw.icon(ic, "offline", 16.0, t.err);
    if found.is_some() {
        let word = tr("browser.use");
        let w = if narrow { (ui.draw.text.width(word.text, T11.weight(500)) + 20.0).ceil().max(48.0) } else { 84.0 };
        let b = top.cut_r(w);
        top.cut_r(12.0);
        pressed = Button::new(word).key("use").at(rect(b.x, b.cy() - 11.0, b.w, 22.0)).show(ui).clicked;
    }
    let (name, path, other) = match found {
        // (name, where it was, what was found)
        None if narrow => (top, c.cut_t(16.0), None),
        None => (top.cut_t(17.0), top, None),
        Some(x) if narrow => (top, Rect::default(), Some((x, c.cut_t(16.0), c.cut_t(16.0)))),
        Some(x) => {
            // half of the room, and what the words need
            let need = ui.draw.text.width(why(x.evidence), T10).ceil() + 16.0;
            let w = ((top.w - GAP) * 0.5).floor().max(need).min(top.w - GAP);
            let mut right = top.cut_r(w);
            top.cut_r(GAP);
            (top.cut_t(17.0), top, Some((x, right.cut_t(17.0), right)))
        }
    };
    let ink = |c: Color| t.promote_if(c, it.lit);
    ui.draw.text_elided(name, &m.name, T11, ink(t.text_1), Align::Left, Elide::Middle);
    if path.w > 0.0 {
        ui.draw.text_elided(path, &m.path, T10, ink(t.text_3), Align::Left, Elide::Start);
    }
    let mut tip = format!("{}: {}", tr("browser.was").text, m.path);
    if let Some((x, mut words, file)) = other {
        let word = why(x.evidence);
        let c = if x.sure() { t.ok } else { t.warn };
        let i = words.cut_l(16.0);
        ui.draw.icon(rect(i.x, i.y, 12.0, i.h), if x.sure() { "check" } else { "warning" }, 12.0, c);
        ui.draw.text_elided(words, word, T10, c, Align::Left, Elide::End);
        ui.node(it.resp.id.child("evidence"), "evidence", words, Role::Text, word, |_| {});
        let shown = place(ui, &x.path, &m.name, file.w);
        ui.draw.text_elided(file, &shown, T10, ink(t.text_2), Align::Left, Elide::Start);
        tip += &format!("\n{word}: {}", x.path);
    }
    ui.tooltip(&it.resp, &m.name, None, Some(&tip));
    pressed
}
/// The path as a whole; when it does not fit and the file has the name of the item, which stands above it, the folder says more.
fn place(ui: &mut Ui, path: &str, name: &str, w: f32) -> String {
    if ui.draw.text.width(path, T10) <= w {
        return path.into();
    }
    match path.strip_suffix(name) {
        Some(folder) if folder.len() > 1 => folder.into(),
        _ => path.into(),
    }
}
