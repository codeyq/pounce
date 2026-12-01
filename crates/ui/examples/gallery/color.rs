use crate::data::{Obj, histogram, section};
use pn_ui::prelude::*;

const LIFT: ParamDesc = ParamDesc::vec4("lift", "Lift").soft(-0.5, 0.5).hard(-2.0, 2.0).def(0.0).comps(&["R", "G", "B", "Y"]).animatable();
const GAMMA: ParamDesc =
    ParamDesc::vec4("gamma", "Gamma").soft(0.0, 2.0).hard(0.05, 8.0).def(1.0).comps(&["R", "G", "B", "Y"]).animatable();
const GAIN: ParamDesc = ParamDesc::vec4("gain", "Gain").soft(0.0, 2.0).hard(0.0, 16.0).def(1.0).comps(&["R", "G", "B", "Y"]).animatable();
const OFFSET: ParamDesc =
    ParamDesc::vec4("offset", "Offset").soft(-0.5, 0.5).hard(-4.0, 4.0).def(0.0).comps(&["R", "G", "B", "Y"]).animatable();
const ZONE: ParamDesc =
    ParamDesc::vec4("dark", "Dark").soft(-1.0, 1.0).hard(-4.0, 4.0).def4([0.0, 0.0, 0.0, 1.0]).comps(&["X", "Y", "Exp", "Sat"]);
const QH: ParamDesc =
    ParamDesc::new("qual_hue", "Hue", ParamKind::Vec3).range(0.0, 1.0).def4([0.5, 1.0, 0.05, 0.0]).comps(&["Center", "Width", "Softness"]);
const QS: ParamDesc =
    ParamDesc::vec4("qual_sat", "Sat").range(0.0, 1.0).def4([0.0, 1.0, 0.0, 0.0]).comps(&["Low", "High", "Low soft", "High soft"]);
const QL: ParamDesc =
    ParamDesc::vec4("qual_lum", "Lum").range(0.0, 1.0).def4([0.0, 1.0, 0.0, 0.0]).comps(&["Low", "High", "Low soft", "High soft"]);

