//! The helper `pounce-web` draws HTML with WebKit, whose interface is Objective-C and Swift: a small file of Swift (src/web/helper.swift) is compiled here
//! and linked into that program alone, never into the library that the application links (the application names no web view). It says in its own
//! Info.plist who it is, which the sandbox of macOS wants. Without a compiler that knows Swift the rest is built all the same, and the helper says so.
use std::path::{Path, PathBuf};
use std::process::Command;

fn says(c: &str, a: &[&str]) -> Option<String> {
    let o = Command::new(c).args(a).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty())
}
fn main() {
    println!("cargo:rustc-check-cfg=cfg(pn_web)");
    println!("cargo:rerun-if-changed=src/web/helper.swift");
    println!("cargo:rerun-if-changed=src/web/Info.plist");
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
        let lib = out.join("libpn_web_helper.a");
        let o = Command::new(&swiftc)
            .args(["-emit-library", "-static", "-parse-as-library", "-O", "-module-name", "PnWeb", "-swift-version", "5", "-sdk", &sdk, "-target", &format!("{arch}-apple-macos{least}"), "-o"])
            .arg(&lib)
            .arg("src/web/helper.swift")
            .output()
            .ok()?;
        if !o.status.success() {
            println!("cargo:warning=no helper for HTML: {}", String::from_utf8_lossy(&o.stderr).lines().find(|l| l.contains("error")).unwrap_or("swiftc failed"));
            return None;
        }
        let bin = |a: &str| println!("cargo:rustc-link-arg-bin=pounce-web={a}");
        bin(&lib.display().to_string());
        bin(&format!("-L{sdk}/usr/lib/swift"));
        let own = Path::new(&swiftc).parent()?.parent()?.join("lib/swift/macosx");
        bin(&format!("-L{}", own.display()));
        for f in ["WebKit", "AppKit", "Foundation"] {
            bin("-framework");
            bin(f);
        }
        let plist = std::fs::canonicalize("src/web/Info.plist").ok()?;
        bin(&format!("-Wl,-sectcreate,__TEXT,__info_plist,{}", plist.display()));
        println!("cargo:rustc-cfg=pn_web");
        Some(())
    };
    let _ = made();
}
