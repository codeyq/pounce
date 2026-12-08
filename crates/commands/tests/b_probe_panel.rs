//! hw-vendor-panels: a panel whose protocol is its maker's own is said to be one, and what it sends as HID is mapped as of any device. No device of this Mac is opened.
mod common;
use common::*;
use pn_base::*;
use pn_commands::control::{Event, Hand, Move, Phase, Raw};
use pn_commands::{App, Ctx};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// The hand of a session without a window, which also keeps what it was told to run.
#[derive(Default)]
struct Told(Vec<String>);
impl Hand for Told {
    fn moved(&mut self, app: &App, phase: Phase, label: &str, all: &[Move], fresh: &[Move]) -> Result<()> {
        pn_commands::control::Bare.moved(app, phase, label, all, fresh)
    }
    fn call(&mut self, app: &App, by: &str, tool: &str, args: Value) -> Result<()> {
        pn_commands::control::Bare.call(app, by, tool, args)
    }
    fn verb(&mut self, _: &App, _: &str, id: &str) -> Result<()> {
        self.0.push(id.into());
        Ok(())
    }
}
#[test]
fn panels_without_a_protocol_say_so_and_their_hid_is_mapped() {
    let _home = Home::new();
    let k = empty("b-probe-panel");
    for dev in ["DaVinci Resolve Micro Panel", "Some Other Panel"] {
        let e = k.no("device", json!({"op": "panel_map", "device": dev}));
        assert!(e.contains(dev) && e.contains("protocol of its maker") && e.contains("hid_map"), "{e}");
    }
    assert!(k.no("device", json!({"op": "panel_map"})).contains("device"));
    let person = Ctx { actor: "person", ..Ctx::none() };
    k.run_as(&person, "device", json!({"op": "hid_map", "device": "DaVinci Resolve Speed Editor", "control": "button/5", "command": "cut.split"})).unwrap();
    let mut hand = Told::default();
    k.app.control.feed(Event::now("hid:DaVinci Resolve Speed Editor", Raw::Came));
    k.app.control.feed(Event::now("hid:DaVinci Resolve Speed Editor", Raw::Hid(sys::hid::Moved { device: "DaVinci Resolve Speed Editor".into(), control: "button/5".into(), value: 1, range: (0, 1), relative: false })));
    let end = Instant::now() + Duration::from_secs(10);
    while !hand.0.contains(&"cut.split".to_string()) {
        assert!(Instant::now() < end, "its key runs nothing: {} {:?}", k.app.control.state(), hand.0);
        pn_gpu::autorelease(|| k.app.control.frame(&k.app, &mut hand));
        std::thread::sleep(Duration::from_millis(8))
    }
}
