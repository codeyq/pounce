//! Builds and tests keep out of the folders of the person at this Mac: library, projects, recent files, settings, caches, logs.
use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;

/// The code a program ends with that was stopped here (EX_CONFIG).
pub const STOPPED: i32 = 78;

/// A program in a folder of Cargo's: a test, an example, a build that is no application.
fn of_cargo(exe: &Path) -> bool {
    let is = |p: Option<&Path>, name: &str| p.and_then(Path::file_name) == Some(OsStr::new(name));
    let (macos, contents) = (exe.parent(), exe.parent().and_then(Path::parent));
    let app = contents.and_then(Path::parent).and_then(Path::extension) == Some(OsStr::new("app"));
    if is(macos, "MacOS") && is(contents, "Contents") && app {
        return false;
    }
    let up = exe.parent().into_iter().flat_map(Path::ancestors);
    up.into_iter().any(|d| d.file_name() == Some(OsStr::new("target")) || d.join(".rustc_info.json").is_file())
}
/// This program is a test, an example or a build in a folder of Cargo's.
pub fn is_of_cargo() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| std::env::current_exe().is_ok_and(|e| of_cargo(&e.canonicalize().unwrap_or(e))))
}
/// Whoever is about to use a folder or a preference of the person calls this first. A program of Cargo's that has no home of its own ends here, with what
/// to set, before anything is made or changed.
pub fn check() {
    static FINE: OnceLock<()> = OnceLock::new();
    FINE.get_or_init(|| {
        let Ok(exe) = std::env::current_exe() else { return };
        let exe = exe.canonicalize().unwrap_or(exe);
        if of_cargo(&exe) {
            // (past what a test keeps of its output)
            let _ = std::io::stderr().write_all(
                format!(
                    "{}: a test, an example or a build in a folder of Cargo's does not use the library of the person at this Mac: set POUNCE_HOME to a folder \
                     of its own (cargo run and cargo test do, see .cargo/config.toml). Nothing was made or changed.\n",
                    exe.display()
                )
                .as_bytes(),
            );
            std::process::exit(STOPPED)
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn which_programs_are_cargos() {
        let cases = [
            ("/repo/target/debug/pounce", true),
            ("/repo/target/release/pounce", true),
            ("/repo/target/agent-x/debug/build/pn-base/0123/out/base-0123", true),
            ("/repo/target/debug/deps/base-0123", true),
            ("/repo/target/debug/examples/demo_server", true),
            ("/repo/target/wt/all/target/scratch/stage/target/debug/pn-e2e", true),
            // what looks like an application and is none
            ("/repo/target/debug/Contents/MacOS/pounce", true),
            ("/repo/target/release/Pounce.app/Contents/Helpers/pounce", true),
            ("/repo/target/release/Pounce.app/Contents/MacOS/pounce", false),
            ("/repo/out/preview-3/Pounce.app/Contents/MacOS/pounce", false),
            ("/Applications/Pounce.app/Contents/MacOS/pounce", false),
            ("/usr/local/bin/pounce", false),
            // a name with it in it, and a program of that name
            ("/Users/me/targets/pounce", false),
            ("/usr/local/bin/target", false),
        ];
        for (p, want) in cases {
            assert_eq!(of_cargo(Path::new(p)), want, "{p}");
        }
    }
}
