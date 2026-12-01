//! The same script gives the same pixels and the same tree.
use pn_ui::core::Headless;
use pn_ui::prelude::*;

fn session() -> (Vec<u8>, String) {
    let mut h = Headless::new(480.0, 320.0, 2.0);
    let (mut name, mut on, mut gain, mut tab, mut color) = (String::from("沙漠 Desert"), true, 0.4f32, 0usize, Color::hex(0x53AF65));
    const G: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 1.0);
    const C: ParamDesc = ParamDesc::color("fill", "Fill");
    let mut f = |ui: &mut Ui| {
        let s = ui.screen();
        Panel::new("panel", "Panel").pad().show(ui, s, |ui| {
            TextField::new("Name").show(ui, &mut name);
            Toggle::new("Snap").show(ui, &mut on);
            ui.param(&G, &mut gain);
            ui.param(&C, &mut color);
            Segmented::new("Mode", &[Choice::new("a", "One"), Choice::new("b", "Two")]).show(ui, &mut tab);
            Button::new("Go").primary().show(ui);
        });
    };
    h.run("click Name\nkey cmd+right\ntype  二\ndrag gain/value 60 0 8\nclick Two\nhover Go\nwait 0.7\nkey tab", &mut f).unwrap();
    let px = h.pixels().unwrap();
    (px, h.dump())
}
#[test]
fn same_input_same_pixels() {
    let (a, da) = session();
    let (b, db) = session();
    assert_eq!(da, db);
    assert!(a == b, "{} pixels differ", a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count());
    assert!(a.chunks(4).any(|p| p[0] > 200), "something was drawn");
}
#[test]
fn idle_interface_asks_for_nothing() {
    let mut h = Headless::new(400.0, 200.0, 2.0);
    let mut on = false;
    let mut f = |ui: &mut Ui| {
        Toggle::new("Snap").show(ui, &mut on);
        Button::new("Go").show(ui);
    };
    h.settle(1.0, &mut f);
    for _ in 0..10 {
        h.step(0.1, &mut f);
        assert!(!h.ui.out.repaint);
    }
}
