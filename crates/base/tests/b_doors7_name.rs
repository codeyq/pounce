//! b-doors7: the name that this Mac has in the local network by itself, and not what the network calls it.
#[test]
fn the_name_of_this_mac_is_its_own() {
    let n = pn_base::sys::local_name();
    assert!(n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "{n}");
    let o = std::process::Command::new("/usr/sbin/scutil").args(["--get", "LocalHostName"]).output().unwrap();
    assert_eq!(n, String::from_utf8_lossy(&o.stdout).trim());
}
