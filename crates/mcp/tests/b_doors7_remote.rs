//! b-doors7: agents of other machines: devices that are paired are seen and taken off while nothing listens. On this Mac alone.
mod common;
use common::*;
use pn_mcp::*;
use serde_json::json;

/// A pad was lost, and remote agents are off: it is seen, taken off, and comes in no more when they are switched on again.
#[test]
fn a_device_is_taken_off_while_nothing_listens() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-doors7-remote-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(kept_devices(&dir).is_empty() && !forget_kept(&dir, "1").unwrap(), "nothing was ever paired");
    let device = |id: &str, name: &str| json!({"id": id, "name": name, "from": "10.0.0.2", "scopes": ["read"], "paired": 1, "used": 1, "access": "a", "access_until": 1, "refresh": id, "refresh_until": u32::MAX, "before": []});
    let all = json!({"version": 1, "secret": "00".repeat(32), "devices": [device("1", "remote Pad"), device("2", "remote Desk")]});
    std::fs::write(dir.join("devices.json"), all.to_string()).unwrap();
    assert_eq!(kept_devices(&dir).iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["remote Pad", "remote Desk"]);
    assert!(!forget_kept(&dir, "3").unwrap() && forget_kept(&dir, "1").unwrap());
    let (srv, _) = server(fast());
    let r = Remote::start(&srv, RemoteConfig { host: "127.0.0.1".into(), port: 0, names: vec![], dir: dir.clone(), http: HttpConfig::default() }).unwrap();
    assert_eq!(r.devices().iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["remote Desk"]);
    drop(r);
    // one of a newer Pounce is neither read nor written over
    std::fs::write(dir.join("devices.json"), json!({"version": 9, "secret": "", "devices": [device("1", "remote Pad")]}).to_string()).unwrap();
    assert!(kept_devices(&dir).is_empty() && forget_kept(&dir, "1").is_err());
}
