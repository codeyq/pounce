use crate::data::Obj;
use pn_ui::prelude::*;
use std::sync::{Arc, OnceLock};

const PICTURE: &str = r#"
struct U { float4 a; };
fragment half4 picture_fs(UiV v [[stage_in]], constant U& u [[buffer(0)]], constant UiFrame& f [[buffer(1)]]) {
    float2 p = v.uv;
    float dune = 0.60 + 0.07 * sin(p.x * 5.0 + 1.0) + 0.03 * sin(p.x * 13.0);
    float3 sky = mix(float3(0.10, 0.16, 0.30), float3(0.85, 0.42, 0.20), smoothstep(0.0, 0.62, p.y));
    float sun = exp(-(pow((p.x - 0.68) * 16.0 / 9.0 / 0.07, 2.0) + pow((p.y - 0.40) / 0.07, 2.0)));
    float3 c = p.y < dune ? sky + sun * float3(1.0, 0.8, 0.5) * (1.0 + u.a.x) : float3(0.36, 0.20, 0.10) * (1.1 - (p.y - dune) * 1.6);
    return ui_out(v, ui_linear(c * c, f), 1.0);
}"#;
fn picture() -> &'static Arc<Shader> {
    static S: OnceLock<Arc<Shader>> = OnceLock::new();
    S.get_or_init(|| Shader::new("picture_fs", PICTURE))
}
pub struct Page {
    title: BoxGeom,
    window: BoxGeom,
    rect: BoxGeom,
    pin: [Vec2; 4],
    path: Vec<PathPoint>,
    path_soft: [f32; 2],
    grad: GradientGeom,
    track: TrackGeom,
    wipe: WipeGeom,
    which: usize,
}
impl Default for Page {
    fn default() -> Self {
        let c = |x: f32, y: f32| vec2(x, y);
        let mut path: Vec<PathPoint> = [(2600.0, 1300.0), (3000.0, 1180.0), (3400.0, 1400.0), (3250.0, 1800.0), (2750.0, 1750.0)]
            .iter()
            .map(|p| PathPoint::corner(c(p.0, p.1)))
            .collect();
        path = (0..path.len()).map(|i| smooth_point(&path, i)).collect();
        Page {
            title: BoxGeom { center: c(1000.0, 1640.0), size: c(1300.0, 320.0), rotation: -4.0, anchor: c(1000.0, 1640.0), ..Default::default() },
            window: BoxGeom {
                center: c(2600.0, 860.0),
                size: c(760.0, 760.0),
                rotation: 12.0,
                anchor: c(2600.0, 860.0),
                soft: [0.18, 0.3, 0.0, 0.0],
                ..Default::default()
            },
            rect: BoxGeom {
                center: c(1150.0, 700.0),
                size: c(900.0, 520.0),
                rotation: 0.0,
                anchor: c(1150.0, 700.0),
                soft: [0.1, 0.1, 0.2, 0.05],
                ..Default::default()
            },
            pin: [c(300.0, 300.0), c(900.0, 360.0), c(860.0, 780.0), c(260.0, 700.0)],
            path,
            path_soft: [60.0, 90.0],
            grad: GradientGeom { center: c(1920.0, 420.0), rotation: 8.0, soft: 240.0 },
            track: TrackGeom { center: c(1500.0, 1150.0), inner: c(90.0, 90.0), outer: c(190.0, 170.0) },
            wipe: WipeGeom { pos: c(0.5, 0.5), angle: 0.0, soft: 0.06 },
            which: 0,
        }
    }
}
impl Page {
    pub fn show(&mut self, ui: &mut Ui, r: Rect, sel: &mut Selection<Obj>) {
        let t = ui.theme;
        let names = [
            pick("Title", "字幕"),
            pick("Circle window", "圆形窗口"),
            pick("Rectangle window", "矩形窗口"),
            pick("Corner pin", "边角定位"),
            pick("Curve window", "曲线窗口"),
            pick("Gradient", "渐变"),
            pick("Track point", "跟踪点"),
            pick("Wipe", "划变"),
        ];
        let keys = ["title", "circle", "rect", "pin", "path", "grad", "track", "wipe"];
        let (mut which, mut next) = (self.which, self.which);
        let subject = which;
        Panel::new("viewer", pick("Viewer", "查看器"))
            .background(t.bg_surround)
            .tools(|ui| {
                let items: Vec<Choice> = keys.iter().zip(names).map(|(k, n)| Choice::new(k, n)).collect();
                Segmented::new(pick("Subject##subject", "主体##subject"), &items).show(ui, &mut which);
            })
            .show(ui, r, |ui| {
                let a = ui.avail();
                let k = ((a.w - 120.0) / 3840.0).min((a.h - 80.0) / 2160.0);
                let pr = ui.draw.snap_rect(a.centered(3840.0 * k, 2160.0 * k));
                ui.draw.shader_ex(pr, 0.0, picture(), &[0u8; 16], &[], &[]);
                let map = PictureMap::new(pr, vec2(3840.0, 2160.0));
                let g = Gizmos::new(map, a);
                let look = |i: usize| OscLook {
                    subject: i == subject,
                    ..OscLook::new(names[i], ["clip:12", "mask:1", "mask:2", "fx:3", "mask:4", "mask:5", "track:1", "viewer.wipe"][i])
                };
                for pass in 0..2 {
                    for i in 0..8 {
                        // The subject is drawn last, above its siblings.
                        if (i == subject) != (pass == 1) {
                            continue;
                        }
                        let l = look(i);
                        let mut hit = false;
                        match i {
                            0 => {
                                let o = g.boxed(ui, "title", &self.title, &BoxOpts::transform(l, vec2(1300.0, 320.0)));
                                hit = o.clicked;
                                if let Some(e) = o.edit {
                                    self.title = e.value
                                }
                            }
                            1 => {
                                let o = g.boxed(ui, "circle", &self.window, &BoxOpts::window(l, BoxShape::Ellipse));
                                hit = o.clicked;
                                if let Some(e) = o.edit {
                                    self.window = e.value
                                }
                            }
                            2 => {
                                let o = g.boxed(ui, "rect", &self.rect, &BoxOpts::window(l, BoxShape::Rect));
                                hit = o.clicked;
                                if let Some(e) = o.edit {
                                    self.rect = e.value
                                }
                            }
                            3 => {
                                let o = g.corner_pin(ui, "pin", &self.pin, &l);
                                hit = o.clicked;
                                if let Some(e) = o.edit {
                                    self.pin = e.value
                                }
                            }
                            4 => {
                                let o = g.path_with(ui, "path", &self.path, true, sel, &|i| Obj::Vertex(i as u32), &l, &PathOpts { soft: Some(self.path_soft), turns: true });
                                hit = o.clicked;
                                for act in o.acts {
                                    match act {
                                        PathAct::Set { pts, .. } | PathAct::Moved { pts, .. } => self.path = pts,
                                        PathAct::Soft { soft, .. } => self.path_soft = soft,
                                    }
                                }
                            }
                            5 => {
                                let o = g.gradient(ui, "grad", &self.grad, &l);
                                hit = o.clicked;
                                if let Some(e) = o.edit {
                                    self.grad = e.value
                                }
                            }
                            6 => {
                                let o = g.track_point(ui, "track", &self.track, &l);
                                hit = o.clicked;
                                if let Some(e) = o.edit {
                                    self.track = e.value
                                }
                            }
                            _ if subject == 7 => {
                                let o = g.wipe(ui, "wipe", &self.wipe, &l);
                                if let Some(e) = o.edit {
                                    self.wipe = e.value
                                }
                            }
                            _ => {}
                        }
                        if hit {
                            next = i;
                            ui.relayout();
                        }
                    }
                }
            });
        self.which = if next != subject { next } else { which };
    }
}
