//! A value goes as far as the hand, at any speed (G-19): the threshold is 3 points, not the first event, however far that went. And what lies
//! beside: lists that close, characters that a field does not take.
use pn_base::{FrameRate, rect, vec2};
use pn_ui::core::{Event, Headless, MouseButton};
use pn_ui::prelude::*;

#[derive(Copy, Clone, Debug, PartialEq)]
enum What {
    Slider,
    Number,
    Fader,
    Knob,
    Dial,
    Timecode,
    Wheel,
}
/// The value after a drag of `d` points in steps of `step`.
fn pull(what: What, d: f32, step: f32) -> f32 {
    let mut h = Headless::new(500.0, 400.0, 1.0);
    let (mut v, mut frame) = ([0.0f32; 4], 1000i64);
    let base = TimeBase::new(FrameRate::new(25, 1));
    let mut f = |ui: &mut Ui| {
        let at = rect(60.0, 60.0, 300.0, 24.0);
        let d = ParamDesc::float("x", "X").range(-1000.0, 1000.0).soft(-100.0, 100.0);
        let val = ParamVal::new(v).addr("a.x");
        let acts = match what {
            What::Timecode => {
                Timecode::new(Caption::keyed("tc", "T"), base).range(0, 90_000).at(at).show(ui, &mut frame);
                vec![]
            }
            What::Wheel => {
                let d = ParamDesc::vec4("x", "X").range(-4.0, 4.0);
                ColorWheel::offset(&d).show(ui, rect(60.0, 60.0, 200.0, 260.0), &val)
            }
            What::Fader => ui.param_at(rect(60.0, 60.0, 44.0, 180.0), &ParamDesc::float("x", "X").range(-60.0, 12.0), &val, ParamLook::Fader),
            What::Knob => ui.param_at(rect(60.0, 60.0, 44.0, 60.0), &d, &val, ParamLook::Knob),
            What::Dial => ui.param_at(at, &ParamDesc::angle("x", "X").range(-360.0, 360.0), &val, ParamLook::Row),
            _ => ui.param_at(at, &d, &val, ParamLook::Row),
        };
        for a in acts {
            if let ParamAct::Set { v: n, .. } = a {
                v = n;
            }
        }
    };
    h.run("wait 0.1", &mut f).unwrap();
    let at = |role: Role| h.tree().nodes.iter().find(|n| n.role == role).unwrap_or_else(|| panic!("{what:?}: {:?}", h.tree().nodes.iter().map(|n| (n.path.clone(), n.role)).collect::<Vec<_>>())).rect.center();
    let (p, dir) = match what {
        What::Slider => (at(Role::Slider), vec2(1.0, 0.0)),
        What::Number => (at(Role::Number), vec2(1.0, 0.0)),
        What::Fader => (at(Role::Fader), vec2(0.0, -1.0)),
        What::Knob => (at(Role::Knob), vec2(0.0, -1.0)),
        What::Dial => (at(Role::Knob) + vec2(6.0, 0.0), vec2(0.0, 1.0)),
        What::Timecode => (at(Role::Timecode), vec2(1.0, 0.0)),
        What::Wheel => (at(Role::Wheel), vec2(1.0, 0.0)),
    };
    h.run(&format!("mouse {} {}", p.x, p.y), &mut f).unwrap();
    h.event(Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 });
    h.step(0.01, &mut f);
    let mut gone = 0.0f32;
    while gone < d {
        let s = step.min(d - gone);
        gone += s;
        h.event(Event::MouseMove { pos: p + dir * gone, delta: dir * s });
        h.step(0.01, &mut f);
    }
    h.event(Event::MouseUp { pos: p + dir * d, button: MouseButton::Left });
    h.step(0.01, &mut f);
    if what == What::Timecode { (frame - 1000) as f32 } else { v.iter().copied().fold(0.0, |a, b| if b.abs() > a.abs() { b } else { a }) }
}
#[test]
fn a_value_goes_as_far_as_the_hand() {
    for what in [What::Slider, What::Number, What::Fader, What::Knob, What::Dial, What::Timecode, What::Wheel] {
        let slow = pull(what, 25.0, 1.0);
        assert!(slow != 0.0, "{what:?}");
        for step in [2.0, 5.0, 8.0, 25.0] {
            let quick = pull(what, 25.0, step);
            // a point is worth about a twenty-second of it
            assert!((quick / slow - 1.0).abs() < 0.1, "{what:?} in steps of {step}: {quick}, slowly {slow}");
        }
    }
}
/// A press beside an open list closes it and does nothing else, whether it is short or searched; in a popover the popover stays.
#[test]
fn a_press_beside_a_list_only_closes_it() {
    for (searched, inside) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut h = Headless::new(700.0, 600.0, 1.0);
        let (mut at, mut pressed) = (0usize, 0);
        let names: Vec<String> = (0..20).map(|i| format!("Entry {i}")).collect();
        let items: Vec<Choice> = names.iter().map(|n| Choice::new(n, n)).collect();
        let mut f = |ui: &mut Ui| {
            let (open, below) = (rect(20.0, 20.0, 80.0, 24.0), rect(560.0, 560.0, 100.0, 24.0));
            pressed += Button::new(Caption::keyed("below", "Below")).at(below).show(ui).clicked as usize;
            let mut list = |ui: &mut Ui, r: Rect| {
                let mut d = Dropdown::new(Caption::keyed("list", "List"), &items).at(r);
                if searched {
                    d = d.searchable();
                }
                d.show(ui, &mut at);
            };
            if !inside {
                return list(ui, rect(20.0, 100.0, 160.0, 24.0));
            }
            let o = Button::new(Caption::keyed("pop", "Pop")).at(open).show(ui);
            let id = ui.id_of("popover");
            if o.clicked {
                ui.toggle_popup(id, o.id);
            }
            ui.popup(id, &PopupOpts::new(o.rect, 220.0), |ui| {
                let r = ui.alloc_fill(24.0);
                list(ui, r);
            });
        };
        let there = |h: &Headless, end: &str| h.tree().nodes.iter().any(|n| n.path.ends_with(end));
        h.run("wait 0.2", &mut f).unwrap();
        if inside {
            h.run("click pop\nwait 0.3", &mut f).unwrap();
        }
        let l = h.tree().nodes.iter().find(|n| n.path.ends_with("/list") || n.path == "list").unwrap_or_else(|| panic!("{searched} {inside}")).path.clone();
        h.run(&format!("click {l}\nwait 0.3"), &mut f).unwrap();
        let rows = |h: &Headless| h.tree().nodes.iter().filter(|n| n.label.starts_with("Entry")).count();
        assert!(rows(&h) > 1, "{searched} {inside}: the list is open");
        h.run("click below\nwait 0.3", &mut f).unwrap();
        assert!(rows(&h) <= 1, "{searched} {inside}: the press closes the list");
        assert!(there(&h, "list"), "{searched} {inside}: the popover stays");
        h.run("click below\nwait 0.3", &mut f).unwrap();
        assert_eq!(there(&h, "list"), !inside, "{searched} {inside}: the next closes the popover");
        drop(f);
        assert_eq!((pressed, at), (1, 0), "{searched} {inside}: and only the next acts");
    }
}
/// A choice of one (the fonts, until they are listed) is a list that opens and takes what comes into it, not a button that does nothing.
#[test]
fn a_choice_of_one_opens() {
    let names: Vec<String> = (0..20).map(|i| format!("Font {i}")).collect();
    let all: Vec<Choice> = names.iter().map(|n| Choice::new(n, n)).collect();
    let mut h = Headless::new(500.0, 400.0, 1.0);
    let n = std::cell::Cell::new(1);
    let mut f = |ui: &mut Ui| {
        let d = ParamDesc::choice("font", "Font", &all[..n.get()]);
        ui.param_at(rect(20.0, 20.0, 360.0, 24.0), &d, &ParamVal::new([0.0; 4]).addr("a.font"), ParamLook::Row);
    };
    h.run("wait 0.2", &mut f).unwrap();
    let path = h.tree().nodes.iter().find(|n| n.path.ends_with("font/value")).unwrap().path.clone();
    h.run(&format!("click {path}\nwait 0.3"), &mut f).unwrap();
    let rows = |h: &Headless| h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem).count();
    assert_eq!(rows(&h), 1, "{:?}", h.tree().nodes.iter().map(|n| (n.path.clone(), n.role)).collect::<Vec<_>>());
    n.set(20);
    h.run("wait 0.3", &mut f).unwrap();
    assert!(rows(&h) > 8, "{}", rows(&h));
}
