use crate::data::section;
use pn_ui::prelude::*;

const MODES: &[Choice] = &[
    Choice::new("normal", "Normal"),
    Choice::new("multiply", "Multiply"),
    Choice::new("screen", "Screen"),
    Choice::new("overlay", "Overlay"),
    Choice::new("softlight", "Soft light"),
];
const FIT: &[Choice] = &[Choice::new("fit", "Fit"), Choice::new("fill", "Fill"), Choice::new("stretch", "Stretch")];
const D: &[ParamDesc] = &[
    ParamDesc::vec2("position", "Position")
        .soft(-1920.0, 1920.0)
        .hard(-30000.0, 30000.0)
        .unit("px")
        .group("Transform")
        .animatable()
        .help("Offset of the picture from its place"),
    ParamDesc::vec2("scale", "Scale").soft(0.0, 200.0).hard(0.0, 5000.0).def(100.0).unit("%").group("Transform").ratio().animatable(),
    ParamDesc::angle("rotation", "Rotation").group("Transform").animatable(),
    ParamDesc::float("opacity", "Opacity").range(0.0, 100.0).def(100.0).unit("%").group("Transform").animatable(),
    ParamDesc::choice("blend", "Blend mode", MODES).group("Compositing"),
    ParamDesc::choice("fit", "Fit", FIT).group("Compositing"),
    ParamDesc::bool("flip", "Flip horizontally").group("Compositing"),
    ParamDesc::float("exposure", "Exposure").range(-4.0, 4.0).unit("stops").group("Color").animatable(),
    ParamDesc::float("contrast", "Contrast").range(0.0, 2.0).def(1.0).group("Color").animatable(),
    ParamDesc::float("temperature", "Temperature").range(2000.0, 12000.0).def(6500.0).unit("K").scale(Scale::Log).group("Color"),
    ParamDesc::vec4("gain", "Gain").soft(0.0, 2.0).def(1.0).comps(&["R", "G", "B", "Y"]).group("Color").animatable(),
    ParamDesc::color("tint", "Tint").def4([0.94, 0.64, 0.24, 1.0]).group("Color"),
    ParamDesc::float("cutoff", "Cutoff").range(20.0, 20000.0).def(1000.0).unit("Hz").scale(Scale::Log).group("Sound"),
    ParamDesc::float("volume", "Volume").range(-70.0, 12.0).unit("dB").scale(Scale::Fader).group("Sound").animatable(),
    ParamDesc::int("repeat", "Repeat").range(1.0, 20.0).def(1.0).group("Sound"),
    ParamDesc::text("title", "Title").group("Text").multiline(),
];
pub struct Page {
    v: Vec<[f32; 4]>,
    size: f32,
    knobs: [f32; 5],
    faders: [f32; 5],
    off: Vec<bool>,
    title: String,
    filter: String,
    last: String,
}
impl Default for Page {
    fn default() -> Self {
        let mut v: Vec<[f32; 4]> = D.iter().map(|d| d.def).collect();
        v[0] = [120.0, -48.5, 0.0, 0.0];
        v[2][0] = -12.5;
        v[7][0] = 0.35;
        v[10] = [1.08, 1.0, 0.94, 1.0];
        v[12][0] = 3200.0;
        v[13][0] = -6.0;
        Page {
            v,
            size: 160.0,
            knobs: [2.5, 0.0, -6.0, 35.0, 18.0],
            faders: [0.0, -4.5, -12.0, 3.0, -0.5],
            off: vec![false; D.len()],
            title: "沙漠 Desert\n第一集".into(),
            filter: String::new(),
            last: String::new(),
        }
    }
}
impl ParamSource for Page {
    fn count(&self) -> usize {
        D.len()
    }
    fn desc(&self, i: usize) -> ParamDesc<'_> {
        D[i]
    }
    fn value(&self, i: usize) -> ParamVal<'_> {
        let (key, prev, next) = match D[i].id {
            "position" => (KeyState::On, true, true),
            "opacity" => (KeyState::Between, true, false),
            "rotation" => (KeyState::Mixed, false, true),
            _ => (KeyState::None, false, false),
        };
        let source = match D[i].id {
            "contrast" => Source::Link("clip:7.contrast"),
            "repeat" => Source::Expr("=2*3"),
            "temperature" => Source::Auto,
            "volume" => Source::Driven,
            _ => Source::Own,
        };
        ParamVal {
            v: self.v[i],
            text: &self.title,
            mixed: D[i].id == "exposure",
            lo: -0.5,
            hi: 0.8,
            key,
            prev,
            next,
            source,
            off: self.off[i],
            reason: (D[i].id == "cutoff").then_some("The track is locked"),
            addr: ADDR[i],
            why: "",
            ratio: D[i].id == "scale",
            result: None,
            exact: None,
        }
    }
    fn act(&mut self, i: usize, act: ParamAct) {
        self.last = format!("{}: {act:?}", D[i].id);
        match act {
            ParamAct::Set { v, .. } => self.v[i] = v,
            ParamAct::Text { s, .. } => self.title = s,
            ParamAct::Reset => self.v[i] = D[i].def,
            ParamAct::Enable(on) => self.off[i] = !on,
            _ => {}
        }
    }
}
const ADDR: [&str; 16] = [
    "clip:12.position",
    "clip:12.scale",
    "clip:12.rotation",
    "clip:12.opacity",
    "clip:12.blend",
    "clip:12.fit",
    "clip:12.flip",
    "clip:12.exposure",
    "clip:12.contrast",
    "clip:12.temperature",
    "clip:12.gain",
    "clip:12.tint",
    "clip:12.cutoff",
    "clip:12.volume",
    "clip:12.repeat",
    "clip:12.title",
];
impl Page {
    pub fn show(&mut self, ui: &mut Ui, r: Rect) {
        let c = Split::x("gallery.params")
            .pane(Pane::fixed(400.0, 300.0, 560.0))
            .pane(Pane::flex(360.0))
            .pane(Pane::fixed(320.0, 280.0, 460.0))
            .show(ui, r);
        let mut filter = std::mem::take(&mut self.filter);
        Panel::new("inspector", pick("Inspector", "检查器"))
            .tools(|ui| {
                IconButton::new("reset", pick("Reset all##reset", "全部重置##reset")).small().show(ui);
            })
            .show(ui, c[0], |ui| {
                let mut a = ui.avail();
                let s = a.cut_t(34.0).inset2(10.0, 6.0);
                SearchField::new(pick("Find parameter##find", "查找参数##find")).at(s).show(ui, &mut filter);
                ScrollArea::vertical("list").show(ui, a, |ui| PropertyGrid::new("grid").filter(&filter).show(ui, self));
            });
        self.filter = filter;
        Panel::new("states", pick("States of one parameter", "同一参数的状态")).show(ui, c[1], |ui| self.states(ui));
        Panel::new("looks", pick("Presentations", "呈现方式")).pad().show(ui, c[2], |ui| self.looks(ui));
    }
    fn states(&mut self, ui: &mut Ui) {
        let t = ui.theme;
        ui.gap(0.0);
        let d = ParamDesc::float("x", "Exposure").range(-4.0, 4.0).unit("stops").animatable().help("Light in the scene");
        let base = ParamVal { v: [0.0; 4], addr: "clip:1.exposure", ..Default::default() };
        let m = [0.85, 0.0, 0.0, 0.0];
        let rows: Vec<(&str, u8, ParamVal)> = vec![
            (pick("Default", "默认"), 0, base),
            (pick("Hover", "悬停"), 1, base),
            (pick("Modified", "已修改"), 0, ParamVal { v: m, ..base }),
            (pick("Subject", "主体"), 0, ParamVal { v: m, addr: "clip:1.subject", ..base }),
            (pick("Between keys", "关键帧之间"), 0, ParamVal { v: m, key: KeyState::Between, prev: true, next: true, ..base }),
            (pick("On a key", "在关键帧上"), 0, ParamVal { v: m, key: KeyState::On, prev: true, ..base }),
            (pick("Keys differ", "关键帧不同"), 0, ParamVal { v: m, key: KeyState::Mixed, ..base }),
            (pick("Several values", "多个值"), 0, ParamVal { v: m, mixed: true, lo: -1.0, hi: 1.5, ..base }),
            (pick("Linked", "已链接"), 0, ParamVal { v: m, source: Source::Link("clip:7.exposure"), ..base }),
            (pick("Expression", "表达式"), 0, ParamVal { v: m, source: Source::Expr("=1/2"), ..base }),
            (pick("Automatic", "自动"), 0, ParamVal { v: m, source: Source::Auto, ..base }),
            (pick("Driven", "受驱动"), 0, ParamVal { v: m, source: Source::Driven, ..base }),
            (pick("Disabled (D)", "停用 (D)"), 0, ParamVal { v: m, off: true, ..base }),
            (pick("Unavailable", "不可用"), 0, ParamVal { v: m, reason: Some(pick("The track is locked", "轨道已锁定")), ..base }),
            (pick("At its limit", "到达极限"), 0, ParamVal { v: [4.0, 0.0, 0.0, 0.0], ..base }),
        ];
        if ui.subject().is_empty() {
            ui.set_subject("clip:1.subject");
        }
        for (i, (name, f, v)) in rows.iter().enumerate() {
            let mut row = ui.alloc_fill(dim::ROW);
            let l = row.cut_l(104.0);
            ui.draw.text_in(l.inset2(10.0, 0.0), name, T10, t.text_3, Align::Left);
            ui.scope(i, |ui| ui.forced(*f, |ui| ui.param_at(row, &d, v, ParamLook::Row)));
            ui.draw.hline(row.x - 104.0, row.b(), row.w + 104.0, t.line_soft);
        }
        ui.space(12.0);
        let s = self.last.clone();
        Label::new(&s).color(t.text_3).wrap(3).fill().show(ui);
    }
    fn looks(&mut self, ui: &mut Ui) {
        section(ui, pick("Inline", "单行"));
        const I: ParamDesc = ParamDesc::float("size", "Card size").range(96.0, 256.0).def(160.0).unit("pt");
        ui.param_look(Place::Fill, ParamLook::Inline, &I, &mut self.size);
        section(ui, pick("Knobs", "旋钮"));
        const K: [ParamDesc; 5] = [
            ParamDesc::float("low", "Low").range(-18.0, 18.0).unit("dB"),
            ParamDesc::float("mid", "Mid").range(-18.0, 18.0).unit("dB"),
            ParamDesc::float("high", "High").range(-18.0, 18.0).unit("dB"),
            ParamDesc::float("pan", "Pan").range(-100.0, 100.0),
            ParamDesc::float("drive", "Drive").range(0.0, 100.0).unit("%"),
        ];
        let r = ui.alloc_fill(60.0);
        for (i, c) in r.cols_n(5, 6.0).into_iter().enumerate() {
            ui.param_look(Place::At(c), ParamLook::Knob, &K[i], &mut self.knobs[i]);
        }
        section(ui, pick("Faders", "推子"));
        const F: [ParamDesc; 5] = [
            ParamDesc::float("a1", "A1").range(-70.0, 12.0).unit("dB").scale(Scale::Fader).animatable(),
            ParamDesc::float("a2", "A2").range(-70.0, 12.0).unit("dB").scale(Scale::Fader),
            ParamDesc::float("a3", "A3").range(-70.0, 12.0).unit("dB").scale(Scale::Fader),
            ParamDesc::float("a4", "A4").range(-70.0, 12.0).unit("dB").scale(Scale::Fader),
            ParamDesc::float("main", "Main").range(-70.0, 12.0).unit("dB").scale(Scale::Fader),
        ];
        let r = ui.alloc_fill(220.0);
        for (i, c) in r.cols_n(5, 6.0).into_iter().enumerate() {
            ui.param_look(Place::At(c), ParamLook::Fader, &F[i], &mut self.faders[i]);
        }
        section(ui, pick("Swatches", "色板"));
        const C: ParamDesc = ParamDesc::color("fill", "Fill");
        let mut c = Color::from_array(self.v[11]);
        ui.param(&C, &mut c);
        self.v[11] = c.to_array();
    }
}
