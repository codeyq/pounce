//! Lift, gamma, gain and offset on the Color page, as wheels, as bars and as numbers: what is turned, what the project holds and what the picture
//! does are the formula of  9.4, for every wheel and every channel.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_render::RenderOpts;
use pn_ui::prelude::Headless;
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;

const CLIP: Id = 51;
const WHEELS: [&str; 4] = ["lift", "gamma", "gain", "offset"];
/// Not grey: an exchange of channels is seen.
const SOLID: [f32; 3] = [0.5, 0.4, 0.3];
struct Rig {
    sh: Shell,
    h: Headless,
    /// The picture before anything was turned: the solid is what a colour picker says, not a code of the node space.
    plain: [f32; 3],
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new(tab: &str) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        let mut c = Clip {
            id: CLIP,
            name: "Shot".into(),
            kind: ClipKind::Generator,
            generator: "solid".into(),
            dur: Time::SECOND * 2,
            ..Default::default()
        };
        let s = schemas::generator("solid").unwrap();
        c.gen_params.set(s, s.defs[0].id, [SOLID[0], SOLID[1], SOLID[2], 1.0], None).unwrap();
        let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
        let id = p.add_sequence(Sequence {
            name: "EP01".into(),
            width: 1920,
            height: 1080,
            rate: FrameRate::new(25, 1),
            video: vec![Arc::new(v)],
            ..Default::default()
        });
        p.active_sequence = id;
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), plain: [0.0; 3], _home };
        r.step(6);
        r.sh.s.click(Obj::Clip(CLIP), None);
        r.step(4);
        r.run(&format!("click inspector/tabs/{tab}"));
        r.plain = r.pixel();
        assert!(r.plain.windows(2).all(|w| w[0] > w[1] + 0.05), "{:?}", r.plain);
        r
    }
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui| sh.ui(ui));
        }
    }
    fn run(&mut self, script: &str) {
        let sh = &mut self.sh;
        if let Err(e) = self.h.run(script, &mut |ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.step(3);
    }
    fn val(&self, id: &str) -> [f32; 4] {
        let p = self.sh.s.app.engine.doc.snapshot();
        let c = p.active().unwrap().clip(CLIP).unwrap().clone();
        c.grade.as_ref().map(|g| g.nodes[0].clone()).unwrap_or_default().params.value(schemas::node(), id, Time::ZERO)
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.history().iter().position(|h| h.current).unwrap()
    }
    fn pixel(&self) -> [f32; 3] {
        let p = self.sh.s.app.engine.doc.snapshot();
        let img = self.sh.s.app.engine.render_frame(&p.active().unwrap().clone(), Time::ZERO, &RenderOpts::new(64, 36)).unwrap();
        let c = img.px[18 * 64 + 32];
        [c[0], c[1], c[2]]
    }
    /// The picture is the formula of the values of the project.
    fn pixel_is_the_formula(&self, what: &str) {
        let [l, g, a, o] = WHEELS.map(|w| self.val(w));
        let got = self.pixel();
        for k in 0..3 {
            let c = self.plain[k];
            let c = (c + (l[k] + l[3]) * (1.0 - c)) * a[k] * a[3];
            let c = if c > 0.0 { c.powf(1.0 / (g[k] * g[3])) } else { c } + o[k] + o[3];
            assert!((got[k] - c.clamp(0.0, 1.0)).abs() < 0.003, "{what}: channel {k} is {}, the formula gives {c}", got[k]);
        }
    }
    /// One step back is the whole gesture.
    fn back(&mut self, id: &str, neutral: f32) {
        self.run("key cmd+z");
        assert_eq!(self.val(id), [neutral; 4], "{id}: undo");
    }
}
fn neutral(w: &str) -> f32 {
    if matches!(w, "gamma" | "gain") { 1.0 } else { 0.0 }
}
const CH: [(&str, usize); 4] = [("R", 0), ("G", 1), ("B", 2), ("Y", 3)];
/// Numbers under wheels and under bars: the one component that was typed, and the picture.
#[test]
fn numbers_are_the_values() {
    for tab in ["wheels", "bars"] {
        let mut r = Rig::new(tab);
        let plain = r.plain;
        for w in WHEELS {
            for (ch, i) in CH {
                let n = neutral(w);
                let v = n + 0.12;
                r.run(&format!("dblclick inspector/{w}/{ch}\nkey cmd+a\ntype {v:.2}\nkey enter"));
                let want: [f32; 4] = std::array::from_fn(|k| if k == i { v } else { n });
                let got = r.val(w);
                assert!((0..4).all(|k| (got[k] - want[k]).abs() < 1e-5), "{tab}: {w} {ch} is {got:?}, typed {want:?}");
                r.pixel_is_the_formula(&format!("{tab}: {w} {ch}"));
                // only that channel moves, all three for the master; up is brighter
                let px = r.pixel();
                for k in 0..3 {
                    let moved = px[k] - plain[k];
                    assert!(
                        if i == 3 || i == k { moved > 0.01 } else { moved.abs() < 1e-4 },
                        "{tab}: {w} {ch} moves channel {k} by {moved}"
                    );
                }
                r.back(w, n);
            }
        }
    }
}
/// C-27: a puck pulled towards a hue raises that channel and lowers the others, the master stays; the dial moves the master alone.
#[test]
fn wheels_move_the_channel_they_point_at() {
    let mut r = Rig::new("wheels");
    for w in WHEELS {
        let n = neutral(w);
        // red lies at 103°, green at 223°, blue at 343°, y up
        for (c, deg) in [(0, 103f32), (1, 223.0), (2, 343.0)] {
            let steps = r.steps();
            let (x, y) = (40.0 * deg.to_radians().cos(), -40.0 * deg.to_radians().sin());
            r.run(&format!("drag inspector/{w}/puck {x:.1} {y:.1} 8"));
            assert_eq!(r.steps(), steps + 1, "{w}: one gesture is one step");
            let v = r.val(w);
            let d = [0, 1, 2].map(|k| v[k] - n);
            assert!(d[c] > 0.005 && (0..3).all(|k| k == c || d[k] < -0.002), "{w} towards {c}: {v:?}");
            assert!(d.iter().sum::<f32>().abs() < 2e-3 && v[3] == n, "{w}: the puck does not move brightness: {v:?}");
            r.pixel_is_the_formula(&format!("{w} towards {c}"));
            r.back(w, n);
        }
        for by in [40.0f32, -40.0] {
            let steps = r.steps();
            r.run(&format!("drag inspector/{w}/dial {by} 0 8"));
            let v = r.val(w);
            assert!((v[3] - n) * by > 0.0 && v[..3] == [n; 3], "{w}: dial {by}: {v:?}");
            r.pixel_is_the_formula(&format!("{w} dial {by}"));
            r.back(w, n);
        }
    }
}
/// C-28: a bar pulled up raises its own channel, down lowers it; one gesture is one step.
#[test]
fn bars_move_their_own_channel() {
    let mut r = Rig::new("bars");
    for w in WHEELS {
        let n = neutral(w);
        for (ch, i) in CH {
            for by in [-20.0f32, 20.0] {
                let steps = r.steps();
                let b = r.h.tree().find(&format!("inspector/{w}/{ch}")).unwrap_or_else(|| panic!("no {w}/{ch}\n{}", r.h.dump())).rect;
                // the bar stands over its number
                let (x, y) = (b.cx(), b.y - 60.0);
                let way: Vec<String> = (1..=5).map(|k| format!("mouse {x} {}", y + by * k as f32 / 5.0)).collect();
                r.run(&format!("down {x} {y}\n{}\nup {x} {}", way.join("\n"), y + by));
                assert_eq!(r.steps(), steps + 1, "{w} {ch}: one gesture is one step");
                let v = r.val(w);
                assert!((0..4).all(|k| if k == i { (v[k] - n) * by < 0.0 } else { v[k] == n }), "{w} {ch} by {by}: {v:?}");
                r.pixel_is_the_formula(&format!("{w} {ch} by {by}"));
                r.back(w, n);
            }
        }
    }
}