pub struct Page {
    wheels: [[f32; 4]; 5],
    qual: [[f32; 4]; 3],
    curves: [Vec<CurvePoint>; 4],
    hue: Vec<CurvePoint>,
    active: usize,
    hist: Vec<f32>,
    tint: Color,
}
impl Default for Page {
    fn default() -> Self {
        let p = |v: &[[f32; 2]]| v.iter().map(|x| (*x).into()).collect::<Vec<CurvePoint>>();
        Page {
            wheels: [[-0.012, 0.004, 0.021, -0.01], [1.02, 1.0, 0.97, 1.0], [1.06, 1.01, 0.95, 1.08], [0.0; 4], [0.12, -0.2, 0.4, 1.1]],
            qual: [[0.08, 0.16, 0.05, 0.0], [0.18, 0.82, 0.08, 0.1], [0.1, 0.9, 0.06, 0.12]],
            curves: [
                p(&[[0.0, 0.0], [0.22, 0.17], [0.5, 0.52], [0.78, 0.86], [1.0, 1.0]]),
                p(&[[0.0, 0.02], [1.0, 0.98]]),
                vec![],
                p(&[[0.0, 0.0], [0.4, 0.46], [1.0, 0.94]]),
            ],
            hue: p(&[[0.06, 0.5], [0.15, 0.58], [0.3, 0.5], [0.55, 0.36], [0.72, 0.5]]),
            active: 0,
            hist: histogram(256, 3),
            tint: Color::hex(0xE7BF57),
        }
    }
}
fn set(v: &mut [f32; 4], d: &ParamDesc, acts: Vec<ParamAct>) {
    for a in acts {
        match a {
            ParamAct::Set { v: n, .. } => *v = n,
            ParamAct::Reset => *v = d.def,
            _ => {}
        }
    }
}
impl Page {
    pub fn show(&mut self, ui: &mut Ui, r: Rect, sel: &mut Selection<Obj>) {
        let rows = Split::y("gallery.color").pane(Pane::flex(300.0)).pane(Pane::fixed(330.0, 260.0, 480.0)).show(ui, r);
        let c = Split::x("gallery.color.top").pane(Pane::flex(420.0)).pane(Pane::fixed(520.0, 420.0, 800.0)).show(ui, rows[0]);
        Panel::new("curves", pick("Curves", "曲线")).pad().show(ui, c[0], |ui| self.curves(ui, sel));
        Panel::new("hue", pick("Hue against saturation", "色相-饱和")).pad().show(ui, c[1], |ui| self.hue(ui, sel));
        let c = Split::x("gallery.color.bottom").pane(Pane::flex(700.0)).pane(Pane::fixed(520.0, 420.0, 800.0)).show(ui, rows[1]);
        Panel::new("wheels", pick("Wheels", "色轮")).show(ui, c[0], |ui| self.wheels(ui));
        Panel::new("qualifier", pick("Qualifier", "限定器")).pad().show(ui, c[1], |ui| self.qualifier(ui));
    }
    fn wheels(&mut self, ui: &mut Ui) {
        let a = ui.avail().inset2(10.0, 8.0);
        let cells = a.cols_n(5, 16.0);
        let w = [
            ColorWheel::lift(&LIFT),
            ColorWheel::gamma(&GAMMA),
            ColorWheel::gain(&GAIN),
            ColorWheel::offset(&OFFSET),
            ColorWheel::zone(&ZONE),
        ];
        let d = [LIFT, GAMMA, GAIN, OFFSET, ZONE];
        for i in 0..5 {
            let dia = cells[i].w.min(a.h - 68.0);
            let h = w[i].height(dia).min(a.h);
            let key = if i == 2 { KeyState::On } else { KeyState::None };
            let addr = format!("node:12/3.{}", d[i].id);
            let v = ParamVal { v: self.wheels[i], key, addr: &addr, ..Default::default() };
            let acts = w[i].show(ui, rect(cells[i].x, cells[i].y, cells[i].w, h), &v);
            set(&mut self.wheels[i], &d[i], acts);
        }
    }
    fn curves(&mut self, ui: &mut Ui, sel: &mut Selection<Obj>) {
        let t = ui.theme;
        let mut a = ui.avail();
        let mut side = a.cut_r(104.0);
        a.cut_r(10.0);
        let names = [
            ("y", "Y", pick("Luma curve", "亮度曲线"), t.ch_y),
            ("r", "R", pick("Red curve", "红曲线"), t.ch_r),
            ("g", "G", pick("Green curve", "绿曲线"), t.ch_g),
            ("b", "B", pick("Blue curve", "蓝曲线"), t.ch_b),
        ];
        let lines: Vec<CurveLine> = names
            .iter()
            .enumerate()
            .map(|(i, n)| CurveLine {
                key: n.0,
                name: n.2,
                letter: n.1,
                color: n.3,
                pts: &self.curves[i],
                addr: ["node:12/3.curves.y", "node:12/3.curves.r", "node:12/3.curves.g", "node:12/3.curves.b"][i],
            })
            .collect();
        let acts = CurveEditor::new("tone", &lines, self.active).histogram(&self.hist).reference(0.41).probe(Some(0.63)).show(
            ui,
            a,
            sel,
            &|l, i| Obj::Point(l as u32, i as u32),
        );
        for act in acts {
            match act {
                CurveAct::Set { line, pts, .. } => self.curves[line] = pts,
                CurveAct::Activate(l) => self.active = l,
                CurveAct::Reset(l) => self.curves[l].clear(),
            }
        }
        let row = side.cut_t(22.0);
        for (i, c) in row.cols_n(4, 4.0).into_iter().enumerate() {
            if IconButton::letter(names[i].1, Caption::keyed(names[i].0, names[i].2))
                .tint(names[i].3)
                .on(i == self.active)
                .at(c.centered(22.0, 22.0))
                .show(ui)
                .clicked
            {
                self.active = i;
            }
        }
        ui.column(side.pad(0.0, 8.0, 0.0, 0.0), |ui| {
            let mut on = false;
            Checkbox::new(pick("Together##gang", "联动##gang")).show(ui, &mut on);
            section(ui, pick("Tint", "色调"));
            const TINT: ParamDesc = ParamDesc::color("tint", "Tint");
            ui.param_look(Place::Fill, ParamLook::Inline, &TINT, &mut self.tint);
        });
    }
    fn hue(&mut self, ui: &mut Ui, sel: &mut Selection<Obj>) {
        let t = ui.theme;
        let a = ui.avail();
        let lines = [CurveLine {
            key: "hs",
            name: pick("Hue against saturation", "色相-饱和"),
            letter: "",
            color: t.ch_y,
            pts: &self.hue,
            addr: "node:12/3.curves.hue_sat",
        }];
        for act in CurveEditor::new("hue", &lines, 0)
            .shape(CurveShape::Hue)
            .ramp(Ramp::Hue)
            .y_ramp()
            .show(ui, a, sel, &|_, i| Obj::Point(9, i as u32))
        {
            if let CurveAct::Set { pts, .. } = act {
                self.hue = pts;
            }
        }
    }
    fn qualifier(&mut self, ui: &mut Ui) {
        let head = ui.alloc_fill(22.0);
        ui.row_in(head, |ui| {
            Button::new(pick("Pick color##pick", "取色##pick")).icon("eyedropper").show(ui);
            IconButton::new("eyedropper_add", pick("Add colors##add", "加入颜色##add")).show(ui);
            IconButton::new("eyedropper_sub", pick("Remove colors##sub", "移除颜色##sub")).show(ui);
            Button::new(pick("Show key##key", "显示键##key")).icon("matte").show(ui);
        });
        ui.space(6.0);
        let d = [QH, QS, QL];
        let h = histogram(200, 9);
        for i in 0..3 {
            let r = ui.alloc_fill(RangeStrip::HEIGHT);
            let s = match i {
                0 => RangeStrip::hue(&d[0]),
                1 => RangeStrip::band(&d[1], Ramp::Chroma(self.qual[0][0])),
                _ => RangeStrip::band(&d[2], Ramp::Grey),
            };
            let addr = format!("node:12/3.{}", d[i].id);
            let v = ParamVal { v: self.qual[i], addr: &addr, ..Default::default() };
            let acts = s.histogram(&h).show(ui, r, &v);
            set(&mut self.qual[i], &d[i], acts);
        }
    }
}
