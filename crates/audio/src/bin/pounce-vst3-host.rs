//! Hosts one VST3 plug-in for a Pounce process (tests; the application starts itself with `vst3-host`).
#![forbid(unsafe_code)]
fn main() {
    if let Err(e) = pn_audio::vst3::host::run() {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}
