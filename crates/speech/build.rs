//! The translation of macOS has no other interface than Swift's: a small file of it is compiled where there is a compiler that knows it. Without one the rest is
//! built all the same, and the command says that there is no translator.
use std::path::{Path, PathBuf};
use std::process::Command;

fn says(c: &str, a: &[&str]) -> Option<String> {
    let o = Command::new(c).args(a).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty())
}
fn main() {
    println!("cargo:rustc-check-cfg=cfg(pn_translate)");
    println!("cargo:rerun-if-changed=src/apple/translate.swift");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let made = || -> Option<()> {
        let out = PathBuf::from(std::env::var("OUT_DIR").ok()?);
        let swiftc = says("xcrun", &["--find", "swiftc"])?;
        let sdk = says("xcrun", &["--sdk", "macosx", "--show-sdk-path"])?;
        let arch = if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") { "arm64" } else { "x86_64" };
        let least = std::env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "15.0".into());
        let lib = out.join("libpn_translate.a");
        let o = Command::new(&swiftc)
            .args(["-emit-library", "-static", "-parse-as-library", "-O", "-module-name", "PnTranslate", "-swift-version", "5", "-sdk", &sdk, "-target", &format!("{arch}-apple-macos{least}"), "-o"])
            .arg(&lib)
            .arg("src/apple/translate.swift")
            .output()
            .ok()?;
        if !o.status.success() {
            println!("cargo:warning=no translator: {}", String::from_utf8_lossy(&o.stderr).lines().find(|l| l.contains("error")).unwrap_or("swiftc failed"));
            return None;
        }
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=pn_translate");
        println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
        let own = Path::new(&swiftc).parent()?.parent()?.join("lib/swift/macosx");
        println!("cargo:rustc-link-search=native={}", own.display());
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=Translation");
        println!("cargo:rustc-cfg=pn_translate");
        Some(())
    };
    let _ = made();
}
