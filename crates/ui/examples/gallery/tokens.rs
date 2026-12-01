use crate::data::section;
use pn_ui::prelude::*;

pub fn show(ui: &mut Ui, r: Rect) {
    let c = Split::x("gallery.tokens")
        .pane(Pane::fixed(420.0, 320.0, 560.0))
        .pane(Pane::fixed(360.0, 300.0, 460.0))
        .pane(Pane::flex(400.0))
        .show(ui, r);
    Panel::new("colors", pick("Colors", "颜色")).pad().show(ui, c[0], |ui| {
        let a = ui.avail();
        ScrollArea::vertical("colors").show(ui, a, |ui| {
            ui.gap(0.0);
            for (name, col) in ui.theme.tokens() {
                let t = ui.theme;
                let mut row = ui.alloc_fill(20.0);
                let s = row.cut_l(44.0);
                ui.draw.rrect(s.centered(40.0, 16.0), R2, col);
                let h = ui.draw.hair();
                ui.draw.stroke(s.centered(40.0, 16.0), R2, h, t.swatch_edge);
                row.cut_l(8.0);
                let hex = row.cut_r(80.0);
                ui.draw.text_in(row, &name.replacen('_', ".", 1), T11, t.text_2, Align::Left);
                ui.draw.text_in(hex, &col.to_hex(), N10, t.text_3, Align::Right);
            }
        });
    });
    Panel::new("type", pick("Type and shapes", "文字与图形")).pad().show(ui, c[1], |ui| {
        let t = ui.theme;
        ui.gap(4.0);
        for (f, s) in [
            (T10, "T10 Badges 角标 ruler labels"),
            (T11, "T11 Body 正文 labels, values"),
            (T11.weight(500), "T11 500 Buttons 按钮"),
            (T11.weight(600), "T11 600 Panel titles 标题"),
            (T12, "T12 Pages 页面"),
            (T12.weight(600), "T12 600 Project 项目"),
            (T13, "T13 Section 分组"),
            (T15, "T15 Question 提问"),
            (T20, "T20 Start 开始"),
            (N10, "01:00:12:08  −100.0"),
            (N11, "01:00:12:08  −100.0  +12.0 dB"),
            (N13, "01:00:12:08"),
            (N18, "01:00:12:08"),
            (N28, "−23.1 LUFS"),
            (MONO, "A001_C003_0427_R2X8.mov"),
        ] {
            Label::new(s).font(f).color(t.text_1).show(ui);
        }
        let r = ui.alloc_fill(34.0);
        ui.draw.icon(rect(r.x, r.y, 24.0, r.h), "pounce", 24.0, t.text_1);
        ui.draw.wordmark(rect(r.x + 32.0, r.y, r.w, r.h), 24.0, t.text_1);
        section(ui, pick("Shapes", "图形"));
        let r = ui.alloc_fill(120.0);
        let c = vec2(r.x + 44.0, r.y + 56.0);
        ui.draw.ring(c, 40.0, 5.0, t.line_strong);
        ui.draw.arc(c, 30.0, 4.0, 0.6, 4.4, t.accent, t.err, false);
        ui.draw.bezier(
            [vec2(c.x + 60.0, c.y - 30.0), vec2(c.x + 110.0, c.y - 30.0), vec2(c.x + 90.0, c.y + 30.0), vec2(c.x + 150.0, c.y + 30.0)],
            1.5,
            t.text_2,
            t.text_2,
        );
        ui.draw.polyline(
            &[vec2(c.x + 60.0, c.y + 44.0), vec2(c.x + 80.0, c.y + 4.0), vec2(c.x + 100.0, c.y + 44.0), vec2(c.x + 120.0, c.y + 4.0)],
            6.0,
            t.accent.alpha(0.5),
            false,
        );
        ui.draw.slit(vec2(c.x + 180.0, c.y), 5.0, 13.0, t.text_1, None);
        ui.draw.slit(vec2(c.x + 200.0, c.y), 14.0, 36.0, t.accent, None);
        ui.draw.dashed_rect(rect(c.x + 216.0, c.y - 20.0, 44.0, 40.0), 1.0, t.sel_edge, 4.0, 3.0, 0.0);
        ui.draw.checker(rect(c.x + 268.0, c.y - 20.0, 40.0, 40.0), R4, 4.0, t.checker_0, t.checker_1);
        ui.draw.rrect(rect(r.x, r.b() - 8.0, r.w, 8.0), R3, Fill::Hue(vec2(1.0, 0.0)));
        Label::new("😀🎬 emoji 🐈‍⬛ fallback ɢɑɐ").font(T12).show(ui);
    });
    Panel::new("icons", pick("Icons", "图标")).pad().show(ui, c[2], |ui| {
        let t = ui.theme;
        let a = ui.avail();
        let names: Vec<String> = ui.draw.icons.names().map(str::to_string).collect();
        let cols = (a.w / 30.0).floor().max(1.0) as usize;
        for (i, n) in names.iter().enumerate() {
            let b = rect(a.x + (i % cols) as f32 * 30.0, a.y + (i / cols) as f32 * 30.0, 28.0, 28.0);
            if b.b() > a.b() {
                break;
            }
            let id = ui.make_id(n.as_str());
            let o = ui.interact(b, id, Sense::HOVER);
            if o.hovered {
                ui.draw.rrect(b, R3, t.bg_hover);
                ui.set_hint(n);
            }
            ui.tooltip(&o, n, None, None);
            ui.draw.icon(b, n, 16.0, if o.hovered { t.text_1 } else { t.text_2 });
        }
    });
}
