//! What a start of the program does not wait for.
use std::process::Command;

/// Whether the unit of voice isolation is there is asked beside the start, not by the thread that starts: the system's list of units takes milliseconds.
/// In a process of its own, with a home and a helper of its own (one that does nothing).
#[test]
fn a_start_does_not_list_the_units() {
    if std::env::var_os("POUNCE_TEST_START").is_some() {
        assert!(pn_audio::au::available());
        pn_audio::au::load_known();
        pn_audio::au::load_known();
        assert_eq!(pn_audio::au::listed(), 0, "the thread that starts listed the units");
        // whoever asks for them gets them
        assert!(!pn_audio::au::installed().is_empty());
        assert_eq!(pn_audio::au::listed(), 1);
        return;
    }
    let home = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/audio-start/home");
    std::fs::create_dir_all(&home).unwrap();
    let st = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_start_does_not_list_the_units"])
        .env("POUNCE_TEST_START", "1")
        .env("POUNCE_AU_HOST", "/usr/bin/false")
        .env("POUNCE_HOME", &home)
        .env("POUNCE_AUDIO", "null")
        .status()
        .unwrap();
    assert!(st.success());
}
