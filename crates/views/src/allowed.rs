//! Plug-ins of video cards in the settings, those of their outputs (`video_out`) and those of their inputs (`cards`) alike: which lie in the folder, and whether they may run. They are programs of
//! other makers: only the person's hand allows one.
use crate::outside::{ask, line};
use crate::session::Session;
use pn_media::allowed::{Kind, name};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("video_out.folder", "Show folder", "显示文件夹"),
    ("video_out.look", "Look again", "重新查找"),
    ("video_out.ask", "{name} is a program of another maker: it runs when you allow it", "{name} 是其他开发者的程序：允许后才会运行"),
    ("video_out.allow", "Allow", "允许"),
    ("video_out.refuse", "Do not allow", "不允许"),
];
/// The command that they belong to: tool, op. What is drawn is called by its op.
pub struct Of {
    pub tool: &'static str,
    pub op: &'static str,
    pub kind: &'static Kind,
    /// Said where there is none.
    pub none: &'static str,
    pub look: &'static str,
}
/// `o`: what the command said of them. True: they are to be looked for.
pub fn rows(ui: &mut Ui, s: &mut Session, of: &Of, o: &Value) -> bool {
    let t = ui.theme;
    let plugins = o["plugins"].as_array().cloned().unwrap_or_default();
    if plugins.is_empty() {
        line(ui, of.none, tr(of.none).text, t.text_3)
    }
    let mut look = false;
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(Caption::keyed(&format!("{}.folder", of.op), tr("video_out.folder").text)).ghost().show(ui).clicked && !s.driven {
            let f = of.kind.folder();
            let _ = std::fs::create_dir_all(&f);
            ui.plat.reveal(&f)
        }
        look = Button::new(tr(of.look)).ghost().show(ui).clicked
    });
    for p in &plugins {
        let file = p["file"].as_str().unwrap_or("");
        let name = name(file);
        let allowed = p["allowed"] == true;
        if !allowed {
            line(ui, &format!("{}.ask.{name}", of.op), &trf("video_out.ask", &[("name", name)]), t.warn)
        }
        ui.row(28.0, |ui| {
            ui.space(10.0);
            let word = tr(if allowed { "video_out.refuse" } else { "video_out.allow" }).text;
            let text = format!("{word}: {name}");
            let key = format!("{}.may.{name}", of.op);
            let b = Button::new(Caption::keyed(&key, &text));
            // (code of another maker: the person's own press)
            if if allowed { b.ghost() } else { b }.show(ui).clicked && !s.driven {
                ask(s, ui, of.tool, json!({"op": of.op, "action": if allowed { "refuse" } else { "allow" }, "id": file}))
            }
        });
        // (why it cannot be allowed)
        if let Some(why) = p["why"].as_str() {
            line(ui, &format!("{}.why.{name}", of.op), &format!("{name} · {}", crate::said::error(why).unwrap_or_else(|| why.into())), t.err)
        }
        for x in o["problems"].as_array().into_iter().flatten().filter(|x| x["plugin"] == p["file"]) {
            let why = x["problem"].as_str().unwrap_or("");
            line(ui, &format!("{}.problem.{name}", of.op), &format!("{name} · {}", crate::said::told(why)), t.err)
        }
    }
    look
}
