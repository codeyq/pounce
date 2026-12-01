//! Widget gallery. `--shot out.png [--page color] [--size 1440x900] [--scale 2] [--lang zh] [--script file] [--dump] [--audit]` renders
//! offscreen (`--page all` writes one picture per page), `--bench` measures frames, otherwise a window opens (`--close 3` closes it again).
mod color;
mod controls;
mod data;
mod graph;
mod lists;
mod params;
mod stress;
mod time;
mod tokens;
mod viewer;

use data::Obj;
use pn_ui::core::Headless;
use pn_ui::i18n::set_lang;
use pn_ui::prelude::*;

const PAGES: [(&str, &str, &str, &str); 9] = [
    ("controls", "Controls", "控件", "layout"),
    ("params", "Parameters", "参数", "page_edit"),
    ("color", "Color", "调色", "page_color"),
    ("time", "Time", "时间", "page_media"),
    ("lists", "Lists", "列表", "list_view"),
    ("graph", "Nodes", "节点", "node_parallel"),
    ("viewer", "On-screen controls", "屏上控件", "window_circle"),
    ("tokens", "Tokens", "基础", "wheel"),
    ("stress", "Stress", "压力", "gpu"),
];
pub struct Gallery {
    page: usize,
    pub sel: Selection<Obj>,
    palette: bool,
    question: bool,
    controls: controls::Page,
    params: params::Page,
    color: color::Page,
    time: time::Page,
    lists: lists::Page,
    graph: graph::Page,
    viewer: viewer::Page,
    stress: stress::Page,
    log: String,
}
impl Gallery {
    fn new(ui: &mut Ui) -> Gallery {
        ui.cmds.register(data::CMDS);
        Gallery {
            page: 0,
            sel: Selection::with_kind(data::kind),
            palette: false,
            question: false,
            controls: Default::default(),
            params: Default::default(),
            color: Default::default(),
            time: Default::default(),
            lists: Default::default(),
            graph: Default::default(),
            viewer: Default::default(),
            stress: Default::default(),
            log: String::new(),
        }
    }
    fn open(&mut self, name: &str) -> bool {
        match PAGES.iter().position(|p| p.0 == name) {
            Some(i) => {
                self.page = i;
                true
            }
            None => false,
        }
    }
    fn frame(&mut self, ui: &mut Ui) {
        let t = ui.theme;
        ui.cmds.enable("edit.undo", Err(pick("Nothing to undo", "没有可撤销的操作")));
        ui.cmds.set_on("toggle.snap", self.controls.snap);
        let mut r = ui.screen();
        let top = r.cut_t(dim::TOP);
        let bottom = r.cut_b(dim::BOTTOM);
        self.top(ui, top);
        ui.draw.rect(r, t.bg_app);
        match PAGES[self.page].0 {
            "controls" => self.controls.show(ui, r),
            "params" => self.params.show(ui, r),
            "color" => self.color.show(ui, r, &mut self.sel),
            "time" => self.time.show(ui, r, &mut self.sel),
            "lists" => self.lists.show(ui, r, &mut self.sel),
            "graph" => self.graph.show(ui, r, &mut self.sel),
            "viewer" => self.viewer.show(ui, r, &mut self.sel),
            "tokens" => tokens::show(ui, r),
            _ => self.stress.show(ui, r),
        }
        self.bottom(ui, bottom);
        if ui.command("app.palette") {
            self.palette = true;
        }
        let extra = [PaletteItem {
            id: "param:exposure".into(),
            text: pick("Exposure", "曝光").into(),
            path: pick("Parameters", "参数").into(),
            icon: "wheel".into(),
            section: pick("Parameters", "参数").into(),
            words: "baoguang".into(),
            ..Default::default()
        }];
        Palette::show(ui, &mut self.palette, &extra);
        if ui.command("file.overwrite") {
            self.question = true;
        }
        if self.question {
            let q = Question::new(
                "overwrite",
                pick("Replace EP01_v7.mov?", "替换 EP01_v7.mov？"),
                pick("The file on disk, 2.1 GB, 25 Nov 2026 10:42, will be lost.", "磁盘上的文件（2.1 GB，2026-11-25 10:42）将丢失。"),
                pick("Keep##keep", "保留##keep"),
                pick("Replace##replace", "替换##replace"),
            );
            if q.show(ui) != Answer::None {
                self.question = false;
            }
        }
        for s in ui.drain::<Subject>() {
            self.log = s.0;
        }
        if let Some((c, phase)) = ui.any_command() {
            self.log = format!("{c} {phase:?}");
            match c.as_str() {
                "toggle.snap" => self.controls.snap ^= true,
                c if c.starts_with("page.") => {
                    self.open(&c[5..]);
                }
                "selection.up" => {
                    self.sel.clear();
                    ui.set_subject("");
                }
                _ => {}
            }
        }
    }
    fn top(&mut self, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        ui.draw.rect(r, t.bg_header);
        ui.draw.hline(r.x, r.b() - ui.draw.hair(), r.w, t.bg_app);
        ui.title_bar(r);
        let mut x = r;
        x.cut_l(ui.plat.titlebar_inset().max(12.0));
        x.cut_r(12.0);
        ui.draw.icon(x.cut_l(16.0), "pounce", 16.0, t.text_2);
        x.cut_l(8.0);
        ui.draw.text_in(x, pick("Interface gallery", "界面图库"), T12.weight(600), t.text_1, Align::Left);
        ui.row_right_in(x, |ui| {
            IconButton::cmd("app.palette").large().show(ui);
            let zh = pn_ui::i18n::lang() == Lang::Zh;
            if Button::new(if zh { "English##lang" } else { "中文##lang" }).ghost().show(ui).clicked {
                set_lang(if zh { Lang::En } else { Lang::Zh });
                ui.relayout();
            }
            Button::cmd("file.overwrite").ghost().show(ui);
            let s = ui.stats;
            if s.frames > 0 {
                let x = format!("{:.2} ms  GPU {:.2} ms  {:.0} Hz", s.cpu_ms, s.gpu_ms, s.hz);
                Label::new(&x).font(N11).color(t.text_3).show(ui);
            }
        });
    }
    fn bottom(&mut self, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        ui.draw.rect(r, t.bg_header);
        ui.draw.hline(r.x, r.y, r.w, t.bg_app);
        let mut x = r;
        for (i, p) in PAGES.iter().enumerate() {
            let name = pick(p.1, p.2);
            let on = i == self.page;
            let f = T12.weight(if on { 600 } else { 400 });
            let w = (ui.draw.text.width(name, T12.weight(600)) + 46.0).ceil();
            let b = x.cut_l(w);
            let id = ui.make_id(p.0);
            let o = ui.interact(b, id, Sense::CLICK);
            ui.accept_first_click(b);
            if o.clicked {
                self.page = i;
                ui.relayout();
            }
            if on {
                ui.draw.rect(b, t.bg_panel);
                ui.draw.slit(vec2(b.x + 10.0, b.cy()), 4.5, 13.0, t.accent, None);
            } else if o.hovered {
                ui.draw.rect(b, t.bg_hover);
            }
            let ink = if on || o.hovered { t.text_1 } else { t.text_3 };
            ui.draw.icon(rect(b.x + 16.0, b.y, 16.0, b.h), p.3, 14.0, ink);
            ui.draw.text_in(rect(b.x + 36.0, b.y, b.w - 36.0, b.h), name, f, ink, Align::Left);
            ui.node(id, p.0, b, Role::Tab, name, |n| {
                n.flag(Flags::SELECTED, on);
            });
        }
        x.cut_l(16.0);
        let hint = ui.hint().to_string();
        let subject = self.log.clone();
        let w = ui.draw.text.width(&subject, T11).ceil().min(x.w * 0.4);
        let l = x.cut_l(w);
        ui.draw.text_in(l, &subject, T11, t.text_2, Align::Left);
        x.cut_l(12.0);
        ui.draw.text_in(x, &hint, T11, t.text_3, Align::Left);
    }
}
fn main() -> pn_base::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let has = |k: &str| args.iter().any(|a| a == k);
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let num = |k: &str, d: f32| get(k).and_then(|s| s.parse().ok()).unwrap_or(d);
    if let Some(l) = get("--lang").and_then(|l| Lang::parse(&l)) {
        set_lang(l);
    }
    let scale = num("--scale", 2.0);
    let size = get("--size").unwrap_or("1440x900".into());
    let (w, h) = size.split_once('x').and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?))).unwrap_or((1440.0, 900.0));
    let page = get("--page").unwrap_or("controls".into());
    if has("--bench") {
        return stress::bench(w, h, scale);
    }
    if let Some(out) = get("--shot") {
        let names: Vec<&str> = if page == "all" { PAGES.iter().map(|p| p.0).collect() } else { vec![page.as_str()] };
        for name in names {
            let mut hl = Headless::new(w, h, scale);
            let mut g = Gallery::new(&mut hl.ui);
            pn_base::ensure!(g.open(name), "no page '{name}'");
            let mut f = |ui: &mut Ui| g.frame(ui);
            hl.settle(1.0, &mut f);
            if let Some(s) = get("--script") {
                hl.run(&std::fs::read_to_string(s)?, &mut f)?;
            }
            let path = if page == "all" { out.replace(".png", &format!("-{name}.png")) } else { out.clone() };
            hl.save_png(&path)?;
            let (i, gl, ops) = hl.ui.draw.stats();
            println!("{path}: {i} primitives, {gl} glyphs, {ops} draws, cpu {:.2} ms, gpu {:.2} ms", hl.cpu_ms, hl.gpu_ms);
            if has("--dump") {
                println!("{}", hl.dump());
            }
            if has("--audit") {
                for v in hl.consistency_audit(&mut f) {
                    println!("{v}");
                }
            }
        }
        return Ok(());
    }
    let o = pn_ui::shell::RunOpts {
        title: "Pounce gallery".into(),
        app_id: "app.pounce.gallery".into(),
        single_instance: false,
        size: get("--size").map(|_| (w, h)),
        auto_close: get("--close").and_then(|s| s.parse().ok()),
        activate: !has("--quiet"),
        ..Default::default()
    };
    struct Win(Gallery);
    impl pn_ui::shell::App for Win {
        fn ui(&mut self, ui: &mut Ui) {
            self.0.frame(ui)
        }
        fn menus(&mut self) -> Vec<Menu> {
            data::menus()
        }
    }
    pn_ui::shell::run(o, move |c| {
        let mut g = Gallery::new(c.ui);
        g.open(&page);
        Box::new(Win(g))
    })
}
