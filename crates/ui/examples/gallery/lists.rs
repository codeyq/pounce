use crate::data::{Obj, noise};
use pn_ui::prelude::*;
use std::collections::HashSet;

pub struct Page {
    open: HashSet<u32>,
    sort: Sort,
    card: f32,
    renamed: Option<(u32, String)>,
}
impl Default for Page {
    fn default() -> Self {
        Page { open: [0, 2].into(), sort: vec![("name".into(), false)], card: 150.0, renamed: None }
    }
}
fn media_name(i: u32) -> String {
    format!("A{:03}_C{:03}_0427.mov", 1 + i / 24, 1 + i % 24)
}
impl Page {
    pub fn show(&mut self, ui: &mut Ui, r: Rect, sel: &mut Selection<Obj>) {
        if sel.is_empty() && ui.frame_no() < 2 {
            for i in [3, 4, 9] {
                sel.add(Obj::Media(i));
            }
            sel.lead = Some(Obj::Media(4));
        }
        let rows = Split::y("gallery.lists").pane(Pane::flex(300.0)).pane(Pane::fixed(300.0, 200.0, 460.0)).show(ui, r);
        let c = Split::x("gallery.lists.top")
            .pane(Pane::fixed(260.0, 200.0, 360.0).rail("panel_left", "Bins"))
            .pane(Pane::flex(420.0))
            .pane(Pane::fixed(280.0, 220.0, 400.0))
            .show(ui, rows[0]);
        Panel::new("bins", pick("Bins", "素材箱")).show(ui, c[0], |ui| self.tree(ui, sel));
        const SIZE: ParamDesc = ParamDesc::float("card", "Card size").range(96.0, 256.0).def(150.0).unit("pt");
        let mut card = self.card;
        Panel::new("grid", pick("Media", "媒体"))
            .tools(|ui| {
                IconButton::new("grid_view", pick("Grid##grid", "网格##grid")).small().on(true).show(ui);
                IconButton::new("list_view", pick("List##list", "列表##list")).small().show(ui);
                ui.param_look(Place::W(190.0), ParamLook::Inline, &SIZE, &mut card);
            })
            .show(ui, c[1], |ui| self.grid(ui, sel));
        self.card = card;
        Panel::new("list", pick("100,000 rows", "十万行")).show(ui, c[2], |ui| {
            let a = ui.avail();
            ListView::new("rows").stripes().show(ui, a, &Many, sel, |ui, i, r, it| {
                let t = ui.theme;
                let mut x = r.inset2(10.0, 0.0);
                ui.draw.icon(x.cut_l(14.0), "film", 14.0, t.promote_if(t.text_3, it.lit));
                x.cut_l(6.0);
                let n = x.cut_r(56.0);
                ui.draw.text_in(n, &format!("{i}"), N11, t.promote_if(t.text_3, it.lit), Align::Right);
                ui.draw.text_elided(x, &media_name(i as u32), T11, t.promote_if(t.text_2, it.lit), Align::Left, Elide::Middle);
            });
        });
        Panel::new("table", pick("Index", "索引")).show(ui, rows[1], |ui| self.table(ui, sel));
    }
    fn tree(&mut self, ui: &mut Ui, sel: &mut Selection<Obj>) {
        let mut rows = vec![];
        let top = [
            (0u32, pick("Desert", "沙漠"), "bin"),
            (1, pick("Interviews", "采访"), "bin"),
            (2, pick("Music", "音乐"), "bin"),
            (3, pick("Timelines", "时间线"), "bin"),
            (4, pick("Smart: 4K drone", "智能：4K 航拍"), "smart_bin"),
        ];
        let kids: Vec<String> = (0..4).map(media_name).collect();
        for (k, name, icon) in top {
            let mut row = TreeRow::new(Obj::Media(1000 + k), 0, icon, name);
            row.container = true;
            row.open = (k < 3).then(|| self.open.contains(&k));
            row.count = Some([48, 12, 7, 3, 21][k as usize]);
            row.bold = k == 0;
            rows.push(row);
            if self.open.contains(&k) {
                for (j, n) in kids.iter().enumerate() {
                    let mut r = TreeRow::new(Obj::Media(2000 + k * 10 + j as u32), 1, if k == 2 { "music" } else { "film" }, n.as_str());
                    r.chip = (j % 2 == 0).then(|| LABELS[(k as usize * 3 + j) % 16].chip(ui.theme));
                    r.dim = j == 3;
                    rows.push(r);
                }
            }
        }
        let a = ui.avail();
        let out = TreeView::new("tree").show(ui, a, &rows, sel);
        if let Some((Obj::Media(k), _)) = out.toggled {
            let k = k - 1000;
            if !self.open.remove(&k) {
                self.open.insert(k);
            }
            ui.relayout();
        }
        if let Some((Obj::Media(k), s)) = out.renamed {
            self.renamed = Some((k, s));
        }
    }
    fn grid(&mut self, ui: &mut Ui, sel: &mut Selection<Obj>) {
        let a = ui.avail();
        let w = self.card;
        let keys: Vec<Obj> = (0..60).map(Obj::Media).collect();
        ThumbGrid::new("grid", w, w * 9.0 / 16.0 + 24.0).show(ui, a, &keys, sel, |ui, i, r, it| {
            let t = ui.theme;
            let mut c = r;
            let pic = c.cut_t(r.w * 9.0 / 16.0);
            let h = noise(i as u32 * 13);
            ui.draw.rrect(pic, R3, Fill::Linear(Color::from_hsv(h, 0.35, 0.42), Color::from_hsv(h + 0.08, 0.5, 0.16), vec2(0.6, 0.8)));
            let tc = format!("00:{:02}:{:02}", i % 4, (i * 17) % 60);
            let w = ui.draw.text.width(&tc, N10).ceil() + 8.0;
            ui.plate(pic.r() - w - 4.0, pic.b() - 18.0, &tc, N10);
            if i % 5 == 0 {
                ui.badge(pic.x + 4.0, pic.y + 11.0, "ProRes", None);
            }
            ui.draw.text_elided(
                c.inset2(2.0, 0.0),
                &media_name(i as u32),
                T10,
                if it.lit { t.text_1 } else { t.text_2 },
                Align::Left,
                Elide::Middle,
            );
        });
    }
    fn table(&mut self, ui: &mut Ui, sel: &mut Selection<Obj>) {
        let cols = [
            Col::new("name", pick("Name", "名称"), 220.0),
            Col::new("in", pick("In", "入点"), 90.0).numeric(),
            Col::new("dur", pick("Duration", "时长"), 90.0).numeric(),
            Col::new("codec", pick("Codec", "编码"), 110.0),
            Col::new("size", pick("Size", "尺寸"), 100.0).numeric(),
            Col::new("rate", pick("Rate", "帧率"), 70.0).numeric(),
            Col::new("note", pick("Note", "备注"), 260.0),
        ];
        let keys: Vec<Obj> = (0..400).map(Obj::Clip).collect();
        let a = ui.avail();
        Table::new("index", &cols).show(ui, a, &keys, sel, &mut self.sort, |ui, i, col, r, it| {
            let i = i as u32;
            let s = match col {
                "name" => media_name(i),
                "in" => format!("01:00:{:02}:{:02}", i / 2 % 60, i * 7 % 24),
                "dur" => format!("00:00:{:02}:{:02}", i % 12, i * 5 % 24),
                "codec" => ["ProRes 422 HQ", "H.265 10 bit", "XAVC S-I", "ProRes RAW"][i as usize % 4].into(),
                "size" => "3840 x 2160".into(),
                "rate" => ["24", "25", "23.976", "59.94"][i as usize % 4].into(),
                _ => [pick("Wide, golden hour", "大全景，黄金时刻"), "", pick("Focus soft", "焦点偏软")][i as usize % 3].into(),
            };
            let num = matches!(col, "in" | "dur" | "size" | "rate");
            let c = ui.theme.text_2;
            ui.cell(r, &s, if num { N11 } else { T11 }, c, if num { Align::Right } else { Align::Left }, it.lit, col == "name");
        });
    }
}
struct Many;
impl Keys<Obj> for Many {
    fn count(&self) -> usize {
        100_000
    }
    fn key(&self, i: usize) -> Obj {
        Obj::Media(i as u32)
    }
    fn find(&self, k: &Obj) -> Option<usize> {
        match k {
            Obj::Media(i) if *i < 100_000 => Some(*i as usize),
            _ => None,
        }
    }
}
