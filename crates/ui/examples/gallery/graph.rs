use crate::data::Obj;
use pn_gpu::{Tex, gpu};
use pn_ui::prelude::*;

pub struct Page {
    view: View,
    pos: Vec<Vec2>,
    off: Vec<bool>,
    wires: Vec<((usize, u8), (usize, u8))>,
    thumbs: Vec<Tex>,
    fitted: bool,
    log: String,
}
impl Default for Page {
    fn default() -> Self {
        let wires = vec![
            ((0, 0), (1, 0)),
            ((1, 0), (2, 0)),
            ((1, 0), (3, 0)),
            ((2, 0), (4, 0)),
            ((3, 0), (4, 1)),
            ((4, 0), (5, 0)),
            ((5, 0), (6, 0)),
            ((6, 0), (7, 0)),
            ((7, 0), (9, 0)),
            ((2, KEY_PORT), (3, KEY_PORT)),
            ((8, 0), (9, 0)),
        ];
        let wires: Vec<_> = wires.into_iter().filter(|w: &((usize, u8), (usize, u8))| w.0.0 != 8).collect();
        let pairs: Vec<(usize, usize)> = wires.iter().map(|w| (w.0.0, w.1.0)).collect();
        let mut pos = arrange(10, &pairs);
        pos[8] = vec2(pos[4].x, pos[4].y + 230.0);
        Page {
            view: View::default(),
            pos,
            off: vec![false, false, false, true, false, false, false, false, false, false],
            wires,
            thumbs: vec![],
            fitted: false,
            log: String::new(),
        }
    }
}
/// Small synthetic picture: sky, dunes, sun.
fn thumb(k: f32) -> Tex {
    let (w, h) = (192u32, 108u32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let dune = 0.62 + 0.08 * (u * 5.0 + k * 3.0).sin() + 0.04 * (u * 13.0).sin();
            let sun = (-(((u - 0.68) / 0.07).powi(2) + ((v - 0.36) / 0.12).powi(2))).exp();
            let c = if v < dune {
                [0.55 + 0.4 * v + sun * 0.5, 0.45 + 0.3 * v + sun * 0.45, 0.62 - 0.2 * v + sun * 0.2]
            } else {
                let s = 0.75 - (v - dune) * 1.1;
                [0.72 * s, 0.5 * s, 0.32 * s]
            };
            let g = [1.0 + 0.1 * k, 1.0, 1.0 - 0.12 * k];
            for i in 0..3 {
                px[((y * w + x) * 4) as usize + i] = ((c[i] * g[i]).clamp(0.0, 1.0).powf(1.0 - 0.15 * k) * 255.0) as u8;
            }
            px[((y * w + x) * 4) as usize + 3] = 255;
        }
    }
    gpu().main.texture_from(w, h, pn_gpu::fmt::RGBA8, &px)
}
impl Page {
    pub fn show(&mut self, ui: &mut Ui, r: Rect, sel: &mut Selection<Obj>) {
        if self.thumbs.is_empty() {
            self.thumbs = (0..6).map(|i| thumb(i as f32 * 0.3 - 0.4)).collect();
            sel.replace(Obj::Node(2));
        }
        let mut log = std::mem::take(&mut self.log);
        let (shown, mut tidy) = (log.clone(), false);
        let tidy_ref = &mut tidy;
        Panel::new("nodes", pick("Nodes", "节点"))
            .tools(move |ui| {
                IconButton::cmd("view.fit").small().show(ui);
                *tidy_ref = Button::new(pick("Arrange##arrange", "整理节点##arrange")).ghost().small().show(ui).clicked;
                Label::new(&shown).color(ui.theme.text_3).show(ui);
            })
            .show(ui, r, |ui| {
                let a = ui.avail();
                let glyphs: [&[(&str, bool)]; 4] = [
                    &[("wheel", false), ("curves", false)],
                    &[("qualifier", false), ("window_circle", false), ("tracker", false)],
                    &[("curves", false), ("keyframe_filled", true)],
                    &[("blur", false), ("lut", false)],
                ];
                let full = |i: usize| CardKind::Full { thumb: Some(&self.thumbs[i % 6]), glyphs: glyphs[i % 4] };
                let kinds = [
                    CardKind::Source,
                    full(0),
                    full(1),
                    full(2),
                    CardKind::Mixer { icon: "node_parallel", inputs: 3, numbered: false },
                    CardKind::Transform { text: "S-Log3 → DI" },
                    full(3),
                    full(4),
                    CardKind::Splitter,
                    CardKind::Output,
                ];
                let labels =
                    ["", pick("Balance", "平衡"), pick("Skin", "肤色"), pick("Sky", "天空"), "", "", pick("Look", "风格"), "ACES", "", ""];
                let nums = ["", "01", "02", "03", "", "04", "05", "06", "", ""];
                let segs = ["source", "n1", "n2", "n3", "mix", "xf", "n5", "n6", "split", "out"];
                let addrs = [
                    "node:12/0",
                    "node:12/1",
                    "node:12/2",
                    "node:12/3",
                    "node:12/4",
                    "node:12/5",
                    "node:12/6",
                    "node:12/7",
                    "node:12/8",
                    "node:12/9",
                ];
                let nodes: Vec<GraphNode<Obj>> = (0..10)
                    .map(|i| GraphNode {
                        number: nums[i],
                        label: labels[i],
                        seg: segs[i],
                        addr: addrs[i],
                        off: self.off[i],
                        solo: i == 6,
                        cache: match i {
                            1 => Some(CacheState::Done),
                            6 => Some(CacheState::Busy),
                            _ => None,
                        },
                        error: (i == 7).then_some(pick("LUT file is missing", "LUT 文件缺失")),
                        locked: i == 5,
                        holds_subject: i == 1,
                        ..GraphNode::new(Obj::Node(i as u32), kinds[i], self.pos[i])
                    })
                    .collect();
                let wires: Vec<Wire> = self
                    .wires
                    .iter()
                    .enumerate()
                    .map(|(i, w)| Wire {
                        from: w.0,
                        to: w.1,
                        addr: ["w0", "w1", "w2", "w3", "w4", "w5", "w6", "w7", "w8", "w9", "w10", "w11"][i % 12],
                    })
                    .collect();
                if !self.fitted {
                    self.fitted = true;
                    let b = nodes
                        .iter()
                        .map(|n| {
                            let s = n.size();
                            rect(n.pos.x, n.pos.y, s.x, s.y)
                        })
                        .reduce(|a, b| a.union(&b))
                        .unwrap_or(a);
                    self.view.fit(a, b, &NavOpts { min: (0.4, 0.4), max: (1.5, 1.5), pad: 40.0, ..Default::default() });
                }
                let can = |f: (usize, u8), t: (usize, u8)| -> Result<(), String> {
                    if f.0 >= t.0 && t.0 != 4 { Err(pick("Would make a loop", "会形成环路").into()) } else { Ok(()) }
                };
                let out = NodeGraph::new("graph", &wires).validate(&can).minimap().show(ui, a, &nodes, &mut self.view, sel);
                for act in out.acts {
                    log = format!("{act:?}");
                    log.truncate(60);
                    match act {
                        GraphAct::Move { to, .. } => to.into_iter().for_each(|(i, p)| self.pos[i] = p),
                        GraphAct::Connect { from, to, replaces } => {
                            if let Some(w) = replaces {
                                self.wires.remove(w);
                            }
                            self.wires.retain(|w| w.1 != to);
                            self.wires.push((from, to));
                        }
                        GraphAct::Disconnect(w) => {
                            self.wires.remove(w);
                        }
                        _ => {}
                    }
                }
                for e in out.events {
                    if let ItemEvent::Verb(v) = &e {
                        if v == "object.enable" {
                            for k in sel.iter() {
                                if let Obj::Node(i) = k {
                                    self.off[*i as usize] ^= true;
                                }
                            }
                        }
                    }
                    if let ItemEvent::Menu(Some(Obj::Node(i)), _) = e {
                        let id = Id::new("node-menu");
                        ui.open_context_menu(id);
                        *ui.state::<u32>(id) = i;
                    }
                }
                let id = Id::new("node-menu");
                let i = *ui.state::<u32>(id) as usize;
                let extra = || Menu::new().cmd("app.palette");
                if let Some(v) = ui.context_menu_at(id, || Menu::object(pick("Node", "节点"), labels[i], addrs[i], &|_| Ok(()), extra()))
                {
                    if v == "object.enable" {
                        self.off[i] ^= true;
                    }
                }
            });
        self.log = log;
        if tidy {
            let pairs: Vec<(usize, usize)> = self.wires.iter().map(|w| (w.0.0, w.1.0)).collect();
            self.pos = arrange(10, &pairs);
        }
    }
}
