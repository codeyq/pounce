//! Objects, commands and sample data of the gallery.
use pn_ui::prelude::*;

/// Everything selectable in the gallery.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Obj {
    Media(u32),
    Clip(u32),
    Point(u32, u32),
    Node(u32),
    Key(u32, u32),
    Vertex(u32),
}
impl Default for Obj {
    fn default() -> Self {
        Obj::Media(0)
    }
}
pub fn kind(o: &Obj) -> u64 {
    match o {
        Obj::Media(_) => 0,
        Obj::Clip(_) => 1,
        Obj::Point(l, _) => 100 + *l as u64,
        Obj::Node(_) => 3,
        Obj::Key(..) => 4,
        Obj::Vertex(_) => 5,
    }
}
pub const CMDS: &[CmdDef] = &[
    cmd("edit.undo", "Undo", "撤销").key("cmd+z").icon("undo"),
    cmd("file.overwrite", "Replace file", "替换文件").icon("export"),
    cmd("file.import", "Import media", "导入媒体").key("cmd+i").icon("import"),
    cmd("toggle.snap", "Snapping", "吸附").key("n").icon("snap").toggle(),
    cmd("cut.split", "Split", "分割").key("b").icon("split").hold(),
    cmd("play.toggle", "Play / stop", "播放 / 停止").key("space").icon("play").eager(),
    cmd("play.loop", "Loop", "循环").key("cmd+l").icon("loop").toggle(),
    cmd("step.back", "Back one frame", "上一帧").key("left").icon("step_back").repeat(),
    cmd("step.forward", "Forward one frame", "下一帧").key("right").icon("step_forward").repeat(),
    cmd("go.start", "Go to start", "到开头").key("home").icon("go_start"),
    cmd("go.end", "Go to end", "到结尾").key("end").icon("go_end"),
    cmd("mark.in", "Mark in", "入点").key("i").icon("mark_in"),
    cmd("mark.out", "Mark out", "出点").key("o").icon("mark_out"),
    cmd("page.controls", "Controls page", "控件页").key("cmd+1"),
    cmd("page.params", "Parameters page", "参数页").key("cmd+2"),
    cmd("page.color", "Color page", "调色页").key("cmd+3"),
];
pub fn menus() -> Vec<Menu> {
    let app = Menu::titled(tr("ui.none"))
        .role(pn_ui::widgets::MenuRole::About, pick("About Pounce", "关于 Pounce"))
        .sep()
        .role(pn_ui::widgets::MenuRole::Hide, pick("Hide", "隐藏"))
        .role(pn_ui::widgets::MenuRole::HideOthers, pick("Hide others", "隐藏其他"))
        .sep()
        .role(pn_ui::widgets::MenuRole::Quit, pick("Quit", "退出"));
    let mut edit = Menu::new()
        .cmd("edit.undo")
        .sep()
        .cmd("object.cut")
        .cmd("object.copy")
        .cmd("object.paste")
        .sep()
        .cmd("selection.all")
        .cmd("selection.none");
    edit.title = pick("Edit", "编辑").into();
    let mut view = Menu::new()
        .cmd("page.controls")
        .cmd("page.params")
        .cmd("page.color")
        .sep()
        .cmd("toggle.snap")
        .cmd("app.palette")
        .sep()
        .role(pn_ui::widgets::MenuRole::FullScreen, pick("Enter full screen", "进入全屏"));
    view.title = pick("View", "显示").into();
    vec![app, edit, view]
}
/// Deterministic noise 0..1.
pub fn noise(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x5851_F42D;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}
pub fn smooth(x: f32, seed: u32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let f = f * f * (3.0 - 2.0 * f);
    let (a, b) = (noise(i as i32 as u32 ^ seed), noise((i + 1.0) as i32 as u32 ^ seed));
    a + (b - a) * f
}
/// Histogram with a few humps.
pub fn histogram(n: usize, seed: u32) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let x = i as f32 / n as f32;
            let hump = |c: f32, w: f32, h: f32| h * (-((x - c) / w).powi(2)).exp();
            ((hump(0.18, 0.07, 0.55) + hump(0.42, 0.12, 0.85) + hump(0.74, 0.06, 0.4)) * (0.8 + 0.35 * smooth(x * 60.0, seed))).min(1.0)
        })
        .collect()
}
/// Titled panel body.
pub fn section(ui: &mut Ui, title: &str) {
    let t = ui.theme;
    ui.space(8.0);
    let r = ui.alloc_fill(18.0);
    ui.draw.text_in(r, title, T11.weight(600), t.text_2, Align::Left);
}
