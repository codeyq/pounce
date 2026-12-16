//! First steps (ui-help): from recordings to a file, and from photos to developed ones, as a list in the application's Inspector. Every step is said in a line,
//! has the command that does it and is marked when the project shows that it was done, by whom and however. It opens with the demo project, which has something
//! to do every step of a film with (photos are files of their own). At the very first start the same steps come one after the other (`Tour`).
use crate::session::Session;
use pn_base::{Rect, rect};
use pn_model::*;
use pn_model::timelines::Glance;
use pn_ui::core::Demo;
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
    ("guide.album", "Put photos into an album", "把照片放进相册"),
    ("guide.develop", "Develop a photo on the Photo page", "在照片页调整一张照片"),
    ("guide.lightroom", "Bring over a Lightroom catalogue: its albums, stars and edits", "导入 Lightroom 目录：相册、星级和调整"),
    ("guide.deliver", "Choose a preset and add it to the queue", "选择预设并加入队列"),
    ("guide.more", "Everything else is in the manual", "其余内容见手册"),
    ("guide.step_done", "Done", "已完成"),
    ("guide.step", "Step {n} of {of}", "第 {n} 步，共 {of} 步"),
    ("guide.next", "Next step", "下一步"),
    ("guide.before", "Step before", "上一步"),
    ("guide.leave", "Leave", "离开"),
];
struct Step {
    id: &'static str,
    cmd: &'static str,
    done: fn(&Project) -> bool,
}
/// Something is in a timeline (`f`): those that are read are looked through first; of the others only those that `may` have it, by what they are at a
/// glance and what their text has, and only when it is found nowhere in those that are read. `films`: albums, which are of photos, are left out.
fn found(p: &Project, films: bool, may: impl Fn(&Glance, &dyn Fn(&str) -> bool) -> bool, f: impl Fn(&Sequence) -> bool) -> bool {
    let wanted = |q: &Sequence| (!films || !q.album) && f(q);
    p.sequences.loaded().any(|(_, q)| wanted(q)) || p.sequences.read_where(|g, has| (!films || !g.album) && may(g, has)).any(|q| wanted(q))
}
fn photos(p: &Project) -> impl Iterator<Item = &ClipRef> {
    p.sequences.albums().flat_map(|q| q.video.iter().flat_map(|t| t.clips.iter()))
}
const STEPS: [Step; 10] = [
    Step { id: "import", cmd: "media.import", done: |p| !p.media.is_empty() },
    Step { id: "place", cmd: "place.append", done: |p| p.sequences.glances().any(|g| !g.album && g.clips > 0) },
    // a part of what there was
    Step {
        id: "trim",
        cmd: "trim.tail",
        done: |p| {
            let trimmed = |q: &Sequence| !q.album && q.tracks().flat_map(|t| &t.clips).any(|c| c.src_in.0 > 0);
            found(p, false, |g, has| !g.album && has("\"src_in\": ") || g.pictures > 1, |q| trimmed(q) || q.video.iter().any(|t| t.clips.len() > 1))
        },
    },
    Step { id: "grade", cmd: "grade.auto", done: |p| found(p, true, |_, has| has("\"grade\": "), |q| q.tracks().flat_map(|t| &t.clips).any(|c| c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| !n.params.is_empty())))) },
    Step {
        id: "sound",
        cmd: "page.audio",
        done: |p| {
            let heard = |q: &Sequence| q.audio.iter().any(|t| t.clips.iter().any(|c| !c.audio.is_empty() || c.fade_in.0 > 0 || c.fade_out.0 > 0));
            found(p, true, |_, has| has("\"fade_in\": ") || has("\"fade_out\": ") || has("\"audio\": {"), heard)
        },
    },
    Step { id: "title_step", cmd: "title.add", done: |p| found(p, true, |_, has| has("\"kind\": \"title\""), |q| q.tracks().flat_map(|t| &t.clips).any(|c| c.kind == ClipKind::Title)) },
    // whoever comes for photos
    Step { id: "album", cmd: "media.album", done: |p| p.sequences.glances().any(|g| g.album && g.clips > 0) },
    // (how camera RAW begins, and that a set was evened, nobody did)
    Step { id: "develop", cmd: "page.photo", done: |p| photos(p).any(|c| pn_commands::tools::photo_cull::edited(p, c)) },
    // (the albums of a catalogue come in a bin of its name; albums made here lie at the top until they are put into one)
    Step { id: "lightroom", cmd: "photo.fromLightroom", done: |p| p.sequences.glances().any(|q| q.album && q.bin != 0) },
    // films and photos alike
    Step { id: "deliver", cmd: "page.deliver", done: |p| !p.queue.is_empty() },
];
/// Which of them the project shows to be done.
pub fn done(p: &Project) -> Vec<(&'static str, bool)> {
    STEPS.iter().map(|s| (s.id, (s.done)(p))).collect()
}
pub fn open(s: &mut Session, ui: &mut Ui) {
    s.click(crate::Obj::App, None);
    crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
    ui.bring_section("app/guide");
    ui.relayout()
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    if id != "app.guide" {
        return false;
    }
    if s.open { open(s, ui) } else { s.win.tour.begin(ui.time()) }
    ui.relayout();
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
        let words = words(st.id);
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
// ------------------------------------------------------------------ the first start
/// The same steps one after the other, each with its command and what that does, moving: at the very first start, after its choices, and from the menu while no
/// project is open. It is left at any of them, and does not come again by itself.
#[derive(Default)]
pub struct Tour {
    at: Option<usize>,
    since: f64,
    /// The list is opened after so many frames.
    list: u8,
}
impl Tour {
    pub fn begin(&mut self, now: f64) {
        (self.at, self.since) = (Some(0), now)
    }
    /// The list beside a project that was opened just now: what it shows first is chosen with its first frames.
    pub fn list(&mut self) {
        self.list = 3
    }
    pub fn on(&self) -> bool {
        self.at.is_some()
    }
}
fn words(id: &str) -> &'static str {
    tr(match id {
        "import" => "guide.import",
        "place" => "guide.place",
        "trim" => "guide.trim",
        "grade" => "guide.grade",
        "sound" => "guide.sound",
        "title_step" => "guide.title_step",
        "album" => "guide.album",
        "develop" => "guide.develop",
        "lightroom" => "guide.lightroom",
        _ => "guide.deliver",
    })
    .text
}
/// What is seen at a step: of the command that does it, or of what it comes to.
pub fn shown(id: &str) -> Option<&'static Demo> {
    let cmd = STEPS.iter().find(|s| s.id == id)?.cmd;
    crate::demos::step(id).or_else(|| crate::demos::of(cmd))
}
pub fn frame(s: &mut Session, ui: &mut Ui) {
    // a project that is made or opened while it is shown (⌘N, a drop, the Finder) ends it: it does not stand behind the project and come again when that is closed
    if s.open && s.win.tour.on() {
        s.win.tour.at = None
    }
    if s.win.tour.list > 0 && s.open {
        s.win.tour.list -= 1;
        if s.win.tour.list == 0 { open(s, ui) } else { ui.repaint() }
    }
}
/// True: it was left; the demo project is wanted.
pub fn tour(s: &mut Session, ui: &mut Ui, r: Rect) -> bool {
    let Some(i) = s.win.tour.at else { return false };
    let t = ui.theme;
    let st = &STEPS[i.min(STEPS.len() - 1)];
    let last = i + 1 == STEPS.len();
    let mut r = r;
    let head = r.cut_t(24.0);
    ui.draw.text_in(head, tr("guide.title").text, T15, t.text_1, Align::Left);
    let n = trf("guide.step", &[("n", &(i + 1).to_string()), ("of", &STEPS.len().to_string())]);
    ui.draw.text_in(head, &n, T11, t.text_3, Align::Right);
    r.cut_t(20.0);
    let line = r.cut_t(22.0);
    ui.draw.text_elided(line, words(st.id), T13, t.text_1, Align::Left, Elide::End);
    ui.node(Id::NONE, ("step", st.id), line, Role::Text, words(st.id), |x| {
        x.value(n.clone());
    });
    r.cut_t(6.0);
    // the command that does it, and its key
    let c = r.cut_t(20.0);
    let icon = ui.cmds.get(st.cmd).map_or("", |d| d.icon);
    ui.draw.icon(rect(c.x, c.y, 16.0, c.h), icon, 16.0, t.text_2);
    let name = ui.cmds.label(st.cmd);
    ui.draw.text_in(rect(c.x + 24.0, c.y, c.w - 24.0, c.h), &name, T11, t.text_2, Align::Left);
    if let Some(k) = ui.cmds.shortcut(st.cmd) {
        let w = ui.draw.text.width(&name, T11).ceil();
        let caps = rect(c.x + 24.0 + w + 10.0, c.y, 120.0, c.h);
        let used = ui.draw.text.width(&k.label(), T10).ceil() + 24.0;
        ui.draw_shortcut(rect(caps.x, caps.y, used.min(caps.w), caps.h), &k);
    }
    r.cut_t(24.0);
    if let Some(d) = shown(st.id) {
        let a = rect(r.x, r.y, r.w, if d.picture.is_some() { 150.0 } else { d.rows as f32 * 44.0 + 12.0 });
        let still = ui.reduced_motion();
        let k = if still { 0.0 } else { Demo::phase(ui.time() - s.win.tour.since) };
        d.paint(ui, a, k);
        if still {
            d.paint(ui, rect(a.x, a.b() + 8.0, a.w, a.h), 1.0)
        } else {
            ui.repaint()
        }
        ui.node(Id::NONE, "demo", a, Role::Image, words(st.id), |x| {
            x.value(pn_ui::num!("{k:.2}"));
        });
    }
    let mut foot = r;
    let foot = foot.cut_b(28.0);
    let (mut go, mut demo) = (None, false);
    let free = !ui.any_popup();
    ui.row_in(foot, |ui| {
        if Button::new(tr("guide.leave")).ghost().large().show(ui).clicked {
            go = Some(None)
        }
        ui.right(|ui| {
            if last {
                if Button::new(tr("start.demo")).primary().large().show(ui).clicked {
                    (go, demo) = (Some(None), true)
                }
            } else if Button::new(tr("guide.next")).primary().large().show(ui).clicked || free && (ui.key(Key::Enter) || ui.key(Key::Right)) {
                go = Some(Some(i + 1))
            }
            if i > 0 && (Button::new(tr("guide.before")).large().show(ui).clicked || free && ui.key(Key::Left)) {
                go = Some(Some(i - 1))
            }
        });
    });
    if free && ui.key(Key::Escape) {
        go = Some(None)
    }
    if let Some(to) = go {
        (s.win.tour.at, s.win.tour.since) = (to, ui.time());
        ui.relayout()
    }
    demo
}
