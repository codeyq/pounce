use crate::data::{Obj, noise, smooth};
use pn_base::FrameRate;
use pn_ui::prelude::*;

const OPACITY: ParamDesc = ParamDesc::float("opacity", "Opacity").range(0.0, 100.0).def(100.0).unit("%").animatable();
const POS: ParamDesc = ParamDesc::float("position", "Position X").soft(-1920.0, 1920.0).unit("px").animatable();
const ROT: ParamDesc = ParamDesc::angle("rotation", "Rotation").animatable();
const VOL: ParamDesc = ParamDesc::float("volume", "Volume").range(-70.0, 12.0).unit("dB").scale(Scale::Fader);

pub struct Page {
    base: TimeBase,
    view: View,
    keys_view: View,
    frame: i64,
    marks: (i64, i64),
    speed: f32,
    keys: [Vec<KeyMark>; 3],
    base_keys: [Vec<KeyMark>; 3],
    graph: [Option<f32>; 3],
    vol: [f32; 6],
    playing: bool,
    meters: Vec<Ballistics>,
}
impl Default for Page {
    fn default() -> Self {
        let k = |v: &[(f64, f32, KeyInterp)]| v.iter().map(|x| KeyMark::new(x.0, x.1, x.2)).collect::<Vec<_>>();
        let keys = [
            k(&[
                (12.0, 0.0, KeyInterp::Bezier),
                (48.0, 100.0, KeyInterp::Hold),
                (140.0, 60.0, KeyInterp::Linear),
                (190.0, 100.0, KeyInterp::Linear),
            ]),
            k(&[(0.0, -480.0, KeyInterp::Bezier), (96.0, 120.0, KeyInterp::Bezier), (200.0, 0.0, KeyInterp::Linear)]),
            k(&[(48.0, 0.0, KeyInterp::Linear), (160.0, -24.0, KeyInterp::Linear)]),
        ];
        Page {
            base: TimeBase { rate: FrameRate::new(24, 1), drop: false, start: 86400 },
            view: View { x: 0.0, y: 0.0, zx: 2.2, zy: 1.0 },
            keys_view: View { x: -8.0, y: 0.0, zx: 2.0, zy: 1.0 },
            frame: 96,
            marks: (60, 340),
            speed: 0.0,
            base_keys: keys.clone(),
            keys,
            graph: [Some(96.0), None, None],
            vol: [-3.0, -6.0, -12.0, 0.0, -20.0, -1.5],
            playing: false,
            meters: (0..8)
                .map(|i| {
                    let mut b = Ballistics::default();
                    b.feed(
                        [-4.0, -5.5, -9.0, -14.0, -22.0, -31.0, -0.4, -1.2][i],
                        [-14.0, -15.0, -18.0, -24.0, -33.0, -41.0, -10.0, -11.0][i],
                        Some([-3.6, -5.0, -8.0, -13.0, -21.0, -30.0, 0.3, -0.8][i]),
                        i == 6,
                        0.01,
                    );
                    b
                })
                .collect(),
        }
    }
}
impl Page {
    pub fn show(&mut self, ui: &mut Ui, r: Rect, sel: &mut Selection<Obj>) {
        let rows = Split::y("gallery.time").pane(Pane::flex(300.0)).pane(Pane::fixed(300.0, 220.0, 460.0)).show(ui, r);
        let c = Split::x("gallery.time.top").pane(Pane::flex(600.0)).pane(Pane::fixed(380.0, 300.0, 460.0)).show(ui, rows[0]);
        Panel::new("timeline", pick("Timeline", "时间线")).show(ui, c[0], |ui| self.timeline(ui));
        Panel::new("mixer", pick("Meters and faders", "电平表与推子")).pad().show(ui, c[1], |ui| self.mixer(ui));
        Panel::new("keys", pick("Keyframes", "关键帧")).show(ui, rows[1], |ui| self.keyframes(ui, sel));
        if ui.command("play.toggle") {
            self.playing ^= true;
        }
        if ui.command("step.back") {
            self.frame -= 1;
        }
        if ui.command("step.forward") {
            self.frame += 1;
        }
        if ui.command("go.start") {
            self.frame = 0;
        }
        if ui.command("go.end") {
            self.frame = 899;
        }
        if ui.command("mark.in") {
            self.marks.0 = self.frame.min(self.marks.1 - 1);
        }
        if ui.command("mark.out") {
            self.marks.1 = (self.frame + 1).max(self.marks.0 + 1);
        }
        ui.cmds.set_on("play.toggle", self.playing);
        if self.playing {
            self.frame = (self.frame + 1) % 900;
            let f = self.frame;
            for (i, m) in self.meters.iter_mut().enumerate() {
                let p = -30.0 + 28.0 * smooth(f as f32 * 0.35, i as u32 * 77);
                m.feed(p, p - 9.0, Some(p + 0.4), false, ui.input.dt.max(1.0 / 60.0));
            }
            ui.repaint();
        }
        self.frame = self.frame.clamp(0, 899);
    }
    fn transport(&mut self, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        ui.draw.rect(r, t.bg_panel);
        let mut x = r.inset2(10.0, 0.0);
        let tc = x.cut_l(140.0);
        Timecode::new(pick("Timecode##tc", "时间码##tc"), self.base).range(0, 899).at(tc.mid_strip(26.0)).show(ui, &mut self.frame);
        if x.w > 560.0 {
            let mut right = x.cut_r(220.0);
            let j = right.cut_l(100.0).mid_strip(18.0);
            let (d, _) = Jog::new(pick("Jog##jog", "慢寻##jog")).at(j).show(ui);
            self.frame += d;
            right.cut_l(12.0);
            let s = right.cut_l(100.0).mid_strip(18.0);
            if let (Some((v, _)), _) = Shuttle::new(pick("Shuttle##shuttle", "穿梭##shuttle")).at(s).show(ui) {
                self.speed = v;
            }
        }
        let names = ["go.start", "step.back", "play.toggle", "step.forward", "go.end"];
        let w = names.len() as f32 * 30.0 + 12.0 + 30.0;
        let mut c = x.centered(w, 28.0);
        for n in names {
            let b = c.cut_l(28.0);
            c.cut_l(2.0);
            IconButton::cmd(n).large().at(b).show(ui);
        }
        c.cut_l(10.0);
        IconButton::cmd("play.loop").large().at(c.cut_l(28.0)).show(ui);
    }
    fn timeline(&mut self, ui: &mut Ui) {
        let t = ui.theme;
        let mut a = ui.avail();
        let tr = a.cut_t(dim::TOOL);
        self.transport(ui, tr);
        let over = a.cut_b(dim::OVERVIEW);
        let mut head = a.cut_l(120.0);
        let ruler = a.cut_t(dim::RULER);
        head.cut_t(dim::RULER);
        let o = NavOpts {
            axes: Axes::X,
            min: (0.2, 1.0),
            max: (120.0, 1.0),
            content: Some(rect(0.0, 0.0, 900.0, a.h)),
            pad: 40.0,
            ..Default::default()
        };
        ui.canvas("time", a, &mut self.view, &o);
        self.view.y = 0.0;
        ui.draw.rect(a, t.bg_app);
        let v = self.view;
        let cuts: Vec<i64> = (0..10).map(|i| i * 90).collect();
        let tracks = [("V2", true, 48.0), ("V1", true, 60.0), ("A1", false, 52.0), ("A2", false, 40.0)];
        let mut y = a.y;
        let mut rows = vec![];
        for (ti, (name, video, h)) in tracks.iter().enumerate() {
            let lane = rect(a.x, y, a.w, *h);
            let hr = rect(head.x, y, head.w, *h);
            ui.draw.rect(hr, t.bg_panel);
            ui.draw.rect(rect(hr.x, hr.y, 3.0, hr.h), LABELS[[8, 8, 5, 6][ti]].chip(ui.theme));
            ui.draw.text_in(hr.inset2(10.0, 0.0), name, T11.weight(600), t.text_2, Align::Left);
            ui.row_right_in(hr.inset2(6.0, 0.0), |ui| {
                ui.scope(ti, |ui| {
                    IconButton::letter("S", pick("Solo##solo", "独奏##solo")).show(ui);
                    IconButton::letter("M", pick("Mute##mute", "静音##mute")).on(ti == 3).show(ui);
                })
            });
            ui.draw.rect(lane, t.bg_lane);
            ui.draw.push_scroll_clip(lane);
            let mut blocks = vec![];
            for c in 0..10u32 {
                if *video && ti == 0 && c % 3 != 1 {
                    continue;
                }
                let (f0, f1) = (c as i64 * 90, c as i64 * 90 + if c % 4 == 2 { 70 } else { 90 });
                let col = if *video { if ti == 0 { CLIP_TITLE } else { CLIP_VIDEO } } else { CLIP_AUDIO };
                let cr = rect(v.sx(lane, f0 as f64), lane.y + 1.0, ((f1 - f0) as f64 * v.zx) as f32, lane.h - 2.0);
                blocks.push((f0, f1, col.head));
                if !ui.draw.visible(cr) {
                    continue;
                }
                let cr = cr.pad(0.0, 0.0, 1.0, 0.0);
                ui.draw.rrect(cr, R3, col.body);
                let hd = cr.top_strip(16.0);
                ui.draw.rrect(hd, Radii::top(R3), col.head);
                let nx = cr.x.max(lane.x);
                let name = if ti == 0 { pick("Lower third", "下三分之一") } else { "A001_C003" };
                ui.draw.text_elided(
                    rect(nx + 6.0, hd.y, (cr.r() - nx - 12.0).max(0.0), 16.0),
                    name,
                    T10,
                    t.text_1,
                    Align::Left,
                    Elide::End,
                );
                if !video {
                    let n = (cr.w / 2.0) as usize;
                    let (mid, amp) = (cr.y + 16.0 + (cr.h - 16.0) * 0.5, (cr.h - 20.0) * 0.5);
                    let pts: Vec<(f32, f32)> = (0..n.max(2))
                        .map(|i| {
                            let e = amp
                                * (0.15 + 0.85 * smooth(i as f32 * 0.22 + c as f32 * 31.0, ti as u32))
                                * (0.5 + 0.5 * noise(i as u32 * 7 + c));
                            (mid - e, mid + e)
                        })
                        .collect();
                    ui.draw.area(cr.x, 2.0, &pts, col.ink.alpha(0.9));
                }
                if c == 4 && ti == 1 {
                    ui.draw.stroke(cr, R3, 1.5, t.sel_edge);
                }
            }
            ui.draw.pop_clip();
            rows.push(OverviewRow { blocks });
            y += h + 1.0;
        }
        ui.draw.rect(rect(head.x, y, head.w, (a.b() - y).max(0.0)), t.bg_panel);
        let cache = [CacheSpan { from: 0, to: 180, done: true }, CacheSpan { from: 180, to: 240, done: false }];
        let out = Ruler::new("ruler", self.base, v)
            .marks(Some(self.marks))
            .targets(&cuts)
            .cache(&cache)
            .head(self.frame)
            .len(900)
            .show(ui, ruler);
        if let Some(s) = out.seek {
            self.frame = s.frame as i64;
        }
        if let Some((i, o, _)) = out.marks {
            self.marks = (i.max(0), o.min(900));
        }
        for (f, l, sel) in [(120i64, 4usize, false), (260, 0, true), (410, 8, false)] {
            let x = v.sx(ruler, f as f64);
            if x > ruler.x && x < ruler.r() {
                ui.marker(x, ruler.y + 12.0, &MarkerLook { color: LABELS[l].chip(ui.theme), selected: sel, note: l == 8, off: l == 8 });
            }
        }
        let state = if self.playing { HeadState::Rolling } else { HeadState::Parked };
        let hx = v.sx(a, self.frame as f64);
        ui.playhead("head", ruler, rect(a.x, a.y, a.w, a.h), hx, state);
        ui.draw.rect(rect(head.x, ruler.y, head.w, ruler.h), t.bg_panel);
        let dur = self.base.timecode(900 - 86400);
        let lab = rect(over.x, over.y, 120.0, over.h);
        ui.draw.rect(lab, t.bg_panel);
        ui.draw.text_in(lab.inset2(10.0, 0.0), &dur, N10, t.text_3, Align::Left);
        let markers = [(120i64, LABELS[4].chip(ui.theme)), (260, LABELS[0].chip(ui.theme))];
        let ov = Overview {
            base: self.base,
            len: 900,
            rows: &rows,
            markers: &markers,
            marks: Some(self.marks),
            head: self.frame,
            view: v,
            width: a.w,
        };
        let o = ov.show(ui, "overview", rect(a.x, over.y, a.w, over.h));
        if let Some(s) = o.seek {
            self.frame = s.frame as i64;
        }
        if let Some((x, z)) = o.view {
            self.view.x = x;
            self.view.zx = z;
        }
    }
    fn mixer(&mut self, ui: &mut Ui) {
        let mut a = ui.avail();
        let main = a.cut_r(66.0);
        a.cut_r(12.0);
        let cells = a.cols_n(4, 6.0);
        for (i, c) in cells.into_iter().enumerate() {
            ui.scope(i, |ui| {
                let mut c = c;
                let m = c.cut_r(9.0);
                let name = ["A1", "A2", "A3", "A4"][i];
                let d = ParamDesc { name, ..VOL };
                ui.param_look(Place::At(c), ParamLook::Fader, &d, &mut self.vol[i]);
                let l = [self.meters[i].level, self.meters[i + 1].level];
                let key = format!("{name}##meter");
                Meter::new(key.as_str(), &l).bar(4.0, 1.0).show(ui, m.pad(0.0, 14.0, 0.0, 18.0));
            });
        }
        let l = [self.meters[6].level, self.meters[7].level];
        let o = Meter::new(pick("Main##main", "主输出##main"), &l)
            .bar(14.0, 2.0)
            .scale()
            .lufs(Loudness { momentary: -17.5, short: -19.0, target: Some(-23.0) })
            .show(ui, main.pad(0.0, 4.0, 0.0, 4.0));
        if o.clicked {
            self.meters.iter_mut().for_each(Ballistics::clear);
        }
    }
    fn keyframes(&mut self, ui: &mut Ui, sel: &mut Selection<Obj>) {
        let t = ui.theme;
        let d = [OPACITY, POS, ROT];
        let f = self.frame as f64;
        let vals: Vec<f32> = self.keys.iter().map(|k| lane_value(k, f)).collect();
        let addr = ["clip:12.opacity", "clip:12.position_x", "clip:12.rotation"];
        let segs = ["opacity", "position", "rotation"];
        let mut rows = vec![KeyRow::group("transform", pick("Transform", "变换"), 0)];
        for i in 0..3 {
            let v = ParamVal { v: [vals[i], 0.0, 0.0, 0.0], key: KeyState::Between, addr: addr[i], ..Default::default() };
            let mut row = KeyRow::lane(segs[i], d[i].name, 1, &self.keys[i]).param(&d[i], v).graph(self.graph[i]);
            row.color = [t.ch_y, t.ch_r, t.ch_b][i];
            rows.push(row);
        }
        let targets: Vec<i64> = self.keys.iter().flatten().map(|k| k.t as i64).collect();
        let a = ui.avail();
        let mut view = self.keys_view;
        let out = KeyLanes::new("lanes", TimeBase { start: 0, ..self.base }, &rows, (0.0, 240.0)).head(f).targets(&targets).show(
            ui,
            a,
            &mut view,
            sel,
            &|r, i| Obj::Key(r as u32, i as u32),
        );
        self.keys_view = view;
        if let Some(s) = out.seek {
            self.frame = s.frame as i64;
        }
        for act in out.acts {
            match act {
                KeyAct::Move { keys, phase, .. } => {
                    if phase == EditPhase::Begin {
                        self.base_keys = self.keys.clone();
                    }
                    for (row, i, f, val) in keys {
                        self.keys[row - 1][i].t = f;
                        self.keys[row - 1][i].v = val;
                    }
                }
                KeyAct::Ease { row, index, ease, .. } => self.keys[row - 1][index].ease = ease,
                KeyAct::Handles { row, index, x, h, .. } => {
                    let k = &mut self.keys[row - 1][index];
                    (k.ease[0], k.ease[2], k.h) = (x[0], x[1], h);
                }
                KeyAct::Graph(row, h) => self.graph[row - 1] = h,
                KeyAct::Pull { row, frame, value, phase } if !phase.finishes() => {
                    // (the gallery has no undo: the key is put where the drag has it)
                    let keys = &mut self.keys[row - 1];
                    keys.retain(|k| (k.t - frame).abs() > 0.5);
                    keys.push(KeyMark::new(frame, value, KeyInterp::Linear));
                    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
                }
                KeyAct::Add { row, frame, value } => {
                    let keys = &mut self.keys[row - 1];
                    keys.push(KeyMark::new(frame, value, KeyInterp::Linear));
                    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
                }
                KeyAct::Pull { .. } | KeyAct::Choose(_) | KeyAct::Param(..) => {}
            }
        }
    }
}
