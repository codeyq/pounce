//! Draws HTML graphics (OGraf) and panels for Pounce with WebKit, sandboxed without the network (src/web/helper.swift; tools/bundle.sh signs it with
//! tools/PounceWeb.entitlements). Started by Pounce with a socket as its standard input.
#[cfg(pn_web)]
unsafe extern "C" {
    fn pn_web_main() -> i32;
}
fn main() {
    #[cfg(pn_web)]
    // SAFETY: the Swift side takes no arguments and runs the application of this process until its socket closes.
    std::process::exit(unsafe { pn_web_main() });
    #[cfg(not(pn_web))]
    {
        eprintln!("this helper was built without a compiler for Swift: it cannot draw HTML");
        std::process::exit(1)
    }
}
