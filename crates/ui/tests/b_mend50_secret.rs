//! What is for the eyes of the person alone (a password, a code, a passphrase, a token) is one thing of the toolkit (`Node::secret`): it is drawn, and masked
//! wherever the window is read from outside of it, as macOS masks a password: in what accessibility is told and in a dump. The tree of agents is views' (host.rs).
use pn_ui::core::Headless;
use pn_ui::core::speak::{Value, elements};
use pn_ui::prelude::*;

#[test]
fn a_secret_is_masked_wherever_the_window_is_read() {
    let mut h = Headless::new(500.0, 200.0, 1.0);
    let (mut password, mut name) = (String::new(), String::new());
    let mut f = |ui: &mut Ui| {
        TextField::new(Caption::keyed("password", "Password")).secret().at(rect(20.0, 20.0, 200.0, 22.0)).show(ui, &mut password);
        TextField::new(Caption::keyed("name", "Name")).at(rect(20.0, 60.0, 200.0, 22.0)).show(ui, &mut name);
        let r = rect(20.0, 100.0, 300.0, 20.0);
        ui.node(Id::NONE, "address", r, Role::Text, "Address", |n| {
            n.value("srt://10.0.0.2:9000?latency=120000&passphrase=BCDFGHJKLMNPQRST").secret("BCDFGHJKLMNPQRST");
        });
    };
    h.run("wait 0.1\nclick password\ntype hunter22\nkey return\nclick name\ntype Ada\nkey return\nwait 0.1", &mut f).unwrap();
    drop(f);
    assert_eq!((password.as_str(), name.as_str()), ("hunter22", "Ada"), "typed");
    let t = h.tree();
    let of = |path: &str| t.nodes.iter().find(|n| n.path.ends_with(path)).unwrap_or_else(|| panic!("no {path}: {}", t.dump()));
    // the person's own: as it is
    assert_eq!(of("password").value, "hunter22");
    // read from outside: masked, a letter by a dot; what is not secret stays
    let dump = t.dump();
    assert!(!dump.contains("hunter22") && dump.contains("••••••••") && dump.contains("Ada"), "{dump}");
    assert!(
        !dump.contains("BCDFGHJKLMNPQRST") && dump.contains("passphrase=••••••••••••••••") && dump.contains("srt://10.0.0.2:9000"),
        "{dump}"
    );
    let said: Vec<String> = elements(t, pn_ui::core::WindowId::MAIN)
        .iter()
        .map(|e| format!("{} {} {}", e.name, if let Value::Text(v) = &e.value { v.as_str() } else { "" }, e.help))
        .collect();
    let all = said.join("\n");
    assert!(!all.contains("hunter22") && !all.contains("BCDFGHJKLMNPQRST") && all.contains("Ada"), "accessibility is told: {all}");
}
