//! Hosts one Audio Unit for a Pounce process (tests; the application starts itself with `au-host`).
#![forbid(unsafe_code)]
fn main() {
    if let Err(e) = pn_audio::au::host::run() {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}
