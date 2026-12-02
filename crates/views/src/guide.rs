//! First steps (ui-help): from recordings to a file, as a list in the application's Inspector. Every step is said in a line, has the command that does it and is
//! marked when the project shows that it was done, by whom and however. It opens with the demo project, which has something to do every one of them with.
use crate::session::Session;
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("guide.title", "First steps", "入门"),
    ("guide.done", "{n} of {of} done", "已完成 {n} / {of}"),
    ("guide.import", "Bring recordings in, or drop them on the window", "导入素材，或拖入窗口"),
    ("guide.place", "Put them into the timeline", "把素材放入时间线"),
    ("guide.trim", "Put the playhead where it should begin and trim", "把播放头放到开始处再修剪"),
    ("guide.sound", "Give it its sound: fades, level", "处理声音：淡入淡出、音量"),
    ("guide.grade", "Make its colours agree", "统一颜色"),
    ("guide.title_step", "Write a title", "添加字幕标题"),
    ("guide.deliver", "Choose a preset and add it to the queue", "选择预设并加入队列"),
    ("guide.more", "Everything else is in the manual", "其余内容见手册"),
    ("guide.step_done", "Done", "已完成"),
];
struct Step {
    id: &'static str,
    cmd: &'static str,
    done: fn(&Project) -> bool,
}
fn clips(p: &Project) -> impl Iterator<Item = &ClipRef> {
    p.sequences.values().flat_map(|q| q.tracks().flat_map(|t| t.clips.iter()))
}
const STEPS: [Step; 7] = [
    Step { id: "import", cmd: "media.import", done: |p| !p.media.is_empty() },
    Step { id: "place", cmd: "place.append", done: |p| clips(p).next().is_some() },
    // a part of what there was
    Step { id: "trim", cmd: "trim.tail", done: |p| clips(p).any(|c| c.src_in.0 > 0) || p.sequences.values().any(|q| q.video.iter().any(|t| t.clips.len() > 1)) },
    Step { id: "grade", cmd: "grade.auto", done: |p| clips(p).any(|c| c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| !n.params.is_empty()))) },
    Step { id: "sound", cmd: "page.audio", done: |p| p.sequences.values().any(|q| q.audio.iter().any(|t| t.clips.iter().any(|c| !c.audio.is_empty() || c.fade_in.0 > 0 || c.fade_out.0 > 0))) },
    Step { id: "title_step", cmd: "title.add", done: |p| clips(p).any(|c| c.kind == ClipKind::Title) },
    Step { id: "deliver", cmd: "page.deliver", done: |p| !p.queue.is_empty() },
];
/// Which of them the project shows to be done.
pub fn done(p: &Project) -> Vec<(&'static str, bool)> {
    STEPS.iter().map(|s| (s.id, (s.done)(p))).collect()
}
pub fn open(s: &mut Session, ui: &mut Ui) {
    s.click(crate::Obj::App, None);
    crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
    ui.persist.set_bool("section/app/guide", true);
    ui.relayout()
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    if id != "app.guide" {
        return false;
    }
    open(s, ui);
    true
}
/// The section of the application's Inspector, first of all.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("guide.title")).addr("app/guide").persist("app/guide").closed(true).show(ui).open {
        return;
    }
    let p = s.f.p.clone();
    let all = done(&p);
    let n = all.iter().filter(|x| x.1).count();
    let r = ui.alloc_fill(20.0);
    ui.draw.text_in(r.inset2(10.0, 0.0), &trf("guide.done", &[("n", &n.to_string()), ("of", &all.len().to_string())]), T11, t.text_3, Align::Left);
    for (i, st) in STEPS.iter().enumerate() {
        let on = all[i].1;
        let r = ui.alloc_fill(46.0);
        let words = tr(match st.id {
            "import" => "guide.import",
            "place" => "guide.place",
            "trim" => "guide.trim",
            "grade" => "guide.grade",
            "sound" => "guide.sound",
            "title_step" => "guide.title_step",
            _ => "guide.deliver",
        })
        .text;
        let mark = rect(r.x + 10.0, r.y + 3.0, 14.0, 14.0);
        if on {
            ui.draw.icon(mark, "check", 14.0, t.ok)
        } else {
            ui.draw.text_in(mark, &(i + 1).to_string(), N10, t.text_3, Align::Center);
        }
        let line = rect(r.x + 30.0, r.y, r.w - 40.0, 20.0);
        ui.draw.text_elided(line, words, T11, if on { t.text_3 } else { t.text_1 }, Align::Left, Elide::End);
        let name = ui.cmds.label(st.cmd);
        let w = (ui.draw.text.width(&name, T11.weight(500)) + 44.0).min(r.w - 40.0);
        Button::cmd(st.cmd).at(rect(r.x + 30.0, r.y + 21.0, w, 22.0)).show(ui);
        ui.node(Id::NONE, ("guide", st.id), line, Role::Text, words, |x| {
            x.value(if on { tr("guide.step_done").text } else { "" }.to_string());
        });
    }
    let r = ui.alloc_fill(28.0);
    let w = (ui.draw.text.width(tr("guide.more").text, T11.weight(500)) + 24.0).min(r.w - 20.0);
    if Button::new(tr("guide.more")).ghost().at(rect(r.x + 10.0, r.y + 3.0, w, 22.0)).show(ui).clicked {
        ui.run("app.manual")
    }
}
