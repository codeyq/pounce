//! Hosts one OpenFX plug-in for a Pounce process (tests; the application starts itself with `ofx-host`).
#![forbid(unsafe_code)]
fn main() {
    if let Err(e) = pn_media::ofx::host::run() {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}
